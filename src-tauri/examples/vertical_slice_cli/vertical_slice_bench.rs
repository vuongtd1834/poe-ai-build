//! `--bench`: eval cost on the current (item-equipped, optimized) build — phase 1 step 10.
//! Fast path: tree-add candidates in batches of 1/8/32. Snapshot path: level-change
//! candidates (not overridable). Reports ms per candidate, end to end incl. RPC.
//! One sample per RPC call (batch wall time / batch size): for batch 1 the p95 is a real
//! per-candidate p95; for larger batches it is the p95 of batch averages (review M5).

use std::collections::BTreeSet;
use std::time::Instant;

use pob_ai::optimizer::build_session::BuildSession;
use pob_ai::pob_data::tree_graph::TreeGraph;
use pob_ai::pob_worker::build_ops::{Attr, BuildOp};
use pob_ai::pob_worker::worker_process::WorkerProcess;
use serde_json::{json, Value as Json};

fn stats_ms(mut v: Vec<f64>) -> Json {
    v.sort_by(f64::total_cmp);
    let mean = v.iter().sum::<f64>() / v.len().max(1) as f64;
    let p95 = v
        .get(((v.len() as f64) * 0.95).ceil() as usize - 1)
        .copied()
        .unwrap_or(0.0);
    json!({ "mean_ms": mean, "p95_ms": p95, "max_ms": v.last().copied().unwrap_or(0.0), "rpc_calls": v.len() })
}

fn time_batches(
    w: &mut WorkerProcess,
    cands: &[Vec<BuildOp>],
    reps: usize,
) -> Result<Json, Box<dyn std::error::Error>> {
    let mut per_eval = Vec::new();
    let mut paths = BTreeSet::new();
    for _ in 0..reps {
        let t = Instant::now();
        let res = w.eval_ops(cands)?;
        let ms = t.elapsed().as_secs_f64() * 1000.0 / cands.len() as f64;
        for r in &res {
            if let Some(e) = &r.error {
                return Err(format!("bench candidate failed: {e}").into());
            }
            paths.insert(r.path.clone());
        }
        per_eval.push(ms);
    }
    let mut out = stats_ms(per_eval);
    out["paths"] = json!(paths);
    Ok(out)
}

pub fn bench_current_build(
    w: &mut WorkerProcess,
    g: &TreeGraph,
) -> Result<Json, Box<dyn std::error::Error>> {
    let info = w.info()?;
    let alloc: BTreeSet<u32> = info.allocated.iter().copied().collect();
    let reach = g.reach(&alloc);
    let mut targets: Vec<(u32, u32)> = g
        .nodes()
        .filter(|n| n.kind == "Notable" && n.ascendancy.is_none())
        .filter_map(|n| reach.distance(n.id).map(|d| (d, n.id)))
        .collect();
    targets.sort();
    let fast: Vec<Vec<BuildOp>> = targets
        .iter()
        .take(32)
        .filter_map(|(_, id)| reach.path_to(*id))
        .map(|p| vec![g.alloc_op(&p, Attr::Int)])
        .collect();
    if fast.len() < 32 {
        return Err(format!("only {} reachable notables for the bench", fast.len()).into());
    }
    let snapshot: Vec<Vec<BuildOp>> = (0..8)
        .map(|i| vec![BuildOp::SetLevel { level: 85 + i }])
        .collect();
    let before = w.calc()?;
    let out = json!({
        "build_points_used": info.points_used,
        "fast_batch_1": time_batches(w, &fast[..1], 100)?,
        "fast_batch_8": time_batches(w, &fast[..8], 20)?,
        "fast_batch_32": time_batches(w, &fast[..32], 6)?,
        "snapshot_batch_1": time_batches(w, &snapshot[..1], 20)?,
        "snapshot_batch_8": time_batches(w, &snapshot, 3)?,
        "memory": w.call("memory", json!({}))?,
    });
    let after = w.calc()?;
    if before != after {
        return Err("bench changed the committed build".into());
    }
    Ok(out)
}
