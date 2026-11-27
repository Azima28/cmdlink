use std::collections::VecDeque;
use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::path::PathBuf;

pub const HOT_TAIL_BYTES: usize = 2 * 1024 * 1024;
pub const MAX_TOTAL_HISTORY_BYTES: u64 = 128 * 1024 * 1024;
const ROTATE_KEEP_BYTES: u64 = 64 * 1024 * 1024;

pub struct ScrollbackStore {
    hot_tail: VecDeque<u8>,
    file: Option<File>,
    file_path: PathBuf,
    base_offset: u64,
    total_bytes: u64,
}

fn trailing_incomplete_utf8_idx(slice: &[u8]) -> Option<usize> {
    let n = slice.len();
    for k in 1..=n.min(4) {
        let idx = n - k;
        let b = slice[idx];
        if (b & 0xC0) == 0x80 { continue; }
        let need = match b {
            0x00..=0x7F => 1,
            0xC0..=0xDF => 2,
            0xE0..=0xEF => 3,
            0xF0..=0xF7 => 4,
            _ => 1,
        };
        return if k < need { Some(idx) } else { None };
    }
    None
}

impl ScrollbackStore {
    pub fn new(session_id: &str) -> Self {
        let safe: String = session_id.chars()
            .map(|c| if c.is_ascii_alphanumeric() || c == '-' || c == '_' { c } else { '_' }).collect();
        let file_path = std::env::temp_dir().join(format!("cmdlink_pty_{}_{}.hist", std::process::id(), safe));
        let file = OpenOptions::new().create(true).read(true).write(true).truncate(true).open(&file_path).ok();
        Self { hot_tail: VecDeque::with_capacity(64 * 1024), file, file_path, base_offset: 0, total_bytes: 0 }
    }

    #[cfg(test)]
    pub fn base_offset(&self) -> u64 { self.base_offset }
    #[cfg(test)]
    pub fn total_bytes(&self) -> u64 { self.total_bytes }

    pub fn append(&mut self, bytes: &[u8]) {
        if bytes.is_empty() { return; }
        if bytes.len() >= HOT_TAIL_BYTES {
            self.hot_tail.clear();
            self.hot_tail.extend(&bytes[bytes.len() - HOT_TAIL_BYTES..]);
        } else {
            let excess = (self.hot_tail.len() + bytes.len()).saturating_sub(HOT_TAIL_BYTES);
            if excess > 0 { self.hot_tail.drain(..excess); }
            self.hot_tail.extend(bytes);
        }
        self.total_bytes += bytes.len() as u64;
        if !self.file.as_mut().map(|f| f.write_all(bytes).is_ok()).unwrap_or(false) {
            self.file = None;
            self.base_offset = self.total_bytes.saturating_sub(self.hot_tail.len() as u64);
            return;
        }
        if self.total_bytes - self.base_offset > MAX_TOTAL_HISTORY_BYTES { self.rotate_keep(ROTATE_KEEP_BYTES); }
    }

    fn rotate_keep(&mut self, keep_bytes: u64) {
        let stored = self.total_bytes - self.base_offset;
        if stored <= keep_bytes { return; }
        let Some(mut f) = self.file.take() else { return };
        let mut drop_bytes = stored - keep_bytes;
        let mut probe = vec![0u8; (stored - drop_bytes).min(8192) as usize];
        if !probe.is_empty() && f.seek(SeekFrom::Start(drop_bytes)).is_ok() {
            if let Ok(n) = f.read(&mut probe) {
                let p = &probe[..n];
                if let Some(nl) = p.iter().position(|&b| b == b'\n') {
                    if (nl + 1) < n || drop_bytes + (nl as u64) + 1 < stored { drop_bytes += (nl as u64) + 1; }
                } else {
                    let mut adj = 0usize;
                    while adj < n.min(3) && (p[adj] & 0xC0) == 0x80 { adj += 1; }
                    drop_bytes += adj as u64;
                }
            }
        }
        let keep = stored.saturating_sub(drop_bytes);
        let rot_path = self.file_path.with_extension("hist.rot");
        let ok = (|| -> io::Result<()> {
            f.seek(SeekFrom::Start(drop_bytes))?;
            let mut rot = OpenOptions::new().create(true).write(true).truncate(true).open(&rot_path)?;
            io::copy(&mut io::Read::take(&mut f, keep), &mut rot)?;
            rot.flush()
        })();
        drop(f);
        if ok.is_ok() && fs::rename(&rot_path, &self.file_path).is_ok() {
            self.base_offset += drop_bytes;
            if let Ok(mut nf) = OpenOptions::new().read(true).write(true).open(&self.file_path) {
                let _ = nf.seek(SeekFrom::End(0));
                self.file = Some(nf);
            } else {
                self.file = None;
                self.base_offset = self.total_bytes.saturating_sub(self.hot_tail.len() as u64);
            }
        } else {
            let _ = fs::remove_file(&rot_path);
            self.file = None;
            self.base_offset = self.total_bytes.saturating_sub(self.hot_tail.len() as u64);
        }
    }

    fn read_range(&self, start: u64, end: u64) -> Vec<u8> {
        let (start, end) = (start.max(self.base_offset), end.min(self.total_bytes));
        if start >= end { return Vec::new(); }
        let len = (end - start) as usize;
        let hot_start = self.total_bytes.saturating_sub(self.hot_tail.len() as u64);
        if start >= hot_start {
            let rel_s = (start - hot_start) as usize;
            return self.hot_tail.range(rel_s..rel_s + len).copied().collect();
        }
        let mut out = vec![0u8; len];
        if let Ok(mut rf) = File::open(&self.file_path) {
            if rf.seek(SeekFrom::Start(start - self.base_offset)).is_ok() && rf.read_exact(&mut out).is_ok() {
                return out;
            }
        }
        Vec::new()
    }

    pub fn tail_snapshot(&self, max_bytes: usize) -> (String, u64, bool) {
        if self.total_bytes <= self.base_offset || max_bytes == 0 {
            return (String::new(), self.total_bytes, false);
        }
        let (data, start, _end, has_more) = self.read_before(self.total_bytes, max_bytes);
        (data, start, has_more)
    }

    pub fn read_before(&self, before: u64, max_bytes: usize) -> (String, u64, u64, bool) {
        let end = before.min(self.total_bytes);
        if end <= self.base_offset || max_bytes == 0 {
            return (String::new(), self.base_offset, self.base_offset, false);
        }
        let raw_start = end - (max_bytes as u64).min(end - self.base_offset);
        let has_prev = raw_start > self.base_offset;
        let buf = self.read_range(if has_prev { raw_start - 1 } else { raw_start }, end);
        if buf.is_empty() || (has_prev && buf.len() < 2) {
            return (String::new(), self.base_offset, self.base_offset, false);
        }
        let (prev_is_nl, raw_slice) = if has_prev { (buf[0] == b'\n', &buf[1..]) } else { (true, &buf[..]) };
        let mut skip = if !has_prev || prev_is_nl {
            0
        } else if let Some(nl) = raw_slice[..raw_slice.len().saturating_sub(1)].iter().position(|&b| b == b'\n') {
            nl + 1
        } else {
            let mut s = 0usize;
            while s < raw_slice.len() && (raw_slice[s] & 0xC0) == 0x80 { s += 1; }
            if s < raw_slice.len() { s } else { 0 }
        };
        if raw_start + (skip as u64) >= end {
            skip = 0;
        }
        let aligned_start = raw_start + skip as u64;
        let mut slice = &raw_slice[skip..];
        if let Some(cut) = trailing_incomplete_utf8_idx(slice) { slice = &slice[..cut]; }
        let end_offset = aligned_start + slice.len() as u64;
        (String::from_utf8_lossy(slice).into_owned(), aligned_start, end_offset, aligned_start > self.base_offset)
    }

    pub fn preview_tail(&self, max_bytes: usize) -> String {
        if self.total_bytes <= self.base_offset || max_bytes == 0 { return String::new(); }
        let start = self.total_bytes.saturating_sub(max_bytes as u64).max(self.base_offset);
        String::from_utf8_lossy(&self.read_range(start, self.total_bytes)).into_owned()
    }

    pub fn clear(&mut self) {
        self.hot_tail.clear();
        if let Some(ref mut f) = self.file { let _ = f.set_len(0); let _ = f.seek(SeekFrom::Start(0)); }
        self.base_offset = 0;
        self.total_bytes = 0;
    }
}

impl Drop for ScrollbackStore {
    fn drop(&mut self) {
        self.file.take();
        let _ = fs::remove_file(&self.file_path);
        let _ = fs::remove_file(self.file_path.with_extension("hist.rot"));
    }
}

pub fn cleanup_orphaned_history_files() {
    let Ok(rd) = fs::read_dir(std::env::temp_dir()) else { return; };
    let self_pid = std::process::id();
    for item in rd.flatten() {
        let name = item.file_name();
        let Some(ns) = name.to_str() else { continue; };
        let Some(rest) = ns.strip_prefix("cmdlink_pty_") else { continue; };
        if !ns.ends_with(".hist") && !ns.ends_with(".hist.rot") { continue; }
        let Some(pid) = rest.split('_').next().and_then(|s| s.parse::<u32>().ok()) else { continue; };
        if pid == self_pid || !crate::console_probe::is_pid_alive(pid) {
            let _ = fs::remove_file(item.path());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_append_tail_and_paginated_read_before_to_zero() {
        let mut store = ScrollbackStore::new("t_paginate");
        let mut expected = String::new();
        for i in 0..400 {
            let line = format!("line {:04} payload abcdefghijklmnopqrstuvwxyz\n", i);
            store.append(line.as_bytes());
            expected.push_str(&line);
        }
        assert_eq!(store.total_bytes(), expected.len() as u64);
        let (tail, mut cursor, mut more) = store.tail_snapshot(1024);
        assert!(more && tail.len() <= 1024 && expected.ends_with(&tail));
        let mut chunks = vec![tail];
        while more {
            let (chunk, s, e, hm) = store.read_before(cursor, 1024);
            assert!(e == cursor && s < e && chunk.len() <= 1024);
            chunks.push(chunk);
            cursor = s;
            more = hm;
        }
        assert_eq!(cursor, 0);
        chunks.reverse();
        assert_eq!(chunks.concat(), expected);
    }

    #[test]
    fn test_disk_spill_and_utf8_boundaries() {
        let mut store = ScrollbackStore::new("t_disk_utf8");
        let big = "a".repeat(HOT_TAIL_BYTES + 4096);
        let unicode_tail = "\u{2500}\u{1F680}\u{65E5}\u{672C}\u{8A9E}\u{1F680}\u{2500}";
        store.append(big.as_bytes());
        store.append(unicode_tail.as_bytes());
        let (tail, mut cur, mut more) = store.tail_snapshot(7);
        assert!(!tail.contains('\u{FFFD}'));
        let mut rebuilt = vec![tail];
        while more {
            let step = if cur > big.len() as u64 { 6 } else { 256 * 1024 };
            let (chunk, s, e, hm) = store.read_before(cur, step);
            assert!(e == cur && !chunk.contains('\u{FFFD}'));
            rebuilt.push(chunk);
            cur = s;
            more = hm;
        }
        assert_eq!(cur, 0);
        rebuilt.reverse();
        assert_eq!(rebuilt.concat(), format!("{}{}", big, unicode_tail));
    }

    #[test]
    fn test_rotate_clear_and_drop_cleanup() {
        let path;
        {
            let mut store = ScrollbackStore::new("t_rotate_clear");
            path = store.file_path.clone();
            assert!(path.exists());
            for i in 0..200 { store.append(format!("row-{:03}-0123456789\n", i).as_bytes()); }
            store.rotate_keep(512);
            assert!(store.base_offset() > 0);
            let (t, s, more) = store.tail_snapshot(128);
            assert!(!t.is_empty() && more);
            let (_, s2, _, more2) = store.read_before(s, 4096);
            assert_eq!(s2, store.base_offset());
            assert!(!more2);
            assert!(store.preview_tail(64).contains("row-199"));
            store.clear();
            assert_eq!((store.base_offset(), store.total_bytes()), (0, 0));
            assert_eq!(store.tail_snapshot(1024), (String::new(), 0, false));
        }
        assert!(!path.exists());
    }

    #[test]
    fn test_no_newline_stream_and_incomplete_utf8_idx_zero() {
        assert_eq!(trailing_incomplete_utf8_idx(b"\xF0\x9F"), Some(0));
        assert_eq!(trailing_incomplete_utf8_idx(b"\xE6\x97"), Some(0));
        assert_eq!(trailing_incomplete_utf8_idx(b"\xF0\x9F\x9A\x80"), None);

        let mut store = ScrollbackStore::new("t_no_nl_tui");
        let mut expected = String::new();
        for i in 0..400 {
            expected.push_str(&format!("\rprogress-{:04}-\x1b[1;1Hframe", i));
        }
        store.append(expected.as_bytes());
        let (tail, mut cur, mut more) = store.tail_snapshot(1024);
        let mut parts = vec![tail];
        while more {
            let (chunk, s, e, hm) = store.read_before(cur, 1024);
            assert!(s < cur && e == cur && s < e);
            parts.push(chunk);
            cur = s;
            more = hm;
        }
        assert_eq!(cur, 0);
        parts.reverse();
        assert_eq!(parts.concat(), expected);

        let mut ustore = ScrollbackStore::new("t_utf8_idx0");
        ustore.append(b"a\n\xF0\x9F");
        let (c1, s1, e1, hm1) = ustore.read_before(4, 2);
        assert_eq!((c1.as_str(), s1, e1, hm1), ("", 2, 2, true));
        assert!(!c1.contains('\u{FFFD}'));
        let (c2, s2, e2, hm2) = ustore.read_before(s1, 2);
        assert_eq!((c2.as_str(), s2, e2, hm2), ("a\n", 0, 2, false));
    }
}
