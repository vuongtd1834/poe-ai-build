//! Static rare item templates (audit A13): literal PoB item text, embedded at compile time and
//! pinned to a PoB commit. A build's gear is a weapon kit (chosen by the main skill's weapon
//! type), an armour set (by defence) and jewellery. Lines are written for the endgame tier;
//! other tiers scale every number by `rare_scale` and rewrite `Item Level` (no mod-tier engine
//! in v1).

use serde::Deserialize;

use super::budget_tiers::Tier;
use crate::pob_worker::build_ops::Attr;
use crate::pob_worker::build_ops::BuildOp;

const TEMPLATES_JSON: &str = include_str!("data/rare-item-templates.json");

#[derive(Debug, Clone, Deserialize)]
pub struct TemplateFile {
    pub version: u32,
    pub pob_commit: String,
    pub weapon_kits: Vec<WeaponKit>,
    pub armour_sets: Vec<ArmourSet>,
    pub jewellery: Vec<TemplateItem>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct WeaponKit {
    pub id: String,
    /// PoB `weaponTypes` this kit satisfies (empty = spells, no weapon requirement).
    pub weapon_types: Vec<String>,
    pub description: String,
    pub items: Vec<TemplateItem>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct ArmourSet {
    pub id: String,
    pub items: Vec<TemplateItem>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct TemplateItem {
    pub slot: String,
    pub lines: Vec<String>,
}

pub fn load_templates() -> &'static TemplateFile {
    static FILE: std::sync::OnceLock<TemplateFile> = std::sync::OnceLock::new();
    FILE.get_or_init(|| {
        serde_json::from_str(TEMPLATES_JSON).expect("embedded rare-item-templates.json is valid")
    })
}

/// Kit for a skill's weapon types: spells (no types) -> `caster`; else the first kit that
/// covers one of the types. `None`: no template for that weapon (combo not buildable).
pub fn kit_for_weapon_types(types: &[String]) -> Option<&'static str> {
    kit_for_class(types, &[])
}

/// Main attributes of a kit's weapon bases (which classes wield it naturally).
fn kit_attrs(kit: &str) -> &'static [Attr] {
    match kit {
        "caster" => &[Attr::Int],
        "bow" | "spear" => &[Attr::Dex],
        "crossbow" => &[Attr::Str, Attr::Dex],
        "quarterstaff" => &[Attr::Dex, Attr::Int],
        "mace_2h" | "mace_1h" => &[Attr::Str],
        "talisman" => &[Attr::Str, Attr::Int],
        _ => &[],
    }
}

/// Kit for a skill on a class (review M4): among the kits that satisfy the skill's weapon
/// types, prefer one whose bases use the class's attributes; else the first that fits.
pub fn kit_for_class(types: &[String], class_attrs: &[Attr]) -> Option<&'static str> {
    let kits = &load_templates().weapon_kits;
    let fits: Vec<&WeaponKit> = if types.is_empty() {
        kits.iter().filter(|k| k.weapon_types.is_empty()).collect()
    } else {
        kits.iter()
            .filter(|k| k.weapon_types.iter().any(|w| types.contains(w)))
            .collect()
    };
    fits.iter()
        .find(|k| kit_attrs(&k.id).iter().any(|a| class_attrs.contains(a)))
        .or(fits.first())
        .map(|k| k.id.as_str())
}

/// Lines that keep their numbers at every tier (review H1/H2): resists (PoB applies the same
/// -60% at every tier, so tier targets are met by the same lines) and attributes (base
/// requirements do not scale with the tier).
fn keeps_numbers(line: &str) -> bool {
    let l = line.to_lowercase();
    l.contains("resistance")
        || l.contains("to strength")
        || l.contains("to dexterity")
        || l.contains("to intelligence")
        || l.contains("to all attributes")
}

/// Scale the numbers of one mod line (at least 1). Decimals keep one decimal place.
pub fn scale_line(line: &str, factor: f64) -> String {
    if (factor - 1.0).abs() < f64::EPSILON || keeps_numbers(line) {
        return line.to_string();
    }
    let mut out = String::with_capacity(line.len());
    let mut num = String::new();
    let flush = |num: &mut String, out: &mut String| {
        if num.is_empty() {
            return;
        }
        let trailing_dot = num.ends_with('.');
        let digits = num.trim_end_matches('.');
        let n: f64 = digits.parse().unwrap_or(0.0);
        if digits.contains('.') {
            out.push_str(&format!("{:.1}", (n * factor).max(0.1)));
        } else {
            out.push_str(&((n * factor).round().max(1.0) as i64).to_string());
        }
        if trailing_dot {
            out.push('.');
        }
        num.clear();
    };
    for c in line.chars() {
        if c.is_ascii_digit() || (c == '.' && !num.is_empty()) {
            num.push(c);
        } else {
            flush(&mut num, &mut out);
            out.push(c);
        }
    }
    flush(&mut num, &mut out);
    out
}

/// Item text for `tier`: header lines kept, `Item Level` rewritten, mod lines scaled.
pub fn item_text(item: &TemplateItem, tier: Tier) -> String {
    let p = tier.params();
    let mut mods_started = false;
    let lines: Vec<String> = item
        .lines
        .iter()
        .map(|l| {
            if l.starts_with("Item Level:") {
                format!("Item Level: {}", p.item_level)
            } else if l.starts_with("Implicits:") {
                mods_started = true;
                l.clone()
            } else if mods_started {
                scale_line(l, p.rare_scale)
            } else {
                l.clone()
            }
        })
        .collect();
    lines.join("\n")
}

/// `set_item` ops for template id `"<kit>+<armour>"` at `tier`.
pub fn template_ops(id: &str, tier: Tier) -> Result<Vec<BuildOp>, String> {
    let file = load_templates();
    let (kit_id, armour_id) = id
        .split_once('+')
        .ok_or_else(|| format!("item template '{id}' is not '<kit>+<armour>'"))?;
    let kit = file
        .weapon_kits
        .iter()
        .find(|k| k.id == kit_id)
        .ok_or_else(|| format!("unknown weapon kit '{kit_id}'"))?;
    let armour = file
        .armour_sets
        .iter()
        .find(|a| a.id == armour_id)
        .ok_or_else(|| format!("unknown armour set '{armour_id}'"))?;
    Ok(kit
        .items
        .iter()
        .chain(&armour.items)
        .chain(&file.jewellery)
        .map(|i| BuildOp::SetItem {
            slot: i.slot.clone(),
            raw: item_text(i, tier),
        })
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn embedded_templates_are_well_formed_and_compose_without_slot_clashes() {
        let file = load_templates();
        assert_eq!(file.pob_commit.len(), 40);
        for kit in &file.weapon_kits {
            for armour in &file.armour_sets {
                let id = format!("{}+{}", kit.id, armour.id);
                let ops = template_ops(&id, Tier::Endgame).unwrap();
                let mut slots: Vec<_> = ops
                    .iter()
                    .map(|o| match o {
                        BuildOp::SetItem { slot, raw } => {
                            assert!(raw.starts_with("Rarity: RARE\n"), "{id} {slot}");
                            slot.clone()
                        }
                        _ => unreachable!(),
                    })
                    .collect();
                let n = slots.len();
                slots.sort();
                slots.dedup();
                assert_eq!(slots.len(), n, "{id}: duplicate slot");
            }
        }
        assert!(template_ops("caster+es", Tier::Mid).unwrap().len() >= 10);
        assert!(template_ops("nope+es", Tier::Endgame).is_err());
        assert!(template_ops("caster", Tier::Endgame).is_err());
    }

    #[test]
    fn kits_follow_weapon_types_and_tiers_scale_numbers() {
        assert_eq!(kit_for_weapon_types(&[]), Some("caster"));
        assert_eq!(kit_for_weapon_types(&["Bow".into()]), Some("bow"));
        assert_eq!(
            kit_for_weapon_types(&["Claw".into(), "Staff".into()]),
            Some("quarterstaff")
        );
        assert_eq!(kit_for_weapon_types(&["Fishing Rod".into()]), None);
        let maces = [
            "Bow".to_string(),
            "One Hand Mace".into(),
            "Two Hand Mace".into(),
        ];
        assert_eq!(kit_for_class(&maces, &[Attr::Str]), Some("mace_2h"));
        assert_eq!(kit_for_class(&maces, &[Attr::Dex]), Some("bow"));
        assert_eq!(
            scale_line("Adds 40 to 75 Physical Damage", 0.5),
            "Adds 20 to 38 Physical Damage"
        );
        assert_eq!(
            scale_line("+3 to Level of all Spell Skills", 0.45),
            "+1 to Level of all Spell Skills"
        );
        assert_eq!(
            scale_line("+40% to Fire Resistance", 0.45),
            "+40% to Fire Resistance"
        );
        assert_eq!(scale_line("+40 to Dexterity", 0.45), "+40 to Dexterity");
        assert_eq!(
            scale_line("2.5% of Damage Leeched as Life", 0.5),
            "1.2% of Damage Leeched as Life"
        );
        let item = TemplateItem {
            slot: "Helmet".into(),
            lines: [
                "Rarity: RARE",
                "pob-ai 2 Crown",
                "Ancestral Tiara",
                "Item Level: 82",
                "Implicits: 0",
                "+80 to maximum Energy Shield",
            ]
            .map(String::from)
            .to_vec(),
        };
        let ls = item_text(&item, Tier::LeagueStart);
        assert!(
            ls.contains("pob-ai 2 Crown\n")
                && ls.contains("Item Level: 65\n")
                && ls.ends_with("+36 to maximum Energy Shield"),
            "{ls}"
        );
    }
}
