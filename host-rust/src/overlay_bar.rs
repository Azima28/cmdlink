use crate::autostart::wide;
use crate::pair_draw::{draw_round_box, draw_text, fill_solid, make_font, rgb, FontPack, C_TEXT};
use std::mem::zeroed;
use std::ptr::{null, null_mut};
use std::sync::atomic::{AtomicBool, AtomicI32, AtomicIsize, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, Once, OnceLock};
use std::thread::{self, JoinHandle};
use std::time::Instant;
use tokio::sync::Notify;
use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows_sys::Win32::Graphics::Gdi::*;
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::*;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

const BAR_CLASS: &str = "CmdLinkRdOverlayBar";
const REST_W: i32 = 238; const REST_H: i32 = 34; const EXP_W: i32 = 408; const EXP_H: i32 = 40; const TOP_Y: i32 = 8;
const TIMER_TICK: usize = 1; const WM_MOUSELEAVE: u32 = 0x02A3;
const WM_APP_CLOSE: u32 = WM_APP + 40; const WM_APP_REFRESH: u32 = WM_APP + 41;
const PHYS_INPUT_WINDOW_MS: u64 = 320;

const C_ISLAND_BG: u32 = rgb(7, 9, 14); const C_ISLAND_BD: u32 = rgb(42, 46, 54);
const C_EMERALD: u32 = rgb(16, 210, 136); const C_AMBER: u32 = rgb(245, 158, 11);
const C_PILL_BG: u32 = rgb(22, 26, 34); const C_PILL_HOVER: u32 = rgb(34, 40, 52); const C_PILL_BD: u32 = rgb(52, 58, 68);
const C_PAUSED_BG: u32 = rgb(48, 34, 14); const C_PAUSED_HOVER: u32 = rgb(66, 46, 18); const C_PAUSED_BD: u32 = rgb(217, 145, 38);
const C_PRIV_BG: u32 = rgb(28, 33, 66); const C_PRIV_HOVER: u32 = rgb(40, 47, 92); const C_PRIV_BD: u32 = rgb(110, 128, 250); const C_PRIV_TXT: u32 = rgb(196, 206, 255);
const C_ROSE_BG: u32 = rgb(54, 18, 26); const C_ROSE_HOVER: u32 = rgb(78, 24, 36); const C_ROSE_BD: u32 = rgb(159, 45, 64); const C_ROSE_TXT: u32 = rgb(251, 113, 133);

#[link(name = "user32")]
extern "system" { fn GetDpiForSystem() -> u32; fn GetDpiForWindow(hwnd: HWND) -> u32; }

static CLASS_INIT: Once = Once::new();
static EPOCH: OnceLock<Instant> = OnceLock::new();
static ACTIVE_BAR_HWND: AtomicIsize = AtomicIsize::new(0);
static PANIC_HOOK_DISCONNECT: AtomicBool = AtomicBool::new(false);
static LAST_PHYSICAL_INPUT_MS: AtomicU64 = AtomicU64::new(0);
static MS_HOOK_ACTIVE: AtomicBool = AtomicBool::new(false);

fn mono_ms() -> u64 { EPOCH.get_or_init(Instant::now).elapsed().as_millis() as u64 + 1 }

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum IslandBtn { Pause, Privacy, Disconnect }

struct BarState {
    label: String, virtual_badge: Mutex<String>, paused: AtomicBool, privacy_enabled: AtomicBool,
    privacy_toggle: AtomicBool, disconnect: AtomicBool, closing: AtomicBool, notify: Arc<Notify>,
    hwnd: AtomicIsize, dpi: AtomicI32,
}

struct WindowCtx {
    state: Arc<BarState>, font_label: HFONT, font_btn: HFONT, dpi: i32,
    progress: f32, vel: f32, target_expanded: bool, hover_btn: Option<IslandBtn>,
    tracking_leave: bool, fast_timer: bool, outside_ticks: u8, last_px: (i32, i32), start_t: Instant,
}

impl WindowCtx {
    unsafe fn create_fonts(dpi: i32) -> (HFONT, HFONT) {
        let sc = |px: i32| (px * dpi.max(96) + 48) / 96;
        (make_font("Segoe UI", sc(12), 600), make_font("Segoe UI", sc(11), 600))
    }
    unsafe fn destroy_fonts(&mut self) {
        for f in [&mut self.font_label, &mut self.font_btn] { if !f.is_null() { DeleteObject(*f as _); *f = null_mut(); } }
    }
    fn target(&self) -> f32 { if self.target_expanded { 1.0 } else { 0.0 } }
    fn animating(&self) -> bool { (self.target() - self.progress).abs() > 0.002 || self.vel.abs() > 0.01 }
}

pub struct OverlayBarHandle { state: Arc<BarState>, thread: Option<JoinHandle<()>> }

impl OverlayBarHandle {
    pub fn show(client_label: &str, notify: Arc<Notify>) -> Self {
        PANIC_HOOK_DISCONNECT.store(false, Ordering::Release);
        let state = Arc::new(BarState {
            label: sanitize_label(client_label), virtual_badge: Mutex::new(String::new()),
            paused: AtomicBool::new(false), privacy_enabled: AtomicBool::new(false),
            privacy_toggle: AtomicBool::new(false), disconnect: AtomicBool::new(false),
            closing: AtomicBool::new(false), notify, hwnd: AtomicIsize::new(0), dpi: AtomicI32::new(96),
        });
        let st = state.clone();
        Self { state, thread: thread::Builder::new().name("cmdlink-rd-bar".into()).spawn(move || run_bar_thread(st)).ok() }
    }
    pub fn is_paused(&self) -> bool { self.state.paused.load(Ordering::Acquire) }
    pub fn is_disconnect_requested(&self) -> bool {
        self.state.disconnect.load(Ordering::Acquire) || PANIC_HOOK_DISCONNECT.load(Ordering::Acquire)
    }
    pub fn set_privacy_state(&self, enabled: bool) {
        self.state.privacy_enabled.store(enabled, Ordering::Release);
        let h = self.state.hwnd.load(Ordering::Acquire);
        if h != 0 { unsafe { PostMessageW(h as HWND, WM_APP_REFRESH, 0, 0); } }
    }
    pub fn set_virtual_badge(&self, text: &str) {
        let clean: String = text.chars().filter(|c| c.is_ascii_graphic() || *c == ' ').take(24).collect();
        if let Ok(mut g) = self.state.virtual_badge.lock() { *g = clean.trim().to_string(); }
        let h = self.state.hwnd.load(Ordering::Acquire);
        if h != 0 { unsafe { PostMessageW(h as HWND, WM_APP_REFRESH, 0, 0); } }
    }
    pub fn take_privacy_toggle(&self) -> bool { self.state.privacy_toggle.swap(false, Ordering::AcqRel) }
}

impl Drop for OverlayBarHandle {
    fn drop(&mut self) {
        self.state.closing.store(true, Ordering::Release);
        for _ in 0..25 {
            let h = self.state.hwnd.load(Ordering::Acquire);
            if h != 0 { unsafe { PostMessageW(h as HWND, WM_APP_CLOSE, 0, 0); } break; }
            thread::sleep(std::time::Duration::from_millis(4));
        }
        if let Some(th) = self.thread.take() { let _ = th.join(); }
    }
}

fn sanitize_label(raw: &str) -> String {
    let clean: String = raw.chars().filter(|c| c.is_ascii_graphic() || *c == ' ').take(15).collect();
    let t = clean.trim();
    if t.is_empty() { "Android".to_string() } else { t.to_string() }
}

fn run_bar_thread(state: Arc<BarState>) {
    unsafe {
        let (hinst, cls) = (GetModuleHandleW(null()), wide(BAR_CLASS));
        CLASS_INIT.call_once(|| {
            let wc = WNDCLASSW {
                style: CS_HREDRAW | CS_VREDRAW, lpfnWndProc: Some(bar_wnd_proc), hInstance: hinst,
                hCursor: LoadCursorW(null_mut(), IDC_ARROW), lpszClassName: cls.as_ptr(), ..zeroed()
            };
            RegisterClassW(&wc);
        });
        let init_dpi = (GetDpiForSystem() as i32).max(96);
        state.dpi.store(init_dpi, Ordering::Release);
        let (fl, fb) = WindowCtx::create_fonts(init_dpi);
        let (px_w, px_h) = (s(REST_W, init_dpi), s(REST_H, init_dpi));
        let (x, y) = top_center_pos(px_w, init_dpi);
        let ctx_ptr = Box::into_raw(Box::new(WindowCtx {
            state: state.clone(), font_label: fl, font_btn: fb, dpi: init_dpi, progress: 0.0, vel: 0.0,
            target_expanded: false, hover_btn: None, tracking_leave: false, fast_timer: false,
            outside_ticks: 0, last_px: (px_w, px_h), start_t: Instant::now(),
        }));
        let hwnd = CreateWindowExW(
            WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE, cls.as_ptr(),
            wide("CmdLink Remote Screen").as_ptr(), WS_POPUP, x, y, px_w, px_h, null_mut(), null_mut(), hinst, ctx_ptr as *const _,
        );
        if hwnd.is_null() { drop(Box::from_raw(ctx_ptr)); return; }
        state.hwnd.store(hwnd as isize, Ordering::Release);
        ACTIVE_BAR_HWND.store(hwnd as isize, Ordering::Release);
        if state.closing.load(Ordering::Acquire) {
            let _ = ACTIVE_BAR_HWND.compare_exchange(hwnd as isize, 0, Ordering::AcqRel, Ordering::Acquire);
            DestroyWindow(hwnd); return;
        }
        let win_dpi = (GetDpiForWindow(hwnd) as i32).max(96);
        if win_dpi != init_dpi { if let Some(ctx) = get_ctx(hwnd) { apply_dpi_change(hwnd, ctx, win_dpi); } }
        else { apply_pill_region(hwnd, px_w, px_h); }
        let kb_hook: HHOOK = SetWindowsHookExW(WH_KEYBOARD_LL, Some(kb_hook_proc), hinst, 0);
        let ms_hook: HHOOK = SetWindowsHookExW(WH_MOUSE_LL, Some(mouse_hook_proc), hinst, 0);
        MS_HOOK_ACTIVE.store(!ms_hook.is_null(), Ordering::Release);
        SetTimer(hwnd, TIMER_TICK, 48, None);
        ShowWindow(hwnd, SW_SHOWNOACTIVATE);
        let mut msg: MSG = zeroed();
        while GetMessageW(&mut msg, null_mut(), 0, 0) > 0 { TranslateMessage(&msg); DispatchMessageW(&msg); }
        MS_HOOK_ACTIVE.store(false, Ordering::Release);
        if !kb_hook.is_null() { UnhookWindowsHookEx(kb_hook); }
        if !ms_hook.is_null() { UnhookWindowsHookEx(ms_hook); }
        let _ = ACTIVE_BAR_HWND.compare_exchange(hwnd as isize, 0, Ordering::AcqRel, Ordering::Acquire);
        state.hwnd.store(0, Ordering::Release);
    }
}

unsafe extern "system" fn kb_hook_proc(ncode: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if ncode >= 0 && lparam != 0 && matches!(wparam as u32, WM_KEYDOWN | WM_SYSKEYDOWN) {
        let kb = &*(lparam as *const KBDLLHOOKSTRUCT);
        if (kb.flags & (LLKHF_INJECTED | LLKHF_LOWER_IL_INJECTED)) == 0 && kb.vkCode == VK_BACK as u32
            && GetAsyncKeyState(VK_CONTROL as i32) < 0 && GetAsyncKeyState(VK_MENU as i32) < 0 && GetAsyncKeyState(VK_SHIFT as i32) < 0
        {
            PANIC_HOOK_DISCONNECT.store(true, Ordering::Release);
            crate::privacy_curtain::force_teardown();
            crate::rd_session::trigger_panic_disconnect();
            let h = ACTIVE_BAR_HWND.load(Ordering::Acquire);
            if h != 0 { PostMessageW(h as HWND, WM_APP_CLOSE, 0, 0); }
            return 1;
        }
    }
    CallNextHookEx(null_mut(), ncode, wparam, lparam)
}

#[inline]
fn point_in_rect(pt: POINT, r: RECT) -> bool { pt.x >= r.left && pt.x < r.right && pt.y >= r.top && pt.y < r.bottom }
#[inline]
fn is_injected_mouse_flag(flags: u32) -> bool { (flags & (LLMHF_INJECTED | LLMHF_LOWER_IL_INJECTED)) != 0 }
#[inline]
fn is_blocked_pill_msg(wparam: u32) -> bool {
    matches!(wparam, WM_LBUTTONDOWN | WM_LBUTTONDBLCLK | WM_RBUTTONDOWN | WM_RBUTTONDBLCLK | WM_MBUTTONDOWN | WM_MBUTTONDBLCLK | WM_XBUTTONDOWN | WM_MOUSEWHEEL | WM_MOUSEHWHEEL)
}
fn should_block_injected_mouse(flags: u32, wparam: u32, pt: POINT, bar_rect: Option<RECT>) -> bool {
    is_injected_mouse_flag(flags) && is_blocked_pill_msg(wparam) && bar_rect.map(|r| point_in_rect(pt, r)).unwrap_or(false)
}

unsafe extern "system" fn mouse_hook_proc(ncode: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if ncode >= 0 && lparam != 0 {
        let ms = &*(lparam as *const MSLLHOOKSTRUCT);
        if !is_injected_mouse_flag(ms.flags) {
            LAST_PHYSICAL_INPUT_MS.store(mono_ms(), Ordering::Release);
        } else if is_blocked_pill_msg(wparam as u32) {
            let (h, mut r) = (ACTIVE_BAR_HWND.load(Ordering::Acquire), zeroed::<RECT>());
            let bar_rect = (h != 0 && IsWindowVisible(h as HWND) != 0 && GetWindowRect(h as HWND, &mut r) != 0).then_some(r);
            if should_block_injected_mouse(ms.flags, wparam as u32, ms.pt, bar_rect) { return 1; }
        }
    }
    CallNextHookEx(null_mut(), ncode, wparam, lparam)
}

fn is_physical_input_recent() -> bool {
    if !MS_HOOK_ACTIVE.load(Ordering::Acquire) { return true; }
    let last = LAST_PHYSICAL_INPUT_MS.load(Ordering::Acquire);
    last != 0 && mono_ms().saturating_sub(last) <= PHYS_INPUT_WINDOW_MS
}

unsafe fn apply_pill_region(hwnd: HWND, px_w: i32, px_h: i32) {
    let rgn = CreateRoundRectRgn(0, 0, px_w + 1, px_h + 1, px_h, px_h);
    if !rgn.is_null() && SetWindowRgn(hwnd, rgn, 1) == 0 { DeleteObject(rgn as _); }
}

unsafe fn apply_dpi_change(hwnd: HWND, ctx: &mut WindowCtx, new_dpi: i32) {
    ctx.dpi = new_dpi;
    ctx.state.dpi.store(new_dpi, Ordering::Release);
    ctx.destroy_fonts();
    let (fl, fb) = WindowCtx::create_fonts(new_dpi);
    ctx.font_label = fl; ctx.font_btn = fb;
    let (dw, dh) = current_dip_size(ctx.progress);
    let (px_w, px_h) = (s(dw, new_dpi), s(dh, new_dpi));
    ctx.last_px = (px_w, px_h);
    let (nx, ny) = top_center_pos(px_w, new_dpi);
    SetWindowPos(hwnd, HWND_TOPMOST, nx, ny, px_w, px_h, SWP_NOACTIVATE);
    apply_pill_region(hwnd, px_w, px_h);
}

unsafe fn top_center_pos(px_w: i32, dpi: i32) -> (i32, i32) {
    let (mut wa, pad): (RECT, i32) = (zeroed(), s(TOP_Y, dpi));
    if SystemParametersInfoW(SPI_GETWORKAREA, 0, &mut wa as *mut RECT as *mut _, 0) != 0 {
        return (wa.left + ((wa.right - wa.left) - px_w) / 2, wa.top + pad);
    }
    (((GetSystemMetrics(SM_CXSCREEN) - px_w) / 2).max(8), pad)
}

#[inline]
fn s(px: i32, dpi: i32) -> i32 { (px * dpi + 48) / 96 }

fn current_dip_size(progress: f32) -> (i32, i32) {
    let w = (REST_W as f32 + (EXP_W - REST_W) as f32 * progress).round().clamp(REST_W as f32, (EXP_W + 8) as f32) as i32;
    let h = (REST_H as f32 + (EXP_H - REST_H) as f32 * progress).round().clamp(REST_H as f32, (EXP_H + 2) as f32) as i32;
    (w, h)
}

fn step_spring(progress: &mut f32, vel: &mut f32, target: f32, dt: f32) -> bool {
    *vel += (280.0 * (target - *progress) - 28.0 * *vel) * dt;
    *progress = (*progress + *vel * dt).clamp(0.0, 1.03);
    if (target - *progress).abs() < 0.002 && vel.abs() < 0.01 { *progress = target; *vel = 0.0; false } else { true }
}

fn lerp_rgb(c0: u32, c1: u32, t: f32) -> u32 {
    let k = t.clamp(0.0, 1.0);
    let ch = |sh: u32| -> u8 {
        let (a, b) = (((c0 >> sh) & 0xFF) as f32, ((c1 >> sh) & 0xFF) as f32);
        (a + (b - a) * k).round().clamp(0.0, 255.0) as u8
    };
    rgb(ch(0), ch(8), ch(16))
}

fn hit_btn(x: i32, y: i32, dpi: i32, progress: f32, target_expanded: bool) -> Option<IslandBtn> {
    if !target_expanded || progress < 0.75 { return None; }
    let in_r = |l: i32, r: i32| x >= s(l, dpi) && x <= s(r, dpi) && y >= s(6, dpi) && y <= s(34, dpi);
    if in_r(151, 219) { Some(IslandBtn::Pause) } else if in_r(225, 311) { Some(IslandBtn::Privacy) }
    else if in_r(317, 401) { Some(IslandBtn::Disconnect) } else { None }
}

unsafe fn sync_timer_rate(hwnd: HWND, ctx: &mut WindowCtx) {
    let want_fast = ctx.animating();
    if want_fast != ctx.fast_timer { ctx.fast_timer = want_fast; SetTimer(hwnd, TIMER_TICK, if want_fast { 16 } else { 48 }, None); }
}

unsafe fn set_expanded(hwnd: HWND, ctx: &mut WindowCtx, expand: bool) {
    ctx.target_expanded = expand;
    ctx.outside_ticks = 0;
    if !expand { ctx.hover_btn = None; ctx.tracking_leave = false; }
    sync_timer_rate(hwnd, ctx);
    InvalidateRect(hwnd, null(), 0);
}

unsafe fn get_ctx(hwnd: HWND) -> Option<&'static mut WindowCtx> {
    let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut WindowCtx;
    if ptr.is_null() { None } else { Some(&mut *ptr) }
}

unsafe extern "system" fn bar_wnd_proc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    let xy = || ((lparam & 0xFFFF) as i16 as i32, ((lparam >> 16) & 0xFFFF) as i16 as i32);
    match msg {
        WM_NCCREATE => { SetWindowLongPtrW(hwnd, GWLP_USERDATA, (*(lparam as *const CREATESTRUCTW)).lpCreateParams as isize); 1 }
        WM_MOUSEACTIVATE => MA_NOACTIVATE as isize,
        WM_ERASEBKGND => 1,
        WM_DPICHANGED => {
            if let Some(ctx) = get_ctx(hwnd) { apply_dpi_change(hwnd, ctx, ((wparam & 0xFFFF) as i32).max(96)); }
            InvalidateRect(hwnd, null(), 0); 0
        }
        WM_MOUSEMOVE => {
            let (x, y) = xy();
            if let Some(ctx) = get_ctx(hwnd) {
                if !is_physical_input_recent() { SetCursor(LoadCursorW(null_mut(), IDC_ARROW)); return 0; }
                if !ctx.tracking_leave {
                    let mut tme = TRACKMOUSEEVENT { cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: hwnd, dwHoverTime: 0 };
                    if TrackMouseEvent(&mut tme) != 0 { ctx.tracking_leave = true; }
                }
                if !ctx.target_expanded { set_expanded(hwnd, ctx, true); }
                let hit = hit_btn(x, y, ctx.dpi, ctx.progress, ctx.target_expanded);
                SetCursor(LoadCursorW(null_mut(), if hit.is_some() { IDC_HAND } else { IDC_ARROW }));
                if ctx.hover_btn != hit { ctx.hover_btn = hit; InvalidateRect(hwnd, null(), 0); }
            }
            0
        }
        WM_MOUSELEAVE => { if let Some(ctx) = get_ctx(hwnd) { set_expanded(hwnd, ctx, false); } 0 }
        WM_LBUTTONDOWN => {
            let (x, y) = xy();
            if let Some(ctx) = get_ctx(hwnd) {
                if !is_physical_input_recent() { return 0; }
                if !ctx.target_expanded { set_expanded(hwnd, ctx, true); return 0; }
                match hit_btn(x, y, ctx.dpi, ctx.progress, ctx.target_expanded) {
                    Some(IslandBtn::Pause) => { ctx.state.paused.fetch_xor(true, Ordering::AcqRel); ctx.state.notify.notify_waiters(); InvalidateRect(hwnd, null(), 0); }
                    Some(IslandBtn::Privacy) => { ctx.state.privacy_toggle.store(true, Ordering::Release); ctx.state.notify.notify_waiters(); InvalidateRect(hwnd, null(), 0); }
                    Some(IslandBtn::Disconnect) => { ctx.state.disconnect.store(true, Ordering::Release); ctx.state.notify.notify_waiters(); }
                    None => set_expanded(hwnd, ctx, false),
                }
            }
            0
        }
        WM_TIMER if wparam == TIMER_TICK => {
            if let Some(ctx) = get_ctx(hwnd) {
                if ctx.target_expanded && !ctx.animating() {
                    let (mut pt, mut wr): (POINT, RECT) = (zeroed(), zeroed());
                    if GetCursorPos(&mut pt) != 0 && GetWindowRect(hwnd, &mut wr) != 0 {
                        let inside = pt.x >= wr.left - 2 && pt.x <= wr.right + 2 && pt.y >= wr.top - 2 && pt.y <= wr.bottom + 2;
                        if !inside { ctx.outside_ticks = ctx.outside_ticks.saturating_add(1); if ctx.outside_ticks >= 2 { set_expanded(hwnd, ctx, false); } }
                        else { ctx.outside_ticks = 0; }
                    }
                }
                if ctx.animating() {
                    let tgt = ctx.target();
                    let _ = step_spring(&mut ctx.progress, &mut ctx.vel, tgt, 0.016);
                    let (dw, dh) = current_dip_size(ctx.progress);
                    let (px_w, px_h) = (s(dw, ctx.dpi), s(dh, ctx.dpi));
                    if (px_w, px_h) != ctx.last_px {
                        ctx.last_px = (px_w, px_h);
                        let (nx, ny) = top_center_pos(px_w, ctx.dpi);
                        SetWindowPos(hwnd, HWND_TOPMOST, nx, ny, px_w, px_h, SWP_NOACTIVATE);
                        apply_pill_region(hwnd, px_w, px_h);
                    }
                }
                sync_timer_rate(hwnd, ctx);
                InvalidateRect(hwnd, null(), 0);
            }
            0
        }
        WM_APP_REFRESH => {
            if let Some(ctx) = get_ctx(hwnd) {
                if ctx.state.privacy_enabled.load(Ordering::Acquire) { SetWindowPos(hwnd, HWND_TOPMOST, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE); }
            }
            InvalidateRect(hwnd, null(), 0); 0
        }
        WM_APP_CLOSE | WM_CLOSE => { DestroyWindow(hwnd); 0 }
        WM_PAINT => { paint_island(hwnd); 0 }
        WM_DESTROY => { KillTimer(hwnd, TIMER_TICK); let _ = ACTIVE_BAR_HWND.compare_exchange(hwnd as isize, 0, Ordering::AcqRel, Ordering::Acquire); PostQuitMessage(0); 0 }
        WM_NCDESTROY => {
            let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut WindowCtx;
            if !ptr.is_null() { SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0); let mut b = Box::from_raw(ptr); b.destroy_fonts(); }
            0
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

unsafe fn paint_dot_px(dc: HDC, cx: i32, cy: i32, rad: i32, color: u32) {
    let (br, pen) = (CreateSolidBrush(color), CreatePen(PS_SOLID, 1, color));
    let (ob, op) = (SelectObject(dc, br as _), SelectObject(dc, pen as _));
    Ellipse(dc, cx - rad, cy - rad, cx + rad, cy + rad);
    SelectObject(dc, ob); SelectObject(dc, op); DeleteObject(br as _); DeleteObject(pen as _);
}

unsafe fn paint_island(hwnd: HWND) {
    let (mut ps, mut cr): (PAINTSTRUCT, RECT) = (zeroed(), zeroed());
    let screen_dc = BeginPaint(hwnd, &mut ps);
    GetClientRect(hwnd, &mut cr);
    let (w, h) = ((cr.right - cr.left).max(1), (cr.bottom - cr.top).max(1));
    let (mem_dc, bmp) = (CreateCompatibleDC(screen_dc), CreateCompatibleBitmap(screen_dc, w, h));
    let old = SelectObject(mem_dc, bmp as _);
    if let Some(ctx) = get_ctx(hwnd) {
        let (paused, priv_on) = (ctx.state.paused.load(Ordering::Acquire), ctx.state.privacy_enabled.load(Ordering::Acquire));
        let fp = FontPack { dpi: ctx.dpi, title: ctx.font_label, sub: ctx.font_label, btn: ctx.font_btn, small: ctx.font_btn, mono: ctx.font_btn, pin: ctx.font_btn };
        fill_solid(mem_dc, &cr, C_ISLAND_BG);
        SetBkMode(mem_dc, TRANSPARENT as i32);
        let (br, pen) = (CreateSolidBrush(C_ISLAND_BG), CreatePen(PS_SOLID, (ctx.dpi / 96).max(1), C_ISLAND_BD));
        let (ob, op) = (SelectObject(mem_dc, br as _), SelectObject(mem_dc, pen as _));
        RoundRect(mem_dc, 0, 0, w, h, h, h);
        SelectObject(mem_dc, ob); SelectObject(mem_dc, op); DeleteObject(br as _); DeleteObject(pen as _);
        let pulse = 0.5 - 0.5 * (((ctx.start_t.elapsed().as_millis() % 1200) as f32 / 1200.0) * std::f32::consts::TAU).cos();
        let dot_col = if paused { C_AMBER } else { C_EMERALD };
        let glow_col = lerp_rgb(C_ISLAND_BG, dot_col, if paused { 0.14 + 0.16 * pulse } else { 0.18 + 0.30 * pulse });
        let (dip_w, dip_h) = current_dip_size(ctx.progress);
        let dot_x = s(if ctx.progress >= 0.65 { 19 } else { 18 }, ctx.dpi);
        paint_dot_px(mem_dc, dot_x, h / 2, s(6, ctx.dpi) + ((s(2, ctx.dpi) as f32) * pulse).round() as i32, glow_col);
        paint_dot_px(mem_dc, dot_x, h / 2, s(4, ctx.dpi), dot_col);
        let badge = ctx.state.virtual_badge.lock().map(|g| g.clone()).unwrap_or_default();
        if ctx.progress < 0.65 {
            let txt = if !badge.is_empty() { format!("CmdLink | {}", badge) } else { format!("CmdLink - {}", ctx.state.label) };
            draw_text(mem_dc, &fp, &txt, RECT { left: 30, top: 2, right: dip_w - 12, bottom: dip_h - 2 }, ctx.font_label, if paused { lerp_rgb(C_TEXT, C_AMBER, 0.25) } else { C_TEXT }, DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS);
        } else {
            let alpha = (ctx.progress - 0.65) / 0.35;
            let lbl = if paused { "Paused" } else if !badge.is_empty() { badge.as_str() } else { ctx.state.label.as_str() };
            draw_text(mem_dc, &fp, lbl, RECT { left: 31, top: 4, right: 146, bottom: EXP_H - 4 }, ctx.font_label, lerp_rgb(C_ISLAND_BG, if paused { C_AMBER } else { C_TEXT }, alpha), DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS);
            let p_fill = if paused { if ctx.hover_btn == Some(IslandBtn::Pause) { C_PAUSED_HOVER } else { C_PAUSED_BG } } else if ctx.hover_btn == Some(IslandBtn::Pause) { C_PILL_HOVER } else { C_PILL_BG };
            paint_pill_btn(mem_dc, &fp, 151, 219, if paused { "Resume" } else { "Pause" }, p_fill, if paused { C_PAUSED_BD } else { C_PILL_BD }, if paused { C_AMBER } else { C_TEXT }, alpha);
            let pr_fill = if priv_on { if ctx.hover_btn == Some(IslandBtn::Privacy) { C_PRIV_HOVER } else { C_PRIV_BG } } else if ctx.hover_btn == Some(IslandBtn::Privacy) { C_PILL_HOVER } else { C_PILL_BG };
            paint_pill_btn(mem_dc, &fp, 225, 311, if priv_on { "Privacy On" } else { "Privacy Off" }, pr_fill, if priv_on { C_PRIV_BD } else { C_PILL_BD }, if priv_on { C_PRIV_TXT } else { rgb(206, 214, 226) }, alpha);
            let d_fill = if ctx.hover_btn == Some(IslandBtn::Disconnect) { C_ROSE_HOVER } else { C_ROSE_BG };
            paint_pill_btn(mem_dc, &fp, 317, 401, "Disconnect", d_fill, C_ROSE_BD, C_ROSE_TXT, alpha);
        }
        std::mem::forget(fp);
    }
    BitBlt(screen_dc, 0, 0, w, h, mem_dc, 0, 0, SRCCOPY);
    SelectObject(mem_dc, old); DeleteObject(bmp as _); DeleteDC(mem_dc); EndPaint(hwnd, &ps);
}

unsafe fn paint_pill_btn(dc: HDC, fp: &FontPack, l: i32, r: i32, text: &str, fill: u32, bd: u32, fg: u32, alpha: f32) {
    draw_round_box(dc, fp, l, 6, r, 34, 28, lerp_rgb(C_ISLAND_BG, fill, alpha), lerp_rgb(C_ISLAND_BG, bd, alpha));
    draw_text(dc, fp, text, RECT { left: l, top: 6, right: r, bottom: 34 }, fp.btn, lerp_rgb(C_ISLAND_BG, fg, alpha), DT_CENTER | DT_VCENTER | DT_SINGLELINE);
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn test_spring_and_geometry() {
        let (mut p, mut v) = (0.0f32, 0.0f32);
        for _ in 0..40 { let _ = step_spring(&mut p, &mut v, 1.0, 0.016); }
        assert!((p - 1.0).abs() < 0.02);
        assert_eq!((current_dip_size(0.0), current_dip_size(1.0)), ((REST_W, REST_H), (EXP_W, EXP_H)));
        assert_eq!(hit_btn(180, 20, 96, 0.5, true), None);
        assert_eq!(hit_btn(180, 20, 96, 1.0, true), Some(IslandBtn::Pause));
        assert_eq!(hit_btn(268, 20, 96, 1.0, true), Some(IslandBtn::Privacy));
        assert_eq!(hit_btn(360, 20, 96, 1.0, true), Some(IslandBtn::Disconnect));
        assert_eq!(lerp_rgb(rgb(0, 0, 0), rgb(100, 200, 50), 0.5), rgb(50, 100, 25));
        let bar = RECT { left: 400, top: 8, right: 638, bottom: 42 };
        assert!(!should_block_injected_mouse(0, WM_LBUTTONDOWN, POINT { x: 450, y: 20 }, Some(bar)));
        assert!(!should_block_injected_mouse(LLMHF_INJECTED, WM_LBUTTONDOWN, POINT { x: 100, y: 200 }, Some(bar)));
        assert!(!should_block_injected_mouse(LLMHF_INJECTED, WM_MOUSEMOVE, POINT { x: 450, y: 20 }, Some(bar)));
        assert!(!should_block_injected_mouse(LLMHF_INJECTED, WM_LBUTTONUP, POINT { x: 450, y: 20 }, Some(bar)));
        assert!(!should_block_injected_mouse(LLMHF_INJECTED, WM_LBUTTONDOWN, POINT { x: 638, y: 20 }, Some(bar)));
        assert!(should_block_injected_mouse(LLMHF_INJECTED, WM_LBUTTONDOWN, POINT { x: 450, y: 20 }, Some(bar)));
        assert!(should_block_injected_mouse(LLMHF_LOWER_IL_INJECTED, WM_MOUSEWHEEL, POINT { x: 450, y: 20 }, Some(bar)));
        assert!(!should_block_injected_mouse(LLMHF_INJECTED, WM_LBUTTONDOWN, POINT { x: 450, y: 20 }, None));
    }
}
