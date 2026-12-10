//! Greedy endgame optimizer (audit A6, A12): one batched eval per iteration, accept the
//! best candidate by ABSOLUTE score gain, commit it, repeat. A valid build never accepts
//! an invalid candidate. Deterministic: ties go to the earlier candidate.

use std::sync::atomic::{AtomicBool, Ordering};

use serde::Serialize;

use super::build_session::{BuildSession, EngineError};
use super::move_generator::{generate_moves, MoveContext};
use crate::build_engine::scoring_profiles::{is_valid, ScoringProfile};
use crate::pob_data::tree_graph::TreeGraph;
use crate::pob_worker::build_ops::{is_fast_path, Attr, GemSpec};
use crate::pob_worker::rpc_protocol::StatsSummary;

#[derive(Debug, Clone)]
pub struct Limits {
    pub max_evals: usize,
    pub max_snapshot_evals: usize,
    pub max_iters: usize,
    pub min_gain_abs: f64,
    /// Only attribute-deficit fixes (league-start derivation, halving repair pass).
    pub deficit_only: bool,
}

impl Default for Limits {
    fn default() -> Self {
        // Revision 1 (plan.md): 2000 fast evals, snapshot moves capped at 200 per combo.
        Self {
            max_evals: 2000,
            max_snapshot_evals: 200,
            max_iters: 40,
            min_gain_abs: 0.005,
            deficit_only: false,
        }
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct StepTrace {
    pub kind: String,
    pub gain: f64,
    pub score: f64,
}

#[derive(Debug, Clone, Serialize)]
pub struct OptimizeOutcome {
    pub start_score: f64,
    pub final_score: f64,
    pub iterations: usize,
    pub evals: usize,
    pub snapshot_evals: usize,
    pub trace: Vec<StepTrace>,
    #[serde(skip)]
    pub stats: StatsSummary,
    pub main_group: Vec<GemSpec>,
}

pub struct OptimizeInput<'a> {
    pub g: &'a TreeGraph,
    pub value: &'a dyn Fn(u32) -> f64,
    pub profile: &'a ScoringProfile,
    pub primary: Attr,
    pub main_group: Vec<GemSpec>,
    pub alternates: Vec<GemSpec>,
    pub limits: Limits,
}

pub fn optimize(
    s: &mut dyn BuildSession,
    input: OptimizeInput,
    cancel: &AtomicBool,
) -> Result<OptimizeOutcome, EngineError> {
    let p = input.profile;
    let mut stats = s.calc()?;
    let mut score = p.score(&stats);
    let start_score = score;
    let (mut group, mut alternates) = (input.main_group, input.alternates);
    let (mut evals, mut snapshot_evals, mut iterations) = (0, 0, 0);
    let mut trace = Vec::new();

    while iterations < input.limits.max_iters && evals < input.limits.max_evals {
        if cancel.load(Ordering::Relaxed) {
            return Err(EngineError::Cancelled);
        }
        iterations += 1;
        let info = s.info()?;
        let ctx = MoveContext {
            g: input.g,
            value: input.value,
            info: &info,
            stats: &stats,
            primary: input.primary,
            main_group: &group,
            alternates: &alternates,
            max_add_path: 4,
            tree_adds: if input.limits.deficit_only { 0 } else { 12 },
            swap_branches: if input.limits.deficit_only { 0 } else { 4 },
            swap_adds: 3,
            support_swaps: if !input.limits.deficit_only
                && snapshot_evals < input.limits.max_snapshot_evals
            {
                10
            } else {
                0
            },
        };
        let mut cands = generate_moves(&ctx);
        cands.truncate(input.limits.max_evals - evals);
        if cands.is_empty() {
            break;
        }
        let batch: Vec<_> = cands.iter().map(|c| c.ops.clone()).collect();
        let results = s.eval(&batch)?;
        if results.len() != batch.len() {
            // Review L3: a short or long answer means the worker lost track of the batch.
            return Err(EngineError::WorkerDirty(format!(
                "eval returned {} results for {} candidates",
                results.len(),
                batch.len()
            )));
        }
        evals += cands.len();
        snapshot_evals += batch.iter().filter(|ops| !is_fast_path(ops)).count();

        // A valid build never takes an invalid candidate; an invalid build takes any valid
        // candidate first, whatever its score (review L4: validity before score).
        let cur_valid = is_valid(&stats);
        let mut best: Option<(usize, bool, f64)> = None;
        for (i, r) in results.iter().enumerate() {
            let Some(st) = &r.stats else { continue };
            let valid = is_valid(st);
            if cur_valid && !valid {
                continue;
            }
            let sc = p.score(st);
            if best.is_none_or(|(_, bv, b)| (valid, sc) > (bv, b)) {
                best = Some((i, valid, sc));
            }
        }
        let Some((i, best_valid, best_score)) = best else {
            break;
        };
        let gain = best_score - score;
        let becomes_valid = !cur_valid && best_valid;
        if !becomes_valid && gain <= input.limits.min_gain_abs {
            break;
        }
        let chosen = &cands[i];
        stats = s.commit(&chosen.ops)?;
        score = p.score(&stats);
        if let Some(new_group) = &chosen.new_group {
            let dropped: Vec<GemSpec> = group
                .iter()
                .filter(|g| !new_group.contains(g))
                .cloned()
                .collect();
            alternates.retain(|a| !new_group.contains(a));
            alternates.extend(dropped);
            group = new_group.clone();
        }
        trace.push(StepTrace {
            kind: format!("{:?}", chosen.kind),
            gain,
            score,
        });
    }
    Ok(OptimizeOutcome {
        start_score,
        final_score: score,
        iterations,
        evals,
        snapshot_evals,
        trace,
        stats,
        main_group: group,
    })
}
