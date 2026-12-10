//! Phase 3 criterion: 1000 mixed fast/snapshot evals through `PooledBuildSession` against real
//! PoB cause no drift. Every health check (one per `CHECK_EVERY` evals) must pass, every
//! candidate must evaluate, both paths must be exercised, and the committed build must still
//! fingerprint the same at the end. Gated on the PoB source like the other real-PoB tests.

mod common;

use std::collections::BTreeSet;
use std::path::PathBuf;
use std::sync::Arc;

use pob_ai::optimizer::build_session::BuildSession;
use pob_ai::optimizer::pooled_build_session::{fingerprint_matches, PooledBuildSession};
use pob_ai::pob_data::tree_graph::TreeGraph;
use pob_ai::pob_worker::build_ops::{Attr, BuildOp, GemSpec};
use pob_ai::pob_worker::job_env::JobEnv;
use pob_ai::pob_worker::worker_pool::{PoolConfig, WorkerPool};

const EVALS: usize = 1000;

fn spark_group() -> BuildOp {
    BuildOp::SetSkillGroup {
        index: 1,
        gems: vec![GemSpec {
            id: None,
            name: "Spark".into(),
            level: 20,
            quality: 0,
        }],
        main: true,
        include_in_full_dps: true,
    }
}

/// Nearest reachable notables (by path length, then id), with their paths.
fn nearest_notables(g: &TreeGraph, allocated: &BTreeSet<u32>, n: usize) -> Vec<Vec<u32>> {
    let reach = g.reach(allocated);
    let mut found: Vec<(u32, u32)> = g
        .nodes()
        .filter(|node| node.kind == "Notable" && node.ascendancy.is_none())
        .filter_map(|node| reach.distance(node.id).map(|d| (d, node.id)))
        .collect();
    found.sort();
    found
        .into_iter()
        .take(n)
        .filter_map(|(_, id)| reach.path_to(id))
        .collect()
}

#[test]
fn thousand_mixed_evals_through_pooled_session_cause_no_drift() {
    let Some(root) = common::pob_root() else {
        eprintln!("SKIP: no PoB source");
        return;
    };
    let exe = PathBuf::from(env!("CARGO_BIN_EXE_pob-ai"));
    let pool = WorkerPool::new(
        JobEnv::for_source_dir(root, exe, false),
        PoolConfig::with_size(1),
    );
    let mut s = PooledBuildSession::new(Arc::clone(&pool));
    s.new_build("Sorceress", "Stormweaver", 90).unwrap();
    let committed = s.commit(&[spark_group()]).unwrap();

    let g = TreeGraph::new(&s.dump().unwrap().tree);
    let info = s.info().unwrap();
    let allocated: BTreeSet<u32> = info.allocated.iter().copied().collect();
    let paths = nearest_notables(&g, &allocated, 8);
    assert!(
        paths.len() >= 4,
        "need reachable notables, got {}",
        paths.len()
    );
    // Fast path: one tree alloc per candidate. Snapshot path: SetLevel (not a fast op).
    let fast: Vec<Vec<BuildOp>> = paths
        .iter()
        .map(|p| vec![g.alloc_op(p, Attr::Int)])
        .collect();
    let snap = vec![vec![BuildOp::SetLevel { level: 91 }]];

    let (mut n_fast, mut n_snap) = (0usize, 0usize);
    for i in 0..EVALS {
        let res = if i % 2 == 0 {
            s.eval(std::slice::from_ref(&fast[(i / 2) % fast.len()]))
        } else {
            s.eval(&snap)
        }
        .unwrap_or_else(|e| panic!("eval {i} failed (health check drift?): {e}"));
        assert_eq!(res.len(), 1, "eval {i}");
        assert!(res[0].error.is_none(), "eval {i}: {:?}", res[0].error);
        match res[0].path.as_str() {
            "fast" => n_fast += 1,
            "snapshot" => n_snap += 1,
            other => panic!("eval {i}: unexpected path {other}"),
        }
    }
    assert_eq!(n_fast, EVALS / 2, "fast path count");
    assert_eq!(n_snap, EVALS / 2, "snapshot path count");
    assert_eq!(pool.live(), 1, "healthy worker never recycled");

    let end = s.calc().unwrap();
    assert!(
        fingerprint_matches(&committed, &end),
        "committed build drifted after {EVALS} mixed evals:\n{committed:?}\n{end:?}"
    );
}
