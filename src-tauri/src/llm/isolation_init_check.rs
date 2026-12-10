//! Fail-closed gate on the CLI's `system/init` event (audit A4): the session is killed before
//! the first model turn unless it can only reach our MCP server. Verified on CLI 2.1.341: with
//! the builder's flags, `tools` lists only MCP tools and `plugins` lists only the CLI's own
//! built-in plugins (path "builtin"), which add no tools.

use super::stream_json_parser::InitInfo;

pub const MCP_SERVER_NAME: &str = "pob-ai";
pub const REQUIRED_PERMISSION_MODE: &str = "dontAsk";

/// `Err` names the first violation (logged; never shown raw to the model).
pub fn check_init(init: &InitInfo, required_tools: &[&str]) -> Result<(), String> {
    let prefix = format!("mcp__{MCP_SERVER_NAME}__");
    if let Some(t) = init.tools.iter().find(|t| !t.starts_with(&prefix)) {
        return Err(format!("non-MCP tool available: {t}"));
    }
    for t in required_tools {
        if !init.tools.iter().any(|x| x == &format!("{prefix}{t}")) {
            return Err(format!("required tool missing: {t}"));
        }
    }
    let ok_server = init.mcp_servers.len() == 1
        && init.mcp_servers[0].0 == MCP_SERVER_NAME
        && init.mcp_servers[0].1 == "connected";
    if !ok_server || init.has_mcp_errors {
        return Err(format!("unexpected MCP servers: {:?}", init.mcp_servers));
    }
    if let Some((name, _)) = init.plugins.iter().find(|(_, path)| path != "builtin") {
        return Err(format!("third-party plugin loaded: {name}"));
    }
    if !init.skills.is_empty() || !init.slash_commands.is_empty() {
        return Err("skills or slash commands loaded".into());
    }
    if init.permission_mode != REQUIRED_PERMISSION_MODE {
        return Err(format!("permission mode {}", init.permission_mode));
    }
    Ok(())
}
