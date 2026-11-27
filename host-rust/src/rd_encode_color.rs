use std::ffi::{c_void, CStr};
use std::mem::{zeroed, ManuallyDrop};
use std::ptr::null_mut;
use std::sync::OnceLock;
use windows::core::{Interface, IUnknown, BOOL, GUID, HRESULT, PCSTR, PCWSTR};
use windows::Win32::Foundation::{HMODULE, RECT, VARIANT_FALSE, VARIANT_TRUE};
use windows::Win32::Graphics::Direct3D11::*;
use windows::Win32::Graphics::Dxgi::Common::{DXGI_FORMAT, DXGI_FORMAT_NV12, DXGI_RATIONAL, DXGI_SAMPLE_DESC};
use windows::Win32::Graphics::Dxgi::IDXGIDevice;
use windows::Win32::Media::MediaFoundation::*;
use windows::Win32::System::Com::{CoInitializeEx, CoTaskMemFree, COINIT_MULTITHREADED};
use windows::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};
use windows::Win32::System::Variant::{VARIANT, VARIANT_0, VARIANT_0_0, VARIANT_0_0_0, VT_BOOL, VT_UI4, VT_UI8};

pub const VEN_MS_WARP: u32 = 0x1414;

pub struct GpuVp {
    pub vdev: ID3D11VideoDevice,
    pub vctx: ID3D11VideoContext,
    pub vp_enum: ID3D11VideoProcessorEnumerator,
    pub vp: ID3D11VideoProcessor,
    pub nv12_tex: ID3D11Texture2D,
    pub out_view: ID3D11VideoProcessorOutputView,
    pub nv12_staging: ID3D11Texture2D,
}

pub fn create_gpu_vp(
    device: &ID3D11Device, context: &ID3D11DeviceContext, sw: u32, sh: u32, dw: u32, dh: u32,
) -> windows::core::Result<GpuVp> {
    unsafe {
        let (vdev, vctx) = (device.cast::<ID3D11VideoDevice>()?, context.cast::<ID3D11VideoContext>()?);
        let r = DXGI_RATIONAL { Numerator: 60, Denominator: 1 };
        let mut cdesc = D3D11_VIDEO_PROCESSOR_CONTENT_DESC {
            InputFrameFormat: D3D11_VIDEO_FRAME_FORMAT_PROGRESSIVE,
            InputFrameRate: r, InputWidth: sw, InputHeight: sh,
            OutputFrameRate: r, OutputWidth: dw, OutputHeight: dh,
            Usage: D3D11_VIDEO_USAGE_OPTIMAL_QUALITY,
        };
        let vp_enum = match vdev.CreateVideoProcessorEnumerator(&cdesc) {
            Ok(e) => e,
            Err(_) => {
                cdesc.Usage = D3D11_VIDEO_USAGE_PLAYBACK_NORMAL;
                vdev.CreateVideoProcessorEnumerator(&cdesc)?
            }
        };
        let vp = vdev.CreateVideoProcessor(&vp_enum, 0)?;
        // Input: full-range RGB (Nominal_Range=2 [0..255]); Output: BT.709 studio YCbCr (16..235).
        let in_cs = D3D11_VIDEO_PROCESSOR_COLOR_SPACE { _bitfield: 2 << 4 };
        let out_cs = D3D11_VIDEO_PROCESSOR_COLOR_SPACE { _bitfield: (1 << 2) | (1 << 4) };
        vctx.VideoProcessorSetStreamColorSpace(&vp, 0, &in_cs);
        vctx.VideoProcessorSetOutputColorSpace(&vp, &out_cs);
        vctx.VideoProcessorSetStreamAutoProcessingMode(&vp, 0, false);

        if sw == dw && sh == dh {
            vctx.VideoProcessorSetStreamSourceRect(&vp, 0, false, None);
            vctx.VideoProcessorSetStreamDestRect(&vp, 0, false, None);
            vctx.VideoProcessorSetOutputTargetRect(&vp, false, None);
        } else {
            let src_rc = RECT { left: 0, top: 0, right: sw as i32, bottom: sh as i32 };
            let dst_rc = RECT { left: 0, top: 0, right: dw as i32, bottom: dh as i32 };
            vctx.VideoProcessorSetStreamSourceRect(&vp, 0, true, Some(&src_rc));
            vctx.VideoProcessorSetStreamDestRect(&vp, 0, true, Some(&dst_rc));
            vctx.VideoProcessorSetOutputTargetRect(&vp, true, Some(&dst_rc));
        }

        let tdesc = D3D11_TEXTURE2D_DESC {
            Width: dw, Height: dh, MipLevels: 1, ArraySize: 1, Format: DXGI_FORMAT_NV12,
            SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 }, Usage: D3D11_USAGE_DEFAULT,
            BindFlags: D3D11_BIND_RENDER_TARGET.0 as u32, CPUAccessFlags: 0, MiscFlags: 0,
        };
        let mut nv12_tex = None;
        device.CreateTexture2D(&tdesc, None, Some(&mut nv12_tex))?;
        let nv12_tex = nv12_tex.unwrap();
        let ov = D3D11_VIDEO_PROCESSOR_OUTPUT_VIEW_DESC { ViewDimension: D3D11_VPOV_DIMENSION_TEXTURE2D, Anonymous: zeroed() };
        let mut out_view = None;
        vdev.CreateVideoProcessorOutputView(&nv12_tex.cast::<ID3D11Resource>()?, &vp_enum, &ov, Some(&mut out_view))?;
        let nv12_staging = create_staging_tex(device, DXGI_FORMAT_NV12, dw, dh)?;
        Ok(GpuVp { vdev, vctx, vp_enum, vp, nv12_tex, out_view: out_view.unwrap(), nv12_staging })
    }
}

pub unsafe fn gpu_vp_convert(vp: &GpuVp, bgra_tex: &ID3D11Texture2D) -> Result<(), String> {
    let iv_desc = D3D11_VIDEO_PROCESSOR_INPUT_VIEW_DESC { FourCC: 0, ViewDimension: D3D11_VPIV_DIMENSION_TEXTURE2D, Anonymous: zeroed() };
    let mut in_view: Option<ID3D11VideoProcessorInputView> = None;
    let bgra_res: ID3D11Resource = bgra_tex.cast().map_err(|e| e.to_string())?;
    vp.vdev.CreateVideoProcessorInputView(&bgra_res, &vp.vp_enum, &iv_desc, Some(&mut in_view)).map_err(|e| e.to_string())?;
    let stream = [D3D11_VIDEO_PROCESSOR_STREAM { Enable: true.into(), pInputSurface: ManuallyDrop::new(in_view), ..zeroed() }];
    let blt_res = vp.vctx.VideoProcessorBlt(&vp.vp, &vp.out_view, 0, &stream);
    let _ = ManuallyDrop::into_inner(std::ptr::read(&stream[0].pInputSurface));
    blt_res.map_err(|e| format!("VideoProcessorBlt: {}", e))
}

pub fn create_staging_tex(device: &ID3D11Device, fmt: DXGI_FORMAT, w: u32, h: u32) -> windows::core::Result<ID3D11Texture2D> {
    let desc = D3D11_TEXTURE2D_DESC {
        Width: w, Height: h, MipLevels: 1, ArraySize: 1, Format: fmt,
        SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 }, Usage: D3D11_USAGE_STAGING,
        BindFlags: 0, CPUAccessFlags: D3D11_CPU_ACCESS_READ.0 as u32, MiscFlags: 0,
    };
    let mut tex = None;
    unsafe { device.CreateTexture2D(&desc, None, Some(&mut tex))?; }
    Ok(tex.unwrap())
}

#[inline]
fn bt709_y(r: i32, g: i32, b: i32) -> u8 {
    (((187 * r + 629 * g + 63 * b + 512) >> 10) + 16).clamp(16, 235) as u8
}

#[inline]
fn bt709_uv(r: i32, g: i32, b: i32) -> (u8, u8) {
    let u = (((-103 * r - 347 * g + 450 * b + 512) >> 10) + 128).clamp(16, 240) as u8;
    let v = (((450 * r - 409 * g - 41 * b + 512) >> 10) + 128).clamp(16, 240) as u8;
    (u, v)
}

#[inline]
fn sample_bilinear_bgra(src: &[u8], spitch: usize, sw: usize, sh: usize, sx_fp: i32, sy_fp: i32) -> (i32, i32, i32) {
    let (cx, cy) = (sx_fp.clamp(0, ((sw - 1) as i32) << 16), sy_fp.clamp(0, ((sh - 1) as i32) << 16));
    let (x0, y0) = ((cx >> 16) as usize, (cy >> 16) as usize);
    let (x1, y1) = ((x0 + 1).min(sw - 1), (y0 + 1).min(sh - 1));
    let (fx, fy) = ((cx & 0xFFFF) >> 8, (cy & 0xFFFF) >> 8);
    let (ix, iy) = (256 - fx, 256 - fy);
    let (row0, row1) = (&src[y0 * spitch..], &src[y1 * spitch..]);
    let (i00, i10, i01, i11) = (x0 * 4, x1 * 4, x0 * 4, x1 * 4);
    let interp = |c: usize| -> i32 {
        let top = row0[i00 + c] as i32 * ix + row0[i10 + c] as i32 * fx;
        let bot = row1[i01 + c] as i32 * ix + row1[i11 + c] as i32 * fx;
        (top * iy + bot * fy + 32768) >> 16
    };
    (interp(2), interp(1), interp(0))
}

pub fn bgra_to_nv12_scale(src: &[u8], sw: usize, sh: usize, spitch: usize, dst: &mut [u8], dw: usize, dh: usize) {
    if sw == 0 || sh == 0 || dw == 0 || dh == 0 { return; }
    let (y_plane, uv_plane) = dst.split_at_mut(dw * dh);
    if sw == dw && sh == dh {
        for y in 0..dh {
            let (row, next_row) = (&src[y * spitch..], &src[(y + 1).min(sh - 1) * spitch..]);
            for x in 0..dw {
                let i = x * 4;
                let (b, g, r) = (row[i] as i32, row[i + 1] as i32, row[i + 2] as i32);
                y_plane[y * dw + x] = bt709_y(r, g, b);
                if (y & 1) == 0 && (x & 1) == 0 {
                    let i1 = (x + 1).min(sw - 1) * 4;
                    let ar = (r + row[i1 + 2] as i32 + next_row[i + 2] as i32 + next_row[i1 + 2] as i32 + 2) >> 2;
                    let ag = (g + row[i1 + 1] as i32 + next_row[i + 1] as i32 + next_row[i1 + 1] as i32 + 2) >> 2;
                    let ab = (b + row[i1] as i32 + next_row[i] as i32 + next_row[i1] as i32 + 2) >> 2;
                    let (u, v) = bt709_uv(ar, ag, ab);
                    let ui = (y / 2) * dw + x;
                    uv_plane[ui] = u;
                    uv_plane[ui + 1] = v;
                }
            }
        }
        return;
    }
    for y in 0..dh {
        let sy_fp = ((((2 * y + 1) * sh) as i64) << 15) / (dh as i64) - 32768;
        let sy_uv_fp = ((((y + 1) * sh) as i64) << 16) / (dh as i64) - 32768;
        for x in 0..dw {
            let sx_fp = ((((2 * x + 1) * sw) as i64) << 15) / (dw as i64) - 32768;
            let (r, g, b) = sample_bilinear_bgra(src, spitch, sw, sh, sx_fp as i32, sy_fp as i32);
            y_plane[y * dw + x] = bt709_y(r, g, b);
            if (y & 1) == 0 && (x & 1) == 0 {
                let sx_uv_fp = ((((x + 1) * sw) as i64) << 16) / (dw as i64) - 32768;
                let (cr, cg, cb) = sample_bilinear_bgra(src, spitch, sw, sh, sx_uv_fp as i32, sy_uv_fp as i32);
                let (u, v) = bt709_uv(cr, cg, cb);
                let ui = (y / 2) * dw + x;
                uv_plane[ui] = u;
                uv_plane[ui + 1] = v;
            }
        }
    }
}

pub type FnStartup = unsafe extern "system" fn(u32, u32) -> HRESULT;
pub type FnEnumEx = unsafe extern "system" fn(
    GUID, u32, *const MFT_REGISTER_TYPE_INFO, *const MFT_REGISTER_TYPE_INFO, *mut *mut *mut c_void, *mut u32,
) -> HRESULT;
pub type FnCreateOut = unsafe extern "system" fn(*mut *mut c_void) -> HRESULT;
pub type FnCreateMemBuf = unsafe extern "system" fn(u32, *mut *mut c_void) -> HRESULT;
pub type FnCreateDxgiBuf = unsafe extern "system" fn(*const GUID, *mut c_void, u32, BOOL, *mut *mut c_void) -> HRESULT;
pub type FnCreateDxgiMgr = unsafe extern "system" fn(*mut u32, *mut *mut c_void) -> HRESULT;

pub struct MfPlatApi {
    _lib: HMODULE,
    pub startup: FnStartup,
    pub enum_ex: FnEnumEx,
    pub create_media_type: FnCreateOut,
    pub create_sample: FnCreateOut,
    pub create_mem_buf: FnCreateMemBuf,
    pub create_dxgi_buf: FnCreateDxgiBuf,
    pub create_dxgi_mgr: FnCreateDxgiMgr,
}
unsafe impl Send for MfPlatApi {}
unsafe impl Sync for MfPlatApi {}
static MF_API: OnceLock<Result<MfPlatApi, String>> = OnceLock::new();

pub fn load_mf_api() -> Result<&'static MfPlatApi, String> {
    MF_API.get_or_init(|| unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        let w: Vec<u16> = "mfplat.dll\0".encode_utf16().collect();
        let lib = LoadLibraryW(PCWSTR(w.as_ptr())).map_err(|e| format!("mfplat.dll unavailable: {}", e))?;
        macro_rules! sym {
            ($name:expr, $ty:ty) => {{
                let p = GetProcAddress(lib, PCSTR(CStr::from_bytes_with_nul_unchecked($name).as_ptr() as *const u8))
                    .ok_or_else(|| "Missing MF symbol".to_string())?;
                std::mem::transmute::<_, $ty>(p)
            }};
        }
        let api = MfPlatApi {
            _lib: lib, startup: sym!(b"MFStartup\0", FnStartup), enum_ex: sym!(b"MFTEnumEx\0", FnEnumEx),
            create_media_type: sym!(b"MFCreateMediaType\0", FnCreateOut), create_sample: sym!(b"MFCreateSample\0", FnCreateOut),
            create_mem_buf: sym!(b"MFCreateMemoryBuffer\0", FnCreateMemBuf),
            create_dxgi_buf: sym!(b"MFCreateDXGISurfaceBuffer\0", FnCreateDxgiBuf),
            create_dxgi_mgr: sym!(b"MFCreateDXGIDeviceManager\0", FnCreateDxgiMgr),
        };
        (api.startup)(MF_VERSION, MFSTARTUP_NOSOCKET).ok().map_err(|e| format!("MFStartup: {}", e))?;
        Ok(api)
    }).as_ref().map_err(Clone::clone)
}

pub unsafe fn mf_out<T: Interface>(f: FnCreateOut) -> Result<T, String> {
    let mut r = null_mut();
    f(&mut r).ok().map_err(|e| format!("MF create: {}", e))?;
    Ok(T::from_raw(r))
}

pub unsafe fn make_video_type(
    api: &MfPlatApi, subtype: GUID, w: u32, h: u32, fps: u32, kbps: u32, profile: Option<u32>, color_tags: bool,
) -> Result<IMFMediaType, String> {
    let mt = mf_out::<IMFMediaType>(api.create_media_type)?;
    mt.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video).map_err(|e| e.to_string())?;
    mt.SetGUID(&MF_MT_SUBTYPE, &subtype).map_err(|e| e.to_string())?;
    mt.SetUINT64(&MF_MT_FRAME_SIZE, ((w as u64) << 32) | (h as u64)).map_err(|e| e.to_string())?;
    mt.SetUINT64(&MF_MT_FRAME_RATE, ((fps.max(1) as u64) << 32) | 1).map_err(|e| e.to_string())?;
    mt.SetUINT32(&MF_MT_INTERLACE_MODE, MFVideoInterlace_Progressive.0 as u32).map_err(|e| e.to_string())?;
    mt.SetUINT64(&MF_MT_PIXEL_ASPECT_RATIO, (1u64 << 32) | 1).map_err(|e| e.to_string())?;
    if color_tags {
        let _ = mt.SetUINT32(&MF_MT_YUV_MATRIX, MFVideoTransferMatrix_BT709.0 as u32);
        let _ = mt.SetUINT32(&MF_MT_VIDEO_NOMINAL_RANGE, MFNominalRange_16_235.0 as u32);
        let _ = mt.SetUINT32(&MF_MT_VIDEO_PRIMARIES, MFVideoPrimaries_BT709.0 as u32);
        let _ = mt.SetUINT32(&MF_MT_TRANSFER_FUNCTION, MFVideoTransFunc_709.0 as u32);
    }
    if kbps > 0 { mt.SetUINT32(&MF_MT_AVG_BITRATE, kbps * 1000).map_err(|e| e.to_string())?; }
    if let Some(p) = profile { let _ = mt.SetUINT32(&MF_MT_MPEG2_PROFILE, p); }
    Ok(mt)
}

unsafe fn set_codec_var(api: &ICodecAPI, key: &GUID, vt: windows::Win32::System::Variant::VARENUM, anon: VARIANT_0_0_0) -> windows::core::Result<()> {
    let v = VARIANT { Anonymous: VARIANT_0 { Anonymous: ManuallyDrop::new(VARIANT_0_0 { vt, wReserved1: 0, wReserved2: 0, wReserved3: 0, Anonymous: anon }) } };
    api.SetValue(key, &v)
}
pub unsafe fn set_codec_u32(api: &ICodecAPI, key: &GUID, ul_val: u32) -> windows::core::Result<()> { set_codec_var(api, key, VT_UI4, VARIANT_0_0_0 { ulVal: ul_val }) }
pub unsafe fn set_codec_u64(api: &ICodecAPI, key: &GUID, ull_val: u64) -> windows::core::Result<()> { set_codec_var(api, key, VT_UI8, VARIANT_0_0_0 { ullVal: ull_val }) }
pub unsafe fn set_codec_bool(api: &ICodecAPI, key: &GUID, val: bool) -> windows::core::Result<()> {
    set_codec_var(api, key, VT_BOOL, VARIANT_0_0_0 { boolVal: if val { VARIANT_TRUE } else { VARIANT_FALSE } })
}

pub unsafe fn apply_codec_quality(capi: &ICodecAPI, kind: &str, kbps: u32, cabac: bool) {
    let qvs = if kind == "sw_mft" { 60 } else { 75 };
    let _ = set_codec_u32(capi, &CODECAPI_AVEncCommonQualityVsSpeed, qvs);
    let _ = set_codec_u32(capi, &CODECAPI_AVEncCommonMeanBitRate, kbps.saturating_mul(1000));
    let _ = set_codec_u32(capi, &CODECAPI_AVEncCommonMaxBitRate, kbps.saturating_mul(1750));
    let _ = set_codec_bool(capi, &CODECAPI_AVEncH264CABACEnable, cabac);
}

pub struct HwMftCandidate { pub activate: IMFActivate, pub same_adapter: bool, pub priority: u8 }

pub fn adapter_info(device: &ID3D11Device) -> Option<(u64, u32)> {
    unsafe {
        let d = device.cast::<IDXGIDevice>().ok()?.GetAdapter().ok()?.GetDesc().ok()?;
        Some((((d.AdapterLuid.HighPart as u32 as u64) << 32) | (d.AdapterLuid.LowPart as u64), d.VendorId))
    }
}

pub fn parse_ven_id(s: &str) -> Option<u32> {
    let up = s.trim().to_ascii_uppercase();
    let idx = up.find("VEN_")?;
    let hex: String = up[idx + 4..].chars().take_while(|c| c.is_ascii_hexdigit()).collect();
    if hex.is_empty() { None } else { u32::from_str_radix(&hex, 16).ok() }
}

fn attr_string(attrs: &IMFAttributes, key: &GUID) -> Option<String> {
    let (mut buf, mut len) = ([0u16; 128], 0u32);
    unsafe { attrs.GetString(key, &mut buf, Some(&mut len)) }.ok()?;
    let end = buf.iter().position(|&c| c == 0).unwrap_or((len as usize).min(buf.len()));
    Some(String::from_utf16_lossy(&buf[..end]))
}

pub fn enum_hw_mfts(api: &MfPlatApi, target_luid: Option<u64>, target_vendor: Option<u32>) -> Vec<HwMftCandidate> {
    let mut out = Vec::new();
    unsafe {
        let in_t = MFT_REGISTER_TYPE_INFO { guidMajorType: MFMediaType_Video, guidSubtype: MFVideoFormat_NV12 };
        let out_t = MFT_REGISTER_TYPE_INFO { guidMajorType: MFMediaType_Video, guidSubtype: MFVideoFormat_H264 };
        let (mut ptrs, mut count) = (null_mut(), 0u32);
        let flags = (MFT_ENUM_FLAG_HARDWARE.0 | MFT_ENUM_FLAG_ASYNCMFT.0 | MFT_ENUM_FLAG_SORTANDFILTER.0) as u32;
        if (api.enum_ex)(MFT_CATEGORY_VIDEO_ENCODER, flags, &in_t, &out_t, &mut ptrs, &mut count).is_ok() && !ptrs.is_null() {
            for i in 0..count as usize {
                if !(*ptrs.add(i)).is_null() {
                    let act = IMFActivate::from_raw(*ptrs.add(i));
                    let attrs = act.cast::<IMFAttributes>().ok();
                    let ven_id = attrs.as_ref().and_then(|a| attr_string(a, &MFT_ENUM_HARDWARE_VENDOR_ID_Attribute)).and_then(|s| parse_ven_id(&s));
                    if ven_id == Some(VEN_MS_WARP) { continue; }
                    let luid_attr = attrs.as_ref().and_then(|a| a.GetUINT64(&MFT_ENUM_ADAPTER_LUID).ok());
                    let luid_match = target_luid.is_some() && luid_attr == target_luid;
                    let luid_mismatch = target_luid.is_some() && luid_attr.is_some() && luid_attr != target_luid;
                    let vendor_match = !luid_mismatch && target_vendor.is_some() && ven_id == target_vendor;
                    let priority = if luid_match { 0u8 } else if vendor_match { 1u8 } else { 2u8 };
                    out.push(HwMftCandidate { activate: act, same_adapter: luid_match || vendor_match, priority });
                }
            }
            CoTaskMemFree(Some(ptrs as *const c_void));
            out.sort_by_key(|c| c.priority);
        }
    }
    out
}

pub(crate) struct EncoderCore {
    pub encoder_kind: &'static str,
    pub codec_api: Option<ICodecAPI>,
    pub event_gen: Option<IMFMediaEventGenerator>,
    pub mft: IMFTransform,
    pub _dxgi_mgr: Option<IMFDXGIDeviceManager>,
    pub activate: Option<IMFActivate>,
    pub in_id: u32,
    pub out_id: u32,
    pub d3d11_aware: bool,
    pub mft_allocates_out: bool,
    pub gpu_vp: Option<GpuVp>,
    pub bgra_staging: Option<ID3D11Texture2D>,
}

impl Drop for EncoderCore {
    fn drop(&mut self) {
        unsafe {
            let _ = self.mft.ProcessMessage(MFT_MESSAGE_NOTIFY_END_OF_STREAM, 0);
            let _ = self.mft.ProcessMessage(MFT_MESSAGE_COMMAND_FLUSH, 0);
            if let Ok(sh) = self.mft.cast::<IMFShutdown>() { let _ = sh.Shutdown(); }
            if let Some(ref act) = self.activate { let _ = act.ShutdownObject(); }
        }
    }
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn init_mft(
    api: &MfPlatApi, device: &ID3D11Device, mft: IMFTransform, activate: Option<IMFActivate>,
    kind: &'static str, allow_d3d_mgr: bool, dw: u32, dh: u32, fps: u32, kbps: u32,
) -> Result<(EncoderCore, u32), String> {
    unsafe {
        let attrs = mft.GetAttributes().ok();
        let is_async = attrs.as_ref().and_then(|a| a.GetUINT32(&MF_TRANSFORM_ASYNC).ok()).unwrap_or(0) != 0;
        if is_async { if let Some(ref a) = attrs { a.SetUINT32(&MF_TRANSFORM_ASYNC_UNLOCK, 1).map_err(|e| e.to_string())?; } }
        if let Some(ref a) = attrs { let _ = a.SetUINT32(&MF_LOW_LATENCY, 1); }
        let (mut in_ids, mut out_ids) = ([0u32; 1], [0u32; 1]);
        let (in_id, out_id) = if mft.GetStreamIDs(&mut in_ids, &mut out_ids).is_ok() { (in_ids[0], out_ids[0]) } else { (0, 0) };
        let (mut d3d11_aware, mut dxgi_mgr) = (false, None);
        if kind == "hw_mft" && allow_d3d_mgr && attrs.as_ref().and_then(|a| a.GetUINT32(&MF_SA_D3D11_AWARE).ok()).unwrap_or(0) != 0 {
            let (mut token, mut raw_m) = (0u32, null_mut());
            if (api.create_dxgi_mgr)(&mut token, &mut raw_m).is_ok() {
                let mgr = IMFDXGIDeviceManager::from_raw(raw_m);
                if let Ok(unk) = device.cast::<IUnknown>() {
                    if mgr.ResetDevice(&unk, token).is_ok() && mft.ProcessMessage(MFT_MESSAGE_SET_D3D_MANAGER, mgr.as_raw() as usize).is_ok() {
                        d3d11_aware = true; dxgi_mgr = Some(mgr);
                    }
                }
            }
        }
        let codec_api = mft.cast::<ICodecAPI>().ok();
        if let Some(ref capi) = codec_api {
            let _ = set_codec_bool(capi, &CODECAPI_AVLowLatencyMode, true).or_else(|_| set_codec_u32(capi, &CODECAPI_AVLowLatencyMode, 1));
            let _ = set_codec_bool(capi, &CODECAPI_AVEncCommonLowLatency, true);
            let _ = set_codec_u32(capi, &CODECAPI_AVEncMPVDefaultBPictureCount, 0);
            let _ = set_codec_u32(capi, &CODECAPI_AVEncMPVGOPSize, 300);
            let rc_list = if kind == "sw_mft" {
                [eAVEncCommonRateControlMode_LowDelayVBR.0 as u32, eAVEncCommonRateControlMode_PeakConstrainedVBR.0 as u32, eAVEncCommonRateControlMode_CBR.0 as u32]
            } else {
                [eAVEncCommonRateControlMode_PeakConstrainedVBR.0 as u32, eAVEncCommonRateControlMode_LowDelayVBR.0 as u32, eAVEncCommonRateControlMode_CBR.0 as u32]
            };
            for rc in rc_list { if set_codec_u32(capi, &CODECAPI_AVEncCommonRateControlMode, rc).is_ok() { break; } }
            apply_codec_quality(capi, kind, kbps, true);
        }
        let profiles = [eAVEncH264VProfile_High.0 as u32, eAVEncH264VProfile_Main.0 as u32, eAVEncH264VProfile_Base.0 as u32];
        let mut chosen_prof = None;
        for color_tags in [true, false] {
            for prof in profiles {
                let out_m = make_video_type(api, MFVideoFormat_H264, dw, dh, fps, kbps, Some(prof), color_tags)?;
                if mft.SetOutputType(out_id, &out_m, 0).is_ok() { chosen_prof = Some(prof); break; }
            }
            if chosen_prof.is_some() { break; }
        }
        let chosen_prof = chosen_prof.ok_or_else(|| "SetOutputType failed".to_string())?;
        let in_nv12 = make_video_type(api, MFVideoFormat_NV12, dw, dh, fps, 0, None, true)?;
        if mft.SetInputType(in_id, &in_nv12, 0).is_err() {
            let in_plain = make_video_type(api, MFVideoFormat_NV12, dw, dh, fps, 0, None, false)?;
            mft.SetInputType(in_id, &in_plain, 0).map_err(|e| format!("SetInputType: {}", e))?;
        }
        if let Some(ref capi) = codec_api {
            apply_codec_quality(capi, kind, kbps, chosen_prof != eAVEncH264VProfile_Base.0 as u32);
        }
        let out_info = mft.GetOutputStreamInfo(out_id).map_err(|e| e.to_string())?;
        let out_min_bytes = out_info.cbSize.max(dw.saturating_mul(dh)).max(262_144);
        let mft_allocates_out = (out_info.dwFlags & (MFT_OUTPUT_STREAM_PROVIDES_SAMPLES.0 as u32 | MFT_OUTPUT_STREAM_CAN_PROVIDE_SAMPLES.0 as u32)) != 0;
        let event_gen = if is_async { Some(mft.cast::<IMFMediaEventGenerator>().map_err(|e| e.to_string())?) } else { None };
        mft.ProcessMessage(MFT_MESSAGE_NOTIFY_BEGIN_STREAMING, 0).map_err(|e| e.to_string())?;
        mft.ProcessMessage(MFT_MESSAGE_NOTIFY_START_OF_STREAM, 0).map_err(|e| e.to_string())?;
        Ok((EncoderCore {
            encoder_kind: kind, codec_api, event_gen, mft, _dxgi_mgr: dxgi_mgr, activate,
            in_id, out_id, d3d11_aware, mft_allocates_out, gpu_vp: None, bgra_staging: None,
        }, out_min_bytes))
    }
}

pub fn normalize_annex_b(raw: &[u8], clean_hint: bool, cached_sps: &mut Vec<u8>, cached_pps: &mut Vec<u8>) -> (Vec<u8>, bool) {
    let (mut nalus, mut i, mut start) = (Vec::new(), 0usize, None);
    while i < raw.len() {
        let sc = if i + 4 <= raw.len() && raw[i..i + 4] == [0, 0, 0, 1] { 4 } else if i + 3 <= raw.len() && raw[i..i + 3] == [0, 0, 1] { 3 } else { 0 };
        if sc > 0 {
            if let Some(s) = start { if i > s { nalus.push(&raw[s..i]); } }
            i += sc; start = Some(i);
        } else { i += 1; }
    }
    if let Some(s) = start { if s < raw.len() { nalus.push(&raw[s..]); } }
    let (mut has_sps, mut has_pps, mut is_idr) = (false, false, clean_hint);
    for n in &nalus {
        if let Some(&h) = n.first() {
            match h & 0x1F { 7 => { *cached_sps = n.to_vec(); has_sps = true; } 8 => { *cached_pps = n.to_vec(); has_pps = true; } 5 => { is_idr = true; } _ => {} }
        }
    }
    let mut out = Vec::with_capacity(raw.len() + 96);
    if is_idr && !has_sps && !cached_sps.is_empty() { out.extend_from_slice(&[0, 0, 0, 1]); out.extend_from_slice(cached_sps); }
    if is_idr && !has_pps && !cached_pps.is_empty() { out.extend_from_slice(&[0, 0, 0, 1]); out.extend_from_slice(cached_pps); }
    for n in nalus { if !n.is_empty() { out.extend_from_slice(&[0, 0, 0, 1]); out.extend_from_slice(n); } }
    (out, is_idr)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_bt709_studio_swing_and_bilinear_scale() {
        let mut nv12 = vec![0u8; 4 * 4 * 3 / 2];
        bgra_to_nv12_scale(&vec![255u8; 64], 4, 4, 16, &mut nv12, 4, 4);
        assert_eq!((nv12[0], nv12[16], nv12[17]), (235, 128, 128));
        bgra_to_nv12_scale(&vec![0u8; 64], 4, 4, 16, &mut nv12, 4, 4);
        assert_eq!((nv12[0], nv12[16], nv12[17]), (16, 128, 128));
        let mut red = Vec::with_capacity(64);
        for _ in 0..16 { red.extend_from_slice(&[0, 0, 255, 255]); }
        bgra_to_nv12_scale(&red, 4, 4, 16, &mut nv12, 4, 4);
        assert!((61..=65).contains(&nv12[0]) && nv12[17] >= 238);
        let grad = [0u8, 0, 0, 255, 255, 255, 255, 255, 0, 0, 0, 255, 255, 255, 255, 255];
        let mut scaled = vec![0u8; 4 * 4 * 3 / 2];
        bgra_to_nv12_scale(&grad, 2, 2, 8, &mut scaled, 4, 4);
        assert!(scaled[0] < scaled[1] && scaled[1] < scaled[2] && scaled[2] < scaled[3]);
    }
}
