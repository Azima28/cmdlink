use crate::rd_capture::{enumerate_monitors, is_input_desktop_secure};
use crate::ws::{finish_http_stream, HttpRequest};
use serde_json::json;
use std::ffi::c_void;
use std::io::Write;
use std::mem::{size_of, zeroed, ManuallyDrop};
use std::net::TcpStream;
use std::ptr::null;
use std::sync::Mutex;
use std::time::{Duration, Instant};
use windows::core::PWSTR;
use windows::Win32::Foundation::{HGLOBAL, RECT, RPC_E_CHANGED_MODE};
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::Graphics::Imaging::*;
use windows::Win32::System::Com::StructuredStorage::*;
use windows::Win32::System::Com::*;
use windows::Win32::System::Variant::*;

const PREVIEW_MAX_W: u32 = 960;
const BMP_FALLBACK_MAX_W: u32 = 640;
const CACHE_TTL: Duration = Duration::from_secs(2);
const JPEG_QUALITY: f32 = 0.78;

struct CachedPreview {
    monitor_id: usize, monitors_count: usize, native_w: u32, native_h: u32, secure_desk: bool,
    content_type: &'static str, body: Vec<u8>, captured_at: Instant,
}
static PREVIEW_CACHE: Mutex<Option<CachedPreview>> = Mutex::new(None);

pub fn compute_preview_size(native_w: u32, native_h: u32, max_w: u32) -> (u32, u32) {
    if native_w == 0 || native_h == 0 { return (1, 1); }
    if max_w == 0 || native_w <= max_w { return (native_w, native_h); }
    let dh = ((native_h as u64 * max_w as u64 + (native_w as u64 / 2)) / native_w as u64).max(1);
    (max_w, dh as u32)
}

pub fn handle_rd_preview(stream: &mut TcpStream, req: &HttpRequest) {
    let _ = stream.set_write_timeout(Some(Duration::from_secs(15)));
    let req_mon = req.query.get("monitor").and_then(|v| v.trim().parse::<usize>().ok()).unwrap_or(0);
    let attached = crate::session_broker::switch_thread_to_input_desktop();
    let monitors = enumerate_monitors();
    if monitors.is_empty() {
        return write_state_json_detail(stream, 0, 0, 0, "no_display", &crate::rd_capture::diagnose_no_display());
    }
    let mon_count = monitors.len();
    let entry = monitors.get(req_mon).or_else(|| monitors.first()).unwrap();
    let (mon_id, nw, nh) = (entry.info.id, (entry.rect.right - entry.rect.left).max(1) as u32, (entry.rect.bottom - entry.rect.top).max(1) as u32);
    let secure_desk = is_input_desktop_secure();
    if !attached && secure_desk {
        return write_state_json_detail(stream, nw, nh, mon_count, "uac_or_locked", "Protected desktop active (UAC or Lock Screen)");
    }
    if let Some(ref c) = *PREVIEW_CACHE.lock().unwrap() {
        if c.monitor_id == mon_id && c.monitors_count == mon_count && c.native_w == nw && c.native_h == nh && c.secure_desk == secure_desk && c.captured_at.elapsed() < CACHE_TTL {
            return write_preview_resp(stream, c.content_type, nw, nh, mon_count, "ok", &c.body);
        }
    }
    let (dw, dh) = compute_preview_size(nw, nh, PREVIEW_MAX_W);
    let Ok((bgr, stride)) = (unsafe { capture_monitor_bgr(entry.rect, nw, nh, dw, dh) }) else {
        let attached_now = crate::session_broker::switch_thread_to_input_desktop();
        if !attached_now && is_input_desktop_secure() {
            return write_state_json_detail(stream, nw, nh, mon_count, "uac_or_locked", "Protected desktop active (UAC or Lock Screen)");
        }
        return write_state_json_detail(stream, nw, nh, mon_count, "no_display", &crate::rd_capture::diagnose_no_display());
    };
    let (ct, payload) = match encode_wic_jpeg(&bgr, dw, dh, stride) {
        Ok(jpg) => ("image/jpeg", jpg),
        Err(_) => {
            let (bw, bh) = compute_preview_size(nw, nh, BMP_FALLBACK_MAX_W);
            let bmp = if (bw, bh) == (dw, dh) { encode_bmp_24bpp(&bgr, dw, dh, stride) }
            else if let Ok((fb, fs)) = unsafe { capture_monitor_bgr(entry.rect, nw, nh, bw, bh) } { encode_bmp_24bpp(&fb, bw, bh, fs) }
            else { encode_bmp_24bpp(&bgr, dw, dh, stride) };
            ("image/bmp", bmp)
        }
    };
    *PREVIEW_CACHE.lock().unwrap() = Some(CachedPreview {
        monitor_id: mon_id, monitors_count: mon_count, native_w: nw, native_h: nh, secure_desk,
        content_type: ct, body: payload.clone(), captured_at: Instant::now(),
    });
    write_preview_resp(stream, ct, nw, nh, mon_count, "ok", &payload);
}

fn write_state_json_detail(stream: &mut TcpStream, w: u32, h: u32, monitors: usize, state: &str, detail: &str) {
    *PREVIEW_CACHE.lock().unwrap() = None;
    let body = if detail.is_empty() {
        json!({"ok": false, "host_state": state, "width": w, "height": h, "monitors": monitors}).to_string()
    } else {
        json!({"ok": false, "host_state": state, "detail": detail, "width": w, "height": h, "monitors": monitors}).to_string()
    };
    write_preview_resp(stream, "application/json; charset=utf-8", w, h, monitors, state, body.as_bytes());
}

fn format_preview_head(ct: &str, len: usize, w: u32, h: u32, monitors: usize, state: &str) -> String {
    format!(
        "HTTP/1.1 200 OK\r\nContent-Type: {}\r\nContent-Length: {}\r\nCache-Control: no-store\r\nX-CmdLink-Width: {}\r\nX-CmdLink-Height: {}\r\nX-CmdLink-Monitors: {}\r\nX-CmdLink-Host-State: {}\r\nConnection: close\r\n\r\n",
        ct, len, w, h, monitors, state
    )
}

fn write_preview_resp(stream: &mut TcpStream, ct: &str, w: u32, h: u32, monitors: usize, state: &str, body: &[u8]) {
    let head = format_preview_head(ct, body.len(), w, h, monitors, state);
    if stream.write_all(head.as_bytes()).is_ok() && !body.is_empty() { let _ = stream.write_all(body); }
    finish_http_stream(stream);
}

struct ScreenDc(HDC);
impl Drop for ScreenDc { fn drop(&mut self) { unsafe { let _ = ReleaseDC(None, self.0); } } }
struct MemDc(HDC, Option<HGDIOBJ>);
impl Drop for MemDc { fn drop(&mut self) { unsafe { if let Some(o) = self.1 { let _ = SelectObject(self.0, o); } let _ = DeleteDC(self.0); } } }
struct BmpGuard(HBITMAP);
impl Drop for BmpGuard { fn drop(&mut self) { unsafe { let _ = DeleteObject(HGDIOBJ(self.0 .0)); } } }
struct ComGuard(bool);
impl Drop for ComGuard { fn drop(&mut self) { if self.0 { unsafe { CoUninitialize(); } } } }

unsafe fn capture_monitor_bgr(rect: RECT, sw: u32, sh: u32, dw: u32, dh: u32) -> Result<(Vec<u8>, usize), ()> {
    let sdc = GetDC(None);
    if sdc.is_invalid() { return Err(()); }
    let _sdc = ScreenDc(sdc);
    let mdc = CreateCompatibleDC(Some(sdc));
    if mdc.is_invalid() { return Err(()); }
    let mut mdc_guard = MemDc(mdc, None);
    let mut bmi: BITMAPINFO = zeroed();
    bmi.bmiHeader.biSize = size_of::<BITMAPINFOHEADER>() as u32;
    bmi.bmiHeader.biWidth = dw as i32;
    bmi.bmiHeader.biHeight = -(dh as i32);
    bmi.bmiHeader.biPlanes = 1;
    bmi.bmiHeader.biBitCount = 24;
    bmi.bmiHeader.biCompression = BI_RGB.0;
    let mut bits: *mut c_void = std::ptr::null_mut();
    let bmp = CreateDIBSection(Some(mdc), &bmi, DIB_RGB_COLORS, &mut bits, None, 0).map_err(|_| ())?;
    let _bmp_guard = BmpGuard(bmp);
    mdc_guard.1 = Some(SelectObject(mdc, HGDIOBJ(bmp.0)));
    SetStretchBltMode(mdc, HALFTONE);
    let _ = SetBrushOrgEx(mdc, 0, 0, None);
    let ok = StretchBlt(mdc, 0, 0, dw as i32, dh as i32, Some(sdc), rect.left, rect.top, sw as i32, sh as i32, SRCCOPY);
    if !ok.as_bool() || bits.is_null() { return Err(()); }
    let _ = GdiFlush();
    let stride = ((dw as usize) * 3 + 3) & !3;
    Ok((std::slice::from_raw_parts(bits as *const u8, stride * (dh as usize)).to_vec(), stride))
}

pub fn encode_bmp_24bpp(bgr_top_down: &[u8], w: u32, h: u32, src_stride: usize) -> Vec<u8> {
    let dst_stride = ((w as usize) * 3 + 3) & !3;
    let pix_bytes = dst_stride * (h as usize);
    let file_size = 54 + pix_bytes;
    let mut out = vec![0u8; file_size];
    out[0..2].copy_from_slice(b"BM");
    out[2..6].copy_from_slice(&(file_size as u32).to_le_bytes());
    out[10..14].copy_from_slice(&54u32.to_le_bytes());
    out[14..18].copy_from_slice(&40u32.to_le_bytes());
    out[18..22].copy_from_slice(&(w as i32).to_le_bytes());
    out[22..26].copy_from_slice(&(h as i32).to_le_bytes());
    out[26..28].copy_from_slice(&1u16.to_le_bytes());
    out[28..30].copy_from_slice(&24u16.to_le_bytes());
    out[34..38].copy_from_slice(&(pix_bytes as u32).to_le_bytes());
    let row_bytes = (w as usize) * 3;
    for y in 0..(h as usize) {
        let (sy, dy) = ((h as usize - 1 - y) * src_stride, 54 + y * dst_stride);
        if sy + row_bytes <= bgr_top_down.len() { out[dy..dy + row_bytes].copy_from_slice(&bgr_top_down[sy..sy + row_bytes]); }
    }
    out
}

pub fn encode_wic_jpeg(bgr_top_down: &[u8], w: u32, h: u32, stride: usize) -> Result<Vec<u8>, String> {
    unsafe {
        let hr = CoInitializeEx(None, COINIT_MULTITHREADED);
        let _com = ComGuard(hr.is_ok() && hr != RPC_E_CHANGED_MODE);
        let factory: IWICImagingFactory = CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER).map_err(|e| e.to_string())?;
        let stm = CreateStreamOnHGlobal(HGLOBAL(std::ptr::null_mut()), true).map_err(|e| e.to_string())?;
        let enc = factory.CreateEncoder(&GUID_ContainerFormatJpeg, null()).map_err(|e| e.to_string())?;
        enc.Initialize(&stm, WICBitmapEncoderNoCache).map_err(|e| e.to_string())?;
        let (mut frame_opt, mut props_opt) = (None, None);
        enc.CreateNewFrame(&mut frame_opt, &mut props_opt).map_err(|e| e.to_string())?;
        let frame = frame_opt.ok_or("No WIC JPEG frame")?;
        if let Some(ref props) = props_opt {
            let mut name: Vec<u16> = "ImageQuality\0".encode_utf16().collect();
            let prop = PROPBAG2 { pstrName: PWSTR(name.as_mut_ptr()), ..Default::default() };
            let var = VARIANT { Anonymous: VARIANT_0 { Anonymous: ManuallyDrop::new(VARIANT_0_0 { vt: VT_R4, wReserved1: 0, wReserved2: 0, wReserved3: 0, Anonymous: VARIANT_0_0_0 { fltVal: JPEG_QUALITY } }) } };
            let _ = props.Write(1, &prop, &var);
        }
        frame.Initialize(props_opt.as_ref()).map_err(|e| e.to_string())?;
        frame.SetSize(w, h).map_err(|e| e.to_string())?;
        let mut fmt = GUID_WICPixelFormat24bppBGR;
        frame.SetPixelFormat(&mut fmt).map_err(|e| e.to_string())?;
        if fmt != GUID_WICPixelFormat24bppBGR { return Err("Unexpected WIC pixel format".into()); }
        frame.WritePixels(h, stride as u32, bgr_top_down).map_err(|e| e.to_string())?;
        frame.Commit().map_err(|e| e.to_string())?;
        enc.Commit().map_err(|e| e.to_string())?;
        let mut stat = STATSTG::default();
        stm.Stat(&mut stat, STATFLAG_NONAME).map_err(|e| e.to_string())?;
        let total = usize::try_from(stat.cbSize).map_err(|_| "Stream too big")?;
        stm.Seek(0, STREAM_SEEK_SET, None).map_err(|e| e.to_string())?;
        let (mut out, mut got) = (vec![0u8; total], 0u32);
        stm.Read(out.as_mut_ptr() as *mut c_void, total as u32, Some(&mut got)).ok().map_err(|e| e.to_string())?;
        out.truncate(got as usize);
        if out.len() < 4 || out[0] != 0xFF || out[1] != 0xD8 { return Err("Invalid JPEG SOI".into()); }
        Ok(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_preview_scaling_and_headers() {
        assert_eq!(compute_preview_size(1920, 1080, 960), (960, 540));
        assert_eq!(compute_preview_size(3840, 2160, 960), (960, 540));
        assert_eq!(compute_preview_size(800, 600, 960), (800, 600));
        assert_eq!(compute_preview_size(1080, 1920, 960), (960, 1707));
        assert_eq!(compute_preview_size(0, 0, 960), (1, 1));
        let hdr = format_preview_head("image/jpeg", 1234, 1920, 1080, 2, "ok");
        assert!(hdr.starts_with("HTTP/1.1 200 OK\r\n") && hdr.contains("Content-Type: image/jpeg\r\n"));
        assert!(hdr.contains("X-CmdLink-Width: 1920\r\nX-CmdLink-Height: 1080\r\nX-CmdLink-Monitors: 2\r\nX-CmdLink-Host-State: ok\r\n"));
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let mut c = TcpStream::connect(listener.local_addr().unwrap()).unwrap();
        let (mut s, _) = listener.accept().unwrap();
        let th = std::thread::spawn(move || { let mut r = String::new(); let _ = std::io::Read::read_to_string(&mut c, &mut r); r });
        write_state_json_detail(&mut s, 2560, 1440, 2, "uac_or_locked", "");
        let resp = th.join().unwrap();
        assert!(resp.contains("X-CmdLink-Host-State: uac_or_locked\r\n") && resp.contains("Content-Type: application/json") && resp.contains("\"host_state\":\"uac_or_locked\""));
    }

    #[test]
    fn test_bmp_and_wic_jpeg_encoding() {
        let stride = ((3 * 3 + 3) & !3) as usize;
        let mut bgr = vec![0u8; stride * 2];
        bgr[0..3].copy_from_slice(&[10, 20, 30]);
        bgr[stride..stride + 3].copy_from_slice(&[40, 50, 60]);
        let bmp = encode_bmp_24bpp(&bgr, 3, 2, stride);
        assert_eq!((&bmp[0..2], bmp.len()), (b"BM".as_slice(), 78));
        assert_eq!(i32::from_le_bytes([bmp[18], bmp[19], bmp[20], bmp[21]]), 3);
        assert_eq!(i32::from_le_bytes([bmp[22], bmp[23], bmp[24], bmp[25]]), 2);
        assert_eq!((&bmp[54..57], &bmp[66..69]), (&[40, 50, 60][..], &[10, 20, 30][..]));
        let (jw, jh) = (32u32, 24u32);
        let mut jpix = vec![0u8; (jw as usize) * 3 * (jh as usize)];
        for y in 0..(jh as usize) {
            for x in 0..(jw as usize) {
                let i = (y * (jw as usize) + x) * 3;
                jpix[i] = (x * 7) as u8; jpix[i + 1] = (y * 10) as u8; jpix[i + 2] = 180;
            }
        }
        let jpg = encode_wic_jpeg(&jpix, jw, jh, (jw as usize) * 3).unwrap();
        assert!(jpg.len() > 100 && jpg[..2] == [0xFF, 0xD8] && jpg[jpg.len() - 2..] == [0xFF, 0xD9]);
    }
}
