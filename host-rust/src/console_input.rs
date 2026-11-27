use std::fmt::Write as _;
use windows_sys::Win32::Foundation::HANDLE;
use windows_sys::Win32::System::Console::{
    GenerateConsoleCtrlEvent, WriteConsoleInputW, CTRL_C_EVENT, ENHANCED_KEY, INPUT_RECORD,
    INPUT_RECORD_0, KEY_EVENT, KEY_EVENT_RECORD, KEY_EVENT_RECORD_0, LEFT_ALT_PRESSED,
    LEFT_CTRL_PRESSED, SHIFT_PRESSED,
};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    MapVirtualKeyW, VkKeyScanW, VK_BACK, VK_CONTROL, VK_DELETE, VK_DOWN, VK_END, VK_ESCAPE, VK_F1,
    VK_F10, VK_F11, VK_F12, VK_F2, VK_F3, VK_F4, VK_F5, VK_F6, VK_F7, VK_F8, VK_F9, VK_HOME,
    VK_INSERT, VK_LEFT, VK_MENU, VK_NEXT, VK_PRIOR, VK_RETURN, VK_RIGHT, VK_SHIFT, VK_SPACE,
    VK_TAB, VK_UP,
};

/// Converts Win32 4-bit console foreground/background attribute to ANSI SGR.
pub fn append_win32_attr_ansi(out: &mut String, attr: u16) {
    const FG_TABLE: [u8; 16] = [
        30, 34, 32, 36, 31, 35, 33, 37, 90, 94, 92, 96, 91, 95, 93, 97,
    ];
    const BG_TABLE: [u8; 16] = [
        40, 44, 42, 46, 41, 45, 43, 47, 100, 104, 102, 106, 101, 105, 103, 107,
    ];
    let fg = (attr & 0x0F) as usize;
    let bg = ((attr >> 4) & 0x0F) as usize;
    if attr == 0x07 {
        out.push_str("\x1b[0m");
    } else if bg == 0 {
        let _ = write!(out, "\x1b[0;{}m", FG_TABLE[fg]);
    } else {
        let _ = write!(out, "\x1b[0;{};{}m", FG_TABLE[fg], BG_TABLE[bg]);
    }
}

/// Injects a structured key + modifiers (e.g. Shift+Tab, Ctrl+L, F1-F12, Home/End/Ins/Del/PgUp/PgDn)
/// into an attached Windows console's CONIN$ with full scan codes, ENHANCED_KEY flags, and modifier edges.
pub unsafe fn inject_key_event(h_conin: HANDLE, key: &str, ctrl: bool, alt: bool, shift: bool) -> bool {
    let lower = key.trim().to_ascii_lowercase();
    if ctrl && !alt && !shift && lower == "c" {
        GenerateConsoleCtrlEvent(CTRL_C_EVENT, 0);
        return true;
    }
    let Some((vk, base_unicode, enhanced)) = map_console_key(&lower, ctrl, shift) else { return true; };

    let mut mods = 0u32;
    if ctrl { mods |= LEFT_CTRL_PRESSED; }
    if alt { mods |= LEFT_ALT_PRESSED; }
    if shift { mods |= SHIFT_PRESSED; }
    let key_state = mods | if enhanced { ENHANCED_KEY } else { 0 };

    let mut records: Vec<INPUT_RECORD> = Vec::with_capacity(8);
    if ctrl { push_single_key(&mut records, VK_CONTROL, 0, LEFT_CTRL_PRESSED, true); }
    if alt { push_single_key(&mut records, VK_MENU, 0, mods & (LEFT_CTRL_PRESSED | LEFT_ALT_PRESSED), true); }
    if shift { push_single_key(&mut records, VK_SHIFT, 0, mods, true); }
    push_single_key(&mut records, vk, base_unicode, key_state, true);
    push_single_key(&mut records, vk, base_unicode, key_state, false);
    if shift { push_single_key(&mut records, VK_SHIFT, 0, mods & !SHIFT_PRESSED, false); }
    if alt { push_single_key(&mut records, VK_MENU, 0, mods & !(SHIFT_PRESSED | LEFT_ALT_PRESSED), false); }
    if ctrl { push_single_key(&mut records, VK_CONTROL, 0, 0, false); }
    flush_records(h_conin, &mut records)
}

fn map_console_key(lower: &str, ctrl: bool, shift: bool) -> Option<(u16, u16, bool)> {
    match lower {
        "esc" | "escape" => return Some((VK_ESCAPE, 0x1B, false)),
        "tab" => return Some((VK_TAB, if ctrl { 0 } else { '\t' as u16 }, false)),
        "enter" | "return" => return Some((VK_RETURN, '\r' as u16, false)),
        "backspace" | "bksp" => return Some((VK_BACK, 0x08, false)),
        "space" => return Some((VK_SPACE, ' ' as u16, false)),
        "up" => return Some((VK_UP, 0, true)),
        "down" => return Some((VK_DOWN, 0, true)),
        "left" => return Some((VK_LEFT, 0, true)),
        "right" => return Some((VK_RIGHT, 0, true)),
        "home" => return Some((VK_HOME, 0, true)),
        "end" => return Some((VK_END, 0, true)),
        "ins" | "insert" => return Some((VK_INSERT, 0, true)),
        "del" | "delete" => return Some((VK_DELETE, 0, true)),
        "pgup" | "pageup" => return Some((VK_PRIOR, 0, true)),
        "pgdn" | "pagedown" => return Some((VK_NEXT, 0, true)),
        "f1" => return Some((VK_F1, 0, false)),
        "f2" => return Some((VK_F2, 0, false)),
        "f3" => return Some((VK_F3, 0, false)),
        "f4" => return Some((VK_F4, 0, false)),
        "f5" => return Some((VK_F5, 0, false)),
        "f6" => return Some((VK_F6, 0, false)),
        "f7" => return Some((VK_F7, 0, false)),
        "f8" => return Some((VK_F8, 0, false)),
        "f9" => return Some((VK_F9, 0, false)),
        "f10" => return Some((VK_F10, 0, false)),
        "f11" => return Some((VK_F11, 0, false)),
        "f12" => return Some((VK_F12, 0, false)),
        _ => {}
    }

    let mut chars = lower.chars();
    let ch = chars.next()?;
    if chars.next().is_some() {
        return None;
    }
    if ch.is_ascii_lowercase() {
        let vk = (ch as u8 - b'a' + b'A') as u16;
        let uni = if ctrl {
            (ch as u8 - b'a' + 1) as u16
        } else if shift {
            ch.to_ascii_uppercase() as u16
        } else {
            ch as u16
        };
        return Some((vk, uni, false));
    }
    if ch.is_ascii_digit() {
        return Some((ch as u16, if ctrl { 0 } else { ch as u16 }, false));
    }
    let unit = ch as u16;
    let vk_res = unsafe { VkKeyScanW(unit) };
    let vk = if vk_res != -1 { (vk_res & 0xFF) as u16 } else { 0 };
    Some((vk, unit, false))
}

#[derive(Clone, Copy)]
enum ConsoleStep {
    Record(INPUT_RECORD),
    Key { key: &'static str, ctrl: bool, alt: bool, shift: bool },
    CtrlC,
}

fn decode_xterm_mods(m: u32) -> Option<(bool, bool, bool)> {
    if m == 0 {
        return None;
    }
    let bits = m - 1;
    Some(((bits & 4) != 0, (bits & 2) != 0, (bits & 1) != 0))
}

fn parse_two_params(body: &str) -> Option<(u32, u32)> {
    let mut parts = body.split(';');
    let p0 = parts.next()?;
    let p1 = parts.next()?;
    if parts.next().is_some() {
        return None;
    }
    let first = if p0.is_empty() { 1 } else { p0.parse::<u32>().ok()? };
    let second = p1.parse::<u32>().ok()?;
    Some((first, second))
}

fn map_tilde_key(code: u32) -> Option<(&'static str, u16, bool)> {
    match code {
        1 | 7 => Some(("home", VK_HOME, true)),
        2 => Some(("ins", VK_INSERT, true)),
        3 => Some(("del", VK_DELETE, true)),
        4 | 8 => Some(("end", VK_END, true)),
        5 => Some(("pgup", VK_PRIOR, true)),
        6 => Some(("pgdn", VK_NEXT, true)),
        15 => Some(("f5", VK_F5, false)),
        17 => Some(("f6", VK_F6, false)),
        18 => Some(("f7", VK_F7, false)),
        19 => Some(("f8", VK_F8, false)),
        20 => Some(("f9", VK_F9, false)),
        21 => Some(("f10", VK_F10, false)),
        23 => Some(("f11", VK_F11, false)),
        24 => Some(("f12", VK_F12, false)),
        _ => None,
    }
}

fn push_step_vk(steps: &mut Vec<ConsoleStep>, vk: u16, unicode: u16, ctrl_state: u32) {
    let mut tmp = Vec::with_capacity(2);
    unsafe { push_vk(&mut tmp, vk, unicode, ctrl_state); }
    for r in tmp {
        steps.push(ConsoleStep::Record(r));
    }
}

fn parse_console_input(data: &str) -> Vec<ConsoleStep> {
    let mut steps: Vec<ConsoleStep> = Vec::with_capacity(data.len() * 2);
    let chars: Vec<char> = data.chars().collect();
    let mut i = 0;

    while i < chars.len() {
        let ch = chars[i];
        if ch == '\x1b' && i + 1 < chars.len() && chars[i + 1] == 'O' {
            if i + 2 < chars.len() {
                match chars[i + 2] {
                    'A' => push_step_vk(&mut steps, VK_UP, 0, ENHANCED_KEY),
                    'B' => push_step_vk(&mut steps, VK_DOWN, 0, ENHANCED_KEY),
                    'C' => push_step_vk(&mut steps, VK_RIGHT, 0, ENHANCED_KEY),
                    'D' => push_step_vk(&mut steps, VK_LEFT, 0, ENHANCED_KEY),
                    'H' => push_step_vk(&mut steps, VK_HOME, 0, ENHANCED_KEY),
                    'F' => push_step_vk(&mut steps, VK_END, 0, ENHANCED_KEY),
                    'P' => push_step_vk(&mut steps, VK_F1, 0, 0),
                    'Q' => push_step_vk(&mut steps, VK_F2, 0, 0),
                    'R' => push_step_vk(&mut steps, VK_F3, 0, 0),
                    'S' => push_step_vk(&mut steps, VK_F4, 0, 0),
                    _ => {}
                }
                i += 3;
            } else {
                i += 2;
            }
            continue;
        }

        if ch == '\x1b' && i + 1 < chars.len() && chars[i + 1] == '[' {
            let mut j = i + 2;
            while j < chars.len() && ('\x20'..='\x3f').contains(&chars[j]) {
                j += 1;
            }
            if j < chars.len() && ('\x40'..='\x7e').contains(&chars[j]) {
                let body: String = chars[i + 2..j].iter().collect();
                let fin = chars[j];
                i = j + 1;
                if body.starts_with(['?', '>', '<', '=']) {
                    continue;
                }
                match fin {
                    'A' | 'B' | 'C' | 'D' | 'H' | 'F' => {
                        let (key_name, vk) = match fin {
                            'A' => ("up", VK_UP),
                            'B' => ("down", VK_DOWN),
                            'C' => ("right", VK_RIGHT),
                            'D' => ("left", VK_LEFT),
                            'H' => ("home", VK_HOME),
                            _ => ("end", VK_END),
                        };
                        if body.is_empty() {
                            push_step_vk(&mut steps, vk, 0, ENHANCED_KEY);
                        } else if let Some((1, m)) = parse_two_params(&body) {
                            if let Some((ctrl, alt, shift)) = decode_xterm_mods(m) {
                                if ctrl || alt || shift {
                                    steps.push(ConsoleStep::Key { key: key_name, ctrl, alt, shift });
                                } else {
                                    push_step_vk(&mut steps, vk, 0, ENHANCED_KEY);
                                }
                            }
                        }
                    }
                    'Z' if body.is_empty() => {
                        steps.push(ConsoleStep::Key { key: "tab", ctrl: false, alt: false, shift: true });
                    }
                    '~' => {
                        let parts: Vec<&str> = body.split(';').collect();
                        let code = parts.first().and_then(|s| s.parse::<u32>().ok());
                        let mod_val = parts.get(1).and_then(|s| s.parse::<u32>().ok()).unwrap_or(1);
                        if matches!(code, Some(200) | Some(201)) || parts.len() > 2 {
                            continue;
                        }
                        if let Some(c) = code {
                            if let Some((key_name, vk, enhanced)) = map_tilde_key(c) {
                                if let Some((ctrl, alt, shift)) = decode_xterm_mods(mod_val) {
                                    if ctrl || alt || shift {
                                        steps.push(ConsoleStep::Key { key: key_name, ctrl, alt, shift });
                                    } else {
                                        push_step_vk(&mut steps, vk, 0, if enhanced { ENHANCED_KEY } else { 0 });
                                    }
                                }
                            }
                        }
                    }
                    _ => {}
                }
                continue;
            }
            i = j;
            continue;
        }

        match ch {
            '\x03' => steps.push(ConsoleStep::CtrlC),
            c if (c as u32) >= 1 && (c as u32) <= 26 && c != '\t' && c != '\n' && c != '\r' && c != '\x08' => {
                let letter = (b'A' + (c as u8 - 1)) as u16;
                push_step_vk(&mut steps, letter, c as u16, LEFT_CTRL_PRESSED);
            }
            '\r' => {
                push_step_vk(&mut steps, VK_RETURN, '\r' as u16, 0);
                if i + 1 < chars.len() && chars[i + 1] == '\n' {
                    i += 1;
                }
            }
            '\n' => push_step_vk(&mut steps, VK_RETURN, '\r' as u16, 0),
            '\x08' | '\x7f' => push_step_vk(&mut steps, VK_BACK, 0x08, 0),
            '\t' => push_step_vk(&mut steps, VK_TAB, '\t' as u16, 0),
            '\x1b' => push_step_vk(&mut steps, VK_ESCAPE, 0x1B, 0),
            c => {
                let mut utf16 = [0u16; 2];
                for &mut unit in c.encode_utf16(&mut utf16) {
                    let vk_res = unsafe { VkKeyScanW(unit) };
                    let (vk, ctrl) = if vk_res != -1 {
                        let vk_code = (vk_res & 0xFF) as u16;
                        let shift_state = (vk_res >> 8) & 0xFF;
                        let mut mods = 0u32;
                        if (shift_state & 1) != 0 { mods |= SHIFT_PRESSED; }
                        if (shift_state & 2) != 0 { mods |= LEFT_CTRL_PRESSED; }
                        (vk_code, mods)
                    } else {
                        (0u16, 0u32)
                    };
                    push_step_vk(&mut steps, vk, unit, ctrl);
                }
            }
        }
        i += 1;
    }

    steps
}

/// Injects UTF-8 text and ANSI control sequences into an attached Windows console's CONIN$.
pub unsafe fn inject_input(h_conin: HANDLE, data: &str) -> bool {
    let steps = parse_console_input(data);
    let mut records: Vec<INPUT_RECORD> = Vec::with_capacity(steps.len());
    for step in steps {
        match step {
            ConsoleStep::Record(rec) => records.push(rec),
            ConsoleStep::Key { key, ctrl, alt, shift } => {
                if !flush_records(h_conin, &mut records) || !inject_key_event(h_conin, key, ctrl, alt, shift) {
                    return false;
                }
            }
            ConsoleStep::CtrlC => {
                if !flush_records(h_conin, &mut records) { return false; }
                GenerateConsoleCtrlEvent(CTRL_C_EVENT, 0);
            }
        }
    }
    flush_records(h_conin, &mut records)
}

unsafe fn flush_records(h_conin: HANDLE, records: &mut Vec<INPUT_RECORD>) -> bool {
    if records.is_empty() { return true; }
    let (mut offset, mut zero_spins, mut ok_all) = (0usize, 0u32, true);
    while offset < records.len() {
        let to_write = (records.len() - offset).min(1024) as u32;
        let mut written: u32 = 0;
        if WriteConsoleInputW(h_conin, records[offset..].as_ptr(), to_write, &mut written) == 0 {
            ok_all = false;
            break;
        }
        if written == 0 {
            zero_spins += 1;
            if zero_spins > 5000 { ok_all = false; break; }
            std::thread::sleep(std::time::Duration::from_millis(1));
        } else {
            zero_spins = 0;
            offset += written as usize;
        }
    }
    records.clear();
    ok_all
}

unsafe fn push_single_key(records: &mut Vec<INPUT_RECORD>, vk: u16, unicode: u16, ctrl_state: u32, down: bool) {
    let scan = if vk != 0 { MapVirtualKeyW(vk as u32, 0) as u16 } else { 0 };
    records.push(INPUT_RECORD {
        EventType: KEY_EVENT as u16,
        Event: INPUT_RECORD_0 {
            KeyEvent: KEY_EVENT_RECORD {
                bKeyDown: if down { 1 } else { 0 },
                wRepeatCount: 1,
                wVirtualKeyCode: vk,
                wVirtualScanCode: scan,
                uChar: KEY_EVENT_RECORD_0 { UnicodeChar: unicode },
                dwControlKeyState: ctrl_state,
            },
        },
    });
}

unsafe fn push_vk(records: &mut Vec<INPUT_RECORD>, vk: u16, unicode: u16, ctrl_state: u32) {
    push_single_key(records, vk, unicode, ctrl_state, true);
    push_single_key(records, vk, unicode, ctrl_state, false);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn has_escape_record(steps: &[ConsoleStep]) -> bool {
        steps.iter().any(|s| match s {
            ConsoleStep::Record(r) => unsafe { r.Event.KeyEvent.wVirtualKeyCode == VK_ESCAPE },
            _ => false,
        })
    }

    fn down_vks(steps: &[ConsoleStep]) -> Vec<u16> {
        steps.iter().filter_map(|s| match s {
            ConsoleStep::Record(r) => unsafe {
                if r.Event.KeyEvent.bKeyDown != 0 { Some(r.Event.KeyEvent.wVirtualKeyCode) } else { None }
            },
            _ => None,
        }).collect()
    }

    fn key_events(steps: &[ConsoleStep]) -> Vec<(&'static str, bool, bool, bool)> {
        steps.iter().filter_map(|s| match s {
            ConsoleStep::Key { key, ctrl, alt, shift } => Some((*key, *ctrl, *alt, *shift)),
            _ => None,
        }).collect()
    }

    #[test]
    fn test_ss3_sequences_and_no_stray_escape() {
        let steps = parse_console_input("\x1bOA\x1bOB\x1bOC\x1bOD\x1bOH\x1bOF\x1bOP\x1bOQ\x1bOR\x1bOS");
        assert!(!has_escape_record(&steps));
        assert_eq!(
            down_vks(&steps),
            vec![VK_UP, VK_DOWN, VK_RIGHT, VK_LEFT, VK_HOME, VK_END, VK_F1, VK_F2, VK_F3, VK_F4]
        );
    }

    #[test]
    fn test_modified_csi_arrows_tilde_and_tab() {
        let steps = parse_console_input("\x1b[1;5A\x1b[1;2D\x1b[1;3H\x1b[1;6F\x1b[3;2~\x1b[5;5~\x1b[6;3~\x1b[Z");
        assert!(!has_escape_record(&steps));
        assert_eq!(
            key_events(&steps),
            vec![
                ("up", true, false, false),
                ("left", false, false, true),
                ("home", false, true, false),
                ("end", true, false, true),
                ("del", false, false, true),
                ("pgup", true, false, false),
                ("pgdn", false, true, false),
                ("tab", false, false, true),
            ]
        );
    }

    #[test]
    fn test_bracketed_paste_and_unknown_csi_emit_zero_escape() {
        let pasted = parse_console_input("\x1b[200~abc\x1b[201~");
        assert!(!has_escape_record(&pasted));
        let chars: Vec<u16> = pasted.iter().filter_map(|s| match s {
            ConsoleStep::Record(r) => unsafe {
                if r.Event.KeyEvent.bKeyDown != 0 { Some(r.Event.KeyEvent.uChar.UnicodeChar) } else { None }
            },
            _ => None,
        }).collect();
        assert_eq!(chars, vec!['a' as u16, 'b' as u16, 'c' as u16]);

        let unknown = parse_console_input("\x1b[?2004h\x1b[>1u\x1b[13;2u\x1b[31m\x1b[99~\x1b[1;");
        assert!(unknown.is_empty());
        assert!(!has_escape_record(&unknown));

        let bare_esc = parse_console_input("\x1b");
        assert_eq!(down_vks(&bare_esc), vec![VK_ESCAPE]);
    }
}
