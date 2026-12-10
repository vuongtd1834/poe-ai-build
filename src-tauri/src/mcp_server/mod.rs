//! Thin per-session MCP server the Claude CLI talks to (audit A4): loopback only, bearer token
//! per session, three tools, hard caps. The job context is the only state it can touch.

pub mod mcp_auth_layer;
pub mod mcp_http_server;
pub mod mcp_job_context;
pub mod pob_tool_router;
