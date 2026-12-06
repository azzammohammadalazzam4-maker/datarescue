//! Small shared utilities: byte formatting, UTC timestamps without a date
//! library, safe path helpers and byte-order readers.

use std::fs::File;
use std::io::{self, Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

pub fn human_bytes(bytes: u64) -> String {
    const UNITS: [&str; 6] = ["B", "KiB", "MiB", "GiB", "TiB", "PiB"];
    let mut value = bytes as f64;
    let mut unit = 0;
    while value >= 1024.0 && unit < UNITS.len() - 1 {
        value /= 1024.0;
        unit += 1;
    }
    if unit == 0 {
        format!("{} B", bytes)
    } else {
        format!("{:.2} {}", value, UNITS[unit])
    }
}

pub fn now_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

/// Converts a Unix timestamp into `YYYY-MM-DDTHH:MM:SSZ` (civil date algorithm
/// by Howard Hinnant; no external date crate).
pub fn format_utc(secs: u64) -> String {
    let days = (secs / 86_400) as i64;
    let rem = secs % 86_400;
    let (hour, minute, second) = (rem / 3600, (rem % 3600) / 60, rem % 60);
    let (y, m, d) = civil_from_days(days);
    format!(
        "{:04}-{:02}-{:02}T{:02}:{:02}:{:02}Z",
        y, m, d, hour, minute, second
    )
}

pub fn civil_from_days(days_since_epoch: i64) -> (i64, u32, u32) {
    let z = days_since_epoch + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    (if m <= 2 { y + 1 } else { y }, m, d)
}

/// Reads exactly `len` bytes at `offset`, tolerating short reads at EOF.
pub fn read_at(file: &mut File, offset: u64, len: usize) -> io::Result<Vec<u8>> {
    file.seek(SeekFrom::Start(offset))?;
    let mut buf = vec![0u8; len];
    let mut filled = 0;
    while filled < len {
        let n = file.read(&mut buf[filled..])?;
        if n == 0 {
            break;
        }
        filled += n;
    }
    buf.truncate(filled);
    Ok(buf)
}

pub fn file_len(path: &Path) -> io::Result<u64> {
    Ok(std::fs::metadata(path)?.len())
}

pub fn extension_of(path: &Path) -> String {
    path.extension()
        .map(|e| e.to_string_lossy().to_lowercase())
        .unwrap_or_default()
}

/// Strips directory components and characters that are unsafe or ambiguous on
/// Windows, macOS and Linux. Recovered data may carry attacker-controlled names.
pub fn sanitize_name(raw: &str) -> String {
    let base = raw
        .rsplit(['/', '\\'])
        .next()
        .unwrap_or("recovered")
        .trim();
    let mut out = String::with_capacity(base.len());
    for ch in base.chars() {
        let bad = matches!(
            ch,
            '<' | '>' | ':' | '"' | '|' | '?' | '*' | '\0' | '\u{1}'..='\u{1f}'
        );
        if bad {
            out.push('_');
        } else {
            out.push(ch);
        }
    }
    let out = out.trim_matches(['.', ' ']).to_string();
    let stem = out.split('.').next().unwrap_or("");
    let reserved = [
        "CON", "PRN", "AUX", "NUL", "COM1", "COM2", "COM3", "COM4", "LPT1", "LPT2", "LPT3",
    ];
    let mut out = if reserved.iter().any(|r| r.eq_ignore_ascii_case(stem)) {
        format!("_{}", out)
    } else {
        out
    };
    if out.is_empty() {
        out = "recovered".to_string();
    }
    if out.chars().count() > 180 {
        out = out.chars().take(180).collect();
    }
    out
}

/// Returns a non-colliding path by appending `-1`, `-2`, ... before the extension.
pub fn unique_path(dir: &Path, name: &str) -> PathBuf {
    let mut candidate = dir.join(name);
    if !candidate.exists() {
        return candidate;
    }
    let path = PathBuf::from(name);
    let stem = path
        .file_stem()
        .map(|s| s.to_string_lossy().to_string())
        .unwrap_or_else(|| "recovered".into());
    let ext = path.extension().map(|e| e.to_string_lossy().to_string());
    for idx in 1..100_000 {
        let name = match &ext {
            Some(ext) => format!("{}-{}.{}", stem, idx, ext),
            None => format!("{}-{}", stem, idx),
        };
        candidate = dir.join(name);
        if !candidate.exists() {
            return candidate;
        }
    }
    candidate
}

pub fn u16_le(b: &[u8], off: usize) -> Option<u16> {
    b.get(off..off + 2)
        .map(|s| u16::from_le_bytes([s[0], s[1]]))
}

pub fn u32_le(b: &[u8], off: usize) -> Option<u32> {
    b.get(off..off + 4)
        .map(|s| u32::from_le_bytes([s[0], s[1], s[2], s[3]]))
}

pub fn u64_le(b: &[u8], off: usize) -> Option<u64> {
    b.get(off..off + 8).map(|s| {
        u64::from_le_bytes([s[0], s[1], s[2], s[3], s[4], s[5], s[6], s[7]])
    })
}

pub fn u16_be(b: &[u8], off: usize) -> Option<u16> {
    b.get(off..off + 2)
        .map(|s| u16::from_be_bytes([s[0], s[1]]))
}

pub fn u32_be(b: &[u8], off: usize) -> Option<u32> {
    b.get(off..off + 4)
        .map(|s| u32::from_be_bytes([s[0], s[1], s[2], s[3]]))
}

pub fn u64_be(b: &[u8], off: usize) -> Option<u64> {
    b.get(off..off + 8).map(|s| {
        u64::from_be_bytes([s[0], s[1], s[2], s[3], s[4], s[5], s[6], s[7]])
    })
}

/// Converts a UTF-16LE byte slice (with optional terminator) to a String.
pub fn utf16le_to_string(bytes: &[u8]) -> String {
    let mut units = Vec::with_capacity(bytes.len() / 2);
    let mut i = 0;
    while i + 1 < bytes.len() {
        let unit = u16::from_le_bytes([bytes[i], bytes[i + 1]]);
        if unit == 0 {
            break;
        }
        units.push(unit);
        i += 2;
    }
    String::from_utf16_lossy(&units)
}

/// Replaces invalid UTF-8 / control characters so a fragmented name is safe to print.
pub fn printable(raw: &[u8]) -> String {
    let mut out = String::new();
    for &b in raw {
        if b == 0 {
            break;
        }
        if b.is_ascii_graphic() || b == b' ' {
            out.push(b as char);
        } else if b >= 0x80 {
            out.push('.');
        }
    }
    out
}

/// Shannon entropy over a sample, used to distinguish compressed/encrypted data
/// from text when classifying carved fragments.
pub fn entropy(sample: &[u8]) -> f64 {
    if sample.is_empty() {
        return 0.0;
    }
    let mut counts = [0usize; 256];
    for &b in sample {
        counts[b as usize] += 1;
    }
    let len = sample.len() as f64;
    let mut h = 0.0;
    for c in counts.iter() {
        if *c > 0 {
            let p = *c as f64 / len;
            h -= p * p.log2();
        }
    }
    h
}

pub fn looks_like_text(sample: &[u8]) -> bool {
    if sample.is_empty() {
        return false;
    }
    let printable = sample
        .iter()
        .filter(|b| {
            **b == b'\n' || **b == b'\r' || **b == b'\t' || (**b >= 0x20 && **b < 0x7F)
        })
        .count();
    printable as f64 / sample.len() as f64 > 0.9
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats_known_timestamps() {
        assert_eq!(format_utc(0), "1970-01-01T00:00:00Z");
        assert_eq!(format_utc(1_700_000_000), "2023-11-14T22:13:20Z");
    }

    #[test]
    fn sanitizes_hostile_names() {
        assert_eq!(sanitize_name("../../etc/passwd"), "passwd");
        assert_eq!(sanitize_name("CON.txt"), "_CON.txt");
        assert_eq!(sanitize_name("a:b|c?.txt"), "a_b_c_.txt");
        assert!(!sanitize_name("   ").is_empty());
    }

    #[test]
    fn human_bytes_scales() {
        assert_eq!(human_bytes(512), "512 B");
        assert_eq!(human_bytes(1536), "1.50 KiB");
    }

    #[test]
    fn entropy_bounds() {
        assert!(entropy(&[0u8; 64]) < 0.01);
        let random: Vec<u8> = (0..=255u8).collect();
        assert!(entropy(&random) > 7.9);
    }
}
