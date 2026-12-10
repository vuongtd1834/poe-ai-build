//! Attribute deficit fixes (audit A5), tried before any other move:
//! 1. flip allocated attribute nodes from attributes with surplus; a donor attribute gives at
//!    most floor(surplus / bonus) nodes, so it never becomes short itself (review L5);
//! 2. when flips cannot cover the gap, allocate the nearest unallocated attribute nodes set to
//!    the missing attribute: with free points as an add, else swapped for the least valuable
//!    removable branch (review H3: re-assigning alone cannot create attributes).

use std::collections::BTreeSet;

use super::move_generator::{alloc_op_with, branch, Candidate, MoveContext, MoveKind};
use crate::pob_worker::build_ops::{Attr, BuildOp};

/// Nearest attribute-node paths considered per missing attribute.
const NEW_NODE_PATHS: usize = 3;
/// Cheapest removable branches tried as swap partners.
const SWAP_BRANCHES: usize = 3;

fn bonus(ctx: &MoveContext, node: u32) -> f64 {
    ctx.g
        .node(node)
        .and_then(|n| n.attribute_bonus)
        .unwrap_or(5.0)
        .max(1.0)
}

fn flips(ctx: &MoveContext, a: Attr, deficit: f64) -> Vec<Candidate> {
    let mut donors = Vec::new();
    for d in Attr::ALL.into_iter().filter(|d| *d != a) {
        let surplus = ctx.stats.stat(d.stat_key()) - ctx.stats.stat(d.req_key());
        let nodes: Vec<u32> = ctx
            .info
            .attrs
            .iter()
            .filter(|c| c.attr == d)
            .map(|c| c.node)
            .collect();
        let Some(&first) = nodes.first() else {
            continue;
        };
        let quota = (surplus / bonus(ctx, first)).floor().max(0.0) as usize;
        donors.extend(nodes.into_iter().take(quota));
    }
    let per_node = donors.first().map_or(5.0, |n| bonus(ctx, *n));
    let needed = (deficit / per_node).ceil() as usize;
    [1, needed.max(1)]
        .into_iter()
        .collect::<BTreeSet<_>>()
        .into_iter()
        .filter(|&n| donors.len() >= n)
        .map(|n| Candidate {
            kind: MoveKind::AttributeFix,
            ops: donors[..n]
                .iter()
                .map(|&node| BuildOp::SetAttr { node, attr: a })
                .collect(),
            new_group: None,
        })
        .collect()
}

fn new_nodes(ctx: &MoveContext, a: Attr, free: u32) -> Vec<Candidate> {
    let alloc: BTreeSet<u32> = ctx.info.allocated.iter().copied().collect();
    let reach = ctx.g.reach(&alloc);
    let mut paths: Vec<Vec<u32>> = ctx
        .g
        .nodes()
        .filter(|n| n.is_attribute && n.ascendancy.is_none() && !alloc.contains(&n.id))
        .filter_map(|n| reach.path_to(n.id))
        .filter(|p| !p.is_empty() && p.len() <= 3)
        .collect();
    paths.sort_by(|x, y| x.len().cmp(&y.len()).then(x.last().cmp(&y.last())));
    paths.truncate(NEW_NODE_PATHS);
    // Cheapest branches to give up when there are no free points (review P4-M1: try a few,
    // and keep a swap only if the tree stays connected without the removed branch).
    let mut branches: Vec<(f64, Vec<u32>)> = ctx
        .g
        .removable_leaves(&alloc)
        .into_iter()
        .filter(|id| {
            ctx.g
                .node(*id)
                .is_some_and(|n| n.ascendancy.is_none() && !n.is_attribute)
        })
        .map(|leaf| branch(ctx, &alloc, leaf))
        .map(|b| (b.iter().map(|&id| (ctx.value)(id)).sum::<f64>(), b))
        .collect();
    branches.sort_by(|x, y| x.0.total_cmp(&y.0).then(x.1.cmp(&y.1)));
    branches.truncate(SWAP_BRANCHES);
    let mut out = Vec::new();
    for p in paths {
        let add = alloc_op_with(ctx, &p, a);
        let ops = if p.len() as u32 <= free {
            vec![add]
        } else {
            let swap = branches.iter().find(|(_, b)| {
                if b.len() + (free as usize) < p.len() {
                    return false;
                }
                let after: BTreeSet<u32> = alloc
                    .iter()
                    .copied()
                    .filter(|id| !b.contains(id))
                    .chain(p.iter().copied())
                    .collect();
                ctx.g.is_connected(&after)
            });
            let Some((_, b)) = swap else { continue };
            vec![BuildOp::Dealloc { nodes: b.clone() }, add]
        };
        out.push(Candidate {
            kind: MoveKind::AttributeFix,
            ops,
            new_group: None,
        });
    }
    out
}

pub fn attribute_fixes(ctx: &MoveContext) -> Vec<Candidate> {
    let free = ctx
        .info
        .points_available
        .saturating_sub(ctx.info.points_used);
    let mut out = Vec::new();
    for a in Attr::ALL {
        let deficit = ctx.stats.stat(a.req_key()) - ctx.stats.stat(a.stat_key());
        if deficit <= 0.0 {
            continue;
        }
        out.extend(flips(ctx, a, deficit));
        out.extend(new_nodes(ctx, a, free));
    }
    out
}
