use std::fs::{self, OpenOptions};
use std::io::{ErrorKind, Write};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use iroh::{EndpointId, SecretKey};

static IDENTITY_KEY: Mutex<Option<SecretKey>> = Mutex::new(None);

fn resolve_key_file(raw_path: &str) -> Result<PathBuf, String> {
    let trimmed = raw_path.trim();
    if trimmed.is_empty() {
        return Err("Identity key path cannot be empty".to_string());
    }
    let path = Path::new(trimmed);
    if path.is_dir() || trimmed.ends_with('/') || trimmed.ends_with('\\') {
        Ok(path.join("iroh.key"))
    } else {
        Ok(path.to_path_buf())
    }
}

fn read_secret_key_if_present(key_file: &Path) -> Result<Option<SecretKey>, String> {
    match fs::read(key_file) {
        Ok(bytes) => {
            if bytes.is_empty() {
                return Ok(None);
            }
            if bytes.len() != 32 {
                return Err(format!(
                    "Invalid identity key length in {}: expected 32 bytes, found {}",
                    key_file.display(),
                    bytes.len()
                ));
            }
            let mut arr = [0u8; 32];
            arr.copy_from_slice(&bytes);
            Ok(Some(SecretKey::from_bytes(&arr)))
        }
        Err(err) if err.kind() == ErrorKind::NotFound => Ok(None),
        Err(err) => Err(format!(
            "Failed to read identity key {}: {err}",
            key_file.display()
        )),
    }
}

fn write_secret_key_atomic(key_file: &Path, key: &SecretKey) -> Result<(), String> {
    if let Some(parent) = key_file.parent() {
        if !parent.as_os_str().is_empty() {
            fs::create_dir_all(parent).map_err(|e| {
                format!(
                    "Failed to create identity directory {}: {e}",
                    parent.display()
                )
            })?;
        }
    }

    let file_name = key_file
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("iroh.key");
    let tmp_path = key_file.with_file_name(format!(".{file_name}.tmp.{}", std::process::id()));

    let write_res = (|| -> std::io::Result<()> {
        let mut opts = OpenOptions::new();
        opts.write(true).create(true).truncate(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            opts.mode(0o600);
        }
        let mut file = opts.open(&tmp_path)?;
        file.write_all(&key.to_bytes())?;
        let _ = file.sync_all();
        drop(file);
        fs::rename(&tmp_path, key_file)?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = fs::set_permissions(key_file, fs::Permissions::from_mode(0o600));
        }
        Ok(())
    })();

    if let Err(err) = write_res {
        let _ = fs::remove_file(&tmp_path);
        return Err(format!(
            "Failed to persist identity key {}: {err}",
            key_file.display()
        ));
    }
    Ok(())
}

fn load_or_create_secret_key(key_file: &Path) -> Result<SecretKey, String> {
    if let Some(existing) = read_secret_key_if_present(key_file)? {
        return Ok(existing);
    }
    let key = SecretKey::generate();
    write_secret_key_atomic(key_file, &key)?;
    Ok(key)
}

pub fn init_identity(
    key_path: &str,
    active_endpoint_id: Option<EndpointId>,
    endpoint_binding_started: bool,
) -> Result<String, String> {
    let key_file = resolve_key_file(key_path)?;
    let mut guard = IDENTITY_KEY.lock().unwrap_or_else(|e| e.into_inner());

    if let Some(ep_id) = active_endpoint_id {
        if guard.as_ref().is_some_and(|k| k.public() == ep_id) {
            return Ok(ep_id.to_string());
        }
        if let Some(disk_key) = read_secret_key_if_present(&key_file)? {
            if disk_key.public() == ep_id {
                *guard = Some(disk_key);
                return Ok(ep_id.to_string());
            }
        }
        return Err("Iroh endpoint already bound before nativeInitIdentity".to_string());
    }

    if endpoint_binding_started {
        if let Some(existing) = guard.as_ref() {
            return Ok(existing.public().to_string());
        }
        return Err("Iroh endpoint initialization already in progress".to_string());
    }

    let key = load_or_create_secret_key(&key_file)?;
    let pub_hex = key.public().to_string();
    *guard = Some(key);
    Ok(pub_hex)
}

pub fn current_identity_key() -> Option<SecretKey> {
    IDENTITY_KEY
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .clone()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_test_dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "cmdlink_p2p_{name}_{}_{}",
            std::process::id(),
            SecretKey::generate().public().fmt_short()
        ));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn resolves_directory_and_file_paths() {
        let dir = temp_test_dir("resolve");
        let dir_str = dir.to_string_lossy().to_string();
        assert_eq!(resolve_key_file(&dir_str).unwrap(), dir.join("iroh.key"));

        let file_path = dir.join("custom.key");
        let file_str = file_path.to_string_lossy().to_string();
        assert_eq!(resolve_key_file(&file_str).unwrap(), file_path);

        assert!(resolve_key_file("   ").is_err());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn creates_and_reloads_persistent_32_byte_key() {
        let dir = temp_test_dir("persist");
        let key_path = dir.join("nested").join("iroh.key");

        let k1 = load_or_create_secret_key(&key_path).unwrap();
        let raw = fs::read(&key_path).unwrap();
        assert_eq!(raw.len(), 32);

        let k2 = load_or_create_secret_key(&key_path).unwrap();
        assert_eq!(k1.public(), k2.public());
        assert_eq!(k1.public().to_string().len(), 64);

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn rejects_corrupt_non_empty_key_file() {
        let dir = temp_test_dir("corrupt");
        let key_path = dir.join("iroh.key");
        fs::write(&key_path, b"short-bad-data").unwrap();

        let res = load_or_create_secret_key(&key_path);
        assert!(res.is_err());
        assert_eq!(fs::read(&key_path).unwrap(), b"short-bad-data");

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn handles_empty_truncated_key_file_by_regenerating() {
        let dir = temp_test_dir("empty");
        let key_path = dir.join("iroh.key");
        fs::write(&key_path, b"").unwrap();

        let key = load_or_create_secret_key(&key_path).unwrap();
        assert_eq!(fs::read(&key_path).unwrap(), key.to_bytes());

        let _ = fs::remove_dir_all(&dir);
    }
}
