use crate::autostart::wide;
use std::mem::{size_of, zeroed};
use std::ptr::{null, null_mut};
use std::sync::atomic::{AtomicBool, AtomicIsize, AtomicU64, Ordering};
use std::sync::{mpsc, Mutex, Once, OnceLock};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};
use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows_sys::Win32::Graphics::Gdi::{
    BeginPaint, CreateSolidBrush, DeleteObject, EndPaint, EnumDisplayMonitors, FillRect,
    GetMonitorInfoW, HDC, HMONITOR, MONITORINFO, PAINTSTRUCT,
};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, GetClientRect, GetMessageW,
    GetSystemMetrics, GetWindowDisplayAffinity, KillTimer, PostMessageW, PostQuitMessage,
    RegisterClassW, SetLayeredWindowAttributes, SetTimer, SetWindowDisplayAffinity, SetWindowPos,
    ShowWindow, TranslateMessage, CS_HREDRAW, CS_VREDRAW, HTTRANSPARENT, HWND_TOPMOST, LWA_ALPHA,
    MA_NOACTIVATE, MSG, SM_CXSCREEN, SM_CYSCREEN, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE,
    SW_SHOWNOACTIVATE, WDA_EXCLUDEFROMCAPTURE, WM_APP, WM_CLOSE, WM_ERASEBKGND, WM_MOUSEACTIVATE,
    WM_NCHITTEST, WM_PAINT, WM_TIMER, WNDCLASSW, WS_EX_LAYERED, WS_EX_NOACTIVATE,
    WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_EX_TRANSPARENT, WS_POPUP,
};

const CURTAIN_CLASS: &str = "CmdLinkPrivacyCurtain";
const WM_APP_CLOSE: u32 = WM_APP + 51;
const TIMER_WATCHDOG: usize = 1;
const WATCHDOG_TIMEOUT_MS: u64 = 3000;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PrivacyStatus { pub enabled: bool, pub supported: bool }

static CLASS_INIT: Once = Once::new();
static EPOCH: OnceLock<Instant> = OnceLock::new();
static LAST_HEARTBEAT_MS: AtomicU64 = AtomicU64::new(0);
static TEARDOWN_REQ: AtomicBool = AtomicBool::new(false);
static CURTAIN_ACTIVE: AtomicBool = AtomicBool::new(false);
static PRIMARY_HWND: AtomicIsize = AtomicIsize::new(0);
static CONTROLLER: Mutex<Option<JoinHandle<()>>> = Mutex::new(None);

fn mono_ms() -> u64 { EPOCH.get_or_init(Instant::now).elapsed().as_millis() as u64 + 1 }
pub fn ping_heartbeat() { LAST_HEARTBEAT_MS.store(mono_ms(), Ordering::Release); }
fn is_watchdog_expired_at(now: u64, last: u64) -> bool { last == 0 || now.saturating_sub(last) > WATCHDOG_TIMEOUT_MS }

pub fn force_teardown() {
    TEARDOWN_REQ.store(true, Ordering::Release);
    CURTAIN_ACTIVE.store(false, Ordering::Release);
    let h = PRIMARY_HWND.load(Ordering::Acquire);
    if h != 0 { unsafe { PostMessageW(h as HWND, WM_APP_CLOSE, 0, 0); } }
}

pub fn disable() -> PrivacyStatus {
    force_teardown();
    if let Ok(mut guard) = CONTROLLER.lock() {
        if let Some(th) = guard.take() { let _ = th.join(); }
    }
    PrivacyStatus { enabled: false, supported: true }
}

pub fn set_enabled(enabled: bool) -> PrivacyStatus {
    if !enabled { return disable(); }
    let mut guard = CONTROLLER.lock().unwrap();
    if CURTAIN_ACTIVE.load(Ordering::Acquire) && guard.is_some() {
        ping_heartbeat();
        return PrivacyStatus { enabled: true, supported: true };
    }
    if let Some(old) = guard.take() { force_teardown(); let _ = old.join(); }
    TEARDOWN_REQ.store(false, Ordering::Release);
    ping_heartbeat();
    let (tx, rx) = mpsc::sync_channel::<bool>(1);
    let Some(handle) = thread::Builder::new().name("cmdlink-privacy".into()).spawn(move || run_curtain_thread(tx)).ok() else {
        return PrivacyStatus { enabled: false, supported: false };
    };
    if rx.recv_timeout(Duration::from_secs(2)).unwrap_or(false) {
        *guard = Some(handle);
        PrivacyStatus { enabled: true, supported: true }
    } else {
        TEARDOWN_REQ.store(true, Ordering::Release);
        let _ = handle.join();
        PrivacyStatus { enabled: false, supported: false }
    }
}

unsafe extern "system" fn enum_mon_cb(hmon: HMONITOR, _: HDC, _: *mut RECT, lparam: LPARAM) -> windows_sys::core::BOOL {
    let vec_ptr = &mut *(lparam as *mut Vec<RECT>);
    let mut mi: MONITORINFO = zeroed();
    mi.cbSize = size_of::<MONITORINFO>() as u32;
    if GetMonitorInfoW(hmon, &mut mi) != 0 { vec_ptr.push(mi.rcMonitor); }
    1
}

fn collect_monitor_rects() -> Vec<RECT> {
    let mons = crate::rd_capture::enumerate_monitors();
    if !mons.is_empty() {
        return mons
            .into_iter()
            .filter(|m| !m.is_virtual)
            .map(|m| RECT { left: m.rect.left, top: m.rect.top, right: m.rect.right, bottom: m.rect.bottom })
            .collect();
    }
    let mut rects = Vec::new();
    unsafe {
        EnumDisplayMonitors(null_mut(), null(), Some(enum_mon_cb), &mut rects as *mut _ as LPARAM);
        if rects.is_empty() {
            rects.push(RECT { left: 0, top: 0, right: GetSystemMetrics(SM_CXSCREEN).max(1), bottom: GetSystemMetrics(SM_CYSCREEN).max(1) });
        }
    }
    rects
}

fn run_curtain_thread(ready_tx: mpsc::SyncSender<bool>) {
    unsafe {
        let hinst = GetModuleHandleW(null());
        let cls = wide(CURTAIN_CLASS);
        CLASS_INIT.call_once(|| {
            let wc = WNDCLASSW { style: CS_HREDRAW | CS_VREDRAW, lpfnWndProc: Some(curtain_wnd_proc), hInstance: hinst, lpszClassName: cls.as_ptr(), ..zeroed() };
            RegisterClassW(&wc);
        });
        let rects = collect_monitor_rects();
        if rects.is_empty() {
            let _ = ready_tx.send(false);
            return;
        }
        let mut hwnds: Vec<HWND> = Vec::with_capacity(rects.len());
        let ex_style = WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_LAYERED | WS_EX_TRANSPARENT;
        for r in rects {
            let hwnd = CreateWindowExW(
                ex_style, cls.as_ptr(), wide("CmdLink Privacy").as_ptr(), WS_POPUP,
                r.left, r.top, (r.right - r.left).max(1), (r.bottom - r.top).max(1), null_mut(), null_mut(), hinst, null(),
            );
            if hwnd.is_null() { destroy_all(&hwnds); let _ = ready_tx.send(false); return; }
            hwnds.push(hwnd);
            SetLayeredWindowAttributes(hwnd, 0, 255, LWA_ALPHA);
            let ok_set = SetWindowDisplayAffinity(hwnd, WDA_EXCLUDEFROMCAPTURE) != 0;
            let mut aff: u32 = 0;
            if !ok_set || GetWindowDisplayAffinity(hwnd, &mut aff) == 0 || aff != WDA_EXCLUDEFROMCAPTURE {
                destroy_all(&hwnds);
                let _ = ready_tx.send(false);
                return;
            }
        }
        let primary = hwnds[0];
        PRIMARY_HWND.store(primary as isize, Ordering::Release);
        CURTAIN_ACTIVE.store(true, Ordering::Release);
        for &h in &hwnds {
            SetWindowPos(h, HWND_TOPMOST, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
            ShowWindow(h, SW_SHOWNOACTIVATE);
        }
        SetTimer(primary, TIMER_WATCHDOG, 250, None);
        let _ = ready_tx.send(true);
        let mut msg: MSG = zeroed();
        while GetMessageW(&mut msg, null_mut(), 0, 0) > 0 { TranslateMessage(&msg); DispatchMessageW(&msg); }
        KillTimer(primary, TIMER_WATCHDOG);
        PRIMARY_HWND.store(0, Ordering::Release);
        CURTAIN_ACTIVE.store(false, Ordering::Release);
        destroy_all(&hwnds);
    }
}

unsafe fn destroy_all(hwnds: &[HWND]) {
    for &h in hwnds { if !h.is_null() { DestroyWindow(h); } }
}

unsafe extern "system" fn curtain_wnd_proc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    match msg {
        WM_NCHITTEST => HTTRANSPARENT as isize,
        WM_MOUSEACTIVATE => MA_NOACTIVATE as isize,
        WM_ERASEBKGND => 1,
        WM_PAINT => {
            let mut ps: PAINTSTRUCT = zeroed();
            let dc = BeginPaint(hwnd, &mut ps);
            let mut cr: RECT = zeroed();
            GetClientRect(hwnd, &mut cr);
            let br = CreateSolidBrush(0);
            FillRect(dc, &cr, br);
            DeleteObject(br as _);
            EndPaint(hwnd, &ps);
            0
        }
        WM_TIMER if wparam == TIMER_WATCHDOG => {
            if TEARDOWN_REQ.load(Ordering::Acquire) || is_watchdog_expired_at(mono_ms(), LAST_HEARTBEAT_MS.load(Ordering::Acquire)) {
                PostQuitMessage(0);
            }
            0
        }
        WM_APP_CLOSE | WM_CLOSE => { PostQuitMessage(0); 0 }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_watchdog_timeout_math() {
        assert!(is_watchdog_expired_at(5000, 0));
        assert!(!is_watchdog_expired_at(5000, 3000));
        assert!(!is_watchdog_expired_at(6000, 3000));
        assert!(is_watchdog_expired_at(6001, 3000));
        ping_heartbeat();
        assert!(!is_watchdog_expired_at(mono_ms(), LAST_HEARTBEAT_MS.load(Ordering::Acquire)));
    }
}
