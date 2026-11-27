use std::collections::HashMap;
use std::str::FromStr;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

use iroh::endpoint::{presets, Connection, QuicTransportConfig, RecvStream, SendStream, VarInt};
use iroh::{Endpoint, EndpointAddr, EndpointId, RelayUrl, TransportAddr};
use iroh_mdns_address_lookup::MdnsAddressLookup;
use tokio::net::{TcpListener, TcpStream};
use tokio::runtime::Runtime;
use tokio::sync::{watch, Mutex as AsyncMutex, OnceCell};
use tokio::task::AbortHandle;
use tokio::time::timeout;

use crate::proxy::{
    bridge_tcp_to_quic, try_open_auth_once, try_ping_once, wait_shutdown, AuthStreamError,
};
use crate::{identity, path_info};

#[allow(dead_code)]
pub const TUNNEL_ALPN: &[u8] = b"cmdlink/tunnel/1";
const CONNECT_TIMEOUT: Duration = Duration::from_secs(10);
const PROBE_TIMEOUT: Duration = Duration::from_secs(4);
const NET_CHANGE_DEBOUNCE: Duration = Duration::from_millis(150);
const NET_CHANGE_TIMEOUT: Duration = Duration::from_secs(2);

struct TunnelHandle {
    endpoint_id: EndpointId,
    shutdown_tx: watch::Sender<bool>,
    accept_abort: AbortHandle,
}

#[derive(Default)]
struct TunnelsState {
    active: HashMap<u16, TunnelHandle>,
    starting: HashMap<EndpointId, usize>,
    peer_gen: HashMap<EndpointId, u64>,
}

type PeerSlot = Arc<AsyncMutex<Option<Connection>>>;
type ConnCache = OnceLock<Mutex<HashMap<EndpointId, PeerSlot>>>;
type ActiveConns = OnceLock<Mutex<HashMap<EndpointId, Connection>>>;

static RUNTIME: OnceLock<Result<Runtime, String>> = OnceLock::new();
static ENDPOINT: OnceLock<OnceCell<Endpoint>> = OnceLock::new();
static ENDPOINT_BINDING: AtomicBool = AtomicBool::new(false);
static CONN_CACHE: ConnCache = OnceLock::new();
static ACTIVE_CONNS: ActiveConns = OnceLock::new();
static TUNNELS: OnceLock<Mutex<TunnelsState>> = OnceLock::new();
static CONN_EPOCH: AtomicU64 = AtomicU64::new(0);
static NET_CHANGE_GEN: AtomicU64 = AtomicU64::new(0);
static NET_CHANGE_IN_FLIGHT: AtomicBool = AtomicBool::new(false);

fn tunnels_state() -> &'static Mutex<TunnelsState> {
    TUNNELS.get_or_init(|| Mutex::new(TunnelsState::default()))
}

fn is_endpoint_busy(state: &TunnelsState, id: EndpointId) -> bool {
    state.starting.get(&id).copied().unwrap_or(0) > 0
        || state.active.values().any(|h| h.endpoint_id == id)
}

fn dec_starting(starting: &mut HashMap<EndpointId, usize>, id: EndpointId) {
    if let Some(cnt) = starting.get_mut(&id) {
        if *cnt <= 1 { starting.remove(&id); } else { *cnt -= 1; }
    }
}

struct TunnelStartGuard {
    endpoint_id: EndpointId,
    committed: bool,
}

impl TunnelStartGuard {
    fn begin(endpoint_id: EndpointId) -> Self {
        let mut g = tunnels_state().lock().unwrap_or_else(|e| e.into_inner());
        *g.starting.entry(endpoint_id).or_insert(0) += 1;
        let next = g.peer_gen.get(&endpoint_id).copied().unwrap_or(0).wrapping_add(1);
        g.peer_gen.insert(endpoint_id, next);
        Self { endpoint_id, committed: false }
    }

    fn commit(mut self, port: u16, handle: TunnelHandle) {
        self.committed = true;
        let mut g = tunnels_state().lock().unwrap_or_else(|e| e.into_inner());
        g.active.insert(port, handle);
        dec_starting(&mut g.starting, self.endpoint_id);
    }
}

impl Drop for TunnelStartGuard {
    fn drop(&mut self) {
        if !self.committed {
            let mut g = tunnels_state().lock().unwrap_or_else(|e| e.into_inner());
            dec_starting(&mut g.starting, self.endpoint_id);
        }
    }
}

pub(crate) fn get_runtime() -> Result<&'static Runtime, String> {
    let res = RUNTIME.get_or_init(|| {
        tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2).max_blocking_threads(4).thread_name("cmdlink-p2p").enable_all()
            .build().map_err(|e| format!("Failed to initialize Tokio runtime: {e}"))
    });
    res.as_ref().map_err(Clone::clone)
}

fn build_quic_transport_config() -> QuicTransportConfig {
    QuicTransportConfig::builder()
        .keep_alive_interval(Duration::from_secs(4))
        .default_path_keep_alive_interval(Duration::from_secs(4))
        .default_path_max_idle_timeout(Duration::from_secs(15))
        .max_idle_timeout(Some(VarInt::from_u32(25_000).into()))
        .stream_receive_window(VarInt::from_u32(4 * 1024 * 1024))
        .receive_window(VarInt::from_u32(16 * 1024 * 1024))
        .send_window(8 * 1024 * 1024)
        .max_concurrent_bidi_streams(VarInt::from_u32(64))
        .max_concurrent_uni_streams(VarInt::from_u32(32))
        .datagram_receive_buffer_size(Some(256 * 1024))
        .datagram_send_buffer_size(256 * 1024)
        .build()
}

pub fn init_identity(key_path: &str) -> Result<String, String> {
    let active_id = ENDPOINT.get().and_then(OnceCell::get).map(Endpoint::id);
    identity::init_identity(key_path, active_id, ENDPOINT_BINDING.load(Ordering::Acquire))
}

pub(crate) async fn ensure_endpoint() -> Result<Endpoint, String> {
    let cell = ENDPOINT.get_or_init(OnceCell::const_new);
    cell.get_or_try_init(|| async {
        ENDPOINT_BINDING.store(true, Ordering::Release);
        let mut builder = Endpoint::builder(presets::N0)
            .transport_config(build_quic_transport_config())
            .address_lookup(MdnsAddressLookup::builder());
        if let Some(secret_key) = identity::current_identity_key() {
            builder = builder.secret_key(secret_key);
        }
        let res = builder.bind().await.map_err(|e| format!("Failed to bind Iroh endpoint: {e}"));
        if res.is_err() { ENDPOINT_BINDING.store(false, Ordering::Release); }
        res
    }).await.cloned()
}

fn peer_slot(id: EndpointId) -> PeerSlot {
    let cache = CONN_CACHE.get_or_init(|| Mutex::new(HashMap::new()));
    let mut map = cache.lock().unwrap_or_else(|e| e.into_inner());
    map.entry(id).or_insert_with(|| Arc::new(AsyncMutex::new(None))).clone()
}

fn store_active_conn(id: EndpointId, conn: &Connection) {
    let active = ACTIVE_CONNS.get_or_init(|| Mutex::new(HashMap::new()));
    active.lock().unwrap_or_else(|e| e.into_inner()).insert(id, conn.clone());
}

fn remove_active_conn(id: EndpointId, stale_stable_id: usize) {
    let Some(active) = ACTIVE_CONNS.get() else { return; };
    let mut map = active.lock().unwrap_or_else(|e| e.into_inner());
    if map.get(&id).is_some_and(|conn| conn.stable_id() == stale_stable_id) {
        map.remove(&id);
    }
}

fn close_cached_conn(id: EndpointId, guard: &mut Option<Connection>, reason: &[u8]) {
    if let Some(conn) = guard.take() {
        remove_active_conn(id, conn.stable_id());
        conn.close(0u32.into(), reason);
    }
}

pub fn get_active_connection(id: EndpointId) -> Option<Connection> {
    let active = ACTIVE_CONNS.get()?;
    let mut map = active.lock().unwrap_or_else(|e| e.into_inner());
    let conn = map.get(&id)?.clone();
    if conn.close_reason().is_none() { Some(conn) } else { map.remove(&id); None }
}

#[allow(dead_code)]
pub async fn acquire_connection(addr: &EndpointAddr) -> Result<Connection, String> {
    let ep = ensure_endpoint().await?;
    get_or_connect(&ep, addr).await.map(|(conn, _)| conn)
}

pub(crate) fn parse_relay_url(raw: &str) -> Result<RelayUrl, String> {
    let url = RelayUrl::from_str(raw.trim()).map_err(|e| format!("Invalid relay URL: {e}"))?;
    if !matches!(url.scheme(), "https" | "http") || url.host_str().is_none() {
        return Err(format!("Unsupported relay URL scheme: {}", url.scheme()));
    }
    Ok(url)
}

pub(crate) fn parse_endpoint_addr(node_id: &str, relay_url: Option<&str>) -> Result<EndpointAddr, String> {
    let trimmed_id = node_id.trim();
    if trimmed_id.is_empty() { return Err("Node ID cannot be empty".to_string()); }
    let id: EndpointId = trimmed_id.parse().map_err(|e| format!("Invalid Iroh node ID: {e}"))?;
    let relay = relay_url.map(str::trim).filter(|s| !s.is_empty()).map(parse_relay_url).transpose()?;
    Ok(match relay {
        Some(url) => EndpointAddr::from_parts(id, [TransportAddr::Relay(url)]),
        None => EndpointAddr::from(id),
    })
}

async fn get_or_connect(ep: &Endpoint, addr: &EndpointAddr) -> Result<(Connection, bool), String> {
    for attempt in 0..3 {
        let epoch = CONN_EPOCH.load(Ordering::Acquire);
        let slot = peer_slot(addr.id);
        let mut guard = slot.lock().await;
        if CONN_EPOCH.load(Ordering::Acquire) != epoch {
            close_cached_conn(addr.id, &mut guard, b"network changed");
            if attempt < 2 { continue; }
        }
        if let Some(conn) = guard.as_ref() {
            if conn.close_reason().is_none() {
                store_active_conn(addr.id, conn);
                return Ok((conn.clone(), true));
            }
            remove_active_conn(addr.id, conn.stable_id());
            *guard = None;
        }
        let dial_epoch = CONN_EPOCH.load(Ordering::Acquire);
        let conn = timeout(Duration::from_secs(6), ep.connect(addr.clone(), TUNNEL_ALPN))
            .await
            .map_err(|_| format!("Timed out connecting to peer {}", addr.id.fmt_short()))?
            .map_err(|e| format!("Peer unreachable ({}): {e}", addr.id.fmt_short()))?;
        if CONN_EPOCH.load(Ordering::Acquire) != dial_epoch {
            conn.close(0u32.into(), b"network changed");
            *guard = None;
            if attempt < 2 { continue; }
            return Err(format!("Network changed connecting to {}", addr.id.fmt_short()));
        }
        store_active_conn(addr.id, &conn);
        *guard = Some(conn.clone());
        return Ok((conn, false));
    }
    Err(format!("Peer unreachable ({})", addr.id.fmt_short()))
}

async fn invalidate_conn(id: EndpointId, stale_stable_id: usize) {
    remove_active_conn(id, stale_stable_id);
    let slot = peer_slot(id);
    let mut guard = slot.lock().await;
    if guard.as_ref().is_some_and(|c| c.stable_id() == stale_stable_id) {
        close_cached_conn(id, &mut guard, b"stale");
    }
}

async fn open_auth_stream(
    ep: &Endpoint,
    addr: &EndpointAddr,
    pin: &str,
) -> Result<(SendStream, RecvStream), String> {
    let (conn, reused) = get_or_connect(ep, addr).await?;
    match try_open_auth_once(&conn, pin).await {
        Ok(streams) => Ok(streams),
        Err(AuthStreamError::Rejected(msg)) => Err(msg),
        Err(AuthStreamError::Transport(err)) => {
            let stale_id = conn.stable_id();
            let was_closed = conn.close_reason().is_some();
            invalidate_conn(addr.id, stale_id).await;
            if reused || was_closed {
                let (conn2, _) = get_or_connect(ep, addr).await?;
                try_open_auth_once(&conn2, pin).await.map_err(|e| match e {
                    AuthStreamError::Transport(s) | AuthStreamError::Rejected(s) => s,
                })
            } else {
                Err(err)
            }
        }
    }
}

async fn handle_tcp_client(
    tcp: TcpStream, ep: Endpoint, addr: EndpointAddr, pin: String, mut shutdown_rx: watch::Receiver<bool>,
) {
    let (send, recv) = tokio::select! {
        _ = wait_shutdown(&mut shutdown_rx) => return,
        res = timeout(CONNECT_TIMEOUT, open_auth_stream(&ep, &addr, &pin)) => match res {
            Ok(Ok(pair)) => pair,
            _ => return,
        }
    };
    bridge_tcp_to_quic(tcp, send, recv, shutdown_rx).await;
}

async fn run_accept_loop(
    listener: TcpListener, ep: Endpoint, addr: EndpointAddr, pin: String, mut shutdown_rx: watch::Receiver<bool>,
) {
    loop {
        tokio::select! {
            _ = wait_shutdown(&mut shutdown_rx) => break,
            accept_res = listener.accept() => match accept_res {
                Ok((tcp, _)) => {
                    let _ = tcp.set_nodelay(true);
                    tokio::spawn(handle_tcp_client(tcp, ep.clone(), addr.clone(), pin.clone(), shutdown_rx.clone()));
                }
                Err(_) => break,
            }
        }
    }
}

pub fn start_tunnel(node_id: &str, relay_url: Option<&str>, pin: &str) -> Result<u16, String> {
    let addr = parse_endpoint_addr(node_id, relay_url)?;
    let clean_pin = pin.trim();
    if clean_pin.is_empty() || clean_pin.contains('\n') || clean_pin.contains('\r') {
        return Err("Invalid tunnel PIN".to_string());
    }
    let clean_pin = clean_pin.to_string();

    get_runtime()?.block_on(async move {
        let start_guard = TunnelStartGuard::begin(addr.id);
        let ep = ensure_endpoint().await?;
        let (mut send, recv) = timeout(CONNECT_TIMEOUT, open_auth_stream(&ep, &addr, &clean_pin))
            .await
            .map_err(|_| format!("Timed out after {}s connecting to peer {}", CONNECT_TIMEOUT.as_secs(), addr.id.fmt_short()))??;
        let _ = send.finish();
        drop(recv);

        let listener = TcpListener::bind("127.0.0.1:0").await
            .map_err(|e| format!("Failed to bind local tunnel socket: {e}"))?;
        let local_port = listener.local_addr()
            .map_err(|e| format!("Failed to read local tunnel port: {e}"))?.port();

        let (shutdown_tx, shutdown_rx) = watch::channel(false);
        let endpoint_id = addr.id;
        let accept_abort = tokio::spawn(run_accept_loop(listener, ep, addr, clean_pin, shutdown_rx)).abort_handle();
        start_guard.commit(local_port, TunnelHandle { endpoint_id, shutdown_tx, accept_abort });
        Ok(local_port)
    })
}

pub fn probe_peer(node_id: &str, relay_url: Option<&str>) -> Result<i64, String> {
    let addr = parse_endpoint_addr(node_id, relay_url)?;
    get_runtime()?.block_on(async move {
        let probe_fut = async {
            let ep = ensure_endpoint().await?;
            let (conn, reused) = get_or_connect(&ep, &addr).await?;
            let started = Instant::now();
            match try_ping_once(&conn).await {
                Ok(()) => Ok(started.elapsed().as_millis().min(i64::MAX as u128) as i64),
                Err(err) => {
                    let stale_id = conn.stable_id();
                    let was_closed = conn.close_reason().is_some();
                    invalidate_conn(addr.id, stale_id).await;
                    if reused || was_closed {
                        let (conn2, _) = get_or_connect(&ep, &addr).await?;
                        let started2 = Instant::now();
                        try_ping_once(&conn2).await?;
                        Ok(started2.elapsed().as_millis().min(i64::MAX as u128) as i64)
                    } else {
                        Err(err)
                    }
                }
            }
        };

        timeout(PROBE_TIMEOUT, probe_fut).await
            .map_err(|_| format!("Probe timed out after {}s for peer {}", PROBE_TIMEOUT.as_secs(), addr.id.fmt_short()))?
    })
}

pub fn get_path_info(node_id: &str) -> Result<String, String> {
    let trimmed = node_id.trim();
    if trimmed.is_empty() { return Err("Node ID cannot be empty".to_string()); }
    let id: EndpointId = trimmed.parse().map_err(|e| format!("Invalid Iroh node ID: {e}"))?;
    let Some(conn) = get_active_connection(id) else {
        return Ok(path_info::DISCONNECTED_JSON.to_string());
    };
    Ok(path_info::format_connection_path_info(&conn))
}

pub fn stop_tunnel(local_port: i32) {
    if local_port <= 0 || local_port > u16::MAX as i32 { return; }
    let port = local_port as u16;
    let (handle, still_used, stop_gen, target_conn_id) = {
        let mut g = tunnels_state().lock().unwrap_or_else(|e| e.into_inner());
        let handle = g.active.remove(&port);
        let (still_used, stop_gen, target_conn_id) = match handle.as_ref() {
            Some(h) => (
                is_endpoint_busy(&g, h.endpoint_id),
                g.peer_gen.get(&h.endpoint_id).copied().unwrap_or(0),
                get_active_connection(h.endpoint_id).map(|c| c.stable_id()),
            ),
            None => (false, 0, None),
        };
        (handle, still_used, stop_gen, target_conn_id)
    };
    let Some(handle) = handle else { return };
    let _ = handle.shutdown_tx.send(true);
    handle.accept_abort.abort();
    if still_used { return; }
    if let Ok(rt) = get_runtime() {
        let endpoint_id = handle.endpoint_id;
        rt.spawn(async move {
            let slot = peer_slot(endpoint_id);
            let mut guard = slot.lock().await;
            let can_close = {
                let g = tunnels_state().lock().unwrap_or_else(|e| e.into_inner());
                !is_endpoint_busy(&g, endpoint_id) && g.peer_gen.get(&endpoint_id).copied().unwrap_or(0) == stop_gen
            };
            if can_close && guard.as_ref().is_some_and(|c| target_conn_id.map_or(true, |cid| c.stable_id() == cid)) {
                close_cached_conn(endpoint_id, &mut guard, b"tunnel stopped");
            }
        });
    }
}

async fn drain_conn_cache() {
    CONN_EPOCH.fetch_add(1, Ordering::AcqRel);
    let entries: Vec<(EndpointId, PeerSlot)> = {
        let Some(cache) = CONN_CACHE.get() else { return; };
        cache.lock().unwrap_or_else(|e| e.into_inner()).drain().collect()
    };
    for (id, slot) in entries {
        if let Ok(mut guard) = slot.try_lock() {
            close_cached_conn(id, &mut guard, b"network changed");
            continue;
        }
        tokio::spawn(async move {
            let mut guard = slot.lock().await;
            close_cached_conn(id, &mut guard, b"network changed");
        });
    }
    if let Some(active) = ACTIVE_CONNS.get() {
        active.lock().unwrap_or_else(|e| e.into_inner()).retain(|_, c| c.close_reason().is_none());
    }
}

pub fn notify_network_change() {
    let Some(ep) = ENDPOINT.get().and_then(OnceCell::get) else { return; };
    let Ok(rt) = get_runtime() else { return };
    NET_CHANGE_GEN.fetch_add(1, Ordering::SeqCst);
    if NET_CHANGE_IN_FLIGHT.compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst).is_err() {
        return;
    }
    let ep = ep.clone();
    rt.spawn(async move {
        loop {
            tokio::time::sleep(NET_CHANGE_DEBOUNCE).await;
            let gen = NET_CHANGE_GEN.load(Ordering::SeqCst);
            let _ = timeout(NET_CHANGE_TIMEOUT, ep.network_change()).await;
            drain_conn_cache().await;
            NET_CHANGE_IN_FLIGHT.store(false, Ordering::SeqCst);
            if NET_CHANGE_GEN.load(Ordering::SeqCst) == gen
                || NET_CHANGE_IN_FLIGHT.compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst).is_err()
            {
                break;
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use iroh::SecretKey;

    #[test]
    fn parses_custom_https_relay_urls_and_rejects_invalid() {
        let id_str = SecretKey::generate().public().to_string();
        let bare = parse_endpoint_addr(&id_str, Some("   ")).unwrap();
        assert!(bare.is_empty());

        let custom = parse_endpoint_addr(&format!(" {id_str} "), Some(" https://relay.example.com:8443/custom ")).unwrap();
        let relays: Vec<_> = custom.relay_urls().map(|u| u.as_str()).collect();
        assert_eq!(relays, vec!["https://relay.example.com:8443/custom/"]);

        let plain_https = parse_endpoint_addr(&id_str, Some("https://relay.cmdlink.internal")).unwrap();
        assert_eq!(plain_https.relay_urls().next().unwrap().as_str(), "https://relay.cmdlink.internal/");

        assert!(parse_endpoint_addr(&id_str, Some("ftp://relay.example.com")).is_err());
        assert!(parse_endpoint_addr(&id_str, Some("not-a-url")).is_err());
        assert!(parse_endpoint_addr("", Some("https://relay.example.com")).is_err());
    }
}
