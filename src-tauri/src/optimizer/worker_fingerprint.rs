//! Worker fingerprint (audit A14): the committed build's stable stats, compared after replays
//! and periodic health checks to detect a worker whose state drifted.
use super::build_session::EngineError;
use crate::pob_worker::rpc_protocol::StatsSummary;

/// Stats compared by the fingerprint (stable across recalcs; audit A14 risk note).
const FINGERPRINT_KEYS: [&str; 11] = [
    "Life",
    "EnergyShield",
    "Mana",
    "Spirit",
    "FireResist",
    "ColdResist",
    "LightningResist",
    "ChaosResist",
    "Str",
    "Dex",
    "Int",
];

/// Same stable stats (relative 1e-6): the worker computes what the committed build should give.
pub fn fingerprint_matches(a: &StatsSummary, b: &StatsSummary) -> bool {
    let close = |x: f64, y: f64| (x - y).abs() <= 1e-6 * x.abs().max(y.abs()).max(1.0);
    close(a.dps, b.dps)
        && FINGERPRINT_KEYS
            .iter()
            .all(|k| match (a.stats.get(*k), b.stats.get(*k)) {
                (Some(x), Some(y)) => close(*x, *y),
                (None, None) => true,
                _ => false,
            })
}

pub(super) fn fingerprint_error(message: &str) -> EngineError {
    EngineError::WorkerDirty(message.into())
}
