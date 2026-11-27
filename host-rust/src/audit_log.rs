use crate::config::config_dir;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::fmt::Write as _;
use std::fs::{self, File, OpenOptions};
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{SystemTime, UNIX_EPOCH};

pub const MAX_AUDIT_LOG_BYTES: u64 = 5 * 1024 * 1024;
const GENESIS_HASH: &str = "0000000000000000000000000000000000000000000000000000000000000000";
static AUDIT_LOCK: Mutex<()> = Mutex::new(());

#[derive(Serialize)]
struct CanonicalEntry<'a> { ts_ms: u64, event: &'a str, peer: &'a str, detail: &'a str, prev_hash: &'a str }

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct AuditEntry {
    pub ts_ms: u64, pub event: String, pub peer: String, pub detail: String, pub prev_hash: String, pub hash: String,
}

pub fn audit_log_path() -> PathBuf { config_dir().join("audit.jsonl") }
pub fn log_event(event: &str, peer: &str, detail: &str) {
    let _ = append_event_to(&audit_log_path(), event, peer, detail, MAX_AUDIT_LOG_BYTES);
}

fn clean_field(s: &str, max_len: usize) -> String {
    s.chars().map(|c| if c.is_control() { ' ' } else { c }).take(max_len).collect()
}

fn sha256_hex(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(64);
    for b in Sha256::digest(bytes) { let _ = write!(out, "{:02x}", b); }
    out
}

fn entry_hash(ts_ms: u64, event: &str, peer: &str, detail: &str, prev_hash: &str) -> String {
    let raw = serde_json::to_vec(&CanonicalEntry { ts_ms, event, peer, detail, prev_hash }).unwrap_or_default();
    sha256_hex(&raw)
}

fn read_last_hash(path: &Path) -> String {
    let Ok(mut f) = File::open(path) else { return GENESIS_HASH.into(); };
    let len = f.metadata().map(|m| m.len()).unwrap_or(0);
    if len == 0 || f.seek(SeekFrom::Start(len.saturating_sub(16 * 1024))).is_err() {
        return GENESIS_HASH.into();
    }
    let mut buf = Vec::new();
    if f.read_to_end(&mut buf).is_err() { return GENESIS_HASH.into(); }
    if let Some(last) = String::from_utf8_lossy(&buf).lines().rev().find(|l| !l.trim().is_empty()) {
        if let Ok(e) = serde_json::from_str::<AuditEntry>(last) { return e.hash; }
        return sha256_hex(last.as_bytes());
    }
    GENESIS_HASH.into()
}

pub fn append_event_to(path: &Path, event: &str, peer: &str, detail: &str, max_bytes: u64) -> Result<(), String> {
    let _guard = AUDIT_LOCK.lock().unwrap();
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|e| format!("create audit dir: {}", e))?;
    }
    if fs::metadata(path).map(|m| m.len() >= max_bytes).unwrap_or(false) {
        let rotated = path.with_file_name("audit.1.jsonl");
        let _ = fs::remove_file(&rotated);
        let _ = fs::rename(path, &rotated);
    }
    let prev_hash = read_last_hash(path);
    let ts_ms = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_millis() as u64).unwrap_or(0);
    let (ev, pr, dt) = (clean_field(event, 64), clean_field(peer, 128), clean_field(detail, 512));
    let hash = entry_hash(ts_ms, &ev, &pr, &dt, &prev_hash);
    let entry = AuditEntry { ts_ms, event: ev, peer: pr, detail: dt, prev_hash, hash };
    let line = serde_json::to_string(&entry).map_err(|e| format!("serialize audit: {}", e))?;
    let mut f = OpenOptions::new().create(true).append(true).open(path).map_err(|e| format!("open audit: {}", e))?;
    writeln!(f, "{}", line).map_err(|e| format!("write audit: {}", e))
}

#[cfg(test)]
pub fn verify_chain(path: &Path) -> Result<usize, String> {
    use std::io::{BufRead, BufReader};
    let reader = BufReader::new(File::open(path).map_err(|e| format!("open audit: {}", e))?);
    let mut expected_prev = GENESIS_HASH.to_string();
    let mut count = 0usize;
    for (idx, line_res) in reader.lines().enumerate() {
        let line = line_res.map_err(|e| format!("read line {}: {}", idx + 1, e))?;
        if line.trim().is_empty() { continue; }
        let e: AuditEntry = serde_json::from_str(&line).map_err(|err| format!("parse line {}: {}", idx + 1, err))?;
        if e.prev_hash != expected_prev {
            return Err(format!("Chain broken at line {}: prev_hash mismatch", idx + 1));
        }
        if entry_hash(e.ts_ms, &e.event, &e.peer, &e.detail, &e.prev_hash) != e.hash {
            return Err(format!("Tampered entry at line {}: hash mismatch", idx + 1));
        }
        expected_prev = e.hash;
        count += 1;
    }
    Ok(count)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_audit_chain_integrity_tamper_and_rotation() {
        let dir = std::env::temp_dir().join(format!("cmdlink_audit_test_{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let log_path = dir.join("audit.jsonl");

        append_event_to(&log_path, "rd_connect", "peer-1", "Pixel 9", MAX_AUDIT_LOG_BYTES).unwrap();
        append_event_to(&log_path, "consent_allow", "peer-1", "ok", MAX_AUDIT_LOG_BYTES).unwrap();
        append_event_to(&log_path, "privacy_toggle", "peer-1", "enabled=true", MAX_AUDIT_LOG_BYTES).unwrap();
        append_event_to(&log_path, "rd_disconnect", "peer-1", "closed", MAX_AUDIT_LOG_BYTES).unwrap();
        assert_eq!(verify_chain(&log_path).unwrap(), 4);

        let tampered = fs::read_to_string(&log_path).unwrap().replacen("Pixel 9", "Evil 9", 1);
        let bad_path = dir.join("bad.jsonl");
        fs::write(&bad_path, tampered).unwrap();
        assert!(verify_chain(&bad_path).is_err());

        append_event_to(&log_path, "file_upload", "peer-1", "doc.txt", 10).unwrap();
        assert!(dir.join("audit.1.jsonl").exists());
        assert_eq!(verify_chain(&dir.join("audit.1.jsonl")).unwrap(), 4);
        assert_eq!(verify_chain(&log_path).unwrap(), 1);
        let _ = fs::remove_dir_all(&dir);
    }
}
