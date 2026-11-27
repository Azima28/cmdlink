use crate::bridge::AttachedBridge;
use crate::protocol::{
    CreateSessionReq, ProbedConsole, SessionInfo, WorkerCommand, WsServerMsg,
};
use crate::pty::{resolve_shell_command, PtySession};
use crate::vt_keys::key_to_vt_sequence_with_modes;
use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::Sender;
use std::sync::{Arc, Mutex, Weak};
use std::thread;
use std::time::Duration;

pub enum SessionHandle {
    Pty(Arc<PtySession>),
    Attached(Arc<AttachedBridge>),
}

pub struct SessionManager {
    exe_path: std::path::PathBuf,
    server_pid: u32,
    next_pty_id: AtomicU64,
    next_sub_id: AtomicU64,
    ptys: Mutex<HashMap<String, Arc<PtySession>>>,
    attached: Mutex<HashMap<String, Arc<AttachedBridge>>>,
    attach_locks: Mutex<HashMap<u32, Weak<Mutex<()>>>>,
}

impl SessionManager {
    pub fn new() -> Self {
        let exe_path = std::env::current_exe().unwrap_or_else(|_| "cmdlink.exe".into());
        Self {
            exe_path,
            server_pid: std::process::id(),
            next_pty_id: AtomicU64::new(1),
            next_sub_id: AtomicU64::new(1),
            ptys: Mutex::new(HashMap::new()),
            attached: Mutex::new(HashMap::new()),
            attach_locks: Mutex::new(HashMap::new()),
        }
    }

    pub fn next_subscriber_id(&self) -> u64 {
        self.next_sub_id.fetch_add(1, Ordering::Relaxed)
    }

    pub fn create_session(&self, req: CreateSessionReq) -> Result<SessionInfo, String> {
        if req.mode.eq_ignore_ascii_case("window") {
            return self.spawn_visible_window(req);
        }
        let num = self.next_pty_id.fetch_add(1, Ordering::Relaxed);
        let id = format!("pty-{}", num);
        let pty = PtySession::spawn(id.clone(), &req.shell, req.cwd.as_deref(), req.cols, req.rows)?;
        let info = self.pty_to_info(&pty);
        self.ptys.lock().unwrap().insert(id, pty);
        Ok(info)
    }

    fn spawn_visible_window(&self, req: CreateSessionReq) -> Result<SessionInfo, String> {
        let (cmdline, label) = resolve_shell_command(&req.shell)?;
        let clean_cwd = req.cwd.as_deref().map(str::trim).map(|s| {
            s.strip_prefix('"').and_then(|r| r.strip_suffix('"')).unwrap_or(s).trim()
        });
        let explicit_cwd = clean_cwd
            .filter(|d| !d.is_empty() && !crate::config::is_systemprofile_path(std::path::Path::new(d)));
        if let Some(dir) = explicit_cwd {
            if !std::path::Path::new(dir).is_dir() {
                return Err(format!("Working directory does not exist: {}", dir));
            }
        }
        let user_home = crate::config::resolve_user_home();
        let effective_cwd = explicit_cwd.map(std::path::PathBuf::from).unwrap_or_else(|| {
            if !crate::config::is_systemprofile_path(&user_home) && user_home.is_dir() {
                user_home.clone()
            } else {
                crate::config::resolve_default_drive_root()
            }
        });
        let cwd_label = effective_cwd
            .file_name()
            .and_then(|n| n.to_str())
            .filter(|s| !s.is_empty())
            .map(|s| s.to_string())
            .unwrap_or_else(|| effective_cwd.to_string_lossy().into_owned());
        let win_title = if cwd_label.is_empty() {
            label.clone()
        } else {
            format!("{} - {}", label, cwd_label)
        };
        let pid = match crate::session_broker::spawn_visible_console_as_user(&cmdline, &effective_cwd, &win_title) {
            Some(Ok(pid)) => pid,
            Some(Err(e)) => return Err(e),
            None => {
                if crate::session_broker::is_running_as_system() {
                    return Err("No active interactive user session".to_string());
                }
                crate::session_broker::spawn_visible_console_current_user(&cmdline, &effective_cwd, &win_title)?
            }
        };
        let mut last_err = String::new();
        for _ in 0..8 {
            thread::sleep(Duration::from_millis(80));
            match self.attach_pid(pid, Some(req.shell.clone()), Some("window".into()), Some(win_title.clone()), true) {
                Ok(info) => return Ok(info),
                Err(e) => last_err = e,
            }
        }
        Err(format!("Opened window PID {} but could not attach yet: {}", pid, last_err))
    }

    pub fn attach_pid(
        &self,
        pid: u32,
        shell_hint: Option<String>,
        host_type_hint: Option<String>,
        title_hint: Option<String>,
        visible_hint: bool,
    ) -> Result<SessionInfo, String> {
        let id = format!("ext-{}", pid);
        let pid_lock = {
            let mut locks = self.attach_locks.lock().unwrap();
            locks.retain(|_, w| w.strong_count() > 0);
            locks
                .get(&pid)
                .and_then(|w| w.upgrade())
                .unwrap_or_else(|| {
                    let arc = Arc::new(Mutex::new(()));
                    locks.insert(pid, Arc::downgrade(&arc));
                    arc
                })
        };
        let _attach_guard = pid_lock.lock().unwrap();
        let existing_opt = { self.attached.lock().unwrap().get(&id).cloned() };
        if let Some(existing) = existing_opt {
            if existing.alive.load(Ordering::SeqCst) {
                return Ok(self.bridge_to_info(&existing));
            }
        }
        let shell = shell_hint.unwrap_or_else(|| "cmd".to_string());
        let host_type = host_type_hint.unwrap_or_else(|| "conhost".to_string());
        let title = title_hint.unwrap_or_else(|| format!("Console PID {}", pid));
        let bridge = AttachedBridge::spawn(
            &self.exe_path, id.clone(), pid, shell, host_type, visible_hint, title,
        )?;
        let raced = {
            let mut attached = self.attached.lock().unwrap();
            if let Some(existing) = attached.get(&id).filter(|e| e.alive.load(Ordering::SeqCst)) {
                Some(existing.clone())
            } else {
                attached.insert(id, bridge.clone());
                None
            }
        };
        if let Some(existing) = raced {
            bridge.detach();
            return Ok(self.bridge_to_info(&existing));
        }
        Ok(self.bridge_to_info(&bridge))
    }

    pub fn list_all_sessions(&self, include_hidden: bool) -> Vec<SessionInfo> {
        let mut out: Vec<SessionInfo> = Vec::new();
        let mut managed_pids: HashSet<u32> = HashSet::new();
        let mut attached_pids: HashSet<u32> = HashSet::new();

        let pty_list: Vec<Arc<PtySession>> = {
            let ptys = self.ptys.lock().unwrap();
            ptys.values().cloned().collect()
        };
        for pty in &pty_list {
            managed_pids.insert(pty.pid);
            out.push(self.pty_to_info(pty));
        }

        let bridge_list: Vec<Arc<AttachedBridge>> = {
            let mut attached = self.attached.lock().unwrap();
            attached.retain(|_, b| b.alive.load(Ordering::SeqCst));
            attached.values().cloned().collect()
        };
        for b in &bridge_list {
            attached_pids.insert(b.pid);
            out.push(self.bridge_to_info(b));
        }

        let probed = self.run_probe_subprocess();
        for c in probed {
            let overlaps_managed = c.all_pids.iter().any(|p| managed_pids.contains(p));
            let overlaps_attached = c.all_pids.iter().any(|p| attached_pids.contains(p));
            if overlaps_managed || overlaps_attached {
                continue;
            }
            if !include_hidden && !c.visible {
                continue;
            }
            out.push(SessionInfo {
                id: format!("ext-{}", c.pid),
                kind: "external".to_string(),
                title: c.title,
                shell: c.shell,
                pid: c.pid,
                host_type: c.host_type,
                visible: c.visible,
                alive: true,
                attached: false,
                exit_code: None,
                cols: c.cols,
                rows: c.rows,
                preview: c.preview,
                processes: c.processes,
                is_self: c.is_self,
            });
        }

        out
    }

    fn run_probe_subprocess(&self) -> Vec<ProbedConsole> {
        let Some(bytes) = crate::token_spawn::run_probe_worker(&self.exe_path, self.server_pid)
            .or_else(|| crate::token_spawn::run_std_probe_worker(&self.exe_path, self.server_pid))
        else {
            return Vec::new();
        };
        serde_json::from_slice::<Vec<ProbedConsole>>(&bytes).unwrap_or_default()
    }

    pub fn resolve_or_attach(&self, id: &str) -> Result<SessionHandle, String> {
        if let Some(pty) = { self.ptys.lock().unwrap().get(id).cloned() } {
            return Ok(SessionHandle::Pty(pty));
        }
        if let Some(b) = { self.attached.lock().unwrap().get(id).cloned() } {
            if b.alive.load(Ordering::SeqCst) {
                return Ok(SessionHandle::Attached(b));
            }
        }
        if let Some(pid_str) = id.strip_prefix("ext-") {
            let pid: u32 = pid_str
                .parse()
                .map_err(|_| format!("Invalid external session id: {}", id))?;
            self.attach_pid(pid, None, None, None, true)?;
            if let Some(b) = { self.attached.lock().unwrap().get(id).cloned() } {
                return Ok(SessionHandle::Attached(b));
            }
        }
        Err(format!("Session not found: {}", id))
    }

    pub fn subscribe(
        &self,
        handle: &SessionHandle,
        sub_id: u64,
        tx: Sender<WsServerMsg>,
    ) -> WsServerMsg {
        match handle {
            SessionHandle::Pty(pty) => {
                let (data, history_start_offset, has_more_history) =
                    pty.subscribe_with_snapshot(sub_id, tx);
                let cols = *pty.cols.lock().unwrap();
                let rows = *pty.rows.lock().unwrap();
                WsServerMsg::Snapshot {
                    data,
                    mode: "stream".to_string(),
                    title: pty.title.clone(),
                    cols,
                    rows,
                    alive: pty.is_alive(),
                    history_start_offset,
                    has_more_history,
                }
            }
            SessionHandle::Attached(b) => {
                let (data, history_start_offset, has_more_history, title, cols, rows, alive) =
                    b.subscribe_snapshot(sub_id, tx);
                let _ = b.send_cmd(&WorkerCommand::Refresh);
                WsServerMsg::Snapshot {
                    data,
                    mode: "screen".to_string(),
                    title,
                    cols,
                    rows,
                    alive,
                    history_start_offset,
                    has_more_history,
                }
            }
        }
    }

    pub fn read_history(&self, handle: &SessionHandle, before: u64, limit: usize) -> WsServerMsg {
        match handle {
            SessionHandle::Pty(pty) => pty.read_history_before(before, limit),
            SessionHandle::Attached(b) => b.read_history_before(before, limit),
        }
    }

    pub fn clear_session(&self, handle: &SessionHandle) {
        match handle {
            SessionHandle::Pty(pty) => pty.clear_scrollback(),
            SessionHandle::Attached(b) => b.clear_history(),
        }
    }

    pub fn unsubscribe(&self, handle: &SessionHandle, sub_id: u64) {
        match handle {
            SessionHandle::Pty(pty) => pty.unsubscribe(sub_id),
            SessionHandle::Attached(b) => {
                b.subscribers.lock().unwrap().retain(|(id, _)| *id != sub_id);
            }
        }
    }

    pub fn send_input(&self, handle: &SessionHandle, data: &str) -> Result<(), String> {
        match handle {
            SessionHandle::Pty(pty) => pty.write_input(data),
            SessionHandle::Attached(b) => b.send_cmd(&WorkerCommand::Input {
                data: data.to_string(),
            }),
        }
    }

    pub fn send_key(
        &self,
        handle: &SessionHandle,
        key: &str,
        ctrl: bool,
        alt: bool,
        shift: bool,
        win: bool,
    ) -> Result<(), String> {
        let lower = if key == " " { "space".to_string() } else { key.trim().to_ascii_lowercase() };
        let is_os_key = win
            || matches!(
                lower.as_str(),
                "win" | "meta" | "super" | "prtscr" | "printscreen"
                    | "scrolllock" | "scrlk" | "pause" | "break" | "menu" | "apps"
            );
        if is_os_key {
            return crate::remote_input::send_os_key_with_mods(&lower, ctrl, alt, shift, win);
        }
        match handle {
            SessionHandle::Pty(pty) => {
                if let Some(seq) = key_to_vt_sequence_with_modes(&lower, ctrl, alt, shift, pty.vt_input_modes()) {
                    pty.write_input(&seq)
                } else {
                    Ok(())
                }
            }
            SessionHandle::Attached(b) => b.send_cmd(&WorkerCommand::Key {
                key: lower,
                ctrl,
                alt,
                shift,
            }),
        }
    }

    pub fn resize(&self, handle: &SessionHandle, cols: u16, rows: u16) -> Result<(), String> {
        match handle {
            SessionHandle::Pty(pty) => pty.resize(cols, rows),
            SessionHandle::Attached(_) => Ok(()),
        }
    }

    pub fn send_signal(&self, id: &str, signal: &str) -> Result<(), String> {
        let handle = self.resolve_or_attach(id)?;
        match handle {
            SessionHandle::Pty(pty) => pty.send_signal(signal),
            SessionHandle::Attached(b) => b.send_cmd(&WorkerCommand::Signal {
                signal: signal.to_string(),
            }),
        }
    }

    pub fn focus_session(&self, id: &str) -> Result<(), String> {
        let handle = self.resolve_or_attach(id)?;
        match handle {
            SessionHandle::Pty(_) => Ok(()),
            SessionHandle::Attached(b) => b.send_cmd(&WorkerCommand::Focus),
        }
    }

    pub fn shutdown_all(&self) {
        let ptys: Vec<_> = self.ptys.lock().unwrap().drain().map(|(_, p)| p).collect();
        for pty in ptys {
            let _ = crate::console_probe::kill_process_tree(&[pty.pid]);
            pty.kill();
        }
        let attached: Vec<_> = self.attached.lock().unwrap().drain().map(|(_, b)| b).collect();
        for b in attached { b.detach(); }
    }

    pub fn close_session(&self, id: &str, kill_external: bool) -> Result<(), String> {
        let pty_opt = { self.ptys.lock().unwrap().remove(id) };
        if let Some(pty) = pty_opt {
            let pid = pty.pid;
            let _ = crate::console_probe::kill_process_tree(&[pid]);
            pty.kill();
            if crate::console_probe::is_pid_alive(pid) {
                return Err(format!("Could not terminate PTY PID {}", pid));
            }
            return Ok(());
        }
        let bridge_opt = { self.attached.lock().unwrap().remove(id) };
        if let Some(b) = bridge_opt {
            let pid = b.pid;
            if kill_external {
                b.kill_target();
                return crate::console_probe::kill_process_tree(&[pid]);
            }
            b.detach();
            return Ok(());
        }
        if kill_external {
            if let Some(pid_str) = id.strip_prefix("ext-") {
                if let Ok(pid) = pid_str.parse::<u32>() {
                    let mut targets = vec![pid];
                    for c in self.run_probe_subprocess() {
                        if c.pid == pid || c.all_pids.contains(&pid) {
                            for p in c.all_pids {
                                if !targets.contains(&p) { targets.push(p); }
                            }
                            break;
                        }
                    }
                    return crate::console_probe::kill_process_tree(&targets);
                }
            }
        }
        Err(format!("Session not found: {}", id))
    }

    fn pty_to_info(&self, pty: &PtySession) -> SessionInfo {
        let (cols, rows) = (*pty.cols.lock().unwrap(), *pty.rows.lock().unwrap());
        SessionInfo {
            id: pty.id.clone(), kind: "pty".to_string(), title: pty.title.clone(),
            shell: pty.shell.clone(), pid: pty.pid, host_type: "conpty".to_string(),
            visible: false, alive: pty.is_alive(), attached: true,
            exit_code: pty.exit_code(), cols, rows, preview: pty.preview_line(),
            processes: vec![format!("{}.exe", pty.shell)], is_self: false,
        }
    }

    fn bridge_to_info(&self, b: &AttachedBridge) -> SessionInfo {
        let (cols, rows) = (*b.cols.lock().unwrap(), *b.rows.lock().unwrap());
        SessionInfo {
            id: b.id.clone(), kind: "attached".to_string(),
            title: b.title.lock().unwrap().clone(), shell: b.shell.clone(),
            pid: b.pid, host_type: b.host_type.clone(), visible: b.visible,
            alive: b.alive.load(Ordering::SeqCst), attached: true,
            exit_code: *b.exit_code.lock().unwrap(), cols, rows,
            preview: b.preview_line(), processes: vec![b.shell.clone()], is_self: false,
        }
    }
}
