use crate::config::{detect_lan_ip, DISCOVERY_PORT};
use crate::iroh_tunnel::IrohStatus;
use crate::tailscale::detect_tailscale_ip;
use serde_json::json;
use std::net::UdpSocket;
use std::sync::{Arc, RwLock};
use std::thread;

const DISCOVER_MAGIC: &[u8] = b"CMDLINK_DISCOVER";

/// Listens on UDP 9877 and answers Wi-Fi discovery probes from the Android app.
/// Never leaks the PIN: only announces hostname, Iroh ID/relay, LAN IP, Tailscale IP, and port.
pub fn spawn_discovery_responder(
    host_name: String,
    http_port: u16,
    iroh_status: Arc<RwLock<IrohStatus>>,
) {
    thread::spawn(move || {
        let Ok(sock) = UdpSocket::bind(("0.0.0.0", DISCOVERY_PORT)) else {
            return;
        };
        let mut buf = [0u8; 128];
        loop {
            let Ok((n, src)) = sock.recv_from(&mut buf) else {
                continue;
            };
            if n >= DISCOVER_MAGIC.len() && &buf[..DISCOVER_MAGIC.len()] == DISCOVER_MAGIC {
                let ip = detect_lan_ip();
                let ts = detect_tailscale_ip().unwrap_or_default();
                let ir = iroh_status.read().unwrap().clone();
                let payload = json!({
                    "service": "cmdlink",
                    "version": env!("CARGO_PKG_VERSION"),
                    "name": host_name,
                    "iroh_node_id": ir.node_id,
                    "iroh_relay_url": ir.relay_url,
                    "iroh_ready": ir.ready,
                    "ip": ip,
                    "tailscale_ip": ts,
                    "port": http_port
                })
                .to_string();
                let _ = sock.send_to(payload.as_bytes(), src);
            }
        }
    });
}
