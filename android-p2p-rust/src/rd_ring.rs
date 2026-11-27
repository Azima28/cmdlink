use std::any::Any;
use std::sync::atomic::{AtomicI32, Ordering};
use std::sync::{Condvar, Mutex};
use std::time::{Duration, Instant};

pub const RING_MAGIC: i32 = 0x434D_4452;
pub const RING_SLOT_COUNT: usize = 32;
pub const RING_HEADER_BYTES: usize = 64;
pub const RING_SLOT_BYTES: usize = 32;
pub const RING_DATA_START: usize = RING_HEADER_BYTES + RING_SLOT_COUNT * RING_SLOT_BYTES;
pub const RING_MIN_CAPACITY: usize = 8 * 1024 * 1024;

const OFF_WRITE_SEQ: usize = 8;
const OFF_READ_SEQ: usize = 12;
const OFF_DROPPED: usize = 16;
const SLOT_READY: i32 = 1;
const SLOT_READING: i32 = 2;

#[derive(Clone, Copy)]
pub struct FrameMeta {
    pub width: u16,
    pub height: u16,
    pub flags: u8,
    pub enc_ms_and_fps: u16,
    pub frame_seq: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReserveError { SkipNeedIdr, SkipFull, Closed }

struct RingState { closed: bool, skipping_until_idr: bool }

pub struct RdRing {
    base: *mut u8,
    capacity: usize,
    state: Mutex<RingState>,
    cvar: Condvar,
    _keepalive: Option<Box<dyn Any + Send + Sync>>,
}

unsafe impl Send for RdRing {}
unsafe impl Sync for RdRing {}

pub struct RingReservation<'a> {
    ring: &'a RdRing,
    slot_idx: usize,
    next_w: i32,
    offset: usize,
    len: usize,
    is_idr: bool,
    committed: bool,
}

impl RdRing {
    pub unsafe fn from_raw(
        ptr: *mut u8, capacity: usize, keepalive: Option<Box<dyn Any + Send + Sync>>,
    ) -> Result<Self, String> {
        if ptr.is_null() { return Err("DirectByteBuffer address is null".to_string()); }
        if capacity < RING_MIN_CAPACITY {
            return Err(format!("DirectByteBuffer capacity {capacity} < {RING_MIN_CAPACITY}"));
        }
        if (ptr as usize) & 3 != 0 {
            return Err("DirectByteBuffer address is not 4-byte aligned".to_string());
        }
        unsafe { std::ptr::write_bytes(ptr, 0, RING_DATA_START) };
        let ring = Self {
            base: ptr, capacity, cvar: Condvar::new(), _keepalive: keepalive,
            state: Mutex::new(RingState { closed: false, skipping_until_idr: false }),
        };
        for (i, val) in [RING_MAGIC, RING_SLOT_COUNT as i32, 0, 0, 0, 0].into_iter().enumerate() {
            ring.atomic_at(i * 4).store(val, Ordering::Release);
        }
        Ok(ring)
    }

    #[inline]
    fn atomic_at(&self, off: usize) -> &AtomicI32 {
        unsafe { &*(self.base.add(off) as *const AtomicI32) }
    }

    #[inline]
    fn slot_base(idx: usize) -> usize { RING_HEADER_BYTES + idx * RING_SLOT_BYTES }

    fn skip_drop(&self, g: &mut RingState, err: ReserveError) -> ReserveError {
        g.skipping_until_idr = true;
        self.atomic_at(OFF_DROPPED).fetch_add(1, Ordering::AcqRel);
        err
    }

    pub fn require_idr(&self) {
        self.state.lock().unwrap_or_else(|e| e.into_inner()).skipping_until_idr = true;
    }

    pub fn close(&self) {
        let mut g = self.state.lock().unwrap_or_else(|e| e.into_inner());
        g.closed = true;
        self.cvar.notify_all();
    }

    pub fn reserve_slot(&self, len: usize, is_idr: bool) -> Result<RingReservation<'_>, ReserveError> {
        let mut g = self.state.lock().unwrap_or_else(|e| e.into_inner());
        if g.closed { return Err(ReserveError::Closed); }
        if g.skipping_until_idr && !is_idr {
            return Err(self.skip_drop(&mut g, ReserveError::SkipNeedIdr));
        }
        if len == 0 || len > self.capacity - RING_DATA_START {
            return Err(self.skip_drop(&mut g, ReserveError::SkipFull));
        }
        let w = self.atomic_at(OFF_WRITE_SEQ).load(Ordering::Relaxed);
        let slot_idx = (w as u32 as usize) % RING_SLOT_COUNT;
        let offset = loop {
            let r = self.atomic_at(OFF_READ_SEQ).load(Ordering::Acquire);
            let used = (w as u32).wrapping_sub(r as u32) as usize;
            if used >= RING_SLOT_COUNT
                || self.atomic_at(Self::slot_base(slot_idx) + 28).load(Ordering::Acquire) == SLOT_READING
            {
                return Err(self.skip_drop(&mut g, ReserveError::SkipFull));
            }
            if used == 0 { break RING_DATA_START; }
            let oldest = (r as u32 as usize) % RING_SLOT_COUNT;
            let tail = self.atomic_at(Self::slot_base(oldest)).load(Ordering::Acquire) as usize;
            if self.atomic_at(OFF_READ_SEQ).load(Ordering::Acquire) != r { continue; }
            let nb = Self::slot_base((w.wrapping_sub(1) as u32 as usize) % RING_SLOT_COUNT);
            let newest_off = self.atomic_at(nb).load(Ordering::Relaxed) as usize;
            let head = newest_off + self.atomic_at(nb + 4).load(Ordering::Relaxed) as usize;
            if newest_off >= tail {
                if self.capacity - head >= len { break head; }
                if tail >= RING_DATA_START + len { break RING_DATA_START; }
            } else if tail >= head + len {
                break head;
            }
            return Err(self.skip_drop(&mut g, ReserveError::SkipFull));
        };
        Ok(RingReservation {
            ring: self, slot_idx, next_w: w.wrapping_add(1), offset, len, is_idr, committed: false,
        })
    }

    pub fn wait_frame(&self, timeout_ms: i32) -> i32 {
        let mut g = self.state.lock().unwrap_or_else(|e| e.into_inner());
        let dl = (timeout_ms > 0).then(|| Instant::now() + Duration::from_millis(timeout_ms as u64));
        loop {
            if g.closed { return -2; }
            let r = self.atomic_at(OFF_READ_SEQ).load(Ordering::Acquire);
            let w = self.atomic_at(OFF_WRITE_SEQ).load(Ordering::Acquire);
            let used = (w as u32).wrapping_sub(r as u32) as usize;
            if used > 0 {
                let idx = (r as u32 as usize) % RING_SLOT_COUNT;
                if self.atomic_at(Self::slot_base(idx) + 28).load(Ordering::Acquire) == SLOT_READY {
                    return used.min(i32::MAX as usize) as i32;
                }
            }
            let Some(deadline) = dl else { return 0 };
            let now = Instant::now();
            if now >= deadline { return 0; }
            g = self.cvar.wait_timeout(g, deadline - now).unwrap_or_else(|e| e.into_inner()).0;
        }
    }
}

impl RingReservation<'_> {
    pub fn payload_mut(&mut self) -> &mut [u8] {
        unsafe { std::slice::from_raw_parts_mut(self.ring.base.add(self.offset), self.len) }
    }

    pub fn commit(mut self, m: FrameMeta) {
        let sb = RdRing::slot_base(self.slot_idx);
        let vals = [self.offset as i32, self.len as i32, m.width as i32, m.height as i32,
            m.flags as i32, m.enc_ms_and_fps as i32, m.frame_seq as i32];
        for (i, v) in vals.into_iter().enumerate() {
            self.ring.atomic_at(sb + i * 4).store(v, Ordering::Relaxed);
        }
        self.ring.atomic_at(sb + 28).store(SLOT_READY, Ordering::Release);
        let mut g = self.ring.state.lock().unwrap_or_else(|e| e.into_inner());
        if self.is_idr { g.skipping_until_idr = false; }
        self.ring.atomic_at(OFF_WRITE_SEQ).store(self.next_w, Ordering::Release);
        self.ring.cvar.notify_all();
        self.committed = true;
    }
}

impl Drop for RingReservation<'_> {
    fn drop(&mut self) { if !self.committed { self.ring.require_idr(); } }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn push(ring: &RdRing, byte: u8, len: usize, flags: u8, seq: u32) -> Result<usize, ReserveError> {
        let mut resv = ring.reserve_slot(len, (flags & 1) != 0)?;
        let off = resv.offset;
        resv.payload_mut().fill(byte);
        resv.commit(FrameMeta { width: 1280, height: 720, flags, enc_ms_and_fps: 0x033c, frame_seq: seq });
        Ok(off)
    }

    fn consume(ring: &RdRing) -> i32 {
        let ready = ring.wait_frame(0);
        assert!(ready > 0);
        let r = ring.atomic_at(OFF_READ_SEQ).load(Ordering::Acquire);
        let idx = (r as u32 as usize) % RING_SLOT_COUNT;
        ring.atomic_at(RdRing::slot_base(idx) + 28).store(0, Ordering::Release);
        ring.atomic_at(OFF_READ_SEQ).fetch_add(1, Ordering::AcqRel);
        idx as i32
    }

    #[test]
    fn verifies_layout_wrap_around_and_skip_to_idr() {
        let mut buf = vec![0u32; RING_MIN_CAPACITY / 4];
        let ring = unsafe { RdRing::from_raw(buf.as_mut_ptr() as *mut u8, RING_MIN_CAPACITY, None).unwrap() };
        assert_eq!((RING_DATA_START, ring.atomic_at(0).load(Ordering::Acquire), ring.atomic_at(4).load(Ordering::Acquire)), (1088, RING_MAGIC, 32));
        assert_eq!(ring.wait_frame(0), 0);
        let big = 3_000_000;
        assert_eq!(push(&ring, 1, big, 0x05, 1).unwrap(), 1088);
        assert_eq!(ring.atomic_at(8).load(Ordering::Acquire), 1);
        for (i, exp) in [1088, big as i32, 1280, 720, 5, 0x033c, 1, SLOT_READY].into_iter().enumerate() {
            assert_eq!(ring.atomic_at(64 + i * 4).load(Ordering::Acquire), exp);
        }
        assert_eq!(push(&ring, 2, big, 0, 2).unwrap(), 1088 + big);
        assert_eq!(consume(&ring), 0);
        assert_eq!(push(&ring, 3, big, 0, 3).unwrap(), 1088);
        assert_eq!(push(&ring, 4, big, 0, 4), Err(ReserveError::SkipFull));
        assert_eq!(consume(&ring), 1);
        assert_eq!(push(&ring, 5, 512, 0, 5), Err(ReserveError::SkipNeedIdr));
        assert_eq!(ring.atomic_at(OFF_DROPPED).load(Ordering::Acquire), 2);
        assert_eq!(push(&ring, 6, 512, 1, 6).unwrap(), 1088 + big);
        assert_eq!(push(&ring, 7, 512, 0, 7).unwrap(), 1088 + big + 512);
        for s in 0..29u32 { assert!(push(&ring, 8, 64, 0, s + 10).is_ok()); }
        assert_eq!(push(&ring, 9, 64, 0, 99), Err(ReserveError::SkipFull));
        assert_eq!(consume(&ring), 2);
        assert_eq!(push(&ring, 10, 64, 0, 100), Err(ReserveError::SkipNeedIdr));
        assert!(push(&ring, 11, 64, 1, 101).is_ok());
        let bytes = unsafe { std::slice::from_raw_parts(buf.as_ptr() as *const u8, RING_MIN_CAPACITY) };
        assert_eq!((&bytes[1088..1090], &bytes[1088 + big..1088 + big + 2]), (&[3, 3][..], &[6, 6][..]));
        ring.close();
        assert_eq!(ring.wait_frame(10), -2);
    }

    #[test]
    fn requires_8mib_min_capacity_and_accepts_4mib_idr() {
        assert_eq!(RING_MIN_CAPACITY, 8 * 1024 * 1024);
        let mut small = vec![0u32; (4 * 1024 * 1024) / 4];
        assert!(unsafe { RdRing::from_raw(small.as_mut_ptr() as *mut u8, 4 * 1024 * 1024, None) }.is_err());
        let mut buf = vec![0u32; RING_MIN_CAPACITY / 4];
        let ring = unsafe { RdRing::from_raw(buf.as_mut_ptr() as *mut u8, RING_MIN_CAPACITY, None).unwrap() };
        let idr_4m = 4 * 1024 * 1024;
        assert_eq!(push(&ring, 0xAA, idr_4m, 0x01, 1).unwrap(), RING_DATA_START);
        assert_eq!(push(&ring, 0xBB, 256 * 1024, 0x00, 2).unwrap(), RING_DATA_START + idr_4m);
        assert_eq!(consume(&ring), 0);
        assert_eq!(consume(&ring), 1);
    }
}
