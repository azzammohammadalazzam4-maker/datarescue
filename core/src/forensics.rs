//! ENGINE 11 — Digital Forensics.
//!
//! Read-only investigation: timelines, metadata examination, evidence export
//! with hash verification and a chain-of-custody record naming the tool and the
//! methods used.

use crate::hash::sha256_file;
use crate::json::Json;
use crate::util::format_utc;
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Clone, Debug)]
pub struct TimelineEvent {
    pub timestamp: u64,
    pub timestamp_utc: String,
    pub kind: String,
    pub path: String,
    pub detail: String,
}

pub fn timeline(root: &Path) -> Result<Vec<TimelineEvent>, String> {
    let mut events = Vec::new();
    collect_timeline(root, root, 0, &mut events)?;
    events.sort_by_key(|e| e.timestamp);
    Ok(events)
}

fn collect_timeline(
    root: &Path,
    current: &Path,
    depth: usize,
    out: &mut Vec<TimelineEvent>,
) -> Result<(), String> {
    if depth > 64 {
        return Ok(());
    }
    let read = fs::read_dir(current).map_err(|e| format!("read {}: {e}", current.display()))?;
    for item in read {
        let item = item.map_err(|e| e.to_string())?;
        let path = item.path();
        let meta = match item.metadata() {
            Ok(m) => m,
            Err(_) => continue,
        };
        let relative = path
            .strip_prefix(root)
            .unwrap_or(&path)
            .to_string_lossy()
            .replace('\\', "/");
        if let Ok(modified) = meta.modified() {
            if let Ok(since) = modified.duration_since(std::time::UNIX_EPOCH) {
                out.push(TimelineEvent {
                    timestamp: since.as_secs(),
                    timestamp_utc: format_utc(since.as_secs()),
                    kind: if meta.is_dir() { "directory-modified" } else { "file-modified" }.into(),
                    path: relative.clone(),
                    detail: format!("size {}", meta.len()),
                });
            }
        }
        if meta.is_file() {
            if let Ok(accessed) = meta.accessed() {
                if let Ok(since) = accessed.duration_since(std::time::UNIX_EPOCH) {
                    out.push(TimelineEvent {
                        timestamp: since.as_secs(),
                        timestamp_utc: format_utc(since.as_secs()),
                        kind: "file-accessed".into(),
                        path: relative.clone(),
                        detail: String::new(),
                    });
                }
            }
        }
        if meta.is_dir() {
            collect_timeline(root, &path, depth + 1, out)?;
        }
    }
    Ok(())
}

#[derive(Clone, Debug)]
pub struct EvidenceItem {
    pub original: String,
    pub bundled: String,
    pub size: u64,
    pub sha256_before: String,
    pub sha256_after: String,
    pub preserved: bool,
}

/// Copies selected files into an evidence bundle, verifying that the copy is
/// bit-identical to the source and recording both hashes.
pub fn export_evidence(
    files: &[PathBuf],
    bundle_dir: &Path,
    case_id: &str,
) -> Result<Vec<EvidenceItem>, String> {
    fs::create_dir_all(bundle_dir).map_err(|e| e.to_string())?;
    let mut items = Vec::new();
    for file in files {
        let before = sha256_file(file).map_err(|e| e.to_string())?;
        let name = file
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_else(|| "evidence.bin".into());
        let safe = crate::util::sanitize_name(&name);
        let target = crate::util::unique_path(bundle_dir, &safe);
        // Copy through a stream so a partial copy is detectable by hash.
        fs::copy(file, &target).map_err(|e| format!("copy {}: {e}", file.display()))?;
        let after = sha256_file(&target).map_err(|e| e.to_string())?;
        let preserved = before == after;
        items.push(EvidenceItem {
            original: file.to_string_lossy().to_string(),
            bundled: target.to_string_lossy().to_string(),
            size: fs::metadata(file).map(|m| m.len()).unwrap_or(0),
            sha256_before: before,
            sha256_after: after,
            preserved,
        });
    }
    let custody = Json::obj(vec![
        ("caseId", Json::from(case_id)),
        ("tool", Json::from(format!("DATARESCUE {}", crate::VERSION))),
        ("method", Json::from("read-only copy with SHA-256 verification before and after")),
        ("createdUtc", Json::from(format_utc(crate::util::now_secs()))),
        ("acquisitionMode", Json::from("logical file copy (no device imaging in this operation)")),
        (
            "items",
            Json::arr(items.iter().map(|i| {
                Json::obj(vec![
                    ("original", Json::from(i.original.as_str())),
                    ("bundled", Json::from(i.bundled.as_str())),
                    ("size", Json::Uint(i.size)),
                    ("sha256Before", Json::from(i.sha256_before.as_str())),
                    ("sha256After", Json::from(i.sha256_after.as_str())),
                    ("verified", Json::Bool(i.preserved)),
                ])
            })),
        ),
    ]);
    crate::store::write_json_file(&bundle_dir.join("chain-of-custody.json"), &custody)
        .map_err(|e| e.to_string())?;
    Ok(items)
}

pub fn timeline_to_json(events: &[TimelineEvent]) -> Json {
    Json::arr(events.iter().map(|e| {
        Json::obj(vec![
            ("timestamp", Json::Uint(e.timestamp)),
            ("utc", Json::from(e.timestamp_utc.as_str())),
            ("kind", Json::from(e.kind.as_str())),
            ("path", Json::from(e.path.as_str())),
            ("detail", Json::from(e.detail.as_str())),
        ])
    }))
}
