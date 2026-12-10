//! Typed `dump_data` result (see `pob_worker/lua/data_dump.lua`).

use serde::{Deserialize, Serialize};

use crate::pob_worker::rpc_protocol::lua_list;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DataDump {
    pub tree: TreeDump,
    #[serde(deserialize_with = "lua_list")]
    pub gems: Vec<GemInfo>,
    #[serde(default, deserialize_with = "lua_list")]
    pub uniques: Vec<UniqueInfo>,
}

/// A unique item from PoB's data (`data.uniques`).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UniqueInfo {
    pub name: String,
    pub base: String,
    /// PoB item type: `Ring`, `Body Armour`, `Bow`, ...
    #[serde(rename = "type")]
    pub kind: String,
    #[serde(default)]
    pub req_level: f64,
    /// Every mod line of the current variant is supported by PoB (strict `set_item` accepts it).
    #[serde(default)]
    pub supported: bool,
    /// PoB item text (`Rarity: UNIQUE` + PoB's raw unique text).
    pub raw: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TreeDump {
    pub tree_version: String,
    #[serde(deserialize_with = "lua_list")]
    pub nodes: Vec<TreeNode>,
    #[serde(deserialize_with = "lua_list")]
    pub classes: Vec<ClassInfo>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct TreeNode {
    pub id: u32,
    pub name: String,
    /// PoB node type: `Normal`, `Notable`, `Keystone`, `Socket`, `ClassStart`, `AscendClassStart`, ...
    #[serde(rename = "type")]
    pub kind: String,
    #[serde(default)]
    pub ascendancy: Option<String>,
    #[serde(default)]
    pub is_attribute: bool,
    /// +N per attribute choice (PoE2: 5).
    #[serde(default)]
    pub attribute_bonus: Option<f64>,
    #[serde(default, deserialize_with = "lua_list")]
    pub linked: Vec<u32>,
    #[serde(default, deserialize_with = "lua_list")]
    pub stats: Vec<String>,
    #[serde(default)]
    pub unlock_constraint: bool,
    #[serde(default)]
    pub class_start: Option<serde_json::Value>,
}

impl TreeNode {
    pub fn is_start(&self) -> bool {
        self.kind == "ClassStart" || self.kind == "AscendClassStart"
    }
    pub fn is_notable_or_keystone(&self) -> bool {
        self.kind == "Notable" || self.kind == "Keystone"
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ClassInfo {
    pub id: u32,
    pub name: String,
    #[serde(default)]
    pub start_node: Option<u32>,
    #[serde(default, deserialize_with = "lua_list")]
    pub ascendancies: Vec<AscendancyInfo>,
    /// Class base attributes from the tree data (Sorceress: 7/7/15).
    #[serde(default)]
    pub base_str: f64,
    #[serde(default)]
    pub base_dex: f64,
    #[serde(default)]
    pub base_int: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AscendancyInfo {
    pub id: u32,
    pub name: String,
    #[serde(default)]
    pub start_node: Option<u32>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GemInfo {
    pub id: String,
    pub name: String,
    pub support: bool,
    #[serde(default, deserialize_with = "lua_list")]
    pub tags: Vec<String>,
    #[serde(default)]
    pub req_str: f64,
    #[serde(default)]
    pub req_dex: f64,
    #[serde(default)]
    pub req_int: f64,
    #[serde(default)]
    pub max_level: u32,
    /// Support family ("Pierce" for "Pierce I/II"): PoE2 allows one support per family per build.
    #[serde(default)]
    pub family: String,
    #[serde(default, deserialize_with = "lua_list")]
    pub skill_types: Vec<String>,
    /// Weapon types the skill requires (PoB `weaponTypes`; empty = none, e.g. spells).
    #[serde(default, deserialize_with = "lua_list")]
    pub weapon_types: Vec<String>,
    /// Supports only: active gem names this support can support (PoB matching).
    #[serde(default, deserialize_with = "lua_list")]
    pub supports_actives: Vec<String>,
}

impl GemInfo {
    pub fn has_tag(&self, tag: &str) -> bool {
        self.tags.iter().any(|t| t == tag)
    }
    pub fn is_active_skill(&self) -> bool {
        !self.support && self.has_tag("grants_active_skill")
    }
    /// Gems only granted by unique items (e.g. `SkillGemUniqueBreach...`): not socketable choices.
    pub fn is_unique_variant(&self) -> bool {
        self.id.contains("Unique")
    }
}

/// `info` RPC result: committed build state.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BuildInfo {
    pub class: String,
    #[serde(default)]
    pub ascendancy: Option<String>,
    pub level: u32,
    pub points_used: u32,
    pub points_available: u32,
    pub ascendancy_points_used: u32,
    pub ascendancy_points_available: u32,
    #[serde(deserialize_with = "lua_list")]
    pub allocated: Vec<u32>,
    #[serde(deserialize_with = "lua_list")]
    pub attrs: Vec<crate::pob_worker::build_ops::AttrChoice>,
    pub skill_groups: usize,
    pub generation: u64,
}
