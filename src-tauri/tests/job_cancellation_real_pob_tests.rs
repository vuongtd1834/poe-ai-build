//! Phase 5 real-PoB: cancelling a job mid-stage returns `Cancelled` promptly (no partial
//! result), and the same pool runs a follow-up job cleanly (sessions are returned in a usable
//! state, no combo fails from leftover state). Skips without PoB source.

mod common;

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use pob_ai::build_engine::enumerate_combos::enumerate_combos;
use pob_ai::build_engine::scoring_profiles::ScoringProfile;
use pob_ai::optimizer::build_job_runner::run_job;
use pob_ai::optimizer::build_job_types::{ComboStatus, JobEvent, JobRequest, JobStatus};
use pob_ai::optimizer::build_session::{BuildSession, EngineError};
use pob_ai::optimizer::greedy_optimizer::Limits;
use pob_ai::pob_worker::job_env::JobEnv;
use pob_ai::pob_worker::worker_pool::{PoolConfig, WorkerPool};

/// Upper bound for the time between the cancel request and `run_job` returning. In-flight
/// skeleton builds have no cancel check, so this is looser than one greedy iteration.
const PROMPT_RETURN: Duration = Duration::from_secs(30);

fn pool_and_dump() -> Option<(Arc<WorkerPool>, pob_ai::pob_data::data_dump_types::DataDump)> {
    let root = common::pob_root()?;
    let mut w = common::spawn_worker()?;
    w.new_build("Sorceress", "", 90).unwrap();
    let dump = w.dump().unwrap();
    drop(w);
    let exe = PathBuf::from(env!("CARGO_BIN_EXE_pob-ai"));
    let pool = WorkerPool::new(
        JobEnv::for_source_dir(root, exe, false),
        PoolConfig::with_size(3),
    );
    Some((pool, dump))
}

#[test]
fn cancel_during_skeleton_stage_returns_cancelled_promptly_and_pool_recovers() {
    cancel_at_progress("skeleton", 2);
}

#[test]
fn cancel_during_optimize_stage_returns_cancelled_promptly_and_pool_recovers() {
    // One optimized survivor done; the others are mid greedy loop and must see the flag at
    // their next iteration.
    cancel_at_progress("optimize", 1);
}

/// Cancel the job once `stage` reports `done`, then check the error, the latency and that the
/// pool still runs a clean job.
fn cancel_at_progress(stage: &'static str, done: usize) {
    let Some((pool, dump)) = pool_and_dump() else {
        eprintln!("SKIP: no PoB source");
        return;
    };
    // Full-size limits: an uncancelled job would run for minutes.
    let req = JobRequest {
        combos: enumerate_combos(&dump, "Sorceress", 8),
        profile: ScoringProfile::by_name("bossing").unwrap(),
        limits: Limits::default(),
    };
    let cancel = AtomicBool::new(false);
    let requested_at: Mutex<Option<Instant>> = Mutex::new(None);
    let sink = |e: JobEvent| {
        if let JobEvent::Progress {
            stage: s, done: d, ..
        } = e
        {
            if s != stage || d != done {
                return;
            }
            *requested_at.lock().unwrap() = Some(Instant::now());
            cancel.store(true, Ordering::Relaxed);
        }
    };
    let result = run_job(&pool, &dump, &req, &cancel, &sink);

    let returned = Instant::now();
    let requested = requested_at
        .lock()
        .unwrap()
        .unwrap_or_else(|| panic!("{stage} progress never reached {done}"));
    // A partial JobResult must never leak out of a cancelled run.
    assert!(
        matches!(result, Err(EngineError::Cancelled)),
        "expected Cancelled, got {:?}",
        result
            .as_ref()
            .map(|r| &r.status)
            .map_err(|e| e.to_string())
    );
    let latency = returned.duration_since(requested);
    eprintln!(
        "{stage}@{done} cancel latency: {:.2} s",
        latency.as_secs_f64()
    );
    assert!(latency < PROMPT_RETURN, "cancel took {latency:?}");

    // Follow-up job on the same pool: sessions must be reusable, no combo may fail.
    let small = JobRequest {
        combos: enumerate_combos(&dump, "Sorceress", 3),
        profile: ScoringProfile::by_name("bossing").unwrap(),
        limits: Limits {
            max_evals: 30,
            max_snapshot_evals: 5,
            max_iters: 3,
            ..Limits::default()
        },
    };
    let never = AtomicBool::new(false);
    let ok = run_job(&pool, &dump, &small, &never, &|_: JobEvent| {})
        .expect("follow-up job after cancel");
    assert!(
        !matches!(ok.status, JobStatus::Failed { .. }),
        "{:?}",
        ok.status
    );
    assert!(
        ok.combos
            .iter()
            .all(|c| !matches!(c.status, ComboStatus::Failed { .. })),
        "{:?}",
        ok.combos.iter().map(|c| &c.status).collect::<Vec<_>>()
    );
    pool.shutdown();
}
