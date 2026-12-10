//! Every config preset (scoring profile × budget tier) becomes `set_config` ops that the real
//! PoB worker accepts, and the calc after it is finite. Rejected config vars fail the commit.

mod common;

use pob_ai::build_engine::budget_tiers::Tier;
use pob_ai::build_engine::config_presets::{preset_ops, CONFIG_PRESET_VERSION};
use pob_ai::build_engine::scoring_profiles::PROFILES;
use pob_ai::optimizer::build_session::BuildSession;

#[test]
fn every_profile_and_tier_preset_commits_on_real_pob() {
    let Some(mut w) = common::spawn_worker() else {
        return;
    };
    assert_eq!(
        CONFIG_PRESET_VERSION, 1,
        "bump tests with the preset version"
    );
    let mut failures = Vec::new();
    let mut checked = 0;
    for profile in PROFILES {
        for tier in Tier::ALL {
            let ops = preset_ops(profile, tier);
            assert_eq!(
                ops.len(),
                1,
                "{profile}/{tier:?}: one assumption per preset"
            );
            w.new_build("Sorceress", "", tier.params().character_level)
                .unwrap();
            match w.commit(&ops) {
                Ok(stats) if stats.dps.is_finite() => checked += 1,
                Ok(stats) => failures.push(format!(
                    "{profile}/{tier:?}: non-finite dps {} after preset",
                    stats.dps
                )),
                Err(e) => failures.push(format!("{profile}/{tier:?}: {e}")),
            }
        }
    }
    assert!(
        failures.is_empty(),
        "presets rejected:\n{}",
        failures.join("\n")
    );
    assert_eq!(checked, PROFILES.len() * Tier::ALL.len());
}

#[test]
fn boss_preset_changes_the_evaluated_enemy() {
    let Some(mut w) = common::spawn_worker() else {
        return;
    };
    // Same build, two enemies: the Config must actually reach the calc (not a no-op).
    w.new_build("Sorceress", "", 90).unwrap();
    let mapping = w.commit(&preset_ops("mapping", Tier::Endgame)).unwrap();
    w.new_build("Sorceress", "", 90).unwrap();
    let bossing = w.commit(&preset_ops("bossing", Tier::Endgame)).unwrap();
    assert!(
        (mapping.dps - bossing.dps).abs() > f64::EPSILON,
        "normal vs pinnacle boss gave identical dps {}",
        mapping.dps
    );
}
