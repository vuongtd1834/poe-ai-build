//! Shared helpers for tests that need the pinned PoB source.
//!
//! Gated on `POB_SRC_DIR` (falls back to the spike checkout in dev); tests that need
//! PoB print a skip notice and pass when neither exists (CI fetches the pin in phase 3).

#![allow(dead_code)]

pub mod synthetic_pob_zip;

use std::collections::BTreeMap;
use std::path::PathBuf;

use pob_ai::pob_worker::rpc_protocol::StatsSummary;
use pob_ai::pob_worker::worker_process::{WorkerProcess, WorkerSpawnConfig};

pub fn pob_root() -> Option<PathBuf> {
    let from_env = std::env::var_os("POB_SRC_DIR").map(PathBuf::from);
    let dev =
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../spike/pob-headless-spike/pob-src/pob");
    from_env
        .or(Some(dev))
        .filter(|p| p.join("src/Launch.lua").is_file())
}

/// Worker running the crate's own binary; `None` (skip) without PoB source.
pub fn spawn_worker() -> Option<WorkerProcess> {
    let Some(root) = pob_root() else {
        eprintln!("SKIP: POB_SRC_DIR not set and no spike checkout");
        return None;
    };
    let cfg = WorkerSpawnConfig {
        exe: PathBuf::from(env!("CARGO_BIN_EXE_pob-ai")),
        pob_root: root,
        show_log: false,
    };
    Some(WorkerProcess::spawn(&cfg).expect("worker spawn"))
}

/// Largest relative difference over the union of keys (missing key or NaN counts as 1.0).
pub fn max_rel_diff(a: &StatsSummary, b: &StatsSummary) -> (f64, String) {
    let mut keys: BTreeMap<&str, ()> = a.stats.keys().map(|k| (k.as_str(), ())).collect();
    keys.extend(b.stats.keys().map(|k| (k.as_str(), ())));
    let mut worst = (0.0, String::new());
    for k in keys.keys() {
        let d = match (a.stats.get(*k), b.stats.get(*k)) {
            (Some(x), Some(y)) if x.is_finite() && y.is_finite() => {
                let scale = x.abs().max(y.abs()).max(1e-9);
                (x - y).abs() / scale
            }
            _ => 1.0,
        };
        if d > worst.0 {
            worst = (d, (*k).to_string());
        }
    }
    worst
}
