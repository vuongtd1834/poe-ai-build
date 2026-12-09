//! Cheap prior value of a passive node for a combo: keyword matches in its stat lines.
//! Only steers pathing and candidate generation; PoB evals decide what is kept.

use super::combo_types::{ComboSpec, Defence};
use crate::pob_data::data_dump_types::TreeNode;

pub struct NodeValuation {
    keywords: Vec<(String, f64)>,
    /// Keystones are taken only when the combo names them.
    wanted_keystones: Vec<String>,
}

/// Generic damage keywords every damage build benefits from.
const GENERIC: [(&str, f64); 3] = [("damage", 0.3), ("critical", 0.5), ("skill speed", 0.4)];

impl NodeValuation {
    pub fn for_combo(combo: &ComboSpec) -> Self {
        let mut keywords: Vec<(String, f64)> = GENERIC.iter().map(|(k, w)| (k.to_string(), *w)).collect();
        for tag in &combo.damage_tags {
            let w = match tag.as_str() {
                "spell" => 1.0,
                "fire" | "cold" | "lightning" | "chaos" | "physical" => 1.2,
                "projectile" | "area" => 0.5,
                _ => 0.3,
            };
            keywords.push((tag.clone(), w));
            if tag == "spell" {
                keywords.push(("cast speed".into(), 0.8));
            }
            if matches!(tag.as_str(), "fire" | "cold" | "lightning") {
                keywords.push(("elemental".into(), 0.6));
                keywords.push(("penetrat".into(), 0.6));
            }
        }
        let defence: &[(&str, f64)] = match combo.defence {
            Defence::EnergyShield => &[("energy shield", 1.0), ("intelligence", 0.3), ("maximum mana", 0.3)],
            Defence::Life => &[("maximum life", 1.0), ("strength", 0.3)],
            Defence::Hybrid => &[("energy shield", 0.7), ("maximum life", 0.7)],
        };
        keywords.extend(defence.iter().map(|(k, w)| (k.to_string(), *w)));
        keywords.push(("resistance".into(), 0.3));
        Self { keywords, wanted_keystones: combo.keystones.iter().map(|k| k.to_lowercase()).collect() }
    }

    /// Value of one node (0 for attribute/travel nodes without matching stats).
    pub fn value(&self, node: &TreeNode) -> f64 {
        if node.kind == "Keystone" {
            return if self.wanted_keystones.contains(&node.name.to_lowercase()) { 10.0 } else { 0.0 };
        }
        let text = node.stats.join("\n").to_lowercase();
        // "attack" / "minion" stats do not help a spell build: no credit for those lines.
        let mut v: f64 = text
            .lines()
            .filter(|l| !l.contains("attack") && !l.contains("minion"))
            .map(|l| self.keywords.iter().filter(|(k, _)| l.contains(k.as_str())).map(|(_, w)| w).sum::<f64>())
            .sum();
        if node.kind == "Notable" {
            v *= 1.5;
        }
        v
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::build_engine::combo_types::ComboSource;

    fn combo() -> ComboSpec {
        ComboSpec {
            combo_id: "x".into(),
            class_name: "Sorceress".into(),
            ascendancy: "Stormweaver".into(),
            main_skill: "Spark".into(),
            defence: Defence::EnergyShield,
            damage_tags: vec!["lightning".into(), "spell".into()],
            keystones: vec![],
            target_notables: vec![],
            item_template: "t".into(),
            source: ComboSource::Heuristic,
            pre_score: 0.0,
        }
    }

    fn node(kind: &str, stats: &[&str]) -> TreeNode {
        let mut n = crate::pob_data::tree_graph::tests::node(1, kind, None, &[]);
        n.stats = stats.iter().map(|s| s.to_string()).collect();
        n
    }

    #[test]
    fn relevant_stats_outrank_irrelevant_ones() {
        let v = NodeValuation::for_combo(&combo());
        let good = v.value(&node("Notable", &["30% increased Lightning Damage", "10% increased Cast Speed"]));
        let bad = v.value(&node("Notable", &["30% increased Attack Damage"]));
        assert!(good > 2.0 && bad == 0.0, "good={good} bad={bad}");
        assert_eq!(v.value(&node("Keystone", &["anything"])), 0.0, "unrequested keystone");
    }
}
