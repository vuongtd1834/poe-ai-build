//! Main skill group: active gem + supports compatible by PoB's own matching (dump
//! `supports_actives`, audit A11), one support per family across the build (PoE2 rule),
//! ranked by tag overlap. Remaining compatible supports are swap alternatives.

use std::collections::BTreeSet;

use crate::pob_data::data_dump_types::GemInfo;
use crate::pob_worker::build_ops::GemSpec;

/// Support mechanics that only make sense when the active skill already has them.
const MECHANIC_TAGS: [&str; 8] = ["trap", "totem", "mine", "minion", "meta", "trigger", "channelling", "attack"];
const IGNORED_TAGS: [&str; 2] = ["support", "grants_active_skill"];

#[derive(Debug, Clone, PartialEq)]
pub struct GemPlan {
    pub gems: Vec<GemSpec>,
    /// Compatible supports not in `gems`, best first (optimizer swap candidates).
    pub alternates: Vec<GemSpec>,
}

pub fn gem_level(g: &GemInfo) -> u32 {
    g.max_level.clamp(1, 20)
}

fn tier_bonus(name: &str) -> f64 {
    if name.ends_with(" III") {
        0.6
    } else if name.ends_with(" II") {
        0.3
    } else {
        0.0
    }
}

/// Ranked compatible supports for `active`, excluding used families.
pub fn ranked_supports<'a>(gems: &'a [GemInfo], active: &GemInfo, damage_tags: &[String], used_families: &BTreeSet<String>) -> Vec<&'a GemInfo> {
    let wanted: BTreeSet<&str> = active.tags.iter().map(String::as_str).chain(damage_tags.iter().map(String::as_str)).collect();
    let mut ranked: Vec<(f64, &GemInfo)> = gems
        .iter()
        .filter(|g| g.support && !g.is_unique_variant() && g.supports_actives.iter().any(|a| a == &active.name))
        .filter(|g| !used_families.contains(&g.family))
        .filter(|g| !g.tags.iter().any(|t| MECHANIC_TAGS.contains(&t.as_str()) && !active.has_tag(t)))
        .map(|g| {
            let overlap = g.tags.iter().filter(|t| !IGNORED_TAGS.contains(&t.as_str()) && wanted.contains(t.as_str())).count();
            (1.0 + overlap as f64 + tier_bonus(&g.name), g)
        })
        .collect();
    ranked.sort_by(|(sa, a), (sb, b)| sb.total_cmp(sa).then_with(|| a.name.cmp(&b.name)));
    // Keep the best tier per family only.
    let mut seen = BTreeSet::new();
    ranked.into_iter().filter(|(_, g)| seen.insert(g.family.clone())).map(|(_, g)| g).collect()
}

pub fn plan_main_group(gems: &[GemInfo], main_skill: &str, damage_tags: &[String], max_supports: usize) -> Result<GemPlan, String> {
    let active = gems
        .iter()
        .find(|g| g.name == main_skill && g.is_active_skill() && !g.is_unique_variant())
        .ok_or_else(|| format!("unknown active skill gem '{main_skill}'"))?;
    let ranked = ranked_supports(gems, active, damage_tags, &BTreeSet::new());
    let spec = |g: &GemInfo| GemSpec { id: Some(g.id.clone()), name: g.name.clone(), level: gem_level(g), quality: 0 };
    let mut out = vec![GemSpec { id: Some(active.id.clone()), name: active.name.clone(), level: 20, quality: 0 }];
    out.extend(ranked.iter().take(max_supports).map(|g| spec(g)));
    let alternates = ranked.iter().skip(max_supports).map(|g| spec(g)).collect();
    Ok(GemPlan { gems: out, alternates })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn gem(name: &str, support: bool, family: &str, tags: &[&str], supports: &[&str]) -> GemInfo {
        GemInfo {
            id: name.into(),
            name: name.into(),
            support,
            tags: tags.iter().map(|s| s.to_string()).collect(),
            req_str: 0.0,
            req_dex: 0.0,
            req_int: 100.0,
            max_level: if support { 1 } else { 20 },
            family: family.into(),
            skill_types: vec![],
            supports_actives: supports.iter().map(|s| s.to_string()).collect(),
        }
    }

    #[test]
    fn picks_compatible_relevant_supports_one_per_family() {
        let gems = vec![
            gem("Spark", false, "Spark", &["grants_active_skill", "spell", "lightning", "projectile"], &[]),
            gem("Pierce I", true, "Pierce", &["support", "projectile"], &["Spark"]),
            gem("Pierce II", true, "Pierce", &["support", "projectile"], &["Spark"]),
            gem("Lightning Pen", true, "LPen", &["support", "lightning"], &["Spark"]),
            gem("Trap Thrower", true, "Trap", &["support", "trap"], &["Spark"]),
            gem("Melee Only", true, "Melee", &["support"], &["Strike"]),
        ];
        let plan = plan_main_group(&gems, "Spark", &["lightning".into()], 1).unwrap();
        let names: Vec<_> = plan.gems.iter().map(|g| g.name.as_str()).collect();
        assert_eq!(names, ["Spark", "Pierce II"], "highest tag overlap + tier wins");
        let alts: Vec<_> = plan.alternates.iter().map(|g| g.name.as_str()).collect();
        assert_eq!(alts, ["Lightning Pen"], "one per family; trap + incompatible excluded");
        assert!(plan_main_group(&gems, "Nope", &[], 5).is_err());
    }
}
