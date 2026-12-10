//! Price row returned to the UI (camelCase JSON).
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PriceEntry {
    pub name: String,
    pub exalted: f64,
    pub divine: f64,
    #[serde(default)]
    pub listing_count: Option<u64>,
    /// Epoch ms when the overview was fetched.
    pub updated_at: u64,
    #[serde(default)]
    pub stale: bool,
}
