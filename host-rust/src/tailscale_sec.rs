use crate::autostart::wide;
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::os::windows::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::ptr::{null, null_mut};
use windows_sys::Win32::Foundation::{
    CloseHandle, GetLastError, LocalFree, ERROR_ALREADY_EXISTS, ERROR_INSUFFICIENT_BUFFER,
    ERROR_SUCCESS, INVALID_HANDLE_VALUE,
};
use windows_sys::Win32::Networking::WinHttp::{
    WinHttpCloseHandle, WinHttpConnect, WinHttpOpen, WinHttpOpenRequest, WinHttpQueryHeaders,
    WinHttpReadData, WinHttpReceiveResponse, WinHttpSendRequest, WinHttpSetOption,
    WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY, WINHTTP_FLAG_SECURE, WINHTTP_OPTION_REDIRECT_POLICY,
    WINHTTP_OPTION_REDIRECT_POLICY_NEVER, WINHTTP_QUERY_CONTENT_LENGTH,
    WINHTTP_QUERY_FLAG_NUMBER, WINHTTP_QUERY_LOCATION, WINHTTP_QUERY_STATUS_CODE,
};
use windows_sys::Win32::Security::Authorization::{
    ConvertStringSecurityDescriptorToSecurityDescriptorW, SetSecurityInfo, SDDL_REVISION_1,
    SE_FILE_OBJECT,
};
use windows_sys::Win32::Security::Cryptography::{
    CertGetNameStringW, CERT_NAME_SIMPLE_DISPLAY_TYPE,
};
use windows_sys::Win32::Security::WinTrust::{
    WinVerifyTrust, WTHelperGetProvCertFromChain, WTHelperGetProvSignerFromChain,
    WTHelperProvDataFromStateData, WINTRUST_ACTION_GENERIC_VERIFY_V2, WINTRUST_DATA,
    WINTRUST_DATA_0, WINTRUST_FILE_INFO, WTD_CHOICE_FILE, WTD_REVOKE_WHOLECHAIN,
    WTD_STATEACTION_CLOSE, WTD_STATEACTION_VERIFY, WTD_UI_NONE,
};
use windows_sys::Win32::Security::{
    GetSecurityDescriptorDacl, GetSecurityDescriptorOwner, ACL, DACL_SECURITY_INFORMATION,
    OWNER_SECURITY_INFORMATION, PROTECTED_DACL_SECURITY_INFORMATION, PSECURITY_DESCRIPTOR, PSID,
    SECURITY_ATTRIBUTES,
};
use windows_sys::Win32::Storage::FileSystem::{
    CreateDirectoryW, CreateFileW, GetFileAttributesW, FILE_ATTRIBUTE_DIRECTORY,
    FILE_ATTRIBUTE_REPARSE_POINT, FILE_FLAG_BACKUP_SEMANTICS, FILE_FLAG_OPEN_REPARSE_POINT,
    FILE_READ_ATTRIBUTES, FILE_SHARE_DELETE, FILE_SHARE_READ, FILE_SHARE_WRITE,
    INVALID_FILE_ATTRIBUTES, OPEN_EXISTING, READ_CONTROL, WRITE_DAC, WRITE_OWNER,
};
use windows_sys::Win32::UI::Shell::{
    SHGetFolderPathW, CSIDL_COMMON_APPDATA, CSIDL_PROGRAM_FILES, CSIDL_PROGRAM_FILESX86,
};

const MAX_INSTALLER_BYTES: u64 = 256 * 1024 * 1024;

fn get_shell_folder(csidl: u32) -> Option<PathBuf> {
    let mut buf = [0u16; 260];
    unsafe {
        if SHGetFolderPathW(null_mut(), csidl as i32, null_mut(), 0, buf.as_mut_ptr()) == 0 {
            let len = buf.iter().position(|&c| c == 0).unwrap_or(0);
            if len > 0 {
                return Some(PathBuf::from(String::from_utf16_lossy(&buf[..len])));
            }
        }
    }
    None
}

fn is_reparse_file(path: &Path) -> bool {
    fs::symlink_metadata(path)
        .map(|m| (m.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT) != 0)
        .unwrap_or(true)
}

/// Resolves `%ProgramFiles%` / `%ProgramFiles(x86)%` safely via Shell API (never `%LOCALAPPDATA%` or `%PATH%`).
pub fn find_tailscale_exe_trusted() -> Option<PathBuf> {
    let candidates = [
        get_shell_folder(CSIDL_PROGRAM_FILES)
            .unwrap_or_else(|| PathBuf::from(r"C:\Program Files"))
            .join("Tailscale")
            .join("tailscale.exe"),
        get_shell_folder(CSIDL_PROGRAM_FILESX86)
            .unwrap_or_else(|| PathBuf::from(r"C:\Program Files (x86)"))
            .join("Tailscale")
            .join("tailscale.exe"),
    ];
    for p in candidates {
        if p.is_file() && !is_reparse_file(&p) {
            return Some(p);
        }
    }
    None
}

unsafe fn create_or_lock_admin_dir(dir: &Path, sd: PSECURITY_DESCRIPTOR) -> Result<(), String> {
    let dir_w = wide(&dir.to_string_lossy());
    let sa = SECURITY_ATTRIBUTES {
        nLength: std::mem::size_of::<SECURITY_ATTRIBUTES>() as u32,
        lpSecurityDescriptor: sd,
        bInheritHandle: 0,
    };
    if CreateDirectoryW(dir_w.as_ptr(), &sa) == 0 {
        let err = GetLastError();
        if err != ERROR_ALREADY_EXISTS {
            return Err(format!("CreateDirectoryW({}) failed: {}", dir.display(), err));
        }
    }
    let attrs = GetFileAttributesW(dir_w.as_ptr());
    if attrs == INVALID_FILE_ATTRIBUTES
        || (attrs & FILE_ATTRIBUTE_REPARSE_POINT) != 0
        || (attrs & FILE_ATTRIBUTE_DIRECTORY) == 0
    {
        return Err(format!("Refusing unsafe ProgramData path: {}", dir.display()));
    }
    let h = CreateFileW(
        dir_w.as_ptr(),
        READ_CONTROL | WRITE_OWNER | WRITE_DAC | FILE_READ_ATTRIBUTES,
        FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE,
        null(),
        OPEN_EXISTING,
        FILE_FLAG_OPEN_REPARSE_POINT | FILE_FLAG_BACKUP_SEMANTICS,
        null_mut(),
    );
    if h == INVALID_HANDLE_VALUE || h.is_null() {
        return Err(format!("Open admin dir {} failed: {}", dir.display(), GetLastError()));
    }
    let mut owner: PSID = null_mut();
    let mut owner_def = 0;
    let mut dacl: *mut ACL = null_mut();
    let mut dacl_present = 0;
    let mut dacl_def = 0;
    let ok_sd = GetSecurityDescriptorOwner(sd, &mut owner, &mut owner_def) != 0
        && GetSecurityDescriptorDacl(sd, &mut dacl_present, &mut dacl, &mut dacl_def) != 0
        && dacl_present != 0;
    let rc = if ok_sd {
        SetSecurityInfo(
            h,
            SE_FILE_OBJECT,
            OWNER_SECURITY_INFORMATION
                | DACL_SECURITY_INFORMATION
                | PROTECTED_DACL_SECURITY_INFORMATION,
            owner,
            null_mut(),
            dacl,
            null_mut(),
        )
    } else {
        1
    };
    CloseHandle(h);
    if rc != ERROR_SUCCESS {
        return Err(format!("Failed to lock ACL on {}: {}", dir.display(), rc));
    }
    Ok(())
}

/// Ensures an Admin-owned `%ProgramData%\CmdLink` (and optional subdir) with protected ACL.
pub fn ensure_admin_programdata_dir(subdir: Option<&str>) -> Result<PathBuf, String> {
    let base = get_shell_folder(CSIDL_COMMON_APPDATA)
        .ok_or_else(|| "Failed to resolve ProgramData folder".to_string())?;
    let cmdlink_dir = base.join("CmdLink");
    let sddl = wide("O:BAD:P(A;OICI;GA;;;SY)(A;OICI;GA;;;BA)");
    unsafe {
        let mut sd: PSECURITY_DESCRIPTOR = null_mut();
        if ConvertStringSecurityDescriptorToSecurityDescriptorW(
            sddl.as_ptr(),
            SDDL_REVISION_1,
            &mut sd,
            null_mut(),
        ) == 0
            || sd.is_null()
        {
            return Err("Failed to construct Admin security descriptor".into());
        }
        let res = (|| -> Result<PathBuf, String> {
            create_or_lock_admin_dir(&cmdlink_dir, sd)?;
            if let Some(sub) = subdir {
                let target = cmdlink_dir.join(sub);
                create_or_lock_admin_dir(&target, sd)?;
                Ok(target)
            } else {
                Ok(cmdlink_dir)
            }
        })();
        LocalFree(sd as _);
        res
    }
}

pub fn verify_tailscale_authenticode(path: &Path) -> Result<(), String> {
    if is_reparse_file(path) {
        return Err("Refusing symlink/reparse Tailscale binary".into());
    }
    let path_w = wide(&path.to_string_lossy());
    let mut fi = WINTRUST_FILE_INFO {
        cbStruct: std::mem::size_of::<WINTRUST_FILE_INFO>() as u32,
        pcwszFilePath: path_w.as_ptr(),
        hFile: null_mut(),
        pgKnownSubject: null_mut(),
    };
    let mut guid = WINTRUST_ACTION_GENERIC_VERIFY_V2;
    let mut wtd = WINTRUST_DATA {
        cbStruct: std::mem::size_of::<WINTRUST_DATA>() as u32,
        dwUIChoice: WTD_UI_NONE,
        fdwRevocationChecks: WTD_REVOKE_WHOLECHAIN,
        dwUnionChoice: WTD_CHOICE_FILE,
        Anonymous: WINTRUST_DATA_0 { pFile: &mut fi },
        dwStateAction: WTD_STATEACTION_VERIFY,
        ..Default::default()
    };
    unsafe {
        let rc = WinVerifyTrust(INVALID_HANDLE_VALUE, &mut guid, &mut wtd as *mut _ as *mut _);
        let mut signer_ok = false;
        if rc == 0 {
            let prov = WTHelperProvDataFromStateData(wtd.hWVTStateData);
            let sgnr = if !prov.is_null() {
                WTHelperGetProvSignerFromChain(prov, 0, 0, 0)
            } else {
                null_mut()
            };
            let cert = if !sgnr.is_null() {
                WTHelperGetProvCertFromChain(sgnr, 0)
            } else {
                null_mut()
            };
            if !cert.is_null() && !(*cert).pCert.is_null() {
                let mut nb = [0u16; 256];
                let n = CertGetNameStringW(
                    (*cert).pCert,
                    CERT_NAME_SIMPLE_DISPLAY_TYPE,
                    0,
                    null(),
                    nb.as_mut_ptr(),
                    nb.len() as u32,
                );
                if n > 1 {
                    let signer = String::from_utf16_lossy(&nb[..(n - 1) as usize]);
                    if signer.trim().eq_ignore_ascii_case("tailscale inc.") {
                        signer_ok = true;
                    }
                }
            }
        }
        wtd.dwStateAction = WTD_STATEACTION_CLOSE;
        WinVerifyTrust(INVALID_HANDLE_VALUE, &mut guid, &mut wtd as *mut _ as *mut _);
        if rc != 0 {
            return Err(format!("Authenticode verification failed (0x{:08x})", rc));
        }
        if !signer_ok {
            return Err("Binary is not signed by Tailscale Inc.".into());
        }
    }
    Ok(())
}

fn is_allowed_tailscale_host(host: &str) -> bool {
    if host.is_empty() || host.contains('@') || host.contains(':') || host.contains("..") {
        return false;
    }
    if !host
        .bytes()
        .all(|b| b.is_ascii_alphanumeric() || b == b'.' || b == b'-')
    {
        return false;
    }
    let lower = host.to_ascii_lowercase();
    lower == "pkgs.tailscale.com" || lower.ends_with(".tailscale.com")
}

fn parse_https_redirect(current_host: &str, location: &str) -> Result<(String, String), String> {
    let loc = location.trim();
    if loc.starts_with('/') {
        return Ok((current_host.to_string(), loc.to_string()));
    }
    let rest = loc
        .strip_prefix("https://")
        .ok_or_else(|| "Blocked non-HTTPS redirect".to_string())?;
    let split_idx = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    let host_raw = &rest[..split_idx];
    let host = host_raw.strip_suffix(":443").unwrap_or(host_raw);
    if !is_allowed_tailscale_host(host) {
        return Err(format!("Blocked redirect to untrusted host: {}", host));
    }
    let path_part = &rest[split_idx..];
    let path = if path_part.is_empty() {
        "/".to_string()
    } else if path_part.starts_with('/') {
        path_part.to_string()
    } else {
        format!("/{}", path_part)
    };
    Ok((host.to_string(), path))
}

unsafe fn query_location_header(h_req: *mut core::ffi::c_void) -> Option<String> {
    let mut byte_len: u32 = 0;
    WinHttpQueryHeaders(h_req, WINHTTP_QUERY_LOCATION, null(), null_mut(), &mut byte_len, null_mut());
    if GetLastError() != ERROR_INSUFFICIENT_BUFFER || byte_len == 0 || byte_len > 16384 {
        return None;
    }
    let mut buf = vec![0u16; (byte_len as usize / 2) + 1];
    if WinHttpQueryHeaders(
        h_req,
        WINHTTP_QUERY_LOCATION,
        null(),
        buf.as_mut_ptr() as *mut _,
        &mut byte_len,
        null_mut(),
    ) == 0
    {
        return None;
    }
    let u16_len = (byte_len as usize / 2).min(buf.len());
    let s = String::from_utf16_lossy(&buf[..u16_len]);
    Some(s.trim_end_matches('\0').trim().to_string())
}

pub fn download_tailscale_winhttp(dest: &Path, notify: &dyn Fn()) -> Result<(), String> {
    unsafe {
        let h_sess = WinHttpOpen(
            wide("CmdLink/1.0").as_ptr(),
            WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY,
            null(),
            null(),
            0,
        );
        if h_sess.is_null() {
            return Err("WinHttpOpen failed".into());
        }

        let mut host = "pkgs.tailscale.com".to_string();
        let mut req_path = "/stable/tailscale-setup-latest-amd64.exe".to_string();
        let mut result: Result<(), String> = Err("Too many redirects".into());

        for _hop in 0..=5 {
            if !is_allowed_tailscale_host(&host) {
                result = Err(format!("Untrusted Tailscale download host: {}", host));
                break;
            }
            let h_conn = WinHttpConnect(h_sess, wide(&host).as_ptr(), 443, 0);
            if h_conn.is_null() {
                result = Err("WinHttpConnect failed".into());
                break;
            }
            let h_req = WinHttpOpenRequest(
                h_conn,
                wide("GET").as_ptr(),
                wide(&req_path).as_ptr(),
                null(),
                null(),
                null(),
                WINHTTP_FLAG_SECURE,
            );
            if h_req.is_null() {
                WinHttpCloseHandle(h_conn);
                result = Err("WinHttpOpenRequest failed".into());
                break;
            }
            let redir = WINHTTP_OPTION_REDIRECT_POLICY_NEVER;
            WinHttpSetOption(
                h_req,
                WINHTTP_OPTION_REDIRECT_POLICY,
                &redir as *const u32 as *const _,
                4,
            );

            let ok = WinHttpSendRequest(h_req, null(), 0, null(), 0, 0, 0) != 0
                && WinHttpReceiveResponse(h_req, null_mut()) != 0;
            let mut status_code: u32 = 0;
            let mut sc_len = 4u32;
            if ok {
                WinHttpQueryHeaders(
                    h_req,
                    WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
                    null(),
                    &mut status_code as *mut u32 as *mut _,
                    &mut sc_len,
                    null_mut(),
                );
            }
            if !ok {
                WinHttpCloseHandle(h_req);
                WinHttpCloseHandle(h_conn);
                result = Err("HTTPS connect to Tailscale download server failed".into());
                break;
            }
            if matches!(status_code, 301 | 302 | 303 | 307 | 308) {
                let loc = query_location_header(h_req);
                WinHttpCloseHandle(h_req);
                WinHttpCloseHandle(h_conn);
                let Some(loc_str) = loc else {
                    result = Err("Missing redirect Location header".into());
                    break;
                };
                match parse_https_redirect(&host, &loc_str) {
                    Ok((nh, np)) => {
                        host = nh;
                        req_path = np;
                        continue;
                    }
                    Err(e) => {
                        result = Err(e);
                        break;
                    }
                }
            }
            if status_code != 200 {
                WinHttpCloseHandle(h_req);
                WinHttpCloseHandle(h_conn);
                result = Err(format!("Download returned HTTP {}", status_code));
                break;
            }

            result = stream_response_to_file(h_req, dest, notify);
            WinHttpCloseHandle(h_req);
            WinHttpCloseHandle(h_conn);
            break;
        }
        WinHttpCloseHandle(h_sess);
        result
    }
}

unsafe fn stream_response_to_file(
    h_req: *mut core::ffi::c_void,
    dest: &Path,
    notify: &dyn Fn(),
) -> Result<(), String> {
    let mut total_len: u32 = 0;
    let mut cl_len = 4u32;
    let _ = WinHttpQueryHeaders(
        h_req,
        WINHTTP_QUERY_CONTENT_LENGTH | WINHTTP_QUERY_FLAG_NUMBER,
        null(),
        &mut total_len as *mut u32 as *mut _,
        &mut cl_len,
        null_mut(),
    );
    let _ = fs::remove_file(dest);
    let mut file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(dest)
        .map_err(|e| format!("create installer: {}", e))?;
    let mut buf = [0u8; 32768];
    let (mut downloaded, mut last_pct) = (0u64, 2u8);
    loop {
        let mut read_n: u32 = 0;
        if WinHttpReadData(h_req, buf.as_mut_ptr() as *mut _, buf.len() as u32, &mut read_n) == 0 {
            return Err("WinHttpReadData failed".into());
        }
        if read_n == 0 {
            break;
        }
        downloaded += read_n as u64;
        if downloaded > MAX_INSTALLER_BYTES {
            return Err("Installer exceeded maximum allowed size".into());
        }
        file.write_all(&buf[..read_n as usize])
            .map_err(|e| format!("write installer: {}", e))?;
        if total_len > 0 {
            let pct = ((downloaded * 83) / total_len as u64).min(85) as u8 + 2;
            if pct >= last_pct + 4 {
                last_pct = pct;
                let _ = pct;
                notify();
            }
        }
    }
    if downloaded < 1_000_000 {
        return Err("Downloaded installer is too small".into());
    }
    Ok(())
}
