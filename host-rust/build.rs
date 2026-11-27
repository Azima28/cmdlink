use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

fn find_rc_exe() -> Option<PathBuf> {
    if let Ok(path_var) = env::var("PATH") {
        for dir in env::split_paths(&path_var) {
            let cand = dir.join("rc.exe");
            if cand.is_file() {
                return Some(cand);
            }
        }
    }
    let kits = Path::new(r"C:\Program Files (x86)\Windows Kits\10\bin");
    if !kits.is_dir() {
        return None;
    }
    let mut best: Option<(String, PathBuf)> = None;
    if let Ok(entries) = fs::read_dir(kits) {
        for entry in entries.flatten() {
            let name = entry.file_name().to_string_lossy().into_owned();
            let cand = entry.path().join("x64").join("rc.exe");
            if cand.is_file() && best.as_ref().map(|(v, _)| name > *v).unwrap_or(true) {
                best = Some((name, cand));
            }
        }
    }
    best.map(|(_, p)| p)
}

fn ver_quad() -> (u16, u16, u16, u16) {
    let major = env::var("CARGO_PKG_VERSION_MAJOR").ok().and_then(|s| s.parse().ok()).unwrap_or(2);
    let minor = env::var("CARGO_PKG_VERSION_MINOR").ok().and_then(|s| s.parse().ok()).unwrap_or(2);
    let patch = env::var("CARGO_PKG_VERSION_PATCH").ok().and_then(|s| s.parse().ok()).unwrap_or(3);
    (major, minor, patch, 0)
}

fn rc_escape(s: &str) -> String {
    s.replace('\\', "\\\\").replace('"', "\"\"")
}

fn main() {
    let manifest_dir = PathBuf::from(env::var("CARGO_MANIFEST_DIR").unwrap());
    let ico_path = manifest_dir.join("..").join("scripts").join("installer").join("cmdlink.ico");
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed={}", ico_path.display());

    if env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows")
        || env::var("CARGO_CFG_TARGET_ENV").as_deref() != Ok("msvc")
    {
        return;
    }

    let Some(rc_exe) = find_rc_exe() else {
        println!("cargo:warning=Windows SDK rc.exe not found; skipping EXE icon/version embedding");
        return;
    };

    let out_dir = PathBuf::from(env::var("OUT_DIR").unwrap());
    let (v1, v2, v3, v4) = ver_quad();
    let ver_str = format!("{}.{}.{}.{}", v1, v2, v3, v4);
    let manifest_file = out_dir.join("cmdlink.manifest");
    let manifest_xml = format!(
        concat!(
            "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\r\n",
            "<assembly xmlns=\"urn:schemas-microsoft-com:asm.v1\" manifestVersion=\"1.0\">\r\n",
            "  <assemblyIdentity version=\"{ver}\" processorArchitecture=\"amd64\" name=\"CmdLink.Host\" type=\"win32\"/>\r\n",
            "  <description>CmdLink Windows Remote Host</description>\r\n",
            "  <trustInfo xmlns=\"urn:schemas-microsoft-com:asm.v3\">\r\n",
            "    <security><requestedPrivileges><requestedExecutionLevel level=\"asInvoker\" uiAccess=\"false\"/></requestedPrivileges></security>\r\n",
            "  </trustInfo>\r\n",
            "  <dependency><dependentAssembly>\r\n",
            "    <assemblyIdentity type=\"win32\" name=\"Microsoft.Windows.Common-Controls\" version=\"6.0.0.0\" processorArchitecture=\"*\" publicKeyToken=\"6595b64144ccf1df\" language=\"*\"/>\r\n",
            "  </dependentAssembly></dependency>\r\n",
            "  <application xmlns=\"urn:schemas-microsoft-com:asm.v3\">\r\n",
            "    <windowsSettings>\r\n",
            "      <dpiAwareness xmlns=\"http://schemas.microsoft.com/SMI/2016/WindowsSettings\">PerMonitorV2</dpiAwareness>\r\n",
            "    </windowsSettings>\r\n",
            "  </application>\r\n",
            "</assembly>\r\n"
        ),
        ver = ver_str
    );
    fs::write(&manifest_file, manifest_xml).unwrap();

    let icon_line = if ico_path.is_file() {
        format!("1 ICON \"{}\"\r\n", rc_escape(&ico_path.to_string_lossy()))
    } else {
        String::new()
    };

    let rc_file = out_dir.join("cmdlink.rc");
    let rc_body = format!(
        concat!(
            "{icon}",
            "1 24 \"{manifest}\"\r\n",
            "1 VERSIONINFO\r\n",
            "FILEVERSION {v1},{v2},{v3},{v4}\r\n",
            "PRODUCTVERSION {v1},{v2},{v3},{v4}\r\n",
            "FILEFLAGSMASK 0x3fL\r\n",
            "FILEFLAGS 0x0L\r\n",
            "FILEOS 0x40004L\r\n",
            "FILETYPE 0x1L\r\n",
            "FILESUBTYPE 0x0L\r\n",
            "BEGIN\r\n",
            "  BLOCK \"StringFileInfo\"\r\n",
            "  BEGIN\r\n",
            "    BLOCK \"040904B0\"\r\n",
            "    BEGIN\r\n",
            "      VALUE \"CompanyName\", \"Azima28\"\r\n",
            "      VALUE \"FileDescription\", \"CmdLink Windows Remote Host\"\r\n",
            "      VALUE \"FileVersion\", \"{ver}\"\r\n",
            "      VALUE \"InternalName\", \"cmdlink.exe\"\r\n",
            "      VALUE \"LegalCopyright\", \"Copyright (C) 2026 Azima28 (MIT License)\"\r\n",
            "      VALUE \"OriginalFilename\", \"cmdlink.exe\"\r\n",
            "      VALUE \"ProductName\", \"CmdLink\"\r\n",
            "      VALUE \"ProductVersion\", \"{ver}\"\r\n",
            "    END\r\n",
            "  END\r\n",
            "  BLOCK \"VarFileInfo\"\r\n",
            "  BEGIN\r\n",
            "    VALUE \"Translation\", 0x0409, 1200\r\n",
            "  END\r\n",
            "END\r\n"
        ),
        icon = icon_line,
        manifest = rc_escape(&manifest_file.to_string_lossy()),
        v1 = v1,
        v2 = v2,
        v3 = v3,
        v4 = v4,
        ver = ver_str
    );
    fs::write(&rc_file, rc_body).unwrap();

    let res_file = out_dir.join("cmdlink.res");
    let status = Command::new(&rc_exe)
        .arg("/nologo")
        .arg("/fo")
        .arg(&res_file)
        .arg(&rc_file)
        .status()
        .expect("Failed to execute rc.exe");
    if !status.success() {
        panic!("rc.exe failed with status: {}", status);
    }
    println!("cargo:rustc-link-arg-bins={}", res_file.display());
}
