//! Class attribute profiles, read from the tree's class base attributes (dump `ClassInfo`):
//! the attribute(s) with the highest base value are the class's own. They decide which skill
//! gems a class leads with, the primary attribute for attribute nodes, and the defence
//! archetypes worth building.

use super::combo_types::Defence;
use crate::pob_data::data_dump_types::{ClassInfo, GemInfo};
use crate::pob_worker::build_ops::Attr;

#[derive(Debug, Clone, PartialEq)]
pub struct ClassProfile {
    /// Class attributes, strongest first (ties: Str, Dex, Int order).
    pub attrs: Vec<Attr>,
}

impl ClassProfile {
    pub fn from_class(c: &ClassInfo) -> Self {
        let base = [
            (Attr::Str, c.base_str),
            (Attr::Dex, c.base_dex),
            (Attr::Int, c.base_int),
        ];
        let top = base.iter().map(|(_, v)| *v).fold(f64::MIN, f64::max);
        let attrs = base
            .iter()
            .filter(|(_, v)| *v >= top && top > 0.0)
            .map(|(a, _)| *a)
            .collect::<Vec<_>>();
        // Old dumps without base attributes: treat as Int (casters), the v1 default.
        Self {
            attrs: if attrs.is_empty() {
                vec![Attr::Int]
            } else {
                attrs
            },
        }
    }

    pub fn primary(&self) -> Attr {
        self.attrs[0]
    }

    pub fn has(&self, a: Attr) -> bool {
        self.attrs.contains(&a)
    }

    /// A socketable gem whose main requirement attribute is one of the class's own.
    pub fn fits_gem(&self, g: &GemInfo) -> bool {
        let reqs = [
            (Attr::Str, g.req_str),
            (Attr::Dex, g.req_dex),
            (Attr::Int, g.req_int),
        ];
        let top = reqs.iter().map(|(_, v)| *v).fold(0.0, f64::max);
        if top <= 0.0 {
            // No attribute requirement: granted by an item, ascendancy or weapon (Bow Shot,
            // Frostflame Nova...), not a gem the player socket-picks.
            return false;
        }
        reqs.iter().any(|(a, v)| *v >= top && self.has(*a))
    }

    /// Defence archetypes for this class: its own armour types plus a hybrid for two-attribute
    /// classes (Str -> Life/armour, Dex -> Evasion, Int -> Energy Shield).
    pub fn defences(&self) -> Vec<Defence> {
        let mut out: Vec<Defence> = self
            .attrs
            .iter()
            .map(|a| match a {
                Attr::Str => Defence::Life,
                Attr::Dex => Defence::Evasion,
                Attr::Int => Defence::EnergyShield,
            })
            .collect();
        if self.attrs.len() > 1 {
            out.push(Defence::Hybrid);
        }
        out
    }

    /// PoB armour subtype for a defence on this class (rare template base choice).
    pub fn armour_kind(&self, d: Defence) -> &'static str {
        match d {
            Defence::Life => "armour",
            Defence::Evasion => "evasion",
            Defence::EnergyShield => "es",
            Defence::Hybrid => match (
                self.has(Attr::Str),
                self.has(Attr::Dex),
                self.has(Attr::Int),
            ) {
                (true, true, _) => "armour_evasion",
                (true, _, true) => "armour_es",
                _ => "evasion_es",
            },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn class(name: &str, s: f64, d: f64, i: f64) -> ClassInfo {
        ClassInfo {
            id: 0,
            name: name.into(),
            start_node: None,
            ascendancies: vec![],
            base_str: s,
            base_dex: d,
            base_int: i,
        }
    }

    #[test]
    fn attributes_defences_and_armour_kinds_follow_base_attributes() {
        let sorc = ClassProfile::from_class(&class("Sorceress", 7.0, 7.0, 15.0));
        assert_eq!(sorc.attrs, vec![Attr::Int]);
        assert_eq!(sorc.defences(), vec![Defence::EnergyShield]);
        let monk = ClassProfile::from_class(&class("Monk", 7.0, 11.0, 11.0));
        assert_eq!(monk.attrs, vec![Attr::Dex, Attr::Int]);
        assert_eq!(
            monk.defences(),
            vec![Defence::Evasion, Defence::EnergyShield, Defence::Hybrid]
        );
        assert_eq!(monk.armour_kind(Defence::Hybrid), "evasion_es");
        let merc = ClassProfile::from_class(&class("Mercenary", 11.0, 11.0, 7.0));
        assert_eq!(merc.armour_kind(Defence::Hybrid), "armour_evasion");
        let druid = ClassProfile::from_class(&class("Druid", 11.0, 7.0, 11.0));
        assert_eq!(druid.armour_kind(Defence::Hybrid), "armour_es");
        assert_eq!(
            ClassProfile::from_class(&class("Old", 0.0, 0.0, 0.0)).attrs,
            vec![Attr::Int]
        );
    }
}
