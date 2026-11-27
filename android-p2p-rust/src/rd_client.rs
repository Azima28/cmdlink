use std::collections::{HashMap, VecDeque};
use std::sync::atomic::{AtomicBool, AtomicI64, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;

use iroh::endpoint::{Connection, RecvStream, SendStream};
use tokio::io::AsyncWriteExt;
use tokio::sync::mpsc;
use tokio::task::JoinHandle;
use tokio::time::timeout;

use crate::proxy::{abort_bi, read_line_limited, write_cmd};
use crate::rd_audio::{AudioQueue, MAX_AUDIO_PAYLOAD, MSG_AUDIO_FRAME};
use crate::rd_ring::{FrameMeta, RdRing, ReserveError, RING_DATA_START, RING_MIN_CAPACITY};
use crate::tunnel::{ensure_endpoint, get_runtime, parse_endpoint_addr};

pub const RD2_ALPN: &[u8] = b"cmdlink/2";
pub const HEADER_LEN: usize = 16;
pub const MSG_VIDEO_FRAME: u8 = 0x01;
pub const MSG_CURSOR_MOVE: u8 = 0x02;
pub const MSG_CURSOR_SHAPE: u8 = 0x03;
pub const MSG_CTRL_JSON: u8 = 0x10;
pub const STREAM_TYPE_VIDEO: u8 = 0x01;
pub const STREAM_TYPE_INPUT: u8 = 0x02;

const CONNECT_TIMEOUT: Duration = Duration::from_secs(12);
const AUTH_TIMEOUT: Duration = Duration::from_secs(5);
const MAX_CTRL_PAYLOAD: usize = 1024 * 1024;
const MAX_SHAPE_PAYLOAD: usize = 128 * 128 * 4;
pub const MAX_FRAME_LEN: usize = RING_MIN_CAPACITY - RING_DATA_START;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RdHeader {
    pub msg_type: u8,
    pub flags: u8,
    pub field_a: u16,
    pub field_b: u16,
    pub field_c: u16,
    pub seq_or_id: u32,
    pub payload_len: u32,
}

impl RdHeader {
    pub fn decode(b: &[u8; HEADER_LEN]) -> Self {
        Self {
            msg_type: b[0], flags: b[1],
            field_a: u16::from_be_bytes([b[2], b[3]]),
            field_b: u16::from_be_bytes([b[4], b[5]]),
            field_c: u16::from_be_bytes([b[6], b[7]]),
            seq_or_id: u32::from_be_bytes([b[8], b[9], b[10], b[11]]),
            payload_len: u32::from_be_bytes([b[12], b[13], b[14], b[15]]),
        }
    }
    pub fn encode_ctrl_json(len: u32) -> [u8; HEADER_LEN] {
        let mut out = [0u8; HEADER_LEN];
        out[0] = MSG_CTRL_JSON;
        out[12..16].copy_from_slice(&len.to_be_bytes());
        out
    }
}

#[inline]
pub fn pack_cursor_move(visible: bool, x: u16, y: u16, shape_id: u32) -> i64 {
    ((x as u64) | ((y as u64) << 16) | (if visible { 1u64 << 32 } else { 0 })
        | (((shape_id as u64) & 0x3FFF_FFFF) << 33)) as i64
}

struct SessionQueues {
    ctrl_queue: Mutex<VecDeque<String>>,
    shape_queue: Mutex<VecDeque<Vec<u8>>>,
    audio: AudioQueue,
    cursor_slot: AtomicI64,
}

impl SessionQueues {
    fn new() -> Self {
        Self {
            ctrl_queue: Mutex::new(VecDeque::with_capacity(16)),
            shape_queue: Mutex::new(VecDeque::with_capacity(8)),
            audio: AudioQueue::new(),
            cursor_slot: AtomicI64::new(-1),
        }
    }
}

struct SessionState {
    conn: Connection,
    ring: Mutex<Option<Arc<RdRing>>>,
    queues: SessionQueues,
    closed: AtomicBool,
    close_reason: Mutex<String>,
}

impl SessionState {
    fn shutdown(&self, reason: &str) {
        if self.closed.swap(true, Ordering::AcqRel) { return; }
        if !reason.is_empty() {
            *self.close_reason.lock().unwrap_or_else(|e| e.into_inner()) = reason.to_string();
        }
        let slot = self.ring.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(r) = slot.as_ref() { r.close(); }
        self.queues.audio.close();
        self.conn.close(0u32.into(), b"rd2_closed");
    }
}

pub struct RdSession {
    state: Arc<SessionState>,
    ctrl_tx: mpsc::UnboundedSender<Vec<u8>>,
    input_tx: mpsc::UnboundedSender<Vec<u8>>,
    tasks: Mutex<Vec<JoinHandle<()>>>,
}

static NEXT_HANDLE: AtomicI64 = AtomicI64::new(1);
static SESSIONS: OnceLock<Mutex<HashMap<i64, Arc<RdSession>>>> = OnceLock::new();

fn sessions() -> &'static Mutex<HashMap<i64, Arc<RdSession>>> {
    SESSIONS.get_or_init(|| Mutex::new(HashMap::new()))
}

fn get_session(handle: i64) -> Option<Arc<RdSession>> {
    if handle <= 0 { return None; }
    sessions().lock().unwrap_or_else(|e| e.into_inner()).get(&handle).cloned()
}

pub fn connect_rd(node_id: &str, relay_url: Option<&str>, pin: &str, label: &str) -> Result<i64, String> {
    let addr = parse_endpoint_addr(node_id, relay_url)?;
    let clean_pin = pin.trim();
    if clean_pin.is_empty() || clean_pin.contains('\n') || clean_pin.contains('\r') {
        return Err("Invalid RD2 PIN".to_string());
    }
    let clean_label: String = label.chars().map(|c| if c == '\r' || c == '\n' { ' ' } else { c }).collect();
    let label_str = if clean_label.trim().is_empty() { "Android" } else { clean_label.trim() }.to_string();
    let pin_str = clean_pin.to_string();

    let session = get_runtime()?.block_on(async move {
        let ep = ensure_endpoint().await?;
        let conn = timeout(CONNECT_TIMEOUT, ep.connect(addr, RD2_ALPN))
            .await.map_err(|_| "Timed out connecting RD2 QUIC peer".to_string())?
            .map_err(|e| format!("RD2 connect failed: {e}"))?;

        let (mut ctrl_send, mut ctrl_recv) = timeout(AUTH_TIMEOUT, conn.open_bi())
            .await.map_err(|_| "Timed out opening RD2 control stream".to_string())?
            .map_err(|e| format!("Failed to open RD2 control stream: {e}"))?;

        let auth_line = format!("RD2_AUTH {pin_str} {label_str}\n");
        write_cmd(&mut ctrl_send, &mut ctrl_recv, auth_line.as_bytes(), "RD2_AUTH").await?;

        let reply = timeout(AUTH_TIMEOUT, read_line_limited(&mut ctrl_recv, 256))
            .await.unwrap_or_else(|_| Err("Timed out waiting for RD2_AUTH reply".to_string()))
            .inspect_err(|_| abort_bi(&mut ctrl_send, &mut ctrl_recv))?;

        if reply != "OK" {
            abort_bi(&mut ctrl_send, &mut ctrl_recv);
            let msg = match reply.as_str() {
                "ERR 401" => "PIN rejected by host".to_string(),
                "ERR 403" => "Remote screen disabled by host security policy".to_string(),
                "ERR 429" => "Too many failed attempts; wait 60s".to_string(),
                _ => format!("RD2 auth rejected: {reply}"),
            };
            conn.close(1u32.into(), b"auth_failed");
            return Err(msg);
        }

        let (mut in_send, _in_recv) = timeout(AUTH_TIMEOUT, conn.open_bi())
            .await.map_err(|_| "Timed out opening RD2 input stream".to_string())?
            .map_err(|e| format!("Failed to open RD2 input stream: {e}"))?;
        in_send.write_all(&[STREAM_TYPE_INPUT]).await.map_err(|e| format!("Input preface write: {e}"))?;
        in_send.flush().await.map_err(|e| format!("Input preface flush: {e}"))?;

        let state = Arc::new(SessionState {
            conn: conn.clone(),
            ring: Mutex::new(None),
            queues: SessionQueues::new(),
            closed: AtomicBool::new(false),
            close_reason: Mutex::new(String::new()),
        });
        let (ctrl_tx, ctrl_rx) = mpsc::unbounded_channel();
        let (input_tx, input_rx) = mpsc::unbounded_channel();
        let tasks = vec![
            tokio::spawn(writer_loop(ctrl_send, ctrl_rx, state.clone())),
            tokio::spawn(writer_loop(in_send, input_rx, state.clone())),
            tokio::spawn(ctrl_recv_loop(ctrl_recv, state.clone())),
            tokio::spawn(datagram_loop(conn.clone(), state.clone())),
            tokio::spawn(video_accept_loop(conn, state.clone())),
        ];
        Ok(Arc::new(RdSession { state, ctrl_tx, input_tx, tasks: Mutex::new(tasks) }))
    })?;

    let handle = NEXT_HANDLE.fetch_add(1, Ordering::Relaxed);
    sessions().lock().unwrap_or_else(|e| e.into_inner()).insert(handle, session);
    Ok(handle)
}

pub fn attach_ring(handle: i64, ring: Arc<RdRing>) -> Result<(), String> {
    let sess = get_session(handle).ok_or_else(|| "Invalid RD2 handle".to_string())?;
    let mut slot = sess.state.ring.lock().unwrap_or_else(|e| e.into_inner());
    if sess.state.closed.load(Ordering::Acquire) {
        ring.close();
        return Err("RD2 session already closed".to_string());
    }
    if let Some(prev) = slot.replace(ring) { prev.close(); }
    Ok(())
}

pub fn wait_frame(handle: i64, timeout_ms: i32) -> i32 {
    let Some(sess) = get_session(handle) else { return -1; };
    if sess.state.closed.load(Ordering::Acquire) { return -2; }
    let ring = sess.state.ring.lock().unwrap_or_else(|e| e.into_inner()).clone();
    match ring {
        Some(r) => r.wait_frame(timeout_ms),
        None => {
            std::thread::sleep(Duration::from_millis(timeout_ms.clamp(1, 20) as u64));
            if sess.state.closed.load(Ordering::Acquire) { -2 } else { 0 }
        }
    }
}

pub fn send_ctrl(handle: i64, json: &str) -> Result<(), String> {
    let sess = get_session(handle).ok_or_else(|| "Invalid RD2 handle".to_string())?;
    if sess.state.closed.load(Ordering::Acquire) { return Err("RD2 session closed".to_string()); }
    let payload = json.as_bytes();
    if payload.len() > MAX_CTRL_PAYLOAD { return Err("Control JSON exceeds limit".to_string()); }
    let mut pkt = Vec::with_capacity(HEADER_LEN + payload.len());
    pkt.extend_from_slice(&RdHeader::encode_ctrl_json(payload.len() as u32));
    pkt.extend_from_slice(payload);
    sess.ctrl_tx.send(pkt).map_err(|_| "RD2 control writer closed".to_string())
}

pub fn send_input(handle: i64, packet: &[u8]) -> Result<(), String> {
    let sess = get_session(handle).ok_or_else(|| "Invalid RD2 handle".to_string())?;
    if sess.state.closed.load(Ordering::Acquire) { return Err("RD2 session closed".to_string()); }
    if packet.len() < HEADER_LEN || packet.len() > HEADER_LEN + MAX_CTRL_PAYLOAD {
        return Err("Invalid RD2 input packet size".to_string());
    }
    sess.input_tx.send(packet.to_vec()).map_err(|_| "RD2 input writer closed".to_string())
}

pub fn poll_ctrl(handle: i64) -> String {
    get_session(handle)
        .and_then(|s| s.state.queues.ctrl_queue.lock().unwrap_or_else(|e| e.into_inner()).pop_front())
        .unwrap_or_default()
}

pub fn poll_cursor_move(handle: i64) -> i64 {
    get_session(handle)
        .map(|s| s.state.queues.cursor_slot.swap(-1, Ordering::AcqRel))
        .unwrap_or(-1)
}

pub fn poll_cursor_shape(handle: i64) -> Option<Vec<u8>> {
    get_session(handle)
        .and_then(|s| s.state.queues.shape_queue.lock().unwrap_or_else(|e| e.into_inner()).pop_front())
}

pub fn poll_audio(handle: i64, timeout_ms: i32) -> Option<Vec<u8>> {
    let sess = get_session(handle)?;
    if sess.state.closed.load(Ordering::Acquire) { return None; }
    sess.state.queues.audio.poll(timeout_ms)
}

pub fn close_reason(handle: i64) -> String {
    get_session(handle)
        .map(|s| s.state.close_reason.lock().unwrap_or_else(|e| e.into_inner()).clone())
        .unwrap_or_default()
}

pub fn close_rd(handle: i64) {
    if handle <= 0 { return; }
    if let Some(sess) = sessions().lock().unwrap_or_else(|e| e.into_inner()).remove(&handle) {
        sess.state.shutdown("Closed by client");
        for h in sess.tasks.lock().unwrap_or_else(|e| e.into_inner()).drain(..) { h.abort(); }
    }
}

async fn writer_loop(mut send: SendStream, mut rx: mpsc::UnboundedReceiver<Vec<u8>>, state: Arc<SessionState>) {
    while let Some(pkt) = rx.recv().await {
        if send.write_all(&pkt).await.is_err() { break; }
        while let Ok(more) = rx.try_recv() {
            if send.write_all(&more).await.is_err() {
                state.shutdown("Stream write failed");
                return;
            }
        }
        if send.flush().await.is_err() { break; }
    }
    let _ = send.finish();
}

async fn read_header_async(recv: &mut RecvStream) -> Result<Option<[u8; HEADER_LEN]>, String> {
    let mut hbuf = [0u8; HEADER_LEN];
    let mut filled = 0usize;
    while filled < HEADER_LEN {
        match recv.read(&mut hbuf[filled..]).await {
            Ok(Some(0)) => continue,
            Ok(Some(n)) => filled += n,
            Ok(None) => return if filled == 0 { Ok(None) } else { Err("Truncated header".into()) },
            Err(e) => return Err(format!("Read header failed: {e}")),
        }
    }
    Ok(Some(hbuf))
}

async fn discard_exact(recv: &mut RecvStream, mut rem: usize) -> Result<(), String> {
    let mut scratch = [0u8; 8192];
    while rem > 0 {
        let want = rem.min(scratch.len());
        match recv.read(&mut scratch[..want]).await {
            Ok(Some(0)) => continue,
            Ok(Some(n)) => rem -= n,
            Ok(None) => return Err("Unexpected EOF".into()),
            Err(e) => return Err(format!("Skip failed: {e}")),
        }
    }
    Ok(())
}

fn handle_ctrl_message(hbuf: &[u8; HEADER_LEN], hdr: RdHeader, payload: Vec<u8>, q: &SessionQueues) {
    let len = payload.len();
    match hdr.msg_type {
        MSG_CTRL_JSON => if let Ok(txt) = String::from_utf8(payload) {
            let mut cq = q.ctrl_queue.lock().unwrap_or_else(|e| e.into_inner());
            if cq.len() >= 128 { cq.pop_front(); }
            cq.push_back(txt);
        },
        MSG_CURSOR_SHAPE if len <= MAX_SHAPE_PAYLOAD => {
            let mut pkt = Vec::with_capacity(HEADER_LEN + len);
            pkt.extend_from_slice(hbuf);
            pkt.extend_from_slice(&payload);
            let mut sq = q.shape_queue.lock().unwrap_or_else(|e| e.into_inner());
            if sq.len() >= 32 { sq.pop_front(); }
            sq.push_back(pkt);
        }
        MSG_CURSOR_MOVE => {
            let p = pack_cursor_move((hdr.flags & 0x01) != 0, hdr.field_a, hdr.field_b, hdr.seq_or_id);
            q.cursor_slot.store(p, Ordering::Release);
        }
        MSG_AUDIO_FRAME if len > 0 && len <= MAX_AUDIO_PAYLOAD => {
            let mut pkt = Vec::with_capacity(HEADER_LEN + len);
            pkt.extend_from_slice(hbuf);
            pkt.extend_from_slice(&payload);
            q.audio.push(pkt);
        }
        _ => {}
    }
}

fn handle_datagram(dgram: &[u8], q: &SessionQueues) {
    if dgram.len() < HEADER_LEN { return; }
    let hbuf: &[u8; HEADER_LEN] = dgram[..HEADER_LEN].try_into().unwrap();
    let hdr = RdHeader::decode(hbuf);
    match hdr.msg_type {
        MSG_CURSOR_MOVE if hdr.payload_len == 0 => {
            let p = pack_cursor_move((hdr.flags & 0x01) != 0, hdr.field_a, hdr.field_b, hdr.seq_or_id);
            q.cursor_slot.store(p, Ordering::Release);
        }
        MSG_AUDIO_FRAME => {
            let len = hdr.payload_len as usize;
            if len > 0 && len <= MAX_AUDIO_PAYLOAD && dgram.len() == HEADER_LEN + len {
                q.audio.push(dgram.to_vec());
            }
        }
        _ => {}
    }
}

async fn ctrl_recv_loop(mut recv: RecvStream, state: Arc<SessionState>) {
    while !state.closed.load(Ordering::Acquire) {
        let Ok(Some(hbuf)) = read_header_async(&mut recv).await else { break; };
        let hdr = RdHeader::decode(&hbuf);
        let len = hdr.payload_len as usize;
        if len > MAX_CTRL_PAYLOAD { break; }
        let mut payload = vec![0u8; len];
        if len > 0 && recv.read_exact(&mut payload).await.is_err() { break; }
        handle_ctrl_message(&hbuf, hdr, payload, &state.queues);
    }
    state.shutdown("Host disconnected");
}

async fn datagram_loop(conn: Connection, state: Arc<SessionState>) {
    while !state.closed.load(Ordering::Acquire) {
        let Ok(dgram) = conn.read_datagram().await else { break; };
        handle_datagram(&dgram, &state.queues);
    }
    state.shutdown("Connection closed");
}

async fn video_accept_loop(conn: Connection, state: Arc<SessionState>) {
    let mut active_task: Option<(u64, JoinHandle<()>)> = None;
    while !state.closed.load(Ordering::Acquire) {
        let Ok(mut recv) = conn.accept_uni().await else { break; };
        let sid = recv.id().index();
        let mut first = [0u8; 1];
        if !matches!(timeout(Duration::from_secs(2), recv.read(&mut first)).await, Ok(Ok(Some(1))))
            || first[0] != STREAM_TYPE_VIDEO
        {
            let _ = recv.stop(0u32.into());
            continue;
        }
        if let Some((prev_id, prev_task)) = active_task.take() {
            if sid < prev_id {
                let _ = recv.stop(0u32.into());
                active_task = Some((prev_id, prev_task));
                continue;
            }
            prev_task.abort();
            let _ = prev_task.await;
        }
        let st = state.clone();
        active_task = Some((sid, tokio::spawn(read_video_stream(recv, st))));
    }
    if let Some((_, t)) = active_task { t.abort(); }
}

async fn read_video_stream(mut recv: RecvStream, state: Arc<SessionState>) {
    while !state.closed.load(Ordering::Acquire) {
        let Ok(Some(hbuf)) = read_header_async(&mut recv).await else { break; };
        let hdr = RdHeader::decode(&hbuf);
        let len = hdr.payload_len as usize;
        if hdr.msg_type != MSG_VIDEO_FRAME || len == 0 || len > MAX_FRAME_LEN {
            if len > MAX_FRAME_LEN || discard_exact(&mut recv, len).await.is_err() { break; }
            continue;
        }
        let ring = state.ring.lock().unwrap_or_else(|e| e.into_inner()).clone();
        let Some(ring) = ring else {
            if discard_exact(&mut recv, len).await.is_err() { break; }
            continue;
        };
        let is_idr = (hdr.flags & 0x01) != 0;
        let resv_res = ring.reserve_slot(len, is_idr);
        match resv_res {
            Ok(mut resv) => {
                if recv.read_exact(resv.payload_mut()).await.is_err() { break; }
                resv.commit(FrameMeta {
                    width: hdr.field_a, height: hdr.field_b, flags: hdr.flags,
                    enc_ms_and_fps: hdr.field_c, frame_seq: hdr.seq_or_id,
                });
            }
            Err(ReserveError::Closed) => break,
            Err(ReserveError::SkipFull | ReserveError::SkipNeedIdr) => {
                if discard_exact(&mut recv, len).await.is_err() { break; }
            }
        };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mk_hdr(msg: u8, flags: u8, a: u16, b: u16, c: u16, seq: u32, len: u32) -> [u8; HEADER_LEN] {
        let mut h = [0u8; HEADER_LEN];
        h[0] = msg; h[1] = flags;
        h[2..4].copy_from_slice(&a.to_be_bytes());
        h[4..6].copy_from_slice(&b.to_be_bytes());
        h[6..8].copy_from_slice(&c.to_be_bytes());
        h[8..12].copy_from_slice(&seq.to_be_bytes());
        h[12..16].copy_from_slice(&len.to_be_bytes());
        h
    }

    #[test]
    fn header_and_cursor_packing_match_wire_contract() {
        assert!(MAX_FRAME_LEN >= 4 * 1024 * 1024);
        let dec = RdHeader::decode(&RdHeader::encode_ctrl_json(42));
        assert_eq!((dec.msg_type, dec.payload_len), (MSG_CTRL_JSON, 42));
        let raw = [0x01, 0x03, 0x07, 0x80, 0x04, 0x38, 0x0c, 0x3c, 0x01, 0x02, 0x03, 0x04, 0, 0, 0xab, 0xcd];
        let h = RdHeader::decode(&raw);
        assert_eq!((h.msg_type, h.flags, h.field_a, h.field_b, h.field_c), (1, 3, 1920, 1080, 0x0c3c));
        assert_eq!((h.seq_or_id, h.payload_len), (0x0102_0304, 0xabcd));
        let u = pack_cursor_move(true, 12345, 54321, 0x7FFF_FFFF) as u64;
        assert_eq!((u & 0xFFFF, (u >> 16) & 0xFFFF, (u >> 32) & 1), (12345, 54321, 1));
        assert_eq!(((u >> 33) & 0x3FFF_FFFF, u >> 63), (0x3FFF_FFFF, 0));
    }

    #[test]
    fn audio_frame_routes_from_datagram_and_ctrl_fallback() {
        let qs = SessionQueues::new();
        let hdr = mk_hdr(MSG_AUDIO_FRAME, 0x01, 48, 2, 480, 7, 488);
        let mut dgram = Vec::with_capacity(16 + 488);
        dgram.extend_from_slice(&hdr);
        dgram.extend_from_slice(&vec![0xA5; 488]);
        handle_datagram(&dgram, &qs);
        handle_datagram(&dgram[..20], &qs);
        let got = qs.audio.poll(0).unwrap();
        assert_eq!((got.len(), RdHeader::decode(got[..16].try_into().unwrap()).seq_or_id), (504, 7));

        let hdr2 = mk_hdr(MSG_AUDIO_FRAME, 0x01, 48, 2, 480, 8, 488);
        handle_ctrl_message(&hdr2, RdHeader::decode(&hdr2), vec![0x5A; 488], &qs);
        let got2 = qs.audio.poll(0).unwrap();
        assert_eq!((got2.len(), got2[16], qs.audio.poll(0)), (504, 0x5A, None));

        handle_datagram(&mk_hdr(MSG_CURSOR_MOVE, 0x01, 100, 200, 0, 9, 0), &qs);
        assert!(qs.cursor_slot.swap(-1, Ordering::AcqRel) >= 0);
    }
}
