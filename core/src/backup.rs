//! ENGINE 08 — Smart Backup.
//!
//! Local, incremental, versioned backups with integrity verification, restore
//! points and a retention policy that only runs when the user explicitly asks.
//!
//! Layout: `<root>/<label>/versions/vNNNN/manifest.json` plus
//! `<root>/<label>/versions/vNNNN/files/<relative path>` for changed files only.
//! A manifest records every file in the snapshot including inherited ones.

use crate::hash::sha256_file;
use crate::json::{self, Json};
use crate::util::{now_secs, sanitize_name};
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Clone, Debug)]
pub struct BackupEntry {
    pub path: String,
    pub size: u64,
    pub sha256: String,
    /// Version that physically stores this file's content.
    pub stored_in: Option<String>,
    pub modified_utc: String,
}

#[derive(Clone, Debug)]
pub struct Snapshot {
    pub version: String,
    pub created_utc: u64,
    pub source: String,
    pub entries: Vec<BackupEntry>,
    pub notes: Vec<String>,
}

impl Snapshot {
    pub fn to_json(&self) -> Json {
        Json::obj(vec![
            ("kind", Json::from("datarescue-backup-snapshot")),
            ("version", Json::from(self.version.as_str())),
            ("createdUtc", Json::from(crate::util::format_utc(self.created_utc))),
            ("source", Json::from(self.source.as_str())),
            ("notes", Json::str_list(self.notes.clone())),
            (
                "entries",
                Json::arr(self.entries.iter().map(|e| {
                    Json::obj(vec![
                        ("path", Json::from(e.path.as_str())),
                        ("size", Json::Uint(e.size)),
                        ("sha256", Json::from(e.sha256.as_str())),
                        ("storedIn", Json::from(e.stored_in.clone())),
                        ("modifiedUtc", Json::from(e.modified_utc.as_str())),
                    ])
                })),
            ),
        ])
    }

    pub fn from_json(doc: &Json) -> Option<Snapshot> {
        let mut entries = Vec::new();
        for entry in doc.get("entries")?.as_arr()? {
            entries.push(BackupEntry {
                path: entry.get("path").and_then(|v| v.as_str())?.to_string(),
                size: entry.get("size").and_then(|v| v.as_u64()).unwrap_or(0),
                sha256: entry.get("sha256").and_then(|v| v.as_str())?.to_string(),
                stored_in: entry
                    .get("storedIn")
                    .and_then(|v| v.as_str())
                    .map(|s| s.to_string()),
                modified_utc: entry
                    .get("modifiedUtc")
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .to_string(),
            });
        }
        Some(Snapshot {
            version: doc.get("version").and_then(|v| v.as_str())?.to_string(),
            created_utc: doc
                .get("createdUtc")
                .and_then(|v| v.as_str())
                .and_then(parse_utc)
                .unwrap_or(0),
            source: doc.get("source").and_then(|v| v.as_str()).unwrap_or("").to_string(),
            entries,
            notes: doc
                .get("notes")
                .and_then(|v| v.as_arr())
                .map(|items| {
                    items
                        .iter()
                        .filter_map(|v| v.as_str().map(|s| s.to_string()))
                        .collect()
                })
                .unwrap_or_default(),
        })
    }
}

fn parse_utc(text: &str) -> Option<u64> {
    // Accept the platform's own format and ignore anything else.
    let bytes = text.as_bytes();
    if bytes.len() < 20 {
        return None;
    }
    let year: i64 = text[0..4].parse().ok()?;
    let month: i64 = text[5..7].parse().ok()?;
    let day: i64 = text[8..10].parse().ok()?;
    let hour: u64 = text[11..13].parse().ok()?;
    let minute: u64 = text[14..16].parse().ok()?;
    let second: u64 = text[17..19].parse().ok()?;
    let days = days_from_civil(year, month as u32, day as u32);
    Some((days as u64) * 86_400 + hour * 3600 + minute * 60 + second)
}

fn days_from_civil(y: i64, m: u32, d: u32) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = y - era * 400;
    let mp = if m > 2 { m - 3 } else { m + 9 } as i64;
    let doy = (153 * mp + 2) / 5 + d as i64 - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

pub struct BackupEngine {
    pub root: PathBuf,
}

impl BackupEngine {
    pub fn new(root: impl Into<PathBuf>) -> BackupEngine {
        BackupEngine { root: root.into() }
    }

    fn label_dir(&self, label: &str) -> PathBuf {
        self.root.join(sanitize_name(label))
    }

    pub fn versions(&self, label: &str) -> Result<Vec<Snapshot>, String> {
        let dir = self.label_dir(label).join("versions");
        let mut out = Vec::new();
        let read = match fs::read_dir(&dir) {
            Ok(r) => r,
            Err(_) => return Ok(out),
        };
        let mut names: Vec<String> = read
            .filter_map(|e| e.ok())
            .filter(|e| e.path().is_dir())
            .map(|e| e.file_name().to_string_lossy().to_string())
            .collect();
        names.sort();
        for name in names {
            let manifest = dir.join(&name).join("manifest.json");
            if let Ok(raw) = fs::read_to_string(&manifest) {
                if let Ok(doc) = json::parse(&raw) {
                    if let Some(snapshot) = Snapshot::from_json(&doc) {
                        out.push(snapshot);
                    }
                }
            }
        }
        Ok(out)
    }

    /// Creates a new snapshot. `label` groups a backup set (for example a drive).
    pub fn backup(&self, source: &Path, label: &str) -> Result<Snapshot, String> {
        if !source.exists() {
            return Err(format!("source does not exist: {}", source.display()));
        }
        let existing = self.versions(label)?;
        let previous = existing.last().cloned();
        let version = format!("v{:04}", existing.len() + 1);
        let version_dir = self.label_dir(label).join("versions").join(&version);
        fs::create_dir_all(version_dir.join("files")).map_err(|e| e.to_string())?;

        let mut files = Vec::new();
        walk(source, source, 0, &mut files)?;
        let mut entries = Vec::new();
        let mut notes = Vec::new();
        let mut copied = 0u64;
        let mut reused = 0u64;

        for file in files {
            let relative = file
                .strip_prefix(source)
                .map_err(|e| e.to_string())?
                .to_string_lossy()
                .replace('\\', "/");
            let meta = fs::metadata(&file).map_err(|e| e.to_string())?;
            let sha = sha256_file(&file).map_err(|e| e.to_string())?;
            let modified_utc = meta
                .modified()
                .ok()
                .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                .map(|d| crate::util::format_utc(d.as_secs()))
                .unwrap_or_default();

            let prior = previous
                .as_ref()
                .and_then(|snap| snap.entries.iter().find(|e| e.path == relative));
            let unchanged = prior.map(|p| p.sha256 == sha).unwrap_or(false);
            let (stored_in, size) = if unchanged {
                reused += 1;
                (prior.and_then(|p| p.stored_in.clone()), meta.len())
            } else {
                let target = version_dir.join("files").join(&relative);
                if let Some(parent) = target.parent() {
                    fs::create_dir_all(parent).map_err(|e| e.to_string())?;
                }
                fs::copy(&file, &target).map_err(|e| {
                    format!("copy {} -> {}: {e}", file.display(), target.display())
                })?;
                let copied_hash = sha256_file(&target).map_err(|e| e.to_string())?;
                if copied_hash != sha {
                    return Err(format!(
                        "backup integrity failure: {} hashed {sha} at source but {copied_hash} after copy",
                        relative
                    ));
                }
                copied += 1;
                (Some(version.clone()), meta.len())
            };

            entries.push(BackupEntry {
                path: relative,
                size,
                sha256: sha,
                stored_in,
                modified_utc,
            });
        }

        notes.push(format!("{copied} file(s) copied, {reused} unchanged file(s) referenced"));
        if previous.is_none() {
            notes.push("this is the first snapshot for this label (full backup)".into());
        }
        let snapshot = Snapshot {
            version: version.clone(),
            created_utc: now_secs(),
            source: source.to_string_lossy().to_string(),
            entries,
            notes,
        };
        fs::write(
            version_dir.join("manifest.json"),
            snapshot.to_json().pretty(),
        )
        .map_err(|e| e.to_string())?;
        Ok(snapshot)
    }

    fn content_path(&self, label: &str, version: &str, relative: &str) -> PathBuf {
        self.label_dir(label)
            .join("versions")
            .join(version)
            .join("files")
            .join(relative)
    }

    /// Re-hashes every stored object referenced by a snapshot.
    pub fn verify(&self, label: &str, version: Option<&str>) -> Result<(usize, Vec<String>), String> {
        let snapshots = self.versions(label)?;
        let snapshot = match version {
            Some(v) => snapshots
                .iter()
                .find(|s| s.version == v)
                .ok_or_else(|| format!("version {v} not found"))?,
            None => snapshots
                .last()
                .ok_or_else(|| "no snapshots exist for this label".to_string())?,
        };
        let mut ok = 0;
        let mut problems = Vec::new();
        for entry in &snapshot.entries {
            let stored = match &entry.stored_in {
                Some(v) => v,
                None => continue,
            };
            let path = self.content_path(label, stored, &entry.path);
            if !path.exists() {
                problems.push(format!("missing backup object: {} ({})", entry.path, stored));
                continue;
            }
            match sha256_file(&path) {
                Ok(sha) if sha == entry.sha256 => ok += 1,
                Ok(sha) => problems.push(format!(
                    "hash mismatch for {}: manifest {} vs stored {}",
                    entry.path, entry.sha256, sha
                )),
                Err(e) => problems.push(format!("cannot hash {}: {e}", path.display())),
            }
        }
        Ok((ok, problems))
    }

    /// Restores a snapshot into `destination`, verifying every written file.
    pub fn restore(
        &self,
        label: &str,
        version: Option<&str>,
        destination: &Path,
    ) -> Result<(usize, Vec<String>), String> {
        let snapshots = self.versions(label)?;
        let target = match version {
            Some(v) => snapshots
                .iter()
                .find(|s| s.version == v)
                .ok_or_else(|| format!("version {v} not found"))?,
            None => snapshots
                .last()
                .ok_or_else(|| "no snapshots exist for this label".to_string())?,
        };
        crate::security::ensure_dir(destination).map_err(|e| e.to_string())?;
        let mut restored = 0;
        let mut problems = Vec::new();
        for entry in &target.entries {
            let stored = match &entry.stored_in {
                Some(v) => v,
                None => continue,
            };
            let source = self.content_path(label, stored, &entry.path);
            let out = crate::security::safe_join(destination, &entry.path)?;
            if let Some(parent) = out.parent() {
                fs::create_dir_all(parent).map_err(|e| e.to_string())?;
            }
            fs::copy(&source, &out).map_err(|e| {
                format!("restore {}: {e}", entry.path)
            })?;
            let sha = sha256_file(&out).map_err(|e| e.to_string())?;
            if sha != entry.sha256 {
                problems.push(format!("restored {} does not match the recorded hash", entry.path));
            } else {
                restored += 1;
            }
        }
        Ok((restored, problems))
    }

    /// Applies a retention policy: keeps the newest `keep` versions and folds
    /// still-referenced objects from deleted versions into the oldest survivor.
    /// Never runs implicitly; the CLI requires `--execute`.
    pub fn prune(&self, label: &str, keep: usize) -> Result<Vec<String>, String> {
        let mut snapshots = self.versions(label)?;
        if snapshots.len() <= keep {
            return Ok(vec![format!(
                "nothing to prune: {} version(s) present, policy keeps {keep}",
                snapshots.len()
            )]);
        }
        let mut log = Vec::new();
        let survivor_index = snapshots.len() - keep;
        let survivor_version = snapshots[survivor_index].version.clone();
        // Consolidate objects referenced by survivors but stored in doomed versions.
        let doomed: Vec<String> = snapshots[..survivor_index]
            .iter()
            .map(|s| s.version.clone())
            .collect();
        for snapshot in snapshots[survivor_index..].iter_mut() {
            for entry in snapshot.entries.iter_mut() {
                if let Some(stored) = entry.stored_in.clone() {
                    if doomed.contains(&stored) {
                        let source = self.content_path(label, &stored, &entry.path);
                        let target = self.content_path(label, &survivor_version, &entry.path);
                        if let Some(parent) = target.parent() {
                            fs::create_dir_all(parent).map_err(|e| e.to_string())?;
                        }
                        if source.exists() {
                            fs::copy(&source, &target).map_err(|e| e.to_string())?;
                            entry.stored_in = Some(survivor_version.clone());
                            log.push(format!(
                                "moved {} object for {} into {}",
                                stored, entry.path, survivor_version
                            ));
                        }
                    }
                }
            }
            fs::write(
                self.label_dir(label)
                    .join("versions")
                    .join(&snapshot.version)
                    .join("manifest.json"),
                snapshot.to_json().pretty(),
            )
            .map_err(|e| e.to_string())?;
        }
        for version in &doomed {
            let dir = self.label_dir(label).join("versions").join(version);
            fs::remove_dir_all(&dir).map_err(|e| e.to_string())?;
            log.push(format!("removed version {version}"));
        }
        Ok(log)
    }
}

fn walk(root: &Path, current: &Path, depth: usize, out: &mut Vec<PathBuf>) -> Result<(), String> {
    if depth > 64 {
        return Ok(());
    }
    let read = fs::read_dir(current).map_err(|e| format!("read {}: {e}", current.display()))?;
    for item in read {
        let item = item.map_err(|e| e.to_string())?;
        let path = item.path();
        let meta = item.metadata().map_err(|e| e.to_string())?;
        if meta.is_dir() {
            walk(root, &path, depth + 1, out)?;
        } else if meta.is_file() {
            let _ = root;
            out.push(path);
        }
    }
    Ok(())
}
