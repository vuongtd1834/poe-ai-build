//! Phase 3 criterion: the full PoB data dump finishes under 300 s, and the single-flight cache
//! serves repeat loads from memory and from disk without running the worker again. Gated on
//! the PoB source like the other real-PoB tests. Timings are printed (run with `--nocapture`).

mod common;

use std::time::Instant;

use pob_ai::pob_data::data_dump_cache::DataDumpCache;
use pob_ai::pob_data::data_dump_types::DataDump;
use serde_json::json;

const DUMP_BUDGET_SECS: f64 = 300.0;

#[test]
fn full_dump_is_under_budget_and_cache_avoids_reloading() {
    let Some(mut w) = common::spawn_worker() else {
        eprintln!("SKIP: no PoB source");
        return;
    };
    let dir = tempfile::tempdir().unwrap();
    let cache = DataDumpCache::new(Some(dir.path().to_path_buf()));
    let key = "pinned/Sorceress";

    let t0 = Instant::now();
    let first = cache
        .get_or_load(key, || {
            w.call_typed::<DataDump>("dump_data", json!({}))
                .map_err(|e| e.to_string())
        })
        .unwrap();
    let dump_secs = t0.elapsed().as_secs_f64();
    eprintln!(
        "dump_data: {dump_secs:.2} s ({} nodes, {} classes, {} gems)",
        first.tree.nodes.len(),
        first.tree.classes.len(),
        first.gems.len()
    );
    assert!(
        dump_secs < DUMP_BUDGET_SECS,
        "dump took {dump_secs:.1} s, budget {DUMP_BUDGET_SECS} s"
    );
    assert!(!first.tree.nodes.is_empty(), "tree dump is empty");
    assert!(!first.gems.is_empty(), "gem dump is empty");

    // Memory hit: the loader must not run (a panic here means the cache re-dumped).
    let t1 = Instant::now();
    let hit = cache
        .get_or_load(key, || {
            Err::<DataDump, _>("memory hit must not load".to_string())
        })
        .unwrap();
    eprintln!("memory hit: {:.3} ms", t1.elapsed().as_secs_f64() * 1e3);
    assert_eq!(hit.tree.nodes.len(), first.tree.nodes.len());

    // Disk hit after a restart: same key, fresh cache object, loader must not run.
    let restarted = DataDumpCache::new(Some(dir.path().to_path_buf()));
    let t2 = Instant::now();
    let disk = restarted
        .get_or_load(key, || {
            Err::<DataDump, _>("disk hit must not load".to_string())
        })
        .unwrap();
    eprintln!("disk hit: {:.3} ms", t2.elapsed().as_secs_f64() * 1e3);
    assert_eq!(disk.tree.nodes.len(), first.tree.nodes.len());
    assert_eq!(disk.gems.len(), first.gems.len());
}
