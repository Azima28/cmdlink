use crate::autostart::wide;
use crate::fs_paths::{
    classify_path_err, final_path_no_follow, is_protected_path, is_reparse, norm_upper,
    open_regular_file_no_follow, resolve_existing_dir, resolve_existing_path, resolve_list_dir,
    validate_child_name, ProtectedPrefixes,
};
use crate::fs_transfer::peer_for_audit;
use crate::ws::{write_json_response, HttpRequest};
use serde::Deserialize;
use serde_json::json;
use std::fs::{self, OpenOptions};
use std::io::{Read, Write};
use std::net::TcpStream;
use std::os::windows::fs::{MetadataExt, OpenOptionsExt};
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;
use windows_sys::Win32::Storage::FileSystem::{
    GetDiskFreeSpaceExW, GetLogicalDrives, GetVolumeInformationW, FILE_ATTRIBUTE_HIDDEN,
    FILE_ATTRIBUTE_READONLY, FILE_ATTRIBUTE_REPARSE_POINT, FILE_FLAG_OPEN_REPARSE_POINT,
};

const MAX_PREVIEW_BYTES: usize = 128 * 1024;
const MAX_TREE_DEPTH: usize = 64;

#[derive(Deserialize)]
struct MkdirReq { parent: String, name: String }
#[derive(Deserialize)]
struct TouchReq { parent: String, name: String, content: Option<String> }
#[derive(Deserialize)]
struct RenameReq { path: String, new_name: String }
#[derive(Deserialize)]
struct CopyMoveReq { src: String, dest_dir: String }
#[derive(Deserialize)]
struct DeleteReq { path: String, confirm_recursive: Option<bool> }

pub fn route_fs(stream: &mut TcpStream, req: &HttpRequest) {
    let peer = peer_for_audit(stream, req);
    let res: Result<(u16, String), (u16, String)> = match (req.method.as_str(), req.path.as_str()) {
        ("GET", "/api/fs/roots") => handle_roots(),
        ("GET", "/api/fs/list") => handle_list(req),
        ("GET", "/api/fs/preview") => handle_preview(req),
        ("POST", "/api/fs/mkdir") => parse_json::<MkdirReq>(&req.body).and_then(handle_mkdir),
        ("POST", "/api/fs/touch") => parse_json::<TouchReq>(&req.body).and_then(handle_touch),
        ("POST", "/api/fs/rename") => parse_json::<RenameReq>(&req.body).and_then(handle_rename),
        ("POST", "/api/fs/copy") => parse_json::<CopyMoveReq>(&req.body).and_then(handle_copy),
        ("POST", "/api/fs/move") => parse_json::<CopyMoveReq>(&req.body).and_then(handle_move),
        ("POST", "/api/fs/delete") => parse_json::<DeleteReq>(&req.body).and_then(handle_delete),
        ("POST", "/api/fs/open") => crate::fs_transfer::handle_fs_open(req, &peer),
        _ => Err((404, "File route not found".to_string())),
    };
    match res {
        Ok((code, body)) => write_json_response(stream, code, if code == 201 { "Created" } else { "OK" }, &body),
        Err((code, msg)) => {
            let reason = match code { 403 => "Forbidden", 404 => "Not Found", 409 => "Conflict", _ => "Bad Request" };
            write_json_response(stream, code, reason, &json!({ "error": msg }).to_string());
        }
    }
}

fn parse_json<T: for<'de> Deserialize<'de>>(body: &[u8]) -> Result<T, (u16, String)> {
    serde_json::from_slice(body).map_err(|e| (400, format!("Invalid JSON: {}", e)))
}

fn validated_user_home() -> Option<String> {
    let resolved_home = crate::config::resolve_user_home();
    if crate::config::is_systemprofile_path(&resolved_home) || !resolved_home.is_dir() {
        return None;
    }
    let raw = resolved_home.to_string_lossy().into_owned();
    resolve_list_dir(&raw)
        .ok()
        .filter(|p| !crate::config::is_systemprofile_path(p))
        .map(|p| p.to_string_lossy().into_owned())
}

fn handle_roots() -> Result<(u16, String), (u16, String)> {
    let default_root = crate::config::resolve_default_drive_root();
    let default_root_str = default_root.to_string_lossy().into_owned();
    let home_opt = validated_user_home();
    let home_ok = home_opt.is_some();
    let home = home_opt.unwrap_or_else(|| default_root_str.clone());
    let home_pb = PathBuf::from(&home);
    let mut shortcuts = Vec::new();
    let mut seen = std::collections::HashSet::new();
    let mut push_shortcut = |name: &str, path: PathBuf| {
        if !path.is_dir() || crate::config::is_systemprofile_path(&path) {
            return;
        }
        let path_str = path.to_string_lossy().into_owned();
        if resolve_list_dir(&path_str).is_err() {
            return;
        }
        if seen.insert(norm_upper(&path)) {
            shortcuts.push(json!({ "name": name, "path": path_str }));
        }
    };
    if home_ok && norm_upper(&home_pb).len() > 3 {
        push_shortcut("Home", home_pb.clone());
    }
    push_shortcut(&default_root_str, default_root);
    if home_ok && norm_upper(&home_pb).len() > 3 {
        for (name, path) in [
            ("Desktop", home_pb.join("Desktop")),
            ("Documents", home_pb.join("Documents")),
            ("Downloads", home_pb.join("Downloads")),
            ("Projects", home_pb.join("projects")),
        ] {
            push_shortcut(name, path);
        }
    }
    let mut drives = Vec::new();
    let mask = unsafe { GetLogicalDrives() };
    for bit in 0..26u8 {
        if (mask & (1u32 << bit)) == 0 { continue; }
        let letter = (b'A' + bit) as char;
        let root = format!("{}:\\", letter);
        let root_w = wide(&root);
        let (mut free_bytes, mut total_bytes) = (0u64, 0u64);
        let ok_space = unsafe {
            GetDiskFreeSpaceExW(root_w.as_ptr(), &mut free_bytes, &mut total_bytes, std::ptr::null_mut())
        };
        if ok_space == 0 && !Path::new(&root).exists() { continue; }
        let mut vol_buf = [0u16; 128];
        let ok_vol = unsafe {
            GetVolumeInformationW(
                root_w.as_ptr(), vol_buf.as_mut_ptr(), vol_buf.len() as u32,
                std::ptr::null_mut(), std::ptr::null_mut(), std::ptr::null_mut(), std::ptr::null_mut(), 0,
            )
        };
        let label = if ok_vol != 0 {
            let len = vol_buf.iter().position(|&c| c == 0).unwrap_or(0);
            let s = String::from_utf16_lossy(&vol_buf[..len]).trim().to_string();
            if s.is_empty() { "Local Disk".to_string() } else { s }
        } else {
            "Drive".to_string()
        };
        drives.push(json!({
            "name": format!("{}:", letter), "path": root, "label": label,
            "free_bytes": free_bytes, "total_bytes": total_bytes
        }));
    }
    Ok((
        200,
        json!({
            "default_path": home,
            "home": home,
            "shortcuts": shortcuts,
            "drives": drives
        })
        .to_string(),
    ))
}

fn handle_list(req: &HttpRequest) -> Result<(u16, String), (u16, String)> {
    let raw = req.query.get("path").map(String::as_str).filter(|s| !s.trim().is_empty())
        .map(String::from)
        .unwrap_or_else(|| {
            validated_user_home()
                .unwrap_or_else(|| crate::config::resolve_default_drive_root().to_string_lossy().into_owned())
        });
    let show_hidden = req.query.get("hidden").map(|v| v == "1" || v.eq_ignore_ascii_case("true")).unwrap_or(false);
    let dir = resolve_list_dir(&raw).map_err(|e| (classify_path_err(&e), e))?;
    let protected_prefixes = ProtectedPrefixes::load();
    let parent = dir.parent().and_then(|p| {
        if protected_prefixes.is_protected_list_dir(p) {
            let s = norm_upper(p);
            if s.len() > 3 { Some(format!("{}\\", &s[..2])) } else { None }
        } else {
            Some(p.to_string_lossy().into_owned())
        }
    });
    let rd = fs::read_dir(&dir).map_err(|e| (403, format!("Cannot read directory: {}", e)))?;

    let mut entries = Vec::new();
    for item in rd.flatten() {
        let ep = item.path();
        let Ok(meta) = fs::symlink_metadata(&ep) else { continue };
        let attrs = meta.file_attributes();
        let name = item.file_name().to_string_lossy().into_owned();
        let hidden = (attrs & FILE_ATTRIBUTE_HIDDEN) != 0 || name.starts_with('.');
        if !show_hidden && hidden { continue; }
        let is_reparse_item = (attrs & FILE_ATTRIBUTE_REPARSE_POINT) != 0;
        let is_dir = meta.is_dir();
        let size = if is_dir { 0 } else { meta.len() };
        let modified_ms = meta.modified().ok().and_then(|t| t.duration_since(UNIX_EPOCH).ok())
            .map(|d| d.as_millis() as u64).unwrap_or(0);
        let ext = if is_dir { String::new() } else {
            ep.extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase()
        };
        entries.push((
            !is_dir,
            name.to_ascii_lowercase(),
            json!({
                "name": name, "path": ep.to_string_lossy(), "is_dir": is_dir,
                "size": size, "modified_ms": modified_ms, "extension": ext,
                "category": classify_category(is_dir, &ext), "hidden": hidden,
                "readonly": (attrs & FILE_ATTRIBUTE_READONLY) != 0,
                "protected": is_reparse_item || protected_prefixes.is_protected(&ep)
            }),
        ));
    }
    entries.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.cmp(&b.1)));
    let list: Vec<_> = entries.into_iter().map(|e| e.2).collect();
    Ok((200, json!({ "path": dir.to_string_lossy(), "parent": parent, "entries": list }).to_string()))
}

fn handle_mkdir(req: MkdirReq) -> Result<(u16, String), (u16, String)> {
    let parent = resolve_existing_dir(&req.parent).map_err(|e| (classify_path_err(&e), e))?;
    let name = validate_child_name(&req.name).map_err(|e| (400, e))?;
    let target = parent.join(name);
    if is_protected_path(&target) {
        return Err((403, "Protected system path blocked".into()));
    }
    fs::create_dir(&target).map_err(|e| (400, format!("mkdir failed: {}", e)))?;
    Ok((201, json!({ "ok": true, "path": target.to_string_lossy() }).to_string()))
}

fn handle_touch(req: TouchReq) -> Result<(u16, String), (u16, String)> {
    let parent = resolve_existing_dir(&req.parent).map_err(|e| (classify_path_err(&e), e))?;
    let name = validate_child_name(&req.name).map_err(|e| (400, e))?;
    let target = parent.join(name);
    if is_protected_path(&target) {
        return Err((403, "Protected system path blocked".into()));
    }
    let mut file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT)
        .open(&target)
        .map_err(|e| (409, format!("Create file failed: {}", e)))?;
    if let Some(content) = req.content {
        file.write_all(content.as_bytes()).map_err(|e| (400, format!("Write failed: {}", e)))?;
    }
    Ok((201, json!({ "ok": true, "path": target.to_string_lossy() }).to_string()))
}

fn handle_rename(req: RenameReq) -> Result<(u16, String), (u16, String)> {
    let target = resolve_existing_path(&req.path).map_err(|e| (classify_path_err(&e), e))?;
    let parent = target.parent().ok_or((403, "Cannot rename root".into()))?;
    let new_name = validate_child_name(&req.new_name).map_err(|e| (400, e))?;
    let dest = parent.join(new_name);
    if is_protected_path(&dest) {
        return Err((403, "Protected system path blocked".into()));
    }
    if fs::symlink_metadata(&dest).is_ok() { return Err((409, "Destination name already exists".into())); }
    fs::rename(&target, &dest).map_err(|e| (400, format!("Rename failed: {}", e)))?;
    Ok((200, json!({ "ok": true, "path": dest.to_string_lossy() }).to_string()))
}

fn prep_copy_move(src_raw: &str, dest_raw: &str) -> Result<(PathBuf, PathBuf), (u16, String)> {
    let src = resolve_existing_path(src_raw).map_err(|e| (classify_path_err(&e), e))?;
    let dest_dir = resolve_existing_dir(dest_raw).map_err(|e| (classify_path_err(&e), e))?;
    let name = src.file_name().ok_or((400, "Invalid source".into()))?;
    let dest = dest_dir.join(name);
    if is_protected_path(&dest) {
        return Err((403, "Protected system path blocked".into()));
    }
    if fs::symlink_metadata(&dest).is_ok() { return Err((409, "Destination already exists".into())); }
    let src_u = norm_upper(&src);
    let dst_u = norm_upper(&dest_dir);
    let src_prefix = format!("{}\\", src_u.trim_end_matches('\\'));
    if src.is_dir() && (dst_u == src_u || dst_u.starts_with(&src_prefix)) {
        return Err((400, "Cannot copy or move folder into itself".into()));
    }
    Ok((src, dest))
}

fn handle_copy(req: CopyMoveReq) -> Result<(u16, String), (u16, String)> {
    let (src, dest) = prep_copy_move(&req.src, &req.dest_dir)?;
    copy_safe(&src, &dest, 0).map_err(|e| (classify_path_err(&e), e))?;
    Ok((200, json!({ "ok": true, "path": dest.to_string_lossy() }).to_string()))
}

fn handle_move(req: CopyMoveReq) -> Result<(u16, String), (u16, String)> {
    let (src, dest) = prep_copy_move(&req.src, &req.dest_dir)?;
    if fs::rename(&src, &dest).is_err() {
        copy_safe(&src, &dest, 0).map_err(|e| (classify_path_err(&e), e))?;
        delete_safe(&src, 0).map_err(|e| (classify_path_err(&e), e))?;
    }
    Ok((200, json!({ "ok": true, "path": dest.to_string_lossy() }).to_string()))
}

fn handle_delete(req: DeleteReq) -> Result<(u16, String), (u16, String)> {
    let target = resolve_existing_path(&req.path).map_err(|e| (classify_path_err(&e), e))?;
    let meta = fs::symlink_metadata(&target).map_err(|e| (404, format!("Not found: {}", e)))?;
    if meta.is_dir() {
        if !req.confirm_recursive.unwrap_or(false) {
            return Err((400, "confirm_recursive=true required for directory delete".into()));
        }
        delete_safe(&target, 0).map_err(|e| (classify_path_err(&e), e))?;
    } else {
        fs::remove_file(&target).map_err(|e| (400, format!("Delete failed: {}", e)))?;
    }
    Ok((200, r#"{"ok":true}"#.to_string()))
}

fn handle_preview(req: &HttpRequest) -> Result<(u16, String), (u16, String)> {
    let raw = req.query.get("path").ok_or((400, "Missing path".into()))?;
    let path = resolve_existing_path(raw).map_err(|e| (classify_path_err(&e), e))?;
    let (mut f, meta) = open_regular_file_no_follow(&path).map_err(|e| (classify_path_err(&e), e))?;
    let size = meta.len();
    let modified_ms = meta.modified().ok().and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map(|d| d.as_millis() as u64).unwrap_or(0);
    let mut buf = Vec::with_capacity((size as usize).min(MAX_PREVIEW_BYTES));
    (&mut f).take(MAX_PREVIEW_BYTES as u64).read_to_end(&mut buf)
        .map_err(|e| (400, format!("Read failed: {}", e)))?;
    let truncated = size > MAX_PREVIEW_BYTES as u64;
    let ctrl_count = buf.iter().filter(|&&b| b < 0x20 && !matches!(b, b'\t' | b'\n' | b'\r' | 0x0C | 0x1B)).count();
    let is_binary = buf.contains(&0) || ctrl_count > (buf.len() / 50);
    let content = if is_binary {
        String::new()
    } else {
        let mut end = buf.len();
        if truncated && end > 0 {
            let min_start = end.saturating_sub(4);
            let mut start = end;
            while start > min_start && (buf[start - 1] & 0xC0) == 0x80 {
                start -= 1;
            }
            if start > 0 && (buf[start - 1] & 0x80) != 0 {
                start -= 1;
                if std::str::from_utf8(&buf[start..]).is_err() {
                    end = start;
                }
            }
        }
        String::from_utf8_lossy(&buf[..end]).into_owned()
    };
    let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("").to_string();
    Ok((200, json!({
        "path": path.to_string_lossy(), "name": name, "size": size,
        "modified_ms": modified_ms, "is_binary": is_binary, "truncated": truncated, "content": content
    }).to_string()))
}

fn copy_safe(src: &Path, dst: &Path, depth: usize) -> Result<(), String> {
    if depth > MAX_TREE_DEPTH {
        return Err("Refusing excessive directory depth".into());
    }
    let canon = final_path_no_follow(src)?;
    if is_reparse(&canon) || is_protected_path(&canon) || is_reparse(dst) || is_protected_path(dst) {
        return Err("Refusing protected path or symlink/junction".into());
    }
    let meta = fs::symlink_metadata(&canon).map_err(|e| format!("Stat failed: {}", e))?;
    if meta.is_dir() {
        fs::create_dir(dst).map_err(|e| format!("mkdir failed: {}", e))?;
        let canon_dst = final_path_no_follow(dst)?;
        if is_reparse(&canon_dst) || is_protected_path(&canon_dst) {
            return Err("Refusing protected destination or symlink/junction".into());
        }
        for item in fs::read_dir(&canon).map_err(|e| e.to_string())?.flatten() {
            copy_safe(&item.path(), &canon_dst.join(item.file_name()), depth + 1)?;
        }
    } else {
        let (mut sf, _) = open_regular_file_no_follow(&canon)?;
        let mut df = OpenOptions::new()
            .write(true)
            .create_new(true)
            .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT)
            .open(dst)
            .map_err(|e| format!("Create destination failed: {}", e))?;
        std::io::copy(&mut sf, &mut df).map_err(|e| format!("Copy failed: {}", e))?;
    }
    Ok(())
}

fn delete_safe(target: &Path, depth: usize) -> Result<(), String> {
    if depth > MAX_TREE_DEPTH {
        return Err("Refusing excessive directory depth".into());
    }
    let canon = final_path_no_follow(target)?;
    if is_reparse(&canon) || is_protected_path(&canon) {
        return Err("Refusing protected path or symlink/junction".into());
    }
    let meta = fs::symlink_metadata(&canon).map_err(|e| e.to_string())?;
    if meta.is_dir() {
        for item in fs::read_dir(&canon).map_err(|e| e.to_string())?.flatten() {
            delete_safe(&item.path(), depth + 1)?;
        }
        fs::remove_dir(&canon).map_err(|e| format!("rmdir failed: {}", e))?;
    } else {
        fs::remove_file(&canon).map_err(|e| format!("remove failed: {}", e))?;
    }
    Ok(())
}

fn classify_category(is_dir: bool, ext: &str) -> &'static str {
    if is_dir { return "folder"; }
    match ext {
        "rs" | "kt" | "java" | "py" | "js" | "ts" | "tsx" | "c" | "cpp" | "h" | "go" | "cs"
        | "html" | "css" | "sql" | "sh" | "ps1" | "bat" | "cmd" => "code",
        "txt" | "md" | "log" | "json" | "toml" | "yaml" | "yml" | "xml" | "ini" | "conf"
        | "cfg" | "csv" | "env" => "text",
        "png" | "jpg" | "jpeg" | "gif" | "webp" | "bmp" | "svg" | "ico" => "image",
        "mp3" | "wav" | "ogg" | "flac" | "m4a" => "audio",
        "mp4" | "mkv" | "webm" | "avi" | "mov" => "video",
        "zip" | "7z" | "rar" | "tar" | "gz" | "xz" => "archive",
        "exe" | "msi" | "dll" | "sys" => "executable",
        "pdf" | "doc" | "docx" | "xls" | "xlsx" | "ppt" | "pptx" => "document",
        _ => "file",
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    #[test]
    fn test_roots_and_default_list_no_systemprofile() {
        let (code, body) = handle_roots().unwrap();
        assert_eq!(code, 200);
        let v: serde_json::Value = serde_json::from_str(&body).unwrap();
        let def_p = v.get("default_path").and_then(|x| x.as_str()).unwrap();
        let home_p = v.get("home").and_then(|x| x.as_str()).unwrap();
        assert_eq!(def_p, home_p);
        assert!(!crate::config::is_systemprofile_path(Path::new(def_p)));
        assert!(!crate::config::is_systemprofile_path(Path::new(home_p)));
        let scs = v.get("shortcuts").and_then(|x| x.as_array()).unwrap();
        assert!(!scs.is_empty());
        if norm_upper(Path::new(home_p)).len() > 3 {
            assert_eq!(scs[0].get("name").and_then(|x| x.as_str()), Some("Home"));
            assert_eq!(scs[0].get("path").and_then(|x| x.as_str()), Some(home_p));
        }
        for sc in scs {
            let sp = sc.get("path").and_then(|x| x.as_str()).unwrap();
            assert!(!crate::config::is_systemprofile_path(Path::new(sp)));
        }
        let req = HttpRequest {
            method: "GET".into(),
            path: "/api/fs/list".into(),
            query: HashMap::new(),
            headers: HashMap::new(),
            body: Vec::new(),
        };
        let (lcode, lbody) = handle_list(&req).unwrap();
        assert_eq!(lcode, 200);
        let lv: serde_json::Value = serde_json::from_str(&lbody).unwrap();
        assert_eq!(lv.get("path").and_then(|x| x.as_str()), Some(def_p));
    }
}
