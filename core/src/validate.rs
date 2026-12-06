//! Per-format structural validation.
//!
//! These validators are the source of truth for "is this really a valid file of
//! this format?" — they are shared by file inspection, carving, reconstruction
//! and recovery verification. Extensions are never trusted.

use crate::hash::crc32;
use crate::model::Finding;
use crate::signatures::Format;
use crate::util::{u16_be, u16_le, u32_be, u32_le};

#[derive(Clone, Debug)]
pub struct Validation {
    pub format: Format,
    pub valid: bool,
    /// True when the structure is damaged but partially interpretable.
    pub partial: bool,
    pub findings: Vec<Finding>,
    pub details: Vec<(String, String)>,
    /// Longest prefix of the file that forms a structurally complete unit.
    pub usable_length: Option<u64>,
}

impl Validation {
    fn new(format: Format) -> Validation {
        Validation {
            format,
            valid: false,
            partial: false,
            findings: Vec::new(),
            details: Vec::new(),
            usable_length: None,
        }
    }

    fn detail(&mut self, key: &str, value: impl Into<String>) {
        self.details.push((key.to_string(), value.into()));
    }
}

pub fn validate(format: Format, bytes: &[u8]) -> Validation {
    match format {
        Format::Pdf => validate_pdf(bytes),
        Format::Png => validate_png(bytes),
        Format::Jpeg => validate_jpeg(bytes),
        Format::Zip | Format::Docx => validate_zip(bytes, format),
        Format::Mp4 => validate_mp4(bytes),
        Format::Mp3 => validate_mp3(bytes),
        Format::Sqlite => validate_sqlite(bytes),
        Format::Txt => validate_text(bytes),
        Format::Gif => validate_gif(bytes),
        Format::Unknown => {
            let mut v = Validation::new(Format::Unknown);
            v.findings
                .push(Finding::warning("FMT_UNKNOWN", "Unrecognised file structure", "no known signature matched the first bytes"));
            v
        }
    }
}

fn validate_pdf(bytes: &[u8]) -> Validation {
    let mut v = Validation::new(Format::Pdf);
    if !crate::signatures::starts_with(bytes, b"%PDF-") {
        v.findings.push(Finding::critical(
            "PDF_HEADER",
            "Missing %PDF header",
            "the stream does not begin with the PDF signature",
        ));
        return v;
    }
    v.detail("version", String::from_utf8_lossy(&bytes[5..8.min(bytes.len())]).to_string());
    let tail_start = bytes.len().saturating_sub(2048);
    let has_eof = bytes[tail_start..]
        .windows(5)
        .any(|w| w == b"%%EOF");
    let objects = bytes.windows(7).filter(|w| w.starts_with(b" obj")).count()
        + bytes.windows(4).filter(|w| w == b" obj").count();
    let has_xref = bytes.windows(4).any(|w| w == b"xref")
        || bytes.windows(5).any(|w| w == b"/XRef");
    let startxref = bytes
        .windows(9)
        .rposition(|w| w == b"startxref")
        .map(|pos| {
            let s = &bytes[pos + 9..bytes.len().min(pos + 40)];
            String::from_utf8_lossy(s).trim().to_string()
        });
    v.detail("objects", objects.to_string());
    v.detail("hasCrossReferenceTable", has_xref.to_string());
    if let Some(s) = &startxref {
        v.detail("startxref", s.clone());
    }
    if !has_eof {
        v.partial = true;
        v.findings.push(Finding::critical(
            "PDF_EOF",
            "Missing %%EOF marker",
            "the file ends before the end-of-file marker, which indicates truncation",
        ));
    }
    if !has_xref {
        v.partial = true;
        v.findings.push(Finding::warning(
            "PDF_XREF",
            "No cross-reference table detected",
            "downloads from interrupted writes often lose the trailing xref table",
        ));
    }
    if objects == 0 {
        v.findings.push(Finding::critical(
            "PDF_OBJECTS",
            "No indirect objects found",
            "a PDF without any object bodies contains no recoverable content",
        ));
        return v;
    }
    if has_eof && has_xref {
        v.valid = true;
    } else if objects > 0 {
        v.partial = true;
    }
    // Reconstruction can rebuild the trailer after the last complete object.
    // Trailing end-of-line bytes are part of the same structural boundary.
    let last_end = bytes.windows(5).rposition(|w| w == b"%%EOF").map(|p| {
        let mut end = p + 5;
        while end < bytes.len() && (bytes[end] == b'\n' || bytes[end] == b'\r') {
            end += 1;
        }
        end as u64
    });
    v.usable_length = last_end;
    v
}

fn validate_png(bytes: &[u8]) -> Validation {
    const SIG: &[u8] = b"\x89PNG\r\n\x1a\n";
    let mut v = Validation::new(Format::Png);
    if !crate::signatures::starts_with(bytes, SIG) {
        v.findings
            .push(Finding::critical("PNG_SIG", "Bad PNG signature", "first 8 bytes do not match"));
        return v;
    }
    let mut pos = 8usize;
    let mut chunks = 0;
    let mut bad_crc = 0;
    let mut saw_iend = false;
    let mut saw_ihdr = false;
    let mut width = 0u32;
    let mut height = 0u32;
    let mut last_good = 8u64;
    while pos + 12 <= bytes.len() {
        let length = match u32_be(bytes, pos) {
            Some(l) => l as usize,
            None => break,
        };
        if length > 64 * 1024 * 1024 || pos + 12 + length > bytes.len() {
            v.findings.push(Finding::warning(
                "PNG_TRUNCATED_CHUNK",
                "Chunk extends past end of file",
                format!("chunk at offset {pos} declares {length} bytes but the stream ends first"),
            ));
            break;
        }
        let kind = &bytes[pos + 4..pos + 8];
        let data = &bytes[pos + 8..pos + 8 + length];
        let stored = u32_be(bytes, pos + 8 + length).unwrap_or(0);
        let mut crc_input = Vec::with_capacity(4 + length);
        crc_input.extend_from_slice(kind);
        crc_input.extend_from_slice(data);
        if crc32(&crc_input) != stored {
            bad_crc += 1;
        }
        if kind == b"IHDR" && length >= 8 {
            width = u32_be(data, 0).unwrap_or(0);
            height = u32_be(data, 4).unwrap_or(0);
            saw_ihdr = true;
        }
        chunks += 1;
        pos += 12 + length;
        last_good = pos as u64;
        if kind == b"IEND" {
            saw_iend = true;
            break;
        }
    }
    v.detail("chunks", chunks.to_string());
    v.detail("width", width.to_string());
    v.detail("height", height.to_string());
    v.detail("chunksWithBadCrc", bad_crc.to_string());
    if !saw_ihdr {
        v.findings.push(Finding::critical("PNG_IHDR", "Missing IHDR", "no image header chunk was found"));
    }
    if !saw_iend {
        v.partial = true;
        v.findings.push(Finding::critical(
            "PNG_IEND",
            "Missing IEND chunk",
            "the image stream stops without an end marker (truncated download or interrupted copy)",
        ));
    }
    if bad_crc > 0 {
        v.partial = true;
        v.findings.push(Finding::warning(
            "PNG_CRC",
            format!("{bad_crc} chunk(s) failed CRC verification"),
            "chunk data does not match its stored CRC-32, meaning bit rot or a partial write",
        ));
    }
    if saw_ihdr && width > 0 && height > 0 {
        v.detail("pixels", format!("{}x{}", width, height));
    }
    v.usable_length = Some(last_good);
    if saw_ihdr && saw_iend && bad_crc == 0 {
        v.valid = true;
    } else if saw_ihdr {
        v.partial = true;
    }
    v
}

fn validate_jpeg(bytes: &[u8]) -> Validation {
    let mut v = Validation::new(Format::Jpeg);
    if !crate::signatures::starts_with(bytes, b"\xff\xd8\xff") {
        v.findings
            .push(Finding::critical("JPEG_SOI", "Missing SOI marker", "stream does not start with FFD8FF"));
        return v;
    }
    let mut pos = 2usize;
    let mut segments = 0;
    let mut saw_sos = false;
    let mut saw_eoi = false;
    let mut last_good = 2u64;
    while pos + 2 <= bytes.len() {
        if bytes[pos] != 0xFF {
            // Entropy-coded data: scan for the next marker boundary.
            match bytes[pos..].windows(2).position(|w| w[0] == 0xFF && w[1] != 0x00) {
                Some(rel) => {
                    pos += rel;
                    continue;
                }
                None => break,
            }
        }
        if pos + 2 > bytes.len() {
            break;
        }
        let marker = bytes[pos + 1];
        // Standalone markers carry no length field and may sit at end of file.
        if marker == 0xD9 {
            saw_eoi = true;
            last_good = (pos + 2) as u64;
            pos += 2;
            break;
        }
        if pos + 4 > bytes.len() {
            break;
        }
        if marker == 0xD9 {
            saw_eoi = true;
            last_good = (pos + 2) as u64;
            pos += 2;
            break;
        }
        if marker == 0xDA {
            saw_sos = true;
        }
        if (0xD0..=0xD8).contains(&marker) || marker == 0x01 || marker == 0xFF {
            pos += 2;
            continue;
        }
        let length = match u16_be(bytes, pos + 2) {
            Some(l) => l as usize,
            None => break,
        };
        if length < 2 || pos + 2 + length > bytes.len() {
            v.findings.push(Finding::warning(
                "JPEG_SEGMENT",
                "Segment length exceeds file size",
                format!("segment at {pos} declares {length} bytes"),
            ));
            break;
        }
        if (0xC0..=0xCF).contains(&marker) && marker != 0xC4 && marker != 0xC8 && marker != 0xCC {
            if length >= 7 {
                let height = u16_be(bytes, pos + 5).unwrap_or(0);
                let width = u16_be(bytes, pos + 7.min(pos + length)).unwrap_or(0);
                v.detail("width", width.to_string());
                v.detail("height", height.to_string());
            }
        }
        segments += 1;
        pos += 2 + length;
        last_good = pos as u64;
    }
    v.detail("segments", segments.to_string());
    if !saw_sos {
        v.findings.push(Finding::warning(
            "JPEG_SOS",
            "No scan data found",
            "the image never reached a start-of-scan segment, so only headers are present",
        ));
    }
    if !saw_eoi {
        v.partial = true;
        v.findings.push(Finding::critical(
            "JPEG_EOI",
            "Missing EOI marker",
            "the file ends inside image data; the picture is truncated but a prefix is usually viewable",
        ));
    }
    v.usable_length = Some(last_good);
    if saw_sos && saw_eoi {
        v.valid = true;
    } else if saw_sos {
        v.partial = true;
    }
    v
}

fn validate_gif(bytes: &[u8]) -> Validation {
    let mut v = Validation::new(Format::Gif);
    if bytes.len() < 13 {
        v.findings.push(Finding::critical("GIF_SHORT", "File shorter than the GIF header", "13 header bytes required"));
        return v;
    }
    v.detail("version", String::from_utf8_lossy(&bytes[3..6]).to_string());
    let width = u16_le(bytes, 6).unwrap_or(0);
    let height = u16_le(bytes, 8).unwrap_or(0);
    v.detail("width", width.to_string());
    v.detail("height", height.to_string());
    let has_trailer = bytes.last() == Some(&0x3B);
    if !has_trailer {
        v.partial = true;
        v.findings.push(Finding::warning(
            "GIF_TRAILER",
            "Missing trailer byte",
            "stream does not end with 0x3B, so it is likely truncated",
        ));
    }
    v.valid = has_trailer && width > 0 && height > 0;
    v
}

fn validate_zip(bytes: &[u8], claimed: Format) -> Validation {
    let mut v = Validation::new(claimed);
    if !crate::signatures::starts_with(bytes, b"PK\x03\x04") && !crate::signatures::starts_with(bytes, b"PK\x05\x06") {
        v.findings.push(Finding::critical("ZIP_SIG", "Not a ZIP container", "missing PK signature"));
        return v;
    }
    // Locate End Of Central Directory record.
    let mut eocd_pos = None;
    let search_start = bytes.len().saturating_sub(66 * 1024);
    let mut i = bytes.len().saturating_sub(22);
    loop {
        if i < search_start {
            break;
        }
        if u32_le(bytes, i) == Some(0x0605_4b50) {
            eocd_pos = Some(i);
            break;
        }
        if i == 0 {
            break;
        }
        i -= 1;
    }
    let mut entries: Vec<String> = Vec::new();
    let mut corrupt_entries = 0;
    let mut pos = 0usize;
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
        let name_len = u16_le(bytes, pos + 26).unwrap_or(0) as usize;
        let extra_len = u16_le(bytes, pos + 28).unwrap_or(0) as usize;
        let comp_size = u32_le(bytes, pos + 18).unwrap_or(0) as usize;
        let name_end = pos + 30 + name_len;
        if name_end > bytes.len() {
            break;
        }
        let name = String::from_utf8_lossy(&bytes[pos + 30..name_end]).to_string();
        let data_start = name_end + extra_len;
        let data_end = data_start.saturating_add(comp_size);
        if data_end > bytes.len() {
            corrupt_entries += 1;
            entries.push(format!("{} (data truncated)", name));
            break;
        }
        entries.push(name);
        pos = data_end;
    }
    v.detail("entries", entries.len().to_string());
    v.detail("centralDirectory", eocd_pos.is_some().to_string());
    if claimed == Format::Docx {
        let has_types = entries.iter().any(|e| e == "[Content_Types].xml");
        let has_doc = entries.iter().any(|e| e.starts_with("word/"));
        v.detail("hasContentTypes", has_types.to_string());
        v.detail("hasWordPart", has_doc.to_string());
        if !has_types || !has_doc {
            v.findings.push(Finding::critical(
                "DOCX_PARTS",
                "DOCX container is missing required parts",
                format!(
                    "content types present: {has_types}, word/ part present: {has_doc}"
                ),
            ));
            v.partial = entries.len() > 0;
            return v;
        }
    }
    if eocd_pos.is_none() {
        v.partial = true;
        v.findings.push(Finding::critical(
            "ZIP_EOCD",
            "Missing central directory",
            "the end-of-central-directory record is absent; entries must be salvaged from local headers",
        ));
    }
    if corrupt_entries > 0 {
        v.partial = true;
        v.findings.push(Finding::warning(
            "ZIP_TRUNCATED_ENTRY",
            "One or more entries are truncated",
            format!("{corrupt_entries} local header(s) declare data beyond end of file"),
        ));
    }
    v.valid = eocd_pos.is_some() && corrupt_entries == 0 && !entries.is_empty();
    v.usable_length = Some(bytes.len() as u64);
    v
}

fn validate_mp4(bytes: &[u8]) -> Validation {
    let mut v = Validation::new(Format::Mp4);
    if bytes.len() < 16 || &bytes[4..8] != b"ftyp" {
        v.findings.push(Finding::critical("MP4_FTYP", "Missing ftyp box", "ISO-BMFF files must start with ftyp"));
        return v;
    }
    let brand = String::from_utf8_lossy(&bytes[8..12]).to_string();
    v.detail("brand", brand.clone());
    let mut pos = 0usize;
    let mut boxes = Vec::new();
    let mut moov = false;
    let mut mdat = 0u64;
    while pos + 8 <= bytes.len() {
        let size = u32_be(bytes, pos).unwrap_or(0) as u64;
        let kind = String::from_utf8_lossy(&bytes[pos + 4..pos + 8]).to_string();
        let actual = if size == 0 {
            (bytes.len() - pos) as u64
        } else if size == 1 {
            crate::util::u64_be(bytes, pos + 8).unwrap_or(0)
        } else {
            size
        };
        if actual < 8 || pos as u64 + actual > bytes.len() as u64 {
            v.findings.push(Finding::warning(
                "MP4_BOX_TRUNCATED",
                "Box extends beyond end of file",
                format!("box '{kind}' at offset {pos} declares {actual} bytes"),
            ));
            break;
        }
        if kind == "moov" {
            moov = true;
        }
        if kind == "mdat" {
            mdat += actual;
        }
        boxes.push(kind);
        pos += actual as usize;
        if boxes.len() > 4096 {
            break;
        }
    }
    v.detail("boxes", boxes.join(","));
    v.detail("mediaBytes", mdat.to_string());
    if !moov {
        v.partial = true;
        v.findings.push(Finding::critical(
            "MP4_MOOV",
            "No movie header (moov) box",
            "without moov the file is unplayable even if media data is present; recovery needs the index",
        ));
    }
    v.usable_length = Some(pos as u64);
    v.valid = moov && pos > 0;
    v
}

fn validate_mp3(bytes: &[u8]) -> Validation {
    let mut v = Validation::new(Format::Mp3);
    let mut pos = 0usize;
    if crate::signatures::starts_with(bytes, b"ID3") && bytes.len() >= 10 {
        let size = ((bytes[6] as usize & 0x7F) << 21)
            | ((bytes[7] as usize & 0x7F) << 14)
            | ((bytes[8] as usize & 0x7F) << 7)
            | (bytes[9] as usize & 0x7F);
        v.detail("id3TagBytes", size.to_string());
        v.detail("id3Version", format!("2.{}", bytes[3]));
        pos = 10 + size;
    }
    let mut frames = 0;
    let mut frame_end = pos;
    while pos + 4 <= bytes.len() {
        if bytes[pos] != 0xFF || (bytes[pos + 1] & 0xE0) != 0xE0 {
            // Resync within a bounded window.
            match bytes[pos..].windows(2).position(|w| w[0] == 0xFF && (w[1] & 0xE0) == 0xE0) {
                Some(rel) => {
                    pos += rel;
                    continue;
                }
                None => break,
            }
        }
        let version = (bytes[pos + 1] >> 3) & 0x03;
        let layer = (bytes[pos + 1] >> 1) & 0x03;
        let bitrate_idx = (bytes[pos + 2] >> 4) & 0x0F;
        let sample_idx = (bytes[pos + 2] >> 2) & 0x03;
        let padding = ((bytes[pos + 2] >> 1) & 0x01) as usize;
        if version == 1 || layer == 0 || bitrate_idx == 0 || bitrate_idx == 15 || sample_idx == 3 {
            pos += 1;
            continue;
        }
        let bitrate = mpeg_bitrate(version, layer, bitrate_idx as usize);
        let sample_rate = mpeg_sample_rate(version, sample_idx as usize);
        if bitrate == 0 || sample_rate == 0 {
            pos += 1;
            continue;
        }
        let samples_per_frame = if layer == 3 {
            if version == 3 { 384 } else { 384 }
        } else if layer == 2 {
            1152
        } else {
            if version == 3 { 1152 } else { 576 }
        };
        let frame_len = (samples_per_frame / 8) * bitrate as usize * 1000 / sample_rate as usize
            + padding;
        if frame_len == 0 || pos + frame_len > bytes.len() {
            break;
        }
        v.detail("sampleRate", sample_rate.to_string());
        v.detail("bitrateKbps", bitrate.to_string());
        frames += 1;
        pos += frame_len;
        frame_end = pos;
    }
    v.detail("completeFrames", frames.to_string());
    if frames == 0 {
        v.findings.push(Finding::critical(
            "MP3_FRAMES",
            "No decodable MPEG audio frames",
            "no valid frame header sequence was found after any ID3 tag",
        ));
        return v;
    }
    v.usable_length = Some(frame_end as u64);
    if pos >= bytes.len() {
        v.valid = true;
    } else {
        v.partial = true;
        v.findings.push(Finding::warning(
            "MP3_TAIL",
            "Trailing bytes after the last complete frame",
            format!("{} trailing bytes remain", bytes.len() - frame_end),
        ));
    }
    v
}

fn mpeg_bitrate(version: u8, layer: u8, index: usize) -> u32 {
    // version: 3 = MPEG1, 2 = MPEG2, 0 = MPEG2.5
    const V1_L1: [u32; 15] = [0, 32, 64, 96, 128, 160, 192, 224, 256, 288, 320, 352, 384, 416, 448];
    const V1_L2: [u32; 15] = [0, 32, 48, 56, 64, 80, 96, 112, 128, 160, 192, 224, 256, 320, 384];
    const V1_L3: [u32; 15] = [0, 32, 40, 48, 56, 64, 80, 96, 112, 128, 160, 192, 224, 256, 320];
    const V2_L1: [u32; 15] = [0, 32, 48, 56, 64, 80, 96, 112, 128, 144, 160, 176, 192, 224, 256];
    const V2_L23: [u32; 15] = [0, 8, 16, 24, 32, 40, 48, 56, 64, 80, 96, 112, 128, 144, 160];
    let table: &[u32; 15] = if version == 3 {
        match layer {
            3 => &V1_L1,
            2 => &V1_L2,
            _ => &V1_L3,
        }
    } else if layer == 3 {
        &V2_L1
    } else {
        &V2_L23
    };
    table.get(index).copied().unwrap_or(0)
}

fn mpeg_sample_rate(version: u8, index: usize) -> u32 {
    const MPEG1: [u32; 3] = [44100, 48000, 32000];
    let base = MPEG1.get(index).copied().unwrap_or(0);
    match version {
        3 => base,
        2 => base / 2,
        0 => base / 4,
        _ => 0,
    }
}

fn validate_sqlite(bytes: &[u8]) -> Validation {
    let mut v = Validation::new(Format::Sqlite);
    if !crate::signatures::starts_with(bytes, b"SQLite format 3\0") {
        v.findings.push(Finding::critical("SQLITE_SIG", "Bad SQLite header", "signature mismatch"));
        return v;
    }
    let page_size = u16_be(bytes, 16).unwrap_or(0) as u32;
    let page_size = if page_size == 1 { 65536 } else { page_size };
    let page_count = u32_be(bytes, 28).unwrap_or(0);
    let freelist = u32_be(bytes, 36).unwrap_or(0);
    v.detail("pageSize", page_size.to_string());
    v.detail("pageCountHeader", page_count.to_string());
    v.detail("freeListPages", freelist.to_string());
    if !page_size.is_power_of_two() || !(512..=65536).contains(&page_size) {
        v.findings.push(Finding::critical(
            "SQLITE_PAGE_SIZE",
            "Implausible page size",
            format!("header declares {page_size} bytes per page"),
        ));
        return v;
    }
    let actual_pages = (bytes.len() / page_size as usize) as u64;
    v.detail("pagesPresent", actual_pages.to_string());
    if (page_count as u64) > actual_pages {
        v.partial = true;
        v.findings.push(Finding::warning(
            "SQLITE_TRUNCATED",
            "Database file is shorter than its header claims",
            format!(
                "header page count {page_count} but only {actual_pages} pages are present"
            ),
        ));
    }
    // Every b-tree page must start with a valid page type.
    let mut bad_headers = 0;
    for page in 1..actual_pages as usize {
        let offset = page * page_size as usize;
        if offset >= bytes.len() {
            break;
        }
        let kind = bytes[offset];
        if !matches!(kind, 0x02 | 0x05 | 0x0A | 0x0D) {
            bad_headers += 1;
        }
    }
    v.detail("pagesWithInvalidHeader", bad_headers.to_string());
    if bad_headers > 0 {
        v.partial = true;
        v.findings.push(Finding::warning(
            "SQLITE_PAGE_HEADER",
            "Some pages do not look like b-tree pages",
            format!("{bad_headers} page(s) begin with an unknown page type byte"),
        ));
    }
    v.valid = bad_headers == 0 && (page_count as u64) <= actual_pages;
    v
}

fn validate_text(bytes: &[u8]) -> Validation {
    let mut v = Validation::new(Format::Txt);
    let sample = &bytes[..bytes.len().min(65536)];
    let mut control = 0;
    for &b in sample {
        if b < 0x09 || (b > 0x0D && b < 0x20) {
            control += 1;
        }
    }
    let ratio = control as f64 / sample.len().max(1) as f64;
    v.detail("controlByteRatio", format!("{:.4}", ratio));
    v.valid = ratio < 0.02;
    if !v.valid {
        v.findings.push(Finding::warning(
            "TXT_BINARY",
            "Content does not look like text",
            "a significant fraction of bytes are non-printable control codes",
        ));
    }
    v
}
