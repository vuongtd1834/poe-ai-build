//! poe.ninja provider behaviour against a wiremock server (never the real network).
use pob_ai::price::poe_ninja_provider::PoeNinjaProvider;
use pob_ai::price::price_provider_trait::PriceProvider;
use pob_ai::rate_limit::clock::MockClock;
use pob_ai::AppError;
use std::sync::Arc;
use std::time::Duration;
use wiremock::matchers::{method, path, query_param};
use wiremock::{Mock, MockServer, ResponseTemplate};

const FIXTURE: &str = include_str!("fixtures/ninja/currency-overview.json");
const P: &str = "/poe2/api/economy/exchange/current/overview";
const TTL_MIN: u64 = 45;

fn provider(server: &MockServer, dir: &std::path::Path, clock: Arc<MockClock>) -> PoeNinjaProvider {
    PoeNinjaProvider::new(
        reqwest::Client::new(),
        server.uri(),
        dir.to_path_buf(),
        clock,
        TTL_MIN,
    )
}

fn ok() -> ResponseTemplate {
    ResponseTemplate::new(200).set_body_string(FIXTURE)
}

#[tokio::test]
async fn lookup_converts_and_matches_case_insensitive() {
    let s = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path(P))
        .and(query_param("league", "Runes of Aldur"))
        .and(query_param("type", "Currency"))
        .respond_with(ok())
        .expect(1)
        .mount(&s)
        .await;
    let d = tempfile::tempdir().unwrap();
    let p = provider(&s, d.path(), Arc::new(MockClock::new(1_000)));
    let e = p
        .lookup("Runes of Aldur", "Currency", "exalted orb")
        .await
        .unwrap()
        .unwrap();
    assert_eq!(e.name, "Exalted Orb");
    assert!((e.exalted - 0.002047 * 488.4).abs() < 1e-6);
    assert!(!e.stale);
    assert!(p
        .lookup("Runes of Aldur", "Currency", "Nope")
        .await
        .unwrap()
        .is_none());
}

#[tokio::test]
async fn fresh_cache_skips_network_and_expiry_refetches() {
    let s = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path(P))
        .respond_with(ok())
        .expect(2)
        .mount(&s)
        .await;
    let d = tempfile::tempdir().unwrap();
    let clock = Arc::new(MockClock::new(1_000));
    let p = provider(&s, d.path(), clock.clone());
    p.lookup("L", "Currency", "Exalted Orb").await.unwrap();
    clock.advance(44 * 60_000);
    p.lookup("L", "Currency", "Exalted Orb").await.unwrap(); // still fresh
    clock.advance(2 * 60_000);
    p.lookup("L", "Currency", "Exalted Orb").await.unwrap(); // expired -> 2nd hit
}

#[tokio::test]
async fn disk_cache_survives_new_provider() {
    let s = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path(P))
        .respond_with(ok())
        .expect(1)
        .mount(&s)
        .await;
    let d = tempfile::tempdir().unwrap();
    let clock = Arc::new(MockClock::new(1_000));
    provider(&s, d.path(), clock.clone())
        .lookup("L", "Currency", "Exalted Orb")
        .await
        .unwrap();
    let e = provider(&s, d.path(), clock)
        .lookup("L", "Currency", "Exalted Orb")
        .await
        .unwrap();
    assert!(e.is_some());
}

#[tokio::test]
async fn stale_on_500_and_on_bad_json() {
    for bad in [
        ResponseTemplate::new(500),
        ResponseTemplate::new(200).set_body_string("<html>"),
    ] {
        let s = MockServer::start().await;
        Mock::given(method("GET"))
            .and(path(P))
            .respond_with(ok())
            .up_to_n_times(1)
            .mount(&s)
            .await;
        Mock::given(method("GET"))
            .and(path(P))
            .respond_with(bad)
            .mount(&s)
            .await;
        let d = tempfile::tempdir().unwrap();
        let clock = Arc::new(MockClock::new(1_000));
        let p = provider(&s, d.path(), clock.clone());
        assert!(
            !p.lookup("L", "Currency", "Exalted Orb")
                .await
                .unwrap()
                .unwrap()
                .stale
        );
        clock.advance(TTL_MIN * 60_000 + 1);
        let e = p
            .lookup("L", "Currency", "Exalted Orb")
            .await
            .unwrap()
            .unwrap();
        assert!(e.stale);
    }
}

#[tokio::test]
async fn no_cache_and_error_is_err() {
    let s = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path(P))
        .respond_with(ResponseTemplate::new(503))
        .mount(&s)
        .await;
    let d = tempfile::tempdir().unwrap();
    let p = provider(&s, d.path(), Arc::new(MockClock::new(1)));
    let err = p.lookup("L", "Currency", "x").await.unwrap_err();
    assert!(matches!(err, AppError::Upstream { status: 503, .. }));
}

#[tokio::test]
async fn unmapped_category_returns_none_without_network() {
    let s = MockServer::start().await;
    Mock::given(method("GET"))
        .respond_with(ok())
        .expect(0)
        .mount(&s)
        .await;
    let d = tempfile::tempdir().unwrap();
    let p = provider(&s, d.path(), Arc::new(MockClock::new(1)));
    assert!(p.lookup("L", "Belts", "x").await.unwrap().is_none());
}

#[tokio::test]
async fn concurrent_lookups_single_flight() {
    let s = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path(P))
        .respond_with(ok().set_delay(Duration::from_millis(200)))
        .expect(1)
        .mount(&s)
        .await;
    let d = tempfile::tempdir().unwrap();
    let p = provider(&s, d.path(), Arc::new(MockClock::new(1)));
    let (a, b) = tokio::join!(
        p.lookup("L", "Currency", "Exalted Orb"),
        p.lookup("L", "Currency", "Chaos Orb")
    );
    assert!(a.unwrap().is_some() && b.unwrap().is_some());
}

#[tokio::test]
async fn ttl_change_applies_live_and_is_clamped() {
    let s = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path(P))
        .respond_with(ok())
        .mount(&s)
        .await;
    let d = tempfile::tempdir().unwrap();
    let clock = Arc::new(MockClock::new(1_000));
    let p = provider(&s, d.path(), clock.clone());
    p.lookup("L", "Currency", "Divine Orb").await.unwrap();
    p.set_ttl_min(5);
    clock.advance(6 * 60_000); // > 5 min but < 45 min: only fresh under the OLD ttl
    p.lookup("L", "Currency", "Divine Orb").await.unwrap();
    assert_eq!(s.received_requests().await.unwrap().len(), 2);
    p.set_ttl_min(u64::MAX); // clamped to 1440 min, no overflow panic
    clock.advance(1_000 * 60_000);
    p.lookup("L", "Currency", "Divine Orb").await.unwrap();
    assert_eq!(s.received_requests().await.unwrap().len(), 2);
}
