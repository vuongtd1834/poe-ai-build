//! Golden skeletons (phase 4 success criterion): the top enumerated combos of several classes
//! (spell, bow, mace, quarterstaff builds) give a valid endgame skeleton on the pinned PoB:
//! no attribute / spirit / weapon / unsupported-support warning after the attribute solver.

mod common;

use pob_ai::build_engine::budget_tiers::Tier;
use pob_ai::build_engine::enumerate_combos::enumerate_combos;
use pob_ai::build_engine::scoring_profiles::is_valid;
use pob_ai::build_engine::skeleton_builder::{build_skeleton, SkeletonOptions};
use pob_ai::optimizer::build_session::BuildSession;
use pob_ai::pob_data::tree_graph::TreeGraph;

const CLASSES: [&str; 4] = ["Sorceress", "Ranger", "Warrior", "Monk"];
const PER_CLASS: usize = 3;

#[test]
fn top_combos_of_four_classes_build_valid_endgame_skeletons() {
    let Some(mut w) = common::spawn_worker() else {
        return;
    };
    w.new_build("Sorceress", "", 90).unwrap();
    let dump = w.dump().unwrap();
    let g = TreeGraph::new(&dump.tree);
    let opts = SkeletonOptions::default();
    let mut failures = Vec::new();
    for class in CLASSES {
        let combos = enumerate_combos(&dump, class, PER_CLASS);
        assert_eq!(combos.len(), PER_CLASS, "{class}: too few combos");
        for combo in &combos {
            let t = std::time::Instant::now();
            match build_skeleton(&mut w, combo, &dump, &g, &opts) {
                Ok(sk) if is_valid(&sk.stats) => {
                    eprintln!(
                        "{} ok: dps {:.0}, {} ms",
                        combo.combo_id,
                        sk.stats.dps,
                        t.elapsed().as_millis()
                    );
                    assert!(sk.stats.dps > 0.0, "{}: no damage", combo.combo_id);
                }
                Ok(sk) => failures.push(format!("{}: {:?}", combo.combo_id, sk.stats.warnings)),
                Err(e) => failures.push(format!("{}: {e}", combo.combo_id)),
            }
        }
    }
    assert!(
        failures.is_empty(),
        "invalid skeletons:\n{}",
        failures.join("\n")
    );
}

/// Review H2: league start uses the same (high-level) bases, so attribute requirements stay
/// high while points drop; check spell, bow and mace builds, valid at every tier, and the
/// resists hold (review H1: resist lines are not scaled down).
#[test]
fn every_tier_builds_a_valid_skeleton_for_three_classes() {
    let Some(mut w) = common::spawn_worker() else {
        return;
    };
    w.new_build("Sorceress", "", 90).unwrap();
    let dump = w.dump().unwrap();
    let g = TreeGraph::new(&dump.tree);
    let mut failures = Vec::new();
    for class in ["Sorceress", "Ranger", "Warrior"] {
        let combo = enumerate_combos(&dump, class, 1).remove(0);
        let mut dps = Vec::new();
        for tier in Tier::ALL {
            let opts = SkeletonOptions {
                tier,
                profile: "bossing".into(),
            };
            let sk = build_skeleton(&mut w, &combo, &dump, &g, &opts).unwrap();
            let min_res = tier.params().min_elemental_res;
            let res_ok = ["FireResist", "ColdResist", "LightningResist"]
                .iter()
                .all(|r| sk.stats.stat(r) >= min_res);
            if !is_valid(&sk.stats) || !res_ok {
                failures.push(format!(
                    "{} {tier:?}: res ok {res_ok}, warnings {:?}",
                    combo.combo_id, sk.stats.warnings
                ));
            }
            dps.push(sk.stats.dps);
        }
        // League start fights a standard boss, the other tiers a pinnacle boss: compare
        // tiers on the same enemy only.
        if !(dps[1] < dps[2] && dps[2] < dps[3]) {
            failures.push(format!("{}: dps not rising {dps:?}", combo.combo_id));
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}
