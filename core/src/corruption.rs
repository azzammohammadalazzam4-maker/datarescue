//! ENGINE 04 — Corruption Detection.
//!
//! Determines what is wrong with a file and whether any of it can be salvaged.
//! Findings always cite the observation that produced them.

use crate::inspect::Inspection;
use crate::json::Json;
use crate::model::Finding;
use crate::signatures::Format;
use std::path::Path;

#[derive(Clone, Debug)]
pub struct CorruptionReport {
    pub path: String,
    pub format: String,
    pub size: u64,
    pub valid: bool,
    pub partial: bool,
    pub reconstructable: bool,
    pub findings: Vec<Finding>,
    pub statistics: Vec<(String, String)>,
}

impl CorruptionReport {
    pub fn to_json(&self) -> Json {
        Json::obj(vec![
            ("path", Json::from(self.path.as_str())),
            ("format", Json::from(self.format.as_str())),
            ("size", Json::Uint(self.size)),
            ("valid", Json::Bool(self.valid)),
            ("partial", Json::Bool(self.partial)),
            ("reconstructable", Json::Bool(self.reconstructable)),
            (
                "statistics",
                Json::Obj(
                    self.statistics
                        .iter()
                        .map(|(k, v)| (k.clone(), Json::from(v.as_str())))
                        .collect(),
                ),
            ),
            ("findings", Json::arr(self.findings.iter().map(|f| f.to_json()))),
        ])
    }
}

pub fn analyze(path: &Path) -> Result<CorruptionReport, String> {
    let inspection = crate::inspect::inspect_file(path)?;
    let bytes = std::fs::read(path).map_err(|e| e.to_string())?;
    Ok(analyze_bytes(&inspection, &bytes))
}

pub fn analyze_bytes(inspection: &Inspection, bytes: &[u8]) -> CorruptionReport {
    let mut findings = inspection.validation.findings.clone();
    findings.extend(inspection.findings.iter().cloned());
    let mut statistics: Vec<(String, String)> = inspection.validation.details.clone();

    // Zero-run analysis: long zero stretches inside a file that should contain
    // structured data usually mean overwritten or never-flushed regions.
    let mut zero_bytes = 0usize;
    let mut longest_zero_run = 0usize;
    let mut current_run = 0usize;
    for &b in bytes {
        if b == 0 {
            zero_bytes += 1;
            current_run += 1;
            longest_zero_run = longest_zero_run.max(current_run);
        } else {
            current_run = 0;
        }
    }
    let zero_ratio = if bytes.is_empty() {
        0.0
    } else {
        zero_bytes as f64 / bytes.len() as f64
    };
    statistics.push(("zeroByteRatio".into(), format!("{:.4}", zero_ratio)));
    statistics.push(("longestZeroRun".into(), longest_zero_run.to_string()));
    statistics.push((
        "entropy".into(),
        format!(
            "{:.3}",
            crate::util::entropy(&bytes[..bytes.len().min(65536)])
        ),
    ));
    if bytes.len() > 4096 && longest_zero_run > 4096 && zero_ratio > 0.15 {
        findings.push(Finding::critical(
            "CORRUPT_ZERO_REGION",
            "Large zeroed region inside the file",
            format!(
                "{} zero bytes ({:.1}% of file), longest contiguous run {} bytes — typical of overwriting or an incomplete write",
                zero_bytes,
                zero_ratio * 100.0,
                longest_zero_run
            ),
        ));
    }

    // A truncated file frequently ends mid-structure; that is already captured by
    // the validators. Detect a file whose declared size exceeds what is present.
    if let Some(expected) = declared_total_size(inspection.detected, bytes) {
        if expected > bytes.len() as u64 {
            findings.push(Finding::critical(
                "CORRUPT_SHORT",
                "File is shorter than its own structures declare",
                format!(
                    "internal structures describe {} bytes but only {} are present",
                    expected,
                    bytes.len()
                ),
            ));
        }
    }

    let partial = inspection.validation.partial || !findings.is_empty();
    let reconstructable = reconstructable(inspection.detected, &inspection.validation, bytes.len());

    // Duplicate identical findings by code, keeping the first occurrence.
    let mut seen = std::collections::HashSet::new();
    findings.retain(|f| seen.insert(f.code));

    CorruptionReport {
        path: inspection.path.clone(),
        format: inspection.detected.name().to_string(),
        size: inspection.size,
        valid: inspection.validation.valid,
        partial,
        reconstructable,
        findings,
        statistics,
    }
}

fn declared_total_size(format: Format, bytes: &[u8]) -> Option<u64> {
    match format {
        Format::Sqlite => {
            let page_size = crate::util::u16_be(bytes, 16)? as u32;
            let page_size = if page_size == 1 { 65536 } else { page_size };
            let pages = crate::util::u32_be(bytes, 28)?;
            if page_size == 0 {
                None
            } else {
                Some(page_size as u64 * pages as u64)
            }
        }
        Format::Png => {
            // IEND should terminate the stream; if a chunk length runs past EOF
            // the file must be longer than it is.
            let mut pos = 8usize;
            while pos + 12 <= bytes.len() {
                let length = crate::util::u32_be(bytes, pos)? as usize;
                if pos + 12 + length > bytes.len() {
                    return Some((pos + 12 + length) as u64);
                }
                pos += 12 + length;
                if &bytes[pos - 8..pos - 4] == b"IEND" {
                    break;
                }
            }
            None
        }
        _ => None,
    }
}

fn reconstructable(format: Format, validation: &crate::validate::Validation, size: usize) -> bool {
    if size == 0 {
        return false;
    }
    match format {
        Format::Pdf => validation
            .details
            .iter()
            .any(|(k, v)| k == "objects" && v.parse::<u64>().unwrap_or(0) > 0),
        Format::Png => validation
            .details
            .iter()
            .any(|(k, _)| k == "width"),
        Format::Jpeg => validation
            .details
            .iter()
            .any(|(k, _)| k == "segments"),
        Format::Zip | Format::Docx => true, // local headers allow salvaging entries
        Format::Mp3 => validation
            .details
            .iter()
            .any(|(k, v)| k == "completeFrames" && v.parse::<u64>().unwrap_or(0) > 0),
        Format::Mp4 => validation
            .details
            .iter()
            .any(|(k, v)| k == "mediaBytes" && v.parse::<u64>().unwrap_or(0) > 0),
        Format::Sqlite => true,
        _ => false,
    }
}
