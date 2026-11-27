use crate::autostart::wide;
use std::ffi::c_void;
use std::mem::{size_of, zeroed};
use std::ptr::{null, null_mut};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};
use windows::Win32::Graphics::Dxgi::{CreateDXGIFactory1, IDXGIFactory1};
use windows_sys::core::GUID;
use windows_sys::Win32::Devices::DeviceAndDriverInstallation::{CM_Get_Device_Interface_ListW, CM_Get_Device_Interface_List_SizeW, CM_GET_DEVICE_INTERFACE_LIST_PRESENT, CR_SUCCESS};
use windows_sys::Win32::Devices::Display::{
    DisplayConfigGetDeviceInfo, DisplayConfigSetDeviceInfo, GetDisplayConfigBufferSizes, QueryDisplayConfig, SetDisplayConfig,
    DISPLAYCONFIG_DEVICE_INFO_GET_SOURCE_NAME, DISPLAYCONFIG_DEVICE_INFO_HEADER, DISPLAYCONFIG_MODE_INFO,
    DISPLAYCONFIG_MODE_INFO_TYPE_SOURCE, DISPLAYCONFIG_PATH_INFO, DISPLAYCONFIG_SOURCE_DEVICE_NAME,
    QDC_ALL_PATHS, QDC_ONLY_ACTIVE_PATHS, SDC_ALLOW_CHANGES, SDC_APPLY, SDC_TOPOLOGY_EXTEND, SDC_USE_SUPPLIED_DISPLAY_CONFIG,
};
use windows_sys::Win32::Foundation::{CloseHandle, GENERIC_READ, GENERIC_WRITE, HANDLE, INVALID_HANDLE_VALUE, LUID};
use windows_sys::Win32::Graphics::Gdi::{
    ChangeDisplaySettingsExW, EnumDisplaySettingsW, DEVMODEW, DISPLAYCONFIG_PATH_ACTIVE, DISPLAYCONFIG_PATH_MODE_IDX_INVALID,
    DISP_CHANGE_SUCCESSFUL, DMDO_DEFAULT, DM_DISPLAYFREQUENCY, DM_DISPLAYORIENTATION, DM_PELSHEIGHT, DM_PELSWIDTH, ENUM_CURRENT_SETTINGS,
};
use windows_sys::Win32::Storage::FileSystem::{CreateFileW, FILE_ATTRIBUTE_NORMAL, FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING};
use windows_sys::Win32::System::IO::DeviceIoControl;
use windows_sys::Win32::UI::WindowsAndMessaging::SetCursorPos;

const SUVDA_INTERFACE_GUID: GUID = GUID::from_u128(0xe5bcc234_1e0c_418a_a0d4_ef8b7501414d);
const FILE_DEVICE_UNKNOWN: u32 = 0x0000_0022;
const fn ctl_code(dev: u32, func: u32) -> u32 { (dev << 16) | (func << 2) }

const IOCTL_ADD_VIRTUAL_DISPLAY: u32 = ctl_code(FILE_DEVICE_UNKNOWN, 0x800);
const IOCTL_REMOVE_VIRTUAL_DISPLAY: u32 = ctl_code(FILE_DEVICE_UNKNOWN, 0x801);
const IOCTL_SET_RENDER_ADAPTER: u32 = ctl_code(FILE_DEVICE_UNKNOWN, 0x802);
const IOCTL_GET_WATCHDOG: u32 = ctl_code(FILE_DEVICE_UNKNOWN, 0x803);
const IOCTL_DRIVER_PING: u32 = ctl_code(FILE_DEVICE_UNKNOWN, 0x888);
const IOCTL_GET_PROTOCOL_VERSION: u32 = ctl_code(FILE_DEVICE_UNKNOWN, 0x8FF);

const DISPLAYCONFIG_DEVICE_INFO_GET_DPI_SCALE: i32 = -3;
const DISPLAYCONFIG_DEVICE_INFO_SET_DPI_SCALE: i32 = -4;
const DPI_VALS: [u32; 12] = [100, 125, 150, 175, 200, 225, 250, 300, 350, 400, 450, 500];

#[repr(C)] #[derive(Clone, Copy, Debug, Default)]
struct SuvdaProtocolVersion { major: u8, minor: u8, incremental: u8, test_build: u8 }
#[repr(C)] #[derive(Clone, Copy, Debug, Default)]
struct VirtualDisplayGetProtocolVersionOut { version: SuvdaProtocolVersion }
#[repr(C)] #[derive(Clone, Copy)]
struct VirtualDisplayAddParams { width: u32, height: u32, refresh_rate: u32, monitor_guid: GUID, device_name: [u8; 14], serial_number: [u8; 14] }
#[repr(C)] #[derive(Clone, Copy)]
struct VirtualDisplayRemoveParams { monitor_guid: GUID }
#[repr(C)] #[derive(Clone, Copy, Default)]
struct VirtualDisplayAddOut { adapter_luid: LUID, target_id: u32 }
#[repr(C)] #[derive(Clone, Copy)]
struct VirtualDisplaySetRenderAdapterParams { adapter_luid: LUID }
#[repr(C)] #[derive(Clone, Copy, Default)]
struct WatchdogOut { timeout: u32, countdown: u32 }
#[repr(C)] #[derive(Clone, Copy, Default)]
struct DisplayConfigSourceDpiScaleGet { header: DISPLAYCONFIG_DEVICE_INFO_HEADER, min_scale_rel: i32, cur_scale_rel: i32, max_scale_rel: i32 }
#[repr(C)] #[derive(Clone, Copy, Default)]
struct DisplayConfigSourceDpiScaleSet { header: DISPLAYCONFIG_DEVICE_INFO_HEADER, scale_rel: i32 }

pub fn find_vdd_device_paths() -> Vec<Vec<u16>> {
    unsafe {
        let mut len: u32 = 0;
        if CM_Get_Device_Interface_List_SizeW(&mut len, &SUVDA_INTERFACE_GUID, null(), CM_GET_DEVICE_INTERFACE_LIST_PRESENT) != CR_SUCCESS || len <= 1 {
            return Vec::new();
        }
        let mut buf = vec![0u16; len as usize];
        if CM_Get_Device_Interface_ListW(&SUVDA_INTERFACE_GUID, null(), buf.as_mut_ptr(), len, CM_GET_DEVICE_INTERFACE_LIST_PRESENT) != CR_SUCCESS {
            return Vec::new();
        }
        let (mut out, mut start) = (Vec::new(), 0usize);
        for i in 0..buf.len() {
            if buf[i] == 0 { if i > start { out.push(buf[start..=i].to_vec()); start = i + 1; } else { break; } }
        }
        out
    }
}

pub fn is_vdd_installed() -> bool { !find_vdd_device_paths().is_empty() }

#[inline]
fn align16_round(v: u32) -> u32 { ((v + 8) & !15).max(16) }

pub fn compute_phone_virtual_mode(view_w: u32, view_h: u32, phone_dpi: u32) -> (u32, u32, u32) {
    let (vw, vh) = (view_w.max(200) as u64, view_h.max(200) as u64);
    let portrait = vh >= vw;
    let (long_src, short_src) = (vw.max(vh), vw.min(vh));
    let mut long_dst = align16_round((long_src.min(1920)) as u32).min(1920) as u64;
    let mut short_dst = align16_round(((long_dst * short_src + (long_src / 2)) / long_src) as u32) as u64;
    if short_dst < 544 {
        short_dst = 544;
        let scaled_long = ((short_dst * long_src + (short_src / 2)) / short_src).min(1920);
        long_dst = align16_round(scaled_long as u32).min(1920) as u64;
    }
    let (w, h) = if portrait { (short_dst as u32, long_dst as u32) } else { (long_dst as u32, short_dst as u32) };
    let eff_dpi = if phone_dpi == 0 { 420 } else { phone_dpi };
    let dpi_pct = if short_dst <= 760 {
        if eff_dpi >= 400 { 150 } else { 125 }
    } else if short_dst <= 1000 {
        if eff_dpi >= 520 { 175 } else { 150 }
    } else if eff_dpi >= 440 { 200 } else if eff_dpi >= 300 { 175 } else { 150 };
    (w, h, dpi_pct)
}

pub struct VirtualDisplaySession {
    handle: isize, monitor_guid: GUID, adapter_luid: LUID, target_id: u32,
    width: u32, height: u32, gdi_name: String,
    stop_ping: Arc<AtomicBool>, ping_thread: Option<JoinHandle<()>>,
}

impl VirtualDisplaySession {
    pub fn width(&self) -> u32 { self.width }
    pub fn height(&self) -> u32 { self.height }
    pub fn gdi_name(&self) -> &str { &self.gdi_name }

    pub fn create(peer_id: &str, client_label: &str, width: u32, height: u32, dpi_pct: u32, preferred_adapter_luid: Option<u64>) -> Result<Self, String> {
        let handle = open_vdd_handle()?;
        if let Err(e) = check_protocol_compatible(handle) { unsafe { CloseHandle(handle); } return Err(e); }
        if let Some(luid_u64) = preferred_adapter_luid.or_else(primary_dxgi_luid_u64) {
            let _ = ioctl_set_render_adapter(handle, u64_to_luid(luid_u64));
        }
        let monitor_guid = derive_client_guid(peer_id, client_label);
        if ioctl_remove_display(handle, &monitor_guid) { thread::sleep(Duration::from_millis(150)); }
        let added = match ioctl_add_display(handle, width, height, 60_000, monitor_guid, client_label, peer_id) {
            Ok(out) => out,
            Err(e) => { unsafe { CloseHandle(handle); } return Err(e); }
        };
        let wd_timeout = ioctl_get_watchdog(handle).map(|w| w.timeout).unwrap_or(3);
        let (stop_ping, h_raw) = (Arc::new(AtomicBool::new(false)), handle as isize);
        let ping_thread = if wd_timeout == 0 { None } else {
            let stop_bg = stop_ping.clone();
            let interval_ms = ((wd_timeout as u64) * 1000 / 3).clamp(200, 1000);
            thread::Builder::new().name("cmdlink-vdd-ping".into()).spawn(move || {
                while !stop_bg.load(Ordering::Acquire) {
                    let _ = ioctl_ping(h_raw as HANDLE);
                    let mut slept = 0u64;
                    while slept < interval_ms {
                        if stop_bg.load(Ordering::Acquire) { return; }
                        let chunk = (interval_ms - slept).min(100);
                        thread::sleep(Duration::from_millis(chunk));
                        slept += chunk;
                    }
                }
            }).ok()
        };
        match wait_and_configure_display(added, width, height, dpi_pct) {
            Ok(gdi_name) => Ok(Self {
                handle: h_raw, monitor_guid, adapter_luid: added.adapter_luid, target_id: added.target_id,
                width, height, gdi_name, stop_ping, ping_thread,
            }),
            Err(e) => {
                stop_ping.store(true, Ordering::Release);
                if let Some(th) = ping_thread { let _ = th.join(); }
                remove_and_wait_departure(handle, &monitor_guid, added);
                unsafe { CloseHandle(handle); }
                Err(e)
            }
        }
    }
}

impl Drop for VirtualDisplaySession {
    fn drop(&mut self) {
        self.stop_ping.store(true, Ordering::Release);
        if let Some(th) = self.ping_thread.take() { let _ = th.join(); }
        let h = self.handle as HANDLE;
        if !h.is_null() && h != INVALID_HANDLE_VALUE {
            let added = VirtualDisplayAddOut { adapter_luid: self.adapter_luid, target_id: self.target_id };
            remove_and_wait_departure(h, &self.monitor_guid, added);
            unsafe { CloseHandle(h); }
        }
    }
}

fn remove_and_wait_departure(handle: HANDLE, monitor_guid: &GUID, added: VirtualDisplayAddOut) {
    let _ = ioctl_remove_display(handle, monitor_guid);
    let dl = Instant::now() + Duration::from_millis(1200);
    while Instant::now() < dl && query_active_target(added).is_some() {
        thread::sleep(Duration::from_millis(40));
    }
    thread::sleep(Duration::from_millis(180));
}

fn open_vdd_handle() -> Result<HANDLE, String> {
    let paths = find_vdd_device_paths();
    if paths.is_empty() { return Err("SudoVDA virtual display driver is not installed".into()); }
    for pw in paths {
        let h = unsafe {
            CreateFileW(
                pw.as_ptr(), GENERIC_READ | GENERIC_WRITE, FILE_SHARE_READ | FILE_SHARE_WRITE,
                null(), OPEN_EXISTING, FILE_ATTRIBUTE_NORMAL, null_mut(),
            )
        };
        if !h.is_null() && h != INVALID_HANDLE_VALUE { return Ok(h); }
    }
    Err("Failed to open SudoVDA virtual display device".into())
}

unsafe fn dev_ioctl(h: HANDLE, code: u32, inp: *const c_void, in_sz: usize, out: *mut c_void, out_sz: usize) -> bool {
    let mut bytes = 0u32;
    DeviceIoControl(h, code, inp, in_sz as u32, out, out_sz as u32, &mut bytes, null_mut()) != 0
}

fn check_protocol_compatible(handle: HANDLE) -> Result<(), String> {
    let mut out = VirtualDisplayGetProtocolVersionOut::default();
    let ok = unsafe {
        dev_ioctl(handle, IOCTL_GET_PROTOCOL_VERSION, null(), 0, &mut out as *mut _ as *mut c_void, size_of::<VirtualDisplayGetProtocolVersionOut>())
    };
    if !ok { return Err("SudoVDA protocol check failed".into()); }
    if out.version.major != 0 || out.version.minor < 2 {
        return Err(format!("Incompatible SudoVDA protocol v{}.{}", out.version.major, out.version.minor));
    }
    Ok(())
}

fn ioctl_set_render_adapter(handle: HANDLE, luid: LUID) -> bool {
    let p = VirtualDisplaySetRenderAdapterParams { adapter_luid: luid };
    unsafe { dev_ioctl(handle, IOCTL_SET_RENDER_ADAPTER, &p as *const _ as *const c_void, size_of::<VirtualDisplaySetRenderAdapterParams>(), null_mut(), 0) }
}

fn ioctl_add_display(
    handle: HANDLE, width: u32, height: u32, refresh_mhz: u32, monitor_guid: GUID, label: &str, peer_id: &str,
) -> Result<VirtualDisplayAddOut, String> {
    let mut params = VirtualDisplayAddParams {
        width, height, refresh_rate: refresh_mhz, monitor_guid, device_name: [0u8; 14], serial_number: [0u8; 14],
    };
    copy_ascii13(&mut params.device_name, if label.trim().is_empty() { "CmdLinkPhone" } else { label });
    copy_ascii13(&mut params.serial_number, if peer_id.trim().is_empty() { "CMDLINK01" } else { peer_id });
    let mut out = VirtualDisplayAddOut::default();
    let ok = unsafe {
        dev_ioctl(handle, IOCTL_ADD_VIRTUAL_DISPLAY, &params as *const _ as *const c_void, size_of::<VirtualDisplayAddParams>(), &mut out as *mut _ as *mut c_void, size_of::<VirtualDisplayAddOut>())
    };
    if ok { Ok(out) } else { Err("Failed to add SudoVDA virtual display".into()) }
}

fn ioctl_remove_display(handle: HANDLE, monitor_guid: &GUID) -> bool {
    let p = VirtualDisplayRemoveParams { monitor_guid: *monitor_guid };
    unsafe { dev_ioctl(handle, IOCTL_REMOVE_VIRTUAL_DISPLAY, &p as *const _ as *const c_void, size_of::<VirtualDisplayRemoveParams>(), null_mut(), 0) }
}

fn ioctl_get_watchdog(handle: HANDLE) -> Option<WatchdogOut> {
    let mut out = WatchdogOut::default();
    let ok = unsafe { dev_ioctl(handle, IOCTL_GET_WATCHDOG, null(), 0, &mut out as *mut _ as *mut c_void, size_of::<WatchdogOut>()) };
    if ok { Some(out) } else { None }
}

fn ioctl_ping(handle: HANDLE) -> bool {
    unsafe { dev_ioctl(handle, IOCTL_DRIVER_PING, null(), 0, null_mut(), 0) }
}

fn copy_ascii13(dst: &mut [u8; 14], src: &str) {
    let mut n = 0usize;
    for b in src.bytes() {
        if n >= 13 { break; }
        if b.is_ascii_graphic() || b == b' ' { dst[n] = b; n += 1; }
    }
}

fn derive_client_guid(peer_id: &str, client_label: &str) -> GUID {
    let key = if !peer_id.trim().is_empty() { peer_id.trim() } else { client_label.trim() };
    let (mut h1, mut h2) = (0xcbf2_9ce4_8422_2325u64, 0xaf63_bd4c_8601_b7dfu64);
    for b in b"CmdLinkVDD:".iter().chain(key.as_bytes()) {
        h1 = (h1 ^ (*b as u64)).wrapping_mul(0x0100_0000_01b3);
        h2 = h2.wrapping_mul(0x0100_0000_01b3) ^ (*b as u64);
    }
    GUID::from_u128(((h1 as u128) << 64) | (h2 as u128))
}

#[inline]
fn u64_to_luid(v: u64) -> LUID { LUID { LowPart: (v & 0xFFFF_FFFF) as u32, HighPart: ((v >> 32) as u32) as i32 } }
#[inline]
fn luid_eq(a: LUID, b: LUID) -> bool { a.LowPart == b.LowPart && a.HighPart == b.HighPart }

fn primary_dxgi_luid_u64() -> Option<u64> {
    unsafe {
        let factory = CreateDXGIFactory1::<IDXGIFactory1>().ok()?;
        let desc = factory.EnumAdapters1(0).ok()?.GetDesc1().ok()?;
        Some(((desc.AdapterLuid.HighPart as u32 as u64) << 32) | (desc.AdapterLuid.LowPart as u64))
    }
}

fn wait_and_configure_display(added: VirtualDisplayAddOut, width: u32, height: u32, dpi_pct: u32) -> Result<String, String> {
    let (start, mut last_activate) = (Instant::now(), Instant::now());
    while start.elapsed() < Duration::from_millis(4500) {
        if let Some((src_adapter, src_id, gdi_name, cloned)) = query_active_target(added) {
            if !cloned {
                ensure_virtual_resolution(&gdi_name, added, width, height);
                for attempt in 0..3 {
                    if apply_monitor_dpi(src_adapter, src_id, dpi_pct) { break; }
                    if attempt < 2 { thread::sleep(Duration::from_millis(120)); }
                }
                center_cursor_on_monitor(&gdi_name);
                return Ok(gdi_name);
            }
        }
        if last_activate.elapsed() >= Duration::from_millis(400) {
            last_activate = Instant::now();
            let _ = activate_extended_path(added);
        }
        thread::sleep(Duration::from_millis(60));
    }
    Err("Virtual display did not activate in Windows Display Manager".into())
}

fn query_active_target(added: VirtualDisplayAddOut) -> Option<(LUID, u32, String, bool)> {
    let (paths, _) = query_paths(QDC_ONLY_ACTIVE_PATHS)?;
    let p = paths.iter().find(|p| luid_eq(p.targetInfo.adapterId, added.adapter_luid) && p.targetInfo.id == added.target_id)?;
    let cloned = paths.iter().any(|o| {
        !(luid_eq(o.targetInfo.adapterId, p.targetInfo.adapterId) && o.targetInfo.id == p.targetInfo.id)
            && luid_eq(o.sourceInfo.adapterId, p.sourceInfo.adapterId)
            && o.sourceInfo.id == p.sourceInfo.id
    });
    Some((p.sourceInfo.adapterId, p.sourceInfo.id, get_source_gdi_name(p.sourceInfo.adapterId, p.sourceInfo.id)?, cloned))
}

fn query_paths(flags: u32) -> Option<(Vec<DISPLAYCONFIG_PATH_INFO>, Vec<DISPLAYCONFIG_MODE_INFO>)> {
    unsafe {
        let (mut p_cnt, mut m_cnt) = (0u32, 0u32);
        if GetDisplayConfigBufferSizes(flags, &mut p_cnt, &mut m_cnt) != 0 { return None; }
        let (mut paths, mut modes) = (vec![DISPLAYCONFIG_PATH_INFO::default(); p_cnt as usize], vec![DISPLAYCONFIG_MODE_INFO::default(); m_cnt as usize]);
        if QueryDisplayConfig(flags, &mut p_cnt, paths.as_mut_ptr(), &mut m_cnt, modes.as_mut_ptr(), null_mut()) != 0 { return None; }
        paths.truncate(p_cnt as usize); modes.truncate(m_cnt as usize);
        Some((paths, modes))
    }
}

fn get_source_gdi_name(adapter_id: LUID, source_id: u32) -> Option<String> {
    unsafe {
        let mut src = DISPLAYCONFIG_SOURCE_DEVICE_NAME {
            header: DISPLAYCONFIG_DEVICE_INFO_HEADER {
                r#type: DISPLAYCONFIG_DEVICE_INFO_GET_SOURCE_NAME, size: size_of::<DISPLAYCONFIG_SOURCE_DEVICE_NAME>() as u32,
                adapterId: adapter_id, id: source_id,
            },
            viewGdiDeviceName: [0u16; 32],
        };
        if DisplayConfigGetDeviceInfo(&mut src.header) != 0 { return None; }
        let len = src.viewGdiDeviceName.iter().position(|&c| c == 0).unwrap_or(32);
        let name = String::from_utf16_lossy(&src.viewGdiDeviceName[..len]);
        if name.is_empty() { None } else { Some(name) }
    }
}

fn activate_extended_path(added: VirtualDisplayAddOut) -> bool {
    if let Some((all_paths, modes)) = query_paths(QDC_ALL_PATHS) {
        let mut new_paths: Vec<DISPLAYCONFIG_PATH_INFO> = all_paths.iter()
            .filter(|p| (p.flags & DISPLAYCONFIG_PATH_ACTIVE) != 0)
            .filter(|p| !(luid_eq(p.targetInfo.adapterId, added.adapter_luid) && p.targetInfo.id == added.target_id))
            .copied().collect();
        let cand = all_paths.iter().find(|p| {
            luid_eq(p.targetInfo.adapterId, added.adapter_luid) && p.targetInfo.id == added.target_id && p.targetInfo.targetAvailable != 0
                && !new_paths.iter().any(|a| luid_eq(a.sourceInfo.adapterId, p.sourceInfo.adapterId) && a.sourceInfo.id == p.sourceInfo.id)
        });
        if let Some(mut vp) = cand.copied() {
            vp.flags = DISPLAYCONFIG_PATH_ACTIVE;
            vp.sourceInfo.Anonymous.modeInfoIdx = DISPLAYCONFIG_PATH_MODE_IDX_INVALID;
            vp.targetInfo.Anonymous.modeInfoIdx = DISPLAYCONFIG_PATH_MODE_IDX_INVALID;
            new_paths.push(vp);
            if unsafe {
                SetDisplayConfig(
                    new_paths.len() as u32, new_paths.as_ptr(), modes.len() as u32, modes.as_ptr(),
                    SDC_APPLY | SDC_USE_SUPPLIED_DISPLAY_CONFIG | SDC_ALLOW_CHANGES,
                ) == 0
            } {
                return true;
            }
        }
    }
    unsafe { SetDisplayConfig(0, null(), 0, null(), SDC_TOPOLOGY_EXTEND | SDC_APPLY) == 0 }
}

fn current_gdi_devmode(gdi_w: &[u16]) -> Option<DEVMODEW> {
    unsafe {
        let mut dm: DEVMODEW = zeroed();
        dm.dmSize = size_of::<DEVMODEW>() as u16;
        if EnumDisplaySettingsW(gdi_w.as_ptr(), ENUM_CURRENT_SETTINGS, &mut dm) != 0 { Some(dm) } else { None }
    }
}

fn set_display_config_res(added: VirtualDisplayAddOut, width: u32, height: u32) -> bool {
    let Some((paths, mut modes)) = query_paths(QDC_ONLY_ACTIVE_PATHS) else { return false; };
    let Some(p) = paths.iter().find(|p| luid_eq(p.targetInfo.adapterId, added.adapter_luid) && p.targetInfo.id == added.target_id) else { return false; };
    let s_idx = unsafe { p.sourceInfo.Anonymous.modeInfoIdx } as usize;
    let m_idx = if s_idx < modes.len() && modes[s_idx].infoType == DISPLAYCONFIG_MODE_INFO_TYPE_SOURCE {
        Some(s_idx)
    } else {
        modes.iter().position(|m| m.infoType == DISPLAYCONFIG_MODE_INFO_TYPE_SOURCE && luid_eq(m.adapterId, p.sourceInfo.adapterId) && m.id == p.sourceInfo.id)
    };
    let Some(idx) = m_idx else { return false; };
    modes[idx].Anonymous.sourceMode.width = width;
    modes[idx].Anonymous.sourceMode.height = height;
    unsafe { SetDisplayConfig(paths.len() as u32, paths.as_ptr(), modes.len() as u32, modes.as_ptr(), SDC_APPLY | SDC_USE_SUPPLIED_DISPLAY_CONFIG | SDC_ALLOW_CHANGES) == 0 }
}

fn ensure_virtual_resolution(gdi_name: &str, added: VirtualDisplayAddOut, width: u32, height: u32) {
    let gdi_w = wide(gdi_name);
    let Some(mut dm) = current_gdi_devmode(&gdi_w) else { return; };
    if (dm.dmPelsWidth, dm.dmPelsHeight) == (width, height) && unsafe { dm.Anonymous1.Anonymous2.dmDisplayOrientation } == DMDO_DEFAULT { return; }
    dm.dmPelsWidth = width; dm.dmPelsHeight = height;
    dm.Anonymous1.Anonymous2.dmDisplayOrientation = DMDO_DEFAULT;
    dm.dmDisplayFrequency = 60;
    dm.dmFields = DM_PELSWIDTH | DM_PELSHEIGHT | DM_DISPLAYORIENTATION | DM_DISPLAYFREQUENCY;
    let rc = unsafe { ChangeDisplaySettingsExW(gdi_w.as_ptr(), &dm, null_mut(), 0, null()) };
    if rc == DISP_CHANGE_SUCCESSFUL && current_gdi_devmode(&gdi_w).map(|c| (c.dmPelsWidth, c.dmPelsHeight) == (width, height)).unwrap_or(false) { return; }
    if set_display_config_res(added, width, height) {
        let _ = current_gdi_devmode(&gdi_w).map(|c| (c.dmPelsWidth, c.dmPelsHeight) == (width, height));
    }
}

fn center_cursor_on_monitor(gdi_name: &str) {
    let gdi_w = wide(gdi_name);
    if let Some(dm) = current_gdi_devmode(&gdi_w) {
        if dm.dmPelsWidth > 0 && dm.dmPelsHeight > 0 {
            let pos = unsafe { dm.Anonymous1.Anonymous2.dmPosition };
            let _ = crate::session_broker::switch_thread_to_input_desktop();
            unsafe { let _ = SetCursorPos(pos.x + (dm.dmPelsWidth as i32) / 2, pos.y + (dm.dmPelsHeight as i32) / 2); }
        }
    }
}

fn apply_monitor_dpi(adapter_id: LUID, source_id: u32, target_pct: u32) -> bool {
    let Some((min_pct, max_pct, rec_idx, cur_rel)) = query_dpi_scale_info(adapter_id, source_id) else { return false; };
    let clamped = target_pct.clamp(min_pct, max_pct);
    let target_idx = DPI_VALS.iter().enumerate().min_by_key(|(_, &v)| v.abs_diff(clamped)).map(|(i, _)| i as i32).unwrap_or(rec_idx);
    let scale_rel = target_idx - rec_idx;
    if scale_rel == cur_rel { return true; }
    let set_pkt = DisplayConfigSourceDpiScaleSet {
        header: DISPLAYCONFIG_DEVICE_INFO_HEADER { r#type: DISPLAYCONFIG_DEVICE_INFO_SET_DPI_SCALE, size: size_of::<DisplayConfigSourceDpiScaleSet>() as u32, adapterId: adapter_id, id: source_id },
        scale_rel,
    };
    unsafe { DisplayConfigSetDeviceInfo(&set_pkt.header) == 0 }
}

fn query_dpi_scale_info(adapter_id: LUID, source_id: u32) -> Option<(u32, u32, i32, i32)> {
    let mut pkt = DisplayConfigSourceDpiScaleGet {
        header: DISPLAYCONFIG_DEVICE_INFO_HEADER { r#type: DISPLAYCONFIG_DEVICE_INFO_GET_DPI_SCALE, size: size_of::<DisplayConfigSourceDpiScaleGet>() as u32, adapterId: adapter_id, id: source_id },
        ..Default::default()
    };
    if unsafe { DisplayConfigGetDeviceInfo(&mut pkt.header) } != 0 { return None; }
    let (rec_idx, max_idx) = (-pkt.min_scale_rel, -pkt.min_scale_rel + pkt.max_scale_rel);
    if rec_idx < 0 || max_idx < 0 || (max_idx as usize) >= DPI_VALS.len() { return None; }
    Some((DPI_VALS[0], DPI_VALS[max_idx as usize], rec_idx, pkt.cur_scale_rel))
}

pub fn query_gdi_dpi_pct(gdi_name: &str) -> u16 {
    let Some((paths, _)) = query_paths(QDC_ONLY_ACTIVE_PATHS) else { return 0; };
    for p in paths {
        if get_source_gdi_name(p.sourceInfo.adapterId, p.sourceInfo.id).map(|n| n.eq_ignore_ascii_case(gdi_name)).unwrap_or(false) {
            if let Some((_, _, rec_idx, cur_rel)) = query_dpi_scale_info(p.sourceInfo.adapterId, p.sourceInfo.id) {
                return DPI_VALS[(rec_idx + cur_rel).clamp(0, (DPI_VALS.len() - 1) as i32) as usize] as u16;
            }
        }
    }
    0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_ioctl_codes_and_struct_sizes() {
        assert_eq!(IOCTL_ADD_VIRTUAL_DISPLAY, 0x0022_2000);
        assert_eq!(IOCTL_REMOVE_VIRTUAL_DISPLAY, 0x0022_2004);
        assert_eq!(IOCTL_SET_RENDER_ADAPTER, 0x0022_2008);
        assert_eq!(IOCTL_GET_WATCHDOG, 0x0022_200C);
        assert_eq!(IOCTL_DRIVER_PING, 0x0022_2220);
        assert_eq!(IOCTL_GET_PROTOCOL_VERSION, 0x0022_23FC);
        assert_eq!(size_of::<VirtualDisplayAddParams>(), 56);
        assert_eq!(size_of::<WatchdogOut>(), 8);
        assert_eq!(size_of::<DisplayConfigSourceDpiScaleSet>(), 24);
    }

    #[test]
    fn test_compute_phone_virtual_mode_profiles() {
        let (w1, h1, d1) = compute_phone_virtual_mode(1080, 2400, 420);
        assert_eq!((w1, h1, d1, w1 % 16, h1 % 16), (864, 1920, 150, 0, 0));
        let (w2, h2, d2) = compute_phone_virtual_mode(2400, 1080, 420);
        assert_eq!((w2, h2, d2, w2 % 16, h2 % 16), (1920, 864, 150, 0, 0));
        let (w3, h3, d3) = compute_phone_virtual_mode(720, 1600, 320);
        assert_eq!((w3, h3, d3, w3 % 16, h3 % 16), (720, 1600, 125, 0, 0));
        let (w4, h4, d4) = compute_phone_virtual_mode(1440, 3200, 560);
        assert_eq!((w4, h4, d4, w4 % 16, h4 % 16), (864, 1920, 175, 0, 0));
        for (vw, vh) in [(1081, 2341), (1080, 2340), (1220, 2712), (400, 900), (200, 200), (2560, 1600)] {
            let (w, h, dpi) = compute_phone_virtual_mode(vw, vh, 440);
            assert_eq!((w % 16, h % 16), (0, 0));
            assert!(w.max(h) <= 1920 && w.min(h) >= 544 && [125, 150, 175, 200].contains(&dpi));
        }
    }
}
