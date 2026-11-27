use crate::autostart::{uninstall_autostart, wide};
use crate::tailscale::{
    find_tailscale_exe_trusted, invalidate_tailscale_cache, probe_tailscale_status_fresh,
    verify_tailscale_authenticode,
};
use crate::tailscale_sec::ensure_admin_programdata_dir;
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::os::windows::fs::OpenOptionsExt;
use std::os::windows::process::CommandExt;
use std::path::Path;
use std::process::{Command, Stdio};
use std::ptr::{null, null_mut};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};
use windows_sys::Win32::Foundation::{CloseHandle, GetLastError, LocalFree, ERROR_SUCCESS, HANDLE, HWND};
use windows_sys::Win32::Security::Authorization::{
    ConvertStringSidToSidW, GetNamedSecurityInfoW, SE_FILE_OBJECT,
};
use windows_sys::Win32::Security::{
    AclSizeInformation, CreateWellKnownSid, EqualSid, GetAce, GetAclInformation, GetTokenInformation,
    TokenElevation, WinBuiltinAdministratorsSid, WinLocalSystemSid, ACCESS_ALLOWED_ACE,
    ACL, ACL_SIZE_INFORMATION, DACL_SECURITY_INFORMATION, OWNER_SECURITY_INFORMATION,
    PSECURITY_DESCRIPTOR, PSID, TOKEN_ELEVATION, TOKEN_QUERY,
};
use windows_sys::Win32::System::Threading::{
    GetCurrentProcess, GetExitCodeProcess, OpenProcessToken, WaitForSingleObject,
    CREATE_NO_WINDOW,
};
use windows_sys::Win32::UI::Shell::{ShellExecuteExW, SEE_MASK_NOCLOSEPROCESS, SHELLEXECUTEINFOW};
use windows_sys::Win32::UI::WindowsAndMessaging::SW_HIDE;

pub const BOOT_TASK_NAME: &str = "CmdLinkHostBoot";
const BOOT_CACHE_TTL: Duration = Duration::from_secs(10);

static BOOT_TASK_CACHE: OnceLock<Mutex<Option<(bool, Instant)>>> = OnceLock::new();
static BOOT_REFRESH_IN_FLIGHT: AtomicBool = AtomicBool::new(false);

fn boot_cache() -> &'static Mutex<Option<(bool, Instant)>> {
    BOOT_TASK_CACHE.get_or_init(|| Mutex::new(None))
}

pub fn invalidate_boot_task_cache() {
    *boot_cache().lock().unwrap() = None;
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ElevatedOp {
    InstallBootTask,
    RemoveBootTask,
    StartTailscaleSvc,
    EnableTailscaleUnattended,
    InstallTailscaleMsi,
    InstallVirtualDisplay,
    RemoveVirtualDisplay,
}

impl ElevatedOp {
    pub fn as_arg(&self) -> &'static str {
        match self {
            ElevatedOp::InstallBootTask => "install-boot-task",
            ElevatedOp::RemoveBootTask => "remove-boot-task",
            ElevatedOp::StartTailscaleSvc => "start-tailscale-svc",
            ElevatedOp::EnableTailscaleUnattended => "enable-tailscale-unattended",
            ElevatedOp::InstallTailscaleMsi => "install-tailscale-msi",
            ElevatedOp::InstallVirtualDisplay => "install-vdd",
            ElevatedOp::RemoveVirtualDisplay => "remove-vdd",
        }
    }

    pub fn from_arg(s: &str) -> Option<Self> {
        match s.trim() {
            "install-boot-task" => Some(ElevatedOp::InstallBootTask),
            "remove-boot-task" => Some(ElevatedOp::RemoveBootTask),
            "start-tailscale-svc" => Some(ElevatedOp::StartTailscaleSvc),
            "enable-tailscale-unattended" => Some(ElevatedOp::EnableTailscaleUnattended),
            "install-tailscale-msi" => Some(ElevatedOp::InstallTailscaleMsi),
            "install-vdd" => Some(ElevatedOp::InstallVirtualDisplay),
            "remove-vdd" => Some(ElevatedOp::RemoveVirtualDisplay),
            _ => None,
        }
    }
}

pub fn validate_safe_dir_arg(dir: &Path) -> Result<String, String> {
    let s = dir.to_str().ok_or_else(|| "Path contains invalid non-UTF8 characters".to_string())?;
    if s.is_empty() || s.contains('"') || s.contains('\0') || s.contains('\r') || s.contains('\n') {
        return Err("Refusing path containing quotes or control characters".into());
    }
    if s.ends_with('\\') || s.ends_with('/') {
        return Err("Refusing path with trailing slash or backslash".into());
    }
    Ok(s.to_string())
}

pub fn is_elevated() -> bool {
    unsafe {
        let mut token: HANDLE = null_mut();
        if OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token) == 0 { return false; }
        let (mut elev, mut ret_len) = (TOKEN_ELEVATION { TokenIsElevated: 0 }, 0u32);
        let ok = GetTokenInformation(
            token, TokenElevation, &mut elev as *mut _ as *mut _,
            std::mem::size_of::<TOKEN_ELEVATION>() as u32, &mut ret_len,
        );
        CloseHandle(token);
        ok != 0 && elev.TokenIsElevated != 0
    }
}

pub fn is_boot_task_installed() -> bool {
    let installed = match Command::new("schtasks.exe")
        .args(["/Query", "/TN", BOOT_TASK_NAME])
        .creation_flags(CREATE_NO_WINDOW)
        .output()
    {
        Ok(out) if out.status.success() => true,
        Ok(out) => {
            // Non-elevated users may receive Access Denied when querying a SYSTEM-owned task
            // that DOES exist (missing tasks return ERROR_FILE_NOT_FOUND instead).
            let err = String::from_utf8_lossy(&out.stderr).to_ascii_lowercase();
            err.contains("access is denied") || err.contains("akses ditolak")
        }
        Err(_) => false,
    };
    *boot_cache().lock().unwrap() = Some((installed, Instant::now()));
    installed
}

/// Non-blocking boot-task status read for GET /api/health: never spawns schtasks.exe inline.
pub fn is_boot_task_installed_cached() -> bool {
    let cached = *boot_cache().lock().unwrap();
    if let Some((installed, at)) = cached {
        if at.elapsed() >= BOOT_CACHE_TTL && !BOOT_REFRESH_IN_FLIGHT.swap(true, Ordering::AcqRel) {
            std::thread::spawn(|| {
                let _ = is_boot_task_installed();
                BOOT_REFRESH_IN_FLIGHT.store(false, Ordering::Release);
            });
        }
        return installed;
    }
    if !BOOT_REFRESH_IN_FLIGHT.swap(true, Ordering::AcqRel) {
        std::thread::spawn(|| {
            let _ = is_boot_task_installed();
            BOOT_REFRESH_IN_FLIGHT.store(false, Ordering::Release);
        });
    }
    false
}

pub fn elevate_self(hwnd: HWND, op: ElevatedOp, config_dir: &Path) -> Result<(), String> {
    let dir_str = validate_safe_dir_arg(config_dir)?;
    if is_elevated() {
        return run_elevated_op(op, config_dir);
    }
    let exe = std::env::current_exe().map_err(|e| format!("current_exe: {}", e))?;
    let exe_str = validate_safe_dir_arg(&exe)?;
    let uh = crate::config::resolve_user_home();
    let params = if !crate::config::is_systemprofile_path(&uh) && uh.to_string_lossy().len() > 3 {
        if let Ok(uh_str) = validate_safe_dir_arg(&uh) {
            format!("--elevated-op {} --config-dir \"{}\" --user-home \"{}\"", op.as_arg(), dir_str, uh_str)
        } else {
            format!("--elevated-op {} --config-dir \"{}\"", op.as_arg(), dir_str)
        }
    } else {
        format!("--elevated-op {} --config-dir \"{}\"", op.as_arg(), dir_str)
    };
    let verb_w = wide("runas");
    let exe_w = wide(&exe_str);
    let params_w = wide(&params);

    let mut sei = SHELLEXECUTEINFOW {
        cbSize: std::mem::size_of::<SHELLEXECUTEINFOW>() as u32,
        fMask: SEE_MASK_NOCLOSEPROCESS,
        hwnd,
        lpVerb: verb_w.as_ptr(),
        lpFile: exe_w.as_ptr(),
        lpParameters: params_w.as_ptr(),
        lpDirectory: null(),
        nShow: SW_HIDE,
        ..Default::default()
    };

    let err_file = config_dir.join(".elevated_err.txt");
    let _ = fs::remove_file(&err_file);

    unsafe {
        if ShellExecuteExW(&mut sei) == 0 {
            let err = GetLastError();
            return Err(if err == 1223 {
                "UAC prompt was canceled by user".to_string()
            } else {
                format!("UAC elevation failed (Win32 {})", err)
            });
        }
        if !sei.hProcess.is_null() {
            WaitForSingleObject(sei.hProcess, 240_000);
            let mut exit_code: u32 = 1;
            let got = GetExitCodeProcess(sei.hProcess, &mut exit_code) != 0;
            CloseHandle(sei.hProcess);
            if !got || exit_code != 0 {
                let detail = fs::read_to_string(&err_file).ok().unwrap_or_default();
                let _ = fs::remove_file(&err_file);
                let detail = detail.trim();
                if !detail.is_empty() {
                    return Err(detail.chars().take(90).collect());
                }
                return Err(format!("Elevated task failed (exit {})", exit_code));
            }
        }
    }
    let _ = fs::remove_file(&err_file);
    Ok(())
}

pub fn run_elevated_op(op: ElevatedOp, config_dir: &Path) -> Result<(), String> {
    let err_file = config_dir.join(".elevated_err.txt");
    let _ = fs::remove_file(&err_file);
    if crate::fs_paths::is_reparse(config_dir) {
        return Err("Refusing symlink/junction config directory".into());
    }
    let res = (|| {
        if !is_elevated() {
            return Err("Administrator privileges are required".to_string());
        }
        let _ = validate_safe_dir_arg(config_dir)?;
        match op {
            ElevatedOp::InstallBootTask => install_boot_task_xml(config_dir),
            ElevatedOp::RemoveBootTask => remove_boot_task_impl(),
            ElevatedOp::StartTailscaleSvc => start_tailscale_service(),
            ElevatedOp::EnableTailscaleUnattended => enable_tailscale_unattended(),
            ElevatedOp::InstallTailscaleMsi => crate::tailscale::run_verified_installer_elevated(),
            ElevatedOp::InstallVirtualDisplay => crate::rd_vdd_install::install_sudovda_elevated(),
            ElevatedOp::RemoveVirtualDisplay => crate::rd_vdd_install::uninstall_sudovda_elevated(),
        }
    })();
    if let Err(ref e) = res {
        let single_line: String = e
            .replace(['\r', '\n'], " ")
            .chars()
            .take(160)
            .collect();
        // Open with FILE_FLAG_OPEN_REPARSE_POINT + create_new so an elevated process never follows symlinks.
        if let Ok(mut f) = OpenOptions::new()
            .write(true)
            .create_new(true)
            .custom_flags(0x0020_0000)
            .open(&err_file)
        {
            let _ = f.write_all(single_line.as_bytes());
        }
    }
    res
}

fn xml_escape(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&apos;")
}

fn is_trusted_admin_sid(sid: PSID) -> bool {
    if sid.is_null() {
        return false;
    }
    unsafe {
        let mut buf = [0u8; 68];
        for wk in [WinBuiltinAdministratorsSid, WinLocalSystemSid] {
            let mut sz = buf.len() as u32;
            if CreateWellKnownSid(wk, null_mut(), buf.as_mut_ptr() as PSID, &mut sz) != 0
                && EqualSid(sid, buf.as_mut_ptr() as PSID) != 0
            {
                return true;
            }
        }
        let mut ti_sid: PSID = null_mut();
        let ti_str = wide("S-1-5-80-956008885-3418522649-1831038044-1853292631-2271478464");
        if ConvertStringSidToSidW(ti_str.as_ptr(), &mut ti_sid) != 0 && !ti_sid.is_null() {
            let eq = EqualSid(sid, ti_sid) != 0;
            LocalFree(ti_sid as _);
            if eq {
                return true;
            }
        }
    }
    false
}

pub fn verify_admin_protected_path(path: &Path) -> Result<(), String> {
    let canon = crate::fs_paths::final_path_no_follow(path)?;
    for anc in canon.ancestors() {
        if anc.to_string_lossy().len() <= 3 {
            break;
        }
        if crate::fs_paths::is_reparse(anc) {
            return Err("Refusing symlink/junction in System Boot Task path".into());
        }
    }
    let path_w = wide(&canon.to_string_lossy());
    unsafe {
        let (mut owner, mut dacl, mut psd): (PSID, *mut ACL, PSECURITY_DESCRIPTOR) =
            (null_mut(), null_mut(), null_mut());
        let rc = GetNamedSecurityInfoW(
            path_w.as_ptr(),
            SE_FILE_OBJECT,
            OWNER_SECURITY_INFORMATION | DACL_SECURITY_INFORMATION,
            &mut owner,
            null_mut(),
            &mut dacl,
            null_mut(),
            &mut psd,
        );
        if rc != ERROR_SUCCESS || psd.is_null() {
            return Err(format!("Cannot inspect ACL on {} (Win32 {})", canon.display(), rc));
        }
        let res = (|| -> Result<(), String> {
            if !is_trusted_admin_sid(owner) || dacl.is_null() {
                return Err("System Boot Task requires Admin/SYSTEM-owned paths (Program Files / ProgramData)".into());
            }
            let mut info = ACL_SIZE_INFORMATION::default();
            if GetAclInformation(
                dacl,
                &mut info as *mut _ as *mut _,
                std::mem::size_of::<ACL_SIZE_INFORMATION>() as u32,
                AclSizeInformation,
            ) == 0
            {
                return Err("Failed to read DACL".into());
            }
            const WRITE_BITS: u32 = 0x4000_0000 | 0x1000_0000 | 0x000D_0156;
            for i in 0..info.AceCount {
                let mut ace_ptr = null_mut();
                if GetAce(dacl, i, &mut ace_ptr) == 0 || ace_ptr.is_null() {
                    return Err("Failed to inspect ACE".into());
                }
                let hdr = &*(ace_ptr as *const windows_sys::Win32::Security::ACE_HEADER);
                if (hdr.AceFlags & 0x08) != 0 {
                    continue; // INHERIT_ONLY_ACE does not apply to this object itself
                }
                if hdr.AceType == 0 {
                    let ace = &*(ace_ptr as *const ACCESS_ALLOWED_ACE);
                    if (ace.Mask & WRITE_BITS) != 0
                        && !is_trusted_admin_sid(&ace.SidStart as *const u32 as PSID)
                    {
                        return Err("System Boot Task blocked: path is writable by non-administrators".into());
                    }
                } else if hdr.AceType != 1 {
                    return Err("System Boot Task blocked: unsupported ACL entry".into());
                }
            }
            Ok(())
        })();
        LocalFree(psd as _);
        res
    }
}

pub fn verify_boot_task_paths(exe: &Path, config_dir: &Path) -> Result<(), String> {
    let parent = exe.parent().ok_or_else(|| "Invalid executable parent".to_string())?;
    verify_admin_protected_path(exe)?;
    verify_admin_protected_path(parent)?;
    verify_admin_protected_path(config_dir)?;
    Ok(())
}

fn install_boot_task_xml(config_dir: &Path) -> Result<(), String> {
    let dir_str = validate_safe_dir_arg(config_dir)?;
    let exe = std::env::current_exe().map_err(|e| format!("current_exe: {}", e))?;
    let exe_str = validate_safe_dir_arg(&exe)?;
    verify_boot_task_paths(&exe, config_dir)?;
    let exe_esc = xml_escape(&exe_str);
    let dir_esc = xml_escape(&dir_str);
    let user_home = crate::config::resolve_user_home();
    let valid_uh = if !crate::config::is_systemprofile_path(&user_home)
        && user_home.is_dir()
        && user_home.to_string_lossy().len() > 3
    {
        validate_safe_dir_arg(&user_home).ok()
    } else {
        None
    };
    let (task_args, work_dir) = if let Some(ref uh_str) = valid_uh {
        let uh_esc = xml_escape(uh_str);
        (format!("--tray --config-dir \"{}\" --user-home \"{}\"", dir_esc, uh_esc), uh_esc)
    } else {
        let fb = crate::config::resolve_default_drive_root();
        (format!("--tray --config-dir \"{}\"", dir_esc), xml_escape(&fb.to_string_lossy()))
    };
    let xml = format!(
        concat!(
            "<?xml version=\"1.0\" encoding=\"UTF-16\"?>\r\n",
            "<Task version=\"1.2\" xmlns=\"http://schemas.microsoft.com/windows/2004/02/mit/task\">\r\n",
            "  <RegistrationInfo><Description>CmdLink Host System Boot Service</Description></RegistrationInfo>\r\n",
            "  <Triggers><BootTrigger><Enabled>true</Enabled></BootTrigger><LogonTrigger><Enabled>true</Enabled></LogonTrigger></Triggers>\r\n",
            "  <Principals><Principal id=\"Author\"><UserId>S-1-5-18</UserId><RunLevel>HighestAvailable</RunLevel></Principal></Principals>\r\n",
            "  <Settings><MultipleInstancesPolicy>IgnoreNew</MultipleInstancesPolicy><DisallowStartIfOnBatteries>false</DisallowStartIfOnBatteries>",
            "<StopIfGoingOnBatteries>false</StopIfGoingOnBatteries><AllowHardTerminate>true</AllowHardTerminate><StartWhenAvailable>true</StartWhenAvailable>",
            "<RunOnlyIfNetworkAvailable>false</RunOnlyIfNetworkAvailable><IdleSettings><StopOnIdleEnd>false</StopOnIdleEnd><RestartOnIdle>false</RestartOnIdle></IdleSettings>",
            "<AllowStartOnDemand>true</AllowStartOnDemand><Enabled>true</Enabled><Hidden>false</Hidden><RunOnlyIfIdle>false</RunOnlyIfIdle><WakeToRun>false</WakeToRun>",
            "<ExecutionTimeLimit>PT0S</ExecutionTimeLimit><Priority>7</Priority></Settings>\r\n",
            "  <Actions Context=\"Author\"><Exec><Command>{}</Command><Arguments>{}</Arguments><WorkingDirectory>{}</WorkingDirectory></Exec></Actions>\r\n",
            "</Task>\r\n"
        ),
        exe_esc, task_args, work_dir
    );

    let mut utf16_bytes = Vec::with_capacity(2 + xml.len() * 2);
    utf16_bytes.extend_from_slice(&[0xFF, 0xFE]); // UTF-16LE BOM required by schtasks /XML
    for u in xml.encode_utf16() {
        utf16_bytes.extend_from_slice(&u.to_le_bytes());
    }

    let admin_dir = ensure_admin_programdata_dir(None)?;
    let task_xml = admin_dir.join(format!("cmdlink_task_{}.xml", std::process::id()));
    let _ = fs::remove_file(&task_xml);
    {
        let mut f = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&task_xml)
            .map_err(|e| format!("create task xml: {}", e))?;
        f.write_all(&utf16_bytes)
            .map_err(|e| format!("write xml: {}", e))?;
    }
    let out = Command::new("schtasks.exe")
        .args(["/Create", "/TN", BOOT_TASK_NAME, "/XML"]).arg(&task_xml).arg("/F")
        .creation_flags(CREATE_NO_WINDOW).output();
    let _ = fs::remove_file(&task_xml);
    let out = out.map_err(|e| format!("schtasks create failed: {}", e))?;
    if !out.status.success() {
        return Err(format!("schtasks /Create failed: {}", String::from_utf8_lossy(&out.stderr).trim()));
    }
    let _ = uninstall_autostart();
    let _ = crate::win_service::ensure_software_sas_generation();
    invalidate_boot_task_cache();
    Ok(())
}

fn remove_boot_task_impl() -> Result<(), String> {
    let _ = Command::new("schtasks.exe")
        .args(["/Delete", "/TN", BOOT_TASK_NAME, "/F"])
        .stdout(Stdio::null()).stderr(Stdio::null()).creation_flags(CREATE_NO_WINDOW).status();
    invalidate_boot_task_cache();
    if is_boot_task_installed() { return Err("Failed to remove CmdLinkHostBoot task".to_string()); }
    Ok(())
}

fn start_tailscale_service() -> Result<(), String> {
    let ts = find_tailscale_exe_trusted()
        .ok_or_else(|| "Tailscale is not installed in Program Files".to_string())?;
    verify_tailscale_authenticode(&ts)?;
    let _ = Command::new("sc.exe").args(["config", "Tailscale", "start=", "auto"])
        .stdout(Stdio::null()).stderr(Stdio::null()).creation_flags(CREATE_NO_WINDOW).status();
    let _ = Command::new("sc.exe").args(["start", "Tailscale"])
        .stdout(Stdio::null()).stderr(Stdio::null()).creation_flags(CREATE_NO_WINDOW).status();
    for _ in 0..8 {
        std::thread::sleep(std::time::Duration::from_millis(500));
        if probe_tailscale_status_fresh().status != "stopped" { break; }
    }
    let _ = Command::new(ts).args(["up", "--accept-routes=true", "--timeout=8s"])
        .stdout(Stdio::null()).stderr(Stdio::null()).creation_flags(CREATE_NO_WINDOW).status();
    invalidate_tailscale_cache();
    Ok(())
}

fn enable_tailscale_unattended() -> Result<(), String> {
    let ts = find_tailscale_exe_trusted()
        .ok_or_else(|| "Tailscale is not installed in Program Files".to_string())?;
    verify_tailscale_authenticode(&ts)?;
    let st = Command::new(&ts).args(["set", "--unattended"])
        .stdout(Stdio::null()).stderr(Stdio::null()).creation_flags(CREATE_NO_WINDOW).status()
        .map_err(|e| format!("tailscale set failed: {}", e))?;
    invalidate_tailscale_cache();
    if st.success() { return Ok(()); }
    let st2 = Command::new(&ts).args(["up", "--unattended", "--timeout=8s"])
        .stdout(Stdio::null()).stderr(Stdio::null()).creation_flags(CREATE_NO_WINDOW).status()
        .map_err(|e| format!("tailscale up --unattended failed: {}", e))?;
    invalidate_tailscale_cache();
    if st2.success() { Ok(()) } else { Err("Failed to enable Tailscale unattended mode".to_string()) }
}
