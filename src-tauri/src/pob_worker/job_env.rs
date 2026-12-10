//! Immutable job environment (audit A7): every worker of a job runs the same PoB version from
//! the same root. In the app the root comes from a version-store lease, which keeps the version
//! dir from being pruned or replaced mid-job; dev tools and tests may point at an unmanaged
//! source checkout instead.
use std::path::{Path, PathBuf};

use crate::pob_source::pob_version_store::PobLease;

#[derive(Debug, Clone)]
pub struct JobEnv {
    pob_root: PathBuf,
    /// Version every worker's ready banner must report (`None`: unmanaged checkout, unchecked).
    pob_version: Option<String>,
    /// Executable that runs `--pob-worker` (the app itself).
    pub worker_exe: PathBuf,
    /// Forward worker stderr to the console (dev runs).
    pub show_log: bool,
    /// Held for the job's lifetime; dropped with the last clone of the env.
    _lease: Option<PobLease>,
}

impl JobEnv {
    /// App path: run against a leased, verified install.
    pub fn from_lease(lease: PobLease, worker_exe: PathBuf, show_log: bool) -> Self {
        Self {
            pob_root: lease.root.clone(),
            pob_version: Some(lease.pin.version.to_string()),
            worker_exe,
            show_log,
            _lease: Some(lease),
        }
    }

    /// Dev tools / tests: an unmanaged PoB source dir (spike checkout, CI fetch).
    pub fn for_source_dir(pob_root: PathBuf, worker_exe: PathBuf, show_log: bool) -> Self {
        Self {
            pob_root,
            pob_version: None,
            worker_exe,
            show_log,
            _lease: None,
        }
    }

    pub fn pob_root(&self) -> &Path {
        &self.pob_root
    }

    pub fn pob_version(&self) -> Option<&str> {
        self.pob_version.as_deref()
    }
}
