use crate::autostart::wide;
use crate::pair_draw::{draw_dot, draw_round_box, draw_text, fill_solid, make_font, FontPack, C_AMBER, C_BG, C_BORDER_UI, C_BTN, C_BTN_HOVER, C_DIM, C_GREEN, C_GREEN_BD, C_GREEN_BG, C_MUTED, C_RED, C_SURFACE, C_TEXT};
use crate::pair_state::centered_workarea_pos;
use crate::rd_capture::is_input_desktop_secure;
use std::mem::zeroed;
use std::ptr::{null, null_mut};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Once};
use std::time::{Duration, Instant};
use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows_sys::Win32::Graphics::Gdi::{BeginPaint, BitBlt, CreateCompatibleBitmap, CreateCompatibleDC, DeleteDC, DeleteObject, EndPaint, InvalidateRect, SelectObject, SetBkMode, DT_CENTER, DT_LEFT, DT_SINGLELINE, DT_VCENTER, HFONT, PAINTSTRUCT, SRCCOPY, TRANSPARENT};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{VK_ESCAPE, VK_RETURN, VK_SPACE};
use windows_sys::Win32::UI::WindowsAndMessaging::{CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, GetClientRect, GetMessageW, GetWindowLongPtrW, KillTimer, LoadCursorW, PostQuitMessage, RegisterClassW, SetCursor, SetForegroundWindow, SetTimer, SetWindowLongPtrW, SetWindowPos, ShowWindow, TranslateMessage, CREATESTRUCTW, CS_HREDRAW, CS_VREDRAW, GWLP_USERDATA, IDC_ARROW, IDC_HAND, MSG, SWP_NOACTIVATE, SWP_NOZORDER, SW_SHOW, WM_CLOSE, WM_DESTROY, WM_DPICHANGED, WM_ERASEBKGND, WM_KEYDOWN, WM_LBUTTONDOWN, WM_MOUSEMOVE, WM_NCCREATE, WM_PAINT, WM_TIMER, WNDCLASSW, WS_CAPTION, WS_EX_TOPMOST, WS_OVERLAPPED, WS_SYSMENU};

const CONSENT_CLASS: &str = "CmdLinkGuestConsent";
const WIN_W: i32 = 420;
const WIN_H: i32 = 196;
const CLICKJACK_DELAY: Duration = Duration::from_millis(1200);
const R_DENY: RECT = RECT { left: 20, top: 136, right: 200, bottom: 176 };
const R_ALLOW: RECT = RECT { left: 220, top: 136, right: 400, bottom: 176 };

#[link(name = "dwmapi")]
extern "system" { fn DwmSetWindowAttribute(h: HWND, attr: u32, pv: *const core::ffi::c_void, cb: u32) -> i32; }
#[link(name = "user32")]
extern "system" {
    fn GetDpiForSystem() -> u32;
    fn GetDpiForWindow(hwnd: HWND) -> u32;
    fn AdjustWindowRectExForDpi(r: *mut RECT, st: u32, menu: i32, ex: u32, dpi: u32) -> i32;
}
static CLASS_INIT: Once = Once::new();

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ConsentOutcome { Allowed, Denied(String) }

struct ConsentState {
    label: String, timeout: Duration, start: Instant, cancel: Arc<AtomicBool>, dpi: i32,
    font_title: HFONT, font_body: HFONT, font_btn: HFONT, hover: Option<u8>, outcome: Option<ConsentOutcome>,
}
impl ConsentState {
    unsafe fn rebuild_fonts(&mut self, dpi: i32) {
        for f in [&mut self.font_title, &mut self.font_body, &mut self.font_btn] {
            if !f.is_null() { DeleteObject(*f as _); *f = null_mut(); }
        }
        self.dpi = dpi.max(96);
        let sc = |px: i32| (px * self.dpi + 48) / 96;
        self.font_title = make_font("Segoe UI", sc(16), 700);
        self.font_body = make_font("Segoe UI", sc(13), 400);
        self.font_btn = make_font("Segoe UI", sc(13), 600);
    }
    fn allow_armed(&self) -> bool { self.start.elapsed() >= CLICKJACK_DELAY }
}
impl Drop for ConsentState {
    fn drop(&mut self) {
        unsafe { for f in [self.font_title, self.font_body, self.font_btn] { if !f.is_null() { DeleteObject(f as _); } } }
    }
}

pub fn prompt_guest_consent(client_label: &str, timeout_s: u32, cancel: Arc<AtomicBool>) -> ConsentOutcome {
    if is_input_desktop_secure() { return ConsentOutcome::Denied("Host desktop is locked or at UAC prompt".into()); }
    let clean: String = client_label.chars().filter(|c| c.is_ascii_graphic() || *c == ' ').take(32).collect();
    let label = if clean.trim().is_empty() { "Guest Peer".into() } else { clean.trim().into() };
    let mut state = Box::new(ConsentState {
        label, timeout: Duration::from_secs(timeout_s.max(5) as u64), start: Instant::now(), cancel,
        dpi: 96, font_title: null_mut(), font_body: null_mut(), font_btn: null_mut(), hover: None, outcome: None,
    });
    unsafe {
        let (hinst, cls) = (GetModuleHandleW(null()), wide(CONSENT_CLASS));
        CLASS_INIT.call_once(|| {
            let wc = WNDCLASSW { style: CS_HREDRAW | CS_VREDRAW, lpfnWndProc: Some(consent_wnd_proc), hInstance: hinst, hCursor: LoadCursorW(null_mut(), IDC_ARROW), lpszClassName: cls.as_ptr(), ..zeroed() };
            RegisterClassW(&wc);
        });
        let init_dpi = (GetDpiForSystem() as i32).max(96);
        state.rebuild_fonts(init_dpi);
        let style = WS_OVERLAPPED | WS_CAPTION | WS_SYSMENU;
        let mut wr = RECT { left: 0, top: 0, right: (WIN_W * init_dpi + 48) / 96, bottom: (WIN_H * init_dpi + 48) / 96 };
        AdjustWindowRectExForDpi(&mut wr, style, 0, WS_EX_TOPMOST, init_dpi as u32);
        let (fw, fh) = (wr.right - wr.left, wr.bottom - wr.top);
        let (x, y) = centered_workarea_pos(fw, fh);
        let hwnd = CreateWindowExW(WS_EX_TOPMOST, cls.as_ptr(), wide("CmdLink Guest Consent").as_ptr(), style, x, y, fw, fh, null_mut(), null_mut(), hinst, (&mut *state as *mut ConsentState) as *const _);
        if hwnd.is_null() { return ConsentOutcome::Denied("No interactive desktop for consent prompt".into()); }
        let wd = (GetDpiForWindow(hwnd) as i32).max(96);
        if wd != init_dpi {
            state.rebuild_fonts(wd);
            let mut wr2 = RECT { left: 0, top: 0, right: (WIN_W * wd + 48) / 96, bottom: (WIN_H * wd + 48) / 96 };
            AdjustWindowRectExForDpi(&mut wr2, style, 0, WS_EX_TOPMOST, wd as u32);
            SetWindowPos(hwnd, null_mut(), x, y, wr2.right - wr2.left, wr2.bottom - wr2.top, SWP_NOZORDER | SWP_NOACTIVATE);
        }
        let dark: i32 = 1;
        let _ = DwmSetWindowAttribute(hwnd, 20, &dark as *const i32 as *const _, 4);
        SetTimer(hwnd, 1, 150, None);
        ShowWindow(hwnd, SW_SHOW);
        SetForegroundWindow(hwnd);
        let mut msg: MSG = zeroed();
        while GetMessageW(&mut msg, null_mut(), 0, 0) > 0 { TranslateMessage(&msg); DispatchMessageW(&msg); }
        KillTimer(hwnd, 1);
    }
    state.outcome.take().unwrap_or_else(|| ConsentOutcome::Denied("Denied by host".into()))
}

unsafe fn get_st(hwnd: HWND) -> Option<&'static mut ConsentState> {
    let p = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut ConsentState;
    if p.is_null() { None } else { Some(&mut *p) }
}
fn hit_btn(x: i32, y: i32, dpi: i32) -> Option<u8> {
    let sc = |v: i32| (v * dpi + 48) / 96;
    let in_r = |r: RECT| x >= sc(r.left) && x <= sc(r.right) && y >= sc(r.top) && y <= sc(r.bottom);
    if in_r(R_DENY) { Some(1) } else if in_r(R_ALLOW) { Some(2) } else { None }
}

unsafe extern "system" fn consent_wnd_proc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    match msg {
        WM_NCCREATE => { SetWindowLongPtrW(hwnd, GWLP_USERDATA, (*(lparam as *const CREATESTRUCTW)).lpCreateParams as isize); 1 }
        WM_ERASEBKGND => 1,
        WM_DPICHANGED => {
            if let Some(st) = get_st(hwnd) { st.rebuild_fonts(((wparam & 0xFFFF) as i32).max(96)); }
            if lparam != 0 { let r = *(lparam as *const RECT); SetWindowPos(hwnd, null_mut(), r.left, r.top, r.right - r.left, r.bottom - r.top, SWP_NOZORDER | SWP_NOACTIVATE); }
            InvalidateRect(hwnd, null(), 0); 0
        }
        WM_TIMER => {
            if let Some(st) = get_st(hwnd) {
                if st.cancel.load(Ordering::Acquire) { st.outcome = Some(ConsentOutcome::Denied("Client disconnected".into())); DestroyWindow(hwnd); return 0; }
                if st.start.elapsed() >= st.timeout { st.outcome = Some(ConsentOutcome::Denied("Timed out waiting for host approval".into())); DestroyWindow(hwnd); return 0; }
                InvalidateRect(hwnd, null(), 0);
            }
            0
        }
        WM_MOUSEMOVE => {
            let (x, y) = ((lparam & 0xFFFF) as i16 as i32, ((lparam >> 16) & 0xFFFF) as i16 as i32);
            if let Some(st) = get_st(hwnd) {
                let h = hit_btn(x, y, st.dpi);
                SetCursor(LoadCursorW(null_mut(), if h == Some(1) || (h == Some(2) && st.allow_armed()) { IDC_HAND } else { IDC_ARROW }));
                if st.hover != h { st.hover = h; InvalidateRect(hwnd, null(), 0); }
            }
            0
        }
        WM_LBUTTONDOWN => {
            let (x, y) = ((lparam & 0xFFFF) as i16 as i32, ((lparam >> 16) & 0xFFFF) as i16 as i32);
            if let Some(st) = get_st(hwnd) {
                match hit_btn(x, y, st.dpi) {
                    Some(1) => { st.outcome = Some(ConsentOutcome::Denied("Denied by host".into())); DestroyWindow(hwnd); }
                    Some(2) if st.allow_armed() => { st.outcome = Some(ConsentOutcome::Allowed); DestroyWindow(hwnd); }
                    _ => {}
                }
            }
            0
        }
        WM_KEYDOWN => {
            let vk = wparam as u16;
            if let Some(st) = get_st(hwnd) {
                if vk == VK_ESCAPE { st.outcome = Some(ConsentOutcome::Denied("Denied by host".into())); DestroyWindow(hwnd); }
                else if (vk == VK_RETURN || vk == VK_SPACE) && st.allow_armed() { st.outcome = Some(ConsentOutcome::Allowed); DestroyWindow(hwnd); }
            }
            0
        }
        WM_CLOSE => { if let Some(st) = get_st(hwnd) { st.outcome.get_or_insert_with(|| ConsentOutcome::Denied("Denied by host".into())); } DestroyWindow(hwnd); 0 }
        WM_DESTROY => { SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0); PostQuitMessage(0); 0 }
        WM_PAINT => { paint_consent(hwnd); 0 }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

unsafe fn paint_consent(hwnd: HWND) {
    let (mut ps, mut cr): (PAINTSTRUCT, RECT) = (zeroed(), zeroed());
    let sdc = BeginPaint(hwnd, &mut ps);
    GetClientRect(hwnd, &mut cr);
    let (w, h) = ((cr.right - cr.left).max(1), (cr.bottom - cr.top).max(1));
    let (mdc, bmp) = (CreateCompatibleDC(sdc), CreateCompatibleBitmap(sdc, w, h));
    let old = SelectObject(mdc, bmp as _);
    if let Some(st) = get_st(hwnd) {
        let fp = FontPack { dpi: st.dpi, title: st.font_title, sub: st.font_body, btn: st.font_btn, small: st.font_body, mono: st.font_body, pin: st.font_title };
        fill_solid(mdc, &cr, C_BG);
        SetBkMode(mdc, TRANSPARENT as i32);
        draw_round_box(mdc, &fp, 14, 14, WIN_W - 14, 120, 10, C_SURFACE, C_BORDER_UI);
        draw_dot(mdc, &fp, 30, 35, 5, C_AMBER);
        draw_text(mdc, &fp, "Guest Connection Request", RECT { left: 44, top: 20, right: WIN_W - 24, bottom: 48 }, st.font_title, C_TEXT, DT_LEFT | DT_VCENTER | DT_SINGLELINE);
        draw_text(mdc, &fp, &format!("{} wants to view this PC.", st.label), RECT { left: 26, top: 54, right: WIN_W - 26, bottom: 82 }, st.font_body, C_TEXT, DT_LEFT | DT_VCENTER | DT_SINGLELINE);
        let rem = st.timeout.saturating_sub(st.start.elapsed()).as_secs();
        let armed = st.allow_armed();
        let cd = if armed { format!("Auto-denying in {}s", rem) } else { format!("Auto-denying in {}s (arming Allow...)", rem) };
        draw_text(mdc, &fp, &cd, RECT { left: 26, top: 86, right: WIN_W - 26, bottom: 112 }, st.font_body, if armed { C_MUTED } else { C_AMBER }, DT_LEFT | DT_VCENTER | DT_SINGLELINE);
        draw_round_box(mdc, &fp, R_DENY.left, R_DENY.top, R_DENY.right, R_DENY.bottom, 8, if st.hover == Some(1) { C_BTN_HOVER } else { C_BTN }, C_RED);
        draw_text(mdc, &fp, "Deny", R_DENY, st.font_btn, C_RED, DT_CENTER | DT_VCENTER | DT_SINGLELINE);
        let (afill, abd, afg, albl) = if armed { (if st.hover == Some(2) { C_GREEN_BD } else { C_GREEN_BG }, C_GREEN, C_GREEN, "Allow") } else { (C_SURFACE, C_DIM, C_DIM, "Allow (wait)") };
        draw_round_box(mdc, &fp, R_ALLOW.left, R_ALLOW.top, R_ALLOW.right, R_ALLOW.bottom, 8, afill, abd);
        draw_text(mdc, &fp, albl, R_ALLOW, st.font_btn, afg, DT_CENTER | DT_VCENTER | DT_SINGLELINE);
        std::mem::forget(fp);
    }
    BitBlt(sdc, 0, 0, w, h, mdc, 0, 0, SRCCOPY);
    SelectObject(mdc, old);
    DeleteObject(bmp as _);
    DeleteDC(mdc);
    EndPaint(hwnd, &ps);
}
