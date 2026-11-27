use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SessionInfo {
    pub id: String,
    pub kind: String, // "pty" | "attached" | "external"
    pub title: String,
    pub shell: String,
    pub pid: u32,
    pub host_type: String, // "conpty" | "conhost" | "windows_terminal" | "window"
    pub visible: bool,
    pub alive: bool,
    pub attached: bool,
    pub exit_code: Option<u32>,
    pub cols: u16,
    pub rows: u16,
    pub preview: String,
    pub processes: Vec<String>,
    pub is_self: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProbedConsole {
    pub pid: u32,
    pub root_pid: u32,
    pub title: String,
    pub shell: String,
    pub host_type: String, // "conhost" | "windows_terminal"
    pub visible: bool,
    pub cols: u16,
    pub rows: u16,
    pub preview: String,
    pub processes: Vec<String>,
    pub all_pids: Vec<u32>,
    pub is_self: bool,
}

#[derive(Debug, Clone, Deserialize)]
pub struct CreateSessionReq {
    #[serde(default = "default_shell")]
    pub shell: String,
    #[serde(default = "default_mode")]
    pub mode: String, // "pty" | "window"
    #[serde(default)]
    pub cwd: Option<String>,
    #[serde(default = "default_cols")]
    pub cols: u16,
    #[serde(default = "default_rows")]
    pub rows: u16,
}

fn default_shell() -> String {
    "cmd".to_string()
}

fn default_mode() -> String {
    "pty".to_string()
}

fn default_cols() -> u16 {
    100
}

fn default_rows() -> u16 {
    32
}

#[derive(Debug, Clone, Deserialize)]
pub struct SignalReq {
    pub signal: String, // "ctrl_c" | "ctrl_break"
}

#[derive(Debug, Clone, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum WsClientMsg {
    Input { data: String },
    Key {
        key: String,
        #[serde(default)]
        ctrl: bool,
        #[serde(default)]
        alt: bool,
        #[serde(default)]
        shift: bool,
        #[serde(default)]
        win: bool,
    },
    Resize { cols: u16, rows: u16 },
    Signal { signal: String },
    Focus,
    Clear,
    History {
        before: u64,
        #[serde(default = "default_history_limit")]
        limit: usize,
    },
    Ping,
}

fn default_history_limit() -> usize {
    0
}

#[derive(Debug, Clone, Serialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum WsServerMsg {
    /// Incremental PTY stream chunk (ConPTY sessions)
    Output { data: String },
    /// Full ANSI-colored screen snapshot (Attached external Windows consoles)
    Screen {
        text: String,
        title: String,
        cols: u16,
        rows: u16,
        cursor_x: u16,
        cursor_y: u16,
        history_start_offset: u64,
        has_more_history: bool,
    },
    /// Initial history replay for PTY and attached console sessions
    Snapshot {
        data: String,
        mode: String, // "stream" | "screen"
        title: String,
        cols: u16,
        rows: u16,
        alive: bool,
        history_start_offset: u64,
        has_more_history: bool,
    },
    /// Paginated older scrollback chunk for infinite scroll-up
    HistoryChunk {
        data: String,
        start_offset: u64,
        end_offset: u64,
        has_more: bool,
        mode: String,
    },
    Exited { code: Option<u32> },
    Error { message: String },
    Pong,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "cmd", rename_all = "snake_case")]
pub enum WorkerCommand {
    Input { data: String },
    Key {
        key: String,
        ctrl: bool,
        alt: bool,
        shift: bool,
    },
    Signal { signal: String },
    Focus,
    Kill,
    Detach,
    Refresh,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "event", rename_all = "snake_case")]
pub enum WorkerEvent {
    Ready {
        pid: u32,
        title: String,
        cols: u16,
        rows: u16,
    },
    Screen {
        text: String,
        title: String,
        cols: u16,
        rows: u16,
        cursor_x: u16,
        cursor_y: u16,
    },
    Exited {
        code: Option<u32>,
    },
    Error {
        message: String,
    },
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_history_ws_protocol_json_contract() {
        let msg: WsClientMsg = serde_json::from_str(r#"{"type":"history","before":4096}"#).unwrap();
        match msg {
            WsClientMsg::History { before, limit } => {
                assert_eq!(before, 4096);
                assert_eq!(limit, 0);
            }
            _ => panic!("expected History variant"),
        }
        let msg2: WsClientMsg =
            serde_json::from_str(r#"{"type":"history","before":120,"limit":300}"#).unwrap();
        match msg2 {
            WsClientMsg::History { before, limit } => {
                assert_eq!(before, 120);
                assert_eq!(limit, 300);
            }
            _ => panic!("expected History variant"),
        }
        let snap = serde_json::to_value(&WsServerMsg::Snapshot {
            data: "abc".into(),
            mode: "stream".into(),
            title: "cmd".into(),
            cols: 100,
            rows: 32,
            alive: true,
            history_start_offset: 64,
            has_more_history: true,
        })
        .unwrap();
        assert_eq!(snap["type"], "snapshot");
        assert_eq!(snap["history_start_offset"], 64);
        assert_eq!(snap["has_more_history"], true);

        let scr = serde_json::to_value(&WsServerMsg::Screen {
            text: "hi".into(),
            title: "ps".into(),
            cols: 80,
            rows: 24,
            cursor_x: 2,
            cursor_y: 0,
            history_start_offset: 10,
            has_more_history: true,
        })
        .unwrap();
        assert_eq!(scr["type"], "screen");
        assert_eq!(scr["history_start_offset"], 10);
        assert_eq!(scr["has_more_history"], true);

        let chunk = serde_json::to_value(&WsServerMsg::HistoryChunk {
            data: "older".into(),
            start_offset: 0,
            end_offset: 64,
            has_more: false,
            mode: "stream".into(),
        })
        .unwrap();
        assert_eq!(chunk["type"], "history_chunk");
        assert_eq!(chunk["start_offset"], 0);
        assert_eq!(chunk["end_offset"], 64);
        assert_eq!(chunk["has_more"], false);
        assert_eq!(chunk["mode"], "stream");
    }
}
