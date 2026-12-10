//! `BuildSession` over a `WorkerPool` (audit A12, A14). A replay log of the committed build
//! (`session_replay_log`) lets a crashed, timed-out or recycled worker be replaced on the next
//! call: a fresh worker replays the log and must reproduce the committed stats. Every
//! `CHECK_EVERY` evals the worker is fingerprinted (forced recalc + empty fast eval vs the
//! committed stats) and its RSS checked; drift or bloat -> discard, next call replays.
use std::sync::Arc;

use serde::Deserialize;
use serde_json::json;

use super::build_session::{BuildSession, EngineError};
use super::session_replay_log::{ReplayLog, Start};
use super::worker_fingerprint::fingerprint_error;
pub use super::worker_fingerprint::fingerprint_matches;
use crate::pob_data::data_dump_types::{BuildInfo, DataDump};
use crate::pob_worker::build_ops::BuildOp;
use crate::pob_worker::pool_sizing::RECYCLE_RSS_MB;
use crate::pob_worker::rpc_protocol::{EvalResult, StatsSummary};
use crate::pob_worker::worker_pool::{PoolError, PooledWorker, WorkerPool};
use crate::pob_worker::worker_process::WorkerError;

/// Evals between fingerprint + memory checks.
pub const CHECK_EVERY: u32 = 50;

pub struct PooledBuildSession {
    pool: Arc<WorkerPool>,
    worker: Option<PooledWorker>,
    log: ReplayLog,
    evals_since_check: u32,
}

impl From<PoolError> for EngineError {
    fn from(e: PoolError) -> Self {
        match e {
            PoolError::Closed => EngineError::Cancelled,
            PoolError::StartupFailed(m) => EngineError::StartupFailed(m),
        }
    }
}

#[derive(Deserialize)]
struct FingerprintReply {
    full: StatsSummary,
    fast: StatsSummary,
}

impl PooledBuildSession {
    pub fn new(pool: Arc<WorkerPool>) -> Self {
        Self {
            pool,
            worker: None,
            log: ReplayLog::default(),
            evals_since_check: 0,
        }
    }

    /// Lease a worker and bring it to the committed build. A failed or diverging replay
    /// discards the worker and reports `WorkerDirty`, never a candidate error (review M1).
    fn worker(&mut self) -> Result<&mut PooledWorker, EngineError> {
        if self.worker.is_none() {
            let mut w = self.pool.acquire()?;
            let replayed = match self.log.replay(&mut w) {
                Ok(r) => r,
                Err(e) => {
                    w.discard();
                    return Err(fingerprint_error(&format!("replay failed: {e}")));
                }
            };
            if let (Some(base), Some(now)) = (&self.log.base, &replayed) {
                if !fingerprint_matches(base, now) {
                    w.discard();
                    return Err(fingerprint_error(
                        "replayed build differs from the committed one",
                    ));
                }
            }
            self.worker = Some(w);
        }
        Ok(self.worker.as_mut().expect("just set"))
    }

    /// Run `f` on the worker; a worker poisoned afterwards is dropped (the pool discards it).
    fn with_worker<T>(
        &mut self,
        f: impl FnOnce(&mut PooledWorker) -> Result<T, WorkerError>,
    ) -> Result<T, EngineError> {
        let result = f(self.worker()?);
        if self.worker.as_ref().is_some_and(|w| w.is_poisoned()) {
            self.worker = None;
        }
        Ok(result?)
    }

    fn discard_worker(&mut self) {
        if let Some(w) = self.worker.take() {
            w.discard();
        }
    }

    /// Fingerprint + RSS check; on drift or bloat the worker is discarded (next call replays).
    fn health_check(&mut self) -> Result<(), EngineError> {
        self.evals_since_check = 0;
        let Some(base) = self.log.base.clone() else {
            return Ok(());
        };
        // An RPC error here means the worker itself is suspect (review N3).
        let checked = self
            .with_worker(|w| w.call_typed::<FingerprintReply>("fingerprint", json!({})))
            .and_then(|fp| Ok((fp, self.with_worker(|w| w.call("memory", json!({})))?)));
        let (fp, mem) = match checked {
            Ok(v) => v,
            Err(e) => {
                self.discard_worker();
                return Err(fingerprint_error(&format!("health check failed: {e}")));
            }
        };
        let rss = mem["rss_mb"].as_f64();
        if rss.is_none() {
            log::warn!("pob worker memory reply without rss_mb: recycling by memory disabled");
        }
        let drift = !fingerprint_matches(&base, &fp.full) || !fingerprint_matches(&base, &fp.fast);
        let bloated = rss.unwrap_or(0.0) > RECYCLE_RSS_MB;
        if drift || bloated {
            log::warn!("recycling pob worker (drift: {drift}, rss {rss:?} MB)");
            self.discard_worker();
        }
        if drift {
            return Err(fingerprint_error(
                "worker state drifted from the committed build",
            ));
        }
        Ok(())
    }

    /// Start a new committed build. The log is cleared first, so a failed start leaves
    /// nothing stale to replay or compare against (review M2).
    fn start_with(
        &mut self,
        start: Start,
        f: impl FnOnce(&mut PooledWorker) -> Result<StatsSummary, WorkerError>,
    ) -> Result<StatsSummary, EngineError> {
        self.log.clear();
        self.evals_since_check = 0;
        let s = self.with_worker(f)?;
        self.log.started(start, &s);
        Ok(s)
    }

    /// Evals and commits need a started build: a replay could not reproduce one (review N4).
    fn require_build(&self) -> Result<(), EngineError> {
        match self.log.start {
            Some(_) => Ok(()),
            None => Err(EngineError::Plan("no build loaded".into())),
        }
    }

    /// Worker currently leased by this session (tests: crash injection).
    pub fn worker_pid(&self) -> Option<u32> {
        self.worker.as_ref().map(|w| w.pid())
    }
}

impl BuildSession for PooledBuildSession {
    fn new_build(
        &mut self,
        class: &str,
        ascendancy: &str,
        level: u32,
    ) -> Result<StatsSummary, EngineError> {
        let start = Start::New {
            class: class.into(),
            ascendancy: ascendancy.into(),
            level,
        };
        self.start_with(start, |w| w.new_build(class, ascendancy, level))
    }

    fn eval(&mut self, candidates: &[Vec<BuildOp>]) -> Result<Vec<EvalResult>, EngineError> {
        self.require_build()?;
        let out = self.with_worker(|w| w.eval_ops(candidates))?;
        self.evals_since_check += 1;
        if self.evals_since_check >= CHECK_EVERY {
            self.health_check()?;
        }
        Ok(out)
    }

    fn commit(&mut self, ops: &[BuildOp]) -> Result<StatsSummary, EngineError> {
        self.require_build()?;
        let s = self.with_worker(|w| w.commit_ops(ops))?;
        if self.log.committed(ops, &s) {
            // Best effort (review N2): the commit is applied and logged either way; on failure
            // the log just stays unfolded and is retried at the next commit.
            match self.with_worker(|w| w.export_code()) {
                Ok(code) => self.log.fold(code),
                Err(e) => log::warn!("replay checkpoint skipped: {e}"),
            }
        }
        Ok(s)
    }

    fn info(&mut self) -> Result<BuildInfo, EngineError> {
        self.with_worker(|w| w.call_typed("info", json!({})))
    }

    fn calc(&mut self) -> Result<StatsSummary, EngineError> {
        self.with_worker(|w| w.calc())
    }

    fn dump(&mut self) -> Result<DataDump, EngineError> {
        self.with_worker(|w| w.call_typed("dump_data", json!({})))
    }

    fn export_code(&mut self) -> Result<String, EngineError> {
        self.with_worker(|w| w.export_code())
    }

    /// Load a PoB code as the committed build (replayable).
    fn load_code(&mut self, code: &str) -> Result<StatsSummary, EngineError> {
        self.start_with(Start::Code(code.into()), |w| w.load_code(code))
    }
}
