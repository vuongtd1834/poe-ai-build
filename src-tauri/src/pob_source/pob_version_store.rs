//! Installed PoB versions under `<data>/pob/` (audit A7): `state.json` {current, previous,
//! baselines}, leases held by running jobs, prune and startup self-heal.
//! Rules: `state.json` is written (atomically) before any prune; leased dirs are never pruned;
//! installs are refused with `Busy` while another install runs or any job holds a lease, and
//! leases are refused with `Busy` while an install runs (lock order: installing -> leases).
use super::pob_codeload_installer::verify_installed;
use super::pob_pinned_refs::{PinnedRef, BASELINES, PINNED_POB};
use super::pob_version_store_cleanup::{clean_versions_dir, CleanupRules};
pub use super::pob_version_store_install::InstallSlot;
use crate::AppError;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard};

pub const STATE_FILE: &str = "state.json";

pub use super::pob_version_store_types::{PobLease, PobStatus, StoreState};

pub struct PobVersionStore {
    pub(super) root: PathBuf,
    /// The engine this build of the app wants (PINNED_POB outside tests).
    pub(super) pinned: PinnedRef,
    /// Every ref this build can recognise on disk (pin + baselines).
    pub(super) known: Vec<PinnedRef>,
    pub(super) state: Mutex<StoreState>,
    pub(super) leases: Mutex<HashMap<String, Arc<()>>>,
    pub(super) installing: Mutex<bool>,
}

pub(super) fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

impl PobVersionStore {
    pub fn new(data_dir: &Path) -> Self {
        let known = std::iter::once(PINNED_POB)
            .chain(BASELINES.iter().map(|(_, r)| *r))
            .collect();
        Self::with_refs(data_dir, PINNED_POB, known)
    }

    /// Store with explicit refs (tests install synthetic pins).
    pub fn with_refs(data_dir: &Path, pinned: PinnedRef, known: Vec<PinnedRef>) -> Self {
        let root = data_dir.join("pob");
        let state = std::fs::read_to_string(root.join(STATE_FILE))
            .ok()
            .and_then(|t| serde_json::from_str(&t).ok())
            .unwrap_or_default();
        // Startup sweep: temp leftovers of crashed/killed runs (version dirs are left alone here:
        // a missing or unreadable state.json must never wipe installed engines).
        clean_versions_dir(
            &root,
            &CleanupRules {
                keep_versions: None,
                leased: &[],
                install_running: false,
            },
        );
        Self {
            root,
            pinned,
            known,
            state: Mutex::new(state),
            leases: Mutex::new(HashMap::new()),
            installing: Mutex::new(false),
        }
    }

    pub fn versions_dir(&self) -> &Path {
        &self.root
    }

    fn dir_of(&self, pin: &PinnedRef) -> PathBuf {
        self.root.join(pin.short())
    }

    fn valid(&self, commit: Option<&String>) -> Option<PinnedRef> {
        let commit = commit?;
        let pin = *self.known.iter().find(|r| r.commit == commit)?;
        verify_installed(&self.dir_of(&pin), &pin).then_some(pin)
    }

    /// Self-heal choice shared by `status` and `lease_current` (review M2): the pinned engine if
    /// valid, else the current then the previous valid one. Returns (active, pinned_ok).
    fn active_pin(&self) -> (Option<PinnedRef>, bool) {
        let state = lock(&self.state).clone();
        let pinned_ok = state.current.as_deref() == Some(self.pinned.commit)
            && self.valid(state.current.as_ref()).is_some();
        if pinned_ok {
            return (Some(self.pinned), true);
        }
        // Audit A7: the current engine while still valid, else the previous one.
        (
            self.valid(state.current.as_ref())
                .or_else(|| self.valid(state.previous.as_ref())),
            false,
        )
    }

    /// Startup self-heal status (reports when the pinned engine needs a reinstall).
    pub fn status(&self) -> PobStatus {
        let (active, pinned_ok) = self.active_pin();
        PobStatus {
            pinned_commit: self.pinned.commit.into(),
            pinned_version: self.pinned.version.into(),
            active_version: active.map(|p| p.version.into()),
            needs_install: !pinned_ok,
        }
    }

    fn lease(&self, pin: PinnedRef) -> Result<PobLease, AppError> {
        // Hold the install flag while leasing so `begin_install` cannot slip in between (review H1).
        let installing = lock(&self.installing);
        if *installing {
            return Err(AppError::Busy {
                message: "a PoB install is running".into(),
            });
        }
        let guard = lock(&self.leases)
            .entry(pin.short().to_string())
            .or_insert_with(|| Arc::new(()))
            .clone();
        Ok(PobLease {
            root: self.dir_of(&pin),
            pin,
            _guard: guard,
        })
    }

    /// Lease the active engine for a job.
    pub fn lease_current(&self) -> Result<PobLease, AppError> {
        let pin = self
            .active_pin()
            .0
            .ok_or_else(|| AppError::pob("PoB engine not installed"))?;
        self.lease(pin)
    }

    /// Lease the installed baseline for `league` (league diff).
    pub fn lease_baseline(&self, league: &str) -> Result<PobLease, AppError> {
        let state = lock(&self.state).clone();
        let commit = state
            .baselines
            .get(league)
            .or_else(|| state.baselines.get("*"));
        let pin = self
            .valid(commit)
            .ok_or_else(|| AppError::pob(format!("no baseline installed for '{league}'")))?;
        self.lease(pin)
    }
}
