//! PoB Config presets per scoring profile × tier (audit A9; validation session 1: preset per
//! profile). DPS depends heavily on Config, so every assumption is explicit, versioned
//! (`CONFIG_PRESET_VERSION` is part of the engine version) and shown in the UI.
//! Conservative by design: no charges, buffs or enemy conditions the build does not
//! generate itself (the engine cannot prove uptime), only the enemy the profile fights.

use serde::Serialize;
use serde_json::json;

use super::budget_tiers::Tier;
use crate::pob_worker::build_ops::BuildOp;

pub const CONFIG_PRESET_VERSION: u32 = 1;

/// One PoB Config assumption, with the text the UI shows.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ConfigAssumption {
    pub var: &'static str,
    pub value: serde_json::Value,
    pub label: &'static str,
}

/// Enemy PoB evaluates against: `enemyIsBoss` values (PoB's default is "Pinnacle").
fn enemy(profile: &str, tier: Tier) -> (&'static str, &'static str) {
    match (profile, tier) {
        ("mapping", _) => ("None", "Enemy: normal monster"),
        ("bossing" | "hardcore", Tier::LeagueStart) => ("Boss", "Enemy: standard boss"),
        ("bossing" | "hardcore", _) => ("Pinnacle", "Enemy: pinnacle boss"),
        _ => ("Boss", "Enemy: standard boss"),
    }
}

/// Config assumptions for `profile` at `tier` (unknown profiles get the balanced preset).
pub fn preset(profile: &str, tier: Tier) -> Vec<ConfigAssumption> {
    let (boss, label) = enemy(profile, tier);
    vec![ConfigAssumption {
        var: "enemyIsBoss",
        value: json!(boss),
        label,
    }]
}

/// The preset as worker ops.
pub fn preset_ops(profile: &str, tier: Tier) -> Vec<BuildOp> {
    preset(profile, tier)
        .into_iter()
        .map(|a| BuildOp::SetConfig {
            var: a.var.into(),
            value: a.value,
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn profiles_pick_the_enemy_they_fight() {
        let boss = |p, t| preset(p, t)[0].value.clone();
        assert_eq!(boss("bossing", Tier::Endgame), json!("Pinnacle"));
        assert_eq!(boss("bossing", Tier::LeagueStart), json!("Boss"));
        assert_eq!(boss("mapping", Tier::Mirror), json!("None"));
        assert_eq!(boss("balanced", Tier::Endgame), json!("Boss"));
        assert_eq!(boss("unknown", Tier::Mid), json!("Boss"));
        for t in Tier::ALL {
            assert_eq!(preset_ops("hardcore", t).len(), 1);
        }
    }
}
