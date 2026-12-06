//! Format registry: content-based identification only.
//!
//! Extensions are treated as untrusted hints. A file claiming to be a PDF is a
//! PDF when its bytes validate as one, which is what this module decides.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Format {
    Pdf,
    Png,
    Jpeg,
    Gif,
    Zip,
    Docx,
    Sqlite,
    Mp4,
    Mp3,
    Txt,
    Unknown,
}

impl Format {
    pub fn name(&self) -> &'static str {
        match self {
            Format::Pdf => "pdf",
            Format::Png => "png",
            Format::Jpeg => "jpeg",
            Format::Gif => "gif",
            Format::Zip => "zip",
            Format::Docx => "docx",
            Format::Sqlite => "sqlite",
            Format::Mp4 => "mp4",
            Format::Mp3 => "mp3",
            Format::Txt => "txt",
            Format::Unknown => "unknown",
        }
    }

    pub fn extension(&self) -> &'static str {
        match self {
            Format::Pdf => "pdf",
            Format::Png => "png",
            Format::Jpeg => "jpg",
            Format::Gif => "gif",
            Format::Zip => "zip",
            Format::Docx => "docx",
            Format::Sqlite => "sqlite",
            Format::Mp4 => "mp4",
            Format::Mp3 => "mp3",
            Format::Txt => "txt",
            Format::Unknown => "bin",
        }
    }

    pub fn mime(&self) -> &'static str {
        match self {
            Format::Pdf => "application/pdf",
            Format::Png => "image/png",
            Format::Jpeg => "image/jpeg",
            Format::Gif => "image/gif",
            Format::Zip | Format::Docx => "application/zip",
            Format::Sqlite => "application/vnd.sqlite3",
            Format::Mp4 => "video/mp4",
            Format::Mp3 => "audio/mpeg",
            Format::Txt => "text/plain",
            Format::Unknown => "application/octet-stream",
        }
    }

    pub fn from_name(name: &str) -> Format {
        match name.to_ascii_lowercase().as_str() {
            "pdf" => Format::Pdf,
            "png" => Format::Png,
            "jpg" | "jpeg" => Format::Jpeg,
            "gif" => Format::Gif,
            "zip" => Format::Zip,
            "docx" => Format::Docx,
            "sqlite" | "sqlite3" | "db" => Format::Sqlite,
            "mp4" | "m4v" | "mov" => Format::Mp4,
            "mp3" => Format::Mp3,
            "txt" => Format::Txt,
            _ => Format::Unknown,
        }
    }

    pub fn from_extension(ext: &str) -> Format {
        match ext.to_ascii_lowercase().as_str() {
            "pdf" => Format::Pdf,
            "png" => Format::Png,
            "jpg" | "jpeg" | "jpe" => Format::Jpeg,
            "gif" => Format::Gif,
            "zip" | "jar" | "epub" | "apk" => Format::Zip,
            "docx" | "xlsx" | "pptx" => Format::Docx,
            "sqlite" | "sqlite3" | "db" => Format::Sqlite,
            "mp4" | "m4v" => Format::Mp4,
            "mp3" => Format::Mp3,
            "txt" | "log" | "csv" => Format::Txt,
            _ => Format::Unknown,
        }
    }
}

/// Start-of-file magic patterns used for carving. Offsets are absolute within
/// the scanned byte stream.
pub struct Magic {
    pub bytes: &'static [u8],
    pub format: Format,
    pub relative_offset: usize,
}

pub const MAGICS: &[Magic] = &[
    Magic { bytes: b"%PDF-", format: Format::Pdf, relative_offset: 0 },
    Magic { bytes: b"SQLite format 3\0", format: Format::Sqlite, relative_offset: 0 },
    Magic { bytes: b"\x89PNG\r\n\x1a\n", format: Format::Png, relative_offset: 0 },
    Magic { bytes: b"PK\x03\x04", format: Format::Zip, relative_offset: 0 },
    Magic { bytes: b"PK\x05\x06", format: Format::Zip, relative_offset: 0 },
    Magic { bytes: b"GIF87a", format: Format::Gif, relative_offset: 0 },
    Magic { bytes: b"GIF89a", format: Format::Gif, relative_offset: 0 },
    Magic { bytes: b"\xff\xd8\xff", format: Format::Jpeg, relative_offset: 0 },
    Magic { bytes: b"ID3", format: Format::Mp3, relative_offset: 0 },
    Magic { bytes: b"ftyp", format: Format::Mp4, relative_offset: 4 },
];

pub fn starts_with(bytes: &[u8], prefix: &[u8]) -> bool {
    bytes.len() >= prefix.len() && &bytes[..prefix.len()] == prefix
}

/// Detects a format from the first bytes of a stream. `head` should hold at
/// least 4 KiB for reliable results.
pub fn detect(head: &[u8]) -> Format {
    if head.is_empty() {
        return Format::Unknown;
    }
    if starts_with(head, b"%PDF-") {
        return Format::Pdf;
    }
    if starts_with(head, b"SQLite format 3\0") {
        return Format::Sqlite;
    }
    if starts_with(head, b"\x89PNG\r\n\x1a\n") {
        return Format::Png;
    }
    if starts_with(head, b"\xff\xd8\xff") {
        return Format::Jpeg;
    }
    if starts_with(head, b"GIF87a") || starts_with(head, b"GIF89a") {
        return Format::Gif;
    }
    if starts_with(head, b"PK\x03\x04") {
        if contains(head, b"[Content_Types].xml") {
            return Format::Docx;
        }
        return Format::Zip;
    }
    if head.len() >= 8 && &head[4..8] == b"ftyp" {
        return Format::Mp4;
    }
    if starts_with(head, b"ID3") {
        return Format::Mp3;
    }
    if head.len() > 4 && head[0] == 0xFF && (head[1] & 0xE0) == 0xE0 {
        // MPEG frame sync (0xFFE): require a plausible version, layer, bitrate
        // and sample-rate index, otherwise random bytes are misclassified.
        let version = (head[1] >> 3) & 0x03;
        let layer = (head[1] >> 1) & 0x03;
        let bitrate = (head[2] >> 4) & 0x0F;
        let sample = (head[2] >> 2) & 0x03;
        if version != 1 && layer != 0 && (1..=14).contains(&bitrate) && sample != 3 {
            return Format::Mp3;
        }
    }
    if crate::util::looks_like_text(&head[..head.len().min(2048)]) {
        return Format::Txt;
    }
    Format::Unknown
}

fn contains(haystack: &[u8], needle: &[u8]) -> bool {
    if needle.is_empty() || haystack.len() < needle.len() {
        return false;
    }
    haystack
        .windows(needle.len())
        .any(|window| window == needle)
}

/// DOCX is a ZIP container; a candidate ZIP that embeds the OOXML content-types
/// part is reported as DOCX so the recovery engine can verify it properly.
pub fn refine_zip(bytes: &[u8]) -> Format {
    if contains(bytes, b"[Content_Types].xml") && contains(bytes, b"word/") {
        Format::Docx
    } else {
        Format::Zip
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_known_headers() {
        assert_eq!(detect(b"%PDF-1.7\n%..."), Format::Pdf);
        assert_eq!(detect(b"\x89PNG\r\n\x1a\n\0\0"), Format::Png);
        assert_eq!(detect(b"\xff\xd8\xff\xe0\x00\x10JFIF"), Format::Jpeg);
        assert_eq!(detect(b"SQLite format 3\0rest"), Format::Sqlite);
        // "ftyp" must be at offset 4; elsewhere it is not an MP4 box.
        assert_eq!(detect(b"\x00\x00\x00\x00iso ftyp"), Format::Unknown);
        assert_eq!(detect(b"\x00\x00\x00\x18ftypisom"), Format::Mp4);
        assert_eq!(detect(b"ID3\x03\x00"), Format::Mp3);
    }

    #[test]
    fn extension_mapping_matches_detection_names() {
        for fmt in [Format::Pdf, Format::Png, Format::Jpeg, Format::Zip, Format::Mp3, Format::Mp4] {
            assert_eq!(Format::from_extension(fmt.extension()), fmt);
            assert_eq!(Format::from_name(fmt.name()), fmt);
        }
    }
}
