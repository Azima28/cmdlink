use std::collections::VecDeque;
use std::sync::{Condvar, Mutex};
use std::time::{Duration, Instant};

pub const MSG_AUDIO_FRAME: u8 = 0x04;
pub const MAX_AUDIO_PAYLOAD: usize = 32 * 1024;
pub const AUDIO_QUEUE_CAP: usize = 12;

pub(crate) struct AudioQueue {
    inner: Mutex<(VecDeque<Vec<u8>>, bool)>,
    cvar: Condvar,
}

impl AudioQueue {
    pub(crate) fn new() -> Self {
        Self {
            inner: Mutex::new((VecDeque::with_capacity(AUDIO_QUEUE_CAP), false)),
            cvar: Condvar::new(),
        }
    }

    pub(crate) fn push(&self, pkt: Vec<u8>) {
        let mut g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        if g.1 {
            return;
        }
        while g.0.len() >= AUDIO_QUEUE_CAP {
            g.0.pop_front();
        }
        g.0.push_back(pkt);
        self.cvar.notify_all();
    }

    pub(crate) fn close(&self) {
        let mut g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        g.1 = true;
        g.0.clear();
        self.cvar.notify_all();
    }

    pub(crate) fn poll(&self, timeout_ms: i32) -> Option<Vec<u8>> {
        let mut g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        let dl = (timeout_ms > 0).then(|| Instant::now() + Duration::from_millis(timeout_ms as u64));
        loop {
            if g.1 {
                return None;
            }
            if let Some(pkt) = g.0.pop_front() {
                return Some(pkt);
            }
            let Some(d) = dl else { return None };
            let now = Instant::now();
            if now >= d {
                return None;
            }
            g = self
                .cvar
                .wait_timeout(g, d - now)
                .unwrap_or_else(|e| e.into_inner())
                .0;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;

    #[test]
    fn bounds_capacity_drops_oldest_and_wakes_waiters() {
        let q = Arc::new(AudioQueue::new());
        assert_eq!(q.poll(0), None);
        for seq in 0u8..15 {
            q.push(vec![seq; 504]);
        }
        for seq in 3u8..15 {
            assert_eq!(q.poll(0).unwrap()[0], seq);
        }
        assert_eq!(q.poll(1), None);

        let qp = q.clone();
        let t = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(15));
            qp.push(vec![99; 16]);
        });
        assert_eq!(q.poll(500).unwrap(), vec![99; 16]);
        t.join().unwrap();

        let qc = q.clone();
        let tc = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(15));
            qc.close();
        });
        assert_eq!(q.poll(500), None);
        tc.join().unwrap();
        q.push(vec![77; 16]);
        assert_eq!(q.poll(0), None);
    }
}
