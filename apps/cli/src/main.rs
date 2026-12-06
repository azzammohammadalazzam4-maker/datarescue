//! DATARESCUE command-line interface.
//!
//! Exit codes
//!   0  success
//!   1  usage error
//!   2  operation failed
//!   3  verification did not pass
//!   4  refused for safety reasons

mod commands;
mod ops;
mod server;

use commands::Context;
use datarescue_core as core;
use datarescue_core::json::Json;
use datarescue_core::signatures::Format;
use std::collections::HashMap;
use std::path::PathBuf;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let code = run(&args);
    std::process::exit(code);
}

fn sanitize(name: &str) -> String {
    core::util::sanitize_name(name)
}

fn human_time(secs: u64) -> String {
    core::util::format_utc(secs)
}

struct Parsed {
    positionals: Vec<String>,
    flags: HashMap<String, String>,
    switches: Vec<String>,
}

impl Parsed {
    fn flag(&self, name: &str) -> Option<&str> {
        self.flags.get(name).map(|s| s.as_str())
    }
    fn switch(&self, name: &str) -> bool {
        self.switches.iter().any(|s| s == name)
    }
    fn positional(&self, index: usize) -> Option<&str> {
        self.positionals.get(index).map(|s| s.as_str())
    }
}

fn parse_args(args: &[String]) -> Parsed {
    let mut positionals = Vec::new();
    let mut flags = HashMap::new();
    let mut switches = Vec::new();
    let mut i = 0;
    while i < args.len() {
        let arg = &args[i];
        if let Some(rest) = arg.strip_prefix("--") {
            if let Some((key, value)) = rest.split_once('=') {
                flags.insert(key.to_string(), value.to_string());
            } else if i + 1 < args.len() && !args[i + 1].starts_with("--") && !args[i + 1].starts_with('-') {
                flags.insert(rest.to_string(), args[i + 1].clone());
                i += 1;
            } else {
                switches.push(rest.to_string());
            }
        } else if arg.starts_with('-') && arg.len() > 1 {
            switches.push(arg.trim_start_matches('-').to_string());
        } else {
            positionals.push(arg.clone());
        }
        i += 1;
    }
    Parsed {
        positionals,
        flags,
        switches,
    }
}

fn run(args: &[String]) -> i32 {
    let json_mode = args.iter().any(|a| a == "--json");
    let ctx = Context {
        json: json_mode,
        quiet: false,
    };
    if args.is_empty() || args.iter().any(|a| a == "--help" || a == "-h" || a == "help") {
        print_help();
        return if args.is_empty() { commands::EXIT_USAGE } else { commands::EXIT_OK };
    }
    let command = args[0].as_str();
    let rest: Vec<String> = args[1..]
        .iter()
        .filter(|a| a.as_str() != "--json")
        .cloned()
        .collect();
    let parsed = parse_args(&rest);

    match command {
        "version" | "--version" => {
            println!("{} {} — {}", core::PRODUCT, core::VERSION, core::SLOGAN);
            println!("local-first · read-only analysis · zero cloud dependency");
            commands::EXIT_OK
        }
        "devices" => {
            let image = parsed.flag("image").map(|s| s.to_string());
            if let (Some(source), Some(dest)) = (parsed.flag("source"), parsed.flag("to")) {
                return create_image(&ctx, source, dest);
            }
            commands::devices(&ctx, image.as_deref())
        }
        "image" => {
            let source = match parsed.positional(0) {
                Some(s) => s.to_string(),
                None => {
                    eprintln!("error: image requires a source (device path or file)");
                    return commands::EXIT_USAGE;
                }
            };
            let dest = match parsed.flag("to") {
                Some(d) => d.to_string(),
                None => {
                    eprintln!("error: --to <image file> is required");
                    return commands::EXIT_USAGE;
                }
            };
            create_image(&ctx, &source, &dest)
        }
        "analyze" => {
            let source = match parsed.positional(0) {
                Some(s) => s.to_string(),
                None => {
                    eprintln!("error: analyze requires a file, directory, image or device");
                    return commands::EXIT_USAGE;
                }
            };
            commands::analyze(&ctx, &source)
        }
        "scan" => {
            let source = match parsed.positional(0) {
                Some(s) => s.to_string(),
                None => {
                    eprintln!("error: scan requires a source");
                    return commands::EXIT_USAGE;
                }
            };
            let formats = parsed.flag("formats").map(parse_formats);
            let options = commands::ScanOptions {
                output: parsed.flag("output").map(PathBuf::from),
                limit: parsed.flag("limit").and_then(|v| v.parse().ok()).unwrap_or(2000),
                formats,
                include_text: parsed.switch("text"),
                no_filesystem: parsed.switch("no-filesystem"),
            };
            commands::scan(&ctx, &source, &options)
        }
        "recover" => {
            let source = match parsed.positional(0) {
                Some(s) => s.to_string(),
                None => {
                    eprintln!("error: recover requires a source");
                    return commands::EXIT_USAGE;
                }
            };
            let options = commands::RecoverOptions {
                destination: parsed.flag("to").map(PathBuf::from),
                limit: parsed.flag("limit").and_then(|v| v.parse().ok()).unwrap_or(200),
                formats: parsed.flag("formats").map(parse_formats),
                include_text: parsed.switch("text"),
                dry_run: parsed.switch("dry-run"),
            };
            commands::recover(&ctx, &source, &options)
        }
        "reconstruct" => {
            let file = match parsed.positional(0) {
                Some(s) => s.to_string(),
                None => {
                    eprintln!("error: reconstruct requires a file");
                    return commands::EXIT_USAGE;
                }
            };
            commands::reconstruct(&ctx, &file, parsed.flag("to"))
        }
        "verify" => {
            let file = match parsed.positional(0) {
                Some(s) => s.to_string(),
                None => {
                    eprintln!("error: verify requires a file");
                    return commands::EXIT_USAGE;
                }
            };
            commands::verify(&ctx, &file, parsed.flag("sha256"), parsed.flag("reference"))
        }
        "db" | "database" => {
            let file = match parsed.positional(0) {
                Some(s) => s.to_string(),
                None => {
                    eprintln!("error: db requires a SQLite file");
                    return commands::EXIT_USAGE;
                }
            };
            commands::database(&ctx, &file, parsed.flag("export"))
        }
        "dra" => {
            let file = match parsed.positional(0) {
                Some(s) => s.to_string(),
                None => {
                    eprintln!("error: dra requires a file");
                    return commands::EXIT_USAGE;
                }
            };
            commands::dra(&ctx, &file, parsed.flag("sha256"), parsed.flag("to"))
        }
        "report" => {
            let target = match parsed.positional(0) {
                Some(s) => s.to_string(),
                None => {
                    eprintln!("error: report requires a file or directory");
                    return commands::EXIT_USAGE;
                }
            };
            let format = parsed.flag("format").unwrap_or("html");
            let out = parsed
                .flag("out")
                .map(|s| s.to_string())
                .unwrap_or_else(|| {
                    let stamp = core::util::now_secs();
                    format!(
                        "{}/reports/report-{}.{}",
                        core::store::data_root().to_string_lossy(),
                        stamp,
                        format
                    )
                });
            commands::report(&ctx, &target, &out, format)
        }
        "integrity" => run_integrity(&ctx, &parsed),
        "backup" => run_backup(&ctx, &parsed),
        "restore" => {
            let label = parsed.flag("label").unwrap_or("default");
            let root = parsed
                .flag("root")
                .map(|s| s.to_string())
                .unwrap_or_else(|| {
                    core::store::data_root().join("backups").to_string_lossy().to_string()
                });
            let to = match parsed.flag("to") {
                Some(v) => v,
                None => {
                    eprintln!("error: restore requires --to <directory>");
                    return commands::EXIT_USAGE;
                }
            };
            ops::restore(&ctx, label, &root, to, parsed.flag("version"))
        }
        "forensics" => run_forensics(&ctx, &parsed),
        "status" => run_status(&ctx),
        "serve" => {
            let port = parsed
                .flag("port")
                .and_then(|v| v.parse().ok())
                .unwrap_or(8787u16);
            let ui = parsed
                .flag("ui")
                .map(PathBuf::from)
                .or_else(default_ui_dir);
            server::serve(port, ui)
        }
        other => {
            eprintln!("error: unknown command '{other}'");
            eprintln!("run `datarescue help` for the list of commands");
            commands::EXIT_USAGE
        }
    }
}

fn default_ui_dir() -> Option<PathBuf> {
    let candidates = [
        PathBuf::from("apps/desktop"),
        PathBuf::from("../desktop"),
        std::env::current_exe()
            .ok()
            .and_then(|p| p.parent().map(|p| p.join("ui")))
            .unwrap_or_else(|| PathBuf::from("ui")),
    ];
    candidates.into_iter().find(|p| p.exists())
}

fn parse_formats(value: &str) -> Vec<Format> {
    value
        .split(',')
        .map(|name| Format::from_name(name.trim()))
        .filter(|f| *f != Format::Unknown)
        .collect()
}

fn create_image(ctx: &Context, source: &str, destination: &str) -> i32 {
    let handle = match core::storage::Source::open(source) {
        Ok(h) => h,
        Err(e) => {
            eprintln!("error: {e}");
            return commands::EXIT_FAILURE;
        }
    };
    if let Err(e) = core::security::ensure_separate_destination(&handle.path, std::path::Path::new(destination)) {
        eprintln!("refused: {e}");
        return commands::EXIT_REFUSED;
    }
    let mut last = 0u64;
    let mut progress = |done: u64, total: u64| {
        if ctx.json || total == 0 {
            return;
        }
        let percent = done * 100 / total;
        if percent >= last + 5 {
            last = percent;
            eprint!("\rimaging… {percent}%");
            use std::io::Write;
            let _ = std::io::stderr().flush();
        }
    };
    match core::storage::create_image(&handle, std::path::Path::new(destination), &mut progress) {
        Ok(result) => {
            if !ctx.json {
                eprintln!("\rimaging… 100%");
            }
            ctx.emit(&result);
            if !ctx.json {
                println!(
                    "image    : {}",
                    result.get("image").and_then(|v| v.as_str()).unwrap_or("")
                );
                println!(
                    "bytes    : {}",
                    result.get("bytes").and_then(|v| v.as_u64()).unwrap_or(0)
                );
                println!(
                    "sha256   : {}",
                    result.get("sha256").and_then(|v| v.as_str()).unwrap_or("")
                );
                println!("\nWork from this image, not from the original device.");
            }
            ctx.audit(
                "image",
                vec![
                    ("source", Json::from(source)),
                    ("destination", Json::from(destination)),
                ],
            );
            commands::EXIT_OK
        }
        Err(e) => {
            eprintln!("error: {e}");
            commands::EXIT_FAILURE
        }
    }
}

fn run_integrity(ctx: &Context, parsed: &Parsed) -> i32 {
    let sub = parsed.positional(0).unwrap_or("");
    match sub {
        "manifest" => {
            let dir = match parsed.positional(1) {
                Some(d) => d.to_string(),
                None => {
                    eprintln!("error: integrity manifest requires a directory");
                    return commands::EXIT_USAGE;
                }
            };
            let out = parsed
                .flag("out")
                .map(|s| s.to_string())
                .unwrap_or_else(|| {
                    format!(
                        "{}/integrity/manifest-{}.json",
                        core::store::data_root().to_string_lossy(),
                        core::util::now_secs()
                    )
                });
            ops::integrity_manifest(ctx, &dir, &out)
        }
        "verify" => {
            let manifest = match parsed.flag("manifest") {
                Some(m) => m.to_string(),
                None => {
                    eprintln!("error: --manifest <file> is required");
                    return commands::EXIT_USAGE;
                }
            };
            ops::integrity_verify(ctx, &manifest)
        }
        "duplicates" => {
            let dir = match parsed.positional(1) {
                Some(d) => d.to_string(),
                None => {
                    eprintln!("error: integrity duplicates requires a directory");
                    return commands::EXIT_USAGE;
                }
            };
            ops::integrity_duplicates(ctx, &dir)
        }
        "schedule" => {
            let manifest = match parsed.flag("manifest") {
                Some(m) => m.to_string(),
                None => {
                    eprintln!("error: --manifest <file> is required");
                    return commands::EXIT_USAGE;
                }
            };
            let hours = parsed.flag("hours").and_then(|v| v.parse().ok()).unwrap_or(24);
            let out = parsed.flag("out").unwrap_or("integrity-schedule.json");
            ops::integrity_schedule(ctx, &manifest, hours, out)
        }
        _ => {
            eprintln!("error: unknown integrity subcommand '{sub}' (manifest, verify, duplicates, schedule)");
            commands::EXIT_USAGE
        }
    }
}

fn run_backup(ctx: &Context, parsed: &Parsed) -> i32 {
    let sub = parsed.positional(0).unwrap_or("");
    let root = parsed
        .flag("root")
        .map(|s| s.to_string())
        .unwrap_or_else(|| {
            core::store::data_root().join("backups").to_string_lossy().to_string()
        });
    let label = parsed.flag("label").unwrap_or("default");
    match sub {
        "create" => {
            let source = match parsed.positional(1) {
                Some(s) => s.to_string(),
                None => {
                    eprintln!("error: backup create requires a source directory");
                    return commands::EXIT_USAGE;
                }
            };
            ops::backup_create(ctx, &source, label, &root)
        }
        "list" => ops::backup_list(ctx, label, &root),
        "verify" => ops::backup_verify(ctx, label, &root, parsed.flag("version")),
        "prune" => {
            let keep = parsed.flag("keep").and_then(|v| v.parse().ok()).unwrap_or(5);
            ops::backup_prune(ctx, label, &root, keep, parsed.switch("execute"))
        }
        _ => {
            eprintln!("error: unknown backup subcommand '{sub}' (create, list, verify, prune)");
            commands::EXIT_USAGE
        }
    }
}

fn run_forensics(ctx: &Context, parsed: &Parsed) -> i32 {
    let sub = parsed.positional(0).unwrap_or("");
    match sub {
        "timeline" => {
            let dir = match parsed.positional(1) {
                Some(d) => d.to_string(),
                None => {
                    eprintln!("error: forensics timeline requires a directory");
                    return commands::EXIT_USAGE;
                }
            };
            ops::forensics_timeline(ctx, &dir, parsed.flag("out"))
        }
        "evidence" => {
            let bundle = match parsed.flag("bundle") {
                Some(b) => b.to_string(),
                None => {
                    eprintln!("error: --bundle <directory> is required");
                    return commands::EXIT_USAGE;
                }
            };
            let case = parsed.flag("case").unwrap_or("case-001");
            let files: Vec<String> = parsed.positionals.iter().skip(1).cloned().collect();
            if files.is_empty() {
                eprintln!("error: forensics evidence requires at least one file");
                return commands::EXIT_USAGE;
            }
            ops::forensics_evidence(ctx, &bundle, case, &files)
        }
        _ => {
            eprintln!("error: unknown forensics subcommand '{sub}' (timeline, evidence)");
            commands::EXIT_USAGE
        }
    }
}

fn run_status(ctx: &Context) -> i32 {
    let settings = core::store::Settings::load();
    let devices = core::storage::discover_devices();
    let scans = core::store::read_history("scans", 10);
    let recoveries = core::store::read_history("recoveries", 10);
    let backups = core::store::read_history("backups", 10);
    let doc = Json::obj(vec![
        ("product", Json::from(core::PRODUCT)),
        ("version", Json::from(core::VERSION)),
        ("dataRoot", Json::from(core::store::data_root().to_string_lossy().to_string())),
        ("auditLog", Json::from(core::security::AuditLog::default_path().to_string_lossy().to_string())),
        ("devices", Json::Uint(devices.len() as u64)),
        ("scanHistory", Json::Uint(scans.len() as u64)),
        ("recoveryHistory", Json::Uint(recoveries.len() as u64)),
        ("backupHistory", Json::Uint(backups.len() as u64)),
        ("settings", settings.to_json()),
    ]);
    ctx.emit(&doc);
    if !ctx.json {
        println!("{} {} — {}", core::PRODUCT, core::VERSION, core::SLOGAN);
        println!("data root  : {}", core::store::data_root().display());
        println!("audit log  : {}", core::security::AuditLog::default_path().display());
        println!("devices    : {}", devices.len());
        println!("scans      : {}", scans.len());
        println!("recoveries : {}", recoveries.len());
        println!("backups    : {}", backups.len());
        println!("language   : {}   theme: {}", settings.language, settings.theme);
        println!("destination: {}", settings.default_destination);
    }
    commands::EXIT_OK
}

fn print_help() {
    println!(
        "{product} {version} — {slogan}

USAGE
  datarescue <command> [arguments] [--json]

DISCOVERY
  devices [--image <path>]        list volumes, filesystems and health
  devices --source <dev> --to <f> create a read-only disk image
  image <source> --to <file>      image a device or file with SHA-256 proof
  analyze <path>                  inspect a file, directory, image or volume

RECOVERY
  scan <source> [--output <dir>]  find deleted entries and carved candidates
      [--limit N] [--formats pdf,png,...] [--text] [--no-filesystem]
  recover <source> [--to <dir>]   extract candidates into a separate destination
      [--limit N] [--dry-run]
  reconstruct <file> [--to <dir>] structurally repair one damaged file
  db <file> [--export <dir>]      recover SQLite rows and pages
  dra <file> [--sha256 <hash>]    run Data Reconstruction Analysis

VERIFICATION
  verify <file> [--sha256 <h>] [--reference <file>]
  integrity manifest <dir> [--out <file>]
  integrity verify --manifest <file>
  integrity duplicates <dir>
  integrity schedule --manifest <file> [--hours N] [--out <file>]

PROTECTION
  backup create <dir> [--label L] [--root R]
  backup list|verify [--label L] [--root R]
  restore --label L --to <dir> [--version vNNNN]
  backup prune --label L [--keep N] [--execute]

FORENSICS AND REPORTING
  forensics timeline <dir> [--out <file>]
  forensics evidence --bundle <dir> --case <id> <files...>
  report <path> [--format html|json|pdf] [--out <file>]

RUNTIME
  serve [--port 8787] [--ui <dir>]  local API + desktop UI (loopback only)
  status                            local state and history
  version                           build information
  help                              this message

SAFETY
  Analysis is read-only. Recovery never writes into the analysed source.
  Every mutating command is recorded in the audit log.

EXIT CODES
  0 success · 1 usage · 2 failure · 3 verification failed · 4 refused",
        product = core::PRODUCT,
        version = core::VERSION,
        slogan = core::SLOGAN
    );
}
