//! Local, offline state: settings, scan/recovery history and audit trail.
//!
//! Deviation note: the brief suggests SQLite for application state. This build
//! uses append-only JSON Lines plus a small JSON settings file, because the
//! platform has zero third-party dependencies and must run on an unprivileged
//! machine with no install step. The data model is identical and the audit
//! trail stays machine-readable; see documentation/ARCHITECTURE.md.

use crate::json::{self, Json};
use crate::util::now_secs;
use std::fs::{self, OpenOptions};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};

pub fn data_root() -> PathBuf {
    if let Ok(custom) = std::env::var("DATARESCUE_HOME") {
        if !custom.is_empty() {
            return PathBuf::from(custom);
        }
    }
    #[cfg(windows)]
    {
        if let Ok(appdata) = std::env::var("APPDATA") {
            return PathBuf::from(appdata).join("DATARESCUE");
        }
    }
    let home = std::env::var("HOME").unwrap_or_else(|_| ".".to_string());
    PathBuf::from(home).join(".datarescue")
}

pub fn ensure_layout() -> io::Result<()> {
    let root = data_root();
    for sub in ["audit", "history", "scans", "reports", "backups", "workspace"] {
        fs::create_dir_all(root.join(sub))?;
    }
    Ok(())
}

#[derive(Clone, Debug)]
pub struct Settings {
    pub language: String,
    pub theme: String,
    pub default_destination: String,
    pub max_scan_bytes: u64,
    pub include_text_carving: bool,
    pub retention_days: u32,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            language: "ar".into(),
            theme: "dark".into(),
            default_destination: data_root()
                .join("workspace")
                .to_string_lossy()
                .to_string(),
            max_scan_bytes: 2 * 1024 * 1024 * 1024,
            include_text_carving: false,
            retention_days: 30,
        }
    }
}

impl Settings {
    pub fn path() -> PathBuf {
        data_root().join("settings.json")
    }

    pub fn load() -> Settings {
        let mut settings = Settings::default();
        let raw = match fs::read_to_string(Settings::path()) {
            Ok(v) => v,
            Err(_) => return settings,
        };
        let parsed = match json::parse(&raw) {
            Ok(v) => v,
            Err(_) => return settings,
        };
        if let Some(v) = parsed.get("language").and_then(|v| v.as_str()) {
            settings.language = v.to_string();
        }
        if let Some(v) = parsed.get("theme").and_then(|v| v.as_str()) {
            settings.theme = v.to_string();
        }
        if let Some(v) = parsed.get("defaultDestination").and_then(|v| v.as_str()) {
            settings.default_destination = v.to_string();
        }
        if let Some(v) = parsed.get("maxScanBytes").and_then(|v| v.as_u64()) {
            settings.max_scan_bytes = v;
        }
        if let Some(v) = parsed.get("includeTextCarving").and_then(|v| v.as_bool()) {
            settings.include_text_carving = v;
        }
        if let Some(v) = parsed.get("retentionDays").and_then(|v| v.as_u64()) {
            settings.retention_days = v as u32;
        }
        settings
    }

    pub fn save(&self) -> io::Result<()> {
        fs::create_dir_all(data_root())?;
        let doc = Json::obj(vec![
            ("language", Json::from(self.language.as_str())),
            ("theme", Json::from(self.theme.as_str())),
            (
                "defaultDestination",
                Json::from(self.default_destination.as_str()),
            ),
            ("maxScanBytes", Json::Uint(self.max_scan_bytes)),
            ("includeTextCarving", Json::Bool(self.include_text_carving)),
            ("retentionDays", Json::Uint(self.retention_days as u64)),
        ]);
        fs::write(Settings::path(), doc.pretty())
    }

    pub fn to_json(&self) -> Json {
        Json::obj(vec![
            ("language", Json::from(self.language.as_str())),
            ("theme", Json::from(self.theme.as_str())),
            (
                "defaultDestination",
                Json::from(self.default_destination.as_str()),
            ),
            ("maxScanBytes", Json::Uint(self.max_scan_bytes)),
            ("includeTextCarving", Json::Bool(self.include_text_carving)),
            ("retentionDays", Json::Uint(self.retention_days as u64)),
            ("dataRoot", Json::from(data_root().to_string_lossy().to_string())),
        ])
    }
}

/// Appends a history entry to a named JSONL stream ("scans", "recoveries", ...).
pub fn append_history(stream: &str, entry: Json) -> io::Result<()> {
    let dir = data_root().join("history");
    fs::create_dir_all(&dir)?;
    let path = dir.join(format!("{}.jsonl", stream));
    let mut line = Json::Obj(vec![
        ("ts".to_string(), Json::Uint(now_secs())),
        ("entry".to_string(), entry),
    ]);
    let text = line.pretty();
    let mut file = OpenOptions::new().create(true).append(true).open(&path)?;
    // One JSON object per line (pretty is compacted for the line format).
    let single = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if let Json::Obj(pairs) = &mut line {
        let _ = pairs;
    }
    writeln!(file, "{}", single)?;
    Ok(())
}

pub fn read_history(stream: &str, limit: usize) -> Vec<Json> {
    let path = data_root().join("history").join(format!("{}.jsonl", stream));
    let raw = match fs::read_to_string(&path) {
        Ok(v) => v,
        Err(_) => return Vec::new(),
    };
    let mut out: Vec<Json> = raw
        .lines()
        .filter(|l| !l.trim().is_empty())
        .filter_map(|l| json::parse(l).ok())
        .collect();
    out.reverse();
    out.truncate(limit);
    out
}

pub fn read_all_history(stream: &str) -> Vec<Json> {
    read_history(stream, usize::MAX)
}

pub fn write_json_file(path: &Path, value: &Json) -> io::Result<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    fs::write(path, value.pretty())
}

pub fn read_json_file(path: &Path) -> Option<Json> {
    let mut raw = String::new();
    fs::File::open(path).ok()?.read_to_string(&mut raw).ok()?;
    json::parse(&raw).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_round_trip() {
        let dir = std::env::temp_dir().join(format!("dr-store-{}", std::process::id()));
        std::env::set_var("DATARESCUE_HOME", &dir);
        let mut settings = Settings::load();
        settings.include_text_carving = true;
        settings.retention_days = 7;
        settings.save().unwrap();
        let loaded = Settings::load();
        assert!(loaded.include_text_carving);
        assert_eq!(loaded.retention_days, 7);
        append_history("scans", Json::obj(vec![("kind", Json::from("test"))])).unwrap();
        let hist = read_history("scans", 10);
        assert_eq!(hist.len(), 1);
        let _ = fs::remove_dir_all(&dir);
        std::env::remove_var("DATARESCUE_HOME");
    }
}
