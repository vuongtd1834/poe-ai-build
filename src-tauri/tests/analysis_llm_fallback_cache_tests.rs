//! Orchestrator cache with LLM fallback. A run whose LLM session failed falls back to the
//! heuristic shortlist; that degraded-LLM result must not be served from cache later.
//! Needs PoB source (skips without it). Bug repro is `#[ignore]`d.

mod common;

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::Arc;

use pob_ai::analysis::analysis_cache::AnalysisCache;
use pob_ai::analysis::analysis_orchestrator::{run_analysis, AnalysisInputs};
use pob_ai::analysis::analysis_types::{AnalysisRequest, ShortlistSource};
use pob_ai::llm::llm_backend_trait::{
    BackendStatus, LlmBackend, LlmEvent, LlmFailure, SessionOutcome, SessionRequest,
};
use pob_ai::optimizer::build_session::BuildSession;
use pob_ai::optimizer::greedy_optimizer::Limits;
use pob_ai::pob_data::data_dump_types::DataDump;
use pob_ai::pob_worker::job_env::JobEnv;
use pob_ai::pob_worker::worker_pool::{PoolConfig, WorkerPool};

/// Counts sessions and always fails with one code.
struct FailingBackend {
    failure: LlmFailure,
    sessions: AtomicUsize,
}

impl LlmBackend for FailingBackend {
    fn id(&self) -> &'static str {
        "failing"
    }
    fn preflight(&self) -> BackendStatus {
        BackendStatus {
            installed: true,
            version: None,
            path: None,
            problem: None,
        }
    }
    fn run_session(
        &self,
        _req: &SessionRequest,
        _events: &dyn Fn(LlmEvent),
        _cancel: &Arc<AtomicBool>,
    ) -> SessionOutcome {
        self.sessions.fetch_add(1, Ordering::SeqCst);
        SessionOutcome::Failed {
            failure: self.failure,
            detail: "fake".into(),
        }
    }
}

fn dump_and_pool() -> Option<(DataDump, Arc<WorkerPool>, tempfile::TempDir)> {
    let root = common::pob_root()?;
    let mut w = common::spawn_worker()?;
    w.new_build("Witch", "", 90).unwrap();
    let dump = w.dump().unwrap();
    drop(w);
    let exe = PathBuf::from(env!("CARGO_BIN_EXE_pob-ai"));
    let pool = WorkerPool::new(
        JobEnv::for_source_dir(root, exe, false),
        PoolConfig::with_size(2),
    );
    Some((dump, pool, tempfile::tempdir().unwrap()))
}

#[test]
fn llm_fallback_result_is_not_served_from_cache() {
    let Some((dump, pool, data)) = dump_and_pool() else {
        eprintln!("SKIP: no PoB source");
        return;
    };
    let cache = AnalysisCache::new(data.path());
    let mut req = AnalysisRequest::new("League", "Witch", "bossing");
    req.use_llm = true;
    req.explain = false;
    req.combo_count = 2;
    req.limits = Limits {
        max_evals: 30,
        max_snapshot_evals: 8,
        max_iters: 4,
        ..Limits::default()
    };
    let run = |backend: &FailingBackend| {
        let inputs = AnalysisInputs {
            pool: &pool,
            dump: &dump,
            baseline: None,
            pob_version: "test",
            patch_notes: None,
            patch_notes_hash: "none".into(),
            price_snapshot: "none".into(),
            backend: Some(backend),
            cache: &cache,
        };
        run_analysis(&inputs, &req, &Arc::new(AtomicBool::new(false)), &|_| {}).unwrap()
    };

    // First run: LLM is rate limited, the job falls back to the heuristic.
    let limited = FailingBackend {
        failure: LlmFailure::UsageLimited,
        sessions: AtomicUsize::new(0),
    };
    let first = run(&limited);
    assert_eq!(
        first.shortlist_source,
        ShortlistSource::Heuristic {
            llm_failure: Some("usage_limited".into())
        }
    );

    // Second run, same request: the limit has reset, so the LLM must be asked again.
    let recovered = FailingBackend {
        failure: LlmFailure::Failed,
        sessions: AtomicUsize::new(0),
    };
    let second = run(&recovered);
    assert_eq!(
        recovered.sessions.load(Ordering::SeqCst),
        1,
        "degraded result must not be a cache hit"
    );
    assert_eq!(
        second.shortlist_source,
        ShortlistSource::Heuristic {
            llm_failure: Some("failed".into())
        },
        "fresh LLM attempt, not the stale usage-limit result"
    );
}
