//! Combo shortlisting and build explanations. The heuristic shortlist always works; the
//! Claude Code bridge (phase 7) runs short isolated `claude -p` sessions whose only channel
//! back is the fail-closed MCP server (`crate::mcp_server`).

pub mod claude_binary_resolver;
pub mod claude_child_pipes;
pub mod claude_code_bridge;
pub mod claude_command_builder;
pub mod claude_session_runner;
pub mod explanation_validator;
pub mod heuristic_shortlist;
pub mod isolation_init_check;
pub mod llm_backend_trait;
pub mod prompt_builder;
pub mod stream_json_parser;
pub mod untrusted_text;
