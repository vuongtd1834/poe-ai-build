//! Heuristic shortlist (`llmMode=off`, audit A4 fallback): enumerate (ascendancy x
//! active spell skill) for a class from the dump and rank by a tag pre-score.
//! Deterministic; Claude replaces/augments this in phase 7.

use crate::build_engine::combo_types::{ComboSource, ComboSpec, Defence};
use crate::pob_data::data_dump_types::{DataDump, GemInfo};

const ELEMENTS: [&str; 5] = ["lightning", "cold", "fire", "chaos", "physical"];
/// Skills that are not a main damage skill for a v1 caster build.
const EXCLUDED_TAGS: [&str; 9] = ["minion", "persistent", "buff", "herald", "aura", "meta", "trigger", "warcry", "attack"];
/// PoB skill types that disqualify a main skill: curses, cooldown skills (not spammable), triggered/persistent.
const EXCLUDED_SKILL_TYPES: [&str; 7] = ["AppliesCurse", "Cooldown", "Triggered", "Persistent", "Minion", "Aura", "Buff"];

/// A main skill must deal damage itself (PoB `SkillType.Damage`) and be castable on demand.
fn is_main_damage_skill(gem: &GemInfo) -> bool {
    let has = |t: &str| gem.skill_types.iter().any(|s| s == t);
    has("Damage") && !EXCLUDED_SKILL_TYPES.iter().any(|t| has(t))
}

/// Per-ascendancy element affinity (v1 table; unknown ascendancy -> neutral).
fn ascendancy_affinity(asc: &str, element: &str) -> f64 {
    match (asc, element) {
        ("Stormweaver", "lightning" | "cold") => 0.6,
        ("Chronomancer", _) => 0.2,
        ("Blood Mage", "physical" | "chaos") => 0.4,
        ("Infernalist", "fire") => 0.6,
        _ => 0.0,
    }
}

/// Primary-attribute skills a class can lead with (v1: Int casters only).
fn class_skill_filter(class: &str, gem: &GemInfo) -> bool {
    match class {
        "Sorceress" | "Witch" => gem.has_tag("spell") && gem.has_tag("intelligence"),
        _ => false,
    }
}

pub fn damage_tags(gem: &GemInfo) -> Vec<String> {
    let mut tags: Vec<String> = ["spell", "projectile", "area"].iter().chain(ELEMENTS.iter()).filter(|t| gem.has_tag(t)).map(|t| t.to_string()).collect();
    tags.sort();
    tags
}

fn pre_score(gem: &GemInfo, asc: &str) -> f64 {
    let elements: Vec<&str> = ELEMENTS.iter().copied().filter(|e| gem.has_tag(e)).collect();
    let mut s = 1.0 + 0.3 * elements.len().min(2) as f64;
    s += elements.iter().map(|e| ascendancy_affinity(asc, e)).fold(0.0, f64::max);
    if gem.has_tag("projectile") || gem.has_tag("area") {
        s += 0.2;
    }
    if gem.has_tag("duration") {
        s -= 0.1;
    }
    s
}

/// Top `n` combos for `class`, best first (ties: ascendancy name, then skill name).
pub fn shortlist(dump: &DataDump, class: &str, n: usize) -> Vec<ComboSpec> {
    let Some(class_info) = dump.tree.classes.iter().find(|c| c.name == class) else { return vec![] };
    let skills: Vec<&GemInfo> = dump
        .gems
        .iter()
        .filter(|g| g.is_active_skill() && !g.is_unique_variant() && class_skill_filter(class, g) && is_main_damage_skill(g))
        .filter(|g| ELEMENTS.iter().any(|e| g.has_tag(e)))
        .filter(|g| !EXCLUDED_TAGS.iter().any(|t| g.has_tag(t)))
        .collect();
    let mut combos: Vec<ComboSpec> = Vec::new();
    for asc in &class_info.ascendancies {
        for gem in &skills {
            combos.push(ComboSpec {
                combo_id: ComboSpec::make_id(class, &asc.name, &gem.name, Defence::EnergyShield),
                class_name: class.into(),
                ascendancy: asc.name.clone(),
                main_skill: gem.name.clone(),
                defence: Defence::EnergyShield,
                damage_tags: damage_tags(gem),
                keystones: vec![],
                target_notables: vec![],
                item_template: "caster_es".into(),
                source: ComboSource::Heuristic,
                pre_score: pre_score(gem, &asc.name),
            });
        }
    }
    combos.sort_by(|a, b| b.pre_score.total_cmp(&a.pre_score).then_with(|| a.combo_id.cmp(&b.combo_id)));
    combos.dedup_by(|a, b| a.combo_id == b.combo_id);
    combos.truncate(n);
    combos
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pob_data::data_dump_types::{AscendancyInfo, ClassInfo, TreeDump};

    fn gem(name: &str, tags: &[&str]) -> GemInfo {
        GemInfo {
            id: name.into(),
            name: name.into(),
            support: false,
            tags: tags.iter().map(|s| s.to_string()).collect(),
            req_str: 0.0,
            req_dex: 0.0,
            req_int: 100.0,
            max_level: 20,
            family: name.into(),
            skill_types: if tags.contains(&"curse") { vec!["AppliesCurse".into()] } else { vec!["Damage".into()] },
            supports_actives: vec![],
        }
    }

    #[test]
    fn ranks_spells_by_ascendancy_affinity_and_skips_non_damage() {
        let asc = |id, name: &str| AscendancyInfo { id, name: name.into(), start_node: None };
        let dump = DataDump {
            tree: TreeDump {
                tree_version: "t".into(),
                nodes: vec![],
                classes: vec![ClassInfo { id: 1, name: "Sorceress".into(), start_node: None, ascendancies: vec![asc(1, "Stormweaver"), asc(2, "Chronomancer")] }],
            },
            gems: vec![
                gem("Spark", &["grants_active_skill", "spell", "intelligence", "lightning", "projectile"]),
                gem("Fireball", &["grants_active_skill", "spell", "intelligence", "fire", "projectile"]),
                gem("Herald of Thunder", &["grants_active_skill", "spell", "intelligence", "lightning", "herald"]),
                gem("Bone Strike", &["grants_active_skill", "attack", "strength", "physical"]),
                gem("Elemental Weakness", &["grants_active_skill", "spell", "intelligence", "lightning", "curse"]),
            ],
        };
        let top = shortlist(&dump, "Sorceress", 3);
        let ids: Vec<_> = top.iter().map(|c| c.combo_id.as_str()).collect();
        assert_eq!(ids[0], "sorceress/stormweaver/spark/es");
        assert!(ids.iter().all(|id| !id.contains("herald") && !id.contains("bone") && !id.contains("weakness")));
        assert_eq!(top.len(), 3);
        assert!(shortlist(&dump, "Nobody", 3).is_empty());
    }
}
