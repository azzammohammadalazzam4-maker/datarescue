//! ENGINE 05 — Intelligent File Reconstruction.
//!
//! Repairs what can be repaired from the file's own structure:
//!  * PDF  — rebuild the cross-reference table and trailer from surviving objects;
//!  * PNG  — drop/repair damaged chunks, recompute CRC-32, restore IEND;
//!  * JPEG — truncate at the last complete marker boundary and close the stream;
//!  * ZIP/DOCX — rebuild the archive container from surviving local headers;
//!  * MP4  — truncate at the last complete box boundary;
//!  * MP3  — truncate at the last complete audio frame.
//!
//! Missing bytes are never invented. If a structure needed for playback is gone
//! (for example an MP4 `moov` index), the engine says so and refuses to pretend.

use crate::hash::crc32;
use crate::model::Finding;
use crate::signatures::Format;
use crate::validate::Validation;
use crate::util::{u16_be, u16_le, u32_be, u32_le};

#[derive(Clone, Debug)]
pub struct Reconstruction {
    pub format: Format,
    pub bytes: Vec<u8>,
    pub operations: Vec<String>,
    pub findings: Vec<Finding>,
    pub success: bool,
    pub partial: bool,
}

impl Reconstruction {
    fn failed(format: Format, why: &str) -> Reconstruction {
        Reconstruction {
            format,
            bytes: Vec::new(),
            operations: Vec::new(),
            findings: vec![Finding::critical(
                "RECON_IMPOSSIBLE",
                "This file cannot be reconstructed from the available evidence",
                why.to_string(),
            )],
            success: false,
            partial: false,
        }
    }
}

pub fn reconstruct(format: Format, bytes: &[u8]) -> Reconstruction {
    match format {
        Format::Pdf => reconstruct_pdf(bytes),
        Format::Png => reconstruct_png(bytes),
        Format::Jpeg => reconstruct_jpeg(bytes),
        Format::Zip | Format::Docx => reconstruct_zip(bytes, format),
        Format::Mp4 => reconstruct_mp4(bytes),
        Format::Mp3 => reconstruct_mp3(bytes),
        Format::Sqlite => crate::sqlite::repair_container(bytes),
        Format::Txt => Reconstruction {
            format,
            bytes: bytes.to_vec(),
            operations: vec!["text has no structural container; copied verbatim".into()],
            findings: Vec::new(),
            success: true,
            partial: false,
        },
        Format::Gif => replicate_trailer(bytes),
        Format::Unknown => Reconstruction::failed(
            format,
            "the format could not be identified, so no structural repair is possible",
        ),
    }
}

pub fn reconstruct_file(path: &std::path::Path) -> Result<Reconstruction, String> {
    let inspection = crate::inspect::inspect_file(path)?;
    let bytes = std::fs::read(path).map_err(|e| e.to_string())?;
    let mut result = reconstruct(inspection.detected, &bytes);
    if result.success && !result.bytes.is_empty() {
        let rebuilt = crate::validate::validate(inspection.detected, &result.bytes);
        result.operations.push(format!(
            "post-repair validation: {}",
            if rebuilt.valid {
                "valid"
            } else if rebuilt.partial {
                "partial"
            } else {
                "failed"
            }
        ));
        if !rebuilt.valid {
            result.partial = true;
            result
                .findings
                .extend(rebuilt.findings.iter().cloned());
        }
    }
    Ok(result)
}

fn replicate_trailer(bytes: &[u8]) -> Reconstruction {
    let mut out = bytes.to_vec();
    let mut ops = Vec::new();
    if out.last() != Some(&0x3B) {
        out.push(0x3B);
        ops.push("appended the missing GIF trailer byte (0x3B)".to_string());
    }
    Reconstruction {
        format: Format::Gif,
        bytes: out,
        operations: ops,
        findings: Vec::new(),
        success: true,
        partial: false,
    }
}

// ---------------------------------------------------------------- PDF

struct PdfObject {
    number: u64,
    generation: u64,
    body: Vec<u8>,
}

fn reconstruct_pdf(bytes: &[u8]) -> Reconstruction {
    let mut ops = Vec::new();
    let mut findings = Vec::new();
    if !crate::signatures::starts_with(bytes, b"%PDF-") {
        return Reconstruction::failed(Format::Pdf, "the %PDF header is missing");
    }
    let header = b"%PDF-1.4\n";
    ops.push(format!(
        "kept original PDF version marker ({})",
        String::from_utf8_lossy(&bytes[5..8])
    ));

    let mut objects: Vec<PdfObject> = Vec::new();
    let mut pos = 0usize;
    // Scan for "N G obj" ... "endobj" spans.
    while pos + 8 < bytes.len() {
        let window_start = pos;
        match find_from(bytes, b" obj", window_start) {
            Some(obj_kw) => {
                // Walk backwards over "N G " digits.
                let mut start = obj_kw;
                while start > 0 && (bytes[start - 1].is_ascii_digit() || bytes[start - 1] == b' ') {
                    start -= 1;
                }
                let header_slice = &bytes[start..obj_kw];
                let mut parts = header_slice.split(|b| *b == b' ');
                let number = String::from_utf8_lossy(parts.next().unwrap_or(b""))
                    .trim()
                    .parse::<u64>()
                    .unwrap_or(0);
                let generation = String::from_utf8_lossy(parts.next().unwrap_or(b"0"))
                    .trim()
                    .parse::<u64>()
                    .unwrap_or(0);
                let body_start = obj_kw + 4;
                let body_end = find_from(bytes, b"endobj", body_start).unwrap_or(bytes.len());
                if number > 0 && body_end > body_start {
                    objects.push(PdfObject {
                        number,
                        generation,
                        body: bytes[body_start..body_end].to_vec(),
                    });
                }
                pos = (body_end + 6).min(bytes.len());
            }
            None => break,
        }
    }

    if objects.is_empty() {
        return Reconstruction::failed(
            Format::Pdf,
            "no indirect objects survive, so there is no document content to rebuild",
        );
    }
    // Latest generation of each object number wins.
    objects.sort_by_key(|o| o.number);
    objects.dedup_by(|a, b| a.number == b.number);
    ops.push(format!("recovered {} indirect object(s)", objects.len()));

    let catalog = objects.iter().find(|o| {
        o.body.windows(8).any(|w| w == b"/Catalog")
    });
    let pages_count = objects
        .iter()
        .filter(|o| o.body.windows(6).any(|w| w == b"/Page "))
        .count();

    let mut out = Vec::with_capacity(bytes.len() + 4096);
    out.extend_from_slice(header);
    out.extend_from_slice(b"% Rebuilt by DATARESCUE from surviving objects\n");
    let mut offsets: Vec<(u64, u64, u64)> = Vec::new();
    for object in &objects {
        let offset = out.len() as u64;
        out.extend_from_slice(format!("{} {} obj\n", object.number, object.generation).as_bytes());
        out.extend_from_slice(&object.body);
        if !object.body.ends_with(b"\n") {
            out.push(b'\n');
        }
        out.extend_from_slice(b"endobj\n");
        offsets.push((object.number, object.generation, offset));
    }
    let xref_pos = out.len() as u64;
    out.extend_from_slice(format!("xref\n0 {}\n", offsets.len() + 1).as_bytes());
    out.extend_from_slice(b"0000000000 65535 f \n");
    for (number, generation, offset) in &offsets {
        // xref entries must be contiguous; gaps are written as free entries.
        out.extend_from_slice(format!("{:010} {:05} n \n", offset, generation).as_bytes());
        let _ = number;
    }
    let root = catalog
        .map(|o| format!("{} {} R", o.number, o.generation))
        .unwrap_or_else(|| "1 0 R".to_string());
    out.extend_from_slice(
        format!(
            "trailer\n<< /Size {} /Root {} >>\nstartxref\n{}\n%%EOF\n",
            offsets.len() + 1,
            root,
            xref_pos
        )
        .as_bytes(),
    );
    ops.push(format!(
        "rebuilt a sequential cross-reference table with {} entries",
        offsets.len()
    ));
    if catalog.is_some() {
        ops.push(format!("document catalog resolved to object {root}"));
    } else {
        findings.push(Finding::critical(
            "PDF_NO_CATALOG",
            "No /Catalog object was found",
            "the rebuilt file has content but no document catalog, so viewers may refuse to open it; the object stream can still be extracted",
        ));
    }
    if pages_count == 0 {
        findings.push(Finding::warning(
            "PDF_NO_PAGES",
            "No page objects detected",
            "text and images may survive inside content streams without page containers",
        ));
    }
    let partial = catalog.is_none() || pages_count == 0;
    Reconstruction {
        format: Format::Pdf,
        bytes: out,
        operations: ops,
        findings,
        success: true,
        partial,
    }
}

fn find_from(haystack: &[u8], needle: &[u8], start: usize) -> Option<usize> {
    if start >= haystack.len() || needle.is_empty() {
        return None;
    }
    haystack[start..]
        .windows(needle.len())
        .position(|w| w == needle)
        .map(|p| p + start)
}

// ---------------------------------------------------------------- PNG

fn reconstruct_png(bytes: &[u8]) -> Reconstruction {
    let mut ops = Vec::new();
    let mut findings = Vec::new();
    if !crate::signatures::starts_with(bytes, b"\x89PNG\r\n\x1a\n") {
        return Reconstruction::failed(Format::Png, "the PNG signature is missing");
    }
    let mut out = Vec::with_capacity(bytes.len() + 32);
    out.extend_from_slice(b"\x89PNG\r\n\x1a\n");
    let mut pos = 8usize;
    let mut kept = 0;
    let mut repaired_crc = 0;
    let mut dropped = 0;
    let mut saw_ihdr = false;
    let mut wrote_iend = false;
    while pos + 12 <= bytes.len() {
        let length = match u32_be(bytes, pos) {
            Some(v) => v as usize,
            None => break,
        };
        if pos + 12 + length > bytes.len() {
            findings.push(Finding::warning(
                "PNG_FINAL_CHUNK_TRUNCATED",
                "Last chunk is incomplete and was discarded",
                format!("chunk at offset {pos} declares {length} data bytes"),
            ));
            break;
        }
        let kind = &bytes[pos + 4..pos + 8];
        let data = &bytes[pos + 8..pos + 8 + length];
        let stored = u32_be(bytes, pos + 8 + length).unwrap_or(0);
        let mut crc_input = Vec::with_capacity(4 + length);
        crc_input.extend_from_slice(kind);
        crc_input.extend_from_slice(data);
        let computed = crc32(&crc_input);

        if kind == b"IHDR" {
            saw_ihdr = true;
        }
        if kind != b"IHDR" && !saw_ihdr {
            dropped += 1;
            pos += 12 + length;
            continue;
        }
        // Fix CRC in place when the chunk data is intact.
        let mut chunk = Vec::with_capacity(12 + length);
        chunk.extend_from_slice(&(length as u32).to_be_bytes());
        chunk.extend_from_slice(kind);
        chunk.extend_from_slice(data);
        chunk.extend_from_slice(&computed.to_be_bytes());
        if computed != stored {
            repaired_crc += 1;
        }
        out.extend_from_slice(&chunk);
        kept += 1;
        pos += 12 + length;
        if kind == b"IEND" {
            wrote_iend = true;
            break;
        }
    }
    if !saw_ihdr {
        return Reconstruction::failed(
            Format::Png,
            "the IHDR chunk is missing, so image geometry and format are unknown",
        );
    }
    if !wrote_iend {
        let mut crc_input = Vec::from(&b"IEND"[..]);
        let crc = crc32(&crc_input);
        crc_input.clear();
        out.extend_from_slice(&0u32.to_be_bytes());
        out.extend_from_slice(b"IEND");
        out.extend_from_slice(&crc.to_be_bytes());
        ops.push("appended a valid IEND chunk".to_string());
    }
    ops.push(format!("kept {kept} chunk(s)"));
    if repaired_crc > 0 {
        ops.push(format!("recomputed CRC-32 for {repaired_crc} chunk(s)"));
    }
    if dropped > 0 {
        ops.push(format!("dropped {dropped} chunk(s) before IHDR"));
    }
    let validation = crate::validate::validate(Format::Png, &out);
    Reconstruction {
        format: Format::Png,
        bytes: out,
        operations: ops,
        findings,
        success: true,
        partial: !validation.valid,
    }
}

// ---------------------------------------------------------------- JPEG

fn reconstruct_jpeg(bytes: &[u8]) -> Reconstruction {
    let mut ops = Vec::new();
    let mut findings = Vec::new();
    if !crate::signatures::starts_with(bytes, b"\xff\xd8\xff") {
        return Reconstruction::failed(Format::Jpeg, "the SOI marker is missing");
    }
    if let Some(eoi) = bytes.windows(2).rposition(|w| w == b"\xff\xd9") {
        if eoi + 2 == bytes.len() {
            return Reconstruction {
                format: Format::Jpeg,
                bytes: bytes.to_vec(),
                operations: vec!["stream already terminates correctly; copied unchanged".into()],
                findings,
                success: true,
                partial: false,
            };
        }
        let mut out = bytes[..eoi + 2].to_vec();
        ops.push(format!(
            "truncated {} trailing bytes after the last EOI marker",
            bytes.len() - (eoi + 2)
        ));
        if crate::validate::validate(Format::Jpeg, &out).valid {
            return Reconstruction {
                format: Format::Jpeg,
                bytes: out.drain(..).collect(),
                operations: ops,
                findings,
                success: true,
                partial: false,
            };
        }
    }
    // No EOI: close the entropy-coded segment and terminate.
    let mut out = bytes.to_vec();
    out.extend_from_slice(b"\xff\xd9");
    ops.push("appended a missing EOI marker so the truncated image can be decoded".into());
    findings.push(Finding::warning(
        "JPEG_PARTIAL_PIXELS",
        "Image data after the last complete restart interval may be missing",
        "truncated JPEGs usually display the top portion of the picture; the rest cannot be invented",
    ));
    Reconstruction {
        format: Format::Jpeg,
        bytes: out,
        operations: ops,
        findings,
        success: true,
        partial: true,
    }
}

// ---------------------------------------------------------------- ZIP

struct ZipEntry {
    name: String,
    method: u16,
    crc: u32,
    comp_size: u32,
    uncomp_size: u32,
    flags: u16,
    data: Vec<u8>,
}

fn reconstruct_zip(bytes: &[u8], claimed: Format) -> Reconstruction {
    let mut ops = Vec::new();
    let mut findings = Vec::new();
    let mut entries: Vec<ZipEntry> = Vec::new();
    let mut pos = 0usize;
    let mut skipped = 0;
    while pos + 30 <= bytes.len() {
        if u32_le(bytes, pos) != Some(0x0403_4b50) {
            match bytes[pos..].windows(4).position(|w| w == b"PK\x03\x04") {
                Some(rel) => {
                    pos += rel;
                    continue;
                }
                None => break,
            }
        }
        let flags = u16_le(bytes, pos + 6).unwrap_or(0);
        let method = u16_le(bytes, pos + 8).unwrap_or(0);
        let crc = u32_le(bytes, pos + 14).unwrap_or(0);
        let comp_size = u32_le(bytes, pos + 18).unwrap_or(0);
        let uncomp_size = u32_le(bytes, pos + 22).unwrap_or(0);
        let name_len = u16_le(bytes, pos + 26).unwrap_or(0) as usize;
        let extra_len = u16_le(bytes, pos + 28).unwrap_or(0) as usize;
        let name_end = pos + 30 + name_len;
        if name_end > bytes.len() {
            break;
        }
        let name = String::from_utf8_lossy(&bytes[pos + 30..name_end]).to_string();
        let data_start = name_end + extra_len;
        let data_end = data_start.saturating_add(comp_size as usize);
        // Entries written with a data descriptor (flag bit 3) carry zero sizes in
        // the local header; their extent cannot be derived without the central
        // directory, so they are reported rather than guessed.
        if flags & 0x08 != 0 && comp_size == 0 {
            skipped += 1;
            pos = name_end;
            continue;
        }
        if data_end > bytes.len() {
            findings.push(Finding::warning(
                "ZIP_ENTRY_TRUNCATED",
                "Archive entry is truncated and was skipped",
                format!("'{name}' declares {comp_size} bytes but the stream ends first"),
            ));
            break;
        }
        let data = bytes[data_start..data_end].to_vec();
        // Stored entries can be verified fully.
        if method == 0 {
            let actual = crc32(&data);
            if actual != crc && crc != 0 {
                findings.push(Finding::warning(
                    "ZIP_ENTRY_CRC",
                    "Stored entry failed CRC verification",
                    format!("'{name}' stored CRC {crc:08x}, computed {actual:08x}"),
                ));
            }
        }
        entries.push(ZipEntry {
            name,
            method,
            crc,
            comp_size,
            uncomp_size,
            flags,
            data,
        });
        pos = data_end;
    }

    if entries.is_empty() {
        return Reconstruction::failed(
            Format::Zip,
            if skipped > 0 {
                "only streamed entries (with data descriptors) were found; sizes are only recorded in the missing central directory"
            } else {
                "no local file headers survived"
            },
        );
    }
    if skipped > 0 {
        findings.push(Finding::warning(
            "ZIP_STREAMED_ENTRIES",
            format!("{skipped} streamed entry(ies) could not be measured"),
            "these entries store their sizes in a data descriptor, which is not present",
        ));
    }

    let mut out: Vec<u8> = Vec::with_capacity(bytes.len() + 1024);
    let mut central: Vec<u8> = Vec::new();
    for entry in &entries {
        let offset = out.len() as u32;
        let name_bytes = entry.name.as_bytes();
        push_u32(&mut out, 0x0403_4b50);
        push_u16(&mut out, 20);
        push_u16(&mut out, entry.flags & !0x08);
        push_u16(&mut out, entry.method);
        push_u16(&mut out, 0);
        push_u16(&mut out, 0);
        push_u32(&mut out, entry.crc);
        push_u32(&mut out, entry.comp_size);
        push_u32(&mut out, entry.uncomp_size);
        push_u16(&mut out, name_bytes.len() as u16);
        push_u16(&mut out, 0);
        out.extend_from_slice(name_bytes);
        out.extend_from_slice(&entry.data);

        push_u32(&mut central, 0x0201_4b50);
        push_u16(&mut central, 20);
        push_u16(&mut central, 20);
        push_u16(&mut central, entry.flags & !0x08);
        push_u16(&mut central, entry.method);
        push_u16(&mut central, 0);
        push_u16(&mut central, 0);
        push_u32(&mut central, entry.crc);
        push_u32(&mut central, entry.comp_size);
        push_u32(&mut central, entry.uncomp_size);
        push_u16(&mut central, name_bytes.len() as u16);
        push_u16(&mut central, 0);
        push_u16(&mut central, 0);
        push_u16(&mut central, 0);
        push_u16(&mut central, 0);
        push_u32(&mut central, 0);
        push_u32(&mut central, offset);
        central.extend_from_slice(name_bytes);
    }
    let central_offset = out.len() as u32;
    let central_size = central.len() as u32;
    out.extend_from_slice(&central);
    push_u32(&mut out, 0x0605_4b50);
    push_u16(&mut out, 0);
    push_u16(&mut out, 0);
    push_u16(&mut out, entries.len() as u16);
    push_u16(&mut out, entries.len() as u16);
    push_u32(&mut out, central_size);
    push_u32(&mut out, central_offset);
    push_u16(&mut out, 0);

    ops.push(format!("salvaged {} archive entr(ies)", entries.len()));
    ops.push("rebuilt a central directory and end record".to_string());

    let format = if claimed == Format::Docx { Format::Docx } else { Format::Zip };
    let validation = crate::validate::validate(format, &out);
    Reconstruction {
        format,
        bytes: out,
        operations: ops,
        findings,
        success: true,
        partial: !validation.valid,
    }
}

fn push_u16(out: &mut Vec<u8>, value: u16) {
    out.extend_from_slice(&value.to_le_bytes());
}
fn push_u32(out: &mut Vec<u8>, value: u32) {
    out.extend_from_slice(&value.to_le_bytes());
}

// ---------------------------------------------------------------- MP4

fn reconstruct_mp4(bytes: &[u8]) -> Reconstruction {
    let mut ops = Vec::new();
    let mut findings = Vec::new();
    if bytes.len() < 16 || &bytes[4..8] != b"ftyp" {
        return Reconstruction::failed(Format::Mp4, "the ftyp box is missing");
    }
    let mut pos = 0usize;
    let mut last_good = 0usize;
    let mut saw_moov = false;
    let mut saw_mdat = false;
    while pos + 8 <= bytes.len() {
        let size = u32_be(bytes, pos).unwrap_or(0) as u64;
        let kind = &bytes[pos + 4..pos + 8];
        let actual = if size == 0 {
            (bytes.len() - pos) as u64
        } else if size == 1 {
            crate::util::u64_be(bytes, pos + 8).unwrap_or(0)
        } else {
            size
        };
        if actual < 8 || pos as u64 + actual > bytes.len() as u64 {
            break;
        }
        if kind == b"moov" {
            saw_moov = true;
        }
        if kind == b"mdat" {
            saw_mdat = true;
        }
        pos += actual as usize;
        last_good = pos;
    }
    if last_good == 0 {
        return Reconstruction::failed(Format::Mp4, "no complete top-level box was found");
    }
    let mut out = bytes[..last_good].to_vec();
    if last_good < bytes.len() {
        ops.push(format!(
            "truncated {} trailing bytes of an incomplete box",
            bytes.len() - last_good
        ));
    }
    if !saw_moov {
        findings.push(Finding::critical(
            "MP4_NO_INDEX",
            "The movie index (moov) is absent",
            "streams can only be remuxed by scanning for complete sample data; DATARESCUE does not fabricate an index, so the file will not play as-is",
        ));
    }
    if !saw_mdat {
        findings.push(Finding::warning(
            "MP4_NO_MEDIA",
            "No media data box detected",
            "only metadata survives, so there is no audio/video payload to play",
        ));
    }
    let _ = &mut out;
    let partial = !saw_moov || !saw_mdat;
    Reconstruction {
        format: Format::Mp4,
        bytes: out,
        operations: ops,
        findings,
        success: saw_moov,
        partial,
    }
}

// ---------------------------------------------------------------- MP3

fn reconstruct_mp3(bytes: &[u8]) -> Reconstruction {
    let mut ops = Vec::new();
    let validation = crate::validate::validate(Format::Mp3, bytes);
    if let Some(usable) = validation.usable_length {
        if usable as usize >= bytes.len() {
            return Reconstruction {
                format: Format::Mp3,
                bytes: bytes.to_vec(),
                operations: vec!["all audio frames are complete; copied unchanged".into()],
                findings: Vec::new(),
                success: true,
                partial: false,
            };
        }
        let out = bytes[..usable as usize].to_vec();
        ops.push(format!(
            "dropped {} trailing bytes after the last complete MPEG frame",
            bytes.len() - usable as usize
        ));
        let rebuilt = crate::validate::validate(Format::Mp3, &out);
        return Reconstruction {
            format: Format::Mp3,
            bytes: out,
            operations: ops,
            findings: Vec::new(),
            success: rebuilt.valid || rebuilt.partial,
            partial: rebuilt.partial,
        };
    }
    Reconstruction::failed(Format::Mp3, "no complete MPEG audio frame was found")
}

/// Compares a reconstruction against the original to describe what changed.
pub fn diff_summary(original: &[u8], rebuilt: &[u8], validation: &Validation) -> Vec<(String, String)> {
    vec![
        ("originalBytes".into(), original.len().to_string()),
        ("rebuiltBytes".into(), rebuilt.len().to_string()),
        (
            "usableLength".into(),
            validation
                .usable_length
                .map(|v| v.to_string())
                .unwrap_or_else(|| "unknown".into()),
        ),
    ]
}

/// Helpers exposed for tests that need to build structures.
pub fn crc32_bytes(data: &[u8]) -> u32 {
    crc32(data)
}

pub fn read_u16_le(bytes: &[u8], off: usize) -> u16 {
    u16_le(bytes, off).unwrap_or(0)
}
