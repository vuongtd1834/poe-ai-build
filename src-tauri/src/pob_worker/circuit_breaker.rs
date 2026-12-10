//! Worker spawn circuit breaker (audit A14): K startup failures/crashes within a window open the
//! breaker and the job fails with `startup_failed`; between attempts the pool backs off.
use std::collections::VecDeque;
use std::time::{Duration, Instant};

#[derive(Debug)]
pub struct CircuitBreaker {
    max_failures: usize,
    window: Duration,
    failures: VecDeque<Instant>,
}

impl Default for CircuitBreaker {
    fn default() -> Self {
        Self::new(3, Duration::from_secs(5 * 60))
    }
}

impl CircuitBreaker {
    pub fn new(max_failures: usize, window: Duration) -> Self {
        Self {
            max_failures,
            window,
            failures: VecDeque::new(),
        }
    }

    fn prune(&mut self, now: Instant) {
        while self
            .failures
            .front()
            .is_some_and(|t| now.duration_since(*t) > self.window)
        {
            self.failures.pop_front();
        }
    }

    /// Record a startup failure or crash; returns true when the breaker is now open.
    pub fn record_failure(&mut self, now: Instant) -> bool {
        self.prune(now);
        self.failures.push_back(now);
        self.is_open(now)
    }

    pub fn is_open(&mut self, now: Instant) -> bool {
        self.prune(now);
        self.failures.len() >= self.max_failures
    }

    /// Wait before the next spawn: 0 after no failures, then 0.5 s, 1 s, 2 s ... (cap 8 s).
    pub fn backoff(&self) -> Duration {
        match self.failures.len() {
            0 => Duration::ZERO,
            n => Duration::from_millis(500u64 << (n - 1).min(4)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn opens_after_k_failures_in_window_and_recovers_after_it() {
        let t0 = Instant::now();
        let mut b = CircuitBreaker::new(3, Duration::from_secs(300));
        assert!(!b.record_failure(t0));
        assert_eq!(b.backoff(), Duration::from_millis(500));
        assert!(!b.record_failure(t0 + Duration::from_secs(10)));
        assert!(b.record_failure(t0 + Duration::from_secs(20)));
        assert!(b.is_open(t0 + Duration::from_secs(30)));
        // First failure leaves the window -> closed again.
        assert!(!b.is_open(t0 + Duration::from_secs(305)));
    }
}
