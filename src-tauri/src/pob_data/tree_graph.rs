//! Passive tree graph with PoB's pathing rules (PassiveSpec:GetAllocationPath):
//! paths grow from allocated nodes through unallocated ones, never enter a
//! class/ascendancy start, never cross between ascendancies (or into one from
//! the main tree). Nodes behind an unlock constraint are skipped (v1).

use crate::pob_worker::build_ops::{Attr, AttrChoice, BuildOp};
use std::collections::{BTreeSet, HashMap, VecDeque};

use super::data_dump_types::{TreeDump, TreeNode};

pub struct TreeGraph {
    nodes: HashMap<u32, TreeNode>,
}

/// BFS result from an allocated set: distance and predecessor per reachable node.
pub struct Reach {
    dist: HashMap<u32, u32>,
    prev: HashMap<u32, u32>,
}

impl Reach {
    pub fn distance(&self, id: u32) -> Option<u32> {
        self.dist.get(&id).copied()
    }

    /// Unallocated nodes to allocate (seed side first, `target` last); `None` if unreachable.
    pub fn path_to(&self, target: u32) -> Option<Vec<u32>> {
        let d = self.distance(target)?;
        let mut path = Vec::with_capacity(d as usize);
        let mut cur = target;
        while let Some(&p) = self.prev.get(&cur) {
            path.push(cur);
            cur = p;
        }
        path.reverse();
        Some(path)
    }

    /// Reached unallocated nodes with their distance (no order guarantee).
    pub fn reached(&self) -> impl Iterator<Item = (u32, u32)> + '_ {
        self.dist
            .iter()
            .filter(|(_, d)| **d > 0)
            .map(|(&id, &d)| (id, d))
    }

    /// Sum of `f` over `path_to(target)` without allocating the path (0 if unreachable).
    pub fn path_sum(&self, target: u32, f: impl Fn(u32) -> f64) -> f64 {
        let mut sum = 0.0;
        let mut cur = target;
        while let Some(&p) = self.prev.get(&cur) {
            sum += f(cur);
            cur = p;
        }
        sum
    }
}

impl TreeGraph {
    /// Alloc op for `path` (seed side first); every attribute node on it gets `attr`.
    pub fn alloc_op(&self, path: &[u32], attr: Attr) -> BuildOp {
        let attrs = path
            .iter()
            .filter(|id| self.node(**id).is_some_and(|n| n.is_attribute))
            .map(|&node| AttrChoice { node, attr })
            .collect();
        BuildOp::Alloc {
            nodes: path.to_vec(),
            attrs,
        }
    }

    pub fn new(dump: &TreeDump) -> Self {
        Self {
            nodes: dump.nodes.iter().map(|n| (n.id, n.clone())).collect(),
        }
    }

    pub fn node(&self, id: u32) -> Option<&TreeNode> {
        self.nodes.get(&id)
    }

    pub fn nodes(&self) -> impl Iterator<Item = &TreeNode> {
        self.nodes.values()
    }

    fn traversable(&self, n: &TreeNode) -> bool {
        !n.is_start() && !n.unlock_constraint && n.kind != "Mastery"
    }

    /// Multi-source BFS from every allocated node.
    pub fn reach(&self, allocated: &BTreeSet<u32>) -> Reach {
        self.reach_within(allocated, u32::MAX)
    }

    /// BFS that stops expanding at `max_depth` (nodes farther away are not reached).
    pub fn reach_within(&self, allocated: &BTreeSet<u32>, max_depth: u32) -> Reach {
        let mut dist = HashMap::new();
        let mut prev = HashMap::new();
        let mut queue = VecDeque::new();
        for &id in allocated {
            if self.nodes.contains_key(&id) {
                dist.insert(id, 0);
                queue.push_back(id);
            }
        }
        while let Some(id) = queue.pop_front() {
            let node = &self.nodes[&id];
            let d = dist[&id];
            if d >= max_depth {
                continue;
            }
            let is_seed = !prev.contains_key(&id);
            for other_id in &node.linked {
                let Some(other) = self.nodes.get(other_id) else {
                    continue;
                };
                if dist.contains_key(other_id)
                    || allocated.contains(other_id)
                    || !self.traversable(other)
                {
                    continue;
                }
                let same_asc = node.ascendancy == other.ascendancy;
                if !(same_asc || (is_seed && other.ascendancy.is_none())) {
                    continue;
                }
                dist.insert(*other_id, d + 1);
                prev.insert(*other_id, id);
                queue.push_back(*other_id);
            }
        }
        Reach { dist, prev }
    }

    /// Same rule as the worker's connectivity check: every node reaches a start node
    /// through `set`, moving only between nodes of the same ascendancy.
    pub fn is_connected(&self, set: &BTreeSet<u32>) -> bool {
        let mut seen: BTreeSet<u32> = set
            .iter()
            .copied()
            .filter(|id| self.nodes.get(id).is_some_and(TreeNode::is_start))
            .collect();
        let mut queue: VecDeque<u32> = seen.iter().copied().collect();
        while let Some(id) = queue.pop_front() {
            let Some(node) = self.nodes.get(&id) else {
                continue;
            };
            for o in &node.linked {
                if set.contains(o)
                    && !seen.contains(o)
                    && self
                        .nodes
                        .get(o)
                        .is_some_and(|n| n.ascendancy == node.ascendancy)
                {
                    seen.insert(*o);
                    queue.push_back(*o);
                }
            }
        }
        seen.len() == set.len()
    }

    /// Allocated non-start nodes whose removal keeps the rest connected (cheap swap candidates).
    pub fn removable_leaves(&self, allocated: &BTreeSet<u32>) -> Vec<u32> {
        allocated
            .iter()
            .copied()
            .filter(|id| self.nodes.get(id).is_some_and(|n| !n.is_start()))
            .filter(|id| {
                let degree = self.nodes[id]
                    .linked
                    .iter()
                    .filter(|o| allocated.contains(o))
                    .count();
                degree <= 1
            })
            .collect()
    }

    /// Main-tree (non-ascendancy) allocated node count, excluding starts: PoB's "points used".
    pub fn points_used(&self, allocated: &BTreeSet<u32>) -> u32 {
        allocated
            .iter()
            .filter(|id| {
                self.nodes
                    .get(id)
                    .is_some_and(|n| !n.is_start() && n.ascendancy.is_none())
            })
            .count() as u32
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    pub fn node(id: u32, kind: &str, asc: Option<&str>, linked: &[u32]) -> TreeNode {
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

    /// 1(start) - 2 - 3 - 4(notable), 2 - 5 - 4 (two routes), 1 - 9(asc start) - 10(asc)
    pub fn sample() -> TreeGraph {
        let dump = TreeDump {
            tree_version: "t".into(),
            nodes: vec![
                node(1, "ClassStart", None, &[2, 9]),
                node(2, "Normal", None, &[1, 3, 5]),
                node(3, "Normal", None, &[2, 4]),
                node(4, "Notable", None, &[3, 5]),
                node(5, "Normal", None, &[2, 4]),
                node(9, "AscendClassStart", Some("Storm"), &[1, 10]),
                node(10, "Notable", Some("Storm"), &[9]),
            ],
            classes: vec![],
        };
        TreeGraph::new(&dump)
    }

    #[test]
    fn shortest_path_and_ascendancy_rules() {
        let g = sample();
        let alloc: BTreeSet<u32> = [1, 9].into();
        let r = g.reach(&alloc);
        assert_eq!(r.path_to(4), Some(vec![2, 3, 4]));
        assert_eq!(
            r.path_to(10),
            Some(vec![10]),
            "asc node reached from asc start only"
        );
        assert_eq!(
            g.reach(&[1].into()).path_to(10),
            None,
            "main tree cannot path into an ascendancy"
        );
    }

    #[test]
    fn connectivity_and_leaves() {
        let g = sample();
        assert!(g.is_connected(&[1, 2, 3, 4].into()));
        assert!(!g.is_connected(&[1, 3, 4].into()));
        assert_eq!(g.removable_leaves(&[1, 2, 3, 4].into()), vec![4]);
        assert_eq!(g.points_used(&[1, 2, 3, 9, 10].into()), 2);
    }
}
