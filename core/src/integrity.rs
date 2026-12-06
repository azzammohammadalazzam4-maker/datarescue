//! ENGINE 07 — File Integrity.
//!
//! Manifests, drift detection, duplicate discovery and scheduled-check plans.
//! Hashing is SHA-256 over full file content.

use crate::hash::sha256_file;
use crate::json::Json;
use crate::util::now_secs;
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Clone, Debug)]
pub struct Entry {
    pub path: String,
    pub size: u64,
    pub sha256: String,
    pub modified_utc: String,
}

#[derive(Clone, Debug)]
pub struct Manifest {
    pub root: String,
    pub created_utc: String,
    pub entries: Vec<Entry>,
}

impl Manifest {
    pub fn to_json(&self) -> Json {
        Json::obj(vec![
            ("kind", Json::from("datarescue-integrity-manifest")),
            ("version", Json::Uint(1)),
            ("root", Json::from(self.root.as_str())),
            ("createdUtc", Json::from(self.created_utc.as_str())),
            (
                "entries",
                Json::arr(self.entries.iter().map(|e| {
                    Json::obj(vec![
                        ("path", Json::from(e.path.as_str())),
                        ("size", Json::Uint(e.size)),
                        ("sha256", Json::from(e.sha256.as_str())),
                        ("modifiedUtc", Json::from(e.modified_utc.as_str())),
                    ])
                })),
            ),
        ])
    }

    pub fn from_json(doc: &Json) -> Option<Manifest> {
        let entries = doc.get("entries")?.as_arr()?;
        let mut out = Vec::new();
        for entry in entries {
            out.push(Entry {
                path: entry.get("path").and_then(|v| v.as_str())?.to_string(),
                size: entry.get("size").and_then(|v| v.as_u64()).unwrap_or(0),
                sha256: entry.get("sha256").and_then(|v| v.as_str())?.to_string(),
                modified_utc: entry
                    .get("modifiedUtc")
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .to_string(),
            });
        }
        Some(Manifest {
            root: doc.get("root").and_then(|v| v.as_str()).unwrap_or("").to_string(),
            created_utc: doc
                .get("createdUtc")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string(),
            entries: out,
        })
    }
}

pub fn create_manifest(root: &Path, max_depth: usize) -> Result<Manifest, String> {
    let mut entries = Vec::new();
    collect(root, root, 0, max_depth, &mut entries)?;
    entries.sort_by(|a, b| a.path.cmp(&b.path));
    Ok(Manifest {
        root: root.to_string_lossy().to_string(),
        created_utc: crate::util::format_utc(now_secs()),
        entries,
    })
}

fn collect(
    root: &Path,
    current: &Path,
    depth: usize,
    max_depth: usize,
    out: &mut Vec<Entry>,
) -> Result<(), String> {
    if depth > max_depth {
        return Ok(());
    }
    let read = fs::read_dir(current).map_err(|e| format!("read {}: {e}", current.display()))?;
    for item in read {
        let item = item.map_err(|e| e.to_string())?;
        let path = item.path();
        let meta = item.metadata().map_err(|e| e.to_string())?;
        if meta.is_dir() {
            collect(root, &path, depth + 1, max_depth, out)?;
        } else if meta.is_file() {
            let relative = path
                .strip_prefix(root)
                .unwrap_or(&path)
                .to_string_lossy()
                .replace('\\', "/");
            let sha = sha256_file(&path).map_err(|e| e.to_string())?;
            let modified_utc = meta
                .modified()
                .ok()
                .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                .map(|d| crate::util::format_utc(d.as_secs()))
                .unwrap_or_default();
            out.push(Entry {
                path: relative,
                size: meta.len(),
                sha256: sha,
                modified_utc,
            });
        }
    }
    Ok(())
}

pub fn save_manifest(manifest: &Manifest, path: &Path) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    fs::write(path, manifest.to_json().pretty()).map_err(|e| e.to_string())
}

pub fn load_manifest(path: &Path) -> Result<Manifest, String> {
    let raw = fs::read_to_string(path).map_err(|e| format!("read {}: {e}", path.display()))?;
    let doc = crate::json::parse(&raw).map_err(|e| format!("parse {}: {e}", path.display()))?;
    Manifest::from_json(&doc).ok_or_else(|| "manifest is missing required fields".to_string())
}

#[derive(Clone, Debug, Default)]
pub struct DriftReport {
    pub verified: usize,
    pub modified: Vec<Entry>,
    pub missing: Vec<Entry>,
    pub added: Vec<Entry>,
    pub checked: usize,
}

impl DriftReport {
    pub fn is_clean(&self) -> bool {
        self.modified.is_empty() && self.missing.is_empty() && self.added.is_empty()
    }

    pub fn to_json(&self) -> Json {
        Json::obj(vec![
            ("checked", Json::Uint(self.checked as u64)),
            ("verified", Json::Uint(self.verified as u64)),
            ("modified", Json::Uint(self.modified.len() as u64)),
            ("missing", Json::Uint(self.missing.len() as u64)),
            ("added", Json::Uint(self.added.len() as u64)),
            (
                "details",
                Json::arr(
                    self.modified
                        .iter()
                        .map(|e| Json::obj(vec![
                            ("change", Json::from("modified")),
                            ("path", Json::from(e.path.as_str())),
                            ("sha256", Json::from(e.sha256.as_str())),
                        ]))
                        .chain(self.missing.iter().map(|e| {
                            Json::obj(vec![
                                ("change", Json::from("missing")),
                                ("path", Json::from(e.path.as_str())),
                            ])
                        }))
                        .chain(self.added.iter().map(|e| {
                            Json::obj(vec![
                                ("change", Json::from("added")),
                                ("path", Json::from(e.path.as_str())),
                            ])
                        })),
                ),
            ),
        ])
    }
}

/// Re-hashes every manifested file and reports drift.
pub fn verify_manifest(manifest: &Manifest) -> Result<DriftReport, String> {
    let root = PathBuf::from(&manifest.root);
    let mut report = DriftReport::default();
    let known: BTreeMap<&str, &Entry> =
        manifest.entries.iter().map(|e| (e.path.as_str(), e)).collect();
    for entry in &manifest.entries {
        report.checked += 1;
        let path = root.join(&entry.path);
        if !path.exists() {
            report.missing.push(entry.clone());
            continue;
        }
        let sha = sha256_file(&path).map_err(|e| e.to_string())?;
        if sha == entry.sha256 {
            report.verified += 1;
        } else {
            report.modified.push(Entry {
                sha256: sha,
                ..entry.clone()
            });
        }
    }
    // Added files.
    let current = create_manifest(&root, 64)?;
    for entry in current.entries {
        if !known.contains_key(entry.path.as_str()) {
            report.added.push(entry);
        }
    }
    Ok(report)
}

#[derive(Clone, Debug)]
pub struct DuplicateGroup {
    pub sha256: String,
    pub size: u64,
    pub paths: Vec<String>,
    pub wasted_bytes: u64,
}

pub fn find_duplicates(root: &Path) -> Result<Vec<DuplicateGroup>, String> {
    let manifest = create_manifest(root, 64)?;
    let mut groups: BTreeMap<String, Vec<&Entry>> = BTreeMap::new();
    for entry in &manifest.entries {
        if entry.size > 0 {
            groups.entry(entry.sha256.clone()).or_default().push(entry);
        }
    }
    let mut out = Vec::new();
    for (sha, entries) in groups {
        if entries.len() > 1 {
            out.push(DuplicateGroup {
                sha256: sha,
                size: entries[0].size,
                paths: entries.iter().map(|e| e.path.clone()).collect(),
                wasted_bytes: entries[0].size * (entries.len() as u64 - 1),
            });
        }
    }
    out.sort_by(|a, b| b.wasted_bytes.cmp(&a.wasted_bytes));
    Ok(out)
}

/// Emits a scheduler definition the user can install themselves. DATARESCUE
/// does not silently register background jobs.
pub fn schedule_plan(manifest_path: &Path, cadence_hours: u32, exe: &str) -> Json {
    let args = format!(
        "integrity verify --manifest \"{}\"",
        manifest_path.to_string_lossy()
    );
    Json::obj(vec![
        (
            "windows",
            Json::obj(vec![
                ("tool", Json::from("schtasks")),
                (
                    "command",
                    Json::from(format!(
                        "schtasks /Create /SC HOURLY /MO {} /TN \"DATARESCUE Integrity Check\" /TR \"{exe} {args}\"",
                        cadence_hours.max(1)
                    )),
                ),
                (
                    "note",
                    Json::from("run from an elevated shell; DATARESCUE never registers tasks without this explicit command"),
                ),
            ]),
        ),
        (
            "linux",
            Json::obj(vec![
                ("tool", Json::from("cron")),
                (
                    "command",
                    Json::from(format!(
                        "0 */{} * * * {exe} {args}",
                        cadence_hours.max(1)
                    )),
                ),
            ]),
        ),
    ])
}
