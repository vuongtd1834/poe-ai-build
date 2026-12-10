//! Run one job stage over the worker pool: one `PooledBuildSession` per pool slot, combos pulled
//! from a shared counter (a slow combo never blocks the others), panics isolated per combo,
//! and a job-level error (cancel, closed pool, workers that cannot start) stops the stage.

use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use super::build_session::EngineError;
use super::pooled_build_session::PooledBuildSession;
use crate::pob_worker::worker_pool::WorkerPool;

/// Run `f(session, item)` for every item on `pool.size()` threads; results keep item order.
pub fn run_parallel<I: Sync, T: Send>(
    pool: &Arc<WorkerPool>,
    items: &[I],
    cancel: &AtomicBool,
    f: impl Fn(&mut PooledBuildSession, &I) -> Result<T, EngineError> + Sync,
    on_done: impl Fn(usize) + Sync,
) -> Vec<Option<Result<T, EngineError>>> {
    let next = AtomicUsize::new(0);
    // A closed pool or a worker that cannot start ends the whole stage (review P5 lows).
    let abort = AtomicBool::new(false);
    let done = AtomicUsize::new(0);
    let out: Mutex<Vec<Option<Result<T, EngineError>>>> =
        Mutex::new((0..items.len()).map(|_| None).collect());
    let threads = pool.size().min(items.len()).max(1);
    std::thread::scope(|scope| {
        for _ in 0..threads {
            scope.spawn(|| {
                let mut session = PooledBuildSession::new(Arc::clone(pool));
                loop {
                    let i = next.fetch_add(1, Ordering::Relaxed);
                    if i >= items.len()
                        || cancel.load(Ordering::Relaxed)
                        || abort.load(Ordering::Relaxed)
                    {
                        break;
                    }
                    // A panic in one combo must not take the job down (review P5-M3): the
                    // combo fails and the session, whose worker state is unknown, is replaced.
                    let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                        f(&mut session, &items[i])
                    }));
                    let r = match r {
                        Ok(r) => r,
                        Err(_) => {
                            log::error!("combo {i} panicked; replacing its session");
                            session = PooledBuildSession::new(Arc::clone(pool));
                            Err(EngineError::Plan(
                                "internal error (panic) in this combo".into(),
                            ))
                        }
                    };
                    if r.as_ref().is_err_and(is_job_level) {
                        abort.store(true, Ordering::Relaxed);
                    }
                    out.lock().unwrap_or_else(|e| e.into_inner())[i] = Some(r);
                    on_done(done.fetch_add(1, Ordering::Relaxed) + 1);
                }
            });
        }
    });
    out.into_inner().unwrap_or_else(|e| e.into_inner())
}

/// Errors that are about the job, not one combo.
fn is_job_level(e: &EngineError) -> bool {
    matches!(e, EngineError::Cancelled | EngineError::StartupFailed(_))
}

/// Cancellation (flag or closed pool) or a pool that cannot start workers fails the job.
pub fn stage_error<T>(
    results: &[Option<Result<T, EngineError>>],
    cancel: &AtomicBool,
) -> Result<(), EngineError> {
    if cancel.load(Ordering::Relaxed) {
        return Err(EngineError::Cancelled);
    }
    match results
        .iter()
        .flatten()
        .find_map(|r| r.as_ref().err().filter(|e| is_job_level(e)))
    {
        Some(EngineError::StartupFailed(m)) => Err(EngineError::StartupFailed(m.clone())),
        Some(_) => Err(EngineError::Cancelled),
        None => Ok(()),
    }
}
