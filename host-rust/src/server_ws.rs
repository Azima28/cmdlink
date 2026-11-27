use crate::audit_log;
use crate::consent_ui::{prompt_guest_consent, ConsentOutcome};
use crate::manager::SessionManager;
use crate::protocol::{WsClientMsg, WsServerMsg};
use crate::rd_adaptive::NetPathKind;
use crate::rd_proto::{encode_packet, HostCtrlMsg};
use crate::rd_session::{is_lan_ip, RdSession};
use crate::server::is_trusted_iroh_bridge;
use crate::trust;
use crate::ws::{
    complete_ws_handshake, read_ws_frame, write_json_response, write_ws_binary, write_ws_close,
    write_ws_pong, write_ws_text, HttpRequest, WsFragState, WsFrame,
};
use serde_json::json;
use std::collections::VecDeque;
use std::net::{Shutdown, TcpStream};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{mpsc, Arc, Condvar, Mutex};
use std::thread;
use std::time::{Duration, Instant};

const WS_READ_TIMEOUT: Duration = Duration::from_secs(20);
const WS_PING_INTERVAL: Duration = Duration::from_secs(19);
const WS_IDLE_TIMEOUT: Duration = Duration::from_secs(60);

fn write_ws_ping(stream: &mut TcpStream) -> std::io::Result<()> {
    use std::io::Write;
    stream.write_all(&[0x89, 0x00])?;
    stream.flush()
}

fn is_read_timeout(err: &std::io::Error) -> bool {
    matches!(
        err.kind(),
        std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut
    )
}

struct WsOutQueue {
    prio: VecDeque<WsServerMsg>,
    normal: VecDeque<WsServerMsg>,
    closed: bool,
}

fn push_out_prio(out_q: &Arc<(Mutex<WsOutQueue>, Condvar)>, msg: WsServerMsg) {
    let (lock, cvar) = &**out_q;
    let mut q = lock.lock().unwrap();
    if !q.closed {
        q.prio.push_back(msg);
        cvar.notify_one();
    }
}

fn classify_out_push(q: &mut WsOutQueue, msg: WsServerMsg) {
    match msg {
        WsServerMsg::HistoryChunk { .. }
        | WsServerMsg::Pong
        | WsServerMsg::Error { .. }
        | WsServerMsg::Snapshot { .. } => q.prio.push_back(msg),
        _ => q.normal.push_back(msg),
    }
}

fn pop_next_out(q: &mut WsOutQueue) -> Option<WsServerMsg> {
    q.prio.pop_front().or_else(|| q.normal.pop_front())
}

pub fn handle_websocket(mut stream: TcpStream, req: HttpRequest, mgr: Arc<SessionManager>) {
    let Some(session_id) = req.query.get("session").cloned() else {
        write_json_response(
            &mut stream,
            400,
            "Bad Request",
            r#"{"error":"Missing ?session=<id>"}"#,
        );
        return;
    };

    let handle = match mgr.resolve_or_attach(&session_id) {
        Ok(h) => h,
        Err(e) => {
            write_json_response(
                &mut stream,
                404,
                "Not Found",
                &json!({ "error": e }).to_string(),
            );
            return;
        }
    };

    let ws_key = req.header("sec-websocket-key").unwrap_or("");
    if complete_ws_handshake(&mut stream, ws_key).is_err() {
        return;
    }

    let _ = stream.set_read_timeout(Some(WS_READ_TIMEOUT));
    let _ = stream.set_write_timeout(Some(Duration::from_secs(15)));

    let Ok(write_clone) = stream.try_clone() else {
        return;
    };
    let write_lock = Arc::new(Mutex::new(write_clone));

    let out_q = Arc::new((
        Mutex::new(WsOutQueue {
            prio: VecDeque::new(),
            normal: VecDeque::new(),
            closed: false,
        }),
        Condvar::new(),
    ));
    let (sub_tx, sub_rx) = mpsc::channel::<WsServerMsg>();
    let sub_id = mgr.next_subscriber_id();
    let initial = mgr.subscribe(&handle, sub_id, sub_tx);
    push_out_prio(&out_q, initial);

    let q_relay = out_q.clone();
    let relay = thread::spawn(move || {
        while let Ok(msg) = sub_rx.recv() {
            let (lock, cvar) = &*q_relay;
            let mut q = lock.lock().unwrap();
            if q.closed {
                break;
            }
            classify_out_push(&mut q, msg);
            for _ in 0..64 {
                let Ok(more) = sub_rx.try_recv() else { break };
                classify_out_push(&mut q, more);
            }
            cvar.notify_one();
        }
    });

    let q_writer = out_q.clone();
    let w_ref = write_lock.clone();
    let writer = thread::spawn(move || {
        let mut write_failed = false;
        loop {
            let msg = {
                let (lock, cvar) = &*q_writer;
                let mut q = lock.lock().unwrap();
                loop {
                    if let Some(m) = pop_next_out(&mut q) {
                        break Some(m);
                    }
                    if q.closed {
                        break None;
                    }
                    q = cvar.wait(q).unwrap();
                }
            };
            let Some(msg) = msg else { break };
            let Ok(json) = serde_json::to_string(&msg) else {
                continue;
            };
            if write_ws_text(&mut *w_ref.lock().unwrap(), &json).is_err() {
                let (lock, cvar) = &*q_writer;
                let mut q = lock.lock().unwrap();
                q.closed = true;
                q.prio.clear();
                q.normal.clear();
                cvar.notify_all();
                write_failed = true;
                break;
            }
        }
        if let Ok(mut w) = w_ref.lock() {
            if !write_failed {
                let _ = write_ws_close(&mut *w);
            }
            let _ = w.shutdown(Shutdown::Both);
        }
    });

    let mut frag = WsFragState::default();
    let mut last_rx = Instant::now();
    let mut last_ping = Instant::now();
    let mut clean_close = false;
    loop {
        match read_ws_frame(&mut stream, &mut frag) {
            Ok(WsFrame::Text(txt)) => {
                last_rx = Instant::now();
                if let Ok(client_msg) = serde_json::from_str::<WsClientMsg>(&txt) {
                    match client_msg {
                        WsClientMsg::Input { data } => {
                            if let Err(e) = mgr.send_input(&handle, &data) {
                                push_out_prio(&out_q, WsServerMsg::Error { message: e });
                            }
                        }
                        WsClientMsg::Key {
                            key,
                            ctrl,
                            alt,
                            shift,
                            win,
                        } => {
                            if let Err(e) = mgr.send_key(&handle, &key, ctrl, alt, shift, win) {
                                push_out_prio(&out_q, WsServerMsg::Error { message: e });
                            }
                        }
                        WsClientMsg::Resize { cols, rows } => {
                            let _ = mgr.resize(&handle, cols, rows);
                        }
                        WsClientMsg::Signal { signal } => {
                            let _ = mgr.send_signal(&session_id, &signal);
                        }
                        WsClientMsg::Focus => {
                            let _ = mgr.focus_session(&session_id);
                        }
                        WsClientMsg::Clear => {
                            mgr.clear_session(&handle);
                        }
                        WsClientMsg::History { before, limit } => {
                            let chunk = mgr.read_history(&handle, before, limit);
                            push_out_prio(&out_q, chunk);
                        }
                        WsClientMsg::Ping => {
                            push_out_prio(&out_q, WsServerMsg::Pong);
                        }
                    }
                }
            }
            Ok(WsFrame::Ping(payload)) => {
                last_rx = Instant::now();
                let _ = write_ws_pong(&mut *write_lock.lock().unwrap(), &payload);
            }
            Ok(WsFrame::Binary(_)) | Ok(WsFrame::Pong) => {
                last_rx = Instant::now();
            }
            Ok(WsFrame::Close) => {
                clean_close = true;
                break;
            }
            Err(ref e) if is_read_timeout(e) => {
                if last_rx.elapsed() >= WS_IDLE_TIMEOUT {
                    break;
                }
                if last_ping.elapsed() >= WS_PING_INTERVAL {
                    if write_ws_ping(&mut *write_lock.lock().unwrap()).is_err() {
                        break;
                    }
                    last_ping = Instant::now();
                }
            }
            Err(_) => break,
        }
    }

    mgr.unsubscribe(&handle, sub_id);
    if !clean_close {
        let _ = stream.shutdown(Shutdown::Both);
    }
    {
        let (lock, cvar) = &*out_q;
        let mut q = lock.lock().unwrap();
        q.closed = true;
        cvar.notify_all();
    }
    let _ = relay.join();
    let _ = writer.join();
}

pub fn handle_rd_websocket(mut stream: TcpStream, req: HttpRequest, host_name: String) {
    let ws_key = req.header("sec-websocket-key").unwrap_or("");
    if complete_ws_handshake(&mut stream, ws_key).is_err() {
        return;
    }
    let _ = stream.set_read_timeout(Some(WS_READ_TIMEOUT));
    let _ = stream.set_write_timeout(Some(Duration::from_secs(15)));
    let Ok(write_clone) = stream.try_clone() else {
        return;
    };
    let Ok(shutdown_handle) = stream.try_clone() else {
        return;
    };
    let write_lock = Arc::new(Mutex::new(write_clone));

    let client_label = req
        .query
        .get("label")
        .filter(|s| !s.trim().is_empty())
        .cloned()
        .unwrap_or_else(|| "LAN Client".into());
    let peer_addr_ip = stream.peer_addr().ok().map(|a| a.ip());
    let path_kind = peer_addr_ip
        .map(|ip| if is_lan_ip(ip) { NetPathKind::Lan } else { NetPathKind::Direct })
        .unwrap_or(NetPathKind::Lan);
    let peer_id = req
        .header("x-cmdlink-peer-id")
        .filter(|_| peer_addr_ip.map(|ip| is_trusted_iroh_bridge(&req, ip)).unwrap_or(false))
        .map(str::to_string)
        .unwrap_or_else(|| peer_addr_ip.map(|ip| ip.to_string()).unwrap_or_else(|| "lan".into()));

    if trust::policy_snapshot().access_mode.eq_ignore_ascii_case("guest") {
        let pending = HostCtrlMsg::ConsentPending { timeout_s: 30 }.to_packet();
        if write_ws_binary(&mut *write_lock.lock().unwrap(), &pending).is_err() {
            return;
        }
        let outcome = prompt_guest_consent(&client_label, 30, Arc::new(AtomicBool::new(false)));
        match outcome {
            ConsentOutcome::Allowed => audit_log::log_event("consent_allow", &peer_id, &client_label),
            ConsentOutcome::Denied(reason) => {
                audit_log::log_event("consent_deny", &peer_id, &reason);
                let mut w = write_lock.lock().unwrap();
                let _ = write_ws_binary(&mut *w, &HostCtrlMsg::ConsentDenied { reason }.to_packet());
                let _ = write_ws_close(&mut *w);
                return;
            }
        }
    }

    let sess = RdSession::start(client_label, peer_id, host_name, path_kind);
    let (bus_in, stop_in) = (sess.bus.clone(), sess.stop.clone());
    let sess_reader_bus = bus_in.clone();
    let sess_reader_stop = stop_in.clone();
    let reader_sess = Arc::new(sess);
    let r_ref = reader_sess.clone();
    let reader_write = write_lock.clone();

    let reader = thread::spawn(move || {
        let mut frag = WsFragState::default();
        let mut last_rx = Instant::now();
        let mut last_ping = Instant::now();
        while !sess_reader_stop.load(Ordering::Acquire) {
            match read_ws_frame(&mut stream, &mut frag) {
                Ok(WsFrame::Binary(bytes)) => {
                    last_rx = Instant::now();
                    r_ref.handle_client_packet(&bytes);
                }
                Ok(WsFrame::Text(txt)) => {
                    last_rx = Instant::now();
                    r_ref.handle_client_json_text(&txt);
                }
                Ok(WsFrame::Ping(p)) => {
                    last_rx = Instant::now();
                    if write_ws_pong(&mut *reader_write.lock().unwrap(), &p).is_err() {
                        break;
                    }
                }
                Ok(WsFrame::Pong) => {
                    last_rx = Instant::now();
                }
                Ok(WsFrame::Close) => break,
                Err(ref e) if is_read_timeout(e) => {
                    if last_rx.elapsed() >= WS_IDLE_TIMEOUT {
                        break;
                    }
                    if last_ping.elapsed() >= WS_PING_INTERVAL {
                        if write_ws_ping(&mut *reader_write.lock().unwrap()).is_err() {
                            break;
                        }
                        last_ping = Instant::now();
                    }
                }
                Err(_) => break,
            }
        }
        sess_reader_stop.store(true, Ordering::Release);
        sess_reader_bus.wake_all();
    });

    while !stop_in.load(Ordering::Acquire) {
        let batch = bus_in.drain_sync(100);
        if batch.closed {
            break;
        }
        for pkt in batch.ctrls {
            if write_ws_binary(&mut *write_lock.lock().unwrap(), &pkt).is_err() {
                stop_in.store(true, Ordering::Release);
                break;
            }
        }
        if let Some(mv) = batch.cursor_move {
            if write_ws_binary(&mut *write_lock.lock().unwrap(), &mv.encode()).is_err() {
                stop_in.store(true, Ordering::Release);
                break;
            }
        }
        for (ahdr, adata) in batch.audios {
            if write_ws_binary(&mut *write_lock.lock().unwrap(), &encode_packet(&ahdr, &adata)).is_err() {
                stop_in.store(true, Ordering::Release);
                break;
            }
        }
        for (hdr, data, _) in batch.videos {
            let t0 = Instant::now();
            if write_ws_binary(&mut *write_lock.lock().unwrap(), &encode_packet(&hdr, &data)).is_err() {
                stop_in.store(true, Ordering::Release);
                break;
            }
            reader_sess.report_send_ms(t0.elapsed().as_millis() as u32, false);
        }
    }

    stop_in.store(true, Ordering::Release);
    if let Ok(mut w) = write_lock.lock() {
        let _ = w.set_write_timeout(Some(Duration::from_millis(400)));
        let _ = write_ws_close(&mut *w);
    }
    let _ = shutdown_handle.shutdown(Shutdown::Both);
    let _ = reader.join();
    drop(reader_sess);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_out_queue_prioritizes_history_and_pong_over_output() {
        let mut q = WsOutQueue {
            prio: VecDeque::new(),
            normal: VecDeque::new(),
            closed: false,
        };
        for i in 0..1000 {
            classify_out_push(&mut q, WsServerMsg::Output { data: format!("out-{}", i) });
        }
        classify_out_push(
            &mut q,
            WsServerMsg::HistoryChunk {
                data: "old".into(),
                start_offset: 0,
                end_offset: 3,
                has_more: false,
                mode: "stream".into(),
            },
        );
        classify_out_push(&mut q, WsServerMsg::Pong);
        classify_out_push(&mut q, WsServerMsg::Error { message: "err".into() });

        assert!(matches!(pop_next_out(&mut q), Some(WsServerMsg::HistoryChunk { .. })));
        assert!(matches!(pop_next_out(&mut q), Some(WsServerMsg::Pong)));
        assert!(matches!(pop_next_out(&mut q), Some(WsServerMsg::Error { .. })));
        assert!(matches!(pop_next_out(&mut q), Some(WsServerMsg::Output { .. })));
    }
}
