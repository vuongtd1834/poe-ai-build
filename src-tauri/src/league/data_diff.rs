//! What changed between the league's baseline PoB data and the current one (audit A3): gems,
//! uniques and notable/keystone passives, by name. Both dumps come from pinned, verified
//! installs, each dumped under its own lease. Output is sorted (deterministic prompts).

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::pob_data::data_dump_types::DataDump;

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NameDiff {
    pub added: Vec<String>,
    pub removed: Vec<String>,
    pub changed: Vec<String>,
}

impl NameDiff {
    pub fn is_empty(&self) -> bool {
        self.added.is_empty() && self.removed.is_empty() && self.changed.is_empty()
    }

    /// Names that are new or changed (what a shortlist should look at first).
    pub fn touched(&self) -> impl Iterator<Item = &String> {
        self.added.iter().chain(self.changed.iter())
    }
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DataDiff {
    pub gems: NameDiff,
    pub uniques: NameDiff,
    pub passives: NameDiff,
}

/// Diff two name -> fingerprint maps.
fn diff_maps(old: &BTreeMap<String, String>, new: &BTreeMap<String, String>) -> NameDiff {
    let mut d = NameDiff::default();
    for (name, fp) in new {
        match old.get(name) {
            None => d.added.push(name.clone()),
            Some(o) if o != fp => d.changed.push(name.clone()),
            _ => {}
        }
    }
    d.removed = old
        .keys()
        .filter(|k| !new.contains_key(*k))
        .cloned()
        .collect();
    d
}

/// Gem fingerprint: what decides how a gem plays in the engine.
fn gems(d: &DataDump) -> BTreeMap<String, String> {
    d.gems
        .iter()
        .map(|g| {
            let fp = format!(
                "{}|{:?}|{:?}|{}/{}/{}|{:?}",
                g.support, g.tags, g.skill_types, g.req_str, g.req_dex, g.req_int, g.weapon_types
            );
            (g.name.clone(), fp)
        })
        .collect()
}

fn uniques(d: &DataDump) -> BTreeMap<String, String> {
    d.uniques
        .iter()
        .map(|u| (u.name.clone(), u.raw.clone()))
        .collect()
}

fn passives(d: &DataDump) -> BTreeMap<String, String> {
    d.tree
        .nodes
        .iter()
        .filter(|n| n.kind == "Notable" || n.kind == "Keystone")
        .map(|n| {
            let name = match &n.ascendancy {
                Some(a) => format!("{} ({a})", n.name),
                None => n.name.clone(),
            };
            (name, n.stats.join("\n"))
        })
        .collect()
}

pub fn diff(baseline: &DataDump, current: &DataDump) -> DataDiff {
    DataDiff {
        gems: diff_maps(&gems(baseline), &gems(current)),
        uniques: diff_maps(&uniques(baseline), &uniques(current)),
        passives: diff_maps(&passives(baseline), &passives(current)),
    }
}
