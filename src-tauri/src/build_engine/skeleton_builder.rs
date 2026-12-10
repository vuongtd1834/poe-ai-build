//! Skeleton: ComboSpec + tier + scoring profile -> committed starting build in the worker.
//! Order: class/level -> config preset + rare templates + main skill group -> main tree
//! (targets, then value fill) -> ascendancy -> attribute solver. Every step is a commit,
//! so a bad template line or gem fails loudly with the worker's error.

use std::collections::BTreeSet;

use super::attribute_solver::{solve_attributes, AttributeInput};
use super::budget_tiers::Tier;
use super::class_profiles::ClassProfile;
use super::combo_types::ComboSpec;
use super::config_presets::preset_ops;
use super::gem_planner::{plan_main_group, GemPlan, GroupLevels};
use super::node_valuation::NodeValuation;
use super::rare_item_templates::template_ops;
use super::support_fallback::replace_unapplied_supports;
use super::tree_pathing::{plan_tree, TreePlanRequest};
use crate::optimizer::build_session::{BuildSession, EngineError};
use crate::pob_data::data_dump_types::DataDump;
use crate::pob_data::tree_graph::TreeGraph;
use crate::pob_worker::build_ops::{Attr, BuildOp};
use crate::pob_worker::rpc_protocol::StatsSummary;

/// What the skeleton is built for: a budget tier and a scoring profile (config preset).
#[derive(Debug, Clone)]
pub struct SkeletonOptions {
    pub tier: Tier,
    pub profile: String,
}

impl Default for SkeletonOptions {
    fn default() -> Self {
        Self {
            tier: Tier::Endgame,
            profile: "bossing".into(),
        }
    }
}

/// The class's primary attribute (attribute node default), from the tree's class data.
pub fn class_primary(dump: &DataDump, class: &str) -> Attr {
    dump.tree
        .classes
        .iter()
        .find(|c| c.name == class)
        .map(|c| ClassProfile::from_class(c).primary())
        .unwrap_or(Attr::Int)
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
        let mut found: Vec<u32> = g
            .nodes()
            .filter(|n| n.kind == kind && n.name.eq_ignore_ascii_case(name))
            .map(|n| n.id)
            .collect();
        found.sort();
        match found.first() {
            Some(id) => ids.push(*id),
            None => notes.push(format!("dropped unknown {kind} '{name}'")),
        }
    }
    ids
}

pub fn build_skeleton(
    s: &mut dyn BuildSession,
    combo: &ComboSpec,
    dump: &DataDump,
    g: &TreeGraph,
    opts: &SkeletonOptions,
) -> Result<SkeletonResult, EngineError> {
    let mut notes = Vec::new();
    let tier = opts.tier.params();
    s.new_build(&combo.class_name, &combo.ascendancy, tier.character_level)?;
    let mut gem_plan = plan_main_group(
        &dump.gems,
        &combo.main_skill,
        &combo.damage_tags,
        GroupLevels::for_tier(tier),
    )
    .map_err(EngineError::Plan)?;
    let mut setup = preset_ops(&opts.profile, opts.tier);
    setup.extend(template_ops(&combo.item_template, opts.tier).map_err(EngineError::Plan)?);
    setup.push(BuildOp::SetSkillGroup {
        index: 1,
        gems: gem_plan.gems.clone(),
        main: true,
        include_in_full_dps: true,
    });
    let stats = s.commit(&setup)?;
    replace_unapplied_supports(s, &mut gem_plan, stats)?;

    let primary = class_primary(dump, &combo.class_name);
    let valuation = NodeValuation::for_combo(combo);
    let value = |id: u32| g.node(id).map(|n| valuation.value(n)).unwrap_or(0.0);
    let mut targets = resolve_names(g, &combo.keystones, "Keystone", &mut notes);
    targets.extend(resolve_names(
        g,
        &combo.target_notables,
        "Notable",
        &mut notes,
    ));

    // Main tree.
    let info = s.info()?;
    let allocated: BTreeSet<u32> = info.allocated.iter().copied().collect();
    let budget = info.points_available.saturating_sub(info.points_used);
    let req = TreePlanRequest {
        targets: &targets,
        value: &value,
        budget,
        ascendancy: None,
        max_fill_path: 4,
    };
    let ops: Vec<BuildOp> = plan_tree(g, &allocated, &req)
        .iter()
        .map(|p| g.alloc_op(p, primary))
        .collect();
    if !ops.is_empty() {
        s.commit(&ops)?;
    }

    // Ascendancy: every ascendancy notable is worth taking; valuation breaks ties.
    let info = s.info()?;
    let allocated: BTreeSet<u32> = info.allocated.iter().copied().collect();
    let asc_value = |id: u32| {
        g.node(id)
            .map(|n| valuation.value(n) + if n.kind == "Notable" { 1.0 } else { 0.0 })
            .unwrap_or(0.0)
    };
    let budget = info
        .ascendancy_points_available
        .saturating_sub(info.ascendancy_points_used);
    let req = TreePlanRequest {
        targets: &[],
        value: &asc_value,
        budget,
        ascendancy: Some(&combo.ascendancy),
        max_fill_path: 3,
    };
    let ops: Vec<BuildOp> = plan_tree(g, &allocated, &req)
        .iter()
        .map(|p| g.alloc_op(p, primary))
        .collect();
    if !ops.is_empty() {
        s.commit(&ops)?;
    }

    let stats = solve_and_commit_attributes(s, g, primary)?;
    Ok(SkeletonResult {
        stats,
        gem_plan,
        notes,
    })
}

/// Attribute step (audit A5): choose each attribute node's attribute so requirements are met,
/// the rest go to `primary`; commits the flips (if any) and returns the resulting stats.
pub fn solve_and_commit_attributes(
    s: &mut dyn BuildSession,
    g: &TreeGraph,
    primary: Attr,
) -> Result<StatsSummary, EngineError> {
    let stats = s.calc()?;
    let info = s.info()?;
    let nodes: Vec<(u32, Attr)> = info.attrs.iter().map(|c| (c.node, c.attr)).collect();
    let bonus = nodes
        .first()
        .and_then(|(id, _)| g.node(*id))
        .and_then(|n| n.attribute_bonus)
        .unwrap_or(5.0);
    let flips = solve_attributes(&AttributeInput {
        nodes: &nodes,
        totals: Attr::ALL.map(|a| stats.stat(a.stat_key())),
        reqs: Attr::ALL.map(|a| stats.stat(a.req_key())),
        bonus,
        primary,
    });
    if flips.is_empty() {
        return Ok(stats);
    }
    let ops: Vec<BuildOp> = flips
        .iter()
        .map(|c| BuildOp::SetAttr {
            node: c.node,
            attr: c.attr,
        })
        .collect();
    s.commit(&ops)
}
