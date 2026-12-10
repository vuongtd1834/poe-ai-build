//! `PooledWorker`: a worker leased from a `WorkerPool`, returned on drop (or discarded when
//! poisoned or explicitly recycled).
use std::ops::{Deref, DerefMut};
use std::sync::Arc;

use super::worker_pool::WorkerPool;
use super::worker_process::WorkerProcess;

/// A leased worker; returned to the pool on drop (or discarded if poisoned / recycled).
pub struct PooledWorker {
    pool: Arc<WorkerPool>,
    worker: Option<WorkerProcess>,
}

impl PooledWorker {
    pub(super) fn new(pool: Arc<WorkerPool>, worker: WorkerProcess) -> Self {
        Self {
            pool,
            worker: Some(worker),
        }
    }

    /// Drop this worker instead of returning it (memory recycle, fingerprint mismatch).
    pub fn discard(mut self) {
        if let Some(w) = self.worker.take() {
            self.pool.release(w, true);
        }
    }
}

impl Deref for PooledWorker {
    type Target = WorkerProcess;
    fn deref(&self) -> &WorkerProcess {
        self.worker.as_ref().expect("worker present until drop")
    }
}

impl DerefMut for PooledWorker {
    fn deref_mut(&mut self) -> &mut WorkerProcess {
        self.worker.as_mut().expect("worker present until drop")
    }
}

impl Drop for PooledWorker {
    fn drop(&mut self) {
        if let Some(w) = self.worker.take() {
            self.pool.release(w, false);
        }
    }
}
