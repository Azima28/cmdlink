pub use crate::rd_adaptive_policy::*;

pub struct AdaptiveEngine {
    native_w: u16, native_h: u16, client_max_w: u16, client_max_h: u16, client_max_fps: u8,
    preset: PresetMode, is_sw_encoder: bool,
    tiers: Vec<(u16, u16)>, tier_idx: usize, fps_idx: usize, bitrate_kbps: u32,
    net: NetworkInput, phone: TelemetryInput, prev_dropped_total: u32, avg_enc_ms: u32,
    bad_net_streak: u8, bad_host_streak: u8, bad_phone_streak: u8, good_streak: u8,
    last_downgrade_ms: Option<u64>, last_upgrade_ms: u64, last_reason: AdaptReason,
    last_motion_ms: u64, last_frame_sent_ms: u64, needs_polish: bool, force_idr: bool, frames_sent: u64,
}

impl AdaptiveEngine {
    pub fn new(
        native_w: u16, native_h: u16, max_w: u16, max_h: u16, max_fps: u8,
        preset: PresetMode, path: NetPathKind, is_sw_encoder: bool, now_ms: u64,
    ) -> Self {
        let mut eng = Self {
            native_w: native_w.max(320), native_h: native_h.max(240),
            client_max_w: max_w.clamp(320, MAX_CLIENT_W), client_max_h: max_h.clamp(240, MAX_CLIENT_H),
            client_max_fps: max_fps.clamp(10, 60), preset, is_sw_encoder,
            tiers: Vec::new(), tier_idx: 0, fps_idx: 0, bitrate_kbps: 14_000,
            net: NetworkInput { path, rtt_ms: if path == NetPathKind::Relay { 90 } else { 8 }, last_send_ms: 2, stalled: false },
            phone: TelemetryInput::default(), prev_dropped_total: 0,
            avg_enc_ms: if is_sw_encoder { 10 } else { 3 },
            bad_net_streak: 0, bad_host_streak: 0, bad_phone_streak: 0, good_streak: 0,
            last_downgrade_ms: None, last_upgrade_ms: now_ms, last_reason: AdaptReason::Optimal,
            last_motion_ms: now_ms, last_frame_sent_ms: 0, needs_polish: false, force_idr: true, frames_sent: 0,
        };
        eng.rebuild_tiers();
        eng.reset_defaults_for_preset();
        eng
    }

    pub fn set_native_size(&mut self, native_w: u16, native_h: u16) {
        let (nw, nh) = (native_w.max(320), native_h.max(240));
        if self.native_w == nw && self.native_h == nh { return; }
        self.native_w = nw;
        self.native_h = nh;
        self.rebuild_tiers();
        self.tier_idx = self.tier_idx.min(self.tiers.len().saturating_sub(1));
        self.force_idr = true;
    }

    pub fn set_client_limits(&mut self, max_w: u16, max_h: u16, max_fps: u8) {
        let (mw, mh, mfps) = (max_w.clamp(320, MAX_CLIENT_W), max_h.clamp(240, MAX_CLIENT_H), max_fps.clamp(10, 60));
        if self.client_max_w == mw && self.client_max_h == mh && self.client_max_fps == mfps { return; }
        self.client_max_w = mw;
        self.client_max_h = mh;
        self.client_max_fps = mfps;
        self.rebuild_tiers();
        self.tier_idx = self.tier_idx.min(self.tiers.len().saturating_sub(1));
        if self.last_reason == AdaptReason::Optimal {
            self.fps_idx = base_fps_idx_for_preset(self.preset, self.is_sw_encoder).max(self.min_fps_idx());
        } else {
            self.clamp_limits();
        }
        self.force_idr = true;
    }

    pub fn set_preset(&mut self, preset: PresetMode, now_ms: u64) {
        if self.preset == preset { return; }
        self.preset = preset;
        self.rebuild_tiers();
        self.reset_defaults_for_preset();
        self.last_reason = AdaptReason::Optimal;
        self.bad_net_streak = 0; self.bad_host_streak = 0; self.bad_phone_streak = 0; self.good_streak = 0;
        self.last_downgrade_ms = None; self.last_upgrade_ms = now_ms; self.force_idr = true;
    }

    pub fn request_idr(&mut self) { self.force_idr = true; }

    pub fn update_network(&mut self, net: NetworkInput, now_ms: u64) {
        let prev_path = self.net.path;
        self.net = net;
        if net.stalled {
            self.bad_net_streak = self.bad_net_streak.saturating_add(2);
            self.good_streak = 0;
            self.force_idr = true;
            self.apply_network_pressure(now_ms, true);
        } else if prev_path != net.path {
            if net.path != NetPathKind::Relay && self.last_reason == AdaptReason::Optimal {
                self.reset_defaults_for_preset();
            } else {
                self.clamp_limits();
            }
        } else if net.path == NetPathKind::Relay {
            self.clamp_limits();
        }
    }

    pub fn update_telemetry(&mut self, tel: TelemetryInput, now_ms: u64) {
        let dropped_delta = tel.dropped_total.saturating_sub(self.prev_dropped_total);
        self.prev_dropped_total = tel.dropped_total;
        self.phone = tel;
        if is_phone_stressed(tel, dropped_delta) {
            let bump = if dropped_delta >= 3 || tel.thermal >= 3 { 2 } else { 1 };
            self.bad_phone_streak = self.bad_phone_streak.saturating_add(bump);
            self.good_streak = 0;
            if self.bad_phone_streak >= 2 { self.step_down(AdaptReason::Phone, now_ms); }
        } else {
            self.bad_phone_streak = 0;
        }
    }

    pub fn on_encoded(&mut self, enc_ms: u32, sharp_polish: bool, now_ms: u64) {
        self.avg_enc_ms = (self.avg_enc_ms + enc_ms) / 2;
        self.frames_sent = self.frames_sent.saturating_add(1);
        self.last_frame_sent_ms = now_ms;
        self.force_idr = false;
        if sharp_polish { self.needs_polish = false; return; }

        let budget_ms = (1000 / (self.effective_fps() as u32).max(1)).max(16);
        let host_over = self.avg_enc_ms > (budget_ms * 3 / 4).max(15);
        if host_over {
            self.bad_host_streak = self.bad_host_streak.saturating_add(1);
            self.good_streak = 0;
            if self.bad_host_streak >= 2 { self.step_down(AdaptReason::Host, now_ms); }
        } else {
            self.bad_host_streak = 0;
        }

        let net_bad = is_net_bad(self.net);
        if net_bad {
            self.bad_net_streak = self.bad_net_streak.saturating_add(1);
            self.good_streak = 0;
            if self.bad_net_streak >= 2 { self.apply_network_pressure(now_ms, false); }
        } else {
            self.bad_net_streak = 0;
        }

        if !host_over && !net_bad && is_phone_healthy(self.phone) {
            self.good_streak = self.good_streak.saturating_add(1);
            let down_ok = self.last_downgrade_ms.map(|t| now_ms.saturating_sub(t) >= UPGRADE_HOLD_MS).unwrap_or(true);
            if self.good_streak >= 6 && down_ok && now_ms.saturating_sub(self.last_upgrade_ms) >= 2500 {
                self.step_up(now_ms);
            }
        } else {
            self.good_streak = 0;
        }
    }

    pub fn decide_frame(&mut self, now_ms: u64, desktop_changed: bool) -> FrameDirective {
        self.clamp_limits();
        let (w, h) = self.tiers[self.tier_idx];
        let fps = self.effective_fps();
        let min_iv = (1000 / (fps as u64).max(1)).saturating_sub(2).max(6);
        let mk = |enc: bool, tw: u16, th: u16, kbps: u32, polish: bool, idr: bool, reason: AdaptReason| FrameDirective {
            should_encode: enc, target_w: tw, target_h: th, target_fps: fps, target_kbps: kbps,
            sharp_polish: polish, request_idr: idr, reason,
        };
        if self.force_idr || self.frames_sent == 0 {
            self.needs_polish = true;
            self.last_motion_ms = now_ms;
            return mk(true, w, h, self.bitrate_kbps, false, true, self.last_reason);
        }
        if desktop_changed {
            self.last_motion_ms = now_ms;
            self.needs_polish = self.tier_idx > 0 || self.bitrate_kbps < self.max_kbps_for_state() || self.preset != PresetMode::Crisp;
            let ready = now_ms.saturating_sub(self.last_frame_sent_ms) >= min_iv;
            return mk(ready, w, h, self.bitrate_kbps, false, false, self.last_reason);
        }
        let stressed = self.bad_phone_streak > 0 || self.bad_host_streak > 0 || self.bad_net_streak > 0
            || is_phone_stressed(self.phone, 0);
        if self.needs_polish && !stressed && now_ms.saturating_sub(self.last_motion_ms) >= POLISH_IDLE_DELAY_MS {
            let pk = polish_bitrate_kbps(self.bitrate_kbps, self.net.path, self.last_reason, self.max_kbps_for_state());
            return mk(true, w, h, pk, true, true, self.last_reason);
        }
        mk(false, w, h, self.bitrate_kbps, false, false, AdaptReason::Idle)
    }

    pub fn active_adapt_reason(&self) -> AdaptReason { self.last_reason }
    #[cfg(test)]
    pub fn current_resolution(&self) -> (u16, u16) { self.tiers[self.tier_idx] }
    #[cfg(test)]
    pub fn current_bitrate_kbps(&self) -> u32 { self.bitrate_kbps }

    pub fn effective_fps(&self) -> u8 {
        let mut fps = FPS_LADDER[self.fps_idx].min(self.client_max_fps);
        if self.preset == PresetMode::Eco { fps = fps.min(24); }
        if self.net.path == NetPathKind::Relay { fps = fps.min(RELAY_MAX_FPS); }
        fps.max(10)
    }

    fn min_fps_idx(&self) -> usize {
        let mut cap = self.client_max_fps;
        if self.preset == PresetMode::Eco { cap = cap.min(24); }
        if self.net.path == NetPathKind::Relay { cap = cap.min(RELAY_MAX_FPS); }
        FPS_LADDER.iter().position(|&f| f <= cap).unwrap_or(FPS_LADDER.len() - 1)
    }

    fn apply_network_pressure(&mut self, now_ms: u64, severe: bool) {
        let cooled = self.last_downgrade_ms.map(|t| now_ms.saturating_sub(t) < 600).unwrap_or(false);
        if !severe && cooled { return; }
        self.last_reason = AdaptReason::Network;
        self.last_downgrade_ms = Some(now_ms);
        let next_kbps = (self.bitrate_kbps * 3 / 4).max(self.min_kbps_for_state());
        if next_kbps < self.bitrate_kbps { self.bitrate_kbps = next_kbps; }
        else { self.step_down(AdaptReason::Network, now_ms); }
    }

    fn step_down(&mut self, reason: AdaptReason, now_ms: u64) {
        let cooled = self.last_downgrade_ms.map(|t| now_ms.saturating_sub(t) < DOWNGRADE_COOLDOWN_MS).unwrap_or(false);
        if cooled && self.last_reason == reason { return; }
        self.last_downgrade_ms = Some(now_ms);
        self.last_reason = reason;
        self.good_streak = 0;
        let (max_t, max_f) = (self.tiers.len().saturating_sub(1), FPS_LADDER.len() - 1);
        match self.preset {
            PresetMode::Original => { if self.fps_idx < max_f { self.fps_idx += 1; } }
            PresetMode::Crisp => { if self.fps_idx < max_f { self.fps_idx += 1; } else if self.tier_idx < max_t { self.tier_idx += 1; } }
            PresetMode::Smooth => { if self.tier_idx < max_t { self.tier_idx += 1; } else if self.fps_idx < max_f { self.fps_idx += 1; } }
            PresetMode::Auto | PresetMode::Eco => {
                if self.fps_idx < 2 { self.fps_idx += 1; }
                else if self.tier_idx < max_t { self.tier_idx += 1; }
                else if self.fps_idx < max_f { self.fps_idx += 1; }
            }
        }
        self.bitrate_kbps = (self.bitrate_kbps * 4 / 5).max(self.min_kbps_for_state());
    }

    fn step_up(&mut self, now_ms: u64) {
        self.last_upgrade_ms = now_ms;
        self.good_streak = 0;
        let min_f = self.min_fps_idx();
        if self.tier_idx > 0 { self.tier_idx -= 1; }
        else if self.fps_idx > min_f && self.net.path != NetPathKind::Relay { self.fps_idx -= 1; }
        self.bitrate_kbps = (self.bitrate_kbps * 5 / 4).min(self.max_kbps_for_state());
        if self.tier_idx == 0 && (self.fps_idx <= min_f || self.net.path == NetPathKind::Relay) {
            self.last_reason = AdaptReason::Optimal;
        }
    }

    fn min_kbps_for_state(&self) -> u32 { min_kbps_for_state(self.net.path, self.preset) }
    fn max_kbps_for_state(&self) -> u32 { max_kbps_for_state(self.net.path, self.preset) }

    fn clamp_limits(&mut self) {
        self.bitrate_kbps = self.bitrate_kbps.clamp(self.min_kbps_for_state(), self.max_kbps_for_state());
        let min_f = self.min_fps_idx();
        if self.fps_idx < min_f { self.fps_idx = min_f; }
    }

    fn reset_defaults_for_preset(&mut self) {
        self.tier_idx = 0;
        self.fps_idx = base_fps_idx_for_preset(self.preset, self.is_sw_encoder).max(self.min_fps_idx());
        self.bitrate_kbps = default_bitrate_for_state(self.net.path, self.preset);
        self.clamp_limits();
    }

    fn rebuild_tiers(&mut self) {
        self.tiers = build_tier_list(self.native_w, self.native_h, self.client_max_w, self.client_max_h, self.preset);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_citizen_relay_caps_and_bounds() {
        let mut eng = AdaptiveEngine::new(1920, 1080, 1920, 1080, 60, PresetMode::Auto, NetPathKind::Relay, false, 0);
        let d = eng.decide_frame(100, true);
        assert!(d.should_encode && d.target_fps <= 24 && (900..=3500).contains(&d.target_kbps));
        eng.update_network(NetworkInput { path: NetPathKind::Relay, rtt_ms: 340, last_send_ms: 190, stalled: true }, 200);
        let d2 = eng.decide_frame(300, true);
        assert!(d2.target_fps <= 24 && (900..=3500).contains(&d2.target_kbps) && d2.reason == AdaptReason::Network);
        assert!((900..=3500).contains(&eng.current_bitrate_kbps()));
    }

    #[test]
    fn test_host_load_and_phone_axes_with_hysteresis() {
        let mut eng = AdaptiveEngine::new(1920, 1080, 1920, 1080, 60, PresetMode::Auto, NetPathKind::Lan, false, 0);
        eng.on_encoded(40, false, 100);
        eng.on_encoded(42, false, 200);
        let d_host = eng.decide_frame(300, true);
        assert_eq!(d_host.reason, AdaptReason::Host);
        assert!(d_host.target_fps < 60 || d_host.target_w < 1920);

        eng.update_telemetry(TelemetryInput { decode_ms: 30, dropped_total: 4, queue_depth: 4, thermal: 3, ..Default::default() }, 2000);
        assert_eq!(eng.decide_frame(2100, true).reason, AdaptReason::Phone);
        eng.update_telemetry(TelemetryInput { decode_ms: 35, dropped_total: 7, queue_depth: 5, thermal: 3, ..Default::default() }, 3300);

        eng.update_telemetry(TelemetryInput::default(), 3500);
        eng.on_encoded(3, false, 3600);
        assert!(eng.current_resolution().0 < 1920 && eng.effective_fps() < 60);

        let mut t = 7500;
        for _ in 0..30 { eng.on_encoded(3, false, t); t += 2600; }
        assert_eq!(eng.current_resolution(), (1920, 1080));
        assert_eq!(eng.effective_fps(), 60);
    }

    #[test]
    fn test_180ms_sharp_polish_and_idle_zero_fps() {
        let mut eng = AdaptiveEngine::new(1920, 1080, 1280, 720, 60, PresetMode::Auto, NetPathKind::Lan, false, 1000);
        let first = eng.decide_frame(1000, true);
        assert!(first.should_encode && first.request_idr && !first.sharp_polish);
        eng.on_encoded(3, false, 1005);

        let wait_idle = eng.decide_frame(1100, false);
        assert!(!wait_idle.should_encode && wait_idle.reason == AdaptReason::Idle);

        let polish = eng.decide_frame(1190, false);
        assert!(polish.should_encode && polish.sharp_polish && polish.request_idr);
        assert_eq!((polish.target_w, polish.target_h), (first.target_w, first.target_h));
        assert_eq!(polish.target_kbps, first.target_kbps * 7 / 4);
        eng.on_encoded(4, true, 1195);

        let frozen = eng.decide_frame(2000, false);
        assert!(!frozen.should_encode && frozen.reason == AdaptReason::Idle);
    }

    #[test]
    fn test_crisp_vs_smooth_preset_priorities() {
        let mut crisp = AdaptiveEngine::new(1920, 1080, 1920, 1080, 60, PresetMode::Crisp, NetPathKind::Direct, false, 0);
        crisp.on_encoded(50, false, 100);
        crisp.on_encoded(50, false, 200);
        assert_eq!(crisp.current_resolution(), (1920, 1080));
        assert!(crisp.effective_fps() < 45);

        let mut smooth = AdaptiveEngine::new(1920, 1080, 1920, 1080, 60, PresetMode::Smooth, NetPathKind::Direct, false, 0);
        smooth.on_encoded(50, false, 100);
        smooth.on_encoded(50, false, 200);
        assert!(smooth.current_resolution().0 < 1920);
        assert_eq!(smooth.effective_fps(), 60);
    }

    #[test]
    fn test_phone_stress_30fps_cap_no_idr_flood_and_preset_reset() {
        let mut eng = AdaptiveEngine::new(1920, 1080, 1280, 720, 30, PresetMode::Auto, NetPathKind::Lan, false, 0);
        assert!(eng.decide_frame(10, true).request_idr);
        eng.on_encoded(5, false, 15);
        eng.set_native_size(1920, 1080);
        assert!(!eng.decide_frame(60, true).request_idr, "unchanged native size must not force IDR");

        eng.update_telemetry(TelemetryInput { decode_ms: 55, dropped_total: 15, queue_depth: 6, thermal: 3, view_w: 720, view_h: 1280, zoom: 1.0 }, 400);
        let d2 = eng.decide_frame(420, true);
        assert!(d2.target_w < 1280 && d2.reason == AdaptReason::Phone);
        assert_eq!(eng.active_adapt_reason(), AdaptReason::Phone);
        eng.on_encoded(5, false, 430);
        let d_idle = eng.decide_frame(900, false);
        assert!(d_idle.target_w < 1280 || !d_idle.should_encode);
        assert_ne!(d_idle.reason, AdaptReason::Optimal);
        eng.set_preset(PresetMode::Crisp, 1000);
        assert_eq!(eng.active_adapt_reason(), AdaptReason::Optimal);
    }

    #[test]
    fn test_portrait_phone_keeps_native_limits_60fps_jitter_and_original_mode() {
        let mut eng = AdaptiveEngine::new(1920, 1080, 2560, 1440, 60, PresetMode::Auto, NetPathKind::Lan, false, 0);
        eng.update_telemetry(TelemetryInput { view_w: 720, view_h: 1600, zoom: 1.0, thermal: 2, ..Default::default() }, 50);
        let d0 = eng.decide_frame(60, true);
        assert_eq!((d0.target_w, d0.target_h, d0.target_kbps), (1920, 1080, 14_000));
        eng.on_encoded(3, false, 64);

        // 15ms later (<16.6ms) must STILL encode at 60fps due to saturating_sub(2) jitter allowance
        let d1 = eng.decide_frame(79, true);
        assert!(d1.should_encode);

        // set_client_limits mid-session upgrades resolution to 3840x2160 and forces IDR
        eng.set_native_size(3840, 2160);
        eng.on_encoded(3, false, 100);
        eng.set_client_limits(3840, 2160, 60);
        let d4k = eng.decide_frame(120, true);
        assert!(d4k.request_idr && (d4k.target_w, d4k.target_h) == (3840, 2160));

        // Original mode stays 100% native even under stress
        eng.set_preset(PresetMode::Original, 200);
        let d_orig = eng.decide_frame(210, true);
        assert_eq!((d_orig.target_w, d_orig.target_h, d_orig.target_kbps), (3840, 2160, 20_000));
        eng.update_telemetry(TelemetryInput { decode_ms: 40, dropped_total: 10, queue_depth: 6, thermal: 3, ..Default::default() }, 300);
        assert_eq!(eng.current_resolution(), (3840, 2160));

        // Portrait virtual display (864x1920) is NOT crushed by landscape client_max 2560x1440
        let mut pv = AdaptiveEngine::new(864, 1920, 2560, 1440, 60, PresetMode::Auto, NetPathKind::Lan, false, 0);
        assert_eq!(pv.decide_frame(50, true).target_w, 864);
        assert_eq!(pv.decide_frame(60, true).target_h, 1920);
    }
}
