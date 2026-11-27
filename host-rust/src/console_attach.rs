use crate::console_input::{inject_input, inject_key_event};
use crate::console_screen::{
    poll_screen_snapshot, read_console_dims, read_console_title, PollOut, PollerBuffers,
};
use crate::protocol::{WorkerCommand, WorkerEvent};
use std::io::{self, BufRead, Write};
use std::ptr::{null, null_mut};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::thread;
use std::time::{Duration, Instant};
use windows_sys::Win32::Foundation::{
    CloseHandle, GetLastError, GENERIC_READ, GENERIC_WRITE, HANDLE, INVALID_HANDLE_VALUE,
    WAIT_OBJECT_0,
};
use windows_sys::Win32::Storage::FileSystem::{
    CreateFileW, FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING,
};
use windows_sys::Win32::System::Console::{
    AttachConsole, FreeConsole, GenerateConsoleCtrlEvent, GetConsoleProcessList,
    GetConsoleWindow, SetConsoleCtrlHandler, CTRL_BREAK_EVENT, CTRL_C_EVENT,
};
use windows_sys::Win32::System::Threading::{
    GetExitCodeProcess, OpenProcess, WaitForSingleObject, PROCESS_QUERY_LIMITED_INFORMATION,
    PROCESS_SYNCHRONIZE, PROCESS_TERMINATE,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    PostMessageW, SetForegroundWindow, ShowWindow, SW_RESTORE, WM_CLOSE,
};

#[derive(Clone, Copy)]
struct SendHandle(HANDLE);
impl SendHandle {
    fn raw(&self) -> HANDLE {
        self.0
    }
}
unsafe impl Send for SendHandle {}
unsafe impl Sync for SendHandle {}

fn emit(out: &Arc<Mutex<io::Stdout>>, ev: &WorkerEvent) {
    if let Ok(line) = serde_json::to_string(ev) {
        let mut guard = out.lock().unwrap();
        let _ = writeln!(guard, "{}", line);
        let _ = guard.flush();
    }
}

unsafe fn open_console_handle(name_w: &[u16]) -> HANDLE {
    CreateFileW(
        name_w.as_ptr(),
        GENERIC_READ | GENERIC_WRITE,
        FILE_SHARE_READ | FILE_SHARE_WRITE,
        null(),
        OPEN_EXISTING,
        0,
        null_mut(),
    )
}

/// Runs in `--attach <pid>` mode as a tiny dedicated bridge process for one existing Windows console.
pub fn run_attach_mode(pid: u32) {
    let stdout = Arc::new(Mutex::new(io::stdout()));

    unsafe {
        FreeConsole();
        if AttachConsole(pid) == 0 {
            emit(
                &stdout,
                &WorkerEvent::Error {
                    message: format!("AttachConsole({}) failed (Win32 error {})", pid, GetLastError()),
                },
            );
            return;
        }
        SetConsoleCtrlHandler(None, 1);

        let conout_name: Vec<u16> = "CONOUT$\0".encode_utf16().collect();
        let conin_name: Vec<u16> = "CONIN$\0".encode_utf16().collect();

        let h_conout = open_console_handle(&conout_name);
        if h_conout == INVALID_HANDLE_VALUE || h_conout.is_null() {
            emit(
                &stdout,
                &WorkerEvent::Error {
                    message: format!("Failed to open CONOUT$: {}", GetLastError()),
                },
            );
            return;
        }

        let mut h_conin = open_console_handle(&conin_name);
        if h_conin == INVALID_HANDLE_VALUE || h_conin.is_null() {
            CloseHandle(h_conout);
            emit(
                &stdout,
                &WorkerEvent::Error {
                    message: format!("Failed to open CONIN$: {}", GetLastError()),
                },
            );
            return;
        }

        let h_target = OpenProcess(
            PROCESS_SYNCHRONIZE | PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_TERMINATE,
            0,
            pid,
        );

        let initial_title = read_console_title();
        let (init_cols, init_rows) = read_console_dims(h_conout);
        emit(
            &stdout,
            &WorkerEvent::Ready {
                pid,
                title: initial_title,
                cols: init_cols,
                rows: init_rows,
            },
        );

        let running = Arc::new(AtomicBool::new(true));
        let input_pending = Arc::new(AtomicBool::new(false));
        let force_full = Arc::new(AtomicBool::new(false));
        let wake_pair = Arc::new((Mutex::new(false), Condvar::new()));

        let r_running = running.clone();
        let r_input_pending = input_pending.clone();
        let r_force_full = force_full.clone();
        let r_wake = wake_pair.clone();
        let r_out = stdout.clone();
        let sh_conout = SendHandle(h_conout);
        let sh_target = SendHandle(h_target);
        let conout_w = conout_name;

        let poller = thread::spawn(move || {
            let mut cur_conout = sh_conout.raw();
            let mut bufs = PollerBuffers::new();
            let mut first = true;
            let mut last_change = Instant::now();
            let mut fail_streak: u32 = 0;
            let mut poll_tick: u32 = 0;

            while r_running.load(Ordering::SeqCst) {
                if !sh_target.raw().is_null()
                    && WaitForSingleObject(sh_target.raw(), 0) == WAIT_OBJECT_0
                {
                    let mut code: u32 = 0;
                    let ok = GetExitCodeProcess(sh_target.raw(), &mut code) != 0;
                    emit(
                        &r_out,
                        &WorkerEvent::Exited {
                            code: if ok { Some(code) } else { None },
                        },
                    );
                    r_running.store(false, Ordering::SeqCst);
                    break;
                }

                if poll_tick > 0 {
                    let fresh = open_console_handle(&conout_w);
                    if !fresh.is_null() && fresh != INVALID_HANDLE_VALUE {
                        if !cur_conout.is_null() && cur_conout != INVALID_HANDLE_VALUE {
                            CloseHandle(cur_conout);
                        }
                        cur_conout = fresh;
                    }
                }
                poll_tick = poll_tick.wrapping_add(1);

                let had_input = r_input_pending.swap(false, Ordering::SeqCst);
                let forced = r_force_full.swap(false, Ordering::SeqCst);

                let mut poll_res = poll_screen_snapshot(cur_conout, &mut bufs, first, forced);
                if matches!(poll_res, PollOut::Failed) {
                    let fresh = open_console_handle(&conout_w);
                    if !fresh.is_null() && fresh != INVALID_HANDLE_VALUE {
                        if !cur_conout.is_null() && cur_conout != INVALID_HANDLE_VALUE {
                            CloseHandle(cur_conout);
                        }
                        cur_conout = fresh;
                        poll_res = poll_screen_snapshot(cur_conout, &mut bufs, first, forced);
                    }
                }

                match poll_res {
                    PollOut::Screen(ev) => {
                        fail_streak = 0;
                        first = false;
                        last_change = Instant::now();
                        emit(&r_out, &ev);
                    }
                    PollOut::Unchanged => {
                        fail_streak = 0;
                        first = false;
                        if had_input || forced {
                            last_change = Instant::now();
                        }
                    }
                    PollOut::Failed => {
                        fail_streak += 1;
                        if had_input || forced {
                            last_change = Instant::now();
                        }
                        if fail_streak >= 20 {
                            if !sh_target.raw().is_null()
                                && WaitForSingleObject(sh_target.raw(), 0) == WAIT_OBJECT_0
                            {
                                let mut code: u32 = 0;
                                let ok = GetExitCodeProcess(sh_target.raw(), &mut code) != 0;
                                emit(
                                    &r_out,
                                    &WorkerEvent::Exited {
                                        code: if ok { Some(code) } else { None },
                                    },
                                );
                            } else {
                                emit(
                                    &r_out,
                                    &WorkerEvent::Error {
                                        message: format!(
                                            "Console output polling failed 20 times (Win32 {})",
                                            GetLastError()
                                        ),
                                    },
                                );
                            }
                            r_running.store(false, Ordering::SeqCst);
                            break;
                        }
                    }
                }

                let wait_ms = if had_input || r_input_pending.load(Ordering::SeqCst) {
                    45
                } else {
                    let idle = last_change.elapsed();
                    if idle < Duration::from_secs(2) {
                        120
                    } else if idle < Duration::from_secs(6) {
                        240
                    } else {
                        500
                    }
                };

                let (lock, cvar) = &*r_wake;
                let mut triggered = lock.lock().unwrap();
                if !*triggered && !r_force_full.load(Ordering::SeqCst) {
                    let res = cvar
                        .wait_timeout(triggered, Duration::from_millis(wait_ms))
                        .unwrap();
                    triggered = res.0;
                }
                *triggered = false;
            }

            if !cur_conout.is_null() && cur_conout != INVALID_HANDLE_VALUE {
                CloseHandle(cur_conout);
            }
        });

        let stdin = io::stdin();
        for line_res in stdin.lock().lines() {
            if !running.load(Ordering::SeqCst) {
                break;
            }
            let Ok(line) = line_res else { break };
            let trimmed = line.trim();
            if trimmed.is_empty() {
                continue;
            }
            let Ok(cmd) = serde_json::from_str::<WorkerCommand>(trimmed) else {
                continue;
            };
            match cmd {
                WorkerCommand::Input { data } => {
                    if !inject_input(h_conin, &data) {
                        let fresh = open_console_handle(&conin_name);
                        if !fresh.is_null() && fresh != INVALID_HANDLE_VALUE {
                            CloseHandle(h_conin);
                            h_conin = fresh;
                            let _ = inject_input(h_conin, &data);
                        }
                    }
                    input_pending.store(true, Ordering::SeqCst);
                    trigger_wake(&wake_pair);
                }
                WorkerCommand::Key {
                    key,
                    ctrl,
                    alt,
                    shift,
                } => {
                    if !inject_key_event(h_conin, &key, ctrl, alt, shift) {
                        let fresh = open_console_handle(&conin_name);
                        if !fresh.is_null() && fresh != INVALID_HANDLE_VALUE {
                            CloseHandle(h_conin);
                            h_conin = fresh;
                            let _ = inject_key_event(h_conin, &key, ctrl, alt, shift);
                        }
                    }
                    input_pending.store(true, Ordering::SeqCst);
                    trigger_wake(&wake_pair);
                }
                WorkerCommand::Signal { signal } => {
                    if signal == "ctrl_break" {
                        GenerateConsoleCtrlEvent(CTRL_BREAK_EVENT, 0);
                    } else {
                        GenerateConsoleCtrlEvent(CTRL_C_EVENT, 0);
                    }
                    input_pending.store(true, Ordering::SeqCst);
                    trigger_wake(&wake_pair);
                }
                WorkerCommand::Focus => {
                    let hwnd = GetConsoleWindow();
                    if !hwnd.is_null() {
                        ShowWindow(hwnd, SW_RESTORE);
                        SetForegroundWindow(hwnd);
                    }
                }
                WorkerCommand::Kill => {
                    let mut list = vec![0u32; 64];
                    let cnt = GetConsoleProcessList(list.as_mut_ptr(), list.len() as u32);
                    let mut targets: Vec<u32> = if cnt > 0 {
                        list[..(cnt as usize).min(list.len())].to_vec()
                    } else {
                        Vec::new()
                    };
                    if !targets.contains(&pid) {
                        targets.push(pid);
                    }
                    let _ = crate::console_probe::kill_process_tree(&targets);
                    let hwnd = GetConsoleWindow();
                    if !hwnd.is_null() {
                        PostMessageW(hwnd, WM_CLOSE, 0, 0);
                    }
                    running.store(false, Ordering::SeqCst);
                    trigger_wake(&wake_pair);
                    break;
                }
                WorkerCommand::Detach => {
                    running.store(false, Ordering::SeqCst);
                    trigger_wake(&wake_pair);
                    break;
                }
                WorkerCommand::Refresh => {
                    force_full.store(true, Ordering::SeqCst);
                    trigger_wake(&wake_pair);
                }
            }
        }

        running.store(false, Ordering::SeqCst);
        trigger_wake(&wake_pair);
        let _ = poller.join();

        if !h_target.is_null() {
            CloseHandle(h_target);
        }
        CloseHandle(h_conin);
        FreeConsole();
    }
}

fn trigger_wake(pair: &Arc<(Mutex<bool>, Condvar)>) {
    let (lock, cvar) = &**pair;
    let mut flag = lock.lock().unwrap();
    *flag = true;
    cvar.notify_one();
}
