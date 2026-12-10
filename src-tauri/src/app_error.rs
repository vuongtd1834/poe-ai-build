//! The only error type crossing IPC (audit A14); serialized as `{ "kind": ..., ...}`.
//! Mirrored by `src/ui/tauri-contract-types.ts` and localized in `src/ui/ui-error.ts`.
use serde::Serialize;

#[derive(Debug, Clone, PartialEq, thiserror::Error, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum AppError {
    #[error("rate limited, retry after {retry_after_secs}s")]
    #[serde(rename_all = "camelCase")]
    RateLimited { retry_after_secs: u64 },
    #[error("network error: {message}")]
    Network { message: String },
    #[error("upstream error {status}: {message}")]
    Upstream { status: u16, message: String },
    #[error("io error: {message}")]
    Io { message: String },
    #[error("parse error: {message}")]
    Parse { message: String },
    /// PoB install/worker/calc failure (message is English, technical).
    #[error("pob error: {message}")]
    Pob { message: String },
    /// Claude bridge failure; `reason` is a stable code (not_found, timeout, bad_output, ...).
    #[error("llm error ({reason}): {message}")]
    Llm { reason: String, message: String },
    #[error("cancelled")]
    Cancelled,
    /// Another job/install holds the resource (e.g. PoB install while a job leases the version).
    #[error("busy: {message}")]
    Busy { message: String },
}

impl AppError {
    pub fn io(context: &str, e: impl std::fmt::Display) -> Self {
        AppError::Io {
            message: format!("{context}: {e}"),
        }
    }
    pub fn pob(message: impl Into<String>) -> Self {
        AppError::Pob {
            message: message.into(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn wire(e: AppError) -> serde_json::Value {
        serde_json::to_value(e).unwrap()
    }

    #[test]
    fn copied_variant_shapes() {
        assert_eq!(
            wire(AppError::RateLimited {
                retry_after_secs: 12
            }),
            json!({"kind": "rate_limited", "retryAfterSecs": 12})
        );
        assert_eq!(
            wire(AppError::Network {
                message: "x".into()
            }),
            json!({"kind": "network", "message": "x"})
        );
        assert_eq!(
            wire(AppError::Upstream {
                status: 502,
                message: "bad".into()
            }),
            json!({"kind": "upstream", "status": 502, "message": "bad"})
        );
        assert_eq!(
            wire(AppError::io("disk", "full")),
            json!({"kind": "io", "message": "disk: full"})
        );
        assert_eq!(
            wire(AppError::Parse {
                message: "y".into()
            }),
            json!({"kind": "parse", "message": "y"})
        );
    }

    #[test]
    fn pob_ai_variant_shapes() {
        assert_eq!(
            wire(AppError::pob("startup_failed")),
            json!({"kind": "pob", "message": "startup_failed"})
        );
        assert_eq!(
            wire(AppError::Llm {
                reason: "timeout".into(),
                message: "120s".into()
            }),
            json!({"kind": "llm", "reason": "timeout", "message": "120s"})
        );
        assert_eq!(wire(AppError::Cancelled), json!({"kind": "cancelled"}));
        assert_eq!(
            wire(AppError::Busy {
                message: "job running".into()
            }),
            json!({"kind": "busy", "message": "job running"})
        );
    }
}
