//! JSON-lines RPC between the parent and a `--pob-worker` child.
//!
//! One request per stdin line, one response per stdout line, same `id`.
//! The first stdout line is the ready banner (`id` 0). stdout carries the
//! protocol only; PoB logging goes to stderr.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use serde_json::Value as Json;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RpcRequest {
    pub id: u64,
    pub method: String,
    #[serde(default)]
    pub params: Json,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct RpcError {
    /// `parse` | `unknown_method` | `lua` | `invalid_op` | `startup_failed`
    pub code: String,
    pub message: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RpcResponse {
    pub id: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub result: Option<Json>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<RpcError>,
}

impl RpcResponse {
    pub fn ok(id: u64, result: Json) -> Self {
        Self {
            id,
            result: Some(result),
            error: None,
        }
    }
    pub fn err(id: u64, code: &str, message: impl Into<String>) -> Self {
        Self {
            id,
            result: None,
            error: Some(RpcError {
                code: code.into(),
                message: message.into(),
            }),
        }
    }
}

/// Ready banner payload (response `id` 0).
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReadyInfo {
    pub ready: bool,
    pub pob_version: String,
    pub tree_version: String,
    pub startup_ms: f64,
    /// Spawn generation echoed from `--gen` (pool checks it against the slot it filled).
    #[serde(default)]
    pub gen: u64,
}

/// Calc result for one build state: selected numeric outputs plus PoB's own
/// sidebar warnings (unmet attribute requirements, negative unreserved spirit, ...).
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct StatsSummary {
    /// Ranking DPS: `FullDPS` when the main group is flagged for Full DPS and > 0, else `CombinedDPS`.
    pub dps: f64,
    /// Output key `dps` was read from.
    pub dps_source: String,
    #[serde(default)]
    pub stats: BTreeMap<String, f64>,
    #[serde(
        default,
        deserialize_with = "crate::pob_worker::rpc_protocol::lua_list"
    )]
    pub warnings: Vec<String>,
}

impl StatsSummary {
    pub fn stat(&self, key: &str) -> f64 {
        self.stats.get(key).copied().unwrap_or(0.0)
    }
}

/// One `eval_ops` candidate result: stats on success, error text otherwise.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct EvalResult {
    /// `fast` (calcFn override) or `snapshot` (apply + recalc + restore).
    pub path: String,
    #[serde(default)]
    pub stats: Option<StatsSummary>,
    #[serde(default)]
    pub error: Option<String>,
}

/// Lua has one table type: an empty list arrives as `{}` (map) or `[]`. Accept both.
pub fn lua_list<'de, D, T>(d: D) -> Result<Vec<T>, D::Error>
where
    D: serde::Deserializer<'de>,
    T: serde::de::DeserializeOwned,
{
    match Json::deserialize(d)? {
        Json::Array(items) => items
            .into_iter()
            .map(|v| serde_json::from_value(v).map_err(serde::de::Error::custom))
            .collect(),
        Json::Object(m) if m.is_empty() => Ok(Vec::new()),
        Json::Null => Ok(Vec::new()),
        other => Err(serde::de::Error::custom(format!(
            "expected list, got {other}"
        ))),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn response_round_trip_and_empty_lua_list() {
        let r = RpcResponse::err(7, "lua", "boom");
        let line = serde_json::to_string(&r).unwrap();
        assert_eq!(line, r#"{"id":7,"error":{"code":"lua","message":"boom"}}"#);
        let s: StatsSummary = serde_json::from_str(
            r#"{"dps":1.5,"dps_source":"CombinedDPS","stats":{},"warnings":{}}"#,
        )
        .unwrap();
        assert!(s.warnings.is_empty());
        assert_eq!(s.stat("Life"), 0.0);
    }
}
