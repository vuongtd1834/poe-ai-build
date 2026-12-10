//! One combo end to end: skeleton -> greedy endgame optimize -> export PoB code.
//! Shared by the vertical-slice CLI and the golden tests.

use std::sync::atomic::AtomicBool;
use std::time::Instant;

use serde::Serialize;

use super::build_session::{BuildSession, EngineError};
use super::greedy_optimizer::{optimize, Limits, OptimizeInput, OptimizeOutcome};
use crate::build_engine::combo_types::ComboSpec;
use crate::build_engine::node_valuation::NodeValuation;
use crate::build_engine::scoring_profiles::{is_valid, ScoringProfile};
use crate::build_engine::skeleton_builder::{build_skeleton, class_primary, SkeletonOptions};
use crate::pob_data::data_dump_types::DataDump;
use crate::pob_data::tree_graph::TreeGraph;
use crate::pob_worker::rpc_protocol::StatsSummary;

#[derive(Debug, Clone, Serialize)]
pub struct ComboResult {
    pub combo: ComboSpec,
    pub skeleton_score: f64,
    pub skeleton_valid: bool,
    pub final_score: f64,
    pub final_valid: bool,
    pub notes: Vec<String>,
    pub optimize: OptimizeOutcome,
    pub stats: StatsSummary,
    pub code: String,
    pub skeleton_ms: f64,
    pub optimize_ms: f64,
}

pub fn run_combo(
    s: &mut dyn BuildSession,
    combo: &ComboSpec,
    dump: &DataDump,
    g: &TreeGraph,
    profile: &ScoringProfile,
    limits: Limits,
    cancel: &AtomicBool,
) -> Result<ComboResult, EngineError> {
    let t0 = Instant::now();
    let opts = SkeletonOptions {
        profile: profile.name.clone(),
        ..SkeletonOptions::default()
    };
    let skeleton = build_skeleton(s, combo, dump, g, &opts)?;
    let skeleton_ms = t0.elapsed().as_secs_f64() * 1000.0;

    let valuation = NodeValuation::for_combo(combo);
    let value = |id: u32| g.node(id).map(|n| valuation.value(n)).unwrap_or(0.0);
    let t1 = Instant::now();
    let outcome = optimize(
        s,
        OptimizeInput {
            g,
            value: &value,
            profile,
            primary: class_primary(dump, &combo.class_name),
            main_group: skeleton.gem_plan.gems.clone(),
            alternates: skeleton.gem_plan.alternates.clone(),
            limits,
        },
        cancel,
    )?;
    let optimize_ms = t1.elapsed().as_secs_f64() * 1000.0;
    let stats = outcome.stats.clone();
    Ok(ComboResult {
        combo: combo.clone(),
        skeleton_score: profile.score(&skeleton.stats),
        skeleton_valid: is_valid(&skeleton.stats),
        final_score: outcome.final_score,
        final_valid: is_valid(&stats),
        notes: skeleton.notes,
        code: s.export_code()?,
        optimize: outcome,
        stats,
        skeleton_ms,
        optimize_ms,
    })
}
