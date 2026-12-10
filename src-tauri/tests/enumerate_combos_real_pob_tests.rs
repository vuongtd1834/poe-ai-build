//! Combo enumeration on the real PoB dump, for every class in it (phase 4 success criteria):
//! at least one combo per class, unique ids, every item template resolves, no main skill
//! without an attribute requirement, attack skills get a weapon kit matching their weapon types.

mod common;

use std::collections::BTreeSet;

use pob_ai::build_engine::budget_tiers::Tier;
use pob_ai::build_engine::class_profiles::ClassProfile;
use pob_ai::build_engine::combo_types::ComboSpec;
use pob_ai::build_engine::enumerate_combos::{enumerate_combos, TOP_COMBOS};
use pob_ai::build_engine::rare_item_templates::{load_templates, template_ops};
use pob_ai::optimizer::build_session::BuildSession;
use pob_ai::pob_data::data_dump_types::{DataDump, GemInfo};

/// Every rule a combo must satisfy; returns the first violation as text.
fn check_combo(dump: &DataDump, class: &str, combo: &ComboSpec) -> Result<(), String> {
    let class_info = dump
        .tree
        .classes
        .iter()
        .find(|c| c.name == class)
        .ok_or("class missing")?;
    let profile = ClassProfile::from_class(class_info);
    let id = &combo.combo_id;

    for tier in Tier::ALL {
        template_ops(&combo.item_template, tier)
            .map_err(|e| format!("{id}: template {} at {tier:?}: {e}", combo.item_template))?;
    }

    let armour = profile.armour_kind(combo.defence);
    if !combo.item_template.ends_with(&format!("+{armour}")) {
        return Err(format!(
            "{id}: template {} does not match armour kind {armour}",
            combo.item_template
        ));
    }

    let variants: Vec<&GemInfo> = dump
        .gems
        .iter()
        .filter(|g| g.name == combo.main_skill)
        .collect();
    if variants.is_empty() {
        return Err(format!(
            "{id}: main skill '{}' not in dump",
            combo.main_skill
        ));
    }
    let kit = load_templates()
        .weapon_kits
        .iter()
        .find(|k| k.id == combo.weapon_kit())
        .ok_or_else(|| format!("{id}: unknown weapon kit {}", combo.weapon_kit()))?;

    // The variant the combo was enumerated from: the one that carries the attribute requirement.
    let fitted = variants
        .iter()
        .filter(|g| profile.fits_gem(g))
        .collect::<Vec<_>>();
    if fitted.is_empty() {
        return Err(format!(
            "{id}: no variant of '{}' fits the class",
            combo.main_skill
        ));
    }
    for g in &fitted {
        let total = g.req_str + g.req_dex + g.req_int;
        if total <= 0.0 {
            return Err(format!("{id}: zero-requirement gem {}", g.name));
        }
        if g.weapon_types.is_empty() {
            // Spell: the caster kit carries no weapon requirement.
            if !kit.weapon_types.is_empty() {
                return Err(format!(
                    "{id}: spell {} got weapon kit {} ({:?})",
                    g.name, kit.id, kit.weapon_types
                ));
            }
        } else if !kit.weapon_types.iter().any(|w| g.weapon_types.contains(w)) {
            return Err(format!(
                "{id}: attack {} ({:?}) got kit {} ({:?}) with no matching weapon type",
                g.name, g.weapon_types, kit.id, kit.weapon_types
            ));
        }
    }
    Ok(())
}

#[test]
fn every_class_yields_unique_valid_combos() {
    let Some(mut w) = common::spawn_worker() else {
        return;
    };
    w.new_build("Sorceress", "", 90).unwrap();
    let dump = w.dump().unwrap();
    assert!(!dump.tree.classes.is_empty(), "dump has no classes");

    let mut failures = Vec::new();
    for class in dump.tree.classes.iter().map(|c| c.name.as_str()) {
        let all = enumerate_combos(&dump, class, usize::MAX);
        if all.is_empty() {
            failures.push(format!("{class}: no combos"));
            continue;
        }
        let unique: BTreeSet<&str> = all.iter().map(|c| c.combo_id.as_str()).collect();
        if unique.len() != all.len() {
            failures.push(format!(
                "{class}: {} duplicate combo ids",
                all.len() - unique.len()
            ));
        }
        let top = enumerate_combos(&dump, class, TOP_COMBOS);
        if top.len() != all.len().min(TOP_COMBOS) {
            failures.push(format!("{class}: top list has {} entries", top.len()));
        }
        eprintln!("{class}: {} combos, top {}", all.len(), top.len());
        for combo in &all {
            if let Err(e) = check_combo(&dump, class, combo) {
                failures.push(e);
            }
        }
    }
    assert!(
        failures.is_empty(),
        "combo violations:\n{}",
        failures.join("\n")
    );
}

#[test]
fn every_defence_archetype_of_each_class_is_enumerated() {
    let Some(mut w) = common::spawn_worker() else {
        return;
    };
    w.new_build("Sorceress", "", 90).unwrap();
    let dump = w.dump().unwrap();
    for class in &dump.tree.classes {
        let profile = ClassProfile::from_class(class);
        let combos = enumerate_combos(&dump, &class.name, TOP_COMBOS);
        // Each defence archetype of the class should appear among its combos, unless the class
        // has no fitting skill for it (then the test documents the gap instead of hiding it).
        for defence in profile.defences() {
            let present = combos.iter().any(|c| c.defence == defence);
            assert!(
                present,
                "{}: no combo for defence {defence:?} (profile {:?})",
                class.name, profile.attrs
            );
        }
    }
}
