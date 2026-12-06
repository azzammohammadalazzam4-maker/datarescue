//! Command implementations for the `datarescue` CLI.
//!
//! Every mutating command writes an audit entry. Analysis commands open the
//! source read-only and never write next to it unless the user names an output
//! directory.

use datarescue_core as core;
use core::json::Json;
use core::model::{Candidate, Finding, VerificationClass};
use core::security::AuditLog;
use core::signatures::Format;
use std::path::{Path, PathBuf};

pub const EXIT_OK: i32 = 0;
pub const EXIT_USAGE: i32 = 1;
pub const EXIT_FAILURE: i32 = 2;
pub const EXIT_UNVERIFIED: i32 = 3;
pub const EXIT_REFUSED: i32 = 4;

pub struct Context {
    pub json: bool,
    /// Suppresses stdout when the same command implementation is called by the
    /// local HTTP server instead of a terminal.
    pub quiet: bool,
}

impl Context {
    pub fn emit(&self, value: &Json) {
        if self.json && !self.quiet {
            println!("{}", value.pretty());
        }
    }
    pub fn info(&self, text: impl AsRef<str>) {
        if !self.json && !self.quiet {
            println!("{}", text.as_ref());
        }
    }
    pub fn warn(&self, text: impl AsRef<str>) {
        eprintln!("warning: {}", text.as_ref());
    }
    pub fn audit(&self, action: &str, fields: Vec<(&str, Json)>) {
        let log = AuditLog::new(AuditLog::default_path());
        let _ = log.record(action, fields);
    }
}

fn default_destination() -> PathBuf {
    let settings = core::store::Settings::load();
    let configured = PathBuf::from(settings.default_destination);
    if configured.as_os_str().is_empty() {
        PathBuf::from("datarescue-recovered")
    } else {
        configured
    }
}

// ---------------------------------------------------------------- devices

pub fn devices(ctx: &Context, image: Option<&str>) -> i32 {
    let mut list = core::storage::discover_devices();
    let mut images: Vec<Json> = Vec::new();
    if let Some(path) = image {
        match core::storage::Source::open(path) {
            Ok(source) => {
                let fs = core::filesystem::analyze(&source);
                images.push(Json::obj(vec![
                    ("path", Json::from(path)),
                    ("size", Json::Uint(source.size)),
                    (
                        "filesystem",
                        match &fs {
                            Ok(report) => report.to_json(),
                            Err(e) => Json::obj(vec![("error", Json::from(e.as_str()))]),
                        },
                    ),
                ]));
            }
            Err(e) => {
                eprintln!("error: {e}");
                return EXIT_FAILURE;
            }
        }
    }

    ctx.emit(&Json::obj(vec![
        (
            "devices",
            Json::arr(list.drain(..).map(|d| d.to_json())),
        ),
        ("images", Json::Arr(images.clone())),
    ]));

    if !ctx.json {
        println!("{:<6} {:<26} {:<10} {:<8} {:<12} {:<10}", "ID", "VOLUME", "FS", "TYPE", "SIZE", "HEALTH");
        for device in core::storage::discover_devices() {
            println!(
                "{:<6} {:<26} {:<10} {:<8} {:<12} {:<10}",
                device.id,
                truncate(&device.name, 26),
                truncate(&device.filesystem, 10),
                device.kind,
                core::util::human_bytes(device.total_bytes),
                device.health.status
            );
        }
        if let Some(image_json) = images.first() {
            println!("\nimage: {}", image_json.get("path").and_then(|v| v.as_str()).unwrap_or(""));
            if let Some(fs) = image_json.get("filesystem") {
                if let Some(kind) = fs.get("kind").and_then(|v| v.as_str()) {
                    println!(
                        "  filesystem: {} ({})",
                        kind,
                        fs.get("version").and_then(|v| v.as_str()).unwrap_or("")
                    );
                } else if let Some(err) = fs.get("error").and_then(|v| v.as_str()) {
                    println!("  filesystem: unrecognised ({err})");
                }
            }
        }
    }
    EXIT_OK
}

fn truncate(text: &str, width: usize) -> String {
    if text.chars().count() <= width {
        text.to_string()
    } else {
        let mut out: String = text.chars().take(width.saturating_sub(1)).collect();
        out.push('…');
        out
    }
}

// ---------------------------------------------------------------- analyze

pub fn analyze(ctx: &Context, source_path: &str) -> i32 {
    let source = match core::storage::Source::open(source_path) {
        Ok(s) => s,
        Err(e) => {
            eprintln!("error: {e}");
            return EXIT_FAILURE;
        }
    };

    // A directory means "inspect everything inside".
    if !source.is_device && Path::new(source_path).is_dir() {
        return analyze_directory(ctx, Path::new(source_path));
    }

    let inspection = match core::inspect::inspect_file(&source.path) {
        Ok(i) => i,
        Err(e) => {
            // Not a recognisable file: fall back to filesystem analysis.
            match core::filesystem::analyze(&source) {
                Ok(report) => {
                    ctx.emit(&report.to_json());
                    if !ctx.json {
                        print_filesystem_report(&report);
                    }
                    return EXIT_OK;
                }
                Err(fs_err) => {
                    eprintln!("error: {e}; also not a filesystem: {fs_err}");
                    return EXIT_FAILURE;
                }
            }
        }
    };
    let bytes = std::fs::read(&source.path).unwrap_or_default();
    let corruption = core::corruption::analyze_bytes(&inspection, &bytes);
    let plan = core::intelligence::plan(&inspection, Some(&corruption));
    let dra = core::dra::analyze(inspection.detected, &bytes, None);

    ctx.emit(&Json::obj(vec![
        ("inspection", inspection.to_json()),
        ("corruption", corruption.to_json()),
        ("plan", plan.to_json()),
        ("dra", dra.to_json()),
    ]));

    if !ctx.json {
        println!("{}", inspection.path);
        println!("  format      : {}", inspection.detected.name());
        println!("  size        : {} ({} bytes)", core::util::human_bytes(inspection.size), inspection.size);
        println!("  sha256      : {}", inspection.sha256);
        println!("  state       : {}", inspection.summary());
        if !inspection.validation.details.is_empty() {
            println!("  details     :");
            for (key, value) in &inspection.validation.details {
                println!("    {key:22} {value}");
            }
        }
        if !corruption.findings.is_empty() {
            println!("  findings    :");
            for finding in &corruption.findings {
                println!(
                    "    [{}] {} — {}",
                    finding.severity.as_str(),
                    finding.message,
                    finding.evidence
                );
            }
        }
        println!("  feasibility : {}", plan.feasibility);
        println!("  dra         : {}", dra.explanation);
    }
    EXIT_OK
}

fn analyze_directory(ctx: &Context, dir: &Path) -> i32 {
    let manifest = match core::integrity::create_manifest(dir, 16) {
        Ok(m) => m,
        Err(e) => {
            eprintln!("error: {e}");
            return EXIT_FAILURE;
        }
    };
    let mut results = Vec::new();
    for entry in &manifest.entries {
        let path = dir.join(&entry.path);
        if let Ok(inspection) = core::inspect::inspect_file(&path) {
            results.push(Json::obj(vec![
                ("path", Json::from(entry.path.as_str())),
                ("format", Json::from(inspection.detected.name())),
                ("valid", Json::Bool(inspection.validation.valid)),
                ("partial", Json::Bool(inspection.validation.partial)),
                ("sha256", Json::from(inspection.sha256.as_str())),
            ]));
            if !ctx.json {
                println!(
                    "{:<8} {:<10} {}",
                    if inspection.validation.valid {
                        "ok"
                    } else if inspection.validation.partial {
                        "partial"
                    } else {
                        "damaged"
                    },
                    inspection.detected.name(),
                    entry.path
                );
            }
        }
    }
    ctx.emit(&Json::obj(vec![
        ("directory", Json::from(dir.to_string_lossy().to_string())),
        ("files", Json::arr(results)),
    ]));
    EXIT_OK
}

fn print_filesystem_report(report: &core::model::FilesystemReport) {
    println!("filesystem : {} ({})", report.kind, report.version);
    println!("label      : {}", report.label);
    println!("source     : {}", report.source);
    println!(
        "geometry   : {} byte sectors, {} sectors/cluster, cluster {}",
        report.geometry.bytes_per_sector,
        report.geometry.sectors_per_cluster,
        core::util::human_bytes(report.geometry.cluster_size as u64)
    );
    println!("volume size: {}", core::util::human_bytes(report.geometry.total_bytes));
    for finding in &report.findings {
        println!(
            "  [{}] {} — {}",
            finding.severity.as_str(),
            finding.message,
            finding.evidence
        );
    }
}

// ---------------------------------------------------------------- scan

pub struct ScanOptions {
    pub output: Option<PathBuf>,
    pub limit: usize,
    pub formats: Option<Vec<Format>>,
    pub include_text: bool,
    pub no_filesystem: bool,
}

pub fn scan(ctx: &Context, source_path: &str, options: &ScanOptions) -> i32 {
    let source = match core::storage::Source::open(source_path) {
        Ok(s) => s,
        Err(e) => {
            eprintln!("error: {e}");
            return EXIT_FAILURE;
        }
    };
    let mut candidates: Vec<Candidate> = Vec::new();
    let mut findings: Vec<Finding> = Vec::new();
    let mut filesystem_json = Json::Null;

    if !options.no_filesystem {
        if let Ok(report) = core::filesystem::analyze(&source) {
            let kind = report.kind.clone();
            filesystem_json = report.to_json();
            findings.extend(report.findings.iter().cloned());
            let mut fs_candidates = scan_filesystem(&source, &kind, options.limit);
            match fs_candidates.as_mut() {
                Ok(list) => candidates.append(list),
                Err(e) => findings.push(Finding::warning(
                    "FS_SCAN",
                    "Filesystem scan failed",
                    e.to_string(),
                )),
            }
        }
    }

    let mut carve_options = core::carve::CarveOptions::default();
    carve_options.limit = options.limit.saturating_sub(candidates.len()).max(1);
    carve_options.include_text = options.include_text;
    if let Some(formats) = &options.formats {
        carve_options.formats = formats.clone();
    }
    let mut last_reported = 0u64;
    let mut progress = |done: u64, total: u64| {
        if ctx.json {
            return;
        }
        if total == 0 {
            return;
        }
        let percent = done * 100 / total;
        if percent >= last_reported + 10 {
            last_reported = percent;
            eprint!("\rscanning… {percent}%");
        }
    };
    match core::carve::carve(&source.path, &carve_options, &mut progress) {
        Ok(mut carved) => {
            candidates.append(&mut carved);
            if !ctx.json {
                eprintln!("\rscanning… 100%");
            }
        }
        Err(e) => {
            findings.push(Finding::warning("CARVE_FAILED", "Signature carving failed", e));
        }
    }

    candidates.sort_by_key(|c| c.offset);

    ctx.emit(&Json::obj(vec![
        ("source", Json::from(source_path)),
        ("sourceSize", Json::Uint(source.size)),
        ("filesystem", filesystem_json),
        ("candidateCount", Json::Uint(candidates.len() as u64)),
        ("candidates", Json::arr(candidates.iter().map(|c| c.to_json()))),
        ("findings", Json::arr(findings.iter().map(|f| f.to_json()))),
    ]));

    if let Some(dir) = &options.output {
        if let Err(e) = std::fs::create_dir_all(dir) {
            eprintln!("error: cannot create {}: {e}", dir.display());
            return EXIT_FAILURE;
        }
        let doc = Json::obj(vec![
            ("source", Json::from(source_path)),
            ("candidates", Json::arr(candidates.iter().map(|c| c.to_json()))),
        ]);
        let path = dir.join("scan-candidates.json");
        if let Err(e) = std::fs::write(&path, doc.pretty()) {
            eprintln!("error: cannot write {}: {e}", path.display());
            return EXIT_FAILURE;
        }
        ctx.info(format!("candidates written to {}", path.display()));
    }

    ctx.audit(
        "scan",
        vec![
            ("source", Json::from(source_path)),
            ("candidates", Json::Uint(candidates.len() as u64)),
            ("readOnly", Json::Bool(true)),
        ],
    );
    let _ = core::store::append_history(
        "scans",
        Json::obj(vec![
            ("source", Json::from(source_path)),
            ("candidates", Json::Uint(candidates.len() as u64)),
        ]),
    );

    if !ctx.json {
        println!("source      : {source_path} ({})", core::util::human_bytes(source.size));
        println!("candidates  : {}", candidates.len());
        for candidate in candidates.iter().take(40) {
            println!(
                "  {:<10} {:<38} {:>12} @ {:<12} conf {:.2}",
                candidate.format,
                truncate(&candidate.name, 38),
                core::util::human_bytes(candidate.length),
                candidate.offset,
                candidate.confidence
            );
        }
        if candidates.len() > 40 {
            println!("  … {} more (use --json for the full list)", candidates.len() - 40);
        }
        for finding in &findings {
            println!("  [{}] {} — {}", finding.severity.as_str(), finding.message, finding.evidence);
        }
        if candidates.is_empty() {
            println!("\nNo recoverable candidates were found in the scanned region.");
            println!("This is a real result: either the data is gone, or the region was never written.");
        }
    }
    EXIT_OK
}

fn scan_filesystem(
    source: &core::storage::Source,
    kind: &str,
    limit: usize,
) -> Result<Vec<Candidate>, String> {
    if source.is_device {
        return Err(
            "filesystem-level recovery requires an image file; create one with `datarescue devices image`"
                .into(),
        );
    }
    match kind {
        "fat12" | "fat16" | "fat32" | "exfat" => {
            let mut volume = core::fat::FatVolume::open(&source.path)?;
            volume.scan_deleted(limit)
        }
        "ntfs" => {
            let mut volume = core::ntfs::NtfsVolume::open(&source.path)?;
            volume.scan_deleted(limit)
        }
        "ext" => {
            let mut volume = core::ext4::ExtVolume::open(&source.path)?;
            volume.scan_deleted(limit)
        }
        other => Err(format!("filesystem-level recovery is not implemented for '{other}'")),
    }
}

// ---------------------------------------------------------------- recover

pub struct RecoverOptions {
    pub destination: Option<PathBuf>,
    pub limit: usize,
    pub formats: Option<Vec<Format>>,
    pub include_text: bool,
    pub dry_run: bool,
}

pub fn recover(ctx: &Context, source_path: &str, options: &RecoverOptions) -> i32 {
    let destination = options.destination.clone().unwrap_or_else(default_destination);
    let source = match core::storage::Source::open(source_path) {
        Ok(s) => s,
        Err(e) => {
            eprintln!("error: {e}");
            return EXIT_FAILURE;
        }
    };

    // Safety: never write into the analysed source.
    if let Err(e) = core::security::ensure_separate_destination(&source.path, &destination) {
        eprintln!("refused: {e}");
        return EXIT_REFUSED;
    }

    let scan_options = ScanOptions {
        output: None,
        limit: options.limit,
        formats: options.formats.clone(),
        include_text: options.include_text,
        no_filesystem: false,
    };

    // Reuse the scan logic by collecting candidates through the same paths.
    let mut candidates: Vec<Candidate> = Vec::new();
    if let Ok(report) = core::filesystem::analyze(&source) {
        if let Ok(mut list) = scan_filesystem(&source, &report.kind, scan_options.limit) {
            candidates.append(&mut list);
        }
    }
    let mut carve_options = core::carve::CarveOptions::default();
    carve_options.limit = scan_options.limit;
    carve_options.include_text = options.include_text;
    if let Some(formats) = &options.formats {
        carve_options.formats = formats.clone();
    }
    let mut noop = |_: u64, _: u64| {};
    if let Ok(mut carved) = core::carve::carve(&source.path, &carve_options, &mut noop) {
        candidates.append(&mut carved);
    }

    if options.dry_run {
        ctx.emit(&Json::obj(vec![
            ("dryRun", Json::Bool(true)),
            ("destination", Json::from(destination.to_string_lossy().to_string())),
            ("candidates", Json::arr(candidates.iter().map(|c| c.to_json()))),
        ]));
        if !ctx.json {
            println!("dry run: {} candidate(s) would be recovered to {}", candidates.len(), destination.display());
        }
        return EXIT_OK;
    }

    if candidates.is_empty() {
        ctx.info("No recoverable candidates were found; nothing was written.");
        ctx.audit(
            "recover",
            vec![
                ("source", Json::from(source_path)),
                ("recovered", Json::Uint(0)),
                ("reason", Json::from("no candidates")),
            ],
        );
        return EXIT_OK;
    }

    let fat_volume = core::fat::FatVolume::open(&source.path).ok();
    let mut ntfs_volume = core::ntfs::NtfsVolume::open(&source.path).ok();
    let mut ext_volume = core::ext4::ExtVolume::open(&source.path).ok();

    let mut results = Vec::new();
    let mut verified = 0u64;
    let mut partial = 0u64;
    let mut failed = 0u64;
    let mut skipped = 0u64;
    let mut total = candidates.len();
    if total > options.limit {
        skipped = (total - options.limit) as u64;
        total = options.limit;
    }

    for candidate in candidates.iter().take(total) {
        let outcome: Result<(PathBuf, u64), String> = match candidate.source.as_str() {
            "fat-directory" => match fat_volume.as_ref() {
                Some(_) => {
                    // FatVolume needs &mut for reads; reopen per candidate is
                    // wasteful, so a mutable copy is used below.
                    let mut volume = match core::fat::FatVolume::open(&source.path) {
                        Ok(v) => v,
                        Err(e) => {
                            results.push(error_entry(candidate, &e));
                            failed += 1;
                            continue;
                        }
                    };
                    volume.extract(candidate, &destination)
                }
                None => Err("FAT volume could not be reopened".into()),
            },
            "ntfs-mft" => match ntfs_volume.as_mut() {
                Some(volume) => volume.extract(candidate, &destination),
                None => Err("NTFS volume could not be reopened".into()),
            },
            "ext-inode" => match ext_volume.as_mut() {
                Some(volume) => volume.extract(candidate, &destination),
                None => Err("ext volume could not be reopened".into()),
            },
            _ => core::carve::extract(candidate, &destination),
        };

        match outcome {
            Ok((path, written)) => {
                let verification = core::verify::verify_file(&path, &core::verify::VerifyOptions::default());
                let (class, checks) = match &verification {
                    Ok(v) => (v.class.as_str().to_string(), v.checks.len()),
                    Err(e) => {
                        results.push(Json::obj(vec![
                            ("candidate", candidate.to_json()),
                            ("written", Json::from(path.to_string_lossy().to_string())),
                            ("bytes", Json::Uint(written)),
                            ("verification", Json::from("could not verify")),
                            ("error", Json::from(e.as_str())),
                        ]));
                        failed += 1;
                        continue;
                    }
                };
                match verification.as_ref().map(|v| v.class) {
                    Ok(VerificationClass::Verified) | Ok(VerificationClass::Unverified) => verified += 1,
                    Ok(VerificationClass::PartiallyRecovered) => partial += 1,
                    _ => failed += 1,
                }
                results.push(Json::obj(vec![
                    ("candidate", candidate.to_json()),
                    ("written", Json::from(path.to_string_lossy().to_string())),
                    ("bytes", Json::Uint(written)),
                    ("verification", Json::from(class)),
                    ("checks", Json::Uint(checks as u64)),
                    ("sha256", Json::from(core::hash::sha256_file(&path).unwrap_or_default())),
                ]));
            }
            Err(e) => {
                failed += 1;
                results.push(error_entry(candidate, &e));
            }
        }
    }

    let summary = Json::obj(vec![
        ("source", Json::from(source_path)),
        ("destination", Json::from(destination.to_string_lossy().to_string())),
        ("attempted", Json::Uint(total as u64)),
        ("verified", Json::Uint(verified)),
        ("partiallyRecovered", Json::Uint(partial)),
        ("failed", Json::Uint(failed)),
        ("skipped", Json::Uint(skipped)),
        ("results", Json::Arr(results)),
    ]);
    ctx.emit(&summary);
    ctx.audit(
        "recover",
        vec![
            ("source", Json::from(source_path)),
            ("destination", Json::from(destination.to_string_lossy().to_string())),
            ("attempted", Json::Uint(total as u64)),
            ("verified", Json::Uint(verified)),
            ("failed", Json::Uint(failed)),
        ],
    );
    let _ = core::store::append_history(
        "recoveries",
        Json::obj(vec![
            ("source", Json::from(source_path)),
            ("destination", Json::from(destination.to_string_lossy().to_string())),
            ("verified", Json::Uint(verified)),
            ("partial", Json::Uint(partial)),
            ("failed", Json::Uint(failed)),
        ]),
    );

    if !ctx.json {
        println!("destination : {}", destination.display());
        println!("attempted   : {total}");
        println!("verified    : {verified}");
        println!("partial     : {partial}");
        println!("failed      : {failed}");
        if skipped > 0 {
            println!("skipped     : {skipped} (limit {})", options.limit);
        }
        if verified == 0 && partial == 0 {
            println!("\nNothing passed verification. The candidates exist as fragments but no");
            println!("complete file could be reconstructed from them.");
        }
    }

    if failed > 0 && verified == 0 {
        EXIT_UNVERIFIED
    } else {
        EXIT_OK
    }
}

fn error_entry(candidate: &Candidate, error: &str) -> Json {
    Json::obj(vec![
        ("candidate", candidate.to_json()),
        ("error", Json::from(error)),
        ("verification", Json::from("failed")),
    ])
}

// ---------------------------------------------------------------- reconstruct

pub fn reconstruct(ctx: &Context, file_path: &str, destination: Option<&str>) -> i32 {
    let path = Path::new(file_path);
    if !path.is_file() {
        eprintln!("error: not a file: {file_path}");
        return EXIT_FAILURE;
    }
    let result = match core::reconstruct::reconstruct_file(path) {
        Ok(r) => r,
        Err(e) => {
            eprintln!("error: {e}");
            return EXIT_FAILURE;
        }
    };
    if !result.success || result.bytes.is_empty() {
        ctx.emit(&Json::obj(vec![
            ("success", Json::Bool(false)),
            ("format", Json::from(result.format.name())),
            ("operations", Json::str_list(result.operations.clone())),
            ("findings", Json::arr(result.findings.iter().map(|f| f.to_json()))),
        ]));
        if !ctx.json {
            println!("reconstruction is not possible for this file:");
            for finding in &result.findings {
                println!("  {} — {}", finding.message, finding.evidence);
            }
        }
        return EXIT_FAILURE;
    }

    let out_dir = destination
        .map(PathBuf::from)
        .unwrap_or_else(default_destination);
    if let Err(e) = core::security::ensure_dir(&out_dir) {
        eprintln!("error: {e}");
        return EXIT_FAILURE;
    }
    let stem = path
        .file_stem()
        .map(|s| s.to_string_lossy().to_string())
        .unwrap_or_else(|| "recovered".into());
    let name = format!("{}-rebuilt.{}", stem, result.format.extension());
    if let Err(e) = core::security::safe_join(&out_dir, &name) {
        eprintln!("refused: {e}");
        return EXIT_REFUSED;
    }
    let target = core::util::unique_path(&out_dir, &crate::sanitize(&name));
    if let Err(e) = std::fs::write(&target, &result.bytes) {
        eprintln!("error: cannot write {}: {e}", target.display());
        return EXIT_FAILURE;
    }
    let verification = core::verify::verify_file(&target, &core::verify::VerifyOptions::default());
    let (class, sha) = match &verification {
        Ok(v) => (v.class.as_str().to_string(), v.sha256.clone()),
        Err(e) => (format!("verification error: {e}"), String::new()),
    };

    ctx.emit(&Json::obj(vec![
        ("success", Json::Bool(true)),
        ("format", Json::from(result.format.name())),
        ("written", Json::from(target.to_string_lossy().to_string())),
        ("bytes", Json::Uint(result.bytes.len() as u64)),
        ("operations", Json::str_list(result.operations.clone())),
        ("partial", Json::Bool(result.partial)),
        ("verification", Json::from(class.as_str())),
        ("sha256", Json::from(sha.as_str())),
        ("findings", Json::arr(result.findings.iter().map(|f| f.to_json()))),
    ]));
    ctx.audit(
        "reconstruct",
        vec![
            ("source", Json::from(file_path)),
            ("written", Json::from(target.to_string_lossy().to_string())),
            ("bytes", Json::Uint(result.bytes.len() as u64)),
        ],
    );

    if !ctx.json {
        println!("rebuilt  : {}", target.display());
        println!("format   : {}", result.format.name());
        println!("bytes    : {}", result.bytes.len());
        for op in &result.operations {
            println!("  operation: {op}");
        }
        for finding in &result.findings {
            println!("  [{}] {} — {}", finding.severity.as_str(), finding.message, finding.evidence);
        }
        println!("verify   : {class}");
        if result.partial {
            println!("\nThe rebuilt file is partial: it is readable but not complete.");
        }
    }
    EXIT_OK
}

// ---------------------------------------------------------------- verify

pub fn verify(ctx: &Context, file_path: &str, sha256: Option<&str>, reference: Option<&str>) -> i32 {
    let path = Path::new(file_path);
    let options = core::verify::VerifyOptions {
        expected_sha256: sha256,
        reference: reference.map(Path::new),
    };
    let verification = match core::verify::verify_file(path, &options) {
        Ok(v) => v,
        Err(e) => {
            eprintln!("error: {e}");
            return EXIT_FAILURE;
        }
    };
    ctx.emit(&Json::obj(vec![
        ("file", Json::from(file_path)),
        ("verification", verification.to_json()),
    ]));
    if !ctx.json {
        println!("file   : {file_path}");
        println!("sha256 : {}", verification.sha256);
        println!("size   : {}", core::util::human_bytes(verification.size));
        for (name, passed, detail) in &verification.checks {
            println!(
                "  [{}] {:<22} {}",
                if *passed { "pass" } else { "FAIL" },
                name,
                detail
            );
        }
        for finding in &verification.findings {
            println!("  note: {} — {}", finding.message, finding.evidence);
        }
        println!("result : {}", verification.class.as_str());
    }
    match verification.class {
        VerificationClass::Verified | VerificationClass::Unverified => EXIT_OK,
        VerificationClass::PartiallyRecovered => EXIT_UNVERIFIED,
        VerificationClass::Failed => EXIT_FAILURE,
    }
}

// ---------------------------------------------------------------- database

pub fn database(ctx: &Context, file_path: &str, export: Option<&str>) -> i32 {
    let path = Path::new(file_path);
    let bytes = match std::fs::read(path) {
        Ok(b) => b,
        Err(e) => {
            eprintln!("error: cannot read {}: {e}", path.display());
            return EXIT_FAILURE;
        }
    };
    let report = match core::sqlite::analyze(&bytes) {
        Ok(r) => r,
        Err(e) => {
            eprintln!("error: {e}");
            return EXIT_FAILURE;
        }
    };
    let mut exported = Vec::new();
    if let Some(dir) = export {
        let dir = PathBuf::from(dir);
        if let Err(e) = core::security::ensure_dir(&dir) {
            eprintln!("error: {e}");
            return EXIT_FAILURE;
        }
        for table in &report.tables {
            let safe = core::util::sanitize_name(&table.name);
            let csv_path = dir.join(format!("{}.csv", safe));
            let sql_path = dir.join(format!("{}.sql", safe));
            if let Err(e) = std::fs::write(&csv_path, core::sqlite::to_csv(table)) {
                eprintln!("error: write {}: {e}", csv_path.display());
                return EXIT_FAILURE;
            }
            let _ = std::fs::write(&sql_path, core::sqlite::to_sql(table));
            exported.push(Json::from(format!(
                "{}: {} row(s)",
                table.name,
                table.rows.len()
            )));
        }
        let rebuilt = core::sqlite::repair_container(&bytes);
        if rebuilt.success {
            let target = dir.join(format!(
                "{}-repaired.sqlite",
                path.file_stem()
                    .map(|s| s.to_string_lossy().to_string())
                    .unwrap_or_else(|| "database".into())
            ));
            let _ = std::fs::write(&target, &rebuilt.bytes);
        }
    }
    ctx.emit(&Json::obj(vec![
        ("report", report.to_json()),
        ("exported", Json::Arr(exported)),
    ]));
    if !ctx.json {
        if let Some(header) = &report.header {
            println!("page size   : {}", header.page_size);
            println!("pages       : {} header / {} present", header.page_count, report.pages_total);
            println!("freelist    : {} page(s)", header.freelist_count);
        }
        for table in &report.tables {
            println!(
                "table {:<24} {:>7} row(s){}",
                table.name,
                table.rows.len(),
                if table.orphan { "  [orphaned]" } else { "" }
            );
        }
        for finding in &report.findings {
            println!("  [{}] {} — {}", finding.severity.as_str(), finding.message, finding.evidence);
        }
        if let Some(dir) = export {
            println!("exports written to {dir}");
        }
    }
    ctx.audit(
        "database-recovery",
        vec![("source", Json::from(file_path)), ("pages", Json::Uint(report.pages_total as u64))],
    );
    EXIT_OK
}

// ---------------------------------------------------------------- dra

pub fn dra(ctx: &Context, file_path: &str, sha256: Option<&str>, out: Option<&str>) -> i32 {
    let path = Path::new(file_path);
    let bytes = match std::fs::read(path) {
        Ok(b) => b,
        Err(e) => {
            eprintln!("error: {e}");
            return EXIT_FAILURE;
        }
    };
    let format = core::signatures::detect(&bytes[..bytes.len().min(8192)]);
    let decision = core::dra::analyze(format, &bytes, sha256);
    let mut written = None;
    if let Some(dir) = out {
        if let Some(output) = decision.output() {
            let dir = PathBuf::from(dir);
            if let Err(e) = core::security::ensure_dir(&dir) {
                eprintln!("error: {e}");
                return EXIT_FAILURE;
            }
            let target = core::util::unique_path(
                &dir,
                &format!("{}-dra.{}", path.file_stem().unwrap_or_default().to_string_lossy(), format.extension()),
            );
            if let Err(e) = std::fs::write(&target, output) {
                eprintln!("error: {e}");
                return EXIT_FAILURE;
            }
            written = Some(target);
        }
    }
    ctx.emit(&Json::obj(vec![
        ("decision", decision.to_json()),
        (
            "written",
            match &written {
                Some(p) => Json::from(p.to_string_lossy().to_string()),
                None => Json::Null,
            },
        ),
    ]));
    if !ctx.json {
        println!("DRA decision for {}", path.display());
        println!("  {}", decision.explanation);
        for hypothesis in &decision.hypotheses {
            println!(
                "  {:<28} score {:.2} {}",
                hypothesis.strategy,
                hypothesis.score,
                if hypothesis.accepted { "ACCEPTED" } else { "rejected" }
            );
            if let Some(reason) = &hypothesis.rejection {
                println!("      reason: {reason}");
            }
            for evidence in &hypothesis.evidence {
                println!("      · {:<24} {}", evidence.name, evidence.observed);
            }
        }
        println!("  uncertainty:");
        for note in &decision.uncertainty {
            println!("    - {note}");
        }
        if let Some(path) = written {
            println!("  output: {}", path.display());
        }
    }
    ctx.audit("dra", vec![("source", Json::from(file_path))]);
    EXIT_OK
}

// ---------------------------------------------------------------- report

pub fn report(ctx: &Context, target: &str, out: &str, format: &str) -> i32 {
    let path = Path::new(target);
    let mut report = core::report::Report::new(
        &format!("DATARESCUE analysis — {}", path.file_name().unwrap_or_default().to_string_lossy()),
        &format!("{:x}", core::util::now_secs()),
    );

    if path.is_dir() {
        match core::integrity::create_manifest(path, 32) {
            Ok(manifest) => {
                let section = report.section("Directory");
                section.rows.push(("path".into(), path.to_string_lossy().to_string()));
                section.rows.push(("files".into(), manifest.entries.len().to_string()));
                section.rows.push((
                    "total size".into(),
                    core::util::human_bytes(manifest.entries.iter().map(|e| e.size).sum()),
                ));
                let mut damaged = 0;
                let overview = report.section("Files");
                for entry in &manifest.entries {
                    let file = path.join(&entry.path);
                    if let Ok(inspection) = core::inspect::inspect_file(&file) {
                        if !inspection.validation.valid {
                            damaged += 1;
                        }
                        overview.rows.push((
                            entry.path.clone(),
                            format!(
                                "{} · {} · {}",
                                inspection.detected.name(),
                                if inspection.validation.valid { "valid" } else { "damaged" },
                                inspection.sha256
                            ),
                        ));
                    }
                }
                if damaged > 0 {
                    report.next_steps.push(format!(
                        "{damaged} file(s) did not validate; run `datarescue analyze` on each and then `datarescue reconstruct`"
                    ));
                }
                report.findings.push(Finding::info(
                    "REPORT_DIRECTORY",
                    format!("{} file(s) inventoried", manifest.entries.len()),
                    "hashes were computed for every file",
                ));
            }
            Err(e) => {
                eprintln!("error: {e}");
                return EXIT_FAILURE;
            }
        }
    } else {
        match core::inspect::inspect_file(path) {
            Ok(inspection) => {
                let bytes = std::fs::read(path).unwrap_or_default();
                let corruption = core::corruption::analyze_bytes(&inspection, &bytes);
                let plan = core::intelligence::plan(&inspection, Some(&corruption));
                let section = report.section("Subject");
                section.rows.push(("path".into(), inspection.path.clone()));
                section.rows.push(("size".into(), core::util::human_bytes(inspection.size)));
                section.rows.push(("sha256".into(), inspection.sha256.clone()));
                section.rows.push(("format".into(), inspection.detected.name().into()));
                section.rows.push(("state".into(), inspection.summary()));
                let stats = report.section("Structure");
                for (key, value) in &corruption.statistics {
                    stats.rows.push((key.clone(), value.clone()));
                }
                let decision = report.section("Decision");
                decision.rows.push(("damage class".into(), plan.damage_class.clone()));
                decision.rows.push(("feasibility".into(), plan.feasibility.clone()));
                for rec in &plan.recommendations {
                    decision.rows.push((
                        rec.method.clone(),
                        format!(
                            "{} · {}",
                            if rec.applicable { "applicable" } else { "not applicable" },
                            rec.rationale
                        ),
                    ));
                }
                report.findings.extend(corruption.findings.iter().cloned());
                report.findings.extend(inspection.findings.iter().cloned());
                report.next_steps = plan.notes.clone();
                if corruption.reconstructable {
                    report.next_steps.push(
                        "run `datarescue reconstruct <file> --to <dir>` and verify the output".into(),
                    );
                }
            }
            Err(e) => {
                eprintln!("error: {e}");
                return EXIT_FAILURE;
            }
        }
    }

    let out_path = PathBuf::from(out);
    if let Some(parent) = out_path.parent() {
        if !parent.as_os_str().is_empty() {
            let _ = std::fs::create_dir_all(parent);
        }
    }
    let result = match format {
        "json" => std::fs::write(&out_path, report.to_json().pretty()),
        "pdf" => std::fs::write(&out_path, report.to_pdf()),
        _ => std::fs::write(&out_path, report.to_html()),
    };
    match result {
        Ok(_) => {
            ctx.emit(&Json::obj(vec![
                ("report", Json::from(out_path.to_string_lossy().to_string())),
                ("format", Json::from(format)),
            ]));
            ctx.info(format!("report written to {}", out_path.display()));
            ctx.audit(
                "report",
                vec![
                    ("subject", Json::from(target)),
                    ("report", Json::from(out_path.to_string_lossy().to_string())),
                ],
            );
            EXIT_OK
        }
        Err(e) => {
            eprintln!("error: cannot write {}: {e}", out_path.display());
            EXIT_FAILURE
        }
    }
}
