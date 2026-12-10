//! Header-driven, per-policy rate limiter (spec §8). No retry path exists by design.
pub mod async_gate;
pub mod clock;
pub mod header_parser;
pub mod lock_persistence;
pub mod policy_bucket;
pub mod rate_limit_state_event;

use clock::Clock;
use header_parser::RateHeaders;
use policy_bucket::{Decision, PolicyBucket};
use rate_limit_state_event::RateLimitState;
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard};

/// Buckets keyed by endpoint kind ("search" | "fetch" | "data"); GGG policy name is recorded per bucket.
pub struct RateLimiter {
    clock: Arc<dyn Clock>,
    lock_path: Option<PathBuf>,
    buckets: Mutex<HashMap<String, PolicyBucket>>,
}

impl RateLimiter {
    /// `lock_path`: where penalty locks persist (None = memory only). Expired locks dropped on load.
    pub fn new(clock: Arc<dyn Clock>, lock_path: Option<PathBuf>) -> Self {
        // Persisted locks are epoch ms; buckets run on monotonic time, so convert the remainder.
        let (wall, mono) = (clock.now_ms(), clock.mono_ms());
        let buckets = lock_path
            .as_deref()
            .map(|p| lock_persistence::load_locks(p, wall))
            .unwrap_or_default()
            .into_iter()
            .map(|(k, until)| (k, PolicyBucket::with_lock(mono + (until - wall))))
            .collect();
        Self {
            clock,
            lock_path,
            buckets: Mutex::new(buckets),
        }
    }

    fn buckets(&self) -> MutexGuard<'_, HashMap<String, PolicyBucket>> {
        self.buckets.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Check and, if allowed, reserve a slot atomically.
    pub fn try_acquire(&self, key: &str) -> Decision {
        let mut map = self.buckets();
        // Read the clock under the lock so concurrent callers record stamps in order.
        let now = self.clock.mono_ms();
        let bucket = map.entry(key.to_string()).or_default();
        let d = bucket.check(now);
        if d == Decision::Allowed {
            bucket.record(now);
        }
        d
    }

    /// Call after EVERY response (including errors) so limits/locks stay current.
    pub fn on_response(&self, key: &str, headers: &RateHeaders, status: u16) {
        let mut map = self.buckets();
        let now = self.clock.mono_ms();
        let changed = map
            .entry(key.to_string())
            .or_default()
            .apply_response(headers, status, now);
        if changed {
            self.persist(&map);
        }
    }

    /// Write active locks as epoch ms (monotonic remainder + current wall time).
    fn persist(&self, map: &HashMap<String, PolicyBucket>) {
        let Some(path) = &self.lock_path else { return };
        let (wall, mono) = (self.clock.now_ms(), self.clock.mono_ms());
        let locks: HashMap<String, u64> = map
            .iter()
            .filter(|(_, b)| b.lock_until_ms() > mono)
            .map(|(k, b)| (k.clone(), wall + (b.lock_until_ms() - mono)))
            .collect();
        if let Err(e) = lock_persistence::save_locks(path, &locks) {
            log::warn!("rate-limit: failed to persist locks: {e}");
        }
    }

    pub fn snapshot(&self) -> Vec<RateLimitState> {
        let mut map = self.buckets();
        let now = self.clock.mono_ms();
        let mut out: Vec<RateLimitState> = map
            .iter_mut()
            .map(|(key, b)| RateLimitState {
                key: key.clone(),
                policy: b.policy_name.clone(),
                windows: b.windows(now),
                locked_for_secs: (b.lock_until_ms() > now)
                    .then(|| (b.lock_until_ms() - now).div_ceil(1000)),
            })
            .collect();
        out.sort_by(|a, b| a.key.cmp(&b.key));
        out
    }
}
