//! The two per-combo stages of a job, each runnable on any pooled session (state travels as
//! PoB codes, so stage 2 can run on another worker than stage 1):
//! 1. skeleton (+ one deficit-fix pass when invalid, audit A5) -> score for halving;
//! 2. endgame optimization from the skeleton code -> tier derivation.

use std::sync::atomic::AtomicBool;

use super::build_job_types::EndgameBuild;
use super::build_session::{BuildSession, EngineError};
use super::greedy_optimizer::{optimize, Limits, OptimizeInput};
use super::tier_derivation::{derive_tiers, DeriveInput, TierBuild, TIER_FIX_EVALS};
use crate::build_engine::combo_types::ComboSpec;
use crate::build_engine::node_valuation::NodeValuation;
use crate::build_engine::scoring_profiles::{is_valid, ScoringProfile};
use crate::build_engine::skeleton_builder::{build_skeleton, class_primary, SkeletonOptions};
use crate::pob_data::data_dump_types::DataDump;
use crate::pob_data::tree_graph::TreeGraph;
use crate::pob_worker::build_ops::GemSpec;

pub struct StageCtx<'a> {
    pub dump: &'a DataDump,
    pub g: &'a TreeGraph,
    pub profile: &'a ScoringProfile,
    pub limits: &'a Limits,
}

#[derive(Debug, Clone)]
pub struct SkeletonStage {
    pub score: f64,
    pub valid: bool,
    pub code: String,
    pub group: Vec<GemSpec>,
    pub alternates: Vec<GemSpec>,
    pub notes: Vec<String>,
}

pub struct OptimizeStage {
    pub endgame: EndgameBuild,
    pub tiers: Vec<TierBuild>,
}

pub fn skeleton_stage(
    s: &mut dyn BuildSession,
    ctx: &StageCtx,
    combo: &ComboSpec,
    cancel: &AtomicBool,
) -> Result<SkeletonStage, EngineError> {
    let opts = SkeletonOptions {
        profile: ctx.profile.name.clone(),
        ..SkeletonOptions::default()
    };
    let sk = build_skeleton(s, combo, ctx.dump, ctx.g, &opts)?;
    let mut stats = sk.stats;
    if !is_valid(&stats) {
        let valuation = NodeValuation::for_combo(combo);
        let value = |id: u32| ctx.g.node(id).map(|n| valuation.value(n)).unwrap_or(0.0);
        let fix = OptimizeInput {
            g: ctx.g,
            value: &value,
            profile: ctx.profile,
            primary: class_primary(ctx.dump, &combo.class_name),
            main_group: sk.gem_plan.gems.clone(),
            alternates: vec![],
            limits: Limits {
                max_evals: TIER_FIX_EVALS,
                deficit_only: true,
                ..Limits::default()
            },
        };
        stats = optimize(s, fix, cancel)?.stats;
    }
    Ok(SkeletonStage {
        score: ctx.profile.score(&stats),
        valid: is_valid(&stats),
        code: s.export_code()?,
        group: sk.gem_plan.gems,
        alternates: sk.gem_plan.alternates,
        notes: sk.notes,
    })
}

pub fn optimize_stage(
    s: &mut dyn BuildSession,
    ctx: &StageCtx,
    combo: &ComboSpec,
    sk: &SkeletonStage,
    cancel: &AtomicBool,
) -> Result<OptimizeStage, EngineError> {
    s.load_code(&sk.code)?;
    let valuation = NodeValuation::for_combo(combo);
    let value = |id: u32| ctx.g.node(id).map(|n| valuation.value(n)).unwrap_or(0.0);
    let primary = class_primary(ctx.dump, &combo.class_name);
    let outcome = optimize(
        s,
        OptimizeInput {
            g: ctx.g,
            value: &value,
            profile: ctx.profile,
            primary,
            main_group: sk.group.clone(),
            alternates: sk.alternates.clone(),
            limits: ctx.limits.clone(),
        },
        cancel,
    )?;
    let code = s.export_code()?;
    let endgame = EndgameBuild {
        score: outcome.final_score,
        valid: is_valid(&outcome.stats),
        dps: outcome.stats.dps,
        evals: outcome.evals,
        warnings: outcome.stats.warnings.clone(),
        stats: outcome.stats.clone(),
        gems: outcome.main_group.iter().map(|g| g.name.clone()).collect(),
        code,
    };
    let derive = DeriveInput {
        combo,
        g: ctx.g,
        value: &value,
        profile: ctx.profile,
        primary,
        main_group: &outcome.main_group,
        endgame_code: &endgame.code,
    };
    // A tier-derivation error keeps the endgame build (review P5-M2): only cancellation and
    // worker trouble propagate; plan errors leave the tiers empty with a note.
    let tiers = match derive_tiers(s, &derive, cancel) {
        Ok(t) => t,
        Err(e) if matches!(e, EngineError::Cancelled) || retryable(&e) => return Err(e),
        Err(e) => {
            log::warn!("{}: tier derivation failed: {e}", combo.combo_id);
            let mut endgame = endgame;
            endgame.warnings.push(format!("TierDerivationFailed: {e}"));
            return Ok(OptimizeStage {
                endgame,
                tiers: vec![],
            });
        }
    };
    Ok(OptimizeStage { endgame, tiers })
}

/// Worker trouble (crash, io, protocol, timeout, dirty state) is worth one retry: the session
/// discards a poisoned worker, so the retry runs on a fresh one. Deterministic RPC errors
/// (`invalid_op`, Lua errors), plan errors, cancellation and an open breaker are not
/// (audit A14, review P5-M1).
pub fn retryable(e: &EngineError) -> bool {
    use crate::pob_worker::worker_process_config::WorkerError;
    match e {
        EngineError::WorkerDirty(_) => true,
        EngineError::Worker(WorkerError::Rpc { code, .. }) => code == "worker_dirty",
        EngineError::Worker(_) => true,
        _ => false,
    }
}

/// Run `f`, and once more if the first error is retryable.
pub fn with_retry<T>(mut f: impl FnMut() -> Result<T, EngineError>) -> Result<T, EngineError> {
    match f() {
        Err(e) if retryable(&e) => {
            log::warn!("retrying combo stage after worker error: {e}");
            f()
        }
        r => r,
    }
}
