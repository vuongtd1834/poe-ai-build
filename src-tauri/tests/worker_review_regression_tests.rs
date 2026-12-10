//! Regression tests for the phase-1 review findings:
//! H1 gem names are not unique (resolve by id), H2 protocol errors poison the worker,
//! M4 snapshot-path evals (support swap, config, level) equal a real commit,
//! M6 the parent deletes the worker scratch dir.

mod common;

use pob_ai::build_engine::budget_tiers::Tier;
use pob_ai::build_engine::config_presets::preset_ops;
use pob_ai::build_engine::gem_planner::plan_main_group;

fn two_supports() -> pob_ai::build_engine::gem_planner::GroupLevels {
    pob_ai::build_engine::gem_planner::GroupLevels {
        supports: 2,
        active_level: 20,
        active_quality: 0,
    }
}

fn bossing_config_ops() -> Vec<pob_ai::pob_worker::build_ops::BuildOp> {
    preset_ops("bossing", Tier::Endgame)
}
use pob_ai::pob_data::data_dump_types::DataDump;
use pob_ai::pob_worker::build_ops::{BuildOp, GemSpec};
use pob_ai::pob_worker::worker_process::{WorkerError, WorkerProcess};
use serde_json::json;

fn group(gems: Vec<GemSpec>) -> BuildOp {
    BuildOp::SetSkillGroup {
        index: 1,
        gems,
        main: true,
        include_in_full_dps: true,
    }
}

fn fresh_spark_build(w: &mut WorkerProcess, plan: &[GemSpec]) {
    w.new_build("Sorceress", "Stormweaver", 90).unwrap();
    w.commit_ops(&[group(plan.to_vec())]).unwrap();
}

#[test]
fn duplicate_gem_names_resolve_by_id_and_ambiguous_names_are_rejected() {
    let Some(mut w) = common::spawn_worker() else {
        return;
    };
    w.new_build("Sorceress", "Stormweaver", 90).unwrap();
    let dump: DataDump = w.call_typed("dump_data", json!({})).unwrap();
    let bolts: Vec<_> = dump
        .gems
        .iter()
        .filter(|g| g.name == "Lightning Bolt")
        .collect();
    assert!(
        bolts.len() >= 2,
        "pin has duplicate 'Lightning Bolt' gems: {}",
        bolts.len()
    );

    let by_name = GemSpec {
        id: None,
        name: "Lightning Bolt".into(),
        level: 20,
        quality: 0,
    };
    let err = w
        .commit_ops(&[group(vec![by_name])])
        .unwrap_err()
        .to_string();
    assert!(err.contains("ambiguous gem name"), "{err}");
    assert!(!w.is_poisoned(), "an invalid op is not a protocol error");

    let plan = plan_main_group(&dump.gems, "Lightning Bolt", &[], two_supports()).unwrap();
    let id = plan.gems[0].id.clone().unwrap();
    assert!(
        !id.contains("Unique"),
        "planner picks the socketable gem, got {id}"
    );
    w.commit_ops(&[group(plan.gems.clone())]).unwrap();
    let code = w.export_code().unwrap();
    let reloaded = w.load_code(&code).unwrap();
    assert!(reloaded.dps > 0.0);
}

#[test]
fn snapshot_path_evals_match_real_commits() {
    let Some(mut w) = common::spawn_worker() else {
        return;
    };
    w.new_build("Sorceress", "Stormweaver", 90).unwrap();
    let dump: DataDump = w.call_typed("dump_data", json!({})).unwrap();
    let plan = plan_main_group(&dump.gems, "Spark", &[], two_supports()).unwrap();
    assert!(!plan.alternates.is_empty());
    let mut swapped = plan.gems.clone();
    swapped[1] = plan.alternates[0].clone();

    let cases: Vec<(&str, Vec<BuildOp>)> = vec![
        ("support swap", vec![group(swapped)]),
        ("config", bossing_config_ops()),
        ("level", vec![BuildOp::SetLevel { level: 70 }]),
        (
            "swap + level",
            vec![
                group(plan.gems[..1].to_vec()),
                BuildOp::SetLevel { level: 95 },
            ],
        ),
    ];
    for (label, ops) in cases {
        fresh_spark_build(&mut w, &plan.gems);
        let eval = w.eval_ops(std::slice::from_ref(&ops)).unwrap().remove(0);
        assert_eq!(eval.path, "snapshot", "{label}");
        let eval = eval
            .stats
            .unwrap_or_else(|| panic!("{label}: {:?}", eval.error));
        let committed = w.commit_ops(&ops).unwrap();
        let (d, key) = common::max_rel_diff(&eval, &committed);
        assert!(d <= 1e-9, "{label}: eval vs commit rel diff {d} on {key}");
        assert_eq!(eval.warnings, committed.warnings, "{label}");
    }
}

/// Snapshot evals of config ops (incl. vars with placeholders, review L11) leave the committed
/// build exactly as it was, and evaluating twice gives identical results.
#[test]
fn config_snapshot_evals_restore_the_committed_build_exactly() {
    let Some(mut w) = common::spawn_worker() else {
        return;
    };
    w.new_build("Sorceress", "Stormweaver", 90).unwrap();
    let dump: DataDump = w.call_typed("dump_data", json!({})).unwrap();
    let plan = plan_main_group(&dump.gems, "Spark", &[], two_supports()).unwrap();
    fresh_spark_build(&mut w, &plan.gems);
    let base = w.calc().unwrap();
    let mut ops = bossing_config_ops();
    ops.push(BuildOp::SetConfig {
        var: "multiplierCurrentEnergyShield".into(),
        value: json!(50),
    });
    ops.push(BuildOp::SetConfig {
        var: "buffOnslaught".into(),
        value: json!(true),
    });
    let first = w.eval_ops(std::slice::from_ref(&ops)).unwrap().remove(0);
    let first = first.stats.unwrap_or_else(|| panic!("{:?}", first.error));
    assert!(
        common::max_rel_diff(&first, &base).0 > 1e-6,
        "config ops change stats"
    );
    let after = w.calc().unwrap();
    let (d, key) = common::max_rel_diff(&base, &after);
    assert!(
        d <= 1e-12,
        "committed build changed after config eval: {d} on {key}"
    );
    let second = w.eval_ops(std::slice::from_ref(&ops)).unwrap().remove(0);
    assert_eq!(second.stats.as_ref(), Some(&first), "repeatable");
}

#[test]
fn protocol_errors_poison_the_worker_and_drop_removes_scratch() {
    let Some(mut w) = common::spawn_worker() else {
        return;
    };
    let scratch = w.scratch_dir().to_path_buf();
    assert!(scratch.is_dir());
    // The worker answers shutdown and exits: the next call sees a closed stream.
    w.call("shutdown", json!({})).unwrap();
    assert!(matches!(w.calc(), Err(WorkerError::Protocol(_))));
    assert!(w.is_poisoned());
    let again = w.calc().unwrap_err().to_string();
    assert!(again.contains("poisoned"), "{again}");
    drop(w);
    assert!(
        !scratch.exists(),
        "scratch dir left behind: {}",
        scratch.display()
    );
}
