//! Async acquire on top of the sync limiter: sleeps (up to a cap) until a slot frees.
//! Queue depth 1 per key: a newer `acquire` cancels the older waiter. Never retries.
use super::RateLimiter;
use crate::rate_limit::policy_bucket::Decision;
use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::Duration;

/// Longest we sleep for a slot; anything longer is reported to the UI as a countdown.
pub const MAX_GATE_WAIT_MS: u64 = 4_000;

#[derive(Debug, PartialEq, Eq)]
pub enum GateError {
    /// Penalty lock active; do not send.
    Locked { retry_after_secs: u64 },
    /// Slot frees later than `MAX_GATE_WAIT_MS`: refuse instead of hanging the UI. Not sent.
    Throttled { retry_after_secs: u64 },
    /// A newer request for the same key superseded this one.
    Cancelled,
}

pub struct RequestGate {
    limiter: Arc<RateLimiter>,
    generations: Mutex<HashMap<String, u64>>,
}

impl RequestGate {
    pub fn new(limiter: Arc<RateLimiter>) -> Self {
        Self {
            limiter,
            generations: Mutex::new(HashMap::new()),
        }
    }

    pub fn limiter(&self) -> &Arc<RateLimiter> {
        &self.limiter
    }

    fn is_current(&self, key: &str, mine: u64) -> bool {
        let gens = self.generations.lock().unwrap_or_else(|e| e.into_inner());
        gens.get(key) == Some(&mine)
    }

    /// Resolves once a slot is reserved (recorded) for `key`.
    pub async fn acquire(&self, key: &str) -> Result<(), GateError> {
        let mine = {
            let mut gens = self.generations.lock().unwrap_or_else(|e| e.into_inner());
            let g = gens.entry(key.to_string()).or_insert(0);
            *g += 1;
            *g
        };
        loop {
            if !self.is_current(key, mine) {
                return Err(GateError::Cancelled);
            }
            match self.limiter.try_acquire(key) {
                Decision::Allowed => return Ok(()),
                Decision::Locked(ms) => {
                    return Err(GateError::Locked {
                        retry_after_secs: ms.div_ceil(1000),
                    })
                }
                Decision::Wait(ms) if ms > MAX_GATE_WAIT_MS => {
                    return Err(GateError::Throttled {
                        retry_after_secs: ms.div_ceil(1000),
                    })
                }
                Decision::Wait(ms) => tokio::time::sleep(Duration::from_millis(ms)).await,
            }
        }
    }
}
