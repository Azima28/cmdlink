use crate::autostart::wide;
use crate::config::{config_dir, is_systemprofile_path, resolve_default_drive_root, resolve_user_home};
use std::cell::Cell;
use std::ffi::c_void;
use std::mem::{size_of, zeroed};
use std::path::{Path, PathBuf};
use std::ptr::{null, null_mut};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Once};
use std::thread;
use std::time::Duration;
use windows_sys::Win32::Foundation::{
    CloseHandle, GetLastError, ERROR_ACCESS_DENIED, ERROR_ALREADY_EXISTS, ERROR_NO_MORE_ITEMS,
    ERROR_SUCCESS, HANDLE, LUID, WAIT_OBJECT_0,
};
use windows_sys::Win32::Security::{
    AdjustTokenPrivileges, DuplicateTokenEx, GetTokenInformation, ImpersonateLoggedOnUser,
    IsWellKnownSid, LookupPrivilegeValueW, RevertToSelf, SecurityImpersonation,
    SetTokenInformation, TokenPrimary, TokenSessionId, TokenUser, WinLocalSystemSid,
    LUID_AND_ATTRIBUTES, SE_ASSIGNPRIMARYTOKEN_NAME, SE_INCREASE_QUOTA_NAME, SE_PRIVILEGE_ENABLED,
    SE_TCB_NAME, TOKEN_ADJUST_PRIVILEGES, TOKEN_ADJUST_SESSIONID, TOKEN_ASSIGN_PRIMARY,
    TOKEN_DUPLICATE, TOKEN_PRIVILEGES, TOKEN_QUERY, TOKEN_USER,
};
use windows_sys::Win32::System::Environment::{
    CreateEnvironmentBlock, DestroyEnvironmentBlock, ExpandEnvironmentStringsW,
};
use windows_sys::Win32::System::Registry::{
    RegCloseKey, RegEnumKeyExW, RegOpenCurrentUser, RegOpenKeyExW, RegQueryValueExW, HKEY,
    HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, KEY_ENUMERATE_SUB_KEYS, KEY_QUERY_VALUE, KEY_READ,
    REG_EXPAND_SZ, REG_SZ,
};
use windows_sys::Win32::System::RemoteDesktop::{ProcessIdToSessionId, WTSQueryUserToken};
use windows_sys::Win32::System::StationsAndDesktops::{
    CloseDesktop, GetThreadDesktop, GetUserObjectInformationW, OpenInputDesktop, SetThreadDesktop,
    DESKTOP_CREATEWINDOW, DESKTOP_ENUMERATE, DESKTOP_HOOKCONTROL, DESKTOP_READOBJECTS,
    DESKTOP_SWITCHDESKTOP, DESKTOP_WRITEOBJECTS, HDESK, UOI_NAME,
};
use windows_sys::Win32::System::SystemServices::MAXIMUM_ALLOWED;
use windows_sys::Win32::System::Threading::{
    CreateMutexW, CreateProcessAsUserW, CreateProcessW, GetCurrentProcess, GetCurrentProcessId,
    GetCurrentThreadId, GetExitCodeProcess, OpenProcessToken, TerminateProcess,
    WaitForSingleObject, CREATE_NEW_CONSOLE, CREATE_NO_WINDOW, CREATE_UNICODE_ENVIRONMENT,
    PROCESS_INFORMATION, STARTF_USESTDHANDLES, STARTUPINFOW,
};

pub const EXIT_USER_QUIT: i32 = 42;
pub const EXIT_SINGLETON_HELD: i32 = 43;
pub const EXIT_SWITCH_SESSION: i32 = 44;
const SUPERVISOR_MUTEX: &str = "Global\\CmdLinkSupervisorSingleton";
const PROFILE_LIST_KEY: &str = r"SOFTWARE\Microsoft\Windows NT\CurrentVersion\ProfileList";
const DESK_RIGHTS: u32 = DESKTOP_READOBJECTS | DESKTOP_WRITEOBJECTS | DESKTOP_CREATEWINDOW
    | DESKTOP_HOOKCONTROL | DESKTOP_SWITCHDESKTOP | DESKTOP_ENUMERATE;

static SPAWN_PRIVS_ONCE: Once = Once::new();
static IS_SESSION_WORKER: AtomicBool = AtomicBool::new(false);
thread_local! { static OWNED_THREAD_DESK: Cell<isize> = const { Cell::new(0) }; }

pub fn set_session_worker(val: bool) { IS_SESSION_WORKER.store(val, Ordering::Release); }
pub fn is_session_worker() -> bool { IS_SESSION_WORKER.load(Ordering::Acquire) }

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DesktopAttach { Unchanged, Switched, AccessDenied, Unavailable }

pub fn current_session_id() -> u32 {
    let mut sid: u32 = 0;
    unsafe { if ProcessIdToSessionId(GetCurrentProcessId(), &mut sid) != 0 { sid } else { 0 } }
}
pub fn is_session_zero() -> bool { current_session_id() == 0 }

pub fn is_running_as_system() -> bool {
    unsafe {
        let mut tok: HANDLE = null_mut();
        if OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut tok) == 0 || tok.is_null() { return false; }
        let (mut buf, mut needed) = ([0u64; 16], 0u32);
        let ok = GetTokenInformation(tok, TokenUser, buf.as_mut_ptr() as *mut _, 128, &mut needed);
        CloseHandle(tok);
        ok != 0 && IsWellKnownSid((*buf.as_ptr().cast::<TOKEN_USER>()).User.Sid, WinLocalSystemSid) != 0
    }
}

pub fn active_console_session_id() -> Option<u32> {
    if !is_session_zero() {
        return Some(current_session_id());
    }
    crate::win_wts::resolve_target_session(&config_dir(), Some(&resolve_user_home())).map(|s| s.session_id)
}

pub fn query_active_console_user_home() -> Option<PathBuf> {
    if let Some(sid) = active_console_session_id() {
        if let Some(p) = crate::win_wts::query_session_home(sid) {
            return Some(p);
        }
    }
    read_profile_list_user_home()
}

fn read_profile_list_user_home() -> Option<PathBuf> {
    unsafe {
        let mut h_list: HKEY = null_mut();
        if RegOpenKeyExW(HKEY_LOCAL_MACHINE, wide(PROFILE_LIST_KEY).as_ptr(), 0, KEY_READ | KEY_ENUMERATE_SUB_KEYS, &mut h_list) != ERROR_SUCCESS {
            return None;
        }
        let (mut primary, mut fallback, mut idx) = (None, None, 0u32);
        loop {
            let (mut nb, mut nl) = ([0u16; 256], 256u32);
            let rc = RegEnumKeyExW(h_list, idx, nb.as_mut_ptr(), &mut nl, null(), null_mut(), null_mut(), null_mut());
            idx += 1;
            if rc == ERROR_NO_MORE_ITEMS { break; }
            if rc != ERROR_SUCCESS { continue; }
            let sub = String::from_utf16_lossy(&nb[..nl as usize]);
            if !sub.starts_with("S-1-5-21-") || sub.to_ascii_lowercase().ends_with(".bak") { continue; }
            let mut hk: HKEY = null_mut();
            if RegOpenKeyExW(h_list, wide(&sub).as_ptr(), 0, KEY_QUERY_VALUE, &mut hk) != ERROR_SUCCESS { continue; }
            let (mut ty, mut buf, mut bytes) = (0u32, [0u16; 520], 1040u32);
            let ok = RegQueryValueExW(hk, wide("ProfileImagePath").as_ptr(), null_mut(), &mut ty, buf.as_mut_ptr() as *mut u8, &mut bytes) == ERROR_SUCCESS;
            RegCloseKey(hk);
            if !ok || (ty != REG_SZ && ty != REG_EXPAND_SZ) { continue; }
            let raw_u16 = &buf[..(bytes as usize / 2).min(buf.len())];
            let raw = String::from_utf16_lossy(&raw_u16[..raw_u16.iter().position(|&c| c == 0).unwrap_or(raw_u16.len())]);
            let p = if ty == REG_EXPAND_SZ && !raw.is_empty() {
                let mut exp = [0u16; 520];
                let n = ExpandEnvironmentStringsW(wide(&raw).as_ptr(), exp.as_mut_ptr(), 520);
                if n > 0 && n <= 520 { PathBuf::from(String::from_utf16_lossy(&exp[..exp[..n as usize].iter().position(|&c| c == 0).unwrap_or(n as usize)])) }
                else { PathBuf::from(&raw) }
            } else { PathBuf::from(&raw) };
            if p.is_dir() && !is_systemprofile_path(&p) {
                if !sub.ends_with("-500") && !sub.ends_with("-501") && !sub.ends_with("-503") { primary = Some(p); break; }
                else if fallback.is_none() { fallback = Some(p); }
            }
        }
        RegCloseKey(h_list);
        primary.or(fallback)
    }
}

unsafe fn open_input_desktop_best() -> Result<HDESK, DesktopAttach> {
    let h = OpenInputDesktop(0, 0, MAXIMUM_ALLOWED);
    if !h.is_null() { return Ok(h); }
    let h2 = OpenInputDesktop(0, 0, DESK_RIGHTS);
    if !h2.is_null() { return Ok(h2); }
    Err(if GetLastError() == ERROR_ACCESS_DENIED { DesktopAttach::AccessDenied } else { DesktopAttach::Unavailable })
}

unsafe fn desktop_name(h: HDESK) -> Option<String> {
    if h.is_null() { return None; }
    let (mut buf, mut needed) = ([0u16; 64], 0u32);
    if GetUserObjectInformationW(h as HANDLE, UOI_NAME, buf.as_mut_ptr() as *mut c_void, 128, &mut needed) == 0 { return None; }
    Some(String::from_utf16_lossy(&buf[..buf.iter().position(|&c| c == 0).unwrap_or(buf.len())]))
}

unsafe fn desktops_same_name(a: HDESK, b: HDESK) -> bool {
    matches!((desktop_name(a), desktop_name(b)), (Some(na), Some(nb)) if na.eq_ignore_ascii_case(&nb))
}

pub fn ensure_thread_on_input_desktop() -> DesktopAttach {
    unsafe {
        let cur = GetThreadDesktop(GetCurrentThreadId());
        let in_desk = match open_input_desktop_best() { Ok(h) => h, Err(e) => return e };
        if desktops_same_name(cur, in_desk) { CloseDesktop(in_desk); return DesktopAttach::Unchanged; }
        if SetThreadDesktop(in_desk) == 0 {
            let err = GetLastError();
            CloseDesktop(in_desk);
            return if err == ERROR_ACCESS_DENIED { DesktopAttach::AccessDenied } else { DesktopAttach::Unavailable };
        }
        let prev = OWNED_THREAD_DESK.replace(in_desk as isize);
        if prev != 0 { CloseDesktop(prev as HDESK); }
        DesktopAttach::Switched
    }
}

pub fn switch_thread_to_input_desktop() -> bool {
    matches!(ensure_thread_on_input_desktop(), DesktopAttach::Unchanged | DesktopAttach::Switched)
}

pub fn with_interactive_user_hkcu<T>(sam: u32, f: impl FnOnce(HKEY) -> T) -> Option<T> {
    if !is_running_as_system() { return Some(f(HKEY_CURRENT_USER)); }
    let sid = active_console_session_id()?;
    unsafe {
        let mut tok: HANDLE = null_mut();
        if WTSQueryUserToken(sid, &mut tok) == 0 || tok.is_null() { return None; }
        let mut hkcu: HKEY = null_mut();
        let imp = ImpersonateLoggedOnUser(tok) != 0;
        let rc = if imp { RegOpenCurrentUser(sam, &mut hkcu) } else { ERROR_ACCESS_DENIED };
        if imp { let _ = RevertToSelf(); }
        CloseHandle(tok);
        if rc != ERROR_SUCCESS || hkcu.is_null() { return None; }
        let res = f(hkcu);
        RegCloseKey(hkcu);
        Some(res)
    }
}

pub fn quote_win32_arg(arg: &str) -> String {
    if !arg.is_empty() && !arg.chars().any(|c| matches!(c, ' ' | '\t' | '\n' | '\x0b' | '"')) { return arg.to_string(); }
    let (mut out, mut slashes) = (String::with_capacity(arg.len() + 2), 0usize);
    out.push('"');
    for ch in arg.chars() {
        if ch == '\\' { slashes += 1; }
        else if ch == '"' { out.extend(std::iter::repeat('\\').take(slashes * 2 + 1)); out.push('"'); slashes = 0; }
        else { out.extend(std::iter::repeat('\\').take(slashes)); out.push(ch); slashes = 0; }
    }
    out.extend(std::iter::repeat('\\').take(slashes * 2));
    out.push('"');
    out
}

pub fn build_forwarded_args(port: Option<u16>, bind: Option<&str>, pin: Option<&str>, reset_pin: bool, target_user: Option<&str>) -> Vec<String> {
    let mut out = Vec::new();
    if let Some(p) = port { out.extend(["--port".into(), p.to_string()]); }
    if let Some(b) = bind { out.extend(["--bind".into(), b.to_string()]); }
    if let Some(p) = pin { out.extend(["--pin".into(), p.to_string()]); }
    if let Some(u) = target_user { out.extend(["--target-user".into(), u.to_string()]); }
    if reset_pin { out.push("--reset-pin".into()); }
    out
}

pub fn build_worker_args_for_session(forwarded: &[String], include_reset_pin: bool, session_home: Option<&Path>) -> Vec<String> {
    let mut out = vec!["--tray".into(), "--session-worker".into()];
    let (mut has_cfg, mut has_home, mut i) = (false, false, 0usize);
    let override_home = session_home.filter(|p| p.is_dir() && !is_systemprofile_path(p) && p.to_string_lossy().len() > 2);
    while i < forwarded.len() {
        match forwarded[i].as_str() {
            "--tray" | "--background" | "--service" | "--session-worker" | "--console" | "--headless" | "--allow-multi" => i += 1,
            "--target-user" if i + 1 < forwarded.len() => i += 2,
            "--reset-pin" => { if include_reset_pin { out.push("--reset-pin".into()); } i += 1; }
            "--config-dir" if i + 1 < forwarded.len() => { has_cfg = true; out.extend(["--config-dir".into(), forwarded[i + 1].clone()]); i += 2; }
            "--user-home" if i + 1 < forwarded.len() => {
                if override_home.is_none() {
                    has_home = true;
                    out.extend(["--user-home".into(), forwarded[i + 1].clone()]);
                }
                i += 2;
            }
            f @ ("--port" | "-p" | "--bind" | "-b" | "--pin") if i + 1 < forwarded.len() => { out.extend([f.into(), forwarded[i + 1].clone()]); i += 2; }
            _ => i += 1,
        }
    }
    if !has_cfg {
        let cfg = config_dir().to_string_lossy().trim_end_matches(['\\', '/']).to_string();
        if !cfg.is_empty() { out.extend(["--config-dir".into(), cfg]); }
    }
    if let Some(sh) = override_home {
        let uh_s = sh.to_string_lossy().trim_end_matches(['\\', '/']).to_string();
        if !uh_s.is_empty() { out.extend(["--user-home".into(), uh_s]); }
    } else if !has_home {
        let uh = resolve_user_home();
        let uh_s = uh.to_string_lossy().trim_end_matches(['\\', '/']).to_string();
        if !is_systemprofile_path(&uh) && uh_s.len() > 2 { out.extend(["--user-home".into(), uh_s]); }
    }
    out
}

#[cfg(test)]
pub fn build_worker_args(forwarded: &[String], include_reset_pin: bool) -> Vec<String> {
    build_worker_args_for_session(forwarded, include_reset_pin, None)
}

unsafe fn enable_privileges() {
    let mut tok: HANDLE = null_mut();
    if OpenProcessToken(GetCurrentProcess(), TOKEN_ADJUST_PRIVILEGES | TOKEN_QUERY, &mut tok) == 0 || tok.is_null() { return; }
    for name in [SE_ASSIGNPRIMARYTOKEN_NAME, SE_INCREASE_QUOTA_NAME, SE_TCB_NAME] {
        let mut luid = LUID { LowPart: 0, HighPart: 0 };
        if LookupPrivilegeValueW(null(), name, &mut luid) != 0 {
            let tp = TOKEN_PRIVILEGES { PrivilegeCount: 1, Privileges: [LUID_AND_ATTRIBUTES { Luid: luid, Attributes: SE_PRIVILEGE_ENABLED }] };
            AdjustTokenPrivileges(tok, 0, &tp, size_of::<TOKEN_PRIVILEGES>() as u32, null_mut(), null_mut());
        }
    }
    CloseHandle(tok);
}

pub(crate) fn ensure_spawn_privileges() {
    SPAWN_PRIVS_ONCE.call_once(|| unsafe { enable_privileges(); });
}

pub fn open_active_user_primary_token() -> Option<HANDLE> {
    if !is_running_as_system() { return None; }
    ensure_spawn_privileges();
    let sid = active_console_session_id()?;
    unsafe {
        let mut utok: HANDLE = null_mut();
        if WTSQueryUserToken(sid, &mut utok) == 0 || utok.is_null() { return None; }
        let mut ptok: HANDLE = null_mut();
        let ok = DuplicateTokenEx(utok, MAXIMUM_ALLOWED, null(), SecurityImpersonation, TokenPrimary, &mut ptok);
        CloseHandle(utok);
        if ok == 0 || ptok.is_null() { None } else { Some(ptok) }
    }
}

pub unsafe fn create_user_env_block(user_tok: HANDLE) -> *mut c_void {
    if user_tok.is_null() { return null_mut(); }
    let mut env: *mut c_void = null_mut();
    if CreateEnvironmentBlock(&mut env, user_tok, 0) != 0 && !env.is_null() { env } else { null_mut() }
}

pub unsafe fn destroy_user_env_block(env: *mut c_void) {
    if !env.is_null() { let _ = DestroyEnvironmentBlock(env); }
}

pub unsafe fn with_impersonated_user<T>(user_tok: HANDLE, f: impl FnOnce() -> T) -> T {
    struct RevertGuard(bool);
    impl Drop for RevertGuard {
        fn drop(&mut self) { if self.0 { unsafe { let _ = RevertToSelf(); } } }
    }
    let _guard = RevertGuard(!user_tok.is_null() && ImpersonateLoggedOnUser(user_tok) != 0);
    f()
}

fn fallback_console_cwd(cwd: &Path, user_home: &Path) -> PathBuf {
    if !is_systemprofile_path(cwd) && cwd.is_dir() { return cwd.to_path_buf(); }
    if !is_systemprofile_path(user_home) && user_home.is_dir() { user_home.to_path_buf() } else { resolve_default_drive_root() }
}

pub fn spawn_visible_console_as_user(cmdline: &str, cwd: &Path, title: &str) -> Option<Result<u32, String>> {
    let user_tok = open_active_user_primary_token()?;
    unsafe {
        let env_ptr = create_user_env_block(user_tok);
        let uh = resolve_user_home();
        let fb_env = if env_ptr.is_null() { crate::pty::build_user_env_block(&uh) } else { None };
        let eff_env = if !env_ptr.is_null() { env_ptr as *const c_void }
            else { fb_env.as_ref().map_or(null(), |b| b.as_ptr() as *const c_void) };
        let eff_cwd = with_impersonated_user(user_tok, || fallback_console_cwd(cwd, &uh));
        let (mut cmd_w, mut desk_w, cwd_w) = (wide(cmdline), wide("winsta0\\default"), wide(&eff_cwd.to_string_lossy()));
        let mut title_w = (!title.is_empty()).then(|| wide(title));
        let mut si: STARTUPINFOW = zeroed();
        si.cb = size_of::<STARTUPINFOW>() as u32;
        si.lpDesktop = desk_w.as_mut_ptr();
        if let Some(ref mut tw) = title_w { si.lpTitle = tw.as_mut_ptr(); }
        let flags = CREATE_NEW_CONSOLE | if !eff_env.is_null() { CREATE_UNICODE_ENVIRONMENT } else { 0 };
        let mut pi: PROCESS_INFORMATION = zeroed();
        let ok = CreateProcessAsUserW(
            user_tok, null(), cmd_w.as_mut_ptr(), null(), null(), 0, flags,
            eff_env, cwd_w.as_ptr(), &si, &mut pi,
        );
        let err = if ok == 0 { GetLastError() } else { 0 };
        destroy_user_env_block(env_ptr);
        CloseHandle(user_tok);
        if ok == 0 {
            return Some(Err(format!("CreateProcessAsUserW({}) failed: {}", cmdline, err)));
        }
        CloseHandle(pi.hThread);
        CloseHandle(pi.hProcess);
        Some(Ok(pi.dwProcessId))
    }
}

pub fn spawn_visible_console_current_user(cmdline: &str, cwd: &Path, title: &str) -> Result<u32, String> {
    let uh = resolve_user_home();
    let eff_cwd = fallback_console_cwd(cwd, &uh);
    unsafe {
        let (mut cmd_w, cwd_w) = (wide(cmdline), wide(&eff_cwd.to_string_lossy()));
        let mut title_w = (!title.is_empty()).then(|| wide(title));
        let fb_env = crate::pty::build_user_env_block(&uh);
        let env_ptr = fb_env.as_ref().map_or(null(), |b| b.as_ptr() as *const c_void);
        let mut si: STARTUPINFOW = zeroed();
        si.cb = size_of::<STARTUPINFOW>() as u32;
        if let Some(ref mut tw) = title_w { si.lpTitle = tw.as_mut_ptr(); }
        let flags = CREATE_NEW_CONSOLE | if fb_env.is_some() { CREATE_UNICODE_ENVIRONMENT } else { 0 };
        let mut pi: PROCESS_INFORMATION = zeroed();
        if CreateProcessW(null(), cmd_w.as_mut_ptr(), null(), null(), 0, flags, env_ptr, cwd_w.as_ptr(), &si, &mut pi) == 0 {
            return Err(format!("CreateProcessW({}) failed: {}", cmdline, GetLastError()));
        }
        CloseHandle(pi.hThread);
        CloseHandle(pi.hProcess);
        Ok(pi.dwProcessId)
    }
}

unsafe fn spawn_worker_in_session(exe_path: &Path, forwarded: &[String], sid: u32, session_home: Option<&Path>, first: bool) -> Result<HANDLE, String> {
    let (mut ptok, mut dtok): (HANDLE, HANDLE) = (null_mut(), null_mut());
    if OpenProcessToken(GetCurrentProcess(), TOKEN_DUPLICATE | TOKEN_QUERY | TOKEN_ASSIGN_PRIMARY | TOKEN_ADJUST_SESSIONID, &mut ptok) == 0 {
        return Err(format!("OpenProcessToken: {}", GetLastError()));
    }
    let ok_d = DuplicateTokenEx(ptok, MAXIMUM_ALLOWED, null(), SecurityImpersonation, TokenPrimary, &mut dtok);
    let err_d = if ok_d == 0 { GetLastError() } else { 0 };
    CloseHandle(ptok);
    if ok_d == 0 || dtok.is_null() { return Err(format!("DuplicateTokenEx: {}", err_d)); }
    if SetTokenInformation(dtok, TokenSessionId, &sid as *const u32 as *const _, 4) == 0 {
        let e = GetLastError(); CloseHandle(dtok); return Err(format!("SetTokenInformation: {}", e));
    }
    let exe_s = exe_path.to_string_lossy().into_owned();
    let mut parts = vec![quote_win32_arg(&exe_s)];
    for a in build_worker_args_for_session(forwarded, first, session_home) { parts.push(quote_win32_arg(&a)); }
    let (mut cmd_w, mut desk_w) = (wide(&parts.join(" ")), wide("winsta0\\default"));
    let mut si: STARTUPINFOW = zeroed();
    si.cb = size_of::<STARTUPINFOW>() as u32;
    si.dwFlags = STARTF_USESTDHANDLES;
    si.lpDesktop = desk_w.as_mut_ptr();
    let (mut env_ptr, mut utok): (*mut c_void, HANDLE) = (null_mut(), null_mut());
    if WTSQueryUserToken(sid, &mut utok) != 0 && !utok.is_null() {
        let _ = CreateEnvironmentBlock(&mut env_ptr, utok, 0);
        CloseHandle(utok);
    }
    let uh = session_home.map(Path::to_path_buf).unwrap_or_else(resolve_user_home);
    let cwd_w = if uh.is_dir() { Some(wide(&uh.to_string_lossy())) } else { None };
    let flags = CREATE_NO_WINDOW | if !env_ptr.is_null() { CREATE_UNICODE_ENVIRONMENT } else { 0 };
    let mut pi: PROCESS_INFORMATION = zeroed();
    let ok = CreateProcessAsUserW(dtok, wide(&exe_s).as_ptr(), cmd_w.as_mut_ptr(), null(), null(), 0, flags, env_ptr, cwd_w.as_ref().map_or(null(), |v| v.as_ptr()), &si, &mut pi);
    let err = if ok == 0 { GetLastError() } else { 0 };
    if !env_ptr.is_null() { DestroyEnvironmentBlock(env_ptr); }
    CloseHandle(dtok);
    if ok == 0 { return Err(format!("CreateProcessAsUserW: {}", err)); }
    CloseHandle(pi.hThread);
    Ok(pi.hProcess)
}

fn sleep_check_stop(ms: u64, stop_flag: &Option<Arc<AtomicBool>>) -> bool {
    let mut elapsed = 0u64;
    while elapsed < ms {
        if stop_flag.as_ref().map(|f| f.load(Ordering::Acquire)).unwrap_or(false) { return true; }
        let chunk = (ms - elapsed).min(250);
        thread::sleep(Duration::from_millis(chunk));
        elapsed += chunk;
    }
    stop_flag.as_ref().map(|f| f.load(Ordering::Acquire)).unwrap_or(false)
}

pub fn run_session0_supervisor(exe_path: &Path, forwarded_args: &[String], stop_flag: Option<Arc<AtomicBool>>) -> i32 {
    unsafe {
        let mtx = CreateMutexW(null(), 1, wide(SUPERVISOR_MUTEX).as_ptr());
        let err = GetLastError();
        if mtx.is_null() { return if err == ERROR_ACCESS_DENIED || err == ERROR_ALREADY_EXISTS { 0 } else { 1 }; }
        if err == ERROR_ALREADY_EXISTS { CloseHandle(mtx); return 0; }
        ensure_spawn_privileges();
        let owner_home = resolve_user_home();
        let cfg_dir = config_dir();
        let (mut first, mut child): (bool, Option<(HANDLE, u32)>) = (true, None);
        let code = loop {
            if stop_flag.as_ref().map(|f| f.load(Ordering::Acquire)).unwrap_or(false) { break 0; }
            let Some(target) = crate::win_wts::resolve_target_session(&cfg_dir, Some(&owner_home)) else {
                if sleep_check_stop(400, &stop_flag) { break 0; }
                continue;
            };
            let sid = target.session_id;
            let session_home = (!target.home_dir.is_empty()).then(|| PathBuf::from(&target.home_dir));
            if let Some((h, child_sid)) = child {
                if child_sid != sid {
                    TerminateProcess(h, 0); WaitForSingleObject(h, 2000); CloseHandle(h); child = None; continue;
                }
                if WaitForSingleObject(h, 500) == WAIT_OBJECT_0 {
                    let mut ec: u32 = 0;
                    let got = GetExitCodeProcess(h, &mut ec) != 0;
                    CloseHandle(h); child = None;
                    if got && ec == EXIT_USER_QUIT as u32 { break 0; }
                    if got && ec == EXIT_SWITCH_SESSION as u32 { first = false; continue; }
                    let wait_ms = if got && ec == EXIT_SINGLETON_HELD as u32 { 3000 } else { 1500 };
                    if sleep_check_stop(wait_ms, &stop_flag) { break 0; }
                }
                continue;
            }
            match spawn_worker_in_session(exe_path, forwarded_args, sid, session_home.as_deref(), first) {
                Ok(h) => { first = false; child = Some((h, sid)); }
                Err(_) => { if sleep_check_stop(1500, &stop_flag) { break 0; } }
            }
        };
        if let Some((h, _)) = child { TerminateProcess(h, 0); WaitForSingleObject(h, 2000); CloseHandle(h); }
        CloseHandle(mtx);
        code
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn test_quote_and_worker_args() {
        assert_eq!(quote_win32_arg("--tray"), "--tray");
        assert_eq!(quote_win32_arg(r"C:\Users\Alice User"), r#""C:\Users\Alice User""#);
        assert_eq!(quote_win32_arg(r"C:\Dir With Space\"), r#""C:\Dir With Space\\""#);
        let fwd = vec!["--tray".into(), "--service".into(), "--reset-pin".into(), "--port".into(), "9900".into(), "--config-dir".into(), r"C:\ProgramData\CmdLink".into(), "--user-home".into(), r"C:\Users\alice".into()];
        let first = build_worker_args(&fwd, true);
        assert!(first.contains(&"--session-worker".to_string()) && first.contains(&"--reset-pin".to_string()));
        assert_eq!(first.iter().filter(|a| *a == "--tray").count(), 1);
        assert!(!first.contains(&"--service".to_string()));
        assert!(!build_worker_args(&fwd, false).contains(&"--reset-pin".to_string()));
    }

    #[test]
    fn test_user_token_helpers_safe_when_not_system() {
        unsafe {
            destroy_user_env_block(null_mut());
            assert_eq!(with_impersonated_user(null_mut(), || 42), 42);
        }
        if !is_running_as_system() {
            assert!(open_active_user_primary_token().is_none());
            assert!(spawn_visible_console_as_user("cmd.exe", Path::new("."), "").is_none());
        }
    }
}
