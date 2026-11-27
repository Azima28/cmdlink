use crate::rd_proto::{RdInputEvent, MOD_ALT, MOD_CTRL, MOD_SHIFT, MOD_WIN};
use std::mem::size_of;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    MapVirtualKeyW, SendInput, INPUT, INPUT_0, INPUT_KEYBOARD, INPUT_MOUSE, KEYBDINPUT,
    KEYEVENTF_EXTENDEDKEY, KEYEVENTF_KEYUP, KEYEVENTF_UNICODE, MAPVK_VK_TO_VSC, MOUSEEVENTF_ABSOLUTE,
    MOUSEEVENTF_HWHEEL, MOUSEEVENTF_LEFTDOWN, MOUSEEVENTF_LEFTUP, MOUSEEVENTF_MIDDLEDOWN,
    MOUSEEVENTF_MIDDLEUP, MOUSEEVENTF_MOVE, MOUSEEVENTF_RIGHTDOWN, MOUSEEVENTF_RIGHTUP,
    MOUSEEVENTF_VIRTUALDESK, MOUSEEVENTF_WHEEL, MOUSEINPUT, VK_APPS, VK_BACK, VK_CAPITAL,
    VK_CONTROL, VK_DELETE, VK_DIVIDE, VK_DOWN, VK_END, VK_ESCAPE, VK_F1, VK_F10, VK_F11, VK_F12,
    VK_F2, VK_F3, VK_F4, VK_F5, VK_F6, VK_F7, VK_F8, VK_F9, VK_HOME, VK_INSERT, VK_LEFT, VK_LWIN,
    VK_MENU, VK_MULTIPLY, VK_NEXT, VK_NUMLOCK, VK_NUMPAD0, VK_NUMPAD1, VK_NUMPAD2, VK_NUMPAD3,
    VK_NUMPAD4, VK_NUMPAD5, VK_NUMPAD6, VK_NUMPAD7, VK_NUMPAD8, VK_NUMPAD9, VK_OEM_1, VK_OEM_2,
    VK_OEM_3, VK_OEM_4, VK_OEM_5, VK_OEM_6, VK_OEM_7, VK_OEM_COMMA, VK_OEM_MINUS, VK_OEM_PERIOD,
    VK_OEM_PLUS, VK_PAUSE, VK_PRIOR, VK_RCONTROL, VK_RETURN, VK_RIGHT, VK_RMENU, VK_RWIN, VK_SCROLL,
    VK_SHIFT, VK_SNAPSHOT, VK_SPACE, VK_SUBTRACT, VK_TAB, VK_UP, VK_ADD, VK_DECIMAL,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    GetSystemMetrics, SM_CXSCREEN, SM_CXVIRTUALSCREEN, SM_CYSCREEN, SM_CYVIRTUALSCREEN,
    SM_XVIRTUALSCREEN, SM_YVIRTUALSCREEN,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MonRect {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
}

pub fn norm_to_virtual_desktop(
    mon: MonRect,
    norm_x: u16,
    norm_y: u16,
    vx: i32,
    vy: i32,
    vw: i32,
    vh: i32,
) -> (i32, i32) {
    let mw = (mon.right - mon.left).max(1) as i64;
    let mh = (mon.bottom - mon.top).max(1) as i64;
    let px = mon.left as i64 + ((norm_x as i64 * (mw - 1).max(0) + 32767) / 65535);
    let py = mon.top as i64 + ((norm_y as i64 * (mh - 1).max(0) + 32767) / 65535);
    let ax = if vw <= 1 {
        0
    } else {
        let dw = (vw - 1) as i64;
        (((px - vx as i64) * 65535 + dw / 2) / dw).clamp(0, 65535)
    };
    let ay = if vh <= 1 {
        0
    } else {
        let dh = (vh - 1) as i64;
        (((py - vy as i64) * 65535 + dh / 2) / dh).clamp(0, 65535)
    };
    (ax as i32, ay as i32)
}

fn virtual_metrics() -> (i32, i32, i32, i32) {
    unsafe {
        let vx = GetSystemMetrics(SM_XVIRTUALSCREEN);
        let vy = GetSystemMetrics(SM_YVIRTUALSCREEN);
        let vw = GetSystemMetrics(SM_CXVIRTUALSCREEN).max(GetSystemMetrics(SM_CXSCREEN)).max(1);
        let vh = GetSystemMetrics(SM_CYVIRTUALSCREEN).max(GetSystemMetrics(SM_CYSCREEN)).max(1);
        (vx, vy, vw, vh)
    }
}

fn virtual_bounds(rects: &[MonRect]) -> (i32, i32, i32, i32) {
    if rects.is_empty() { return virtual_metrics(); }
    let vx = rects.iter().map(|r| r.left).min().unwrap_or(0);
    let vy = rects.iter().map(|r| r.top).min().unwrap_or(0);
    let max_r = rects.iter().map(|r| r.right).max().unwrap_or(vx + 1);
    let max_b = rects.iter().map(|r| r.bottom).max().unwrap_or(vy + 1);
    (vx, vy, (max_r - vx).max(1), (max_b - vy).max(1))
}

fn resolve_mon_rect(rects: &[MonRect], monitor_idx: u8) -> Option<MonRect> {
    if !rects.is_empty() {
        return rects.get(monitor_idx as usize).copied();
    }
    if monitor_idx > 0 { return None; }
    unsafe {
        Some(MonRect {
            left: 0,
            top: 0,
            right: GetSystemMetrics(SM_CXSCREEN).max(1),
            bottom: GetSystemMetrics(SM_CYSCREEN).max(1),
        })
    }
}

pub fn inject_input_event(ev: &RdInputEvent, mon_rects: &[MonRect]) {
    let _ = crate::session_broker::switch_thread_to_input_desktop();
    match ev {
        RdInputEvent::MouseMove { monitor_idx, norm_x, norm_y } => {
            let Some((ax, ay)) = map_abs(mon_rects, *monitor_idx, *norm_x, *norm_y) else { return; };
            send_inputs(&[mouse_input(ax, ay, 0, MOUSEEVENTF_MOVE | MOUSEEVENTF_ABSOLUTE | MOUSEEVENTF_VIRTUALDESK)]);
        }
        RdInputEvent::MouseBtn { monitor_idx, norm_x, norm_y, button, action } => {
            let Some((ax, ay)) = map_abs(mon_rects, *monitor_idx, *norm_x, *norm_y) else { return; };
            let (down_f, up_f) = match button {
                1 => (MOUSEEVENTF_RIGHTDOWN, MOUSEEVENTF_RIGHTUP),
                2 => (MOUSEEVENTF_MIDDLEDOWN, MOUSEEVENTF_MIDDLEUP),
                _ => (MOUSEEVENTF_LEFTDOWN, MOUSEEVENTF_LEFTUP),
            };
            let abs = MOUSEEVENTF_MOVE | MOUSEEVENTF_ABSOLUTE | MOUSEEVENTF_VIRTUALDESK;
            let mut batch = Vec::with_capacity(5);
            batch.push(mouse_input(ax, ay, 0, abs));
            match action {
                0 => batch.push(mouse_input(ax, ay, 0, down_f | abs)),
                1 => batch.push(mouse_input(ax, ay, 0, up_f | abs)),
                2 => {
                    batch.push(mouse_input(ax, ay, 0, down_f | abs));
                    batch.push(mouse_input(ax, ay, 0, up_f | abs));
                }
                3 => {
                    batch.push(mouse_input(ax, ay, 0, down_f | abs));
                    batch.push(mouse_input(ax, ay, 0, up_f | abs));
                    batch.push(mouse_input(ax, ay, 0, down_f | abs));
                    batch.push(mouse_input(ax, ay, 0, up_f | abs));
                }
                _ => {}
            }
            send_inputs(&batch);
        }
        RdInputEvent::MouseWheel { monitor_idx, norm_x, norm_y, dx, dy } => {
            let Some((ax, ay)) = map_abs(mon_rects, *monitor_idx, *norm_x, *norm_y) else { return; };
            let abs = MOUSEEVENTF_MOVE | MOUSEEVENTF_ABSOLUTE | MOUSEEVENTF_VIRTUALDESK;
            let mut batch = Vec::with_capacity(3);
            batch.push(mouse_input(ax, ay, 0, abs));
            if *dy != 0 {
                batch.push(mouse_input(ax, ay, *dy as i32 as u32, MOUSEEVENTF_WHEEL | abs));
            }
            if *dx != 0 {
                batch.push(mouse_input(ax, ay, *dx as i32 as u32, MOUSEEVENTF_HWHEEL | abs));
            }
            send_inputs(&batch);
        }
        RdInputEvent::Key { action, mods, key } => inject_key(*action, *mods, key),
        RdInputEvent::Text { text } => inject_unicode_text(text),
    }
}

fn map_abs(rects: &[MonRect], monitor_idx: u8, norm_x: u16, norm_y: u16) -> Option<(i32, i32)> {
    let mon = resolve_mon_rect(rects, monitor_idx)?;
    let (vx, vy, vw, vh) = virtual_bounds(rects);
    Some(norm_to_virtual_desktop(mon, norm_x, norm_y, vx, vy, vw, vh))
}

fn mouse_input(dx: i32, dy: i32, mouse_data: u32, flags: u32) -> INPUT {
    INPUT {
        r#type: INPUT_MOUSE,
        Anonymous: INPUT_0 {
            mi: MOUSEINPUT { dx, dy, mouseData: mouse_data, dwFlags: flags, time: 0, dwExtraInfo: 0 },
        },
    }
}

fn send_inputs(batch: &[INPUT]) {
    if batch.is_empty() { return; }
    let _ = crate::session_broker::switch_thread_to_input_desktop();
    unsafe {
        SendInput(batch.len() as u32, batch.as_ptr(), size_of::<INPUT>() as i32);
    }
}

pub fn inject_unicode_text(text: &str) {
    if text.is_empty() { return; }
    let mut batch = Vec::with_capacity(text.len().min(64) * 2);
    for unit in text.encode_utf16() {
        batch.push(unicode_key_input(unit, false));
        batch.push(unicode_key_input(unit, true));
        if batch.len() >= 128 {
            send_inputs(&batch);
            batch.clear();
        }
    }
    send_inputs(&batch);
}

fn unicode_key_input(ch: u16, up: bool) -> INPUT {
    INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT {
                wVk: 0,
                wScan: ch,
                dwFlags: KEYEVENTF_UNICODE | if up { KEYEVENTF_KEYUP } else { 0 },
                time: 0,
                dwExtraInfo: 0,
            },
        },
    }
}

pub fn inject_key(action: u8, mods: u16, key: &str) {
    let lower = key.trim().to_ascii_lowercase();
    if lower == "ctrl_alt_del" {
        if action != 1 { try_send_sas(); }
        return;
    }
    let Some((vk, ext)) = parse_rd_vk_ext(&lower) else { return; };
    let mod_vks = collect_mod_vks(mods, vk);
    let mut batch = Vec::with_capacity(mod_vks.len() * 2 + 2);
    match action {
        0 => {
            for &m in &mod_vks { batch.push(vk_scan_input(m, is_extended_vk(m), false)); }
            batch.push(vk_scan_input(vk, ext, false));
        }
        1 => {
            batch.push(vk_scan_input(vk, ext, true));
            for &m in mod_vks.iter().rev() { batch.push(vk_scan_input(m, is_extended_vk(m), true)); }
        }
        _ => {
            for &m in &mod_vks { batch.push(vk_scan_input(m, is_extended_vk(m), false)); }
            batch.push(vk_scan_input(vk, ext, false));
            batch.push(vk_scan_input(vk, ext, true));
            for &m in mod_vks.iter().rev() { batch.push(vk_scan_input(m, is_extended_vk(m), true)); }
        }
    }
    send_inputs(&batch);
}

fn collect_mod_vks(mods: u16, main_vk: u16) -> Vec<u16> {
    let mut out = Vec::with_capacity(4);
    if (mods & MOD_CTRL) != 0 && main_vk != VK_CONTROL && main_vk != VK_RCONTROL { out.push(VK_CONTROL); }
    if (mods & MOD_ALT) != 0 && main_vk != VK_MENU && main_vk != VK_RMENU { out.push(VK_MENU); }
    if (mods & MOD_SHIFT) != 0 && main_vk != VK_SHIFT { out.push(VK_SHIFT); }
    if (mods & MOD_WIN) != 0 && main_vk != VK_LWIN && main_vk != VK_RWIN { out.push(VK_LWIN); }
    out
}

fn vk_scan_input(vk: u16, extended: bool, up: bool) -> INPUT {
    let scan = unsafe { MapVirtualKeyW(vk as u32, MAPVK_VK_TO_VSC) as u16 };
    let mut flags = if up { KEYEVENTF_KEYUP } else { 0 };
    if extended { flags |= KEYEVENTF_EXTENDEDKEY; }
    INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT { wVk: vk, wScan: scan, dwFlags: flags, time: 0, dwExtraInfo: 0 },
        },
    }
}

pub fn is_extended_vk(vk: u16) -> bool {
    matches!(
        vk,
        VK_INSERT | VK_DELETE | VK_HOME | VK_END | VK_PRIOR | VK_NEXT | VK_LEFT | VK_RIGHT
            | VK_UP | VK_DOWN | VK_LWIN | VK_RWIN | VK_APPS | VK_RCONTROL | VK_RMENU
            | VK_SNAPSHOT | VK_DIVIDE | VK_NUMLOCK
    )
}

#[allow(dead_code)]
pub fn parse_rd_vk(name: &str) -> Option<u16> {
    parse_rd_vk_ext(name).map(|(vk, _)| vk)
}

pub fn parse_rd_vk_ext(name: &str) -> Option<(u16, bool)> {
    if name.len() == 1 {
        let b = name.as_bytes()[0];
        if b.is_ascii_lowercase() { return Some(((b - b'a' + b'A') as u16, false)); }
        if b.is_ascii_digit() { return Some((b as u16, false)); }
        let vk = match b {
            b' ' => VK_SPACE,
            b'-' => VK_OEM_MINUS,
            b'=' => VK_OEM_PLUS,
            b',' => VK_OEM_COMMA,
            b'.' => VK_OEM_PERIOD,
            b';' => VK_OEM_1,
            b'/' => VK_OEM_2,
            b'`' => VK_OEM_3,
            b'[' => VK_OEM_4,
            b'\\' => VK_OEM_5,
            b']' => VK_OEM_6,
            b'\'' => VK_OEM_7,
            _ => return None,
        };
        return Some((vk, false));
    }
    match name {
        "ralt" | "altgr" => return Some((VK_RMENU, true)),
        "num0" => return Some((VK_NUMPAD0, false)),
        "num1" => return Some((VK_NUMPAD1, false)),
        "num2" => return Some((VK_NUMPAD2, false)),
        "num3" => return Some((VK_NUMPAD3, false)),
        "num4" => return Some((VK_NUMPAD4, false)),
        "num5" => return Some((VK_NUMPAD5, false)),
        "num6" => return Some((VK_NUMPAD6, false)),
        "num7" => return Some((VK_NUMPAD7, false)),
        "num8" => return Some((VK_NUMPAD8, false)),
        "num9" => return Some((VK_NUMPAD9, false)),
        "num*" => return Some((VK_MULTIPLY, false)),
        "num+" => return Some((VK_ADD, false)),
        "num-" => return Some((VK_SUBTRACT, false)),
        "num." => return Some((VK_DECIMAL, false)),
        "num/" => return Some((VK_DIVIDE, true)),
        "numenter" => return Some((VK_RETURN, true)),
        "prtscr" | "printscreen" => return Some((VK_SNAPSHOT, true)),
        _ => {}
    }
    let vk = match name {
        "ctrl" | "control" => VK_CONTROL,
        "rctrl" => VK_RCONTROL,
        "alt" => VK_MENU,
        "shift" => VK_SHIFT,
        "win" | "lwin" | "meta" | "super" => VK_LWIN,
        "rwin" => VK_RWIN,
        "enter" | "return" => VK_RETURN,
        "esc" | "escape" => VK_ESCAPE,
        "tab" => VK_TAB,
        "space" => VK_SPACE,
        "backspace" | "bksp" => VK_BACK,
        "delete" | "del" => VK_DELETE,
        "up" => VK_UP,
        "down" => VK_DOWN,
        "left" => VK_LEFT,
        "right" => VK_RIGHT,
        "home" => VK_HOME,
        "end" => VK_END,
        "ins" | "insert" => VK_INSERT,
        "pgup" | "pageup" => VK_PRIOR,
        "pgdn" | "pagedown" => VK_NEXT,
        "capslock" | "caps" => VK_CAPITAL,
        "numlock" => VK_NUMLOCK,
        "scrolllock" | "scrlk" => VK_SCROLL,
        "pause" | "break" => VK_PAUSE,
        "menu" | "apps" => VK_APPS,
        "f1" => VK_F1, "f2" => VK_F2, "f3" => VK_F3, "f4" => VK_F4,
        "f5" => VK_F5, "f6" => VK_F6, "f7" => VK_F7, "f8" => VK_F8,
        "f9" => VK_F9, "f10" => VK_F10, "f11" => VK_F11, "f12" => VK_F12,
        _ => return None,
    };
    Some((vk, is_extended_vk(vk)))
}

fn try_send_sas() {
    let res = crate::win_service::send_sas();
    let det = match &res { Ok(()) => "ok", Err(e) => e.as_str() };
    crate::audit_log::log_event("sas_request", "rd_input", det);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_multimonitor_virtual_desktop_mapping() {
        // Left secondary monitor (-1920..0, 0..1080), primary (0..1920, 0..1080) -> virtual (-1920, 0, 3840, 1080)
        let left_mon = MonRect { left: -1920, top: 0, right: 0, bottom: 1080 };
        let primary = MonRect { left: 0, top: 0, right: 1920, bottom: 1080 };
        assert_eq!(norm_to_virtual_desktop(left_mon, 0, 0, -1920, 0, 3840, 1080), (0, 0));
        assert_eq!(norm_to_virtual_desktop(primary, 65535, 65535, -1920, 0, 3840, 1080), (65535, 65535));
        let mid = norm_to_virtual_desktop(primary, 0, 0, -1920, 0, 3840, 1080);
        assert!((32760..=32785).contains(&mid.0));

        // Portrait virtual display attached at right of 1920x1080 primary -> virtual (0, 0, 2784, 1920)
        let virt = MonRect { left: 1920, top: 0, right: 2784, bottom: 1920 };
        let (ax, ay) = norm_to_virtual_desktop(virt, 0, 65535, 0, 0, 2784, 1920);
        assert_eq!(ay, 65535);
        assert_eq!((ax as i64 * 2783 + 32767) / 65535, 1920);

        // map_abs derives virtual bounds from mon_rects and drops out-of-range monitor_idx
        let rects = [primary, virt];
        assert_eq!(map_abs(&rects, 1, 0, 65535), Some((ax, ay)));
        assert_eq!(map_abs(&[left_mon, primary], 0, 0, 0), Some((0, 0)));
        assert_eq!(map_abs(&[primary], 1, 32768, 32768), None);
        assert_eq!(map_abs(&[], 1, 32768, 32768), None);
    }

    #[test]
    fn test_vk_mapping_and_extended_flags() {
        assert_eq!(parse_rd_vk("enter"), Some(VK_RETURN));
        assert_eq!(parse_rd_vk("pgdn"), Some(VK_NEXT));
        assert_eq!(parse_rd_vk("win"), Some(VK_LWIN));
        assert_eq!(parse_rd_vk("d"), Some(b'D' as u16));
        assert_eq!(parse_rd_vk("f12"), Some(VK_F12));
        assert!(is_extended_vk(VK_RIGHT));
        assert!(is_extended_vk(VK_DELETE));
        assert!(!is_extended_vk(VK_PAUSE));
        assert!(!is_extended_vk(b'A' as u16));

        assert_eq!(parse_rd_vk_ext("ralt"), Some((VK_RMENU, true)));
        assert_eq!(parse_rd_vk_ext("altgr"), Some((VK_RMENU, true)));
        for d in 0..10u16 {
            assert_eq!(parse_rd_vk_ext(&format!("num{}", d)), Some((VK_NUMPAD0 + d, false)));
        }
        assert_eq!(parse_rd_vk_ext("num*"), Some((VK_MULTIPLY, false)));
        assert_eq!(parse_rd_vk_ext("num+"), Some((VK_ADD, false)));
        assert_eq!(parse_rd_vk_ext("num-"), Some((VK_SUBTRACT, false)));
        assert_eq!(parse_rd_vk_ext("num."), Some((VK_DECIMAL, false)));
        assert_eq!(parse_rd_vk_ext("num/"), Some((VK_DIVIDE, true)));
        assert_eq!(parse_rd_vk_ext("numenter"), Some((VK_RETURN, true)));
        assert_eq!(parse_rd_vk_ext("enter"), Some((VK_RETURN, false)));
        assert_eq!(parse_rd_vk_ext("prtscr"), Some((VK_SNAPSHOT, true)));

        let ne = unsafe { vk_scan_input(VK_RETURN, true, false).Anonymous.ki };
        assert_ne!(ne.dwFlags & KEYEVENTF_EXTENDEDKEY, 0);
        let me = unsafe { vk_scan_input(VK_RETURN, false, false).Anonymous.ki };
        assert_eq!(me.dwFlags & KEYEVENTF_EXTENDEDKEY, 0);
    }
}
