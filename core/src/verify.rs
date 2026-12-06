//! ENGINE 10 — Recovery Verification.
//!
//! A recovered file is only "verified" when its bytes pass format-specific
//! structural checks. A name or an extension is never evidence.

use crate::hash::sha256_file;
use crate::model::{Finding, Verification, VerificationClass};
use crate::signatures::Format;
use std::path::Path;

pub struct VerifyOptions<'a> {
    /// SHA-256 of the original file, when the user supplied one.
    pub expected_sha256: Option<&'a str>,
    /// Path to a known-good copy to compare against.
    pub reference: Option<&'a Path>,
}

impl<'a> Default for VerifyOptions<'a> {
    fn default() -> Self {
        VerifyOptions {
            expected_sha256: None,
            reference: None,
        }
    }
}

pub fn verify_file(path: &Path, options: &VerifyOptions) -> Result<Verification, String> {
    let inspection = crate::inspect::inspect_file(path)?;
    let bytes = std::fs::read(path).map_err(|e| e.to_string())?;
    Ok(verify_bytes(&inspection, &bytes, options))
}

pub fn verify_bytes(
    inspection: &crate::inspect::Inspection,
    bytes: &[u8],
    options: &VerifyOptions,
) -> Verification {
    let mut checks: Vec<(String, bool, String)> = Vec::new();
    let mut findings: Vec<Finding> = Vec::new();

    let signature_ok = inspection.detected != Format::Unknown;
    checks.push((
        "signature".into(),
        signature_ok,
        if signature_ok {
            format!("content identified as {}", inspection.detected.name())
        } else {
            "no known signature matched".into()
        },
    ));

    let structure_ok = inspection.validation.valid;
    checks.push((
        "structure".into(),
        structure_ok,
        if structure_ok {
            "all mandatory structures parse".into()
        } else if inspection.validation.partial {
            "structures parse but the file is incomplete".into()
        } else {
            "mandatory structures are missing or invalid".into()
        },
    ));

    let metadata_ok = !inspection.validation.details.is_empty();
    checks.push((
        "metadata".into(),
        metadata_ok,
        if metadata_ok {
            format!("{} metadata field(s) extracted", inspection.validation.details.len())
        } else {
            "no internal metadata could be decoded".into()
        },
    ));

    let readable = bytes.len() > 0 && inspection.validation.usable_length.unwrap_or(0) > 0;
    checks.push((
        "readable".into(),
        readable,
        format!(
            "{} usable byte(s) of {} present",
            inspection.validation.usable_length.unwrap_or(0),
            bytes.len()
        ),
    ));

    let mut checksum_known = false;
    if let Some(expected) = options.expected_sha256 {
        checksum_known = true;
        let matches = expected.eq_ignore_ascii_case(&inspection.sha256);
        checks.push((
            "checksum".into(),
            matches,
            if matches {
                "SHA-256 matches the supplied known-good hash".into()
            } else {
                format!(
                    "SHA-256 mismatch: expected {}, recovered {}",
                    expected, inspection.sha256
                )
            },
        ));
        if !matches {
            findings.push(Finding::critical(
                "VERIFY_HASH",
                "Recovered bytes differ from the known-good copy",
                "this is conclusive evidence that the recovery is not bit-exact",
            ));
        }
    }

    if let Some(reference) = options.reference {
        checksum_known = true;
        let reference_bytes = std::fs::read(reference).unwrap_or_default();
        let identical = reference_bytes == bytes;
        checks.push((
            "referenceComparison".into(),
            identical,
            if identical {
                format!("bit-identical to {}", reference.display())
            } else {
                format!(
                    "differs from {} ({} vs {} bytes)",
                    reference.display(),
                    bytes.len(),
                    reference_bytes.len()
                )
            },
        ));
        if !identical {
            // Longest common prefix tells the user how much of the file survived.
            let common = reference_bytes
                .iter()
                .zip(bytes.iter())
                .take_while(|(a, b)| a == b)
                .count();
            findings.push(Finding::warning(
                "VERIFY_PREFIX",
                "Recovered file diverges from the reference",
                format!(
                    "the first {common} byte(s) match, then content differs or is missing"
                ),
            ));
        }
    }

    let all_checks_pass = checks.iter().all(|(_, ok, _)| *ok);
    let class = if inspection.detected == Format::Unknown && !checksum_known {
        VerificationClass::Failed
    } else if checksum_known && checks.iter().any(|(name, ok, _)| !ok && name == "checksum") {
        VerificationClass::Failed
    } else if inspection.validation.valid && all_checks_pass {
        if checksum_known {
            VerificationClass::Verified
        } else {
            // Structurally sound but no independent reference exists.
            VerificationClass::Unverified
        }
    } else if inspection.validation.partial || readable {
        VerificationClass::PartiallyRecovered
    } else {
        VerificationClass::Failed
    };

    if class == VerificationClass::Unverified {
        findings.push(Finding::info(
            "VERIFY_NO_REFERENCE",
            "Structure verified, authenticity not proven",
            "integrity verification proves the bytes parse as the claimed format; it does not prove they equal the original without a known-good hash",
        ));
    }

    Verification {
        class,
        sha256: inspection.sha256.clone(),
        size: inspection.size,
        findings,
        checks,
    }
}

/// Converts a classification into the string used in reports.
pub fn class_label(class: VerificationClass) -> &'static str {
    class.as_str()
}

pub fn quick_sha(path: &Path) -> Option<String> {
    sha256_file(path).ok()
}
