//! Safety layer.
//!
//! Non-negotiable rules encoded here:
//!  * analysis is read-only;
//!  * recovery never writes into the analysed source;
//!  * relocated file names cannot escape the destination directory;
//!  * every mutating operation is recorded in an append-only audit log;
//!  * untrusted parsers run under explicit resource limits.

use crate::json::Json;
use crate::util::now_secs;
use std::fs::{self, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Copy)]
pub struct Limits {
    pub max_file_bytes: u64,
    pub max_candidates: usize,
    pub max_record_bytes: usize,
    pub max_depth: usize,
}

impl Default for Limits {
    fn default() -> Self {
        Limits {
            max_file_bytes: 512 * 1024 * 1024,
            max_candidates: 10_000,
            max_record_bytes: 4 * 1024 * 1024,
            max_depth: 32,
        }
    }
}

/// Verifies that `destination` is a distinct location from `source`.
pub fn ensure_separate_destination(source: &Path, destination: &Path) -> Result<(), String> {
    let src = fs::canonicalize(source).map_err(|e| format!("cannot resolve source {}: {e}", source.display()))?;
    if !destination.exists() {
        fs::create_dir_all(destination)
            .map_err(|e| format!("cannot create destination {}: {e}", destination.display()))?;
    }
    let dst = fs::canonicalize(destination)
        .map_err(|e| format!("cannot resolve destination {}: {e}", destination.display()))?;
    if src == dst {
        return Err("refusing to write: destination is the analysed source".to_string());
    }
    if dst.starts_with(&src) {
        return Err(format!(
            "refusing to write inside the analysed source ({} is within {})",
            dst.display(),
            src.display()
        ));
    }
    Ok(())
}

/// Resolves `name` inside `dir` and rejects any path traversal or absolute path.
pub fn safe_join(dir: &Path, name: &str) -> Result<PathBuf, String> {
    if name.is_empty() {
        return Err("empty file name".into());
    }
    if name.len() > 4096 {
        return Err("file name too long".into());
    }
    if name.contains('\0') {
        return Err(format!("NUL byte in file name: {name:?}"));
    }
    // A drive or NTFS stream prefix ("C:", "file:stream") can escape or retarget
    // the write, so it is rejected before anything is resolved.
    if name.contains(':') {
        return Err(format!("drive or stream prefix rejected: {name}"));
    }
    // Windows accepts both '/' and '\' as separators, so the name is validated
    // against both regardless of the host the check runs on. Splitting only on
    // the host separator would let "..\\..\\boot.ini" through on Unix hosts.
    if name.starts_with('/') || name.starts_with('\\') {
        return Err(format!("absolute path rejected: {name}"));
    }
    for part in name.split(['/', '\\']) {
        if part.is_empty() || part == "." || part == ".." {
            return Err(format!("path traversal rejected: {name}"));
        }
    }
    Ok(dir.join(crate::util::sanitize_name(name)))
}

/// Opens a file read-only; every analysis path in the platform goes through it.
pub fn open_read_only(path: &Path) -> io::Result<fs::File> {
    OpenOptions::new().read(true).open(path)
}

pub fn ensure_dir(path: &Path) -> io::Result<()> {
    fs::create_dir_all(path)
}

pub fn create_temp_dir(prefix: &str) -> io::Result<PathBuf> {
    let base = std::env::temp_dir().join(format!("datarescue-{}-{}", prefix, std::process::id()));
    fs::create_dir_all(&base)?;
    Ok(base)
}

/// Append-only audit trail (JSON Lines). Each entry is self-describing so a
/// report can be reconstructed even if the UI state is lost.
pub struct AuditLog {
    path: PathBuf,
}

impl AuditLog {
    pub fn new(path: impl Into<PathBuf>) -> AuditLog {
        AuditLog { path: path.into() }
    }

    pub fn default_path() -> PathBuf {
        crate::store::data_root().join("audit").join("audit.jsonl")
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    pub fn record(&self, action: &str, mut fields: Vec<(&str, Json)>) -> io::Result<()> {
        if let Some(parent) = self.path.parent() {
            fs::create_dir_all(parent)?;
        }
        fields.insert(0, ("action", Json::Str(action.to_string())));
        fields.insert(0, ("ts", Json::Uint(now_secs())));
        let mut line = Json::obj(fields).compact();
        line.push('\n');
        let mut file = OpenOptions::new()
            .create(true)
            .append(true)
            .open(&self.path)?;
        file.write_all(line.as_bytes())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Read;

    #[test]
    fn rejects_traversal_and_absolute_paths() {
        let base = Path::new("/tmp/dr");
        assert!(safe_join(base, "../escape.txt").is_err());
        assert!(safe_join(base, "/abs.txt").is_err());
        assert!(safe_join(base, "ok/../../no.txt").is_err());
        assert!(safe_join(base, "fine.txt").is_ok());
    }

    #[test]
    fn refuses_destination_equal_to_source() {
        let dir = std::env::temp_dir().join(format!("dr-guard-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let file = dir.join("a.bin");
        fs::write(&file, b"x").unwrap();
        assert!(ensure_separate_destination(&file, &file).is_err());
        let dest = dir.join("out");
        fs::create_dir_all(&dest).unwrap();
        assert!(ensure_separate_destination(&file, &dest).is_ok());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn audit_appends_json_lines() {
        let dir = std::env::temp_dir().join(format!("dr-audit-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let log = AuditLog::new(dir.join("audit.jsonl"));
        log.record("test", vec![("k", Json::from("v"))]).unwrap();
        log.record("test2", vec![]).unwrap();
        let mut text = String::new();
        fs::File::open(log.path())
            .unwrap()
            .read_to_string(&mut text)
            .unwrap();
        assert_eq!(text.lines().count(), 2);
        assert!(text.contains("\"action\":\"test\""));
        let _ = fs::remove_dir_all(&dir);
    }
}
