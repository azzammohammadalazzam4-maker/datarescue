//! DRA — Data Reconstruction Analysis.
//!
//! A research implementation, not a claim of scientific proof. DRA treats each
//! reconstruction attempt as a hypothesis, collects measurable evidence for it,
//! rejects hypotheses that violate the format's structural rules, and keeps the
//! uncertainty that remains visible in its decision.
//!
//! Evidence dimensions
//!  1. structural validity after the attempt (format rules)
//!  2. recovered extent (bytes that become interpretable)
//!  3. internal consistency (metadata fields that must agree with each other)
//!  4. checksum agreement where the format carries one (PNG CRC-32, ZIP CRC-32)
//!  5. reference agreement when the user supplies a known-good hash

use crate::hash::{crc32, sha256};
use crate::json::Json;
use crate::model::Finding;
use crate::signatures::Format;
use crate::validate::Validation;

pub struct Evidence {
    pub name: &'static str,
    pub observed: String,
    pub weight: f64,
    pub passed: bool,
}

pub struct Hypothesis {
    pub strategy: &'static str,
    pub description: String,
    pub bytes: Option<Vec<u8>>,
    pub evidence: Vec<Evidence>,
    pub score: f64,
    pub accepted: bool,
    pub rejection: Option<String>,
    pub findings: Vec<Finding>,
}

impl Hypothesis {
    pub fn to_json(&self) -> Json {
        Json::obj(vec![
            ("strategy", Json::from(self.strategy)),
            ("description", Json::from(self.description.as_str())),
            ("score", Json::Float(self.score)),
            ("accepted", Json::Bool(self.accepted)),
            ("rejection", Json::from(self.rejection.clone())),
            (
                "evidence",
                Json::arr(self.evidence.iter().map(|e| {
                    Json::obj(vec![
                        ("dimension", Json::from(e.name)),
                        ("observed", Json::from(e.observed.as_str())),
                        ("weight", Json::Float(e.weight)),
                        ("passed", Json::Bool(e.passed)),
                    ])
                })),
            ),
            ("outputBytes", Json::Uint(self.bytes.as_ref().map(|b| b.len()).unwrap_or(0) as u64)),
            ("findings", Json::arr(self.findings.iter().map(|f| f.to_json()))),
        ])
    }
}

pub struct Decision {
    pub format: String,
    pub hypotheses: Vec<Hypothesis>,
    pub chosen: Option<usize>,
    pub confidence: f64,
    pub uncertainty: Vec<String>,
    pub explanation: String,
}

impl Decision {
    pub fn to_json(&self) -> Json {
        Json::obj(vec![
            ("format", Json::from(self.format.as_str())),
            (
                "hypotheses",
                Json::arr(self.hypotheses.iter().map(|h| h.to_json())),
            ),
            (
                "chosen",
                match self.chosen {
                    Some(index) => Json::from(self.hypotheses[index].strategy),
                    None => Json::Null,
                },
            ),
            ("confidence", Json::Float(self.confidence)),
            ("explanation", Json::from(self.explanation.as_str())),
            ("uncertainty", Json::str_list(self.uncertainty.clone())),
        ])
    }

    pub fn output(&self) -> Option<&[u8]> {
        let index = self.chosen?;
        self.hypotheses[index].bytes.as_deref()
    }
}

pub fn analyze(format: Format, bytes: &[u8], expected_sha256: Option<&str>) -> Decision {
    let mut hypotheses = Vec::new();
    let mut uncertainty = Vec::new();

    // H0: the file may be intact.
    hypotheses.push(evaluate(
        "identity",
        "the bytes as supplied already satisfy the format's rules",
        bytes.to_vec(),
        format,
        expected_sha256,
    ));

    // H1: truncate at the last structurally complete boundary.
    let validation = crate::validate::validate(format, bytes);
    if let Some(usable) = validation.usable_length {
        if (usable as usize) < bytes.len() && usable > 16 {
            let trimmed = bytes[..usable as usize].to_vec();
            let mut h = evaluate(
                "truncate-to-valid-boundary",
                "everything after the last complete structure is discarded",
                trimmed,
                format,
                expected_sha256,
            );
            h.description = format!(
                "keep {} of {} bytes, up to the last complete structural boundary",
                usable,
                bytes.len()
            );
            hypotheses.push(h);
        }
    }

    // H2: rebuild the container from surviving structures.
    if crate::reconstruct_available(format) {
        let rebuilt = crate::reconstruct::reconstruct(format, bytes);
        if rebuilt.success && !rebuilt.bytes.is_empty() {
            let mut h = evaluate(
                "rebuild-container",
                "the file's own surviving records are re-serialised into a valid container",
                rebuilt.bytes,
                format,
                expected_sha256,
            );
            h.evidence.extend(rebuilt.operations.iter().map(|op| Evidence {
                name: "reconstruction-operation",
                observed: op.clone(),
                weight: 0.05,
                passed: true,
            }));
            h.findings.extend(rebuilt.findings);
            hypotheses.push(h);
        } else {
            uncertainty.push(format!(
                "container rebuild was not possible: {}",
                rebuilt
                    .findings
                    .first()
                    .map(|f| f.message.clone())
                    .unwrap_or_else(|| "no surviving structures".into())
            ));
        }
    }

    // H3: prefix-only recovery, always reported when nothing else works.
    let prefix_len = validation.usable_length.unwrap_or(0).min(bytes.len() as u64) as usize;
    if prefix_len > 16 && prefix_len < bytes.len() {
        let mut h = evaluate(
            "usable-prefix",
            "only the structurally interpretable prefix is kept",
            bytes[..prefix_len].to_vec(),
            format,
            expected_sha256,
        );
        // Prefix recovery inherently loses data: cap it below full rebuilds.
        h.score *= 0.85;
        hypotheses.push(h);
    }

    // Rank, reject, and decide.
    hypotheses.sort_by(|a, b| b.score.partial_cmp(&a.score).unwrap_or(std::cmp::Ordering::Equal));
    let mut chosen = None;
    for (index, hypothesis) in hypotheses.iter_mut().enumerate() {
        if hypothesis.rejection.is_some() {
            continue;
        }
        if hypothesis.accepted {
            chosen = Some(index);
            break;
        }
    }

    let confidence = chosen
        .map(|i| hypotheses[i].score.clamp(0.0, 1.0))
        .unwrap_or(0.0);

    if chosen.is_none() {
        uncertainty.push(
            "no hypothesis satisfied the format rules; the available evidence is insufficient for any reconstruction".into(),
        );
    }
    if validation.valid && chosen != Some(0) {
        uncertainty.push(
            "an intact file was available, yet a different hypothesis scored higher — review the evidence before use".into(),
        );
    }
    if expected_sha256.is_none() {
        uncertainty.push(
            "no known-good hash was supplied, so bit-exact equality with the original cannot be demonstrated".into(),
        );
    }
    uncertainty.push(
        "DRA selects among structural hypotheses only; it cannot restore bytes that no longer exist on the medium".into(),
    );

    let explanation = match chosen {
        Some(index) => {
            let h = &hypotheses[index];
            format!(
                "selected '{}' (score {:.2}) because it produced {} structurally interpretable bytes; {} competing hypotheses were rejected or scored lower",
                h.strategy,
                h.score,
                h.bytes.as_ref().map(|b| b.len()).unwrap_or(0),
                hypotheses.len() - 1
            )
        }
        None => "no reconstruction path was accepted; see the per-hypothesis rejection reasons".to_string(),
    };

    Decision {
        format: format.name().to_string(),
        hypotheses,
        chosen,
        confidence,
        uncertainty,
        explanation,
    }
}

fn evaluate(
    strategy: &'static str,
    description: &str,
    bytes: Vec<u8>,
    format: Format,
    expected_sha256: Option<&str>,
) -> Hypothesis {
    let validation: Validation = crate::validate::validate(format, &bytes);
    let mut evidence = Vec::new();
    let mut score = 0.0f64;
    let mut rejection = None;

    // Dimension 1: structural validity.
    evidence.push(Evidence {
        name: "structural-validity",
        observed: if validation.valid {
            "all mandatory structures parse".into()
        } else if validation.partial {
            "partially parseable".into()
        } else {
            "mandatory structures invalid".into()
        },
        weight: 0.45,
        passed: validation.valid,
    });
    if validation.valid {
        score += 0.45;
    } else if validation.partial {
        score += 0.18;
    } else {
        rejection = Some(
            "the candidate violates mandatory format structures and was rejected".to_string(),
        );
    }

    // Dimension 2: recovered extent.
    let extent = validation
        .usable_length
        .unwrap_or(0)
        .min(bytes.len() as u64) as f64;
    let ratio = if bytes.is_empty() {
        0.0
    } else {
        extent / bytes.len() as f64
    };
    evidence.push(Evidence {
        name: "recovered-extent",
        observed: format!("{:.1}% of candidate bytes are interpretable", ratio * 100.0),
        weight: 0.2,
        passed: ratio > 0.5,
    });
    score += 0.2 * ratio;

    // Dimension 3: internal consistency of metadata fields.
    let mut consistent = true;
    let mut consistency_note = String::from("no cross-checkable fields");
    if let (
        Some((_, w)),
        Some((_, h)),
    ) = (
        validation.details.iter().find(|(k, _)| k == "width"),
        validation.details.iter().find(|(k, _)| k == "height"),
    ) {
        let width: u64 = w.parse().unwrap_or(0);
        let height: u64 = h.parse().unwrap_or(0);
        consistent = width > 0 && height > 0 && width < 100_000 && height < 100_000;
        consistency_note = format!("image dimensions {width}x{height}");
    } else if let Some((_, pages)) = validation.details.iter().find(|(k, _)| k == "pagesPresent") {
        let pages: u64 = pages.parse().unwrap_or(0);
        consistent = pages > 0;
        consistency_note = format!("{pages} pages present");
    }
    evidence.push(Evidence {
        name: "internal-consistency",
        observed: consistency_note,
        weight: 0.15,
        passed: consistent,
    });
    if consistent {
        score += 0.15;
    }

    // Dimension 4: checksum agreement inside the format.
    let (checksum_ok, checksum_note) = internal_checksum(format, &bytes);
    if let Some(note) = checksum_note {
        evidence.push(Evidence {
            name: "internal-checksum",
            observed: note,
            weight: 0.2,
            passed: checksum_ok,
        });
        if checksum_ok {
            score += 0.2;
        }
    }

    // Dimension 5: reference agreement.
    let mut findings = validation.findings.clone();
    if let Some(expected) = expected_sha256 {
        let actual = crate::hash::to_hex(&sha256(&bytes));
        let matches = expected.eq_ignore_ascii_case(&actual);
        evidence.push(Evidence {
            name: "known-good-hash",
            observed: if matches {
                "SHA-256 matches the supplied reference".into()
            } else {
                "SHA-256 differs from the supplied reference".into()
            },
            weight: 0.3,
            passed: matches,
        });
        if matches {
            score += 0.3;
        } else {
            // A hash mismatch is decisive negative evidence.
            rejection = Some(
                "the candidate bytes do not match the known-good hash, so it is not the original file"
                    .to_string(),
            );
            score *= 0.5;
        }
    } else {
        findings.push(Finding::info(
            "DRA_NO_REFERENCE",
            "No reference hash available",
            "the decision rests on structural evidence alone",
        ));
    }

    Hypothesis {
        strategy,
        description: description.to_string(),
        bytes: Some(bytes),
        evidence,
        score,
        accepted: rejection.is_none() && score >= 0.5,
        rejection,
        findings,
    }
}

fn internal_checksum(format: Format, bytes: &[u8]) -> (bool, Option<String>) {
    match format {
        Format::Png => {
            let mut pos = 8usize;
            let mut checked = 0;
            let mut bad = 0;
            while pos + 12 <= bytes.len() {
                let length = crate::util::u32_be(bytes, pos).unwrap_or(0) as usize;
                if pos + 12 + length > bytes.len() {
                    break;
                }
                let mut crc_input = Vec::with_capacity(4 + length);
                crc_input.extend_from_slice(&bytes[pos + 4..pos + 8]);
                crc_input.extend_from_slice(&bytes[pos + 8..pos + 8 + length]);
                let stored = crate::util::u32_be(bytes, pos + 8 + length).unwrap_or(0);
                if crc32(&crc_input) == stored {
                    checked += 1;
                } else {
                    bad += 1;
                }
                pos += 12 + length;
                if &bytes[pos - 8..pos - 4] == b"IEND" {
                    break;
                }
            }
            (
                bad == 0 && checked > 0,
                Some(format!("{checked} chunk CRC(s) verified, {bad} failed")),
            )
        }
        Format::Zip | Format::Docx => {
            // Verify stored entries only; deflate data cannot be checked without decompression.
            let mut pos = 0usize;
            let mut checked = 0;
            let mut bad = 0;
            let mut skipped = 0;
            while pos + 30 <= bytes.len() {
                if crate::util::u32_le(bytes, pos) != Some(0x0403_4b50) {
                    match bytes[pos..].windows(4).position(|w| w == b"PK\x03\x04") {
                        Some(rel) => {
                            pos += rel;
                            continue;
                        }
                        None => break,
                    }
                }
                let method = crate::util::u16_le(bytes, pos + 8).unwrap_or(0);
                let crc = crate::util::u32_le(bytes, pos + 14).unwrap_or(0);
                let comp_size = crate::util::u32_le(bytes, pos + 18).unwrap_or(0) as usize;
                let name_len = crate::util::u16_le(bytes, pos + 26).unwrap_or(0) as usize;
                let extra_len = crate::util::u16_le(bytes, pos + 28).unwrap_or(0) as usize;
                let data_start = pos + 30 + name_len + extra_len;
                if data_start + comp_size > bytes.len() {
                    break;
                }
                if method == 0 {
                    if crc32(&bytes[data_start..data_start + comp_size]) == crc {
                        checked += 1;
                    } else {
                        bad += 1;
                    }
                } else {
                    skipped += 1;
                }
                pos = data_start + comp_size;
            }
            (
                bad == 0 && checked > 0,
                Some(format!(
                    "{checked} stored entry CRC(s) verified, {bad} failed, {skipped} compressed entries not decompressed"
                )),
            )
        }
        Format::Jpeg => (true, None),
        _ => (true, None),
    }
}
