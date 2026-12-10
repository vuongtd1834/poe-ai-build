//! ComboSpec: what to build. Produced by the heuristic shortlist (or, later, Claude);
//! every name in it is validated against the data dump before use (audit A4).

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Defence {
    EnergyShield,
    Life,
    Evasion,
    Hybrid,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ComboSource {
    Heuristic,
    Llm,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ComboSpec {
    /// Stable id: `class/ascendancy/main-skill/defence`, lowercase.
    pub combo_id: String,
    pub class_name: String,
    pub ascendancy: String,
    pub main_skill: String,
    pub defence: Defence,
    /// Gem tags driving node valuation and support choice (e.g. `lightning`, `spell`, `projectile`).
    pub damage_tags: Vec<String>,
    /// Keystone names to path to (validated; unknown names are dropped with a note).
    #[serde(default)]
    pub keystones: Vec<String>,
    /// Notable names to prioritise (validated likewise).
    #[serde(default)]
    pub target_notables: Vec<String>,
    /// Rare template id `<weapon kit>+<armour set>` (`rare-item-templates.json`).
    pub item_template: String,
    pub source: ComboSource,
    #[serde(default)]
    pub pre_score: f64,
}

impl ComboSpec {
    /// Weapon kit part of `item_template` (`bow` in `bow+evasion`).
    pub fn weapon_kit(&self) -> &str {
        self.item_template.split('+').next().unwrap_or("")
    }

    pub fn make_id(class: &str, asc: &str, skill: &str, defence: Defence) -> String {
        let d = match defence {
            Defence::EnergyShield => "es",
            Defence::Life => "life",
            Defence::Evasion => "evasion",
            Defence::Hybrid => "hybrid",
        };
        format!("{class}/{asc}/{skill}/{d}")
            .to_lowercase()
            .replace(' ', "-")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn combo_id_is_stable_and_lowercase() {
        assert_eq!(
            ComboSpec::make_id(
                "Sorceress",
                "Stormweaver",
                "Lightning Arrow",
                Defence::EnergyShield
            ),
            "sorceress/stormweaver/lightning-arrow/es"
        );
    }
}
