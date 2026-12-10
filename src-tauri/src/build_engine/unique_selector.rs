//! Unique item candidates for a tier (audit A13). Only uniques PoB fully supports (dump
//! `supported`) for armour and jewellery slots; weapons come from the weapon kit. Price rule:
//! known price -> must fit the tier cap; unknown price -> allowed with a `price_unknown` badge,
//! except at league start where only the hand-curated cheap list is allowed.

use serde::{Deserialize, Serialize};

use super::budget_tiers::Tier;
use crate::pob_data::data_dump_types::{DataDump, UniqueInfo};

const CHEAP_UNIQUES_JSON: &str = include_str!("data/cheap-uniques.json");

#[derive(Deserialize)]
struct CheapList {
    names: Vec<String>,
}

fn cheap_uniques() -> &'static [String] {
    static LIST: std::sync::OnceLock<Vec<String>> = std::sync::OnceLock::new();
    LIST.get_or_init(|| {
        serde_json::from_str::<CheapList>(CHEAP_UNIQUES_JSON)
            .expect("embedded cheap-uniques.json is valid")
            .names
    })
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct UniqueCandidate {
    pub name: String,
    pub slot: String,
    pub raw: String,
    pub price_div: Option<f64>,
    /// Shown as a badge: the price could not be checked (audit A13).
    pub price_unknown: bool,
}

/// Build slots a unique of PoB item type `kind` can go in (empty = not handled here).
pub fn slots_for(kind: &str) -> &'static [&'static str] {
    match kind {
        "Ring" => &["Ring 1", "Ring 2"],
        "Amulet" => &["Amulet"],
        "Belt" => &["Belt"],
        "Helmet" => &["Helmet"],
        "Body Armour" => &["Body Armour"],
        "Gloves" => &["Gloves"],
        "Boots" => &["Boots"],
        _ => &[],
    }
}

fn allowed(u: &UniqueInfo, tier: Tier, price: Option<f64>) -> bool {
    let p = tier.params();
    if !u.supported || u.req_level > f64::from(p.character_level) {
        return false;
    }
    match (price, p.unique_cap_div) {
        (Some(div), Some(cap)) => div <= cap,
        (Some(_), None) => true,
        (None, _) if tier == Tier::LeagueStart => cheap_uniques().contains(&u.name),
        (None, _) => true,
    }
}

/// Candidates for `slot` at `tier`, cheapest known price first, then by name.
pub fn unique_candidates(
    dump: &DataDump,
    tier: Tier,
    slot: &str,
    price_of: &dyn Fn(&str) -> Option<f64>,
) -> Vec<UniqueCandidate> {
    let mut out: Vec<UniqueCandidate> = dump
        .uniques
        .iter()
        .filter(|u| slots_for(&u.kind).contains(&slot))
        .filter_map(|u| {
            let price = price_of(&u.name);
            allowed(u, tier, price).then(|| UniqueCandidate {
                name: u.name.clone(),
                slot: slot.to_string(),
                raw: u.raw.clone(),
                price_div: price,
                price_unknown: price.is_none(),
            })
        })
        .collect();
    out.sort_by(|a, b| {
        let key = |c: &UniqueCandidate| c.price_div.unwrap_or(f64::MAX);
        key(a).total_cmp(&key(b)).then_with(|| a.name.cmp(&b.name))
    });
    out.dedup_by(|a, b| a.name == b.name);
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pob_data::data_dump_types::TreeDump;

    fn unique(name: &str, kind: &str, level: f64, supported: bool) -> UniqueInfo {
        UniqueInfo {
            name: name.into(),
            base: "b".into(),
            kind: kind.into(),
            req_level: level,
            supported,
            raw: format!("Rarity: UNIQUE\n{name}"),
        }
    }

    fn dump() -> DataDump {
        DataDump {
            tree: TreeDump {
                tree_version: "t".into(),
                nodes: vec![],
                classes: vec![],
            },
            gems: vec![],
            uniques: vec![
                unique("Goldrim", "Helmet", 1.0, true),
                unique("Pricey Crown", "Helmet", 60.0, true),
                unique("Mystery Hat", "Helmet", 40.0, true),
                unique("Broken Hat", "Helmet", 1.0, false),
                unique("Late Hat", "Helmet", 95.0, true),
                unique("Blackheart", "Ring", 1.0, true),
            ],
        }
    }

    fn names(c: &[UniqueCandidate]) -> Vec<&str> {
        c.iter().map(|c| c.name.as_str()).collect()
    }

    #[test]
    fn price_caps_unknown_badges_and_league_start_cheap_list() {
        let d = dump();
        let price = |n: &str| match n {
            "Pricey Crown" => Some(30.0),
            "Goldrim" => Some(0.01),
            _ => None,
        };
        let ls = unique_candidates(&d, Tier::LeagueStart, "Helmet", &price);
        assert_eq!(
            names(&ls),
            ["Goldrim"],
            "cap 0.2 div; unknown only if curated"
        );
        let end = unique_candidates(&d, Tier::Endgame, "Helmet", &price);
        assert_eq!(names(&end), ["Goldrim", "Pricey Crown", "Mystery Hat"]);
        assert!(end[2].price_unknown && !end[0].price_unknown);
        let mirror = unique_candidates(&d, Tier::Mirror, "Helmet", &price);
        assert_eq!(
            names(&mirror),
            ["Goldrim", "Pricey Crown", "Late Hat", "Mystery Hat"]
        );
        let no_prices = |_: &str| None;
        let ring = unique_candidates(&d, Tier::LeagueStart, "Ring 2", &no_prices);
        assert_eq!(names(&ring), ["Blackheart"]);
        assert!(ring[0].price_unknown);
    }
}
