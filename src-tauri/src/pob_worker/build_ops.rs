//! Build mutation ops shared by Rust and the worker Lua (`build_mutations.lua`).
//!
//! Node ops name EXACT node sets (Rust computes connected paths); the worker
//! validates connectivity and never re-paths, so a fast eval and a commit of
//! the same op see the same nodes (audit A5, A12).

use serde::{Deserialize, Serialize};
use serde_json::Value as Json;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Attr {
    Str,
    Dex,
    Int,
}

impl Attr {
    pub const ALL: [Attr; 3] = [Attr::Str, Attr::Dex, Attr::Int];
    /// PoB output key for the attribute total, e.g. `Str`.
    pub fn stat_key(self) -> &'static str {
        match self {
            Attr::Str => "Str",
            Attr::Dex => "Dex",
            Attr::Int => "Int",
        }
    }
    /// PoB output key for the requirement, e.g. `ReqStr`.
    pub fn req_key(self) -> &'static str {
        match self {
            Attr::Str => "ReqStr",
            Attr::Dex => "ReqDex",
            Attr::Int => "ReqInt",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct AttrChoice {
    pub node: u32,
    pub attr: Attr,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GemSpec {
    /// PoB gem id (`data.gems` key). Names are not unique (e.g. Breach variants), so the
    /// worker resolves by id when given and rejects ambiguous names otherwise (review H1).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    pub name: String,
    pub level: u32,
    #[serde(default)]
    pub quality: u32,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case")]
pub enum BuildOp {
    /// Allocate exactly `nodes` (must connect to the allocated tree); every
    /// attribute node among them needs an entry in `attrs`.
    Alloc {
        nodes: Vec<u32>,
        #[serde(default)]
        attrs: Vec<AttrChoice>,
    },
    /// Deallocate exactly `nodes`; the rest must stay connected.
    Dealloc {
        nodes: Vec<u32>,
    },
    /// Change the attribute of an allocated attribute node.
    SetAttr {
        node: u32,
        attr: Attr,
    },
    /// Replace (index <= count) or append (index = count + 1) a socket group; 1-based.
    SetSkillGroup {
        index: usize,
        gems: Vec<GemSpec>,
        #[serde(default)]
        main: bool,
        #[serde(default)]
        include_in_full_dps: bool,
    },
    /// Equip an item parsed from PoB item text (rare template or unique) in `slot`.
    SetItem {
        slot: String,
        raw: String,
    },
    /// Set one PoB config input (e.g. `enemyIsBoss` = `Pinnacle`).
    SetConfig {
        var: String,
        value: Json,
    },
    SetLevel {
        level: u32,
    },
}

impl BuildOp {
    /// Ops the calcFn override can express without touching the build (fast path).
    pub fn is_fast(&self) -> bool {
        matches!(
            self,
            BuildOp::Alloc { .. }
                | BuildOp::Dealloc { .. }
                | BuildOp::SetAttr { .. }
                | BuildOp::SetItem { .. }
        )
    }
}

/// Mirrors the worker's routing: fast when every op is fast and at most one item is swapped
/// (calcFn takes a single `repSlotName`/`repItem`).
pub fn is_fast_path(ops: &[BuildOp]) -> bool {
    let items = ops
        .iter()
        .filter(|o| matches!(o, BuildOp::SetItem { .. }))
        .count();
    items <= 1 && ops.iter().all(BuildOp::is_fast)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ops_serialize_as_tagged_snake_case() {
        let op = BuildOp::Alloc {
            nodes: vec![1, 2],
            attrs: vec![AttrChoice {
                node: 2,
                attr: Attr::Int,
            }],
        };
        assert_eq!(
            serde_json::to_string(&op).unwrap(),
            r#"{"op":"alloc","nodes":[1,2],"attrs":[{"node":2,"attr":"int"}]}"#
        );
    }

    #[test]
    fn routing_matches_worker_rules() {
        let item = |s: &str| BuildOp::SetItem {
            slot: s.into(),
            raw: String::new(),
        };
        assert!(is_fast_path(&[
            BuildOp::Dealloc { nodes: vec![3] },
            item("Helmet")
        ]));
        assert!(!is_fast_path(&[item("Helmet"), item("Gloves")]));
        assert!(!is_fast_path(&[BuildOp::SetLevel { level: 90 }]));
    }
}
