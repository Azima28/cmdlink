use crate::rd_proto::MonitorInfo;
use std::collections::HashSet;
use std::ffi::c_void;
use std::mem::{size_of, zeroed};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};
use windows::core::{Interface, HRESULT};
use windows::Win32::Foundation::{E_ACCESSDENIED, E_INVALIDARG, HANDLE, POINT, RECT};
use windows::Win32::Graphics::Direct3D::*;
use windows::Win32::Graphics::Direct3D11::*;
use windows::Win32::Graphics::Dxgi::Common::{DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_SAMPLE_DESC};
use windows::Win32::Graphics::Dxgi::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::Power::{SetThreadExecutionState, ES_CONTINUOUS, ES_DISPLAY_REQUIRED, ES_SYSTEM_REQUIRED};
use windows::Win32::System::StationsAndDesktops::{CloseDesktop, GetUserObjectInformationW, OpenInputDesktop, DESKTOP_READOBJECTS, UOI_NAME};
use windows::Win32::UI::WindowsAndMessaging::GetCursorPos;

#[derive(Debug, Clone)]
pub struct MonitorEntry { pub info: MonitorInfo, pub adapter_idx: u32, pub output_idx: u32, pub rect: RECT, pub gdi_name: String, pub adapter_luid: u64, pub is_virtual: bool }
#[derive(Debug, Clone)]
pub struct CursorShapeData { pub width: u16, pub height: u16, pub hot_x: u8, pub hot_y: u8, pub shape_id: u32, pub rgba: Vec<u8> }
#[derive(Debug, Clone)]
pub struct CursorUpdate { pub visible: bool, pub norm_x: u16, pub norm_y: u16, pub hot_x: u8, pub hot_y: u8, pub shape_id: u32, pub new_shape: Option<CursorShapeData> }
pub enum CaptureOutput { Frame { tex: ID3D11Texture2D, width: u32, height: u32, cursor: Option<CursorUpdate> }, CursorOnly(CursorUpdate), Idle, ModeChanged, UacOrLocked, NoDisplay }
#[derive(Debug)]
pub enum CaptureInitError { UacOrLocked, NoDisplay, Fatal(String) }

fn utf16_z(s: &[u16]) -> String { String::from_utf16_lossy(&s[..s.iter().position(|&c| c == 0).unwrap_or(s.len())]) }
fn contains_virtual_marker(s: &str) -> bool {
    let l = s.to_ascii_lowercase();
    l.contains("sudovda") || l.contains("sudomaker") || l.contains("virtual") || l.contains("indirect") || l.contains("smkd1ce")
}
fn is_virtual_gdi_device(gdi_name: &str) -> bool {
    use windows_sys::Win32::Graphics::Gdi::{EnumDisplayDevicesW, DISPLAY_DEVICEW};
    let gdi_w: Vec<u16> = gdi_name.encode_utf16().chain(Some(0)).collect();
    unsafe {
        let mut i = 0u32;
        loop {
            let mut dd: DISPLAY_DEVICEW = zeroed(); dd.cb = size_of::<DISPLAY_DEVICEW>() as u32;
            if EnumDisplayDevicesW(std::ptr::null(), i, &mut dd, 0) == 0 { break; }
            i += 1;
            if utf16_z(&dd.DeviceName).eq_ignore_ascii_case(gdi_name)
                && (contains_virtual_marker(&utf16_z(&dd.DeviceString)) || contains_virtual_marker(&utf16_z(&dd.DeviceID))) { return true; }
        }
        let mut mdd: DISPLAY_DEVICEW = zeroed(); mdd.cb = size_of::<DISPLAY_DEVICEW>() as u32;
        EnumDisplayDevicesW(gdi_w.as_ptr(), 0, &mut mdd, 0) != 0
            && (contains_virtual_marker(&utf16_z(&mdd.DeviceString)) || contains_virtual_marker(&utf16_z(&mdd.DeviceID)))
    }
}
#[inline]
fn rect_dims(r: RECT) -> (u32, u32) { ((r.right - r.left).max(16) as u32, (r.bottom - r.top).max(16) as u32) }
#[inline]
fn adapter_luid_u64(adapter: &IDXGIAdapter1) -> u64 { unsafe { adapter.GetDesc1() }.map(|d| ((d.AdapterLuid.HighPart as u32 as u64) << 32) | (d.AdapterLuid.LowPart as u64)).unwrap_or(0) }
#[inline]
fn is_transient_dxgi_err(code: HRESULT) -> bool { matches!(code, DXGI_ERROR_DEVICE_REMOVED | DXGI_ERROR_DEVICE_RESET | DXGI_ERROR_MODE_CHANGE_IN_PROGRESS | DXGI_ERROR_NOT_CURRENTLY_AVAILABLE | E_INVALIDARG) }
fn set_multithread(device: &ID3D11Device) { if let Ok(mt) = device.cast::<ID3D11Multithread>() { unsafe { let _ = mt.SetMultithreadProtected(true); } } }
fn build_device_and_tex(adapter: &IDXGIAdapter1, w: u32, h: u32) -> windows::core::Result<(ID3D11Device, ID3D11DeviceContext, ID3D11Texture2D)> {
    let (dev, ctx) = create_d3d11_for_adapter(adapter)?; set_multithread(&dev); Ok((dev.clone(), ctx, create_working_tex(&dev, w, h)?))
}
fn build_default_d3d11_and_tex(w: u32, h: u32) -> windows::core::Result<(ID3D11Device, ID3D11DeviceContext, ID3D11Texture2D)> {
    let lvls = [D3D_FEATURE_LEVEL_11_1, D3D_FEATURE_LEVEL_11_0, D3D_FEATURE_LEVEL_10_1, D3D_FEATURE_LEVEL_10_0];
    let mk = |drv| unsafe { let (mut d, mut c) = (None, None); D3D11CreateDevice(None, drv, Default::default(), D3D11_CREATE_DEVICE_BGRA_SUPPORT, Some(&lvls), D3D11_SDK_VERSION, Some(&mut d), None, Some(&mut c))?; Ok::<_, windows::core::Error>((d.unwrap(), c.unwrap())) };
    let (dev, ctx) = mk(D3D_DRIVER_TYPE_HARDWARE).or_else(|_| mk(D3D_DRIVER_TYPE_WARP))?;
    set_multithread(&dev); Ok((dev.clone(), ctx, create_working_tex(&dev, w, h)?))
}

pub fn enumerate_monitors() -> Vec<MonitorEntry> {
    let mut out = Vec::new();
    if let Ok(factory) = unsafe { CreateDXGIFactory1::<IDXGIFactory1>() } {
        let mut a_idx = 0u32;
        while let Ok(adapter) = unsafe { factory.EnumAdapters1(a_idx) } {
            let (adapter_luid, mut o_idx) = (adapter_luid_u64(&adapter), 0u32);
            while let Ok(output) = unsafe { adapter.EnumOutputs(o_idx) } {
                if let Ok(desc) = unsafe { output.GetDesc() } {
                    if desc.AttachedToDesktop.as_bool() {
                        let (r, id, gdi_name) = (desc.DesktopCoordinates, out.len(), utf16_z(&desc.DeviceName));
                        let (w, h, is_virtual) = ((r.right - r.left).max(1) as u16, (r.bottom - r.top).max(1) as u16, is_virtual_gdi_device(&gdi_name));
                        let name = if is_virtual { format!("Phone Virtual ({}x{})", w, h) } else { format!("Display {}", id + 1) };
                        out.push(MonitorEntry {
                            info: MonitorInfo { id, name, w, h, primary: r.left == 0 && r.top == 0, is_virtual, dpi_pct: crate::rd_vdd::query_gdi_dpi_pct(&gdi_name) },
                            adapter_idx: a_idx, output_idx: o_idx, rect: r, gdi_name, adapter_luid, is_virtual,
                        });
                    }
                }
                o_idx += 1;
            }
            a_idx += 1;
        }
    }
    if out.is_empty() { return crate::win_wts::enumerate_gdi_monitors_fallback(); }
    if !out.iter().any(|m| m.info.primary) { out[0].info.primary = true; }
    out
}

static LOGGED_NO_DISPLAY: AtomicBool = AtomicBool::new(false);

pub fn is_input_desktop_secure() -> bool {
    unsafe {
        let Ok(hdesk) = OpenInputDesktop(Default::default(), false, DESKTOP_READOBJECTS) else { return true; };
        let (mut buf, mut needed) = ([0u16; 64], 0u32);
        let ok = GetUserObjectInformationW(HANDLE(hdesk.0), UOI_NAME, Some(buf.as_mut_ptr() as *mut c_void), (buf.len() * 2) as u32, Some(&mut needed)).is_ok();
        let _ = CloseDesktop(hdesk);
        if !ok { return true; }
        let len = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
        !String::from_utf16_lossy(&buf[..len]).eq_ignore_ascii_case("Default")
    }
}

fn can_capture_input_desktop() -> bool {
    crate::session_broker::switch_thread_to_input_desktop() || !is_input_desktop_secure()
}

pub fn diagnose_no_display() -> String {
    if let Some(msg) = crate::win_wts::disconnected_session_hint() { return msg; }
    if crate::session_broker::is_session_zero() {
        "Host is running in Session 0 without an interactive display session".into()
    } else if !crate::session_broker::switch_thread_to_input_desktop() && is_input_desktop_secure() {
        "Protected desktop active (UAC or Lock Screen) without SYSTEM privileges".into()
    } else {
        "No active display attached (monitor may be asleep or disconnected)".into()
    }
}

fn no_display_err() -> CaptureInitError {
    let msg = diagnose_no_display();
    if !LOGGED_NO_DISPLAY.swap(true, Ordering::AcqRel) { crate::audit_log::log_event("rd_no_display", "rd_capture", &msg); }
    if crate::session_broker::is_session_zero() { CaptureInitError::Fatal(msg) } else { CaptureInitError::NoDisplay }
}

struct CursorCache { seen_ids: HashSet<u32>, shape_id: u32, hot_x: u8, hot_y: u8, last_x: i32, last_y: i32, last_vis: bool }
impl CursorCache {
    fn new() -> Self { Self { seen_ids: HashSet::new(), shape_id: 0, hot_x: 0, hot_y: 0, last_x: -1, last_y: -1, last_vis: true } }
    fn reset(&mut self) { self.seen_ids.clear(); self.shape_id = 0; self.hot_x = 0; self.hot_y = 0; }
}
struct GdiBackup { width: i32, height: i32, left: i32, top: i32, mem_dc: HDC, bmp: HBITMAP, old_bmp: HGDIOBJ, bits: *mut u8, prev_hash: u64 }
impl GdiBackup {
    unsafe fn new(rect: RECT) -> Result<Self, String> {
        let (width, height) = ((rect.right - rect.left).max(16), (rect.bottom - rect.top).max(16));
        let screen_dc = GetDC(None); let mem_dc = CreateCompatibleDC(Some(screen_dc)); let _ = ReleaseDC(None, screen_dc);
        if mem_dc.is_invalid() { return Err("CreateCompatibleDC failed".into()); }
        let mut bmi: BITMAPINFO = zeroed();
        bmi.bmiHeader.biSize = size_of::<BITMAPINFOHEADER>() as u32; bmi.bmiHeader.biWidth = width; bmi.bmiHeader.biHeight = -height;
        bmi.bmiHeader.biPlanes = 1; bmi.bmiHeader.biBitCount = 32; bmi.bmiHeader.biCompression = BI_RGB.0;
        let mut bits: *mut c_void = std::ptr::null_mut();
        let bmp = CreateDIBSection(Some(mem_dc), &bmi, DIB_RGB_COLORS, &mut bits, None, 0).map_err(|e| { let _ = DeleteDC(mem_dc); format!("CreateDIBSection: {}", e) })?;
        Ok(Self { width, height, left: rect.left, top: rect.top, mem_dc, bmp, old_bmp: SelectObject(mem_dc, HGDIOBJ(bmp.0)), bits: bits as *mut u8, prev_hash: 0 })
    }
    unsafe fn capture_into(&mut self, ctx: &ID3D11DeviceContext, tex: &ID3D11Texture2D) -> bool {
        let screen_dc = GetDC(None);
        let ok = BitBlt(self.mem_dc, 0, 0, self.width, self.height, Some(screen_dc), self.left, self.top, SRCCOPY).is_ok();
        let _ = ReleaseDC(None, screen_dc);
        if !ok || self.bits.is_null() { return false; }
        let slice = std::slice::from_raw_parts(self.bits, (self.width as usize) * (self.height as usize) * 4);
        let mut h = 0xcbf2_9ce4_8422_2325u64;
        for &b in slice.iter().step_by(16) { h ^= b as u64; h = h.wrapping_mul(0x0100_0000_01b3); }
        if h == self.prev_hash { return false; }
        self.prev_hash = h; ctx.UpdateSubresource(tex, 0, None, self.bits as *const c_void, (self.width * 4) as u32, 0); true
    }
}
impl Drop for GdiBackup {
    fn drop(&mut self) { unsafe { if !self.mem_dc.is_invalid() { let _ = SelectObject(self.mem_dc, self.old_bmp); let _ = DeleteObject(HGDIOBJ(self.bmp.0)); let _ = DeleteDC(self.mem_dc); } } }
}
pub struct DesktopCapturer {
    monitor_id: usize, gdi_name: String, adapter_luid: u64, rect: RECT, width: u32, height: u32,
    device: ID3D11Device, context: ID3D11DeviceContext, dupl: Option<IDXGIOutputDuplication>, gdi: Option<GdiBackup>,
    gdi_polls: u32, gdi_retry_dxgi: bool, dxgi_slow_retry: bool, last_dxgi_retry: Instant, working_tex: ID3D11Texture2D,
    shape_buf: Vec<u8>, cursor_cache: CursorCache, keep_awake: bool,
}
impl DesktopCapturer {
    pub fn new(monitor_id: usize) -> Result<Self, CaptureInitError> {
        let _ = crate::session_broker::switch_thread_to_input_desktop();
        let monitors = enumerate_monitors();
        let entry = monitors.get(monitor_id).or_else(|| monitors.first()).cloned().ok_or_else(no_display_err)?;
        LOGGED_NO_DISPLAY.store(false, Ordering::Release);
        let (width, height) = rect_dims(entry.rect);
        let init_cap = |device, context, working_tex, luid| Self {
            monitor_id: entry.info.id, gdi_name: entry.gdi_name.clone(), adapter_luid: luid, rect: entry.rect, width, height,
            device, context, dupl: None, gdi: None, gdi_polls: 0, gdi_retry_dxgi: false, dxgi_slow_retry: false, last_dxgi_retry: Instant::now(), working_tex,
            shape_buf: Vec::with_capacity(64 * 1024), cursor_cache: CursorCache::new(), keep_awake: false,
        };
        if entry.adapter_idx == u32::MAX {
            let (dev, ctx, tex) = build_default_d3d11_and_tex(width, height).map_err(|e| CaptureInitError::Fatal(e.to_string()))?;
            let mut cap = init_cap(dev, ctx, tex, 0);
            cap.fallback_gdi(true)?;
            return Ok(cap);
        }
        let factory = unsafe { CreateDXGIFactory1::<IDXGIFactory1>() }.map_err(|e| CaptureInitError::Fatal(format!("CreateDXGIFactory1: {}", e)))?;
        let adapter = unsafe { factory.EnumAdapters1(entry.adapter_idx) }.map_err(|_| CaptureInitError::NoDisplay)?;
        let output = unsafe { adapter.EnumOutputs(entry.output_idx) }.map_err(|_| CaptureInitError::NoDisplay)?;
        let (dev, ctx, tex) = build_device_and_tex(&adapter, width, height)
            .map_err(|e| if is_transient_dxgi_err(e.code()) { CaptureInitError::NoDisplay } else { CaptureInitError::Fatal(e.to_string()) })?;
        let mut cap = init_cap(dev, ctx, tex, entry.adapter_luid);
        cap.init_duplication(&output)?;
        Ok(cap)
    }
    pub fn device(&self) -> &ID3D11Device { &self.device }
    pub fn context(&self) -> &ID3D11DeviceContext { &self.context }
    pub fn dimensions(&self) -> (u32, u32) { (self.width, self.height) }
    pub fn monitor_id(&self) -> usize { self.monitor_id }
    pub fn adapter_luid(&self) -> u64 { self.adapter_luid }
    pub fn set_execution_state(&mut self, active: bool) {
        if self.keep_awake == active { return; }
        unsafe { SetThreadExecutionState(if active { ES_CONTINUOUS | ES_SYSTEM_REQUIRED | ES_DISPLAY_REQUIRED } else { ES_CONTINUOUS }); }
        self.keep_awake = active;
    }
    fn fallback_gdi(&mut self, slow_backoff: bool) -> Result<(), CaptureInitError> {
        self.gdi = Some(unsafe { GdiBackup::new(self.rect) }.map_err(CaptureInitError::Fatal)?);
        self.dupl = None; self.gdi_retry_dxgi = true; self.dxgi_slow_retry = slow_backoff; self.last_dxgi_retry = Instant::now(); Ok(())
    }
    fn find_monitor_output(&self) -> Option<(MonitorEntry, IDXGIAdapter1, IDXGIOutput)> {
        let monitors = enumerate_monitors();
        let entry = monitors.iter().find(|m| !self.gdi_name.is_empty() && m.gdi_name.eq_ignore_ascii_case(&self.gdi_name))
            .or_else(|| monitors.get(self.monitor_id)).or_else(|| monitors.first()).cloned()?;
        let factory = unsafe { CreateDXGIFactory1::<IDXGIFactory1>() }.ok()?;
        let adapter = unsafe { factory.EnumAdapters1(entry.adapter_idx) }.ok()?;
        let output = unsafe { adapter.EnumOutputs(entry.output_idx) }.ok()?;
        Some((entry, adapter, output))
    }
    fn adopt_adapter_output(&mut self, adapter: &IDXGIAdapter1, output: &IDXGIOutput) -> Result<(), HRESULT> {
        let desc = unsafe { output.GetDesc() }.map_err(|e| e.code())?;
        let (nw, nh) = rect_dims(desc.DesktopCoordinates);
        let (dev, ctx, tex) = build_device_and_tex(adapter, nw, nh).map_err(|e| e.code())?;
        let out1: IDXGIOutput1 = output.cast().map_err(|e| e.code())?;
        let dupl = unsafe { out1.DuplicateOutput(&dev) }.map_err(|e| e.code())?;
        self.device = dev; self.context = ctx; self.adapter_luid = adapter_luid_u64(adapter);
        self.rect = desc.DesktopCoordinates; self.width = nw; self.height = nh; self.working_tex = tex;
        self.dupl = Some(dupl); self.gdi = None; self.gdi_retry_dxgi = false; self.dxgi_slow_retry = false; Ok(())
    }

    fn try_cross_adapter_duplication(&mut self, output: &IDXGIOutput) -> Option<bool> {
        let mut saw_transient = false;
        let mut try_one = |s: &mut Self, ad: &IDXGIAdapter1, out: &IDXGIOutput| -> bool {
            match s.adopt_adapter_output(ad, out) {
                Ok(()) => true,
                Err(c) => { if is_transient_dxgi_err(c) { saw_transient = true; } false }
            }
        };
        if let Ok(owner) = unsafe { output.GetParent::<IDXGIAdapter1>() } {
            if adapter_luid_u64(&owner) != self.adapter_luid && try_one(self, &owner, output) { return Some(true); }
        }
        let Ok(factory) = (unsafe { CreateDXGIFactory1::<IDXGIFactory1>() }) else { return None; };
        let mut a_idx = 0u32;
        while let Ok(adapter) = unsafe { factory.EnumAdapters1(a_idx) } {
            a_idx += 1;
            if adapter_luid_u64(&adapter) == self.adapter_luid { continue; }
            let mut o_idx = 0u32;
            while let Ok(cand_out) = unsafe { adapter.EnumOutputs(o_idx) } {
                o_idx += 1;
                let Ok(desc) = (unsafe { cand_out.GetDesc() }) else { continue; };
                let matched = desc.AttachedToDesktop.as_bool() && if !self.gdi_name.is_empty() {
                    utf16_z(&desc.DeviceName).eq_ignore_ascii_case(&self.gdi_name)
                } else { desc.DesktopCoordinates == self.rect };
                if matched && try_one(self, &adapter, &cand_out) { return Some(true); }
            }
        }
        if saw_transient { Some(false) } else { None }
    }

    fn refresh_output_for_reinit(&mut self, force_dev: bool) -> Option<IDXGIOutput> {
        let (entry, adapter, output) = self.find_monitor_output()?;
        let (nw, nh) = rect_dims(entry.rect);
        self.monitor_id = entry.info.id; self.gdi_name = entry.gdi_name; self.rect = entry.rect;
        let dev_lost = unsafe { self.device.GetDeviceRemovedReason() }.is_err();
        let need_tex = (nw, nh) != (self.width, self.height);
        let ok_same = !force_dev && entry.adapter_luid == self.adapter_luid && !dev_lost
            && (!need_tex || create_working_tex(&self.device, nw, nh).map(|t| { self.width = nw; self.height = nh; self.working_tex = t; }).is_ok());
        if !ok_same {
            let (dev, ctx, tex) = build_device_and_tex(&adapter, nw, nh).ok()?;
            self.device = dev; self.context = ctx; self.adapter_luid = entry.adapter_luid;
            self.width = nw; self.height = nh; self.working_tex = tex;
        }
        Some(output)
    }

    fn init_duplication(&mut self, output: &IDXGIOutput) -> Result<(), CaptureInitError> {
        let (mut cur_out, mut force_dev) = (output.clone(), false);
        for attempt in 0..3u8 {
            if attempt > 0 {
                std::thread::sleep(Duration::from_millis(50));
                if !can_capture_input_desktop() { return Err(CaptureInitError::UacOrLocked); }
                if let Some(fresh) = self.refresh_output_for_reinit(force_dev) { cur_out = fresh; }
            }
            let Ok(out1) = cur_out.cast::<IDXGIOutput1>() else { return self.fallback_gdi(false); };
            match unsafe { out1.DuplicateOutput(&self.device) } {
                Ok(d) => { self.dupl = Some(d); self.gdi = None; self.gdi_retry_dxgi = false; self.dxgi_slow_retry = false; return Ok(()); }
                Err(e) if e.code() == DXGI_ERROR_UNSUPPORTED => return match self.try_cross_adapter_duplication(&cur_out) {
                    Some(true) => Ok(()), Some(false) => self.fallback_gdi(false), None => self.fallback_gdi(true),
                },
                Err(e) if e.code() == E_ACCESSDENIED || e.code() == DXGI_ERROR_SESSION_DISCONNECTED => {
                    return if !can_capture_input_desktop() { Err(CaptureInitError::UacOrLocked) } else { self.fallback_gdi(false) };
                }
                Err(e) if is_transient_dxgi_err(e.code()) => force_dev = matches!(e.code(), DXGI_ERROR_DEVICE_REMOVED | DXGI_ERROR_DEVICE_RESET),
                Err(e) => return Err(CaptureInitError::Fatal(format!("DuplicateOutput: {}", e))),
            }
        }
        if !can_capture_input_desktop() { Err(CaptureInitError::UacOrLocked) } else { self.fallback_gdi(false) }
    }

    pub fn try_reinit(&mut self) -> Result<(), CaptureInitError> {
        let _ = crate::session_broker::switch_thread_to_input_desktop();
        self.dupl = None; self.gdi = None; self.gdi_retry_dxgi = false; self.dxgi_slow_retry = false; self.cursor_cache.reset();
        for attempt in 0..3u8 {
            if attempt > 0 { std::thread::sleep(Duration::from_millis(50)); if !can_capture_input_desktop() { return Err(CaptureInitError::UacOrLocked); } }
            let mons = enumerate_monitors();
            if mons.is_empty() { return Err(no_display_err()); }
            if let Some(output) = self.refresh_output_for_reinit(attempt > 0) { return self.init_duplication(&output); }
            if let Some(m) = mons.iter().find(|m| m.adapter_idx == u32::MAX && (!self.gdi_name.is_empty() && m.gdi_name.eq_ignore_ascii_case(&self.gdi_name) || m.info.id == self.monitor_id)).or_else(|| mons.iter().find(|m| m.adapter_idx == u32::MAX)) {
                let (nw, nh) = rect_dims(m.rect);
                if (nw, nh) != (self.width, self.height) {
                    let (dev, ctx, tex) = build_default_d3d11_and_tex(nw, nh).map_err(|e| CaptureInitError::Fatal(e.to_string()))?;
                    self.device = dev; self.context = ctx; self.width = nw; self.height = nh; self.working_tex = tex;
                }
                self.monitor_id = m.info.id; self.gdi_name = m.gdi_name.clone(); self.rect = m.rect; self.adapter_luid = 0;
                return self.fallback_gdi(true);
            }
        }
        if !can_capture_input_desktop() { Err(CaptureInitError::UacOrLocked) } else { Err(CaptureInitError::NoDisplay) }
    }

    fn try_recover_dxgi(&mut self) -> bool {
        let _ = crate::session_broker::switch_thread_to_input_desktop();
        let Some((entry, adapter, output)) = self.find_monitor_output() else { return false; };
        let Ok(out1) = output.cast::<IDXGIOutput1>() else { return false; };
        let dev_lost = unsafe { self.device.GetDeviceRemovedReason() }.is_err();
        let res = if entry.adapter_luid == self.adapter_luid && !dev_lost && rect_dims(entry.rect) == (self.width, self.height) {
            unsafe { out1.DuplicateOutput(&self.device) }.map(|d| { self.dupl = Some(d); self.gdi = None; self.gdi_retry_dxgi = false; self.dxgi_slow_retry = false; }).map_err(|e| e.code())
        } else {
            self.adopt_adapter_output(&adapter, &output).map(|()| { self.monitor_id = entry.info.id; self.gdi_name = entry.gdi_name; })
        };
        match res {
            Ok(()) => { self.cursor_cache.reset(); true }
            Err(c) if c == DXGI_ERROR_UNSUPPORTED => match self.try_cross_adapter_duplication(&output) {
                Some(true) => { self.cursor_cache.reset(); true }
                Some(false) => { self.dxgi_slow_retry = false; false }
                None => { self.dxgi_slow_retry = true; false }
            },
            Err(_) => false,
        }
    }
    fn classify_reinit_err(err: CaptureInitError) -> CaptureOutput {
        match err {
            CaptureInitError::NoDisplay => CaptureOutput::NoDisplay,
            CaptureInitError::UacOrLocked => CaptureOutput::UacOrLocked,
            CaptureInitError::Fatal(_) => if !can_capture_input_desktop() { CaptureOutput::UacOrLocked } else { CaptureOutput::ModeChanged },
        }
    }
    pub fn acquire_frame(&mut self, timeout_ms: u32) -> CaptureOutput {
        if self.gdi.is_some() {
            if !can_capture_input_desktop() { return CaptureOutput::UacOrLocked; }
            self.gdi_polls = self.gdi_polls.wrapping_add(1);
            if self.gdi_polls % 20 == 0 {
                if let Some(cur) = enumerate_monitors().into_iter().find(|m| m.gdi_name.eq_ignore_ascii_case(&self.gdi_name)) {
                    let (nw, nh) = rect_dims(cur.rect);
                    if nw != self.width || nh != self.height || cur.rect.left != self.rect.left || cur.rect.top != self.rect.top { let _ = self.try_reinit(); return CaptureOutput::ModeChanged; }
                }
            }
            let retry_due = if self.dxgi_slow_retry { self.last_dxgi_retry.elapsed() >= Duration::from_secs(5) } else { self.last_dxgi_retry.elapsed() >= Duration::from_secs(2) || (!is_input_desktop_secure() && self.gdi_polls % 10 == 0) };
            if self.gdi_retry_dxgi && retry_due { self.last_dxgi_retry = Instant::now(); if self.try_recover_dxgi() { return CaptureOutput::ModeChanged; } }
            let changed = { let gdi = self.gdi.as_mut().unwrap(); unsafe { gdi.capture_into(&self.context, &self.working_tex) } };
            let cursor = self.poll_gdi_cursor();
            if changed { return CaptureOutput::Frame { tex: self.working_tex.clone(), width: self.width, height: self.height, cursor }; }
            if let Some(c) = cursor { return CaptureOutput::CursorOnly(c); }
            std::thread::sleep(Duration::from_millis(timeout_ms.min(16) as u64)); return CaptureOutput::Idle;
        }
        let Some(dupl) = self.dupl.clone() else { return match self.try_reinit() { Ok(()) => CaptureOutput::ModeChanged, Err(e) => Self::classify_reinit_err(e) }; };
        let (mut info, mut res) = (DXGI_OUTDUPL_FRAME_INFO::default(), None);
        match unsafe { dupl.AcquireNextFrame(timeout_ms, &mut info, &mut res) } {
            Ok(()) => {}
            Err(e) if e.code() == DXGI_ERROR_WAIT_TIMEOUT => return CaptureOutput::Idle,
            Err(e) if e.code() == DXGI_ERROR_ACCESS_LOST || is_transient_dxgi_err(e.code()) => {
                self.dupl = None;
                if enumerate_monitors().is_empty() { return CaptureOutput::NoDisplay; }
                if !can_capture_input_desktop() { return CaptureOutput::UacOrLocked; }
                return match self.try_reinit() { Ok(()) => CaptureOutput::ModeChanged, Err(e) => Self::classify_reinit_err(e) };
            }
            Err(_) => { self.dupl = None; return if !can_capture_input_desktop() { CaptureOutput::UacOrLocked } else if enumerate_monitors().is_empty() { CaptureOutput::NoDisplay } else { CaptureOutput::ModeChanged }; }
        }
        let cursor = self.extract_dxgi_cursor(&dupl, &info);
        let copied = info.LastPresentTime != 0 && res.and_then(|r| r.cast::<ID3D11Texture2D>().ok()).map(|src| { unsafe { self.context.CopyResource(&self.working_tex, &src); } true }).unwrap_or(false);
        unsafe { let _ = dupl.ReleaseFrame(); }
        if copied { CaptureOutput::Frame { tex: self.working_tex.clone(), width: self.width, height: self.height, cursor } } else if let Some(c) = cursor { CaptureOutput::CursorOnly(c) } else { CaptureOutput::Idle }
    }

    fn extract_dxgi_cursor(&mut self, dupl: &IDXGIOutputDuplication, info: &DXGI_OUTDUPL_FRAME_INFO) -> Option<CursorUpdate> {
        if info.LastMouseUpdateTime == 0 { return None; }
        let mut new_shape = None;
        if info.PointerShapeBufferSize > 0 {
            let need = info.PointerShapeBufferSize as usize;
            if self.shape_buf.len() < need { self.shape_buf.resize(need, 0); }
            let (mut req_size, mut sinfo) = (0u32, DXGI_OUTDUPL_POINTER_SHAPE_INFO::default());
            if unsafe { dupl.GetFramePointerShape(need as u32, self.shape_buf.as_mut_ptr() as *mut c_void, &mut req_size, &mut sinfo) }.is_ok() {
                if let Some(c) = convert_pointer_shape(sinfo.Type, sinfo.Width, sinfo.Height, sinfo.Pitch, sinfo.HotSpot.x.max(0) as u32, sinfo.HotSpot.y.max(0) as u32, &self.shape_buf[..req_size as usize]) {
                    self.cursor_cache.shape_id = c.shape_id; self.cursor_cache.hot_x = c.hot_x; self.cursor_cache.hot_y = c.hot_y;
                    if self.cursor_cache.seen_ids.len() >= 128 { self.cursor_cache.seen_ids.clear(); }
                    if self.cursor_cache.seen_ids.insert(c.shape_id) { new_shape = Some(c); }
                }
            }
        }
        let (nx, ny) = normalize_cursor_pos(info.PointerPosition.Position.x, info.PointerPosition.Position.y, self.width, self.height);
        Some(CursorUpdate { visible: info.PointerPosition.Visible.as_bool(), norm_x: nx, norm_y: ny, hot_x: self.cursor_cache.hot_x, hot_y: self.cursor_cache.hot_y, shape_id: self.cursor_cache.shape_id, new_shape })
    }
    fn poll_gdi_cursor(&mut self) -> Option<CursorUpdate> {
        let mut pt = POINT::default();
        if unsafe { GetCursorPos(&mut pt) }.is_err() { return None; }
        let (rx, ry) = (pt.x - self.rect.left, pt.y - self.rect.top);
        let vis = rx >= 0 && ry >= 0 && rx < self.width as i32 && ry < self.height as i32;
        if (rx, ry, vis) == (self.cursor_cache.last_x, self.cursor_cache.last_y, self.cursor_cache.last_vis) { return None; }
        self.cursor_cache.last_x = rx; self.cursor_cache.last_y = ry; self.cursor_cache.last_vis = vis;
        let (nx, ny) = normalize_cursor_pos(rx, ry, self.width, self.height);
        Some(CursorUpdate { visible: vis, norm_x: nx, norm_y: ny, hot_x: 0, hot_y: 0, shape_id: 0, new_shape: None })
    }
}
impl Drop for DesktopCapturer { fn drop(&mut self) { self.set_execution_state(false); } }
fn create_d3d11_for_adapter(adapter: &IDXGIAdapter1) -> windows::core::Result<(ID3D11Device, ID3D11DeviceContext)> {
    let adapter_base: IDXGIAdapter = adapter.cast()?;
    let levels = [D3D_FEATURE_LEVEL_11_1, D3D_FEATURE_LEVEL_11_0, D3D_FEATURE_LEVEL_10_1, D3D_FEATURE_LEVEL_10_0];
    let try_create = |flags: D3D11_CREATE_DEVICE_FLAG| unsafe {
        let (mut dev, mut ctx) = (None, None);
        D3D11CreateDevice(&adapter_base, D3D_DRIVER_TYPE_UNKNOWN, Default::default(), flags, Some(&levels), D3D11_SDK_VERSION, Some(&mut dev), None, Some(&mut ctx))?;
        Ok((dev.unwrap(), ctx.unwrap()))
    };
    try_create(D3D11_CREATE_DEVICE_BGRA_SUPPORT | D3D11_CREATE_DEVICE_VIDEO_SUPPORT).or_else(|_| try_create(D3D11_CREATE_DEVICE_BGRA_SUPPORT))
}
fn create_working_tex(device: &ID3D11Device, width: u32, height: u32) -> windows::core::Result<ID3D11Texture2D> {
    let desc = D3D11_TEXTURE2D_DESC {
        Width: width, Height: height, MipLevels: 1, ArraySize: 1, Format: DXGI_FORMAT_B8G8R8A8_UNORM,
        SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 }, Usage: D3D11_USAGE_DEFAULT,
        BindFlags: (D3D11_BIND_SHADER_RESOURCE.0 | D3D11_BIND_RENDER_TARGET.0) as u32, CPUAccessFlags: 0, MiscFlags: 0,
    };
    let mut tex = None; unsafe { device.CreateTexture2D(&desc, None, Some(&mut tex))?; } Ok(tex.unwrap())
}
pub fn normalize_cursor_pos(x: i32, y: i32, w: u32, h: u32) -> (u16, u16) {
    let nx = if w <= 1 { 0 } else { ((x.clamp(0, w as i32 - 1) as u64 * 65535) / (w as u64 - 1)) as u16 };
    let ny = if h <= 1 { 0 } else { ((y.clamp(0, h as i32 - 1) as u64 * 65535) / (h as u64 - 1)) as u16 };
    (nx, ny)
}
pub fn convert_pointer_shape(shape_type: u32, src_w: u32, src_h: u32, pitch: u32, hot_x: u32, hot_y: u32, raw: &[u8]) -> Option<CursorShapeData> {
    if src_w == 0 || src_h == 0 || pitch == 0 { return None; }
    let (p, hx, hy) = (pitch as usize, hot_x.min(127) as u8, hot_y.min(127) as u8);
    let (w, h, rgba) = match shape_type {
        1 => {
            let (full_h, ah, w) = (src_h as usize, (src_h as usize / 2).min(128), (src_w as usize).min(128));
            if ah == 0 || raw.len() < full_h * p { return None; }
            let (xor_off, mut out) = ((full_h / 2) * p, vec![0u8; w * ah * 4]);
            for y in 0..ah { for x in 0..w {
                let (bi, m) = (y * p + (x >> 3), 0x80u8 >> (x & 7));
                let px = match ((raw[bi] & m) != 0, (raw[xor_off + bi] & m) != 0) {
                    (false, false) => [0, 0, 0, 255], (false, true) | (true, true) => [255, 255, 255, 255], (true, false) => [0, 0, 0, 0],
                };
                out[(y * w + x) * 4..(y * w + x) * 4 + 4].copy_from_slice(&px);
            } }
            (w as u16, ah as u16, out)
        }
        2 | 4 => {
            let (w, h) = ((src_w as usize).min(128), (src_h as usize).min(128));
            if raw.len() < (h - 1) * p + w * 4 { return None; }
            let (masked, mut out) = (shape_type == 4, vec![0u8; w * h * 4]);
            for y in 0..h { let row = &raw[y * p..]; for x in 0..w {
                let si = x * 4; let (b, g, r, a) = (row[si], row[si + 1], row[si + 2], row[si + 3]);
                let px = if masked { if a == 0xFF && (r | g | b) == 0 { [0, 0, 0, 0] } else { [r, g, b, 255] } } else { [r, g, b, a] };
                out[(y * w + x) * 4..(y * w + x) * 4 + 4].copy_from_slice(&px);
            } }
            (w as u16, h as u16, out)
        }
        _ => return None,
    };
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for b in w.to_be_bytes().into_iter().chain(h.to_be_bytes()).chain([hx, hy]).chain(rgba.iter().copied()) { hash = (hash ^ (b as u64)).wrapping_mul(0x0100_0000_01b3); }
    Some(CursorShapeData { width: w, height: h, hot_x: hx, hot_y: hy, shape_id: ((hash as u32) & 0x3FFF_FFFF).max(1), rgba })
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn test_cursor_shape_and_normalize() {
        let s = convert_pointer_shape(1, 2, 4, 1, 1, 0, &[0b1000_0000u8, 0b1100_0000u8, 0b1000_0000u8, 0u8]).unwrap();
        assert_eq!((s.width, s.height, s.hot_x, s.hot_y), (2, 2, 1, 0));
        assert_eq!(&s.rgba[0..12], &[255, 255, 255, 255, 0, 0, 0, 255, 0, 0, 0, 0]);
        assert_ne!(s.shape_id, 0);
        assert_eq!(convert_pointer_shape(2, 1, 1, 4, 0, 0, &[10, 20, 30, 200]).unwrap().rgba, vec![30, 20, 10, 200]);
        assert_eq!((normalize_cursor_pos(0, 0, 1920, 1080), normalize_cursor_pos(1919, 1079, 1920, 1080)), ((0, 0), (65535, 65535)));
        for c in [DXGI_ERROR_DEVICE_REMOVED, DXGI_ERROR_DEVICE_RESET, DXGI_ERROR_MODE_CHANGE_IN_PROGRESS, DXGI_ERROR_NOT_CURRENTLY_AVAILABLE, E_INVALIDARG] { assert!(is_transient_dxgi_err(c)); }
        assert!(!is_transient_dxgi_err(DXGI_ERROR_UNSUPPORTED));
    }
}
