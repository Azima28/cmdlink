use serde::{Deserialize, Serialize};
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};

pub const HEADER_LEN: usize = 16;
pub const MAX_CLIENT_PAYLOAD: usize = 1024 * 1024;
#[cfg(test)]
pub const MAX_SERVER_PAYLOAD: usize = 16 * 1024 * 1024;

pub const MSG_VIDEO_FRAME: u8 = 0x01;
pub const MSG_CURSOR_MOVE: u8 = 0x02;
pub const MSG_CURSOR_SHAPE: u8 = 0x03;
pub const MSG_AUDIO_FRAME: u8 = 0x04;
pub const MSG_CTRL_JSON: u8 = 0x10;
pub const MSG_INPUT_MOUSE_MOVE: u8 = 0x20;
pub const MSG_INPUT_MOUSE_BTN: u8 = 0x21;
pub const MSG_INPUT_MOUSE_WHEEL: u8 = 0x22;
pub const MSG_INPUT_KEY: u8 = 0x23;
pub const MSG_INPUT_TEXT: u8 = 0x24;

pub const VIDEO_FLAG_IDR: u8 = 0x01;
pub const VIDEO_FLAG_SHARP_POLISH: u8 = 0x02;
#[allow(dead_code)]
pub const VIDEO_FLAG_CODEC_HEVC: u8 = 0x04;
pub const AUDIO_FLAG_IMA_ADPCM: u8 = 0x01;
pub const CURSOR_FLAG_VISIBLE: u8 = 0x01;
pub const STREAM_TYPE_VIDEO: u8 = 0x01;
pub const STREAM_TYPE_INPUT: u8 = 0x02;

pub const MOD_CTRL: u16 = 0x01;
pub const MOD_ALT: u16 = 0x02;
pub const MOD_SHIFT: u16 = 0x04;
pub const MOD_WIN: u16 = 0x08;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FrameHeader {
    pub msg_type: u8,
    pub flags: u8,
    pub field_a: u16,
    pub field_b: u16,
    pub field_c: u16,
    pub seq_or_id: u32,
    pub payload_len: u32,
}

impl FrameHeader {
    pub fn encode(&self) -> [u8; HEADER_LEN] {
        let mut out = [0u8; HEADER_LEN];
        out[0] = self.msg_type;
        out[1] = self.flags;
        out[2..4].copy_from_slice(&self.field_a.to_be_bytes());
        out[4..6].copy_from_slice(&self.field_b.to_be_bytes());
        out[6..8].copy_from_slice(&self.field_c.to_be_bytes());
        out[8..12].copy_from_slice(&self.seq_or_id.to_be_bytes());
        out[12..16].copy_from_slice(&self.payload_len.to_be_bytes());
        out
    }

    pub fn decode(buf: &[u8; HEADER_LEN]) -> Self {
        Self {
            msg_type: buf[0],
            flags: buf[1],
            field_a: u16::from_be_bytes([buf[2], buf[3]]),
            field_b: u16::from_be_bytes([buf[4], buf[5]]),
            field_c: u16::from_be_bytes([buf[6], buf[7]]),
            seq_or_id: u32::from_be_bytes([buf[8], buf[9], buf[10], buf[11]]),
            payload_len: u32::from_be_bytes([buf[12], buf[13], buf[14], buf[15]]),
        }
    }

    pub fn video_frame(
        flags: u8,
        width: u16,
        height: u16,
        enc_ms: u32,
        fps_hint: u8,
        seq: u32,
        payload_len: u32,
    ) -> Self {
        Self {
            msg_type: MSG_VIDEO_FRAME,
            flags,
            field_a: width,
            field_b: height,
            field_c: ((enc_ms.min(255) as u16) << 8) | (fps_hint as u16),
            seq_or_id: seq,
            payload_len,
        }
    }

    pub fn cursor_move(visible: bool, x: u16, y: u16, hot_x: u8, hot_y: u8, shape_id: u32) -> Self {
        Self {
            msg_type: MSG_CURSOR_MOVE,
            flags: if visible { CURSOR_FLAG_VISIBLE } else { 0 },
            field_a: x,
            field_b: y,
            field_c: ((hot_x as u16) << 8) | (hot_y as u16),
            seq_or_id: shape_id,
            payload_len: 0,
        }
    }

    pub fn cursor_shape(
        width: u16,
        height: u16,
        hot_x: u8,
        hot_y: u8,
        shape_id: u32,
        payload_len: u32,
    ) -> Self {
        Self {
            msg_type: MSG_CURSOR_SHAPE,
            flags: 0,
            field_a: width,
            field_b: height,
            field_c: ((hot_x as u16) << 8) | (hot_y as u16),
            seq_or_id: shape_id,
            payload_len,
        }
    }

    pub fn ctrl_json(payload_len: u32) -> Self {
        Self {
            msg_type: MSG_CTRL_JSON,
            flags: 0,
            field_a: 0,
            field_b: 0,
            field_c: 0,
            seq_or_id: 0,
            payload_len,
        }
    }

    pub fn audio_frame(
        flags: u8,
        sample_rate_khz: u16,
        channels: u16,
        samples_per_channel: u16,
        seq: u32,
        payload_len: u32,
    ) -> Self {
        Self {
            msg_type: MSG_AUDIO_FRAME,
            flags,
            field_a: sample_rate_khz,
            field_b: channels,
            field_c: samples_per_channel,
            seq_or_id: seq,
            payload_len,
        }
    }
}

pub fn encode_packet(hdr: &FrameHeader, payload: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(HEADER_LEN + payload.len());
    out.extend_from_slice(&hdr.encode());
    out.extend_from_slice(payload);
    out
}

pub fn decode_packet(buf: &[u8], max_payload: usize) -> Result<(FrameHeader, &[u8]), String> {
    if buf.len() < HEADER_LEN {
        return Err(format!("Short RD2 packet: {} bytes", buf.len()));
    }
    let arr: &[u8; HEADER_LEN] = buf[..HEADER_LEN].try_into().unwrap();
    let hdr = FrameHeader::decode(arr);
    let len = hdr.payload_len as usize;
    if len > max_payload {
        return Err(format!("RD2 payload too large: {} > {}", len, max_payload));
    }
    if buf.len() != HEADER_LEN + len {
        return Err(format!("RD2 length mismatch: expected {}, got {}", HEADER_LEN + len, buf.len()));
    }
    Ok((hdr, &buf[HEADER_LEN..]))
}

pub async fn write_frame_async<W: AsyncWrite + Unpin>(
    w: &mut W,
    hdr: &FrameHeader,
    payload: &[u8],
) -> Result<(), String> {
    w.write_all(&hdr.encode()).await.map_err(|e| format!("write header: {}", e))?;
    if !payload.is_empty() {
        w.write_all(payload).await.map_err(|e| format!("write payload: {}", e))?;
    }
    Ok(())
}

pub async fn read_frame_async<R: AsyncRead + Unpin>(
    r: &mut R,
    max_payload: usize,
) -> Result<Option<(FrameHeader, Vec<u8>)>, String> {
    let mut hbuf = [0u8; HEADER_LEN];
    let mut filled = 0usize;
    while filled < HEADER_LEN {
        let n = r.read(&mut hbuf[filled..]).await.map_err(|e| format!("read header: {}", e))?;
        if n == 0 {
            return if filled == 0 { Ok(None) } else { Err("Truncated RD2 header before EOF".into()) };
        }
        filled += n;
    }
    let hdr = FrameHeader::decode(&hbuf);
    let len = hdr.payload_len as usize;
    if len > max_payload {
        return Err(format!("RD2 payload exceeds cap: {} > {}", len, max_payload));
    }
    let mut payload = vec![0u8; len];
    if len > 0 {
        r.read_exact(&mut payload).await.map_err(|e| format!("read payload: {}", e))?;
    }
    Ok(Some((hdr, payload)))
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct MonitorInfo {
    pub id: usize,
    pub name: String,
    pub w: u16,
    pub h: u16,
    pub primary: bool,
    #[serde(default)]
    pub is_virtual: bool,
    #[serde(default)]
    pub dpi_pct: u16,
}

fn def_2560() -> u16 { 2560 }
fn def_1440() -> u16 { 1440 }
fn def_60() -> u8 { 60 }
fn def_auto() -> String { "auto".into() }
fn def_one() -> f32 { 1.0 }

#[derive(Debug, Clone, Deserialize)]
#[serde(tag = "t", rename_all = "snake_case")]
pub enum ClientCtrlMsg {
    Start {
        #[serde(default)] monitor: usize,
        #[serde(default = "def_2560")] max_w: u16,
        #[serde(default = "def_1440")] max_h: u16,
        #[serde(default = "def_60")] max_fps: u8,
        #[serde(default = "def_auto")] preset: String,
        #[serde(default)] auto_size: bool,
        #[serde(default)] view_w: u16,
        #[serde(default)] view_h: u16,
        #[serde(default)] phone_dpi: u16,
    },
    Pause,
    Resume,
    Pli,
    Preset {
        #[serde(default = "def_auto")] mode: String,
        #[serde(default)] monitor: usize,
        #[serde(default)] max_w: Option<u16>,
        #[serde(default)] max_h: Option<u16>,
        #[serde(default)] max_fps: Option<u8>,
    },
    DisplayConfig {
        #[serde(default)] auto_size: bool,
        #[serde(default)] view_w: u16,
        #[serde(default)] view_h: u16,
        #[serde(default)] phone_dpi: u16,
    },
    Telemetry {
        #[serde(default)] decode_ms: u32,
        #[serde(default)] dropped: u32,
        #[serde(default)] queue_depth: u32,
        #[serde(default)] thermal: u8,
        #[serde(default)] view_w: u16,
        #[serde(default)] view_h: u16,
        #[serde(default = "def_one")] zoom: f32,
    },
    Audio {
        #[serde(default)] enabled: bool,
    },
    ClipboardSet {
        #[serde(default)] text: String,
    },
    PrivacyScreen {
        #[serde(default)] enabled: bool,
    },
    Sas,
}

#[derive(Debug, Clone, Serialize)]
#[serde(tag = "t", rename_all = "snake_case")]
pub enum HostCtrlMsg {
    Hello {
        monitors: Vec<MonitorInfo>,
        encoder: String,
        host_name: String,
        #[serde(default)] virtual_display_supported: bool,
    },
    MonitorsUpdated { monitors: Vec<MonitorInfo>, active_monitor: u8 },
    VirtualDisplayState {
        supported: bool,
        active: bool,
        width: u32,
        height: u32,
        monitor_id: Option<u8>,
        message: String,
    },
    Stats {
        fps: u32, kbps: u32, w: u16, h: u16, enc_ms: u32,
        path: String, encoder: String, adapt: String,
    },
    HostState { state: String, detail: String },
    ClipboardUpdate { text: String },
    PrivacyState { enabled: bool, supported: bool },
    ConsentPending { timeout_s: u32 },
    ConsentDenied { reason: String },
}

impl HostCtrlMsg {
    pub fn to_packet(&self) -> Vec<u8> {
        let json = serde_json::to_vec(self).unwrap_or_else(|_| b"{}".to_vec());
        let hdr = FrameHeader::ctrl_json(json.len() as u32);
        encode_packet(&hdr, &json)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RdInputEvent {
    MouseMove { monitor_idx: u8, norm_x: u16, norm_y: u16 },
    MouseBtn { monitor_idx: u8, norm_x: u16, norm_y: u16, button: u8, action: u8 },
    MouseWheel { monitor_idx: u8, norm_x: u16, norm_y: u16, dx: i16, dy: i16 },
    Key { action: u8, mods: u16, key: String },
    Text { text: String },
}

impl RdInputEvent {
    pub fn from_frame(hdr: FrameHeader, payload: &[u8]) -> Result<Self, String> {
        match hdr.msg_type {
            MSG_INPUT_MOUSE_MOVE => Ok(Self::MouseMove {
                monitor_idx: hdr.flags, norm_x: hdr.field_a, norm_y: hdr.field_b,
            }),
            MSG_INPUT_MOUSE_BTN => Ok(Self::MouseBtn {
                monitor_idx: hdr.flags,
                norm_x: hdr.field_a,
                norm_y: hdr.field_b,
                button: (hdr.field_c >> 8) as u8,
                action: (hdr.field_c & 0xFF) as u8,
            }),
            MSG_INPUT_MOUSE_WHEEL => Ok(Self::MouseWheel {
                monitor_idx: hdr.flags,
                norm_x: hdr.field_a,
                norm_y: hdr.field_b,
                dx: hdr.seq_or_id as i16,
                dy: hdr.field_c as i16,
            }),
            MSG_INPUT_KEY => Ok(Self::Key {
                action: hdr.flags,
                mods: hdr.field_a,
                key: std::str::from_utf8(payload).map_err(|_| "Bad UTF-8 in INPUT_KEY")?.to_string(),
            }),
            MSG_INPUT_TEXT => Ok(Self::Text {
                text: std::str::from_utf8(payload).map_err(|_| "Bad UTF-8 in INPUT_TEXT")?.to_string(),
            }),
            other => Err(format!("Unsupported client input msg_type: 0x{:02X}", other)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_header_big_endian_layout() {
        let hdr = FrameHeader::video_frame(
            VIDEO_FLAG_IDR | VIDEO_FLAG_SHARP_POLISH, 1920, 1080, 12, 60, 0x0102_0304, 0x0000_ABCD,
        );
        let bytes = hdr.encode();
        assert_eq!(bytes[0], 0x01);
        assert_eq!(bytes[1], 0x03);
        assert_eq!(&bytes[2..4], &[0x07, 0x80]);
        assert_eq!(&bytes[4..6], &[0x04, 0x38]);
        assert_eq!(&bytes[6..8], &[12, 60]);
        assert_eq!(&bytes[8..12], &[0x01, 0x02, 0x03, 0x04]);
        assert_eq!(&bytes[12..16], &[0x00, 0x00, 0xAB, 0xCD]);
        assert_eq!(FrameHeader::decode(&bytes), hdr);
    }

    #[test]
    fn test_packet_roundtrip_and_input_decode() {
        let wh = FrameHeader {
            msg_type: MSG_INPUT_MOUSE_WHEEL, flags: 1, field_a: 32768, field_b: 16384,
            field_c: (-120i16) as u16, seq_or_id: (-240i16) as u32, payload_len: 0,
        };
        let pkt = encode_packet(&wh, &[]);
        let (dh, dp) = decode_packet(&pkt, MAX_CLIENT_PAYLOAD).unwrap();
        assert_eq!(
            RdInputEvent::from_frame(dh, dp).unwrap(),
            RdInputEvent::MouseWheel { monitor_idx: 1, norm_x: 32768, norm_y: 16384, dx: -240, dy: -120 }
        );

        let kh_src = FrameHeader {
            msg_type: MSG_INPUT_KEY, flags: 2, field_a: MOD_CTRL | MOD_SHIFT,
            field_b: 0, field_c: 0, seq_or_id: 0, payload_len: 5,
        };
        let kp = encode_packet(&kh_src, b"enter");
        let (kh, kpl) = decode_packet(&kp, MAX_CLIENT_PAYLOAD).unwrap();
        assert_eq!(
            RdInputEvent::from_frame(kh, kpl).unwrap(),
            RdInputEvent::Key { action: 2, mods: MOD_CTRL | MOD_SHIFT, key: "enter".into() }
        );
    }

    #[test]
    fn test_ctrl_json_parsing_and_serialization() {
        let s = br#"{"t":"start","monitor":1,"max_w":1920,"max_h":1080,"max_fps":60,"preset":"crisp"}"#;
        match serde_json::from_slice::<ClientCtrlMsg>(s).unwrap() {
            ClientCtrlMsg::Start { monitor, max_w, max_h, max_fps, preset, auto_size, .. } => {
                assert_eq!((monitor, max_w, max_h, max_fps, preset.as_str(), auto_size), (1, 1920, 1080, 60, "crisp", false));
            }
            other => panic!("unexpected: {:?}", other),
        }
        let dc = br#"{"t":"display_config","auto_size":true,"view_w":1080,"view_h":2400,"phone_dpi":420}"#;
        assert!(matches!(
            serde_json::from_slice::<ClientCtrlMsg>(dc).unwrap(),
            ClientCtrlMsg::DisplayConfig { auto_size: true, view_w: 1080, view_h: 2400, phone_dpi: 420 }
        ));
        let tel = br#"{"t":"telemetry","decode_ms":7,"dropped":1,"queue_depth":2,"thermal":1,"view_w":1080,"view_h":1920,"zoom":1.5}"#;
        assert!(matches!(serde_json::from_slice::<ClientCtrlMsg>(tel).unwrap(), ClientCtrlMsg::Telemetry { .. }));

        let mon = MonitorInfo { id: 0, name: "Display 1".into(), w: 1920, h: 1080, primary: true, is_virtual: false, dpi_pct: 100 };
        let hello = HostCtrlMsg::Hello { monitors: vec![mon.clone()], encoder: "hw_mft".into(), host_name: "WORKSTATION".into(), virtual_display_supported: true };
        let hello_pkt = hello.to_packet();
        let (_, p) = decode_packet(&hello_pkt, MAX_SERVER_PAYLOAD).unwrap();
        let htxt = std::str::from_utf8(p).unwrap();
        assert!(htxt.contains("\"t\":\"hello\"") && htxt.contains("\"virtual_display_supported\":true"));

        let mu = HostCtrlMsg::MonitorsUpdated { monitors: vec![mon], active_monitor: 0 }.to_packet();
        assert!(std::str::from_utf8(decode_packet(&mu, MAX_SERVER_PAYLOAD).unwrap().1).unwrap().contains("\"t\":\"monitors_updated\""));
        let vs = HostCtrlMsg::VirtualDisplayState { supported: true, active: true, width: 864, height: 1920, monitor_id: Some(1), message: "".into() }.to_packet();
        assert!(std::str::from_utf8(decode_packet(&vs, MAX_SERVER_PAYLOAD).unwrap().1).unwrap().contains("\"t\":\"virtual_display_state\""));
    }

    #[test]
    fn test_reject_oversized_packet() {
        let bad = FrameHeader::ctrl_json((MAX_CLIENT_PAYLOAD + 1) as u32);
        assert!(decode_packet(&bad.encode(), MAX_CLIENT_PAYLOAD).is_err());
    }

    #[test]
    fn test_audio_header_and_phase34_ctrl_json() {
        let ah = FrameHeader::audio_frame(AUDIO_FLAG_IMA_ADPCM, 48, 2, 480, 9, 488);
        let raw = ah.encode();
        assert_eq!((raw[0], raw[1], u16::from_be_bytes([raw[2], raw[3]]), u16::from_be_bytes([raw[4], raw[5]])), (0x04, 0x01, 48, 2));
        assert_eq!((u16::from_be_bytes([raw[6], raw[7]]), u32::from_be_bytes([raw[8], raw[9], raw[10], raw[11]]), u32::from_be_bytes([raw[12], raw[13], raw[14], raw[15]])), (480, 9, 488));
        assert!(matches!(serde_json::from_slice::<ClientCtrlMsg>(br#"{"t":"audio","enabled":true}"#).unwrap(), ClientCtrlMsg::Audio { enabled: true }));
        assert!(matches!(serde_json::from_slice::<ClientCtrlMsg>(br#"{"t":"clipboard_set","text":"abc"}"#).unwrap(), ClientCtrlMsg::ClipboardSet { .. }));
        assert!(matches!(serde_json::from_slice::<ClientCtrlMsg>(br#"{"t":"privacy_screen","enabled":false}"#).unwrap(), ClientCtrlMsg::PrivacyScreen { enabled: false }));
        assert!(matches!(serde_json::from_slice::<ClientCtrlMsg>(br#"{"t":"sas"}"#).unwrap(), ClientCtrlMsg::Sas));
        let ps = HostCtrlMsg::PrivacyState { enabled: true, supported: true }.to_packet();
        let txt = std::str::from_utf8(decode_packet(&ps, MAX_SERVER_PAYLOAD).unwrap().1).unwrap().to_string();
        assert!(txt.contains("\"t\":\"privacy_state\"") && txt.contains("\"supported\":true"));
        let cp = HostCtrlMsg::ConsentPending { timeout_s: 30 }.to_packet();
        assert!(std::str::from_utf8(decode_packet(&cp, MAX_SERVER_PAYLOAD).unwrap().1).unwrap().contains("\"timeout_s\":30"));
    }

    #[test]
    fn test_start_defaults_4k_and_preset_limits() {
        match serde_json::from_slice::<ClientCtrlMsg>(br#"{"t":"start"}"#).unwrap() {
            ClientCtrlMsg::Start { monitor, max_w, max_h, max_fps, preset, auto_size, view_w, view_h, phone_dpi } => {
                assert_eq!((monitor, max_w, max_h, max_fps, preset.as_str(), auto_size, view_w, view_h, phone_dpi), (0, 2560, 1440, 60, "auto", false, 0, 0, 0));
            }
            other => panic!("unexpected: {:?}", other),
        }
        match serde_json::from_slice::<ClientCtrlMsg>(br#"{"t":"start","max_w":3840,"max_h":2160,"preset":"original","auto_size":true,"view_w":1080,"view_h":2400,"phone_dpi":420}"#).unwrap() {
            ClientCtrlMsg::Start { max_w, max_h, max_fps, preset, auto_size, view_w, view_h, phone_dpi, .. } => {
                assert_eq!((max_w, max_h, max_fps, preset.as_str(), auto_size, view_w, view_h, phone_dpi), (3840, 2160, 60, "original", true, 1080, 2400, 420));
            }
            other => panic!("unexpected: {:?}", other),
        }
        match serde_json::from_slice::<ClientCtrlMsg>(br#"{"t":"preset","mode":"original","monitor":0,"max_w":3840,"max_h":2160,"max_fps":60}"#).unwrap() {
            ClientCtrlMsg::Preset { mode, monitor, max_w, max_h, max_fps } => {
                assert_eq!((mode.as_str(), monitor, max_w, max_h, max_fps), ("original", 0, Some(3840), Some(2160), Some(60)));
            }
            other => panic!("unexpected: {:?}", other),
        }
        match serde_json::from_slice::<ClientCtrlMsg>(br#"{"t":"preset","mode":"crisp","monitor":1}"#).unwrap() {
            ClientCtrlMsg::Preset { mode, monitor, max_w, max_h, max_fps } => {
                assert_eq!((mode.as_str(), monitor, max_w, max_h, max_fps), ("crisp", 1, None, None, None));
            }
            other => panic!("unexpected: {:?}", other),
        }
    }
}
