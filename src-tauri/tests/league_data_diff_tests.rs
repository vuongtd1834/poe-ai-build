//! League data diff on synthetic dumps: added/removed/changed gems, uniques and notable or
//! keystone passives (ascendancy-qualified names), and deterministic output.

use pob_ai::league::data_diff::{diff, DataDiff};
use pob_ai::pob_data::data_dump_types::DataDump;
use serde_json::{json, Value};

fn gem(name: &str, tags: &[&str], req_dex: f64) -> Value {
    json!({"id": name.replace(' ', ""), "name": name, "support": false,
           "tags": tags, "req_dex": req_dex, "skill_types": ["Spell"], "weapon_types": []})
}

fn unique(name: &str, raw: &str) -> Value {
    json!({"name": name, "base": "Base", "type": "Ring", "raw": raw})
}

fn node(id: u32, name: &str, kind: &str, asc: Option<&str>, stats: &[&str]) -> Value {
    json!({"id": id, "name": name, "type": kind, "ascendancy": asc, "stats": stats})
}

fn dump(gems: Vec<Value>, uniques: Vec<Value>, nodes: Vec<Value>) -> DataDump {
    serde_json::from_value(json!({
        "tree": {"tree_version": "t", "nodes": nodes, "classes": []},
        "gems": gems,
        "uniques": uniques,
    }))
    .expect("synthetic dump")
}

fn base() -> DataDump {
    dump(
        vec![
            gem("Fireball", &["Fire", "Spell"], 0.0),
            gem("Old Gem", &["Cold"], 0.0),
            gem("Stable", &["Lightning"], 10.0),
        ],
        vec![
            unique("Rain of Fire", "raw a"),
            unique("Gone Ring", "raw g"),
        ],
        vec![
            node(1, "Pain Attunement", "Notable", None, &["+10% dmg"]),
            node(2, "Iron Will", "Keystone", None, &["Keystone"]),
            node(3, "Plain", "Normal", None, &["+5 life"]),
            node(4, "Warden Notable", "Notable", Some("Warden"), &["x"]),
        ],
    )
}

fn current() -> DataDump {
    dump(
        vec![
            gem("Fireball", &["Fire", "Spell", "Mana"], 0.0), // tags changed
            gem("New Gem", &["Cold"], 0.0),                   // added
            gem("Stable", &["Lightning"], 10.0),              // unchanged
        ],
        vec![unique("Rain of Fire", "raw b"), unique("New Ring", "raw n")], // changed, added, removed
        vec![
            node(1, "Pain Attunement", "Notable", None, &["+10% dmg"]), // unchanged
            node(2, "Iron Will", "Keystone", None, &["Keystone v2"]),   // changed stats
            node(5, "Fresh Notable", "Notable", None, &["y"]),          // added
            node(4, "Warden Notable", "Notable", Some("Warden"), &["x"]), // unchanged
            node(6, "Warden Notable", "Notable", Some("Chieftain"), &["z"]), // same name, other asc
            node(3, "Plain", "Normal", None, &["+9 life"]),             // normal nodes ignored
        ],
    )
}

#[test]
fn gems_uniques_and_passives_are_diffed_by_name() {
    let d: DataDiff = diff(&base(), &current());
    assert_eq!(d.gems.added, vec!["New Gem"]);
    assert_eq!(d.gems.removed, vec!["Old Gem"]);
    assert_eq!(d.gems.changed, vec!["Fireball"]);
    assert_eq!(d.uniques.added, vec!["New Ring"]);
    assert_eq!(d.uniques.removed, vec!["Gone Ring"]);
    assert_eq!(d.uniques.changed, vec!["Rain of Fire"]);
    assert_eq!(
        d.passives.added,
        vec!["Fresh Notable", "Warden Notable (Chieftain)"]
    );
    assert_eq!(d.passives.changed, vec!["Iron Will"]);
    assert!(d.passives.removed.is_empty());
}

#[test]
fn ascendancy_qualifies_passive_names_and_normal_nodes_are_ignored() {
    let d = diff(&base(), &base());
    assert!(d.passives.is_empty());
    // "Warden Notable (Warden)" is keyed apart from a same-named notable of another ascendancy.
    let only_chieftain = dump(
        vec![],
        vec![],
        vec![node(
            6,
            "Warden Notable",
            "Notable",
            Some("Chieftain"),
            &["z"],
        )],
    );
    let d = diff(&base(), &only_chieftain);
    assert_eq!(d.passives.added, vec!["Warden Notable (Chieftain)"]);
    assert_eq!(
        d.passives.removed,
        vec!["Iron Will", "Pain Attunement", "Warden Notable (Warden)"]
    );
}

#[test]
fn identical_dumps_give_an_empty_diff() {
    let d = diff(&base(), &base());
    assert!(d.gems.is_empty() && d.uniques.is_empty() && d.passives.is_empty());
}

#[test]
fn output_lists_are_sorted_regardless_of_input_order() {
    let mut gems: Vec<Value> = (0..5)
        .map(|i| gem(&format!("G{}", 4 - i), &[], 0.0))
        .collect();
    gems.reverse();
    let d = diff(&dump(vec![], vec![], vec![]), &dump(gems, vec![], vec![]));
    assert_eq!(d.gems.added, vec!["G0", "G1", "G2", "G3", "G4"]);
}

#[test]
fn diff_survives_a_json_round_trip() {
    let d = diff(&base(), &current());
    let back: DataDiff = serde_json::from_str(&serde_json::to_string(&d).unwrap()).unwrap();
    assert_eq!(back, d);
}
