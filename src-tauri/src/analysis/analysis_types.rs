//! Request, result and progress types of one analysis (one class, one profile).

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::league::data_diff::DataDiff;
use crate::llm::llm_backend_trait::{AllowedModel, LlmEvent};
use crate::optimizer::build_job_types::{JobEvent, JobResult};
use crate::optimizer::greedy_optimizer::Limits;

/// Combos the job analyzes (shortlist size) and candidates offered to the shortlist step.
pub const DEFAULT_COMBO_COUNT: usize = 24;
pub const CANDIDATE_COUNT: usize = 60;

#[derive(Debug, Clone)]
pub struct AnalysisRequest {
    pub league: String,
    pub class: String,
    pub profile: String,
    /// Use Claude for the shortlist (and explanations); off = heuristic only.
    pub use_llm: bool,
    pub explain: bool,
    pub model: AllowedModel,
    pub combo_count: usize,
    pub limits: Limits,
}

impl AnalysisRequest {
    pub fn new(league: &str, class: &str, profile: &str) -> Self {
        Self {
            league: league.into(),
            class: class.into(),
            profile: profile.into(),
            use_llm: false,
            explain: false,
            model: AllowedModel::default(),
            combo_count: DEFAULT_COMBO_COUNT,
            limits: Limits::default(),
        }
    }
}

/// Where the analyzed combos came from (stored with the result, audit A14).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "source", rename_all = "snake_case")]
pub enum ShortlistSource {
    Llm {
        model: String,
    },
    /// Heuristic, with the LLM failure code when the LLM was requested but failed.
    Heuristic {
        llm_failure: Option<String>,
    },
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AnalysisResult {
    pub key: String,
    pub league: String,
    pub class: String,
    pub profile: String,
    pub pob_version: String,
    pub engine_version: String,
    pub shortlist_source: ShortlistSource,
    pub diff: Option<DataDiff>,
    pub job: JobResult,
    /// combo id -> cleaned model explanation (optional; stored apart from the numbers).
    pub explanations: BTreeMap<String, String>,
    pub explain_failure: Option<String>,
    pub created_at_ms: u64,
}

#[derive(Debug, Clone, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum AnalysisEvent {
    Stage { stage: &'static str },
    Job(JobEvent),
    Llm(LlmEvent),
}
