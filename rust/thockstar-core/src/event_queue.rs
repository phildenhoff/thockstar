use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};

/// Monotonic hardware-counter timestamp in nanoseconds on macOS (zero-syscall vDSO / CNTVCT_EL0).
#[cfg(target_os = "macos")]
#[inline(always)]
pub fn monotonic_ns() -> u64 {
    // CLOCK_UPTIME_RAW = 8 on macOS
    extern "C" {
        fn clock_gettime_nsec_np(clock_id: i32) -> u64;
    }
    unsafe { clock_gettime_nsec_np(8) }
}

#[cfg(not(target_os = "macos"))]
#[inline(always)]
pub fn monotonic_ns() -> u64 {
    use std::sync::OnceLock;
    use std::time::Instant;
    static EPOCH: OnceLock<Instant> = OnceLock::new();
    EPOCH.get_or_init(Instant::now).elapsed().as_nanos() as u64
}

pub const EVENT_KIND_KEY: u8 = 0;
pub const EVENT_KIND_MOUSE: u8 = 1;

#[derive(Clone, Copy, Debug)]
pub struct TriggerEvent {
    pub kind: u8,
    pub code: u16,
    pub is_down: bool,
    pub timestamp_ns: u64,
}

const QUEUE_CAPACITY: usize = 64; // Must be power of two
const QUEUE_MASK: usize = QUEUE_CAPACITY - 1;

#[repr(align(64))]
struct CachePadded<T>(T);

#[repr(align(64))]
struct Slot {
    seq: AtomicUsize,
    payload: AtomicU64,
    timestamp_ns: AtomicU64,
}

/// Lock-free, wait-free bounded MPSC queue (multiple producers: CGEventTap + UI audition,
/// single consumer: CoreAudio real-time IOProc). Zero allocations, zero syscalls.
pub struct TriggerQueue {
    write_idx: CachePadded<AtomicUsize>,
    read_idx: CachePadded<AtomicUsize>,
    slots: [Slot; QUEUE_CAPACITY],
}

impl TriggerQueue {
    pub fn new() -> Self {
        let slots = std::array::from_fn(|i| Slot {
            seq: AtomicUsize::new(i),
            payload: AtomicU64::new(0),
            timestamp_ns: AtomicU64::new(0),
        });
        Self {
            write_idx: CachePadded(AtomicUsize::new(0)),
            read_idx: CachePadded(AtomicUsize::new(0)),
            slots,
        }
    }

    #[inline(always)]
    pub fn push(&self, kind: u8, code: u16, is_down: bool) -> bool {
        let ts = monotonic_ns();
        let packed: u64 =
            ((kind as u64) & 0xF) | (((code as u64) & 0xFFFF) << 4) | ((is_down as u64) << 20);

        let mut pos = self.write_idx.0.load(Ordering::Relaxed);
        loop {
            let slot = &self.slots[pos & QUEUE_MASK];
            let seq = slot.seq.load(Ordering::Acquire);
            let diff = seq as isize - pos as isize;
            if diff == 0 {
                match self.write_idx.0.compare_exchange_weak(
                    pos,
                    pos.wrapping_add(1),
                    Ordering::Relaxed,
                    Ordering::Relaxed,
                ) {
                    Ok(_) => {
                        slot.payload.store(packed, Ordering::Relaxed);
                        slot.timestamp_ns.store(ts, Ordering::Relaxed);
                        slot.seq.store(pos.wrapping_add(1), Ordering::Release);
                        return true;
                    }
                    Err(actual) => pos = actual,
                }
            } else if diff < 0 {
                // Queue full; drop event rather than ever blocking input thread
                return false;
            } else {
                pos = self.write_idx.0.load(Ordering::Relaxed);
            }
        }
    }

    #[inline(always)]
    pub fn pop(&self) -> Option<TriggerEvent> {
        let pos = self.read_idx.0.load(Ordering::Relaxed);
        let slot = &self.slots[pos & QUEUE_MASK];
        let seq = slot.seq.load(Ordering::Acquire);
        let diff = seq as isize - pos.wrapping_add(1) as isize;
        if diff == 0 {
            let packed = slot.payload.load(Ordering::Relaxed);
            let ts = slot.timestamp_ns.load(Ordering::Relaxed);
            slot.seq
                .store(pos.wrapping_add(QUEUE_CAPACITY), Ordering::Release);
            self.read_idx.0.store(pos.wrapping_add(1), Ordering::Relaxed);
            Some(TriggerEvent {
                kind: (packed & 0xF) as u8,
                code: ((packed >> 4) & 0xFFFF) as u16,
                is_down: ((packed >> 20) & 1) != 0,
                timestamp_ns: ts,
            })
        } else {
            None
        }
    }

    /// Ultra-fast empty check on the audio thread (single atomic load).
    #[inline(always)]
    pub fn is_empty(&self) -> bool {
        let pos = self.read_idx.0.load(Ordering::Relaxed);
        let slot = &self.slots[pos & QUEUE_MASK];
        slot.seq.load(Ordering::Acquire) != pos.wrapping_add(1)
    }
}
