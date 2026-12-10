//! Budget tiers (plan phase 4 table; tuned in phase 6). Endgame is the built and optimized
//! tier; the others are derived from it (phase 5). Every number here is part of the engine
//! version: bump `TIERS_VERSION` when changing one.

use serde::{Deserialize, Serialize};

pub const TIERS_VERSION: u32 = 1;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Tier {
    LeagueStart,
    Mid,
    Endgame,
    Mirror,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
pub struct TierParams {
    pub tier: Tier,
    pub character_level: u32,
    pub gem_level: u32,
    pub gem_quality: u32,
    /// Supports in the main skill group.
    pub supports: usize,
    /// Multiplier on the numbers of the endgame rare templates (1.0 = as written).
    pub rare_scale: f64,
    /// Item level written on rare templates.
    pub item_level: u32,
    /// Unique price cap in divines (`None` = any). Unknown prices are always allowed (badge).
    pub unique_cap_div: Option<f64>,
    /// Elemental resist each tier is expected to reach; below it costs score.
    pub min_elemental_res: f64,
}

pub const TIERS: [TierParams; 4] = [
    TierParams {
        tier: Tier::LeagueStart,
        character_level: 70,
        gem_level: 16,
        gem_quality: 0,
        supports: 3,
        rare_scale: 0.45,
        item_level: 65,
        unique_cap_div: Some(0.2),
        min_elemental_res: 60.0,
    },
    TierParams {
        tier: Tier::Mid,
        character_level: 85,
        gem_level: 19,
        gem_quality: 10,
        supports: 4,
        rare_scale: 0.75,
        item_level: 75,
        unique_cap_div: Some(5.0),
        min_elemental_res: 75.0,
    },
    TierParams {
        tier: Tier::Endgame,
        character_level: 92,
        gem_level: 20,
        gem_quality: 20,
        supports: 5,
        rare_scale: 1.0,
        item_level: 82,
        unique_cap_div: Some(50.0),
        min_elemental_res: 75.0,
    },
    TierParams {
        tier: Tier::Mirror,
        character_level: 97,
        gem_level: 21,
        gem_quality: 20,
        supports: 5,
        rare_scale: 1.25,
        item_level: 84,
        unique_cap_div: None,
        min_elemental_res: 75.0,
    },
];

impl Tier {
    pub const ALL: [Tier; 4] = [Tier::LeagueStart, Tier::Mid, Tier::Endgame, Tier::Mirror];

    pub fn params(self) -> &'static TierParams {
        TIERS
            .iter()
            .find(|p| p.tier == self)
            .expect("every tier has a row")
    }

    pub fn key(self) -> &'static str {
        match self {
            Tier::LeagueStart => "league_start",
            Tier::Mid => "mid",
            Tier::Endgame => "endgame",
            Tier::Mirror => "mirror",
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tiers_are_monotonic_and_complete() {
        for pair in TIERS.windows(2) {
            let (a, b) = (&pair[0], &pair[1]);
            assert!(a.tier < b.tier);
            assert!(a.character_level < b.character_level);
            assert!(a.gem_level <= b.gem_level && a.supports <= b.supports);
            assert!(a.rare_scale < b.rare_scale && a.item_level <= b.item_level);
        }
        for t in Tier::ALL {
            assert_eq!(t.params().tier, t);
        }
        assert_eq!(Tier::Endgame.params().rare_scale, 1.0);
    }
}
