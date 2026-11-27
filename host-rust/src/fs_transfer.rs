use crate::autostart::wide;
use crate::config::percent_encode_simple;
use crate::consent_ui::{prompt_guest_consent, ConsentOutcome};
use crate::fs_paths::{
    classify_path_err, is_protected_path, is_reparse, open_regular_file_no_follow,
    resolve_existing_dir, resolve_existing_path, resolve_open_target, validate_child_name,
};
use crate::ws::{
    finish_http_stream, stream_http_body, write_json_response, HttpRequest, PendingHttpBody,
};
use serde::Deserialize;
use serde_json::json;
use std::fs::{self, OpenOptions};
use std::io::{Read, Seek, SeekFrom, Write};
use std::net::TcpStream;
use std::os::windows::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};
use std::ptr::{null, null_mut};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use windows_sys::Win32::Foundation::{GetLastError, ERROR_ALREADY_EXISTS, ERROR_FILE_EXISTS};
use windows_sys::Win32::Storage::FileSystem::{
    MoveFileExW, FILE_FLAG_OPEN_REPARSE_POINT, MOVEFILE_REPLACE_EXISTING,
};
use windows_sys::Win32::UI::Shell::ShellExecuteW;
use windows_sys::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;

const CHUNK_BUF_SIZE: usize = 65536;
const STREAM_IO_TIMEOUT: Duration = Duration::from_secs(60);
static UPLOAD_SEQ: AtomicU64 = AtomicU64::new(1);

#[derive(Deserialize)]
struct OpenReq {
    path: String,
}

struct TempFileGuard {
    path: PathBuf,
    armed: bool,
}

impl TempFileGuard {
    fn new(path: PathBuf) -> Self {
        Self { path, armed: true }
    }
    fn disarm(&mut self) {
        self.armed = false;
    }
}

impl Drop for TempFileGuard {
    fn drop(&mut self) {
        if self.armed {
            let _ = fs::remove_file(&self.path);
        }
    }
}

pub fn handle_fs_download(stream: &mut TcpStream, req: &HttpRequest) {
    let _ = stream.set_read_timeout(Some(STREAM_IO_TIMEOUT));
    let _ = stream.set_write_timeout(Some(STREAM_IO_TIMEOUT));

    let Some(raw_path) = req.query.get("path").map(String::as_str).filter(|s| !s.trim().is_empty())
    else {
        return write_err(stream, 400, "Missing path query parameter");
    };
    let resolved = match resolve_existing_path(raw_path) {
        Ok(p) => p,
        Err(e) => return write_err(stream, classify_path_err(&e), &e),
    };
    let (mut file, meta) = match open_regular_file_no_follow(&resolved) {
        Ok(pair) => pair,
        Err(e) => return write_err(stream, classify_path_err(&e), &e),
    };

    let file_len = meta.len();
    let range = match req.header("range") {
        Some(hdr) => match parse_byte_range(hdr, file_len) {
            RangeParse::Exact(start, end) => Some((start, end)),
            RangeParse::Ignore => None,
            RangeParse::Unsatisfiable => {
                let resp = format!(
                    "HTTP/1.1 416 Range Not Satisfiable\r\nContent-Range: bytes */{}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
                    file_len
                );
                let _ = stream.write_all(resp.as_bytes());
                finish_http_stream(stream);
                return;
            }
        },
        None => None,
    };

    let (status_line, start, send_len, range_hdr) = match range {
        Some((s, e)) => (
            "HTTP/1.1 206 Partial Content",
            s,
            e - s + 1,
            format!("Content-Range: bytes {}-{}/{}\r\n", s, e, file_len),
        ),
        None => ("HTTP/1.1 200 OK", 0, file_len, String::new()),
    };

    if start > 0 && file.seek(SeekFrom::Start(start)).is_err() {
        return write_err(stream, 500, "Failed to seek file");
    }

    let raw_name = resolved.file_name().and_then(|n| n.to_str()).unwrap_or("download.bin");
    let head = format!(
        "{}\r\nContent-Type: application/octet-stream\r\nAccept-Ranges: bytes\r\n{}Content-Length: {}\r\nContent-Disposition: attachment; filename=\"{}\"; filename*=UTF-8''{}\r\nConnection: close\r\n\r\n",
        status_line, range_hdr, send_len, sanitize_ascii_header_name(raw_name), percent_encode_simple(raw_name)
    );
    if stream.write_all(head.as_bytes()).is_err() {
        return;
    }
    let peer = peer_for_audit(stream, req);
    crate::audit_log::log_event("file_download", &peer, &resolved.to_string_lossy());

    let mut buf = vec![0u8; CHUNK_BUF_SIZE];
    let mut remaining = send_len;
    while remaining > 0 {
        let to_read = (remaining as usize).min(buf.len());
        match file.read(&mut buf[..to_read]) {
            Ok(0) => break,
            Ok(n) => {
                if stream.write_all(&buf[..n]).is_err() {
                    return;
                }
                remaining -= n as u64;
            }
            Err(_) => return,
        }
    }
    finish_http_stream(stream);
}

pub fn handle_fs_upload(stream: &mut TcpStream, req: &HttpRequest, pending: PendingHttpBody) {
    let _ = stream.set_read_timeout(Some(STREAM_IO_TIMEOUT));
    let _ = stream.set_write_timeout(Some(STREAM_IO_TIMEOUT));

    let Some(dir_raw) = req.query.get("dir").map(String::as_str).filter(|s| !s.trim().is_empty())
    else {
        return write_err(stream, 400, "Missing dir query parameter");
    };
    let Some(name_raw) = req.query.get("name").map(String::as_str).filter(|s| !s.is_empty())
    else {
        return write_err(stream, 400, "Missing name query parameter");
    };
    let conflict = req
        .query
        .get("conflict")
        .map(|s| s.trim().to_ascii_lowercase())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "rename".to_string());
    if conflict != "rename" && conflict != "overwrite" {
        return write_err(stream, 400, "conflict must be 'rename' or 'overwrite'");
    }

    let dest_dir = match resolve_existing_dir(dir_raw) {
        Ok(d) => d,
        Err(e) => return write_err(stream, classify_path_err(&e), &e),
    };
    let clean_name = match validate_child_name(name_raw) {
        Ok(n) => n,
        Err(e) => return write_err(stream, 400, &e),
    };
    if clean_name.encode_utf16().count() > 240 {
        return write_err(stream, 400, "Filename too long");
    }
    if is_protected_path(&dest_dir.join(clean_name)) {
        return write_err(stream, 403, "Protected system path blocked");
    }

    if conflict == "overwrite" {
        let target = dest_dir.join(clean_name);
        if let Ok(m) = fs::symlink_metadata(&target) {
            if is_reparse(&target) || m.is_dir() {
                return write_err(stream, 409, "Cannot overwrite a directory or symlink");
            }
        }
    }

    sweep_stale_upload_parts(&dest_dir);
    let temp_path = make_temp_part_path(&dest_dir);
    let mut guard = TempFileGuard::new(temp_path.clone());
    let mut part_file = match OpenOptions::new()
        .write(true)
        .create_new(true)
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT)
        .open(&temp_path)
    {
        Ok(f) => f,
        Err(e) => return write_err(stream, 403, &format!("Cannot create temp file: {}", e)),
    };

    if req.header("expect").map(|v| v.trim().eq_ignore_ascii_case("100-continue")).unwrap_or(false)
        && (stream.write_all(b"HTTP/1.1 100 Continue\r\n\r\n").is_err() || stream.flush().is_err())
    {
        return;
    }

    let written_size = match stream_http_body(stream, pending, &mut part_file, None) {
        Ok(n) => n,
        Err(e) => {
            drop(part_file);
            return write_err(stream, 400, &format!("Upload stream failed: {}", e));
        }
    };
    if let Err(e) = part_file.flush() {
        drop(part_file);
        return write_err(stream, 500, &format!("Flush failed: {}", e));
    }
    drop(part_file);

    let final_res = if conflict == "overwrite" {
        let dest_path = dest_dir.join(clean_name);
        if fs::symlink_metadata(&dest_path)
            .map(|m| is_reparse(&dest_path) || m.is_dir())
            .unwrap_or(false)
        {
            Err((409, "Cannot overwrite directory or symlink".to_string()))
        } else {
            move_file_ex(&temp_path, &dest_path, true)
                .map(|_| (dest_path, clean_name.to_string()))
                .map_err(|e| (400, format!("Finalize upload failed: Win32 {}", e)))
        }
    } else {
        finalize_with_auto_rename(&temp_path, &dest_dir, clean_name)
    };

    match final_res {
        Ok((final_path, final_name)) => {
            guard.disarm();
            let peer = peer_for_audit(stream, req);
            crate::audit_log::log_event("file_upload", &peer, &final_path.to_string_lossy());
            let body = json!({
                "ok": true,
                "path": final_path.to_string_lossy(),
                "name": final_name,
                "size": written_size
            })
            .to_string();
            write_json_response(stream, 200, "OK", &body);
        }
        Err((code, msg)) => write_err(stream, code, &msg),
    }
}

pub fn handle_fs_open(req: &HttpRequest, peer: &str) -> Result<(u16, String), (u16, String)> {
    let parsed: OpenReq = serde_json::from_slice(&req.body)
        .map_err(|e| (400, format!("Invalid JSON: {}", e)))?;
    let policy = crate::trust::policy_snapshot();
    if !policy.allow_terminal && !policy.allow_screen {
        crate::audit_log::log_event("file_open_blocked", peer, &parsed.path);
        return Err((403, "Opening files on PC requires Terminal or Remote Screen access".into()));
    }
    let resolved = resolve_open_target(&parsed.path)
        .map_err(|e| (classify_path_err(&e), e))?;
    let is_guest = policy.access_mode.eq_ignore_ascii_case("guest");
    if (is_guest || !policy.allow_terminal) && is_blocked_open_extension(&resolved) {
        crate::audit_log::log_event("file_open_blocked", peer, &resolved.to_string_lossy());
        return Err((403, "Executable and script files cannot be launched under current security policy".into()));
    }
    let path_str = resolved.to_string_lossy().into_owned();
    if is_guest {
        let label = format!("Open on PC: {}", resolved.file_name().and_then(|n| n.to_str()).unwrap_or("file"));
        match prompt_guest_consent(&label, 30, Arc::new(AtomicBool::new(false))) {
            ConsentOutcome::Allowed => {}
            ConsentOutcome::Denied(reason) => {
                crate::audit_log::log_event("file_open_deny", peer, &path_str);
                return Err((403, reason));
            }
        }
    }
    crate::audit_log::log_event("file_open", peer, &path_str);
    let op_w = wide("open");
    let path_w = wide(&path_str);
    let rc = unsafe {
        ShellExecuteW(null_mut(), op_w.as_ptr(), path_w.as_ptr(), null(), null(), SW_SHOWNORMAL)
    } as isize;
    if rc <= 32 {
        return Err((400, format!("ShellExecuteW failed (code {})", rc)));
    }
    Ok((200, json!({ "ok": true, "path": path_str }).to_string()))
}

fn is_blocked_open_extension(path: &Path) -> bool {
    let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase();
    matches!(
        ext.as_str(),
        "exe" | "msi" | "msp" | "msc" | "bat" | "cmd" | "ps1" | "psm1" | "psd1"
            | "vbs" | "vbe" | "js" | "jse" | "wsf" | "wsh" | "scr" | "com" | "pif"
            | "lnk" | "url" | "reg" | "hta" | "cpl" | "jar" | "dll" | "sys" | "drv"
            | "inf" | "scf" | "shb" | "library-ms" | "searchconnector-ms"
            | "settingcontent-ms" | "appref-ms"
    )
}

fn sweep_stale_upload_parts(dest_dir: &Path) {
    let Ok(rd) = fs::read_dir(dest_dir) else { return; };
    let self_pid = std::process::id();
    for item in rd.flatten() {
        let name = item.file_name();
        let Some(ns) = name.to_str() else { continue; };
        let Some(rest) = ns.strip_prefix(".cmdlink_up_") else { continue; };
        if !ns.ends_with(".part") { continue; }
        let Some(pid) = rest.split('_').next().and_then(|s| s.parse::<u32>().ok()) else { continue; };
        if pid != self_pid && !crate::console_probe::is_pid_alive(pid) {
            let _ = fs::remove_file(item.path());
        }
    }
}

enum RangeParse {
    Exact(u64, u64),
    Ignore,
    Unsatisfiable,
}

fn parse_byte_range(header: &str, file_len: u64) -> RangeParse {
    let trimmed = header.trim();
    if trimmed.len() < 6 || !trimmed[..6].eq_ignore_ascii_case("bytes=") {
        return RangeParse::Ignore;
    }
    let rest = &trimmed[6..];
    if rest.contains(',') {
        return RangeParse::Ignore;
    }
    let Some((s_str, e_str)) = rest.trim().split_once('-') else {
        return RangeParse::Unsatisfiable;
    };
    let (s_str, e_str) = (s_str.trim(), e_str.trim());
    if file_len == 0 {
        return RangeParse::Unsatisfiable;
    }
    if s_str.is_empty() {
        return match e_str.parse::<u64>() {
            Ok(suffix) if suffix > 0 => RangeParse::Exact(file_len.saturating_sub(suffix), file_len - 1),
            _ => RangeParse::Unsatisfiable,
        };
    }
    let Ok(start) = s_str.parse::<u64>() else {
        return RangeParse::Unsatisfiable;
    };
    if start >= file_len {
        return RangeParse::Unsatisfiable;
    }
    let end = if e_str.is_empty() {
        file_len - 1
    } else {
        match e_str.parse::<u64>() {
            Ok(p) if p >= start => p.min(file_len - 1),
            _ => return RangeParse::Unsatisfiable,
        }
    };
    RangeParse::Exact(start, end)
}

fn make_temp_part_path(dest_dir: &Path) -> PathBuf {
    let pid = std::process::id();
    let nanos = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or(0);
    let seq = UPLOAD_SEQ.fetch_add(1, Ordering::Relaxed);
    dest_dir.join(format!(".cmdlink_up_{}_{}_{}.part", pid, nanos, seq))
}

fn numbered_name(name: &str, idx: u32) -> String {
    match name.rfind('.') {
        Some(dot) if dot > 0 => format!("{} ({}){}", &name[..dot], idx, &name[dot..]),
        _ => format!("{} ({})", name, idx),
    }
}

fn finalize_with_auto_rename(
    temp_path: &Path,
    dest_dir: &Path,
    base_name: &str,
) -> Result<(PathBuf, String), (u16, String)> {
    for idx in 0..10_000u32 {
        let cand_name = if idx == 0 { base_name.to_string() } else { numbered_name(base_name, idx) };
        let cand_path = dest_dir.join(&cand_name);
        match move_file_ex(temp_path, &cand_path, false) {
            Ok(()) => return Ok((cand_path, cand_name)),
            Err(code) if code == ERROR_FILE_EXISTS || code == ERROR_ALREADY_EXISTS => continue,
            Err(code) => return Err((400, format!("Finalize upload failed: Win32 {}", code))),
        }
    }
    Err((409, "Too many existing conflicting files".to_string()))
}

fn move_file_ex(src: &Path, dst: &Path, replace: bool) -> Result<(), u32> {
    let src_w = wide(&src.to_string_lossy());
    let dst_w = wide(&dst.to_string_lossy());
    let flags = if replace { MOVEFILE_REPLACE_EXISTING } else { 0 };
    unsafe {
        if MoveFileExW(src_w.as_ptr(), dst_w.as_ptr(), flags) != 0 {
            Ok(())
        } else {
            Err(GetLastError())
        }
    }
}

fn sanitize_ascii_header_name(name: &str) -> String {
    let out: String = name
        .chars()
        .map(|ch| {
            if ch.is_ascii() && (ch as u32) >= 0x20 && ch != '"' && ch != '\\' && ch != ';' {
                ch
            } else {
                '_'
            }
        })
        .collect();
    if out.is_empty() { "download.bin".to_string() } else { out }
}

pub fn peer_for_audit(stream: &TcpStream, req: &HttpRequest) -> String {
    let ip = stream.peer_addr().map(|a| a.ip());
    if let Ok(addr_ip) = ip {
        if crate::server::is_trusted_iroh_bridge(req, addr_ip) {
            if let Some(pid) = req.header("x-cmdlink-peer-id") {
                return pid.to_string();
            }
        }
        return addr_ip.to_string();
    }
    "unknown".to_string()
}

fn write_err(stream: &mut TcpStream, code: u16, msg: &str) {
    let reason = match code {
        403 => "Forbidden",
        404 => "Not Found",
        409 => "Conflict",
        500 => "Internal Server Error",
        _ => "Bad Request",
    };
    write_json_response(stream, code, reason, &json!({ "error": msg }).to_string());
}
