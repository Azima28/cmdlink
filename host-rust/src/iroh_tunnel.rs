use crate::config::{config_dir, constant_time_eq, internal_iroh_secret, HostConfig};
use iroh::endpoint::{presets, Connection, RecvStream, SendStream};
use iroh::{Endpoint, EndpointAddr, EndpointId, RelayMap, RelayMode, SecretKey, Watcher};
use iroh_mdns_address_lookup::MdnsAddressLookup;
use std::collections::{HashMap, HashSet};
use std::fs;
use std::sync::{Arc, Mutex, OnceLock, RwLock};
use std::thread;
use std::time::{Duration, Instant};
use tokio::io::AsyncWriteExt;
use tokio::sync::Semaphore;

static ACTIVE_CONNS: OnceLock<Mutex<Vec<Connection>>> = OnceLock::new();
static ACTIVE_LIMITER: OnceLock<Arc<EndpointRateLimiter>> = OnceLock::new();

fn active_conns() -> &'static Mutex<Vec<Connection>> {
    ACTIVE_CONNS.get_or_init(|| Mutex::new(Vec::new()))
}

pub fn disconnect_peer(node_id: &str) {
    let Ok(id) = node_id.trim().parse::<EndpointId>() else { return; };
    if let Some(lim) = ACTIVE_LIMITER.get() {
        lim.remove_known_peer(&id);
    }
    let mut list = active_conns().lock().unwrap();
    list.retain(|c| c.close_reason().is_none());
    for c in list.iter() {
        if c.remote_id() == id {
            c.close(403u32.into(), b"peer_revoked");
        }
    }
}

pub fn disconnect_all_peers() {
    if let Some(lim) = ACTIVE_LIMITER.get() {
        lim.clear_known_peers();
    }
    let mut list = active_conns().lock().unwrap();
    for c in list.drain(..) {
        c.close(403u32.into(), b"peers_cleared");
    }
}

pub const IROH_TUNNEL_ALPN: &[u8] = b"cmdlink/tunnel/1";
pub const IROH_RD2_ALPN: &[u8] = b"cmdlink/2";
const MAX_PREFACE_BYTES: usize = 256;
const MAX_HTTP_HEAD_BYTES: usize = 16 * 1024;
const MAX_RATE_ENTRIES: usize = 2048;
const MAX_KNOWN_PEERS: usize = 256;
const MAX_CONCURRENT_CONNS: usize = 64;
const RATE_WINDOW: Duration = Duration::from_secs(60);

#[derive(Debug, Clone, Default)]
pub struct IrohStatus {
    pub node_id: String,
    pub relay_url: String,
    pub ready: bool,
    pub error: Option<String>,
}

struct RateState {
    attempts: HashMap<EndpointId, (u32, Instant)>,
    known_peers: HashSet<EndpointId>,
    global_unknown_failures: (u32, Instant),
}

pub(crate) struct EndpointRateLimiter {
    inner: Mutex<RateState>,
}

impl EndpointRateLimiter {
    fn new() -> Self {
        Self {
            inner: Mutex::new(RateState {
                attempts: HashMap::new(),
                known_peers: HashSet::new(),
                global_unknown_failures: (0, Instant::now()),
            }),
        }
    }

    pub(crate) fn is_blocked(&self, id: &EndpointId) -> bool {
        let mut st = self.inner.lock().unwrap();
        if let Some((count, since)) = st.attempts.get(id).copied() {
            if since.elapsed() > RATE_WINDOW {
                st.attempts.remove(id);
            } else if count >= 10 {
                return true;
            }
        }
        if !st.known_peers.contains(id) {
            if st.global_unknown_failures.1.elapsed() > RATE_WINDOW {
                st.global_unknown_failures = (0, Instant::now());
            } else if st.global_unknown_failures.0 >= 15 {
                return true;
            }
        }
        false
    }

    pub(crate) fn record_failure(&self, id: &EndpointId) {
        let mut st = self.inner.lock().unwrap();
        let now = Instant::now();
        if !st.attempts.contains_key(id) && st.attempts.len() >= MAX_RATE_ENTRIES {
            st.attempts.retain(|_, (_, since)| since.elapsed() <= RATE_WINDOW);
            if st.attempts.len() >= MAX_RATE_ENTRIES {
                if let Some(oldest_id) = st
                    .attempts
                    .iter()
                    .min_by_key(|(_, (_, since))| *since)
                    .map(|(k, _)| *k)
                {
                    st.attempts.remove(&oldest_id);
                }
            }
        }
        let entry = st.attempts.entry(*id).or_insert((0, now));
        if entry.1.elapsed() > RATE_WINDOW {
            *entry = (1, now);
        } else {
            entry.0 += 1;
        }
        if !st.known_peers.contains(id) {
            if st.global_unknown_failures.1.elapsed() > RATE_WINDOW {
                st.global_unknown_failures = (1, now);
            } else {
                st.global_unknown_failures.0 += 1;
            }
        }
    }

    pub(crate) fn record_success(&self, id: &EndpointId) {
        let mut st = self.inner.lock().unwrap();
        st.attempts.remove(id);
        if !st.known_peers.contains(id) {
            if st.known_peers.len() >= MAX_KNOWN_PEERS {
                st.known_peers.clear();
            }
            st.known_peers.insert(*id);
        }
    }

    pub(crate) fn remove_known_peer(&self, id: &EndpointId) {
        self.inner.lock().unwrap().known_peers.remove(id);
    }

    pub(crate) fn clear_known_peers(&self) {
        self.inner.lock().unwrap().known_peers.clear();
    }
}

fn load_or_create_secret_key() -> Result<SecretKey, String> {
    let dir = config_dir();
    let key_path = dir.join("iroh.key");
    if let Ok(bytes) = fs::read(&key_path) {
        if bytes.len() == 32 {
            let mut arr = [0u8; 32];
            arr.copy_from_slice(&bytes);
            return Ok(SecretKey::from_bytes(&arr));
        }
    }

    let key = SecretKey::generate();
    fs::create_dir_all(&dir).map_err(|e| format!("create_dir_all({}): {}", dir.display(), e))?;
    fs::write(&key_path, key.to_bytes())
        .map_err(|e| format!("write({}): {}", key_path.display(), e))?;
    Ok(key)
}

pub fn spawn_iroh_tunnel(cfg: Arc<RwLock<HostConfig>>) -> Arc<RwLock<IrohStatus>> {
    let status = Arc::new(RwLock::new(IrohStatus::default()));
    let st_clone = status.clone();

    thread::Builder::new()
        .name("cmdlink-iroh".to_string())
        .spawn(move || {
            let rt = match tokio::runtime::Builder::new_multi_thread()
                .enable_all()
                .worker_threads(2)
                .max_blocking_threads(4)
                .thread_name("iroh-rt")
                .build()
            {
                Ok(rt) => rt,
                Err(e) => {
                    let mut s = st_clone.write().unwrap();
                    s.error = Some(format!("Tokio runtime init failed: {}", e));
                    return;
                }
            };

            rt.block_on(async move {
                if let Err(e) = run_iroh_loop(cfg, st_clone.clone()).await {
                    let mut s = st_clone.write().unwrap();
                    s.ready = false;
                    s.error = Some(e);
                }
            });
        })
        .ok();

    status
}

async fn run_iroh_loop(
    cfg: Arc<RwLock<HostConfig>>,
    status: Arc<RwLock<IrohStatus>>,
) -> Result<(), String> {
    let key = load_or_create_secret_key()?;
    let custom_relay = cfg.read().unwrap().parsed_custom_relay();
    let mut builder = Endpoint::builder(presets::N0)
        .secret_key(key)
        .alpns(vec![IROH_TUNNEL_ALPN.to_vec(), IROH_RD2_ALPN.to_vec()])
        .address_lookup(MdnsAddressLookup::builder());
    if let Some(ref relay_url) = custom_relay {
        builder = builder.relay_mode(RelayMode::Custom(RelayMap::from(relay_url.clone())));
        status.write().unwrap().relay_url = relay_url.to_string();
    }
    let ep = builder.bind().await.map_err(|e| format!("Iroh endpoint bind failed: {}", e))?;

    {
        let mut s = status.write().unwrap();
        s.node_id = ep.id().to_string();
        s.error = None;
    }

    let ep_watch = ep.clone();
    let st_watch = status.clone();
    tokio::spawn(async move {
        let mut watcher = ep_watch.watch_addr();
        let initial = watcher.get();
        apply_addr(&initial, &st_watch, false);

        let _ = tokio::time::timeout(Duration::from_secs(12), ep_watch.online()).await;
        let addr_now = ep_watch.addr();
        apply_addr(&addr_now, &st_watch, true);

        while let Ok(addr) = watcher.updated().await {
            apply_addr(&addr, &st_watch, true);
        }
    });

    let limiter = Arc::new(EndpointRateLimiter::new());
    let _ = ACTIVE_LIMITER.set(limiter.clone());
    let conn_sem = Arc::new(Semaphore::new(MAX_CONCURRENT_CONNS));

    while let Some(incoming) = ep.accept().await {
        let Ok(permit) = conn_sem.clone().try_acquire_owned() else {
            drop(incoming);
            continue;
        };
        let Ok(accepting) = incoming.accept() else {
            drop(permit);
            continue;
        };
        let cfg_conn = cfg.clone();
        let lim_conn = limiter.clone();
        tokio::spawn(async move {
            let _permit = permit;
            let Ok(conn) = accepting.await else { return; };
            let remote_id = conn.remote_id();
            if crate::trust::is_peer_revoked(&remote_id.to_string()) {
                conn.close(403u32.into(), b"peer_revoked");
                return;
            }
            if lim_conn.is_blocked(&remote_id) {
                conn.close(429u32.into(), b"rate limited");
                return;
            }
            {
                let mut list = active_conns().lock().unwrap();
                list.retain(|c| c.close_reason().is_none());
                list.push(conn.clone());
            }
            if conn.alpn() == IROH_RD2_ALPN {
                crate::rd_session::handle_iroh_rd2_connection(conn, cfg_conn, lim_conn).await;
                return;
            }
            while let Ok((send, recv)) = conn.accept_bi().await {
                let cfg_s = cfg_conn.clone();
                let lim_s = lim_conn.clone();
                tokio::spawn(async move {
                    handle_tunnel_stream(send, recv, remote_id, cfg_s, lim_s).await;
                });
            }
        });
    }

    Ok(())
}

fn apply_addr(addr: &EndpointAddr, status: &Arc<RwLock<IrohStatus>>, mark_ready: bool) {
    let relay = addr
        .relay_urls()
        .next()
        .map(|u| u.to_string())
        .unwrap_or_default();
    let mut s = status.write().unwrap();
    if !relay.is_empty() {
        s.relay_url = relay;
        s.ready = true;
    } else if mark_ready {
        s.ready = true;
    }
}

async fn read_preface_line(recv: &mut RecvStream) -> Result<String, ()> {
    let mut buf = Vec::with_capacity(64);
    let mut byte = [0u8; 1];
    while buf.len() < MAX_PREFACE_BYTES {
        match recv.read(&mut byte).await {
            Ok(Some(1)) => {
                if byte[0] == b'\n' {
                    if buf.last() == Some(&b'\r') {
                        buf.pop();
                    }
                    return String::from_utf8(buf).map_err(|_| ());
                }
                buf.push(byte[0]);
            }
            _ => return Err(()),
        }
    }
    Err(())
}

pub(crate) async fn finish_reply(send: &mut SendStream, msg: &[u8]) {
    let _ = send.write_all(msg).await;
    let _ = send.flush().await;
    let _ = send.finish();
    let _ = tokio::time::timeout(Duration::from_secs(2), send.stopped()).await;
}

async fn read_http_head(recv: &mut RecvStream) -> Result<Option<(Vec<u8>, usize)>, ()> {
    let mut buf = Vec::with_capacity(1024);
    let mut chunk = [0u8; 1024];
    loop {
        match recv.read(&mut chunk).await {
            Ok(Some(0)) => continue,
            Ok(Some(n)) => {
                buf.extend_from_slice(&chunk[..n]);
                if let Some(pos) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
                    return Ok(Some((buf, pos)));
                }
                if buf.len() > MAX_HTTP_HEAD_BYTES {
                    return Err(());
                }
            }
            Ok(None) => {
                return if buf.is_empty() { Ok(None) } else { Err(()) };
            }
            Err(_) => return Err(()),
        }
    }
}

fn rewrite_head_with_secret(head: &[u8], secret: &str, peer_id: &str) -> Vec<u8> {
    let mut out = Vec::with_capacity(head.len() + 192);
    let mut pos = 0usize;
    let mut idx = 0usize;
    while pos <= head.len() {
        let next = head[pos..]
            .windows(2)
            .position(|w| w == b"\r\n")
            .map(|rel| pos + rel)
            .unwrap_or(head.len());
        let line = &head[pos..next];
        let is_spoofed = idx > 0
            && line
                .iter()
                .position(|&b| b == b':')
                .map(|c| {
                    let h = line[..c].trim_ascii();
                    h.eq_ignore_ascii_case(b"x-cmdlink-iroh-auth")
                        || h.eq_ignore_ascii_case(b"x-cmdlink-peer-id")
                })
                .unwrap_or(false);
        if !is_spoofed {
            if !out.is_empty() {
                out.extend_from_slice(b"\r\n");
            }
            out.extend_from_slice(line);
        }
        idx += 1;
        if next >= head.len() {
            break;
        }
        pos = next + 2;
    }
    out.extend_from_slice(b"\r\nX-CmdLink-Iroh-Auth: ");
    out.extend_from_slice(secret.as_bytes());
    out.extend_from_slice(b"\r\nX-CmdLink-Peer-Id: ");
    out.extend_from_slice(peer_id.as_bytes());
    out.extend_from_slice(b"\r\n\r\n");
    out
}

async fn handle_tunnel_stream(
    mut send: SendStream,
    mut recv: RecvStream,
    remote_id: EndpointId,
    cfg: Arc<RwLock<HostConfig>>,
    limiter: Arc<EndpointRateLimiter>,
) {
    if limiter.is_blocked(&remote_id) {
        finish_reply(&mut send, b"ERR 429\n").await;
        return;
    }

    let line = match tokio::time::timeout(Duration::from_secs(5), read_preface_line(&mut recv)).await
    {
        Ok(Ok(l)) => l,
        _ => {
            finish_reply(&mut send, b"ERR 400\n").await;
            return;
        }
    };

    if line == "PING" {
        let reply: &[u8] = if crate::server::has_tcp_capacity() { b"PONG\n" } else { b"ERR 503\n" };
        finish_reply(&mut send, reply).await;
        return;
    }

    if let Some(pin) = line.strip_prefix("AUTH ") {
        if limiter.is_blocked(&remote_id) {
            finish_reply(&mut send, b"ERR 429\n").await;
            return;
        }
        let (expected_pin, port, bind_addr) = {
            let c = cfg.read().unwrap();
            (c.pin.clone(), c.port, c.bind.clone())
        };
        if !constant_time_eq(pin.trim(), &expected_pin) {
            limiter.record_failure(&remote_id);
            finish_reply(&mut send, b"ERR 401\n").await;
            return;
        }
        let peer_str = remote_id.to_string();
        if crate::trust::is_peer_revoked(&peer_str) {
            finish_reply(&mut send, b"ERR 403\n").await;
            return;
        }
        let peer_for_trust = peer_str.clone();
        let enrolled = tokio::task::spawn_blocking(move || {
            crate::trust::add_or_touch_peer(&peer_for_trust, "Android Peer")
        }).await.unwrap_or(false);
        if !enrolled {
            finish_reply(&mut send, b"ERR 403\n").await;
            return;
        }
        limiter.record_success(&remote_id);
        if !crate::server::has_tcp_capacity() {
            finish_reply(&mut send, b"ERR 503\n").await;
            return;
        }
        if send.write_all(b"OK\n").await.is_err() || send.flush().await.is_err() {
            return;
        }

        let head_res = tokio::time::timeout(Duration::from_secs(10), read_http_head(&mut recv)).await;
        let Ok(Ok(Some((buf, hdr_end)))) = head_res else {
            let _ = send.finish();
            return;
        };

        let target_host = if bind_addr.is_empty() || bind_addr == "0.0.0.0" || bind_addr == "::" {
            "127.0.0.1"
        } else {
            bind_addr.as_str()
        };
        let Ok(mut tcp) = tokio::net::TcpStream::connect((target_host, port)).await else {
            let _ = send.finish();
            return;
        };
        let _ = tcp.set_nodelay(true);

        let rewritten = rewrite_head_with_secret(&buf[..hdr_end], internal_iroh_secret(), &peer_str);
        if tcp.write_all(&rewritten).await.is_err() {
            let _ = send.finish();
            return;
        }
        let tail = &buf[hdr_end + 4..];
        if !tail.is_empty() && tcp.write_all(tail).await.is_err() {
            let _ = send.finish();
            return;
        }

        let mut joined = tokio::io::join(recv, send);
        let _ = tokio::io::copy_bidirectional(&mut joined, &mut tcp).await;
    } else {
        finish_reply(&mut send, b"ERR 400\n").await;
    }
}
