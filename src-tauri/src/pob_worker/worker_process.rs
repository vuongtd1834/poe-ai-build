//! Parent side of one `--pob-worker` child: spawn, hermetic env, typed calls.
//!
//! Phase 1 scope: single synchronous worker, killed on drop. Timeouts, pools,
//! process-tree guards and respawn policy arrive in phase 3.

use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};

use serde::de::DeserializeOwned;
use serde::Serialize;
use serde_json::{json, Value as Json};

use super::build_ops::BuildOp;
use super::rpc_protocol::{EvalResult, ReadyInfo, RpcRequest, RpcResponse, StatsSummary};
use super::WORKER_FLAG;

/// Env vars a worker may inherit (temp dir + loader basics). Everything else is cleared (audit A15).
const ENV_ALLOW_LIST: [&str; 6] = ["PATH", "TMPDIR", "TMP", "TEMP", "SYSTEMROOT", "WINDIR"];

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
}

pub struct WorkerSpawnConfig {
    /// Executable to run with `--pob-worker` (normally `std::env::current_exe()`).
    pub exe: PathBuf,
    /// Pinned PoB-PoE2 source root (contains `src/`, `runtime/`).
    pub pob_root: PathBuf,
    /// Forward PoB's stderr log (noisy: ~14 benign tree warnings on startup).
    pub show_log: bool,
}

pub struct WorkerProcess {
    child: Child,
    stdin: ChildStdin,
    stdout: BufReader<ChildStdout>,
    next_id: u64,
    /// Set after any protocol error: the stream may be out of sync, every later call fails
    /// and the owner must respawn (audit A12, review H2).
    poisoned: bool,
    scratch: PathBuf,
    pub ready: ReadyInfo,
}

impl WorkerProcess {
    pub fn spawn(cfg: &WorkerSpawnConfig) -> Result<Self, WorkerError> {
        let scratch = super::worker_scratch_dir::create_worker_scratch_dir().map_err(WorkerError::Spawn)?;
        let mut cmd = Command::new(&cfg.exe);
        cmd.arg(WORKER_FLAG).arg("--pob-root").arg(&cfg.pob_root).arg("--user-dir").arg(&scratch).env_clear();
        for key in ENV_ALLOW_LIST {
            if let Some(v) = std::env::var_os(key) {
                cmd.env(key, v);
            }
        }
        cmd.stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(if cfg.show_log { Stdio::inherit() } else { Stdio::null() });
        let mut child = match cmd.spawn() {
            Ok(c) => c,
            Err(e) => {
                let _ = std::fs::remove_dir_all(&scratch);
                return Err(WorkerError::Spawn(e));
            }
        };
        let stdin = child.stdin.take().ok_or_else(|| WorkerError::Protocol("no stdin".into()))?;
        let stdout = BufReader::new(child.stdout.take().ok_or_else(|| WorkerError::Protocol("no stdout".into()))?);
        let mut w = Self { child, stdin, stdout, next_id: 1, poisoned: false, scratch, ready: placeholder_ready() };
        let banner = w.read_response()?;
        let ready = unwrap_response(0, banner)?;
        w.ready = serde_json::from_value(ready).map_err(|e| WorkerError::Protocol(format!("ready banner: {e}")))?;
        Ok(w)
    }

    /// Spawn the current executable as worker (works for the app and for examples/tests
    /// whose `main` checks [`WORKER_FLAG`] first).
    pub fn spawn_self(pob_root: &Path, show_log: bool) -> Result<Self, WorkerError> {
        let exe = std::env::current_exe().map_err(WorkerError::Spawn)?;
        Self::spawn(&WorkerSpawnConfig { exe, pob_root: pob_root.to_path_buf(), show_log })
    }

    pub fn is_poisoned(&self) -> bool {
        self.poisoned
    }

    /// Parent-owned scratch dir passed to the worker (deleted on drop, even after a kill).
    pub fn scratch_dir(&self) -> &Path {
        &self.scratch
    }

    pub fn call(&mut self, method: &str, params: Json) -> Result<Json, WorkerError> {
        if self.poisoned {
            return Err(WorkerError::Protocol("worker poisoned by an earlier protocol error; respawn".into()));
        }
        let result = self.call_inner(method, params);
        // Out-of-sync stream, broken pipe or a worker that says its build is dirty: never reuse.
        let fatal = match &result {
            Err(WorkerError::Rpc { code, .. }) => code == "worker_dirty",
            Err(_) => true,
            Ok(_) => false,
        };
        self.poisoned |= fatal;
        result
    }

    fn call_inner(&mut self, method: &str, params: Json) -> Result<Json, WorkerError> {
        let id = self.next_id;
        self.next_id += 1;
        let req = RpcRequest { id, method: method.into(), params };
        let line = serde_json::to_string(&req).map_err(|e| WorkerError::Protocol(e.to_string()))?;
        writeln!(self.stdin, "{line}")?;
        self.stdin.flush()?;
        let resp = self.read_response()?;
        unwrap_response(id, resp)
    }

    pub fn call_typed<T: DeserializeOwned>(&mut self, method: &str, params: impl Serialize) -> Result<T, WorkerError> {
        let params = serde_json::to_value(params).map_err(|e| WorkerError::Protocol(e.to_string()))?;
        let v = self.call(method, params)?;
        serde_json::from_value(v).map_err(|e| WorkerError::Protocol(format!("{method} result: {e}")))
    }

    /// Fresh build: class, ascendancy, character level.
    pub fn new_build(&mut self, class: &str, ascendancy: &str, level: u32) -> Result<StatsSummary, WorkerError> {
        self.call_typed("new_build", json!({ "class": class, "ascendancy": ascendancy, "level": level }))
    }

    /// Apply ops for real (transactional: on error the build is restored).
    pub fn commit_ops(&mut self, ops: &[BuildOp]) -> Result<StatsSummary, WorkerError> {
        self.call_typed("commit_ops", json!({ "ops": ops }))
    }

    /// Evaluate candidate op lists without changing the committed build.
    pub fn eval_ops(&mut self, candidates: &[Vec<BuildOp>]) -> Result<Vec<EvalResult>, WorkerError> {
        let v = self.call("eval_ops", json!({ "candidates": candidates }))?;
        crate::pob_worker::rpc_protocol::lua_list(v).map_err(|e: serde_json::Error| WorkerError::Protocol(e.to_string()))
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

    fn read_response(&mut self) -> Result<RpcResponse, WorkerError> {
        let mut line = String::new();
        if self.stdout.read_line(&mut line)? == 0 {
            let status = self.child.try_wait().ok().flatten();
            return Err(WorkerError::Protocol(format!("worker closed stdout (exit: {status:?})")));
        }
        serde_json::from_str(&line).map_err(|e| WorkerError::Protocol(format!("bad response line: {e}")))
    }
}

impl Drop for WorkerProcess {
    fn drop(&mut self) {
        // Graceful shutdown first, then kill; the scratch dir is ours to delete either way.
        let _ = writeln!(self.stdin, r#"{{"id":0,"method":"shutdown"}}"#);
        let _ = self.stdin.flush();
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(2);
        while !matches!(self.child.try_wait(), Ok(Some(_))) && std::time::Instant::now() < deadline {
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        let _ = self.child.kill(); // no-op error if it already exited
        let _ = self.child.wait();
        let _ = std::fs::remove_dir_all(&self.scratch);
    }
}

fn unwrap_response(expected_id: u64, resp: RpcResponse) -> Result<Json, WorkerError> {
    // Id first: a response (even an error) for another request means the stream is out of sync (A12).
    // Parse errors carry the request id when the worker could read it, else 0.
    let parse_error = resp.error.as_ref().is_some_and(|e| e.code == "parse") && resp.id == 0;
    if resp.id != expected_id && !parse_error {
        return Err(WorkerError::Protocol(format!("response id {} != request id {expected_id}", resp.id)));
    }
    if let Some(e) = resp.error {
        return Err(WorkerError::Rpc { code: e.code, message: e.message });
    }
    resp.result.ok_or_else(|| WorkerError::Protocol("response without result".into()))
}

fn placeholder_ready() -> ReadyInfo {
    ReadyInfo { ready: false, pob_version: String::new(), tree_version: String::new(), startup_ms: 0.0 }
}
