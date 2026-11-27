use crate::config::{config_dir, is_systemprofile_path};
use crate::manager::SessionManager;
use crate::rd_capture::MonitorEntry;
use crate::rd_proto::MonitorInfo;
use crate::ws::{write_json_response, HttpRequest};
use serde::Serialize;
use serde_json::json;
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::mem::{size_of, zeroed};
use std::os::windows::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};
use std::ptr::{null, null_mut};
use std::sync::{Arc, OnceLock};
use std::thread;
use std::time::Duration;
use windows::Win32::Foundation::RECT;
use windows_sys::Win32::Foundation::{CloseHandle, GetLastError, ERROR_INSUFFICIENT_BUFFER, HANDLE};
use windows_sys::Win32::Graphics::Gdi::{
    EnumDisplayDevicesW, EnumDisplaySettingsW, DEVMODEW, DISPLAY_DEVICEW,
    DISPLAY_DEVICE_ATTACHED_TO_DESKTOP, DISPLAY_DEVICE_PRIMARY_DEVICE, ENUM_CURRENT_SETTINGS,
};
use windows_sys::Win32::System::RemoteDesktop::{
    ProcessIdToSessionId, WTSActive, WTSConnectState, WTSConnected, WTSDisconnected, WTSDomainName,
    WTSEnumerateSessionsW, WTSFreeMemory, WTSGetActiveConsoleSessionId, WTSQuerySessionInformationW,
    WTSQueryUserToken, WTSUserName, WTSWinStationName, WTS_CURRENT_SERVER_HANDLE, WTS_SESSION_INFOW,
};
use windows_sys::Win32::UI::Shell::GetUserProfileDirectoryW;
use windows_sys::Win32::UI::WindowsAndMessaging::{
    GetSystemMetrics, SM_CXSCREEN, SM_CYSCREEN, SM_XVIRTUALSCREEN, SM_YVIRTUALSCREEN,
};

const TARGET_SESSION_FILE: &str = "target_session.txt";
static TARGET_USER_OVERRIDE: OnceLock<String> = OnceLock::new();

pub fn set_target_user_override(user: String) {
    let trimmed = user.trim().to_string();
    if !trimmed.is_empty() { let _ = TARGET_USER_OVERRIDE.set(trimmed); }
}

pub fn target_user_override() -> Option<&'static str> {
    TARGET_USER_OVERRIDE.get().map(String::as_str)
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TargetSessionMode {
    Auto,
    User(String),
    SessionId(u32),
}

impl TargetSessionMode {
    pub fn to_config_value(&self) -> String {
        match self {
            TargetSessionMode::Auto => "auto".to_string(),
            TargetSessionMode::User(u) => format!("user:{}", u),
            TargetSessionMode::SessionId(sid) => format!("sid:{}", sid),
        }
    }
}

pub fn parse_target_mode(raw: &str) -> Result<TargetSessionMode, String> {
    let s = raw.trim();
    if s.is_empty() || s.eq_ignore_ascii_case("auto") { return Ok(TargetSessionMode::Auto); }
    if s.chars().any(|c| c.is_control() || c == '"' || c == '\'') {
        return Err("Invalid characters in target session".into());
    }
    if let Some(rest) = s.strip_prefix("user:").or_else(|| s.strip_prefix("USER:")) {
        let u = rest.trim();
        if u.is_empty() || u.len() > 128 { return Err("Target username must not be empty".into()); }
        return Ok(TargetSessionMode::User(u.to_string()));
    }
    if let Some(rest) = s.strip_prefix("sid:").or_else(|| s.strip_prefix("SID:")) {
        let sid = rest.trim().parse::<u32>().map_err(|_| "Invalid target session ID".to_string())?;
        if sid == 0 { return Err("Cannot target Session 0 (Services)".into()); }
        return Ok(TargetSessionMode::SessionId(sid));
    }
    if s.len() <= 128 { return Ok(TargetSessionMode::User(s.to_string())); }
    Err("Unsupported target session format".into())
}

pub fn read_target_mode(dir: &Path) -> TargetSessionMode {
    let path = dir.join(TARGET_SESSION_FILE);
    if !crate::fs_paths::is_reparse(&path) {
        if let Ok(raw) = fs::read_to_string(&path) {
            if let Ok(mode) = parse_target_mode(&raw) { return mode; }
        }
    }
    if let Some(cli_user) = target_user_override() {
        return TargetSessionMode::User(cli_user.to_string());
    }
    TargetSessionMode::Auto
}

pub fn write_target_mode(dir: &Path, mode: &TargetSessionMode) -> Result<(), String> {
    if crate::fs_paths::is_reparse(dir) { return Err("Refusing symlink config directory".into()); }
    fs::create_dir_all(dir).map_err(|e| format!("create_dir_all: {}", e))?;
    let path = dir.join(TARGET_SESSION_FILE);
    if crate::fs_paths::is_reparse(&path) { return Err("Refusing symlink target_session file".into()); }
    let tmp = dir.join(format!(".target_session_{}.tmp", std::process::id()));
    let _ = fs::remove_file(&tmp);
    {
        let mut f = OpenOptions::new().write(true).create_new(true).custom_flags(0x0020_0000).open(&tmp)
            .map_err(|e| format!("open target_session tmp: {}", e))?;
        f.write_all(mode.to_config_value().as_bytes()).map_err(|e| format!("write target_session: {}", e))?;
    }
    fs::rename(&tmp, &path).map_err(|e| { let _ = fs::remove_file(&tmp); format!("rename target_session: {}", e) })
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct WindowsSessionEntry {
    pub session_id: u32,
    pub user_name: String,
    pub domain: String,
    pub station: String,
    pub state: String,
    pub is_rdp: bool,
    pub is_current: bool,
    pub home_dir: String,
}

unsafe fn wts_query_string(sid: u32, info_class: i32) -> String {
    let (mut ptr, mut bytes): (*mut u16, u32) = (null_mut(), 0);
    if WTSQuerySessionInformationW(WTS_CURRENT_SERVER_HANDLE, sid, info_class, &mut ptr, &mut bytes) == 0 || ptr.is_null() {
        return String::new();
    }
    let slice = std::slice::from_raw_parts(ptr, (bytes as usize) / 2);
    let len = slice.iter().position(|&c| c == 0).unwrap_or(slice.len());
    let out = String::from_utf16_lossy(&slice[..len]).trim().to_string();
    WTSFreeMemory(ptr as *mut _);
    out
}

unsafe fn wts_query_state(sid: u32) -> i32 {
    let (mut ptr, mut bytes): (*mut u16, u32) = (null_mut(), 0);
    if WTSQuerySessionInformationW(WTS_CURRENT_SERVER_HANDLE, sid, WTSConnectState, &mut ptr, &mut bytes) == 0 || ptr.is_null() {
        return -1;
    }
    let state = if bytes as usize >= size_of::<i32>() { *(ptr as *const i32) } else { -1 };
    WTSFreeMemory(ptr as *mut _);
    state
}

fn state_to_str(state: i32) -> &'static str {
    if state == WTSActive { "active" }
    else if state == WTSConnected { "connected" }
    else if state == WTSDisconnected { "disconnected" }
    else { "other" }
}

pub fn query_session_home(sid: u32) -> Option<PathBuf> {
    if sid == 0 { return None; }
    unsafe {
        let mut tok: HANDLE = null_mut();
        if WTSQueryUserToken(sid, &mut tok) == 0 || tok.is_null() { return None; }
        let (mut buf, mut cch) = (vec![0u16; 512], 512u32);
        let mut ok = GetUserProfileDirectoryW(tok, buf.as_mut_ptr(), &mut cch) != 0;
        if !ok && GetLastError() == ERROR_INSUFFICIENT_BUFFER && cch > 0 {
            buf.resize(cch as usize, 0);
            ok = GetUserProfileDirectoryW(tok, buf.as_mut_ptr(), &mut cch) != 0;
        }
        CloseHandle(tok);
        if !ok { return None; }
        let len = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
        let p = PathBuf::from(String::from_utf16_lossy(&buf[..len]));
        if !p.as_os_str().is_empty() && p.is_dir() && !is_systemprofile_path(&p) { Some(p) } else { None }
    }
}

pub fn enumerate_user_sessions(current_sid: u32) -> Vec<WindowsSessionEntry> {
    let mut out = Vec::new();
    unsafe {
        let (mut p_info, mut count): (*mut WTS_SESSION_INFOW, u32) = (null_mut(), 0);
        if WTSEnumerateSessionsW(WTS_CURRENT_SERVER_HANDLE, 0, 1, &mut p_info, &mut count) == 0 || p_info.is_null() {
            return out;
        }
        for item in std::slice::from_raw_parts(p_info, count as usize) {
            let sid = item.SessionId;
            if sid == 0 { continue; }
            let user_name = wts_query_string(sid, WTSUserName);
            let st_str = state_to_str(item.State);
            if st_str == "other" && user_name.is_empty() { continue; }
            let domain = wts_query_string(sid, WTSDomainName);
            let station = wts_query_string(sid, WTSWinStationName);
            let is_rdp = station.to_ascii_lowercase().starts_with("rdp");
            let home_dir = query_session_home(sid).map(|p| p.to_string_lossy().into_owned()).unwrap_or_else(|| {
                if sid == current_sid {
                    let uh = crate::config::resolve_user_home();
                    if !is_systemprofile_path(&uh) { return uh.to_string_lossy().into_owned(); }
                }
                String::new()
            });
            out.push(WindowsSessionEntry {
                session_id: sid, user_name, domain, station, state: st_str.to_string(),
                is_rdp, is_current: sid == current_sid, home_dir,
            });
        }
        WTSFreeMemory(p_info as *mut _);
    }
    out.sort_by_key(|s| (state_rank(&s.state), if s.is_current { 0 } else { 1 }, s.session_id));
    out
}

pub fn current_session_entry() -> WindowsSessionEntry {
    let mut sid = 0u32;
    unsafe { let _ = ProcessIdToSessionId(std::process::id(), &mut sid); }
    let (mut user_name, mut domain, mut station, st_str) = unsafe {(
        wts_query_string(sid, WTSUserName),
        wts_query_string(sid, WTSDomainName),
        wts_query_string(sid, WTSWinStationName),
        state_to_str(wts_query_state(sid)),
    )};
    if user_name.is_empty() && sid != 0 {
        if let Ok(u) = std::env::var("USERNAME") {
            let t = u.trim();
            if !t.is_empty() && !t.eq_ignore_ascii_case("SYSTEM") && !t.ends_with('$') { user_name = t.to_string(); }
        }
    }
    if domain.is_empty() && sid != 0 {
        if let Ok(d) = std::env::var("USERDOMAIN") { domain = d.trim().to_string(); }
    }
    let is_rdp = station.to_ascii_lowercase().starts_with("rdp");
    if station.is_empty() && sid != 0 && !user_name.is_empty() {
        station = if st_str == "disconnected" { "Disconnected".into() } else { "Console".into() };
    }
    let uh = crate::config::resolve_user_home();
    let home_dir = if !is_systemprofile_path(&uh) { uh.to_string_lossy().into_owned() } else { String::new() };
    WindowsSessionEntry {
        session_id: sid, user_name, domain, station, state: st_str.to_string(),
        is_rdp, is_current: true, home_dir,
    }
}

pub fn current_session_badge() -> String {
    let cur = current_session_entry();
    let kind = if cur.is_rdp { "RDP" } else if cur.state == "disconnected" { "Disconnected" } else if cur.session_id == 0 { "Service" } else { "Console" };
    if cur.user_name.is_empty() { format!("Lock Screen (#{})", cur.session_id) } else { format!("{} ({} #{})", cur.user_name, kind, cur.session_id) }
}

pub fn is_current_session_rdp() -> bool {
    let mut sid = 0u32;
    unsafe { let _ = ProcessIdToSessionId(std::process::id(), &mut sid); }
    sid != 0 && unsafe { wts_query_string(sid, WTSWinStationName) }.to_ascii_lowercase().starts_with("rdp")
}

pub fn disconnected_session_hint() -> Option<String> {
    let cur = current_session_entry();
    if cur.session_id != 0 && cur.state == "disconnected" {
        let who = if cur.user_name.is_empty() { "user" } else { &cur.user_name };
        Some(format!("Windows session {} ({}) is disconnected (RDP closed). Reconnect RDP or switch Windows user.", cur.session_id, who))
    } else {
        None
    }
}

pub fn owner_username_from_home(home: Option<&Path>) -> Option<String> {
    let p = home?;
    if is_systemprofile_path(p) || p.to_string_lossy().len() <= 3 { return None; }
    let leaf = p.file_name()?.to_str()?.trim();
    if leaf.is_empty() || matches!(leaf.to_ascii_lowercase().as_str(), "public" | "default" | "default user" | "all users" | "users") {
        return None;
    }
    Some(leaf.to_string())
}

fn state_rank(st: &str) -> u8 {
    match st { "active" => 0, "connected" => 1, "disconnected" => 2, _ => 3 }
}

fn session_matches_user(s: &WindowsSessionEntry, target: &str) -> bool {
    if s.user_name.is_empty() { return false; }
    if s.user_name.eq_ignore_ascii_case(target) { return true; }
    !s.domain.is_empty() && format!("{}\\{}", s.domain, s.user_name).eq_ignore_ascii_case(target)
}

fn pick_best_by_user(sessions: &[WindowsSessionEntry], user: &str, owner_home: Option<&Path>) -> Option<WindowsSessionEntry> {
    let home_str = owner_home.filter(|p| !is_systemprofile_path(p) && p.to_string_lossy().len() > 3).map(|p| p.to_string_lossy().to_ascii_lowercase());
    sessions.iter()
        .filter(|s| session_matches_user(s, user) || home_str.as_ref().map(|h| !s.home_dir.is_empty() && s.home_dir.to_ascii_lowercase() == *h).unwrap_or(false))
        .min_by_key(|s| (state_rank(&s.state), if s.is_rdp { 0 } else { 1 }, s.session_id))
        .cloned()
}

pub fn select_target_session(
    sessions: &[WindowsSessionEntry], mode: &TargetSessionMode, owner_home: Option<&Path>, console_sid: Option<u32>,
) -> Option<WindowsSessionEntry> {
    match mode {
        TargetSessionMode::SessionId(sid) => sessions.iter().find(|s| s.session_id == *sid && state_rank(&s.state) <= 2).cloned(),
        TargetSessionMode::User(target_user) => {
            if let Some(found) = pick_best_by_user(sessions, target_user, None) { return Some(found); }
            if let Some(csid) = console_sid {
                if let Some(lock) = sessions.iter().find(|s| s.session_id == csid && s.user_name.is_empty() && state_rank(&s.state) <= 1) {
                    return Some(lock.clone());
                }
            }
            None
        }
        TargetSessionMode::Auto => {
            if let Some(owner_name) = owner_username_from_home(owner_home) {
                if let Some(found) = pick_best_by_user(sessions, &owner_name, owner_home) { return Some(found); }
            }
            if let Some(csid) = console_sid {
                if let Some(con) = sessions.iter().find(|s| s.session_id == csid && state_rank(&s.state) <= 1) { return Some(con.clone()); }
            }
            sessions.iter().filter(|s| state_rank(&s.state) <= 2).min_by_key(|s| (state_rank(&s.state), s.session_id)).cloned()
        }
    }
}

pub fn resolve_target_session(cfg_dir: &Path, owner_home: Option<&Path>) -> Option<WindowsSessionEntry> {
    let sessions = enumerate_user_sessions(0);
    let console_raw = unsafe { WTSGetActiveConsoleSessionId() };
    let console_sid = if console_raw != 0xFFFF_FFFF && console_raw != 0 { Some(console_raw) } else { None };
    select_target_session(&sessions, &read_target_mode(cfg_dir), owner_home, console_sid)
}

pub fn enumerate_gdi_monitors_fallback() -> Vec<MonitorEntry> {
    let mut out = Vec::new();
    unsafe {
        let mut idx = 0u32;
        loop {
            let mut dd: DISPLAY_DEVICEW = zeroed(); dd.cb = size_of::<DISPLAY_DEVICEW>() as u32;
            if EnumDisplayDevicesW(null(), idx, &mut dd, 0) == 0 { break; }
            idx += 1;
            if (dd.StateFlags & DISPLAY_DEVICE_ATTACHED_TO_DESKTOP) == 0 { continue; }
            let mut dm: DEVMODEW = zeroed(); dm.dmSize = size_of::<DEVMODEW>() as u16;
            if EnumDisplaySettingsW(dd.DeviceName.as_ptr(), ENUM_CURRENT_SETTINGS, &mut dm) == 0 || dm.dmPelsWidth == 0 || dm.dmPelsHeight == 0 {
                continue;
            }
            let pos = dm.Anonymous1.Anonymous2.dmPosition;
            let (w, h) = (dm.dmPelsWidth as i32, dm.dmPelsHeight as i32);
            let len = dd.DeviceName.iter().position(|&c| c == 0).unwrap_or(dd.DeviceName.len());
            let gdi_name = String::from_utf16_lossy(&dd.DeviceName[..len]);
            let id = out.len();
            let primary = (dd.StateFlags & DISPLAY_DEVICE_PRIMARY_DEVICE) != 0 || (pos.x == 0 && pos.y == 0);
            out.push(MonitorEntry {
                info: MonitorInfo {
                    id, name: format!("Display {}", id + 1), w: w.clamp(1, u16::MAX as i32) as u16,
                    h: h.clamp(1, u16::MAX as i32) as u16, primary, is_virtual: false, dpi_pct: crate::rd_vdd::query_gdi_dpi_pct(&gdi_name),
                },
                adapter_idx: u32::MAX, output_idx: u32::MAX,
                rect: RECT { left: pos.x, top: pos.y, right: pos.x + w, bottom: pos.y + h },
                gdi_name, adapter_luid: 0, is_virtual: false,
            });
        }
        if out.is_empty() {
            let (vx, vy, vw, vh) = (GetSystemMetrics(SM_XVIRTUALSCREEN), GetSystemMetrics(SM_YVIRTUALSCREEN), GetSystemMetrics(SM_CXSCREEN), GetSystemMetrics(SM_CYSCREEN));
            if vw > 0 && vh > 0 {
                out.push(MonitorEntry {
                    info: MonitorInfo { id: 0, name: "Display 1".into(), w: vw.clamp(1, u16::MAX as i32) as u16, h: vh.clamp(1, u16::MAX as i32) as u16, primary: true, is_virtual: false, dpi_pct: 100 },
                    adapter_idx: u32::MAX, output_idx: u32::MAX, rect: RECT { left: vx, top: vy, right: vx + vw, bottom: vy + vh },
                    gdi_name: String::new(), adapter_luid: 0, is_virtual: false,
                });
            }
        }
    }
    if !out.is_empty() && !out.iter().any(|m| m.info.primary) { out[0].info.primary = true; }
    out
}

pub fn route_system_api(stream: &mut std::net::TcpStream, req: &HttpRequest, mgr: &Arc<SessionManager>) {
    if req.method == "GET" && req.path == "/api/system/sessions" {
        let cur = current_session_entry();
        let sessions = enumerate_user_sessions(cur.session_id);
        let body = json!({
            "ok": true, "current_session_id": cur.session_id, "current_user": cur.user_name,
            "current_station": cur.station, "current_state": cur.state, "is_rdp": cur.is_rdp,
            "target_mode": read_target_mode(&config_dir()).to_config_value(),
            "can_switch": crate::session_broker::is_session_worker(), "sessions": sessions
        }).to_string();
        write_json_response(stream, 200, "OK", &body);
        return;
    }
    if req.method == "POST" && req.path == "/api/system/target-session" {
        if !crate::session_broker::is_session_worker() {
            write_json_response(stream, 400, "Bad Request", r#"{"error":"Switching Windows users remotely requires System Boot Startup on the PC (or open CmdLink directly inside the target user's RDP session)."}"#);
            return;
        }
        let Ok(v) = serde_json::from_slice::<serde_json::Value>(&req.body) else {
            write_json_response(stream, 400, "Bad Request", r#"{"error":"Invalid JSON body"}"#);
            return;
        };
        let mode = match parse_target_mode(v.get("target").and_then(|x| x.as_str()).unwrap_or("")) {
            Ok(m) => m,
            Err(e) => { write_json_response(stream, 400, "Bad Request", &json!({ "error": e }).to_string()); return; }
        };
        let cur_sid = crate::session_broker::current_session_id();
        let sessions = enumerate_user_sessions(cur_sid);
        match &mode {
            TargetSessionMode::SessionId(sid) if !sessions.iter().any(|s| s.session_id == *sid) => {
                write_json_response(stream, 400, "Bad Request", &json!({ "error": format!("Windows session {} is no longer active", sid) }).to_string());
                return;
            }
            TargetSessionMode::User(u) if !sessions.iter().any(|s| session_matches_user(s, u)) => {
                write_json_response(stream, 400, "Bad Request", &json!({ "error": format!("Windows user '{}' is not currently logged in", u) }).to_string());
                return;
            }
            _ => {}
        }
        if let Err(e) = write_target_mode(&config_dir(), &mode) {
            write_json_response(stream, 500, "Internal Server Error", &json!({ "error": e }).to_string());
            return;
        }
        let restarting = select_target_session(&sessions, &mode, None, None).map(|s| s.session_id != cur_sid).unwrap_or(true);
        let body = json!({ "ok": true, "target": mode.to_config_value(), "restarting": restarting, "current_session_id": cur_sid }).to_string();
        write_json_response(stream, 200, "OK", &body);
        if restarting {
            let mgr_cl = mgr.clone();
            thread::spawn(move || {
                thread::sleep(Duration::from_millis(180));
                if !crate::pair_ui::request_switch_session_exit() {
                    crate::rd_session::disconnect_all_sessions();
                    crate::privacy_curtain::disable();
                    mgr_cl.shutdown_all();
                    std::process::exit(crate::session_broker::EXIT_SWITCH_SESSION);
                }
            });
        }
        return;
    }
    write_json_response(stream, 404, "Not Found", r#"{"error":"Route not found"}"#);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mk(sid: u32, user: &str, station: &str, state: &str, rdp: bool, home: &str) -> WindowsSessionEntry {
        WindowsSessionEntry {
            session_id: sid, user_name: user.into(), domain: "OFFICEPC".into(),
            station: station.into(), state: state.into(), is_rdp: rdp, is_current: false, home_dir: home.into(),
        }
    }

    #[test]
    fn test_rdp_owner_beats_physical_console() {
        let sessions = vec![
            mk(1, "cashier", "Console", "active", false, r"C:\Users\cashier"),
            mk(2, "alice", "RDP-Tcp#4", "active", true, r"C:\Users\alice"),
        ];
        let picked = select_target_session(&sessions, &TargetSessionMode::Auto, Some(Path::new(r"C:\Users\alice")), Some(1)).unwrap();
        assert_eq!((picked.session_id, picked.user_name.as_str(), picked.is_rdp), (2, "alice", true));
    }

    #[test]
    fn test_disconnected_rdp_owner_keeps_session() {
        let sessions = vec![
            mk(1, "cashier", "Console", "active", false, r"C:\Users\cashier"),
            mk(2, "alice", "", "disconnected", false, r"C:\Users\alice"),
        ];
        let picked = select_target_session(&sessions, &TargetSessionMode::Auto, Some(Path::new(r"C:\Users\alice")), Some(1)).unwrap();
        assert_eq!((picked.session_id, picked.state.as_str()), (2, "disconnected"));
    }

    #[test]
    fn test_pinned_user_never_hijacks_other_user() {
        let sessions = vec![mk(1, "cashier", "Console", "active", false, r"C:\Users\cashier")];
        assert!(select_target_session(&sessions, &TargetSessionMode::User("alice".into()), Some(Path::new(r"C:\Users\alice")), Some(1)).is_none());
        let lock_only = vec![mk(1, "", "Console", "connected", false, "")];
        assert_eq!(select_target_session(&lock_only, &TargetSessionMode::User("alice".into()), None, Some(1)).unwrap().session_id, 1);
    }

    #[test]
    fn test_parse_target_mode_and_owner_home() {
        assert_eq!(parse_target_mode("auto").unwrap(), TargetSessionMode::Auto);
        assert_eq!(parse_target_mode("user:alice").unwrap(), TargetSessionMode::User("alice".into()));
        assert_eq!(parse_target_mode("sid:2").unwrap(), TargetSessionMode::SessionId(2));
        assert!(parse_target_mode("sid:0").is_err());
        assert!(parse_target_mode("user:   ").is_err());
        assert!(parse_target_mode("user:a\nb").is_err());
        assert!(parse_target_mode("user:bad\"q").is_err());
        assert_eq!(owner_username_from_home(Some(Path::new(r"C:\Users\alice"))).as_deref(), Some("alice"));
        assert_eq!(owner_username_from_home(Some(Path::new(r"C:\Users\Public"))), None);
        assert_eq!(owner_username_from_home(Some(Path::new(r"C:\Windows\system32\config\systemprofile"))), None);
    }
}
