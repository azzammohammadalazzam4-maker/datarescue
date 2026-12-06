//! Integrity, backup and forensics command implementations.

use crate::commands::{Context, EXIT_FAILURE, EXIT_OK};
use datarescue_core as core;
use core::json::Json;
use std::path::{Path, PathBuf};

pub fn integrity_manifest(ctx: &Context, directory: &str, out: &str) -> i32 {
    let dir = Path::new(directory);
    if !dir.exists() {
        eprintln!("error: not a directory: {directory}");
        return EXIT_FAILURE;
    }
    match core::integrity::create_manifest(dir, 64) {
        Ok(manifest) => {
            let path = PathBuf::from(out);
            if let Err(e) = core::integrity::save_manifest(&manifest, &path) {
                eprintln!("error: {e}");
                return EXIT_FAILURE;
            }
            ctx.emit(&Json::obj(vec![
                ("manifest", Json::from(path.to_string_lossy().to_string())),
                ("entries", Json::Uint(manifest.entries.len() as u64)),
                (
                    "bytes",
                    Json::Uint(manifest.entries.iter().map(|e| e.size).sum()),
                ),
            ]));
            if !ctx.json {
                println!("manifest : {}", path.display());
                println!("entries  : {}", manifest.entries.len());
            }
            ctx.audit(
                "integrity-manifest",
                vec![
                    ("directory", Json::from(directory)),
                    ("entries", Json::Uint(manifest.entries.len() as u64)),
                ],
            );
            EXIT_OK
        }
        Err(e) => {
            eprintln!("error: {e}");
            EXIT_FAILURE
        }
    }
}

pub fn integrity_verify(ctx: &Context, manifest_path: &str) -> i32 {
    let manifest = match core::integrity::load_manifest(Path::new(manifest_path)) {
        Ok(m) => m,
        Err(e) => {
            eprintln!("error: {e}");
            return EXIT_FAILURE;
        }
    };
    match core::integrity::verify_manifest(&manifest) {
        Ok(report) => {
            ctx.emit(&report.to_json());
            if !ctx.json {
                println!("checked  : {}", report.checked);
                println!("verified : {}", report.verified);
                println!("modified : {}", report.modified.len());
                println!("missing  : {}", report.missing.len());
                println!("added    : {}", report.added.len());
                for entry in &report.modified {
                    println!("  modified: {}", entry.path);
                }
                for entry in &report.missing {
                    println!("  missing : {}", entry.path);
                }
                for entry in &report.added {
                    println!("  added   : {}", entry.path);
                }
            }
            if report.is_clean() {
                EXIT_OK
            } else {
                crate::commands::EXIT_UNVERIFIED
            }
        }
        Err(e) => {
            eprintln!("error: {e}");
            EXIT_FAILURE
        }
    }
}

pub fn integrity_duplicates(ctx: &Context, directory: &str) -> i32 {
    match core::integrity::find_duplicates(Path::new(directory)) {
        Ok(groups) => {
            ctx.emit(&Json::arr(groups.iter().map(|g| {
                Json::obj(vec![
                    ("sha256", Json::from(g.sha256.as_str())),
                    ("size", Json::Uint(g.size)),
                    ("paths", Json::str_list(g.paths.clone())),
                    ("wastedBytes", Json::Uint(g.wasted_bytes)),
                ])
            })));
            if !ctx.json {
                if groups.is_empty() {
                    println!("No duplicate content found.");
                }
                for group in &groups {
                    println!(
                        "{} × {} ({}) — {} reclaimable",
                        group.paths.len(),
                        core::util::human_bytes(group.size),
                        &group.sha256[..16],
                        core::util::human_bytes(group.wasted_bytes)
                    );
                    for path in &group.paths {
                        println!("    {path}");
                    }
                }
            }
            EXIT_OK
        }
        Err(e) => {
            eprintln!("error: {e}");
            EXIT_FAILURE
        }
    }
}

pub fn integrity_schedule(ctx: &Context, manifest: &str, hours: u32, out: &str) -> i32 {
    let exe = std::env::current_exe()
        .map(|p| p.to_string_lossy().to_string())
        .unwrap_or_else(|_| "datarescue".into());
    let plan = core::integrity::schedule_plan(Path::new(manifest), hours, &exe);
    if let Err(e) = std::fs::write(out, plan.pretty()) {
        eprintln!("error: cannot write {out}: {e}");
        return EXIT_FAILURE;
    }
    ctx.emit(&plan);
    if !ctx.json {
        println!("schedule plan written to {out}");
        println!("DATARESCUE does not register background tasks; run the command for your platform yourself.");
    }
    EXIT_OK
}

pub fn backup_create(ctx: &Context, source: &str, label: &str, root: &str) -> i32 {
    let engine = core::backup::BackupEngine::new(root);
    match engine.backup(Path::new(source), label) {
        Ok(snapshot) => {
            ctx.emit(&snapshot.to_json());
            if !ctx.json {
                println!("version  : {}", snapshot.version);
                println!("label    : {label}");
                println!("root     : {root}");
                println!("files    : {}", snapshot.entries.len());
                for note in &snapshot.notes {
                    println!("  {note}");
                }
            }
            ctx.audit(
                "backup",
                vec![
                    ("source", Json::from(source)),
                    ("label", Json::from(label)),
                    ("version", Json::from(snapshot.version.as_str())),
                ],
            );
            let _ = core::store::append_history(
                "backups",
                Json::obj(vec![
                    ("source", Json::from(source)),
                    ("label", Json::from(label)),
                    ("version", Json::from(snapshot.version.as_str())),
                ]),
            );
            EXIT_OK
        }
        Err(e) => {
            eprintln!("error: {e}");
            EXIT_FAILURE
        }
    }
}

pub fn backup_list(ctx: &Context, label: &str, root: &str) -> i32 {
    let engine = core::backup::BackupEngine::new(root);
    match engine.versions(label) {
        Ok(snapshots) => {
            ctx.emit(&Json::arr(snapshots.iter().map(|s| s.to_json())));
            if !ctx.json {
                if snapshots.is_empty() {
                    println!("No backups for label '{label}'.");
                }
                for snapshot in &snapshots {
                    println!(
                        "{}  {:>28}  {} file(s)",
                        snapshot.version,
                        crate::human_time(snapshot.created_utc),
                        snapshot.entries.len()
                    );
                }
            }
            EXIT_OK
        }
        Err(e) => {
            eprintln!("error: {e}");
            EXIT_FAILURE
        }
    }
}

pub fn backup_verify(ctx: &Context, label: &str, root: &str, version: Option<&str>) -> i32 {
    let engine = core::backup::BackupEngine::new(root);
    match engine.verify(label, version) {
        Ok((ok, problems)) => {
            ctx.emit(&Json::obj(vec![
                ("verified", Json::Uint(ok as u64)),
                ("problems", Json::str_list(problems.clone())),
            ]));
            if !ctx.json {
                println!("verified objects : {ok}");
                for problem in &problems {
                    println!("  problem: {problem}");
                }
            }
            if problems.is_empty() {
                EXIT_OK
            } else {
                crate::commands::EXIT_UNVERIFIED
            }
        }
        Err(e) => {
            eprintln!("error: {e}");
            EXIT_FAILURE
        }
    }
}

pub fn restore(ctx: &Context, label: &str, root: &str, to: &str, version: Option<&str>) -> i32 {
    let destination = Path::new(to);
    if let Err(e) = core::security::ensure_separate_destination(Path::new(root), destination) {
        // Restoring outside the backup root is normal; only refuse writing into it.
        if destination.starts_with(Path::new(root)) {
            eprintln!("refused: {e}");
            return crate::commands::EXIT_REFUSED;
        }
    }
    let engine = core::backup::BackupEngine::new(root);
    match engine.restore(label, version, destination) {
        Ok((restored, problems)) => {
            ctx.emit(&Json::obj(vec![
                ("restored", Json::Uint(restored as u64)),
                ("problems", Json::str_list(problems.clone())),
                ("destination", Json::from(to)),
            ]));
            if !ctx.json {
                println!("restored : {restored} file(s) to {to}");
                for problem in &problems {
                    println!("  problem: {problem}");
                }
            }
            ctx.audit(
                "restore",
                vec![
                    ("label", Json::from(label)),
                    ("destination", Json::from(to)),
                    ("restored", Json::Uint(restored as u64)),
                ],
            );
            if problems.is_empty() {
                EXIT_OK
            } else {
                crate::commands::EXIT_UNVERIFIED
            }
        }
        Err(e) => {
            eprintln!("error: {e}");
            EXIT_FAILURE
        }
    }
}

pub fn backup_prune(ctx: &Context, label: &str, root: &str, keep: usize, execute: bool) -> i32 {
    let engine = core::backup::BackupEngine::new(root);
    if !execute {
        let snapshots = engine.versions(label).unwrap_or_default();
        let removable = snapshots.len().saturating_sub(keep);
        ctx.emit(&Json::obj(vec![
            ("dryRun", Json::Bool(true)),
            ("versions", Json::Uint(snapshots.len() as u64)),
            ("wouldRemove", Json::Uint(removable as u64)),
            ("keep", Json::Uint(keep as u64)),
        ]));
        ctx.info(format!(
            "retention preview: {} version(s) present, {removable} would be removed (keep {keep}). Re-run with --execute to apply.",
            snapshots.len()
        ));
        return EXIT_OK;
    }
    match engine.prune(label, keep) {
        Ok(log) => {
            ctx.emit(&Json::str_list(log.clone()));
            for line in &log {
                ctx.info(line);
            }
            ctx.audit(
                "backup-prune",
                vec![("label", Json::from(label)), ("keep", Json::Uint(keep as u64))],
            );
            EXIT_OK
        }
        Err(e) => {
            eprintln!("error: {e}");
            EXIT_FAILURE
        }
    }
}

pub fn forensics_timeline(ctx: &Context, directory: &str, out: Option<&str>) -> i32 {
    match core::forensics::timeline(Path::new(directory)) {
        Ok(events) => {
            let doc = core::forensics::timeline_to_json(&events);
            if let Some(path) = out {
                if let Err(e) = std::fs::write(path, doc.pretty()) {
                    eprintln!("error: cannot write {path}: {e}");
                    return EXIT_FAILURE;
                }
            }
            ctx.emit(&doc);
            if !ctx.json {
                println!("{} event(s)", events.len());
                for event in events.iter().take(50) {
                    println!(
                        "  {}  {:<18} {}",
                        event.timestamp_utc, event.kind, event.path
                    );
                }
                if events.len() > 50 {
                    println!("  … {} more", events.len() - 50);
                }
            }
            EXIT_OK
        }
        Err(e) => {
            eprintln!("error: {e}");
            EXIT_FAILURE
        }
    }
}

pub fn forensics_evidence(ctx: &Context, bundle: &str, case_id: &str, files: &[String]) -> i32 {
    let paths: Vec<PathBuf> = files.iter().map(PathBuf::from).collect();
    match core::forensics::export_evidence(&paths, Path::new(bundle), case_id) {
        Ok(items) => {
            ctx.emit(&Json::arr(items.iter().map(|i| {
                Json::obj(vec![
                    ("original", Json::from(i.original.as_str())),
                    ("bundled", Json::from(i.bundled.as_str())),
                    ("sha256", Json::from(i.sha256_after.as_str())),
                    ("verified", Json::Bool(i.preserved)),
                ])
            })));
            if !ctx.json {
                println!("bundle: {bundle}");
                for item in &items {
                    println!(
                        "  [{}] {} -> {}",
                        if item.preserved { "verified" } else { "MISMATCH" },
                        item.original,
                        item.bundled
                    );
                }
            }
            ctx.audit(
                "evidence-export",
                vec![
                    ("bundle", Json::from(bundle)),
                    ("caseId", Json::from(case_id)),
                    ("files", Json::Uint(items.len() as u64)),
                ],
            );
            if items.iter().all(|i| i.preserved) {
                EXIT_OK
            } else {
                crate::commands::EXIT_UNVERIFIED
            }
        }
        Err(e) => {
            eprintln!("error: {e}");
            EXIT_FAILURE
        }
    }
}
