//! Contract between the analysis job and an LLM backend (audit A4). A backend runs one short,
//! isolated session; the model's only output channel is the MCP tool it calls, so the session
//! outcome carries status only and the submitted value is read from the job context after the
//! session token is revoked (audit A14). Sync by design: jobs run on worker threads.

use std::sync::atomic::AtomicBool;
use std::sync::Arc;
use std::time::Duration;

use serde::Serialize;

/// Models a session may use (hardcoded allow-list; never a free-form string from settings).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum AllowedModel {
    #[default]
    Sonnet,
    Opus,
    Haiku,
}

impl AllowedModel {
    pub fn cli_name(self) -> &'static str {
        match self {
            AllowedModel::Sonnet => "sonnet",
            AllowedModel::Opus => "opus",
            AllowedModel::Haiku => "haiku",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "sonnet" => Some(Self::Sonnet),
            "opus" => Some(Self::Opus),
            "haiku" => Some(Self::Haiku),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum SessionKind {
    Shortlist,
    Explain,
}

impl SessionKind {
    /// (max turns, wall timeout) per audit A4/A14.
    pub fn limits(self) -> (u32, Duration) {
        match self {
            SessionKind::Shortlist => (9, Duration::from_secs(300)),
            SessionKind::Explain => (6, Duration::from_secs(180)),
        }
    }
}

/// Silence on stdout longer than this kills the session.
pub const IDLE_TIMEOUT: Duration = Duration::from_secs(90);

/// One session. `mcp_token` never appears in Debug output or logs.
#[derive(Clone)]
pub struct SessionRequest {
    pub kind: SessionKind,
    pub system_prompt: String,
    pub user_prompt: String,
    pub mcp_url: String,
    pub mcp_token: String,
    pub model: AllowedModel,
    pub max_turns: u32,
    pub wall_timeout: Duration,
    pub idle_timeout: Duration,
}

impl SessionRequest {
    pub fn new(kind: SessionKind, model: AllowedModel, mcp_url: String, mcp_token: String) -> Self {
        let (max_turns, wall_timeout) = kind.limits();
        Self {
            kind,
            system_prompt: String::new(),
            user_prompt: String::new(),
            mcp_url,
            mcp_token,
            model,
            max_turns,
            wall_timeout,
            idle_timeout: IDLE_TIMEOUT,
        }
    }
}

impl std::fmt::Debug for SessionRequest {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SessionRequest")
            .field("kind", &self.kind)
            .field("model", &self.model)
            .field("mcp_url", &self.mcp_url)
            .field("mcp_token", &"<redacted>")
            .field("max_turns", &self.max_turns)
            .finish_non_exhaustive()
    }
}

/// Why a session gave no usable result (stable codes, shown in the UI as `AppError::Llm`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum LlmFailure {
    NotInstalled,
    NotLoggedIn,
    UsageLimited,
    IsolationFailed,
    Timeout,
    Cancelled,
    Failed,
}

impl LlmFailure {
    pub fn code(self) -> &'static str {
        match self {
            LlmFailure::NotInstalled => "not_installed",
            LlmFailure::NotLoggedIn => "not_logged_in",
            LlmFailure::UsageLimited => "usage_limited",
            LlmFailure::IsolationFailed => "isolation_failed",
            LlmFailure::Timeout => "timeout",
            LlmFailure::Cancelled => "cancelled",
            LlmFailure::Failed => "failed",
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum SessionOutcome {
    /// The session ended normally (whether it submitted is checked on the job context).
    Finished {
        turns: u32,
    },
    Failed {
        failure: LlmFailure,
        detail: String,
    },
}

/// Progress for the UI (no model text: it is untrusted and not shown raw).
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum LlmEvent {
    Started,
    ToolCalled { name: String },
    Turn { n: u32 },
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct BackendStatus {
    pub installed: bool,
    pub version: Option<String>,
    pub path: Option<String>,
    pub problem: Option<String>,
}

pub trait LlmBackend: Send + Sync {
    fn id(&self) -> &'static str;
    fn preflight(&self) -> BackendStatus;
    fn run_session(
        &self,
        req: &SessionRequest,
        events: &dyn Fn(LlmEvent),
        cancel: &Arc<AtomicBool>,
    ) -> SessionOutcome;
}
