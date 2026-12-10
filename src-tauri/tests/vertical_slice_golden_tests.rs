//! Vertical slice end to end on the pinned PoB: Sorceress heuristic shortlist ->
//! skeleton -> greedy optimize -> exported code. Checks the phase-1 success criteria
//! that can run headless (GUI import is the user's manual check).

mod common;

use std::sync::atomic::AtomicBool;

use pob_ai::build_engine::budget_tiers::Tier;
use pob_ai::build_engine::rare_item_templates::template_ops;
use pob_ai::build_engine::scoring_profiles::ScoringProfile;
use pob_ai::llm::heuristic_shortlist::shortlist;
use pob_ai::optimizer::build_session::BuildSession;
use pob_ai::optimizer::combo_runner::{run_combo, ComboResult};
use pob_ai::optimizer::greedy_optimizer::Limits;
use pob_ai::pob_data::tree_graph::TreeGraph;

fn run_top(n: usize) -> Option<Vec<ComboResult>> {
    let mut w = common::spawn_worker()?;
    w.new_build("Sorceress", "", 90).unwrap();
    let dump = w.dump().unwrap();
    let g = TreeGraph::new(&dump.tree);
    let profile = ScoringProfile::by_name("bossing").unwrap();
    let cancel = AtomicBool::new(false);
    let combos = shortlist(&dump, "Sorceress", n);
    assert_eq!(combos.len(), n);
    let limits = Limits {
        max_evals: 300,
        max_snapshot_evals: 40,
        ..Limits::default()
    };
    Some(
        combos
            .iter()
            .map(|c| run_combo(&mut w, c, &dump, &g, &profile, limits.clone(), &cancel).unwrap())
            .collect(),
    )
}

#[test]
fn every_template_line_parses_in_pob() {
    let Some(mut w) = common::spawn_worker() else {
        return;
    };
    w.new_build("Sorceress", "Stormweaver", 90).unwrap();
    // set_item is strict: unknown bases or unparsed mod lines fail the commit.
    let stats = w
        .commit_ops(&template_ops("caster+es", Tier::Endgame).unwrap())
        .unwrap();
    assert!(
        stats.stat("EnergyShield") > 1000.0,
        "ES from templates: {}",
        stats.stat("EnergyShield")
    );
    for res in ["FireResist", "ColdResist", "LightningResist"] {
        assert!(
            stats.stat(res) >= 75.0,
            "{res} capped by templates: {}",
            stats.stat(res)
        );
    }
}

#[test]
fn slice_builds_valid_improved_importable_and_deterministic_sorceress_builds() {
    let Some(first) = run_top(3) else { return };
    let improved = first
        .iter()
        .filter(|r| r.final_score > r.skeleton_score)
        .count();
    assert!(improved >= 2, "optimizer improves >= 2 of 3: {improved}");
    for r in &first {
        assert!(
            r.final_valid,
            "{} invalid: {:?}",
            r.combo.combo_id, r.stats.warnings
        );
        assert!(r.stats.dps > 0.0, "{} has no dps", r.combo.combo_id);
        assert!(r.code.starts_with("eN"), "{}: code", r.combo.combo_id);
    }
    // Exported code reloads to the optimized stats.
    let mut w = common::spawn_worker().unwrap();
    for r in &first {
        let reloaded = w.load_code(&r.code).unwrap();
        let (d, key) = common::max_rel_diff(&reloaded, &r.stats);
        assert!(d <= 1e-6, "{}: reload drift {d} on {key}", r.combo.combo_id);
    }
    // Same inputs -> same builds (fresh worker, same pin).
    let second = run_top(3).unwrap();
    for (a, b) in first.iter().zip(&second) {
        assert_eq!(a.combo.combo_id, b.combo.combo_id);
        assert_eq!(a.code, b.code, "{} not deterministic", a.combo.combo_id);
    }
}
