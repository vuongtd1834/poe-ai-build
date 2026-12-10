//! Combo enumeration (audit A4): every (ascendancy × main damage skill × defence) a class can
//! build with a weapon kit we have templates for, with a deterministic tag pre-score. The LLM
//! (phase 7) or the heuristic shortlist only ever *selects* from this list.

use std::collections::BTreeSet;

use super::class_profiles::ClassProfile;
use super::combo_types::{ComboSource, ComboSpec};
use super::rare_item_templates::kit_for_class;
use crate::pob_data::data_dump_types::{DataDump, GemInfo};

/// Combos kept per class (plan: top 60).
pub const TOP_COMBOS: usize = 60;
pub const ELEMENTS: [&str; 5] = ["lightning", "cold", "fire", "chaos", "physical"];
/// Gem tags that rule a skill out as a main damage skill.
const EXCLUDED_TAGS: [&str; 8] = [
    "minion",
    "persistent",
    "buff",
    "herald",
    "aura",
    "meta",
    "trigger",
    "warcry",
];
/// PoB skill types that disqualify a main skill: curses, cooldowns, triggered/persistent.
/// `TargetsDestructibleCorpses`: corpse explosions (Detonate Dead, Decompose) assume a corpse
/// of PoB's default life is always there; the engine cannot prove that uptime (calibration:
/// they topped every caster class with 60-90k DPS), so they are not main-skill candidates.
const EXCLUDED_SKILL_TYPES: [&str; 8] = [
    "TargetsDestructibleCorpses",
    "AppliesCurse",
    "Cooldown",
    "Triggered",
    "Persistent",
    "Minion",
    "Aura",
    "Buff",
];

/// A main skill deals damage itself (PoB `SkillType.Damage`) and is usable on demand.
pub fn is_main_damage_skill(gem: &GemInfo) -> bool {
    let has = |t: &str| gem.skill_types.iter().any(|s| s == t);
    gem.is_active_skill()
        && !gem.is_unique_variant()
        // Spells carry `Damage`; attacks carry `Attack` instead (PoB never tags them Damage).
        && (has("Damage") || has("Attack"))
        && !EXCLUDED_SKILL_TYPES.iter().any(|t| has(t))
        && !EXCLUDED_TAGS.iter().any(|t| gem.has_tag(t))
        && ELEMENTS.iter().any(|e| gem.has_tag(e))
}

pub fn damage_tags(gem: &GemInfo) -> Vec<String> {
    let mut tags: Vec<String> = ["spell", "attack", "projectile", "area", "melee"]
        .iter()
        .chain(ELEMENTS.iter())
        .filter(|t| gem.has_tag(t))
        .map(|t| t.to_string())
        .collect();
    tags.sort();
    tags
}

/// Ascendancy affinity for a skill (v1 heuristic table; unknown pairs are neutral).
fn ascendancy_affinity(asc: &str, gem: &GemInfo) -> f64 {
    let tag = |t: &str| gem.has_tag(t);
    let weapon = |w: &str| gem.weapon_types.iter().any(|x| x == w);
    match asc {
        "Stormweaver" if tag("lightning") || tag("cold") => 0.6,
        "Infernalist" if tag("fire") => 0.6,
        "Blood Mage" if tag("physical") || tag("chaos") => 0.4,
        "Chronomancer" => 0.2,
        "Deadeye" | "Pathfinder" if weapon("Bow") => 0.5,
        "Amazon" | "Ritualist" if weapon("Spear") => 0.5,
        "Witchhunter" | "Tactician" | "Gemling Legionnaire" if weapon("Crossbow") => 0.4,
        "Titan" | "Warbringer" | "Smith of Kitava"
            if weapon("Two Hand Mace") || weapon("One Hand Mace") =>
        {
            0.5
        }
        "Invoker" | "Acolyte of Chayula" | "Martial Artist" if weapon("Staff") => 0.5,
        "Shaman" | "Oracle" if weapon("Talisman") || tag("spell") => 0.4,
        _ => 0.0,
    }
}

fn pre_score(gem: &GemInfo, asc: &str, defence_rank: usize) -> f64 {
    let elements = ELEMENTS.iter().filter(|e| gem.has_tag(e)).count();
    let mut s = 1.0 + 0.3 * elements.min(2) as f64 + ascendancy_affinity(asc, gem);
    if gem.has_tag("projectile") || gem.has_tag("area") {
        s += 0.2;
    }
    if gem.has_tag("duration") {
        s -= 0.1;
    }
    // The class's own first defence is the default pick; later ones rank slightly lower.
    s - 0.05 * defence_rank as f64
}

/// All buildable combos for `class`, best first (ties: combo id), deduplicated, top `n`.
pub fn enumerate_combos(dump: &DataDump, class: &str, n: usize) -> Vec<ComboSpec> {
    let Some(class_info) = dump.tree.classes.iter().find(|c| c.name == class) else {
        return vec![];
    };
    let profile = ClassProfile::from_class(class_info);
    let skills: Vec<(&GemInfo, &str)> = dump
        .gems
        .iter()
        .filter(|g| is_main_damage_skill(g) && profile.fits_gem(g))
        .filter_map(|g| kit_for_class(&g.weapon_types, &profile.attrs).map(|k| (g, k)))
        .collect();
    let mut combos = Vec::new();
    // "None" is PoB's no-ascendancy entry, not a build choice.
    for asc in class_info.ascendancies.iter().filter(|a| a.name != "None") {
        for (gem, kit) in &skills {
            for (rank, defence) in profile.defences().into_iter().enumerate() {
                combos.push(ComboSpec {
                    combo_id: ComboSpec::make_id(class, &asc.name, &gem.name, defence),
                    class_name: class.into(),
                    ascendancy: asc.name.clone(),
                    main_skill: gem.name.clone(),
                    defence,
                    damage_tags: damage_tags(gem),
                    keystones: vec![],
                    target_notables: vec![],
                    item_template: format!("{kit}+{}", profile.armour_kind(defence)),
                    source: ComboSource::Heuristic,
                    pre_score: pre_score(gem, &asc.name, rank),
                });
            }
        }
    }
    combos.sort_by(|a, b| {
        b.pre_score
            .total_cmp(&a.pre_score)
            .then_with(|| a.combo_id.cmp(&b.combo_id))
    });
    // Same name twice (gem variants) -> same id: keep the first (best) only (review L6).
    let mut seen = BTreeSet::new();
    combos.retain(|c| seen.insert(c.combo_id.clone()));
    pick_diverse(combos, n)
}

/// Combos of one main skill kept in the first pass.
const PER_SKILL: usize = 3;
/// Share of the list one ascendancy may take in the first pass.
const PER_ASCENDANCY_SHARE: f64 = 0.5;

/// Best-first pick with quotas (review M3): small pre-score gaps would otherwise fill the list
/// with one skill or one ascendancy. Leftover slots are filled best-first without quotas.
fn pick_diverse(sorted: Vec<ComboSpec>, n: usize) -> Vec<ComboSpec> {
    let per_asc = ((n as f64 * PER_ASCENDANCY_SHARE).ceil() as usize).max(1);
    let mut by_skill = std::collections::BTreeMap::<&str, usize>::new();
    let mut by_asc = std::collections::BTreeMap::<&str, usize>::new();
    let mut taken = vec![false; sorted.len()];
    for (i, c) in sorted.iter().enumerate() {
        if taken.iter().filter(|t| **t).count() >= n {
            break;
        }
        let skill = by_skill.entry(c.main_skill.as_str()).or_default();
        let asc = by_asc.entry(c.ascendancy.as_str()).or_default();
        if *skill < PER_SKILL && *asc < per_asc {
            *skill += 1;
            *asc += 1;
            taken[i] = true;
        }
    }
    let mut left = n.saturating_sub(taken.iter().filter(|t| **t).count());
    for t in taken.iter_mut().filter(|t| !**t) {
        if left == 0 {
            break;
        }
        *t = true;
        left -= 1;
    }
    ensure_every_defence(&sorted, &mut taken);
    sorted
        .into_iter()
        .zip(taken)
        .filter_map(|(c, t)| t.then_some(c))
        .collect()
}

/// Every defence archetype of the class keeps at least its best combo (tester finding: the
/// small per-defence pre-score step pushed Mercenary Evasion out of the top 60). It replaces
/// the lowest picked combo of the most represented defence.
fn ensure_every_defence(sorted: &[ComboSpec], taken: &mut [bool]) {
    let defences: BTreeSet<_> = sorted.iter().map(|c| c.defence as u8).collect();
    for d in defences {
        if (0..sorted.len()).any(|i| taken[i] && sorted[i].defence as u8 == d) {
            continue;
        }
        let Some(best) = (0..sorted.len()).find(|&i| sorted[i].defence as u8 == d) else {
            continue;
        };
        let count = |x: u8| {
            (0..sorted.len())
                .filter(|&i| taken[i] && sorted[i].defence as u8 == x)
                .count()
        };
        let most = (0..sorted.len())
            .filter(|&i| taken[i])
            .map(|i| sorted[i].defence as u8)
            .max_by_key(|&x| (count(x), x));
        let victim = most.and_then(|m| {
            (0..sorted.len())
                .rev()
                .find(|&i| taken[i] && sorted[i].defence as u8 == m)
        });
        if let Some(v) = victim {
            taken[v] = false;
            taken[best] = true;
        }
    }
}
