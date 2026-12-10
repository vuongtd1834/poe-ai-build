//! Shared reqwest client builder: honest UA `pob-ai/<version>`, no cookies (reqwest "cookies" feature intentionally off), rustls.
//! Reused by trade client and price providers. Never spoof a browser UA; never send session cookies.
use crate::AppError;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

static OUTBOUND_REQUESTS: AtomicU64 = AtomicU64::new(0);

/// Debug aid for the manual smoke checklist: logs a running count of outbound requests
/// (`kind` = limiter key or provider name; never the URL/query/item text). Returns the new count.
pub fn log_outbound_request(kind: &str) -> u64 {
    let n = OUTBOUND_REQUESTS.fetch_add(1, Ordering::Relaxed) + 1;
    log::debug!("outbound request #{n} kind={kind}");
    n
}

pub const USER_AGENT: &str = concat!("pob-ai/", env!("CARGO_PKG_VERSION"));
pub const DEFAULT_TIMEOUT: Duration = Duration::from_secs(10);

pub fn build_http_client(timeout: Duration) -> Result<reqwest::Client, AppError> {
    reqwest::Client::builder()
        .user_agent(USER_AGENT)
        .timeout(timeout)
        .build()
        .map_err(|e| AppError::Network {
            message: format!("http client init: {e}"),
        })
}

/// Client for large downloads (PoB codeload zip, ~400 MB): no whole-request deadline, but
/// connect and per-read deadlines so a stalled transfer fails while a slow one completes.
/// Redirects are refused: the pinned codeload URL answers directly.
pub fn build_download_client() -> Result<reqwest::Client, AppError> {
    reqwest::Client::builder()
        .user_agent(USER_AGENT)
        .connect_timeout(Duration::from_secs(30))
        .read_timeout(Duration::from_secs(60))
        .redirect(reqwest::redirect::Policy::none())
        .build()
        .map_err(|e| AppError::Network {
            message: format!("http client init: {e}"),
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ua_has_version() {
        assert!(USER_AGENT.starts_with("pob-ai/"));
        assert!(USER_AGENT.len() > "pob-ai/".len());
        assert!(build_http_client(DEFAULT_TIMEOUT).is_ok());
    }

    #[test]
    fn outbound_counter_increments() {
        let a = log_outbound_request("test");
        let b = log_outbound_request("test");
        assert!(b > a);
    }
}
