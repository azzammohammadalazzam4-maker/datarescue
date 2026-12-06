//! Local HTTP API used by the desktop UI.
//!
//! Binds to loopback only. Requests are handled one per thread with bounded
//! sizes; every mutating endpoint applies the same safety rules as the CLI.

use datarescue_core as core;
use core::json::{self, Json};
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::Arc;

const MAX_BODY: usize = 1024 * 1024;

pub fn serve(port: u16, ui_dir: Option<PathBuf>) -> i32 {
    let listener = match TcpListener::bind(("127.0.0.1", port)) {
        Ok(l) => l,
        Err(e) => {
            eprintln!("error: cannot bind 127.0.0.1:{port}: {e}");
            return crate::commands::EXIT_FAILURE;
        }
    };
    let actual_port = listener.local_addr().map(|a| a.port()).unwrap_or(port);
    println!("DATARESCUE local API listening on http://127.0.0.1:{actual_port}");
    println!("Open the desktop UI from the same address, or press Ctrl+C to stop.");
    let ui = ui_dir.map(Arc::new);
    for stream in listener.incoming() {
        match stream {
            Ok(stream) => {
                let ui = ui.clone();
                std::thread::spawn(move || {
                    let ui_path = ui.as_deref().map(|p| p.as_path());
                    let _ = handle_connection(stream, ui_path);
                });
            }
            Err(e) => eprintln!("connection error: {e}"),
        }
    }
    crate::commands::EXIT_OK
}

struct Request {
    method: String,
    path: String,
    query: Vec<(String, String)>,
    body: Vec<u8>,
}

fn handle_connection(mut stream: TcpStream, ui: Option<&Path>) -> std::io::Result<()> {
    stream.set_read_timeout(Some(std::time::Duration::from_secs(20)))?;
    let mut buffer = Vec::new();
    let mut chunk = [0u8; 8192];
    // Read headers.
    let header_end;
    loop {
        let n = stream.read(&mut chunk)?;
        if n == 0 {
            return Ok(());
        }
        buffer.extend_from_slice(&chunk[..n]);
        if let Some(pos) = find_subsequence(&buffer, b"\r\n\r\n") {
            header_end = pos + 4;
            break;
        }
        if buffer.len() > 64 * 1024 {
            return write_response(&mut stream, 431, "text/plain", b"headers too large");
        }
    }
    let head = String::from_utf8_lossy(&buffer[..header_end]).to_string();
    let mut lines = head.lines();
    let request_line = lines.next().unwrap_or("");
    let mut parts = request_line.split_whitespace();
    let method = parts.next().unwrap_or("GET").to_string();
    let target = parts.next().unwrap_or("/").to_string();
    let mut content_length = 0usize;
    for line in lines {
        let lower = line.to_ascii_lowercase();
        if let Some(value) = lower.strip_prefix("content-length:") {
            content_length = value.trim().parse().unwrap_or(0);
        }
    }
    if content_length > MAX_BODY {
        return write_response(&mut stream, 413, "application/json", b"{\"error\":\"body too large\"}");
    }
    let mut body = buffer[header_end..].to_vec();
    while body.len() < content_length {
        let n = stream.read(&mut chunk)?;
        if n == 0 {
            break;
        }
        body.extend_from_slice(&chunk[..n]);
    }
    body.truncate(content_length);

    let (path, query) = split_target(&target);
    let request = Request {
        method,
        path,
        query,
        body,
    };

    let (status, content_type, payload) = route(request, ui);
    write_response(&mut stream, status, &content_type, &payload)
}

fn write_response(
    stream: &mut TcpStream,
    status: u16,
    content_type: &str,
    body: &[u8],
) -> std::io::Result<()> {
    let reason = match status {
        200 => "OK",
        400 => "Bad Request",
        404 => "Not Found",
        405 => "Method Not Allowed",
        413 => "Payload Too Large",
        431 => "Request Header Fields Too Large",
        500 => "Internal Server Error",
        _ => "Error",
    };
    let header = format!(
        "HTTP/1.1 {status} {reason}\r\nContent-Type: {content_type}\r\nContent-Length: {}\r\nCache-Control: no-store\r\nX-Content-Type-Options: nosniff\r\nConnection: close\r\n\r\n",
        body.len()
    );
    stream.write_all(header.as_bytes())?;
    stream.write_all(body)?;
    stream.flush()
}

fn find_subsequence(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    haystack
        .windows(needle.len())
        .position(|window| window == needle)
}

fn split_target(target: &str) -> (String, Vec<(String, String)>) {
    let mut parts = target.splitn(2, '?');
    let path = parts.next().unwrap_or("/").to_string();
    let mut query = Vec::new();
    if let Some(raw) = parts.next() {
        for pair in raw.split('&') {
            if pair.is_empty() {
                continue;
            }
            let mut kv = pair.splitn(2, '=');
            let key = kv.next().unwrap_or("").to_string();
            let value = kv.next().unwrap_or("").to_string();
            query.push((percent_decode(&key), percent_decode(&value)));
        }
    }
    (path, query)
}

fn percent_decode(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'%' if i + 2 < bytes.len() => {
                let hex = std::str::from_utf8(&bytes[i + 1..i + 3]).unwrap_or("");
                match u8::from_str_radix(hex, 16) {
                    Ok(value) => {
                        out.push(value);
                        i += 3;
                    }
                    Err(_) => {
                        out.push(bytes[i]);
                        i += 1;
                    }
                }
            }
            b'+' => {
                out.push(b' ');
                i += 1;
            }
            b => {
                out.push(b);
                i += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).to_string()
}

fn json_response(value: &Json) -> (u16, String, Vec<u8>) {
    (200, "application/json; charset=utf-8".into(), value.pretty().into_bytes())
}

fn error_response(status: u16, message: &str) -> (u16, String, Vec<u8>) {
    let body = Json::obj(vec![("error", Json::from(message))]).compact();
    (status, "application/json; charset=utf-8".into(), body.into_bytes())
}

fn route(request: Request, ui: Option<&Path>) -> (u16, String, Vec<u8>) {
    if request.path.starts_with("/api/") {
        return route_api(request);
    }
    serve_static(&request.path, ui)
}

fn body_json(request: &Request) -> Result<Json, String> {
    if request.body.is_empty() {
        return Ok(Json::Obj(Vec::new()));
    }
    let text = std::str::from_utf8(&request.body).map_err(|_| "body is not UTF-8".to_string())?;
    json::parse(text)
}

fn field_str(doc: &Json, key: &str) -> Option<String> {
    doc.get(key).and_then(|v| v.as_str()).map(|s| s.to_string())
}

fn route_api(request: Request) -> (u16, String, Vec<u8>) {
    match (request.method.as_str(), request.path.as_str()) {
        ("GET", "/api/status") => {
            let settings = core::store::Settings::load();
            let devices = core::storage::discover_devices();
            let scans = core::store::read_history("scans", 5);
            let recoveries = core::store::read_history("recoveries", 5);
            let json = Json::obj(vec![
                ("product", Json::from(core::PRODUCT)),
                ("slogan", Json::from(core::SLOGAN)),
                ("version", Json::from(core::VERSION)),
                ("dataRoot", Json::from(core::store::data_root().to_string_lossy().to_string())),
                ("deviceCount", Json::Uint(devices.len() as u64)),
                ("settings", settings.to_json()),
                ("recentScans", Json::Arr(scans)),
                ("recentRecoveries", Json::Arr(recoveries)),
            ]);
            json_response(&json)
        }
        ("GET", "/api/devices") => {
            let devices = core::storage::discover_devices();
            json_response(&Json::arr(devices.iter().map(|d| d.to_json())))
        }
        ("GET", "/api/settings") => json_response(&core::store::Settings::load().to_json()),
        ("POST", "/api/settings") => {
            let doc = match body_json(&request) {
                Ok(v) => v,
                Err(e) => return error_response(400, &e),
            };
            let mut settings = core::store::Settings::load();
            if let Some(lang) = field_str(&doc, "language") {
                settings.language = lang;
            }
            if let Some(theme) = field_str(&doc, "theme") {
                settings.theme = theme;
            }
            if let Some(dest) = field_str(&doc, "defaultDestination") {
                settings.default_destination = dest;
            }
            if let Some(flag) = doc.get("includeTextCarving").and_then(|v| v.as_bool()) {
                settings.include_text_carving = flag;
            }
            if let Some(limit) = doc.get("maxScanBytes").and_then(|v| v.as_u64()) {
                settings.max_scan_bytes = limit;
            }
            match settings.save() {
                Ok(_) => json_response(&settings.to_json()),
                Err(e) => error_response(500, &format!("cannot save settings: {e}")),
            }
        }
        ("GET", "/api/history") => {
            let stream = request
                .query
                .iter()
                .find(|(k, _)| k == "stream")
                .map(|(_, v)| v.clone())
                .unwrap_or_else(|| "scans".into());
            json_response(&Json::arr(core::store::read_history(&stream, 100)))
        }
        ("POST", "/api/analyze") => {
            let doc = match body_json(&request) {
                Ok(v) => v,
                Err(e) => return error_response(400, &e),
            };
            let source = match field_str(&doc, "source") {
                Some(s) => s,
                None => return error_response(400, "missing 'source'"),
            };
            let path = Path::new(&source);
            if !path.exists() {
                return error_response(404, "source does not exist");
            }
            if path.is_dir() {
                match core::integrity::create_manifest(path, 8) {
                    Ok(manifest) => {
                        return json_response(&Json::obj(vec![
                            ("directory", Json::from(source.as_str())),
                            ("files", Json::Uint(manifest.entries.len() as u64)),
                            (
                                "bytes",
                                Json::Uint(manifest.entries.iter().map(|e| e.size).sum()),
                            ),
                        ]))
                    }
                    Err(e) => return error_response(500, &e),
                }
            }
            match core::inspect::inspect_file(path) {
                Ok(inspection) => {
                    let bytes = std::fs::read(path).unwrap_or_default();
                    let corruption = core::corruption::analyze_bytes(&inspection, &bytes);
                    let plan = core::intelligence::plan(&inspection, Some(&corruption));
                    json_response(&Json::obj(vec![
                        ("inspection", inspection.to_json()),
                        ("corruption", corruption.to_json()),
                        ("plan", plan.to_json()),
                    ]))
                }
                Err(e) => {
                    // Fall back to filesystem analysis for images.
                    let source_handle = core::storage::Source::open(&source);
                    match source_handle {
                        Ok(handle) => match core::filesystem::analyze(&handle) {
                            Ok(report) => json_response(&Json::obj(vec![
                                ("filesystem", report.to_json()),
                            ])),
                            Err(fs_err) => error_response(400, &format!("{e}; {fs_err}")),
                        },
                        Err(open_err) => error_response(400, &open_err),
                    }
                }
            }
        }
        ("POST", "/api/scan") => {
            let doc = match body_json(&request) {
                Ok(v) => v,
                Err(e) => return error_response(400, &e),
            };
            let source = match field_str(&doc, "source") {
                Some(s) => s,
                None => return error_response(400, "missing 'source'"),
            };
            let limit = doc
                .get("limit")
                .and_then(|v| v.as_u64())
                .unwrap_or(500) as usize;
            let include_text = doc
                .get("includeText")
                .and_then(|v| v.as_bool())
                .unwrap_or(false);
            let handle = match core::storage::Source::open(&source) {
                Ok(h) => h,
                Err(e) => return error_response(404, &e),
            };
            let mut candidates = Vec::new();
            let mut filesystem = Json::Null;
            if let Ok(report) = core::filesystem::analyze(&handle) {
                filesystem = report.to_json();
                let kind = report.kind.clone();
                let list = match kind.as_str() {
                    "ntfs" => core::ntfs::NtfsVolume::open(&handle.path)
                        .and_then(|mut v| v.scan_deleted(limit)),
                    "fat12" | "fat16" | "fat32" | "exfat" => {
                        core::fat::FatVolume::open(&handle.path)
                            .and_then(|mut v| v.scan_deleted(limit))
                    }
                    "ext" => core::ext4::ExtVolume::open(&handle.path)
                        .and_then(|mut v| v.scan_deleted(limit)),
                    _ => Ok(Vec::new()),
                };
                if let Ok(mut list) = list {
                    candidates.append(&mut list);
                }
            }
            let mut options = core::carve::CarveOptions::default();
            options.limit = limit.saturating_sub(candidates.len()).max(1);
            options.include_text = include_text;
            let mut progress = |_: u64, _: u64| {};
            if let Ok(mut carved) = core::carve::carve(&handle.path, &options, &mut progress) {
                candidates.append(&mut carved);
            }
            candidates.sort_by_key(|c| c.offset);
            let total = candidates.len();
            let shown: Vec<Json> = candidates.iter().take(300).map(|c| c.to_json()).collect();
            let _ = core::store::append_history(
                "scans",
                Json::obj(vec![
                    ("source", Json::from(source.as_str())),
                    ("candidates", Json::Uint(total as u64)),
                ]),
            );
            json_response(&Json::obj(vec![
                ("source", Json::from(source.as_str())),
                ("filesystem", filesystem),
                ("candidateCount", Json::Uint(total as u64)),
                ("candidates", Json::Arr(shown)),
                ("truncated", Json::Bool(total > 300)),
            ]))
        }
        ("POST", "/api/recover") => {
            let doc = match body_json(&request) {
                Ok(v) => v,
                Err(e) => return error_response(400, &e),
            };
            let source = match field_str(&doc, "source") {
                Some(s) => s,
                None => return error_response(400, "missing 'source'"),
            };
            let destination = match field_str(&doc, "destination") {
                Some(s) => s,
                None => return error_response(400, "missing 'destination'"),
            };
            let handle = match core::storage::Source::open(&source) {
                Ok(h) => h,
                Err(e) => return error_response(404, &e),
            };
            if let Err(e) = core::security::ensure_separate_destination(&handle.path, Path::new(&destination)) {
                return error_response(400, &format!("refused: {e}"));
            }
            let limit = doc.get("limit").and_then(|v| v.as_u64()).unwrap_or(200) as usize;
            let mut options = core::carve::CarveOptions::default();
            options.limit = limit;
            let mut progress = |_: u64, _: u64| {};
            let carved = match core::carve::carve(&handle.path, &options, &mut progress) {
                Ok(v) => v,
                Err(e) => return error_response(500, &e),
            };
            let mut results = Vec::new();
            let mut verified = 0u64;
            let mut partial = 0u64;
            let mut failed = 0u64;
            for candidate in carved.iter().take(limit) {
                match core::carve::extract(candidate, Path::new(&destination)) {
                    Ok((path, bytes)) => {
                        let verification =
                            core::verify::verify_file(&path, &core::verify::VerifyOptions::default());
                        let class = verification
                            .as_ref()
                            .map(|v| v.class.as_str().to_string())
                            .unwrap_or_else(|e| format!("error: {e}"));
                        match verification.as_ref().map(|v| v.class) {
                            Ok(core::model::VerificationClass::Verified)
                            | Ok(core::model::VerificationClass::Unverified) => verified += 1,
                            Ok(core::model::VerificationClass::PartiallyRecovered) => partial += 1,
                            _ => failed += 1,
                        }
                        results.push(Json::obj(vec![
                            ("name", Json::from(candidate.name.as_str())),
                            ("format", Json::from(candidate.format.as_str())),
                            ("written", Json::from(path.to_string_lossy().to_string())),
                            ("bytes", Json::Uint(bytes)),
                            ("verification", Json::from(class)),
                        ]));
                    }
                    Err(e) => {
                        failed += 1;
                        results.push(Json::obj(vec![
                            ("name", Json::from(candidate.name.as_str())),
                            ("error", Json::from(e)),
                        ]));
                    }
                }
            }
            let _ = core::store::append_history(
                "recoveries",
                Json::obj(vec![
                    ("source", Json::from(source.as_str())),
                    ("destination", Json::from(destination.as_str())),
                    ("verified", Json::Uint(verified)),
                    ("partial", Json::Uint(partial)),
                    ("failed", Json::Uint(failed)),
                ]),
            );
            json_response(&Json::obj(vec![
                ("destination", Json::from(destination.as_str())),
                ("verified", Json::Uint(verified)),
                ("partial", Json::Uint(partial)),
                ("failed", Json::Uint(failed)),
                ("results", Json::arr(results)),
            ]))
        }
        ("POST", "/api/verify") => {
            let doc = match body_json(&request) {
                Ok(v) => v,
                Err(e) => return error_response(400, &e),
            };
            let file = match field_str(&doc, "file") {
                Some(s) => s,
                None => return error_response(400, "missing 'file'"),
            };
            let sha = field_str(&doc, "sha256");
            let options = core::verify::VerifyOptions {
                expected_sha256: sha.as_deref(),
                reference: None,
            };
            match core::verify::verify_file(Path::new(&file), &options) {
                Ok(verification) => json_response(&verification.to_json()),
                Err(e) => error_response(400, &e),
            }
        }
        ("POST", "/api/reconstruct") => {
            let doc = match body_json(&request) {
                Ok(v) => v,
                Err(e) => return error_response(400, &e),
            };
            let file = match field_str(&doc, "file") {
                Some(s) => s,
                None => return error_response(400, "missing 'file'"),
            };
            let destination = field_str(&doc, "destination")
                .unwrap_or_else(|| core::store::Settings::load().default_destination);
            match core::reconstruct::reconstruct_file(Path::new(&file)) {
                Ok(result) => {
                    if !result.success || result.bytes.is_empty() {
                        return json_response(&Json::obj(vec![
                            ("success", Json::Bool(false)),
                            ("operations", Json::str_list(result.operations)),
                            ("findings", Json::arr(result.findings.iter().map(|f| f.to_json()))),
                        ]));
                    }
                    if let Err(e) = core::security::ensure_dir(Path::new(&destination)) {
                        return error_response(500, &format!("cannot create destination: {e}"));
                    }
                    let name = format!(
                        "{}-rebuilt.{}",
                        Path::new(&file)
                            .file_stem()
                            .map(|s| s.to_string_lossy().to_string())
                            .unwrap_or_else(|| "recovered".into()),
                        result.format.extension()
                    );
                    let target = core::util::unique_path(
                        Path::new(&destination),
                        &core::util::sanitize_name(&name),
                    );
                    if let Err(e) = std::fs::write(&target, &result.bytes) {
                        return error_response(500, &format!("cannot write: {e}"));
                    }
                    let verification = core::verify::verify_file(
                        &target,
                        &core::verify::VerifyOptions::default(),
                    );
                    json_response(&Json::obj(vec![
                        ("success", Json::Bool(true)),
                        ("written", Json::from(target.to_string_lossy().to_string())),
                        ("bytes", Json::Uint(result.bytes.len() as u64)),
                        ("operations", Json::str_list(result.operations)),
                        ("partial", Json::Bool(result.partial)),
                        (
                            "verification",
                            verification
                                .map(|v| Json::from(v.class.as_str()))
                                .unwrap_or(Json::Null),
                        ),
                        ("findings", Json::arr(result.findings.iter().map(|f| f.to_json()))),
                    ]))
                }
                Err(e) => error_response(400, &e),
            }
        }
        ("POST", "/api/integrity") => {
            let doc = match body_json(&request) {
                Ok(v) => v,
                Err(e) => return error_response(400, &e),
            };
            let directory = match field_str(&doc, "directory") {
                Some(s) => s,
                None => return error_response(400, "missing 'directory'"),
            };
            match core::integrity::create_manifest(Path::new(&directory), 16) {
                Ok(manifest) => {
                    let duplicates =
                        core::integrity::find_duplicates(Path::new(&directory)).unwrap_or_default();
                    json_response(&Json::obj(vec![
                        ("manifest", manifest.to_json()),
                        (
                            "duplicates",
                            Json::arr(duplicates.iter().map(|g| {
                                Json::obj(vec![
                                    ("sha256", Json::from(g.sha256.as_str())),
                                    ("paths", Json::str_list(g.paths.clone())),
                                    ("wastedBytes", Json::Uint(g.wasted_bytes)),
                                ])
                            })),
                        ),
                    ]))
                }
                Err(e) => error_response(500, &e),
            }
        }
        ("POST", "/api/backup") => {
            let doc = match body_json(&request) {
                Ok(v) => v,
                Err(e) => return error_response(400, &e),
            };
            let source = match field_str(&doc, "source") {
                Some(s) => s,
                None => return error_response(400, "missing 'source'"),
            };
            let label = field_str(&doc, "label").unwrap_or_else(|| "default".into());
            let root = field_str(&doc, "root")
                .unwrap_or_else(|| core::store::data_root().join("backups").to_string_lossy().to_string());
            let engine = core::backup::BackupEngine::new(root);
            match engine.backup(Path::new(&source), &label) {
                Ok(snapshot) => json_response(&snapshot.to_json()),
                Err(e) => error_response(500, &e),
            }
        }
        ("GET", "/api/backups") => {
            let label = request
                .query
                .iter()
                .find(|(k, _)| k == "label")
                .map(|(_, v)| v.clone())
                .unwrap_or_else(|| "default".into());
            let root = request
                .query
                .iter()
                .find(|(k, _)| k == "root")
                .map(|(_, v)| v.clone())
                .unwrap_or_else(|| {
                    core::store::data_root().join("backups").to_string_lossy().to_string()
                });
            let engine = core::backup::BackupEngine::new(root);
            match engine.versions(&label) {
                Ok(snapshots) => json_response(&Json::arr(snapshots.iter().map(|s| s.to_json()))),
                Err(e) => error_response(500, &e),
            }
        }
        ("POST", "/api/restore") => {
            let doc = match body_json(&request) {
                Ok(v) => v,
                Err(e) => return error_response(400, &e),
            };
            let label = field_str(&doc, "label").unwrap_or_else(|| "default".into());
            let root = field_str(&doc, "root").unwrap_or_else(|| {
                core::store::data_root().join("backups").to_string_lossy().to_string()
            });
            let to = match field_str(&doc, "to") {
                Some(v) => v,
                None => return error_response(400, "missing 'to'"),
            };
            if Path::new(&to).starts_with(Path::new(&root)) {
                return error_response(400, "refused: destination is inside the backup store");
            }
            let version = field_str(&doc, "version");
            let engine = core::backup::BackupEngine::new(root);
            match engine.restore(&label, version.as_deref(), Path::new(&to)) {
                Ok((restored, problems)) => json_response(&Json::obj(vec![
                    ("restored", Json::Uint(restored as u64)),
                    ("problems", Json::str_list(problems)),
                    ("destination", Json::from(to)),
                ])),
                Err(e) => error_response(500, &e),
            }
        }
        ("POST", "/api/forensics/timeline") => {
            let doc = match body_json(&request) {
                Ok(v) => v,
                Err(e) => return error_response(400, &e),
            };
            let directory = match field_str(&doc, "directory") {
                Some(v) => v,
                None => return error_response(400, "missing 'directory'"),
            };
            match core::forensics::timeline(Path::new(&directory)) {
                Ok(events) => json_response(&core::forensics::timeline_to_json(&events)),
                Err(e) => error_response(400, &e),
            }
        }
        ("POST", "/api/report/preview") => {
            let doc = match body_json(&request) {
                Ok(v) => v,
                Err(e) => return error_response(400, &e),
            };
            let target = match field_str(&doc, "target") {
                Some(v) => v,
                None => return error_response(400, "missing 'target'"),
            };
            // Reuse the exact CLI report implementation so the preview and the
            // exported file cannot diverge.
            let stamp = core::util::now_secs();
            let path = core::store::data_root()
                .join("reports")
                .join(format!("preview-{stamp}.html"));
            let ctx = crate::commands::Context {
                json: true,
                quiet: true,
            };
            let code = crate::commands::report(
                &ctx,
                &target,
                &path.to_string_lossy(),
                "html",
            );
            if code != crate::commands::EXIT_OK {
                return error_response(400, "report generation failed");
            }
            match std::fs::read_to_string(&path) {
                Ok(html) => json_response(&Json::obj(vec![
                    ("html", Json::from(html)),
                    (
                        "title",
                        Json::from(
                            Path::new(&target)
                                .file_name()
                                .map(|n| n.to_string_lossy().to_string())
                                .unwrap_or_else(|| target.clone()),
                        ),
                    ),
                    ("savedAs", Json::from(path.to_string_lossy().to_string())),
                ])),
                Err(e) => error_response(500, &format!("cannot read report: {e}")),
            }
        }
        ("GET", "/api/db") => error_response(405, "use POST with a JSON body"),
        ("POST", "/api/db") => {
            let doc = match body_json(&request) {
                Ok(v) => v,
                Err(e) => return error_response(400, &e),
            };
            let file = match field_str(&doc, "file") {
                Some(s) => s,
                None => return error_response(400, "missing 'file'"),
            };
            match std::fs::read(&file) {
                Ok(bytes) => match core::sqlite::analyze(&bytes) {
                    Ok(report) => json_response(&report.to_json()),
                    Err(e) => error_response(400, &e),
                },
                Err(e) => error_response(400, &format!("cannot read: {e}")),
            }
        }
        ("POST", "/api/dra") => {
            let doc = match body_json(&request) {
                Ok(v) => v,
                Err(e) => return error_response(400, &e),
            };
            let file = match field_str(&doc, "file") {
                Some(s) => s,
                None => return error_response(400, "missing 'file'"),
            };
            match std::fs::read(&file) {
                Ok(bytes) => {
                    let format = core::signatures::detect(&bytes[..bytes.len().min(8192)]);
                    let sha = field_str(&doc, "sha256");
                    let decision = core::dra::analyze(format, &bytes, sha.as_deref());
                    json_response(&decision.to_json())
                }
                Err(e) => error_response(400, &format!("cannot read: {e}")),
            }
        }
        (_, path) => error_response(404, &format!("no such endpoint: {path}")),
    }
}

fn serve_static(path: &str, ui: Option<&Path>) -> (u16, String, Vec<u8>) {
    let relative = path.trim_start_matches('/');
    let relative = if relative.is_empty() { "index.html" } else { relative };
    if relative.contains("..") {
        return error_response(400, "invalid path");
    }
    if let Some(dir) = ui {
        let base = dir.join("dist");
        let base = if base.exists() { base } else { dir.to_path_buf() };
        let candidate = base.join(relative);
        if candidate.is_file() {
            if let Ok(bytes) = std::fs::read(&candidate) {
                let content_type = match candidate
                    .extension()
                    .map(|e| e.to_string_lossy().to_lowercase())
                    .unwrap_or_default()
                    .as_str()
                {
                    "html" => "text/html; charset=utf-8",
                    "js" | "mjs" => "text/javascript; charset=utf-8",
                    "css" => "text/css; charset=utf-8",
                    "svg" => "image/svg+xml",
                    "png" => "image/png",
                    "json" => "application/json",
                    "woff2" => "font/woff2",
                    _ => "application/octet-stream",
                };
                return (200, content_type.into(), bytes);
            }
        }
        // Single-page app fallback.
        let index = base.join("index.html");
        if index.is_file() {
            if let Ok(bytes) = std::fs::read(&index) {
                return (200, "text/html; charset=utf-8".into(), bytes);
            }
        }
    }
    (200, "text/html; charset=utf-8".into(), fallback_page().into_bytes())
}

fn fallback_page() -> String {
    r#"<!doctype html><html lang="en"><head><meta charset="utf-8">
<meta name="viewport" content="width=device-width,initial-scale=1">
<title>DATARESCUE</title>
<style>body{font-family:system-ui,sans-serif;background:#0b1220;color:#e8eefc;display:grid;place-items:center;min-height:100vh;margin:0}main{max-width:640px;padding:32px;line-height:1.7}h1{font-size:28px;margin:0 0 8px}p{color:#9fb3d1}code{background:#131d31;padding:2px 6px;border-radius:6px}</style>
</head><body><main>
<h1>DATARESCUE</h1>
<p>Recover. Reconstruct. Verify. Protect.</p>
<p>The local API is running, but the desktop UI bundle was not found.</p>
<p>Build it once with:</p>
<p><code>cd apps/desktop &amp;&amp; bun install &amp;&amp; bun run build</code></p>
<p>then restart <code>datarescue serve</code>. The API is available at <code>/api/status</code>.</p>
</main></body></html>"#
        .to_string()
}
