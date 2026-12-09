//! Static rare item templates (audit A13): literal PoB item text per slot, embedded at
//! compile time and pinned to a PoB commit. No mod-tier engine in v1.

use serde::Deserialize;

use crate::pob_worker::build_ops::BuildOp;

const TEMPLATES_JSON: &str = include_str!("data/rare-item-templates.json");

#[derive(Debug, Clone, Deserialize)]
pub struct TemplateFile {
    pub version: u32,
    pub pob_commit: String,
    pub templates: Vec<ItemTemplateSet>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct ItemTemplateSet {
    pub id: String,
    pub description: String,
    pub items: Vec<TemplateItem>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct TemplateItem {
    pub slot: String,
    pub lines: Vec<String>,
}

impl TemplateItem {
    pub fn raw(&self) -> String {
        self.lines.join("\n")
    }
}

pub fn load_templates() -> TemplateFile {
    serde_json::from_str(TEMPLATES_JSON).expect("embedded rare-item-templates.json is valid")
}

/// `set_item` ops for template set `id`.
pub fn template_ops(id: &str) -> Result<Vec<BuildOp>, String> {
    let file = load_templates();
    let set = file.templates.iter().find(|t| t.id == id).ok_or_else(|| format!("unknown item template '{id}'"))?;
    Ok(set.items.iter().map(|i| BuildOp::SetItem { slot: i.slot.clone(), raw: i.raw() }).collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn embedded_templates_are_well_formed() {
        let file = load_templates();
        assert_eq!(file.pob_commit.len(), 40);
        for set in &file.templates {
            let mut slots: Vec<_> = set.items.iter().map(|i| i.slot.as_str()).collect();
            slots.sort();
            slots.dedup();
            assert_eq!(slots.len(), set.items.len(), "{}: duplicate slot", set.id);
            for item in &set.items {
                assert_eq!(item.lines.first().map(String::as_str), Some("Rarity: RARE"), "{} {}", set.id, item.slot);
            }
        }
        assert_eq!(template_ops("caster_es").unwrap().len(), 10);
        assert!(template_ops("nope").is_err());
    }
}
