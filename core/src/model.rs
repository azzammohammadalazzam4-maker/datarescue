//! Domain types shared by every engine, the CLI, the HTTP API and the UI.

use crate::json::Json;

#[derive(Clone, Debug, PartialEq)]
pub enum Severity {
    Info,
    Warning,
    Critical,
}

impl Severity {
    pub fn as_str(&self) -> &'static str {
        match self {
            Severity::Info => "info",
            Severity::Warning => "warning",
            Severity::Critical => "critical",
        }
    }
}

/// A single, evidence-backed finding. Every problem surfaced to the user must
/// carry `evidence` explaining how it was detected.
#[derive(Clone, Debug)]
pub struct Finding {
    pub severity: Severity,
    pub code: &'static str,
    pub message: String,
    pub evidence: String,
}

impl Finding {
    pub fn info(code: &'static str, message: impl Into<String>, evidence: impl Into<String>) -> Self {
        Finding {
            severity: Severity::Info,
            code,
            message: message.into(),
            evidence: evidence.into(),
        }
    }
    pub fn warning(code: &'static str, message: impl Into<String>, evidence: impl Into<String>) -> Self {
        Finding {
            severity: Severity::Warning,
            code,
            message: message.into(),
            evidence: evidence.into(),
        }
    }
    pub fn critical(code: &'static str, message: impl Into<String>, evidence: impl Into<String>) -> Self {
        Finding {
            severity: Severity::Critical,
            code,
            message: message.into(),
            evidence: evidence.into(),
        }
    }

    pub fn to_json(&self) -> Json {
        Json::obj(vec![
            ("severity", Json::from(self.severity.as_str())),
            ("code", Json::from(self.code)),
            ("message", Json::from(self.message.as_str())),
            ("evidence", Json::from(self.evidence.as_str())),
        ])
    }
}

#[derive(Clone, Debug)]
pub struct HealthInfo {
    pub status: String,
    pub source: String,
    pub detail: String,
}

impl HealthInfo {
    pub fn unknown(reason: &str) -> HealthInfo {
        HealthInfo {
            status: "unavailable".into(),
            source: "none".into(),
            detail: reason.into(),
        }
    }

    pub fn to_json(&self) -> Json {
        Json::obj(vec![
            ("status", Json::from(self.status.as_str())),
            ("source", Json::from(self.source.as_str())),
            ("detail", Json::from(self.detail.as_str())),
        ])
    }
}

#[derive(Clone, Debug)]
pub struct Device {
    pub id: String,
    pub name: String,
    pub mount: String,
    pub kind: String,
    pub filesystem: String,
    pub label: String,
    pub serial: u32,
    pub total_bytes: u64,
    pub free_bytes: u64,
    pub removable: bool,
    pub read_only: bool,
    pub health: HealthInfo,
}

impl Device {
    pub fn to_json(&self) -> Json {
        Json::obj(vec![
            ("id", Json::from(self.id.as_str())),
            ("name", Json::from(self.name.as_str())),
            ("mount", Json::from(self.mount.as_str())),
            ("kind", Json::from(self.kind.as_str())),
            ("filesystem", Json::from(self.filesystem.as_str())),
            ("label", Json::from(self.label.as_str())),
            ("serial", Json::Uint(self.serial as u64)),
            ("totalBytes", Json::Uint(self.total_bytes)),
            ("freeBytes", Json::Uint(self.free_bytes)),
            ("removable", Json::Bool(self.removable)),
            ("readOnly", Json::Bool(self.read_only)),
            ("health", self.health.to_json()),
        ])
    }
}

#[derive(Clone, Debug, Default)]
pub struct Geometry {
    pub bytes_per_sector: u32,
    pub sectors_per_cluster: u32,
    pub cluster_size: u32,
    pub total_sectors: u64,
    pub total_bytes: u64,
}

impl Geometry {
    pub fn to_json(&self) -> Json {
        Json::obj(vec![
            ("bytesPerSector", Json::Uint(self.bytes_per_sector as u64)),
            ("sectorsPerCluster", Json::Uint(self.sectors_per_cluster as u64)),
            ("clusterSize", Json::Uint(self.cluster_size as u64)),
            ("totalSectors", Json::Uint(self.total_sectors)),
            ("totalBytes", Json::Uint(self.total_bytes)),
        ])
    }
}

#[derive(Clone, Debug)]
pub struct FilesystemReport {
    pub kind: String,
    pub version: String,
    pub label: String,
    pub geometry: Geometry,
    pub findings: Vec<Finding>,
    pub source: String,
    pub read_only: bool,
}

impl FilesystemReport {
    pub fn to_json(&self) -> Json {
        Json::obj(vec![
            ("kind", Json::from(self.kind.as_str())),
            ("version", Json::from(self.version.as_str())),
            ("label", Json::from(self.label.as_str())),
            ("geometry", self.geometry.to_json()),
            ("source", Json::from(self.source.as_str())),
            ("readOnly", Json::Bool(self.read_only)),
            (
                "findings",
                Json::arr(self.findings.iter().map(|f| f.to_json())),
            ),
        ])
    }
}

#[derive(Clone, Debug)]
pub struct Candidate {
    pub id: String,
    pub name: String,
    pub format: String,
    pub offset: u64,
    pub length: u64,
    pub source: String,
    pub method: String,
    pub confidence: f64,
    pub notes: Vec<String>,
    pub metadata: Vec<(String, String)>,
    pub valid: bool,
}

impl Candidate {
    pub fn to_json(&self) -> Json {
        Json::obj(vec![
            ("id", Json::from(self.id.as_str())),
            ("name", Json::from(self.name.as_str())),
            ("format", Json::from(self.format.as_str())),
            ("offset", Json::Uint(self.offset)),
            ("length", Json::Uint(self.length)),
            ("source", Json::from(self.source.as_str())),
            ("method", Json::from(self.method.as_str())),
            ("confidence", Json::Float(self.confidence)),
            ("valid", Json::Bool(self.valid)),
            ("notes", Json::str_list(self.notes.clone())),
            (
                "metadata",
                Json::Obj(
                    self.metadata
                        .iter()
                        .map(|(k, v)| (k.clone(), Json::from(v.as_str())))
                        .collect(),
                ),
            ),
        ])
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VerificationClass {
    Verified,
    PartiallyRecovered,
    Unverified,
    Failed,
}

impl VerificationClass {
    pub fn as_str(&self) -> &'static str {
        match self {
            VerificationClass::Verified => "verified",
            VerificationClass::PartiallyRecovered => "partially_recovered",
            VerificationClass::Unverified => "recovered_unverified",
            VerificationClass::Failed => "failed",
        }
    }
}

#[derive(Clone, Debug)]
pub struct Verification {
    pub class: VerificationClass,
    pub sha256: String,
    pub size: u64,
    pub findings: Vec<Finding>,
    pub checks: Vec<(String, bool, String)>,
}

impl Verification {
    pub fn to_json(&self) -> Json {
        Json::obj(vec![
            ("class", Json::from(self.class.as_str())),
            ("sha256", Json::from(self.sha256.as_str())),
            ("size", Json::Uint(self.size)),
            (
                "checks",
                Json::arr(self.checks.iter().map(|(name, ok, detail)| {
                    Json::obj(vec![
                        ("name", Json::from(name.as_str())),
                        ("passed", Json::Bool(*ok)),
                        ("detail", Json::from(detail.as_str())),
                    ])
                })),
            ),
            ("findings", Json::arr(self.findings.iter().map(|f| f.to_json()))),
        ])
    }
}
