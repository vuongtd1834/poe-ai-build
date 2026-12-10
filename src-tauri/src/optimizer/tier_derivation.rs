//! Tier derivation (audit A13): only the endgame build is optimized. Every other tier is
//! derived from it deterministically and evaluated once:
//! - level and passive points (trim the lowest-value removable leaves, or fill new points),
//! - gem level / quality / support count, rare template tier, config preset,
//! - attribute solver; league start also gets a short deficit-fix loop (it gates the rank).
//!
//! Uniques are not chosen by the v1 optimizer, so there is nothing over the cap to drop.

use std::collections::BTreeSet;
use std::sync::atomic::AtomicBool;

use serde::{Deserialize, Serialize};

use super::build_session::{BuildSession, EngineError};
use super::greedy_optimizer::{optimize, Limits, OptimizeInput};
use crate::build_engine::budget_tiers::Tier;
use crate::build_engine::combo_types::ComboSpec;
use crate::build_engine::config_presets::preset_ops;
use crate::build_engine::rare_item_templates::template_ops;
use crate::build_engine::scoring_profiles::{is_valid, ScoringProfile};
use crate::build_engine::skeleton_builder::solve_and_commit_attributes;
use crate::build_engine::tree_pathing::{plan_tree, TreePlanRequest};
use crate::pob_data::tree_graph::TreeGraph;
use crate::pob_worker::build_ops::{Attr, BuildOp, GemSpec};
use crate::pob_worker::rpc_protocol::StatsSummary;

/// League-start deficit loop budget (plan: ≤ 30 evals).
pub const TIER_FIX_EVALS: usize = 30;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TierBuild {
    pub tier: Tier,
    pub score: f64,
    pub valid: bool,
    pub code: String,
    #[serde(default)]
    pub stats: StatsSummary,
}

pub struct DeriveInput<'a> {
    pub combo: &'a ComboSpec,
    pub g: &'a TreeGraph,
    pub value: &'a dyn Fn(u32) -> f64,
    pub profile: &'a ScoringProfile,
    pub primary: Attr,
    /// Endgame main group after optimization (active gem first, supports best first).
    pub main_group: &'a [GemSpec],
    pub endgame_code: &'a str,
}

/// Main group at `tier`: active gem level/quality from the tier, first N supports kept.
pub fn tier_group(group: &[GemSpec], tier: Tier) -> Vec<GemSpec> {
    let p = tier.params();
    let mut out: Vec<GemSpec> = group.iter().take(1 + p.supports).cloned().collect();
    if let Some(active) = out.first_mut() {
        active.level = p.gem_level;
        active.quality = p.gem_quality;
    }
    out
}

/// Deallocations that bring the main tree down to `budget` points: repeatedly drop the
/// removable leaf with the lowest value (ties: lowest id). Ascendancy nodes are kept, and
/// attribute nodes go last (review P5-M4: they usually pay for gear/gem requirements).
pub fn trim_to_budget(
    g: &TreeGraph,
    allocated: &BTreeSet<u32>,
    over: u32,
    value: &dyn Fn(u32) -> f64,
) -> Vec<u32> {
    let mut alloc = allocated.clone();
    let mut dropped = Vec::new();
    for _ in 0..over {
        let leaf = g
            .removable_leaves(&alloc)
            .into_iter()
            .filter(|id| g.node(*id).is_some_and(|n| n.ascendancy.is_none()))
            .min_by(|a, b| {
                let attr = |id: &u32| g.node(*id).is_some_and(|n| n.is_attribute);
                attr(a)
                    .cmp(&attr(b))
                    .then(value(*a).total_cmp(&value(*b)))
                    .then(a.cmp(b))
            });
        let Some(leaf) = leaf else { break };
        alloc.remove(&leaf);
        dropped.push(leaf);
    }
    dropped
}

fn derive_one(
    s: &mut dyn BuildSession,
    input: &DeriveInput,
    tier: Tier,
    cancel: &AtomicBool,
) -> Result<TierBuild, EngineError> {
    let p = tier.params();
    let profile = input.profile.clone().with_min_res(p.min_elemental_res);
    s.load_code(input.endgame_code)?;
    s.commit(&[BuildOp::SetLevel {
        level: p.character_level,
    }])?;

    // Passive points for the new level.
    let info = s.info()?;
    let allocated: BTreeSet<u32> = info.allocated.iter().copied().collect();
    if info.points_used > info.points_available {
        let over = info.points_used - info.points_available;
        let nodes = trim_to_budget(input.g, &allocated, over, input.value);
        if !nodes.is_empty() {
            s.commit(&[BuildOp::Dealloc { nodes }])?;
        }
    } else if info.points_available > info.points_used {
        let req = TreePlanRequest {
            targets: &[],
            value: input.value,
            budget: info.points_available - info.points_used,
            ascendancy: None,
            max_fill_path: 4,
        };
        let ops: Vec<BuildOp> = plan_tree(input.g, &allocated, &req)
            .iter()
            .map(|path| input.g.alloc_op(path, input.primary))
            .collect();
        if !ops.is_empty() {
            s.commit(&ops)?;
        }
    }

    // Gems, gear and config for the tier.
    let mut ops = preset_ops(&profile.name, tier);
    ops.extend(template_ops(&input.combo.item_template, tier).map_err(EngineError::Plan)?);
    ops.push(BuildOp::SetSkillGroup {
        index: 1,
        gems: tier_group(input.main_group, tier),
        main: true,
        include_in_full_dps: true,
    });
    s.commit(&ops)?;
    let mut stats = solve_and_commit_attributes(s, input.g, input.primary)?;

    // Every derived tier gets a short deficit-only repair (review P5-M4: trimming or new gear
    // can leave any tier short, not only league start).
    if !is_valid(&stats) {
        let limits = Limits {
            max_evals: TIER_FIX_EVALS,
            deficit_only: true,
            ..Limits::default()
        };
        let fix = OptimizeInput {
            g: input.g,
            value: input.value,
            profile: &profile,
            primary: input.primary,
            main_group: tier_group(input.main_group, tier),
            alternates: vec![],
            limits,
        };
        stats = optimize(s, fix, cancel)?.stats;
    }
    Ok(TierBuild {
        tier,
        score: profile.score(&stats),
        valid: is_valid(&stats),
        code: s.export_code()?,
        stats,
    })
}

/// League start, mid and mirror builds derived from the endgame code (endgame itself is not
/// re-evaluated). The session ends on the last derived build.
pub fn derive_tiers(
    s: &mut dyn BuildSession,
    input: &DeriveInput,
    cancel: &AtomicBool,
) -> Result<Vec<TierBuild>, EngineError> {
    [Tier::LeagueStart, Tier::Mid, Tier::Mirror]
        .into_iter()
        .map(|t| {
            if cancel.load(std::sync::atomic::Ordering::Relaxed) {
                return Err(EngineError::Cancelled);
            }
            derive_one(s, input, t, cancel)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn gem(name: &str) -> GemSpec {
        GemSpec {
            id: None,
            name: name.into(),
            level: 20,
            quality: 20,
        }
    }

    #[test]
    fn tier_group_cuts_supports_and_sets_active_level() {
        let group = vec![
            gem("Spark"),
            gem("A"),
            gem("B"),
            gem("C"),
            gem("D"),
            gem("E"),
        ];
        let ls = tier_group(&group, Tier::LeagueStart);
        assert_eq!(ls.len(), 4, "active + 3 supports");
        assert_eq!((ls[0].level, ls[0].quality), (16, 0));
        assert_eq!(ls[1], gem("A"), "supports untouched");
        assert_eq!(tier_group(&group, Tier::Mirror)[0].level, 21);
    }
}
