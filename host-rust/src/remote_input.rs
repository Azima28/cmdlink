use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    SendInput, INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT, KEYEVENTF_KEYUP, VK_APPS, VK_BACK,
    VK_CONTROL, VK_DELETE, VK_DOWN, VK_END, VK_ESCAPE, VK_F1, VK_F10, VK_F11, VK_F12, VK_F2,
    VK_F3, VK_F4, VK_F5, VK_F6, VK_F7, VK_F8, VK_F9, VK_HOME, VK_INSERT, VK_LEFT, VK_LWIN,
    VK_MENU, VK_NEXT, VK_PAUSE, VK_PRIOR, VK_RETURN, VK_RIGHT, VK_SCROLL, VK_SHIFT, VK_SNAPSHOT,
    VK_SPACE, VK_TAB, VK_UP,
};

pub fn send_os_key_with_mods(
    key: &str,
    ctrl: bool,
    alt: bool,
    shift: bool,
    win: bool,
) -> Result<(), String> {
    let mut keys: Vec<String> = Vec::with_capacity(5);
    if ctrl {
        keys.push("ctrl".to_string());
    }
    if alt {
        keys.push("alt".to_string());
    }
    if shift {
        keys.push("shift".to_string());
    }
    if win {
        keys.push("win".to_string());
    }
    if !key.is_empty()
        && !matches!(
            key.to_ascii_lowercase().as_str(),
            "win" | "meta" | "super" if win
        )
    {
        keys.push(key.to_string());
    }
    if keys.is_empty() {
        return Ok(());
    }
    send_key_combo(&keys)
}

fn send_key_combo(keys: &[String]) -> Result<(), String> {
    let mut vks: Vec<u16> = Vec::with_capacity(keys.len());
    for k in keys {
        let vk = parse_vk(k).ok_or_else(|| format!("Unknown key name: {}", k))?;
        vks.push(vk);
    }
    let mut batch: Vec<INPUT> = Vec::with_capacity(vks.len() * 2);
    for &vk in &vks {
        push_vk_input(&mut batch, vk, false);
    }
    for &vk in vks.iter().rev() {
        push_vk_input(&mut batch, vk, true);
    }
    unsafe {
        SendInput(
            batch.len() as u32,
            batch.as_ptr(),
            std::mem::size_of::<INPUT>() as i32,
        );
    }
    Ok(())
}

fn push_vk_input(batch: &mut Vec<INPUT>, vk: u16, key_up: bool) {
    batch.push(INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT {
                wVk: vk,
                wScan: 0,
                dwFlags: if key_up { KEYEVENTF_KEYUP } else { 0 },
                time: 0,
                dwExtraInfo: 0,
            },
        },
    });
}

fn parse_vk(name: &str) -> Option<u16> {
    let lower = name.trim().to_ascii_lowercase();
    if lower.len() == 1 {
        let b = lower.as_bytes()[0];
        if b.is_ascii_lowercase() {
            return Some((b - b'a' + b'A') as u16);
        }
        if b.is_ascii_digit() {
            return Some(b as u16);
        }
    }
    match lower.as_str() {
        "ctrl" | "control" => Some(VK_CONTROL),
        "alt" => Some(VK_MENU),
        "shift" => Some(VK_SHIFT),
        "win" | "meta" | "super" => Some(VK_LWIN),
        "enter" | "return" => Some(VK_RETURN),
        "esc" | "escape" => Some(VK_ESCAPE),
        "tab" => Some(VK_TAB),
        "space" => Some(VK_SPACE),
        "backspace" | "bksp" => Some(VK_BACK),
        "delete" | "del" => Some(VK_DELETE),
        "up" => Some(VK_UP),
        "down" => Some(VK_DOWN),
        "left" => Some(VK_LEFT),
        "right" => Some(VK_RIGHT),
        "home" => Some(VK_HOME),
        "end" => Some(VK_END),
        "ins" | "insert" => Some(VK_INSERT),
        "pgup" | "pageup" => Some(VK_PRIOR),
        "pgdn" | "pagedown" => Some(VK_NEXT),
        "prtscr" | "printscreen" => Some(VK_SNAPSHOT),
        "scrolllock" | "scrlk" => Some(VK_SCROLL),
        "pause" | "break" => Some(VK_PAUSE),
        "menu" | "apps" => Some(VK_APPS),
        "f1" => Some(VK_F1),
        "f2" => Some(VK_F2),
        "f3" => Some(VK_F3),
        "f4" => Some(VK_F4),
        "f5" => Some(VK_F5),
        "f6" => Some(VK_F6),
        "f7" => Some(VK_F7),
        "f8" => Some(VK_F8),
        "f9" => Some(VK_F9),
        "f10" => Some(VK_F10),
        "f11" => Some(VK_F11),
        "f12" => Some(VK_F12),
        _ => None,
    }
}
