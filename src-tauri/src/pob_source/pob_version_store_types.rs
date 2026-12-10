//! Version-store value types: persisted state, job leases, UI status.
use super::pob_pinned_refs::PinnedRef;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::Arc;

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct StoreState {
    /// Commit of the engine in use (normally `PINNED_POB`).
    pub current: Option<String>,
    /// Last good engine before `current` (self-heal fallback).
    pub previous: Option<String>,
    /// Installed baselines: league key ("*" = any) -> commit.
    pub baselines: BTreeMap<String, String>,
}

/// What a job runs against; the dir stays on disk while any lease is alive.
#[derive(Debug, Clone)]
pub struct PobLease {
    pub root: PathBuf,
    pub pin: PinnedRef,
    pub(super) _guard: Arc<()>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PobStatus {
    pub pinned_commit: String,
    pub pinned_version: String,
    /// Engine usable right now (pinned, or the previous engine after a failed self-heal).
    pub active_version: Option<String>,
    /// True when the pinned engine must be (re)installed.
    pub needs_install: bool,
}
