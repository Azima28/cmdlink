use crate::autostart::StartupMode;
use crate::pair_draw::{
    draw_button, draw_dot, draw_focus_ring, draw_round_box, draw_text, CardSnapshot, FontPack,
    UiAction, C_AMBER, C_BG, C_BORDER, C_BORDER_UI, C_BTN, C_BTN_HOVER, C_DIM, C_GREEN,
    C_GREEN_BD, C_GREEN_BG, C_MUTED, C_SURFACE, C_TEXT,
};
use windows_sys::Win32::Foundation::RECT;
use windows_sys::Win32::Graphics::Gdi::{
    DT_CENTER, DT_LEFT, DT_RIGHT, DT_SINGLELINE, DT_VCENTER, DT_WORDBREAK, HDC,
};

pub unsafe fn paint_startup_tab(
    dc: HDC,
    s: &CardSnapshot<'_>,
    f: &FontPack,
    hits: &mut Vec<(UiAction, RECT)>,
) {
    draw_text(
        dc, f, "Choose when CmdLink runs on this Windows PC:",
        RECT { left: 20, top: 96, right: 452, bottom: 116 },
        f.sub, C_MUTED, DT_LEFT | DT_SINGLELINE,
    );

    let cards = [
        (
            StartupMode::Off,
            UiAction::SetStartupOff,
            RECT { left: 20, top: 122, right: 452, bottom: 200 },
            "Off (Manual)",
            "Start manually when needed. Exits when closed from tray.",
            None,
        ),
        (
            StartupMode::Login,
            UiAction::SetStartupLogin,
            RECT { left: 20, top: 208, right: 452, bottom: 292 },
            "User Login Autostart",
            "No Admin needed. Starts silently in tray on Windows sign-in.",
            Some("Recommended"),
        ),
        (
            StartupMode::BootTask,
            UiAction::SetStartupBoot,
            RECT { left: 20, top: 300, right: 452, bottom: 390 },
            "System Boot Startup (Admin UAC)",
            "At Startup Scheduled Task. Works at Lock Screen for Background PTY.",
            Some("Lock Screen"),
        ),
    ];

    for (mode, act, r, title, desc, tag) in cards {
        let active = s.startup_mode == mode;
        let hovered = s.hover == Some(act);
        let fill = if active { C_SURFACE } else if hovered { C_BTN_HOVER } else { C_BTN };
        let border = if active { C_GREEN } else if hovered { C_MUTED } else { C_BORDER_UI };
        draw_round_box(dc, f, r.left, r.top, r.right, r.bottom, 10, fill, border);

        let (rx, ry) = (r.left + 22, r.top + 24);
        draw_dot(dc, f, rx, ry, 8, if active { C_GREEN } else { C_BORDER_UI });
        draw_dot(dc, f, rx, ry, 5, if active { C_GREEN } else { C_BG });

        draw_text(
            dc, f, title,
            RECT { left: r.left + 40, top: r.top + 12, right: r.right - 96, bottom: r.top + 36 },
            f.btn, C_TEXT, DT_LEFT | DT_VCENTER | DT_SINGLELINE,
        );

        if active {
            let br = RECT { left: r.right - 84, top: r.top + 12, right: r.right - 14, bottom: r.top + 34 };
            draw_round_box(dc, f, br.left, br.top, br.right, br.bottom, 10, C_GREEN_BG, C_GREEN_BD);
            draw_text(dc, f, "Active", br, f.small, C_GREEN, DT_CENTER | DT_VCENTER | DT_SINGLELINE);
        } else if let Some(t) = tag {
            draw_text(
                dc, f, t,
                RECT { left: r.right - 108, top: r.top + 12, right: r.right - 14, bottom: r.top + 34 },
                f.small, C_DIM, DT_RIGHT | DT_VCENTER | DT_SINGLELINE,
            );
        }

        draw_text(
            dc, f, desc,
            RECT { left: r.left + 40, top: r.top + 38, right: r.right - 16, bottom: r.bottom - 8 },
            f.small, C_MUTED, DT_LEFT | DT_WORDBREAK,
        );
        if s.focused == Some(act) {
            draw_focus_ring(dc, f, r, 12);
        }
        hits.push((act, f.rect(r)));
    }

    if let Some((msg, is_err)) = s.startup_feedback {
        draw_text(
            dc, f, msg,
            RECT { left: 20, top: 396, right: 452, bottom: 418 },
            f.small, if is_err { C_AMBER } else { C_GREEN }, DT_LEFT | DT_VCENTER | DT_SINGLELINE,
        );
    }

    let ts_rect = RECT { left: 20, top: 424, right: 452, bottom: 520 };
    if s.ts.status != "not_installed" {
        let hovered = s.hover == Some(UiAction::ToggleTsUnattended);
        let border = if hovered { C_MUTED } else if s.ts.unattended { C_GREEN_BD } else { C_BORDER_UI };
        draw_round_box(
            dc, f, ts_rect.left, ts_rect.top, ts_rect.right, ts_rect.bottom, 10,
            if hovered { C_BTN_HOVER } else { C_SURFACE }, border,
        );
        let box_r = RECT { left: 36, top: 444, right: 54, bottom: 462 };
        draw_round_box(
            dc, f, box_r.left, box_r.top, box_r.right, box_r.bottom, 4,
            if s.ts.unattended { C_GREEN } else { C_BG },
            if s.ts.unattended { C_GREEN } else { C_BORDER_UI },
        );
        if s.ts.unattended {
            draw_text(dc, f, "v", box_r, f.small, C_BG, DT_CENTER | DT_VCENTER | DT_SINGLELINE);
        }
        draw_text(
            dc, f, "Tailscale Unattended Boot Mode",
            RECT { left: 64, top: 440, right: 368, bottom: 464 },
            f.btn, C_TEXT, DT_LEFT | DT_VCENTER | DT_SINGLELINE,
        );
        draw_text(
            dc, f, if s.ts.unattended { "ON" } else { "OFF" },
            RECT { left: 374, top: 440, right: 436, bottom: 464 },
            f.small, if s.ts.unattended { C_GREEN } else { C_MUTED }, DT_RIGHT | DT_VCENTER | DT_SINGLELINE,
        );
        draw_text(
            dc, f, "Keep Tailscale backup tunnel running before Windows login (Admin UAC).",
            RECT { left: 64, top: 468, right: 436, bottom: 512 },
            f.small, C_MUTED, DT_LEFT | DT_WORDBREAK,
        );
        if s.focused == Some(UiAction::ToggleTsUnattended) {
            draw_focus_ring(dc, f, ts_rect, 12);
        }
        hits.push((UiAction::ToggleTsUnattended, f.rect(ts_rect)));
    } else {
        draw_round_box(dc, f, ts_rect.left, ts_rect.top, ts_rect.right, ts_rect.bottom, 10, C_SURFACE, C_BORDER);
        draw_text(
            dc, f,
            "Tailscale Unattended Mode (Optional): Install Tailscale in the Backup tab to enable unattended boot tunneling.",
            RECT { left: 34, top: 442, right: 438, bottom: 506 },
            f.small, C_DIM, DT_LEFT | DT_WORDBREAK,
        );
    }
}

pub unsafe fn paint_tailscale_tab(
    dc: HDC,
    s: &CardSnapshot<'_>,
    f: &FontPack,
    hits: &mut Vec<(UiAction, RECT)>,
) {
    draw_round_box(dc, f, 20, 98, 452, 150, 10, C_SURFACE, C_BORDER);
    draw_text(
        dc, f,
        "Primary Iroh P2P works automatically without Tailscale. Use Tailscale as an optional backup.",
        RECT { left: 34, top: 106, right: 438, bottom: 144 },
        f.small, C_MUTED, DT_LEFT | DT_WORDBREAK,
    );

    draw_round_box(dc, f, 20, 158, 452, 286, 10, C_SURFACE, C_BORDER);
    let (st_label, st_color) = match s.ts.status.as_str() {
        "running" => ("Running", C_GREEN),
        "stopped" => ("Service Stopped", C_AMBER),
        "needs_login" => ("Needs Login", C_AMBER),
        _ => ("Not Installed", C_DIM),
    };
    draw_dot(dc, f, 38, 178, 5, st_color);
    draw_text(
        dc, f, st_label,
        RECT { left: 50, top: 166, right: 260, bottom: 190 },
        f.btn, st_color, DT_LEFT | DT_VCENTER | DT_SINGLELINE,
    );
    let ip_txt = s.ts.ip.as_deref().unwrap_or("--");
    draw_text(
        dc, f, ip_txt,
        RECT { left: 260, top: 166, right: 436, bottom: 190 },
        f.mono, C_TEXT, DT_RIGHT | DT_VCENTER | DT_SINGLELINE,
    );

    let detail_txt = s.ts.busy_phase.as_deref().unwrap_or(&s.ts.detail);
    draw_text(
        dc, f, detail_txt,
        RECT { left: 34, top: 196, right: 436, bottom: 234 },
        f.small, C_MUTED, DT_LEFT | DT_WORDBREAK,
    );

    if let Some(pct) = s.ts.progress_pct {
        draw_round_box(dc, f, 34, 240, 436, 254, 6, C_BG, C_BORDER);
        let fill_w = ((402 * pct.min(100) as i32) / 100).max(8);
        draw_round_box(dc, f, 34, 240, 34 + fill_w, 254, 6, C_AMBER, C_AMBER);
        draw_text(
            dc, f, &format!("{}%", pct),
            RECT { left: 34, top: 258, right: 436, bottom: 278 },
            f.small, C_AMBER, DT_RIGHT | DT_SINGLELINE,
        );
    } else {
        draw_text(
            dc, f, "Unattended Boot Mode",
            RECT { left: 34, top: 250, right: 250, bottom: 274 },
            f.small, C_DIM, DT_LEFT | DT_VCENTER | DT_SINGLELINE,
        );
        let unatt_txt = if s.ts.unattended { "Enabled" } else { "Off" };
        let unatt_col = if s.ts.unattended { C_GREEN } else { C_DIM };
        draw_text(
            dc, f, unatt_txt,
            RECT { left: 250, top: 250, right: 436, bottom: 274 },
            f.small, unatt_col, DT_RIGHT | DT_VCENTER | DT_SINGLELINE,
        );
    }

    draw_round_box(dc, f, 20, 294, 452, 420, 10, C_SURFACE, C_BORDER);
    draw_text(
        dc, f, "Optional Backup Guide",
        RECT { left: 34, top: 304, right: 436, bottom: 326 },
        f.btn, C_TEXT, DT_LEFT | DT_SINGLELINE,
    );
    let steps = [
        "1. Install official Tailscale (verified Tailscale Inc. signature).",
        "2. Sign in to your Tailscale account in the browser.",
        "3. Optionally enable Unattended Mode for Lock Screen boot access.",
    ];
    for (i, line) in steps.iter().enumerate() {
        let top = 332 + (i as i32 * 28);
        draw_text(
            dc, f, line,
            RECT { left: 34, top, right: 438, bottom: top + 26 },
            f.small, C_MUTED, DT_LEFT | DT_WORDBREAK,
        );
    }

    let r_primary = RECT { left: 20, top: 432, right: 452, bottom: 474 };
    let r_secondary = RECT { left: 20, top: 484, right: 452, bottom: 526 };

    if s.ts.busy_phase.is_some() {
        draw_button(dc, f, r_primary, "Installing Tailscale...", f.btn, false, false, false);
    } else {
        let (act, lbl, primary) = match s.ts.status.as_str() {
            "not_installed" => (UiAction::TsInstall, "Auto Download & Install Tailscale", true),
            "stopped" => (UiAction::TsStartService, "Start Tailscale Service (UAC)", true),
            "needs_login" => (UiAction::TsOpenLogin, "Open Tailscale Login", true),
            _ if !s.ts.unattended => (UiAction::TsEnableUnattended, "Enable Unattended Boot Mode", true),
            _ => (UiAction::TsOpenLogin, "Tailscale Running (Manage Account)", false),
        };
        draw_button(
            dc, f, r_primary, lbl, f.btn, primary,
            s.hover == Some(act), s.focused == Some(act),
        );
        hits.push((act, f.rect(r_primary)));
    }

    draw_button(
        dc, f, r_secondary, "Refresh Status", f.btn, false,
        s.hover == Some(UiAction::TsRefresh), s.focused == Some(UiAction::TsRefresh),
    );
    hits.push((UiAction::TsRefresh, f.rect(r_secondary)));
}
