//! End-to-end eval benchmark for the three PoB calc paths (audit A12).
//! An "eval" = apply one passive-node change + calc + read stats + revert/re-sync.

use std::collections::BTreeMap;
use std::time::Instant;

use mlua::{Function, Lua, Result as LuaResult, Table};
use serde::Serialize;

pub type Stats = BTreeMap<String, f64>;

#[derive(Debug, Serialize)]
pub struct PathTiming {
    pub path: String,
    pub iterations: usize,
    pub mean_ms: f64,
    pub p50_ms: f64,
    pub p95_ms: f64,
    pub max_ms: f64,
    pub first_call_ms: f64,
    pub stats: Stats,
}

/// Lua functions in the `spike` table that implement each path.
pub const PATHS: [(&str, &str); 4] = [
    ("1_onframe_mutate_revert", "eval_onframe"),
    ("2_direct_initenv_perform", "eval_direct"),
    ("3a_misc_calculator", "eval_misc"),
    ("3b_misc_calculator_accelerated", "eval_misc_fast"),
];

pub fn spike_fn(lua: &Lua, name: &str) -> LuaResult<Function> {
    lua.globals().get::<Table>("spike")?.get::<Function>(name)
}

pub fn table_to_stats(t: Table) -> LuaResult<Stats> {
    t.pairs::<String, f64>().collect()
}

/// Time `iterations` calls of one path (after one untimed warm-up call).
pub fn bench_path(lua: &Lua, label: &str, fn_name: &str, iterations: usize) -> LuaResult<PathTiming> {
    let f = spike_fn(lua, fn_name)?;
    let t0 = Instant::now();
    let stats = table_to_stats(f.call::<Table>(())?)?;
    let first_call_ms = t0.elapsed().as_secs_f64() * 1000.0;

    let mut samples = Vec::with_capacity(iterations);
    for _ in 0..iterations {
        let t = Instant::now();
        f.call::<Table>(())?;
        samples.push(t.elapsed().as_secs_f64() * 1000.0);
    }
    samples.sort_by(|a, b| a.total_cmp(b));
    let pct = |p: f64| samples[((samples.len() as f64 - 1.0) * p).round() as usize];
    Ok(PathTiming {
        path: label.to_string(),
        iterations,
        mean_ms: samples.iter().sum::<f64>() / samples.len().max(1) as f64,
        p50_ms: pct(0.50),
        p95_ms: pct(0.95),
        max_ms: *samples.last().unwrap_or(&0.0),
        first_call_ms,
        stats,
    })
}

/// Max relative difference between two stat sets over keys both contain.
pub fn max_relative_diff(a: &Stats, b: &Stats) -> (f64, String) {
    let mut worst = (0.0, String::new());
    for (k, va) in a {
        if let Some(vb) = b.get(k) {
            let denom = va.abs().max(vb.abs()).max(1e-9);
            let d = (va - vb).abs() / denom;
            if d > worst.0 {
                worst = (d, k.clone());
            }
        }
    }
    worst
}

/// Keys present in exactly one of the two stat sets (silently skipped by the diff).
pub fn key_mismatch(a: &Stats, b: &Stats) -> Vec<String> {
    a.keys().filter(|k| !b.contains_key(*k)).chain(b.keys().filter(|k| !a.contains_key(*k))).cloned().collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn relative_diff_picks_worst_key() {
        let a: Stats = [("Life".into(), 100.0), ("TotalDPS".into(), 1000.0)].into();
        let b: Stats = [("Life".into(), 101.0), ("TotalDPS".into(), 1000.0), ("Mana".into(), 5.0)].into();
        let (d, k) = max_relative_diff(&a, &b);
        assert_eq!(k, "Life");
        assert!((d - 1.0 / 101.0).abs() < 1e-12);
        assert_eq!(key_mismatch(&a, &b), vec!["Mana".to_string()]);
    }
}
