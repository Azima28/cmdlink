use serde::{Deserialize, Serialize};
use std::fs;
use std::net::UdpSocket;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use windows_sys::Win32::Storage::FileSystem::GetLogicalDrives;

pub const DEFAULT_PORT: u16 = 9876;
pub const DISCOVERY_PORT: u16 = 9877;

static CONFIG_DIR_OVERRIDE: OnceLock<PathBuf> = OnceLock::new();
static USER_HOME_OVERRIDE: OnceLock<PathBuf> = OnceLock::new();

pub fn set_config_dir_override(dir: PathBuf) {
    if !dir.as_os_str().is_empty() {
        let _ = CONFIG_DIR_OVERRIDE.set(dir);
    }
}

pub fn set_user_home_override(dir: PathBuf) {
    if !dir.as_os_str().is_empty() {
        let _ = USER_HOME_OVERRIDE.set(dir);
    }
}

pub fn has_config_dir_override() -> bool {
    CONFIG_DIR_OVERRIDE.get().is_some()
}

pub fn is_systemprofile_path(p: &Path) -> bool {
    let mut s = p.to_string_lossy().replace('/', "\\").to_ascii_lowercase();
    while s.len() > 3 && s.ends_with('\\') {
        s.pop();
    }
    s.contains("\\windows\\system32\\config\\")
        || s.contains("\\windows\\syswow64\\config\\")
        || s.ends_with("\\windows\\system32\\config")
        || s.ends_with("\\windows\\syswow64\\config")
        || s.ends_with("\\systemprofile")
        || s.ends_with("\\localservice")
        || s.ends_with("\\networkservice")
}

pub fn resolve_default_drive_root() -> PathBuf {
    let c_root = PathBuf::from("C:\\");
    if c_root.is_dir() {
        return c_root;
    }
    let mask = unsafe { GetLogicalDrives() };
    for bit in 2..26u8 {
        if (mask & (1u32 << bit)) != 0 {
            let p = PathBuf::from(format!("{}:\\", (b'A' + bit) as char));
            if p.is_dir() {
                return p;
            }
        }
    }
    for bit in 0..2u8 {
        if (mask & (1u32 << bit)) != 0 {
            let p = PathBuf::from(format!("{}:\\", (b'A' + bit) as char));
            if p.is_dir() {
                return p;
            }
        }
    }
    c_root
}

fn is_valid_user_home_dir(p: &Path) -> bool {
    p.is_dir() && !is_systemprofile_path(p)
}

fn resolve_user_home_from(
    explicit_override: Option<&Path>,
    cfg_dir: &Path,
    active_console_home: Option<&Path>,
    env_userprofile: Option<&Path>,
) -> PathBuf {
    if let Some(dir) = explicit_override {
        if is_valid_user_home_dir(dir) {
            return dir.to_path_buf();
        }
    }
    let is_dot_cmdlink = cfg_dir
        .file_name()
        .and_then(|n| n.to_str())
        .map(|n| n.eq_ignore_ascii_case(".cmdlink"))
        .unwrap_or(false);
    if is_dot_cmdlink {
        if let Some(parent) = cfg_dir.parent() {
            if is_valid_user_home_dir(parent) {
                return parent.to_path_buf();
            }
        }
    }
    if let Some(dir) = active_console_home {
        if is_valid_user_home_dir(dir) {
            return dir.to_path_buf();
        }
    }
    if let Some(dir) = env_userprofile {
        if is_valid_user_home_dir(dir) {
            return dir.to_path_buf();
        }
    }
    resolve_default_drive_root()
}

pub fn resolve_user_home() -> PathBuf {
    let cfg = config_dir();
    let active = crate::session_broker::query_active_console_user_home();
    let env_up = std::env::var_os("USERPROFILE").map(PathBuf::from);
    resolve_user_home_from(
        USER_HOME_OVERRIDE.get().map(PathBuf::as_path),
        &cfg,
        active.as_deref(),
        env_up.as_deref(),
    )
}

pub fn config_dir() -> PathBuf {
    if let Some(dir) = CONFIG_DIR_OVERRIDE.get() {
        return dir.clone();
    }
    if let Some(uh) = USER_HOME_OVERRIDE.get() {
        if !is_systemprofile_path(uh) {
            return uh.join(".cmdlink");
        }
    }
    if let Some(up) = std::env::var_os("USERPROFILE").map(PathBuf::from) {
        if !is_systemprofile_path(&up) {
            return up.join(".cmdlink");
        }
    }
    if let Some(uh) = crate::session_broker::query_active_console_user_home() {
        if !is_systemprofile_path(&uh) {
            return uh.join(".cmdlink");
        }
    }
    let base = std::env::var_os("USERPROFILE")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."));
    base.join(".cmdlink")
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HostConfig {
    pub pin: String,
    pub port: u16,
    pub bind: String,
    pub host_name: String,
    #[serde(default)]
    pub custom_relay_url: String,
}

impl HostConfig {
    pub fn config_path() -> PathBuf {
        config_dir().join("config.json")
    }

    pub fn load_or_create(
        port_override: Option<u16>,
        bind_override: Option<String>,
        pin_override: Option<String>,
        reset_pin: bool,
    ) -> Self {
        let path = Self::config_path();
        let mut cfg = if let Ok(raw) = fs::read_to_string(&path) {
            serde_json::from_str::<HostConfig>(&raw).unwrap_or_else(|_| Self::fresh())
        } else {
            Self::fresh()
        };

        let mut dirty = !path.exists();

        if cfg.port == 8765 && port_override.is_none() {
            cfg.port = DEFAULT_PORT;
            dirty = true;
        }
        if reset_pin || cfg.pin.len() < 4 {
            cfg.pin = generate_pin();
            dirty = true;
        }
        if let Some(p) = pin_override {
            let trimmed = p.trim().to_string();
            if trimmed.len() >= 4 {
                cfg.pin = trimmed;
                dirty = true;
            }
        }
        if let Some(port) = port_override {
            cfg.port = port;
            dirty = true;
        }
        if let Some(bind) = bind_override {
            cfg.bind = bind;
            dirty = true;
        }
        if cfg.host_name.is_empty() {
            cfg.host_name = detect_hostname();
            dirty = true;
        }

        if dirty {
            cfg.save();
        }

        cfg
    }

    pub fn save(&self) {
        let path = Self::config_path();
        if let Some(parent) = path.parent() {
            let _ = fs::create_dir_all(parent);
        }
        if let Ok(json) = serde_json::to_string_pretty(self) {
            let _ = fs::write(&path, json);
        }
    }

    pub fn parsed_custom_relay(&self) -> Option<iroh::RelayUrl> {
        let s = self.custom_relay_url.trim();
        if s.is_empty() {
            return None;
        }
        s.parse::<iroh::RelayUrl>()
            .ok()
            .filter(|u| u.scheme() == "https" && u.has_host())
    }

    pub fn pair_uri(
        &self,
        iroh_id: &str,
        relay_url: &str,
        lan_ip: &str,
        ts_ip: Option<&str>,
    ) -> String {
        let custom = self.parsed_custom_relay().map(|u| u.to_string());
        let eff_relay = if !relay_url.trim().is_empty() {
            relay_url.trim()
        } else {
            custom.as_deref().unwrap_or("")
        };
        let enc_name = percent_encode_simple(&self.host_name);
        let enc_iroh = percent_encode_simple(iroh_id);
        let enc_relay = percent_encode_simple(eff_relay);
        let enc_lan = percent_encode_simple(lan_ip);
        let enc_ts = percent_encode_simple(ts_ip.unwrap_or(""));
        let enc_pin = percent_encode_simple(&self.pin);
        format!(
            "cmdlink://pair?name={}&iroh={}&relay={}&lan={}&ts={}&port={}&pin={}",
            enc_name, enc_iroh, enc_relay, enc_lan, enc_ts, self.port, enc_pin
        )
    }

    fn fresh() -> Self {
        Self {
            pin: generate_pin(),
            port: DEFAULT_PORT,
            bind: "0.0.0.0".to_string(),
            host_name: detect_hostname(),
            custom_relay_url: String::new(),
        }
    }
}

pub fn generate_pin() -> String {
    let mut bytes = [0u8; 4];
    if getrandom::getrandom(&mut bytes).is_ok() {
        let num = u32::from_le_bytes(bytes) % 1_000_000;
        format!("{:06}", num)
    } else {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.subsec_nanos())
            .unwrap_or(482917);
        format!("{:06}", nanos % 1_000_000)
    }
}

pub fn detect_hostname() -> String {
    std::env::var("COMPUTERNAME")
        .or_else(|_| std::env::var("HOSTNAME"))
        .unwrap_or_else(|_| "Windows-PC".to_string())
}

pub fn detect_lan_ip() -> String {
    if let Ok(sock) = UdpSocket::bind("0.0.0.0:0") {
        if sock.connect("8.8.8.8:80").is_ok() {
            if let Ok(addr) = sock.local_addr() {
                return addr.ip().to_string();
            }
        }
    }
    "127.0.0.1".to_string()
}

pub fn constant_time_eq(a: &str, b: &str) -> bool {
    let ab = a.as_bytes();
    let bb = b.as_bytes();
    let max_len = ab.len().max(bb.len());
    let mut diff: u8 = if ab.len() == bb.len() { 0 } else { 1 };
    for i in 0..max_len {
        let x = ab.get(i).copied().unwrap_or(0);
        let y = bb.get(i).copied().unwrap_or(0);
        diff |= x ^ y;
    }
    std::hint::black_box(diff) == 0
}

static INTERNAL_IROH_SECRET: OnceLock<String> = OnceLock::new();

pub fn internal_iroh_secret() -> &'static str {
    INTERNAL_IROH_SECRET.get_or_init(|| {
        use std::fmt::Write as _;
        let mut bytes = [0u8; 32];
        if getrandom::getrandom(&mut bytes).is_err() {
            let nanos = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0);
            for (i, b) in bytes.iter_mut().enumerate() {
                *b = ((nanos >> ((i % 16) * 8)) as u8)
                    ^ (std::process::id() as u8).wrapping_mul(i as u8 + 1);
            }
        }
        let mut s = String::with_capacity(64);
        for b in bytes {
            let _ = write!(s, "{:02x}", b);
        }
        s
    })
}

pub fn percent_encode_simple(s: &str) -> String {
    use std::fmt::Write as _;
    let mut out = String::with_capacity(s.len());
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') {
            out.push(b as char);
        } else {
            let _ = write!(out, "%{:02X}", b);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_custom_relay_url_validation_and_qr() {
        let mut cfg: HostConfig =
            serde_json::from_str(r#"{"pin":"123456","port":9876,"bind":"0.0.0.0","host_name":"PC"}"#).unwrap();
        assert_eq!(cfg.custom_relay_url, "");
        assert!(cfg.parsed_custom_relay().is_none());

        cfg.custom_relay_url = "http://insecure.example.com".to_string();
        assert!(cfg.parsed_custom_relay().is_none());

        cfg.custom_relay_url = "https://relay.example.com".to_string();
        assert!(cfg.parsed_custom_relay().is_some());
        let uri = cfg.pair_uri("node1", "", "192.168.1.5", None);
        assert!(uri.contains("relay=https%3A%2F%2Frelay.example.com%2F"), "uri={}", uri);
    }

    #[test]
    fn test_is_systemprofile_path() {
        assert!(is_systemprofile_path(Path::new(r"C:\Windows\System32\config\systemprofile")));
        assert!(is_systemprofile_path(Path::new(r"C:\WINDOWS\System32\config\systemprofile\")));
        assert!(is_systemprofile_path(Path::new("c:/windows/syswow64/config/systemprofile")));
        assert!(is_systemprofile_path(Path::new(r"C:\Windows\ServiceProfiles\LocalService")));
        assert!(is_systemprofile_path(Path::new(r"C:\Windows\ServiceProfiles\NetworkService")));
        assert!(!is_systemprofile_path(Path::new(r"C:\Users\alice")));
        assert!(!is_systemprofile_path(Path::new(r"C:\Users\systemprofile_admin")));
    }

    #[test]
    fn test_resolve_user_home_and_drive_root() {
        let base = std::env::temp_dir().join(format!("cmdlink_cfg_test_{}", std::process::id()));
        let u1 = base.join("u1");
        let u2 = base.join("u2");
        let u2_cfg = u2.join(".cmdlink");
        let u3 = base.join("u3");
        let u4 = base.join("u4");
        let prog_cfg = base.join("ProgramData").join("CmdLink");
        for d in [&u1, &u2_cfg, &u3, &u4, &prog_cfg] {
            let _ = fs::create_dir_all(d);
        }
        let sys_prof = Path::new(r"C:\Windows\System32\config\systemprofile");

        assert_eq!(resolve_user_home_from(Some(&u1), &u2_cfg, Some(&u3), Some(&u4)), u1);
        assert_eq!(resolve_user_home_from(Some(sys_prof), &u2_cfg, Some(&u3), Some(&u4)), u2);
        assert_eq!(resolve_user_home_from(None, &prog_cfg, Some(&u3), Some(&u4)), u3);
        assert_eq!(resolve_user_home_from(None, &prog_cfg, Some(sys_prof), Some(&u4)), u4);
        assert_eq!(
            resolve_user_home_from(Some(sys_prof), &prog_cfg, Some(sys_prof), Some(sys_prof)),
            resolve_default_drive_root()
        );
        let root = resolve_default_drive_root();
        assert!(root.is_dir());
        assert!(root.to_string_lossy().ends_with('\\'));

        let _ = fs::remove_dir_all(&base);
    }
}
