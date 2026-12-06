//! File inspection: content-based identification, structural validation and
//! metadata extraction. Shared by `analyze`, `verify` and the UI.

use crate::hash::sha256_file;
use crate::model::Finding;
use crate::signatures::Format;
use crate::validate::{validate, Validation};
use std::path::Path;

#[derive(Clone, Debug)]
pub struct Inspection {
    pub path: String,
    pub size: u64,
    pub sha256: String,
    pub detected: Format,
    pub extension: String,
    pub extension_mismatch: bool,
    pub validation: Validation,
    pub findings: Vec<Finding>,
    pub modified_utc: String,
}

impl Inspection {
    pub fn summary(&self) -> String {
        if self.validation.valid {
            format!("{} is structurally valid", self.detected.name().to_uppercase())
        } else if self.validation.partial {
            format!(
                "{} is damaged but partially interpretable",
                self.detected.name().to_uppercase()
            )
        } else {
            format!(
                "{} could not be validated",
                self.detected.name().to_uppercase()
            )
        }
    }

    pub fn to_json(&self) -> crate::json::Json {
        use crate::json::Json;
        Json::obj(vec![
            ("path", Json::from(self.path.as_str())),
            ("size", Json::Uint(self.size)),
            ("sha256", Json::from(self.sha256.as_str())),
            ("detectedFormat", Json::from(self.detected.name())),
            ("declaredExtension", Json::from(self.extension.as_str())),
            ("extensionMismatch", Json::Bool(self.extension_mismatch)),
            ("valid", Json::Bool(self.validation.valid)),
            ("partial", Json::Bool(self.validation.partial)),
            ("summary", Json::from(self.summary())),
            ("modifiedUtc", Json::from(self.modified_utc.as_str())),
            (
                "details",
                Json::Obj(
                    self.validation
                        .details
                        .iter()
                        .map(|(k, v)| (k.clone(), Json::from(v.as_str())))
                        .collect(),
                ),
            ),
            (
                "findings",
                Json::arr(
                    self.validation
                        .findings
                        .iter()
                        .chain(self.findings.iter())
                        .map(|f| f.to_json()),
                ),
            ),
        ])
    }
}

pub fn inspect_file(path: &Path) -> Result<Inspection, String> {
    let meta = std::fs::metadata(path).map_err(|e| format!("cannot stat {}: {e}", path.display()))?;
    if !meta.is_file() {
        return Err(format!("{} is not a regular file", path.display()));
    }
    let size = meta.len();
    // Only the head is needed for identification; validation streams the rest.
    let mut head = vec![0u8; 0];
    {
        use std::io::Read;
        let mut file = crate::security::open_read_only(path).map_err(|e| e.to_string())?;
        let mut buf = vec![0u8; 8192.min(size as usize)];
        let n = file.read(&mut buf).map_err(|e| e.to_string())?;
        buf.truncate(n);
        head = buf;
    }
    let detected = crate::signatures::detect(&head);
    let bytes = std::fs::read(path).map_err(|e| format!("cannot read {}: {e}", path.display()))?;
    let validation = validate(detected, &bytes);
    let extension = crate::util::extension_of(path);
    let declared = Format::from_extension(&extension);
    let extension_mismatch = detected != Format::Unknown
        && declared != Format::Unknown
        && detected != declared
        && !(declared == Format::Docx && detected == Format::Zip);
    let mut findings = Vec::new();
    if extension_mismatch {
        findings.push(Finding::warning(
            "EXT_MISMATCH",
            format!(
                "Extension .{extension} does not match the actual content ({})",
                detected.name()
            ),
            "the file is identified by its bytes; the name is only a hint and may be wrong after corruption",
        ));
    }
    if size == 0 {
        findings.push(Finding::critical(
            "EMPTY_FILE",
            "File is zero bytes",
            "no data was written or all data was lost",
        ));
    }
    let sha256 = sha256_file(path).map_err(|e| e.to_string())?;
    let modified_utc = meta
        .modified()
        .ok()
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|d| crate::util::format_utc(d.as_secs()))
        .unwrap_or_default();

    Ok(Inspection {
        path: path.to_string_lossy().to_string(),
        size,
        sha256,
        detected,
        extension,
        extension_mismatch,
        validation,
        findings,
        modified_utc,
    })
}

/// Inspects in-memory bytes (carved fragments, reconstructed candidates).
pub fn inspect_bytes(label: &str, bytes: &[u8]) -> Inspection {
    let detected = crate::signatures::detect(&bytes[..bytes.len().min(8192)]);
    let validation = validate(detected, bytes);
    Inspection {
        path: label.to_string(),
        size: bytes.len() as u64,
        sha256: crate::hash::to_hex(&crate::hash::sha256(bytes)),
        detected,
        extension: String::new(),
        extension_mismatch: false,
        validation,
        findings: Vec::new(),
        modified_utc: String::new(),
    }
}
