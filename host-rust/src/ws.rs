use base64::Engine;
use sha1::{Digest, Sha1};
use std::collections::HashMap;
use std::io::{self, Read, Write};
use std::net::TcpStream;

const WS_GUID: &str = "258EAFA5-E914-47DA-95CA-C5AB0DC85B11";
const MAX_HTTP_HEADER_BYTES: usize = 16 * 1024;
const MAX_HTTP_BODY_BYTES: usize = 2 * 1024 * 1024;
const MAX_WS_FRAME_BYTES: usize = 16 * 1024 * 1024;

pub struct HttpRequest {
    pub method: String,
    pub path: String,
    pub query: HashMap<String, String>,
    pub headers: HashMap<String, String>,
    pub body: Vec<u8>,
}

pub struct PendingHttpBody {
    pub content_length: u64,
    pub initial: Vec<u8>,
    pub chunked: bool,
}

impl HttpRequest {
    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers.get(&name.to_ascii_lowercase()).map(String::as_str)
    }

    pub fn is_websocket_upgrade(&self) -> bool {
        self.header("upgrade")
            .map(|v| v.eq_ignore_ascii_case("websocket"))
            .unwrap_or(false)
            && self.header("sec-websocket-key").is_some()
    }
}

pub fn read_http_headers(stream: &mut TcpStream) -> io::Result<(HttpRequest, PendingHttpBody)> {
    let mut raw = Vec::with_capacity(1024);
    let mut buf = [0u8; 1024];
    let header_end;

    loop {
        let n = stream.read(&mut buf)?;
        if n == 0 {
            return Err(io::Error::new(
                io::ErrorKind::UnexpectedEof,
                "EOF reading HTTP request",
            ));
        }
        raw.extend_from_slice(&buf[..n]);
        if let Some(pos) = find_double_crlf(&raw) {
            header_end = pos + 4;
            break;
        }
        if raw.len() > MAX_HTTP_HEADER_BYTES {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "HTTP headers too large",
            ));
        }
    }

    let head_str = String::from_utf8_lossy(&raw[..header_end - 4]);
    let mut lines = head_str.split("\r\n");
    let request_line = lines
        .next()
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidData, "Missing request line"))?;
    let mut parts = request_line.split_whitespace();
    let method = parts.next().unwrap_or("GET").to_string();
    let target = parts.next().unwrap_or("/");

    let (path, query) = parse_target(target);

    let mut headers = HashMap::new();
    for line in lines {
        if let Some((k, v)) = line.split_once(':') {
            let key = k.trim().to_ascii_lowercase();
            let val = v.trim().to_string();
            if key == "content-length" {
                if let Some(prev) = headers.get(&key) {
                    if prev != &val {
                        return Err(io::Error::new(
                            io::ErrorKind::InvalidData,
                            "Conflicting Content-Length headers",
                        ));
                    }
                }
            }
            headers.insert(key, val);
        }
    }

    let chunked = headers
        .get("transfer-encoding")
        .map(|v| {
            v.split(',')
                .any(|part| part.trim().eq_ignore_ascii_case("chunked"))
        })
        .unwrap_or(false);

    let content_length: u64 = if chunked {
        0
    } else {
        match headers.get("content-length") {
            Some(v) => v
                .trim()
                .parse::<u64>()
                .map_err(|_| io::Error::new(io::ErrorKind::InvalidData, "Invalid Content-Length"))?,
            None => 0,
        }
    };

    let initial = if chunked {
        raw[header_end..].to_vec()
    } else if content_length == 0 {
        Vec::new()
    } else {
        let avail = (raw.len().saturating_sub(header_end) as u64).min(content_length) as usize;
        raw[header_end..header_end + avail].to_vec()
    };

    let req = HttpRequest {
        method,
        path,
        query,
        headers,
        body: Vec::new(),
    };
    let pending = PendingHttpBody {
        content_length,
        initial,
        chunked,
    };
    Ok((req, pending))
}

fn invalid_data(msg: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, msg)
}

struct PrefixStream<'a> {
    prefix: Vec<u8>,
    pos: usize,
    stream: &'a mut TcpStream,
}

impl<'a> PrefixStream<'a> {
    fn new(prefix: Vec<u8>, stream: &'a mut TcpStream) -> Self {
        Self { prefix, pos: 0, stream }
    }

    fn read_byte(&mut self) -> io::Result<u8> {
        if self.pos < self.prefix.len() {
            let b = self.prefix[self.pos];
            self.pos += 1;
            return Ok(b);
        }
        let mut b = [0u8; 1];
        self.stream.read_exact(&mut b)?;
        Ok(b[0])
    }

    fn read_line_crlf(&mut self, max_len: usize) -> io::Result<String> {
        let mut line = Vec::with_capacity(32);
        loop {
            let b = self.read_byte()?;
            if b == b'\n' {
                if line.last() == Some(&b'\r') { line.pop(); }
                return String::from_utf8(line).map_err(|_| invalid_data("Non-UTF8 chunk header"));
            }
            if line.len() >= max_len { return Err(invalid_data("Chunk line too long")); }
            line.push(b);
        }
    }

    fn copy_exact(&mut self, mut rem: u64, buf: &mut [u8], out: &mut dyn Write) -> io::Result<()> {
        if self.pos < self.prefix.len() && rem > 0 {
            let take = ((self.prefix.len() - self.pos) as u64).min(rem) as usize;
            out.write_all(&self.prefix[self.pos..self.pos + take])?;
            self.pos += take;
            rem -= take as u64;
        }
        while rem > 0 {
            let to_read = (rem as usize).min(buf.len());
            let n = self.stream.read(&mut buf[..to_read])?;
            if n == 0 { return Err(io::Error::new(io::ErrorKind::UnexpectedEof, "EOF reading HTTP body")); }
            out.write_all(&buf[..n])?;
            rem -= n as u64;
        }
        Ok(())
    }
}

pub fn stream_http_body(
    stream: &mut TcpStream,
    pending: PendingHttpBody,
    out: &mut dyn Write,
    max_bytes: Option<u64>,
) -> io::Result<u64> {
    let (chunked, content_length) = (pending.chunked, pending.content_length);
    let mut reader = PrefixStream::new(pending.initial, stream);
    let mut buf = vec![0u8; 65536];
    if !chunked {
        if max_bytes.map(|lim| content_length > lim).unwrap_or(false) {
            return Err(invalid_data("HTTP body too large"));
        }
        if content_length > 0 {
            reader.copy_exact(content_length, &mut buf, out)?;
        }
        return Ok(content_length);
    }

    let mut total: u64 = 0;
    loop {
        let line = reader.read_line_crlf(256)?;
        let hex_part = line.split(';').next().unwrap_or("").trim();
        if hex_part.is_empty() { return Err(invalid_data("Empty chunk size")); }
        let chunk_len = u64::from_str_radix(hex_part, 16).map_err(|_| invalid_data("Invalid chunk size"))?;
        if chunk_len == 0 {
            for _ in 0..64 {
                if reader.read_line_crlf(1024)?.is_empty() { return Ok(total); }
            }
            return Err(invalid_data("Too many chunk trailers"));
        }
        if let Some(limit) = max_bytes {
            let next = total.checked_add(chunk_len).ok_or_else(|| invalid_data("Chunk size overflow"))?;
            if next > limit { return Err(invalid_data("HTTP body too large")); }
        }
        reader.copy_exact(chunk_len, &mut buf, out)?;
        total = total.saturating_add(chunk_len);
        if reader.read_byte()? != b'\r' || reader.read_byte()? != b'\n' {
            return Err(invalid_data("Missing CRLF after chunk"));
        }
    }
}

pub fn read_http_body(
    stream: &mut TcpStream,
    req: &mut HttpRequest,
    pending: PendingHttpBody,
) -> io::Result<()> {
    if !pending.chunked && pending.content_length == 0 {
        return Ok(());
    }
    if !pending.chunked && pending.content_length > MAX_HTTP_BODY_BYTES as u64 {
        return Err(invalid_data("HTTP body too large"));
    }
    let cap = if pending.chunked { 4096 } else { (pending.content_length as usize).min(MAX_HTTP_BODY_BYTES) };
    let mut body = Vec::with_capacity(cap);
    stream_http_body(stream, pending, &mut body, Some(MAX_HTTP_BODY_BYTES as u64))?;
    req.body = body;
    Ok(())
}

pub fn finish_http_stream(stream: &mut TcpStream) {
    let _ = stream.flush();
    // RFC 7230 graceful half-close: send FIN, then wait briefly for client's FIN so
    // Winsock never emits a TCP RST that truncates the final byte over Tailscale/NAT.
    let _ = stream.shutdown(std::net::Shutdown::Write);
    let _ = stream.set_read_timeout(Some(std::time::Duration::from_millis(1500)));
    let mut drain = [0u8; 64];
    while let Ok(n) = stream.read(&mut drain) {
        if n == 0 {
            break;
        }
    }
}

pub fn write_json_response(stream: &mut TcpStream, status: u16, reason: &str, json: &str) {
    let resp = format!(
        "HTTP/1.1 {} {}\r\nContent-Type: application/json; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
        status,
        reason,
        json.len(),
        json
    );
    let _ = stream.write_all(resp.as_bytes());
    finish_http_stream(stream);
}

pub fn complete_ws_handshake(stream: &mut TcpStream, ws_key: &str) -> io::Result<()> {
    let mut hasher = Sha1::new();
    hasher.update(ws_key.trim().as_bytes());
    hasher.update(WS_GUID.as_bytes());
    let digest = hasher.finalize();
    let accept = base64::engine::general_purpose::STANDARD.encode(digest);

    let resp = format!(
        "HTTP/1.1 101 Switching Protocols\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Accept: {}\r\n\r\n",
        accept
    );
    stream.write_all(resp.as_bytes())?;
    stream.flush()
}

#[derive(Debug)]
pub enum WsFrame {
    Text(String),
    Binary(Vec<u8>),
    Ping(Vec<u8>),
    Pong,
    Close,
}

#[derive(Default)]
pub struct WsFragState {
    assembled: Vec<u8>,
    message_opcode: Option<u8>,
}

pub fn read_ws_frame(stream: &mut TcpStream, frag: &mut WsFragState) -> io::Result<WsFrame> {
    loop {
        let mut header = [0u8; 2];
        stream.read_exact(&mut header)?;

        let fin = (header[0] & 0x80) != 0;
        let opcode = header[0] & 0x0F;
        let masked = (header[1] & 0x80) != 0;
        let mut payload_len = (header[1] & 0x7F) as u64;

        if payload_len == 126 {
            let mut ext = [0u8; 2];
            stream.read_exact(&mut ext)?;
            payload_len = u16::from_be_bytes(ext) as u64;
        } else if payload_len == 127 {
            let mut ext = [0u8; 8];
            stream.read_exact(&mut ext)?;
            payload_len = u64::from_be_bytes(ext);
        }

        if payload_len > MAX_WS_FRAME_BYTES as u64 {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "WebSocket frame too large",
            ));
        }

        let mask_key = if masked {
            let mut k = [0u8; 4];
            stream.read_exact(&mut k)?;
            Some(k)
        } else {
            None
        };

        let mut payload = vec![0u8; payload_len as usize];
        stream.read_exact(&mut payload)?;

        if let Some(k) = mask_key {
            for (i, b) in payload.iter_mut().enumerate() {
                *b ^= k[i & 3];
            }
        }

        match opcode {
            0x8 => return Ok(WsFrame::Close),
            0x9 => return Ok(WsFrame::Ping(payload)),
            0xA => return Ok(WsFrame::Pong),
            0x1 | 0x2 => {
                if frag.message_opcode.is_some() {
                    return Err(io::Error::new(
                        io::ErrorKind::InvalidData,
                        "Interleaved WebSocket data frame",
                    ));
                }
                frag.message_opcode = Some(opcode);
                frag.assembled.clear();
                frag.assembled.extend_from_slice(&payload);
                if fin {
                    let is_bin = frag.message_opcode == Some(0x2);
                    frag.message_opcode = None;
                    if is_bin {
                        return Ok(WsFrame::Binary(std::mem::take(&mut frag.assembled)));
                    }
                    let txt = String::from_utf8_lossy(&frag.assembled).into_owned();
                    frag.assembled.clear();
                    return Ok(WsFrame::Text(txt));
                }
            }
            0x0 => {
                if frag.message_opcode.is_none() {
                    return Err(io::Error::new(
                        io::ErrorKind::InvalidData,
                        "Unexpected WebSocket continuation frame",
                    ));
                }
                if (frag.assembled.len() as u64) + payload_len > MAX_WS_FRAME_BYTES as u64 {
                    return Err(io::Error::new(
                        io::ErrorKind::InvalidData,
                        "Fragmented WebSocket message too large",
                    ));
                }
                frag.assembled.extend_from_slice(&payload);
                if fin {
                    let is_bin = frag.message_opcode == Some(0x2);
                    frag.message_opcode = None;
                    if is_bin {
                        return Ok(WsFrame::Binary(std::mem::take(&mut frag.assembled)));
                    }
                    let txt = String::from_utf8_lossy(&frag.assembled).into_owned();
                    frag.assembled.clear();
                    return Ok(WsFrame::Text(txt));
                }
            }
            _ => {}
        }
    }
}

pub fn write_ws_text(stream: &mut TcpStream, text: &str) -> io::Result<()> {
    write_ws_raw(stream, 0x1, text.as_bytes())
}

pub fn write_ws_binary(stream: &mut TcpStream, data: &[u8]) -> io::Result<()> {
    write_ws_raw(stream, 0x2, data)
}

pub fn write_ws_pong(stream: &mut TcpStream, payload: &[u8]) -> io::Result<()> {
    write_ws_raw(stream, 0xA, payload)
}

pub fn write_ws_close(stream: &mut TcpStream) -> io::Result<()> {
    write_ws_raw(stream, 0x8, &[])
}

fn write_ws_raw(stream: &mut TcpStream, opcode: u8, payload: &[u8]) -> io::Result<()> {
    let mut header = Vec::with_capacity(10);
    header.push(0x80 | (opcode & 0x0F));
    let len = payload.len();
    if len <= 125 {
        header.push(len as u8);
    } else if len <= 65535 {
        header.push(126);
        header.extend_from_slice(&(len as u16).to_be_bytes());
    } else {
        header.push(127);
        header.extend_from_slice(&(len as u64).to_be_bytes());
    }
    stream.write_all(&header)?;
    stream.write_all(payload)?;
    stream.flush()
}

fn find_double_crlf(data: &[u8]) -> Option<usize> {
    data.windows(4).position(|w| w == b"\r\n\r\n")
}

fn parse_target(target: &str) -> (String, HashMap<String, String>) {
    let mut query = HashMap::new();
    let (path, qs) = match target.split_once('?') {
        Some((p, q)) => (p, Some(q)),
        None => (target, None),
    };
    if let Some(q) = qs {
        for pair in q.split('&') {
            if let Some((k, v)) = pair.split_once('=') {
                query.insert(percent_decode(k), percent_decode(v));
            } else if !pair.is_empty() {
                query.insert(percent_decode(pair), String::new());
            }
        }
    }
    (path.to_string(), query)
}

fn percent_decode(s: &str) -> String {
    let mut out = Vec::with_capacity(s.len());
    let bytes = s.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            if let (Some(hi), Some(lo)) = (hex_val(bytes[i + 1]), hex_val(bytes[i + 2])) {
                out.push((hi << 4) | lo);
                i += 3;
                continue;
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn hex_val(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}
