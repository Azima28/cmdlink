use crate::autostart::{detect_startup_mode, install_autostart, uninstall_autostart, wide, StartupMode};
use crate::config::{config_dir, detect_lan_ip, HostConfig};
use crate::iroh_tunnel::IrohStatus;
use crate::pair_draw::{paint_control_center, CardSnapshot, FontPack, UiAction};
use crate::tailscale::{
    invalidate_tailscale_cache, probe_tailscale_status_fresh, TailscaleInfo, WM_TS_UPDATE,
};
use crate::trust::{self, HostSecurityPolicy};
use crate::win_tasks::{elevate_self, invalidate_boot_task_cache, ElevatedOp};
use qrcode::{Color as QrColor, QrCode};
use std::ptr::null;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock, RwLock};
use std::time::{Duration, Instant};
use windows_sys::Win32::Foundation::{HWND, POINT, RECT};
use windows_sys::Win32::Graphics::Gdi::{
    BeginPaint, BitBlt, CreateCompatibleBitmap, CreateCompatibleDC, DeleteDC, DeleteObject,
    EndPaint, InvalidateRect, SelectObject, PAINTSTRUCT, SRCCOPY,
};
use windows_sys::Win32::UI::Shell::{
    Shell_NotifyIconW, NIF_ICON, NIF_MESSAGE, NIF_TIP, NIM_MODIFY, NOTIFYICONDATAW,
};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    GetKeyState, VK_LEFT, VK_RETURN, VK_RIGHT, VK_SHIFT, VK_SPACE, VK_TAB,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, CreatePopupMenu, DestroyMenu, GetClientRect, GetCursorPos, GetSystemMetrics,
    IsWindowVisible, PostMessageW, SetForegroundWindow, ShowWindow, SystemParametersInfoW,
    TrackPopupMenu, HICON, MF_SEPARATOR, MF_STRING, SM_CXSCREEN, SM_CYSCREEN, SPI_GETWORKAREA,
    SW_RESTORE, SW_SHOW, TPM_BOTTOMALIGN, TPM_LEFTALIGN, WM_APP,
};

pub const WM_TRAY: u32 = WM_APP + 1;
pub const WM_BG_DONE: u32 = WM_APP + 3;
pub const TIMER_REFRESH: usize = 101;
pub const TIMER_FLASH: usize = 102;
pub const ID_MENU_SHOW: usize = 2001;
pub const ID_MENU_COPY: usize = 2002;
pub const ID_MENU_NEW_PIN: usize = 2003;
pub const ID_MENU_EXIT: usize = 2004;

pub struct UiState {
    pub cfg: Arc<RwLock<HostConfig>>,
    pub iroh: Arc<RwLock<IrohStatus>>,
    pub active_tab: usize,
    pub lan_ip: String,
    pub ts_info: TailscaleInfo,
    pub startup_mode: StartupMode,
    pub qr_width: usize,
    pub qr_modules: Vec<bool>,
    pub last_pair_uri: String,
    pub last_tray_tip: String,
    pub last_bg_refresh: Instant,
    pub last_tray_refresh: Instant,
    pub hit_rects: Vec<(UiAction, RECT)>,
    pub hover: Option<UiAction>,
    pub focused: Option<UiAction>,
    pub flash_msg: Option<(String, Instant)>,
    pub startup_feedback: Option<(String, bool, Instant)>,
    pub security: HostSecurityPolicy,
    pub security_feedback: Option<(String, bool, Instant)>,
    pub vdd_installed: bool,
    pub vdd_busy: bool,
    pub icon: isize,
    pub fonts: FontPack,
    pub companion_mode: bool,
    pub session_label: String,
}

impl UiState {
    pub fn refresh_qr_only(&mut self) -> bool {
        self.lan_ip = detect_lan_ip();
        let uri = self.current_pair_uri();
        if uri == self.last_pair_uri && self.qr_width > 0 {
            return false;
        }
        if let Ok(code) = QrCode::new(uri.as_bytes()) {
            let w = code.width();
            let mut mods = Vec::with_capacity(w * w);
            for y in 0..w {
                for x in 0..w {
                    mods.push(code[(x, y)] == QrColor::Dark);
                }
            }
            self.qr_width = w;
            self.qr_modules = mods;
            self.last_pair_uri = uri;
            return true;
        }
        false
    }

    pub fn current_pair_uri(&self) -> String {
        let ir = self.iroh.read().unwrap().clone();
        self.cfg
            .read()
            .unwrap()
            .pair_uri(&ir.node_id, &ir.relay_url, &self.lan_ip, self.ts_info.ip.as_deref())
    }
}

pub static UI_STATE: OnceLock<Mutex<UiState>> = OnceLock::new();
static PROBE_IN_FLIGHT: AtomicBool = AtomicBool::new(false);

pub fn trigger_bg_refresh(hwnd: HWND) {
    if PROBE_IN_FLIGHT.swap(true, Ordering::SeqCst) {
        return;
    }
    if let Some(lock) = UI_STATE.get() {
        lock.lock().unwrap().last_bg_refresh = Instant::now();
    }
    let hwnd_raw = hwnd as isize;
    std::thread::spawn(move || {
        let (ts, mode, vdd) = (
            probe_tailscale_status_fresh(),
            detect_startup_mode(),
            crate::rd_vdd::is_vdd_installed(),
        );
        if let Some(lock) = UI_STATE.get() {
            let mut st = lock.lock().unwrap();
            st.ts_info = ts;
            st.startup_mode = mode;
            st.vdd_installed = vdd;
            st.session_label = crate::win_wts::current_session_badge();
            st.refresh_qr_only();
        }
        PROBE_IN_FLIGHT.store(false, Ordering::SeqCst);
        unsafe {
            if hwnd_raw != 0 {
                PostMessageW(hwnd_raw as HWND, WM_TS_UPDATE, 0, 0);
            }
        }
    });
}

pub fn spawn_vdd_action(hwnd: HWND, install: bool) {
    let Some(lock) = UI_STATE.get() else { return };
    {
        let mut st = lock.lock().unwrap();
        if st.vdd_busy { return; }
        st.vdd_busy = true;
        st.security_feedback = Some((
            if install { "Installing SudoVDA (waiting for Admin UAC)..." } else { "Removing SudoVDA (waiting for Admin UAC)..." }.into(),
            false,
            Instant::now() + Duration::from_secs(60),
        ));
    }
    unsafe { if !hwnd.is_null() { InvalidateRect(hwnd, null(), 0); } }
    let hwnd_raw = hwnd as isize;
    let dir = config_dir();
    std::thread::spawn(move || {
        let op = if install { ElevatedOp::InstallVirtualDisplay } else { ElevatedOp::RemoveVirtualDisplay };
        let res = elevate_self(hwnd_raw as HWND, op, &dir);
        let vdd_now = crate::rd_vdd::is_vdd_installed();
        if let Some(lock) = UI_STATE.get() {
            let mut st = lock.lock().unwrap();
            st.vdd_busy = false;
            st.vdd_installed = vdd_now;
            let until = Instant::now() + Duration::from_secs(10);
            st.security_feedback = Some(match res {
                Ok(()) => (
                    if install { "Phone Virtual Display installed and ready." } else { "Phone Virtual Display removed." }.into(),
                    false,
                    until,
                ),
                Err(e) => (e, true, until),
            });
        }
        unsafe { if hwnd_raw != 0 { PostMessageW(hwnd_raw as HWND, WM_BG_DONE, 0, 0); } }
    });
}

pub fn spawn_uac_action(
    hwnd: HWND,
    op: ElevatedOp,
    ok_msg: &'static str,
    also_login: Option<bool>,
) {
    let hwnd_raw = hwnd as isize;
    let dir = config_dir();
    if let Some(lock) = UI_STATE.get() {
        let mut st = lock.lock().unwrap();
        st.startup_feedback = Some((
            "Applying change (waiting for Admin UAC)...".into(),
            false,
            Instant::now() + Duration::from_secs(30),
        ));
    }
    unsafe {
        if !hwnd.is_null() {
            InvalidateRect(hwnd, null(), 0);
        }
    }
    std::thread::spawn(move || {
        let mut res = elevate_self(hwnd_raw as HWND, op, &dir);
        if res.is_ok() {
            if op == ElevatedOp::InstallBootTask {
                // Also remove interactive user's HKCU Run entry in case UAC elevated to another admin account
                let _ = uninstall_autostart();
            }
            if let Some(enable_login) = also_login {
                res = if enable_login {
                    install_autostart().map(|_| ())
                } else {
                    uninstall_autostart()
                };
            }
        }
        invalidate_tailscale_cache();
        invalidate_boot_task_cache();
        let (ts, mode) = (probe_tailscale_status_fresh(), detect_startup_mode());
        if let Some(lock) = UI_STATE.get() {
            let mut st = lock.lock().unwrap();
            st.ts_info = ts;
            st.startup_mode = mode;
            st.refresh_qr_only();
            let until = Instant::now() + Duration::from_secs(10);
            st.startup_feedback = Some(match res {
                Ok(()) => (ok_msg.into(), false, until),
                Err(e) => (e, true, until),
            });
        }
        unsafe {
            if hwnd_raw != 0 {
                PostMessageW(hwnd_raw as HWND, WM_BG_DONE, 0, 0);
            }
        }
    });
}

pub unsafe fn add_or_update_tray(hwnd: HWND, icon: HICON, action: u32) {
    let tip = if let Some(lock) = UI_STATE.get() {
        let mut st = lock.lock().unwrap();
        let next_tip = {
            let c = st.cfg.read().unwrap();
            let tag = if st.iroh.read().unwrap().ready {
                "Iroh Ready"
            } else {
                "Starting"
            };
            format!("CmdLink {} | {}:{} | PIN {}", tag, st.lan_ip, c.port, c.pin)
        };
        if action == NIM_MODIFY && st.last_tray_tip == next_tip {
            return;
        }
        st.last_tray_tip = next_tip.clone();
        next_tip
    } else {
        "CmdLink Host".into()
    };

    let mut nid: NOTIFYICONDATAW = std::mem::zeroed();
    nid.cbSize = std::mem::size_of::<NOTIFYICONDATAW>() as u32;
    nid.hWnd = hwnd;
    nid.uID = 1;
    nid.uFlags = NIF_MESSAGE | NIF_ICON | NIF_TIP;
    nid.uCallbackMessage = WM_TRAY;
    nid.hIcon = icon;
    for (i, u) in tip.encode_utf16().take(127).enumerate() {
        nid.szTip[i] = u;
    }
    Shell_NotifyIconW(action, &nid);
}

pub unsafe fn show_window_front(hwnd: HWND) {
    if let Some(lock) = UI_STATE.get() {
        let icon = {
            let mut st = lock.lock().unwrap();
            st.refresh_qr_only();
            st.icon as HICON
        };
        add_or_update_tray(hwnd, icon, NIM_MODIFY);
    }
    trigger_bg_refresh(hwnd);
    ShowWindow(hwnd, SW_RESTORE);
    ShowWindow(hwnd, SW_SHOW);
    SetForegroundWindow(hwnd);
    InvalidateRect(hwnd, null(), 0);
}

pub unsafe fn handle_refresh_timer(hwnd: HWND) {
    let Some(lock) = UI_STATE.get() else { return };
    if IsWindowVisible(hwnd) == 0 {
        let should_tray = {
            let mut st = lock.lock().unwrap();
            if st.last_tray_refresh.elapsed() >= Duration::from_secs(30) {
                st.last_tray_refresh = Instant::now();
                st.lan_ip = detect_lan_ip();
                true
            } else {
                false
            }
        };
        if should_tray {
            let icon = lock.lock().unwrap().icon as HICON;
            add_or_update_tray(hwnd, icon, NIM_MODIFY);
        }
        return;
    }

    let (icon, due_bg) = {
        let mut st = lock.lock().unwrap();
        st.refresh_qr_only();
        if st.active_tab == 1 {
            st.security = trust::policy_snapshot();
            st.vdd_installed = crate::rd_vdd::is_vdd_installed();
        }
        let due = st.last_bg_refresh.elapsed() >= Duration::from_secs(10);
        (st.icon as HICON, due)
    };
    add_or_update_tray(hwnd, icon, NIM_MODIFY);
    InvalidateRect(hwnd, null(), 0);
    if due_bg {
        trigger_bg_refresh(hwnd);
    }
}

pub fn hit_test(rects: &[(UiAction, RECT)], x: i32, y: i32) -> Option<UiAction> {
    rects
        .iter()
        .rev()
        .find(|(_, r)| x >= r.left && x <= r.right && y >= r.top && y <= r.bottom)
        .map(|(a, _)| *a)
}

pub unsafe fn centered_workarea_pos(full_w: i32, full_h: i32) -> (i32, i32) {
    let mut wa: RECT = std::mem::zeroed();
    if SystemParametersInfoW(SPI_GETWORKAREA, 0, &mut wa as *mut RECT as *mut _, 0) != 0 {
        let x = (wa.left + ((wa.right - wa.left) - full_w) / 2).max(wa.left + 8);
        let y = (wa.top + ((wa.bottom - wa.top) - full_h) / 2).max(wa.top + 8);
        return (x, y);
    }
    let x = ((GetSystemMetrics(SM_CXSCREEN) - full_w) / 2).max(8);
    let y = ((GetSystemMetrics(SM_CYSCREEN) - full_h) / 2).max(8);
    (x, y)
}

pub enum KeyCmd {
    Repaint,
    Activate(UiAction),
    Unhandled,
}

pub unsafe fn process_keydown(vk: u16) -> KeyCmd {
    let Some(lock) = UI_STATE.get() else {
        return KeyCmd::Unhandled;
    };
    let mut st = lock.lock().unwrap();
    if vk == VK_TAB {
        if !st.hit_rects.is_empty() {
            let shift = GetKeyState(VK_SHIFT as i32) < 0;
            let cur = st.focused.and_then(|f| st.hit_rects.iter().position(|(a, _)| *a == f));
            let len = st.hit_rects.len();
            let next = match (cur, shift) {
                (None, false) => 0,
                (None, true) => len - 1,
                (Some(i), false) => (i + 1) % len,
                (Some(0), true) => len - 1,
                (Some(i), true) => i - 1,
            };
            st.focused = Some(st.hit_rects[next].0);
        }
        return KeyCmd::Repaint;
    }
    if vk == VK_RETURN || vk == VK_SPACE {
        if let Some(act) = st.focused.filter(|f| st.hit_rects.iter().any(|(a, _)| a == f)) {
            return KeyCmd::Activate(act);
        }
        return KeyCmd::Repaint;
    }
    if vk == VK_LEFT || vk == VK_RIGHT {
        if let Some(UiAction::Tab(t)) = st.focused {
            let next = if vk == VK_LEFT { (t + 3) % 4 } else { (t + 1) % 4 };
            st.focused = Some(UiAction::Tab(next));
            return KeyCmd::Activate(UiAction::Tab(next));
        }
        return KeyCmd::Repaint;
    }
    KeyCmd::Unhandled
}

pub unsafe fn show_tray_menu(hwnd: HWND) {
    let menu = CreatePopupMenu();
    if menu.is_null() {
        return;
    }
    AppendMenuW(menu, MF_STRING, ID_MENU_SHOW, wide("Show Control Center").as_ptr());
    AppendMenuW(menu, MF_STRING, ID_MENU_COPY, wide("Copy Pair Link").as_ptr());
    AppendMenuW(menu, MF_STRING, ID_MENU_NEW_PIN, wide("Generate New PIN").as_ptr());
    AppendMenuW(menu, MF_SEPARATOR, 0, null());
    AppendMenuW(menu, MF_STRING, ID_MENU_EXIT, wide("Exit CmdLink").as_ptr());
    let mut pt: POINT = std::mem::zeroed();
    GetCursorPos(&mut pt);
    SetForegroundWindow(hwnd);
    TrackPopupMenu(menu, TPM_LEFTALIGN | TPM_BOTTOMALIGN, pt.x, pt.y, 0, hwnd, null());
    DestroyMenu(menu);
}

pub unsafe fn paint_window(hwnd: HWND) {
    let mut ps: PAINTSTRUCT = std::mem::zeroed();
    let screen_dc = BeginPaint(hwnd, &mut ps);
    let mut cr: RECT = std::mem::zeroed();
    GetClientRect(hwnd, &mut cr);
    let (w, h) = ((cr.right - cr.left).max(1), (cr.bottom - cr.top).max(1));
    let mem_dc = CreateCompatibleDC(screen_dc);
    let bmp = CreateCompatibleBitmap(screen_dc, w, h);
    let old_bmp = SelectObject(mem_dc, bmp as _);

    if let Some(lock) = UI_STATE.get() {
        let mut st = lock.lock().unwrap();
        let cfg = st.cfg.read().unwrap().clone();
        let ir = st.iroh.read().unwrap().clone();
        let now = Instant::now();
        let flash = st
            .flash_msg
            .as_ref()
            .and_then(|(m, t)| if now < *t { Some(m.as_str()) } else { None });
        let fb = st
            .startup_feedback
            .as_ref()
            .and_then(|(m, err, t)| if now < *t { Some((m.as_str(), *err)) } else { None });
        let sec_fb = st
            .security_feedback
            .as_ref()
            .and_then(|(m, err, t)| if now < *t { Some((m.as_str(), *err)) } else { None });
        let mut hits = Vec::with_capacity(16);
        let snap = CardSnapshot {
            active_tab: st.active_tab,
            host_name: &cfg.host_name,
            lan_ip: &st.lan_ip,
            port: cfg.port,
            pin: &cfg.pin,
            iroh_node_id: &ir.node_id,
            iroh_ready: ir.ready,
            iroh_error: ir.error.as_deref(),
            qr_width: st.qr_width,
            qr_modules: &st.qr_modules,
            hover: st.hover,
            focused: st.focused,
            flash_msg: flash,
            startup_mode: st.startup_mode,
            startup_feedback: fb,
            ts: &st.ts_info,
            security: &st.security,
            security_feedback: sec_fb,
            vdd_installed: st.vdd_installed,
            vdd_busy: st.vdd_busy,
            companion_mode: st.companion_mode,
            session_label: &st.session_label,
        };
        paint_control_center(mem_dc, cr, &snap, &st.fonts, &mut hits);
        st.hit_rects = hits;
    }

    BitBlt(screen_dc, 0, 0, w, h, mem_dc, 0, 0, SRCCOPY);
    SelectObject(mem_dc, old_bmp);
    DeleteObject(bmp as _);
    DeleteDC(mem_dc);
    EndPaint(hwnd, &ps);
}
