//! Every rare template (weapon kit × armour set × tier) parses strictly in the pinned PoB
//! (the worker rejects unknown bases and unparsed mod lines), and the dump carries the
//! phase-4 fields: class base attributes, skill weapon types, supported uniques.

mod common;

use pob_ai::build_engine::budget_tiers::Tier;
use pob_ai::build_engine::class_profiles::ClassProfile;
use pob_ai::build_engine::rare_item_templates::{load_templates, template_ops};
use pob_ai::optimizer::build_session::BuildSession;
use pob_ai::pob_worker::build_ops::Attr;

#[test]
fn every_template_parses_at_every_tier() {
    let Some(mut w) = common::spawn_worker() else {
        return;
    };
    let file = load_templates();
    let mut checked = 0;
    for kit in &file.weapon_kits {
        for armour in &file.armour_sets {
            let id = format!("{}+{}", kit.id, armour.id);
            for tier in Tier::ALL {
                w.new_build("Sorceress", "", tier.params().character_level)
                    .unwrap();
                let ops = template_ops(&id, tier).unwrap();
                w.commit(&ops)
                    .unwrap_or_else(|e| panic!("{id} at {tier:?}: {e}"));
                checked += 1;
            }
        }
    }
    assert_eq!(checked, file.weapon_kits.len() * file.armour_sets.len() * 4);
}

#[test]
fn dump_has_class_attributes_weapon_types_and_uniques() {
    let Some(mut w) = common::spawn_worker() else {
        return;
    };
    w.new_build("Sorceress", "", 90).unwrap();
    let dump = w.dump().unwrap();
    let class = |n: &str| {
        let c = dump.tree.classes.iter().find(|c| c.name == n).unwrap();
        ClassProfile::from_class(c).attrs
    };
    assert_eq!(class("Sorceress"), vec![Attr::Int]);
    assert_eq!(class("Warrior"), vec![Attr::Str]);
    assert_eq!(class("Ranger"), vec![Attr::Dex]);
    assert_eq!(class("Monk"), vec![Attr::Dex, Attr::Int]);
    assert_eq!(class("Mercenary"), vec![Attr::Str, Attr::Dex]);

    let gem = |n: &str| dump.gems.iter().find(|g| g.name == n).unwrap();
    assert!(gem("Spark").weapon_types.is_empty());
    assert!(gem("Lightning Arrow")
        .weapon_types
        .iter()
        .any(|t| t == "Bow"));

    let supported = dump.uniques.iter().filter(|u| u.supported).count();
    assert!(dump.uniques.len() > 200, "{} uniques", dump.uniques.len());
    assert!(supported > 100, "{supported} supported uniques");
    let any_ring = dump
        .uniques
        .iter()
        .find(|u| u.supported && u.kind == "Ring")
        .unwrap();
    w.commit(&[pob_ai::pob_worker::build_ops::BuildOp::SetItem {
        slot: "Ring 1".into(),
        raw: any_ring.raw.clone(),
    }])
    .unwrap_or_else(|e| panic!("unique {}: {e}", any_ring.name));
}
