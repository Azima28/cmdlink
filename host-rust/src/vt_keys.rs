#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct VtInputModes {
    pub app_cursor: bool,
    pub bracketed_paste: bool,
    pub kitty_flags: u8,
}

pub fn scan_vt_input_modes(modes: &mut VtInputModes, chunk: &str) {
    let bytes = chunk.as_bytes();
    let mut i = 0usize;
    while i < bytes.len() {
        if bytes[i] == 0x1b && i + 1 < bytes.len() {
            if bytes[i + 1] == b'c' {
                *modes = VtInputModes::default();
                i += 2;
                continue;
            }
            if bytes[i + 1] == b'[' {
                let mut j = i + 2;
                while j < bytes.len() && (0x20..=0x3F).contains(&bytes[j]) {
                    j += 1;
                }
                if j < bytes.len() && (0x40..=0x7E).contains(&bytes[j]) {
                    let body = &chunk[i + 2..j];
                    let final_b = bytes[j];
                    if let Some(rest) = body.strip_prefix('?') {
                        if final_b == b'h' || final_b == b'l' {
                            let enable = final_b == b'h';
                            for part in rest.split(';') {
                                match part {
                                    "1" => modes.app_cursor = enable,
                                    "2004" => modes.bracketed_paste = enable,
                                    _ => {}
                                }
                            }
                        }
                    } else if let Some(rest) = body.strip_prefix('>') {
                        if final_b == b'u' {
                            let first = rest.split(';').next().unwrap_or("");
                            if first.is_empty() {
                                modes.kitty_flags = 0;
                            } else if let Ok(v) = first.parse::<u32>() {
                                modes.kitty_flags = v.min(u8::MAX as u32) as u8;
                            }
                        }
                    } else if let Some(rest) = body.strip_prefix('<') {
                        if final_b == b'u' && rest.bytes().all(|b| b.is_ascii_digit()) {
                            modes.kitty_flags = 0;
                        }
                    }
                    i = j + 1;
                    continue;
                }
                i = j;
                continue;
            }
        }
        i += 1;
    }
}

fn cursor_or_nav(letter: char, mod_code: u8, app_cursor: bool) -> String {
    if mod_code > 1 {
        format!("\x1b[1;{}{}", mod_code, letter)
    } else if app_cursor {
        format!("\x1bO{}", letter)
    } else {
        format!("\x1b[{}", letter)
    }
}

#[allow(dead_code)]
pub fn key_to_vt_sequence(lower: &str, ctrl: bool, alt: bool, shift: bool) -> Option<String> {
    key_to_vt_sequence_with_modes(lower, ctrl, alt, shift, VtInputModes::default())
}

pub fn key_to_vt_sequence_with_modes(
    lower: &str,
    ctrl: bool,
    alt: bool,
    shift: bool,
    modes: VtInputModes,
) -> Option<String> {
    let mod_code: u8 = 1
        + if shift { 1 } else { 0 }
        + if alt { 2 } else { 0 }
        + if ctrl { 4 } else { 0 };

    let seq = match lower {
        "esc" | "escape" => "\x1b".to_string(),
        "tab" => {
            if shift {
                "\x1b[Z".to_string()
            } else {
                "\t".to_string()
            }
        }
        "enter" | "return" => {
            if alt && !ctrl {
                "\x1b\r".to_string()
            } else {
                "\r".to_string()
            }
        }
        "backspace" | "bksp" => {
            if alt {
                "\x1b\x7f".to_string()
            } else {
                "\x7f".to_string()
            }
        }
        "space" => " ".to_string(),
        "up" => cursor_or_nav('A', mod_code, modes.app_cursor),
        "down" => cursor_or_nav('B', mod_code, modes.app_cursor),
        "right" => cursor_or_nav('C', mod_code, modes.app_cursor),
        "left" => cursor_or_nav('D', mod_code, modes.app_cursor),
        "home" => cursor_or_nav('H', mod_code, modes.app_cursor),
        "end" => cursor_or_nav('F', mod_code, modes.app_cursor),
        "ins" | "insert" => "\x1b[2~".to_string(),
        "del" | "delete" => "\x1b[3~".to_string(),
        "pgup" | "pageup" => "\x1b[5~".to_string(),
        "pgdn" | "pagedown" => "\x1b[6~".to_string(),
        "f1" => "\x1bOP".to_string(),
        "f2" => "\x1bOQ".to_string(),
        "f3" => "\x1bOR".to_string(),
        "f4" => "\x1bOS".to_string(),
        "f5" => "\x1b[15~".to_string(),
        "f6" => "\x1b[17~".to_string(),
        "f7" => "\x1b[18~".to_string(),
        "f8" => "\x1b[19~".to_string(),
        "f9" => "\x1b[20~".to_string(),
        "f10" => "\x1b[21~".to_string(),
        "f11" => "\x1b[23~".to_string(),
        "f12" => "\x1b[24~".to_string(),
        s if s.chars().count() == 1 => {
            let ch = s.chars().next()?;
            if ctrl && ch.is_ascii_lowercase() {
                let code = (ch as u8 - b'a' + 1) as char;
                if alt {
                    format!("\x1b{}", code)
                } else {
                    code.to_string()
                }
            } else {
                let out_ch = if shift { ch.to_ascii_uppercase() } else { ch };
                if alt {
                    format!("\x1b{}", out_ch)
                } else {
                    out_ch.to_string()
                }
            }
        }
        _ => return None,
    };
    Some(seq)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_scan_vt_input_modes_decckm_paste_kitty_and_reset() {
        let mut m = VtInputModes::default();
        scan_vt_input_modes(&mut m, "\x1b[?1h\x1b[?2004h\x1b[>5u");
        assert_eq!(m, VtInputModes { app_cursor: true, bracketed_paste: true, kitty_flags: 5 });

        scan_vt_input_modes(&mut m, "\x1b[?1l");
        assert!(!m.app_cursor && m.bracketed_paste && m.kitty_flags == 5);

        scan_vt_input_modes(&mut m, "\x1b[?2004l\x1b[<u");
        assert_eq!(m, VtInputModes::default());

        scan_vt_input_modes(&mut m, "\x1b[?1;2004h\x1b[>31u");
        assert_eq!(m, VtInputModes { app_cursor: true, bracketed_paste: true, kitty_flags: 31 });

        scan_vt_input_modes(&mut m, "\x1b[?1;2004l\x1b[>u");
        assert_eq!(m, VtInputModes::default());

        scan_vt_input_modes(&mut m, "\x1b[?1;2004h\x1b[>9u\x1b[?u");
        assert_eq!(m.kitty_flags, 9);
        scan_vt_input_modes(&mut m, "\x1bc");
        assert_eq!(m, VtInputModes::default());
    }

    #[test]
    fn test_key_to_vt_sequence_with_modes_arrows_and_enter() {
        let normal = VtInputModes::default();
        let app = VtInputModes { app_cursor: true, bracketed_paste: true, kitty_flags: 7 };

        assert_eq!(key_to_vt_sequence("up", false, false, false).as_deref(), Some("\x1b[A"));
        assert_eq!(key_to_vt_sequence_with_modes("up", false, false, false, normal).as_deref(), Some("\x1b[A"));
        assert_eq!(key_to_vt_sequence_with_modes("up", false, false, false, app).as_deref(), Some("\x1bOA"));
        assert_eq!(key_to_vt_sequence_with_modes("down", false, false, false, app).as_deref(), Some("\x1bOB"));
        assert_eq!(key_to_vt_sequence_with_modes("right", false, false, false, app).as_deref(), Some("\x1bOC"));
        assert_eq!(key_to_vt_sequence_with_modes("left", false, false, false, app).as_deref(), Some("\x1bOD"));
        assert_eq!(key_to_vt_sequence_with_modes("home", false, false, false, app).as_deref(), Some("\x1bOH"));
        assert_eq!(key_to_vt_sequence_with_modes("end", false, false, false, app).as_deref(), Some("\x1bOF"));

        assert_eq!(key_to_vt_sequence_with_modes("up", true, false, false, app).as_deref(), Some("\x1b[1;5A"));
        assert_eq!(key_to_vt_sequence_with_modes("home", false, false, true, app).as_deref(), Some("\x1b[1;2H"));
        assert_eq!(key_to_vt_sequence_with_modes("end", false, true, false, app).as_deref(), Some("\x1b[1;3F"));

        assert_eq!(key_to_vt_sequence_with_modes("enter", false, false, false, app).as_deref(), Some("\r"));
        assert_eq!(key_to_vt_sequence_with_modes("return", false, false, true, app).as_deref(), Some("\r"));
        assert_eq!(key_to_vt_sequence_with_modes("enter", true, false, false, app).as_deref(), Some("\r"));
        assert_eq!(key_to_vt_sequence_with_modes("enter", false, true, false, app).as_deref(), Some("\x1b\r"));
        assert_eq!(key_to_vt_sequence_with_modes("enter", true, true, false, app).as_deref(), Some("\r"));
    }
}
