//! What the engine and optimizer need from a worker. `WorkerProcess` implements it;
//! tests use fakes; the phase-3 pool implements it per leased worker.

use serde_json::json;

use crate::pob_data::data_dump_types::{BuildInfo, DataDump};
use crate::pob_worker::build_ops::BuildOp;
use crate::pob_worker::rpc_protocol::{EvalResult, StatsSummary};
use crate::pob_worker::worker_process::{WorkerError, WorkerProcess};

#[derive(Debug, thiserror::Error)]
pub enum EngineError {
    #[error(transparent)]
    Worker(#[from] WorkerError),
    #[error("plan error: {0}")]
    Plan(String),
    #[error("cancelled")]
    Cancelled,
    /// Workers keep failing to start or keep crashing (circuit breaker open).
    #[error("PoB worker failed repeatedly: {0}")]
    StartupFailed(String),
    /// The worker's state no longer matches the committed build (replay or fingerprint).
    #[error("PoB worker state is invalid: {0}")]
    WorkerDirty(String),
}

pub trait BuildSession {
    fn new_build(
        &mut self,
        class: &str,
        ascendancy: &str,
        level: u32,
    ) -> Result<StatsSummary, EngineError>;
    /// Evaluate candidate op lists without changing the committed build.
    fn eval(&mut self, candidates: &[Vec<BuildOp>]) -> Result<Vec<EvalResult>, EngineError>;
    /// Apply ops for real (transactional).
    fn commit(&mut self, ops: &[BuildOp]) -> Result<StatsSummary, EngineError>;
    fn info(&mut self) -> Result<BuildInfo, EngineError>;
    fn calc(&mut self) -> Result<StatsSummary, EngineError>;
    fn dump(&mut self) -> Result<DataDump, EngineError>;
    fn export_code(&mut self) -> Result<String, EngineError>;
    /// Replace the committed build with a PoB code (tier derivation restarts from endgame).
    fn load_code(&mut self, _code: &str) -> Result<StatsSummary, EngineError> {
        Err(EngineError::Plan(
            "this session cannot load PoB codes".into(),
        ))
    }
}

impl BuildSession for WorkerProcess {
    fn new_build(
        &mut self,
        class: &str,
        ascendancy: &str,
        level: u32,
    ) -> Result<StatsSummary, EngineError> {
        Ok(WorkerProcess::new_build(self, class, ascendancy, level)?)
    }
    fn eval(&mut self, candidates: &[Vec<BuildOp>]) -> Result<Vec<EvalResult>, EngineError> {
        Ok(self.eval_ops(candidates)?)
    }
    fn commit(&mut self, ops: &[BuildOp]) -> Result<StatsSummary, EngineError> {
        Ok(self.commit_ops(ops)?)
    }
    fn info(&mut self) -> Result<BuildInfo, EngineError> {
        Ok(self.call_typed("info", json!({}))?)
    }
    fn calc(&mut self) -> Result<StatsSummary, EngineError> {
        Ok(WorkerProcess::calc(self)?)
    }
    fn dump(&mut self) -> Result<DataDump, EngineError> {
        Ok(self.call_typed("dump_data", json!({}))?)
    }
    fn export_code(&mut self) -> Result<String, EngineError> {
        Ok(WorkerProcess::export_code(self)?)
    }
    fn load_code(&mut self, code: &str) -> Result<StatsSummary, EngineError> {
        Ok(WorkerProcess::load_code(self, code)?)
    }
}
