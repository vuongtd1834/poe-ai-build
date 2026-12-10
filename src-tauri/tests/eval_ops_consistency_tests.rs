//! eval_ops correctness (audit A5, A12): for every op kind the fast path (calcFn override)
//! must equal the snapshot path (apply + recalc + restore) and the committed result, and
//! hundreds of evals must leave the committed build untouched.

mod common;

use std::collections::BTreeSet;

use pob_ai::pob_data::data_dump_types::{BuildInfo, DataDump};
use pob_ai::pob_data::tree_graph::TreeGraph;
use pob_ai::pob_worker::build_ops::{Attr, BuildOp, GemSpec};
use pob_ai::pob_worker::rpc_protocol::StatsSummary;
use pob_ai::pob_worker::worker_process::WorkerProcess;
use serde_json::json;

const TOL: f64 = 1e-9;

const TEST_HELMET: &str = "Rarity: RARE\nTest Crown\nKamasan Tiara\nItem Level: 82\nImplicits: 0\n+80 to maximum Energy Shield\n+40% to Lightning Resistance\n+30 to Intelligence";

/// Alloc op for `path` (seed side first); attribute nodes get `attr`.
fn alloc_op(g: &TreeGraph, path: &[u32], attr: Attr) -> BuildOp {
    g.alloc_op(path, attr)
}

fn setup(w: &mut WorkerProcess) -> (TreeGraph, BuildInfo) {
    w.new_build("Sorceress", "Stormweaver", 90).unwrap();
    let spark = BuildOp::SetSkillGroup {
        index: 1,
        gems: vec![GemSpec {
            id: None,
            name: "Spark".into(),
            level: 20,
            quality: 0,
        }],
        main: true,
        include_in_full_dps: true,
    };
    w.commit_ops(&[spark]).unwrap();
    let dump: DataDump = w.call_typed("dump_data", json!({})).unwrap();
    let info: BuildInfo = w.call_typed("info", json!({})).unwrap();
    (TreeGraph::new(&dump.tree), info)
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

fn assert_same(label: &str, a: &StatsSummary, b: &StatsSummary) {
    let (d, key) = common::max_rel_diff(a, b);
    assert!(d <= TOL, "{label}: rel diff {d} on {key}");
    assert_eq!(a.warnings, b.warnings, "{label}: warnings differ");
    assert_eq!(a.dps_source, b.dps_source, "{label}: dps source differs");
}

fn eval_both(
    w: &mut WorkerProcess,
    cands: &[Vec<BuildOp>],
) -> (Vec<StatsSummary>, Vec<StatsSummary>) {
    let fast = w.eval_ops(cands).unwrap();
    let snap: Vec<pob_ai::pob_worker::rpc_protocol::EvalResult> =
        pob_ai::pob_worker::rpc_protocol::lua_list(
            w.call(
                "eval_ops",
                json!({ "candidates": cands, "force_snapshot": true }),
            )
            .unwrap(),
        )
        .unwrap();
    let unwrap = |r: &pob_ai::pob_worker::rpc_protocol::EvalResult| {
        r.stats
            .clone()
            .unwrap_or_else(|| panic!("eval error: {:?}", r.error))
    };
    for r in &fast {
        assert_eq!(
            r.path, "fast",
            "candidate should take the fast path: {:?}",
            r.error
        );
    }
    (
        fast.iter().map(unwrap).collect(),
        snap.iter().map(unwrap).collect(),
    )
}

#[test]
fn fast_snapshot_and_commit_agree_for_every_fast_op_kind() {
    let Some(mut w) = common::spawn_worker() else {
        return;
    };
    let (g, info) = setup(&mut w);
    let allocated: BTreeSet<u32> = info.allocated.iter().copied().collect();
    let base = w.calc().unwrap();

    // Tree adds (attribute nodes on the paths as Int, then as Dex), an item swap.
    let paths = nearest_notables(&g, &allocated, 6);
    assert!(
        paths.len() >= 4,
        "need reachable notables, got {}",
        paths.len()
    );
    assert!(
        paths
            .iter()
            .flatten()
            .any(|id| g.node(*id).is_some_and(|n| n.is_attribute)),
        "test should cover attribute nodes on paths"
    );
    let mut cands: Vec<Vec<BuildOp>> = paths
        .iter()
        .map(|p| vec![alloc_op(&g, p, Attr::Int)])
        .collect();
    cands.push(vec![alloc_op(&g, &paths[0], Attr::Dex)]);
    cands.push(vec![BuildOp::SetItem {
        slot: "Helmet".into(),
        raw: TEST_HELMET.into(),
    }]);
    let (fast, snap) = eval_both(&mut w, &cands);
    let mut moved = 0;
    for (i, (f, s)) in fast.iter().zip(&snap).enumerate() {
        assert_same(&format!("candidate {i}"), f, s);
        if common::max_rel_diff(f, &base).0 > 0.0 {
            moved += 1;
        }
    }
    assert!(
        moved >= cands.len() - 1,
        "deltas must move stats (non-vacuous): {moved}/{}",
        cands.len()
    );

    // Commit candidate 0 for real: committed stats == its fast eval.
    let committed = w.commit_ops(&cands[0]).unwrap();
    assert_same("commit vs fast", &committed, &fast[0]);

    // Now dealloc the tail notable and flip one committed attribute node.
    let mut alloc_now: BTreeSet<u32> = allocated.clone();
    alloc_now.extend(paths[0].iter().copied());
    let leaf = *paths[0].last().unwrap();
    assert!(g.removable_leaves(&alloc_now).contains(&leaf));
    let mut more = vec![vec![BuildOp::Dealloc { nodes: vec![leaf] }]];
    if let Some(attr_node) = paths[0]
        .iter()
        .copied()
        .find(|id| g.node(*id).is_some_and(|n| n.is_attribute))
    {
        more.push(vec![BuildOp::SetAttr {
            node: attr_node,
            attr: Attr::Str,
        }]);
    }
    let (fast, snap) = eval_both(&mut w, &more);
    for (i, (f, s)) in fast.iter().zip(&snap).enumerate() {
        assert_same(&format!("post-commit candidate {i}"), f, s);
    }
}

#[test]
fn evals_never_drift_the_committed_build_and_bad_ops_are_isolated() {
    let Some(mut w) = common::spawn_worker() else {
        return;
    };
    let (g, info) = setup(&mut w);
    let allocated: BTreeSet<u32> = info.allocated.iter().copied().collect();
    let before = w.calc().unwrap();
    let paths = nearest_notables(&g, &allocated, 10);
    let mut cands: Vec<Vec<BuildOp>> = paths
        .iter()
        .map(|p| vec![alloc_op(&g, p, Attr::Int)])
        .collect();
    // Bad candidates: disconnected node, missing attr, unknown gem (snapshot path) -> per-candidate errors.
    let far = paths.last().unwrap().last().copied().unwrap();
    cands.push(vec![BuildOp::Alloc {
        nodes: vec![far],
        attrs: vec![],
    }]);
    cands.push(vec![BuildOp::SetSkillGroup {
        index: 2,
        gems: vec![GemSpec {
            id: None,
            name: "No Such Gem".into(),
            level: 1,
            quality: 0,
        }],
        main: false,
        include_in_full_dps: false,
    }]);
    for _ in 0..42 {
        let res = w.eval_ops(&cands).unwrap();
        assert_eq!(res.len(), cands.len());
        let errors: Vec<_> = res.iter().filter(|r| r.error.is_some()).collect();
        assert_eq!(
            errors.len(),
            2,
            "exactly the two bad candidates fail: {errors:?}"
        );
    }
    let after = w.calc().unwrap();
    assert_same(
        "committed build after 504 batched evals (plan: 500)",
        &before,
        &after,
    );
    // A commit that fails half way (valid alloc, then a bad gem) is rolled back completely.
    let mut bad_commit = cands[0].clone();
    bad_commit.push(cands.last().unwrap()[0].clone());
    let err = w.commit_ops(&bad_commit).unwrap_err().to_string();
    assert!(err.contains("unknown gem"), "{err}");
    assert_same(
        "committed build after failed commit",
        &before,
        &w.calc().unwrap(),
    );
    let info_after: BuildInfo = w.call_typed("info", json!({})).unwrap();
    assert_eq!(info_after.allocated, info.allocated);
    assert_eq!(info_after.skill_groups, 1);
}
