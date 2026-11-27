use crate::autostart::wide;
use crate::config::config_dir;
use std::fs::{self, File, OpenOptions};
use std::io::ErrorKind;
use std::os::windows::fs::{MetadataExt, OpenOptionsExt};
use std::os::windows::io::AsRawHandle;
use std::path::{Path, PathBuf};
use windows_sys::Win32::Foundation::{
    CloseHandle, GetLastError, ERROR_ACCESS_DENIED, ERROR_SHARING_VIOLATION, HANDLE,
    INVALID_HANDLE_VALUE,
};
use windows_sys::Win32::Storage::FileSystem::{
    CreateFileW, GetFinalPathNameByHandleW, FILE_ATTRIBUTE_REPARSE_POINT,
    FILE_FLAG_BACKUP_SEMANTICS, FILE_FLAG_OPEN_REPARSE_POINT, FILE_READ_ATTRIBUTES,
    FILE_SHARE_DELETE, FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING, VOLUME_NAME_DOS,
};

pub fn home_dir() -> PathBuf {
    crate::config::resolve_user_home()
}

pub struct ProtectedPrefixes {
    user_profile: Option<String>,
    user_cmdlink: Option<String>,
    cfg_dir: String,
}

impl ProtectedPrefixes {
    pub fn load() -> Self {
        let resolved_home = home_dir();
        let user_profile = if !crate::config::is_systemprofile_path(&resolved_home) {
            let up = norm_upper(&resolved_home);
            if up.len() > 3 { Some(up) } else { None }
        } else {
            None
        };
        let user_cmdlink = user_profile.as_ref().map(|up| format!("{}\\.CMDLINK", up));
        let cfg_dir = norm_upper(&config_dir());
        Self {
            user_profile,
            user_cmdlink,
            cfg_dir,
        }
    }

    pub fn is_protected(&self, path: &Path) -> bool {
        let s = norm_upper_win32(path);
        let b = s.as_bytes();
        if b.len() < 3 || !b[0].is_ascii_alphabetic() || b[1] != b':' || b[2] != b'\\' {
            return true;
        }
        if b.len() == 3 || &s[2..] == "\\USERS" {
            return true;
        }
        if self.is_protected_tree(&s) {
            return true;
        }
        if let Some(ref up) = self.user_profile {
            if &s == up {
                return true;
            }
        }
        false
    }

    pub fn is_protected_dir(&self, path: &Path) -> bool {
        let s = norm_upper_win32(path);
        let b = s.as_bytes();
        if b.len() < 3 || !b[0].is_ascii_alphabetic() || b[1] != b':' || b[2] != b'\\' {
            return true;
        }
        if b.len() == 3 {
            let sys_drive = std::env::var("SystemDrive")
                .unwrap_or_else(|_| "C:".to_string())
                .to_ascii_uppercase();
            let sys_root = format!("{}\\", sys_drive.trim_end_matches(['\\', '/']));
            return s == sys_root;
        }
        if &s[2..] == "\\USERS" {
            return true;
        }
        self.is_protected_tree(&s)
    }

    pub fn is_protected_list_dir(&self, path: &Path) -> bool {
        let s = norm_upper_win32(path);
        let b = s.as_bytes();
        if b.len() < 3 || !b[0].is_ascii_alphabetic() || b[1] != b':' || b[2] != b'\\' {
            return true;
        }
        if b.len() == 3 {
            return false;
        }
        self.is_protected_tree(&s)
    }

    fn is_protected_tree(&self, s: &str) -> bool {
        let rest = &s[2..];
        if tree_match(rest, "\\WINDOWS")
            || tree_match(rest, "\\PROGRAM FILES")
            || tree_match(rest, "\\PROGRAM FILES (X86)")
            || tree_match(rest, "\\PROGRAMDATA")
            || tree_match(rest, "\\SYSTEM VOLUME INFORMATION")
            || tree_match(rest, "\\$RECYCLE.BIN")
            || tree_match(rest, "\\RECOVERY")
            || matches!(rest, "\\PAGEFILE.SYS" | "\\HIBERFIL.SYS" | "\\SWAPFILE.SYS")
        {
            return true;
        }
        if let Some(ref uc) = self.user_cmdlink {
            if tree_match(s, uc) {
                return true;
            }
        }
        !self.cfg_dir.is_empty() && tree_match(s, &self.cfg_dir)
    }
}

fn tree_match(s: &str, prefix: &str) -> bool {
    s == prefix
        || (s.len() > prefix.len()
            && s.starts_with(prefix)
            && s.as_bytes()[prefix.len()] == b'\\')
}

pub fn is_protected_path(path: &Path) -> bool {
    ProtectedPrefixes::load().is_protected(path)
}

#[allow(dead_code)]
pub fn is_protected_system_path(path: &Path) -> bool {
    ProtectedPrefixes::load().is_protected_list_dir(path)
}

pub fn is_reserved_dos_name(name: &str) -> bool {
    let trimmed = name.trim_end_matches([' ', '.']);
    let base = trimmed.split(':').next().unwrap_or(trimmed);
    let stem = base.split('.').next().unwrap_or(base).to_ascii_uppercase();
    matches!(
        stem.as_str(),
        "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$"
            | "COM1" | "COM2" | "COM3" | "COM4" | "COM5" | "COM6" | "COM7" | "COM8" | "COM9"
            | "LPT1" | "LPT2" | "LPT3" | "LPT4" | "LPT5" | "LPT6" | "LPT7" | "LPT8" | "LPT9"
    )
}

pub fn validate_child_name(name: &str) -> Result<&str, String> {
    if name.is_empty() || name == "." || name == ".." {
        return Err("Invalid file or folder name".into());
    }
    if name.ends_with(' ') || name.ends_with('.') {
        return Err("Name cannot end with space or dot".into());
    }
    if name.chars().any(|c| {
        (c as u32) < 0x20 || matches!(c, '/' | '\\' | '<' | '>' | ':' | '"' | '|' | '?' | '*')
    }) {
        return Err("Name contains invalid Windows characters".into());
    }
    if is_reserved_dos_name(name) {
        return Err("Reserved Windows device name".into());
    }
    Ok(name)
}

pub fn reject_unc_or_device(raw: &str) -> Result<String, String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.contains('\0') {
        return Err("Empty or invalid path".into());
    }
    if trimmed.starts_with(r"\\") || trimmed.starts_with("//") || trimmed.starts_with(r"\??\") {
        return Err("UNC and device paths are blocked".into());
    }
    let b = trimmed.as_bytes();
    if b.len() >= 2 && b[0].is_ascii_alphabetic() && b[1] == b':' {
        let normalized = if b.len() == 2 {
            format!("{}\\", trimmed)
        } else if b[2] != b'\\' && b[2] != b'/' {
            return Err("Drive-relative paths are not allowed".into());
        } else {
            trimmed.to_string()
        };
        let rest = normalized[2..].replace('/', "\\");
        for seg in rest.split('\\').filter(|s| !s.is_empty()) {
            if seg.contains(':') {
                return Err("Invalid characters in path".into());
            }
            if is_reserved_dos_name(seg) {
                return Err("Reserved Windows device name".into());
            }
        }
        return Ok(normalized);
    }
    Err("Absolute drive path required".into())
}

fn strip_extended_drive_prefix(s: &str) -> Result<PathBuf, String> {
    let trimmed = s.strip_prefix(r"\\?\").unwrap_or(s);
    let b = trimmed.as_bytes();
    if b.len() >= 3 && b[0].is_ascii_alphabetic() && b[1] == b':' && b[2] == b'\\' {
        return Ok(PathBuf::from(trimmed));
    }
    Err("UNC or non-drive path blocked".into())
}

pub fn canonicalize_local(raw: &str) -> Result<PathBuf, String> {
    let clean = reject_unc_or_device(raw)?;
    let canon = fs::canonicalize(&clean).map_err(|e| format!("Invalid path: {}", e))?;
    let s = canon.to_string_lossy();
    if !s.starts_with(r"\\?\") {
        return Err("UNC or non-drive path blocked".into());
    }
    strip_extended_drive_prefix(&s)
}

unsafe fn handle_final_path(h: HANDLE) -> Result<PathBuf, String> {
    let mut stack_buf = [0u16; 512];
    let len = GetFinalPathNameByHandleW(h, stack_buf.as_mut_ptr(), stack_buf.len() as u32, VOLUME_NAME_DOS);
    if len == 0 {
        return Err("Failed to resolve final path".into());
    }
    let s = if (len as usize) < stack_buf.len() {
        String::from_utf16_lossy(&stack_buf[..len as usize])
    } else {
        let mut heap_buf = vec![0u16; len as usize + 1];
        let len2 = GetFinalPathNameByHandleW(h, heap_buf.as_mut_ptr(), heap_buf.len() as u32, VOLUME_NAME_DOS);
        if len2 == 0 || (len2 as usize) >= heap_buf.len() {
            return Err("Failed to resolve final path".into());
        }
        String::from_utf16_lossy(&heap_buf[..len2 as usize])
    };
    strip_extended_drive_prefix(&s)
}

pub fn final_path_no_follow(path: &Path) -> Result<PathBuf, String> {
    let path_w = wide(&path.to_string_lossy());
    unsafe {
        let h = CreateFileW(
            path_w.as_ptr(),
            FILE_READ_ATTRIBUTES,
            FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE,
            std::ptr::null(),
            OPEN_EXISTING,
            FILE_FLAG_OPEN_REPARSE_POINT | FILE_FLAG_BACKUP_SEMANTICS,
            std::ptr::null_mut(),
        );
        if h == INVALID_HANDLE_VALUE || h.is_null() {
            let err = GetLastError();
            if err == ERROR_ACCESS_DENIED || err == ERROR_SHARING_VIOLATION {
                return Err("Access denied: protected or locked path".into());
            }
            return Err("Target path not found".into());
        }
        let res = handle_final_path(h);
        CloseHandle(h);
        res
    }
}

fn check_ancestors_no_reparse(path: &Path) -> Result<(), String> {
    for anc in path.ancestors() {
        let s = anc.to_string_lossy();
        if s.len() <= 3 {
            break;
        }
        if is_reparse(anc) {
            return Err("Refusing symlink/junction path".into());
        }
    }
    Ok(())
}

pub fn resolve_no_follow_leaf(raw: &str) -> Result<PathBuf, String> {
    let clean = reject_unc_or_device(raw)?;
    let trimmed = clean.trim_end_matches(['\\', '/']);
    if trimmed.len() == 2 && trimmed.as_bytes()[1] == b':' {
        return final_path_no_follow(Path::new(&format!("{}\\", trimmed)));
    }
    let p = Path::new(trimmed);
    let leaf = p.file_name().and_then(|n| n.to_str()).ok_or("Invalid leaf name")?;
    if leaf == "." || leaf == ".." {
        return Err("Relative traversal blocked".into());
    }
    let parent = p.parent().ok_or("Missing parent directory")?;
    let canon_parent = canonicalize_local(&parent.to_string_lossy()).map_err(|_| {
        if ProtectedPrefixes::load().is_protected(p) {
            "Protected system path blocked".to_string()
        } else {
            "Target path not found".to_string()
        }
    })?;
    let target = canon_parent.join(leaf);
    check_ancestors_no_reparse(&target)?;
    if let Err(e) = fs::symlink_metadata(&target) {
        if e.kind() == ErrorKind::PermissionDenied || ProtectedPrefixes::load().is_protected(&target) {
            return Err("Protected system path blocked".into());
        }
        return Err("Target path not found".into());
    }
    final_path_no_follow(&target)
}

pub fn resolve_existing_path(raw: &str) -> Result<PathBuf, String> {
    let clean = reject_unc_or_device(raw)?;
    let prefixes = ProtectedPrefixes::load();
    let lex = Path::new(&clean);
    if prefixes.is_protected(lex) {
        return Err("Protected system path blocked".into());
    }
    let resolved = resolve_no_follow_leaf(&clean)?;
    check_ancestors_no_reparse(&resolved)?;
    if prefixes.is_protected(&resolved)
        || canonicalize_local(&clean).map(|c| prefixes.is_protected(&c)).unwrap_or(false)
    {
        return Err("Protected system path blocked".into());
    }
    Ok(resolved)
}

pub fn resolve_existing_dir(raw: &str) -> Result<PathBuf, String> {
    let clean = reject_unc_or_device(raw)?;
    let prefixes = ProtectedPrefixes::load();
    if prefixes.is_protected_dir(Path::new(&clean)) {
        return Err("Protected system directory blocked".into());
    }
    let resolved = resolve_no_follow_leaf(&clean)?;
    check_ancestors_no_reparse(&resolved)?;
    let meta = fs::symlink_metadata(&resolved).map_err(|_| "Target path not found".to_string())?;
    if !meta.is_dir() {
        return Err("Destination is not a directory".into());
    }
    if prefixes.is_protected_dir(&resolved)
        || canonicalize_local(&clean).map(|c| prefixes.is_protected_dir(&c)).unwrap_or(false)
    {
        return Err("Protected system directory blocked".into());
    }
    Ok(resolved)
}

pub fn resolve_list_dir(raw: &str) -> Result<PathBuf, String> {
    let clean = reject_unc_or_device(raw)?;
    let prefixes = ProtectedPrefixes::load();
    if prefixes.is_protected_list_dir(Path::new(&clean)) {
        return Err("Protected system directory blocked".into());
    }
    let resolved = resolve_no_follow_leaf(&clean)?;
    check_ancestors_no_reparse(&resolved)?;
    let meta = fs::symlink_metadata(&resolved).map_err(|_| "Target path not found".to_string())?;
    if !meta.is_dir() {
        return Err("Path is not a directory".into());
    }
    if prefixes.is_protected_list_dir(&resolved)
        || canonicalize_local(&clean).map(|c| prefixes.is_protected_list_dir(&c)).unwrap_or(false)
    {
        return Err("Protected system directory blocked".into());
    }
    Ok(resolved)
}

pub fn resolve_open_target(raw: &str) -> Result<PathBuf, String> {
    let clean = reject_unc_or_device(raw)?;
    let resolved = resolve_no_follow_leaf(&clean)?;
    check_ancestors_no_reparse(&resolved)?;
    let meta = fs::symlink_metadata(&resolved).map_err(|_| "Target path not found".to_string())?;
    let prefixes = ProtectedPrefixes::load();
    let blocked = if meta.is_dir() {
        prefixes.is_protected_dir(&resolved)
            || canonicalize_local(&clean).map(|c| prefixes.is_protected_dir(&c)).unwrap_or(false)
    } else {
        prefixes.is_protected(&resolved)
            || canonicalize_local(&clean).map(|c| prefixes.is_protected(&c)).unwrap_or(false)
    };
    if blocked {
        return Err("Protected system path blocked".into());
    }
    Ok(resolved)
}

pub fn open_regular_file_no_follow(path: &Path) -> Result<(File, fs::Metadata), String> {
    let file = OpenOptions::new()
        .read(true)
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT)
        .open(path)
        .map_err(|e| match e.kind() {
            ErrorKind::NotFound => "Target path not found".to_string(),
            ErrorKind::PermissionDenied => "Access denied: protected or locked path".to_string(),
            _ => format!("Open failed: {}", e),
        })?;
    let meta = file.metadata().map_err(|e| format!("Stat failed: {}", e))?;
    if (meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT) != 0 {
        return Err("Refusing symlink/junction path".into());
    }
    if !meta.is_file() {
        return Err("Target is not a regular file".into());
    }
    let final_p = unsafe { handle_final_path(file.as_raw_handle() as HANDLE) }?;
    if ProtectedPrefixes::load().is_protected(&final_p) {
        return Err("Protected system path blocked".into());
    }
    Ok((file, meta))
}

pub fn classify_path_err(msg: &str) -> u16 {
    let lower = msg.to_ascii_lowercase();
    if lower.contains("not found") {
        404
    } else if lower.contains("protected")
        || lower.contains("refusing")
        || lower.contains("blocked")
        || lower.contains("access denied")
    {
        403
    } else {
        400
    }
}

pub fn is_reparse(path: &Path) -> bool {
    fs::symlink_metadata(path)
        .map(|m| (m.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT) != 0)
        .unwrap_or(false)
}

pub fn norm_upper_win32(path: &Path) -> String {
    let s = norm_upper(path);
    let b = s.as_bytes();
    if b.len() <= 3 || !b[0].is_ascii_alphabetic() || b[1] != b':' || b[2] != b'\\' {
        return s;
    }
    let mut out = String::with_capacity(s.len());
    out.push_str(&s[..2]);
    for seg in s[3..].split('\\') {
        let clean = seg.trim_end_matches([' ', '.']);
        if clean.is_empty() {
            continue;
        }
        out.push('\\');
        out.push_str(clean);
    }
    if out.len() == 2 {
        out.push('\\');
    }
    out
}

pub fn norm_upper(path: &Path) -> String {
    let mut s = path
        .to_string_lossy()
        .replace('/', "\\")
        .to_ascii_uppercase();
    if let Some(stripped) = s.strip_prefix(r"\\?\") {
        s = stripped.to_string();
    }
    while s.len() > 3 && s.ends_with('\\') {
        s.pop();
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_protected_system_paths_and_defaults() {
        assert!(!is_protected_system_path(Path::new(r"C:\")));
        assert!(!is_protected_system_path(Path::new(r"D:\")));
        assert!(!is_protected_system_path(Path::new(r"C:\Users")));
        assert!(!is_protected_system_path(Path::new(r"C:\Users\sample_user")));
        assert!(is_protected_system_path(Path::new(r"C:\Windows\System32\config\systemprofile")));
        assert!(is_protected_system_path(Path::new(r"C:\System Volume Information")));
        assert!(is_protected_system_path(Path::new(r"C:\$Recycle.Bin")));
        assert!(is_protected_system_path(Path::new(r"C:\Recovery")));
        assert!(is_protected_system_path(Path::new(r"C:\pagefile.sys")));
        assert!(is_protected_system_path(Path::new(r"C:\hiberfil.sys")));
        assert!(is_protected_system_path(Path::new(r"C:\swapfile.sys")));
        assert!(resolve_list_dir(r"C:\").is_ok());
        assert!(resolve_list_dir(r"C:\Windows\System32\config\systemprofile").is_err());
        if Path::new(r"C:\").is_dir() {
            assert_eq!(crate::config::resolve_default_drive_root(), PathBuf::from(r"C:\"));
        }
        assert!(!crate::config::is_systemprofile_path(&home_dir()));
    }
}
