use crate::protocol::WsServerMsg;
use crate::pty_history::ScrollbackStore;
use std::collections::BTreeMap;
use std::ffi::{OsStr, OsString};
use std::os::windows::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use std::ptr::{null, null_mut};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::Sender;
use std::sync::{Arc, Mutex};
use std::thread;
use windows_sys::Win32::Foundation::{
    CloseHandle, DuplicateHandle, GetLastError, DUPLICATE_SAME_ACCESS, HANDLE,
    INVALID_HANDLE_VALUE, STILL_ACTIVE,
};
use windows_sys::Win32::Storage::FileSystem::{ReadFile, WriteFile};
use windows_sys::Win32::System::Console::{
    ClosePseudoConsole, CreatePseudoConsole, ResizePseudoConsole, COORD, HPCON,
};
use windows_sys::Win32::System::Pipes::CreatePipe;
use windows_sys::Win32::System::Threading::{
    CreateProcessAsUserW, CreateProcessW, DeleteProcThreadAttributeList, GetCurrentProcess,
    GetExitCodeProcess, InitializeProcThreadAttributeList, TerminateProcess,
    UpdateProcThreadAttribute, WaitForSingleObject, CREATE_UNICODE_ENVIRONMENT,
    EXTENDED_STARTUPINFO_PRESENT, INFINITE, LPPROC_THREAD_ATTRIBUTE_LIST, PROCESS_INFORMATION,
    PROC_THREAD_ATTRIBUTE_PSEUDOCONSOLE, STARTF_USESTDHANDLES, STARTUPINFOEXW,
};

const INITIAL_SNAPSHOT_BYTES: usize = 128 * 1024;
const MIN_HISTORY_LIMIT_BYTES: usize = 16 * 1024;
const MAX_HISTORY_LIMIT_BYTES: usize = 256 * 1024;

#[derive(Clone, Copy)]
struct SendHandle(HANDLE);
impl SendHandle {
    fn raw(&self) -> HANDLE {
        self.0
    }
}
unsafe impl Send for SendHandle {}
unsafe impl Sync for SendHandle {}

pub struct PtySession {
    pub id: String,
    pub title: String,
    pub shell: String,
    pub pid: u32,
    pub cols: Mutex<u16>,
    pub rows: Mutex<u16>,
    hpc: Mutex<HPCON>,
    write_pipe: Mutex<SendHandle>,
    process_handle: Mutex<SendHandle>,
    alive: Arc<AtomicBool>,
    exit_code: Arc<Mutex<Option<u32>>>,
    scrollback: Arc<Mutex<ScrollbackStore>>,
    subscribers: Arc<Mutex<Vec<(u64, Sender<WsServerMsg>)>>>,
    input_modes: Arc<Mutex<crate::vt_keys::VtInputModes>>,
}

pub fn resolve_shell_command(shell: &str) -> Result<(String, String), String> {
    match shell.to_ascii_lowercase().as_str() {
        "cmd" | "cmd.exe" => Ok(("cmd.exe".to_string(), "Command Prompt".to_string())),
        "powershell" | "powershell.exe" => {
            Ok(("powershell.exe -NoLogo".to_string(), "Windows PowerShell".to_string()))
        }
        "pwsh" | "pwsh.exe" => Ok(("pwsh.exe -NoLogo".to_string(), "PowerShell 7".to_string())),
        "wsl" | "wsl.exe" => Ok(("wsl.exe".to_string(), "WSL".to_string())),
        "gitbash" | "bash" => {
            let candidates = [
                r"C:\Program Files\Git\bin\bash.exe",
                r"C:\Program Files (x86)\Git\bin\bash.exe",
            ];
            for path in candidates {
                if std::path::Path::new(path).exists() {
                    return Ok((format!("\"{}\" -i -l", path), "Git Bash".to_string()));
                }
            }
            Err("Git Bash not found on this machine".to_string())
        }
        other => Err(format!("Unsupported shell preset: {}", other)),
    }
}

fn to_wide_null(s: &str) -> Vec<u16> {
    OsStr::new(s).encode_wide().chain(Some(0)).collect()
}

pub(crate) fn needs_user_profile_env() -> bool {
    let up_sys = std::env::var_os("USERPROFILE").map(|v| crate::config::is_systemprofile_path(Path::new(&v))).unwrap_or(true);
    let home_sys = std::env::var_os("HOME").map(|v| crate::config::is_systemprofile_path(Path::new(&v))).unwrap_or(false);
    up_sys || home_sys
}

pub(crate) fn user_env_overrides(user_home: &Path) -> Vec<(OsString, OsString)> {
    let home_str = user_home.to_string_lossy().into_owned();
    if home_str.is_empty() || crate::config::is_systemprofile_path(user_home) { return Vec::new(); }
    let mut out = vec![
        (OsString::from("USERPROFILE"), OsString::from(&home_str)),
        (OsString::from("HOME"), OsString::from(&home_str)),
    ];
    let b = home_str.as_bytes();
    if b.len() >= 3 && b[0].is_ascii_alphabetic() && b[1] == b':' && (b[2] == b'\\' || b[2] == b'/') {
        out.push((OsString::from("HOMEDRIVE"), OsString::from(&home_str[..2])));
        out.push((OsString::from("HOMEPATH"), OsString::from(&home_str[2..])));
    }
    let roaming = user_home.join("AppData").join("Roaming");
    if roaming.is_dir() { out.push((OsString::from("APPDATA"), roaming.into_os_string())); }
    let local = user_home.join("AppData").join("Local");
    if local.is_dir() {
        let temp = local.join("Temp");
        out.push((OsString::from("LOCALAPPDATA"), local.into_os_string()));
        if temp.is_dir() {
            out.push((OsString::from("TEMP"), temp.clone().into_os_string()));
            out.push((OsString::from("TMP"), temp.into_os_string()));
        }
    }
    out
}

pub(crate) fn merged_user_path(existing: Option<&OsStr>, user_home: &Path) -> Option<OsString> {
    if crate::config::is_systemprofile_path(user_home) { return None; }
    let cur = existing.map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
    let cur_l = cur.to_ascii_lowercase();
    let mut extra = Vec::new();
    for sub in [r"AppData\Roaming\npm", r".local\bin", r".cargo\bin"] {
        let cand = user_home.join(sub);
        if cand.is_dir() {
            let cs = cand.to_string_lossy().into_owned();
            if !cur_l.split(';').any(|p| p.trim().eq_ignore_ascii_case(&cs)) { extra.push(cs); }
        }
    }
    if extra.is_empty() { return None; }
    let joined = if cur.trim().is_empty() { extra.join(";") }
        else if cur.ends_with(';') { format!("{}{}", cur, extra.join(";")) }
        else { format!("{};{}", cur, extra.join(";")) };
    Some(OsString::from(joined))
}

pub(crate) fn build_user_env_block(user_home: &Path) -> Option<Vec<u16>> {
    if !needs_user_profile_env() { return None; }
    let mut map: BTreeMap<String, (OsString, OsString)> = BTreeMap::new();
    for (k, v) in std::env::vars_os() {
        let ks = k.to_string_lossy();
        if ks.is_empty() || ks.contains('\0') || v.to_string_lossy().contains('\0') { continue; }
        map.insert(ks.to_ascii_uppercase(), (k, v));
    }
    for (k, v) in user_env_overrides(user_home) {
        map.insert(k.to_string_lossy().to_ascii_uppercase(), (k, v));
    }
    let cur_path = map.get("PATH").map(|(_, v)| v.clone());
    if let Some(new_path) = merged_user_path(cur_path.as_deref(), user_home) {
        map.insert("PATH".to_string(), (OsString::from("Path"), new_path));
    }
    let mut block = Vec::with_capacity(4096);
    for (_, (k, v)) in map {
        block.extend(k.encode_wide()); block.push(b'=' as u16); block.extend(v.encode_wide()); block.push(0);
    }
    if block.is_empty() { block.push(0); }
    block.push(0);
    Some(block)
}

impl PtySession {
    pub fn spawn(
        id: String,
        shell: &str,
        cwd: Option<&str>,
        cols: u16,
        rows: u16,
    ) -> Result<Arc<Self>, String> {
        let (cmdline, label) = resolve_shell_command(shell)?;
        let cols = cols.clamp(20, 400);
        let rows = rows.clamp(5, 200);

        let clean_cwd = cwd.map(str::trim).map(|s| {
            s.strip_prefix('"').and_then(|r| r.strip_suffix('"')).unwrap_or(s).trim()
        });
        let explicit_cwd = clean_cwd.filter(|d| !d.is_empty() && !crate::config::is_systemprofile_path(Path::new(d)));
        if let Some(dir) = explicit_cwd {
            if !Path::new(dir).is_dir() {
                return Err(format!("Working directory does not exist: {}", dir));
            }
        }
        let resolved_home = crate::config::resolve_user_home();
        let effective_cwd = explicit_cwd.map(PathBuf::from).unwrap_or_else(|| {
            if !crate::config::is_systemprofile_path(&resolved_home) && resolved_home.is_dir() {
                resolved_home.clone()
            } else {
                crate::config::resolve_default_drive_root()
            }
        });

        unsafe {
            let (mut pty_in_read, mut pty_in_write): (HANDLE, HANDLE) = (null_mut(), null_mut());
            let (mut pty_out_read, mut pty_out_write): (HANDLE, HANDLE) = (null_mut(), null_mut());
            if CreatePipe(&mut pty_in_read, &mut pty_in_write, null(), 0) == 0 {
                return Err(format!("CreatePipe(in) failed: {}", GetLastError()));
            }
            if CreatePipe(&mut pty_out_read, &mut pty_out_write, null(), 0) == 0 {
                CloseHandle(pty_in_read); CloseHandle(pty_in_write);
                return Err(format!("CreatePipe(out) failed: {}", GetLastError()));
            }

            let user_tok = crate::session_broker::open_active_user_primary_token();
            let mut hpc: HPCON = 0;
            let size = COORD { X: cols as i16, Y: rows as i16 };
            let mut hr = match user_tok {
                Some(tok) => crate::session_broker::with_impersonated_user(tok, || {
                    CreatePseudoConsole(size, pty_in_read, pty_out_write, 0, &mut hpc)
                }),
                None => CreatePseudoConsole(size, pty_in_read, pty_out_write, 0, &mut hpc),
            };
            if hr < 0 && user_tok.is_some() {
                hpc = 0;
                hr = CreatePseudoConsole(size, pty_in_read, pty_out_write, 0, &mut hpc);
            }
            if hr < 0 {
                if let Some(tok) = user_tok { CloseHandle(tok); }
                CloseHandle(pty_in_read); CloseHandle(pty_in_write);
                CloseHandle(pty_out_read); CloseHandle(pty_out_write);
                return Err(format!("CreatePseudoConsole failed: 0x{:08x}", hr));
            }

            let mut attr_size: usize = 0;
            InitializeProcThreadAttributeList(null_mut(), 1, 0, &mut attr_size);
            let mut attr_buf = vec![0u8; attr_size];
            let attr_list = attr_buf.as_mut_ptr() as LPPROC_THREAD_ATTRIBUTE_LIST;
            if InitializeProcThreadAttributeList(attr_list, 1, 0, &mut attr_size) == 0 {
                if let Some(tok) = user_tok { CloseHandle(tok); }
                ClosePseudoConsole(hpc);
                CloseHandle(pty_in_read); CloseHandle(pty_in_write);
                CloseHandle(pty_out_read); CloseHandle(pty_out_write);
                return Err(format!("InitializeProcThreadAttributeList failed: {}", GetLastError()));
            }

            // ConPTY expects hpc value directly as lpValue, not a pointer to hpc.
            if UpdateProcThreadAttribute(
                attr_list, 0, PROC_THREAD_ATTRIBUTE_PSEUDOCONSOLE as usize,
                hpc as *const core::ffi::c_void, std::mem::size_of::<HPCON>(), null_mut(), null(),
            ) == 0 {
                let err = GetLastError();
                if let Some(tok) = user_tok { CloseHandle(tok); }
                DeleteProcThreadAttributeList(attr_list);
                ClosePseudoConsole(hpc);
                CloseHandle(pty_in_read); CloseHandle(pty_in_write);
                CloseHandle(pty_out_read); CloseHandle(pty_out_write);
                return Err(format!("UpdateProcThreadAttribute failed: {}", err));
            }

            let mut si: STARTUPINFOEXW = std::mem::zeroed();
            si.StartupInfo.cb = std::mem::size_of::<STARTUPINFOEXW>() as u32;
            si.StartupInfo.dwFlags = STARTF_USESTDHANDLES;
            si.lpAttributeList = attr_list;

            let cwd_str = effective_cwd.to_string_lossy();
            let cwd_wide = to_wide_null(&cwd_str);
            let mut pi: PROCESS_INFORMATION = std::mem::zeroed();
            let mut ok: i32 = 0;
            if let Some(tok) = user_tok {
                let mut desk_wide = to_wide_null(r"winsta0\default");
                si.StartupInfo.lpDesktop = desk_wide.as_mut_ptr();
                let user_env = crate::session_broker::create_user_env_block(tok);
                let fb_env = if user_env.is_null() { build_user_env_block(&resolved_home) } else { None };
                let env_ptr = if !user_env.is_null() { user_env as *const core::ffi::c_void }
                    else { fb_env.as_ref().map_or(null(), |b| b.as_ptr() as *const core::ffi::c_void) };
                let mut cmd_wide = to_wide_null(&cmdline);
                let flags = EXTENDED_STARTUPINFO_PRESENT | if !env_ptr.is_null() { CREATE_UNICODE_ENVIRONMENT } else { 0 };
                ok = CreateProcessAsUserW(tok, null(), cmd_wide.as_mut_ptr(), null(), null(), 0, flags, env_ptr, cwd_wide.as_ptr(), &si.StartupInfo, &mut pi);
                crate::session_broker::destroy_user_env_block(user_env);
                CloseHandle(tok);
                si.StartupInfo.lpDesktop = null_mut();
            }
            if ok == 0 {
                let mut cmd_wide = to_wide_null(&cmdline);
                let env_block = build_user_env_block(&resolved_home);
                let env_ptr = env_block.as_ref().map_or(null(), |b| b.as_ptr() as *const core::ffi::c_void);
                let flags = EXTENDED_STARTUPINFO_PRESENT | if env_block.is_some() { CREATE_UNICODE_ENVIRONMENT } else { 0 };
                ok = CreateProcessW(null(), cmd_wide.as_mut_ptr(), null(), null(), 0, flags, env_ptr, cwd_wide.as_ptr(), &si.StartupInfo, &mut pi);
            }
            DeleteProcThreadAttributeList(attr_list);
            CloseHandle(pty_in_read); CloseHandle(pty_out_write);
            if ok == 0 {
                let err = GetLastError();
                ClosePseudoConsole(hpc);
                CloseHandle(pty_in_write); CloseHandle(pty_out_read);
                return Err(format!("CreateProcessW({}) failed: {}", cmdline, err));
            }
            CloseHandle(pi.hThread);

            let alive = Arc::new(AtomicBool::new(true));
            let exit_code = Arc::new(Mutex::new(None));
            let scrollback = Arc::new(Mutex::new(ScrollbackStore::new(&id)));
            let subscribers: Arc<Mutex<Vec<(u64, Sender<WsServerMsg>)>>> = Arc::new(Mutex::new(Vec::new()));
            let input_modes = Arc::new(Mutex::new(crate::vt_keys::VtInputModes::default()));
            let session = Arc::new(Self {
                id, title: label, shell: shell.to_string(), pid: pi.dwProcessId,
                cols: Mutex::new(cols), rows: Mutex::new(rows), hpc: Mutex::new(hpc),
                write_pipe: Mutex::new(SendHandle(pty_in_write)),
                process_handle: Mutex::new(SendHandle(pi.hProcess)),
                alive: alive.clone(), exit_code: exit_code.clone(),
                scrollback: scrollback.clone(), subscribers: subscribers.clone(),
                input_modes: input_modes.clone(),
            });

            let read_handle = SendHandle(pty_out_read);
            let (scrollback_r, subs_r, modes_r) = (scrollback.clone(), subscribers.clone(), input_modes.clone());
            thread::spawn(move || {
                let (mut buf, mut pending_utf8) = ([0u8; 16384], Vec::new());
                loop {
                    let mut read_bytes: u32 = 0;
                    if ReadFile(read_handle.raw(), buf.as_mut_ptr(), buf.len() as u32, &mut read_bytes, null_mut()) == 0 || read_bytes == 0 { break; }
                    let chunk = &buf[..read_bytes as usize];
                    pending_utf8.extend_from_slice(chunk);
                    let text = drain_valid_utf8(&mut pending_utf8);
                    scrollback_r.lock().unwrap().append(chunk);
                    if !text.is_empty() {
                        crate::vt_keys::scan_vt_input_modes(&mut *modes_r.lock().unwrap(), &text);
                        let msg = WsServerMsg::Output { data: text };
                        subs_r.lock().unwrap().retain(|(_, tx)| tx.send(msg.clone()).is_ok());
                    }
                }
                CloseHandle(read_handle.raw());
            });

            let sess_weak = Arc::downgrade(&session);
            let mut dup_proc: HANDLE = null_mut();
            let dup_ok = DuplicateHandle(GetCurrentProcess(), pi.hProcess, GetCurrentProcess(), &mut dup_proc, 0, 0, DUPLICATE_SAME_ACCESS) != 0 && !dup_proc.is_null();
            if dup_ok {
                let proc_h = SendHandle(dup_proc);
                thread::spawn(move || {
                    WaitForSingleObject(proc_h.raw(), INFINITE);
                    let mut code: u32 = 0;
                    let final_code = if GetExitCodeProcess(proc_h.raw(), &mut code) != 0 && code != STILL_ACTIVE as u32 { Some(code) } else { None };
                    CloseHandle(proc_h.raw());
                    if let Some(s) = sess_weak.upgrade() {
                        s.alive.store(false, Ordering::SeqCst);
                        *s.exit_code.lock().unwrap() = final_code;
                        let mut hg = s.hpc.lock().unwrap();
                        if *hg != 0 { ClosePseudoConsole(*hg); *hg = 0; }
                        s.subscribers.lock().unwrap().retain(|(_, tx)| tx.send(WsServerMsg::Exited { code: final_code }).is_ok());
                    }
                });
            }
            Ok(session)
        }
    }

    pub fn write_input(&self, data: &str) -> Result<(), String> {
        if !self.alive.load(Ordering::SeqCst) { return Err("Session already exited".to_string()); }
        let guard = self.write_pipe.lock().unwrap();
        if guard.0.is_null() || guard.0 == INVALID_HANDLE_VALUE { return Err("Write pipe closed".to_string()); }
        let (bytes, mut offset) = (data.as_bytes(), 0usize);
        unsafe {
            while offset < bytes.len() {
                let mut written: u32 = 0;
                if WriteFile(guard.0, bytes[offset..].as_ptr(), (bytes.len() - offset) as u32, &mut written, null_mut()) == 0 {
                    return Err(format!("WriteFile failed: {}", GetLastError()));
                }
                if written == 0 { break; }
                offset += written as usize;
            }
        }
        Ok(())
    }

    pub fn resize(&self, cols: u16, rows: u16) -> Result<(), String> {
        let (cols, rows) = (cols.clamp(20, 400), rows.clamp(5, 200));
        let hpc = *self.hpc.lock().unwrap();
        if hpc == 0 { return Ok(()); }
        unsafe {
            let hr = ResizePseudoConsole(hpc, COORD { X: cols as i16, Y: rows as i16 });
            if hr < 0 { return Err(format!("ResizePseudoConsole failed: 0x{:08x}", hr)); }
        }
        *self.cols.lock().unwrap() = cols; *self.rows.lock().unwrap() = rows; Ok(())
    }

    pub fn send_signal(&self, signal: &str) -> Result<(), String> {
        match signal { "ctrl_c" => self.write_input("\x03"), "ctrl_break" | "ctrl_z" => self.write_input("\x1a"), _ => Err(format!("Unknown signal: {}", signal)) }
    }

    pub fn kill(&self) {
        self.alive.store(false, Ordering::SeqCst);
        unsafe {
            { let mut hpc = self.hpc.lock().unwrap(); if *hpc != 0 { ClosePseudoConsole(*hpc); *hpc = 0; } }
            let pg = self.process_handle.lock().unwrap();
            if !pg.0.is_null() && pg.0 != INVALID_HANDLE_VALUE { TerminateProcess(pg.0, 0); }
        }
    }

    pub fn is_alive(&self) -> bool { self.alive.load(Ordering::SeqCst) }
    pub fn vt_input_modes(&self) -> crate::vt_keys::VtInputModes { *self.input_modes.lock().unwrap() }
    pub fn exit_code(&self) -> Option<u32> { *self.exit_code.lock().unwrap() }
    pub fn clear_scrollback(&self) { self.scrollback.lock().unwrap().clear(); }

    pub fn subscribe_with_snapshot(&self, sub_id: u64, tx: Sender<WsServerMsg>) -> (String, u64, bool) {
        let snap = self.scrollback.lock().unwrap().tail_snapshot(INITIAL_SNAPSHOT_BYTES);
        self.subscribers.lock().unwrap().push((sub_id, tx));
        snap
    }

    pub fn read_history_before(&self, before: u64, limit: usize) -> WsServerMsg {
        let max_bytes = if limit == 0 { INITIAL_SNAPSHOT_BYTES } else { limit.clamp(MIN_HISTORY_LIMIT_BYTES, MAX_HISTORY_LIMIT_BYTES) };
        let sb = self.scrollback.lock().unwrap();
        let (data, start_offset, end_offset, has_more) = sb.read_before(before, max_bytes);
        WsServerMsg::HistoryChunk { data, start_offset, end_offset, has_more, mode: "stream".to_string() }
    }

    pub fn preview_line(&self) -> String {
        let text = self.scrollback.lock().unwrap().preview_tail(8192);
        strip_ansi_simple(&text).lines().rev().find(|l| !l.trim().is_empty())
            .map(|l| l.trim().chars().take(80).collect()).unwrap_or_default()
    }

    pub fn unsubscribe(&self, sub_id: u64) { self.subscribers.lock().unwrap().retain(|(id, _)| *id != sub_id); }
}

impl Drop for PtySession {
    fn drop(&mut self) {
        unsafe {
            let hpc = *self.hpc.lock().unwrap(); if hpc != 0 { ClosePseudoConsole(hpc); }
            let wp = *self.write_pipe.lock().unwrap(); if !wp.0.is_null() && wp.0 != INVALID_HANDLE_VALUE { CloseHandle(wp.0); }
            let ph = *self.process_handle.lock().unwrap(); if !ph.0.is_null() && ph.0 != INVALID_HANDLE_VALUE { CloseHandle(ph.0); }
        }
    }
}

fn drain_valid_utf8(buf: &mut Vec<u8>) -> String {
    match std::str::from_utf8(buf) {
        Ok(s) => { let out = s.to_string(); buf.clear(); out }
        Err(e) => {
            let valid = e.valid_up_to();
            if e.error_len().is_none() {
                let out = String::from_utf8_lossy(&buf[..valid]).into_owned();
                *buf = buf[valid..].to_vec(); out
            } else {
                let out = String::from_utf8_lossy(buf).into_owned(); buf.clear(); out
            }
        }
    }
}

pub fn strip_ansi_simple(input: &str) -> String {
    let (mut out, mut chars) = (String::with_capacity(input.len()), input.chars().peekable());
    while let Some(c) = chars.next() {
        if c == '\x1b' {
            match chars.peek() {
                Some('[') => { chars.next(); while let Some(ch) = chars.next() { if ('@'..='~').contains(&ch) { break; } } }
                Some(']') => {
                    chars.next();
                    while let Some(ch) = chars.next() {
                        if ch == '\x07' { break; }
                        if ch == '\x1b' && chars.peek() == Some(&'\\') { chars.next(); break; }
                    }
                }
                _ => {}
            }
        } else if c != '\r' { out.push(c); }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn test_user_env_overrides_and_reject_systemprofile() {
        assert!(user_env_overrides(Path::new(r"C:\Windows\System32\config\systemprofile")).is_empty());
        let tmp = std::env::temp_dir().join(format!("cmdlink_pty_env_{}", std::process::id()));
        let _ = fs::remove_dir_all(&tmp);
        fs::create_dir_all(tmp.join(r"AppData\Roaming\npm")).unwrap();
        fs::create_dir_all(tmp.join(r"AppData\Local\Temp")).unwrap();
        fs::create_dir_all(tmp.join(r".local\bin")).unwrap();
        let pairs: BTreeMap<String, String> = user_env_overrides(&tmp)
            .into_iter()
            .map(|(k, v)| (k.to_string_lossy().into_owned(), v.to_string_lossy().into_owned()))
            .collect();
        let tmp_s = tmp.to_string_lossy().into_owned();
        assert_eq!(pairs.get("USERPROFILE").map(String::as_str), Some(tmp_s.as_str()));
        assert_eq!(pairs.get("HOME").map(String::as_str), Some(tmp_s.as_str()));
        assert_eq!(pairs.get("HOMEDRIVE").map(String::as_str), Some(&tmp_s[..2]));
        assert_eq!(pairs.get("HOMEPATH").map(String::as_str), Some(&tmp_s[2..]));
        assert_eq!(pairs.get("APPDATA"), Some(&tmp.join(r"AppData\Roaming").to_string_lossy().into_owned()));
        assert_eq!(pairs.get("LOCALAPPDATA"), Some(&tmp.join(r"AppData\Local").to_string_lossy().into_owned()));
        assert_eq!(pairs.get("TEMP"), Some(&tmp.join(r"AppData\Local\Temp").to_string_lossy().into_owned()));
        assert_eq!(pairs.get("TMP"), Some(&tmp.join(r"AppData\Local\Temp").to_string_lossy().into_owned()));
        let merged = merged_user_path(Some(OsStr::new(r"C:\Windows\System32")), &tmp).unwrap().to_string_lossy().into_owned();
        assert!(merged.contains(r"AppData\Roaming\npm") && merged.contains(r".local\bin"));
        let _ = fs::remove_dir_all(&tmp);
    }
}
