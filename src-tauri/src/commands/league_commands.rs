//! `leagues_list`: PoE2 trade leagues (24 h cache, rate-limited client from poe-filter-local).
use crate::http_client::{build_http_client, DEFAULT_TIMEOUT};
use crate::rate_limit::async_gate::RequestGate;
use crate::rate_limit::clock::SystemClock;
use crate::rate_limit::lock_persistence::LOCK_FILE_NAME;
use crate::rate_limit::RateLimiter;
use crate::trade::trade_response_types::League;
use crate::trade::{TradeClient, PROD_BASE_URL};
use crate::AppError;
use std::path::Path;
use std::sync::Arc;
use tauri::State;

/// Managed state; built once in `setup`.
pub struct TradeState {
    pub client: TradeClient,
}

pub fn build_trade_state(data_dir: &Path) -> Result<TradeState, AppError> {
    let clock = Arc::new(SystemClock::new());
    let limiter = Arc::new(RateLimiter::new(
        clock.clone(),
        Some(data_dir.join(LOCK_FILE_NAME)),
    ));
    let gate = Arc::new(RequestGate::new(limiter));
    let http = build_http_client(DEFAULT_TIMEOUT)?;
    Ok(TradeState {
        client: TradeClient::new(
            http,
            PROD_BASE_URL,
            gate,
            clock,
            Some(data_dir.to_path_buf()),
        ),
    })
}

#[tauri::command]
pub async fn leagues_list(
    state: State<'_, TradeState>,
    force: Option<bool>,
) -> Result<Vec<League>, AppError> {
    state.client.leagues(force.unwrap_or(false)).await
}
