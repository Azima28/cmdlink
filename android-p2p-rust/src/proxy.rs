use std::time::Duration;

use iroh::endpoint::{Connection, RecvStream, SendStream};
use tokio::io::{copy_bidirectional_with_sizes, join, AsyncWriteExt};
use tokio::net::TcpStream;
use tokio::sync::watch;
use tokio::time::{timeout, timeout_at, Instant};

const AUTH_REPLY_TIMEOUT: Duration = Duration::from_secs(3);
const PING_REPLY_TIMEOUT: Duration = Duration::from_millis(1800);
const HANDSHAKE_LINE_LIMIT: usize = 1024;
const PROXY_COPY_BUF_SIZE: usize = 64 * 1024;

pub enum AuthStreamError {
    Transport(String),
    Rejected(String),
}

pub fn abort_bi(send: &mut SendStream, recv: &mut RecvStream) {
    let _ = send.reset(0u32.into());
    let _ = recv.stop(0u32.into());
}

pub async fn write_cmd(
    send: &mut SendStream,
    recv: &mut RecvStream,
    cmd: &[u8],
    label: &str,
) -> Result<(), String> {
    if let Err(e) = send.write_all(cmd).await {
        abort_bi(send, recv);
        return Err(format!("Failed to send {label}: {e}"));
    }
    if let Err(e) = send.flush().await {
        abort_bi(send, recv);
        return Err(format!("Failed to flush {label}: {e}"));
    }
    Ok(())
}

pub async fn read_line_limited(recv: &mut RecvStream, max_len: usize) -> Result<String, String> {
    let mut buf = Vec::with_capacity(64);
    let mut byte = [0u8; 1];
    loop {
        match recv.read(&mut byte).await {
            Ok(Some(1)) => {
                buf.push(byte[0]);
                if byte[0] == b'\n' {
                    break;
                }
                if buf.len() >= max_len {
                    return Err("Peer response line exceeded limit".to_string());
                }
            }
            Ok(Some(_)) => continue,
            Ok(None) if buf.is_empty() => {
                return Err("Peer closed stream before responding".to_string());
            }
            Ok(None) => break,
            Err(e) => return Err(format!("Stream read error: {e}")),
        }
    }
    Ok(String::from_utf8_lossy(&buf).trim().to_string())
}

pub async fn try_open_auth_once(
    conn: &Connection,
    pin: &str,
) -> Result<(SendStream, RecvStream), AuthStreamError> {
    let deadline = Instant::now() + AUTH_REPLY_TIMEOUT;
    let (mut send, mut recv) = timeout_at(deadline, conn.open_bi())
        .await
        .map_err(|_| AuthStreamError::Transport("Timed out opening stream".to_string()))?
        .map_err(|e| AuthStreamError::Transport(format!("Failed to open stream: {e}")))?;
    let auth_cmd = format!("AUTH {pin}\n");
    timeout_at(deadline, write_cmd(&mut send, &mut recv, auth_cmd.as_bytes(), "AUTH header"))
        .await
        .map_err(|_| {
            abort_bi(&mut send, &mut recv);
            AuthStreamError::Transport("Timed out sending AUTH header".to_string())
        })?
        .map_err(AuthStreamError::Transport)?;

    let reply = timeout_at(deadline, read_line_limited(&mut recv, HANDSHAKE_LINE_LIMIT))
        .await
        .unwrap_or_else(|_| Err("Timed out waiting for peer AUTH reply".to_string()))
        .map_err(|e| {
            abort_bi(&mut send, &mut recv);
            AuthStreamError::Transport(e)
        })?;

    if reply == "OK" {
        Ok((send, recv))
    } else {
        abort_bi(&mut send, &mut recv);
        Err(AuthStreamError::Rejected(format!(
            "Tunnel authentication failed (PIN rejected): {reply}"
        )))
    }
}

pub async fn try_ping_once(conn: &Connection) -> Result<(), String> {
    let (mut send, mut recv) = conn
        .open_bi()
        .await
        .map_err(|e| format!("Failed to open probe stream: {e}"))?;
    write_cmd(&mut send, &mut recv, b"PING\n", "PING").await?;

    let reply = timeout(PING_REPLY_TIMEOUT, read_line_limited(&mut recv, 256))
        .await
        .unwrap_or_else(|_| Err("Timed out waiting for peer PONG reply".to_string()))
        .inspect_err(|_| abort_bi(&mut send, &mut recv))?;

    let _ = send.finish();
    if reply == "PONG" {
        Ok(())
    } else {
        Err(format!("Unexpected probe reply: {reply}"))
    }
}

pub async fn wait_shutdown(rx: &mut watch::Receiver<bool>) {
    while !*rx.borrow() {
        if rx.changed().await.is_err() {
            return;
        }
    }
}

pub async fn bridge_tcp_to_quic(
    mut tcp: TcpStream,
    send: SendStream,
    recv: RecvStream,
    mut shutdown_rx: watch::Receiver<bool>,
) {
    let mut quic_stream = join(recv, send);
    let bridge_res = tokio::select! {
        _ = wait_shutdown(&mut shutdown_rx) => {
            Err(std::io::Error::new(
                std::io::ErrorKind::ConnectionAborted,
                "tunnel stopped",
            ))
        }
        // Intentionally unbounded: never time out active multi-GB uploads/downloads or long-lived streams.
        res = copy_bidirectional_with_sizes(
            &mut quic_stream,
            &mut tcp,
            PROXY_COPY_BUF_SIZE,
            PROXY_COPY_BUF_SIZE,
        ) => res,
    };

    let (mut recv, mut send) = quic_stream.into_inner();
    if bridge_res.is_ok() {
        let _ = send.finish();
    } else {
        abort_bi(&mut send, &mut recv);
    }
}
