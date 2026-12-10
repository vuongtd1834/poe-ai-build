//! UI-facing snapshot, emitted as the `rate-limit-state` Tauri event (camelCase).
use serde::Serialize;

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct WindowUsage {
    pub hits: u32,
    pub period_secs: u64,
    /// Effective (70%-margin) max.
    pub max: u32,
    pub used: u32,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct RateLimitState {
    /// Endpoint kind key, e.g. "search" | "fetch" | "data".
    pub key: String,
    /// GGG policy name once learned from headers.
    pub policy: Option<String>,
    pub windows: Vec<WindowUsage>,
    /// Remaining lock seconds, if locked.
    pub locked_for_secs: Option<u64>,
}
