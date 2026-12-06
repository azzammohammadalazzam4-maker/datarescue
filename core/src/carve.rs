//! ENGINE 03 — Deleted File Recovery, signature carving path.
//!
//! Scans a source (image file or device) for format signatures at any offset,
//! measures the true extent of each candidate from its internal structure, and
//! records the evidence used. Nothing is trusted from file names.

use crate::model::Candidate;
use crate::signatures::{Format, MAGICS};
use crate::util::read_at;
use std::fs::File;
use std::io::Read;
use std::path::Path;

pub struct CarveOptions {
    pub formats: Vec<Format>,
    pub include_text: bool,
    pub limit: usize,
    pub start: u64,
    pub end: Option<u64>,
    pub max_candidate_bytes: u64,
}

impl Default for CarveOptions {
    fn default() -> Self {
        CarveOptions {
            formats: vec![
                Format::Pdf,
                Format::Png,
                Format::Jpeg,
                Format::Zip,
                Format::Docx,
                Format::Mp4,
                Format::Mp3,
                Format::Sqlite,
            ],
            include_text: false,
            limit: 2000,
            start: 0,
            end: None,
            max_candidate_bytes: 96 * 1024 * 1024,
        }
    }
}

pub fn carve(
    source: &Path,
    options: &CarveOptions,
    progress: &mut dyn FnMut(u64, u64),
) -> Result<Vec<Candidate>, String> {
    let mut file = crate::security::open_read_only(source).map_err(|e| e.to_string())?;
    let total = std::fs::metadata(source).map_err(|e| e.to_string())?.len();
    let start = options.start.min(total);
    let end = options.end.unwrap_or(total).min(total);
    if end <= start {
        return Ok(Vec::new());
    }
    let mut hits: Vec<(u64, Format)> = Vec::new();
    let overlap = 64;
    let chunk_size: u64 = 8 * 1024 * 1024;
    let mut position = start;
    let mut scanning = Vec::new();
    let mut scanned_total: u64 = 0;

    // Streaming scan with a small overlap so signatures on chunk boundaries are
    // not missed. Only `hits` is retained, so memory stays bounded.
    while position < end {
        let want = chunk_size.min(end - position) as usize;
        match read_at(&mut file, position, want) {
            Ok(chunk) if !chunk.is_empty() => {
                scanning.extend_from_slice(&chunk);
                let base = position.saturating_sub(scanning.len() as u64 - chunk.len() as u64);
                scan_buffer(&scanning, base, options, &mut hits);
                scanned_total += chunk.len() as u64;
                progress(scanned_total, end - start);
                // Keep the tail for overlap.
                if scanning.len() > overlap {
                    let keep_from = scanning.len() - overlap;
                    scanning.drain(..keep_from);
                }
                position += chunk.len() as u64;
            }
            _ => break,
        }
    }

    // Deduplicate by offset+format and drop candidates that overlap a stronger
    // one at the same position.
    hits.sort_by_key(|(offset, _)| *offset);
    hits.dedup();
    let mut candidates = Vec::new();
    let mut last_offset = u64::MAX;
    for (offset, format) in hits {
        if candidates.len() >= options.limit {
            break;
        }
        if offset == last_offset {
            continue;
        }
        last_offset = offset;
        if let Some(candidate) = measure_candidate(&mut file, offset, format, source, options) {
            candidates.push(candidate);
        }
    }
    Ok(candidates)
}

fn scan_buffer(buf: &[u8], base: u64, options: &CarveOptions, hits: &mut Vec<(u64, Format)>) {
    for magic in MAGICS {
        if !options.formats.contains(&magic.format) {
            continue;
        }
        let pattern = magic.bytes;
        if buf.len() < pattern.len() + magic.relative_offset {
            continue;
        }
        let mut index = 0usize;
        while index + pattern.len() + magic.relative_offset <= buf.len() {
            if &buf[index..index + pattern.len()] == pattern {
                // For MP4 the signature sits 4 bytes into the box.
                let hit_offset = index.saturating_sub(magic.relative_offset);
                hits.push((base + hit_offset as u64, magic.format));
                index += pattern.len();
            } else {
                index += 1;
            }
        }
    }
    if options.include_text {
        // Text carving is intentionally conservative and opt-in: a run of at
        // least 512 printable bytes flanked by binary data.
        let mut run_start: Option<usize> = None;
        for (i, &b) in buf.iter().enumerate() {
            let printable = b == b'\n' || b == b'\r' || b == b'\t' || (0x20..0x7F).contains(&b);
            if printable {
                if run_start.is_none() {
                    run_start = Some(i);
                }
            } else if let Some(s) = run_start.take() {
                if i - s >= 512 {
                    hits.push((base + s as u64, Format::Txt));
                }
            }
        }
    }
}

fn measure_candidate(
    file: &mut File,
    offset: u64,
    format: Format,
    source: &Path,
    options: &CarveOptions,
) -> Option<Candidate> {
    let available = std::fs::metadata(source).ok()?.len().saturating_sub(offset);
    let want = available.min(options.max_candidate_bytes) as usize;
    if want < 16 {
        return None;
    }
    let mut buf = vec![0u8; want];
    file.seek_from(offset);
    let mut filled = 0;
    while filled < want {
        match file.read(&mut buf[filled..]) {
            Ok(0) => break,
            Ok(n) => filled += n,
            Err(_) => break,
        }
    }
    buf.truncate(filled);
    if buf.len() < 16 {
        return None;
    }

    // Reject candidates whose header does not actually match the signature.
    let detected = crate::signatures::detect(&buf[..buf.len().min(8192)]);
    let acceptable = match (format, detected) {
        (a, b) if a == b => true,
        (Format::Zip, Format::Docx) | (Format::Docx, Format::Zip) => true,
        (Format::Mp4, _) => buf.len() >= 8 && &buf[4..8] == b"ftyp",
        _ => false,
    };
    if !acceptable {
        return None;
    }

    let validation = crate::validate::validate(if format == Format::Docx { Format::Zip } else { format }, &buf);
    let length = validation
        .usable_length
        .unwrap_or(buf.len() as u64)
        .min(buf.len() as u64);
    if length < 16 {
        return None;
    }
    // A signature match alone is not evidence of a recoverable file: the
    // structure must at least be partially interpretable, and MP3 needs several
    // consecutive valid frames so random 0xFF 0xE* bytes are not reported.
    if !(validation.valid || validation.partial) {
        return None;
    }
    // Partially valid candidates must carry at least one decoded structural fact
    // (dimensions, page count, object count...). Random bytes that happen to
    // contain a signature never produce these.
    if !validation.valid && validation.details.is_empty() {
        return None;
    }
    if format == Format::Jpeg
        && !validation.details.iter().any(|(k, _)| k == "width")
    {
        return None;
    }
    if format == Format::Mp3 {
        let frames = validation
            .details
            .iter()
            .find(|(k, _)| k == "completeFrames")
            .and_then(|(_, v)| v.parse::<u64>().ok())
            .unwrap_or(0);
        if frames < 3 {
            return None;
        }
    }
    // A candidate with no structural validity at all is reported but flagged.
    let mut confidence = if validation.valid {
        0.9
    } else if validation.partial {
        0.6
    } else {
        0.3
    };
    if format == Format::Txt {
        confidence = 0.4;
    }
    let mut notes = vec![format!(
        "signature for {} found at byte offset {}",
        format.name(),
        offset
    )];
    if !validation.valid {
        notes.push(format!(
            "structure check: {}",
            if validation.partial { "partial" } else { "failed" }
        ));
    }
    let extension = format.extension();
    Some(Candidate {
        id: format!("carve-{:x}-{}", offset, format.name()),
        name: format!("carved-{:08x}.{}", offset, extension),
        format: format.name().to_string(),
        offset,
        length,
        source: source.to_string_lossy().to_string(),
        method: "signature-carving".into(),
        confidence,
        notes,
        metadata: validation.details.clone().into_iter().collect(),
        valid: validation.valid,
    })
}

trait SeekExt {
    fn seek_from(&mut self, offset: u64);
}

impl SeekExt for File {
    fn seek_from(&mut self, offset: u64) {
        use std::io::Seek;
        let _ = self.seek(std::io::SeekFrom::Start(offset));
    }
}

/// Extracts a candidate's bytes into the destination directory.
pub fn extract(
    candidate: &Candidate,
    destination_dir: &Path,
) -> Result<(std::path::PathBuf, u64), String> {
    let source = Path::new(&candidate.source);
    let mut file = crate::security::open_read_only(source).map_err(|e| e.to_string())?;
    let bytes = read_at(&mut file, candidate.offset, candidate.length as usize).map_err(|e| e.to_string())?;
    if bytes.is_empty() {
        return Err(format!(
            "no data at offset {} in {}",
            candidate.offset,
            candidate.source
        ));
    }
    std::fs::create_dir_all(destination_dir).map_err(|e| e.to_string())?;
    let path = crate::util::unique_path(
        destination_dir,
        &crate::util::sanitize_name(&candidate.name),
    );
    std::fs::write(&path, &bytes).map_err(|e| format!("write {}: {e}", path.display()))?;
    Ok((path, bytes.len() as u64))
}
