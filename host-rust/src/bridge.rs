use crate::protocol::{WorkerCommand, WorkerEvent, WsServerMsg};
use crate::pty::strip_ansi_simple;
use crate::token_spawn::ChildHandle;
use std::collections::VecDeque;
use std::fs::File;
use std::io::{BufRead, BufReader, Write};
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::Sender;
use std::sync::{Arc, Condvar, Mutex};
use std::thread;
use std::time::{Duration, Instant};

pub const LIVE_SCREEN_TAIL_LINES: usize = 350;
const MAX_ARCHIVED_LINES: usize = 150_000;
const DEFAULT_SCREEN_HISTORY_LIMIT: usize = 300;
const MIN_SCREEN_HISTORY_LIMIT: usize = 50;
const MAX_SCREEN_HISTORY_LIMIT: usize = 500;

#[derive(Default)]
pub struct ScreenArchive {
    lines: VecDeque<String>,
    last_snap_base: usize,
}

impl ScreenArchive {
    pub fn push_screen(&mut self, text: &str) {
        if text.is_empty() {
            self.last_snap_base = self.lines.len();
            return;
        }
        let new_lines: Vec<String> = text.split('\n').map(str::to_string).collect();
        let new_base = self.find_snap_base(&new_lines);
        self.lines.truncate(new_base);
        self.lines.extend(new_lines);
        self.last_snap_base = new_base;
        if self.lines.len() > MAX_ARCHIVED_LINES {
            let excess = self.lines.len() - MAX_ARCHIVED_LINES;
            self.lines.drain(..excess);
            self.last_snap_base = self.last_snap_base.saturating_sub(excess);
        }
    }

    fn find_snap_base(&self, new_lines: &[String]) -> usize {
        let prev_len = self.lines.len().saturating_sub(self.last_snap_base);
        if prev_len == 0 { return self.lines.len(); }
        if prev_len == 1 {
            let p0 = &self.lines[self.last_snap_base];
            return if new_lines.len() == 1 || new_lines[0].starts_with(p0.as_str()) {
                self.last_snap_base
            } else {
                self.lines.len()
            };
        }
        let common = prev_len.min(new_lines.len());
        let prefix_match = (0..common)
            .take_while(|&i| self.lines[self.last_snap_base + i] == new_lines[i])
            .count();
        if (prefix_match >= 1 && prefix_match >= prev_len.saturating_sub(2) && new_lines.len() + 2 >= prev_len)
            || (prefix_match >= 3 && prefix_match * 2 >= common && (new_lines.len() + 8 >= prev_len || prefix_match * 2 >= prev_len))
            || (prev_len <= 4 && new_lines.len() >= prev_len && new_lines[0].starts_with(self.lines[self.last_snap_base].as_str()))
        {
            return self.last_snap_base;
        }
        let probe_idx = new_lines.iter().position(|l| !l.trim().is_empty()).unwrap_or(0);
        let min_exact = if prev_len >= 8 { 3 } else { 1 };
        for shift in 1..prev_len {
            let overlap = prev_len - shift;
            if new_lines.len() < overlap { continue; }
            if probe_idx + 1 < overlap && self.lines[self.last_snap_base + shift + probe_idx] != new_lines[probe_idx] {
                continue;
            }
            if overlap >= min_exact
                && (0..overlap).all(|k| self.lines[self.last_snap_base + shift + k] == new_lines[k])
                && new_lines[..overlap].iter().any(|l| !l.trim().is_empty())
            {
                return self.last_snap_base + shift;
            }
            if overlap >= 5 {
                let max_tail_diff = (overlap / 3).min(12);
                let matched = (0..overlap)
                    .take_while(|&k| self.lines[self.last_snap_base + shift + k] == new_lines[k])
                    .count();
                if overlap - matched <= max_tail_diff && matched >= 4 && new_lines[..matched].iter().any(|l| !l.trim().is_empty()) {
                    return self.last_snap_base + shift;
                }
            }
        }
        if prev_len >= 6 && new_lines.len() == prev_len {
            let mut total_same = 0usize;
            let mut non_empty_same = 0usize;
            for i in 0..prev_len {
                if self.lines[self.last_snap_base + i] == new_lines[i] {
                    total_same += 1;
                    if !new_lines[i].trim().is_empty() { non_empty_same += 1; }
                }
            }
            let suffix_match = (0..prev_len)
                .rev()
                .take_while(|&i| self.lines[self.last_snap_base + i] == new_lines[i])
                .count();
            let suffix_non_empty = (prev_len - suffix_match..prev_len)
                .filter(|&i| !new_lines[i].trim().is_empty())
                .count();
            if (non_empty_same >= 2 && total_same * 3 >= prev_len)
                || (suffix_match >= 2 && suffix_non_empty >= 1)
            {
                return self.last_snap_base;
            }
        }
        self.lines.len()
    }

    fn join_range(&self, start: usize, end: usize) -> String {
        if start >= end || start >= self.lines.len() { return String::new(); }
        let end = end.min(self.lines.len());
        let mut out = String::new();
        for (idx, line) in self.lines.range(start..end).enumerate() {
            if idx > 0 { out.push('\n'); }
            out.push_str(line);
        }
        out
    }

    pub fn live_tail(&self) -> (String, u64, bool) {
        let total = self.lines.len();
        let start = total.saturating_sub(LIVE_SCREEN_TAIL_LINES);
        (self.join_range(start, total), start as u64, start > 0)
    }

    pub fn read_before(&self, before: u64, limit: usize) -> (String, u64, u64, bool) {
        let count = if limit == 0 { DEFAULT_SCREEN_HISTORY_LIMIT } else { limit.clamp(MIN_SCREEN_HISTORY_LIMIT, MAX_SCREEN_HISTORY_LIMIT) };
        let end = (before as usize).min(self.lines.len());
        let start = end.saturating_sub(count);
        (self.join_range(start, end), start as u64, end as u64, start > 0)
    }

    pub fn clear(&mut self) { self.lines.clear(); self.last_snap_base = 0; }

    fn preview_tail(&self, max_lines: usize) -> String {
        let total = self.lines.len();
        self.join_range(total.saturating_sub(max_lines), total)
    }
}

fn notify_first(sig: &(Mutex<bool>, Condvar)) {
    let mut ready = sig.0.lock().unwrap();
    if !*ready { *ready = true; sig.1.notify_all(); }
}

pub struct AttachedBridge {
    pub id: String,
    pub pid: u32,
    pub shell: String,
    pub host_type: String,
    pub visible: bool,
    pub title: Mutex<String>,
    pub cols: Mutex<u16>,
    pub rows: Mutex<u16>,
    pub cursor_x: Mutex<u16>,
    pub cursor_y: Mutex<u16>,
    pub archive: Mutex<ScreenArchive>,
    pub alive: Arc<AtomicBool>,
    pub exit_code: Mutex<Option<u32>>,
    stdin: Mutex<Option<File>>,
    child: Mutex<Option<ChildHandle>>,
    pub subscribers: Arc<Mutex<Vec<(u64, Sender<WsServerMsg>)>>>,
}

impl AttachedBridge {
    pub fn spawn(
        exe_path: &Path, id: String, pid: u32, shell: String,
        host_type: String, visible: bool, initial_title: String,
    ) -> Result<Arc<Self>, String> {
        let (stdin_file, stdout_file, mut child) =
            crate::token_spawn::spawn_attach_worker(exe_path, pid)?;
        let stdin = Some(stdin_file);
        let mut reader = BufReader::new(stdout_file);
        let mut first_line = String::new();
        if let Err(e) = reader.read_line(&mut first_line) {
            child.kill();
            let _ = child.wait_exit_code_timeout(Duration::from_secs(1));
            return Err(format!("Attach worker closed early: {}", e));
        }
        let first_event: WorkerEvent = match serde_json::from_str(first_line.trim()) {
            Ok(ev) => ev,
            Err(_) => {
                child.kill();
                let _ = child.wait_exit_code_timeout(Duration::from_secs(1));
                return Err(format!("Invalid handshake from attach worker: {}", first_line.trim()));
            }
        };

        let (ready_title, init_cols, init_rows) = match first_event {
            WorkerEvent::Ready { title, cols, rows, .. } => {
                (if title.is_empty() { initial_title } else { title }, cols, rows)
            }
            WorkerEvent::Error { message } => {
                child.kill();
                let _ = child.wait_exit_code_timeout(Duration::from_secs(1));
                return Err(message);
            }
            _ => (initial_title, 120, 30),
        };

        let bridge = Arc::new(Self {
            id, pid, shell, host_type, visible,
            title: Mutex::new(ready_title), cols: Mutex::new(init_cols), rows: Mutex::new(init_rows),
            cursor_x: Mutex::new(0), cursor_y: Mutex::new(0),
            archive: Mutex::new(ScreenArchive::default()), alive: Arc::new(AtomicBool::new(true)),
            exit_code: Mutex::new(None), stdin: Mutex::new(stdin), child: Mutex::new(Some(child)),
            subscribers: Arc::new(Mutex::new(Vec::new())),
        });

        let first_screen = Arc::new((Mutex::new(false), Condvar::new()));
        let first_sig = first_screen.clone();
        let weak = Arc::downgrade(&bridge);
        thread::spawn(move || {
            for line_res in reader.lines() {
                let Ok(line) = line_res else { break };
                let Some(b) = weak.upgrade() else { break };
                let Ok(ev) = serde_json::from_str::<WorkerEvent>(line.trim()) else { continue };
                match ev {
                    WorkerEvent::Screen { text, title, cols, rows, cursor_x, cursor_y } => {
                        let cur_title = if !title.is_empty() {
                            let mut t = b.title.lock().unwrap();
                            *t = title;
                            t.clone()
                        } else {
                            b.title.lock().unwrap().clone()
                        };
                        *b.cols.lock().unwrap() = cols;
                        *b.rows.lock().unwrap() = rows;
                        *b.cursor_x.lock().unwrap() = cursor_x;
                        *b.cursor_y.lock().unwrap() = cursor_y;
                        let (tail_text, history_start_offset, has_more_history) = {
                            let mut arch = b.archive.lock().unwrap();
                            arch.push_screen(&text);
                            arch.live_tail()
                        };
                        notify_first(&first_sig);
                        let msg = WsServerMsg::Screen {
                            text: tail_text, title: cur_title, cols, rows,
                            cursor_x, cursor_y, history_start_offset, has_more_history,
                        };
                        b.subscribers.lock().unwrap().retain(|(_, tx)| tx.send(msg.clone()).is_ok());
                    }
                    WorkerEvent::Exited { code } => {
                        b.alive.store(false, Ordering::SeqCst);
                        *b.exit_code.lock().unwrap() = code;
                        notify_first(&first_sig);
                        b.subscribers.lock().unwrap().retain(|(_, tx)| tx.send(WsServerMsg::Exited { code }).is_ok());
                        break;
                    }
                    WorkerEvent::Error { message } => {
                        b.alive.store(false, Ordering::SeqCst);
                        notify_first(&first_sig);
                        b.subscribers.lock().unwrap().retain(|(_, tx)| {
                            tx.send(WsServerMsg::Error { message: message.clone() }).is_ok()
                        });
                        break;
                    }
                    WorkerEvent::Ready { .. } => {}
                }
            }
            notify_first(&first_sig);
            if let Some(b) = weak.upgrade() {
                b.alive.store(false, Ordering::SeqCst);
                let _ = b.stdin.lock().unwrap().take();
                let ch_opt = b.child.lock().unwrap().take();
                if let Some(mut ch) = ch_opt { ch.wait_or_kill(Duration::from_secs(2)); }
            }
        });

        let (lock, cvar) = &*first_screen;
        let deadline = Instant::now() + Duration::from_millis(400);
        let mut ready = lock.lock().unwrap();
        while !*ready {
            let Some(rem) = deadline.checked_duration_since(Instant::now()) else { break };
            let (guard, res) = cvar.wait_timeout(ready, rem).unwrap();
            ready = guard;
            if res.timed_out() { break; }
        }
        Ok(bridge)
    }

    pub fn send_cmd(&self, cmd: &WorkerCommand) -> Result<(), String> {
        let line = serde_json::to_string(cmd).map_err(|e| e.to_string())?;
        let mut guard = self.stdin.lock().unwrap();
        if let Some(stdin) = guard.as_mut() {
            writeln!(stdin, "{}", line).map_err(|e| format!("Worker write failed: {}", e))?;
            stdin.flush().map_err(|e| format!("Worker flush failed: {}", e))?;
            Ok(())
        } else {
            Err("Attach worker stdin closed".to_string())
        }
    }

    pub fn detach(&self) {
        let _ = self.send_cmd(&WorkerCommand::Detach);
        let _closed = self.stdin.lock().unwrap().take();
        let ch_opt = self.child.lock().unwrap().take();
        if let Some(mut ch) = ch_opt {
            ch.kill();
            let _ = ch.wait_exit_code_timeout(Duration::from_secs(1));
        }
        self.alive.store(false, Ordering::SeqCst);
    }

    pub fn kill_target(&self) {
        let _ = self.send_cmd(&WorkerCommand::Kill);
        let _closed = self.stdin.lock().unwrap().take();
        let ch_opt = self.child.lock().unwrap().take();
        if let Some(mut ch) = ch_opt {
            ch.wait_or_kill(Duration::from_secs(3));
        }
        self.alive.store(false, Ordering::SeqCst);
    }

    pub fn subscribe_snapshot(
        &self,
        sub_id: u64,
        tx: Sender<WsServerMsg>,
    ) -> (String, u64, bool, String, u16, u16, bool) {
        self.subscribers.lock().unwrap().push((sub_id, tx));
        let (data, history_start_offset, has_more_history) = {
            let arch = self.archive.lock().unwrap();
            arch.live_tail()
        };
        let title = self.title.lock().unwrap().clone();
        let cols = *self.cols.lock().unwrap();
        let rows = *self.rows.lock().unwrap();
        let alive = self.alive.load(Ordering::SeqCst);
        (data, history_start_offset, has_more_history, title, cols, rows, alive)
    }

    pub fn read_history_before(&self, before: u64, limit: usize) -> WsServerMsg {
        let (data, start_offset, end_offset, has_more) =
            self.archive.lock().unwrap().read_before(before, limit);
        WsServerMsg::HistoryChunk {
            data, start_offset, end_offset, has_more, mode: "screen".to_string(),
        }
    }

    pub fn clear_history(&self) {
        self.archive.lock().unwrap().clear();
    }

    pub fn preview_line(&self) -> String {
        let text = self.archive.lock().unwrap().preview_tail(40);
        strip_ansi_simple(&text)
            .lines().rev()
            .find(|l| !l.trim().is_empty())
            .map(|l| l.trim().chars().take(80).collect())
            .unwrap_or_default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_screen_archive_overlap_tail_and_pagination() {
        let mut arch = ScreenArchive::default();
        let batch1: Vec<String> = (0..400).map(|i| format!("line-{}", i)).collect();
        arch.push_screen(&batch1.join("\n"));
        let (tail1, off1, more1) = arch.live_tail();
        assert_eq!(off1, 50);
        assert!(more1 && tail1.starts_with("line-50\n") && tail1.ends_with("\nline-399"));
        let batch2: Vec<String> = (120..520).map(|i| format!("line-{}", i)).collect();
        arch.push_screen(&batch2.join("\n"));
        let (tail2, off2, more2) = arch.live_tail();
        assert_eq!(off2, 170);
        assert!(more2 && tail2.starts_with("line-170\n") && tail2.ends_with("\nline-519"));
        let (c1, s1, e1, hm1) = arch.read_before(off2, 10);
        assert_eq!((s1, e1, hm1), (120, 170, true));
        assert!(c1.starts_with("line-120\n") && c1.ends_with("\nline-169"));
        let (c2, s2, e2, hm2) = arch.read_before(s1, 150);
        assert_eq!((s2, e2, hm2), (0, 120, false));
        assert!(c2.starts_with("line-0\n") && c2.ends_with("\nline-119"));
        arch.clear();
        assert_eq!(arch.live_tail(), (String::new(), 0, false));
        assert_eq!(arch.read_before(100, 300), (String::new(), 0, 0, false));
    }

    #[test]
    fn test_screen_archive_inplace_edit_no_duplicate() {
        let mut arch = ScreenArchive::default();
        arch.push_screen("C:\\>echo hi\nhi\nC:\\>");
        arch.push_screen("C:\\>echo hi\nhi\nC:\\>dir");
        let (tail, off, more) = arch.live_tail();
        assert_eq!((off, more), (0, false));
        assert_eq!(tail, "C:\\>echo hi\nhi\nC:\\>dir");
    }

    #[test]
    fn test_screen_archive_tui_bottom_redraw_while_scrolling() {
        let make_frame = |start: usize, count: usize, foot: usize, ver: usize| -> String {
            let mut rows: Vec<String> = (start..start + count).map(|i| format!("c-{}", i)).collect();
            for j in 0..foot { rows.push(format!("tui-{}-v{}", j, ver)); }
            rows.join("\n")
        };
        let mut arch = ScreenArchive::default();
        arch.push_screen(&make_frame(0, 22, 8, 1));
        arch.push_screen(&make_frame(3, 22, 8, 2));
        arch.push_screen(&make_frame(7, 22, 8, 3));
        assert_eq!((arch.lines.len(), arch.lines[0].as_str(), arch.lines[28].as_str()), (37, "c-0", "c-28"));
        let mut arch12 = ScreenArchive::default();
        arch12.push_screen(&make_frame(0, 36, 12, 1));
        arch12.push_screen(&make_frame(4, 36, 12, 2));
        assert_eq!((arch12.lines.len(), arch12.lines[39].as_str()), (52, "c-39"));
    }

    #[test]
    fn test_screen_archive_shorter_redraw_never_truncates() {
        let mut arch = ScreenArchive::default();
        let initial: Vec<String> = (0..100).map(|i| format!("row-{}", i)).collect();
        arch.push_screen(&initial.join("\n"));
        arch.push_screen("row-0\nrow-1\nrow-2\nrow-3\nalt-4\nalt-5");
        assert!(arch.lines.len() >= 100);
        let (chunk, s, e, hm) = arch.read_before(100, 100);
        assert_eq!((s, e, hm), (0, 100, false));
        assert!(chunk.starts_with("row-0\n") && chunk.ends_with("\nrow-99"));
    }

    #[test]
    fn test_screen_archive_equal_height_top_redraw_and_footer_anchor() {
        let mut arch = ScreenArchive::default();
        let frame1 = "Search: \n> session A\n  session B\n  item 3\n  item 4\n  item 5\n---\nEnter select | Esc cancel";
        let frame2 = "Search: foo\n  session A\n> session B\n  item 3\n  item 4\n  item 5\n---\nEnter select | Esc cancel";
        arch.push_screen(frame1);
        arch.push_screen(frame2);
        assert_eq!(arch.lines.len(), 8);
        assert_eq!(arch.live_tail().0, frame2);

        let frame3 = "Search: bar\n> other 1\n  other 2\n  other 3\n  other 4\n  other 5\n---\nEnter select | Esc cancel";
        arch.push_screen(frame3);
        assert_eq!(arch.lines.len(), 8);
        assert_eq!(arch.live_tail().0, frame3);
    }

    #[test]
    fn test_concurrent_push_screen_subscribe_preview_no_deadlock() {
        let bridge = Arc::new(AttachedBridge {
            id: "ext-test".into(), pid: 1, shell: "cmd".into(), host_type: "conhost".into(),
            visible: true, title: Mutex::new("init".into()), cols: Mutex::new(120),
            rows: Mutex::new(30), cursor_x: Mutex::new(0), cursor_y: Mutex::new(0),
            archive: Mutex::new(ScreenArchive::default()), alive: Arc::new(AtomicBool::new(true)),
            exit_code: Mutex::new(None), stdin: Mutex::new(None), child: Mutex::new(None),
            subscribers: Arc::new(Mutex::new(Vec::new())),
        });
        let (done_tx, done_rx) = std::sync::mpsc::channel();
        let mut handles = Vec::new();
        for t in 0..2 {
            let b = bridge.clone();
            handles.push(thread::spawn(move || {
                for i in 0..400 {
                    *b.title.lock().unwrap() = format!("title-{}-{}", t, i);
                    *b.cols.lock().unwrap() = 120;
                    *b.rows.lock().unwrap() = 30;
                    let (text, off, more) = { let mut arch = b.archive.lock().unwrap(); arch.push_screen(&format!("row-{}-{}\nprompt>", t, i)); arch.live_tail() };
                    let title = b.title.lock().unwrap().clone();
                    let msg = WsServerMsg::Screen { text, title, cols: 120, rows: 30, cursor_x: 0, cursor_y: 1, history_start_offset: off, has_more_history: more };
                    b.subscribers.lock().unwrap().retain(|(_, tx)| tx.send(msg.clone()).is_ok());
                }
            }));
        }
        for t in 0..2 {
            let b = bridge.clone();
            handles.push(thread::spawn(move || {
                for i in 0..400u64 {
                    let sub_id = (t * 1000) + i;
                    let (tx, rx) = std::sync::mpsc::channel();
                    let _ = b.subscribe_snapshot(sub_id, tx);
                    while rx.try_recv().is_ok() {}
                    b.subscribers.lock().unwrap().retain(|(id, _)| *id != sub_id);
                }
            }));
        }
        for _ in 0..2 {
            let b = bridge.clone();
            handles.push(thread::spawn(move || {
                for _ in 0..400 {
                    let (_t, _e, _c, _r, _p) = (b.title.lock().unwrap().clone(), *b.exit_code.lock().unwrap(), *b.cols.lock().unwrap(), *b.rows.lock().unwrap(), b.preview_line());
                }
            }));
        }
        thread::spawn(move || { for h in handles { let _ = h.join(); } let _ = done_tx.send(()); });
        assert!(done_rx.recv_timeout(Duration::from_secs(10)).is_ok(), "deadlock in bridge locks");
    }
}
