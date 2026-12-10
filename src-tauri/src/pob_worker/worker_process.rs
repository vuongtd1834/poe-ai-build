//! Parent side of one `--pob-worker` child: spawn (hermetic env, own process tree), ready-banner
//! checks (generation + PoB version, audit A7/A12), per-method timeouts (A14) and poisoning:
//! after any protocol error, timeout or `worker_dirty` the worker refuses further calls and the
//! owner (pool) respawns it. Typed call helpers live in `worker_process_typed_calls.rs`.

use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin};
use std::time::Duration;

use serde::de::DeserializeOwned;
use serde::Serialize;
use serde_json::Value as Json;

use super::process_tree_guard;
use super::rpc_protocol::{ReadyInfo, RpcRequest, RpcResponse};
use super::worker_child_io::{drain_stderr, LineError, LineReader};
use super::worker_process_config::{placeholder_ready, unwrap_response, worker_command};
pub use super::worker_process_config::{
    SpawnExpectations, WorkerError, WorkerSpawnConfig, WorkerTimeouts,
};

pub struct WorkerProcess {
    child: Child,
    stdin: ChildStdin,
    lines: LineReader,
    next_id: u64,
    poisoned: bool,
    /// Process tree killed and reaped: never signal its group again (review L1).
    reaped: bool,
    scratch: PathBuf,
    timeouts: WorkerTimeouts,
    pub ready: ReadyInfo,
}

impl WorkerProcess {
    pub fn spawn(cfg: &WorkerSpawnConfig) -> Result<Self, WorkerError> {
        Self::spawn_with(cfg, &SpawnExpectations::default())
    }

    pub fn spawn_with(
        cfg: &WorkerSpawnConfig,
        expect: &SpawnExpectations,
    ) -> Result<Self, WorkerError> {
        let scratch =
            super::worker_scratch_dir::create_worker_scratch_dir().map_err(WorkerError::Spawn)?;
        let mut cmd = worker_command(cfg, &scratch, expect.generation);
        process_tree_guard::configure(&mut cmd);
        let mut child = match cmd.spawn() {
            Ok(c) => c,
            Err(e) => {
                let _ = std::fs::remove_dir_all(&scratch);
                return Err(WorkerError::Spawn(e));
            }
        };
        let stdio = (child.stdin.take(), child.stdout.take(), child.stderr.take());
        let (Some(stdin), Some(stdout), Some(stderr)) = stdio else {
            process_tree_guard::kill_tree(&mut child);
            let _ = std::fs::remove_dir_all(&scratch);
            return Err(WorkerError::Protocol("child stdio missing".into()));
        };
        drain_stderr(stderr, cfg.show_log);
        let attached = process_tree_guard::attach(&child);
        let mut w = Self {
            child,
            stdin,
            lines: LineReader::spawn(stdout),
            next_id: 1,
            poisoned: false,
            reaped: false,
            scratch,
            timeouts: expect.timeouts,
            ready: placeholder_ready(),
        };
        if let Err(e) = attached {
            return Err(w.poison(WorkerError::Spawn(e)));
        }
        let banner = w.read_response("startup", expect.timeouts.startup)?;
        let ready = match unwrap_response(0, banner).and_then(|v| {
            serde_json::from_value::<ReadyInfo>(v)
                .map_err(|e| WorkerError::Protocol(format!("ready banner: {e}")))
        }) {
            Ok(r) => r,
            Err(e) => return Err(w.poison(e)),
        };
        if ready.gen != expect.generation {
            return Err(w.poison(WorkerError::Protocol(format!(
                "ready banner gen {} != {}",
                ready.gen, expect.generation
            ))));
        }
        if let Some(v) = expect
            .pob_version
            .as_deref()
            .filter(|v| *v != ready.pob_version)
        {
            return Err(w.poison(WorkerError::Protocol(format!(
                "worker runs PoB {} but the job pinned {v}",
                ready.pob_version
            ))));
        }
        w.ready = ready;
        Ok(w)
    }

    /// Spawn the current executable as worker (works for the app and for examples/tests
    /// whose `main` checks [`WORKER_FLAG`] first).
    pub fn spawn_self(pob_root: &Path, show_log: bool) -> Result<Self, WorkerError> {
        let exe = std::env::current_exe().map_err(WorkerError::Spawn)?;
        Self::spawn(&WorkerSpawnConfig {
            exe,
            pob_root: pob_root.to_path_buf(),
            show_log,
        })
    }

    pub fn is_poisoned(&self) -> bool {
        self.poisoned
    }

    /// Parent-owned scratch dir passed to the worker (deleted on drop, even after a kill).
    pub fn scratch_dir(&self) -> &Path {
        &self.scratch
    }

    pub fn pid(&self) -> u32 {
        self.child.id()
    }

    /// Mark unusable and kill the whole process tree now.
    fn poison(&mut self, e: WorkerError) -> WorkerError {
        self.poisoned = true;
        self.kill();
        e
    }

    fn kill(&mut self) {
        // Signalled once even if the leader already exited (graceful shutdown): its group must
        // still die to take grandchildren with it. POSIX does not reuse a process-group id while
        // any member lives, so this cannot hit a foreign group (review N6 considered).
        if !self.reaped {
            self.reaped = true;
            process_tree_guard::kill_tree(&mut self.child);
        }
    }

    pub fn call(&mut self, method: &str, params: Json) -> Result<Json, WorkerError> {
        if self.poisoned {
            return Err(WorkerError::Protocol(
                "worker poisoned by an earlier protocol error; respawn".into(),
            ));
        }
        // Out-of-sync stream, timeout, broken pipe or a worker that says its build is dirty:
        // never reuse. Ordinary RPC errors (invalid_op, lua) leave the worker usable.
        match self.call_inner(method, params) {
            Err(WorkerError::Rpc { code, message }) if code != "worker_dirty" => {
                Err(WorkerError::Rpc { code, message })
            }
            Err(e) => Err(self.poison(e)),
            Ok(v) => Ok(v),
        }
    }

    fn call_inner(&mut self, method: &str, params: Json) -> Result<Json, WorkerError> {
        let id = self.next_id;
        self.next_id += 1;
        let req = RpcRequest {
            id,
            method: method.into(),
            params,
        };
        let line = serde_json::to_string(&req).map_err(|e| WorkerError::Protocol(e.to_string()))?;
        writeln!(self.stdin, "{line}")?;
        self.stdin.flush()?;
        let timeout = if method == "dump_data" {
            self.timeouts.dump
        } else {
            self.timeouts.call
        };
        let resp = self.read_response(method, timeout)?;
        unwrap_response(id, resp)
    }

    pub fn call_typed<T: DeserializeOwned>(
        &mut self,
        method: &str,
        params: impl Serialize,
    ) -> Result<T, WorkerError> {
        let params =
            serde_json::to_value(params).map_err(|e| WorkerError::Protocol(e.to_string()))?;
        let v = self.call(method, params)?;
        serde_json::from_value(v)
            .map_err(|e| WorkerError::Protocol(format!("{method} result: {e}")))
    }

    fn read_response(
        &mut self,
        method: &str,
        timeout: Duration,
    ) -> Result<RpcResponse, WorkerError> {
        let line = match self.lines.next(timeout) {
            Ok(l) => l,
            Err(LineError::Timeout) => return Err(self.poison(WorkerError::Timeout(method.into()))),
            Err(LineError::Io(e)) => return Err(self.poison(WorkerError::Io(e))),
            Err(LineError::Closed) => {
                let status = self.child.try_wait().ok().flatten();
                return Err(self.poison(WorkerError::Protocol(format!(
                    "worker closed stdout (exit: {status:?})"
                ))));
            }
        };
        serde_json::from_str(&line)
            .map_err(|e| WorkerError::Protocol(format!("bad response line: {e}")))
    }
}

impl Drop for WorkerProcess {
    fn drop(&mut self) {
        // Graceful shutdown first, then kill the tree; the scratch dir is ours to delete either way.
        if !self.poisoned {
            let _ = writeln!(self.stdin, r#"{{"id":0,"method":"shutdown"}}"#);
            let _ = self.stdin.flush();
            let deadline = std::time::Instant::now() + Duration::from_secs(2);
            while !matches!(self.child.try_wait(), Ok(Some(_)))
                && std::time::Instant::now() < deadline
            {
                std::thread::sleep(Duration::from_millis(20));
            }
        }
        self.kill();
        let _ = std::fs::remove_dir_all(&self.scratch);
    }
}
