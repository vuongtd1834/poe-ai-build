//! Types of one analysis job: request, per-combo outcome, job status and progress events
//! (audit A14: a failed combo is reported, not fatal; > 30% failed fails the job).

use serde::{Deserialize, Serialize};

use super::greedy_optimizer::Limits;
use super::tier_assignment::Rank;
use super::tier_derivation::TierBuild;
use crate::build_engine::combo_types::ComboSpec;
use crate::build_engine::scoring_profiles::ScoringProfile;

/// Share of failed combos above which the whole job fails.
pub const MAX_FAILED_SHARE: f64 = 0.3;

pub struct JobRequest {
    pub combos: Vec<ComboSpec>,
    pub profile: ScoringProfile,
    pub limits: Limits,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "status", rename_all = "snake_case")]
pub enum ComboStatus {
    /// Optimized; endgame build valid.
    Ok,
    /// Optimized but PoB still reports a requirement/reservation problem.
    Invalid,
    /// Skeleton scored below the halving cut; not optimized.
    Pruned,
    /// Engine error twice (after one retry on another worker).
    Failed { error: String },
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EndgameBuild {
    pub score: f64,
    pub valid: bool,
    pub code: String,
    pub dps: f64,
    pub evals: usize,
    /// PoB sidebar warnings of the endgame build (calibration failure taxonomy).
    pub warnings: Vec<String>,
    /// Stats summary for the build detail view (default for results cached before it).
    #[serde(default)]
    pub stats: crate::pob_worker::rpc_protocol::StatsSummary,
    /// Main skill group gem names, active skill first.
    #[serde(default)]
    pub gems: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ComboOutcome {
    pub combo: ComboSpec,
    #[serde(flatten)]
    pub status: ComboStatus,
    pub skeleton_score: Option<f64>,
    pub endgame: Option<EndgameBuild>,
    pub tiers: Vec<TierBuild>,
    pub rank: Option<Rank>,
    pub notes: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "status", rename_all = "snake_case")]
pub enum JobStatus {
    Complete,
    Degraded { failed_combos: usize },
    Failed { failed_combos: usize },
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct JobResult {
    #[serde(flatten)]
    pub status: JobStatus,
    /// Ranked combos first (S..C, then by endgame score), then pruned, then failed.
    pub combos: Vec<ComboOutcome>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(tag = "event", rename_all = "snake_case")]
pub enum JobEvent {
    Stage {
        stage: &'static str,
        total: usize,
    },
    Progress {
        stage: &'static str,
        done: usize,
        total: usize,
    },
}

pub fn job_status(outcomes: &[ComboOutcome]) -> JobStatus {
    let failed = outcomes
        .iter()
        .filter(|o| matches!(o.status, ComboStatus::Failed { .. }))
        .count();
    if failed == 0 {
        JobStatus::Complete
    } else if failed as f64 > MAX_FAILED_SHARE * outcomes.len() as f64 {
        JobStatus::Failed {
            failed_combos: failed,
        }
    } else {
        JobStatus::Degraded {
            failed_combos: failed,
        }
    }
}
