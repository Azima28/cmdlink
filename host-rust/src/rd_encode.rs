pub use crate::rd_encode_color::{bgra_to_nv12_scale, normalize_annex_b};
use crate::rd_encode_color::{
    adapter_info, create_gpu_vp, create_staging_tex, enum_hw_mfts, gpu_vp_convert, init_mft,
    load_mf_api, mf_out, set_codec_u32, set_codec_u64, EncoderCore, MfPlatApi,
};
use std::collections::VecDeque;
use std::mem::ManuallyDrop;
use std::ptr::null_mut;
use windows::core::{Interface, IUnknown};
use windows::Win32::Graphics::Direct3D11::*;
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;
use windows::Win32::Media::MediaFoundation::*;
use windows::Win32::System::Com::{CoCreateInstance, CoInitializeEx, CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED};

pub fn probe_encoder_kind() -> &'static str {
    let Ok(api) = load_mf_api() else { return "gdi_sw"; };
    if !enum_hw_mfts(api, None, None).is_empty() { "hw_mft" } else { "sw_mft" }
}

pub struct EncodedFrame { pub data: Vec<u8>, pub is_idr: bool }

struct MappedGuard<'a>(&'a ID3D11DeviceContext, &'a ID3D11Resource);
impl Drop for MappedGuard<'_> { fn drop(&mut self) { unsafe { self.0.Unmap(self.1, 0); } } }

pub struct VideoEncoder {
    device: ID3D11Device,
    context: ID3D11DeviceContext,
    src_w: u32, src_h: u32, dst_w: u32, dst_h: u32, fps: u32, bitrate_kbps: u32,
    out_min_bytes: u32,
    need_input_credits: u32,
    core: Option<EncoderCore>,
    cached_sps: Vec<u8>,
    cached_pps: Vec<u8>,
    pts_100ns: i64,
    pending_outputs: VecDeque<EncodedFrame>,
}

impl VideoEncoder {
    pub fn new(
        device: ID3D11Device, context: ID3D11DeviceContext,
        sw: u32, sh: u32, dw: u32, dh: u32, fps: u32, kbps: u32,
    ) -> Result<Self, String> {
        let _ = load_mf_api()?;
        unsafe { let _ = CoInitializeEx(None, COINIT_MULTITHREADED); }
        let (core, out_min_bytes) = Self::build_core(&device, &context, sw, sh, dw, dh, fps, kbps, false)?;
        let mut enc = Self {
            device, context, src_w: sw, src_h: sh, dst_w: dw, dst_h: dh, fps, bitrate_kbps: kbps,
            out_min_bytes, need_input_credits: 0, core: Some(core),
            cached_sps: Vec::new(), cached_pps: Vec::new(), pts_100ns: 0, pending_outputs: VecDeque::new(),
        };
        enc.extract_seq_header();
        Ok(enc)
    }

    pub fn encoder_kind(&self) -> &'static str { self.core.as_ref().map(|c| c.encoder_kind).unwrap_or("sw_mft") }
    pub fn dst_size(&self) -> (u32, u32) { (self.dst_w, self.dst_h) }
    pub fn take_pending_output(&mut self) -> Option<EncodedFrame> { self.pending_outputs.pop_front() }

    pub fn set_bitrate(&mut self, kbps: u32) {
        if self.bitrate_kbps == kbps { return; }
        self.bitrate_kbps = kbps;
        if let Some(ref capi) = self.core.as_ref().and_then(|c| c.codec_api.as_ref()) {
            unsafe {
                let _ = set_codec_u32(capi, &CODECAPI_AVEncCommonMeanBitRate, kbps.saturating_mul(1000));
                let _ = set_codec_u32(capi, &CODECAPI_AVEncCommonMaxBitRate, kbps.saturating_mul(1750));
            }
        }
    }

    pub fn force_keyframe(&self) {
        if let Some(ref capi) = self.core.as_ref().and_then(|c| c.codec_api.as_ref()) {
            unsafe { let _ = set_codec_u32(capi, &CODECAPI_AVEncVideoForceKeyFrame, 1); }
        }
    }

    pub fn reconfigure(&mut self, sw: u32, sh: u32, dw: u32, dh: u32, fps: u32, kbps: u32) -> Result<bool, String> {
        if self.core.is_some() && sw == self.src_w && sh == self.src_h && dw == self.dst_w && dh == self.dst_h {
            if self.fps != fps {
                self.fps = fps;
                if let Some(ref capi) = self.core.as_ref().and_then(|c| c.codec_api.as_ref()) {
                    unsafe {
                        let _ = set_codec_u64(capi, &CODECAPI_AVEncMaxFrameRate, ((fps.max(1) as u64) << 32) | 1);
                        let _ = set_codec_u32(capi, &CODECAPI_AVEncVideoOutputFrameRate, fps.max(1));
                    }
                }
            }
            self.set_bitrate(kbps);
            return Ok(false);
        }
        // Drop old MFT, event_gen, and gpu_vp BEFORE creating the replacement encoder.
        self.core = None;
        self.cached_sps.clear();
        self.cached_pps.clear();
        self.pending_outputs.clear();
        self.need_input_credits = 0;
        self.src_w = sw; self.src_h = sh; self.dst_w = dw; self.dst_h = dh;
        self.fps = fps; self.bitrate_kbps = kbps;
        let (core, out_min_bytes) = Self::build_core(&self.device, &self.context, sw, sh, dw, dh, fps, kbps, false)?;
        self.out_min_bytes = out_min_bytes;
        self.core = Some(core);
        self.extract_seq_header();
        Ok(true)
    }

    pub fn encode(&mut self, bgra_tex: &ID3D11Texture2D, force_idr: bool) -> Result<Option<EncodedFrame>, String> {
        let api = load_mf_api()?;
        if force_idr { self.force_keyframe(); }
        let sample = self.prepare_input_sample(api, bgra_tex)?;
        unsafe {
            let dur = 10_000_000i64 / (self.fps.max(1) as i64);
            let _ = sample.SetSampleTime(self.pts_100ns);
            let _ = sample.SetSampleDuration(dur);
            self.pts_100ns += dur;

            let evgen = self.core.as_ref().and_then(|c| c.event_gen.clone());
            if let Some(evgen) = evgen {
                self.drain_events_no_wait(api, &evgen)?;
                if self.need_input_credits == 0 {
                    for _ in 0..32 {
                        let et = evgen.GetEvent(MF_EVENT_FLAG_NONE).map_err(|e| e.to_string())?.GetType().unwrap_or(0);
                        if et == METransformNeedInput.0 as u32 { self.need_input_credits += 1; break; }
                        if et == METransformHaveOutput.0 as u32 {
                            if let Some(ef) = self.pull_output(api)? {
                                if self.pending_outputs.len() < 16 { self.pending_outputs.push_back(ef); }
                            }
                        }
                    }
                }
                if self.need_input_credits == 0 { return Ok(self.pending_outputs.pop_front()); }
                self.need_input_credits -= 1;
                let (mft, in_id) = { let c = self.core.as_ref().ok_or("Encoder not initialized")?; (c.mft.clone(), c.in_id) };
                mft.ProcessInput(in_id, &sample, 0).map_err(|e| format!("ProcessInput: {}", e))?;

                for _ in 0..32 {
                    let et = evgen.GetEvent(MF_EVENT_FLAG_NONE).map_err(|e| e.to_string())?.GetType().unwrap_or(0);
                    if et == METransformNeedInput.0 as u32 {
                        self.need_input_credits += 1;
                    } else if et == METransformHaveOutput.0 as u32 {
                        if let Some(ef) = self.pull_output(api)? { self.pending_outputs.push_back(ef); }
                        self.drain_events_no_wait(api, &evgen)?;
                        return Ok(self.pending_outputs.pop_front());
                    }
                }
                return Ok(self.pending_outputs.pop_front());
            }

            let (mft, in_id) = { let c = self.core.as_ref().ok_or("Encoder not initialized")?; (c.mft.clone(), c.in_id) };
            mft.ProcessInput(in_id, &sample, 0).map_err(|e| format!("ProcessInput: {}", e))?;
        }
        if let Some(ef) = self.pull_output(api)? { self.pending_outputs.push_back(ef); }
        Ok(self.pending_outputs.pop_front())
    }

    unsafe fn drain_events_no_wait(&mut self, api: &MfPlatApi, evgen: &IMFMediaEventGenerator) -> Result<(), String> {
        for _ in 0..64 {
            match evgen.GetEvent(MF_EVENT_FLAG_NO_WAIT) {
                Ok(ev) => {
                    let et = ev.GetType().unwrap_or(0);
                    if et == METransformNeedInput.0 as u32 {
                        self.need_input_credits += 1;
                    } else if et == METransformHaveOutput.0 as u32 {
                        if let Some(ef) = self.pull_output(api)? {
                            if self.pending_outputs.len() < 16 { self.pending_outputs.push_back(ef); }
                        }
                    }
                }
                Err(e) if e.code() == MF_E_NO_EVENTS_AVAILABLE => break,
                Err(e) => return Err(format!("GetEvent(NO_WAIT): {}", e)),
            }
        }
        Ok(())
    }

    fn refresh_out_stream_info(&mut self) {
        if let Some(ref mut core) = self.core {
            if let Ok(info) = unsafe { core.mft.GetOutputStreamInfo(core.out_id) } {
                self.out_min_bytes = info.cbSize.max(self.dst_w.saturating_mul(self.dst_h)).max(262_144);
                core.mft_allocates_out = (info.dwFlags & (MFT_OUTPUT_STREAM_PROVIDES_SAMPLES.0 as u32 | MFT_OUTPUT_STREAM_CAN_PROVIDE_SAMPLES.0 as u32)) != 0;
            }
        }
    }

    fn pull_output(&mut self, api: &MfPlatApi) -> Result<Option<EncodedFrame>, String> {
        let mut grown_once = false;
        unsafe {
            for _ in 0..8 {
                let (mft, out_id, mft_allocates) = {
                    let c = self.core.as_ref().ok_or("Encoder not initialized")?;
                    (c.mft.clone(), c.out_id, c.mft_allocates_out)
                };
                let out_sample = if mft_allocates { None } else {
                    let s = mf_out::<IMFSample>(api.create_sample)?;
                    let mut raw_b = null_mut();
                    (api.create_mem_buf)(self.out_min_bytes, &mut raw_b).ok().map_err(|e| e.to_string())?;
                    s.AddBuffer(&IMFMediaBuffer::from_raw(raw_b)).map_err(|e| e.to_string())?;
                    Some(s)
                };
                let mut odb = [MFT_OUTPUT_DATA_BUFFER { dwStreamID: out_id, pSample: ManuallyDrop::new(out_sample), dwStatus: 0, pEvents: ManuallyDrop::new(None) }];
                let mut status = 0u32;
                let res = mft.ProcessOutput(0, &mut odb, &mut status);
                let got_sample = ManuallyDrop::into_inner(std::ptr::read(&odb[0].pSample));
                let _ = ManuallyDrop::into_inner(std::ptr::read(&odb[0].pEvents));
                match res {
                    Ok(()) => {
                        let Some(sample) = got_sample else { return Ok(None); };
                        let clean = sample.GetUINT32(&MFSampleExtension_CleanPoint).unwrap_or(0) != 0;
                        let buf = sample.ConvertToContiguousBuffer().map_err(|e| e.to_string())?;
                        let (mut ptr, mut cur_len) = (null_mut(), 0u32);
                        buf.Lock(&mut ptr, None, Some(&mut cur_len)).map_err(|e| e.to_string())?;
                        let raw = std::slice::from_raw_parts(ptr, cur_len as usize).to_vec();
                        let _ = buf.Unlock();
                        let (data, is_idr) = normalize_annex_b(&raw, clean, &mut self.cached_sps, &mut self.cached_pps);
                        return Ok(Some(EncodedFrame { data, is_idr }));
                    }
                    Err(e) if e.code() == MF_E_TRANSFORM_NEED_MORE_INPUT => return Ok(None),
                    Err(e) if e.code() == MF_E_TRANSFORM_STREAM_CHANGE => {
                        if let Ok(mt) = mft.GetOutputAvailableType(out_id, 0) {
                            let _ = mft.SetOutputType(out_id, &mt, 0);
                            self.extract_seq_header();
                        }
                        self.refresh_out_stream_info();
                    }
                    Err(e) if e.code() == MF_E_BUFFERTOOSMALL && !grown_once => {
                        grown_once = true;
                        let prev = self.out_min_bytes;
                        self.refresh_out_stream_info();
                        if self.out_min_bytes <= prev { self.out_min_bytes = prev.saturating_mul(2).max(524_288); }
                    }
                    Err(e) => return Err(format!("ProcessOutput: {}", e)),
                }
            }
            Err("ProcessOutput: stream change limit".to_string())
        }
    }

    fn prepare_input_sample(&mut self, api: &MfPlatApi, bgra_tex: &ID3D11Texture2D) -> Result<IMFSample, String> {
        unsafe {
            let core = self.core.as_ref().ok_or("Encoder not initialized")?;
            let sample = mf_out::<IMFSample>(api.create_sample)?;
            let (w, h) = (self.dst_w as usize, self.dst_h as usize);
            if let Some(ref vp) = core.gpu_vp {
                gpu_vp_convert(vp, bgra_tex)?;
                if core.d3d11_aware {
                    let unk: IUnknown = vp.nv12_tex.cast().map_err(|e| e.to_string())?;
                    let mut raw_b = null_mut();
                    (api.create_dxgi_buf)(&ID3D11Texture2D::IID, unk.as_raw(), 0, false.into(), &mut raw_b).ok().map_err(|e| e.to_string())?;
                    sample.AddBuffer(&IMFMediaBuffer::from_raw(raw_b)).map_err(|e| e.to_string())?;
                    return Ok(sample);
                }
                let (nv12_res, stg_res): (ID3D11Resource, ID3D11Resource) = (vp.nv12_tex.cast().map_err(|e| e.to_string())?, vp.nv12_staging.cast().map_err(|e| e.to_string())?);
                self.context.CopyResource(&stg_res, &nv12_res);
                return self.copy_mapped_into_sample(api, &sample, &stg_res, true, w, h);
            }
            let stg = core.bgra_staging.as_ref().ok_or("Missing staging tex")?;
            let (src_res, stg_res): (ID3D11Resource, ID3D11Resource) = (bgra_tex.cast().map_err(|e| e.to_string())?, stg.cast().map_err(|e| e.to_string())?);
            self.context.CopyResource(&stg_res, &src_res);
            self.copy_mapped_into_sample(api, &sample, &stg_res, false, w, h)
        }
    }

    unsafe fn copy_mapped_into_sample(
        &self, api: &MfPlatApi, sample: &IMFSample, stg_res: &ID3D11Resource, is_nv12: bool, w: usize, h: usize,
    ) -> Result<IMFSample, String> {
        let mut mapped = D3D11_MAPPED_SUBRESOURCE::default();
        self.context.Map(stg_res, 0, D3D11_MAP_READ, 0, Some(&mut mapped)).map_err(|e| e.to_string())?;
        let _unmap = MappedGuard(&self.context, stg_res);
        let mut raw_b = null_mut();
        (api.create_mem_buf)((w * h * 3 / 2) as u32, &mut raw_b).ok().map_err(|e| e.to_string())?;
        let buf = IMFMediaBuffer::from_raw(raw_b);
        let mut dst: *mut u8 = null_mut();
        buf.Lock(&mut dst, None, None).map_err(|e| e.to_string())?;
        let (pitch, src) = (mapped.RowPitch as usize, mapped.pData as *const u8);
        if is_nv12 {
            for y in 0..(h + h / 2) { std::ptr::copy_nonoverlapping(src.add(y * pitch), dst.add(y * w), w); }
        } else {
            bgra_to_nv12_scale(std::slice::from_raw_parts(src, pitch * (self.src_h as usize)), self.src_w as usize, self.src_h as usize, pitch, std::slice::from_raw_parts_mut(dst, w * h * 3 / 2), w, h);
        }
        let _ = buf.Unlock();
        let _ = buf.SetCurrentLength((w * h * 3 / 2) as u32);
        drop(_unmap);
        sample.AddBuffer(&buf).map_err(|e| e.to_string())?;
        Ok(sample.clone())
    }

    fn extract_seq_header(&mut self) {
        let Some(ref core) = self.core else { return; };
        let (mut blob, mut len) = ([0u8; 512], 0u32);
        if let Ok(mt) = unsafe { core.mft.GetOutputCurrentType(core.out_id) } {
            if unsafe { mt.GetBlob(&MF_MT_MPEG_SEQUENCE_HEADER, &mut blob, Some(&mut len)) }.is_ok() {
                let (mut ds, mut dp) = (Vec::new(), Vec::new());
                let _ = normalize_annex_b(&blob[..len as usize], false, &mut ds, &mut dp);
                if !ds.is_empty() { self.cached_sps = ds; }
                if !dp.is_empty() { self.cached_pps = dp; }
            }
        }
    }

    fn build_core(
        device: &ID3D11Device, context: &ID3D11DeviceContext,
        sw: u32, sh: u32, dw: u32, dh: u32, fps: u32, kbps: u32, force_sw: bool,
    ) -> Result<(EncoderCore, u32), String> {
        let api = load_mf_api()?;
        let mut gpu_vp = create_gpu_vp(device, context, sw, sh, dw, dh).ok();
        let mut bgra_staging = if gpu_vp.is_none() {
            Some(create_staging_tex(device, DXGI_FORMAT_B8G8R8A8_UNORM, sw, sh).map_err(|e| e.to_string())?)
        } else { None };
        if !force_sw {
            let (luid, vendor) = adapter_info(device).map(|(l, v)| (Some(l), Some(v))).unwrap_or((None, None));
            for cand in enum_hw_mfts(api, luid, vendor) {
                if let Ok(mft) = unsafe { cand.activate.ActivateObject::<IMFTransform>() } {
                    let allow_d3d = cand.same_adapter && gpu_vp.is_some();
                    if let Ok((mut core, out_min)) = init_mft(api, device, mft, Some(cand.activate.clone()), "hw_mft", allow_d3d, dw, dh, fps, kbps) {
                        core.gpu_vp = gpu_vp.take();
                        core.bgra_staging = bgra_staging.take();
                        return Ok((core, out_min));
                    }
                    unsafe { let _ = cand.activate.ShutdownObject(); }
                }
            }
        }
        let sw_mft: IMFTransform = unsafe { CoCreateInstance(&CLSID_MSH264EncoderMFT, None, CLSCTX_INPROC_SERVER) }.map_err(|e| format!("Inbox SW MFT: {}", e))?;
        let (mut core, out_min) = init_mft(api, device, sw_mft, None, "sw_mft", false, dw, dh, fps, kbps)?;
        core.gpu_vp = gpu_vp.take();
        core.bgra_staging = bgra_staging.take();
        Ok((core, out_min))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::rd_encode_color::{parse_ven_id, VEN_MS_WARP};
    use std::ffi::c_void;
    use windows::Win32::Graphics::Direct3D::*;
    use windows::Win32::Graphics::Dxgi::Common::DXGI_SAMPLE_DESC;
    use windows::Win32::Graphics::Dxgi::{CreateDXGIFactory1, IDXGIAdapter, IDXGIFactory1};

    fn make_d3d(adapter: Option<&IDXGIAdapter>, drv: D3D_DRIVER_TYPE) -> (ID3D11Device, ID3D11DeviceContext) {
        let lvls = [D3D_FEATURE_LEVEL_11_1, D3D_FEATURE_LEVEL_11_0];
        let try_dev = |fl| unsafe {
            let (mut d, mut c) = (None, None);
            D3D11CreateDevice(adapter, drv, Default::default(), fl, Some(&lvls), D3D11_SDK_VERSION, Some(&mut d), None, Some(&mut c))
                .map(|()| (d.unwrap(), c.unwrap()))
        };
        let (d, c) = try_dev(D3D11_CREATE_DEVICE_BGRA_SUPPORT | D3D11_CREATE_DEVICE_VIDEO_SUPPORT)
            .or_else(|_| try_dev(D3D11_CREATE_DEVICE_BGRA_SUPPORT)).unwrap();
        if let Ok(mt) = d.cast::<ID3D11Multithread>() { unsafe { let _ = mt.SetMultithreadProtected(true); } }
        (d, c)
    }

    fn make_bgra_tex(dev: &ID3D11Device, w: u32, h: u32, fill: u8) -> ID3D11Texture2D {
        let px = vec![fill; (w * h * 4) as usize];
        let sub = D3D11_SUBRESOURCE_DATA { pSysMem: px.as_ptr() as *const c_void, SysMemPitch: w * 4, SysMemSlicePitch: 0 };
        let desc = D3D11_TEXTURE2D_DESC {
            Width: w, Height: h, MipLevels: 1, ArraySize: 1, Format: DXGI_FORMAT_B8G8R8A8_UNORM,
            SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 }, Usage: D3D11_USAGE_DEFAULT,
            BindFlags: (D3D11_BIND_SHADER_RESOURCE.0 | D3D11_BIND_RENDER_TARGET.0) as u32, CPUAccessFlags: 0, MiscFlags: 0,
        };
        let mut tex = None;
        unsafe { dev.CreateTexture2D(&desc, Some(&sub), Some(&mut tex)).unwrap(); }
        tex.unwrap()
    }

    fn assert_valid_annex_b_idr(data: &[u8]) {
        assert!(data.len() > 16 && data.starts_with(&[0, 0, 0, 1]));
        assert!(data.windows(4).any(|w| w[0..3] == [0, 0, 1] && (w[3] & 0x1F) == 5)
            || data.windows(5).any(|w| w[0..4] == [0, 0, 0, 1] && (w[4] & 0x1F) == 5));
    }

    #[test]
    fn test_annex_b_sps_pps_cache_and_ven_parse() {
        let (mut sps, mut pps) = (Vec::new(), Vec::new());
        let pkt1 = [0, 0, 1, 0x67, 0x42, 0x00, 0x1E, 0, 0, 1, 0x68, 0xCE, 0x38, 0x80, 0, 0, 1, 0x65, 0x88, 0x84];
        let (out1, idr1) = normalize_annex_b(&pkt1, false, &mut sps, &mut pps);
        assert!(idr1 && out1.starts_with(&[0, 0, 0, 1, 0x67]));
        let (out2, idr2) = normalize_annex_b(&[0, 0, 0, 1, 0x65, 0xAA, 0xBB], false, &mut sps, &mut pps);
        assert!(idr2 && out2 == vec![0, 0, 0, 1, 0x67, 0x42, 0x00, 0x1E, 0, 0, 0, 1, 0x68, 0xCE, 0x38, 0x80, 0, 0, 0, 1, 0x65, 0xAA, 0xBB]);
        assert_eq!((parse_ven_id("VEN_1002"), parse_ven_id("ven_10de"), parse_ven_id("VEN_1414")), (Some(0x1002), Some(0x10DE), Some(0x1414)));
        assert_eq!(parse_ven_id("PCI\\VEN_8086&DEV_0001"), Some(0x8086));
    }

    #[test]
    fn test_video_encoder_portrait_landscape_and_reconfigure() {
        let (dev, ctx) = make_d3d(None, D3D_DRIVER_TYPE_HARDWARE);
        let tex_p = make_bgra_tex(&dev, 864, 1920, 0x40);
        let mut enc = VideoEncoder::new(dev.clone(), ctx.clone(), 864, 1920, 864, 1920, 60, 8000).unwrap();
        let ef0 = enc.encode(&tex_p, true).unwrap().expect("portrait frame 0");
        assert!(ef0.is_idr); assert_valid_annex_b_idr(&ef0.data);
        for i in 1..6u8 { let _ = enc.encode(&make_bgra_tex(&dev, 864, 1920, 0x40 + i * 16), false).unwrap(); }
        assert!(!enc.reconfigure(864, 1920, 864, 1920, 30, 4000).unwrap());
        let _ = enc.encode(&tex_p, false).unwrap();
        assert!(enc.reconfigure(1920, 1080, 1920, 1080, 60, 10000).unwrap());
        let ef_l = enc.encode(&make_bgra_tex(&dev, 1920, 1080, 0x80), true).unwrap().expect("landscape frame 0");
        assert!(ef_l.is_idr); assert_valid_annex_b_idr(&ef_l.data);
    }

    #[test]
    fn test_sw_mft_warp_and_all_adapters() {
        let (dev, ctx) = make_d3d(None, D3D_DRIVER_TYPE_HARDWARE);
        unsafe { let _ = CoInitializeEx(None, COINIT_MULTITHREADED); }
        let (core, out_min) = VideoEncoder::build_core(&dev, &ctx, 864, 1920, 864, 1920, 60, 6000, true).unwrap();
        assert!(out_min >= 3_110_400);
        let mut sw = VideoEncoder {
            device: dev.clone(), context: ctx.clone(), src_w: 864, src_h: 1920, dst_w: 864, dst_h: 1920,
            fps: 60, bitrate_kbps: 6000, out_min_bytes: out_min, need_input_credits: 0, core: Some(core),
            cached_sps: Vec::new(), cached_pps: Vec::new(), pts_100ns: 0, pending_outputs: VecDeque::new(),
        };
        sw.extract_seq_header();
        let ef = sw.encode(&make_bgra_tex(&dev, 864, 1920, 0x55), true).unwrap().expect("sw frame 0");
        assert!(ef.is_idr); assert_valid_annex_b_idr(&ef.data);

        let factory = unsafe { CreateDXGIFactory1::<IDXGIFactory1>().unwrap() };
        let mut idx = 0u32;
        while let Ok(ad) = unsafe { factory.EnumAdapters1(idx) } {
            idx += 1;
            if unsafe { ad.GetDesc1().unwrap() }.VendorId == VEN_MS_WARP { continue; }
            let ad_base: IDXGIAdapter = ad.cast().unwrap();
            let (d, c) = make_d3d(Some(&ad_base), D3D_DRIVER_TYPE_UNKNOWN);
            let mut e = VideoEncoder::new(d.clone(), c, 864, 1920, 864, 1920, 60, 8000).unwrap();
            let f0 = e.encode(&make_bgra_tex(&d, 864, 1920, 0x30), true).unwrap().expect("adapter frame 0");
            assert!(f0.is_idr); assert_valid_annex_b_idr(&f0.data);
            for k in 1..4u8 { let _ = e.encode(&make_bgra_tex(&d, 864, 1920, 0x30 + k * 15), false).unwrap(); }
            assert!(e.reconfigure(1920, 1080, 1920, 1080, 60, 10000).unwrap());
            let f1 = e.encode(&make_bgra_tex(&d, 1920, 1080, 0x70), true).unwrap().expect("adapter landscape");
            assert!(f1.is_idr); assert_valid_annex_b_idr(&f1.data);
        }

        let (wd, wc) = make_d3d(None, D3D_DRIVER_TYPE_WARP);
        let mut wenc = VideoEncoder::new(wd.clone(), wc, 640, 480, 640, 480, 30, 2000).unwrap();
        assert!(!wenc.core.as_ref().unwrap().d3d11_aware);
        let wf = wenc.encode(&make_bgra_tex(&wd, 640, 480, 0x22), true).unwrap().expect("WARP frame 0");
        assert!(wf.is_idr); assert_valid_annex_b_idr(&wf.data);

        let (mut cpu_core, cpu_min) = VideoEncoder::build_core(&dev, &ctx, 1920, 1080, 1280, 720, 60, 5000, false).unwrap();
        cpu_core.d3d11_aware = false; cpu_core.gpu_vp = None;
        cpu_core.bgra_staging = Some(create_staging_tex(&dev, DXGI_FORMAT_B8G8R8A8_UNORM, 1920, 1080).unwrap());
        let mut cpu_enc = VideoEncoder {
            device: dev.clone(), context: ctx.clone(), src_w: 1920, src_h: 1080, dst_w: 1280, dst_h: 720,
            fps: 60, bitrate_kbps: 5000, out_min_bytes: cpu_min, need_input_credits: 0, core: Some(cpu_core),
            cached_sps: Vec::new(), cached_pps: Vec::new(), pts_100ns: 0, pending_outputs: VecDeque::new(),
        };
        let cf = cpu_enc.encode(&make_bgra_tex(&dev, 1920, 1080, 0x99), true).unwrap().expect("cpu scale frame 0");
        assert!(cf.is_idr); assert_valid_annex_b_idr(&cf.data);
    }
}
