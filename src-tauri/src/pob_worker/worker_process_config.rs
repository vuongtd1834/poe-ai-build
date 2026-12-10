//! Worker-process value types: errors, per-method timeouts, spawn config, ready-banner
//! expectations, and response unwrapping (id check first, audit A12).
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::Duration;

use serde_json::Value as Json;

use super::rpc_protocol::{ReadyInfo, RpcResponse};
use super::WORKER_FLAG;

/// Env vars a worker may inherit (temp dir + loader basics). Everything else is cleared (audit A15).
const ENV_ALLOW_LIST: [&str; 6] = ["PATH", "TMPDIR", "TMP", "TEMP", "SYSTEMROOT", "WINDIR"];

/// Fixed worker command line, cleared env plus the allow-list, piped stdio.
pub(super) fn worker_command(cfg: &WorkerSpawnConfig, scratch: &Path, generation: u64) -> Command {
    let mut cmd = Command::new(&cfg.exe);
    cmd.arg(WORKER_FLAG)
        .arg("--pob-root")
        .arg(&cfg.pob_root)
        .arg("--user-dir")
        .arg(scratch)
        .arg("--gen")
        .arg(generation.to_string())
        .arg("--parent-pid")
        .arg(std::process::id().to_string())
        .env_clear();
    for key in ENV_ALLOW_LIST {
        if let Some(v) = std::env::var_os(key) {
            cmd.env(key, v);
        }
    }
    cmd.stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    cmd
}

#[derive(Debug, thiserror::Error)]
pub enum WorkerError {
    #[error("worker spawn failed: {0}")]
    Spawn(std::io::Error),
    #[error("worker io failed: {0}")]
    Io(#[from] std::io::Error),
    #[error("worker protocol error: {0}")]
    Protocol(String),
    #[error("worker {code}: {message}")]
    Rpc { code: String, message: String },
    #[error("worker timed out in '{0}' and was killed")]
    Timeout(String),
}

/// Per-method deadlines (audit A14). Tests shrink them.
#[derive(Debug, Clone, Copy)]
pub struct WorkerTimeouts {
    pub startup: Duration,
    pub dump: Duration,
    pub call: Duration,
}

impl Default for WorkerTimeouts {
    fn default() -> Self {
        Self {
            startup: Duration::from_secs(120),
            dump: Duration::from_secs(600),
            call: Duration::from_secs(30),
        }
    }
}

#[derive(Debug, Clone)]
pub struct WorkerSpawnConfig {
    /// Executable to run with `--pob-worker` (normally `std::env::current_exe()`).
    pub exe: PathBuf,
    /// Pinned PoB-PoE2 source root (contains `src/`, `runtime/`).
    pub pob_root: PathBuf,
    /// Forward PoB's stderr log to the console (else it goes to the app log at debug level).
    pub show_log: bool,
}

/// What the ready banner must report (the pool spawns from a `JobEnv`).
#[derive(Debug, Clone, Default)]
pub struct SpawnExpectations {
    pub generation: u64,
    pub pob_version: Option<String>,
    pub timeouts: WorkerTimeouts,
}

pub(super) fn unwrap_response(expected_id: u64, resp: RpcResponse) -> Result<Json, WorkerError> {
    // Id first: a response (even an error) for another request means the stream is out of sync (A12).
    // Parse errors carry the request id when the worker could read it, else 0.
    let parse_error = resp.error.as_ref().is_some_and(|e| e.code == "parse") && resp.id == 0;
    if resp.id != expected_id && !parse_error {
        return Err(WorkerError::Protocol(format!(
            "response id {} != request id {expected_id}",
            resp.id
        )));
    }
    if let Some(e) = resp.error {
        return Err(WorkerError::Rpc {
            code: e.code,
            message: e.message,
        });
    }
    resp.result
        .ok_or_else(|| WorkerError::Protocol("response without result".into()))
}

pub(super) fn placeholder_ready() -> ReadyInfo {
    ReadyInfo {
        ready: false,
        pob_version: String::new(),
        tree_version: String::new(),
        startup_ms: 0.0,
        gen: 0,
    }
}
