use crate::autostart::{detect_startup_mode, detect_startup_mode_cached, is_autostart_enabled};
use crate::config::{constant_time_eq, detect_lan_ip, internal_iroh_secret, HostConfig};
use crate::fs_api::route_fs;
use crate::fs_transfer::{handle_fs_download, handle_fs_upload};
use crate::iroh_tunnel::IrohStatus;
use crate::manager::SessionManager;
use crate::protocol::{CreateSessionReq, SignalReq};
use crate::server_ws::{handle_rd_websocket, handle_websocket};
use crate::tailscale::{cached_tailscale_status, probe_tailscale_status};
use crate::trust;
use crate::ws::{read_http_body, read_http_headers, write_json_response, HttpRequest};
use serde_json::json;
use std::collections::HashMap;
use std::net::{IpAddr, TcpListener, TcpStream};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, RwLock};
use std::thread;
use std::time::{Duration, Instant};

const MAX_TCP_CONNS: usize = 128;
const MAX_AUTH_ENTRIES: usize = 2048;

static ACTIVE_CONNS: AtomicUsize = AtomicUsize::new(0);

pub fn has_tcp_capacity() -> bool {
    ACTIVE_CONNS.load(Ordering::Acquire) < MAX_TCP_CONNS.saturating_sub(4)
}

struct ConnGuard;
impl Drop for ConnGuard {
    fn drop(&mut self) {
        ACTIVE_CONNS.fetch_sub(1, Ordering::AcqRel);
    }
}

struct AuthLimiter {
    attempts: Mutex<HashMap<IpAddr, (u32, Instant)>>,
}

impl AuthLimiter {
    fn new() -> Self {
        Self {
            attempts: Mutex::new(HashMap::new()),
        }
    }

    fn is_blocked(&self, ip: IpAddr) -> bool {
        let mut map = self.attempts.lock().unwrap();
        if let Some((count, since)) = map.get(&ip).copied() {
            if since.elapsed() > Duration::from_secs(60) {
                map.remove(&ip);
                return false;
            }
            return count >= 10;
        }
        false
    }

    fn record_failure(&self, ip: IpAddr) {
        let mut map = self.attempts.lock().unwrap();
        let now = Instant::now();
        if !map.contains_key(&ip) && map.len() >= MAX_AUTH_ENTRIES {
            map.retain(|_, (_, since)| since.elapsed() <= Duration::from_secs(60));
            if map.len() >= MAX_AUTH_ENTRIES {
                if let Some(oldest) = map
                    .iter()
                    .min_by_key(|(_, (_, since))| *since)
                    .map(|(k, _)| *k)
                {
                    map.remove(&oldest);
                }
            }
        }
        let entry = map.entry(ip).or_insert((0, now));
        if entry.1.elapsed() > Duration::from_secs(60) {
            *entry = (1, now);
        } else {
            entry.0 += 1;
        }
    }

    fn record_success(&self, ip: IpAddr) {
        self.attempts.lock().unwrap().remove(&ip);
    }
}

pub fn bind_listener_with_fallback(
    cfg: &Arc<RwLock<HostConfig>>,
    strict_port: bool,
) -> Result<TcpListener, String> {
    let (bind, wanted) = {
        let c = cfg.read().unwrap();
        (c.bind.clone(), c.port)
    };
    match TcpListener::bind(format!("{}:{}", bind, wanted)) {
        Ok(l) => Ok(l),
        Err(e) if !strict_port && e.kind() == std::io::ErrorKind::AddrInUse => {
            for p in 9878u16..=9910 {
                if let Ok(l) = TcpListener::bind(format!("{}:{}", bind, p)) {
                    cfg.write().unwrap().port = p;
                    return Ok(l);
                }
            }
            Err(format!("Failed to bind {}:{} ({})", bind, wanted, e))
        }
        Err(e) => Err(format!("Failed to bind {}:{}: {}", bind, wanted, e)),
    }
}

pub fn run_server_with_listener(
    listener: TcpListener,
    cfg: Arc<RwLock<HostConfig>>,
    manager: Arc<SessionManager>,
    iroh: Arc<RwLock<IrohStatus>>,
) -> Result<(), String> {
    let limiter = Arc::new(AuthLimiter::new());
    for incoming in listener.incoming() {
        let Ok(stream) = incoming else { continue };
        let prev = ACTIVE_CONNS.fetch_add(1, Ordering::AcqRel);
        if prev >= MAX_TCP_CONNS {
            ACTIVE_CONNS.fetch_sub(1, Ordering::AcqRel);
            drop(stream);
            continue;
        }
        let (cfg, mgr, lim, ir) = (cfg.clone(), manager.clone(), limiter.clone(), iroh.clone());
        if thread::Builder::new().spawn(move || { let _g = ConnGuard; handle_connection(stream, cfg, mgr, lim, ir); }).is_err() {
            ACTIVE_CONNS.fetch_sub(1, Ordering::AcqRel);
        }
    }
    Ok(())
}

#[allow(dead_code)]
pub fn run_server(cfg: Arc<RwLock<HostConfig>>, manager: Arc<SessionManager>, iroh: Arc<RwLock<IrohStatus>>) -> Result<(), String> {
    let listener = bind_listener_with_fallback(&cfg, true)?;
    run_server_with_listener(listener, cfg, manager, iroh)
}

fn is_cross_site(req: &HttpRequest) -> bool {
    req.header("sec-fetch-site")
        .map(|v| v.trim().eq_ignore_ascii_case("cross-site"))
        .unwrap_or(false)
}

pub fn is_trusted_iroh_bridge(req: &HttpRequest, peer_ip: IpAddr) -> bool {
    if !peer_ip.is_loopback() {
        return false;
    }
    req.header("x-cmdlink-iroh-auth")
        .map(|v| constant_time_eq(v.trim(), internal_iroh_secret()))
        .unwrap_or(false)
}

fn handle_connection(
    mut stream: TcpStream,
    cfg: Arc<RwLock<HostConfig>>,
    mgr: Arc<SessionManager>,
    limiter: Arc<AuthLimiter>,
    iroh: Arc<RwLock<IrohStatus>>,
) {
    let _ = stream.set_nodelay(true);
    let _ = stream.set_read_timeout(Some(Duration::from_secs(10)));
    let _ = stream.set_write_timeout(Some(Duration::from_secs(15)));

    let Ok(peer_addr) = stream.peer_addr() else {
        return;
    };
    let peer_ip = peer_addr.ip();

    let Ok((mut req, pending)) = read_http_headers(&mut stream) else {
        return;
    };

    // Reject browser-initiated cross-origin / cross-site requests before reading body.
    if req.header("origin").is_some() || is_cross_site(&req) {
        write_json_response(
            &mut stream,
            403,
            "Forbidden",
            r#"{"error":"Cross-origin browser requests are not allowed"}"#,
        );
        return;
    }

    let cfg_snap = cfg.read().unwrap().clone();

    if req.method == "GET" && req.path == "/api/health" {
        let ir = iroh.read().unwrap().clone();
        let ts = cached_tailscale_status();
        let mode = detect_startup_mode_cached();
        let body = json!({
            "ok": true,
            "service": "cmdlink",
            "version": env!("CARGO_PKG_VERSION"),
            "host_name": cfg_snap.host_name,
            "iroh_node_id": ir.node_id,
            "iroh_relay_url": ir.relay_url,
            "iroh_ready": ir.ready,
            "tailscale_status": ts.status,
            "tailscale_ip": ts.ip.unwrap_or_default(),
            "tailscale_unattended": ts.unattended,
            "startup_mode": mode.as_str()
        })
        .to_string();
        write_json_response(&mut stream, 200, "OK", &body);
        return;
    }

    let trusted_iroh = is_trusted_iroh_bridge(&req, peer_ip);
    if !trusted_iroh && limiter.is_blocked(peer_ip) {
        write_json_response(
            &mut stream,
            429,
            "Too Many Requests",
            r#"{"error":"Too many invalid PIN attempts. Wait 60 seconds."}"#,
        );
        return;
    }

    if !check_auth(&req, &cfg_snap.pin) {
        if !trusted_iroh {
            limiter.record_failure(peer_ip);
        }
        write_json_response(
            &mut stream,
            401,
            "Unauthorized",
            r#"{"error":"Invalid PIN or missing authorization"}"#,
        );
        return;
    }
    if !trusted_iroh {
        limiter.record_success(peer_ip);
    }

    let policy = trust::policy_snapshot();

    if req.path == "/ws" && req.is_websocket_upgrade() {
        if !policy.allow_terminal {
            return reject_disabled(&mut stream, "Terminal access");
        }
        handle_websocket(stream, req, mgr);
        return;
    }

    if req.path == "/ws-rd" && req.is_websocket_upgrade() {
        if !policy.allow_screen {
            return reject_disabled(&mut stream, "Remote screen access");
        }
        handle_rd_websocket(stream, req, cfg_snap.host_name.clone());
        return;
    }

    if req.method == "GET" && req.path == "/api/fs/download" {
        if !policy.allow_files {
            return reject_disabled(&mut stream, "File transfer");
        }
        handle_fs_download(&mut stream, &req);
        return;
    }

    if req.method == "POST" && req.path == "/api/fs/upload" {
        if !policy.allow_files {
            return reject_disabled(&mut stream, "File transfer");
        }
        handle_fs_upload(&mut stream, &req, pending);
        return;
    }

    if read_http_body(&mut stream, &mut req, pending).is_err() {
        write_json_response(
            &mut stream,
            400,
            "Bad Request",
            r#"{"error":"Failed to read HTTP body"}"#,
        );
        return;
    }

    route_rest(&mut stream, &req, &cfg_snap, &mgr, &iroh);
}

fn reject_disabled(stream: &mut TcpStream, cap: &str) {
    let body = json!({ "error": format!("{} is disabled by host Security policy", cap) }).to_string();
    write_json_response(stream, 403, "Forbidden", &body);
}

fn check_auth(req: &HttpRequest, expected_pin: &str) -> bool {
    if let Some(auth) = req.header("authorization") {
        let token = auth
            .strip_prefix("Bearer ")
            .or_else(|| auth.strip_prefix("bearer "))
            .unwrap_or(auth)
            .trim();
        if constant_time_eq(token, expected_pin) {
            return true;
        }
    }
    if let Some(qtok) = req.query.get("token") {
        if constant_time_eq(qtok.trim(), expected_pin) {
            return true;
        }
    }
    false
}

fn route_rest(
    stream: &mut TcpStream,
    req: &HttpRequest,
    cfg: &HostConfig,
    mgr: &Arc<SessionManager>,
    iroh: &Arc<RwLock<IrohStatus>>,
) {
    let method = req.method.as_str();
    let path = req.path.as_str();
    let policy = trust::policy_snapshot();

    if method == "GET" && path == "/api/security/policy" {
        let body = serde_json::to_string(&policy).unwrap_or_else(|_| "{}".to_string());
        write_json_response(stream, 200, "OK", &body);
        return;
    }

    if path.starts_with("/api/fs/") {
        if !policy.allow_files {
            return reject_disabled(stream, "File transfer");
        }
        route_fs(stream, req);
        return;
    }

    if method == "GET" && path == "/api/verify" {
        let (ir, ts, mode) = (iroh.read().unwrap().clone(), probe_tailscale_status(), detect_startup_mode());
        let wts = crate::win_wts::current_session_entry();
        let target_mode = crate::win_wts::read_target_mode(&crate::config::config_dir()).to_config_value();
        let body = json!({
            "ok": true, "host_name": cfg.host_name, "lan_ip": detect_lan_ip(),
            "tailscale_ip": ts.ip.unwrap_or_default(), "tailscale_status": ts.status, "tailscale_unattended": ts.unattended,
            "iroh_node_id": ir.node_id, "iroh_relay_url": ir.relay_url, "iroh_ready": ir.ready,
            "startup_mode": mode.as_str(), "port": cfg.port, "autostart": is_autostart_enabled(),
            "windows_user": wts.user_name, "session_id": wts.session_id, "session_station": wts.station,
            "session_state": wts.state, "is_rdp": wts.is_rdp, "target_session_mode": target_mode,
            "can_switch_session": crate::session_broker::is_session_worker(),
            "access_mode": policy.access_mode, "allow_files": policy.allow_files,
            "allow_terminal": policy.allow_terminal, "allow_screen": policy.allow_screen,
            "version": env!("CARGO_PKG_VERSION")
        }).to_string();
        write_json_response(stream, 200, "OK", &body);
        return;
    }

    if method == "GET" && path == "/api/status" {
        let (ir, ts, mode) = (iroh.read().unwrap().clone(), probe_tailscale_status(), detect_startup_mode());
        let wts = crate::win_wts::current_session_entry();
        let target_mode = crate::win_wts::read_target_mode(&crate::config::config_dir()).to_config_value();
        let body = json!({
            "ok": true, "host_name": cfg.host_name, "version": env!("CARGO_PKG_VERSION"),
            "port": cfg.port, "lan_ip": detect_lan_ip(),
            "iroh_node_id": ir.node_id, "iroh_relay_url": ir.relay_url, "iroh_ready": ir.ready, "iroh_error": ir.error,
            "tailscale_status": ts.status, "tailscale_ip": ts.ip.unwrap_or_default(), "tailscale_auth_url": ts.auth_url,
            "tailscale_unattended": ts.unattended, "tailscale_busy_phase": ts.busy_phase,
            "tailscale_progress_pct": ts.progress_pct, "tailscale_detail": ts.detail,
            "startup_mode": mode.as_str(), "autostart": is_autostart_enabled(),
            "windows_user": wts.user_name, "session_id": wts.session_id, "session_station": wts.station,
            "session_state": wts.state, "is_rdp": wts.is_rdp, "target_session_mode": target_mode,
            "can_switch_session": crate::session_broker::is_session_worker(),
            "is_session_zero": crate::session_broker::is_session_zero(), "vdd_installed": crate::rd_vdd::is_vdd_installed(),
            "access_mode": policy.access_mode, "allow_files": policy.allow_files,
            "allow_terminal": policy.allow_terminal, "allow_screen": policy.allow_screen,
            "trusted_peers_count": policy.trusted_peers.len()
        }).to_string();
        write_json_response(stream, 200, "OK", &body);
        return;
    }

    if path.starts_with("/api/system/") {
        crate::win_wts::route_system_api(stream, req, mgr);
        return;
    }

    if (path == "/api/sessions" || path.starts_with("/api/sessions/")) && !policy.allow_terminal {
        return reject_disabled(stream, "Terminal access");
    }

    if method == "GET" && path == "/api/rd/preview" {
        if !policy.allow_screen {
            return reject_disabled(stream, "Remote screen access");
        }
        crate::rd_preview::handle_rd_preview(stream, req);
        return;
    }

    if method == "GET" && path == "/api/sessions" {
        let include_hidden = req
            .query
            .get("hidden")
            .map(|v| v == "1" || v.eq_ignore_ascii_case("true"))
            .unwrap_or(false);
        let sessions = mgr.list_all_sessions(include_hidden);
        let body = json!({ "host_name": cfg.host_name, "sessions": sessions }).to_string();
        write_json_response(stream, 200, "OK", &body);
        return;
    }

    if method == "POST" && path == "/api/sessions" {
        let parsed: Result<CreateSessionReq, _> = if req.body.is_empty() {
            serde_json::from_str("{}")
        } else {
            serde_json::from_slice(&req.body)
        };
        match parsed {
            Ok(create_req) => match mgr.create_session(create_req) {
                Ok(info) => write_json_response(stream, 201, "Created", &json!({ "session": info }).to_string()),
                Err(e) => write_json_response(stream, 400, "Bad Request", &json!({ "error": e }).to_string()),
            },
            Err(e) => {
                let msg = format!("Invalid JSON body: {}", e);
                write_json_response(stream, 400, "Bad Request", &json!({ "error": msg }).to_string());
            }
        }
        return;
    }

    if let Some(rest) = path.strip_prefix("/api/sessions/") {
        let parts: Vec<&str> = rest.split('/').collect();
        let id = parts[0];

        if method == "POST" && parts.len() == 2 && parts[1] == "attach" {
            if let Some(pid_str) = id.strip_prefix("ext-") {
                if let Ok(pid) = pid_str.parse::<u32>() {
                    match mgr.attach_pid(pid, None, None, None, true) {
                        Ok(info) => write_json_response(stream, 200, "OK", &json!({ "session": info }).to_string()),
                        Err(e) => write_json_response(stream, 400, "Bad Request", &json!({ "error": e }).to_string()),
                    }
                    return;
                }
            }
            write_json_response(stream, 400, "Bad Request", r#"{"error":"Attach requires an ext-<pid> session id"}"#);
            return;
        }

        if method == "POST" && parts.len() == 2 && parts[1] == "focus" {
            match mgr.focus_session(id) {
                Ok(()) => write_json_response(stream, 200, "OK", r#"{"ok":true}"#),
                Err(e) => write_json_response(stream, 400, "Bad Request", &json!({ "error": e }).to_string()),
            }
            return;
        }

        if method == "POST" && parts.len() == 2 && parts[1] == "signal" {
            let sig = serde_json::from_slice::<SignalReq>(&req.body)
                .map(|r| r.signal)
                .unwrap_or_else(|_| "ctrl_c".to_string());
            match mgr.send_signal(id, &sig) {
                Ok(()) => write_json_response(stream, 200, "OK", r#"{"ok":true}"#),
                Err(e) => write_json_response(stream, 400, "Bad Request", &json!({ "error": e }).to_string()),
            }
            return;
        }

        if method == "DELETE" && parts.len() == 1 {
            let kill_ext = req
                .query
                .get("kill")
                .map(|v| v == "1" || v.eq_ignore_ascii_case("true"))
                .unwrap_or(false);
            match mgr.close_session(id, kill_ext) {
                Ok(()) => write_json_response(stream, 200, "OK", r#"{"ok":true}"#),
                Err(e) => {
                    let body = json!({ "error": e }).to_string();
                    let (code, reason) = if e.contains("Administrator") {
                        (403, "Forbidden")
                    } else if e.contains("not found") {
                        (404, "Not Found")
                    } else {
                        (400, "Bad Request")
                    };
                    write_json_response(stream, code, reason, &body);
                }
            }
            return;
        }
    }

    write_json_response(stream, 404, "Not Found", r#"{"error":"Route not found"}"#);
}
