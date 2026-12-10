//! Injectable time sources so limiter logic is deterministic in tests.
//! - `now_ms`: wall-clock epoch ms (persisted locks, cache ages; may jump with NTP/manual changes).
//! - `mono_ms`: monotonic ms since an arbitrary origin (sliding-window math; never goes backwards).
use std::sync::atomic::{AtomicI64, AtomicU64, Ordering};
use std::time::{Instant, SystemTime, UNIX_EPOCH};

pub trait Clock: Send + Sync {
    fn now_ms(&self) -> u64;
    fn mono_ms(&self) -> u64;
}

/// Real clocks: epoch wall time + `Instant`-based monotonic time.
pub struct SystemClock {
    origin: Instant,
}

impl SystemClock {
    pub fn new() -> Self {
        Self {
            origin: Instant::now(),
        }
    }
}

impl Default for SystemClock {
    fn default() -> Self {
        Self::new()
    }
}

impl Clock for SystemClock {
    fn now_ms(&self) -> u64 {
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_millis() as u64)
            .unwrap_or(0)
    }
    fn mono_ms(&self) -> u64 {
        self.origin.elapsed().as_millis() as u64
    }
}

/// Manually advanced clock for tests. Monotonic time advances with `advance`; the wall clock
/// can additionally be stepped independently via `set_wall_offset_ms` to simulate NTP jumps.
pub struct MockClock {
    mono: AtomicU64,
    wall_start: u64,
    wall_shift: AtomicI64,
}

impl MockClock {
    pub fn new(start_ms: u64) -> Self {
        Self {
            mono: AtomicU64::new(start_ms),
            wall_start: start_ms,
            wall_shift: AtomicI64::new(0),
        }
    }
    pub fn advance(&self, ms: u64) {
        self.mono.fetch_add(ms, Ordering::SeqCst);
    }
    /// Shift wall time relative to monotonic time (negative = clock stepped backwards).
    pub fn set_wall_offset_ms(&self, offset: i64) {
        self.wall_shift.store(offset, Ordering::SeqCst);
    }
}

impl Clock for MockClock {
    fn now_ms(&self) -> u64 {
        let elapsed = self.mono.load(Ordering::SeqCst) - self.wall_start;
        let wall = self.wall_start as i64 + elapsed as i64 + self.wall_shift.load(Ordering::SeqCst);
        wall.max(0) as u64
    }
    fn mono_ms(&self) -> u64 {
        self.mono.load(Ordering::SeqCst)
    }
}
