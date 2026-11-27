#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PresetMode {
    Original,
    Auto,
    Crisp,
    Smooth,
    Eco,
}

impl PresetMode {
    pub fn from_str(s: &str) -> Self {
        match s.trim().to_ascii_lowercase().as_str() {
            "original" => Self::Original,
            "crisp" => Self::Crisp,
            "smooth" => Self::Smooth,
            "eco" => Self::Eco,
            _ => Self::Auto,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NetPathKind {
    Lan,
    Direct,
    Relay,
}

impl NetPathKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Lan => "lan",
            Self::Direct => "direct",
            Self::Relay => "relay",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AdaptReason {
    Optimal,
    Network,
    Host,
    Phone,
    Idle,
}

impl AdaptReason {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Optimal => "optimal",
            Self::Network => "network",
            Self::Host => "host",
            Self::Phone => "phone",
            Self::Idle => "idle",
        }
    }
}

#[derive(Debug, Clone, Copy)]
pub struct TelemetryInput {
    pub decode_ms: u32,
    pub dropped_total: u32,
    pub queue_depth: u32,
    pub thermal: u8,
    #[allow(dead_code)]
    pub view_w: u16,
    #[allow(dead_code)]
    pub view_h: u16,
    #[allow(dead_code)]
    pub zoom: f32,
}

impl Default for TelemetryInput {
    fn default() -> Self {
        Self {
            decode_ms: 4,
            dropped_total: 0,
            queue_depth: 0,
            thermal: 0,
            view_w: 1080,
            view_h: 1920,
            zoom: 1.0,
        }
    }
}

#[derive(Debug, Clone, Copy)]
pub struct NetworkInput {
    pub path: NetPathKind,
    pub rtt_ms: u32,
    pub last_send_ms: u32,
    pub stalled: bool,
}

impl Default for NetworkInput {
    fn default() -> Self {
        Self {
            path: NetPathKind::Lan,
            rtt_ms: 5,
            last_send_ms: 2,
            stalled: false,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FrameDirective {
    pub should_encode: bool,
    pub target_w: u16,
    pub target_h: u16,
    pub target_fps: u8,
    pub target_kbps: u32,
    pub sharp_polish: bool,
    pub request_idr: bool,
    pub reason: AdaptReason,
}

pub const MAX_CLIENT_W: u16 = 3840;
pub const MAX_CLIENT_H: u16 = 3840;
pub const FPS_LADDER: [u8; 6] = [60, 45, 30, 24, 20, 15];
pub const RELAY_MAX_FPS: u8 = 24;
pub const RELAY_MIN_KBPS: u32 = 900;
pub const RELAY_DEFAULT_KBPS: u32 = 2_200;
pub const RELAY_MAX_KBPS: u32 = 3_500;
pub const POLISH_IDLE_DELAY_MS: u64 = 180;
pub const DOWNGRADE_COOLDOWN_MS: u64 = 1200;
pub const UPGRADE_HOLD_MS: u64 = 3500;

pub fn base_fps_idx_for_preset(preset: PresetMode, is_sw_encoder: bool) -> usize {
    match preset {
        PresetMode::Original => 0,
        PresetMode::Eco => 3,
        PresetMode::Crisp => 1,
        PresetMode::Auto | PresetMode::Smooth => {
            if is_sw_encoder {
                2
            } else {
                0
            }
        }
    }
}

pub fn min_kbps_for_state(path: NetPathKind, preset: PresetMode) -> u32 {
    match path {
        NetPathKind::Relay => RELAY_MIN_KBPS,
        NetPathKind::Direct => match preset {
            PresetMode::Original => 2_500,
            PresetMode::Eco => 700,
            _ => 1_800,
        },
        NetPathKind::Lan => match preset {
            PresetMode::Original => 4_000,
            PresetMode::Eco => 800,
            _ => 2_500,
        },
    }
}

pub fn max_kbps_for_state(path: NetPathKind, preset: PresetMode) -> u32 {
    match path {
        NetPathKind::Relay => RELAY_MAX_KBPS,
        NetPathKind::Direct => match preset {
            PresetMode::Original => 18_000,
            PresetMode::Eco => 2_800,
            _ => 14_000,
        },
        NetPathKind::Lan => match preset {
            PresetMode::Original => 28_000,
            PresetMode::Eco => 4_000,
            _ => 22_000,
        },
    }
}

pub fn default_bitrate_for_state(path: NetPathKind, preset: PresetMode) -> u32 {
    match (path, preset) {
        (NetPathKind::Relay, _) => RELAY_DEFAULT_KBPS,
        (NetPathKind::Direct, PresetMode::Original) => 12_000,
        (NetPathKind::Direct, PresetMode::Eco) => 1_800,
        (NetPathKind::Direct, _) => 8_500,
        (NetPathKind::Lan, PresetMode::Original) => 20_000,
        (NetPathKind::Lan, PresetMode::Eco) => 2_500,
        (NetPathKind::Lan, _) => 14_000,
    }
}

pub fn polish_bitrate_kbps(
    bitrate_kbps: u32,
    path: NetPathKind,
    last_reason: AdaptReason,
    max_kbps: u32,
) -> u32 {
    let burst = bitrate_kbps.saturating_mul(7) / 4;
    if path == NetPathKind::Relay {
        burst.min(RELAY_MAX_KBPS)
    } else if last_reason == AdaptReason::Optimal {
        burst
    } else {
        burst.min(max_kbps)
    }
}

pub fn is_phone_stressed(tel: TelemetryInput, dropped_delta: u32) -> bool {
    tel.thermal >= 3 || tel.decode_ms > 28 || tel.queue_depth >= 4 || dropped_delta >= 3
}

pub fn is_phone_healthy(tel: TelemetryInput) -> bool {
    tel.thermal < 3 && tel.decode_ms <= 22 && tel.queue_depth <= 2
}

pub fn is_net_bad(net: NetworkInput) -> bool {
    match net.path {
        NetPathKind::Relay => net.rtt_ms > 320 || net.last_send_ms > 180 || net.stalled,
        NetPathKind::Direct => net.rtt_ms > 180 || net.last_send_ms > 120 || net.stalled,
        NetPathKind::Lan => net.rtt_ms > 130 || net.last_send_ms > 90 || net.stalled,
    }
}

pub fn build_tier_list(
    native_w: u16,
    native_h: u16,
    client_max_w: u16,
    client_max_h: u16,
    preset: PresetMode,
) -> Vec<(u16, u16)> {
    let raw_long = client_max_w.max(client_max_h);
    let raw_short = client_max_w.min(client_max_h);
    let (max_long, max_short) = match preset {
        PresetMode::Eco => (raw_long.min(1280), raw_short.min(720)),
        _ => (raw_long, raw_short),
    };
    let portrait = native_h > native_w;
    let (cap_w, cap_h) = if portrait {
        (max_short, max_long)
    } else {
        (max_long, max_short)
    };
    let (top_w, top_h) = fit_aspect_4(
        native_w,
        native_h,
        cap_w.min(native_w),
        cap_h.min(native_h),
    );
    let pcts: &[u32] = if preset == PresetMode::Original {
        &[100]
    } else {
        &[100, 85, 75]
    };
    let (min_w, min_h) = if portrait { (180, 320) } else { (320, 180) };
    let mut tiers = Vec::with_capacity(pcts.len());
    for &pct in pcts {
        let sw = align4(((top_w as u32 * pct) / 100).max(min_w)) as u16;
        let sh = align4(((top_h as u32 * pct) / 100).max(min_h)) as u16;
        let pair = (sw.min(top_w), sh.min(top_h));
        if tiers.last().copied() != Some(pair) {
            tiers.push(pair);
        }
    }
    if tiers.is_empty() {
        tiers.push((top_w, top_h));
    }
    tiers
}

pub fn fit_aspect_4(src_w: u16, src_h: u16, max_w: u16, max_h: u16) -> (u16, u16) {
    let (sw, sh) = ((src_w as u32).max(16), (src_h as u32).max(16));
    let (min_w, min_h) = if sh > sw { (180, 320) } else { (320, 180) };
    let (mw, mh) = ((max_w as u32).max(min_w), (max_h as u32).max(min_h));
    if sw <= mw && sh <= mh {
        return (align4(sw) as u16, align4(sh) as u16);
    }
    let w_by_h = (sw * mh) / sh;
    let (rw, rh) = if w_by_h <= mw {
        (w_by_h, mh)
    } else {
        (mw, (sh * mw) / sw)
    };
    (align4(rw.max(min_w)) as u16, align4(rh.max(min_h)) as u16)
}

#[inline]
pub fn align4(v: u32) -> u32 {
    (v & !3).max(16)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_preset_tiers_no_50pct_and_original_single_tier() {
        assert_eq!(PresetMode::from_str("original"), PresetMode::Original);
        let orig = build_tier_list(1920, 1080, 2560, 1440, PresetMode::Original);
        assert_eq!(orig, vec![(1920, 1080)]);

        let auto = build_tier_list(1920, 1080, 2560, 1440, PresetMode::Auto);
        assert_eq!(auto, vec![(1920, 1080), (1632, 916), (1440, 808)]);

        let four_k = build_tier_list(3840, 2160, 3840, 2160, PresetMode::Auto);
        assert_eq!(four_k[0], (3840, 2160));
        assert!(four_k.last().unwrap().0 >= 2880);

        let portrait_vdd = build_tier_list(864, 1920, 2560, 1440, PresetMode::Auto);
        assert_eq!(portrait_vdd[0], (864, 1920));
        assert_eq!(portrait_vdd, vec![(864, 1920), (732, 1632), (648, 1440)]);

        let portrait_tall = build_tier_list(1080, 2160, 2560, 1440, PresetMode::Smooth);
        assert_eq!(portrait_tall[0], (1080, 2160));
    }

    #[test]
    fn test_bitrate_ladder_and_stress_thresholds() {
        assert_eq!(default_bitrate_for_state(NetPathKind::Lan, PresetMode::Original), 20_000);
        assert_eq!(max_kbps_for_state(NetPathKind::Lan, PresetMode::Original), 28_000);
        assert_eq!(default_bitrate_for_state(NetPathKind::Lan, PresetMode::Auto), 14_000);
        assert_eq!(max_kbps_for_state(NetPathKind::Lan, PresetMode::Crisp), 22_000);
        assert_eq!(default_bitrate_for_state(NetPathKind::Lan, PresetMode::Eco), 2_500);
        assert_eq!(max_kbps_for_state(NetPathKind::Lan, PresetMode::Eco), 4_000);

        assert_eq!(default_bitrate_for_state(NetPathKind::Direct, PresetMode::Original), 12_000);
        assert_eq!(max_kbps_for_state(NetPathKind::Direct, PresetMode::Original), 18_000);
        assert_eq!(default_bitrate_for_state(NetPathKind::Direct, PresetMode::Auto), 8_500);
        assert_eq!(max_kbps_for_state(NetPathKind::Direct, PresetMode::Smooth), 14_000);
        assert_eq!(default_bitrate_for_state(NetPathKind::Direct, PresetMode::Eco), 1_800);
        assert_eq!(max_kbps_for_state(NetPathKind::Direct, PresetMode::Eco), 2_800);

        assert_eq!(default_bitrate_for_state(NetPathKind::Relay, PresetMode::Auto), 2_200);
        assert_eq!(min_kbps_for_state(NetPathKind::Relay, PresetMode::Auto), 900);
        assert_eq!(max_kbps_for_state(NetPathKind::Relay, PresetMode::Auto), 3_500);

        // Charging (thermal=2), 28ms decode, queue 3, 2 drops must NOT falsely downgrade phone
        let charging_ok = TelemetryInput { thermal: 2, decode_ms: 28, queue_depth: 3, ..Default::default() };
        assert!(!is_phone_stressed(charging_ok, 2));
        assert!(is_phone_stressed(TelemetryInput { thermal: 3, ..Default::default() }, 0));
        assert!(is_phone_stressed(TelemetryInput { decode_ms: 29, ..Default::default() }, 0));
        assert!(is_phone_stressed(TelemetryInput { queue_depth: 4, ..Default::default() }, 0));
        assert!(is_phone_stressed(TelemetryInput::default(), 3));

        // Relay RTT <= 320 and send <= 180 is fine; above or stalled triggers net_bad
        assert!(!is_net_bad(NetworkInput { path: NetPathKind::Relay, rtt_ms: 300, last_send_ms: 170, stalled: false }));
        assert!(is_net_bad(NetworkInput { path: NetPathKind::Relay, rtt_ms: 325, last_send_ms: 50, stalled: false }));
        assert!(is_net_bad(NetworkInput { path: NetPathKind::Relay, rtt_ms: 90, last_send_ms: 185, stalled: false }));
    }
}
