//! Candidate moves for one greedy iteration (v1, audit A13): attribute deficit fixes,
//! tree adds (free points), tree branch swaps, main-group support swaps. Deterministic
//! order: same build state -> same candidate list.

use std::collections::BTreeSet;

use crate::pob_data::data_dump_types::BuildInfo;
use crate::pob_data::tree_graph::TreeGraph;
use crate::pob_worker::build_ops::{Attr, BuildOp, GemSpec};
use crate::pob_worker::rpc_protocol::StatsSummary;

#[cfg(test)]
#[path = "move_generator_tests.rs"]
mod tests;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MoveKind {
    AttributeFix,
    TreeAdd,
    TreeSwap,
    SupportSwap,
}

#[derive(Debug, Clone)]
pub struct Candidate {
    pub kind: MoveKind,
    pub ops: Vec<BuildOp>,
    /// Main-group gems after this move (support swaps only).
    pub new_group: Option<Vec<GemSpec>>,
}

pub struct MoveContext<'a> {
    pub g: &'a TreeGraph,
    pub value: &'a dyn Fn(u32) -> f64,
    pub info: &'a BuildInfo,
    pub stats: &'a StatsSummary,
    pub primary: Attr,
    pub main_group: &'a [GemSpec],
    pub alternates: &'a [GemSpec],
    pub max_add_path: u32,
    pub tree_adds: usize,
    pub swap_branches: usize,
    pub swap_adds: usize,
    pub support_swaps: usize,
}

pub(super) fn alloc_op(ctx: &MoveContext, path: &[u32]) -> BuildOp {
    ctx.g.alloc_op(path, ctx.primary)
}

/// Like `alloc_op`, attribute nodes on the path set to `attr`.
pub(super) fn alloc_op_with(ctx: &MoveContext, path: &[u32], attr: Attr) -> BuildOp {
    ctx.g.alloc_op(path, attr)
}

/// Best value-per-point main-tree paths from `alloc`, at most `max_len` long, excluding `skip`.
fn best_paths(
    ctx: &MoveContext,
    alloc: &BTreeSet<u32>,
    max_len: u32,
    skip: &BTreeSet<u32>,
    take: usize,
) -> Vec<Vec<u32>> {
    let reach = ctx.g.reach(alloc);
    let mut scored: Vec<(f64, u32, Vec<u32>)> = ctx
        .g
        .nodes()
        .filter(|n| {
            n.ascendancy.is_none()
                && !n.is_attribute
                && !alloc.contains(&n.id)
                && !skip.contains(&n.id)
        })
        .filter_map(|n| {
            let d = reach.distance(n.id)?;
            if d == 0 || d > max_len {
                return None;
            }
            let path = reach.path_to(n.id)?;
            let ratio = path.iter().map(|&id| (ctx.value)(id)).sum::<f64>() / d as f64;
            (ratio > 0.0).then_some((ratio, n.id, path))
        })
        .collect();
    scored.sort_by(|a, b| b.0.total_cmp(&a.0).then(a.1.cmp(&b.1)));
    scored.into_iter().take(take).map(|(_, _, p)| p).collect()
}

/// Removable branch ending at `leaf`: the leaf plus travel nodes (degree 2, not notable/keystone).
pub(super) fn branch(ctx: &MoveContext, alloc: &BTreeSet<u32>, leaf: u32) -> Vec<u32> {
    let mut chain = vec![leaf];
    let mut cur = leaf;
    loop {
        let parents: Vec<u32> = ctx
            .g
            .node(cur)
            .map(|n| {
                n.linked
                    .iter()
                    .copied()
                    .filter(|o| alloc.contains(o) && !chain.contains(o))
                    .collect()
            })
            .unwrap_or_default();
        let [p] = parents.as_slice() else { break };
        let Some(pn) = ctx.g.node(*p) else { break };
        let degree = pn.linked.iter().filter(|o| alloc.contains(o)).count();
        if pn.is_start() || pn.is_notable_or_keystone() || pn.ascendancy.is_some() || degree != 2 {
            break;
        }
        chain.push(*p);
        cur = *p;
    }
    chain
}

pub fn generate_moves(ctx: &MoveContext) -> Vec<Candidate> {
    let mut out = super::attribute_deficit_moves::attribute_fixes(ctx);
    let alloc: BTreeSet<u32> = ctx.info.allocated.iter().copied().collect();
    let free = ctx
        .info
        .points_available
        .saturating_sub(ctx.info.points_used);

    if free > 0 {
        for p in best_paths(
            ctx,
            &alloc,
            free.min(ctx.max_add_path),
            &BTreeSet::new(),
            ctx.tree_adds,
        ) {
            out.push(Candidate {
                kind: MoveKind::TreeAdd,
                ops: vec![alloc_op(ctx, &p)],
                new_group: None,
            });
        }
    }

    // Swaps: drop the least valuable removable branches, re-spend on better paths.
    let mut branches: Vec<(f64, Vec<u32>)> = ctx
        .g
        .removable_leaves(&alloc)
        .into_iter()
        .filter(|id| ctx.g.node(*id).is_some_and(|n| n.ascendancy.is_none()))
        .map(|leaf| branch(ctx, &alloc, leaf))
        .map(|b| (b.iter().map(|&id| (ctx.value)(id)).sum::<f64>(), b))
        .collect();
    branches.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
    for (_, chain) in branches.into_iter().take(ctx.swap_branches) {
        let rest: BTreeSet<u32> = alloc
            .iter()
            .copied()
            .filter(|id| !chain.contains(id))
            .collect();
        let skip: BTreeSet<u32> = chain.iter().copied().collect();
        let max_len = (chain.len() as u32 + free).min(ctx.max_add_path);
        for p in best_paths(ctx, &rest, max_len, &skip, ctx.swap_adds) {
            let ops = vec![
                BuildOp::Dealloc {
                    nodes: chain.clone(),
                },
                alloc_op(ctx, &p),
            ];
            out.push(Candidate {
                kind: MoveKind::TreeSwap,
                ops,
                new_group: None,
            });
        }
    }

    // Support swaps on the main group (snapshot path: gems are not overridable).
    let used: BTreeSet<&str> = ctx.main_group.iter().map(|g| g.name.as_str()).collect();
    let alts: Vec<&GemSpec> = ctx
        .alternates
        .iter()
        .filter(|g| !used.contains(g.name.as_str()))
        .collect();
    let mut swaps = 0;
    'outer: for alt in alts {
        for slot in (1..ctx.main_group.len()).rev() {
            if swaps >= ctx.support_swaps {
                break 'outer;
            }
            let mut group = ctx.main_group.to_vec();
            group[slot] = alt.clone();
            let ops = vec![BuildOp::SetSkillGroup {
                index: 1,
                gems: group.clone(),
                main: true,
                include_in_full_dps: true,
            }];
            out.push(Candidate {
                kind: MoveKind::SupportSwap,
                ops,
                new_group: Some(group),
            });
            swaps += 1;
        }
    }
    out
}
