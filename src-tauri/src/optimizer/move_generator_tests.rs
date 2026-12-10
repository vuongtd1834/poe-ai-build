//! Unit tests for `move_generator` on a synthetic tree (no PoB needed).
//!
//! Tree (ids), main tree unless noted:
//!   1 ClassStart - 2 - 3 - 4 (Normal, value 5) - 11 (Normal, value 3)
//!   2 - 5 (leaf, value 0.1); 3 - 6 (Normal, value 2); 2 - 7 (attribute node)
//!   1 - 9 AscendClassStart (Storm) - 10 (Notable, Storm)

use std::collections::BTreeMap;

use super::*;
use crate::pob_data::data_dump_types::{BuildInfo, TreeDump, TreeNode};
use crate::pob_worker::build_ops::{AttrChoice, GemSpec};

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

fn synthetic_graph() -> TreeGraph {
    let mut attr = node(7, "Normal", None, &[2]);
    attr.is_attribute = true;
    attr.attribute_bonus = Some(5.0);
    let dump = TreeDump {
        tree_version: "synthetic".into(),
        nodes: vec![
            node(1, "ClassStart", None, &[2, 9]),
            node(2, "Normal", None, &[1, 3, 5, 7]),
            node(3, "Normal", None, &[2, 4, 6]),
            node(4, "Normal", None, &[3, 11]),
            node(5, "Normal", None, &[2]),
            node(6, "Normal", None, &[3]),
            attr,
            node(9, "AscendClassStart", Some("Storm"), &[1, 10]),
            node(10, "Notable", Some("Storm"), &[9]),
            node(11, "Normal", None, &[4]),
        ],
        classes: vec![],
    };
    TreeGraph::new(&dump)
}

fn value_of(id: u32) -> f64 {
    match id {
        4 => 5.0,
        11 => 3.0,
        6 => 2.0,
        5 => 0.1,
        _ => 0.0,
    }
}

fn info(allocated: &[u32], available: u32, attrs: Vec<AttrChoice>) -> BuildInfo {
    BuildInfo {
        class: "Sorceress".into(),
        ascendancy: None,
        level: 90,
        points_used: allocated.iter().filter(|&&id| id != 1).count() as u32,
        points_available: available,
        ascendancy_points_used: 0,
        ascendancy_points_available: 8,
        allocated: allocated.to_vec(),
        attrs,
        skill_groups: 1,
        generation: 1,
    }
}

fn stats(pairs: &[(&str, f64)]) -> StatsSummary {
    let stats: BTreeMap<String, f64> = pairs.iter().map(|(k, v)| (k.to_string(), *v)).collect();
    StatsSummary {
        dps: 1000.0,
        dps_source: "FullDPS".into(),
        stats,
        warnings: vec![],
    }
}

fn gem(name: &str) -> GemSpec {
    GemSpec {
        id: None,
        name: name.into(),
        level: 20,
        quality: 0,
    }
}

/// Context with 3 free points on the default tree and no attribute deficit.
fn ctx<'a>(
    g: &'a TreeGraph,
    value: &'a dyn Fn(u32) -> f64,
    info: &'a BuildInfo,
    stats: &'a StatsSummary,
    main_group: &'a [GemSpec],
    alternates: &'a [GemSpec],
) -> MoveContext<'a> {
    MoveContext {
        g,
        value,
        info,
        stats,
        primary: Attr::Int,
        main_group,
        alternates,
        max_add_path: 3,
        tree_adds: 5,
        swap_branches: 1,
        swap_adds: 3,
        support_swaps: 2,
    }
}

fn of_kind(moves: &[Candidate], kind: MoveKind) -> Vec<&Candidate> {
    moves.iter().filter(|c| c.kind == kind).collect()
}

/// Attribute fixes that only flip allocated nodes (no new attribute nodes allocated).
fn flips(moves: &[Candidate]) -> Vec<&Candidate> {
    of_kind(moves, MoveKind::AttributeFix)
        .into_iter()
        .filter(|c| c.ops.iter().all(|op| matches!(op, BuildOp::SetAttr { .. })))
        .collect()
}

#[test]
fn tree_add_candidates_are_best_value_per_point_paths() {
    let g = synthetic_graph();
    let value = value_of;
    let info = info(&[1, 2, 3, 5], 7, vec![]);
    let st = stats(&[]);
    let (main, alts) = (vec![gem("Spark")], vec![]);
    let moves = generate_moves(&ctx(&g, &value, &info, &st, &main, &alts));
    let adds = of_kind(&moves, MoveKind::TreeAdd);
    // Ratios: [4]=5.0, [4,11]=4.0, [6]=2.0. Attribute node 7 and ascendancy nodes are excluded.
    let paths: Vec<Vec<u32>> = adds
        .iter()
        .map(|c| match &c.ops[0] {
            BuildOp::Alloc { nodes, .. } => nodes.clone(),
            other => panic!("tree add must be Alloc, got {other:?}"),
        })
        .collect();
    assert_eq!(paths, vec![vec![4], vec![4, 11], vec![6]]);
}

#[test]
fn no_free_points_means_no_tree_adds() {
    let g = synthetic_graph();
    let value = value_of;
    // points_available == points_used: nothing to spend.
    let info = info(&[1, 2, 3, 5], 3, vec![]);
    let st = stats(&[]);
    let (main, alts) = (vec![gem("Spark")], vec![]);
    let moves = generate_moves(&ctx(&g, &value, &info, &st, &main, &alts));
    assert!(of_kind(&moves, MoveKind::TreeAdd).is_empty());
}

#[test]
fn tree_swap_deallocs_the_least_valuable_leaf_then_allocs_a_path() {
    let g = synthetic_graph();
    let value = value_of;
    let info = info(&[1, 2, 3, 5], 7, vec![]);
    let st = stats(&[]);
    let (main, alts) = (vec![gem("Spark")], vec![]);
    let moves = generate_moves(&ctx(&g, &value, &info, &st, &main, &alts));
    let swaps = of_kind(&moves, MoveKind::TreeSwap);
    assert!(!swaps.is_empty(), "leaves 3 and 5 are removable");
    // Leaves sorted by branch value ascending: 3 (value 0) before 5 (value 0.1); one branch taken.
    for swap in &swaps {
        match &swap.ops[..] {
            [BuildOp::Dealloc { nodes }, BuildOp::Alloc { nodes: add, .. }] => {
                assert_eq!(nodes, &vec![3], "branch removed is the least valuable leaf");
                assert!(!add.is_empty());
            }
            other => panic!("unexpected swap ops {other:?}"),
        }
    }
}

#[test]
fn swap_is_skipped_when_no_removable_branch_exists() {
    let g = synthetic_graph();
    let value = value_of;
    // Removable leaves exist here, so the swap count is driven only by `swap_branches`.
    let info = info(&[1, 2, 3, 5], 7, vec![]);
    let st = stats(&[]);
    let (main, alts) = (vec![gem("Spark")], vec![]);
    let mut c = ctx(&g, &value, &info, &st, &main, &alts);
    c.swap_branches = 0;
    let moves = generate_moves(&c);
    assert!(of_kind(&moves, MoveKind::TreeSwap).is_empty());
}

#[test]
fn attribute_fix_flips_donor_nodes_one_and_all_needed() {
    let g = synthetic_graph();
    let value = value_of;
    // Str short by 20 (needs 4 nodes at 5 each); Int has surplus on 4 donor nodes.
    let donors = |n: u32| -> Vec<AttrChoice> {
        (0..n)
            .map(|i| AttrChoice {
                node: 100 + i,
                attr: Attr::Int,
            })
            .collect()
    };
    let st = stats(&[
        ("Str", 10.0),
        ("ReqStr", 30.0),
        ("Int", 200.0),
        ("ReqInt", 50.0),
    ]);
    let (main, alts) = (vec![gem("Spark")], vec![]);

    let info4 = info(&[1, 2, 3, 5], 3, donors(4));
    let moves = generate_moves(&ctx(&g, &value, &info4, &st, &main, &alts));
    let fixes = flips(&moves);
    let sizes: Vec<usize> = fixes.iter().map(|c| c.ops.len()).collect();
    assert_eq!(sizes, vec![1, 4], "one-node fix and a full fix");
    assert!(fixes[1].ops.iter().all(|op| matches!(
        op,
        BuildOp::SetAttr {
            attr: Attr::Str,
            ..
        }
    )));

    // Only 2 donors: the full fix (4 nodes) cannot be built, only the 1-node fix remains.
    let info2 = info(&[1, 2, 3, 5], 3, donors(2));
    let moves = generate_moves(&ctx(&g, &value, &info2, &st, &main, &alts));
    assert_eq!(flips(&moves).len(), 1);

    // Donors must keep >= 5 surplus; a node of an attribute that is itself short is no donor.
    let info_none = info(
        &[1, 2, 3, 5],
        3,
        vec![AttrChoice {
            node: 100,
            attr: Attr::Str,
        }],
    );
    let moves = generate_moves(&ctx(&g, &value, &info_none, &st, &main, &alts));
    assert!(flips(&moves).is_empty());
}

#[test]
fn support_swaps_replace_non_skill_slots_from_the_end_and_skip_used_gems() {
    let g = synthetic_graph();
    let value = value_of;
    let info = info(&[1, 2, 3, 5], 3, vec![]);
    let st = stats(&[]);
    let main = vec![gem("Spark"), gem("Added Fire"), gem("Brutality")];
    // "Spark" is already in the group, so it must not be offered as an alternate.
    let alts = vec![gem("Spark"), gem("Increased Duration")];
    let mut c = ctx(&g, &value, &info, &st, &main, &alts);
    c.support_swaps = 10;
    let moves = generate_moves(&c);
    let swaps = of_kind(&moves, MoveKind::SupportSwap);
    assert_eq!(swaps.len(), 2, "one alternate x two support slots");
    // Slots are tried from the end: first the last support, then the middle one.
    let groups: Vec<Vec<&str>> = swaps
        .iter()
        .map(|s| {
            s.new_group
                .as_ref()
                .expect("support swap carries the new group")
                .iter()
                .map(|g| g.name.as_str())
                .collect()
        })
        .collect();
    assert_eq!(
        groups,
        vec![
            vec!["Spark", "Added Fire", "Increased Duration"],
            vec!["Spark", "Increased Duration", "Brutality"],
        ]
    );
    for s in &swaps {
        match &s.ops[..] {
            [BuildOp::SetSkillGroup {
                index: 1,
                main: true,
                include_in_full_dps: true,
                ..
            }] => {}
            other => panic!("unexpected support op {other:?}"),
        }
    }

    c.support_swaps = 1;
    assert_eq!(of_kind(&generate_moves(&c), MoveKind::SupportSwap).len(), 1);
}

#[test]
fn generation_is_deterministic_for_the_same_state() {
    let g = synthetic_graph();
    let value = value_of;
    let info = info(&[1, 2, 3, 5], 7, vec![]);
    let st = stats(&[("Str", 10.0), ("ReqStr", 30.0)]);
    let (main, alts) = (
        vec![gem("Spark"), gem("Added Fire")],
        vec![gem("Brutality")],
    );
    let a = generate_moves(&ctx(&g, &value, &info, &st, &main, &alts));
    let b = generate_moves(&ctx(&g, &value, &info, &st, &main, &alts));
    assert_eq!(format!("{a:?}"), format!("{b:?}"));
}

/// Attribute fixes that allocate attribute nodes (new-node candidates, not flips).
fn new_node_fixes(moves: &[Candidate]) -> Vec<&Candidate> {
    of_kind(moves, MoveKind::AttributeFix)
        .into_iter()
        .filter(|c| c.ops.iter().any(|op| matches!(op, BuildOp::Alloc { .. })))
        .collect()
}

#[test]
fn attribute_node_is_added_with_free_points() {
    let g = synthetic_graph();
    let value = value_of;
    // 4 free points; attribute node 7 hangs off allocated node 2, one point away.
    let info = info(&[1, 2, 3, 5], 7, vec![]);
    let st = stats(&[("Str", 10.0), ("ReqStr", 30.0)]);
    let (main, alts) = (vec![gem("Spark")], vec![]);
    let moves = generate_moves(&ctx(&g, &value, &info, &st, &main, &alts));
    let adds = new_node_fixes(&moves);
    assert_eq!(
        adds.len(),
        1,
        "only node 7 is an unallocated attribute node"
    );
    match &adds[0].ops[..] {
        [BuildOp::Alloc { nodes, attrs }] => {
            assert_eq!(nodes, &vec![7]);
            assert_eq!(
                attrs,
                &vec![AttrChoice {
                    node: 7,
                    attr: Attr::Str
                }]
            );
        }
        other => panic!("expected a single Alloc with the Str attribute, got {other:?}"),
    }
}

#[test]
fn attribute_node_add_swaps_cheapest_branch_when_no_free_points() {
    let g = synthetic_graph();
    let value = value_of;
    // No free points: giving up leaf 3 (branch value 0, the cheapest) pays for node 7.
    let info = info(&[1, 2, 3, 5], 3, vec![]);
    let st = stats(&[("Str", 10.0), ("ReqStr", 30.0)]);
    let (main, alts) = (vec![gem("Spark")], vec![]);
    let moves = generate_moves(&ctx(&g, &value, &info, &st, &main, &alts));
    let swaps = new_node_fixes(&moves);
    assert_eq!(
        swaps.len(),
        1,
        "{:?}",
        swaps.iter().map(|c| &c.ops).collect::<Vec<_>>()
    );
    match &swaps[0].ops[..] {
        [BuildOp::Dealloc { nodes }, BuildOp::Alloc { nodes: add, attrs }] => {
            assert_eq!(nodes, &vec![3], "cheapest removable branch is given up");
            assert_eq!(add, &vec![7]);
            assert_eq!(
                attrs,
                &vec![AttrChoice {
                    node: 7,
                    attr: Attr::Str
                }]
            );
        }
        other => panic!("expected Dealloc then Alloc, got {other:?}"),
    }
}

#[test]
fn attribute_node_add_never_deallocs_the_node_it_attaches_to() {
    // Own graph: 1 start - 2 - 5 (leaf, value 0.1) - 8 (attribute node, only reachable via 5).
    // Allocated [1, 2, 5] with no free points. The cheapest branch is [5, 2]; giving it up
    // would leave node 8 with no allocated neighbour, so no candidate may dealloc node 5.
    let mut attr = node(8, "Normal", None, &[5]);
    attr.is_attribute = true;
    attr.attribute_bonus = Some(5.0);
    let dump = TreeDump {
        tree_version: "synthetic".into(),
        nodes: vec![
            node(1, "ClassStart", None, &[2]),
            node(2, "Normal", None, &[1, 5]),
            node(5, "Normal", None, &[2, 8]),
            attr,
        ],
        classes: vec![],
    };
    let g = TreeGraph::new(&dump);
    let value = value_of;
    let info = info(&[1, 2, 5], 2, vec![]);
    let st = stats(&[("Str", 10.0), ("ReqStr", 30.0)]);
    let (main, alts) = (vec![gem("Spark")], vec![]);
    let moves = generate_moves(&ctx(&g, &value, &info, &st, &main, &alts));
    let bad: Vec<_> = new_node_fixes(&moves)
        .into_iter()
        .filter(|c| {
            c.ops.iter().any(|op| match op {
                BuildOp::Dealloc { nodes } => nodes.contains(&5),
                _ => false,
            })
        })
        .map(|c| c.ops.clone())
        .collect();
    assert!(bad.is_empty(), "attach point 5 deallocated: {bad:?}");
}

#[test]
fn attribute_flip_donor_quota_is_floor_of_surplus_over_bonus() {
    let g = synthetic_graph();
    let value = value_of;
    // Int surplus 12 at 5 per node: floor(12 / 5) = 2 donor nodes, though 4 are allocated.
    // A 4-node full fix (deficit 20) must therefore not be offered, only the 1-node fix.
    let donors: Vec<AttrChoice> = (0..4)
        .map(|i| AttrChoice {
            node: 100 + i,
            attr: Attr::Int,
        })
        .collect();
    let info = info(&[1, 2, 3, 5], 3, donors);
    let st = stats(&[
        ("Str", 10.0),
        ("ReqStr", 30.0),
        ("Int", 62.0),
        ("ReqInt", 50.0),
    ]);
    let (main, alts) = (vec![gem("Spark")], vec![]);
    let moves = generate_moves(&ctx(&g, &value, &info, &st, &main, &alts));
    let sizes: Vec<usize> = flips(&moves).iter().map(|c| c.ops.len()).collect();
    assert_eq!(sizes, vec![1]);
}
