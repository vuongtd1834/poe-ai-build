//! One LLM session with its own MCP server: start server (fresh token) -> run the CLI session
//! -> revoke and stop the server -> the caller reads what was submitted (audit A14). A session
//! failure is not an error here: the caller falls back to the heuristic path.

use std::sync::atomic::AtomicBool;
use std::sync::Arc;

use super::analysis_types::AnalysisEvent;
use crate::llm::llm_backend_trait::{
    AllowedModel, LlmBackend, LlmFailure, SessionKind, SessionOutcome, SessionRequest,
};
use crate::mcp_server::mcp_http_server;
use crate::mcp_server::mcp_job_context::McpJobContext;

pub struct SessionSpec<'a> {
    pub kind: SessionKind,
    pub model: AllowedModel,
    pub system: &'a str,
    pub user: String,
}

/// `Ok(())` when the session ended normally; `Err(code)` otherwise. Submitted values stay in
/// `ctx` either way (the first valid submit counts even if the session later failed).
pub fn run_session(
    backend: &dyn LlmBackend,
    spec: SessionSpec,
    ctx: Arc<McpJobContext>,
    events: &(dyn Fn(AnalysisEvent) + Sync),
    cancel: &Arc<AtomicBool>,
) -> Result<(), String> {
    let mut server = mcp_http_server::start(Arc::clone(&ctx)).map_err(|e| {
        log::warn!("mcp server start failed: {e}");
        "failed".to_string()
    })?;
    let mut req = SessionRequest::new(spec.kind, spec.model, server.url(), server.token().into());
    req.system_prompt = spec.system.to_string();
    req.user_prompt = spec.user;
    let outcome = backend.run_session(&req, &|e| events(AnalysisEvent::Llm(e)), cancel);
    // Revoke before anyone reads the context.
    server.shutdown();
    match outcome {
        SessionOutcome::Finished { .. } => Ok(()),
        SessionOutcome::Failed { failure, .. } => {
            // Nothing submitted by a session that failed isolation is trusted (review M7).
            if failure == LlmFailure::IsolationFailed {
                let _ = ctx.take_shortlist();
                let _ = ctx.take_explanations();
            }
            Err(failure.code().to_string())
        }
    }
}
