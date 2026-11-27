use crate::autostart::{wide, StartupMode};
use crate::tailscale::TailscaleInfo;
use crate::trust::HostSecurityPolicy;
use crate::ui_security_draw::paint_security_tab;
use crate::ui_tabs_draw::{paint_startup_tab, paint_tailscale_tab};
use windows_sys::Win32::Foundation::RECT;
use windows_sys::Win32::Graphics::Gdi::{
    CreateFontW, CreatePen, CreateSolidBrush, DeleteObject, DrawTextW, Ellipse, FillRect,
    GetStockObject, RoundRect, SelectObject, SetBkMode, SetTextColor, CLEARTYPE_QUALITY,
    CLIP_DEFAULT_PRECIS, DEFAULT_CHARSET, DEFAULT_PITCH, DT_CENTER, DT_LEFT, DT_RIGHT,
    DT_SINGLELINE, DT_VCENTER, FF_DONTCARE, FW_BOLD, FW_NORMAL, FW_SEMIBOLD, HDC, HFONT,
    NULL_BRUSH, OUT_DEFAULT_PRECIS, PS_SOLID, TRANSPARENT,
};

pub const fn rgb(r: u8, g: u8, b: u8) -> u32 {
    (r as u32) | ((g as u32) << 8) | ((b as u32) << 16)
}

pub const C_BG: u32 = rgb(11, 13, 16);
pub const C_SURFACE: u32 = rgb(20, 24, 31);
pub const C_BTN: u32 = rgb(26, 32, 41);
pub const C_BTN_HOVER: u32 = rgb(36, 44, 57);
pub const C_BORDER: u32 = rgb(39, 47, 60);
pub const C_BORDER_UI: u32 = rgb(99, 115, 138);
pub const C_FOCUS_RING: u32 = rgb(244, 188, 84);
pub const C_AMBER: u32 = rgb(232, 168, 56);
pub const C_AMBER_HOVER: u32 = rgb(244, 188, 84);
pub const C_GREEN: u32 = rgb(63, 185, 80);
pub const C_GREEN_BG: u32 = rgb(19, 36, 26);
pub const C_GREEN_BD: u32 = rgb(40, 82, 54);
pub const C_RED: u32 = rgb(248, 81, 73);
pub const C_TEXT: u32 = rgb(240, 244, 248);
pub const C_MUTED: u32 = rgb(162, 173, 189);
pub const C_DIM: u32 = rgb(134, 147, 166);
pub const C_WHITE: u32 = rgb(255, 255, 255);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UiAction {
    Tab(usize),
    CopyPairLink,
    CopyIrohId,
    NewPin,
    HideToTray,
    SetModePersonal,
    SetModeGuest,
    ToggleCapScreen,
    ToggleCapFiles,
    ToggleCapTerminal,
    RevokeLatestPeer,
    ClearPeers,
    SetStartupOff,
    SetStartupLogin,
    SetStartupBoot,
    ToggleTsUnattended,
    TsInstall,
    TsStartService,
    TsOpenLogin,
    TsEnableUnattended,
    TsRefresh,
    VddInstall,
    VddRemove,
}

pub struct FontPack {
    pub dpi: i32,
    pub title: HFONT,
    pub sub: HFONT,
    pub btn: HFONT,
    pub small: HFONT,
    pub mono: HFONT,
    pub pin: HFONT,
}

unsafe impl Send for FontPack {}

impl FontPack {
    #[inline]
    pub fn s(&self, px: i32) -> i32 {
        (px * self.dpi + 48) / 96
    }

    #[inline]
    pub fn rect(&self, r: RECT) -> RECT {
        RECT {
            left: self.s(r.left),
            top: self.s(r.top),
            right: self.s(r.right),
            bottom: self.s(r.bottom),
        }
    }

    pub unsafe fn create(dpi: i32) -> Self {
        let d = dpi.max(96);
        let sc = |px: i32| (px * d + 48) / 96;
        Self {
            dpi: d,
            title: make_font("Segoe UI", sc(20), FW_BOLD as i32),
            sub: make_font("Segoe UI", sc(13), FW_NORMAL as i32),
            btn: make_font("Segoe UI", sc(13), FW_SEMIBOLD as i32),
            small: make_font("Segoe UI", sc(12), FW_NORMAL as i32),
            mono: make_font("Consolas", sc(13), FW_SEMIBOLD as i32),
            pin: make_font("Consolas", sc(17), FW_BOLD as i32),
        }
    }

    pub unsafe fn destroy(&mut self) {
        for f in [
            &mut self.title,
            &mut self.sub,
            &mut self.btn,
            &mut self.small,
            &mut self.mono,
            &mut self.pin,
        ] {
            if !f.is_null() {
                DeleteObject(*f as _);
                *f = std::ptr::null_mut();
            }
        }
    }
}

pub struct CardSnapshot<'a> {
    pub active_tab: usize,
    pub host_name: &'a str,
    pub lan_ip: &'a str,
    pub port: u16,
    pub pin: &'a str,
    pub iroh_node_id: &'a str,
    pub iroh_ready: bool,
    pub iroh_error: Option<&'a str>,
    pub qr_width: usize,
    pub qr_modules: &'a [bool],
    pub hover: Option<UiAction>,
    pub focused: Option<UiAction>,
    pub flash_msg: Option<&'a str>,
    pub startup_mode: StartupMode,
    pub startup_feedback: Option<(&'a str, bool)>,
    pub ts: &'a TailscaleInfo,
    pub security: &'a HostSecurityPolicy,
    pub security_feedback: Option<(&'a str, bool)>,
    pub vdd_installed: bool,
    pub vdd_busy: bool,
    pub companion_mode: bool,
    pub session_label: &'a str,
}

pub unsafe fn paint_control_center(
    dc: HDC,
    cr: RECT,
    s: &CardSnapshot<'_>,
    f: &FontPack,
    hits: &mut Vec<(UiAction, RECT)>,
) {
    hits.clear();
    fill_solid(dc, &cr, C_BG);
    SetBkMode(dc, TRANSPARENT as i32);

    // Header (y = 12..50)
    draw_round_box(dc, f, 20, 14, 54, 48, 8, C_SURFACE, C_BORDER);
    draw_text(
        dc,
        f,
        ">_",
        RECT { left: 20, top: 14, right: 54, bottom: 48 },
        f.pin,
        C_AMBER,
        DT_CENTER | DT_VCENTER | DT_SINGLELINE,
    );
    draw_text(
        dc,
        f,
        "CmdLink",
        RECT { left: 64, top: 12, right: 344, bottom: 34 },
        f.title,
        C_TEXT,
        DT_LEFT | DT_SINGLELINE,
    );
    let sub_line = if s.session_label.is_empty() {
        s.host_name.to_string()
    } else {
        format!("{} | {}", s.host_name, s.session_label)
    };
    draw_text(
        dc,
        f,
        &sub_line,
        RECT { left: 64, top: 34, right: 356, bottom: 52 },
        f.sub,
        C_MUTED,
        DT_LEFT | DT_SINGLELINE,
    );

    let pill_txt = if s.companion_mode { "Boot Svc" } else { "Online" };
    draw_round_box(dc, f, 362, 18, 452, 42, 12, C_GREEN_BG, C_GREEN_BD);
    draw_dot(dc, f, 376, 30, 4, C_GREEN);
    draw_text(
        dc,
        f,
        pill_txt,
        RECT { left: 385, top: 18, right: 448, bottom: 42 },
        f.small,
        C_GREEN,
        DT_LEFT | DT_VCENTER | DT_SINGLELINE,
    );

    // 4 Top Tabs fitting 472 DIP width (x = 20..452, total 432 DIP)
    let tab_specs = [
        (0usize, "Pairing QR", 20, 123),
        (1usize, "Security", 129, 233),
        (2usize, "Startup", 239, 342),
        (3usize, "Backup", 348, 452),
    ];
    for (idx, label, l, right_x) in tab_specs {
        let act = UiAction::Tab(idx);
        let r = RECT { left: l, top: 58, right: right_x, bottom: 88 };
        let active = s.active_tab == idx;
        let hovered = s.hover == Some(act);
        let fill = if active { C_SURFACE } else if hovered { C_BTN } else { C_BG };
        let border = if active { C_AMBER } else if hovered { C_MUTED } else { C_BORDER_UI };
        let fg = if active { C_TEXT } else { C_MUTED };
        draw_round_box(dc, f, r.left, r.top, r.right, r.bottom, 8, fill, border);
        draw_text(dc, f, label, r, f.btn, fg, DT_CENTER | DT_VCENTER | DT_SINGLELINE);
        if s.focused == Some(act) {
            draw_focus_ring(dc, f, r, 10);
        }
        hits.push((act, f.rect(r)));
    }

    match s.active_tab {
        0 => paint_qr_tab(dc, s, f, hits),
        1 => paint_security_tab(dc, s, f, hits),
        2 => paint_startup_tab(dc, s, f, hits),
        _ => paint_tailscale_tab(dc, s, f, hits),
    }

    draw_text(
        dc,
        f,
        "Close or Esc hides to tray. Tab cycles controls. Right-click tray to exit.",
        RECT { left: 20, top: 542, right: 452, bottom: 562 },
        f.small,
        C_DIM,
        DT_CENTER | DT_SINGLELINE,
    );
}

unsafe fn paint_qr_tab(
    dc: HDC,
    s: &CardSnapshot<'_>,
    f: &FontPack,
    hits: &mut Vec<(UiAction, RECT)>,
) {
    let (qx, qy, qsz) = (138, 98, 196);
    draw_round_box(dc, f, qx, qy, qx + qsz, qy + qsz, 12, C_WHITE, C_WHITE);
    if s.qr_width > 0 {
        let px_qx = f.s(qx);
        let px_qy = f.s(qy);
        let px_qsz = f.s(qsz);
        let cell = (f.s(176) / s.qr_width as i32).max(2);
        let draw_sz = cell * s.qr_width as i32;
        let ox = px_qx + (px_qsz - draw_sz) / 2;
        let oy = px_qy + (px_qsz - draw_sz) / 2;
        let dark = CreateSolidBrush(C_BG);
        for y in 0..s.qr_width {
            for x in 0..s.qr_width {
                if s.qr_modules[y * s.qr_width + x] {
                    let mr = RECT {
                        left: ox + x as i32 * cell,
                        top: oy + y as i32 * cell,
                        right: ox + (x as i32 + 1) * cell,
                        bottom: oy + (y as i32 + 1) * cell,
                    };
                    FillRect(dc, &mr, dark);
                }
            }
        }
        DeleteObject(dark as _);
    }

    let (hint, hint_c) = match s.flash_msg {
        Some(m) => (m, C_GREEN),
        None => ("Open CmdLink on Android and scan this QR code", C_MUTED),
    };
    draw_text(
        dc,
        f,
        hint,
        RECT { left: 20, top: 298, right: 452, bottom: 318 },
        f.sub,
        hint_c,
        DT_CENTER | DT_SINGLELINE,
    );

    // Live Transport Status Panel (y = 324..440)
    draw_round_box(dc, f, 20, 324, 452, 440, 10, C_SURFACE, C_BORDER);
    let short_id = if s.iroh_node_id.len() > 14 {
        format!("{}..{}", &s.iroh_node_id[..8], &s.iroh_node_id[s.iroh_node_id.len() - 4..])
    } else {
        s.iroh_node_id.to_string()
    };
    let (iroh_val, iroh_col) = if s.iroh_ready {
        (format!("Ready ({})", short_id), C_GREEN)
    } else if s.iroh_error.is_some() {
        ("Error".to_string(), C_RED)
    } else if !short_id.is_empty() {
        (format!("Connecting ({})", short_id), C_AMBER)
    } else {
        ("Starting...".to_string(), C_AMBER)
    };
    let (ts_val, ts_col) = match (s.ts.status.as_str(), s.ts.ip.as_deref()) {
        ("running", Some(ip)) => (format!("{}:{}", ip, s.port), C_GREEN),
        ("needs_login", _) => ("Needs login (Backup)".to_string(), C_AMBER),
        ("stopped", _) => ("Service stopped".to_string(), C_AMBER),
        _ => ("Optional backup off".to_string(), C_DIM),
    };

    draw_info_row(dc, f, 331, "Iroh P2P (Primary)", &iroh_val, f.sub, f.mono, iroh_col);
    draw_info_row(dc, f, 357, "Wi-Fi LAN", &format!("{}:{}", s.lan_ip, s.port), f.sub, f.mono, C_TEXT);
    draw_info_row(dc, f, 383, "Tailscale (Backup)", &ts_val, f.sub, f.mono, ts_col);
    draw_info_row(dc, f, 409, "Pairing PIN", s.pin, f.sub, f.pin, C_AMBER);

    let btns = [
        (UiAction::CopyPairLink, RECT { left: 20, top: 448, right: 231, bottom: 486 }, "Copy Pair Link", true),
        (UiAction::CopyIrohId, RECT { left: 241, top: 448, right: 452, bottom: 486 }, "Copy Iroh ID", false),
        (UiAction::NewPin, RECT { left: 20, top: 494, right: 231, bottom: 532 }, "New PIN", false),
        (UiAction::HideToTray, RECT { left: 241, top: 494, right: 452, bottom: 532 }, "Hide to Tray", false),
    ];
    for (act, r, label, primary) in btns {
        draw_button(
            dc,
            f,
            r,
            label,
            f.btn,
            primary,
            s.hover == Some(act),
            s.focused == Some(act),
        );
        hits.push((act, f.rect(r)));
    }
}

pub unsafe fn draw_button(
    dc: HDC,
    f: &FontPack,
    r: RECT,
    label: &str,
    font: HFONT,
    primary: bool,
    hovered: bool,
    focused: bool,
) {
    let (fill, border, fg) = if primary {
        let c = if hovered { C_AMBER_HOVER } else { C_AMBER };
        (c, c, C_BG)
    } else {
        let border = if hovered { C_MUTED } else { C_BORDER_UI };
        (if hovered { C_BTN_HOVER } else { C_BTN }, border, C_TEXT)
    };
    draw_round_box(dc, f, r.left, r.top, r.right, r.bottom, 8, fill, border);
    draw_text(dc, f, label, r, font, fg, DT_CENTER | DT_VCENTER | DT_SINGLELINE);
    if focused {
        draw_focus_ring(dc, f, r, 10);
    }
}

pub unsafe fn draw_focus_ring(dc: HDC, f: &FontPack, r: RECT, rad: i32) {
    let pen_w = ((f.dpi / 96).max(1)) * 2;
    let pen = CreatePen(PS_SOLID, pen_w, C_FOCUS_RING);
    let null_br = GetStockObject(NULL_BRUSH as i32);
    let ob = SelectObject(dc, null_br);
    let op = SelectObject(dc, pen as _);
    let sr = f.s(rad);
    RoundRect(
        dc,
        f.s(r.left - 3),
        f.s(r.top - 3),
        f.s(r.right + 3),
        f.s(r.bottom + 3),
        sr,
        sr,
    );
    SelectObject(dc, ob);
    SelectObject(dc, op);
    DeleteObject(pen as _);
}

unsafe fn draw_info_row(dc: HDC, f: &FontPack, y: i32, label: &str, value: &str, f_l: HFONT, f_v: HFONT, vc: u32) {
    draw_text(
        dc,
        f,
        label,
        RECT { left: 34, top: y, right: 196, bottom: y + 24 },
        f_l,
        C_MUTED,
        DT_LEFT | DT_VCENTER | DT_SINGLELINE,
    );
    draw_text(
        dc,
        f,
        value,
        RECT { left: 196, top: y, right: 438, bottom: y + 24 },
        f_v,
        vc,
        DT_RIGHT | DT_VCENTER | DT_SINGLELINE,
    );
}

pub unsafe fn make_font(face: &str, px: i32, weight: i32) -> HFONT {
    CreateFontW(
        -px, 0, 0, 0, weight, 0, 0, 0,
        DEFAULT_CHARSET as u32, OUT_DEFAULT_PRECIS as u32, CLIP_DEFAULT_PRECIS as u32,
        CLEARTYPE_QUALITY as u32, (DEFAULT_PITCH | FF_DONTCARE) as u32, wide(face).as_ptr(),
    )
}

pub unsafe fn fill_solid(dc: HDC, rect: &RECT, color: u32) {
    let br = CreateSolidBrush(color);
    FillRect(dc, rect, br);
    DeleteObject(br as _);
}

pub unsafe fn draw_round_box(
    dc: HDC, f: &FontPack, l: i32, t: i32, r: i32, b: i32, rad: i32, fill: u32, border: u32,
) {
    let br = CreateSolidBrush(fill);
    let pen_w = (f.dpi / 96).max(1);
    let pen = CreatePen(PS_SOLID, pen_w, border);
    let ob = SelectObject(dc, br as _);
    let op = SelectObject(dc, pen as _);
    let sr = f.s(rad);
    RoundRect(dc, f.s(l), f.s(t), f.s(r), f.s(b), sr, sr);
    SelectObject(dc, ob);
    SelectObject(dc, op);
    DeleteObject(br as _);
    DeleteObject(pen as _);
}

pub unsafe fn draw_dot(dc: HDC, f: &FontPack, cx: i32, cy: i32, rad: i32, color: u32) {
    let br = CreateSolidBrush(color);
    let pen = CreatePen(PS_SOLID, 1, color);
    let ob = SelectObject(dc, br as _);
    let op = SelectObject(dc, pen as _);
    let (scx, scy, sr) = (f.s(cx), f.s(cy), f.s(rad));
    Ellipse(dc, scx - sr, scy - sr, scx + sr, scy + sr);
    SelectObject(dc, ob);
    SelectObject(dc, op);
    DeleteObject(br as _);
    DeleteObject(pen as _);
}

pub unsafe fn draw_text(dc: HDC, f: &FontPack, txt: &str, rect: RECT, font: HFONT, color: u32, flags: u32) {
    let old = SelectObject(dc, font as _);
    SetTextColor(dc, color);
    let w = wide(txt);
    let mut sr = f.rect(rect);
    DrawTextW(dc, w.as_ptr(), (w.len() - 1) as i32, &mut sr, flags);
    SelectObject(dc, old);
}
