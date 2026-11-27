use crate::config::config_dir;
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::PathBuf;
use std::sync::{Mutex, OnceLock, RwLock};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

const POLICY_RELOAD_TTL: Duration = Duration::from_secs(1);

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct TrustedPeer {
    pub node_id: String,
    pub label: String,
    pub added_epoch_s: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct HostSecurityPolicy {
    pub access_mode: String,
    pub allow_files: bool,
    pub allow_terminal: bool,
    pub allow_screen: bool,
    pub trusted_peers: Vec<TrustedPeer>,
    pub revoked_peers: Vec<String>,
}

impl Default for HostSecurityPolicy {
    fn default() -> Self {
        Self {
            access_mode: "personal".to_string(),
            allow_files: true,
            allow_terminal: true,
            allow_screen: true,
            trusted_peers: Vec::new(),
            revoked_peers: Vec::new(),
        }
    }
}

impl HostSecurityPolicy {
    fn normalize(&mut self) {
        self.access_mode = if self.access_mode.eq_ignore_ascii_case("guest") {
            "guest".to_string()
        } else {
            "personal".to_string()
        };
    }
}

struct CachedPolicy {
    policy: HostSecurityPolicy,
    mtime: Option<SystemTime>,
    checked_at: Instant,
}

static POLICY_CACHE: OnceLock<RwLock<CachedPolicy>> = OnceLock::new();
static POLICY_IO_LOCK: Mutex<()> = Mutex::new(());

pub fn policy_path() -> PathBuf {
    config_dir().join("security.json")
}

fn read_disk_with_mtime() -> (HostSecurityPolicy, Option<SystemTime>) {
    let path = policy_path();
    let mtime = fs::metadata(&path).ok().and_then(|m| m.modified().ok());
    let mut policy = fs::read_to_string(&path)
        .ok()
        .and_then(|raw| serde_json::from_str::<HostSecurityPolicy>(&raw).ok())
        .unwrap_or_default();
    policy.normalize();
    (policy, mtime)
}

fn cache() -> &'static RwLock<CachedPolicy> {
    POLICY_CACHE.get_or_init(|| {
        let (policy, mtime) = read_disk_with_mtime();
        RwLock::new(CachedPolicy { policy, mtime, checked_at: Instant::now() })
    })
}

fn now_epoch_s() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

pub fn load() -> HostSecurityPolicy {
    let (policy, mtime) = read_disk_with_mtime();
    let mut g = cache().write().unwrap();
    g.policy = policy.clone();
    g.mtime = mtime;
    g.checked_at = Instant::now();
    policy
}

pub fn policy_snapshot() -> HostSecurityPolicy {
    {
        let g = cache().read().unwrap();
        if g.checked_at.elapsed() < POLICY_RELOAD_TTL {
            return g.policy.clone();
        }
    }
    let disk_mtime = fs::metadata(policy_path()).ok().and_then(|m| m.modified().ok());
    let mut g = cache().write().unwrap();
    g.checked_at = Instant::now();
    if disk_mtime != g.mtime {
        let (policy, mtime) = read_disk_with_mtime();
        g.policy = policy;
        g.mtime = mtime;
    }
    g.policy.clone()
}

pub fn save(policy: &HostSecurityPolicy) {
    let mut clean = policy.clone();
    clean.normalize();
    let path = policy_path();
    if let Some(parent) = path.parent() {
        let _ = fs::create_dir_all(parent);
    }
    if let Ok(json) = serde_json::to_string_pretty(&clean) {
        let tmp = path.with_extension("json.tmp");
        if fs::write(&tmp, &json).is_ok() && fs::rename(&tmp, &path).is_ok() {
            // Atomic rename succeeded
        } else {
            let _ = fs::remove_file(&tmp);
            let _ = fs::write(&path, &json);
        }
    }
    let mtime = fs::metadata(&path).ok().and_then(|m| m.modified().ok());
    let mut g = cache().write().unwrap();
    g.policy = clean;
    g.mtime = mtime;
    g.checked_at = Instant::now();
}

pub fn is_peer_revoked(node_id: &str) -> bool {
    let id = node_id.trim();
    if id.is_empty() {
        return false;
    }
    policy_snapshot().revoked_peers.iter().any(|p| p == id)
}

pub fn add_or_touch_peer(node_id: &str, label: &str) -> bool {
    let id = node_id.trim();
    if id.is_empty() {
        return false;
    }
    let clean_label = match label.trim() {
        "" => "Iroh Peer",
        t => t,
    };
    let now = now_epoch_s();
    let _io = POLICY_IO_LOCK.lock().unwrap();
    let mut policy = load();
    if policy.revoked_peers.iter().any(|p| p == id) {
        return false;
    }
    let mut changed = false;
    if let Some(peer) = policy.trusted_peers.iter_mut().find(|p| p.node_id == id) {
        if peer.label != clean_label && clean_label != "Android Peer" {
            peer.label = clean_label.to_string();
            changed = true;
        }
        if now.saturating_sub(peer.added_epoch_s) >= 60 {
            peer.added_epoch_s = now;
            changed = true;
        }
    } else {
        if policy.trusted_peers.len() >= 64 {
            policy.trusted_peers.remove(0);
        }
        policy.trusted_peers.push(TrustedPeer {
            node_id: id.to_string(),
            label: clean_label.to_string(),
            added_epoch_s: now,
        });
        changed = true;
    }
    if changed {
        save(&policy);
    }
    true
}

pub fn revoke_peer(node_id: &str) -> bool {
    let id = node_id.trim();
    if id.is_empty() {
        return false;
    }
    let was_trusted = {
        let _io = POLICY_IO_LOCK.lock().unwrap();
        let mut policy = load();
        let before = policy.trusted_peers.len();
        policy.trusted_peers.retain(|p| p.node_id != id);
        let wt = policy.trusted_peers.len() != before;
        if !policy.revoked_peers.iter().any(|r| r == id) {
            if policy.revoked_peers.len() >= 256 {
                policy.revoked_peers.remove(0);
            }
            policy.revoked_peers.push(id.to_string());
        }
        save(&policy);
        wt
    };
    crate::audit_log::log_event("peer_revoke", id, "revoked");
    crate::iroh_tunnel::disconnect_peer(id);
    crate::rd_session::disconnect_peer(id);
    was_trusted
}

pub fn clear_peers() {
    {
        let _io = POLICY_IO_LOCK.lock().unwrap();
        let mut policy = load();
        for p in policy.trusted_peers.drain(..) {
            if !policy.revoked_peers.iter().any(|r| r == &p.node_id) {
                if policy.revoked_peers.len() >= 256 {
                    policy.revoked_peers.remove(0);
                }
                policy.revoked_peers.push(p.node_id);
            }
        }
        save(&policy);
    }
    crate::audit_log::log_event("peers_cleared", "host_ui", "all_revoked");
    crate::iroh_tunnel::disconnect_all_peers();
    crate::rd_session::disconnect_all_sessions();
}

pub fn clear_revoked_peers() {
    let _io = POLICY_IO_LOCK.lock().unwrap();
    let mut policy = load();
    if !policy.revoked_peers.is_empty() {
        policy.revoked_peers.clear();
        save(&policy);
    }
}

pub fn set_mode(mode: &str) {
    let _io = POLICY_IO_LOCK.lock().unwrap();
    let mut policy = load();
    policy.access_mode = if mode.trim().eq_ignore_ascii_case("guest") {
        "guest".to_string()
    } else {
        "personal".to_string()
    };
    save(&policy);
}

pub fn toggle_flag(flag: &str) -> bool {
    let _io = POLICY_IO_LOCK.lock().unwrap();
    let mut policy = load();
    let next = match flag.trim().to_ascii_lowercase().as_str() {
        "files" | "allow_files" => { policy.allow_files = !policy.allow_files; policy.allow_files }
        "terminal" | "allow_terminal" => { policy.allow_terminal = !policy.allow_terminal; policy.allow_terminal }
        "screen" | "allow_screen" => { policy.allow_screen = !policy.allow_screen; policy.allow_screen }
        _ => return false,
    };
    save(&policy);
    next
}
