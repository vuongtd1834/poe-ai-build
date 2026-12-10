//! GGG trade2 client trimmed to the leagues list (pob-ai needs league ids only).
//! Every request goes through the rate gate and reports its response headers back to the
//! limiter. No retries, ever.
pub mod trade_leagues;
pub mod trade_response_types;
pub mod upstream_error_mapper;

use crate::rate_limit::async_gate::{GateError, RequestGate};
use crate::rate_limit::clock::Clock;
use crate::rate_limit::header_parser::RateHeaders;
use crate::AppError;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use trade_leagues::LeagueCache;

pub const PROD_BASE_URL: &str = "https://www.pathofexile.com";
/// Limiter key for the trade2 data endpoints.
pub const KEY_DATA: &str = "data";

pub struct TradeClient {
    http: reqwest::Client,
    base_url: String,
    gate: Arc<RequestGate>,
    leagues: Mutex<Option<LeagueCache>>,
    leagues_file: Option<PathBuf>,
    clock: Arc<dyn Clock>,
}

impl TradeClient {
    /// `base_url` without trailing slash (prod constant, or wiremock uri in tests).
    pub fn new(
        http: reqwest::Client,
        base_url: impl Into<String>,
        gate: Arc<RequestGate>,
        clock: Arc<dyn Clock>,
        data_dir: Option<PathBuf>,
    ) -> Self {
        Self {
            http,
            base_url: base_url.into().trim_end_matches('/').to_string(),
            gate,
            leagues: Mutex::new(None),
            leagues_file: data_dir.map(|d| d.join(trade_leagues::LEAGUES_FILE_NAME)),
            clock,
        }
    }

    pub fn gate(&self) -> &Arc<RequestGate> {
        &self.gate
    }

    /// Gate -> send -> report headers (always) -> status mapping. Returns the body on 2xx.
    pub(crate) async fn send(
        &self,
        key: &str,
        req: reqwest::RequestBuilder,
    ) -> Result<String, AppError> {
        self.gate.acquire(key).await.map_err(|e| match e {
            GateError::Locked { retry_after_secs } | GateError::Throttled { retry_after_secs } => {
                AppError::RateLimited { retry_after_secs }
            }
            GateError::Cancelled => AppError::Network {
                message: "request superseded by a newer one".into(),
            },
        })?;
        crate::http_client::log_outbound_request(key);
        let resp = req.send().await.map_err(|e| {
            let e = upstream_error_mapper::map_transport_error(e);
            log::warn!("{key}: {e}");
            e
        })?;
        let status = resp.status().as_u16();
        let headers = RateHeaders::from_lookup(|n| {
            resp.headers()
                .get(n)
                .and_then(|v| v.to_str().ok())
                .map(str::to_string)
        });
        let limiter = self.gate.limiter();
        limiter.on_response(key, &headers, status);
        // 429 wins over any body-read failure: never report a throttle as a network error.
        if status == 429 {
            let retry_after_secs = retry_after_or_lock(headers.retry_after_s, || {
                limiter
                    .snapshot()
                    .iter()
                    .find(|s| s.key == key)
                    .and_then(|s| s.locked_for_secs)
            });
            log::warn!("{key}: HTTP 429, retry after {retry_after_secs}s");
            return Err(AppError::RateLimited { retry_after_secs });
        }
        let body = resp
            .text()
            .await
            .map_err(upstream_error_mapper::map_transport_error)?;
        if !(200..300).contains(&status) {
            let e = upstream_error_mapper::map_status_error(status, &body);
            log::warn!("{key}: {e}");
            return Err(e);
        }
        Ok(body)
    }
}

/// A literal `Retry-After: 0` (or none) must not show an instant Retry: fall back to the real
/// remaining lock the limiter just applied.
fn retry_after_or_lock(header: Option<u64>, lock_remaining: impl FnOnce() -> Option<u64>) -> u64 {
    header
        .filter(|&s| s > 0)
        .or_else(lock_remaining)
        .unwrap_or(0)
}

#[cfg(test)]
mod retry_after_tests {
    use super::retry_after_or_lock;

    #[test]
    fn zero_or_missing_header_uses_real_lock() {
        assert_eq!(retry_after_or_lock(Some(0), || Some(60)), 60);
        assert_eq!(retry_after_or_lock(None, || Some(42)), 42);
        assert_eq!(retry_after_or_lock(Some(7), || Some(60)), 7);
        assert_eq!(retry_after_or_lock(Some(0), || None), 0);
    }
}
