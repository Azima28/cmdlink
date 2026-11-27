use crate::autostart::{
    copy_to_clipboard, create_cmdlink_icon, detect_startup_mode, uninstall_autostart, wide,
    StartupMode, PAIR_WINDOW_CLASS, WM_SHOW_PAIR,
};
use crate::config::{config_dir, detect_lan_ip, generate_pin, HostConfig};
use crate::iroh_tunnel::IrohStatus;
use crate::manager::SessionManager;
use crate::pair_draw::{FontPack, UiAction};
use crate::pair_state::{
    add_or_update_tray, centered_workarea_pos, handle_refresh_timer, hit_test, paint_window,
    process_keydown, show_tray_menu, show_window_front, spawn_uac_action, spawn_vdd_action,
    trigger_bg_refresh, KeyCmd, UiState, ID_MENU_COPY, ID_MENU_EXIT, ID_MENU_NEW_PIN, ID_MENU_SHOW,
    TIMER_FLASH, TIMER_REFRESH, UI_STATE, WM_BG_DONE, WM_TRAY,
};
use crate::tailscale::{
    invalidate_tailscale_cache, open_tailscale_login, start_auto_install, TailscaleInfo,
    WM_TS_UPDATE,
};
use crate::trust;
use crate::win_tasks::{is_boot_task_installed, ElevatedOp};
use std::ptr::{null, null_mut};
use std::sync::atomic::{AtomicBool, AtomicIsize, AtomicU32, Ordering};
use std::sync::{Arc, Mutex, RwLock};
use std::time::{Duration, Instant};
use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows_sys::Win32::Graphics::Gdi::InvalidateRect;
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::VK_ESCAPE;
use windows_sys::Win32::UI::Shell::{Shell_NotifyIconW, NIM_ADD, NIM_DELETE, NIM_MODIFY, NOTIFYICONDATAW};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    ChangeWindowMessageFilterEx, CreateWindowExW, DefWindowProcW, DispatchMessageW, GetMessageW,
    IsWindowVisible, KillTimer, LoadCursorW, PostMessageW, PostQuitMessage, RegisterClassW,
    RegisterWindowMessageW, SetCursor, SetForegroundWindow, SetTimer, SetWindowPos, ShowWindow,
    TranslateMessage, CS_HREDRAW, CS_VREDRAW, HICON, IDC_ARROW, IDC_HAND, MSG, MSGFLT_ALLOW,
    SWP_NOACTIVATE, SWP_NOZORDER, SW_HIDE, SW_SHOW, WM_APP, WM_CLOSE, WM_COMMAND, WM_DESTROY,
    WM_DPICHANGED, WM_ERASEBKGND, WM_KEYDOWN, WM_LBUTTONDBLCLK, WM_LBUTTONDOWN, WM_LBUTTONUP,
    WM_MOUSEMOVE, WM_PAINT, WM_RBUTTONUP, WM_TIMER, WNDCLASSW, WS_CAPTION, WS_MINIMIZEBOX,
    WS_OVERLAPPED, WS_SYSMENU,
};

const WIN_W: i32 = 472;
const WIN_H: i32 = 568;
const DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2: isize = -4;
const WM_SWITCH_SESSION: u32 = WM_APP + 10;
static USER_EXIT_REQUESTED: AtomicBool = AtomicBool::new(false);
static SWITCH_EXIT_REQUESTED: AtomicBool = AtomicBool::new(false);
static PAIR_HWND: AtomicIsize = AtomicIsize::new(0);
static TASKBAR_CREATED_MSG: AtomicU32 = AtomicU32::new(0);

pub fn request_switch_session_exit() -> bool {
    let raw = PAIR_HWND.load(Ordering::Acquire);
    if raw == 0 { return false; }
    SWITCH_EXIT_REQUESTED.store(true, Ordering::Release);
    unsafe { PostMessageW(raw as HWND, WM_SWITCH_SESSION, 0, 0) != 0 }
}

#[link(name = "dwmapi")]
extern "system" {
    fn DwmSetWindowAttribute(
        hwnd: HWND, dw_attribute: u32, pv_attribute: *const core::ffi::c_void, cb_attribute: u32,
    ) -> i32;
}

#[link(name = "user32")]
extern "system" {
    fn SetProcessDpiAwarenessContext(value: isize) -> i32;
    fn GetDpiForSystem() -> u32;
    fn GetDpiForWindow(hwnd: HWND) -> u32;
    fn AdjustWindowRectExForDpi(
        lp_rect: *mut RECT, dw_style: u32, b_menu: i32, dw_ex_style: u32, dpi: u32,
    ) -> i32;
}

pub fn enable_dpi_awareness() {
    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    }
}

pub fn run_pair_ui(
    cfg: Arc<RwLock<HostConfig>>,
    iroh: Arc<RwLock<IrohStatus>>,
    manager: Option<Arc<SessionManager>>,
    start_hidden: bool,
    companion_mode: bool,
    session_worker: bool,
) {
    // Enable Per-Monitor-V2 DPI awareness BEFORE creating fonts or windows so UI is razor-sharp on 125%/150%/200% displays!
    enable_dpi_awareness();
    let init_dpi = unsafe { (GetDpiForSystem() as i32).max(96) };
    let icon = create_cmdlink_icon();
    let fonts = unsafe { FontPack::create(init_dpi) };
    let now = Instant::now();
    let mut state = UiState {
        cfg,
        iroh,
        active_tab: 0,
        lan_ip: detect_lan_ip(),
        ts_info: TailscaleInfo {
            status: "not_installed".into(), ip: None, auth_url: None, unattended: false,
            busy_phase: None, progress_pct: None, detail: "Checking Tailscale...".into(),
        },
        startup_mode: StartupMode::Off, qr_width: 0, qr_modules: Vec::new(),
        last_pair_uri: String::new(), last_tray_tip: String::new(),
        last_bg_refresh: now, last_tray_refresh: now, hit_rects: Vec::new(),
        hover: None, focused: None, flash_msg: None, startup_feedback: None,
        security: trust::load(), security_feedback: None,
        vdd_installed: crate::rd_vdd::is_vdd_installed(), vdd_busy: false,
        icon: icon as isize, fonts, companion_mode,
        session_label: crate::win_wts::current_session_badge(),
    };
    state.refresh_qr_only();
    let _ = UI_STATE.set(Mutex::new(state));

    unsafe {
        let (hinst, cls) = (GetModuleHandleW(null()), wide(PAIR_WINDOW_CLASS));
        let wc = WNDCLASSW {
            style: CS_HREDRAW | CS_VREDRAW, lpfnWndProc: Some(wnd_proc), hInstance: hinst,
            hIcon: icon, hCursor: LoadCursorW(null_mut(), IDC_ARROW), lpszClassName: cls.as_ptr(),
            ..std::mem::zeroed()
        };
        RegisterClassW(&wc);

        let style = WS_OVERLAPPED | WS_CAPTION | WS_SYSMENU | WS_MINIMIZEBOX;
        let mut wr = RECT {
            left: 0, top: 0,
            right: (WIN_W * init_dpi + 48) / 96, bottom: (WIN_H * init_dpi + 48) / 96,
        };
        AdjustWindowRectExForDpi(&mut wr, style, 0, 0, init_dpi as u32);
        let (full_w, full_h) = (wr.right - wr.left, wr.bottom - wr.top);
        let (x, y) = centered_workarea_pos(full_w, full_h);

        let hwnd = CreateWindowExW(
            0, cls.as_ptr(), wide("CmdLink").as_ptr(), style,
            x, y, full_w, full_h, null_mut(), null_mut(), hinst, null(),
        );
        if hwnd.is_null() { return; }
        PAIR_HWND.store(hwnd as isize, Ordering::Release);

        let _ = ChangeWindowMessageFilterEx(hwnd, WM_SHOW_PAIR, MSGFLT_ALLOW, null_mut());
        let _ = ChangeWindowMessageFilterEx(hwnd, WM_TRAY, MSGFLT_ALLOW, null_mut());
        let tb_msg = RegisterWindowMessageW(wide("TaskbarCreated").as_ptr());
        if tb_msg != 0 {
            TASKBAR_CREATED_MSG.store(tb_msg, Ordering::Release);
            let _ = ChangeWindowMessageFilterEx(hwnd, tb_msg, MSGFLT_ALLOW, null_mut());
        }

        let win_dpi = (GetDpiForWindow(hwnd) as i32).max(96);
        if win_dpi != init_dpi {
            if let Some(lock) = UI_STATE.get() {
                let mut st = lock.lock().unwrap();
                st.fonts.destroy();
                st.fonts = FontPack::create(win_dpi);
            }
            let mut wr2 = RECT {
                left: 0, top: 0,
                right: (WIN_W * win_dpi + 48) / 96, bottom: (WIN_H * win_dpi + 48) / 96,
            };
            AdjustWindowRectExForDpi(&mut wr2, style, 0, 0, win_dpi as u32);
            let (fw2, fh2) = (wr2.right - wr2.left, wr2.bottom - wr2.top);
            let (wx2, wy2) = centered_workarea_pos(fw2, fh2);
            SetWindowPos(hwnd, null_mut(), wx2, wy2, fw2, fh2, SWP_NOZORDER | SWP_NOACTIVATE);
        }

        let dark_mode: i32 = 1;
        let _ = DwmSetWindowAttribute(hwnd, 20, &dark_mode as *const i32 as *const _, 4);
        add_or_update_tray(hwnd, icon, NIM_ADD);
        SetTimer(hwnd, TIMER_REFRESH, 2000, None);
        if !start_hidden {
            trigger_bg_refresh(hwnd);
            ShowWindow(hwnd, SW_SHOW);
            SetForegroundWindow(hwnd);
        }

        let mut msg: MSG = std::mem::zeroed();
        while GetMessageW(&mut msg, null_mut(), 0, 0) > 0 {
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
        KillTimer(hwnd, TIMER_REFRESH);
        KillTimer(hwnd, TIMER_FLASH);
        let mut nid: NOTIFYICONDATAW = std::mem::zeroed();
        nid.cbSize = std::mem::size_of::<NOTIFYICONDATAW>() as u32;
        nid.hWnd = hwnd;
        nid.uID = 1;
        Shell_NotifyIconW(NIM_DELETE, &nid);
        crate::rd_session::disconnect_all_sessions();
        crate::privacy_curtain::disable();
        if let Some(ref mgr) = manager { mgr.shutdown_all(); }
        let exit_code = if session_worker && SWITCH_EXIT_REQUESTED.load(Ordering::Acquire) {
            crate::session_broker::EXIT_SWITCH_SESSION
        } else if session_worker && USER_EXIT_REQUESTED.load(Ordering::Acquire) {
            crate::session_broker::EXIT_USER_QUIT
        } else {
            0
        };
        std::process::exit(exit_code);
    }
}

unsafe fn handle_action(hwnd: HWND, act: UiAction) {
    let Some(lock) = UI_STATE.get() else { return };
    match act {
        UiAction::Tab(t) => {
            {
                let mut st = lock.lock().unwrap();
                st.active_tab = t;
                if t == 1 {
                    st.security = trust::load();
                    st.vdd_installed = crate::rd_vdd::is_vdd_installed();
                }
            }
            if t == 2 || t == 3 { trigger_bg_refresh(hwnd); }
            InvalidateRect(hwnd, null(), 0);
        }
        UiAction::CopyPairLink => {
            let uri = {
                let mut st = lock.lock().unwrap();
                st.flash_msg = Some(("Link Copied to clipboard!".into(), Instant::now() + Duration::from_secs(2)));
                st.current_pair_uri()
            };
            copy_to_clipboard(hwnd, &uri);
            SetTimer(hwnd, TIMER_FLASH, 2200, None);
            InvalidateRect(hwnd, null(), 0);
        }
        UiAction::CopyIrohId => {
            let id = {
                let mut st = lock.lock().unwrap();
                st.flash_msg = Some(("Iroh Node ID copied!".into(), Instant::now() + Duration::from_secs(2)));
                let node_id = st.iroh.read().unwrap().node_id.clone();
                node_id
            };
            copy_to_clipboard(hwnd, &id);
            SetTimer(hwnd, TIMER_FLASH, 2200, None);
            InvalidateRect(hwnd, null(), 0);
        }
        UiAction::NewPin => {
            trust::clear_revoked_peers();
            let icon = {
                let mut st = lock.lock().unwrap();
                {
                    let mut c = st.cfg.write().unwrap();
                    c.pin = generate_pin();
                    c.save();
                }
                st.security = trust::policy_snapshot();
                st.flash_msg = Some(("PIN updated. Scan new QR code on Android.".into(), Instant::now() + Duration::from_secs(3)));
                st.refresh_qr_only();
                st.icon as HICON
            };
            add_or_update_tray(hwnd, icon, NIM_MODIFY);
            SetTimer(hwnd, TIMER_FLASH, 3100, None);
            InvalidateRect(hwnd, null(), 0);
        }
        UiAction::HideToTray => {
            ShowWindow(hwnd, SW_HIDE);
        }
        UiAction::SetModePersonal => {
            trust::set_mode("personal");
            let mut st = lock.lock().unwrap();
            st.security = trust::policy_snapshot();
            st.security_feedback = Some(("Access mode set to Personal.".into(), false, Instant::now() + Duration::from_secs(4)));
            InvalidateRect(hwnd, null(), 0);
        }
        UiAction::SetModeGuest => {
            trust::set_mode("guest");
            let mut st = lock.lock().unwrap();
            st.security = trust::policy_snapshot();
            st.security_feedback = Some(("Guest mode active. Check capability toggles above.".into(), false, Instant::now() + Duration::from_secs(4)));
            InvalidateRect(hwnd, null(), 0);
        }
        UiAction::ToggleCapScreen => {
            let on = trust::toggle_flag("screen");
            let mut st = lock.lock().unwrap();
            st.security = trust::policy_snapshot();
            let msg = if on { "Remote Screen capability enabled." } else { "Remote Screen capability disabled." };
            st.security_feedback = Some((msg.into(), !on, Instant::now() + Duration::from_secs(4)));
            InvalidateRect(hwnd, null(), 0);
        }
        UiAction::ToggleCapFiles => {
            let on = trust::toggle_flag("files");
            let mut st = lock.lock().unwrap();
            st.security = trust::policy_snapshot();
            let msg = if on { "File Transfer capability enabled." } else { "File Transfer capability disabled." };
            st.security_feedback = Some((msg.into(), !on, Instant::now() + Duration::from_secs(4)));
            InvalidateRect(hwnd, null(), 0);
        }
        UiAction::ToggleCapTerminal => {
            let on = trust::toggle_flag("terminal");
            let mut st = lock.lock().unwrap();
            st.security = trust::policy_snapshot();
            let msg = if on { "Terminal capability enabled." } else { "Terminal capability disabled." };
            st.security_feedback = Some((msg.into(), !on, Instant::now() + Duration::from_secs(4)));
            InvalidateRect(hwnd, null(), 0);
        }
        UiAction::RevokeLatestPeer => {
            let latest = lock.lock().unwrap().security.trusted_peers.last().map(|p| p.node_id.clone());
            if let Some(id) = latest {
                trust::revoke_peer(&id);
            }
            let mut st = lock.lock().unwrap();
            st.security = trust::policy_snapshot();
            st.security_feedback = Some(("Revoked latest paired peer.".into(), false, Instant::now() + Duration::from_secs(4)));
            InvalidateRect(hwnd, null(), 0);
        }
        UiAction::ClearPeers => {
            let had_peers = !lock.lock().unwrap().security.trusted_peers.is_empty();
            if had_peers {
                trust::clear_peers();
            }
            let mut st = lock.lock().unwrap();
            st.security = trust::policy_snapshot();
            let msg = if had_peers {
                "Cleared all paired peers. Click New PIN to rotate PIN."
            } else {
                "No paired peers to clear."
            };
            st.security_feedback = Some((msg.into(), false, Instant::now() + Duration::from_secs(4)));
            InvalidateRect(hwnd, null(), 0);
        }
        UiAction::SetStartupOff => {
            if is_boot_task_installed() {
                spawn_uac_action(hwnd, ElevatedOp::RemoveBootTask, "Startup mode set to Off.", Some(false));
            } else {
                let _ = uninstall_autostart();
                let mut st = lock.lock().unwrap();
                st.startup_mode = StartupMode::Off;
                st.startup_feedback = Some(("Startup mode set to Off.".into(), false, Instant::now() + Duration::from_secs(4)));
                InvalidateRect(hwnd, null(), 0);
            }
        }
        UiAction::SetStartupLogin => {
            if is_boot_task_installed() {
                spawn_uac_action(hwnd, ElevatedOp::RemoveBootTask, "User Login Autostart enabled.", Some(true));
            } else {
                let res = crate::autostart::install_autostart();
                let mut st = lock.lock().unwrap();
                st.startup_mode = detect_startup_mode();
                let until = Instant::now() + Duration::from_secs(4);
                st.startup_feedback = Some(match res {
                    Ok(_) => ("User Login Autostart enabled.".into(), false, until),
                    Err(e) => (e, true, until),
                });
                InvalidateRect(hwnd, null(), 0);
            }
        }
        UiAction::SetStartupBoot => {
            spawn_uac_action(hwnd, ElevatedOp::InstallBootTask, "System Boot Scheduled Task enabled.", None);
        }
        UiAction::ToggleTsUnattended | UiAction::TsEnableUnattended => {
            spawn_uac_action(hwnd, ElevatedOp::EnableTailscaleUnattended, "Tailscale Unattended Boot Mode enabled.", None);
        }
        UiAction::TsInstall => {
            start_auto_install(hwnd as isize, config_dir());
            InvalidateRect(hwnd, null(), 0);
        }
        UiAction::TsStartService => {
            spawn_uac_action(hwnd, ElevatedOp::StartTailscaleSvc, "Tailscale service started.", None);
        }
        UiAction::TsOpenLogin => {
            open_tailscale_login(hwnd);
        }
        UiAction::TsRefresh => {
            invalidate_tailscale_cache();
            trigger_bg_refresh(hwnd);
        }
        UiAction::VddInstall => spawn_vdd_action(hwnd, true),
        UiAction::VddRemove => spawn_vdd_action(hwnd, false),
    }
}

unsafe extern "system" fn wnd_proc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    match msg {
        WM_SHOW_PAIR => { show_window_front(hwnd); 0 }
        WM_DPICHANGED => {
            let new_dpi = ((wparam & 0xFFFF) as i32).max(96);
            if let Some(lock) = UI_STATE.get() {
                let mut st = lock.lock().unwrap();
                st.fonts.destroy();
                st.fonts = FontPack::create(new_dpi);
            }
            if lparam != 0 {
                let r = *(lparam as *const RECT);
                SetWindowPos(
                    hwnd,
                    null_mut(),
                    r.left,
                    r.top,
                    r.right - r.left,
                    r.bottom - r.top,
                    SWP_NOZORDER | SWP_NOACTIVATE,
                );
            }
            InvalidateRect(hwnd, null(), 0);
            0
        }
        WM_CLOSE => { ShowWindow(hwnd, SW_HIDE); 0 }
        WM_ERASEBKGND => 1,
        WM_PAINT => { paint_window(hwnd); 0 }
        WM_TS_UPDATE | WM_BG_DONE => {
            if let Some(lock) = UI_STATE.get() {
                let icon = { let mut st = lock.lock().unwrap(); st.refresh_qr_only(); st.icon as HICON };
                add_or_update_tray(hwnd, icon, NIM_MODIFY);
            }
            if IsWindowVisible(hwnd) != 0 {
                InvalidateRect(hwnd, null(), 0);
            }
            0
        }
        WM_MOUSEMOVE => {
            let (x, y) = ((lparam & 0xFFFF) as i16 as i32, ((lparam >> 16) & 0xFFFF) as i16 as i32);
            if let Some(lock) = UI_STATE.get() {
                let mut st = lock.lock().unwrap();
                let hit = hit_test(&st.hit_rects, x, y);
                SetCursor(LoadCursorW(null_mut(), if hit.is_some() { IDC_HAND } else { IDC_ARROW }));
                if st.hover != hit { st.hover = hit; InvalidateRect(hwnd, null(), 0); }
            }
            0
        }
        WM_LBUTTONDOWN => {
            let (x, y) = ((lparam & 0xFFFF) as i16 as i32, ((lparam >> 16) & 0xFFFF) as i16 as i32);
            let hit = UI_STATE.get().and_then(|l| {
                let mut st = l.lock().unwrap();
                let h = hit_test(&st.hit_rects, x, y);
                if h.is_some() && st.focused.is_some() {
                    st.focused = None;
                }
                h
            });
            if let Some(act) = hit { handle_action(hwnd, act); }
            0
        }
        WM_KEYDOWN => {
            let vk = wparam as u16;
            if vk == VK_ESCAPE {
                handle_action(hwnd, UiAction::HideToTray);
                return 0;
            }
            match process_keydown(vk) {
                KeyCmd::Repaint => { InvalidateRect(hwnd, null(), 0); 0 }
                KeyCmd::Activate(act) => { handle_action(hwnd, act); 0 }
                KeyCmd::Unhandled => DefWindowProcW(hwnd, msg, wparam, lparam),
            }
        }
        WM_TIMER => {
            if wparam == TIMER_REFRESH {
                handle_refresh_timer(hwnd);
            } else if wparam == TIMER_FLASH {
                KillTimer(hwnd, TIMER_FLASH);
                if IsWindowVisible(hwnd) != 0 {
                    InvalidateRect(hwnd, null(), 0);
                }
            }
            0
        }
        WM_TRAY => {
            let ev = (lparam & 0xFFFF) as u32;
            if ev == WM_LBUTTONUP || ev == WM_LBUTTONDBLCLK { show_window_front(hwnd); }
            else if ev == WM_RBUTTONUP { show_tray_menu(hwnd); }
            0
        }
        WM_COMMAND => {
            match wparam & 0xFFFF {
                ID_MENU_SHOW => show_window_front(hwnd),
                ID_MENU_COPY => handle_action(hwnd, UiAction::CopyPairLink),
                ID_MENU_NEW_PIN => handle_action(hwnd, UiAction::NewPin),
                ID_MENU_EXIT => { USER_EXIT_REQUESTED.store(true, Ordering::Release); PostQuitMessage(0); }
                _ => {}
            }
            0
        }
        WM_SWITCH_SESSION => { SWITCH_EXIT_REQUESTED.store(true, Ordering::Release); PostQuitMessage(0); 0 }
        WM_DESTROY => {
            PAIR_HWND.store(0, Ordering::Release);
            if let Some(lock) = UI_STATE.get() { lock.lock().unwrap().fonts.destroy(); }
            PostQuitMessage(0); 0
        }
        _ => {
            let tb = TASKBAR_CREATED_MSG.load(Ordering::Acquire);
            if tb != 0 && msg == tb {
                if let Some(lock) = UI_STATE.get() { add_or_update_tray(hwnd, lock.lock().unwrap().icon as HICON, NIM_ADD); }
                return 0;
            }
            DefWindowProcW(hwnd, msg, wparam, lparam)
        }
    }
}
