use crate::audit_log;
use crate::config::{constant_time_eq, HostConfig};
use crate::consent_ui::{prompt_guest_consent, ConsentOutcome};
use crate::iroh_tunnel::{finish_reply, EndpointRateLimiter};
use crate::rd_adaptive::NetPathKind;
use crate::rd_input::{inject_input_event, MonRect};
use crate::rd_proto::{
    encode_packet, read_frame_async, write_frame_async, ClientCtrlMsg, HostCtrlMsg, RdInputEvent,
    MAX_CLIENT_PAYLOAD, MSG_CTRL_JSON, STREAM_TYPE_INPUT, STREAM_TYPE_VIDEO,
};
use crate::rd_session::RdSession;
use crate::trust;
use bytes::Bytes;
use iroh::endpoint::{Connection, RecvStream, SendStream};
use iroh::TransportAddr;
use std::net::IpAddr;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, RwLock};
use std::time::{Duration, Instant};
use tokio::io::AsyncWriteExt;
use tokio::sync::watch;

const IDLE_TIMEOUT_ACTIVE_MS: u64 = 35_000;
const IDLE_TIMEOUT_PAUSED_MS: u64 = 90_000;

fn is_idle_timed_out(idle_ms: u64, client_paused: bool) -> bool {
    idle_ms >= if client_paused { IDLE_TIMEOUT_PAUSED_MS } else { IDLE_TIMEOUT_ACTIVE_MS }
}

async fn send_ctrl_bounded(ctrl_send: &mut SendStream, bytes: &[u8]) -> bool {
    matches!(tokio::time::timeout(Duration::from_secs(5), ctrl_send.write_all(bytes)).await, Ok(Ok(())))
}

pub async fn handle_iroh_rd2_connection(
    conn: Connection,
    cfg: Arc<RwLock<HostConfig>>,
    limiter: Arc<EndpointRateLimiter>,
) {
    let remote_id = conn.remote_id();
    let (auth_tx, auth_rx) = watch::channel(false);
    let rects_slot: Arc<RwLock<Option<Arc<RwLock<Vec<MonRect>>>>>> = Arc::new(RwLock::new(None));
    let conn_epoch = Instant::now();
    let last_rx_ms = Arc::new(AtomicU64::new(0));
    while let Ok((mut send, mut recv)) = conn.accept_bi().await {
        let mut first = [0u8; 1];
        if !matches!(
            tokio::time::timeout(Duration::from_secs(5), recv.read(&mut first)).await,
            Ok(Ok(Some(1)))
        ) {
            let _ = send.finish();
            continue;
        }
        if first[0] == STREAM_TYPE_INPUT {
            let (mut rx, rslot, rx_ms, c_in) = (auth_rx.clone(), rects_slot.clone(), last_rx_ms.clone(), conn.clone());
            tokio::spawn(async move {
                let ok = *rx.borrow() || tokio::select! {
                    res = tokio::time::timeout(Duration::from_secs(35), rx.wait_for(|v| *v)) => matches!(res, Ok(Ok(_))),
                    _ = c_in.closed() => false,
                };
                if !ok { return; }
                loop {
                    let frame = tokio::select! {
                        res = read_frame_async(&mut recv, MAX_CLIENT_PAYLOAD) => res,
                        _ = c_in.closed() => break,
                    };
                    let Ok(Some((hdr, pl))) = frame else { break; };
                    rx_ms.store(conn_epoch.elapsed().as_millis() as u64, Ordering::Release);
                    if let Ok(ev) = RdInputEvent::from_frame(hdr, &pl) {
                        let snap = rslot.read().unwrap().as_ref().map(|r| r.read().unwrap().clone()).unwrap_or_default();
                        inject_input_event(&ev, &snap);
                    }
                }
            });
            continue;
        }
        let Ok(Ok(line)) = tokio::time::timeout(Duration::from_secs(5), read_line_with_first(first[0], &mut recv)).await else {
            finish_reply(&mut send, b"ERR 400\n").await;
            continue;
        };
        if line == "PING" { finish_reply(&mut send, b"PONG\n").await; continue; }
        let Some(rest) = line.strip_prefix("RD2_AUTH ") else { finish_reply(&mut send, b"ERR 400\n").await; continue; };
        if limiter.is_blocked(&remote_id) { finish_reply(&mut send, b"ERR 429\n").await; continue; }
        let mut parts = rest.trim().splitn(2, char::is_whitespace);
        let pin = parts.next().unwrap_or("");
        let label = parts.next().map(str::trim).filter(|s| !s.is_empty()).unwrap_or("Android Peer").to_string();
        let (expected_pin, host_name) = { let c = cfg.read().unwrap(); (c.pin.clone(), c.host_name.clone()) };
        if !constant_time_eq(pin, &expected_pin) {
            limiter.record_failure(&remote_id);
            finish_reply(&mut send, b"ERR 401\n").await;
            continue;
        }
        if !trust::policy_snapshot().allow_screen {
            finish_reply(&mut send, b"ERR 403\n").await;
            continue;
        }
        let peer_id = remote_id.to_string();
        if trust::is_peer_revoked(&peer_id) {
            finish_reply(&mut send, b"ERR 403\n").await;
            conn.close(403u32.into(), b"peer_revoked");
            continue;
        }
        let (ps, lt) = (peer_id.clone(), label.clone());
        let enrolled = tokio::task::spawn_blocking(move || trust::add_or_touch_peer(&ps, &lt))
            .await
            .unwrap_or(false);
        if !enrolled {
            finish_reply(&mut send, b"ERR 403\n").await;
            conn.close(403u32.into(), b"peer_revoked");
            continue;
        }
        limiter.record_success(&remote_id);
        if send.write_all(b"OK\n").await.is_err() || send.flush().await.is_err() { continue; }
        let (c_clone, rslot, tx, rx_ms) = (conn.clone(), rects_slot.clone(), auth_tx.clone(), last_rx_ms.clone());
        tokio::spawn(async move {
            run_iroh_rd2_session(c_clone, send, recv, label, peer_id, host_name, rslot, tx, conn_epoch, rx_ms).await;
        });
    }
}

async fn check_guest_consent(
    conn: &Connection,
    ctrl_send: &mut SendStream,
    label: &str,
    peer_id: &str,
) -> bool {
    if !trust::policy_snapshot().access_mode.eq_ignore_ascii_case("guest") {
        return true;
    }
    let pending = HostCtrlMsg::ConsentPending { timeout_s: 30 }.to_packet();
    if ctrl_send.write_all(&pending).await.is_err() || ctrl_send.flush().await.is_err() {
        return false;
    }
    let cancel = Arc::new(AtomicBool::new(false));
    let (lbl, cf) = (label.to_string(), cancel.clone());
    let mut fut = tokio::task::spawn_blocking(move || prompt_guest_consent(&lbl, 30, cf));
    let outcome = tokio::select! {
        res = &mut fut => res.unwrap_or_else(|_| ConsentOutcome::Denied("Consent prompt failed".into())),
        _ = conn.closed() => {
            cancel.store(true, Ordering::Release);
            let _ = fut.await;
            audit_log::log_event("consent_deny", peer_id, "client_disconnected");
            return false;
        }
    };
    match outcome {
        ConsentOutcome::Allowed => {
            audit_log::log_event("consent_allow", peer_id, label);
            true
        }
        ConsentOutcome::Denied(reason) => {
            audit_log::log_event("consent_deny", peer_id, &reason);
            let pkt = HostCtrlMsg::ConsentDenied { reason }.to_packet();
            let _ = ctrl_send.write_all(&pkt).await;
            let _ = ctrl_send.flush().await;
            let _ = ctrl_send.finish();
            tokio::time::sleep(Duration::from_millis(80)).await;
            conn.close(403u32.into(), b"consent_denied");
            false
        }
    }
}

#[allow(clippy::too_many_arguments)]
async fn run_iroh_rd2_session(
    conn: Connection,
    mut ctrl_send: SendStream,
    mut ctrl_recv: RecvStream,
    client_label: String,
    peer_id: String,
    host_name: String,
    rects_slot: Arc<RwLock<Option<Arc<RwLock<Vec<MonRect>>>>>>,
    auth_tx: watch::Sender<bool>,
    conn_epoch: Instant,
    last_rx_ms: Arc<AtomicU64>,
) {
    if !check_guest_consent(&conn, &mut ctrl_send, &client_label, &peer_id).await {
        return;
    }
    last_rx_ms.store(conn_epoch.elapsed().as_millis() as u64, Ordering::Release);
    let (init_path, _) = inspect_iroh_path(&conn);
    let mut sess = RdSession::start(client_label, peer_id, host_name, init_path);
    *rects_slot.write().unwrap() = Some(sess.shared.lock().unwrap().mon_rects.clone());
    let _ = auth_tx.send(true);

    let (s_in, b_in, st_in, rx_in) = (sess.shared.clone(), sess.bus.clone(), sess.stop.clone(), last_rx_ms.clone());
    let reader = tokio::spawn(async move {
        while !st_in.load(Ordering::Acquire) {
            match read_frame_async(&mut ctrl_recv, MAX_CLIENT_PAYLOAD).await {
                Ok(Some((hdr, pl))) => {
                    rx_in.store(conn_epoch.elapsed().as_millis() as u64, Ordering::Release);
                    if hdr.msg_type == MSG_CTRL_JSON {
                        if let Ok(cm) = serde_json::from_slice::<ClientCtrlMsg>(&pl) {
                            s_in.lock().unwrap().apply_ctrl(cm, &b_in);
                        }
                    } else if let Ok(ev) = RdInputEvent::from_frame(hdr, &pl) {
                        let snap = s_in.lock().unwrap().mon_rects.read().unwrap().clone();
                        inject_input_event(&ev, &snap);
                    }
                }
                _ => break,
            }
        }
        st_in.store(true, Ordering::Release);
        b_in.wake_all();
    });

    let (mut uni_stream, mut last_path_chk, mut idle_timed_out) = (None::<SendStream>, Instant::now(), false);
    while !sess.stop.load(Ordering::Acquire) {
        if conn.close_reason().is_some() {
            sess.stop.store(true, Ordering::Release);
            break;
        }
        let now_ms = conn_epoch.elapsed().as_millis() as u64;
        let idle_ms = now_ms.saturating_sub(last_rx_ms.load(Ordering::Acquire));
        let client_paused = sess.shared.lock().unwrap().is_client_paused();
        if is_idle_timed_out(idle_ms, client_paused) {
            idle_timed_out = true;
            sess.stop.store(true, Ordering::Release);
            break;
        }
        if last_path_chk.elapsed() >= Duration::from_millis(250) {
            last_path_chk = Instant::now();
            let (pk, rtt) = inspect_iroh_path(&conn);
            let mut g = sess.shared.lock().unwrap();
            g.net.path = pk;
            g.net.rtt_ms = rtt;
        }
        let batch = sess.bus.drain_now();
        if batch.closed { break; }
        if batch.reset_uni {
            if let Some(mut old) = uni_stream.take() { let _ = old.reset(1u32.into()); }
        }
        for pkt in batch.ctrls {
            if !send_ctrl_bounded(&mut ctrl_send, &pkt).await { sess.stop.store(true, Ordering::Release); break; }
        }
        let (path_now, _) = inspect_iroh_path(&conn);
        if let Some(mv) = batch.cursor_move {
            let bytes = mv.encode();
            let dgram_ok = path_now != NetPathKind::Relay && conn.max_datagram_size().map(|m| m >= 16).unwrap_or(false);
            if !dgram_ok || conn.send_datagram(Bytes::copy_from_slice(&bytes)).is_err() {
                if !send_ctrl_bounded(&mut ctrl_send, &bytes).await { sess.stop.store(true, Ordering::Release); break; }
            }
        }
        for (ahdr, adata) in batch.audios {
            let pkt = encode_packet(&ahdr, &adata);
            let dgram_ok = path_now != NetPathKind::Relay && conn.max_datagram_size().map(|m| m >= pkt.len()).unwrap_or(false);
            if !dgram_ok || conn.send_datagram(Bytes::from(pkt.clone())).is_err() {
                if !send_ctrl_bounded(&mut ctrl_send, &pkt).await { sess.stop.store(true, Ordering::Release); break; }
            }
        }
        for (hdr, data, is_idr) in batch.videos {
            if uni_stream.is_none() && !is_idr {
                sess.report_stream_reset();
                continue;
            }
            if is_idr || uni_stream.is_none() {
                if let Some(mut old) = uni_stream.take() { let _ = old.finish(); }
                if let Ok(Ok(mut u)) = tokio::time::timeout(Duration::from_secs(3), conn.open_uni()).await {
                    if u.write_all(&[STREAM_TYPE_VIDEO]).await.is_ok() { uni_stream = Some(u); }
                }
            }
            if let Some(ref mut u) = uni_stream {
                let t0 = Instant::now();
                let timeout_ms = (250 + (data.len() as u64 / 512)).min(1200);
                let res = tokio::time::timeout(Duration::from_millis(timeout_ms), write_frame_async(u, &hdr, &data)).await;
                let failed = !matches!(res, Ok(Ok(())));
                sess.report_send_ms(t0.elapsed().as_millis() as u32, failed);
                if failed {
                    if let Some(mut bad) = uni_stream.take() { let _ = bad.reset(1u32.into()); }
                }
            } else {
                sess.report_stream_reset();
            }
        }
        tokio::select! {
            _ = sess.bus.notify.notified() => {}
            _ = conn.closed() => { sess.stop.store(true, Ordering::Release); break; }
            _ = tokio::time::sleep(Duration::from_millis(250)) => {}
        }
    }
    reader.abort();
    let close_reason: &[u8] = if idle_timed_out { b"rd2_idle_timeout" } else { b"rd2_done" };
    conn.close(0u32.into(), close_reason);
    let _ = tokio::task::spawn_blocking(move || sess.shutdown()).await;
}

pub fn inspect_iroh_path(conn: &Connection) -> (NetPathKind, u32) {
    let paths = conn.paths();
    let Some(p) = paths.iter().find(|p| p.is_selected()).or_else(|| paths.iter().next()) else { return (NetPathKind::Relay, 80); };
    let rtt = p.rtt().as_millis() as u32;
    let kind = if p.is_ip() {
        match p.remote_addr() { TransportAddr::Ip(sa) if is_lan_ip(sa.ip()) => NetPathKind::Lan, _ => NetPathKind::Direct }
    } else { NetPathKind::Relay };
    (kind, rtt)
}

pub fn is_lan_ip(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => v4.is_loopback() || v4.is_private() || v4.is_link_local(),
        IpAddr::V6(v6) => v6.is_loopback(),
    }
}

async fn read_line_with_first(first: u8, recv: &mut RecvStream) -> Result<String, ()> {
    if first == b'\n' { return Ok(String::new()); }
    let (mut buf, mut b) = (Vec::with_capacity(64), [0u8; 1]);
    buf.push(first);
    while buf.len() < 256 {
        match recv.read(&mut b).await {
            Ok(Some(1)) => {
                if b[0] == b'\n' { if buf.last() == Some(&b'\r') { buf.pop(); } return String::from_utf8(buf).map_err(|_| ()); }
                buf.push(b[0]);
            }
            _ => return Err(()),
        }
    }
    Err(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_idle_timeout_bounds() {
        assert!(!is_idle_timed_out(34_999, false));
        assert!(is_idle_timed_out(35_000, false));
        assert!(!is_idle_timed_out(35_000, true));
        assert!(!is_idle_timed_out(89_999, true));
        assert!(is_idle_timed_out(90_000, true));
    }
}
