//! Heuristic shortlist (`llmMode=off`, audit A4 fallback): the top of the deterministic combo
//! enumeration (`build_engine::enumerate_combos`). Claude replaces/augments this in phase 7,
//! but may only select from the same enumeration.

use crate::build_engine::combo_types::ComboSpec;
use crate::build_engine::enumerate_combos::enumerate_combos;
use crate::pob_data::data_dump_types::DataDump;

pub use crate::build_engine::enumerate_combos::damage_tags;

/// Top `n` combos for `class`, best first (ties: combo id).
pub fn shortlist(dump: &DataDump, class: &str, n: usize) -> Vec<ComboSpec> {
    enumerate_combos(dump, class, n)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pob_data::data_dump_types::{AscendancyInfo, ClassInfo, GemInfo, TreeDump};

    fn gem(name: &str, tags: &[&str]) -> GemInfo {
        GemInfo {
            id: name.into(),
            name: name.into(),
            support: false,
            tags: tags.iter().map(|s| s.to_string()).collect(),
            req_str: 0.0,
            req_int: if tags.contains(&"intelligence") {
                100.0
            } else {
                0.0
            },
            req_dex: if tags.contains(&"dexterity") {
                100.0
            } else {
                0.0
            },
            max_level: 20,
            family: name.into(),
            skill_types: if tags.contains(&"curse") {
                vec!["AppliesCurse".into()]
            } else {
                vec!["Damage".into()]
            },
            weapon_types: if tags.contains(&"attack") {
                vec!["Bow".into()]
            } else {
                vec![]
            },
            supports_actives: vec![],
        }
    }

    #[test]
    fn ranks_spells_by_ascendancy_affinity_and_skips_non_damage() {
        let asc = |id, name: &str| AscendancyInfo {
            id,
            name: name.into(),
            start_node: None,
        };
        let dump = DataDump {
            tree: TreeDump {
                tree_version: "t".into(),
                nodes: vec![],
                classes: vec![ClassInfo {
                    id: 1,
                    name: "Sorceress".into(),
                    start_node: None,
                    ascendancies: vec![asc(1, "Stormweaver"), asc(2, "Chronomancer")],
                    base_str: 7.0,
                    base_dex: 7.0,
                    base_int: 15.0,
                }],
            },
            gems: vec![
                gem(
                    "Spark",
                    &[
                        "grants_active_skill",
                        "spell",
                        "intelligence",
                        "lightning",
                        "projectile",
                    ],
                ),
                gem(
                    "Fireball",
                    &[
                        "grants_active_skill",
                        "spell",
                        "intelligence",
                        "fire",
                        "projectile",
                    ],
                ),
                gem(
                    "Herald of Thunder",
                    &[
                        "grants_active_skill",
                        "spell",
                        "intelligence",
                        "lightning",
                        "herald",
                    ],
                ),
                gem(
                    "Bone Strike",
                    &["grants_active_skill", "attack", "dexterity", "physical"],
                ),
                gem(
                    "Elemental Weakness",
                    &[
                        "grants_active_skill",
                        "spell",
                        "intelligence",
                        "lightning",
                        "curse",
                    ],
                ),
            ],
            uniques: vec![],
        };
        let top = shortlist(&dump, "Sorceress", 3);
        let ids: Vec<_> = top.iter().map(|c| c.combo_id.as_str()).collect();
        assert_eq!(ids[0], "sorceress/stormweaver/spark/es");
        assert_eq!(top[0].item_template, "caster+es");
        assert!(ids
            .iter()
            .all(|id| !id.contains("herald") && !id.contains("bone") && !id.contains("weakness")));
        assert_eq!(top.len(), 3);
        assert!(shortlist(&dump, "Nobody", 3).is_empty());
    }
}
