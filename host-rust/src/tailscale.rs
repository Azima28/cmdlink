use crate::autostart::wide;
pub use crate::tailscale_sec::{
    ensure_admin_programdata_dir, find_tailscale_exe_trusted, verify_tailscale_authenticode,
};
use crate::tailscale_sec::download_tailscale_winhttp;
use crate::win_tasks::{elevate_self, ElevatedOp};
use serde::Serialize;
use std::fs;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::ptr::{null, null_mut};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, OnceLock};
use std::thread;
use std::time::{Duration, Instant, SystemTime};
use windows_sys::Win32::Foundation::{ERROR_SUCCESS, HWND};
use windows_sys::Win32::System::Registry::{
    RegCloseKey, RegOpenKeyExW, RegQueryValueExW, HKEY, HKEY_LOCAL_MACHINE, KEY_QUERY_VALUE,
};
use windows_sys::Win32::System::Threading::CREATE_NO_WINDOW;
use windows_sys::Win32::UI::Shell::ShellExecuteW;
use windows_sys::Win32::UI::WindowsAndMessaging::{PostMessageW, SW_SHOWNORMAL, WM_APP};

pub const WM_TS_UPDATE: u32 = WM_APP + 4;
const TS_CACHE_TTL: Duration = Duration::from_secs(10);

#[derive(Debug, Clone, Serialize)]
pub struct TailscaleInfo {
    pub status: String,
    pub ip: Option<String>,
    pub auth_url: Option<String>,
    pub unattended: bool,
    pub busy_phase: Option<String>,
    pub progress_pct: Option<u8>,
    pub detail: String,
}

#[derive(Default, Clone)]
struct InstallState {
    active: bool,
    busy_phase: Option<String>,
    progress_pct: Option<u8>,
    detail: Option<String>,
}

static INSTALL_STATE: OnceLock<Mutex<InstallState>> = OnceLock::new();
static TS_CACHE: OnceLock<Mutex<Option<(TailscaleInfo, Instant)>>> = OnceLock::new();
static TS_VERIFIED_BIN: OnceLock<Mutex<Option<(PathBuf, u64, Option<SystemTime>)>>> = OnceLock::new();
static TS_REFRESH_IN_FLIGHT: AtomicBool = AtomicBool::new(false);

fn install_lock() -> &'static Mutex<InstallState> {
    INSTALL_STATE.get_or_init(|| Mutex::new(InstallState::default()))
}

fn ts_cache() -> &'static Mutex<Option<(TailscaleInfo, Instant)>> {
    TS_CACHE.get_or_init(|| Mutex::new(None))
}

pub fn invalidate_tailscale_cache() {
    *ts_cache().lock().unwrap() = None;
    if let Some(m) = TS_VERIFIED_BIN.get() {
        *m.lock().unwrap() = None;
    }
}

pub fn find_tailscale_exe() -> Option<PathBuf> {
    let exe = find_tailscale_exe_trusted()?;
    let meta = fs::symlink_metadata(&exe).ok()?;
    let stamp = (exe.clone(), meta.len(), meta.modified().ok());
    let lock = TS_VERIFIED_BIN.get_or_init(|| Mutex::new(None));
    if lock.lock().unwrap().as_ref() == Some(&stamp) {
        return Some(exe);
    }
    if verify_tailscale_authenticode(&exe).is_ok() {
        *lock.lock().unwrap() = Some(stamp);
        Some(exe)
    } else {
        None
    }
}

pub fn detect_tailscale_ip() -> Option<String> {
    {
        let g = ts_cache().lock().unwrap();
        if let Some((ref info, at)) = *g {
            if at.elapsed() < TS_CACHE_TTL {
                return info.ip.clone();
            }
        }
    }
    let exe = find_tailscale_exe()?;
    let out = Command::new(exe)
        .args(["ip", "-4"])
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    let ip = String::from_utf8_lossy(&out.stdout)
        .lines()
        .next()?
        .trim()
        .to_string();
    if ip.starts_with("100.") {
        Some(ip)
    } else {
        None
    }
}

pub fn ensure_tailscale_async() {
    let Some(exe) = find_tailscale_exe() else {
        let _ = cached_tailscale_status();
        return;
    };
    thread::spawn(move || {
        let Ok(out) = Command::new(&exe)
            .args(["status", "--json"])
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .creation_flags(CREATE_NO_WINDOW)
            .output()
        else {
            return;
        };
        if !String::from_utf8_lossy(&out.stdout).contains("\"Running\"") {
            let _ = Command::new(exe)
                .args(["up", "--accept-routes=true", "--timeout=12s"])
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .creation_flags(CREATE_NO_WINDOW)
                .status();
        }
        let _ = probe_tailscale_status_fresh();
    });
}

fn check_unattended_mode(exe: &Path) -> bool {
    if let Ok(out) = Command::new(exe)
        .args(["debug", "prefs"])
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .creation_flags(CREATE_NO_WINDOW)
        .output()
    {
        if let Ok(v) = serde_json::from_slice::<serde_json::Value>(&out.stdout) {
            if v.get("ForceDaemon").and_then(|x| x.as_bool()) == Some(true)
                || v.get("UnattendedMode").and_then(|x| x.as_str()) == Some("always")
            {
                return true;
            }
        }
    }
    unsafe {
        let mut hkey: HKEY = null_mut();
        if RegOpenKeyExW(
            HKEY_LOCAL_MACHINE,
            wide(r"SOFTWARE\Tailscale IPN").as_ptr(),
            0,
            KEY_QUERY_VALUE,
            &mut hkey,
        ) == ERROR_SUCCESS
        {
            let mut buf = [0u8; 64];
            let mut len = buf.len() as u32;
            let rc = RegQueryValueExW(
                hkey,
                wide("UnattendedMode").as_ptr(),
                null_mut(),
                null_mut(),
                buf.as_mut_ptr(),
                &mut len,
            );
            RegCloseKey(hkey);
            if rc == ERROR_SUCCESS {
                let s = String::from_utf8_lossy(&buf[..len as usize]);
                if s.contains("always") || buf[0] == 1 {
                    return true;
                }
            }
        }
    }
    false
}

fn apply_busy_overlay(mut info: TailscaleInfo) -> TailscaleInfo {
    let busy = install_lock().lock().unwrap().clone();
    if busy.active {
        info.busy_phase = busy.busy_phase;
        info.progress_pct = busy.progress_pct;
        if let Some(d) = busy.detail {
            info.detail = d;
        }
    } else if let Some(d) = busy.detail {
        if info.status == "not_installed" {
            info.detail = d;
        }
    }
    info
}

pub fn probe_tailscale_status_fresh() -> TailscaleInfo {
    let base = match find_tailscale_exe() {
        None => TailscaleInfo {
            status: "not_installed".into(),
            ip: None,
            auth_url: None,
            unattended: false,
            busy_phase: None,
            progress_pct: None,
            detail: "Tailscale is not installed.".into(),
        },
        Some(exe) => {
            let unattended = check_unattended_mode(&exe);
            let out = Command::new(&exe)
                .args(["status", "--json"])
                .stdout(Stdio::piped())
                .stderr(Stdio::piped())
                .creation_flags(CREATE_NO_WINDOW)
                .output();
            if let Some(v) = out
                .ok()
                .and_then(|o| serde_json::from_slice::<serde_json::Value>(&o.stdout).ok())
            {
                let state = v.get("BackendState").and_then(|s| s.as_str()).unwrap_or("");
                let auth_url = v
                    .get("AuthURL")
                    .and_then(|s| s.as_str())
                    .filter(|s| !s.is_empty())
                    .map(String::from);
                let ip = v
                    .get("TailscaleIPs")
                    .and_then(|a| a.as_array())
                    .and_then(|arr| {
                        arr.iter()
                            .filter_map(|x| x.as_str())
                            .find(|s| s.starts_with("100."))
                            .map(String::from)
                    });
                let (status, detail) = match state {
                    "Running" => (
                        "running".into(),
                        format!("Connected ({})", ip.as_deref().unwrap_or("100.x")),
                    ),
                    "NeedsLogin" | "NeedsMachineAuth" => (
                        "needs_login".into(),
                        "Sign in to Tailscale to enable backup access.".into(),
                    ),
                    _ if auth_url.is_some() => (
                        "needs_login".into(),
                        "Sign in to Tailscale to enable backup access.".into(),
                    ),
                    _ => (
                        "stopped".into(),
                        "Tailscale service or tunnel is stopped.".into(),
                    ),
                };
                TailscaleInfo {
                    status,
                    ip,
                    auth_url,
                    unattended,
                    busy_phase: None,
                    progress_pct: None,
                    detail,
                }
            } else {
                TailscaleInfo {
                    status: "stopped".into(),
                    ip: None,
                    auth_url: None,
                    unattended,
                    busy_phase: None,
                    progress_pct: None,
                    detail: "Tailscale service is stopped.".into(),
                }
            }
        }
    };
    *ts_cache().lock().unwrap() = Some((base.clone(), Instant::now()));
    apply_busy_overlay(base)
}

pub fn probe_tailscale_status() -> TailscaleInfo {
    if let Some((cached, at)) = ts_cache().lock().unwrap().as_ref() {
        if at.elapsed() < TS_CACHE_TTL {
            return apply_busy_overlay(cached.clone());
        }
    }
    probe_tailscale_status_fresh()
}

/// Non-blocking Tailscale status read for GET /api/health: never spawns tailscale.exe inline.
pub fn cached_tailscale_status() -> TailscaleInfo {
    let cached_opt = ts_cache().lock().unwrap().clone();
    if let Some((info, at)) = cached_opt {
        if at.elapsed() >= TS_CACHE_TTL && !TS_REFRESH_IN_FLIGHT.swap(true, Ordering::AcqRel) {
            thread::spawn(|| {
                let _ = probe_tailscale_status_fresh();
                TS_REFRESH_IN_FLIGHT.store(false, Ordering::Release);
            });
        }
        return apply_busy_overlay(info);
    }

    if find_tailscale_exe_trusted().is_none() {
        let info = TailscaleInfo {
            status: "not_installed".into(),
            ip: None,
            auth_url: None,
            unattended: false,
            busy_phase: None,
            progress_pct: None,
            detail: "Tailscale is not installed.".into(),
        };
        *ts_cache().lock().unwrap() = Some((info.clone(), Instant::now()));
        return apply_busy_overlay(info);
    }

    if !TS_REFRESH_IN_FLIGHT.swap(true, Ordering::AcqRel) {
        thread::spawn(|| {
            let _ = probe_tailscale_status_fresh();
            TS_REFRESH_IN_FLIGHT.store(false, Ordering::Release);
        });
    }
    apply_busy_overlay(TailscaleInfo {
        status: "stopped".into(),
        ip: None,
        auth_url: None,
        unattended: false,
        busy_phase: None,
        progress_pct: None,
        detail: "Checking Tailscale...".into(),
    })
}

fn set_install_progress(
    active: bool,
    phase: Option<&str>,
    pct: Option<u8>,
    detail: Option<&str>,
) {
    let mut g = install_lock().lock().unwrap();
    g.active = active;
    g.busy_phase = phase.map(String::from);
    g.progress_pct = pct;
    g.detail = detail.map(String::from);
}

pub fn start_auto_install(hwnd_raw: isize, cfg_dir: PathBuf) {
    if install_lock().lock().unwrap().active {
        return;
    }
    set_install_progress(
        true,
        Some("Installing Tailscale (UAC prompt)..."),
        Some(15),
        None,
    );
    let notify = move || unsafe {
        if hwnd_raw != 0 {
            PostMessageW(hwnd_raw as HWND, WM_TS_UPDATE, 0, 0);
        }
    };
    notify();

    thread::spawn(move || {
        let res = (|| -> Result<(), String> {
            elevate_self(hwnd_raw as HWND, ElevatedOp::InstallTailscaleMsi, &cfg_dir)?;
            invalidate_tailscale_cache();
            set_install_progress(true, Some("Starting Tailscale service..."), Some(90), None);
            notify();
            for _ in 0..20 {
                if let Some(exe) = find_tailscale_exe() {
                    let st = probe_tailscale_status_fresh();
                    if st.status == "running" || st.status == "needs_login" {
                        break;
                    }
                    let _ = Command::new(exe)
                        .args(["up", "--timeout=4s"])
                        .stdout(Stdio::null())
                        .stderr(Stdio::null())
                        .creation_flags(CREATE_NO_WINDOW)
                        .status();
                }
                thread::sleep(Duration::from_millis(1000));
            }
            invalidate_tailscale_cache();
            let _ = probe_tailscale_status_fresh();
            Ok(())
        })();
        match res {
            Ok(()) => set_install_progress(false, None, None, None),
            Err(e) => set_install_progress(false, None, None, Some(&e)),
        }
        notify();
    });
}

pub fn run_verified_installer_elevated() -> Result<(), String> {
    let staging = ensure_admin_programdata_dir(Some("staging"))?;
    let path = staging.join(format!("tailscale_setup_{}.exe", std::process::id()));
    let res = (|| -> Result<(), String> {
        download_tailscale_winhttp(&path, &|| {})?;
        verify_tailscale_authenticode(&path)?;
        let status = Command::new(&path)
            .arg("/S")
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .creation_flags(CREATE_NO_WINDOW)
            .status()
            .map_err(|e| format!("Failed to run installer: {}", e))?;
        if !status.success() {
            return Err(format!("Tailscale installer exited with {}", status));
        }
        Ok(())
    })();
    let _ = fs::remove_file(&path);
    invalidate_tailscale_cache();
    res
}

pub fn open_tailscale_login(hwnd: HWND) {
    if let Some(url) = probe_tailscale_status().auth_url {
        if url.starts_with("https://") {
            open_https_url(hwnd, &url);
            invalidate_tailscale_cache();
            return;
        }
    }
    let hwnd_raw = hwnd as isize;
    thread::spawn(move || {
        if let Some(exe) = find_tailscale_exe() {
            if let Ok(o) = Command::new(exe)
                .args(["login", "--timeout=10s"])
                .stdout(Stdio::piped())
                .stderr(Stdio::piped())
                .creation_flags(CREATE_NO_WINDOW)
                .output()
            {
                let text = format!(
                    "{}\n{}",
                    String::from_utf8_lossy(&o.stdout),
                    String::from_utf8_lossy(&o.stderr)
                );
                if let Some(url) = text
                    .split_whitespace()
                    .find(|w| w.starts_with("https://login.tailscale.com/"))
                {
                    open_https_url(hwnd_raw as HWND, url);
                }
            }
        }
        invalidate_tailscale_cache();
        let _ = probe_tailscale_status_fresh();
        unsafe {
            if hwnd_raw != 0 {
                PostMessageW(hwnd_raw as HWND, WM_TS_UPDATE, 0, 0);
            }
        }
    });
}

fn open_https_url(hwnd: HWND, url: &str) {
    if url.starts_with("https://") {
        unsafe {
            ShellExecuteW(
                hwnd,
                wide("open").as_ptr(),
                wide(url).as_ptr(),
                null(),
                null(),
                SW_SHOWNORMAL,
            );
        }
    }
}
