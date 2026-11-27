use crate::audit_log;
use crate::overlay_bar::OverlayBarHandle;
use crate::privacy_curtain;
use crate::rd_adaptive::{AdaptReason, AdaptiveEngine, NetPathKind, NetworkInput, PresetMode, TelemetryInput};
use crate::rd_audio::RdAudioCapture;
use crate::rd_capture::{enumerate_monitors, CaptureInitError, CaptureOutput, CursorUpdate, DesktopCapturer, MonitorEntry};
use crate::rd_clipboard::ClipboardSync;
use crate::rd_encode::{probe_encoder_kind, VideoEncoder};
pub use crate::rd_iroh::{handle_iroh_rd2_connection, is_lan_ip};
use crate::rd_input::{inject_input_event, MonRect};
use crate::rd_proto::{
    decode_packet, encode_packet, ClientCtrlMsg, FrameHeader, HostCtrlMsg,
    RdInputEvent, MAX_CLIENT_PAYLOAD, MSG_CTRL_JSON, VIDEO_FLAG_IDR, VIDEO_FLAG_SHARP_POLISH,
};
use crate::rd_vdd::{compute_phone_virtual_mode, is_vdd_installed, VirtualDisplaySession};
use crate::{trust, win_service};
use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex, RwLock};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};
use tokio::sync::Notify;
use windows::Win32::Graphics::Direct3D11::ID3D11Texture2D;

struct ActiveEntry { peer_id: String, stop: Arc<AtomicBool>, bus: Arc<OutboundBus>, done: Arc<(Mutex<bool>, Condvar)> }
static ACTIVE_SESSIONS: Mutex<Vec<ActiveEntry>> = Mutex::new(Vec::new());
static PANIC_EPOCH: AtomicU64 = AtomicU64::new(0);
static SESSION_EPOCH: AtomicU64 = AtomicU64::new(0);

pub fn trigger_panic_disconnect() {
    PANIC_EPOCH.fetch_add(1, Ordering::AcqRel);
    privacy_curtain::force_teardown();
    if let Ok(mut list) = ACTIVE_SESSIONS.try_lock() {
        for e in list.drain(..) { e.stop.store(true, Ordering::Release); if let Ok(mut g) = e.bus.st.try_lock() { g.closed = true; } e.bus.wake_all(); }
    }
    std::thread::spawn(|| { audit_log::log_event("panic_disconnect", "host_hotkey", "Ctrl+Alt+Shift+Backspace"); disconnect_all_sessions(); });
}

pub fn disconnect_peer(peer_id: &str) {
    let target = peer_id.trim();
    if target.is_empty() { return; }
    let matched: Vec<_> = {
        let mut list = ACTIVE_SESSIONS.lock().unwrap();
        let (mut out, mut keep) = (Vec::new(), Vec::new());
        for e in list.drain(..) { if e.peer_id == target { out.push(e); } else { keep.push(e); } }
        *list = keep; out
    };
    stop_and_wait_entries(matched);
}

pub fn disconnect_all_sessions() { stop_and_wait_entries(ACTIVE_SESSIONS.lock().unwrap().drain(..).collect()); }

fn stop_and_wait_entries(prev: Vec<ActiveEntry>) {
    if prev.is_empty() { return; }
    for e in &prev { e.stop.store(true, Ordering::Release); e.bus.st.lock().unwrap().closed = true; e.bus.wake_all(); }
    let deadline = Instant::now() + Duration::from_millis(1500);
    for e in prev {
        let mut g = e.done.0.lock().unwrap();
        while !*g { let rem = deadline.saturating_duration_since(Instant::now()); if rem.is_zero() { break; } g = e.done.1.wait_timeout(g, rem).unwrap().0; }
    }
}

fn claim_active_session(peer_id: &str, stop: Arc<AtomicBool>, bus: Arc<OutboundBus>, done: Arc<(Mutex<bool>, Condvar)>) -> u64 {
    let epoch = SESSION_EPOCH.fetch_add(1, Ordering::AcqRel) + 1;
    let prev: Vec<_> = { let mut list = ACTIVE_SESSIONS.lock().unwrap(); let old = list.drain(..).collect(); list.push(ActiveEntry { peer_id: peer_id.into(), stop, bus, done }); old };
    stop_and_wait_entries(prev);
    epoch
}

pub struct OutboundBatch { pub ctrls: Vec<Vec<u8>>, pub cursor_move: Option<FrameHeader>, pub audios: Vec<(FrameHeader, Vec<u8>)>, pub videos: Vec<(FrameHeader, Vec<u8>, bool)>, pub reset_uni: bool, pub closed: bool }
#[derive(Default)]
struct OutboundState { ctrl: VecDeque<Vec<u8>>, cursor_move: Option<FrameHeader>, audio: VecDeque<(FrameHeader, Vec<u8>)>, video: VecDeque<(FrameHeader, Vec<u8>, bool)>, reset_uni: bool, closed: bool }
pub struct OutboundBus { st: Mutex<OutboundState>, cvar: Condvar, pub notify: Notify }

impl OutboundBus {
    fn new() -> Self { Self { st: Mutex::new(OutboundState::default()), cvar: Condvar::new(), notify: Notify::new() } }
    pub fn wake_all(&self) { self.cvar.notify_all(); self.notify.notify_one(); }
    pub fn push_ctrl(&self, pkt: Vec<u8>) { { let mut g = self.st.lock().unwrap(); if g.ctrl.len() >= 128 { g.ctrl.pop_front(); } g.ctrl.push_back(pkt); } self.wake_all(); }
    fn push_cursor_move(&self, hdr: FrameHeader) { self.st.lock().unwrap().cursor_move = Some(hdr); self.wake_all(); }
    pub fn push_audio(&self, hdr: FrameHeader, data: Vec<u8>) { { let mut g = self.st.lock().unwrap(); if g.audio.len() >= 8 { g.audio.pop_front(); } g.audio.push_back((hdr, data)); } self.wake_all(); }
    fn push_video(&self, hdr: FrameHeader, data: Vec<u8>, is_idr: bool) -> bool {
        let mut g = self.st.lock().unwrap();
        if g.video.len() >= 4 { if !is_idr { return false; } g.video.clear(); g.reset_uni = true; }
        g.video.push_back((hdr, data, is_idr)); drop(g); self.wake_all(); true
    }
    pub fn drain_sync(&self, wait_ms: u64) -> OutboundBatch {
        let mut g = self.st.lock().unwrap();
        if g.ctrl.is_empty() && g.cursor_move.is_none() && g.audio.is_empty() && g.video.is_empty() && !g.closed {
            g = self.cvar.wait_timeout(g, Duration::from_millis(wait_ms)).unwrap().0;
        }
        Self::take(&mut g)
    }
    pub fn drain_now(&self) -> OutboundBatch { Self::take(&mut self.st.lock().unwrap()) }
    fn take(g: &mut OutboundState) -> OutboundBatch {
        OutboundBatch {
            ctrls: g.ctrl.drain(..).collect(), cursor_move: g.cursor_move.take(),
            audios: g.audio.drain(..).collect(), videos: g.video.drain(..).collect(),
            reset_uni: std::mem::take(&mut g.reset_uni), closed: g.closed,
        }
    }
}

pub struct SessionShared {
    started: bool, monitor_id: usize, monitor_dirty: bool, max_w: u16, max_h: u16, max_fps: u8,
    preset: PresetMode, client_paused: bool, force_idr: bool, telemetry: Option<TelemetryInput>,
    auto_size: bool, view_w: u16, view_h: u16, phone_dpi: u16, display_cfg_dirty: bool,
    auto_size_toggled: bool, active_vdd_mon_id: Option<usize>,
    pub net: NetworkInput, pub mon_rects: Arc<RwLock<Vec<MonRect>>>,
    audio_enabled: bool, pending_clipboard: Option<String>, pending_privacy: Option<bool>, pending_sas: bool,
}

impl SessionShared {
    fn new(path: NetPathKind, mon_rects: Arc<RwLock<Vec<MonRect>>>) -> Self {
        Self {
            started: false, monitor_id: 0, monitor_dirty: false, max_w: 2560, max_h: 1440, max_fps: 60,
            preset: PresetMode::Auto, client_paused: false, force_idr: true, telemetry: None,
            auto_size: false, view_w: 0, view_h: 0, phone_dpi: 0, display_cfg_dirty: false,
            auto_size_toggled: false, active_vdd_mon_id: None,
            net: NetworkInput { path, rtt_ms: if path == NetPathKind::Relay { 90 } else { 5 }, last_send_ms: 2, stalled: false },
            mon_rects, audio_enabled: false, pending_clipboard: None, pending_privacy: None, pending_sas: false,
        }
    }
    pub fn is_client_paused(&self) -> bool { self.client_paused }
    pub fn apply_ctrl(&mut self, msg: ClientCtrlMsg, bus: &OutboundBus) {
        match msg {
            ClientCtrlMsg::Start { monitor, max_w, max_h, max_fps, preset, auto_size, view_w, view_h, phone_dpi } => {
                if self.monitor_id != monitor { self.monitor_dirty = true; }
                let auto_changed = !self.started || self.auto_size != auto_size;
                self.monitor_id = monitor; self.max_w = max_w.clamp(320, 3840); self.max_h = max_h.clamp(240, 3840);
                self.max_fps = max_fps.clamp(10, 60); self.preset = PresetMode::from_str(&preset); self.auto_size = auto_size;
                if view_w >= 200 && view_h >= 200 { self.view_w = view_w; self.view_h = view_h; }
                if phone_dpi > 0 { self.phone_dpi = phone_dpi; }
                if auto_size || self.active_vdd_mon_id.is_some() { self.display_cfg_dirty = true; }
                if auto_changed { self.auto_size_toggled = true; }
                self.client_paused = false; self.started = true; self.force_idr = true;
            }
            ClientCtrlMsg::Pause => self.client_paused = true,
            ClientCtrlMsg::Resume => { self.client_paused = false; self.force_idr = true; }
            ClientCtrlMsg::Pli => { self.force_idr = true; bus.st.lock().unwrap().reset_uni = true; bus.wake_all(); }
            ClientCtrlMsg::Preset { mode, monitor, max_w, max_h, max_fps } => {
                if self.auto_size && self.active_vdd_mon_id.map(|id| id != monitor).unwrap_or(false) {
                    self.auto_size = false; self.display_cfg_dirty = true; self.auto_size_toggled = true;
                }
                if self.monitor_id != monitor { self.monitor_dirty = true; }
                self.monitor_id = monitor;
                if let Some(w) = max_w { self.max_w = w.clamp(320, 3840); }
                if let Some(h) = max_h { self.max_h = h.clamp(240, 3840); }
                if let Some(fps) = max_fps { self.max_fps = fps.clamp(10, 60); }
                self.preset = PresetMode::from_str(&mode); self.force_idr = true;
            }
            ClientCtrlMsg::DisplayConfig { auto_size, view_w, view_h, phone_dpi } => {
                let (prev_auto, prev_vw, prev_vh, prev_dpi) = (self.auto_size, self.view_w, self.view_h, self.phone_dpi);
                self.auto_size = auto_size;
                if view_w >= 200 && view_h >= 200 { self.view_w = view_w; self.view_h = view_h; }
                if phone_dpi > 0 { self.phone_dpi = phone_dpi; }
                if prev_auto != auto_size { self.auto_size_toggled = true; self.display_cfg_dirty = true; }
                else if (auto_size && (self.view_w != prev_vw || self.view_h != prev_vh || self.phone_dpi != prev_dpi))
                    || (!auto_size && self.active_vdd_mon_id.is_some()) { self.display_cfg_dirty = true; }
            }
            ClientCtrlMsg::Telemetry { decode_ms, dropped, queue_depth, thermal, view_w, view_h, zoom } => {
                self.telemetry = Some(TelemetryInput { decode_ms, dropped_total: dropped, queue_depth, thermal, view_w, view_h, zoom });
            }
            ClientCtrlMsg::Audio { enabled } => self.audio_enabled = enabled,
            ClientCtrlMsg::ClipboardSet { text } => self.pending_clipboard = Some(text),
            ClientCtrlMsg::PrivacyScreen { enabled } => self.pending_privacy = Some(enabled),
            ClientCtrlMsg::Sas => self.pending_sas = true,
        }
    }
}

pub struct RdSession {
    pub shared: Arc<Mutex<SessionShared>>, pub bus: Arc<OutboundBus>, pub stop: Arc<AtomicBool>, worker: Option<JoinHandle<()>>,
}

impl RdSession {
    pub fn start(client_label: String, peer_id: String, host_name: String, path_kind: NetPathKind) -> Self {
        let (stop, bus, done) = (Arc::new(AtomicBool::new(false)), Arc::new(OutboundBus::new()), Arc::new((Mutex::new(false), Condvar::new())));
        let my_epoch = claim_active_session(&peer_id, stop.clone(), bus.clone(), done.clone());
        audit_log::log_event("rd_connect", &peer_id, &client_label);
        let shared = Arc::new(Mutex::new(SessionShared::new(path_kind, Arc::new(RwLock::new(send_hello_packet(&bus, &host_name))))));
        let worker = spawn_capture_worker(client_label, peer_id, path_kind, shared.clone(), bus.clone(), stop.clone(), done, my_epoch);
        Self { shared, bus, stop, worker: Some(worker) }
    }
    pub fn handle_client_packet(&self, bytes: &[u8]) {
        if let Ok((hdr, pl)) = decode_packet(bytes, MAX_CLIENT_PAYLOAD) {
            if hdr.msg_type == MSG_CTRL_JSON {
                if let Ok(cm) = serde_json::from_slice::<ClientCtrlMsg>(pl) { self.shared.lock().unwrap().apply_ctrl(cm, &self.bus); }
            } else if let Ok(ev) = RdInputEvent::from_frame(hdr, pl) {
                let snap = self.shared.lock().unwrap().mon_rects.read().unwrap().clone();
                inject_input_event(&ev, &snap);
            }
        }
    }
    pub fn handle_client_json_text(&self, txt: &str) {
        if let Ok(cm) = serde_json::from_str::<ClientCtrlMsg>(txt) { self.shared.lock().unwrap().apply_ctrl(cm, &self.bus); }
    }
    pub fn report_send_ms(&self, ms: u32, failed: bool) {
        let mut g = self.shared.lock().unwrap(); g.net.last_send_ms = ms;
        if failed || ms >= if g.net.path == NetPathKind::Relay { 750 } else { 400 } { g.net.stalled = true; if failed { g.force_idr = true; } }
    }
    pub fn report_stream_reset(&self) { let mut g = self.shared.lock().unwrap(); g.net.stalled = true; g.force_idr = true; }
    pub fn shutdown(&mut self) { self.stop.store(true, Ordering::Release); self.bus.wake_all(); if let Some(w) = self.worker.take() { let _ = w.join(); } }
}
impl Drop for RdSession { fn drop(&mut self) { self.shutdown(); } }

fn spawn_capture_worker(
    client_label: String, peer_id: String, path_kind: NetPathKind, shared: Arc<Mutex<SessionShared>>,
    bus: Arc<OutboundBus>, stop: Arc<AtomicBool>, done: Arc<(Mutex<bool>, Condvar)>, my_epoch: u64,
) -> JoinHandle<()> {
    std::thread::Builder::new().name("cmdlink-rd-cap".into()).spawn(move || {
        let (start_t, panic_epoch_0) = (Instant::now(), PANIC_EPOCH.load(Ordering::Acquire));
        let now_ms = || start_t.elapsed().as_millis() as u64;
        let bar = OverlayBarHandle::show(&client_label, Arc::new(Notify::new()));
        let (mut clip_sync, mut audio_cap) = (ClipboardSync::new(), None::<RdAudioCapture>);
        let (mut capturer, mut encoder, mut adaptive) = (None::<DesktopCapturer>, None::<VideoEncoder>, None::<AdaptiveEngine>);
        let (mut vdd_sess, mut last_tex) = (None::<VirtualDisplaySession>, None::<ID3D11Texture2D>);
        let (mut last_state, mut last_hp, mut last_pol, mut stats_t) = (String::new(), false, Instant::now(), Instant::now());
        let (mut priv_on, mut win_frames, mut win_bytes, mut last_enc_ms, mut seq) = (false, 0u32, 0u64, 0u32, 1u32);
        let (mut vdd_unsupported_emitted, mut cap_luid, mut disconnect_reason) = (false, 0u64, "closed");

        while !stop.load(Ordering::Acquire) {
            privacy_curtain::ping_heartbeat();
            if PANIC_EPOCH.load(Ordering::Acquire) != panic_epoch_0 { disconnect_reason = "panic_hotkey"; break; }
            if bar.is_disconnect_requested() { disconnect_reason = "host_bar"; break; }
            if last_pol.elapsed() >= Duration::from_millis(500) {
                last_pol = Instant::now();
                if !trust::policy_snapshot().allow_screen { emit_state(&bus, &mut last_state, "paused_by_host", "Disabled by host Security policy"); disconnect_reason = "policy_disabled"; break; }
            }
            let hp = bar.is_paused();
            if hp != last_hp {
                last_hp = hp;
                if hp { emit_state(&bus, &mut last_state, "paused_by_host", "Paused by host"); }
                else { emit_state(&bus, &mut last_state, "ok", "Resumed"); shared.lock().unwrap().force_idr = true; }
            }
            let (started, c_paused, audio_on, pend_clip, pend_priv, pend_sas) = {
                let mut g = shared.lock().unwrap();
                (g.started, g.client_paused, g.audio_enabled, g.pending_clipboard.take(), g.pending_privacy.take(), std::mem::take(&mut g.pending_sas))
            };
            if let Some(req_on) = pend_priv.or_else(|| if bar.take_privacy_toggle() { Some(!priv_on) } else { None }) {
                let st = if req_on && hp { privacy_curtain::PrivacyStatus { enabled: false, supported: true } } else { privacy_curtain::set_enabled(req_on) };
                priv_on = st.enabled; bar.set_privacy_state(st.enabled);
                audit_log::log_event("privacy_toggle", &peer_id, &format!("enabled={} supported={}", st.enabled, st.supported));
                bus.push_ctrl(HostCtrlMsg::PrivacyState { enabled: st.enabled, supported: st.supported }.to_packet());
            }
            if pend_sas && !hp { let res = win_service::send_sas(); audit_log::log_event("sas_request", &peer_id, res.as_ref().map(|_| "ok").unwrap_or_else(|e| e.as_str())); }
            if let Some(txt) = pend_clip { if !hp { clip_sync.apply_remote(&txt); } }

            let want_audio = audio_on && started && !hp && !c_paused && !stop.load(Ordering::Acquire);
            if want_audio && audio_cap.is_none() { audio_cap = Some(RdAudioCapture::start(bus.clone(), stop.clone())); }
            else if !want_audio && audio_cap.is_some() { audio_cap = None; }
            if !started || hp || c_paused {
                if let Some(ref mut c) = capturer { c.set_execution_state(false); }
                std::thread::sleep(Duration::from_millis(40)); continue;
            }
            let (mut mon_id, mut mon_dirty, mw, mh, mfps, preset, force_idr, tel_opt, net_in, auto_sz, vw, vh, pdpi, disp_dirty, auto_toggled) = {
                let mut g = shared.lock().unwrap();
                let o = (g.monitor_id, g.monitor_dirty, g.max_w, g.max_h, g.max_fps, g.preset, g.force_idr, g.telemetry.take(), g.net, g.auto_size, g.view_w, g.view_h, g.phone_dpi, g.display_cfg_dirty, g.auto_size_toggled);
                g.monitor_dirty = false; g.display_cfg_dirty = false; g.auto_size_toggled = false; g.force_idr = false; g.net.stalled = false; o
            };
            if let Some(local_txt) = clip_sync.poll_if_due() { bus.push_ctrl(HostCtrlMsg::ClipboardUpdate { text: local_txt }.to_packet()); }
            if disp_dirty {
                let vdd_avail = is_vdd_installed() && !crate::win_wts::is_current_session_rdp();
                if auto_sz && vdd_sess.is_none() && !vdd_avail {
                    if !vdd_unsupported_emitted || auto_toggled {
                        vdd_unsupported_emitted = true;
                        let msg = if crate::win_wts::is_current_session_rdp() { "RDP session matches your RDP display size automatically" }
                            else { "Install Phone Virtual Display in CmdLink PC for native auto-size" };
                        push_vdd_state(&bus, false, false, 0, 0, None, msg);
                    }
                } else if !auto_sz && vdd_sess.is_none() {
                    if auto_toggled { push_vdd_state(&bus, vdd_avail, false, 0, 0, None, ""); }
                } else if sync_virtual_display(auto_sz, vw, vh, pdpi, &peer_id, &client_label, &mut vdd_sess, &mut capturer, &mut encoder, &mut last_tex, &mut mon_id, &shared, &bus, &bar) {
                    mon_dirty = true;
                }
            }
            if mon_dirty { capturer = None; encoder = None; last_tex = None; }
            if capturer.is_none() {
                match DesktopCapturer::new(mon_id) {
                    Ok(c) => {
                        let (nw, nh) = c.dimensions(); cap_luid = c.adapter_luid(); refresh_mon_rects(&shared);
                        adaptive = Some(AdaptiveEngine::new(nw as u16, nh as u16, mw, mh, mfps, preset, path_kind, probe_encoder_kind() != "hw_mft", now_ms()));
                        capturer = Some(c); emit_state(&bus, &mut last_state, "ok", "");
                    }
                    Err(CaptureInitError::UacOrLocked) => { emit_state(&bus, &mut last_state, "uac_or_locked", "UAC or Lock screen"); std::thread::sleep(Duration::from_millis(250)); continue; }
                    Err(CaptureInitError::NoDisplay) => { emit_state(&bus, &mut last_state, "no_display", "No active display"); std::thread::sleep(Duration::from_millis(400)); continue; }
                    Err(CaptureInitError::Fatal(e)) => { emit_state(&bus, &mut last_state, "no_display", &e); disconnect_reason = "capture_fatal"; break; }
                }
            }
            let (cap, eng) = (capturer.as_mut().unwrap(), adaptive.as_mut().unwrap());
            cap.set_execution_state(true);
            let t_now = now_ms();
            eng.set_client_limits(mw, mh, mfps); eng.set_preset(preset, t_now); eng.update_network(net_in, t_now);
            if let Some(tel) = tel_opt { eng.update_telemetry(tel, t_now); }
            if force_idr { eng.request_idr(); }

            let changed = match cap.acquire_frame(50) {
                CaptureOutput::Frame { tex, width, height, cursor } => {
                    if let Some(cu) = cursor { emit_cursor(&bus, &cu); }
                    eng.set_native_size(width as u16, height as u16); last_tex = Some(tex); emit_state(&bus, &mut last_state, "ok", ""); true
                }
                CaptureOutput::CursorOnly(cu) => { emit_cursor(&bus, &cu); false }
                CaptureOutput::Idle => false,
                CaptureOutput::ModeChanged => {
                    last_tex = None;
                    let mons = refresh_mon_rects(&shared);
                    let active_mon = cap.monitor_id();
                    if active_mon != mon_id { shared.lock().unwrap().monitor_id = active_mon; }
                    bus.push_ctrl(HostCtrlMsg::MonitorsUpdated { monitors: mons.iter().map(|m| m.info.clone()).collect(), active_monitor: active_mon as u8 }.to_packet());
                    if cap.adapter_luid() != cap_luid { cap_luid = cap.adapter_luid(); encoder = None; }
                    let (nw, nh) = cap.dimensions(); eng.set_native_size(nw as u16, nh as u16); eng.request_idr(); false
                }
                CaptureOutput::UacOrLocked => {
                    emit_state(&bus, &mut last_state, "uac_or_locked", "UAC or Lock screen");
                    reinit_after_stall(cap, &shared, &mut last_tex, &mut encoder, &mut cap_luid, 200); false
                }
                CaptureOutput::NoDisplay => {
                    emit_state(&bus, &mut last_state, "no_display", "No active display");
                    reinit_after_stall(cap, &shared, &mut last_tex, &mut encoder, &mut cap_luid, 400); false
                }
            };
            let dir = eng.decide_frame(now_ms(), changed);
            if dir.should_encode {
                if let Some(ref tex) = last_tex {
                    if let Some(ems) = encode_and_send(cap, &mut encoder, eng, tex, dir, &mut seq, &mut win_frames, &mut win_bytes, &shared, &bus, now_ms()) {
                        last_enc_ms = ems;
                    } else { emit_state(&bus, &mut last_state, "encoder_error", "Video encoder error"); std::thread::sleep(Duration::from_millis(500)); continue; }
                }
            }
            if stats_t.elapsed() >= Duration::from_secs(1) {
                let secs = stats_t.elapsed().as_secs_f64().max(0.1);
                let (fps, kbps) = ((win_frames as f64 / secs).round() as u32, ((win_bytes * 8) as f64 / (1000.0 * secs)).round() as u32);
                let (rw, rh) = encoder.as_ref().map(|e| e.dst_size()).unwrap_or((dir.target_w as u32, dir.target_h as u32));
                let enc_name = encoder.as_ref().map(|e| e.encoder_kind()).unwrap_or_else(probe_encoder_kind);
                let r = eng.active_adapt_reason();
                let adapt_str = if fps == 0 && r == AdaptReason::Optimal { "idle" } else { r.as_str() };
                bus.push_ctrl(HostCtrlMsg::Stats { fps, kbps, w: rw as u16, h: rh as u16, enc_ms: last_enc_ms, path: net_in.path.as_str().into(), encoder: enc_name.into(), adapt: adapt_str.into() }.to_packet());
                win_frames = 0; win_bytes = 0; stats_t = Instant::now();
            }
        }
        drop(audio_cap); drop(encoder); drop(last_tex); drop(capturer); drop(vdd_sess);
        if SESSION_EPOCH.load(Ordering::Acquire) == my_epoch { privacy_curtain::disable(); }
        audit_log::log_event("rd_disconnect", &peer_id, disconnect_reason);
        stop.store(true, Ordering::Release);
        { bus.st.lock().unwrap().closed = true; }
        bus.wake_all();
        ACTIVE_SESSIONS.lock().unwrap().retain(|e| !e.stop.load(Ordering::Acquire));
        drop(bar); *done.0.lock().unwrap() = true; done.1.notify_all();
    }).expect("spawn rd capture thread")
}

fn reinit_after_stall(
    cap: &mut DesktopCapturer, shared: &Arc<Mutex<SessionShared>>, last_tex: &mut Option<ID3D11Texture2D>,
    encoder: &mut Option<VideoEncoder>, cap_luid: &mut u64, wait_ms: u64,
) {
    std::thread::sleep(Duration::from_millis(wait_ms));
    if cap.try_reinit().is_ok() {
        *last_tex = None; refresh_mon_rects(shared);
        if cap.adapter_luid() != *cap_luid { *cap_luid = cap.adapter_luid(); *encoder = None; }
    }
}

#[allow(clippy::too_many_arguments)]
fn encode_and_send(
    cap: &DesktopCapturer, encoder: &mut Option<VideoEncoder>, eng: &mut AdaptiveEngine,
    tex: &ID3D11Texture2D, dir: crate::rd_adaptive::FrameDirective, seq: &mut u32,
    win_frames: &mut u32, win_bytes: &mut u64, shared: &Arc<Mutex<SessionShared>>,
    bus: &OutboundBus, now_ms_val: u64,
) -> Option<u32> {
    let ((sw, sh), (dw, dh)) = (cap.dimensions(), (dir.target_w as u32, dir.target_h as u32));
    let mut rebuilt = false;
    let res = match encoder {
        Some(ref mut e) => e.reconfigure(sw, sh, dw, dh, dir.target_fps as u32, dir.target_kbps).map(|r| rebuilt = r),
        None => { rebuilt = true; VideoEncoder::new(cap.device().clone(), cap.context().clone(), sw, sh, dw, dh, dir.target_fps as u32, dir.target_kbps).map(|e| { *encoder = Some(e); }) }
    };
    if res.is_err() { return None; }
    let (t0, enc_ref) = (Instant::now(), encoder.as_mut().unwrap());
    match enc_ref.encode(tex, dir.request_idr || rebuilt) {
        Ok(first_opt) => {
            let mut frames = Vec::new();
            if let Some(ef) = first_opt { frames.push(ef); }
            while let Some(ef) = enc_ref.take_pending_output() { frames.push(ef); }
            let ems = t0.elapsed().as_millis() as u32;
            for ef in frames {
                if ef.data.is_empty() { continue; }
                eng.on_encoded(ems, dir.sharp_polish, now_ms_val);
                let flags = (if ef.is_idr { VIDEO_FLAG_IDR } else { 0 }) | (if dir.sharp_polish { VIDEO_FLAG_SHARP_POLISH } else { 0 });
                let hdr = FrameHeader::video_frame(flags, dw as u16, dh as u16, ems, dir.target_fps, *seq, ef.data.len() as u32);
                *seq = seq.wrapping_add(1); *win_frames += 1; *win_bytes += ef.data.len() as u64;
                if !bus.push_video(hdr, ef.data, ef.is_idr) { let mut g = shared.lock().unwrap(); g.force_idr = true; g.net.stalled = true; }
            }
            Some(ems)
        }
        Err(_) => { *encoder = None; Some(0) }
    }
}

fn refresh_mon_rects(shared: &Arc<Mutex<SessionShared>>) -> Vec<MonitorEntry> {
    let mons = enumerate_monitors();
    let rects = mons.iter().map(|m| MonRect { left: m.rect.left, top: m.rect.top, right: m.rect.right, bottom: m.rect.bottom }).collect();
    *shared.lock().unwrap().mon_rects.write().unwrap() = rects;
    mons
}

fn push_vdd_state(bus: &OutboundBus, sup: bool, act: bool, w: u32, h: u32, mid: Option<usize>, msg: &str) {
    bus.push_ctrl(HostCtrlMsg::VirtualDisplayState { supported: sup, active: act, width: w, height: h, monitor_id: mid.map(|v| v as u8), message: msg.into() }.to_packet());
}
fn emit_vdd_reset(shared: &Arc<Mutex<SessionShared>>, bus: &OutboundBus, bar: &OverlayBarHandle, active_mon: usize, sup: bool, msg: &str) {
    let mons = refresh_mon_rects(shared);
    shared.lock().unwrap().active_vdd_mon_id = None;
    bar.set_virtual_badge("");
    bus.push_ctrl(HostCtrlMsg::MonitorsUpdated { monitors: mons.iter().map(|m| m.info.clone()).collect(), active_monitor: active_mon as u8 }.to_packet());
    push_vdd_state(bus, sup, false, 0, 0, None, msg);
}
fn detach_vdd_to_physical(
    target_gdi: Option<String>, vdd_sess: &mut Option<VirtualDisplaySession>, capturer: &mut Option<DesktopCapturer>,
    encoder: &mut Option<VideoEncoder>, last_tex: &mut Option<ID3D11Texture2D>, mon_id: &mut usize, shared: &Arc<Mutex<SessionShared>>,
) {
    *capturer = None; *encoder = None; *last_tex = None; *vdd_sess = None;
    std::thread::sleep(Duration::from_millis(120));
    let mons = refresh_mon_rects(shared);
    let phys_id = target_gdi.and_then(|gn| mons.iter().find(|m| m.gdi_name.eq_ignore_ascii_case(&gn)).map(|m| m.info.id))
        .or_else(|| mons.iter().find(|m| !m.is_virtual && m.info.primary).map(|m| m.info.id))
        .or_else(|| mons.iter().find(|m| !m.is_virtual).map(|m| m.info.id)).unwrap_or(0);
    *mon_id = phys_id; shared.lock().unwrap().monitor_id = phys_id;
}
#[allow(clippy::too_many_arguments)]
fn sync_virtual_display(
    auto_sz: bool, vw: u16, vh: u16, pdpi: u16, peer_id: &str, client_label: &str,
    vdd_sess: &mut Option<VirtualDisplaySession>, capturer: &mut Option<DesktopCapturer>,
    encoder: &mut Option<VideoEncoder>, last_tex: &mut Option<ID3D11Texture2D>,
    mon_id: &mut usize, shared: &Arc<Mutex<SessionShared>>, bus: &OutboundBus, bar: &OverlayBarHandle,
) -> bool {
    if auto_sz && vw >= 200 && vh >= 200 {
        let is_rdp = crate::win_wts::is_current_session_rdp();
        if is_rdp || !is_vdd_installed() {
            let switched = vdd_sess.is_some();
            if switched { detach_vdd_to_physical(None, vdd_sess, capturer, encoder, last_tex, mon_id, shared); }
            let msg = if is_rdp { "RDP session matches your RDP display size automatically" } else { "Install Phone Virtual Display in CmdLink PC for native auto-size" };
            emit_vdd_reset(shared, bus, bar, *mon_id, false, msg);
            return switched;
        }
        let (tw, th, dpi_pct) = compute_phone_virtual_mode(vw as u32, vh as u32, pdpi as u32);
        if vdd_sess.as_ref().map(|v| (v.width(), v.height())) == Some((tw, th)) {
            push_vdd_state(bus, true, true, tw, th, Some(shared.lock().unwrap().active_vdd_mon_id.unwrap_or(*mon_id)), "");
            return false;
        }
        let pre = enumerate_monitors();
        let pref_luid = pre.iter().find(|m| !m.is_virtual && m.info.primary).or_else(|| pre.iter().find(|m| !m.is_virtual)).map(|m| m.adapter_luid);
        *capturer = None; *encoder = None; *last_tex = None; *vdd_sess = None;
        let vs = match VirtualDisplaySession::create(peer_id, client_label, tw, th, dpi_pct, pref_luid) {
            Ok(v) => v, Err(err) => { emit_vdd_reset(shared, bus, bar, *mon_id, true, &err); return false; }
        };
        let (mut found_id, mut mons, deadline) = (None, Vec::new(), Instant::now() + Duration::from_millis(1500));
        while Instant::now() < deadline {
            mons = refresh_mon_rects(shared);
            if let Some(m) = mons.iter().find(|m| m.gdi_name.eq_ignore_ascii_case(vs.gdi_name())).or_else(|| mons.iter().find(|m| m.is_virtual)) { found_id = Some(m.info.id); break; }
            std::thread::sleep(Duration::from_millis(75));
        }
        if let Some(vid) = found_id {
            *mon_id = vid; { let mut g = shared.lock().unwrap(); g.monitor_id = vid; g.active_vdd_mon_id = Some(vid); }
            bar.set_virtual_badge(&format!("Virtual {}x{}", tw, th));
            bus.push_ctrl(HostCtrlMsg::MonitorsUpdated { monitors: mons.iter().map(|m| m.info.clone()).collect(), active_monitor: vid as u8 }.to_packet());
            push_vdd_state(bus, true, true, tw, th, Some(vid), ""); *vdd_sess = Some(vs); return true;
        }
        drop(vs); emit_vdd_reset(shared, bus, bar, *mon_id, true, "Virtual display did not register in DXGI"); false
    } else if vdd_sess.is_some() {
        let target_gdi = enumerate_monitors().get(*mon_id).filter(|m| !m.is_virtual).map(|m| m.gdi_name.clone());
        detach_vdd_to_physical(target_gdi, vdd_sess, capturer, encoder, last_tex, mon_id, shared);
        emit_vdd_reset(shared, bus, bar, *mon_id, is_vdd_installed() && !crate::win_wts::is_current_session_rdp(), ""); true
    } else { push_vdd_state(bus, is_vdd_installed() && !crate::win_wts::is_current_session_rdp(), false, 0, 0, None, ""); false }
}
fn emit_state(bus: &OutboundBus, last: &mut String, state: &str, detail: &str) { if last != state { *last = state.into(); bus.push_ctrl(HostCtrlMsg::HostState { state: state.into(), detail: detail.into() }.to_packet()); } }
fn emit_cursor(bus: &OutboundBus, cu: &CursorUpdate) {
    if let Some(ref s) = cu.new_shape { bus.push_ctrl(encode_packet(&FrameHeader::cursor_shape(s.width, s.height, s.hot_x, s.hot_y, s.shape_id, s.rgba.len() as u32), &s.rgba)); }
    bus.push_cursor_move(FrameHeader::cursor_move(cu.visible, cu.norm_x, cu.norm_y, cu.hot_x, cu.hot_y, cu.shape_id));
}
fn send_hello_packet(bus: &OutboundBus, host_name: &str) -> Vec<MonRect> {
    let mons = enumerate_monitors();
    let rects = mons.iter().map(|m| MonRect { left: m.rect.left, top: m.rect.top, right: m.rect.right, bottom: m.rect.bottom }).collect();
    bus.push_ctrl(HostCtrlMsg::Hello { monitors: mons.iter().map(|m| m.info.clone()).collect(), encoder: probe_encoder_kind().into(), host_name: host_name.into(), virtual_display_supported: is_vdd_installed() && !crate::win_wts::is_current_session_rdp() }.to_packet());
    rects
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn test_display_cfg_churn_guards() {
        let (bus, mut s) = (OutboundBus::new(), SessionShared::new(NetPathKind::Lan, Arc::new(RwLock::new(Vec::new()))));
        s.apply_ctrl(ClientCtrlMsg::Start { monitor: 0, max_w: 1920, max_h: 1080, max_fps: 60, preset: "auto".into(), auto_size: false, view_w: 1080, view_h: 2400, phone_dpi: 420 }, &bus);
        assert!(!s.display_cfg_dirty && !s.is_client_paused());
        s.apply_ctrl(ClientCtrlMsg::DisplayConfig { auto_size: false, view_w: 1080, view_h: 2300, phone_dpi: 420 }, &bus);
        assert!(!s.display_cfg_dirty);
        s.apply_ctrl(ClientCtrlMsg::DisplayConfig { auto_size: true, view_w: 1080, view_h: 2300, phone_dpi: 420 }, &bus);
        assert!(s.display_cfg_dirty && s.auto_size_toggled);
        s.display_cfg_dirty = false; s.auto_size_toggled = false;
        s.apply_ctrl(ClientCtrlMsg::DisplayConfig { auto_size: true, view_w: 1080, view_h: 2200, phone_dpi: 420 }, &bus);
        assert!(s.display_cfg_dirty && !s.auto_size_toggled);
    }
}
