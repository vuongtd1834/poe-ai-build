//! Sliding-window state for one rate-limit policy. Pure: caller supplies `now` as MONOTONIC ms (never wall time),
//! so the stamp deque stays sorted even when the system clock is stepped.
use super::header_parser::{RateHeaders, Rule};
use super::rate_limit_state_event::WindowUsage;
use std::collections::VecDeque;

/// Stay at 70% of GGG's advertised hits.
const MARGIN_PERCENT: u32 = 70;
/// Lock length when 429 carries neither Retry-After nor a known penalty.
const FALLBACK_LOCK_S: u64 = 60;
/// Conservative default until the first response teaches real limits: 1 req / 2 s.
const DEFAULT_RULE: Rule = Rule {
    hits: 1,
    period_s: 2,
    penalty_s: 0,
};

#[derive(Debug, PartialEq, Eq)]
pub enum Decision {
    Allowed,
    /// Window full; milliseconds until a slot frees.
    Wait(u64),
    /// Penalty lock; milliseconds remaining.
    Locked(u64),
}

pub fn effective_max(hits: u32) -> u32 {
    (hits * MARGIN_PERCENT / 100).max(1)
}

#[derive(Debug)]
pub struct PolicyBucket {
    pub policy_name: Option<String>,
    rules: Vec<Rule>,
    stamps: VecDeque<u64>,
    /// Monotonic ms; the limiter converts to/from epoch for persistence.
    lock_until_ms: u64,
}

impl Default for PolicyBucket {
    fn default() -> Self {
        Self {
            policy_name: None,
            rules: vec![DEFAULT_RULE],
            stamps: VecDeque::new(),
            lock_until_ms: 0,
        }
    }
}

impl PolicyBucket {
    pub fn with_lock(lock_until_ms: u64) -> Self {
        Self {
            lock_until_ms,
            ..Self::default()
        }
    }

    pub fn lock_until_ms(&self) -> u64 {
        self.lock_until_ms
    }

    fn prune(&mut self, now: u64) {
        let max_period = self.rules.iter().map(|r| r.period_s).max().unwrap_or(0) * 1000;
        while self.stamps.front().is_some_and(|&t| t + max_period <= now) {
            self.stamps.pop_front();
        }
    }

    fn in_window(&self, period_s: u64, now: u64) -> usize {
        self.stamps
            .iter()
            .filter(|&&t| t + period_s * 1000 > now)
            .count()
    }

    pub fn check(&mut self, now: u64) -> Decision {
        if self.lock_until_ms > now {
            return Decision::Locked(self.lock_until_ms - now);
        }
        self.prune(now);
        let mut wait = 0;
        for rule in &self.rules {
            let max = effective_max(rule.hits) as usize;
            let count = self.in_window(rule.period_s, now);
            if count >= max {
                // Oldest in-window stamp that must expire to get below max.
                let first = self.stamps.len() - count;
                let expiry = self.stamps[first + (count - max)] + rule.period_s * 1000;
                wait = wait.max(expiry.saturating_sub(now));
            }
        }
        if wait > 0 {
            Decision::Wait(wait)
        } else {
            Decision::Allowed
        }
    }

    pub fn record(&mut self, now: u64) {
        self.stamps.push_back(now);
    }

    /// Learn limits, resync usage, apply lock. Returns true if the lock changed.
    pub fn apply_response(&mut self, h: &RateHeaders, status: u16, now: u64) -> bool {
        if h.policy.is_some() {
            self.policy_name = h.policy.clone();
        }
        if !h.rules.is_empty() {
            self.rules = h.rules.clone();
        }
        // Browser use on the same IP inflates server-side `used`; never trust less than it.
        for st in &h.states {
            let local = self.in_window(st.period_s, now);
            for _ in local..st.used as usize {
                self.stamps.push_back(now);
            }
        }
        let restricted = h.states.iter().map(|s| s.restricted_s).max().unwrap_or(0);
        if status != 429 && restricted == 0 {
            return false;
        }
        let penalty = self.rules.iter().map(|r| r.penalty_s).max().unwrap_or(0);
        let mut secs = h.retry_after_s.unwrap_or(0).max(restricted);
        if secs == 0 {
            secs = if penalty > 0 {
                penalty
            } else {
                FALLBACK_LOCK_S
            };
        }
        let until = now + secs * 1000;
        let changed = until > self.lock_until_ms;
        self.lock_until_ms = self.lock_until_ms.max(until);
        changed
    }

    pub fn windows(&mut self, now: u64) -> Vec<WindowUsage> {
        self.prune(now);
        self.rules
            .iter()
            .map(|r| WindowUsage {
                hits: r.hits,
                period_secs: r.period_s,
                max: effective_max(r.hits),
                used: self.in_window(r.period_s, now) as u32,
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::rate_limit::header_parser::{parse_rules, parse_states};

    fn headers(rules: &str, states: &str, retry: Option<u64>) -> RateHeaders {
        RateHeaders {
            policy: Some("p".into()),
            rules: parse_rules(rules),
            states: parse_states(states),
            retry_after_s: retry,
        }
    }

    #[test]
    fn margin_floor() {
        assert_eq!(effective_max(10), 7);
        assert_eq!(effective_max(1), 1);
        assert_eq!(effective_max(5), 3);
    }

    #[test]
    fn default_is_one_per_two_seconds() {
        let mut b = PolicyBucket::default();
        assert_eq!(b.check(0), Decision::Allowed);
        b.record(0);
        assert_eq!(b.check(500), Decision::Wait(1500));
        assert_eq!(b.check(2000), Decision::Allowed);
    }

    #[test]
    fn learned_limit_5_per_10_allows_three() {
        let mut b = PolicyBucket::default();
        b.apply_response(&headers("5:10:60", "", None), 200, 0);
        let mut ok = 0;
        for _ in 0..6 {
            if b.check(0) == Decision::Allowed {
                b.record(0);
                ok += 1;
            }
        }
        assert_eq!(ok, 3);
        assert_eq!(b.check(0), Decision::Wait(10_000));
        assert_eq!(b.check(10_000), Decision::Allowed);
    }

    #[test]
    fn resync_pads_to_server_used() {
        let mut b = PolicyBucket::default();
        b.apply_response(&headers("10:5:60", "7:5:0", None), 200, 100);
        assert!(matches!(b.check(100), Decision::Wait(_)));
        assert_eq!(b.windows(100)[0].used, 7);
        // Local count above server count is kept.
        b.apply_response(&headers("10:5:60", "1:5:0", None), 200, 100);
        assert_eq!(b.windows(100)[0].used, 7);
    }

    #[test]
    fn locks_on_429_with_retry_after() {
        let mut b = PolicyBucket::default();
        assert!(b.apply_response(&headers("", "", Some(30)), 429, 1000));
        assert_eq!(b.check(1000), Decision::Locked(30_000));
        assert_eq!(b.check(31_000), Decision::Allowed);
    }

    #[test]
    fn locks_on_restricted_state_even_when_200() {
        let mut b = PolicyBucket::default();
        b.apply_response(&headers("5:10:60", "5:10:120", None), 200, 0);
        assert_eq!(b.check(0), Decision::Locked(120_000));
    }

    #[test]
    fn bare_429_uses_penalty_then_fallback() {
        let mut b = PolicyBucket::default();
        b.apply_response(&RateHeaders::default(), 429, 0);
        assert_eq!(b.check(0), Decision::Locked(60_000));
        let mut b2 = PolicyBucket::default();
        b2.apply_response(&headers("5:10:90", "", None), 429, 0);
        assert_eq!(b2.check(0), Decision::Locked(90_000));
    }
}
