use crate::autostart::wide;
use crate::tailscale_sec::ensure_admin_programdata_dir;
use base64::Engine;
use sha2::{Digest, Sha256};
use std::ffi::c_void;
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::mem::size_of;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::ptr::{null, null_mut};
use std::thread;
use std::time::{Duration, Instant};
use windows_sys::Win32::Devices::DeviceAndDriverInstallation::{
    SetupDiCallClassInstaller, SetupDiCreateDeviceInfoList, SetupDiCreateDeviceInfoW,
    SetupDiDestroyDeviceInfoList, SetupDiEnumDeviceInfo, SetupDiGetClassDevsW,
    SetupDiGetDeviceRegistryPropertyW, SetupDiSetDeviceRegistryPropertyW, SetupUninstallOEMInfW,
    UpdateDriverForPlugAndPlayDevicesW, DICD_GENERATE_ID, DIF_REGISTERDEVICE, DIF_REMOVE,
    GUID_DEVCLASS_DISPLAY, HDEVINFO, INSTALLFLAG_FORCE, SPDRP_HARDWAREID, SP_DEVINFO_DATA,
    SUOI_FORCEDELETE,
};
use windows_sys::Win32::Foundation::{GetLastError, ERROR_INSUFFICIENT_BUFFER};
use windows_sys::Win32::Networking::WinHttp::{
    WinHttpCloseHandle, WinHttpConnect, WinHttpOpen, WinHttpOpenRequest, WinHttpQueryHeaders,
    WinHttpReadData, WinHttpReceiveResponse, WinHttpSendRequest, WinHttpSetOption,
    WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY, WINHTTP_FLAG_SECURE, WINHTTP_OPTION_REDIRECT_POLICY,
    WINHTTP_OPTION_REDIRECT_POLICY_NEVER, WINHTTP_QUERY_FLAG_NUMBER, WINHTTP_QUERY_LOCATION,
    WINHTTP_QUERY_STATUS_CODE,
};
use windows_sys::Win32::Security::Cryptography::{
    CertAddEncodedCertificateToStore, CertCloseStore, CertCreateCertificateContext,
    CertDeleteCertificateFromStore, CertFindCertificateInStore, CertFreeCertificateContext,
    CertOpenStore, CERT_FIND_EXISTING, CERT_STORE_ADD_REPLACE_EXISTING, CERT_STORE_PROV_SYSTEM_W,
    CERT_SYSTEM_STORE_LOCAL_MACHINE, X509_ASN_ENCODING,
};
use windows_sys::Win32::System::SystemInformation::GetWindowsDirectoryW;
use windows_sys::Win32::System::Threading::CREATE_NO_WINDOW;

const SUDOVDA_HWID: &str = "root\\sudomaker\\sudovda";
const MAX_DRIVER_FILE_BYTES: usize = 8 * 1024 * 1024;

struct DriverAsset {
    name: &'static str, sha256: &'static str, primary_url: &'static str, mirror_url: &'static str,
}

const SUDOVDA_ASSETS: [DriverAsset; 4] = [
    DriverAsset {
        name: "SudoVDA.inf",
        sha256: "ad69ac682756f0cf339b081fac7e6e8159fdf2ca01ca69df8945c7246c286925",
        primary_url: "https://raw.githubusercontent.com/ClassicOldSong/Apollo/master/src_assets/windows/drivers/sudovda/SudoVDA.inf",
        mirror_url: "https://raw.githubusercontent.com/Zayrick/sunshine-vdisplay/master/drivers/sudovda/SudoVDA.inf",
    },
    DriverAsset {
        name: "sudovda.cat",
        sha256: "2f9189de5604bec9d86f51640cc540639e394d9ad0f8e689129375e95f2d22f8",
        primary_url: "https://raw.githubusercontent.com/ClassicOldSong/Apollo/master/src_assets/windows/drivers/sudovda/sudovda.cat",
        mirror_url: "https://raw.githubusercontent.com/Zayrick/sunshine-vdisplay/master/drivers/sudovda/sudovda.cat",
    },
    DriverAsset {
        name: "sudovda.cer",
        sha256: "6accdcd519f6179d967db4eaa20ecf25a732ba30e87f4cffebc768b2c13c9007",
        primary_url: "https://raw.githubusercontent.com/ClassicOldSong/Apollo/master/src_assets/windows/drivers/sudovda/sudovda.cer",
        mirror_url: "https://raw.githubusercontent.com/Zayrick/sunshine-vdisplay/master/drivers/sudovda/sudovda.cer",
    },
    DriverAsset {
        name: "SudoVDA.dll",
        sha256: "47ee263cb5de9382c6630a2d7f3dafec4a49419f953beec869ca5dd0c460ff63",
        primary_url: "https://raw.githubusercontent.com/Zayrick/sunshine-vdisplay/master/drivers/sudovda/SudoVDA.dll",
        mirror_url: "https://raw.githubusercontent.com/mihaicristianfarcas/helio/main/vendor/sudovda/SudoVDA.dll",
    },
];

pub fn install_sudovda_elevated() -> Result<(), String> {
    let vdd_dir = ensure_admin_programdata_dir(Some("vdd"))?;
    ensure_driver_assets(&vdd_dir)?;
    let cer_bytes = fs::read(vdd_dir.join("sudovda.cer")).map_err(|e| format!("Read sudovda.cer: {}", e))?;
    let der = normalize_cert_der(&cer_bytes)?;
    import_cert_to_store("Root", &der)?;
    import_cert_to_store("TrustedPublisher", &der)?;
    let created_new = if has_sudovda_device_node() {
        false
    } else {
        create_sudovda_device_node()?;
        true
    };

    let inf_str = vdd_dir.join("SudoVDA.inf").to_string_lossy().to_string();
    let _ = Command::new("pnputil.exe").args(["/add-driver", &inf_str])
        .stdout(Stdio::null()).stderr(Stdio::null()).creation_flags(CREATE_NO_WINDOW).status();
    let mut reboot_req = 0i32;
    let ok = unsafe {
        UpdateDriverForPlugAndPlayDevicesW(
            null_mut(), wide(SUDOVDA_HWID).as_ptr(), wide(&inf_str).as_ptr(), INSTALLFLAG_FORCE, &mut reboot_req,
        ) != 0
    };
    if !ok {
        let err = unsafe { GetLastError() };
        if created_new { remove_sudovda_device_nodes(); }
        return Err(format!("Driver install failed (Win32 {})", err));
    }
    let deadline = Instant::now() + Duration::from_secs(8);
    while Instant::now() < deadline {
        if crate::rd_vdd::is_vdd_installed() { return Ok(()); }
        thread::sleep(Duration::from_millis(250));
    }
    if reboot_req != 0 { return Err("Virtual Display installed; Windows reboot required".into()); }
    Err("SudoVDA installed but interface did not start".into())
}

pub fn uninstall_sudovda_elevated() -> Result<(), String> {
    remove_sudovda_device_nodes();
    remove_sudovda_oem_infs();
    if let Ok(vdd_dir) = ensure_admin_programdata_dir(Some("vdd")) {
        if let Ok(cer_bytes) = fs::read(vdd_dir.join("sudovda.cer")) {
            if let Ok(der) = normalize_cert_der(&cer_bytes) {
                remove_cert_from_store("Root", &der);
                remove_cert_from_store("TrustedPublisher", &der);
            }
        }
        let _ = fs::remove_dir_all(&vdd_dir);
    }
    Ok(())
}

fn ensure_driver_assets(vdd_dir: &Path) -> Result<(), String> {
    for asset in &SUDOVDA_ASSETS {
        let dest = vdd_dir.join(asset.name);
        if fs::read(&dest).map(|b| sha256_matches(&b, asset.sha256)).unwrap_or(false) { continue; }
        let bytes = download_github_winhttp(asset.primary_url)
            .or_else(|e1| download_github_winhttp(asset.mirror_url).map_err(|e2| format!("Download failed: {} / {}", e1, e2)))?;
        if !sha256_matches(&bytes, asset.sha256) {
            return Err(format!("SHA-256 verification failed for {}", asset.name));
        }
        let tmp = vdd_dir.join(format!("{}.part", asset.name));
        let _ = fs::remove_file(&tmp);
        let mut f = OpenOptions::new().write(true).create_new(true).open(&tmp)
            .map_err(|e| format!("Write {}: {}", asset.name, e))?;
        f.write_all(&bytes).map_err(|e| format!("Write {}: {}", asset.name, e))?;
        drop(f);
        let _ = fs::remove_file(&dest);
        fs::rename(&tmp, &dest).map_err(|e| format!("Save {}: {}", asset.name, e))?;
    }
    Ok(())
}

fn sha256_matches(bytes: &[u8], expected_hex: &str) -> bool {
    let mut got = String::with_capacity(64);
    for b in Sha256::digest(bytes) {
        use std::fmt::Write as _;
        let _ = write!(got, "{:02x}", b);
    }
    got.eq_ignore_ascii_case(expected_hex)
}

fn is_allowed_host(host: &str) -> bool {
    matches!(
        host.to_ascii_lowercase().as_str(),
        "raw.githubusercontent.com" | "github.com" | "objects.githubusercontent.com" | "release-assets.githubusercontent.com"
    )
}

fn parse_https_url(url: &str) -> Result<(String, String), String> {
    let rest = url.trim().strip_prefix("https://").ok_or("Non-HTTPS URL blocked")?;
    let idx = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    let host = rest[..idx].strip_suffix(":443").unwrap_or(&rest[..idx]);
    if !is_allowed_host(host) { return Err(format!("Untrusted download host: {}", host)); }
    let p = &rest[idx..];
    Ok((host.into(), if p.is_empty() { "/".into() } else if p.starts_with('/') { p.into() } else { format!("/{}", p) }))
}

fn download_github_winhttp(url: &str) -> Result<Vec<u8>, String> {
    let (mut host, mut req_path) = parse_https_url(url)?;
    unsafe {
        let sess = WinHttpOpen(wide("CmdLink/1.0").as_ptr(), WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY, null(), null(), 0);
        if sess.is_null() { return Err("WinHttpOpen failed".into()); }
        let mut res: Result<Vec<u8>, String> = Err("Too many redirects".into());
        for _ in 0..=4 {
            let conn = WinHttpConnect(sess, wide(&host).as_ptr(), 443, 0);
            if conn.is_null() { res = Err("WinHttpConnect failed".into()); break; }
            let req = WinHttpOpenRequest(conn, wide("GET").as_ptr(), wide(&req_path).as_ptr(), null(), null(), null(), WINHTTP_FLAG_SECURE);
            if req.is_null() { WinHttpCloseHandle(conn); res = Err("WinHttpOpenRequest failed".into()); break; }
            let redir = WINHTTP_OPTION_REDIRECT_POLICY_NEVER;
            WinHttpSetOption(req, WINHTTP_OPTION_REDIRECT_POLICY, &redir as *const u32 as *const _, 4);
            let ok = WinHttpSendRequest(req, null(), 0, null(), 0, 0, 0) != 0 && WinHttpReceiveResponse(req, null_mut()) != 0;
            let (mut code, mut clen) = (0u32, 4u32);
            if ok { WinHttpQueryHeaders(req, WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER, null(), &mut code as *mut u32 as *mut _, &mut clen, null_mut()); }
            if !ok { WinHttpCloseHandle(req); WinHttpCloseHandle(conn); res = Err("HTTPS request failed".into()); break; }
            if matches!(code, 301 | 302 | 303 | 307 | 308) {
                let mut blen = 0u32;
                WinHttpQueryHeaders(req, WINHTTP_QUERY_LOCATION, null(), null_mut(), &mut blen, null_mut());
                let mut loc = None;
                if GetLastError() == ERROR_INSUFFICIENT_BUFFER && blen > 0 && blen <= 8192 {
                    let mut wb = vec![0u16; (blen as usize / 2) + 1];
                    if WinHttpQueryHeaders(req, WINHTTP_QUERY_LOCATION, null(), wb.as_mut_ptr() as *mut _, &mut blen, null_mut()) != 0 {
                        loc = Some(String::from_utf16_lossy(&wb[..(blen as usize / 2).min(wb.len())]).trim_end_matches('\0').to_string());
                    }
                }
                WinHttpCloseHandle(req); WinHttpCloseHandle(conn);
                let Some(l) = loc else { res = Err("Missing redirect".into()); break; };
                match parse_https_url(&l) { Ok((nh, np)) => { host = nh; req_path = np; continue; } Err(e) => { res = Err(e); break; } }
            }
            if code != 200 { WinHttpCloseHandle(req); WinHttpCloseHandle(conn); res = Err(format!("HTTP {}", code)); break; }
            let (mut out, mut buf) = (Vec::new(), [0u8; 16384]);
            loop {
                let mut n = 0u32;
                if WinHttpReadData(req, buf.as_mut_ptr() as *mut _, buf.len() as u32, &mut n) == 0 { res = Err("WinHttpReadData failed".into()); break; }
                if n == 0 { res = Ok(out); break; }
                if out.len() + (n as usize) > MAX_DRIVER_FILE_BYTES { res = Err("Driver file too large".into()); break; }
                out.extend_from_slice(&buf[..n as usize]);
            }
            WinHttpCloseHandle(req); WinHttpCloseHandle(conn); break;
        }
        WinHttpCloseHandle(sess);
        res
    }
}

fn normalize_cert_der(raw: &[u8]) -> Result<Vec<u8>, String> {
    if let Ok(txt) = std::str::from_utf8(raw) {
        if let Some(body) = txt.split("-----BEGIN CERTIFICATE-----").nth(1).and_then(|s| s.split("-----END CERTIFICATE-----").next()) {
            let compact: String = body.chars().filter(|c| !c.is_whitespace()).collect();
            return base64::engine::general_purpose::STANDARD.decode(compact).map_err(|e| format!("Decode PEM cert: {}", e));
        }
    }
    Ok(raw.to_vec())
}

fn import_cert_to_store(store_name: &str, der: &[u8]) -> Result<(), String> {
    unsafe {
        let store = CertOpenStore(CERT_STORE_PROV_SYSTEM_W, 0, 0, CERT_SYSTEM_STORE_LOCAL_MACHINE, wide(store_name).as_ptr() as *const c_void);
        if store.is_null() { return Err(format!("CertOpenStore({}) failed", store_name)); }
        let ok = CertAddEncodedCertificateToStore(store, X509_ASN_ENCODING, der.as_ptr(), der.len() as u32, CERT_STORE_ADD_REPLACE_EXISTING, null_mut()) != 0;
        CertCloseStore(store, 0);
        if ok { Ok(()) } else { Err(format!("Failed to install SudoVDA certificate into {}", store_name)) }
    }
}

fn remove_cert_from_store(store_name: &str, der: &[u8]) {
    unsafe {
        let store = CertOpenStore(CERT_STORE_PROV_SYSTEM_W, 0, 0, CERT_SYSTEM_STORE_LOCAL_MACHINE, wide(store_name).as_ptr() as *const c_void);
        if store.is_null() { return; }
        let ctx = CertCreateCertificateContext(X509_ASN_ENCODING, der.as_ptr(), der.len() as u32);
        if !ctx.is_null() {
            let found = CertFindCertificateInStore(store, X509_ASN_ENCODING, 0, CERT_FIND_EXISTING, ctx as *const c_void, null());
            if !found.is_null() { let _ = CertDeleteCertificateFromStore(found); }
            CertFreeCertificateContext(ctx);
        }
        CertCloseStore(store, 0);
    }
}

fn create_sudovda_device_node() -> Result<(), String> {
    unsafe {
        let devs = SetupDiCreateDeviceInfoList(&GUID_DEVCLASS_DISPLAY, null_mut());
        if devs == -1isize as HDEVINFO { return Err("SetupDiCreateDeviceInfoList failed".into()); }
        let mut dev = SP_DEVINFO_DATA { cbSize: size_of::<SP_DEVINFO_DATA>() as u32, ..Default::default() };
        if SetupDiCreateDeviceInfoW(devs, wide("Display").as_ptr(), &GUID_DEVCLASS_DISPLAY, null(), null_mut(), DICD_GENERATE_ID, &mut dev) == 0 {
            SetupDiDestroyDeviceInfoList(devs);
            return Err("SetupDiCreateDeviceInfoW failed".into());
        }
        let mut multi_sz = wide(SUDOVDA_HWID);
        multi_sz.push(0);
        let bytes: Vec<u8> = multi_sz.iter().flat_map(|u| u.to_le_bytes()).collect();
        if SetupDiSetDeviceRegistryPropertyW(devs, &mut dev, SPDRP_HARDWAREID, bytes.as_ptr(), bytes.len() as u32) == 0
            || SetupDiCallClassInstaller(DIF_REGISTERDEVICE, devs, &dev) == 0
        {
            SetupDiDestroyDeviceInfoList(devs);
            return Err(format!("Failed to register SudoVDA device node (Win32 {})", GetLastError()));
        }
        SetupDiDestroyDeviceInfoList(devs);
        Ok(())
    }
}

fn has_sudovda_device_node() -> bool {
    unsafe {
        let devs = SetupDiGetClassDevsW(&GUID_DEVCLASS_DISPLAY, null(), null_mut(), 0);
        if devs == -1isize as HDEVINFO { return false; }
        let (mut idx, mut found) = (0u32, false);
        loop {
            let mut dev = SP_DEVINFO_DATA { cbSize: size_of::<SP_DEVINFO_DATA>() as u32, ..Default::default() };
            if SetupDiEnumDeviceInfo(devs, idx, &mut dev) == 0 { break; }
            idx += 1;
            if device_matches_hwid(devs, &dev, SUDOVDA_HWID) { found = true; break; }
        }
        SetupDiDestroyDeviceInfoList(devs);
        found
    }
}

fn remove_sudovda_device_nodes() {
    unsafe {
        let devs = SetupDiGetClassDevsW(&GUID_DEVCLASS_DISPLAY, null(), null_mut(), 0);
        if devs == -1isize as HDEVINFO { return; }
        let mut idx = 0u32;
        loop {
            let mut dev = SP_DEVINFO_DATA { cbSize: size_of::<SP_DEVINFO_DATA>() as u32, ..Default::default() };
            if SetupDiEnumDeviceInfo(devs, idx, &mut dev) == 0 { break; }
            idx += 1;
            if device_matches_hwid(devs, &dev, SUDOVDA_HWID) { let _ = SetupDiCallClassInstaller(DIF_REMOVE, devs, &dev); }
        }
        SetupDiDestroyDeviceInfoList(devs);
    }
}

fn device_matches_hwid(devs: HDEVINFO, dev: &SP_DEVINFO_DATA, target: &str) -> bool {
    unsafe {
        let mut need = 0u32;
        SetupDiGetDeviceRegistryPropertyW(devs, dev, SPDRP_HARDWAREID, null_mut(), null_mut(), 0, &mut need);
        if need == 0 || need > 8192 { return false; }
        let mut buf = vec![0u8; need as usize];
        if SetupDiGetDeviceRegistryPropertyW(devs, dev, SPDRP_HARDWAREID, null_mut(), buf.as_mut_ptr(), need, &mut need) == 0 { return false; }
        let words: Vec<u16> = buf.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect();
        String::from_utf16_lossy(&words).to_ascii_lowercase().split('\0').any(|s| s == target)
    }
}

fn remove_sudovda_oem_infs() {
    let mut win_buf = [0u16; 260];
    let n = unsafe { GetWindowsDirectoryW(win_buf.as_mut_ptr(), win_buf.len() as u32) };
    let win_dir = if n > 0 && (n as usize) < win_buf.len() { PathBuf::from(String::from_utf16_lossy(&win_buf[..n as usize])) } else { PathBuf::from(r"C:\Windows") };
    let Ok(entries) = fs::read_dir(win_dir.join("INF")) else { return; };
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().to_string();
        let lower = name.to_ascii_lowercase();
        if !(lower.starts_with("oem") && lower.ends_with(".inf")) { continue; }
        let Ok(raw) = fs::read(entry.path()) else { continue; };
        let txt = if raw.starts_with(&[0xFF, 0xFE]) {
            String::from_utf16_lossy(&raw[2..].chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect::<Vec<_>>())
        } else {
            String::from_utf8_lossy(&raw).into_owned()
        };
        if txt.to_ascii_lowercase().contains(SUDOVDA_HWID) {
            unsafe { let _ = SetupUninstallOEMInfW(wide(&name).as_ptr(), SUOI_FORCEDELETE, null()); }
        }
    }
}
