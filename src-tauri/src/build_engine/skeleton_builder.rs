//! Skeleton: ComboSpec -> committed starting build in the worker.
//! Order: class/level -> config preset + rare templates + main skill group -> main tree
//! (targets, then value fill) -> ascendancy -> attribute solver. Every step is a commit,
//! so a bad template line or gem fails loudly with the worker's error.

use std::collections::BTreeSet;

use serde_json::json;

use super::attribute_solver::{solve_attributes, AttributeInput};
use super::combo_types::ComboSpec;
use super::gem_planner::{plan_main_group, GemPlan};
use super::node_valuation::NodeValuation;
use super::rare_item_templates::template_ops;
use super::tree_pathing::{plan_tree, TreePlanRequest};
use crate::optimizer::build_session::{BuildSession, EngineError};
use crate::pob_data::data_dump_types::DataDump;
use crate::pob_data::tree_graph::TreeGraph;
use crate::pob_worker::build_ops::{Attr, BuildOp};
use crate::pob_worker::rpc_protocol::StatsSummary;

pub const ENDGAME_LEVEL: u32 = 90;
pub const MAX_SUPPORTS: usize = 5;

/// Bossing endgame config preset (audit A9; per-profile presets arrive in phase 4).
pub fn bossing_config_ops() -> Vec<BuildOp> {
    vec![BuildOp::SetConfig { var: "enemyIsBoss".into(), value: json!("Pinnacle") }]
}

pub fn primary_attr(class: &str) -> Attr {
    match class {
        "Warrior" | "Mercenary" | "Druid" => Attr::Str,
        "Ranger" | "Huntress" | "Monk" => Attr::Dex,
        _ => Attr::Int,
    }
}

pub struct SkeletonResult {
    pub stats: StatsSummary,
    pub gem_plan: GemPlan,
    /// Hint names that were not found in the dump (dropped, not fatal; audit A4).
    pub notes: Vec<String>,
}

/// Resolve hint names to node ids; unknown names become notes.
fn resolve_names(g: &TreeGraph, names: &[String], kind: &str, notes: &mut Vec<String>) -> Vec<u32> {
    let mut ids = Vec::new();
    for name in names {
        let mut found: Vec<u32> = g.nodes().filter(|n| n.kind == kind && n.name.eq_ignore_ascii_case(name)).map(|n| n.id).collect();
        found.sort();
        match found.first() {
            Some(id) => ids.push(*id),
            None => notes.push(format!("dropped unknown {kind} '{name}'")),
        }
    }
    ids
}

pub fn build_skeleton(s: &mut dyn BuildSession, combo: &ComboSpec, dump: &DataDump, g: &TreeGraph) -> Result<SkeletonResult, EngineError> {
    let mut notes = Vec::new();
    s.new_build(&combo.class_name, &combo.ascendancy, ENDGAME_LEVEL)?;
    let gem_plan = plan_main_group(&dump.gems, &combo.main_skill, &combo.damage_tags, MAX_SUPPORTS).map_err(EngineError::Plan)?;
    let mut setup = bossing_config_ops();
    setup.extend(template_ops(&combo.item_template).map_err(EngineError::Plan)?);
    setup.push(BuildOp::SetSkillGroup { index: 1, gems: gem_plan.gems.clone(), main: true, include_in_full_dps: true });
    s.commit(&setup)?;

    let primary = primary_attr(&combo.class_name);
    let valuation = NodeValuation::for_combo(combo);
    let value = |id: u32| g.node(id).map(|n| valuation.value(n)).unwrap_or(0.0);
    let mut targets = resolve_names(g, &combo.keystones, "Keystone", &mut notes);
    targets.extend(resolve_names(g, &combo.target_notables, "Notable", &mut notes));

    // Main tree.
    let info = s.info()?;
    let allocated: BTreeSet<u32> = info.allocated.iter().copied().collect();
    let budget = info.points_available.saturating_sub(info.points_used);
    let req = TreePlanRequest { targets: &targets, value: &value, budget, ascendancy: None, max_fill_path: 4 };
    let ops: Vec<BuildOp> = plan_tree(g, &allocated, &req).iter().map(|p| g.alloc_op(p, primary)).collect();
    if !ops.is_empty() {
        s.commit(&ops)?;
    }

    // Ascendancy: every ascendancy notable is worth taking; valuation breaks ties.
    let info = s.info()?;
    let allocated: BTreeSet<u32> = info.allocated.iter().copied().collect();
    let asc_value = |id: u32| g.node(id).map(|n| valuation.value(n) + if n.kind == "Notable" { 1.0 } else { 0.0 }).unwrap_or(0.0);
    let budget = info.ascendancy_points_available.saturating_sub(info.ascendancy_points_used);
    let req = TreePlanRequest { targets: &[], value: &asc_value, budget, ascendancy: Some(&combo.ascendancy), max_fill_path: 3 };
    let ops: Vec<BuildOp> = plan_tree(g, &allocated, &req).iter().map(|p| g.alloc_op(p, primary)).collect();
    if !ops.is_empty() {
        s.commit(&ops)?;
    }

    // Attributes: cover requirements, rest primary.
    let stats = s.calc()?;
    let info = s.info()?;
    let nodes: Vec<(u32, Attr)> = info.attrs.iter().map(|c| (c.node, c.attr)).collect();
    let bonus = nodes.first().and_then(|(id, _)| g.node(*id)).and_then(|n| n.attribute_bonus).unwrap_or(5.0);
    let flips = solve_attributes(&AttributeInput {
        nodes: &nodes,
        totals: Attr::ALL.map(|a| stats.stat(a.stat_key())),
        reqs: Attr::ALL.map(|a| stats.stat(a.req_key())),
        bonus,
        primary,
    });
    let stats = if flips.is_empty() {
        stats
    } else {
        s.commit(&flips.iter().map(|c| BuildOp::SetAttr { node: c.node, attr: c.attr }).collect::<Vec<_>>())?
    };
    Ok(SkeletonResult { stats, gem_plan, notes })
}
