#![windows_subsystem = "windows"]

mod audit_log;
mod autostart;
mod bridge;
mod config;
mod consent_ui;
mod console_attach;
mod console_input;
mod console_probe;
mod console_screen;
mod discovery;
mod fs_api;
mod fs_paths;
mod fs_transfer;
mod iroh_tunnel;
mod manager;
mod overlay_bar;
mod pair_draw;
mod pair_state;
mod pair_ui;
#[cfg(test)]
mod phase1_tests;
mod privacy_curtain;
mod protocol;
mod pty;
mod pty_history;
mod rd_adaptive;
mod rd_adaptive_policy;
mod rd_audio;
mod rd_capture;
mod rd_clipboard;
mod rd_encode;
mod rd_encode_color;
mod rd_input;
mod rd_iroh;
mod rd_preview;
mod rd_proto;
mod rd_session;
mod rd_vdd;
mod rd_vdd_install;
mod remote_input;
mod server;
mod server_ws;
mod session_broker;
mod tailscale;
mod tailscale_sec;
mod token_spawn;
mod trust;
mod ui_security_draw;
mod ui_tabs_draw;
mod vt_keys;
mod win_service;
mod win_tasks;
mod win_wts;
mod ws;

use autostart::wide;
use config::{
    detect_lan_ip, is_systemprofile_path, resolve_user_home, set_config_dir_override,
    set_user_home_override, HostConfig, DISCOVERY_PORT,
};
use iroh_tunnel::IrohStatus;
use manager::SessionManager;
use std::io::{Read, Write};
use std::net::TcpStream;
use std::path::PathBuf;
use std::ptr::null_mut;
use std::sync::{Arc, RwLock};
use std::thread;
use std::time::Duration;
use tailscale::{detect_tailscale_ip, ensure_tailscale_async};
use win_tasks::ElevatedOp;
use windows_sys::Win32::System::Console::{AttachConsole, ATTACH_PARENT_PROCESS};
use windows_sys::Win32::UI::WindowsAndMessaging::{MessageBoxW, MB_ICONERROR, MB_OK};

fn attach_parent_console_if_available() {
    unsafe {
        let _ = AttachConsole(ATTACH_PARENT_PROCESS);
    }
}

fn show_error_dialog(msg: &str) {
    unsafe {
        MessageBoxW(
            null_mut(),
            wide(msg).as_ptr(),
            wide("CmdLink Host").as_ptr(),
            MB_OK | MB_ICONERROR,
        );
    }
}

fn main() {
    pair_ui::enable_dpi_awareness();
    let args: Vec<String> = std::env::args().collect();

    if args.get(1).map(String::as_str) == Some("--probe") {
        let server_pid = args.get(2).and_then(|s| s.parse::<u32>().ok()).unwrap_or(0);
        console_probe::run_probe_mode(server_pid);
        return;
    }

    if args.get(1).map(String::as_str) == Some("--attach") {
        if let Some(pid) = args.get(2).and_then(|s| s.parse::<u32>().ok()) {
            console_attach::run_attach_mode(pid);
        } else {
            attach_parent_console_if_available();
            eprintln!("Usage: cmdlink --attach <pid>");
            std::process::exit(1);
        }
        return;
    }

    let mut port_override = None;
    let mut bind_override = None;
    let mut pin_override = None;
    let mut reset_pin = false;
    let mut tray_mode = false;
    let mut console_mode = false;
    let mut service_mode = false;
    let mut allow_multi = false;
    let mut session_worker = false;
    let mut target_user_override: Option<String> = None;
    let mut elevated_op: Option<String> = None;

    let mut i = 1;
    while i < args.len() {
        match args[i].as_str() {
            "--config-dir" if i + 1 < args.len() => {
                set_config_dir_override(PathBuf::from(&args[i + 1]));
                i += 2;
            }
            "--user-home" if i + 1 < args.len() => {
                set_user_home_override(PathBuf::from(&args[i + 1]));
                i += 2;
            }
            "--target-user" if i + 1 < args.len() => {
                let u = args[i + 1].clone();
                win_wts::set_target_user_override(u.clone());
                target_user_override = Some(u);
                i += 2;
            }
            "--session-worker" => { session_worker = true; i += 1; }
            "--elevated-op" if i + 1 < args.len() => {
                elevated_op = Some(args[i + 1].clone());
                i += 2;
            }
            "--port" | "-p" if i + 1 < args.len() => {
                port_override = args[i + 1].parse::<u16>().ok();
                i += 2;
            }
            "--bind" | "-b" if i + 1 < args.len() => {
                bind_override = Some(args[i + 1].clone());
                i += 2;
            }
            "--pin" if i + 1 < args.len() => {
                pin_override = Some(args[i + 1].clone());
                i += 2;
            }
            "--reset-pin" => { reset_pin = true; i += 1; }
            "--tray" | "--background" => { tray_mode = true; i += 1; }
            "--console" | "--headless" => { console_mode = true; i += 1; }
            "--service" => { service_mode = true; i += 1; }
            "--allow-multi" => { allow_multi = true; i += 1; }
            "--install-autostart" => {
                attach_parent_console_if_available();
                match autostart::install_autostart() {
                    Ok(cmd) => println!("Autostart enabled: {}", cmd),
                    Err(e) => { eprintln!("Failed to enable autostart: {}", e); std::process::exit(1); }
                }
                return;
            }
            "--uninstall-autostart" => {
                attach_parent_console_if_available();
                match autostart::uninstall_autostart() {
                    Ok(()) => println!("Autostart disabled."),
                    Err(e) => { eprintln!("Failed to disable autostart: {}", e); std::process::exit(1); }
                }
                return;
            }
            "--help" | "-h" => {
                attach_parent_console_if_available();
                print_help();
                return;
            }
            _ => { i += 1; }
        }
    }

    if let Some(op_str) = elevated_op {
        let Some(op) = ElevatedOp::from_arg(&op_str) else {
            std::process::exit(2);
        };
        if let Err(e) = win_tasks::run_elevated_op(op, &config::config_dir()) {
            attach_parent_console_if_available();
            eprintln!("Elevated op failed: {}", e);
            std::process::exit(1);
        }
        return;
    }

    if service_mode {
        if let Err(e) = win_service::run_service_mode(port_override, bind_override, pin_override, reset_pin) {
            attach_parent_console_if_available();
            eprintln!("Service mode failed: {}", e);
            std::process::exit(1);
        }
        return;
    }

    // Strip transient parent CLI session markers so new CMD/PowerShell shells launch cleanly.
    for var in [
        "CLAUDECODE",
        "CLAUDE_CODE_CHILD_SESSION",
        "CLAUDE_CODE_CHILD_NOTES_DIR",
        "CLAUDE_CODE_SESSION_ID",
        "CLAUDE_CODE_SESSION_ATTENDED",
        "CLAUDE_CODE_MESSAGING_SOCKET",
        "CLAUDE_CODE_MESSAGING_TOKEN",
        "CLAUDE_CODE_ENTRYPOINT",
        "CLAUDE_PID",
        "GIT_TERMINAL_PROMPT",
    ] {
        std::env::remove_var(var);
    }

    session_broker::set_session_worker(session_worker);

    if !session_worker && !console_mode && !allow_multi && session_broker::is_session_zero() {
        let exe = std::env::current_exe().unwrap_or_else(|_| PathBuf::from("cmdlink.exe"));
        let forwarded = session_broker::build_forwarded_args(
            port_override,
            bind_override.as_deref(),
            pin_override.as_deref(),
            reset_pin,
            target_user_override.as_deref(),
        );
        let code = session_broker::run_session0_supervisor(&exe, &forwarded, None);
        std::process::exit(code);
    }

    if !allow_multi && !autostart::acquire_single_instance(session_worker) {
        if session_worker {
            std::process::exit(session_broker::EXIT_SINGLETON_HELD);
        }
        if !tray_mode && !autostart::bring_existing_to_front() {
            // Headless daemon running without visible window; open companion UI if reachable.
            let cfg_val = HostConfig::load_or_create(port_override, bind_override, pin_override, reset_pin);
            if let Some(status) = fetch_local_status(cfg_val.port, &cfg_val.pin) {
                let cfg = Arc::new(RwLock::new(cfg_val));
                let iroh = Arc::new(RwLock::new(status));
                let port = cfg.read().unwrap().port;
                let pin = cfg.read().unwrap().pin.clone();
                let ir_poll = iroh.clone();
                thread::spawn(move || loop {
                    thread::sleep(Duration::from_secs(3));
                    if let Some(s) = fetch_local_status(port, &pin) {
                        *ir_poll.write().unwrap() = s;
                    }
                });
                pair_ui::run_pair_ui(cfg, iroh, None, false, true, false);
            }
        }
        return;
    }

    let need_home_patch = std::env::var_os("USERPROFILE")
        .map(|v| is_systemprofile_path(&PathBuf::from(v)))
        .unwrap_or(true);
    if need_home_patch {
        let uh = resolve_user_home();
        let uh_s = uh.to_string_lossy().into_owned();
        if !is_systemprofile_path(&uh) && uh_s.len() > 3 && uh.is_dir() {
            std::env::set_var("USERPROFILE", uh.as_os_str());
            if std::env::var_os("HOME").map(|v| is_systemprofile_path(&PathBuf::from(v))).unwrap_or(true) {
                std::env::set_var("HOME", uh.as_os_str());
            }
            if let Some((drv, rest)) = uh_s.split_once(':') {
                if drv.len() == 1 && rest.starts_with('\\') {
                    std::env::set_var("HOMEDRIVE", format!("{}:", drv));
                    std::env::set_var("HOMEPATH", rest);
                }
            }
        }
    }

    let cfg_val = HostConfig::load_or_create(port_override, bind_override, pin_override, reset_pin);

    pty_history::cleanup_orphaned_history_files();
    ensure_tailscale_async();
    thread::spawn(|| {
        let _ = win_tasks::is_boot_task_installed();
    });

    let cfg = Arc::new(RwLock::new(cfg_val));
    let listener = match server::bind_listener_with_fallback(&cfg, port_override.is_some()) {
        Ok(l) => l,
        Err(e) => {
            if console_mode {
                attach_parent_console_if_available();
                eprintln!("Fatal server error: {}", e);
            } else {
                let want_port = cfg.read().unwrap().port;
                show_error_dialog(&format!(
                    "CmdLink could not start the server.\n\n{}\n\nMake sure no other app is using port {}.",
                    e, want_port
                ));
            }
            std::process::exit(1);
        }
    };
    let (host_name, port) = {
        let c = cfg.read().unwrap();
        (c.host_name.clone(), c.port)
    };
    let iroh_status = iroh_tunnel::spawn_iroh_tunnel(cfg.clone());

    discovery::spawn_discovery_responder(host_name, port, iroh_status.clone());
    let manager = Arc::new(SessionManager::new());

    if console_mode {
        attach_parent_console_if_available();
        let c = cfg.read().unwrap().clone();
        let lan_ip = detect_lan_ip();
        let ts_ip = detect_tailscale_ip();
        let ir = iroh_status.read().unwrap().clone();
        println!("==========================================");
        println!("  CmdLink Host v{} (Rust / Win32)", env!("CARGO_PKG_VERSION"));
        println!("==========================================");
        println!("  Host      : {}", c.host_name);
        println!("  Session   : {}", win_wts::current_session_badge());
        println!("  Iroh ID   : {}", ir.node_id);
        if let Some(ref ts) = ts_ip {
            println!("  Tailscale : {}:{}", ts, c.port);
        }
        println!("  LAN Addr  : {}:{}", lan_ip, c.port);
        println!("  PIN       : {}", c.pin);
        println!("  Pair Link : {}", c.pair_uri(&ir.node_id, &ir.relay_url, &lan_ip, ts_ip.as_deref()));
        println!("  Discover  : UDP {}", DISCOVERY_PORT);
        println!("==========================================");
        if let Err(e) = server::run_server_with_listener(listener, cfg, manager, iroh_status) {
            eprintln!("Fatal server error: {}", e);
            std::process::exit(1);
        }
        return;
    }

    let srv_cfg = cfg.clone();
    let srv_mgr = manager.clone();
    let srv_iroh = iroh_status.clone();
    thread::spawn(move || {
        if let Err(e) = server::run_server_with_listener(listener, srv_cfg, srv_mgr, srv_iroh) {
            show_error_dialog(&format!(
                "CmdLink could not start the server.\n\n{}\n\nMake sure no other app is using port {}.",
                e, port
            ));
            std::process::exit(1);
        }
    });

    pair_ui::run_pair_ui(cfg, iroh_status, Some(manager), tray_mode, false, session_worker);
}

fn fetch_local_status(port: u16, pin: &str) -> Option<IrohStatus> {
    let mut stream = TcpStream::connect(("127.0.0.1", port)).ok()?;
    let _ = stream.set_read_timeout(Some(Duration::from_secs(2)));
    let req = format!(
        "GET /api/status HTTP/1.1\r\nHost: 127.0.0.1:{}\r\nAuthorization: Bearer {}\r\nConnection: close\r\n\r\n",
        port, pin
    );
    stream.write_all(req.as_bytes()).ok()?;
    let mut raw = Vec::new();
    let _ = stream.read_to_end(&mut raw);
    let txt = String::from_utf8_lossy(&raw);
    let (_, body) = txt.split_once("\r\n\r\n")?;
    let v: serde_json::Value = serde_json::from_str(body).ok()?;
    Some(IrohStatus {
        node_id: v.get("iroh_node_id")?.as_str()?.to_string(),
        relay_url: v.get("iroh_relay_url").and_then(|x| x.as_str()).unwrap_or("").to_string(),
        ready: v.get("iroh_ready").and_then(|x| x.as_bool()).unwrap_or(false),
        error: v.get("iroh_error").and_then(|x| x.as_str()).map(String::from),
    })
}

fn print_help() {
    println!("CmdLink Host v{} - Portable Windows CMD, Files & Iroh P2P Host", env!("CARGO_PKG_VERSION"));
    println!();
    println!("Options:");
    println!("  --tray, --background    Start silently in Windows System Tray");
    println!("  --console               Run in console mode without pairing window");
    println!("  --service               Run as a Windows SCM Service");
    println!("  --config-dir <DIR>      Override config & key storage directory");
    println!("  --target-user <USER>    Prefer specific Windows user session (e.g. RDP user)");
    println!("  --port, -p <PORT>       Listen port (default: 9876)");
    println!("  --bind, -b <ADDR>       Bind address (default: 0.0.0.0)");
    println!("  --pin <PIN>             Set custom pairing PIN (min 4 chars)");
    println!("  --reset-pin             Generate a new 6-digit random PIN");
    println!("  --install-autostart     Start automatically at user login");
    println!("  --uninstall-autostart   Remove from user login startup");
    println!("  --help, -h              Show this help");
}
