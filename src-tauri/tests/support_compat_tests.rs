//! Support -> active compatibility in the data dump (audit A11) must agree with what PoB actually
//! applies: socket the active with one support, then the `SupportNotApplied` warning (from PoB's
//! own effect lists) must be present exactly when the dump says the support does not fit.
//! Gated on the PoB source.

mod common;

use pob_ai::pob_data::data_dump_types::{DataDump, GemInfo};
use pob_ai::pob_worker::build_ops::{BuildOp, GemSpec};
use serde_json::json;

fn spec(g: &GemInfo) -> GemSpec {
    GemSpec {
        id: Some(g.id.clone()),
        name: g.name.clone(),
        level: 20.min(g.max_level.max(1)),
        quality: 0,
    }
}

/// (support name, dump says fits, PoB applied) for every support with `active`.
fn check_all(active_name: &str) -> Option<Vec<(String, bool, bool)>> {
    let mut w = common::spawn_worker()?;
    w.new_build("Sorceress", "Stormweaver", 90).unwrap();
    let dump: DataDump = w.call_typed("dump_data", json!({})).unwrap();
    let active = dump
        .gems
        .iter()
        .find(|g| g.name == active_name && !g.support)
        .unwrap_or_else(|| panic!("{active_name} not in dump"));
    let mut seen_families = std::collections::BTreeSet::new();
    let mut rows = Vec::new();
    for sup in dump.gems.iter().filter(|g| g.support) {
        // One support per family is enough (I/II/III share matching rules).
        if !seen_families.insert(sup.family.clone()) {
            continue;
        }
        let op = BuildOp::SetSkillGroup {
            index: 1,
            gems: vec![spec(active), spec(sup)],
            main: true,
            include_in_full_dps: true,
        };
        let Ok(s) = w.commit_ops(&[op]) else {
            continue; // gem PoB cannot socket in a plain group (e.g. item-only supports)
        };
        let applied = !s
            .warnings
            .iter()
            .any(|x| x.starts_with("SupportNotApplied:"));
        let predicted = sup.supports_actives.iter().any(|a| a == active_name);
        rows.push((sup.name.clone(), predicted, applied));
    }
    Some(rows)
}

fn assert_agrees(active: &str) {
    let Some(rows) = check_all(active) else {
        eprintln!("SKIP: no PoB source");
        return;
    };
    let fits = rows.iter().filter(|r| r.1).count();
    let wrong: Vec<_> = rows.iter().filter(|r| r.1 != r.2).collect();
    eprintln!(
        "{active}: {} supports checked, {fits} fit, {} disagree",
        rows.len(),
        wrong.len()
    );
    assert!(rows.len() >= 10, "too few supports checked: {}", rows.len());
    assert!(fits >= 5 && fits < rows.len(), "matrix must discriminate");
    assert!(wrong.is_empty(), "dump vs PoB disagree: {wrong:?}");
}

#[test]
fn spell_support_matrix_matches_pob() {
    assert_agrees("Spark");
}

#[test]
fn attack_support_matrix_matches_pob() {
    assert_agrees("Falling Thunder");
}
