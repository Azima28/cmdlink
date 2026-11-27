use crate::protocol::ProbedConsole;
use std::collections::{HashMap, HashSet, VecDeque};
use std::io::Write;
use std::os::windows::process::CommandExt;
use std::process::{Command, Stdio};
use std::ptr::{null, null_mut};
use windows_sys::Win32::Foundation::{
    CloseHandle, GENERIC_READ, INVALID_HANDLE_VALUE, STILL_ACTIVE,
};
use windows_sys::Win32::Storage::FileSystem::{
    CreateFileW, FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING,
};
use windows_sys::Win32::System::Console::{
    AttachConsole, FreeConsole, GetConsoleProcessList, GetConsoleScreenBufferInfo,
    GetConsoleTitleW, GetConsoleWindow, ReadConsoleOutputCharacterW, CONSOLE_SCREEN_BUFFER_INFO,
    COORD,
};
use windows_sys::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W, TH32CS_SNAPPROCESS,
};
use windows_sys::Win32::System::Threading::{
    GetExitCodeProcess, OpenProcess, TerminateProcess, WaitForSingleObject, CREATE_NO_WINDOW,
    PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_SYNCHRONIZE, PROCESS_TERMINATE,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{GetWindowThreadProcessId, IsWindowVisible};

#[derive(Clone)]
struct ProcEntry {
    pid: u32,
    ppid: u32,
    name: String,
}

fn snapshot_processes() -> HashMap<u32, ProcEntry> {
    let mut map = HashMap::new();
    unsafe {
        let snap = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
        if snap == INVALID_HANDLE_VALUE {
            return map;
        }
        let mut entry: PROCESSENTRY32W = std::mem::zeroed();
        entry.dwSize = std::mem::size_of::<PROCESSENTRY32W>() as u32;
        if Process32FirstW(snap, &mut entry) != 0 {
            loop {
                let len = entry
                    .szExeFile
                    .iter()
                    .position(|&c| c == 0)
                    .unwrap_or(entry.szExeFile.len());
                let name = String::from_utf16_lossy(&entry.szExeFile[..len]);
                map.insert(
                    entry.th32ProcessID,
                    ProcEntry {
                        pid: entry.th32ProcessID,
                        ppid: entry.th32ParentProcessID,
                        name,
                    },
                );
                if Process32NextW(snap, &mut entry) == 0 {
                    break;
                }
            }
        }
        CloseHandle(snap);
    }
    map
}

fn is_shell_name(name: &str) -> bool {
    matches!(
        name.to_ascii_lowercase().as_str(),
        "cmd.exe"
            | "powershell.exe"
            | "pwsh.exe"
            | "bash.exe"
            | "wsl.exe"
            | "sh.exe"
            | "git-bash.exe"
            | "python.exe"
            | "node.exe"
    )
}

fn is_primary_shell(name: &str) -> bool {
    matches!(
        name.to_ascii_lowercase().as_str(),
        "cmd.exe" | "powershell.exe" | "pwsh.exe" | "bash.exe" | "wsl.exe"
    )
}

/// Runs in `--probe` subprocess mode so calling FreeConsole/AttachConsole
/// never disturbs the main CmdLink server's own console window.
pub fn run_probe_mode(server_pid: u32) {
    let results = probe_open_consoles(server_pid);
    let mut out = std::io::stdout();
    match serde_json::to_string(&results) {
        Ok(json) => {
            let _ = writeln!(out, "{}", json);
        }
        Err(_) => {
            let _ = writeln!(out, "[]");
        }
    }
    let _ = out.flush();
}

fn probe_open_consoles(server_pid: u32) -> Vec<ProbedConsole> {
    let my_pid = std::process::id();
    let procs = snapshot_processes();

    // Collect candidate PIDs:
    // 1. All primary shells (cmd.exe, powershell.exe, pwsh.exe, bash.exe, wsl.exe)
    // 2. Any process that has a conhost.exe child
    let mut conhost_parents: HashSet<u32> = HashSet::new();
    for p in procs.values() {
        if p.name.eq_ignore_ascii_case("conhost.exe") {
            conhost_parents.insert(p.ppid);
        }
    }

    let mut candidates: Vec<u32> = Vec::new();
    // Prioritize primary shells first so root_pid / shell detection is cleaner
    for p in procs.values() {
        if p.pid == my_pid || p.pid == 0 {
            continue;
        }
        if is_primary_shell(&p.name) {
            candidates.push(p.pid);
        }
    }
    for &ppid in &conhost_parents {
        if ppid != my_pid && ppid != 0 && !candidates.contains(&ppid) {
            if let Some(p) = procs.get(&ppid) {
                if !p.name.eq_ignore_ascii_case("cmdlink.exe") {
                    candidates.push(ppid);
                }
            }
        }
    }

    let mut seen_pids: HashSet<u32> = HashSet::new();
    let mut consoles: Vec<ProbedConsole> = Vec::new();

    let conout_name: Vec<u16> = "CONOUT$\0".encode_utf16().collect();

    unsafe {
        FreeConsole();
    }

    for pid in candidates {
        if seen_pids.contains(&pid) {
            continue;
        }

        unsafe {
            FreeConsole();
            if AttachConsole(pid) == 0 {
                continue;
            }

            // Get all PIDs sharing this console (excluding probe itself)
            let mut pid_buf = vec![0u32; 64];
            let count = GetConsoleProcessList(pid_buf.as_mut_ptr(), pid_buf.len() as u32);
            let mut group_pids: Vec<u32> = if count > 0 {
                let take = (count as usize).min(pid_buf.len());
                pid_buf[..take]
                    .iter()
                    .copied()
                    .filter(|&p| p != my_pid)
                    .collect()
            } else {
                vec![pid]
            };

            if group_pids.is_empty() {
                group_pids.push(pid);
            }

            let mut already_seen = false;
            for &gp in &group_pids {
                if seen_pids.contains(&gp) {
                    already_seen = true;
                }
                seen_pids.insert(gp);
            }
            if already_seen {
                FreeConsole();
                continue;
            }

            // Skip consoles belonging to cmdlink --attach workers or cmdlink itself (mark is_self)
            let is_self = group_pids.contains(&server_pid);
            let has_only_cmdlink = group_pids.iter().all(|gp| {
                procs
                    .get(gp)
                    .map(|pr| pr.name.eq_ignore_ascii_case("cmdlink.exe"))
                    .unwrap_or(false)
            });
            if has_only_cmdlink && !is_self {
                FreeConsole();
                continue;
            }

            // Read live console title
            let mut title_buf = vec![0u16; 512];
            let tlen = GetConsoleTitleW(title_buf.as_mut_ptr(), title_buf.len() as u32) as usize;
            let mut title = String::from_utf16_lossy(&title_buf[..tlen.min(title_buf.len())])
                .trim()
                .to_string();

            // Inspect console window visibility and whether it is hosted by OpenConsole (Windows Terminal)
            let hwnd = GetConsoleWindow();
            let mut visible = !hwnd.is_null() && IsWindowVisible(hwnd) != 0;
            let mut host_type = "conhost".to_string();
            if !hwnd.is_null() {
                let mut owner_pid: u32 = 0;
                GetWindowThreadProcessId(hwnd, &mut owner_pid);
                if let Some(owner) = procs.get(&owner_pid) {
                    if owner.name.eq_ignore_ascii_case("OpenConsole.exe") {
                        host_type = "windows_terminal".to_string();
                        // Windows Terminal hides its inner PseudoConsoleWindow HWND even when the tab is visible
                        visible = true;
                    }
                }
            }

            // Read buffer dimensions + last non-empty preview line from CONOUT$
            let mut cols: u16 = 120;
            let mut rows: u16 = 30;
            let mut preview = String::new();

            let h_conout = CreateFileW(
                conout_name.as_ptr(),
                GENERIC_READ,
                FILE_SHARE_READ | FILE_SHARE_WRITE,
                null(),
                OPEN_EXISTING,
                0,
                null_mut(),
            );
            if h_conout != INVALID_HANDLE_VALUE && !h_conout.is_null() {
                let mut csbi: CONSOLE_SCREEN_BUFFER_INFO = std::mem::zeroed();
                if GetConsoleScreenBufferInfo(h_conout, &mut csbi) != 0 {
                    let w = (csbi.srWindow.Right - csbi.srWindow.Left + 1).max(20) as u16;
                    let h = (csbi.srWindow.Bottom - csbi.srWindow.Top + 1).max(5) as u16;
                    cols = w;
                    rows = h;

                    let buf_w = csbi.dwSize.X.max(1) as usize;
                    let end_y = csbi.dwCursorPosition.Y.max(csbi.srWindow.Bottom);
                    let start_y = (end_y - 12).max(0);
                    let mut line_buf = vec![0u16; buf_w];
                    for y in (start_y..=end_y).rev() {
                        let mut read_cnt: u32 = 0;
                        let ok = ReadConsoleOutputCharacterW(
                            h_conout,
                            line_buf.as_mut_ptr(),
                            buf_w as u32,
                            COORD { X: 0, Y: y },
                            &mut read_cnt,
                        );
                        if ok != 0 && read_cnt > 0 {
                            let s = String::from_utf16_lossy(
                                &line_buf[..(read_cnt as usize).min(buf_w)],
                            );
                            let trimmed = s.trim();
                            if !trimmed.is_empty() {
                                preview = trimmed.chars().take(90).collect();
                                break;
                            }
                        }
                    }
                }
                CloseHandle(h_conout);
            }

            FreeConsole();

            // Collect readable process chain names
            let mut proc_names: Vec<String> = Vec::new();
            let mut chosen_pid = pid;
            let mut chosen_shell = "console".to_string();

            // Pick a primary shell PID if one is in the group
            for &gp in group_pids.iter().rev() {
                if let Some(pr) = procs.get(&gp) {
                    if !pr.name.eq_ignore_ascii_case("cmdlink.exe") {
                        proc_names.push(pr.name.clone());
                        if is_primary_shell(&pr.name) {
                            chosen_pid = gp;
                            chosen_shell = pr
                                .name
                                .trim_end_matches(".exe")
                                .trim_end_matches(".EXE")
                                .to_ascii_lowercase();
                        } else if chosen_shell == "console" && is_shell_name(&pr.name) {
                            chosen_pid = gp;
                            chosen_shell = pr
                                .name
                                .trim_end_matches(".exe")
                                .trim_end_matches(".EXE")
                                .to_ascii_lowercase();
                        }
                    }
                }
            }

            if title.is_empty() {
                title = proc_names
                    .first()
                    .cloned()
                    .unwrap_or_else(|| format!("Console PID {}", chosen_pid));
            }

            consoles.push(ProbedConsole {
                pid: chosen_pid,
                root_pid: *group_pids.last().unwrap_or(&chosen_pid),
                title,
                shell: chosen_shell,
                host_type,
                visible,
                cols,
                rows,
                preview,
                processes: proc_names,
                all_pids: group_pids,
                is_self,
            });
        }
    }

    // Sort visible/interactive consoles first, then by PID
    consoles.sort_by(|a, b| {
        b.visible
            .cmp(&a.visible)
            .then_with(|| a.is_self.cmp(&b.is_self))
            .then_with(|| a.pid.cmp(&b.pid))
    });

    consoles
}

pub fn is_pid_alive(pid: u32) -> bool {
    if pid <= 4 {
        return false;
    }
    unsafe {
        let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if h.is_null() {
            return false;
        }
        let mut code: u32 = 0;
        let ok = GetExitCodeProcess(h, &mut code) != 0;
        CloseHandle(h);
        ok && code == STILL_ACTIVE as u32
    }
}

/// Terminates all given root PIDs and their descendant process trees bottom-up,
/// falling back to `taskkill /F /T` and verifying targets actually exited.
pub fn kill_process_tree(root_pids: &[u32]) -> Result<(), String> {
    let self_pid = std::process::id();
    let procs = snapshot_processes();
    let mut children_map: HashMap<u32, Vec<u32>> = HashMap::new();
    for entry in procs.values() {
        children_map.entry(entry.ppid).or_default().push(entry.pid);
    }

    let protected = |pid: u32| -> bool {
        if pid <= 4 || pid == self_pid {
            return true;
        }
        if let Some(p) = procs.get(&pid) {
            let n = p.name.to_ascii_lowercase();
            return matches!(
                n.as_str(),
                "cmdlink.exe"
                    | "windowsterminal.exe"
                    | "explorer.exe"
                    | "csrss.exe"
                    | "services.exe"
            );
        }
        false
    };

    let mut ordered: Vec<u32> = Vec::new();
    let mut seen: HashSet<u32> = HashSet::new();
    let mut queue: VecDeque<u32> = VecDeque::new();

    for &rp in root_pids {
        if !protected(rp) && seen.insert(rp) {
            queue.push_back(rp);
        }
    }
    while let Some(cur) = queue.pop_front() {
        ordered.push(cur);
        if let Some(kids) = children_map.get(&cur) {
            for &k in kids {
                if !protected(k) && seen.insert(k) {
                    queue.push_back(k);
                }
            }
        }
    }

    // Terminate deepest children first, then root shells with exit code 0 so Windows Terminal
    // (default closeOnExit: "graceful") closes the tab/window cleanly instead of staying open.
    for &pid in ordered.iter().rev() {
        unsafe {
            let h = OpenProcess(PROCESS_TERMINATE | PROCESS_SYNCHRONIZE, 0, pid);
            if !h.is_null() {
                TerminateProcess(h, 0);
                let _ = WaitForSingleObject(h, 250);
                CloseHandle(h);
            }
        }
    }

    // Fallback to Windows taskkill /F /T for any root still alive
    let mut still_alive: Vec<u32> = root_pids
        .iter()
        .copied()
        .filter(|&p| !protected(p) && is_pid_alive(p))
        .collect();

    if !still_alive.is_empty() {
        for &pid in &still_alive {
            let _ = Command::new("taskkill")
                .args(["/F", "/T", "/PID", &pid.to_string()])
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .creation_flags(CREATE_NO_WINDOW)
                .status();
        }
        std::thread::sleep(std::time::Duration::from_millis(200));
        still_alive.retain(|&p| is_pid_alive(p));
    }

    if let Some(&stuck) = still_alive.first() {
        return Err(format!(
            "Could not terminate PID {} (may be running as Administrator)",
            stuck
        ));
    }
    Ok(())
}
