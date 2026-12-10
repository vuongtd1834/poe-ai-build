//! Install side of the version store: the one-install-at-a-time slot (refused while any job holds
//! a lease), recording a finished install in `state.json`, then pruning.
use super::pob_pinned_refs::PinnedRef;
use super::pob_version_store::{lock, PobVersionStore, StoreState, STATE_FILE};
use super::pob_version_store_cleanup::{clean_versions_dir, CleanupRules};
use crate::AppError;
use std::sync::Arc;

/// Install guard: clears the "installing" flag on drop.
pub struct InstallSlot<'a>(pub(super) &'a PobVersionStore);
impl Drop for InstallSlot<'_> {
    fn drop(&mut self) {
        *lock(&self.0.installing) = false;
    }
}

impl PobVersionStore {
    fn any_leased(&self) -> bool {
        lock(&self.leases)
            .values()
            .any(|a| Arc::strong_count(a) > 1)
    }

    /// One install at a time, and never while a job runs against an installed engine.
    pub fn begin_install(&self) -> Result<InstallSlot<'_>, AppError> {
        let mut busy = lock(&self.installing);
        if *busy {
            return Err(AppError::Busy {
                message: "a PoB install is already running".into(),
            });
        }
        if self.any_leased() {
            return Err(AppError::Busy {
                message: "a job is using the PoB engine".into(),
            });
        }
        *busy = true;
        Ok(InstallSlot(self))
    }

    /// Record a finished install (`baseline_key` None = current engine), persist, then prune.
    pub fn record_install(
        &self,
        pin: &PinnedRef,
        baseline_key: Option<&str>,
    ) -> Result<(), AppError> {
        let snapshot = {
            let mut state = lock(&self.state);
            match baseline_key {
                Some(key) => {
                    state.baselines.insert(key.to_string(), pin.commit.into());
                }
                None if state.current.as_deref() != Some(pin.commit) => {
                    state.previous = state.current.take();
                    state.current = Some(pin.commit.into());
                }
                None => {}
            }
            state.clone()
        };
        crate::fs_atomic::write_json_atomic(&self.root.join(STATE_FILE), &snapshot)
            .map_err(|e| AppError::io("pob state", e))?;
        self.prune(&snapshot);
        Ok(())
    }

    /// Remove version dirs not referenced by state and not leased, plus stale temp entries.
    fn prune(&self, state: &StoreState) {
        let keep: Vec<String> = state
            .current
            .iter()
            .chain(&state.previous)
            .chain(state.baselines.values())
            .map(|c| c.chars().take(12).collect())
            .collect();
        let leased: Vec<String> = lock(&self.leases)
            .iter()
            .filter(|(_, a)| Arc::strong_count(a) > 1)
            .map(|(k, _)| k.clone())
            .collect();
        let install_running = *lock(&self.installing);
        clean_versions_dir(
            &self.root,
            &CleanupRules {
                keep_versions: Some(&keep),
                leased: &leased,
                install_running,
            },
        );
    }
}
