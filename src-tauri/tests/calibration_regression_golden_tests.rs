//! Calibration regression set (phase 6): the top enumerated combo of every class, endgame
//! skeleton on the bossing profile, must keep its combo id and score within a band of the
//! stored golden values. Engine changes that move scores on purpose regenerate the file:
//! `POBAI_REGEN_GOLDEN=1 cargo test --release --test calibration_regression_golden_tests`.

mod common;

use std::collections::BTreeMap;
use std::path::Path;

use pob_ai::build_engine::enumerate_combos::enumerate_combos;
use pob_ai::build_engine::scoring_profiles::{is_valid, ScoringProfile};
use pob_ai::build_engine::skeleton_builder::{build_skeleton, SkeletonOptions};
use pob_ai::optimizer::build_session::BuildSession;
use pob_ai::pob_data::tree_graph::TreeGraph;
use serde::{Deserialize, Serialize};

const GOLDEN: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/tests/fixtures/calibration/regression-golden.json"
);
/// Allowed score drift (scores are ln-based, ~8-10): 0.15 ≈ 15% of a stat moving.
const BAND: f64 = 0.15;

#[derive(Debug, Serialize, Deserialize, PartialEq)]
struct Entry {
    combo_id: String,
    score: f64,
}

#[test]
fn top_combo_of_every_class_stays_in_its_score_band() {
    let Some(mut w) = common::spawn_worker() else {
        eprintln!("SKIP: no PoB source");
        return;
    };
    w.new_build("Witch", "", 90).unwrap();
    let dump = w.dump().unwrap();
    let g = TreeGraph::new(&dump.tree);
    let profile = ScoringProfile::by_name("bossing").unwrap();
    let mut now = BTreeMap::new();
    for class in dump.tree.classes.iter().map(|c| c.name.clone()) {
        let Some(combo) = enumerate_combos(&dump, &class, 1).into_iter().next() else {
            continue;
        };
        let sk = build_skeleton(&mut w, &combo, &dump, &g, &SkeletonOptions::default()).unwrap();
        assert!(
            is_valid(&sk.stats),
            "{}: {:?}",
            combo.combo_id,
            sk.stats.warnings
        );
        now.insert(
            class,
            Entry {
                combo_id: combo.combo_id,
                score: (profile.score(&sk.stats) * 1000.0).round() / 1000.0,
            },
        );
    }
    if std::env::var("POBAI_REGEN_GOLDEN").as_deref() == Ok("1") {
        std::fs::create_dir_all(Path::new(GOLDEN).parent().unwrap()).unwrap();
        std::fs::write(GOLDEN, serde_json::to_string_pretty(&now).unwrap() + "\n").unwrap();
        eprintln!("regenerated {GOLDEN}");
        return;
    }
    let golden: BTreeMap<String, Entry> =
        serde_json::from_str(&std::fs::read_to_string(GOLDEN).expect("golden file")).unwrap();
    let mut problems = Vec::new();
    for (class, want) in &golden {
        match now.get(class) {
            None => problems.push(format!("{class}: no combo")),
            Some(got) if got.combo_id != want.combo_id => problems.push(format!(
                "{class}: combo {} != {}",
                got.combo_id, want.combo_id
            )),
            Some(got) if (got.score - want.score).abs() > BAND => problems.push(format!(
                "{class}: score {:.3} outside {:.3} ± {BAND}",
                got.score, want.score
            )),
            _ => {}
        }
    }
    assert!(problems.is_empty(), "{}", problems.join("\n"));
}
