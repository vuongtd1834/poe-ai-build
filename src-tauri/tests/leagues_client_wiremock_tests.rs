//! Leagues client (trimmed trade client) vs wiremock only (never real network). Ported from poe-filter-local.
use pob_ai::http_client::build_http_client;
use pob_ai::rate_limit::async_gate::RequestGate;
use pob_ai::rate_limit::clock::MockClock;
use pob_ai::rate_limit::RateLimiter;
use pob_ai::trade::TradeClient;
use serde_json::json;
use std::sync::Arc;
use std::time::Duration;
use wiremock::matchers::{method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

struct Env {
    server: MockServer,
    clock: Arc<MockClock>,
    client: TradeClient,
}

async fn env_with(timeout: Duration, dir: Option<std::path::PathBuf>) -> Env {
    let server = MockServer::start().await;
    let clock = Arc::new(MockClock::new(1_000_000));
    let limiter = Arc::new(RateLimiter::new(clock.clone(), None));
    let gate = Arc::new(RequestGate::new(limiter));
    let client = TradeClient::new(
        build_http_client(timeout).unwrap(),
        server.uri(),
        gate,
        clock.clone(),
        dir,
    );
    Env {
        server,
        clock,
        client,
    }
}

#[tokio::test]
async fn leagues_filtered_to_poe2_and_cached_in_memory_and_disk() {
    let dir = tempfile::tempdir().unwrap();
    let e = env_with(Duration::from_secs(5), Some(dir.path().to_path_buf())).await;
    Mock::given(method("GET"))
        .and(path("/api/trade2/data/leagues"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({"result": [
            {"id": "Standard", "realm": "poe2", "text": "Standard"},
            {"id": "Old", "realm": "pc", "text": "Old"},
            {"id": "Rise of the Abyssal", "realm": "poe2"}
        ]})))
        .mount(&e.server)
        .await;
    let l = e.client.leagues(false).await.unwrap();
    assert_eq!(
        l.iter().map(|x| x.id.as_str()).collect::<Vec<_>>(),
        ["Standard", "Rise of the Abyssal"]
    );
    assert_eq!(e.client.leagues(false).await.unwrap(), l); // memory hit
    assert!(dir.path().join("leagues.json").exists());

    // Fresh client sharing the dir: served from disk, server not hit again.
    let e2 = TradeClient::new(
        build_http_client(Duration::from_secs(5)).unwrap(),
        e.server.uri(),
        Arc::new(RequestGate::new(Arc::new(RateLimiter::new(
            e.clock.clone(),
            None,
        )))),
        e.clock.clone(),
        Some(dir.path().to_path_buf()),
    );
    assert_eq!(e2.leagues(false).await.unwrap(), l);
    assert_eq!(e.server.received_requests().await.unwrap().len(), 1);
    // After 24h the cache is stale -> exactly one more request.
    e.clock.advance(24 * 60 * 60 * 1000 + 1);
    e2.leagues(false).await.unwrap();
    assert_eq!(e.server.received_requests().await.unwrap().len(), 2);
}

#[test]
fn csp_and_capabilities_have_no_remote_hosts() {
    let root = env!("CARGO_MANIFEST_DIR");
    let conf = std::fs::read_to_string(format!("{root}/tauri.conf.json")).unwrap();
    assert!(
        !conf.contains("pathofexile"),
        "CSP must not allow GGG hosts"
    );
    let caps = std::fs::read_to_string(format!("{root}/capabilities/default.json")).unwrap();
    assert!(!caps.contains("http:") && !caps.contains("shell:"));
}

#[tokio::test]
async fn forced_leagues_reload_hits_network_and_empty_is_not_cached() {
    let dir = tempfile::tempdir().unwrap();
    let e = env_with(Duration::from_secs(5), Some(dir.path().to_path_buf())).await;
    Mock::given(method("GET"))
        .and(path("/api/trade2/data/leagues"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({"result": []})))
        .mount(&e.server)
        .await;
    assert!(e.client.leagues(false).await.unwrap().is_empty());
    assert!(!dir.path().join("leagues.json").exists());
    e.clock.advance(2_000);
    // Not cached -> second call hits the network again.
    assert!(e.client.leagues(false).await.unwrap().is_empty());
    assert_eq!(e.server.received_requests().await.unwrap().len(), 2);

    e.server.reset().await;
    Mock::given(method("GET"))
        .and(path("/api/trade2/data/leagues"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({"result": [
            {"id": "Dawn", "realm": "poe2", "text": "Dawn"}]})))
        .mount(&e.server)
        .await;
    e.clock.advance(2_000);
    assert_eq!(e.client.leagues(false).await.unwrap().len(), 1);
    // Cached: plain call is free, forced call re-fetches (through the limiter).
    assert_eq!(e.client.leagues(false).await.unwrap().len(), 1);
    assert_eq!(e.server.received_requests().await.unwrap().len(), 1);
    e.clock.advance(2_000);
    e.client.leagues(true).await.unwrap();
    assert_eq!(e.server.received_requests().await.unwrap().len(), 2);
}

#[tokio::test]
async fn leagues_fetch_failure_falls_back_to_stale_list() {
    let dir = tempfile::tempdir().unwrap();
    let e = env_with(Duration::from_secs(5), Some(dir.path().to_path_buf())).await;
    Mock::given(method("GET"))
        .and(path("/api/trade2/data/leagues"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({"result": [
            {"id": "Dawn", "realm": "poe2", "text": "Dawn"}]})))
        .up_to_n_times(1)
        .mount(&e.server)
        .await;
    let first = e.client.leagues(false).await.unwrap();
    e.server.reset().await;
    Mock::given(method("GET"))
        .respond_with(ResponseTemplate::new(503))
        .mount(&e.server)
        .await;
    e.clock.advance(2_000);
    assert_eq!(e.client.leagues(true).await.unwrap(), first);
}
