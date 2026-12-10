//! Limiter facade + async gate tests (mock clock, paused tokio time; no network).
use pob_ai::rate_limit::async_gate::{GateError, RequestGate};
use pob_ai::rate_limit::clock::MockClock;
use pob_ai::rate_limit::header_parser::{parse_rules, parse_states, RateHeaders};
use pob_ai::rate_limit::policy_bucket::Decision;
use pob_ai::rate_limit::RateLimiter;
use std::sync::Arc;

fn hdrs(rules: &str, states: &str, retry: Option<u64>) -> RateHeaders {
    RateHeaders {
        policy: Some("trade-search-request-limit".into()),
        rules: parse_rules(rules),
        states: parse_states(states),
        retry_after_s: retry,
    }
}

fn limiter(clock: &Arc<MockClock>, path: Option<std::path::PathBuf>) -> RateLimiter {
    RateLimiter::new(clock.clone(), path)
}

#[test]
fn six_rapid_acquires_with_5_per_10_permit_three() {
    let clock = Arc::new(MockClock::new(1_000));
    let l = limiter(&clock, None);
    l.on_response("search", &hdrs("5:10:60", "", None), 200);
    let allowed = (0..6)
        .filter(|_| l.try_acquire("search") == Decision::Allowed)
        .count();
    assert_eq!(allowed, 3);
    clock.advance(9_999);
    assert!(matches!(l.try_acquire("search"), Decision::Wait(_)));
    clock.advance(1);
    assert_eq!(l.try_acquire("search"), Decision::Allowed);
}

#[test]
fn policies_are_isolated() {
    let clock = Arc::new(MockClock::new(0));
    let l = limiter(&clock, None);
    assert_eq!(l.try_acquire("search"), Decision::Allowed);
    assert!(matches!(l.try_acquire("search"), Decision::Wait(_)));
    assert_eq!(l.try_acquire("fetch"), Decision::Allowed);
}

#[test]
fn lock_persists_across_restart_and_expired_dropped() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("rate-limit-locks.json");
    let clock = Arc::new(MockClock::new(10_000));
    let l = limiter(&clock, Some(path.clone()));
    l.on_response("search", &hdrs("", "", Some(30)), 429);
    assert!(matches!(l.try_acquire("search"), Decision::Locked(_)));
    drop(l);

    let restarted = limiter(&clock, Some(path.clone()));
    assert_eq!(restarted.try_acquire("search"), Decision::Locked(30_000));
    assert_eq!(restarted.snapshot()[0].locked_for_secs, Some(30));
    drop(restarted);

    clock.advance(31_000);
    let later = limiter(&clock, Some(path));
    assert_eq!(later.try_acquire("search"), Decision::Allowed);
}

#[test]
fn snapshot_reports_policy_and_usage() {
    let clock = Arc::new(MockClock::new(0));
    let l = limiter(&clock, None);
    l.on_response("search", &hdrs("10:5:60", "2:5:0", None), 200);
    let s = &l.snapshot()[0];
    assert_eq!(s.policy.as_deref(), Some("trade-search-request-limit"));
    assert_eq!(s.windows[0].max, 7);
    assert_eq!(s.windows[0].used, 2);
    assert_eq!(s.locked_for_secs, None);
}

#[tokio::test(start_paused = true)]
async fn gate_waits_for_slot_then_proceeds() {
    let clock = Arc::new(MockClock::new(0));
    let gate = Arc::new(RequestGate::new(Arc::new(limiter(&clock, None))));
    gate.acquire("search").await.unwrap(); // default 1 per 2s
    let g = gate.clone();
    let waiter = tokio::spawn(async move { g.acquire("search").await });
    tokio::task::yield_now().await;
    clock.advance(2_000);
    tokio::time::advance(std::time::Duration::from_millis(2_000)).await;
    assert_eq!(waiter.await.unwrap(), Ok(()));
}

#[tokio::test(start_paused = true)]
async fn gate_cancels_older_waiter() {
    let clock = Arc::new(MockClock::new(0));
    let gate = Arc::new(RequestGate::new(Arc::new(limiter(&clock, None))));
    gate.acquire("search").await.unwrap();
    let g1 = gate.clone();
    let first = tokio::spawn(async move { g1.acquire("search").await });
    tokio::task::yield_now().await;
    let g2 = gate.clone();
    let second = tokio::spawn(async move { g2.acquire("search").await });
    tokio::task::yield_now().await;
    clock.advance(2_000);
    tokio::time::advance(std::time::Duration::from_millis(2_000)).await;
    assert_eq!(first.await.unwrap(), Err(GateError::Cancelled));
    assert_eq!(second.await.unwrap(), Ok(()));
}

#[tokio::test(start_paused = true)]
async fn gate_rejects_when_locked() {
    let clock = Arc::new(MockClock::new(0));
    let l = Arc::new(limiter(&clock, None));
    l.on_response("search", &hdrs("", "", Some(45)), 429);
    let gate = RequestGate::new(l);
    assert_eq!(
        gate.acquire("search").await,
        Err(GateError::Locked {
            retry_after_secs: 45
        })
    );
}

#[test]
fn snapshot_serializes_as_json_array_of_camel_case_states() {
    // Contract with the UI: the `rate-limit-state` event payload is an ARRAY.
    let clock = Arc::new(MockClock::new(0));
    let l = limiter(&clock, None);
    l.on_response("search", &hdrs("10:5:60", "2:5:0", None), 200);
    l.on_response("fetch", &hdrs("", "", Some(30)), 429);
    let v = serde_json::to_value(l.snapshot()).unwrap();
    let arr = v.as_array().expect("snapshot must serialize as an array");
    assert_eq!(arr.len(), 2);
    assert_eq!(arr[0]["key"], "fetch");
    assert_eq!(arr[0]["lockedForSecs"], 30);
    assert_eq!(arr[1]["windows"][0]["periodSecs"], 5);
    assert!(serde_json::to_value(Vec::<
        pob_ai::rate_limit::rate_limit_state_event::RateLimitState,
    >::new())
    .unwrap()
    .is_array());
}

#[tokio::test(start_paused = true)]
async fn gate_refuses_waits_longer_than_cap_instead_of_hanging() {
    let clock = Arc::new(MockClock::new(0));
    let l = Arc::new(limiter(&clock, None));
    l.on_response("search", &hdrs("5:10:60", "", None), 200); // 3 allowed per 10 s
    let gate = RequestGate::new(l);
    for _ in 0..3 {
        gate.acquire("search").await.unwrap();
    }
    assert_eq!(
        gate.acquire("search").await,
        Err(GateError::Throttled {
            retry_after_secs: 10
        })
    );
}

#[test]
fn wall_clock_step_back_does_not_corrupt_sliding_window() {
    // max 1 per 10 s (hits 1). Record at t=1000, step wall clock back, record-check again.
    let clock = Arc::new(MockClock::new(1_000_000));
    let l = limiter(&clock, None);
    l.on_response("search", &hdrs("1:10:0", "", None), 200);
    assert_eq!(l.try_acquire("search"), Decision::Allowed);
    clock.set_wall_offset_ms(-500_000); // NTP/manual step back by ~8 min
    clock.advance(1_000);
    // Monotonic window still full: must wait the remaining 9 s, not "Allowed" nor a huge wait.
    assert_eq!(l.try_acquire("search"), Decision::Wait(9_000));
    clock.set_wall_offset_ms(0);
    clock.advance(9_000);
    assert_eq!(l.try_acquire("search"), Decision::Allowed);
}

#[test]
fn persisted_lock_is_epoch_based_even_when_monotonic_origin_differs() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("locks.json");
    let clock = Arc::new(MockClock::new(50_000));
    let l = limiter(&clock, Some(path.clone()));
    l.on_response("search", &hdrs("", "", Some(20)), 429);
    let saved: std::collections::HashMap<String, u64> =
        serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
    assert_eq!(saved["search"], 70_000);
}
