//! Cross-target self-check runner.
//!
//! It executes the same assertions as `core/tests/engines.rs` but without the
//! `libtest` harness, so the checks can run anywhere a Rust target is supported
//! — including `wasm32-wasip1`, where `libtest` aborts. Use it when a platform
//! policy prevents executing the native test binary:
//!
//!   cargo build --target wasm32-wasip1 -p dr_wasmcheck
//!   node scripts/run-wasm-tests.mjs <path-to>.wasm
//!
//! Every check builds real files byte by byte, damages them, and asserts on
//! measured behaviour.

use datarescue_core as core;
use core::hash::crc32;
use core::signatures::Format;
use std::path::{Path, PathBuf};

struct Report {
    passed: usize,
    failed: usize,
    skipped: usize,
    failures: Vec<String>,
}

impl Report {
    fn skip(&mut self, name: &str, reason: &str) {
        self.skipped += 1;
        println!("SKIP  {name}  {reason}");
    }

    fn check(&mut self, name: &str, result: Result<String, String>) {
        match result {
            Ok(detail) => {
                self.passed += 1;
                println!("PASS  {name}  {detail}");
            }
            Err(detail) => {
                self.failed += 1;
                println!("FAIL  {name}  {detail}");
                self.failures.push(format!("{name}: {detail}"));
            }
        }
    }
}

fn require(condition: bool, message: impl Into<String>) -> Result<(), String> {
    if condition {
        Ok(())
    } else {
        Err(message.into())
    }
}

// ------------------------------------------------------------------ builders

fn png_chunk(kind: &[u8; 4], data: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    out.extend_from_slice(&(data.len() as u32).to_be_bytes());
    out.extend_from_slice(kind);
    out.extend_from_slice(data);
    let mut crc_input = Vec::from(&kind[..]);
    crc_input.extend_from_slice(data);
    out.extend_from_slice(&crc32(&crc_input).to_be_bytes());
    out
}

fn build_png(width: u32, height: u32) -> Vec<u8> {
    let mut out = Vec::new();
    out.extend_from_slice(b"\x89PNG\r\n\x1a\n");
    let mut ihdr = Vec::new();
    ihdr.extend_from_slice(&width.to_be_bytes());
    ihdr.extend_from_slice(&height.to_be_bytes());
    ihdr.extend_from_slice(&[8, 2, 0, 0, 0]);
    out.extend_from_slice(&png_chunk(b"IHDR", &ihdr));
    let mut raw = Vec::new();
    for _ in 0..height {
        raw.push(0);
        for _ in 0..width {
            raw.extend_from_slice(&[10, 20, 30]);
        }
    }
    out.extend_from_slice(&png_chunk(b"IDAT", &raw));
    out.extend_from_slice(&png_chunk(b"IEND", &[]));
    out
}

fn build_pdf() -> Vec<u8> {
    let mut out = Vec::new();
    out.extend_from_slice(b"%PDF-1.4\n");
    out.extend_from_slice(b"1 0 obj\n<< /Type /Catalog /Pages 2 0 R >>\nendobj\n");
    out.extend_from_slice(b"2 0 obj\n<< /Type /Pages /Count 1 /Kids [3 0 R] >>\nendobj\n");
    out.extend_from_slice(
        b"3 0 obj\n<< /Type /Page /Parent 2 0 R /MediaBox [0 0 200 200] >>\nendobj\n",
    );
    out.extend_from_slice(b"xref\n0 4\ntrailer\n<< /Size 4 /Root 1 0 R >>\nstartxref\n9\n%%EOF\n");
    out
}

fn build_jpeg() -> Vec<u8> {
    let mut out = Vec::new();
    out.extend_from_slice(&[0xFF, 0xD8]);
    out.extend_from_slice(&[0xFF, 0xE0, 0x00, 0x10]);
    out.extend_from_slice(b"JFIF\0\x01\x01\x00\x00\x01\x00\x01\x00\x00");
    out.extend_from_slice(&[0xFF, 0xC0, 0x00, 0x11, 0x08, 0x00, 0x10, 0x00, 0x10, 0x03]);
    out.extend_from_slice(&[0x01, 0x11, 0x00, 0x02, 0x11, 0x01, 0x03, 0x11, 0x01]);
    out.extend_from_slice(&[
        0xFF, 0xDA, 0x00, 0x0C, 0x03, 0x01, 0x00, 0x02, 0x11, 0x03, 0x11, 0x00, 0x3F, 0x00,
    ]);
    out.extend_from_slice(&[0x12, 0x34, 0x56, 0x78, 0x9A, 0xBC]);
    out.extend_from_slice(&[0xFF, 0xD9]);
    out
}

fn build_mp3(frames: usize) -> Vec<u8> {
    let mut out = Vec::new();
    for _ in 0..frames {
        let mut frame = vec![0xFF, 0xFB, 0x90, 0x00];
        frame.extend(std::iter::repeat(0u8).take(413));
        out.extend_from_slice(&frame);
    }
    out
}

fn build_mp4() -> Vec<u8> {
    let mut out = Vec::new();
    let ftyp_payload = b"isom\x00\x00\x02\x00isomiso2";
    out.extend_from_slice(&((ftyp_payload.len() + 8) as u32).to_be_bytes());
    out.extend_from_slice(b"ftyp");
    out.extend_from_slice(ftyp_payload);
    let moov = b"\x00\x00\x00\x00mvhd\x00\x00\x00\x00";
    out.extend_from_slice(&((moov.len() + 8) as u32).to_be_bytes());
    out.extend_from_slice(b"moov");
    out.extend_from_slice(moov);
    out.extend_from_slice(&(1024u32).to_be_bytes());
    out.extend_from_slice(b"mdat");
    out.extend(std::iter::repeat(0xABu8).take(1016));
    out
}

fn build_zip(entries: &[(&str, &[u8])]) -> Vec<u8> {
    let mut out = Vec::new();
    let mut central = Vec::new();
    for (name, data) in entries {
        let offset = out.len() as u32;
        let crc = crc32(data);
        out.extend_from_slice(&0x0403_4b50u32.to_le_bytes());
        out.extend_from_slice(&20u16.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&crc.to_le_bytes());
        out.extend_from_slice(&(data.len() as u32).to_le_bytes());
        out.extend_from_slice(&(data.len() as u32).to_le_bytes());
        out.extend_from_slice(&(name.len() as u16).to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(name.as_bytes());
        out.extend_from_slice(data);

        central.extend_from_slice(&0x0201_4b50u32.to_le_bytes());
        central.extend_from_slice(&20u16.to_le_bytes());
        central.extend_from_slice(&20u16.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&crc.to_le_bytes());
        central.extend_from_slice(&(data.len() as u32).to_le_bytes());
        central.extend_from_slice(&(data.len() as u32).to_le_bytes());
        central.extend_from_slice(&(name.len() as u16).to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&0u32.to_le_bytes());
        central.extend_from_slice(&offset.to_le_bytes());
        central.extend_from_slice(name.as_bytes());
    }
    let central_offset = out.len() as u32;
    let central_size = central.len() as u32;
    out.extend_from_slice(&central);
    out.extend_from_slice(&0x0605_4b50u32.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(&(entries.len() as u16).to_le_bytes());
    out.extend_from_slice(&(entries.len() as u16).to_le_bytes());
    out.extend_from_slice(&central_size.to_le_bytes());
    out.extend_from_slice(&central_offset.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out
}

fn build_docx() -> Vec<u8> {
    build_zip(&[
        ("[Content_Types].xml", b"<Types/>" as &[u8]),
        ("word/document.xml", b"<document/>" as &[u8]),
    ])
}

fn temp_dir(name: &str) -> PathBuf {
    // std::env::temp_dir() is not implemented on wasm32-wasip1, so the working
    // directory is supplied by the runner (DR_WORK) instead.
    let base = std::env::var("DR_WORK").unwrap_or_else(|_| ".".to_string());
    let dir = PathBuf::from(base).join(format!("dr-check-{}-{}", name, core::util::now_secs()));
    std::fs::create_dir_all(&dir).expect("create temp dir");
    dir
}

fn write(dir: &Path, name: &str, bytes: &[u8]) -> PathBuf {
    let path = dir.join(name);
    std::fs::write(&path, bytes).expect("write fixture");
    path
}

// ------------------------------------------------------------------ checks

fn check_identification() -> Result<String, String> {
    let cases = [
        (Format::Png, build_png(4, 4)),
        (Format::Pdf, build_pdf()),
        (Format::Jpeg, build_jpeg()),
        (Format::Mp4, build_mp4()),
        (Format::Mp3, build_mp3(2)),
        (Format::Docx, build_docx()),
    ];
    for (expected, bytes) in cases {
        let detected = core::signatures::detect(&bytes);
        require(
            detected == expected,
            format!("expected {}, detected {}", expected.name(), detected.name()),
        )?;
    }
    Ok("6 formats identified from content".into())
}

fn check_extension_mismatch() -> Result<String, String> {
    let dir = temp_dir("identify");
    let path = write(&dir, "lying.pdf", &build_png(8, 8));
    let inspection = core::inspect::inspect_file(&path)?;
    let mismatch = inspection
        .findings
        .iter()
        .any(|f| f.code == "EXT_MISMATCH");
    let _ = std::fs::remove_dir_all(&dir);
    require(inspection.detected == Format::Png, "content not identified")?;
    require(inspection.extension_mismatch && mismatch, "mismatch not reported")?;
    Ok("PNG named .pdf reported correctly".into())
}

fn check_truncation() -> Result<String, String> {
    let cases: Vec<(Format, Vec<u8>)> = vec![
        (Format::Png, build_png(16, 16)),
        (Format::Pdf, build_pdf()),
        (Format::Jpeg, build_jpeg()),
        (Format::Mp3, build_mp3(6)),
        (Format::Zip, build_zip(&[("a.txt", b"hello")])),
    ];
    let mut checked = 0;
    for (format, full) in cases {
        let intact = core::validate::validate(format, &full);
        require(
            intact.valid,
            format!("{}: intact file failed validation", format.name()),
        )?;
        let cut = (full.len() as f64 * 0.75) as usize;
        let damaged = core::validate::validate(format, &full[..cut]);
        require(
            !damaged.valid,
            format!("{}: truncated file still reported valid", format.name()),
        )?;
        require(
            !damaged.findings.is_empty(),
            format!("{}: no finding for truncation", format.name()),
        )?;
        checked += 1;
    }
    Ok(format!("{checked} formats: intact ok, truncated rejected"))
}

fn check_missing_mp4_index() -> Result<String, String> {
    let full = build_mp4();
    let mut damaged = full[..24].to_vec();
    damaged.extend_from_slice(&full[49..]);
    let validation = core::validate::validate(Format::Mp4, &damaged);
    require(!validation.valid, "moov-less file validated")?;
    require(
        validation.findings.iter().any(|f| f.code == "MP4_MOOV"),
        "MP4_MOOV finding missing",
    )?;
    Ok("missing moov reported".into())
}

fn check_corruption() -> Result<String, String> {
    let dir = temp_dir("corruption");
    let mut bytes = build_png(32, 32);
    let insert_at = bytes.len() - 30;
    bytes.splice(insert_at..insert_at, std::iter::repeat(0u8).take(6000));
    let path = write(&dir, "zeroed.png", &bytes);
    let report = core::corruption::analyze(&path)?;
    let found = report
        .findings
        .iter()
        .any(|f| f.code == "CORRUPT_ZERO_REGION");
    let has_stat = report.statistics.iter().any(|(k, _)| k == "zeroByteRatio");
    let _ = std::fs::remove_dir_all(&dir);
    require(found, "zero region not detected")?;
    require(has_stat, "zeroByteRatio statistic missing")?;
    Ok("6000-byte zero region detected with evidence".into())
}

fn check_pdf_rebuild() -> Result<String, String> {
    let mut bytes = build_pdf();
    let cut = bytes.windows(4).position(|w| w == b"xref").expect("xref");
    bytes.truncate(cut);
    require(
        !core::validate::validate(Format::Pdf, &bytes).valid,
        "truncated pdf validated",
    )?;
    let rebuilt = core::reconstruct::reconstruct(Format::Pdf, &bytes);
    require(rebuilt.success, "reconstruction failed")?;
    let text = String::from_utf8_lossy(&rebuilt.bytes).to_string();
    require(text.contains("startxref"), "no trailer")?;
    for number in 1..=3 {
        require(
            text.contains(&format!("{number} 0 obj")),
            format!("object {number} lost"),
        )?;
    }
    require(
        core::validate::validate(Format::Pdf, &rebuilt.bytes).valid,
        "rebuilt pdf invalid",
    )?;
    Ok(format!("{} bytes rebuilt, xref regenerated", rebuilt.bytes.len()))
}

fn check_png_repair() -> Result<String, String> {
    let mut bytes = build_png(8, 8);
    let iend = bytes.windows(4).rposition(|w| w == b"IEND").expect("IEND");
    bytes.truncate(iend + 4);
    require(
        !core::validate::validate(Format::Png, &bytes).valid,
        "damaged png validated",
    )?;
    let rebuilt = core::reconstruct::reconstruct(Format::Png, &bytes);
    require(
        core::validate::validate(Format::Png, &rebuilt.bytes).valid,
        "repaired png invalid",
    )?;
    require(
        rebuilt.operations.iter().any(|op| op.contains("IEND")),
        "operation log missing IEND",
    )?;
    Ok("IEND restored, CRC recomputed".into())
}

fn check_jpeg_close() -> Result<String, String> {
    let mut bytes = build_jpeg();
    bytes.truncate(bytes.len() - 2);
    let rebuilt = core::reconstruct::reconstruct(Format::Jpeg, &bytes);
    require(rebuilt.success && rebuilt.partial, "jpeg repair not partial")?;
    require(
        rebuilt.bytes.ends_with(&[0xFF, 0xD9]),
        "EOI not appended",
    )?;
    require(
        core::validate::validate(Format::Jpeg, &rebuilt.bytes).valid,
        "repaired jpeg invalid",
    )?;
    Ok("EOI appended, stream valid".into())
}

fn check_zip_rebuild() -> Result<String, String> {
    let full = build_zip(&[("one.txt", b"first entry"), ("two.bin", &[7u8; 700])]);
    let eocd = full
        .windows(4)
        .rposition(|w| w == b"PK\x05\x06")
        .expect("eocd");
    let rebuilt = core::reconstruct::reconstruct(Format::Zip, &full[..eocd]);
    require(rebuilt.success, "zip rebuild failed")?;
    let validation = core::validate::validate(Format::Zip, &rebuilt.bytes);
    require(validation.valid, "rebuilt zip invalid")?;
    let entries = validation
        .details
        .iter()
        .find(|(k, _)| k == "entries")
        .and_then(|(_, v)| v.parse::<u64>().ok())
        .unwrap_or(0);
    require(entries == 2, format!("expected 2 entries, got {entries}"))?;
    Ok("central directory rebuilt with 2 entries".into())
}

fn check_mp4_truncate() -> Result<String, String> {
    let mut bytes = build_mp4();
    bytes.extend_from_slice(&5000u32.to_be_bytes());
    bytes.extend_from_slice(b"free");
    bytes.extend_from_slice(&[0u8; 100]);
    let rebuilt = core::reconstruct::reconstruct(Format::Mp4, &bytes);
    require(rebuilt.success, "mp4 truncation failed")?;
    require(
        rebuilt.operations.iter().any(|op| op.contains("truncated")),
        "no truncation recorded",
    )?;
    Ok("incomplete box removed".into())
}

fn check_carving() -> Result<String, String> {
    let dir = temp_dir("carve");
    let png = build_png(12, 12);
    let pdf = build_pdf();
    let jpeg = build_jpeg();
    let mut image = vec![0x5Au8; 40_000];
    let png_offset = image.len() as u64;
    image.extend_from_slice(&png);
    image.extend_from_slice(&[0u8; 1024]);
    let pdf_offset = image.len() as u64;
    image.extend_from_slice(&pdf);
    image.extend_from_slice(&[0xFFu8; 512]);
    let jpeg_offset = image.len() as u64;
    image.extend_from_slice(&jpeg);
    image.extend(std::iter::repeat(0x11u8).take(2048));
    let image_path = write(&dir, "region.img", &image);

    let options = core::carve::CarveOptions {
        limit: 50,
        ..Default::default()
    };
    let mut progress = |_: u64, _: u64| {};
    let candidates = core::carve::carve(&image_path, &options, &mut progress)?;

    let find = |offset: u64| candidates.iter().find(|c| c.offset == offset).cloned();
    let png_c = find(png_offset).ok_or("png not found")?;
    let pdf_c = find(pdf_offset).ok_or("pdf not found")?;
    let jpeg_c = find(jpeg_offset).ok_or("jpeg not found")?;
    require(png_c.length == png.len() as u64, "png extent wrong")?;

    let out = dir.join("out");
    let (path, _) = core::carve::extract(&png_c, &out)?;
    let extracted = std::fs::read(&path).map_err(|e| e.to_string())?;
    require(extracted == png, "png bytes differ after extraction")?;
    let (pdf_path, _) = core::carve::extract(&pdf_c, &out)?;
    require(
        std::fs::read(&pdf_path).map_err(|e| e.to_string())? == pdf,
        "pdf bytes differ",
    )?;
    let (jpeg_path, _) = core::carve::extract(&jpeg_c, &out)?;
    require(
        std::fs::read(&jpeg_path).map_err(|e| e.to_string())? == jpeg,
        "jpeg bytes differ",
    )?;
    let _ = std::fs::remove_dir_all(&dir);
    Ok(format!(
        "{} candidates, byte-exact extraction",
        candidates.len()
    ))
}

fn check_no_false_positives() -> Result<String, String> {
    let dir = temp_dir("noise");
    let mut state: u64 = 0x2545_F491_4F6C_DD1D;
    let mut image = Vec::with_capacity(256 * 1024);
    for _ in 0..256 * 1024 {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        image.push((state & 0xFF) as u8);
    }
    let path = write(&dir, "noise.img", &image);
    let options = core::carve::CarveOptions {
        limit: 100,
        ..Default::default()
    };
    let mut progress = |_: u64, _: u64| {};
    let candidates = core::carve::carve(&path, &options, &mut progress)?;
    let _ = std::fs::remove_dir_all(&dir);
    let detail = candidates
        .iter()
        .map(|c| format!("{} at {} len {}", c.format, c.offset, c.length))
        .collect::<Vec<_>>()
        .join(", ");
    require(
        candidates.is_empty(),
        format!("{} false candidates on random data ({detail})", candidates.len()),
    )?;
    Ok("256 KiB random data, 0 candidates".into())
}

fn check_dra_selection() -> Result<String, String> {
    let mut bytes = build_pdf();
    let cut = bytes.windows(4).position(|w| w == b"xref").expect("xref");
    bytes.truncate(cut);
    let decision = core::dra::analyze(Format::Pdf, &bytes, None);
    let index = decision.chosen.ok_or("no hypothesis selected")?;
    require(
        decision.hypotheses[index].strategy == "rebuild-container",
        "unexpected strategy",
    )?;
    require(decision.confidence > 0.5, "confidence too low")?;
    require(!decision.uncertainty.is_empty(), "uncertainty dropped")?;
    let junk = core::dra::analyze(Format::Png, &vec![0u8; 64], None);
    require(junk.chosen.is_none(), "junk accepted")?;
    Ok(format!(
        "selected rebuild-container at {:.2}, junk rejected",
        decision.confidence
    ))
}

fn check_dra_hash_rejection() -> Result<String, String> {
    let bytes = build_png(4, 4);
    let wrong = "00".repeat(32);
    let decision = core::dra::analyze(Format::Png, &bytes, Some(wrong.as_str()));
    require(
        decision.chosen.is_none(),
        "hash-mismatching candidate accepted",
    )?;
    Ok("hash mismatch rejected".into())
}

fn check_verification() -> Result<String, String> {
    let dir = temp_dir("verify");
    let path = write(&dir, "ok.png", &build_png(8, 8));
    let verification =
        core::verify::verify_file(&path, &core::verify::VerifyOptions::default())?;
    require(
        verification.class == core::model::VerificationClass::Unverified,
        "structure-only verification must be Unverified",
    )?;
    let sha = verification.sha256.clone();
    let options = core::verify::VerifyOptions {
        expected_sha256: Some(sha.as_str()),
        reference: None,
    };
    let verified = core::verify::verify_file(&path, &options)?;
    require(
        verified.class == core::model::VerificationClass::Verified,
        "hash-matched file not Verified",
    )?;
    let broken = dir.join("broken.png");
    std::fs::write(&broken, &build_png(8, 8)[..40]).map_err(|e| e.to_string())?;
    let result =
        core::verify::verify_file(&broken, &core::verify::VerifyOptions::default())?;
    require(
        matches!(
            result.class,
            core::model::VerificationClass::Failed
                | core::model::VerificationClass::PartiallyRecovered
        ),
        "broken file over-classified",
    )?;
    let _ = std::fs::remove_dir_all(&dir);
    Ok("Unverified → Verified → Failed classification correct".into())
}

fn check_reference_comparison() -> Result<String, String> {
    let dir = temp_dir("reference");
    let full = build_png(16, 16);
    let mut damaged = full.clone();
    let tail = damaged.len() - 10;
    damaged.truncate(tail);
    let damaged_path = write(&dir, "d.png", &damaged);
    let reference_path = write(&dir, "ref.png", &full);
    let options = core::verify::VerifyOptions {
        expected_sha256: None,
        reference: Some(&reference_path),
    };
    let verification = core::verify::verify_file(&damaged_path, &options)?;
    let failed_check = verification
        .checks
        .iter()
        .any(|(name, passed, _)| name == "referenceComparison" && !passed);
    let prefix_finding = verification.findings.iter().any(|f| f.code == "VERIFY_PREFIX");
    let _ = std::fs::remove_dir_all(&dir);
    require(failed_check, "reference comparison did not fail")?;
    require(prefix_finding, "prefix divergence not reported")?;
    Ok("divergence and matching prefix reported".into())
}

fn check_integrity_drift() -> Result<String, String> {
    let dir = temp_dir("integrity");
    write(&dir, "a.txt", b"alpha");
    write(&dir, "b.txt", b"beta");
    let manifest = core::integrity::create_manifest(&dir, 8)?;
    require(manifest.entries.len() == 2, "manifest entries")?;
    std::fs::write(dir.join("a.txt"), b"alpha-modified").map_err(|e| e.to_string())?;
    std::fs::remove_file(dir.join("b.txt")).map_err(|e| e.to_string())?;
    std::fs::write(dir.join("c.txt"), b"gamma").map_err(|e| e.to_string())?;
    let report = core::integrity::verify_manifest(&manifest)?;
    let _ = std::fs::remove_dir_all(&dir);
    require(report.modified.len() == 1, "modified count")?;
    require(report.missing.len() == 1, "missing count")?;
    require(report.added.len() == 1, "added count")?;
    Ok("1 modified, 1 missing, 1 added detected".into())
}

fn check_duplicates() -> Result<String, String> {
    let dir = temp_dir("dupes");
    write(&dir, "one.bin", &[1u8; 5000]);
    write(&dir, "two.bin", &[1u8; 5000]);
    write(&dir, "three.bin", &[2u8; 5000]);
    let groups = core::integrity::find_duplicates(&dir)?;
    let _ = std::fs::remove_dir_all(&dir);
    require(groups.len() == 1, "duplicate group count")?;
    require(groups[0].wasted_bytes == 5000, "wasted bytes")?;
    Ok("1 duplicate group, 5000 bytes reclaimable".into())
}

fn check_backup_cycle() -> Result<String, String> {
    let work = temp_dir("backupwork");
    let root = temp_dir("backuproot");
    write(&work, "keep.txt", b"version one");
    write(&work, "change.txt", b"before");
    let engine = core::backup::BackupEngine::new(&root);
    let first = engine.backup(&work, "test")?;
    require(first.version == "v0001", "first version")?;
    std::fs::write(work.join("change.txt"), b"after").map_err(|e| e.to_string())?;
    write(&work, "new.txt", b"added");
    let second = engine.backup(&work, "test")?;
    require(second.version == "v0002", "second version")?;
    let keep = second
        .entries
        .iter()
        .find(|e| e.path == "keep.txt")
        .ok_or("keep entry missing")?;
    require(
        keep.stored_in.as_deref() == Some("v0001"),
        "unchanged file was recopied",
    )?;
    let (ok, problems) = engine.verify("test", None)?;
    require(problems.is_empty(), format!("verify problems: {problems:?}"))?;
    let restore_dir = temp_dir("restore");
    let (restored, restore_problems) = engine.restore("test", None, &restore_dir)?;
    let content = std::fs::read_to_string(restore_dir.join("change.txt")).unwrap_or_default();
    let _ = std::fs::remove_dir_all(&work);
    let _ = std::fs::remove_dir_all(&root);
    let _ = std::fs::remove_dir_all(&restore_dir);
    require(restore_problems.is_empty(), "restore problems")?;
    require(restored >= 2, "restored count")?;
    require(content == "after", "restored content wrong")?;
    Ok(format!("incremental: 1 copied ref reused, {ok} objects verified"))
}

fn check_backup_prune() -> Result<String, String> {
    let work = temp_dir("prunework");
    let root = temp_dir("pruneroot");
    write(&work, "stable.txt", b"never changes");
    let engine = core::backup::BackupEngine::new(&root);
    engine.backup(&work, "p")?;
    write(&work, "second.txt", b"second");
    engine.backup(&work, "p")?;
    let log = engine.prune("p", 1)?;
    require(
        log.iter().any(|l| l.contains("removed version v0001")),
        "prune did not report removal",
    )?;
    let restore_dir = temp_dir("prunerestore");
    let (_, problems) = engine.restore("p", None, &restore_dir)?;
    let content = std::fs::read_to_string(restore_dir.join("stable.txt")).unwrap_or_default();
    let _ = std::fs::remove_dir_all(&work);
    let _ = std::fs::remove_dir_all(&root);
    let _ = std::fs::remove_dir_all(&restore_dir);
    require(problems.is_empty(), "restore after prune failed")?;
    require(content == "never changes", "referenced object lost")?;
    Ok("pruned version, referenced object preserved".into())
}

fn check_safety() -> Result<String, String> {
    let dir = temp_dir("safety");
    let source = write(&dir, "source.bin", b"data");
    require(
        core::security::ensure_separate_destination(&source, &source).is_err(),
        "wrote into its own source",
    )?;
    // std::env::temp_dir() panics on wasm32-wasip1 (no getcwd); derive a sibling
    // of the sandbox directory instead.
    let outside = dir
        .parent()
        .unwrap_or(&dir)
        .join(format!("dr-outside-{}", core::util::now_secs()));
    require(
        core::security::ensure_separate_destination(&source, &outside).is_ok(),
        "refused a legitimate destination",
    )?;
    for hostile in ["../../etc/passwd", "..\\..\\boot.ini", "/abs/path.txt"] {
        require(
            core::security::safe_join(&dir, hostile).is_err(),
            format!("hostile name accepted: {hostile}"),
        )?;
    }
    let _ = std::fs::remove_dir_all(&outside);
    let _ = std::fs::remove_dir_all(&dir);
    Ok("source refusal + 3 traversal attempts rejected".into())
}

fn check_sqlite() -> Result<String, String> {
    let page_size = 512usize;
    let mut db = vec![0u8; page_size * 2];
    db[..16].copy_from_slice(b"SQLite format 3\0");
    db[16..18].copy_from_slice(&(page_size as u16).to_be_bytes());
    db[18] = 1;
    db[19] = 1;
    db[21] = 64;
    db[22] = 32;
    db[23] = 32;
    db[28..32].copy_from_slice(&2u32.to_be_bytes());
    db[44..48].copy_from_slice(&4u32.to_be_bytes());
    db[56..60].copy_from_slice(&1u32.to_be_bytes());
    db[100] = 0x0D;
    let mut payload = Vec::new();
    payload.push(6u8);
    payload.extend_from_slice(&[0x17, 0x17, 0x17, 0x01, 0x49]);
    payload.extend_from_slice(b"table");
    payload.extend_from_slice(b"users");
    payload.extend_from_slice(b"users");
    payload.push(2);
    payload.extend_from_slice(b"CREATE TABLE users (id INTEGER)");
    let mut cell = Vec::new();
    cell.push(payload.len() as u8);
    cell.push(1);
    cell.extend_from_slice(&payload);
    let cell_offset = page_size - cell.len();
    db[cell_offset..page_size].copy_from_slice(&cell);
    db[103..105].copy_from_slice(&1u16.to_be_bytes());
    db[105..107].copy_from_slice(&(page_size as u16).to_be_bytes());
    db[108..110].copy_from_slice(&(cell_offset as u16).to_be_bytes());

    let header = core::sqlite::parse_header(&db).ok_or("header parse failed")?;
    require(header.page_size == 512, "page size")?;
    let report = core::sqlite::analyze(&db)?;
    require(report.tables.len() == 1, "table not enumerated")?;
    require(report.tables[0].name == "users", "table name")?;
    require(
        report.tables[0].columns == vec!["id".to_string()],
        format!("columns: {:?}", report.tables[0].columns),
    )?;
    let mut broken = db.clone();
    broken[28..32].copy_from_slice(&99u32.to_be_bytes());
    let repaired = core::sqlite::repair_container(&broken);
    require(repaired.success, "header repair failed")?;
    require(
        repaired.operations.iter().any(|op| op.contains("page count")),
        "repair did not correct the page count",
    )?;
    Ok("page 1 walk, table + column decode, header repair".into())
}

fn check_reports() -> Result<String, String> {
    let mut report = core::report::Report::new("Test report — تخزين", "case-x");
    report
        .section("Subject")
        .rows
        .push(("file".into(), "sample.pdf".into()));
    report.findings.push(core::model::Finding::warning(
        "TEST",
        "a finding",
        "evidence line",
    ));
    report.next_steps.push("verify the rebuilt file".into());
    let json = report.to_json();
    require(
        json.get("product").and_then(|v| v.as_str()) == Some("DATARESCUE"),
        "json product",
    )?;
    let html = report.to_html();
    require(html.contains("dir=\"auto\""), "html direction")?;
    require(html.contains("تخزين"), "arabic lost in html")?;
    let pdf = report.to_pdf();
    require(pdf.starts_with(b"%PDF-1.4"), "pdf header")?;
    require(
        pdf.windows(4).any(|w| w == b"xref"),
        "pdf xref missing",
    )?;
    Ok(format!("json, {} B html, {} B pdf", html.len(), pdf.len()))
}

fn check_timeline() -> Result<String, String> {
    let dir = temp_dir("timeline");
    write(&dir, "first.txt", b"1");
    write(&dir, "second.txt", b"2");
    let events = core::forensics::timeline(&dir)?;
    let ordered = events.windows(2).all(|w| w[0].timestamp <= w[1].timestamp);
    let _ = std::fs::remove_dir_all(&dir);
    require(!events.is_empty(), "no events")?;
    require(ordered, "events not ordered")?;
    Ok(format!("{} events ordered", events.len()))
}

fn check_devices() -> Result<String, String> {
    let devices = core::storage::discover_devices();
    for device in &devices {
        require(
            !device.id.is_empty() && !device.filesystem.is_empty(),
            "incomplete device record",
        )?;
    }
    Ok(format!("{} device(s) enumerated", devices.len()))
}

fn check_json_roundtrip() -> Result<String, String> {
    let value = core::json::Json::obj(vec![
        ("a", core::json::Json::Uint(1)),
        ("b", core::json::Json::str_list(vec!["x", "y"])),
    ]);
    let parsed = core::json::parse(&value.pretty())?;
    require(parsed == value, "json round trip mismatch")?;
    Ok("serialise/parse round trip".into())
}

fn main() {
    println!(
        "{} {} self-check ({})",
        core::PRODUCT,
        core::VERSION,
        if cfg!(target_arch = "wasm32") { "wasm32-wasip1" } else { "native" }
    );
    let mut report = Report {
        passed: 0,
        failed: 0,
        skipped: 0,
        failures: Vec::new(),
    };
    // Some runtimes (Node's WASI) do not implement directory listing. Detect it
    // once so directory-walking engines are reported as skipped, never as passed.
    let listing_supported = {
        let base = std::env::var("DR_WORK").unwrap_or_else(|_| ".".to_string());
        std::fs::read_dir(base).is_ok()
    };
    report.check("json_roundtrip", check_json_roundtrip());
    report.check("device_discovery", check_devices());
    report.check("identification", check_identification());
    report.check("extension_mismatch", check_extension_mismatch());
    report.check("truncation_detection", check_truncation());
    report.check("mp4_index", check_missing_mp4_index());
    report.check("corruption_zero_region", check_corruption());
    report.check("pdf_rebuild", check_pdf_rebuild());
    report.check("png_repair", check_png_repair());
    report.check("jpeg_close", check_jpeg_close());
    report.check("zip_rebuild", check_zip_rebuild());
    report.check("mp4_truncate", check_mp4_truncate());
    report.check("carving", check_carving());
    report.check("carve_false_positives", check_no_false_positives());
    report.check("dra_selection", check_dra_selection());
    report.check("dra_hash_rejection", check_dra_hash_rejection());
    report.check("verification", check_verification());
    report.check("reference_comparison", check_reference_comparison());
    if listing_supported {
        report.check("integrity_drift", check_integrity_drift());
        report.check("duplicates", check_duplicates());
        report.check("backup_cycle", check_backup_cycle());
        report.check("backup_prune", check_backup_prune());
        report.check("timeline", check_timeline());
    } else {
        let reason = "runtime has no directory listing (fd_readdir); run the native tests instead";
        report.skip("integrity_drift", reason);
        report.skip("duplicates", reason);
        report.skip("backup_cycle", reason);
        report.skip("backup_prune", reason);
        report.skip("timeline", reason);
    }
    report.check("safety_guards", check_safety());
    report.check("sqlite_recovery", check_sqlite());
    report.check("reports", check_reports());

    println!();
    println!(
        "summary: {} passed, {} failed, {} skipped",
        report.passed, report.failed, report.skipped
    );
    if !report.failures.is_empty() {
        println!("failures:");
        for failure in &report.failures {
            println!("  - {failure}");
        }
        std::process::exit(1);
    }
}
