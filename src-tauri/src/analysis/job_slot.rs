//! One analysis at a time per app (audit A7): a second start gets `Busy` while the slot is held.

use std::sync::{Arc, Mutex};

use crate::AppError;

#[derive(Default, Clone)]
pub struct JobSlot {
    running: Arc<Mutex<Option<String>>>,
}

/// Releases the slot on drop (also on panic or early return).
pub struct JobSlotGuard {
    running: Arc<Mutex<Option<String>>>,
}

impl JobSlot {
    pub fn try_acquire(&self, what: &str) -> Result<JobSlotGuard, AppError> {
        let mut r = self.running.lock().unwrap_or_else(|p| p.into_inner());
        if let Some(cur) = r.as_ref() {
            return Err(AppError::Busy {
                message: format!("analysis already running: {cur}"),
            });
        }
        *r = Some(what.to_string());
        Ok(JobSlotGuard {
            running: Arc::clone(&self.running),
        })
    }

    pub fn current(&self) -> Option<String> {
        self.running
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .clone()
    }
}

impl Drop for JobSlotGuard {
    fn drop(&mut self) {
        *self.running.lock().unwrap_or_else(|p| p.into_inner()) = None;
    }
}
