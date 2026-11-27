use crate::pair_draw::{
    draw_button, draw_dot, draw_focus_ring, draw_round_box, draw_text, CardSnapshot, FontPack,
    UiAction, C_BG, C_BORDER, C_BORDER_UI, C_BTN, C_BTN_HOVER, C_DIM, C_GREEN, C_GREEN_BD,
    C_GREEN_BG, C_MUTED, C_SURFACE, C_TEXT,
};
use windows_sys::Win32::Foundation::RECT;
use windows_sys::Win32::Graphics::Gdi::{
    DT_CENTER, DT_LEFT, DT_RIGHT, DT_SINGLELINE, DT_VCENTER, HDC,
};

pub unsafe fn paint_security_tab(
    dc: HDC,
    s: &CardSnapshot<'_>,
    f: &FontPack,
    hits: &mut Vec<(UiAction, RECT)>,
) {
    draw_text(
        dc, f, "Access Mode",
        RECT { left: 20, top: 94, right: 452, bottom: 110 },
        f.small, C_MUTED, DT_LEFT | DT_SINGLELINE,
    );

    let is_guest = s.security.access_mode.eq_ignore_ascii_case("guest");
    let modes = [
        (!is_guest, UiAction::SetModePersonal, RECT { left: 20, top: 112, right: 231, bottom: 170 }, "Personal", "Full owner control"),
        (is_guest, UiAction::SetModeGuest, RECT { left: 241, top: 112, right: 452, bottom: 170 }, "Guest", "Restricted session"),
    ];
    for (active, act, r, title, desc) in modes {
        let hovered = s.hover == Some(act);
        let fill = if active { C_SURFACE } else if hovered { C_BTN_HOVER } else { C_BTN };
        let border = if active { C_GREEN } else if hovered { C_MUTED } else { C_BORDER_UI };
        draw_round_box(dc, f, r.left, r.top, r.right, r.bottom, 10, fill, border);

        let (rx, ry) = (r.left + 18, r.top + 18);
        draw_dot(dc, f, rx, ry, 7, if active { C_GREEN } else { C_BORDER_UI });
        draw_dot(dc, f, rx, ry, 4, if active { C_GREEN } else { C_BG });
        draw_text(
            dc, f, title,
            RECT { left: r.left + 32, top: r.top + 6, right: r.right - 64, bottom: r.top + 28 },
            f.btn, C_TEXT, DT_LEFT | DT_VCENTER | DT_SINGLELINE,
        );
        if active {
            let br = RECT { left: r.right - 60, top: r.top + 7, right: r.right - 10, bottom: r.top + 27 };
            draw_round_box(dc, f, br.left, br.top, br.right, br.bottom, 8, C_GREEN_BG, C_GREEN_BD);
            draw_text(dc, f, "Active", br, f.small, C_GREEN, DT_CENTER | DT_VCENTER | DT_SINGLELINE);
        }
        draw_text(
            dc, f, desc,
            RECT { left: r.left + 32, top: r.top + 32, right: r.right - 12, bottom: r.bottom - 6 },
            f.small, C_MUTED, DT_LEFT | DT_SINGLELINE,
        );
        if s.focused == Some(act) {
            draw_focus_ring(dc, f, r, 12);
        }
        hits.push((act, f.rect(r)));
    }

    draw_text(
        dc, f, "Allowed Capabilities",
        RECT { left: 20, top: 176, right: 452, bottom: 192 },
        f.small, C_MUTED, DT_LEFT | DT_SINGLELINE,
    );

    let caps = [
        (UiAction::ToggleCapScreen, 194, s.security.allow_screen, "Remote Screen", "Allow live desktop view and remote input control"),
        (UiAction::ToggleCapFiles, 245, s.security.allow_files, "File Transfer", "Allow 2-way browse, upload, and download"),
        (UiAction::ToggleCapTerminal, 296, s.security.allow_terminal, "Terminal", "Allow CMD, PowerShell, and attached consoles"),
    ];
    for (act, top, enabled, label, desc) in caps {
        let r = RECT { left: 20, top, right: 452, bottom: top + 46 };
        let hovered = s.hover == Some(act);
        let fill = if hovered { C_BTN_HOVER } else { C_SURFACE };
        let border = if hovered { C_MUTED } else { C_BORDER_UI };
        draw_round_box(dc, f, r.left, r.top, r.right, r.bottom, 10, fill, border);

        let box_r = RECT { left: 34, top: top + 7, right: 52, bottom: top + 25 };
        draw_round_box(
            dc, f, box_r.left, box_r.top, box_r.right, box_r.bottom, 4,
            if enabled { C_GREEN } else { C_BG },
            if enabled { C_GREEN } else { C_BORDER_UI },
        );
        if enabled {
            draw_text(dc, f, "v", box_r, f.small, C_BG, DT_CENTER | DT_VCENTER | DT_SINGLELINE);
        }
        draw_text(
            dc, f, label,
            RECT { left: 62, top: top + 5, right: 374, bottom: top + 25 },
            f.btn, C_TEXT, DT_LEFT | DT_VCENTER | DT_SINGLELINE,
        );

        let pill_r = RECT { left: 388, top: top + 6, right: 438, bottom: top + 24 };
        draw_round_box(
            dc, f, pill_r.left, pill_r.top, pill_r.right, pill_r.bottom, 8,
            if enabled { C_GREEN_BG } else { C_BG },
            if enabled { C_GREEN_BD } else { C_BORDER_UI },
        );
        draw_text(
            dc, f, if enabled { "ON" } else { "OFF" }, pill_r, f.small,
            if enabled { C_GREEN } else { C_MUTED }, DT_CENTER | DT_VCENTER | DT_SINGLELINE,
        );
        draw_text(
            dc, f, desc,
            RECT { left: 62, top: top + 25, right: 438, bottom: top + 43 },
            f.small, C_MUTED, DT_LEFT | DT_SINGLELINE,
        );
        if s.focused == Some(act) {
            draw_focus_ring(dc, f, r, 12);
        }
        hits.push((act, f.rect(r)));
    }

    draw_round_box(dc, f, 20, 348, 452, 398, 10, C_SURFACE, C_BORDER);
    draw_text(
        dc, f, "Phone Virtual Display (Auto-Size)",
        RECT { left: 34, top: 353, right: 326, bottom: 373 },
        f.btn, C_TEXT, DT_LEFT | DT_VCENTER | DT_SINGLELINE,
    );
    let (vdd_col, vdd_status) = if s.vdd_busy {
        (crate::pair_draw::C_AMBER, "Working... (UAC prompt)")
    } else if s.vdd_installed {
        (C_GREEN, "Ready - Native phone aspect screen")
    } else {
        (C_MUTED, "Not installed - Optional virtual screen")
    };
    draw_dot(dc, f, 40, 383, 4, vdd_col);
    draw_text(
        dc, f, vdd_status,
        RECT { left: 50, top: 373, right: 326, bottom: 393 },
        f.small, vdd_col, DT_LEFT | DT_VCENTER | DT_SINGLELINE,
    );
    let r_vdd = RECT { left: 336, top: 356, right: 438, bottom: 390 };
    if s.vdd_busy {
        draw_button(dc, f, r_vdd, "Busy...", f.btn, false, false, false);
    } else {
        let (act, lbl, prim) = if s.vdd_installed {
            (UiAction::VddRemove, "Remove", false)
        } else {
            (UiAction::VddInstall, "Install", true)
        };
        draw_button(
            dc, f, r_vdd, lbl, f.btn, prim,
            s.hover == Some(act), s.focused == Some(act),
        );
        hits.push((act, f.rect(r_vdd)));
    }

    draw_round_box(dc, f, 20, 404, 452, 506, 10, C_SURFACE, C_BORDER);
    let peer_count = s.security.trusted_peers.len();
    draw_text(
        dc, f, "Paired Iroh Peers",
        RECT { left: 34, top: 411, right: 290, bottom: 432 },
        f.btn, C_TEXT, DT_LEFT | DT_VCENTER | DT_SINGLELINE,
    );
    draw_text(
        dc, f, &format!("{} Trusted", peer_count),
        RECT { left: 300, top: 411, right: 438, bottom: 432 },
        f.mono, if peer_count > 0 { C_GREEN } else { C_DIM }, DT_RIGHT | DT_VCENTER | DT_SINGLELINE,
    );

    let peer_line = if let Some(last) = s.security.trusted_peers.last() {
        let short_id = if last.node_id.len() > 14 {
            format!("{}..{}", &last.node_id[..8], &last.node_id[last.node_id.len() - 4..])
        } else {
            last.node_id.clone()
        };
        format!("Latest: {} ({})", last.label, short_id)
    } else {
        "No paired Iroh peers yet. Peers register on QR auth.".to_string()
    };
    draw_text(
        dc, f, &peer_line,
        RECT { left: 34, top: 434, right: 438, bottom: 454 },
        f.small, C_MUTED, DT_LEFT | DT_SINGLELINE,
    );

    if peer_count > 0 {
        let r_rev = RECT { left: 34, top: 460, right: 232, bottom: 496 };
        let r_clr = RECT { left: 242, top: 460, right: 438, bottom: 496 };
        draw_button(
            dc, f, r_rev, "Revoke Latest", f.btn, false,
            s.hover == Some(UiAction::RevokeLatestPeer), s.focused == Some(UiAction::RevokeLatestPeer),
        );
        hits.push((UiAction::RevokeLatestPeer, f.rect(r_rev)));
        draw_button(
            dc, f, r_clr, "Revoke All (Clear)", f.btn, false,
            s.hover == Some(UiAction::ClearPeers), s.focused == Some(UiAction::ClearPeers),
        );
        hits.push((UiAction::ClearPeers, f.rect(r_clr)));
    } else {
        let r_clr = RECT { left: 34, top: 460, right: 438, bottom: 496 };
        draw_button(
            dc, f, r_clr, "Revoke All (Clear)", f.btn, false,
            s.hover == Some(UiAction::ClearPeers), s.focused == Some(UiAction::ClearPeers),
        );
        hits.push((UiAction::ClearPeers, f.rect(r_clr)));
    }

    if let Some((msg, is_err)) = s.security_feedback {
        draw_text(
            dc, f, msg,
            RECT { left: 20, top: 510, right: 452, bottom: 534 },
            f.small, if is_err { crate::pair_draw::C_AMBER } else { C_GREEN }, DT_LEFT | DT_VCENTER | DT_SINGLELINE,
        );
    }
}
