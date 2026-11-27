use sha2::{Digest, Sha256};
use std::ptr::{copy_nonoverlapping, null_mut};
use std::time::{Duration, Instant};
use windows_sys::Win32::Foundation::GlobalFree;
use windows_sys::Win32::System::DataExchange::{
    CloseClipboard, EmptyClipboard, GetClipboardData, GetClipboardSequenceNumber,
    IsClipboardFormatAvailable, OpenClipboard, SetClipboardData,
};
use windows_sys::Win32::System::Memory::{GlobalAlloc, GlobalLock, GlobalSize, GlobalUnlock, GMEM_MOVEABLE};

pub const MAX_CLIPBOARD_BYTES: usize = 128 * 1024;
const CF_UNICODETEXT: u32 = 13;
const POLL_INTERVAL: Duration = Duration::from_millis(600);

struct OpenClipboardGuard;
impl Drop for OpenClipboardGuard {
    fn drop(&mut self) {
        unsafe { CloseClipboard(); }
    }
}

struct GlobalLockGuard(*mut core::ffi::c_void);
impl Drop for GlobalLockGuard {
    fn drop(&mut self) {
        unsafe { GlobalUnlock(self.0); }
    }
}

pub fn cap_utf8(s: &str, max_bytes: usize) -> &str {
    if s.len() <= max_bytes {
        return s;
    }
    let mut end = max_bytes;
    while end > 0 && !s.is_char_boundary(end) {
        end -= 1;
    }
    &s[..end]
}

fn sha256_text(s: &str) -> [u8; 32] {
    Sha256::digest(s.as_bytes()).into()
}

fn open_clipboard_retry() -> Option<OpenClipboardGuard> {
    for i in 0..5 {
        if unsafe { OpenClipboard(null_mut()) } != 0 {
            return Some(OpenClipboardGuard);
        }
        if i < 4 {
            std::thread::sleep(Duration::from_millis(4));
        }
    }
    None
}

pub fn read_clipboard_text() -> Option<String> {
    unsafe {
        if IsClipboardFormatAvailable(CF_UNICODETEXT) == 0 {
            return None;
        }
        let _guard = open_clipboard_retry()?;
        let hmem = GetClipboardData(CF_UNICODETEXT);
        if hmem.is_null() {
            return None;
        }
        let byte_size = GlobalSize(hmem);
        if byte_size < 2 {
            return None;
        }
        let ptr = GlobalLock(hmem);
        if ptr.is_null() {
            return None;
        }
        let _lock = GlobalLockGuard(hmem);
        let max_u16 = (byte_size / 2).min(MAX_CLIPBOARD_BYTES);
        let slice = std::slice::from_raw_parts(ptr as *const u16, max_u16);
        let nul = slice.iter().position(|&c| c == 0).unwrap_or(slice.len());
        let text = String::from_utf16_lossy(&slice[..nul]);
        Some(cap_utf8(&text, MAX_CLIPBOARD_BYTES).to_string())
    }
}

pub fn write_clipboard_text(text: &str) -> bool {
    let capped = cap_utf8(text, MAX_CLIPBOARD_BYTES);
    let mut utf16: Vec<u16> = capped.encode_utf16().collect();
    utf16.push(0);
    let bytes = utf16.len() * std::mem::size_of::<u16>();

    unsafe {
        let Some(_guard) = open_clipboard_retry() else {
            return false;
        };
        EmptyClipboard();
        let hmem = GlobalAlloc(GMEM_MOVEABLE, bytes);
        if hmem.is_null() {
            return false;
        }
        let ptr = GlobalLock(hmem);
        if ptr.is_null() {
            GlobalFree(hmem);
            return false;
        }
        copy_nonoverlapping(utf16.as_ptr() as *const u8, ptr as *mut u8, bytes);
        GlobalUnlock(hmem);
        if SetClipboardData(CF_UNICODETEXT, hmem).is_null() {
            GlobalFree(hmem);
            return false;
        }
        true
    }
}

pub struct ClipboardSync {
    last_seq: u32,
    last_remote_hash: Option<[u8; 32]>,
    last_poll: Instant,
}

impl ClipboardSync {
    pub fn new() -> Self {
        Self {
            last_seq: unsafe { GetClipboardSequenceNumber() },
            last_remote_hash: None,
            last_poll: Instant::now(),
        }
    }

    pub fn apply_remote(&mut self, text: &str) -> bool {
        let capped = cap_utf8(text, MAX_CLIPBOARD_BYTES);
        self.last_remote_hash = Some(sha256_text(capped));
        let ok = write_clipboard_text(capped);
        if ok {
            self.last_seq = unsafe { GetClipboardSequenceNumber() };
        }
        ok
    }

    pub fn poll_if_due(&mut self) -> Option<String> {
        if self.last_poll.elapsed() < POLL_INTERVAL {
            return None;
        }
        self.last_poll = Instant::now();
        let seq = unsafe { GetClipboardSequenceNumber() };
        if seq == self.last_seq {
            return None;
        }
        self.last_seq = seq;
        let txt = read_clipboard_text()?;
        self.filter_echo(txt)
    }

    fn filter_echo(&mut self, txt: String) -> Option<String> {
        let h = sha256_text(&txt);
        if self.last_remote_hash == Some(h) {
            self.last_remote_hash = None;
            return None;
        }
        self.last_remote_hash = None;
        Some(txt)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_cap_utf8_and_echo_suppression() {
        let s = "abc\u{00e9}\u{1f600}xyz";
        assert_eq!(cap_utf8(s, 4), "abc");
        assert_eq!(cap_utf8(s, 5), "abc\u{00e9}");
        let big = "a".repeat(MAX_CLIPBOARD_BYTES + 500);
        assert_eq!(cap_utf8(&big, MAX_CLIPBOARD_BYTES).len(), MAX_CLIPBOARD_BYTES);

        let mut sync = ClipboardSync {
            last_seq: 1,
            last_remote_hash: Some(sha256_text("hello remote")),
            last_poll: Instant::now(),
        };
        assert_eq!(sync.filter_echo("hello remote".into()), None);
        assert_eq!(sync.filter_echo("hello remote".into()), Some("hello remote".into()));
    }
}
