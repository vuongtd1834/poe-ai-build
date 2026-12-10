//! Attribute solver (audit A5): pick Str/Dex/Int per allocated attribute node so gem,
//! item and weapon requirements are met; leftover nodes go to the class's primary
//! attribute. Linear model (+bonus per node); the eval afterwards is the judge and the
//! optimizer's deficit-fix move covers any remainder (e.g. from % increased attributes).

use crate::pob_worker::build_ops::{Attr, AttrChoice};

pub struct AttributeInput<'a> {
    /// Attribute nodes in the build with their current choice.
    pub nodes: &'a [(u32, Attr)],
    /// Current totals (Str, Dex, Int) WITH the current choices applied.
    pub totals: [f64; 3],
    /// Requirements (ReqStr, ReqDex, ReqInt).
    pub reqs: [f64; 3],
    /// Attribute per node choice (PoE2: 5).
    pub bonus: f64,
    pub primary: Attr,
}

fn idx(a: Attr) -> usize {
    match a {
        Attr::Str => 0,
        Attr::Dex => 1,
        Attr::Int => 2,
    }
}

/// Target choice per node; returns only nodes whose choice changes (sorted by node id).
pub fn solve_attributes(input: &AttributeInput) -> Vec<AttrChoice> {
    let mut nodes: Vec<(u32, Attr)> = input.nodes.to_vec();
    nodes.sort_by_key(|(id, _)| *id);
    let bonus = input.bonus.max(1.0);
    let mut base = input.totals;
    for (_, a) in &nodes {
        base[idx(*a)] -= bonus;
    }
    // Nodes each attribute needs; largest deficit first gets served when nodes run short.
    let mut need = [0usize; 3];
    for a in Attr::ALL {
        let gap = (input.reqs[idx(a)] - base[idx(a)]).max(0.0);
        need[idx(a)] = (gap / bonus).ceil() as usize;
    }
    let mut order: Vec<Attr> = Attr::ALL.to_vec();
    order.sort_by(|x, y| {
        need[idx(*y)]
            .cmp(&need[idx(*x)])
            .then(idx(*x).cmp(&idx(*y)))
    });
    let mut left = nodes.len();
    for a in &order {
        need[idx(*a)] = need[idx(*a)].min(left);
        left -= need[idx(*a)];
    }
    need[idx(input.primary)] += left;

    // Keep current choices where they fit the quota (fewest flips), then fill the rest.
    let mut target: Vec<Option<Attr>> = vec![None; nodes.len()];
    let mut quota = need;
    for (i, (_, cur)) in nodes.iter().enumerate() {
        if quota[idx(*cur)] > 0 {
            quota[idx(*cur)] -= 1;
            target[i] = Some(*cur);
        }
    }
    for t in target.iter_mut().filter(|t| t.is_none()) {
        let a = order
            .iter()
            .chain(std::iter::once(&input.primary))
            .find(|a| quota[idx(**a)] > 0)
            .copied()
            .unwrap_or(input.primary);
        quota[idx(a)] = quota[idx(a)].saturating_sub(1);
        *t = Some(a);
    }
    nodes
        .iter()
        .zip(target)
        .filter_map(|((id, cur), t)| {
            t.filter(|t| t != cur)
                .map(|attr| AttrChoice { node: *id, attr })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn covers_deficits_then_primary_with_fewest_flips() {
        // 4 Int nodes; Str total 10 needs 18 (2 nodes), Int has plenty.
        let nodes = [
            (1, Attr::Int),
            (2, Attr::Int),
            (3, Attr::Int),
            (4, Attr::Int),
        ];
        let input = AttributeInput {
            nodes: &nodes,
            totals: [10.0, 20.0, 120.0],
            reqs: [18.0, 0.0, 90.0],
            bonus: 5.0,
            primary: Attr::Int,
        };
        let flips = solve_attributes(&input);
        assert_eq!(
            flips,
            vec![
                AttrChoice {
                    node: 3,
                    attr: Attr::Str
                },
                AttrChoice {
                    node: 4,
                    attr: Attr::Str
                }
            ]
        );
    }

    #[test]
    fn already_valid_means_no_flips_and_spare_nodes_go_primary() {
        let nodes = [(7, Attr::Dex), (8, Attr::Int)];
        let input = AttributeInput {
            nodes: &nodes,
            totals: [20.0, 20.0, 100.0],
            reqs: [0.0, 0.0, 50.0],
            bonus: 5.0,
            primary: Attr::Int,
        };
        assert_eq!(
            solve_attributes(&input),
            vec![AttrChoice {
                node: 7,
                attr: Attr::Int
            }]
        );
        let ok = [(8, Attr::Int)];
        let input = AttributeInput {
            nodes: &ok,
            totals: [0.0, 0.0, 100.0],
            reqs: [0.0, 0.0, 50.0],
            bonus: 5.0,
            primary: Attr::Int,
        };
        assert!(solve_attributes(&input).is_empty());
    }
}
