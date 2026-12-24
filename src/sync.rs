//! Multi-backend sync engine for Tasks (PC):
//! 1. Local Wi-Fi HTTP sync server (`std::net::TcpListener`, zero extra HTTP crates) + QR pairing
//! 2. Shared Folder / Syncthing / Drive / OneDrive folder sync (tasks + metadata + attachments)
//! 3. Private GitHub Gist sync (via Windows built-in `curl.exe` with stdin config)

use crate::model::{
    get_attachments_dir, get_data_dir, is_allowed_image_filename, is_valid_gist_id,
    merge_sync_metadata, merge_sync_payloads, now_epoch_ms, parse_sync_payload,
    save_settings_to_disk, save_tasks_to_disk, CustomTag, DeletedTask, SyncConfig, SyncMethod,
    SyncPayload, Task,
};
use crate::SharedState;
use chrono::Local;
use eframe::egui::{self, Color32, CornerRadius, Pos2, Rect, Vec2};
use qrcode::{Color as QrColor, QrCode};
use std::collections::HashMap;
use std::fs::{self, OpenOptions};
use std::io::{Read, Write};
use std::net::{IpAddr, TcpListener, TcpStream, UdpSocket};
#[cfg(windows)]
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;
const MAX_HTTP_BODY: usize = 22 * 1024 * 1024;
const MAX_FAILED_PIN_ATTEMPTS: u32 = 5;
const PIN_LOCKOUT_SECS: u64 = 60;
const GIST_FILENAME: &str = "tasks-sync.json";

type AuthRateMap = Arc<Mutex<HashMap<IpAddr, (u32, Instant)>>>;

struct TempFileGuard(PathBuf);
impl Drop for TempFileGuard {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.0);
    }
}

fn check_rate_limited(map: &AuthRateMap, ip: IpAddr) -> bool {
    let Ok(mut guard) = map.lock() else {
        return false;
    };
    let now = Instant::now();
    guard.retain(|_, (_, first)| now.duration_since(*first).as_secs() < PIN_LOCKOUT_SECS);
    if let Some((fails, first)) = guard.get(&ip) {
        return *fails >= MAX_FAILED_PIN_ATTEMPTS
            && now.duration_since(*first).as_secs() < PIN_LOCKOUT_SECS;
    }
    false
}

fn record_auth_failure(map: &AuthRateMap, ip: IpAddr) {
    if let Ok(mut guard) = map.lock() {
        let now = Instant::now();
        let entry = guard.entry(ip).or_insert((0, now));
        if now.duration_since(entry.1).as_secs() >= PIN_LOCKOUT_SECS {
            *entry = (1, now);
        } else {
            entry.0 = entry.0.saturating_add(1);
        }
    }
}

fn clear_auth_failures(map: &AuthRateMap, ip: IpAddr) {
    if let Ok(mut guard) = map.lock() {
        guard.remove(&ip);
    }
}

#[derive(Clone)]
pub struct SyncOutcome {
    pub tasks: Vec<Task>,
    pub deleted: Vec<DeletedTask>,
    pub tags: Vec<CustomTag>,
    pub streak_days: u32,
    pub last_completed_date: Option<String>,
    pub completed_history: Vec<String>,
    pub new_gist_id: Option<String>,
    pub message: String,
}

#[derive(Clone)]
pub struct SyncLocalSnapshot {
    pub tasks: Vec<Task>,
    pub deleted: Vec<DeletedTask>,
    pub tags: Vec<CustomTag>,
    pub streak_days: u32,
    pub last_completed_date: Option<String>,
    pub completed_history: Vec<String>,
}

/// Detects this PC's primary LAN IPv4 address without sending any network traffic.
pub fn detect_local_ip() -> String {
    if let Ok(sock) = UdpSocket::bind("0.0.0.0:0") {
        if sock.connect("8.8.8.8:80").is_ok() {
            if let Ok(addr) = sock.local_addr() {
                if !addr.ip().is_unspecified() && !addr.ip().is_loopback() {
                    return addr.ip().to_string();
                }
            }
        }
    }
    "127.0.0.1".to_string()
}

/// Renders a crisp scannable QR code widget for Local Wi-Fi pairing.
pub fn paint_qr_code(ui: &mut egui::Ui, data: &str, size_px: f32) {
    let Ok(code) = QrCode::new(data.as_bytes()) else {
        return;
    };
    let width = code.width();
    let quiet = 2usize;
    let total = (width + quiet * 2) as f32;
    let cell = (size_px / total).max(1.0);
    let draw_sz = total * cell;
    let (rect, _) = ui.allocate_exact_size(Vec2::splat(draw_sz), egui::Sense::hover());
    let painter = ui.painter();
    painter.rect_filled(rect, CornerRadius::same(8), Color32::WHITE);
    for y in 0..width {
        for x in 0..width {
            if code[(x, y)] == QrColor::Dark {
                let min = Pos2::new(
                    rect.left() + ((x + quiet) as f32) * cell,
                    rect.top() + ((y + quiet) as f32) * cell,
                );
                painter.rect_filled(
                    Rect::from_min_size(min, Vec2::splat(cell + 0.25)),
                    CornerRadius::ZERO,
                    Color32::from_rgb(16, 19, 24),
                );
            }
        }
    }
}

pub struct WifiSyncServer {
    stop: Arc<AtomicBool>,
}

impl WifiSyncServer {
    pub fn start(
        port: u16,
        shared: Arc<Mutex<SharedState>>,
        ctx: egui::Context,
    ) -> Result<Self, String> {
        let listener = TcpListener::bind(("0.0.0.0", port))
            .map_err(|e| format!("Cannot bind port {port}: {e}"))?;
        let _ = listener.set_nonblocking(true);
        let stop = Arc::new(AtomicBool::new(false));
        let stop_bg = Arc::clone(&stop);
        let rate_map: AuthRateMap = Arc::new(Mutex::new(HashMap::new()));

        thread::spawn(move || {
            while !stop_bg.load(Ordering::Relaxed) {
                match listener.accept() {
                    Ok((stream, addr)) => {
                        let shared_c = Arc::clone(&shared);
                        let ctx_c = ctx.clone();
                        let rate_c = Arc::clone(&rate_map);
                        thread::spawn(move || handle_http_client(stream, addr.ip(), rate_c, shared_c, ctx_c));
                    }
                    Err(ref e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                        thread::sleep(Duration::from_millis(80));
                    }
                    Err(_) => {
                        thread::sleep(Duration::from_millis(120));
                    }
                }
            }
        });

        Ok(Self { stop })
    }

    pub fn stop(&self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

impl Drop for WifiSyncServer {
    fn drop(&mut self) {
        self.stop();
    }
}

fn read_http_request(
    stream: &mut TcpStream,
) -> Option<(String, String, HashMap<String, String>, Vec<u8>)> {
    let _ = stream.set_read_timeout(Some(Duration::from_secs(10)));
    let mut buf = Vec::with_capacity(4096);
    let mut temp = [0u8; 4096];
    let header_end;

    loop {
        match stream.read(&mut temp) {
            Ok(0) => return None,
            Ok(n) => {
                buf.extend_from_slice(&temp[..n]);
                if let Some(pos) = find_double_crlf(&buf) {
                    header_end = pos;
                    break;
                }
                if buf.len() > 64 * 1024 {
                    return None;
                }
            }
            Err(_) => return None,
        }
    }

    let header_str = String::from_utf8_lossy(&buf[..header_end]).to_string();
    let mut lines = header_str.split("\r\n");
    let req_line = lines.next()?;
    let mut parts = req_line.split_whitespace();
    let method = parts.next()?.to_uppercase();
    let path = parts.next()?.to_string();

    let mut headers = HashMap::new();
    for line in lines {
        if let Some((k, v)) = line.split_once(':') {
            headers.insert(k.trim().to_ascii_lowercase(), v.trim().to_string());
        }
    }

    let content_len = headers
        .get("content-length")
        .and_then(|v| v.parse::<usize>().ok())
        .unwrap_or(0);
    if content_len > MAX_HTTP_BODY {
        return None;
    }

    let body_start = header_end + 4;
    let mut body = if buf.len() > body_start {
        buf[body_start..].to_vec()
    } else {
        Vec::new()
    };

    while body.len() < content_len {
        let to_read = (content_len - body.len()).min(temp.len());
        match stream.read(&mut temp[..to_read]) {
            Ok(0) => break,
            Ok(n) => body.extend_from_slice(&temp[..n]),
            Err(_) => return None,
        }
    }
    body.truncate(content_len);

    Some((method, path, headers, body))
}

fn find_double_crlf(data: &[u8]) -> Option<usize> {
    data.windows(4).position(|w| w == b"\r\n\r\n")
}

fn write_http_response(stream: &mut TcpStream, status: &str, content_type: &str, body: &[u8]) {
    let head = format!(
        "HTTP/1.1 {status}\r\nContent-Type: {content_type}\r\nContent-Length: {}\r\nX-Content-Type-Options: nosniff\r\nCache-Control: no-store\r\nConnection: close\r\n\r\n",
        body.len()
    );
    let _ = stream.write_all(head.as_bytes());
    let _ = stream.write_all(body);
    let _ = stream.flush();
}

fn write_json(stream: &mut TcpStream, status: &str, val: &serde_json::Value) {
    let bytes = serde_json::to_vec(val).unwrap_or_else(|_| b"{}".to_vec());
    write_http_response(stream, status, "application/json; charset=utf-8", &bytes);
}

fn constant_time_eq(a: &str, b: &str) -> bool {
    let ab = a.as_bytes();
    let bb = b.as_bytes();
    if ab.len() != bb.len() {
        return false;
    }
    ab.iter().zip(bb.iter()).fold(0u8, |acc, (x, y)| acc | (x ^ y)) == 0
}

fn handle_http_client(
    mut stream: TcpStream,
    peer_ip: IpAddr,
    rate_map: AuthRateMap,
    shared: Arc<Mutex<SharedState>>,
    ctx: egui::Context,
) {
    let Some((method, raw_path, headers, body)) = read_http_request(&mut stream) else {
        return;
    };
    if raw_path.contains('\0') {
        write_json(
            &mut stream,
            "400 Bad Request",
            &serde_json::json!({ "error": "Invalid path" }),
        );
        return;
    }
    let path = raw_path.split('?').next().unwrap_or(&raw_path);

    if method == "GET" && path == "/api/ping" {
        write_json(
            &mut stream,
            "200 OK",
            &serde_json::json!({ "app": "Tasks", "version": "0.8.0" }),
        );
        return;
    }

    if check_rate_limited(&rate_map, peer_ip) {
        write_json(
            &mut stream,
            "429 Too Many Requests",
            &serde_json::json!({ "error": "Too many failed PIN attempts. Wait 60s." }),
        );
        return;
    }

    let expected_pin = shared
        .lock()
        .map(|s| s.settings_snapshot.sync.wifi_pin.trim().to_string())
        .unwrap_or_default();
    if expected_pin.is_empty() {
        write_json(
            &mut stream,
            "403 Forbidden",
            &serde_json::json!({ "error": "Server PIN is not configured" }),
        );
        return;
    }
    let provided_pin = headers.get("x-tasks-pin").map(String::as_str).unwrap_or("");
    if !constant_time_eq(&expected_pin, provided_pin.trim()) {
        record_auth_failure(&rate_map, peer_ip);
        write_json(
            &mut stream,
            "401 Unauthorized",
            &serde_json::json!({ "error": "Invalid PIN" }),
        );
        return;
    }
    clear_auth_failures(&rate_map, peer_ip);

    if method == "GET" && path == "/api/tasks" {
        let payload = if let Ok(s) = shared.lock() {
            SyncPayload {
                version: 1,
                tasks: s.tasks.clone(),
                deleted: s.settings_snapshot.sync.deleted_tombstones.clone(),
                custom_tags: s.settings_snapshot.custom_tags.clone(),
                streak_days: s.settings_snapshot.streak_days,
                last_completed_date: s.settings_snapshot.last_completed_date.clone(),
                completed_history: s.settings_snapshot.completed_history.clone(),
            }
        } else {
            SyncPayload::default()
        };
        let bytes = serde_json::to_vec(&payload).unwrap_or_else(|_| b"{}".to_vec());
        write_http_response(&mut stream, "200 OK", "application/json; charset=utf-8", &bytes);
        return;
    }

    if method == "POST" && path == "/api/sync" {
        let raw_body = String::from_utf8_lossy(&body).to_string();
        let remote = match parse_sync_payload(&raw_body) {
            Ok(p) => p,
            Err(err) => {
                write_json(
                    &mut stream,
                    "400 Bad Request",
                    &serde_json::json!({ "error": err }),
                );
                return;
            }
        };

        let merged_payload = if let Ok(mut s) = shared.lock() {
            let now = now_epoch_ms();
            let (merged_tasks, merged_del) = merge_sync_payloads(
                &s.tasks,
                &s.settings_snapshot.sync.deleted_tombstones,
                &remote.tasks,
                &remote.deleted,
                now,
            );
            let (merged_tags, merged_streak, merged_last, merged_hist) = merge_sync_metadata(
                &s.settings_snapshot.custom_tags,
                &remote.custom_tags,
                s.settings_snapshot.streak_days,
                remote.streak_days,
                s.settings_snapshot.last_completed_date.as_deref(),
                remote.last_completed_date.as_deref(),
                &s.settings_snapshot.completed_history,
                &remote.completed_history,
            );
            s.tasks = merged_tasks.clone();
            s.settings_snapshot.sync.deleted_tombstones = merged_del.clone();
            s.settings_snapshot.sync.last_sync_at = Some(friendly_now());
            s.settings_snapshot.custom_tags = merged_tags.clone();
            s.settings_snapshot.streak_days = merged_streak;
            s.settings_snapshot.last_completed_date = merged_last.clone();
            s.settings_snapshot.completed_history = merged_hist.clone();
            save_tasks_to_disk(&s.save_path, &s.tasks);
            save_settings_to_disk(&s.settings_path, &s.settings_snapshot);
            s.version += 1;
            s.settings_version += 1;
            SyncPayload {
                version: 1,
                tasks: merged_tasks,
                deleted: merged_del,
                custom_tags: merged_tags,
                streak_days: merged_streak,
                last_completed_date: merged_last,
                completed_history: merged_hist,
            }
        } else {
            write_json(
                &mut stream,
                "500 Internal Server Error",
                &serde_json::json!({ "error": "Lock error" }),
            );
            return;
        };

        ctx.request_repaint();
        let bytes = serde_json::to_vec(&merged_payload).unwrap_or_else(|_| b"{}".to_vec());
        write_http_response(&mut stream, "200 OK", "application/json; charset=utf-8", &bytes);
        return;
    }

    if let Some(file_name) = path.strip_prefix("/api/attachments/") {
        if !is_allowed_image_filename(file_name) {
            write_json(
                &mut stream,
                "400 Bad Request",
                &serde_json::json!({ "error": "Invalid image filename" }),
            );
            return;
        }
        let att_dir = get_attachments_dir();
        let full_path = att_dir.join(file_name);

        if method == "GET" {
            match fs::read(&full_path) {
                Ok(bytes) => {
                    write_http_response(&mut stream, "200 OK", "application/octet-stream", &bytes);
                }
                Err(_) => {
                    write_json(
                        &mut stream,
                        "404 Not Found",
                        &serde_json::json!({ "error": "Attachment not found" }),
                    );
                }
            }
            return;
        }

        if method == "PUT" {
            let _ = fs::create_dir_all(&att_dir);
            match fs::write(&full_path, &body) {
                Ok(()) => write_json(
                    &mut stream,
                    "200 OK",
                    &serde_json::json!({ "ok": true, "file": file_name }),
                ),
                Err(err) => write_json(
                    &mut stream,
                    "500 Internal Server Error",
                    &serde_json::json!({ "error": err.to_string() }),
                ),
            }
            return;
        }
    }

    write_json(
        &mut stream,
        "404 Not Found",
        &serde_json::json!({ "error": "Not found" }),
    );
}

pub fn friendly_now() -> String {
    Local::now().format("%b %d · %H:%M").to_string()
}

pub fn perform_outbound_sync(
    cfg: &SyncConfig,
    local: &SyncLocalSnapshot,
) -> Result<SyncOutcome, String> {
    match cfg.method.effective() {
        SyncMethod::None | SyncMethod::Other => Err("Choose a sync method first".to_string()),
        SyncMethod::LocalWifi => {
            let ip = detect_local_ip();
            Ok(SyncOutcome {
                tasks: local.tasks.clone(),
                deleted: local.deleted.clone(),
                tags: local.tags.clone(),
                streak_days: local.streak_days,
                last_completed_date: local.last_completed_date.clone(),
                completed_history: local.completed_history.clone(),
                new_gist_id: None,
                message: format!(
                    "Wi-Fi server ready at http://{ip}:{} — tap Sync on your phone",
                    cfg.wifi_port
                ),
            })
        }
        SyncMethod::SharedFolder => sync_shared_folder(cfg, local),
        SyncMethod::GitHubGist => sync_github_gist(cfg, local),
    }
}

fn merge_into_payload(local: &SyncLocalSnapshot, remote: &SyncPayload) -> SyncPayload {
    let (tasks, deleted) = merge_sync_payloads(
        &local.tasks,
        &local.deleted,
        &remote.tasks,
        &remote.deleted,
        now_epoch_ms(),
    );
    let (custom_tags, streak_days, last_completed_date, completed_history) = merge_sync_metadata(
        &local.tags,
        &remote.custom_tags,
        local.streak_days,
        remote.streak_days,
        local.last_completed_date.as_deref(),
        remote.last_completed_date.as_deref(),
        &local.completed_history,
        &remote.completed_history,
    );
    SyncPayload {
        version: 1,
        tasks,
        deleted,
        custom_tags,
        streak_days,
        last_completed_date,
        completed_history,
    }
}

fn sync_shared_folder(cfg: &SyncConfig, local: &SyncLocalSnapshot) -> Result<SyncOutcome, String> {
    let folder = cfg.shared_folder.trim();
    if folder.is_empty() {
        return Err(
            "Enter a shared folder path first (e.g. Syncthing / Drive / OneDrive)".to_string(),
        );
    }
    let dir = PathBuf::from(folder);
    fs::create_dir_all(&dir).map_err(|e| format!("Cannot access sync folder: {e}"))?;

    let sync_file = dir.join("tasks-sync.json");
    let remote = if sync_file.exists() {
        let raw = fs::read_to_string(&sync_file).map_err(|e| format!("Read failed: {e}"))?;
        parse_sync_payload(&raw)?
    } else {
        SyncPayload::default()
    };

    let out = merge_into_payload(local, &remote);
    let json = serde_json::to_string_pretty(&out).map_err(|e| e.to_string())?;
    let tmp = dir.join("tasks-sync.json.tmp");
    fs::write(&tmp, json).map_err(|e| format!("Write failed: {e}"))?;
    if fs::rename(&tmp, &sync_file).is_err() {
        let _ = fs::remove_file(&sync_file);
        fs::rename(&tmp, &sync_file).map_err(|e| format!("Rename failed: {e}"))?;
    }

    let local_att = get_attachments_dir();
    let remote_att = dir.join("attachments");
    let _ = fs::create_dir_all(&local_att);
    let _ = fs::create_dir_all(&remote_att);
    let copied = sync_attachment_dirs(&local_att, &remote_att);

    Ok(SyncOutcome {
        tasks: out.tasks,
        deleted: out.deleted,
        tags: out.custom_tags,
        streak_days: out.streak_days,
        last_completed_date: out.last_completed_date,
        completed_history: out.completed_history,
        new_gist_id: None,
        message: if copied > 0 {
            format!(
                "Folder synced ({copied} image{} updated)",
                if copied == 1 { "" } else { "s" }
            )
        } else {
            "Folder synced".to_string()
        },
    })
}

fn sync_attachment_dirs(a: &Path, b: &Path) -> usize {
    let mut count = 0;
    for (src_dir, dst_dir) in [(a, b), (b, a)] {
        if let Ok(entries) = fs::read_dir(src_dir) {
            for entry in entries.flatten() {
                let p = entry.path();
                let Ok(meta) = fs::symlink_metadata(&p) else {
                    continue;
                };
                if !meta.file_type().is_file() || meta.len() > MAX_HTTP_BODY as u64 {
                    continue;
                }
                let Some(name) = p.file_name().and_then(|n| n.to_str()) else {
                    continue;
                };
                if !is_allowed_image_filename(name) {
                    continue;
                }
                let dst = dst_dir.join(name);
                if !dst.exists() && fs::copy(&p, &dst).is_ok() {
                    count += 1;
                }
            }
        }
    }
    count
}

fn is_safe_header_token(token: &str) -> bool {
    !token.is_empty()
        && !token
            .chars()
            .any(|c| c.is_whitespace() || c.is_control() || c == '"' || c == '\\')
}

fn run_curl_with_config(config_lines: &str, body_file: Option<&Path>) -> Result<String, String> {
    let mut cmd = Command::new("curl.exe");
    cmd.args(["-sS", "--proto", "=https", "--max-time", "20", "-K", "-"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    if let Some(bf) = body_file {
        cmd.arg("--data-binary")
            .arg(format!("@{}", bf.to_string_lossy()));
    }
    #[cfg(windows)]
    cmd.creation_flags(CREATE_NO_WINDOW);

    let mut child = cmd
        .spawn()
        .map_err(|e| format!("Could not run curl.exe: {e}"))?;
    if let Some(mut stdin) = child.stdin.take() {
        stdin
            .write_all(config_lines.as_bytes())
            .map_err(|e| e.to_string())?;
    }
    let output = child.wait_with_output().map_err(|e| e.to_string())?;
    if !output.status.success() {
        let err = String::from_utf8_lossy(&output.stderr).trim().to_string();
        return Err(if err.is_empty() {
            "Network request failed".to_string()
        } else {
            err
        });
    }
    Ok(String::from_utf8_lossy(&output.stdout).to_string())
}

fn sync_github_gist(cfg: &SyncConfig, local: &SyncLocalSnapshot) -> Result<SyncOutcome, String> {
    let token = cfg.github_token.trim();
    if token.is_empty() {
        return Err("Paste a GitHub Personal Access Token (gist scope)".to_string());
    }
    if !is_safe_header_token(token) {
        return Err("Invalid characters in GitHub token".to_string());
    }
    let gist_id = cfg.github_gist_id.trim().to_string();
    if !gist_id.is_empty() && !is_valid_gist_id(&gist_id) {
        return Err("Invalid Gist ID (must be hexadecimal)".to_string());
    }

    let mut remote = SyncPayload::default();
    if !gist_id.is_empty() {
        let config = format!(
            "url = \"https://api.github.com/gists/{gist_id}\"\n\
             request = \"GET\"\n\
             header = \"Accept: application/vnd.github+json\"\n\
             header = \"User-Agent: Tasks-Rust-App\"\n\
             header = \"Authorization: Bearer {token}\"\n"
        );
        let resp = run_curl_with_config(&config, None)?;
        let val: serde_json::Value =
            serde_json::from_str(&resp).map_err(|e| format!("GitHub JSON error: {e}"))?;
        if let Some(msg) = val.get("message").and_then(|m| m.as_str()) {
            return Err(format!("GitHub API: {msg}"));
        }
        if let Some(content) = val
            .get("files")
            .and_then(|f| f.get(GIST_FILENAME))
            .and_then(|f| f.get("content"))
            .and_then(|c| c.as_str())
        {
            remote = parse_sync_payload(content)?;
        }
    }

    let out = merge_into_payload(local, &remote);
    let payload_str = serde_json::to_string_pretty(&out).map_err(|e| e.to_string())?;
    let body_json = if gist_id.is_empty() {
        serde_json::json!({
            "description": "Tasks app sync data (private)",
            "public": false,
            "files": { GIST_FILENAME: { "content": payload_str } }
        })
    } else {
        serde_json::json!({
            "files": { GIST_FILENAME: { "content": payload_str } }
        })
    };

    let data_dir = get_data_dir();
    let _ = fs::create_dir_all(&data_dir);
    let tmp_name = format!(
        ".tasks_gist_{}_{}.tmp",
        std::process::id(),
        now_epoch_ms().unsigned_abs()
    );
    let tmp_path = data_dir.join(tmp_name);
    let mut tmp_file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&tmp_path)
        .map_err(|e| format!("Temp file error: {e}"))?;
    let _guard = TempFileGuard(tmp_path.clone());
    tmp_file
        .write_all(&serde_json::to_vec(&body_json).map_err(|e| e.to_string())?)
        .map_err(|e| e.to_string())?;
    drop(tmp_file);

    let (url, method) = if gist_id.is_empty() {
        ("https://api.github.com/gists".to_string(), "POST")
    } else {
        (format!("https://api.github.com/gists/{gist_id}"), "PATCH")
    };
    let config = format!(
        "url = \"{url}\"\n\
         request = \"{method}\"\n\
         header = \"Accept: application/vnd.github+json\"\n\
         header = \"Content-Type: application/json\"\n\
         header = \"User-Agent: Tasks-Rust-App\"\n\
         header = \"Authorization: Bearer {token}\"\n"
    );
    let resp_str = run_curl_with_config(&config, Some(&tmp_path))?;

    let val: serde_json::Value =
        serde_json::from_str(&resp_str).map_err(|e| format!("GitHub response error: {e}"))?;
    if let Some(msg) = val.get("message").and_then(|m| m.as_str()) {
        return Err(format!("GitHub API: {msg}"));
    }
    let created_id = if gist_id.is_empty() {
        val.get("id").and_then(|v| v.as_str()).map(String::from)
    } else {
        None
    };

    let msg = if created_id.is_some() {
        "Created private Gist & synced".to_string()
    } else {
        format!("Synced with GitHub Gist ({} tasks)", out.tasks.len())
    };
    Ok(SyncOutcome {
        tasks: out.tasks,
        deleted: out.deleted,
        tags: out.custom_tags,
        streak_days: out.streak_days,
        last_completed_date: out.last_completed_date,
        completed_history: out.completed_history,
        new_gist_id: created_id,
        message: msg,
    })
}
