//! Worker pool (audit A1, A7, A12, A14): up to `size` workers of one `JobEnv`, handed out as
//! `PooledWorker` guards. Spawns are numbered (generation) and checked against the ready banner;
//! failed spawns back off and feed the circuit breaker, which fails the job with
//! `startup_failed` once open. Poisoned workers are never returned to the idle list.
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use super::circuit_breaker::CircuitBreaker;
use super::job_env::JobEnv;
pub use super::worker_pool_lease::PooledWorker;
use super::worker_process::{
    SpawnExpectations, WorkerError, WorkerProcess, WorkerSpawnConfig, WorkerTimeouts,
};

#[derive(Debug, thiserror::Error)]
pub enum PoolError {
    #[error("PoB worker failed to start repeatedly: {0}")]
    StartupFailed(String),
    #[error("worker pool is shut down")]
    Closed,
}

#[derive(Debug, Clone)]
pub struct PoolConfig {
    pub size: usize,
    pub timeouts: WorkerTimeouts,
    pub breaker_failures: usize,
    pub breaker_window: Duration,
}

impl PoolConfig {
    /// Size from this machine's cores and free RAM (`pool_sizing`), default timeouts.
    pub fn for_this_machine() -> Self {
        Self {
            size: super::pool_sizing::current_pool_size(),
            ..Self::with_size(1)
        }
    }

    pub fn with_size(size: usize) -> Self {
        Self {
            size: size.max(1),
            timeouts: WorkerTimeouts::default(),
            breaker_failures: 3,
            breaker_window: Duration::from_secs(300),
        }
    }
}

struct PoolInner {
    idle: Vec<WorkerProcess>,
    live: usize,
    next_gen: u64,
    breaker: CircuitBreaker,
    last_error: String,
    closed: bool,
}

pub struct WorkerPool {
    env: JobEnv,
    cfg: PoolConfig,
    inner: Mutex<PoolInner>,
    freed: Condvar,
}

impl WorkerPool {
    pub fn new(env: JobEnv, cfg: PoolConfig) -> Arc<Self> {
        let breaker = CircuitBreaker::new(cfg.breaker_failures, cfg.breaker_window);
        let inner = PoolInner {
            idle: Vec::new(),
            live: 0,
            next_gen: 1,
            breaker,
            last_error: String::new(),
            closed: false,
        };
        Arc::new(Self {
            env,
            cfg,
            inner: Mutex::new(inner),
            freed: Condvar::new(),
        })
    }

    pub fn env(&self) -> &JobEnv {
        &self.env
    }

    pub fn size(&self) -> usize {
        self.cfg.size
    }

    /// Workers alive right now (idle + leased).
    pub fn live(&self) -> usize {
        self.lock().live
    }

    fn lock(&self) -> MutexGuard<'_, PoolInner> {
        self.inner.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// An idle worker, or a fresh one while below `size`; blocks while all are leased.
    pub fn acquire(self: &Arc<Self>) -> Result<PooledWorker, PoolError> {
        loop {
            let (gen, backoff) = {
                let mut g = self.lock();
                loop {
                    if g.closed {
                        return Err(PoolError::Closed);
                    }
                    if g.breaker.is_open(Instant::now()) {
                        // Wake the other waiters: they must fail too, not sleep (review H1).
                        self.freed.notify_all();
                        return Err(PoolError::StartupFailed(g.last_error.clone()));
                    }
                    if let Some(w) = g.idle.pop() {
                        return Ok(PooledWorker::new(Arc::clone(self), w));
                    }
                    if g.live < self.cfg.size {
                        break;
                    }
                    g = self.freed.wait(g).unwrap_or_else(|e| e.into_inner());
                }
                g.live += 1;
                g.next_gen += 1;
                (g.next_gen - 1, g.breaker.backoff())
            };
            std::thread::sleep(backoff);
            match self.spawn(gen) {
                Ok(w) => {
                    if self.lock().closed {
                        // Shut down while this worker was starting (review L5).
                        self.release(w, true);
                        return Err(PoolError::Closed);
                    }
                    return Ok(PooledWorker::new(Arc::clone(self), w));
                }
                Err(e) => {
                    log::warn!("pob worker gen {gen} failed to start: {e}");
                    let mut g = self.lock();
                    g.live -= 1;
                    g.last_error = e.to_string();
                    let open = g.breaker.record_failure(Instant::now());
                    self.freed.notify_all();
                    if open {
                        return Err(PoolError::StartupFailed(g.last_error.clone()));
                    }
                }
            }
        }
    }

    fn spawn(&self, generation: u64) -> Result<WorkerProcess, WorkerError> {
        let cfg = WorkerSpawnConfig {
            exe: self.env.worker_exe.clone(),
            pob_root: self.env.pob_root().to_path_buf(),
            show_log: self.env.show_log,
        };
        let expect = SpawnExpectations {
            generation,
            pob_version: self.env.pob_version().map(str::to_string),
            timeouts: self.cfg.timeouts,
        };
        WorkerProcess::spawn_with(&cfg, &expect)
    }

    /// Return a worker. Poisoned ones (crash, timeout, protocol error, dirty build) count as
    /// breaker failures, so a crash loop ends in `startup_failed` (audit A14, review M4);
    /// `discard` (memory recycle, drift) does not.
    pub(super) fn release(&self, w: WorkerProcess, discard: bool) {
        let mut g = self.lock();
        if w.is_poisoned() {
            g.last_error = "PoB worker crashed or hung".into();
            g.breaker.record_failure(Instant::now());
        }
        if discard || w.is_poisoned() || g.closed {
            g.live -= 1;
            drop(g);
            drop(w); // kills the process tree outside the lock
        } else {
            g.idle.push(w);
        }
        self.freed.notify_all();
    }

    /// Stop handing out workers and kill the idle ones; leased ones die when released.
    pub fn shutdown(&self) {
        let idle = {
            let mut g = self.lock();
            g.closed = true;
            g.live -= g.idle.len();
            std::mem::take(&mut g.idle)
        };
        // Graceful shutdown waits up to 2 s per worker: stop them in parallel.
        std::thread::scope(|s| {
            for w in idle {
                s.spawn(move || drop(w));
            }
        });
        self.freed.notify_all();
    }
}

impl Drop for WorkerPool {
    fn drop(&mut self) {
        self.shutdown();
    }
}
