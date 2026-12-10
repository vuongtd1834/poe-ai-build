//! Skeleton build time (phase 4 target: < 50 ms excluding PoB). Measures the planning part
//! (gem plan, main + ascendancy tree plans, attribute solve) on the real dump and tree, and
//! the full `build_skeleton` including worker commits for reference. Timing is printed; the
//! assertion is on the planning median only (worker time depends on the machine).

mod common;

use std::collections::BTreeSet;
use std::time::{Duration, Instant};

use pob_ai::build_engine::attribute_solver::{solve_attributes, AttributeInput};
use pob_ai::build_engine::budget_tiers::Tier;
use pob_ai::build_engine::combo_types::ComboSpec;
use pob_ai::build_engine::enumerate_combos::enumerate_combos;
use pob_ai::build_engine::gem_planner::{plan_main_group, GroupLevels};
use pob_ai::build_engine::node_valuation::NodeValuation;
use pob_ai::build_engine::skeleton_builder::{build_skeleton, class_primary, SkeletonOptions};
use pob_ai::build_engine::tree_pathing::{plan_tree, TreePlanRequest};
use pob_ai::optimizer::build_session::BuildSession;
use pob_ai::pob_data::data_dump_types::{BuildInfo, DataDump};
use pob_ai::pob_data::tree_graph::TreeGraph;
use pob_ai::pob_worker::build_ops::Attr;

const PLAN_TARGET: Duration = Duration::from_millis(50);
const RUNS: usize = 5;

/// Everything the skeleton planner computes, without any worker commit.
fn plan_only(
    dump: &DataDump,
    g: &TreeGraph,
    combo: &ComboSpec,
    tier: Tier,
    info: &BuildInfo,
) -> Result<(), String> {
    plan_main_group(
        &dump.gems,
        &combo.main_skill,
        &combo.damage_tags,
        GroupLevels::for_tier(tier.params()),
    )?;
    let valuation = NodeValuation::for_combo(combo);
    let value = |id: u32| g.node(id).map(|n| valuation.value(n)).unwrap_or(0.0);
    let allocated: BTreeSet<u32> = info.allocated.iter().copied().collect();
    let main = TreePlanRequest {
        targets: &[],
        value: &value,
        budget: info.points_available.saturating_sub(info.points_used),
        ascendancy: None,
        max_fill_path: 4,
    };
    let _ = plan_tree(g, &allocated, &main);
    let asc = TreePlanRequest {
        targets: &[],
        value: &value,
        budget: info
            .ascendancy_points_available
            .saturating_sub(info.ascendancy_points_used),
        ascendancy: Some(&combo.ascendancy),
        max_fill_path: 3,
    };
    let _ = plan_tree(g, &allocated, &asc);
    // Attribute solve on the current attribute nodes (totals are not known without a calc,
    // so this times the solver's own work only).
    let nodes: Vec<(u32, Attr)> = info.attrs.iter().map(|c| (c.node, c.attr)).collect();
    let _ = solve_attributes(&AttributeInput {
        nodes: &nodes,
        totals: [0.0; 3],
        reqs: [0.0; 3],
        bonus: 5.0,
        primary: class_primary(dump, &combo.class_name),
    });
    Ok(())
}

fn percentile(sorted: &[Duration], p: f64) -> Duration {
    let idx = ((sorted.len() as f64 - 1.0) * p).round() as usize;
    sorted[idx]
}

#[test]
fn skeleton_planning_fits_the_50ms_target_on_real_dump() {
    let Some(mut w) = common::spawn_worker() else {
        return;
    };
    w.new_build("Sorceress", "", 92).unwrap();
    let dump = w.dump().unwrap();
    let g = TreeGraph::new(&dump.tree);
    let tier = Tier::Endgame;

    let mut plan_times = Vec::new();
    let mut full_times = Vec::new();
    for class in ["Sorceress", "Ranger", "Warrior", "Monk"] {
        for combo in enumerate_combos(&dump, class, 3) {
            w.new_build(
                &combo.class_name,
                &combo.ascendancy,
                tier.params().character_level,
            )
            .unwrap();
            let info = w.info().unwrap();
            for _ in 0..RUNS {
                let t = Instant::now();
                plan_only(&dump, &g, &combo, tier, &info).unwrap();
                plan_times.push(t.elapsed());
            }
            let t = Instant::now();
            build_skeleton(
                &mut w,
                &combo,
                &dump,
                &g,
                &SkeletonOptions {
                    tier,
                    profile: "bossing".into(),
                },
            )
            .unwrap();
            full_times.push(t.elapsed());
        }
    }

    plan_times.sort();
    full_times.sort();
    eprintln!(
        "planning (excl. PoB, {} runs): median {:?}, p95 {:?}, max {:?}",
        plan_times.len(),
        percentile(&plan_times, 0.5),
        percentile(&plan_times, 0.95),
        plan_times.last().unwrap()
    );
    eprintln!(
        "full skeleton incl. PoB ({} builds): median {:?}, p95 {:?}, max {:?}",
        full_times.len(),
        percentile(&full_times, 0.5),
        percentile(&full_times, 0.95),
        full_times.last().unwrap()
    );
    let median = percentile(&plan_times, 0.5);
    assert!(
        median < PLAN_TARGET,
        "planning median {median:?} exceeds the {PLAN_TARGET:?} target"
    );
}

/// Median of `RUNS` timings of `f` (each run starts from the same state).
fn median_of(mut f: impl FnMut()) -> Duration {
    let mut times: Vec<Duration> = (0..RUNS)
        .map(|_| {
            let t = Instant::now();
            f();
            t.elapsed()
        })
        .collect();
    times.sort();
    times[RUNS / 2]
}

#[test]
fn planning_breakdown_per_stage_on_real_dump() {
    let Some(mut w) = common::spawn_worker() else {
        return;
    };
    w.new_build("Sorceress", "", 92).unwrap();
    let dump = w.dump().unwrap();
    let g = TreeGraph::new(&dump.tree);
    let tier = Tier::Endgame;
    let combo = enumerate_combos(&dump, "Sorceress", 1).remove(0);
    w.new_build(
        &combo.class_name,
        &combo.ascendancy,
        tier.params().character_level,
    )
    .unwrap();
    let info = w.info().unwrap();
    let allocated: BTreeSet<u32> = info.allocated.iter().copied().collect();
    let valuation = NodeValuation::for_combo(&combo);
    let value = |id: u32| g.node(id).map(|n| valuation.value(n)).unwrap_or(0.0);
    let main_budget = info.points_available.saturating_sub(info.points_used);

    let gems = median_of(|| {
        plan_main_group(
            &dump.gems,
            &combo.main_skill,
            &combo.damage_tags,
            GroupLevels::for_tier(tier.params()),
        )
        .unwrap();
    });
    let main_tree = median_of(|| {
        let req = TreePlanRequest {
            targets: &[],
            value: &value,
            budget: main_budget,
            ascendancy: None,
            max_fill_path: 4,
        };
        plan_tree(&g, &allocated, &req);
    });
    let asc_tree = median_of(|| {
        let req = TreePlanRequest {
            targets: &[],
            value: &value,
            budget: info
                .ascendancy_points_available
                .saturating_sub(info.ascendancy_points_used),
            ascendancy: Some(&combo.ascendancy),
            max_fill_path: 3,
        };
        plan_tree(&g, &allocated, &req);
    });
    eprintln!(
        "{}: budget main {main_budget} pts, nodes {}, allocated {}",
        combo.combo_id,
        g.nodes().count(),
        allocated.len()
    );
    eprintln!("stage medians: gems {gems:?}, main tree {main_tree:?}, asc tree {asc_tree:?}");
}
