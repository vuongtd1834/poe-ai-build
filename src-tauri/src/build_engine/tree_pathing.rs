//! Tree planning: attach required targets (nearest first), then spend the remaining
//! points on the best value-per-point paths. Paths come from TreeGraph (PoB rules),
//! so each chunk is a connected extension the worker accepts as an `alloc` op.

use std::collections::BTreeSet;

use crate::pob_data::tree_graph::TreeGraph;

pub struct TreePlanRequest<'a> {
    pub targets: &'a [u32],
    /// Prior value per node id (0 = travel only).
    pub value: &'a dyn Fn(u32) -> f64,
    /// Points that may be spent by this plan.
    pub budget: u32,
    /// Restrict fill to nodes of this ascendancy (`Some`) or to the main tree (`None`).
    pub ascendancy: Option<&'a str>,
    /// Longest path considered during fill (keeps BFS candidates local and cheap).
    pub max_fill_path: u32,
}

/// Ordered chunks to allocate (each a path, seed side first). Deterministic.
pub fn plan_tree(g: &TreeGraph, allocated: &BTreeSet<u32>, req: &TreePlanRequest) -> Vec<Vec<u32>> {
    let mut alloc = allocated.clone();
    let mut budget = req.budget;
    let mut chunks = Vec::new();
    let mut pending: Vec<u32> = req.targets.iter().copied().filter(|t| !alloc.contains(t)).collect();

    // 1) Required targets: repeatedly take the nearest reachable one that fits the budget.
    while !pending.is_empty() {
        let reach = g.reach(&alloc);
        let best = pending
            .iter()
            .filter_map(|&t| reach.distance(t).map(|d| (d, t)))
            .filter(|(d, _)| *d <= budget)
            .min();
        let Some((d, t)) = best else { break };
        let path = reach.path_to(t).unwrap_or_default();
        budget -= d;
        alloc.extend(path.iter().copied());
        chunks.push(path);
        pending.retain(|&p| p != t);
    }

    // 2) Fill: best value-per-point path among nodes in scope, until nothing positive fits.
    while budget > 0 {
        let reach = g.reach(&alloc);
        let mut best: Option<(f64, u32, Vec<u32>)> = None;
        for node in g.nodes() {
            if alloc.contains(&node.id) || node.ascendancy.as_deref() != req.ascendancy || node.is_attribute {
                continue;
            }
            let Some(d) = reach.distance(node.id) else { continue };
            if d == 0 || d > budget || d > req.max_fill_path {
                continue;
            }
            let path = reach.path_to(node.id).unwrap_or_default();
            let ratio = path.iter().map(|&id| (req.value)(id)).sum::<f64>() / d as f64;
            let better = match &best {
                None => ratio > 0.0,
                Some((r, id, _)) => ratio > *r + 1e-12 || ((ratio - *r).abs() <= 1e-12 && node.id < *id),
            };
            if better {
                best = Some((ratio, node.id, path));
            }
        }
        let Some((_, _, path)) = best else { break };
        budget -= path.len() as u32;
        alloc.extend(path.iter().copied());
        chunks.push(path);
    }
    chunks
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pob_data::tree_graph::tests::sample;

    #[test]
    fn targets_first_then_value_fill_within_budget() {
        let g = sample();
        let alloc: BTreeSet<u32> = [1, 9].into();
        let value = |id: u32| if id == 5 { 2.0 } else if id == 10 { 3.0 } else { 0.0 };
        let req = TreePlanRequest { targets: &[4], value: &value, budget: 4, ascendancy: None, max_fill_path: 3 };
        let chunks = plan_tree(&g, &alloc, &req);
        assert_eq!(chunks, vec![vec![2, 3, 4], vec![5]], "target path, then the valuable node 5");

        let asc = TreePlanRequest { targets: &[], value: &value, budget: 8, ascendancy: Some("Storm"), max_fill_path: 3 };
        assert_eq!(plan_tree(&g, &alloc, &asc), vec![vec![10]]);

        let tight = TreePlanRequest { targets: &[4], value: &value, budget: 2, ascendancy: None, max_fill_path: 3 };
        assert_eq!(plan_tree(&g, &alloc, &tight), vec![vec![2, 5]], "target does not fit; fill takes the valuable path");
    }
}
