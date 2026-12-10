//! Replay log of a session's committed build: how it started (new build or PoB code) and every
//! committed op list since. A fresh worker replays it to reach the same state. Every
//! `CHECKPOINT_EVERY` commits the log is folded into an exported PoB code (review M7), so a
//! respawn costs at most a load plus that many commits.

use crate::pob_worker::build_ops::BuildOp;
use crate::pob_worker::rpc_protocol::StatsSummary;
use crate::pob_worker::worker_process::{WorkerError, WorkerProcess};

pub const CHECKPOINT_EVERY: usize = 25;

#[derive(Debug, Clone)]
pub enum Start {
    New {
        class: String,
        ascendancy: String,
        level: u32,
    },
    Code(String),
}

#[derive(Debug, Default)]
pub struct ReplayLog {
    pub start: Option<Start>,
    pub commits: Vec<Vec<BuildOp>>,
    /// Stats of the committed build (after the last start or commit).
    pub base: Option<StatsSummary>,
}

impl ReplayLog {
    /// Forget everything (before a new start, so a failed start leaves nothing to replay).
    pub fn clear(&mut self) {
        *self = Self::default();
    }

    pub fn started(&mut self, start: Start, stats: &StatsSummary) {
        *self = Self {
            start: Some(start),
            commits: Vec::new(),
            base: Some(stats.clone()),
        };
    }

    /// Record a commit; returns true when the caller should checkpoint (export + `fold`).
    pub fn committed(&mut self, ops: &[BuildOp], stats: &StatsSummary) -> bool {
        self.commits.push(ops.to_vec());
        self.base = Some(stats.clone());
        self.commits.len() >= CHECKPOINT_EVERY
    }

    /// Replace start + commits with the exported code of the same committed build.
    pub fn fold(&mut self, code: String) {
        self.start = Some(Start::Code(code));
        self.commits.clear();
    }

    /// Bring `w` to the committed build; returns the stats the worker computed.
    pub fn replay(&self, w: &mut WorkerProcess) -> Result<Option<StatsSummary>, WorkerError> {
        let Some(start) = &self.start else {
            return Ok(None);
        };
        let mut last = match start {
            Start::New {
                class,
                ascendancy,
                level,
            } => w.new_build(class, ascendancy, *level)?,
            Start::Code(code) => w.load_code(code)?,
        };
        for ops in &self.commits {
            last = w.commit_ops(ops)?;
        }
        Ok(Some(last))
    }
}
