//! Live check of the whole bridge against the installed Claude Code CLI: isolated session,
//! `${POBAI_MCP_TOKEN}` header expansion, fail-closed init gate, one MCP tool call.
//! Uses the user's subscription (one tiny haiku session), so it runs only when
//! POBAI_LIVE_CLAUDE=1; otherwise it returns early.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex};

use pob_ai::llm::claude_binary_resolver::resolve;
use pob_ai::llm::claude_code_bridge::ClaudeCodeBridge;
use pob_ai::llm::llm_backend_trait::{
    AllowedModel, LlmBackend, LlmEvent, SessionKind, SessionOutcome, SessionRequest,
};
use pob_ai::mcp_server::mcp_http_server;
use pob_ai::mcp_server::mcp_job_context::McpJobContext;

#[test]
fn live_session_submits_a_shortlist_through_mcp() {
    if std::env::var("POBAI_LIVE_CLAUDE").as_deref() != Ok("1") {
        return;
    }
    let bin = resolve(None).expect("claude CLI not found");
    let bridge = ClaudeCodeBridge { bin };
    let status = bridge.preflight();
    assert!(status.problem.is_none(), "preflight: {status:?}");

    let ids: BTreeSet<String> = [
        "witch/infernalist/firebolt/es",
        "ranger/deadeye/rain/evasion",
    ]
    .into_iter()
    .map(String::from)
    .collect();
    let ctx = Arc::new(McpJobContext::new(ids, BTreeMap::new()));
    let mut server = mcp_http_server::start(ctx.clone()).unwrap();
    let mut req = SessionRequest::new(
        SessionKind::Shortlist,
        AllowedModel::Haiku,
        server.url(),
        server.token().to_string(),
    );
    req.system_prompt =
        "You pick builds. Call the submit_shortlist tool exactly once, then stop.".into();
    req.user_prompt =
        "Candidates: witch/infernalist/firebolt/es, ranger/deadeye/rain/evasion. Submit both."
            .into();
    let seen = Mutex::new(Vec::new());
    let outcome = bridge.run_session(
        &req,
        &|e: LlmEvent| seen.lock().unwrap().push(e),
        &Arc::new(AtomicBool::new(false)),
    );
    server.shutdown();
    let shortlist = ctx.take_shortlist();
    eprintln!("outcome {outcome:?}\nevents {:?}", seen.lock().unwrap());
    assert!(
        matches!(outcome, SessionOutcome::Finished { .. }),
        "{outcome:?}"
    );
    assert_eq!(shortlist.map(|s| s.len()), Some(2));
}
