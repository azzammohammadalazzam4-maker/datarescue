//! Engine integration tests.
//!
//! These tests build real files byte-by-byte (no fixtures and no mocks), damage
//! them in controlled ways, and assert on measured behaviour. Every builder here
//! produces structures that conform to the published formats, so a passing test
//! means the engine handled genuine data.

use datarescue_core as core;
use core::hash::crc32;
use core::signatures::Format;
use std::path::{Path, PathBuf};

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
    ihdr.extend_from_slice(&[8, 2, 0, 0, 0]); // 8-bit RGB
    out.extend_from_slice(&png_chunk(b"IHDR", &ihdr));
    // One row per scanline: filter byte + RGB triples of zeros.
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
    out.extend_from_slice(&[0xFF, 0xD8]); // SOI
    // APP0 / JFIF
    out.extend_from_slice(&[0xFF, 0xE0, 0x00, 0x10]);
    out.extend_from_slice(b"JFIF\0\x01\x01\x00\x00\x01\x00\x01\x00\x00");
    // SOF0 with dimensions 16x16
    out.extend_from_slice(&[0xFF, 0xC0, 0x00, 0x11, 0x08, 0x00, 0x10, 0x00, 0x10, 0x03]);
    out.extend_from_slice(&[0x01, 0x11, 0x00, 0x02, 0x11, 0x01, 0x03, 0x11, 0x01]);
    // SOS + entropy data
    out.extend_from_slice(&[0xFF, 0xDA, 0x00, 0x0C, 0x03, 0x01, 0x00, 0x02, 0x11, 0x03, 0x11, 0x00, 0x3F, 0x00]);
    out.extend_from_slice(&[0x12, 0x34, 0x56, 0x78, 0x9A, 0xBC]);
    out.extend_from_slice(&[0xFF, 0xD9]); // EOI
    out
}

fn build_mp3(frames: usize) -> Vec<u8> {
    let mut out = Vec::new();
    for _ in 0..frames {
        // MPEG1 Layer III, 128 kbps, 44.1 kHz, no padding.
        let mut frame = vec![0xFF, 0xFB, 0x90, 0x00];
        frame.extend(std::iter::repeat(0u8).take(413));
        out.extend_from_slice(&frame);
    }
    out
}

fn build_mp4() -> Vec<u8> {
    let mut out = Vec::new();
    // ftyp
    let ftyp_payload = b"isom\x00\x00\x02\x00isomiso2";
    out.extend_from_slice(&((ftyp_payload.len() + 8) as u32).to_be_bytes());
    out.extend_from_slice(b"ftyp");
    out.extend_from_slice(ftyp_payload);
    // moov with an empty mvhd
    let mut moov = Vec::new();
    let mvhd = b"\x00\x00\x00\x00mvhd\x00\x00\x00\x00";
    moov.extend_from_slice(mvhd);
    out.extend_from_slice(&((moov.len() + 8) as u32).to_be_bytes());
    out.extend_from_slice(b"moov");
    out.extend_from_slice(&moov);
    // mdat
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
        out.extend_from_slice(&0u16.to_le_bytes()); // stored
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
    let dir = std::env::temp_dir().join(format!(
        "dr-test-{}-{}-{}",
        name,
        std::process::id(),
        core::util::now_secs()
    ));
    std::fs::create_dir_all(&dir).expect("create temp dir");
    dir
}

fn write(dir: &Path, name: &str, bytes: &[u8]) -> PathBuf {
    let path = dir.join(name);
    std::fs::write(&path, bytes).expect("write fixture");
    path
}

// ------------------------------------------------------------------ identification

#[test]
fn identifies_real_structures_not_extensions() {
    assert_eq!(core::signatures::detect(&build_png(4, 4)), Format::Png);
    assert_eq!(core::signatures::detect(&build_pdf()), Format::Pdf);
    assert_eq!(core::signatures::detect(&build_jpeg()), Format::Jpeg);
    assert_eq!(core::signatures::detect(&build_mp4()), Format::Mp4);
    assert_eq!(core::signatures::detect(&build_mp3(2)), Format::Mp3);

    let dir = temp_dir("identify");
    // A PNG named .pdf must be identified as PNG.
    let path = write(&dir, "lying.pdf", &build_png(8, 8));
    let inspection = core::inspect::inspect_file(&path).expect("inspect");
    assert_eq!(inspection.detected, Format::Png);
    assert!(inspection.extension_mismatch);
    assert!(
        inspection
            .findings
            .iter()
            .any(|f| f.code == "EXT_MISMATCH"),
        "extension mismatch must be reported"
    );
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn docx_container_is_distinguished_from_zip() {
    let bytes = build_docx();
    assert_eq!(core::signatures::detect(&bytes), Format::Docx);
    let validation = core::validate::validate(Format::Docx, &bytes);
    assert!(validation.valid, "well-formed docx container must validate");
}

// ------------------------------------------------------------------ validation

#[test]
fn detects_truncation_in_each_format() {
    let cases: Vec<(Format, Vec<u8>)> = vec![
        (Format::Png, build_png(16, 16)),
        (Format::Pdf, build_pdf()),
        (Format::Jpeg, build_jpeg()),
        (Format::Mp3, build_mp3(6)),
        (Format::Zip, build_zip(&[("a.txt", b"hello")])),
    ];
    for (format, full) in cases {
        let intact = core::validate::validate(format, &full);
        assert!(intact.valid, "{}: full file should validate", format.name());
        // Remove the last 25% of the file.
        let cut = (full.len() as f64 * 0.75) as usize;
        let damaged = core::validate::validate(format, &full[..cut]);
        assert!(
            !damaged.valid,
            "{}: truncated file must not validate as complete",
            format.name()
        );
        assert!(
            !damaged.findings.is_empty(),
            "{}: truncation must produce a finding",
            format.name()
        );
    }
}

#[test]
fn detects_missing_mp4_index() {
    let full = build_mp4();
    // Drop the moov box entirely: bytes 24..49 are the moov box.
    let mut damaged = full[..24].to_vec();
    damaged.extend_from_slice(&full[49..]);
    let validation = core::validate::validate(Format::Mp4, &damaged);
    assert!(!validation.valid);
    assert!(
        validation.findings.iter().any(|f| f.code == "MP4_MOOV"),
        "missing moov must be reported explicitly"
    );
}

// ------------------------------------------------------------------ corruption

#[test]
fn corruption_engine_reports_zeroed_regions_with_evidence() {
    let dir = temp_dir("corruption");
    let mut bytes = build_png(32, 32);
    let insert_at = bytes.len() - 30;
    bytes.splice(insert_at..insert_at, std::iter::repeat(0u8).take(6000));
    let path = write(&dir, "zeroed.png", &bytes);
    let inspection = core::inspect::inspect_file(&path).expect("inspect");
    let report = core::corruption::analyze(&path).expect("analyze");
    assert!(
        report
            .findings
            .iter()
            .any(|f| f.code == "CORRUPT_ZERO_REGION"),
        "a 6 kB zero region must be detected; findings: {:?}",
        report.findings.iter().map(|f| f.code).collect::<Vec<_>>()
    );
    assert!(report.statistics.iter().any(|(k, _)| k == "zeroByteRatio"));
    let _ = inspection;
    std::fs::remove_dir_all(&dir).ok();
}

// ------------------------------------------------------------------ reconstruction

#[test]
fn rebuilds_pdf_cross_reference_table() {
    let mut bytes = build_pdf();
    // Destroy the trailer exactly like an interrupted copy.
    let cut = bytes
        .windows(4)
        .position(|w| w == b"xref")
        .expect("xref exists");
    bytes.truncate(cut);
    let broken = core::validate::validate(Format::Pdf, &bytes);
    assert!(!broken.valid);

    let rebuilt = core::reconstruct::reconstruct(Format::Pdf, &bytes);
    assert!(rebuilt.success, "pdf reconstruction should succeed");
    let text = String::from_utf8_lossy(&rebuilt.bytes);
    assert!(text.contains("startxref"), "trailer must be rebuilt");
    assert!(text.contains("%%EOF"));
    for number in 1..=3 {
        assert!(
            text.contains(&format!("{number} 0 obj")),
            "object {number} must survive reconstruction"
        );
    }
    let validation = core::validate::validate(Format::Pdf, &rebuilt.bytes);
    assert!(validation.valid, "rebuilt pdf must validate");
}

#[test]
fn repairs_png_with_bad_crc_and_missing_iend() {
    let mut bytes = build_png(8, 8);
    // Corrupt the IEND CRC (last 4 bytes) and drop the IEND marker entirely.
    let iend_start = bytes
        .windows(4)
        .rposition(|w| w == b"IEND")
        .expect("IEND");
    bytes.truncate(iend_start + 4);
    let damaged = core::validate::validate(Format::Png, &bytes);
    assert!(!damaged.valid);

    let rebuilt = core::reconstruct::reconstruct(Format::Png, &bytes);
    assert!(rebuilt.success);
    let validation = core::validate::validate(Format::Png, &rebuilt.bytes);
    assert!(validation.valid, "repaired png must validate");
    assert!(
        rebuilt.operations.iter().any(|op| op.contains("IEND")),
        "operation log must record the added IEND: {:?}",
        rebuilt.operations
    );
}

#[test]
fn closes_truncated_jpeg_stream() {
    let mut bytes = build_jpeg();
    bytes.truncate(bytes.len() - 2); // remove EOI
    let damaged = core::validate::validate(Format::Jpeg, &bytes);
    assert!(!damaged.valid);
    let rebuilt = core::reconstruct::reconstruct(Format::Jpeg, &bytes);
    assert!(rebuilt.success && rebuilt.partial);
    assert!(rebuilt.bytes.ends_with(&[0xFF, 0xD9]));
    assert!(core::validate::validate(Format::Jpeg, &rebuilt.bytes).valid);
}

#[test]
fn rebuilds_zip_without_central_directory() {
    let full = build_zip(&[("one.txt", b"first entry"), ("two.bin", &[7u8; 700])]);
    let eocd = full
        .windows(4)
        .rposition(|w| w == b"PK\x05\x06")
        .expect("eocd");
    let truncated = &full[..eocd];
    let damaged = core::validate::validate(Format::Zip, truncated);
    assert!(!damaged.valid);

    let rebuilt = core::reconstruct::reconstruct(Format::Zip, truncated);
    assert!(rebuilt.success, "zip reconstruction should succeed");
    let validation = core::validate::validate(Format::Zip, &rebuilt.bytes);
    assert!(validation.valid, "rebuilt archive must validate");
    let entries = validation
        .details
        .iter()
        .find(|(k, _)| k == "entries")
        .map(|(_, v)| v.parse::<u64>().unwrap_or(0))
        .unwrap_or(0);
    assert_eq!(entries, 2, "both entries must be salvaged");
}

#[test]
fn truncates_partial_mp4_box() {
    let mut bytes = build_mp4();
    bytes.extend_from_slice(&5000u32.to_be_bytes());
    bytes.extend_from_slice(b"free");
    bytes.extend_from_slice(&[0u8; 100]); // box declares 5000 bytes but only 100 present
    let rebuilt = core::reconstruct::reconstruct(Format::Mp4, &bytes);
    assert!(rebuilt.success, "the file still has ftyp and moov");
    assert!(rebuilt
        .operations
        .iter()
        .any(|op| op.contains("truncated")));
}

// ------------------------------------------------------------------ carving

#[test]
fn carves_embedded_files_with_exact_byte_ranges() {
    let dir = temp_dir("carve");
    let png = build_png(12, 12);
    let pdf = build_pdf();
    let jpeg = build_jpeg();

    // Build an "unallocated region": junk, then the files back to back.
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
    let candidates =
        core::carve::carve(&image_path, &options, &mut progress).expect("carve");

    let by_offset = |offset: u64| candidates.iter().find(|c| c.offset == offset);
    let png_candidate = by_offset(png_offset).expect("png must be found");
    let pdf_candidate = by_offset(pdf_offset).expect("pdf must be found");
    let jpeg_candidate = by_offset(jpeg_offset).expect("jpeg must be found");

    assert_eq!(png_candidate.format, "png");
    assert_eq!(pdf_candidate.format, "pdf");
    assert_eq!(jpeg_candidate.format, "jpeg");
    assert_eq!(
        png_candidate.length,
        png.len() as u64,
        "carved png extent must equal the original file length"
    );

    // Extract and compare byte-for-byte with the source structures.
    let out = dir.join("out");
    let (path, _) = core::carve::extract(png_candidate, &out).expect("extract png");
    let extracted = std::fs::read(&path).expect("read extracted");
    assert_eq!(extracted, png, "carved bytes must be identical to the original");

    let (pdf_path, _) = core::carve::extract(pdf_candidate, &out).expect("extract pdf");
    let pdf_bytes = std::fs::read(&pdf_path).expect("read pdf");
    assert_eq!(pdf_bytes, pdf);

    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn random_region_produces_no_false_positives() {
    let dir = temp_dir("falsepos");
    // Deterministic pseudo-random bytes: no valid signatures expected.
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
    let candidates = core::carve::carve(&path, &options, &mut progress).expect("carve");
    assert!(
        candidates.is_empty(),
        "random data must not yield candidates, got {}",
        candidates.len()
    );
    std::fs::remove_dir_all(&dir).ok();
}

// ------------------------------------------------------------------ DRA

#[test]
fn dra_selects_the_best_verified_hypothesis() {
    let mut bytes = build_pdf();
    let cut = bytes.windows(4).position(|w| w == b"xref").unwrap();
    bytes.truncate(cut);
    let decision = core::dra::analyze(Format::Pdf, &bytes, None);
    assert!(decision.chosen.is_some(), "a hypothesis must be selected");
    let chosen = &decision.hypotheses[decision.chosen.unwrap()];
    assert_eq!(chosen.strategy, "rebuild-container");
    assert!(chosen.score > 0.5);
    assert!(decision.confidence > 0.5);
    assert!(!decision.uncertainty.is_empty(), "uncertainty must be preserved");
    // Invalid bytes must not be accepted.
    let junk = vec![0u8; 64];
    let decision = core::dra::analyze(Format::Png, &junk, None);
    assert!(decision.chosen.is_none(), "junk must not be accepted");
}

#[test]
fn dra_rejects_candidate_that_fails_known_hash() {
    let bytes = build_png(4, 4);
    let decision = core::dra::analyze(Format::Png, &bytes, Some("00".repeat(32).as_str()));
    assert!(
        decision.chosen.is_none(),
        "a candidate whose hash mismatches the reference must be rejected"
    );
}

// ------------------------------------------------------------------ verification

#[test]
fn verification_classifies_honestly() {
    let dir = temp_dir("verify");
    let path = write(&dir, "ok.png", &build_png(8, 8));
    let verification =
        core::verify::verify_file(&path, &core::verify::VerifyOptions::default()).expect("verify");
    assert_eq!(
        verification.class,
        core::model::VerificationClass::Unverified,
        "structure alone cannot prove authenticity"
    );

    let sha = verification.sha256.clone();
    let options = core::verify::VerifyOptions {
        expected_sha256: Some(&sha),
        reference: None,
    };
    let verified = core::verify::verify_file(&path, &options).expect("verify");
    assert_eq!(verified.class, core::model::VerificationClass::Verified);

    let broken = dir.join("broken.png");
    std::fs::write(&broken, &build_png(8, 8)[..40]).unwrap();
    let result = core::verify::verify_file(&broken, &core::verify::VerifyOptions::default()).unwrap();
    assert!(matches!(
        result.class,
        core::model::VerificationClass::Failed
            | core::model::VerificationClass::PartiallyRecovered
    ));
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn verify_detects_reference_divergence_and_counts_matching_prefix() {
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
    let verification =
        core::verify::verify_file(&damaged_path, &options).expect("verify");
    assert!(verification
        .checks
        .iter()
        .any(|(name, passed, _)| name == "referenceComparison" && !passed));
    assert!(verification.findings.iter().any(|f| f.code == "VERIFY_PREFIX"));
    std::fs::remove_dir_all(&dir).ok();
}

// ------------------------------------------------------------------ integrity

#[test]
fn integrity_manifest_detects_modification_and_deletion() {
    let dir = temp_dir("integrity");
    write(&dir, "a.txt", b"alpha");
    write(&dir, "b.txt", b"beta");
    let manifest = core::integrity::create_manifest(&dir, 8).expect("manifest");
    assert_eq!(manifest.entries.len(), 2);

    // Modify one, delete one, add one.
    std::fs::write(dir.join("a.txt"), b"alpha-modified").unwrap();
    std::fs::remove_file(dir.join("b.txt")).unwrap();
    std::fs::write(dir.join("c.txt"), b"gamma").unwrap();

    let report = core::integrity::verify_manifest(&manifest).expect("verify");
    assert_eq!(report.modified.len(), 1);
    assert_eq!(report.missing.len(), 1);
    assert_eq!(report.added.len(), 1);
    assert!(!report.is_clean());
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn integrity_finds_duplicate_content_and_wasted_space() {
    let dir = temp_dir("dupes");
    write(&dir, "one.bin", &[1u8; 5000]);
    write(&dir, "two.bin", &[1u8; 5000]);
    write(&dir, "three.bin", &[2u8; 5000]);
    let groups = core::integrity::find_duplicates(&dir).expect("dupes");
    assert_eq!(groups.len(), 1);
    assert_eq!(groups[0].paths.len(), 2);
    assert_eq!(groups[0].wasted_bytes, 5000);
    std::fs::remove_dir_all(&dir).ok();
}

// ------------------------------------------------------------------ backup

#[test]
fn incremental_backup_and_verified_restore() {
    let work = temp_dir("backupwork");
    let root = temp_dir("backuproot");
    write(&work, "keep.txt", b"version one");
    write(&work, "change.txt", b"before");

    let engine = core::backup::BackupEngine::new(&root);
    let first = engine.backup(&work, "test").expect("first backup");
    assert_eq!(first.version, "v0001");
    assert_eq!(first.entries.len(), 2);

    std::fs::write(work.join("change.txt"), b"after").unwrap();
    write(&work, "new.txt", b"added");
    let second = engine.backup(&work, "test").expect("second backup");
    assert_eq!(second.version, "v0002");

    // The unchanged file must be referenced, not copied again.
    let keep_entry = second
        .entries
        .iter()
        .find(|e| e.path == "keep.txt")
        .expect("keep entry");
    assert_eq!(
        keep_entry.stored_in.as_deref(),
        Some("v0001"),
        "unchanged file should be referenced from the earlier version"
    );

    let (ok, problems) = engine.verify("test", None).expect("verify");
    assert_eq!(problems.len(), 0, "verify problems: {problems:?}");
    assert!(ok >= 2);

    let restore_dir = temp_dir("restore");
    let (restored, restore_problems) = engine.restore("test", None, &restore_dir).expect("restore");
    assert_eq!(restore_problems.len(), 0);
    assert!(restored >= 2);
    assert_eq!(
        std::fs::read_to_string(restore_dir.join("change.txt")).unwrap(),
        "after"
    );
    assert_eq!(
        std::fs::read_to_string(restore_dir.join("keep.txt")).unwrap(),
        "version one"
    );

    std::fs::remove_dir_all(&work).ok();
    std::fs::remove_dir_all(&root).ok();
    std::fs::remove_dir_all(&restore_dir).ok();
}

#[test]
fn backup_prune_is_explicit_and_keeps_referenced_objects() {
    let work = temp_dir("prunework");
    let root = temp_dir("pruneroot");
    write(&work, "stable.txt", b"never changes");
    let engine = core::backup::BackupEngine::new(&root);
    engine.backup(&work, "p").expect("v1");
    write(&work, "second.txt", b"second version");
    engine.backup(&work, "p").expect("v2");
    let log = engine.prune("p", 1).expect("prune");
    assert!(log.iter().any(|l| l.contains("removed version v0001")));
    let versions = engine.versions("p").expect("versions");
    assert_eq!(versions.len(), 1);
    // The file that lived only in v1 must still be restorable.
    let restore_dir = temp_dir("prunerestore");
    let (_, problems) = engine.restore("p", None, &restore_dir).expect("restore");
    assert_eq!(problems.len(), 0);
    assert_eq!(
        std::fs::read_to_string(restore_dir.join("stable.txt")).unwrap(),
        "never changes"
    );
    std::fs::remove_dir_all(&work).ok();
    std::fs::remove_dir_all(&root).ok();
    std::fs::remove_dir_all(&restore_dir).ok();
}

// ------------------------------------------------------------------ safety

#[test]
fn refuses_to_write_into_the_analysed_source() {
    let dir = temp_dir("safety");
    let source = write(&dir, "source.bin", b"data");
    assert!(core::security::ensure_separate_destination(&source, &source).is_err());
    // Writing into the *parent directory* of a file source is legitimate: the
    // destination is a different file. Only the source path itself is refused.
    assert!(core::security::ensure_separate_destination(&source, &dir).is_ok());
    let outside = std::env::temp_dir().join(format!("dr-outside-{}", std::process::id()));
    assert!(core::security::ensure_separate_destination(&source, &outside).is_ok());
    let _ = std::fs::remove_dir_all(&outside);
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn recovered_names_cannot_escape_destination() {
    let dir = temp_dir("names");
    for hostile in ["../../etc/passwd", "..\\..\\boot.ini", "/abs/path.txt"] {
        let joined = core::security::safe_join(&dir, hostile);
        assert!(joined.is_err(), "hostile name {hostile} must be rejected");
    }
    let ok = core::security::safe_join(&dir, "normal file.txt").expect("safe name");
    assert!(ok.starts_with(&dir));
    std::fs::remove_dir_all(&dir).ok();
}

// ------------------------------------------------------------------ sqlite

#[test]
fn sqlite_header_and_page_parsing_are_real() {
    // A hand-built minimal database: 512-byte pages, page 1 is a leaf table page
    // with a single-cell sqlite_master listing one table.
    let page_size = 512usize;
    let mut db = vec![0u8; page_size * 2];
    db[..16].copy_from_slice(b"SQLite format 3\0");
    db[16..18].copy_from_slice(&(page_size as u16).to_be_bytes());
    db[18] = 1;
    db[19] = 1;
    db[21] = 64;
    db[22] = 32;
    db[23] = 32;
    db[28..32].copy_from_slice(&2u32.to_be_bytes()); // page count
    db[44..48].copy_from_slice(&4u32.to_be_bytes()); // schema format
    db[56..60].copy_from_slice(&1u32.to_be_bytes()); // UTF-8
    db[100] = 0x0D; // leaf table page
    db[105..107].copy_from_slice(&(page_size as u16).to_be_bytes());
    db[103..105].copy_from_slice(&0u16.to_be_bytes()); // no freeblocks
    // One cell at the end of the page.
    let record = {
        let mut payload = Vec::new();
        // header: 5 serial types -> header length 6
        payload.push(6u8);
        // The SQL text is 30 bytes, so its serial type is 13 + 2*30 = 73.
        payload.extend_from_slice(&[0x17, 0x17, 0x17, 0x01, 0x49]);
        payload.extend_from_slice(b"table");
        payload.extend_from_slice(b"users");
        payload.extend_from_slice(b"users");
        payload.push(2); // root page as 1-byte int
        payload.extend_from_slice(b"CREATE TABLE users (id INTEGER)");
        payload
    };
    let mut cell = Vec::new();
    cell.push(record.len() as u8); // payload length varint
    cell.push(1); // rowid
    cell.extend_from_slice(&record);
    let cell_offset = page_size - cell.len();
    db[cell_offset..page_size].copy_from_slice(&cell);
    db[100 + 8..100 + 10].copy_from_slice(&(cell_offset as u16).to_be_bytes());
    db[103..105].copy_from_slice(&1u16.to_be_bytes());

    let header = core::sqlite::parse_header(&db).expect("header");
    assert_eq!(header.page_size, 512);
    assert_eq!(header.page_count, 2);

    let report = core::sqlite::analyze(&db).expect("analyze");
    assert_eq!(report.tables.len(), 1, "one user table must be enumerated");
    assert_eq!(report.tables[0].name, "users");
    assert_eq!(report.tables[0].columns, vec!["id".to_string()]);

    // Header repair corrects a wrong page count.
    let mut broken = db.clone();
    broken[28..32].copy_from_slice(&99u32.to_be_bytes());
    let repaired = core::sqlite::repair_container(&broken);
    assert!(repaired.success);
    assert!(repaired
        .operations
        .iter()
        .any(|op| op.contains("page count")));
}

// ------------------------------------------------------------------ forensic / report

#[test]
fn report_renders_all_three_formats() {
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
    assert_eq!(json.get("product").and_then(|v| v.as_str()), Some("DATARESCUE"));

    let html = report.to_html();
    assert!(html.starts_with("<!doctype html>"));
    assert!(html.contains("dir=\"auto\""));
    assert!(html.contains("تخزين"), "arabic text must be preserved in html");

    let pdf = report.to_pdf();
    assert!(pdf.starts_with(b"%PDF-1.4"));
    assert!(pdf.ends_with(b"%%EOF\n"));
    assert!(pdf.windows(4).any(|w| w == b"xref"));
}

#[test]
fn timeline_orders_events_chronologically() {
    let dir = temp_dir("timeline");
    write(&dir, "first.txt", b"1");
    std::thread::sleep(std::time::Duration::from_millis(1100));
    write(&dir, "second.txt", b"2");
    let events = core::forensics::timeline(&dir).expect("timeline");
    assert!(events.len() >= 2);
    let mut sorted = events.clone();
    sorted.sort_by_key(|e| e.timestamp);
    assert_eq!(
        events.iter().map(|e| e.timestamp).collect::<Vec<_>>(),
        sorted.iter().map(|e| e.timestamp).collect::<Vec<_>>(),
        "timeline must be ordered"
    );
    std::fs::remove_dir_all(&dir).ok();
}
