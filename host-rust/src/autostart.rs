use crate::config::{config_dir, has_config_dir_override};
use std::ffi::OsStr;
use std::os::windows::ffi::OsStrExt;
use std::ptr::{copy_nonoverlapping, null, null_mut};
use std::sync::OnceLock;
use windows_sys::Win32::Foundation::{
    CloseHandle, ERROR_ACCESS_DENIED, ERROR_ALREADY_EXISTS, ERROR_SUCCESS, GetLastError, HWND,
};
use windows_sys::Win32::Graphics::Gdi::{CreateBitmap, DeleteObject};
use windows_sys::Win32::System::DataExchange::{
    CloseClipboard, EmptyClipboard, OpenClipboard, SetClipboardData,
};
use windows_sys::Win32::System::Memory::{GlobalAlloc, GlobalLock, GlobalUnlock, GMEM_MOVEABLE};
use windows_sys::Win32::System::Registry::{
    RegCloseKey, RegDeleteValueW, RegOpenKeyExW, RegQueryValueExW, RegSetValueExW, HKEY,
    KEY_QUERY_VALUE, KEY_SET_VALUE, REG_SZ,
};
use windows_sys::Win32::System::Threading::CreateMutexW;
use windows_sys::Win32::UI::WindowsAndMessaging::{
    AllowSetForegroundWindow, CreateIconIndirect, FindWindowW, GetWindowThreadProcessId,
    PostMessageW, ASFW_ANY, HICON, ICONINFO, WM_APP,
};

const RUN_SUBKEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
const RUN_VALUE: &str = "CmdLinkHost";

pub const PAIR_WINDOW_CLASS: &str = "CmdLinkHostWindow";
pub const WM_SHOW_PAIR: u32 = WM_APP + 2;
const CF_UNICODETEXT: u32 = 13;

static INSTANCE_MUTEX: OnceLock<isize> = OnceLock::new();
static WORKER_MUTEX: OnceLock<isize> = OnceLock::new();

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StartupMode {
    Off,
    Login,
    BootTask,
}

impl StartupMode {
    pub fn as_str(&self) -> &'static str {
        match self {
            StartupMode::Off => "off",
            StartupMode::Login => "login",
            StartupMode::BootTask => "boot_task",
        }
    }
}

pub fn wide(s: &str) -> Vec<u16> {
    OsStr::new(s).encode_wide().chain(Some(0)).collect()
}

/// Ensures only one CmdLink Host daemon runs per Windows interactive session,
/// while allowing independent users (e.g. Console + RDP) to coexist cleanly.
pub fn acquire_single_instance(session_worker: bool) -> bool {
    unsafe {
        if session_worker {
            let wm = CreateMutexW(null(), 1, wide("Global\\CmdLinkBootWorkerSingleton").as_ptr());
            let werr = GetLastError();
            if wm.is_null() {
                if werr == ERROR_ACCESS_DENIED || werr == ERROR_ALREADY_EXISTS {
                    return false;
                }
            } else if werr == ERROR_ALREADY_EXISTS {
                CloseHandle(wm);
                return false;
            } else {
                let _ = WORKER_MUTEX.set(wm as isize);
            }
        }
        let name = wide("Local\\CmdLinkHostSingleton");
        let h = CreateMutexW(null(), 1, name.as_ptr());
        let err = GetLastError();
        if h.is_null() {
            return err != ERROR_ACCESS_DENIED && err != ERROR_ALREADY_EXISTS;
        }
        if err == ERROR_ALREADY_EXISTS {
            CloseHandle(h);
            return false;
        }
        let _ = INSTANCE_MUTEX.set(h as isize);
        true
    }
}

/// Brings an already-running CmdLink Control Center window to the foreground.
pub fn bring_existing_to_front() -> bool {
    let cls = wide(PAIR_WINDOW_CLASS);
    unsafe {
        let hwnd = FindWindowW(cls.as_ptr(), null());
        if !hwnd.is_null() {
            let mut pid: u32 = 0;
            GetWindowThreadProcessId(hwnd, &mut pid);
            let _ = AllowSetForegroundWindow(if pid != 0 { pid } else { ASFW_ANY });
            return PostMessageW(hwnd, WM_SHOW_PAIR, 0, 0) != 0;
        }
    }
    false
}

pub fn detect_startup_mode() -> StartupMode {
    if crate::win_tasks::is_boot_task_installed() {
        StartupMode::BootTask
    } else if is_autostart_enabled() {
        StartupMode::Login
    } else {
        StartupMode::Off
    }
}

pub fn detect_startup_mode_cached() -> StartupMode {
    if crate::win_tasks::is_boot_task_installed_cached() {
        StartupMode::BootTask
    } else if is_autostart_enabled() {
        StartupMode::Login
    } else {
        StartupMode::Off
    }
}

pub fn is_autostart_enabled() -> bool {
    let subkey = wide(RUN_SUBKEY);
    let val = wide(RUN_VALUE);
    crate::session_broker::with_interactive_user_hkcu(KEY_QUERY_VALUE, |root| unsafe {
        let mut hkey: HKEY = null_mut();
        if RegOpenKeyExW(root, subkey.as_ptr(), 0, KEY_QUERY_VALUE, &mut hkey) != ERROR_SUCCESS {
            return false;
        }
        let mut size: u32 = 0;
        let exists = RegQueryValueExW(hkey, val.as_ptr(), null_mut(), null_mut(), null_mut(), &mut size) == ERROR_SUCCESS;
        RegCloseKey(hkey);
        exists
    })
    .unwrap_or(false)
}

pub fn install_autostart() -> Result<String, String> {
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let exe_s = crate::win_tasks::validate_safe_dir_arg(&exe)?;
    let cmd = if has_config_dir_override() {
        let dir = config_dir();
        let dir_s = crate::win_tasks::validate_safe_dir_arg(&dir)?;
        format!("\"{}\" --tray --config-dir \"{}\"", exe_s, dir_s)
    } else {
        format!("\"{}\" --tray", exe_s)
    };
    let (subkey, val, data) = (wide(RUN_SUBKEY), wide(RUN_VALUE), wide(&cmd));
    let res = crate::session_broker::with_interactive_user_hkcu(KEY_SET_VALUE, |root| unsafe {
        let mut hkey: HKEY = null_mut();
        let rc = RegOpenKeyExW(root, subkey.as_ptr(), 0, KEY_SET_VALUE, &mut hkey);
        if rc != ERROR_SUCCESS {
            return Err(format!("RegOpenKeyExW failed: {}", rc));
        }
        let byte_len = (data.len() * std::mem::size_of::<u16>()) as u32;
        let rc2 = RegSetValueExW(hkey, val.as_ptr(), 0, REG_SZ, data.as_ptr() as *const u8, byte_len);
        RegCloseKey(hkey);
        if rc2 != ERROR_SUCCESS {
            return Err(format!("RegSetValueExW failed: {}", rc2));
        }
        Ok(())
    });
    match res {
        Some(Ok(())) => Ok(cmd),
        Some(Err(e)) => Err(e),
        None => Err("No interactive user session available for autostart".into()),
    }
}

pub fn uninstall_autostart() -> Result<(), String> {
    let (subkey, val) = (wide(RUN_SUBKEY), wide(RUN_VALUE));
    let res = crate::session_broker::with_interactive_user_hkcu(KEY_SET_VALUE, |root| unsafe {
        let mut hkey: HKEY = null_mut();
        let rc = RegOpenKeyExW(root, subkey.as_ptr(), 0, KEY_SET_VALUE, &mut hkey);
        if rc != ERROR_SUCCESS {
            return Err(format!("RegOpenKeyExW failed: {}", rc));
        }
        let _ = RegDeleteValueW(hkey, val.as_ptr());
        RegCloseKey(hkey);
        Ok(())
    });
    match res {
        Some(r) => r,
        None => Err("No interactive user session available for autostart".into()),
    }
}

pub fn copy_to_clipboard(hwnd: HWND, text: &str) -> bool {
    let utf16 = wide(text);
    let bytes = utf16.len() * std::mem::size_of::<u16>();
    unsafe {
        if OpenClipboard(hwnd) == 0 {
            return false;
        }
        EmptyClipboard();
        let hmem = GlobalAlloc(GMEM_MOVEABLE, bytes);
        if hmem.is_null() {
            CloseClipboard();
            return false;
        }
        let ptr = GlobalLock(hmem);
        if !ptr.is_null() {
            copy_nonoverlapping(utf16.as_ptr() as *const u8, ptr as *mut u8, bytes);
            GlobalUnlock(hmem);
            SetClipboardData(CF_UNICODETEXT, hmem);
        }
        CloseClipboard();
        true
    }
}

/// Builds a 32x32 amber-on-obsidian ">_" icon directly in memory.
pub fn create_cmdlink_icon() -> HICON {
    const N: usize = 32;
    let mut bgra = vec![0u32; N * N];
    let bg = 0xFF11151Cu32;
    let border = 0xFF283140u32;
    let amber = 0xFFE8A838u32;

    for y in 0..N {
        for x in 0..N {
            let corner = (x < 3 && y < 3)
                || (x >= N - 3 && y < 3)
                || (x < 3 && y >= N - 3)
                || (x >= N - 3 && y >= N - 3);
            if corner {
                continue;
            }
            let edge = x == 0 || y == 0 || x == N - 1 || y == N - 1;
            bgra[y * N + x] = if edge { border } else { bg };
        }
    }

    let mut put = |x: usize, y: usize| {
        if x < N && y < N {
            bgra[y * N + x] = amber;
        }
    };
    for step in 0..7 {
        for t in 0..3 {
            put(7 + step + t, 9 + step);
            put(7 + step + t, 22 - step);
        }
    }
    for y in 20..23 {
        for x in 17..25 {
            put(x, y);
        }
    }

    let mask = vec![0u8; (N * N) / 8];
    unsafe {
        let hcolor = CreateBitmap(N as i32, N as i32, 1, 32, bgra.as_ptr() as *const _);
        let hmask = CreateBitmap(N as i32, N as i32, 1, 1, mask.as_ptr() as *const _);
        let info = ICONINFO {
            fIcon: 1,
            xHotspot: 0,
            yHotspot: 0,
            hbmMask: hmask,
            hbmColor: hcolor,
        };
        let icon = CreateIconIndirect(&info);
        if !hcolor.is_null() {
            DeleteObject(hcolor as _);
        }
        if !hmask.is_null() {
            DeleteObject(hmask as _);
        }
        icon
    }
}
