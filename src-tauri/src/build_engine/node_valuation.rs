//! Cheap prior value of a passive node for a combo: keyword matches in its stat lines.
//! Only steers pathing and candidate generation; PoB evals decide what is kept.

use super::combo_types::{ComboSpec, Defence};
use crate::pob_data::data_dump_types::TreeNode;

pub struct NodeValuation {
    keywords: Vec<(String, f64)>,
    /// Stat lines about these get no credit (e.g. "attack" for a spell build).
    off_topic: Vec<&'static str>,
    /// Keystones are taken only when the combo names them.
    wanted_keystones: Vec<String>,
}

/// Generic damage keywords every damage build benefits from.
const GENERIC: [(&str, f64); 3] = [("damage", 0.3), ("critical", 0.5), ("skill speed", 0.4)];

impl NodeValuation {
    pub fn for_combo(combo: &ComboSpec) -> Self {
        let mut keywords: Vec<(String, f64)> =
            GENERIC.iter().map(|(k, w)| (k.to_string(), *w)).collect();
        for tag in &combo.damage_tags {
            let w = match tag.as_str() {
                "spell" | "attack" => 1.0,
                "fire" | "cold" | "lightning" | "chaos" | "physical" => 1.2,
                "projectile" | "area" | "melee" => 0.5,
                _ => 0.3,
            };
            keywords.push((tag.clone(), w));
            if tag == "spell" {
                keywords.push(("cast speed".into(), 0.8));
            }
            if tag == "attack" {
                keywords.push(("attack speed".into(), 0.8));
                keywords.push(("accuracy".into(), 0.3));
            }
            if matches!(tag.as_str(), "fire" | "cold" | "lightning") {
                keywords.push(("elemental".into(), 0.6));
                keywords.push(("penetrat".into(), 0.6));
            }
        }
        // Weapon of the kit ("Bow", "Quarterstaff", "Mace"...): its nodes matter to attacks.
        let weapon = match combo.weapon_kit() {
            "mace_1h" | "mace_2h" => "mace",
            "bow" => " bow", // not "crossbow"
            "caster" | "" => "",
            kit => kit,
        };
        if !weapon.is_empty() {
            keywords.push((weapon.to_string(), 1.0));
        }
        let defence: &[(&str, f64)] = match combo.defence {
            Defence::EnergyShield => &[
                ("energy shield", 1.0),
                ("intelligence", 0.3),
                ("maximum mana", 0.3),
            ],
            Defence::Life => &[("maximum life", 1.0), ("armour", 0.6), ("strength", 0.3)],
            Defence::Evasion => &[("evasion", 1.0), ("maximum life", 0.7), ("dexterity", 0.3)],
            Defence::Hybrid => &[
                ("energy shield", 0.7),
                ("maximum life", 0.7),
                ("armour", 0.4),
                ("evasion", 0.4),
            ],
        };
        keywords.extend(defence.iter().map(|(k, w)| (k.to_string(), *w)));
        keywords.push(("resistance".into(), 0.3));
        let tag = |t: &str| combo.damage_tags.iter().any(|x| x == t);
        let mut off_topic = vec!["minion"];
        if !tag("attack") {
            off_topic.push("attack");
        }
        if !tag("spell") {
            off_topic.push("spell");
        }
        Self {
            keywords,
            off_topic,
            wanted_keystones: combo.keystones.iter().map(|k| k.to_lowercase()).collect(),
        }
    }

    /// Value of one node (0 for attribute/travel nodes without matching stats).
    pub fn value(&self, node: &TreeNode) -> f64 {
        if node.kind == "Keystone" {
            return if self.wanted_keystones.contains(&node.name.to_lowercase()) {
                10.0
            } else {
                0.0
            };
        }
        let text = node.stats.join("\n").to_lowercase();
        // Lines about another kind of skill (attacks for a spell build...) earn nothing.
        let mut v: f64 = text
            .lines()
            .filter(|l| !self.off_topic.iter().any(|o| l.contains(o)))
            .map(|l| {
                self.keywords
                    .iter()
                    .filter(|(k, _)| l.contains(k.as_str()))
                    .map(|(_, w)| w)
                    .sum::<f64>()
            })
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
        let good = v.value(&node(
            "Notable",
            &["30% increased Lightning Damage", "10% increased Cast Speed"],
        ));
        let bad = v.value(&node("Notable", &["30% increased Attack Damage"]));
        assert!(good > 2.0 && bad == 0.0, "good={good} bad={bad}");
        assert_eq!(
            v.value(&node("Keystone", &["anything"])),
            0.0,
            "unrequested keystone"
        );
    }

    #[test]
    fn attack_builds_value_their_weapon_and_ignore_spell_lines() {
        let mut c = combo();
        c.damage_tags = vec!["attack".into(), "projectile".into(), "physical".into()];
        c.defence = Defence::Evasion;
        c.item_template = "bow+evasion".into();
        let v = NodeValuation::for_combo(&c);
        let bow = v.value(&node("Notable", &["20% increased Damage with Bows"]));
        let spell = v.value(&node("Notable", &["30% increased Spell Damage"]));
        let evasion = v.value(&node("Normal", &["15% increased Evasion Rating"]));
        assert!(
            bow > 1.0 && spell == 0.0 && evasion > 0.5,
            "{bow} {spell} {evasion}"
        );
    }
}
