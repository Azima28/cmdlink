use crate::rd_proto::{FrameHeader, AUDIO_FLAG_IMA_ADPCM};
use crate::rd_session::OutboundBus;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::thread::{self, JoinHandle};
use std::time::Duration;
use windows::Win32::Foundation::RPC_E_CHANGED_MODE;
use windows::Win32::Media::Audio::{
    eConsole, eRender, IAudioCaptureClient, IAudioClient, IMMDeviceEnumerator, MMDeviceEnumerator,
    AUDCLNT_BUFFERFLAGS_SILENT, AUDCLNT_E_DEVICE_INVALIDATED, AUDCLNT_SHAREMODE_SHARED,
    AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM, AUDCLNT_STREAMFLAGS_LOOPBACK,
    AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY, WAVEFORMATEX, WAVE_FORMAT_PCM,
};
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CoUninitialize, CLSCTX_ALL, COINIT_MULTITHREADED,
};

pub const AUDIO_SAMPLE_RATE_KHZ: u16 = 48;
pub const AUDIO_CHANNELS: u16 = 2;
pub const AUDIO_SAMPLES_PER_CH: usize = 480;
#[cfg(test)]
pub const AUDIO_ADPCM_PAYLOAD_BYTES: usize = 8 + AUDIO_SAMPLES_PER_CH;
const SILENCE_RMS_THRESHOLD: u128 = 12;
const SILENCE_HOLD_CHUNKS: u32 = 20;

const INDEX_TABLE: [i8; 16] = [-1, -1, -1, -1, 2, 4, 6, 8, -1, -1, -1, -1, 2, 4, 6, 8];

#[rustfmt::skip]
const STEP_TABLE: [i32; 89] = [
    7, 8, 9, 10, 11, 12, 13, 14, 16, 17, 19, 21, 23, 25, 28, 31, 34, 37, 41, 45, 50, 55, 60, 66,
    73, 80, 88, 97, 107, 118, 130, 143, 157, 173, 190, 209, 230, 253, 279, 307, 337, 371, 408, 449,
    494, 544, 598, 658, 724, 796, 876, 963, 1060, 1166, 1282, 1411, 1552, 1707, 1878, 2066, 2272,
    2499, 2749, 3024, 3327, 3660, 4026, 4428, 4871, 5358, 5894, 6484, 7132, 7845, 8630, 9493,
    10442, 11487, 12635, 13899, 15289, 16818, 18500, 20350, 22385, 24623, 27086, 29794, 32767,
];

#[derive(Debug, Clone, Copy, Default)]
pub struct AdpcmChannelState {
    pub predictor: i16,
    pub step_index: u8,
}

impl AdpcmChannelState {
    #[inline]
    pub fn encode_sample(&mut self, sample: i16) -> u8 {
        let step = STEP_TABLE[self.step_index as usize];
        let mut diff = sample as i32 - self.predictor as i32;
        let mut code = if diff < 0 { diff = -diff; 8 } else { 0 };
        let mut vpdiff = step >> 3;
        if diff >= step { code |= 4; diff -= step; vpdiff += step; }
        if diff >= (step >> 1) { code |= 2; diff -= step >> 1; vpdiff += step >> 1; }
        if diff >= (step >> 2) { code |= 1; vpdiff += step >> 2; }
        let pred = if (code & 8) != 0 { self.predictor as i32 - vpdiff } else { self.predictor as i32 + vpdiff };
        self.predictor = pred.clamp(-32768, 32767) as i16;
        self.step_index = (self.step_index as i32 + INDEX_TABLE[code as usize] as i32).clamp(0, 88) as u8;
        code
    }

    #[cfg(test)]
    #[inline]
    pub fn decode_nibble(&mut self, code: u8) -> i16 {
        let step = STEP_TABLE[self.step_index as usize];
        let mut vpdiff = step >> 3;
        if (code & 4) != 0 { vpdiff += step; }
        if (code & 2) != 0 { vpdiff += step >> 1; }
        if (code & 1) != 0 { vpdiff += step >> 2; }
        let pred = if (code & 8) != 0 { self.predictor as i32 - vpdiff } else { self.predictor as i32 + vpdiff };
        self.predictor = pred.clamp(-32768, 32767) as i16;
        self.step_index = (self.step_index as i32 + INDEX_TABLE[(code & 0x0F) as usize] as i32).clamp(0, 88) as u8;
        self.predictor
    }
}

#[derive(Debug, Default)]
pub struct ImaAdpcmStereoEncoder {
    left: AdpcmChannelState,
    right: AdpcmChannelState,
}

impl ImaAdpcmStereoEncoder {
    pub fn encode_chunk(&mut self, stereo_pcm: &[i16]) -> Vec<u8> {
        let mut out = Vec::with_capacity(8 + stereo_pcm.len() / 2);
        let (lp, rp) = (self.left.predictor.to_le_bytes(), self.right.predictor.to_le_bytes());
        out.extend_from_slice(&[lp[0], lp[1], self.left.step_index, 0, rp[0], rp[1], self.right.step_index, 0]);
        for pair in stereo_pcm.chunks_exact(2) {
            out.push((self.left.encode_sample(pair[0]) & 0x0F) | ((self.right.encode_sample(pair[1]) & 0x0F) << 4));
        }
        out
    }
}

#[cfg(test)]
pub fn decode_ima_adpcm_stereo(pkt: &[u8]) -> Result<Vec<i16>, String> {
    if pkt.len() < 8 { return Err("IMA-ADPCM packet too short".into()); }
    let mut left = AdpcmChannelState { predictor: i16::from_le_bytes([pkt[0], pkt[1]]), step_index: pkt[2].min(88) };
    let mut right = AdpcmChannelState { predictor: i16::from_le_bytes([pkt[4], pkt[5]]), step_index: pkt[6].min(88) };
    let mut pcm = Vec::with_capacity((pkt.len() - 8) * 2);
    for &b in &pkt[8..] {
        pcm.push(left.decode_nibble(b & 0x0F));
        pcm.push(right.decode_nibble((b >> 4) & 0x0F));
    }
    Ok(pcm)
}

#[derive(Default)]
pub struct SilenceGate {
    silent_chunks: u32,
}

impl SilenceGate {
    pub fn should_send(&mut self, stereo_pcm: &[i16]) -> bool {
        if stereo_pcm.is_empty() { return false; }
        let sum_sq: u128 = stereo_pcm.iter().map(|&s| (s as i64 * s as i64) as u128).sum();
        if (sum_sq / (stereo_pcm.len() as u128)) < SILENCE_RMS_THRESHOLD * SILENCE_RMS_THRESHOLD {
            self.silent_chunks = self.silent_chunks.saturating_add(1);
            self.silent_chunks <= SILENCE_HOLD_CHUNKS
        } else {
            self.silent_chunks = 0;
            true
        }
    }
}

struct ComGuard(bool);
impl Drop for ComGuard {
    fn drop(&mut self) { if self.0 { unsafe { CoUninitialize(); } } }
}

pub struct RdAudioCapture {
    local_stop: Arc<AtomicBool>,
    worker: Option<JoinHandle<()>>,
}

impl RdAudioCapture {
    pub fn start(bus: Arc<OutboundBus>, session_stop: Arc<AtomicBool>) -> Self {
        let local_stop = Arc::new(AtomicBool::new(false));
        let ls = local_stop.clone();
        let worker = thread::Builder::new().name("cmdlink-rd-audio".into())
            .spawn(move || run_audio_worker(bus, ls, session_stop)).ok();
        Self { local_stop, worker }
    }
}

impl Drop for RdAudioCapture {
    fn drop(&mut self) {
        self.local_stop.store(true, Ordering::Release);
        if let Some(w) = self.worker.take() { let _ = w.join(); }
    }
}

#[inline]
fn should_stop(local_stop: &AtomicBool, session_stop: &AtomicBool) -> bool {
    local_stop.load(Ordering::Acquire) || session_stop.load(Ordering::Acquire)
}

fn sleep_interruptible(mut rem: u64, local_stop: &AtomicBool, session_stop: &AtomicBool) {
    while rem > 0 && !should_stop(local_stop, session_stop) {
        let step = rem.min(25);
        thread::sleep(Duration::from_millis(step));
        rem -= step;
    }
}

fn run_audio_worker(bus: Arc<OutboundBus>, local_stop: Arc<AtomicBool>, session_stop: Arc<AtomicBool>) {
    let hr = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
    let _com = ComGuard(hr.is_ok() && hr != RPC_E_CHANGED_MODE);
    let mut seq = 1u32;
    while !should_stop(&local_stop, &session_stop) {
        let _ = run_wasapi_loop(&bus, &local_stop, &session_stop, &mut seq);
        if !should_stop(&local_stop, &session_stop) {
            sleep_interruptible(150, &local_stop, &session_stop);
        }
    }
}

fn run_wasapi_loop(
    bus: &OutboundBus, local_stop: &AtomicBool, session_stop: &AtomicBool, seq: &mut u32,
) -> Result<(), windows::core::Error> {
    unsafe {
        let enumerator: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
        let device = enumerator.GetDefaultAudioEndpoint(eRender, eConsole)?;
        let client: IAudioClient = device.Activate(CLSCTX_ALL, None)?;
        let wfx = WAVEFORMATEX {
            wFormatTag: WAVE_FORMAT_PCM as u16, nChannels: AUDIO_CHANNELS,
            nSamplesPerSec: (AUDIO_SAMPLE_RATE_KHZ as u32) * 1000,
            nAvgBytesPerSec: (AUDIO_SAMPLE_RATE_KHZ as u32) * 1000 * 4,
            nBlockAlign: 4, wBitsPerSample: 16, cbSize: 0,
        };
        let flags = AUDCLNT_STREAMFLAGS_LOOPBACK | AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM | AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY;
        client.Initialize(AUDCLNT_SHAREMODE_SHARED, flags, 1_000_000, 0, &wfx, None)?;
        let cap: IAudioCaptureClient = client.GetService()?;
        client.Start()?;

        let (mut enc, mut gate) = (ImaAdpcmStereoEncoder::default(), SilenceGate::default());
        let mut ring: Vec<i16> = Vec::with_capacity(AUDIO_SAMPLES_PER_CH * 4);
        let chunk_i16 = AUDIO_SAMPLES_PER_CH * 2;
        let mut res = Ok(());

        while !should_stop(local_stop, session_stop) {
            let mut pkt_frames = match cap.GetNextPacketSize() { Ok(n) => n, Err(e) => { res = Err(e); break; } };
            if pkt_frames == 0 { thread::sleep(Duration::from_millis(8)); continue; }
            while pkt_frames > 0 && !should_stop(local_stop, session_stop) {
                let (mut ptr, mut num_frames, mut bflags) = (std::ptr::null_mut(), 0u32, 0u32);
                if let Err(e) = cap.GetBuffer(&mut ptr, &mut num_frames, &mut bflags, None, None) { res = Err(e); break; }
                if (bflags & (AUDCLNT_BUFFERFLAGS_SILENT.0 as u32)) != 0 || ptr.is_null() {
                    ring.resize(ring.len() + (num_frames as usize) * 2, 0);
                } else {
                    for pair in std::slice::from_raw_parts(ptr as *const u8, (num_frames as usize) * 4).chunks_exact(2) {
                        ring.push(i16::from_le_bytes([pair[0], pair[1]]));
                    }
                }
                if let Err(e) = cap.ReleaseBuffer(num_frames) { res = Err(e); break; }
                while ring.len() >= chunk_i16 {
                    let chunk: Vec<i16> = ring.drain(..chunk_i16).collect();
                    if gate.should_send(&chunk) {
                        let payload = enc.encode_chunk(&chunk);
                        let hdr = FrameHeader::audio_frame(AUDIO_FLAG_IMA_ADPCM, AUDIO_SAMPLE_RATE_KHZ, AUDIO_CHANNELS, AUDIO_SAMPLES_PER_CH as u16, *seq, payload.len() as u32);
                        *seq = seq.wrapping_add(1);
                        bus.push_audio(hdr, payload);
                    }
                }
                pkt_frames = match cap.GetNextPacketSize() { Ok(n) => n, Err(e) => { res = Err(e); break; } };
            }
            if let Err(ref e) = res {
                let _ = e.code() == AUDCLNT_E_DEVICE_INVALIDATED;
                break;
            }
        }
        let _ = client.Stop();
        res
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_ima_adpcm_packet_len_layout_and_snr() {
        let make_chunk = |offset: usize| {
            let mut pcm = Vec::with_capacity(AUDIO_SAMPLES_PER_CH * 2);
            for i in 0..AUDIO_SAMPLES_PER_CH {
                let t = (offset + i) as f64 / 48_000.0;
                pcm.push((f64::sin(2.0 * std::f64::consts::PI * 440.0 * t) * 16000.0) as i16);
                pcm.push((f64::sin(2.0 * std::f64::consts::PI * 880.0 * t) * 14000.0) as i16);
            }
            pcm
        };
        let mut enc = ImaAdpcmStereoEncoder::default();
        let pcm0 = make_chunk(0);
        let pkt0 = enc.encode_chunk(&pcm0);
        assert_eq!(pkt0.len(), AUDIO_ADPCM_PAYLOAD_BYTES);
        assert_eq!(pkt0.len(), 488);
        assert_eq!((pkt0[3], pkt0[7]), (0, 0));
        let dec0 = decode_ima_adpcm_stereo(&pkt0).unwrap();
        assert_eq!(dec0.len(), pcm0.len());

        let pcm1 = make_chunk(AUDIO_SAMPLES_PER_CH);
        let pkt1 = enc.encode_chunk(&pcm1);
        assert_eq!(pkt1.len(), 488);
        // Header predictor of chunk 1 must bit-exact match last decoded sample of chunk 0
        assert_eq!(i16::from_le_bytes([pkt1[0], pkt1[1]]), dec0[dec0.len() - 2]);
        assert_eq!(i16::from_le_bytes([pkt1[4], pkt1[5]]), dec0[dec0.len() - 1]);

        let dec1 = decode_ima_adpcm_stereo(&pkt1).unwrap();
        let sig_pow: f64 = pcm1.iter().map(|&s| (s as f64) * (s as f64)).sum();
        let err_pow: f64 = pcm1.iter().zip(&dec1).map(|(&a, &b)| ((a as f64) - (b as f64)).powi(2)).sum();
        let snr_db = 10.0 * (sig_pow / err_pow.max(1.0)).log10();
        assert!(snr_db > 30.0, "Steady-state SNR too low: {:.2} dB", snr_db);
    }

    #[test]
    fn test_silence_gate_200ms() {
        let silent = vec![3i16; AUDIO_SAMPLES_PER_CH * 2];
        let loud = vec![1200i16; AUDIO_SAMPLES_PER_CH * 2];
        let mut gate = SilenceGate::default();
        for _ in 0..20 { assert!(gate.should_send(&silent)); }
        assert!(!gate.should_send(&silent));
        assert!(!gate.should_send(&silent));
        assert!(gate.should_send(&loud));
        assert!(gate.should_send(&silent));
    }
}
