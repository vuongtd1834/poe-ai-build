//! Edge cases for tree pathing and the attribute solver on synthetic graphs (no PoB needed):
//! zero budget, unreachable targets, budget exactly at / one below the path length, already
//! allocated targets, fill scope with no nodes, more attribute need than attribute nodes.

use std::collections::BTreeSet;

use pob_ai::build_engine::attribute_solver::{solve_attributes, AttributeInput};
use pob_ai::build_engine::tree_pathing::{plan_tree, TreePlanRequest};
use pob_ai::pob_data::data_dump_types::{TreeDump, TreeNode};
use pob_ai::pob_data::tree_graph::TreeGraph;
use pob_ai::pob_worker::build_ops::{Attr, AttrChoice};

fn node(id: u32, kind: &str, asc: Option<&str>, linked: &[u32]) -> TreeNode {
    TreeNode {
        id,
        name: format!("n{id}"),
        kind: kind.into(),
        ascendancy: asc.map(str::to_string),
        is_attribute: false,
        attribute_bonus: None,
        linked: linked.to_vec(),
        stats: vec![],
        unlock_constraint: false,
        class_start: None,
    }
}

/// 1(start) - 2 - 3 - 4 - 5 (a line), 20 is an island, 9 is an isolated ascendancy start.
fn line_graph() -> TreeGraph {
    let dump = TreeDump {
        tree_version: "edge".into(),
        nodes: vec![
            node(1, "ClassStart", None, &[2]),
            node(2, "Normal", None, &[1, 3]),
            node(3, "Normal", None, &[2, 4]),
            node(4, "Normal", None, &[3, 5]),
            node(5, "Normal", None, &[4]),
            node(20, "Normal", None, &[]),
            node(9, "AscendClassStart", Some("Storm"), &[]),
        ],
        classes: vec![],
    };
    TreeGraph::new(&dump)
}

fn plan(
    g: &TreeGraph,
    alloc: &[u32],
    targets: &[u32],
    budget: u32,
    value: &dyn Fn(u32) -> f64,
    max_fill_path: u32,
) -> Vec<Vec<u32>> {
    let allocated: BTreeSet<u32> = alloc.iter().copied().collect();
    let req = TreePlanRequest {
        targets,
        value,
        budget,
        ascendancy: None,
        max_fill_path,
    };
    plan_tree(g, &allocated, &req)
}

const NO_VALUE: fn(u32) -> f64 = |_| 0.0;
const ALL_VALUE: fn(u32) -> f64 = |_| 1.0;

#[test]
fn zero_budget_plans_nothing_even_with_targets_and_value() {
    let g = line_graph();
    assert!(plan(&g, &[1], &[4], 0, &ALL_VALUE, 10).is_empty());
}

#[test]
fn target_needs_exactly_its_distance_in_points() {
    let g = line_graph();
    // 4 is 3 nodes away from the start: budget 2 is one short, budget 3 is exact.
    assert!(
        plan(&g, &[1], &[4], 2, &NO_VALUE, 10).is_empty(),
        "budget 2 cannot reach 4"
    );
    assert_eq!(
        plan(&g, &[1], &[4], 3, &NO_VALUE, 10),
        vec![vec![2, 3, 4]],
        "budget 3 reaches 4 exactly"
    );
}

#[test]
fn unreachable_target_is_skipped_and_fill_still_runs() {
    let g = line_graph();
    // 20 has no links: unreachable. Fill still spends points on the reachable line.
    let value = |id: u32| if id == 2 { 1.0 } else { 0.0 };
    let chunks = plan(&g, &[1], &[20], 5, &value, 10);
    assert_eq!(chunks, vec![vec![2]], "island target dropped, fill takes 2");
    assert!(
        plan(&g, &[1], &[20], 5, &NO_VALUE, 10).is_empty(),
        "unreachable target alone plans nothing"
    );
}

#[test]
fn target_already_allocated_is_not_replanned() {
    let g = line_graph();
    let value = |id: u32| if id == 5 { 1.0 } else { 0.0 };
    // 4 is already allocated: no path for it; fill takes the valued neighbour 5.
    assert_eq!(plan(&g, &[1, 2, 3, 4], &[4], 5, &value, 10), vec![vec![5]]);
}

#[test]
fn fill_respects_max_fill_path_and_ascendancy_scope() {
    let g = line_graph();
    // max_fill_path bounds each fill step (path length), not distance from the start.
    let steps3 = plan(&g, &[1], &[], 10, &ALL_VALUE, 3);
    assert!(steps3.iter().all(|c| c.len() <= 3), "every step <= 3 nodes");
    let steps1 = plan(&g, &[1], &[], 10, &ALL_VALUE, 1);
    assert!(
        steps1.iter().all(|c| c.len() == 1),
        "single-node steps only"
    );
    assert_eq!(
        steps1.concat().len(),
        4,
        "still fills all reachable nodes one by one"
    );

    // Ascendancy scope with no allocated ascendancy: nothing is reachable.
    let asc = TreePlanRequest {
        targets: &[],
        value: &ALL_VALUE,
        budget: 10,
        ascendancy: Some("Storm"),
        max_fill_path: 10,
    };
    let alloc: BTreeSet<u32> = [1].into();
    assert!(plan_tree(&g, &alloc, &asc).is_empty());
}

#[test]
fn budget_larger_than_the_tree_stops_when_nothing_is_valuable() {
    let g = line_graph();
    // Only 2..5 are reachable; with no positive value nothing is worth the points.
    assert!(plan(&g, &[1], &[], 1000, &NO_VALUE, 10).is_empty());
    // With value everywhere the fill can use all reachable nodes (2, 3, 4, 5) and stop.
    let spent: usize = plan(&g, &[1], &[], 1000, &ALL_VALUE, 10)
        .iter()
        .map(Vec::len)
        .sum();
    assert_eq!(spent, 4, "all reachable nodes, no more");
}

fn input<'a>(
    nodes: &'a [(u32, Attr)],
    totals: [f64; 3],
    reqs: [f64; 3],
    bonus: f64,
) -> AttributeInput<'a> {
    AttributeInput {
        nodes,
        totals,
        reqs,
        bonus,
        primary: Attr::Int,
    }
}

#[test]
fn no_attribute_nodes_means_no_choices_whatever_the_requirements() {
    let out = solve_attributes(&input(&[], [0.0, 0.0, 0.0], [500.0, 500.0, 500.0], 5.0));
    assert!(out.is_empty());
}

#[test]
fn more_attribute_need_than_nodes_assigns_all_nodes_and_leaves_the_rest_to_eval() {
    // Str needs 100 with 0 in stock: 20 nodes wanted, only 2 exist.
    let nodes = [(1, Attr::Int), (2, Attr::Int)];
    let out = solve_attributes(&input(&nodes, [0.0, 0.0, 100.0], [100.0, 0.0, 0.0], 5.0));
    assert_eq!(
        out,
        vec![
            AttrChoice {
                node: 1,
                attr: Attr::Str
            },
            AttrChoice {
                node: 2,
                attr: Attr::Str
            },
        ],
        "both nodes go to Str; the unmet remainder is the eval's job (no panic, no overflow)"
    );
}

#[test]
fn zero_bonus_is_clamped_and_spare_nodes_go_primary() {
    // bonus 0 would divide by zero in the need math; the solver clamps it to 1.
    let nodes = [(1, Attr::Dex)];
    let out = solve_attributes(&input(&nodes, [0.0, 10.0, 0.0], [0.0, 0.0, 0.0], 0.0));
    assert_eq!(
        out,
        vec![AttrChoice {
            node: 1,
            attr: Attr::Int
        }]
    );
}

#[test]
fn equal_needs_are_served_in_attribute_order_deterministically() {
    // Two Int nodes; Str and Dex each need one node: Str (order index 0) is served first.
    let nodes = [(1, Attr::Int), (2, Attr::Int)];
    let out = solve_attributes(&input(&nodes, [0.0, 0.0, 10.0], [5.0, 5.0, 0.0], 5.0));
    assert_eq!(
        out,
        vec![
            AttrChoice {
                node: 1,
                attr: Attr::Str
            },
            AttrChoice {
                node: 2,
                attr: Attr::Dex
            },
        ]
    );
}
