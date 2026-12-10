//! One analysis, end to end (phase 7):
//! cache lookup -> league diff -> shortlist (LLM or heuristic; checkpointed) -> job (skeleton,
//! halving, optimize, derive tiers, rank) -> optional explanations -> cache (complete jobs only).
//! The caller owns the job environment: a leased PoB version, its worker pool and data dump,
//! so every stage sees the same PoB version (audit A7).

use std::collections::BTreeMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use super::analysis_cache::{cache_key, AnalysisCache, Checkpoint, KeyInputs};
use super::analysis_llm_stages::{choose_combos, explain, LlmDeps};
use super::analysis_types::{AnalysisEvent, AnalysisRequest, AnalysisResult, ShortlistSource};
use crate::build_engine::engine_version;
use crate::build_engine::scoring_profiles::ScoringProfile;
use crate::league::data_diff::diff;
use crate::league::diff_summary::summary_text;
use crate::llm::llm_backend_trait::LlmBackend;
use crate::optimizer::build_job_runner::run_job;
use crate::optimizer::build_job_types::{JobRequest, JobStatus};
use crate::optimizer::build_session::EngineError;
use crate::pob_data::data_dump_types::DataDump;
use crate::pob_worker::worker_pool::WorkerPool;
use crate::AppError;

pub struct AnalysisInputs<'a> {
    pub pool: &'a Arc<WorkerPool>,
    pub dump: &'a DataDump,
    /// Baseline dump of the league (None: no diff, e.g. no baseline installed).
    pub baseline: Option<&'a DataDump>,
    pub pob_version: &'a str,
    pub patch_notes: Option<String>,
    pub patch_notes_hash: String,
    pub price_snapshot: String,
    pub backend: Option<&'a dyn LlmBackend>,
    pub cache: &'a AnalysisCache,
}

fn engine_err(e: EngineError) -> AppError {
    match e {
        EngineError::Cancelled => AppError::Cancelled,
        other => AppError::pob(other.to_string()),
    }
}

fn now_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as u64)
}

pub fn run_analysis(
    inp: &AnalysisInputs,
    req: &AnalysisRequest,
    cancel: &Arc<AtomicBool>,
    events: &(dyn Fn(AnalysisEvent) + Sync),
) -> Result<AnalysisResult, AppError> {
    let profile = ScoringProfile::by_name(&req.profile)
        .ok_or_else(|| AppError::pob(format!("unknown profile '{}'", req.profile)))?;
    let engine = engine_version();
    let key = cache_key(&KeyInputs {
        req,
        pob_version: inp.pob_version,
        engine_version: &engine,
        price_snapshot: &inp.price_snapshot,
        patch_notes_hash: &inp.patch_notes_hash,
    });
    if let Some(hit) = inp.cache.load(&key) {
        return Ok(hit);
    }
    let check_cancel = || {
        if cancel.load(Ordering::SeqCst) {
            Err(AppError::Cancelled)
        } else {
            Ok(())
        }
    };

    events(AnalysisEvent::Stage {
        stage: "league_diff",
    });
    let data_diff = inp.baseline.map(|b| diff(b, inp.dump));
    let summary = data_diff.as_ref().map_or_else(
        || "No baseline data for this league.".to_string(),
        summary_text,
    );

    events(AnalysisEvent::Stage { stage: "shortlist" });
    let deps = LlmDeps {
        backend: inp.backend,
        events,
        cancel,
    };
    let (combos, source) = match inp.cache.load_checkpoint(&key) {
        Some(cp) => (cp.combos, cp.source),
        None => {
            let picked = choose_combos(inp.dump, req, &summary, inp.patch_notes.as_deref(), &deps);
            check_cancel()?;
            let cp = Checkpoint {
                key: key.clone(),
                combos: picked.0.clone(),
                source: picked.1.clone(),
            };
            // A fallback shortlist is not checkpointed: a resume should retry the LLM.
            let fell_back = matches!(
                cp.source,
                ShortlistSource::Heuristic {
                    llm_failure: Some(_)
                }
            );
            if !fell_back {
                if let Err(e) = inp.cache.save_checkpoint(&cp) {
                    log::warn!("checkpoint not saved: {e}");
                }
            }
            picked
        }
    };
    if combos.is_empty() {
        return Err(AppError::pob(format!(
            "no buildable combos for {}",
            req.class
        )));
    }

    events(AnalysisEvent::Stage { stage: "build" });
    let job_req = JobRequest {
        combos,
        profile,
        limits: req.limits.clone(),
    };
    let job = run_job(inp.pool, inp.dump, &job_req, cancel, &|e| {
        events(AnalysisEvent::Job(e))
    })
    .map_err(engine_err)?;

    let (mut explanations, mut explain_failure) = (BTreeMap::new(), None);
    if req.use_llm && req.explain && !matches!(job.status, JobStatus::Failed { .. }) {
        check_cancel()?;
        events(AnalysisEvent::Stage { stage: "explain" });
        match explain(req, &job.combos, &deps) {
            Ok(map) => explanations = map,
            Err(code) => explain_failure = Some(code),
        }
    }
    check_cancel()?;

    let result = AnalysisResult {
        key,
        league: req.league.clone(),
        class: req.class.clone(),
        profile: req.profile.clone(),
        pob_version: inp.pob_version.into(),
        engine_version: engine,
        shortlist_source: source,
        diff: data_diff,
        job,
        explanations,
        explain_failure,
        created_at_ms: now_ms(),
    };
    if let Err(e) = inp.cache.store(&result) {
        log::warn!("analysis not cached: {e}");
    }
    events(AnalysisEvent::Stage { stage: "done" });
    Ok(result)
}
