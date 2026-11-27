use std::fs::File;
use std::io::Read;
use std::mem::{size_of, zeroed};
use std::os::windows::io::{AsRawHandle, FromRawHandle, IntoRawHandle, RawHandle};
use std::os::windows::process::CommandExt;
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::ptr::{null, null_mut};
use std::sync::mpsc;
use std::thread;
use std::time::Duration;
use windows_sys::Win32::Foundation::{
    CloseHandle, GetLastError, SetHandleInformation, GENERIC_READ, GENERIC_WRITE, HANDLE,
    HANDLE_FLAG_INHERIT, INVALID_HANDLE_VALUE, WAIT_OBJECT_0, WAIT_TIMEOUT,
};
use windows_sys::Win32::Security::{
    DuplicateTokenEx, SecurityImpersonation, TokenPrimary, SECURITY_ATTRIBUTES,
    TOKEN_ASSIGN_PRIMARY, TOKEN_DUPLICATE, TOKEN_QUERY,
};
use windows_sys::Win32::Storage::FileSystem::{
    CreateFileW, FILE_ATTRIBUTE_NORMAL, FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING,
};
use windows_sys::Win32::System::Pipes::CreatePipe;
use windows_sys::Win32::System::SystemServices::MAXIMUM_ALLOWED;
use windows_sys::Win32::System::Threading::{
    CreateProcessAsUserW, DeleteProcThreadAttributeList, GetExitCodeProcess,
    InitializeProcThreadAttributeList, OpenProcess, OpenProcessToken, TerminateProcess,
    UpdateProcThreadAttribute, WaitForSingleObject, CREATE_NO_WINDOW, CREATE_UNICODE_ENVIRONMENT,
    EXTENDED_STARTUPINFO_PRESENT, LPPROC_THREAD_ATTRIBUTE_LIST, PROCESS_INFORMATION,
    PROCESS_QUERY_LIMITED_INFORMATION, PROC_THREAD_ATTRIBUTE_HANDLE_LIST, STARTF_USESTDHANDLES,
    STARTUPINFOEXW,
};

const PROBE_TIMEOUT: Duration = Duration::from_secs(5);

struct SendHandle(HANDLE);
unsafe impl Send for SendHandle {}
unsafe impl Sync for SendHandle {}

enum ChildInner {
    Std(Child),
    Win32(SendHandle),
}

pub struct ChildHandle(ChildInner);

impl ChildHandle {
    pub fn from_std(child: Child) -> Self { Self(ChildInner::Std(child)) }
    pub fn from_win32(handle: HANDLE) -> Self { Self(ChildInner::Win32(SendHandle(handle))) }

    pub fn kill(&mut self) {
        match &mut self.0 {
            ChildInner::Std(c) => { let _ = c.kill(); }
            ChildInner::Win32(h) => {
                if !h.0.is_null() && h.0 != INVALID_HANDLE_VALUE {
                    unsafe { TerminateProcess(h.0, 1); }
                }
            }
        }
    }

    pub fn wait_exit_code_timeout(&mut self, timeout: Duration) -> Option<Option<u32>> {
        let ms = timeout.as_millis().min(u32::MAX as u128) as u32;
        match &mut self.0 {
            ChildInner::Std(c) => {
                if let Ok(Some(st)) = c.try_wait() {
                    return Some(st.code().map(|v| v as u32));
                }
                if unsafe { WaitForSingleObject(c.as_raw_handle() as HANDLE, ms) } == WAIT_TIMEOUT {
                    return None;
                }
                Some(c.wait().ok().and_then(|s| s.code()).map(|v| v as u32))
            }
            ChildInner::Win32(h) => {
                if h.0.is_null() || h.0 == INVALID_HANDLE_VALUE { return Some(None); }
                unsafe {
                    let rc = WaitForSingleObject(h.0, ms);
                    if rc == WAIT_TIMEOUT { return None; }
                    if rc != WAIT_OBJECT_0 { return Some(None); }
                    let mut code: u32 = 0;
                    if GetExitCodeProcess(h.0, &mut code) != 0 { Some(Some(code)) } else { Some(None) }
                }
            }
        }
    }

    pub fn wait_or_kill(&mut self, timeout: Duration) {
        if self.wait_exit_code_timeout(timeout).is_none() {
            self.kill();
            let _ = self.wait_exit_code_timeout(Duration::from_secs(1));
        }
    }
}

impl Drop for ChildHandle {
    fn drop(&mut self) {
        if let ChildInner::Win32(ref mut h) = self.0 {
            if !h.0.is_null() && h.0 != INVALID_HANDLE_VALUE {
                unsafe { CloseHandle(h.0); }
                h.0 = null_mut();
            }
        }
    }
}

struct AttrListGuard(LPPROC_THREAD_ATTRIBUTE_LIST);
impl Drop for AttrListGuard {
    fn drop(&mut self) {
        if !self.0.is_null() { unsafe { DeleteProcThreadAttributeList(self.0); } }
    }
}

unsafe fn close_if_valid(h: HANDLE) {
    if !h.is_null() && h != INVALID_HANDLE_VALUE { CloseHandle(h); }
}

unsafe fn open_nul_inheritable(sa: &SECURITY_ATTRIBUTES) -> HANDLE {
    let nul_w = crate::autostart::wide(r"\\.\NUL");
    let h = CreateFileW(
        nul_w.as_ptr(), GENERIC_READ | GENERIC_WRITE,
        FILE_SHARE_READ | FILE_SHARE_WRITE, sa, OPEN_EXISTING, FILE_ATTRIBUTE_NORMAL, null_mut(),
    );
    if h == INVALID_HANDLE_VALUE { null_mut() } else { h }
}

unsafe fn build_handle_attr_list(handles: &[HANDLE]) -> Result<(Vec<u8>, AttrListGuard), u32> {
    let mut attr_size: usize = 0;
    InitializeProcThreadAttributeList(null_mut(), 1, 0, &mut attr_size);
    if attr_size == 0 { return Err(GetLastError()); }
    let mut attr_buf = vec![0u8; attr_size];
    let attr_list = attr_buf.as_mut_ptr() as LPPROC_THREAD_ATTRIBUTE_LIST;
    if InitializeProcThreadAttributeList(attr_list, 1, 0, &mut attr_size) == 0 {
        return Err(GetLastError());
    }
    let guard = AttrListGuard(attr_list);
    if UpdateProcThreadAttribute(
        attr_list, 0, PROC_THREAD_ATTRIBUTE_HANDLE_LIST as usize,
        handles.as_ptr() as *const _, handles.len() * size_of::<HANDLE>(), null_mut(), null(),
    ) == 0 {
        return Err(GetLastError());
    }
    Ok((attr_buf, guard))
}

fn open_target_process_primary_token(pid: u32) -> Option<HANDLE> {
    if pid <= 4 { return None; }
    crate::session_broker::ensure_spawn_privileges();
    unsafe {
        let h_proc = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if h_proc.is_null() { return None; }
        let mut tok: HANDLE = null_mut();
        let mut ok_tok = OpenProcessToken(h_proc, TOKEN_DUPLICATE | TOKEN_QUERY | TOKEN_ASSIGN_PRIMARY, &mut tok);
        if ok_tok == 0 { ok_tok = OpenProcessToken(h_proc, TOKEN_DUPLICATE | TOKEN_QUERY, &mut tok); }
        CloseHandle(h_proc);
        if ok_tok == 0 || tok.is_null() { return None; }
        let mut ptok: HANDLE = null_mut();
        let ok_dup = DuplicateTokenEx(tok, MAXIMUM_ALLOWED, null(), SecurityImpersonation, TokenPrimary, &mut ptok);
        CloseHandle(tok);
        if ok_dup != 0 && !ptok.is_null() { Some(ptok) } else { None }
    }
}

unsafe fn spawn_piped_with_token(
    token: HANDLE, exe_path: &Path, args: &[String], need_stdin: bool,
) -> Result<(Option<File>, File, ChildHandle), String> {
    if token.is_null() { return Err("Missing user primary token".to_string()); }
    let sa = SECURITY_ATTRIBUTES { nLength: size_of::<SECURITY_ATTRIBUTES>() as u32, lpSecurityDescriptor: null_mut(), bInheritHandle: 1 };
    let pipe_res: Result<(HANDLE, HANDLE, HANDLE, HANDLE, HANDLE), u32> =
        crate::session_broker::with_impersonated_user(token, || {
            let (mut in_r, mut in_w): (HANDLE, HANDLE) = (null_mut(), null_mut());
            if need_stdin {
                if CreatePipe(&mut in_r, &mut in_w, &sa, 0) == 0 { return Err(GetLastError()); }
                if SetHandleInformation(in_w, HANDLE_FLAG_INHERIT, 0) == 0 {
                    let e = GetLastError(); close_if_valid(in_r); close_if_valid(in_w); return Err(e);
                }
            }
            let (mut out_r, mut out_w): (HANDLE, HANDLE) = (null_mut(), null_mut());
            if CreatePipe(&mut out_r, &mut out_w, &sa, 0) == 0 {
                let e = GetLastError(); close_if_valid(in_r); close_if_valid(in_w); return Err(e);
            }
            if SetHandleInformation(out_r, HANDLE_FLAG_INHERIT, 0) == 0 {
                let e = GetLastError();
                for h in [in_r, in_w, out_r, out_w] { close_if_valid(h); }
                return Err(e);
            }
            Ok((in_r, in_w, out_r, out_w, open_nul_inheritable(&sa)))
        });
    let (in_r, in_w, out_r, out_w, nul_h) = pipe_res.map_err(|e| format!("CreatePipe failed: {}", e))?;

    let mut inherit = [null_mut(); 3];
    let mut n_inh = 0usize;
    if need_stdin && !in_r.is_null() { inherit[n_inh] = in_r; n_inh += 1; }
    inherit[n_inh] = out_w; n_inh += 1;
    if !nul_h.is_null() { inherit[n_inh] = nul_h; n_inh += 1; }

    let (attr_buf, attr_guard) = match build_handle_attr_list(&inherit[..n_inh]) {
        Ok(pair) => pair,
        Err(e) => {
            for h in [in_r, in_w, out_r, out_w, nul_h] { close_if_valid(h); }
            return Err(format!("ProcThreadAttributeList failed: {}", e));
        }
    };

    let exe_s = exe_path.to_string_lossy().into_owned();
    let mut parts = Vec::with_capacity(args.len() + 1);
    parts.push(crate::session_broker::quote_win32_arg(&exe_s));
    for a in args { parts.push(crate::session_broker::quote_win32_arg(a)); }
    let exe_w = crate::autostart::wide(&exe_s);
    let mut cmd_w = crate::autostart::wide(&parts.join(" "));
    let mut desk_w = crate::autostart::wide("winsta0\\default");

    let mut si: STARTUPINFOEXW = zeroed();
    si.StartupInfo.cb = size_of::<STARTUPINFOEXW>() as u32;
    si.StartupInfo.dwFlags = STARTF_USESTDHANDLES;
    si.StartupInfo.hStdInput = if need_stdin { in_r } else { nul_h };
    si.StartupInfo.hStdOutput = out_w;
    si.StartupInfo.hStdError = nul_h;
    si.StartupInfo.lpDesktop = desk_w.as_mut_ptr();
    si.lpAttributeList = attr_guard.0;

    let env_ptr = crate::session_broker::create_user_env_block(token);
    let env_flag = if !env_ptr.is_null() { CREATE_UNICODE_ENVIRONMENT } else { 0 };
    let mut pi: PROCESS_INFORMATION = zeroed();
    let ok = CreateProcessAsUserW(
        token, exe_w.as_ptr(), cmd_w.as_mut_ptr(), null(), null(), 1,
        CREATE_NO_WINDOW | EXTENDED_STARTUPINFO_PRESENT | env_flag,
        env_ptr, null(), &si.StartupInfo, &mut pi,
    );
    let err = if ok == 0 { GetLastError() } else { 0 };

    drop(attr_guard);
    drop(attr_buf);
    close_if_valid(in_r);
    close_if_valid(out_w);
    close_if_valid(nul_h);
    crate::session_broker::destroy_user_env_block(env_ptr);

    if ok == 0 {
        close_if_valid(in_w);
        close_if_valid(out_r);
        return Err(format!("CreateProcessAsUserW failed: {}", err));
    }

    close_if_valid(pi.hThread);
    let stdin_file = if need_stdin { Some(File::from_raw_handle(in_w as RawHandle)) } else { close_if_valid(in_w); None };
    let stdout_file = File::from_raw_handle(out_r as RawHandle);
    Ok((stdin_file, stdout_file, ChildHandle::from_win32(pi.hProcess)))
}

fn spawn_std_attach(exe_path: &Path, target_pid: u32) -> Result<(File, File, ChildHandle), String> {
    let mut child = Command::new(exe_path)
        .arg("--attach").arg(target_pid.to_string())
        .stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null())
        .creation_flags(CREATE_NO_WINDOW).spawn()
        .map_err(|e| format!("Failed to spawn attach worker: {}", e))?;
    let stdin = child.stdin.take().ok_or_else(|| "Missing worker stdin".to_string())?;
    let stdout = child.stdout.take().ok_or_else(|| "Missing worker stdout".to_string())?;
    Ok(unsafe { (File::from_raw_handle(stdin.into_raw_handle()), File::from_raw_handle(stdout.into_raw_handle()), ChildHandle::from_std(child)) })
}

pub fn spawn_attach_worker(exe_path: &Path, target_pid: u32) -> Result<(File, File, ChildHandle), String> {
    if crate::session_broker::is_running_as_system() {
        let args = ["--attach".to_string(), target_pid.to_string()];
        for tok_opt in [open_target_process_primary_token(target_pid), crate::session_broker::open_active_user_primary_token()] {
            if let Some(tok) = tok_opt {
                let res = unsafe { spawn_piped_with_token(tok, exe_path, &args, true) };
                unsafe { CloseHandle(tok); }
                if let Ok((Some(stdin_f), stdout_f, child)) = res { return Ok((stdin_f, stdout_f, child)); }
            }
        }
    }
    spawn_std_attach(exe_path, target_pid)
}

fn read_pipe_to_end(mut file: File) -> Vec<u8> {
    let (mut bytes, mut buf) = (Vec::new(), [0u8; 4096]);
    loop {
        match file.read(&mut buf) {
            Ok(0) => break,
            Ok(n) => bytes.extend_from_slice(&buf[..n]),
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
            Err(e) if e.kind() == std::io::ErrorKind::BrokenPipe => break,
            Err(_) => break,
        }
    }
    bytes
}

fn collect_probe_output_with_timeout(stdout_f: File, child: &mut ChildHandle, timeout: Duration) -> Option<Vec<u8>> {
    let (tx, rx) = mpsc::channel();
    let reader = thread::spawn(move || { let _ = tx.send(read_pipe_to_end(stdout_f)); });
    let code_opt = match child.wait_exit_code_timeout(timeout) {
        Some(c) => c,
        None => {
            child.kill();
            let _ = child.wait_exit_code_timeout(Duration::from_secs(1));
            let _ = rx.recv_timeout(Duration::from_millis(500));
            let _ = reader.join();
            return None;
        }
    };
    let bytes = rx.recv_timeout(Duration::from_secs(2)).unwrap_or_default();
    let _ = reader.join();
    if code_opt == Some(0) { Some(bytes) } else { None }
}

pub fn run_probe_worker(exe_path: &Path, server_pid: u32) -> Option<Vec<u8>> {
    if !crate::session_broker::is_running_as_system() { return None; }
    let tok = crate::session_broker::open_active_user_primary_token()?;
    let args = ["--probe".to_string(), server_pid.to_string()];
    let res = unsafe { spawn_piped_with_token(tok, exe_path, &args, false) };
    unsafe { CloseHandle(tok); }
    let (_, stdout_f, mut child) = res.ok()?;
    collect_probe_output_with_timeout(stdout_f, &mut child, PROBE_TIMEOUT)
}

pub fn run_std_probe_worker(exe_path: &Path, server_pid: u32) -> Option<Vec<u8>> {
    let mut child = Command::new(exe_path)
        .arg("--probe").arg(server_pid.to_string())
        .stdout(Stdio::piped()).stderr(Stdio::null())
        .creation_flags(CREATE_NO_WINDOW).spawn().ok()?;
    let Some(stdout) = child.stdout.take() else {
        let _ = child.kill(); let _ = child.wait(); return None;
    };
    let stdout_f = unsafe { File::from_raw_handle(stdout.into_raw_handle()) };
    let mut ch = ChildHandle::from_std(child);
    collect_probe_output_with_timeout(stdout_f, &mut ch, PROBE_TIMEOUT)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{BufRead, BufReader, Write};
    use windows_sys::Win32::Foundation::{DuplicateHandle, DUPLICATE_SAME_ACCESS};
    use windows_sys::Win32::System::Threading::{CreateProcessW, GetCurrentProcess};

    #[test]
    fn test_child_handle_std_and_win32() {
        let child = Command::new("cmd.exe").args(["/c", "exit", "0"])
            .stdout(Stdio::null()).stderr(Stdio::null()).creation_flags(CREATE_NO_WINDOW).spawn().unwrap();
        let mut dup: HANDLE = null_mut();
        assert_ne!(unsafe {
            DuplicateHandle(GetCurrentProcess(), child.as_raw_handle() as HANDLE, GetCurrentProcess(), &mut dup, 0, 0, DUPLICATE_SAME_ACCESS)
        }, 0);
        let mut std_h = ChildHandle::from_std(child);
        let mut win_h = ChildHandle::from_win32(dup);
        assert_eq!(std_h.wait_exit_code_timeout(Duration::from_secs(5)), Some(Some(0)));
        assert_eq!(win_h.wait_exit_code_timeout(Duration::from_secs(5)), Some(Some(0)));
        win_h.wait_or_kill(Duration::from_secs(1));
        std_h.kill();

        let mut null_h = ChildHandle::from_win32(null_mut());
        null_h.kill();
        null_h.wait_or_kill(Duration::from_millis(10));
        assert_eq!(null_h.wait_exit_code_timeout(Duration::from_millis(10)), Some(None));
    }

    #[test]
    fn test_win32_pipe_file_read_and_non_system_workers() {
        unsafe {
            let sa = SECURITY_ATTRIBUTES { nLength: size_of::<SECURITY_ATTRIBUTES>() as u32, lpSecurityDescriptor: null_mut(), bInheritHandle: 0 };
            let (mut r, mut w): (HANDLE, HANDLE) = (null_mut(), null_mut());
            assert_ne!(CreatePipe(&mut r, &mut w, &sa, 0), 0);
            let rf = File::from_raw_handle(r as RawHandle);
            let mut wf = File::from_raw_handle(w as RawHandle);
            wf.write_all(b"[{\"pid\":1}]").unwrap();
            drop(wf);
            assert_eq!(read_pipe_to_end(rf), b"[{\"pid\":1}]");
        }
        if !crate::session_broker::is_running_as_system() {
            assert!(run_probe_worker(Path::new("cmdlink.exe"), std::process::id()).is_none());
            assert!(spawn_attach_worker(Path::new(r"C:\__missing_cmdlink_worker__.exe"), 999999).is_err());
        }
    }

    #[test]
    fn test_probe_timeout_nonzero_and_handle_list() {
        let spawn_cmd = |script: &str| {
            let mut c = Command::new("cmd.exe").args(["/c", script])
                .stdout(Stdio::piped()).stderr(Stdio::null()).creation_flags(CREATE_NO_WINDOW).spawn().unwrap();
            let out = unsafe { File::from_raw_handle(c.stdout.take().unwrap().into_raw_handle()) };
            (out, ChildHandle::from_std(c))
        };
        let (out_ok, mut ch_ok) = spawn_cmd("echo []");
        let res_ok = collect_probe_output_with_timeout(out_ok, &mut ch_ok, Duration::from_secs(5));
        assert!(res_ok.as_deref().map(|b| String::from_utf8_lossy(b).trim() == "[]").unwrap_or(false));

        let (out_err, mut ch_err) = spawn_cmd("echo partial && exit /b 2");
        assert!(collect_probe_output_with_timeout(out_err, &mut ch_err, Duration::from_secs(5)).is_none());

        let mut c_hang = Command::new("powershell.exe").args(["-NoProfile", "-Command", "Start-Sleep -Seconds 10"])
            .stdout(Stdio::piped()).stderr(Stdio::null()).creation_flags(CREATE_NO_WINDOW).spawn().unwrap();
        let out_hang = unsafe { File::from_raw_handle(c_hang.stdout.take().unwrap().into_raw_handle()) };
        let mut ch_hang = ChildHandle::from_std(c_hang);
        assert!(collect_probe_output_with_timeout(out_hang, &mut ch_hang, Duration::from_millis(120)).is_none());

        unsafe {
            let sa = SECURITY_ATTRIBUTES { nLength: size_of::<SECURITY_ATTRIBUTES>() as u32, lpSecurityDescriptor: null_mut(), bInheritHandle: 1 };
            let (mut out_r, mut out_w): (HANDLE, HANDLE) = (null_mut(), null_mut());
            assert_ne!(CreatePipe(&mut out_r, &mut out_w, &sa, 0), 0);
            assert_ne!(SetHandleInformation(out_r, HANDLE_FLAG_INHERIT, 0), 0);
            let (mut leak_r, mut leak_w): (HANDLE, HANDLE) = (null_mut(), null_mut());
            assert_ne!(CreatePipe(&mut leak_r, &mut leak_w, &sa, 0), 0);
            let nul_h = open_nul_inheritable(&sa);
            assert!(!nul_h.is_null());
            let handles = [out_w, nul_h];
            let (attr_buf, attr_guard) = build_handle_attr_list(&handles).unwrap();
            let mut si: STARTUPINFOEXW = zeroed();
            si.StartupInfo.cb = size_of::<STARTUPINFOEXW>() as u32;
            si.StartupInfo.dwFlags = STARTF_USESTDHANDLES;
            si.StartupInfo.hStdInput = nul_h;
            si.StartupInfo.hStdOutput = out_w;
            si.StartupInfo.hStdError = nul_h;
            si.lpAttributeList = attr_guard.0;
            let mut cmd_w = crate::autostart::wide("powershell.exe -NoProfile -Command \"Write-Output ok; Start-Sleep -Seconds 5\"");
            let mut pi: PROCESS_INFORMATION = zeroed();
            assert_ne!(CreateProcessW(null(), cmd_w.as_mut_ptr(), null(), null(), 1, CREATE_NO_WINDOW | EXTENDED_STARTUPINFO_PRESENT, null(), null(), &si.StartupInfo, &mut pi), 0);
            drop(attr_guard); drop(attr_buf);
            close_if_valid(out_w); close_if_valid(nul_h); close_if_valid(pi.hThread);
            let mut ch = ChildHandle::from_win32(pi.hProcess);
            close_if_valid(leak_w);
            assert_eq!(read_pipe_to_end(File::from_raw_handle(leak_r as RawHandle)), b"");
            let mut line = String::new();
            let mut br = BufReader::new(File::from_raw_handle(out_r as RawHandle));
            br.read_line(&mut line).unwrap();
            assert_eq!(line.trim(), "ok");
            assert!(ch.wait_exit_code_timeout(Duration::from_millis(0)).is_none());
            ch.kill();
            ch.wait_or_kill(Duration::from_secs(1));
        }
    }
}
