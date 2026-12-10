//! `GET /api/trade2/data/leagues` -> poe2 leagues, cached 24h in memory and on disk.
//! Shape (verified live): `{"result":[{"id","realm","text"}]}`.
use super::trade_response_types::{League, LeaguesWire};
use super::upstream_error_mapper::map_parse_error;
use super::{TradeClient, KEY_DATA};
use crate::AppError;
use serde::{Deserialize, Serialize};

pub const LEAGUES_FILE_NAME: &str = "leagues.json";
pub const LEAGUES_TTL_MS: u64 = 24 * 60 * 60 * 1000;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LeagueCache {
    pub fetched_at_ms: u64,
    pub leagues: Vec<League>,
}

impl LeagueCache {
    fn fresh(&self, now: u64) -> bool {
        self.fetched_at_ms.saturating_add(LEAGUES_TTL_MS) > now
    }
}

impl TradeClient {
    /// `force` skips fresh caches (Settings "Reload") but still goes through the limiter.
    /// Empty results are never cached; fetch failures fall back to any previously known list.
    pub async fn leagues(&self, force: bool) -> Result<Vec<League>, AppError> {
        let now = self.clock.now_ms();
        let known = self.known_leagues();
        if !force {
            if let Some(c) = known.as_ref().filter(|c| c.fresh(now)) {
                return Ok(c.leagues.clone());
            }
        }
        match self.fetch_leagues().await {
            Ok(leagues) if leagues.is_empty() => Ok(known.map(|c| c.leagues).unwrap_or_default()),
            Ok(leagues) => {
                let ids: Vec<&str> = leagues.iter().map(|l| l.id.as_str()).collect();
                log::info!("leagues fetched: {ids:?}");
                let cache = LeagueCache {
                    fetched_at_ms: now,
                    leagues: leagues.clone(),
                };
                self.write_leagues_file(&cache);
                *self.leagues.lock().unwrap_or_else(|e| e.into_inner()) = Some(cache);
                Ok(leagues)
            }
            // Rate-limited: keep the stale list usable unless the user forced a reload
            // (then surface the lock so Reload shows why nothing changed).
            Err(AppError::RateLimited { .. }) if !force && known.is_some() => {
                Ok(known.map(|c| c.leagues).unwrap_or_default())
            }
            Err(e @ AppError::RateLimited { .. }) => Err(e),
            Err(e) => match known {
                Some(c) => {
                    log::warn!("leagues fetch failed, using stale list: {e}");
                    Ok(c.leagues)
                }
                None => Err(e),
            },
        }
    }

    /// Newest of memory / disk copy (any age, never empty).
    fn known_leagues(&self) -> Option<LeagueCache> {
        let mem = self
            .leagues
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone();
        mem.into_iter()
            .chain(self.read_leagues_file())
            .filter(|c| !c.leagues.is_empty())
            .max_by_key(|c| c.fetched_at_ms)
    }

    async fn fetch_leagues(&self) -> Result<Vec<League>, AppError> {
        let url = format!("{}/api/trade2/data/leagues", self.base_url);
        let body = self.send(KEY_DATA, self.http.get(url)).await?;
        let wire: LeaguesWire =
            serde_json::from_str(&body).map_err(|e| map_parse_error("leagues response", e))?;
        Ok(wire
            .result
            .into_iter()
            .filter(|l| l.realm.as_deref().is_none_or(|r| r == "poe2"))
            .map(League::from)
            .collect())
    }

    fn read_leagues_file(&self) -> Option<LeagueCache> {
        let text = std::fs::read_to_string(self.leagues_file.as_ref()?).ok()?;
        serde_json::from_str(&text).ok()
    }

    fn write_leagues_file(&self, cache: &LeagueCache) {
        let Some(path) = &self.leagues_file else {
            return;
        };
        if let Err(e) = crate::fs_atomic::write_json_atomic(path, cache) {
            log::warn!("trade: failed to write leagues cache: {e}");
        }
    }
}
