//! Typed RPC helpers on `WorkerProcess` (one per worker method the engine uses).
use serde_json::json;

use super::build_ops::{is_fast_path, BuildOp};
use super::rpc_protocol::{lua_list, EvalResult, StatsSummary};
use super::worker_process::{WorkerError, WorkerProcess};

/// Cost budget of one `eval_ops` RPC (fast eval = 1, snapshot eval = 8): at most 64 fast or
/// 8 snapshot evals (~1 s) per call, far inside the 30 s per-call timeout even under load
/// (audit A14, review M5).
pub const EVAL_BATCH_COST: usize = 64;
const SNAPSHOT_COST: usize = 8;

/// Split candidates into RPC chunks by estimated cost.
pub fn eval_chunks(candidates: &[Vec<BuildOp>]) -> Vec<&[Vec<BuildOp>]> {
    let mut chunks = Vec::new();
    let (mut start, mut cost) = (0, 0);
    for (i, c) in candidates.iter().enumerate() {
        let k = if is_fast_path(c) { 1 } else { SNAPSHOT_COST };
        if cost + k > EVAL_BATCH_COST && i > start {
            chunks.push(&candidates[start..i]);
            (start, cost) = (i, 0);
        }
        cost += k;
    }
    if start < candidates.len() {
        chunks.push(&candidates[start..]);
    }
    chunks
}

impl WorkerProcess {
    /// Fresh build: class, ascendancy, character level.
    pub fn new_build(
        &mut self,
        class: &str,
        ascendancy: &str,
        level: u32,
    ) -> Result<StatsSummary, WorkerError> {
        self.call_typed(
            "new_build",
            json!({ "class": class, "ascendancy": ascendancy, "level": level }),
        )
    }

    /// Apply ops for real (transactional: on error the build is restored).
    pub fn commit_ops(&mut self, ops: &[BuildOp]) -> Result<StatsSummary, WorkerError> {
        self.call_typed("commit_ops", json!({ "ops": ops }))
    }

    /// Evaluate candidate op lists without changing the committed build (chunked RPCs).
    pub fn eval_ops(
        &mut self,
        candidates: &[Vec<BuildOp>],
    ) -> Result<Vec<EvalResult>, WorkerError> {
        let mut out = Vec::with_capacity(candidates.len());
        for chunk in eval_chunks(candidates) {
            let v = self.call("eval_ops", json!({ "candidates": chunk }))?;
            let part: Vec<EvalResult> =
                lua_list(v).map_err(|e: serde_json::Error| WorkerError::Protocol(e.to_string()))?;
            if part.len() != chunk.len() {
                return Err(WorkerError::Protocol(format!(
                    "eval_ops returned {} results for {} candidates",
                    part.len(),
                    chunk.len()
                )));
            }
            out.extend(part);
        }
        Ok(out)
    }

    pub fn calc(&mut self) -> Result<StatsSummary, WorkerError> {
        self.call_typed("calc", json!({}))
    }

    pub fn export_code(&mut self) -> Result<String, WorkerError> {
        self.call_typed("export_code", json!({}))
    }

    pub fn load_code(&mut self, code: &str) -> Result<StatsSummary, WorkerError> {
        self.call_typed("load_code", json!({ "code": code }))
    }
}
