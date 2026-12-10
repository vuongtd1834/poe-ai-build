//! poe.ninja provider: lazy per-overview fetch, memory + disk cache (TTL), single in-flight
//! request, stale fallback on any fetch/parse failure.
use super::disk_price_cache::{self as disk, CachedOverview};
use super::overview_category_map::overview_type;
use super::poe_ninja_types::Overview;
use super::price_entry::PriceEntry;
use super::price_provider_trait::PriceProvider;
use crate::rate_limit::clock::Clock;
use crate::AppError;
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

/// Cache TTL bounds in minutes (pob-ai has no TTL setting; also guards `ttl * 60_000` overflow).
const MIN_TTL_MIN: u64 = 5;
const MAX_TTL_MIN: u64 = 1440;
/// Default overview TTL for pob-ai (prices only steer budget tiers).
pub const DEFAULT_TTL_MIN: u64 = 60;

pub const NINJA_BASE_URL: &str = "https://poe.ninja";
const OVERVIEW_PATH: &str = "/poe2/api/economy/exchange/current/overview";

fn ttl_min_to_ms(ttl_min: u64) -> u64 {
    ttl_min.clamp(MIN_TTL_MIN, MAX_TTL_MIN) * 60_000
}

pub struct PoeNinjaProvider {
    client: reqwest::Client,
    base_url: String,
    cache_root: PathBuf,
    clock: Arc<dyn Clock>,
    /// Live-adjustable (Settings); always within the clamped range.
    ttl_ms: AtomicU64,
    mem: Mutex<HashMap<(String, String), CachedOverview>>,
    /// Max 1 concurrent poe.ninja request (also single-flights identical lookups).
    gate: tokio::sync::Mutex<()>,
}

impl PoeNinjaProvider {
    pub fn new(
        client: reqwest::Client,
        base_url: impl Into<String>,
        cache_root: PathBuf,
        clock: Arc<dyn Clock>,
        ttl_min: u64,
    ) -> Self {
        Self {
            client,
            base_url: base_url.into(),
            cache_root,
            clock,
            ttl_ms: AtomicU64::new(ttl_min_to_ms(ttl_min)),
            mem: Mutex::new(HashMap::new()),
            gate: tokio::sync::Mutex::new(()),
        }
    }

    fn ttl_ms(&self) -> u64 {
        self.ttl_ms.load(Ordering::Relaxed)
    }

    /// Apply a new cache TTL immediately (clamped to the allowed range).
    pub fn set_ttl_min(&self, ttl_min: u64) {
        self.ttl_ms.store(ttl_min_to_ms(ttl_min), Ordering::Relaxed);
    }

    fn fresh_from_memory(&self, key: &(String, String)) -> Option<CachedOverview> {
        let now = self.clock.now_ms();
        let mem = self.mem.lock().unwrap_or_else(|e| e.into_inner());
        mem.get(key)
            .filter(|c| c.is_fresh(now, self.ttl_ms()))
            .cloned()
    }

    async fn fetch(&self, league: &str, overview: &str) -> Result<CachedOverview, AppError> {
        crate::http_client::log_outbound_request("ninja");
        let resp = self
            .client
            .get(format!("{}{OVERVIEW_PATH}", self.base_url))
            .query(&[("league", league), ("type", overview)])
            .send()
            .await
            .map_err(|e| AppError::Network {
                message: e.to_string(),
            })?;
        let status = resp.status();
        if !status.is_success() {
            return Err(AppError::Upstream {
                status: status.as_u16(),
                message: "poe.ninja overview request failed".into(),
            });
        }
        let body = resp.text().await.map_err(|e| AppError::Network {
            message: e.to_string(),
        })?;
        let parsed: Overview = serde_json::from_str(&body).map_err(|e| AppError::Parse {
            message: format!("poe.ninja schema: {e}"),
        })?;
        let now = self.clock.now_ms();
        Ok(CachedOverview {
            fetched_at_ms: now,
            entries: parsed.into_entries(now),
        })
    }

    /// Returns (overview data, stale). Order: memory -> disk (fresh) -> network -> stale -> Err.
    async fn overview(
        &self,
        league: &str,
        overview: &str,
    ) -> Result<(CachedOverview, bool), AppError> {
        let key = (league.to_string(), overview.to_string());
        if let Some(c) = self.fresh_from_memory(&key) {
            return Ok((c, false));
        }
        let _permit = self.gate.lock().await;
        // Another waiter may have filled the cache while we queued.
        if let Some(c) = self.fresh_from_memory(&key) {
            return Ok((c, false));
        }
        let disk_copy = disk::load(&self.cache_root, league, overview);
        if let Some(c) = disk_copy
            .as_ref()
            .filter(|c| c.is_fresh(self.clock.now_ms(), self.ttl_ms()))
        {
            self.remember(key, c.clone());
            return Ok((c.clone(), false));
        }
        match self.fetch(league, overview).await {
            Ok(c) => {
                if let Err(e) = disk::save(&self.cache_root, league, overview, &c) {
                    log::warn!("price cache write failed: {e}");
                }
                self.remember(key, c.clone());
                Ok((c, false))
            }
            Err(err) => {
                log::warn!("poe.ninja fetch failed ({overview}): {err}");
                // Stale fallback: newest of disk copy / (expired) memory copy.
                let mem_copy = self
                    .mem
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .get(&key)
                    .cloned();
                match disk_copy
                    .into_iter()
                    .chain(mem_copy)
                    .max_by_key(|c| c.fetched_at_ms)
                {
                    Some(c) => Ok((c, true)),
                    None => Err(err),
                }
            }
        }
    }

    fn remember(&self, key: (String, String), c: CachedOverview) {
        self.mem
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .insert(key, c);
    }
}

impl PriceProvider for PoeNinjaProvider {
    async fn lookup(
        &self,
        league: &str,
        category: &str,
        name: &str,
    ) -> Result<Option<PriceEntry>, AppError> {
        let Some(ty) = overview_type(category) else {
            return Ok(None);
        };
        let (data, stale) = self.overview(league, ty).await?;
        let found = data.entries.iter().find(|e| e.name == name).or_else(|| {
            data.entries
                .iter()
                .find(|e| e.name.eq_ignore_ascii_case(name))
        });
        Ok(found.map(|e| PriceEntry { stale, ..e.clone() }))
    }
}
