//! The one place that builds the `claude -p` command line and environment (audit A4). Every
//! isolation flag is always emitted; tests assert none can be dropped. Flags verified on CLI
//! 2.1.341 (`--setting-sources ""` accepted, OAuth subscription login still used).

use std::ffi::OsString;
use std::path::{Path, PathBuf};

use super::claude_binary_resolver::ClaudeBinary;
use super::isolation_init_check::{MCP_SERVER_NAME, REQUIRED_PERMISSION_MODE};
use super::llm_backend_trait::SessionRequest;

/// Env var the MCP config's Authorization header expands (`${POBAI_MCP_TOKEN}`): the token is
/// never written to disk or put on the command line.
pub const TOKEN_ENV: &str = "POBAI_MCP_TOKEN";

/// Parent env vars the CLI may see (login, temp dirs, locale). Everything else is dropped:
/// ANTHROPIC_*, NODE_OPTIONS, *_PROXY, CLAUDE_CONFIG_DIR never reach the child.
pub const ENV_ALLOW_LIST: &[&str] = &[
    "PATH",
    "HOME",
    "USERPROFILE",
    "APPDATA",
    "LOCALAPPDATA",
    "SystemRoot",
    "TEMP",
    "TMP",
    "TMPDIR",
    "LANG",
    "LC_ALL",
    "USER",
    "USERNAME",
    "LOGNAME",
    // Windows: process start-up and the CLI's Git Bash lookup (review M3).
    "ComSpec",
    "PATHEXT",
    "SystemDrive",
    "WINDIR",
    "ProgramFiles",
    "ProgramFiles(x86)",
    "ProgramW6432",
    "CLAUDE_CODE_GIT_BASH_PATH",
];

/// Fixed env for every session: no auto-memory, no auto-update, no non-essential traffic.
pub const FIXED_ENV: &[(&str, &str)] = &[
    ("CLAUDE_CODE_DISABLE_AUTO_MEMORY", "1"),
    ("DISABLE_AUTOUPDATER", "1"),
    ("CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC", "1"),
    // No deferred tool loading: the tool list at init is the full list (review M4).
    ("ENABLE_TOOL_SEARCH", "false"),
];

/// Built-in tools denied even though `--tools ""` already removes them (defence in depth).
const DENIED_TOOLS: &str = "Bash,Edit,Write,Read,WebFetch,WebSearch,Task,Agent,NotebookEdit";

/// Settings file content: no hooks even if a settings source slips through.
pub const SETTINGS_JSON: &str = r#"{"disableAllHooks":true}"#;

#[derive(Debug, Clone)]
pub struct ClaudeCommand {
    pub program: PathBuf,
    pub args: Vec<String>,
    pub env: Vec<(String, OsString)>,
    pub cwd: PathBuf,
}

pub fn mcp_config_json(url: &str) -> String {
    serde_json::json!({
        "mcpServers": { MCP_SERVER_NAME: {
            "type": "http",
            "url": url,
            "headers": { "Authorization": format!("Bearer ${{{TOKEN_ENV}}}") }
        }}
    })
    .to_string()
}

/// `session_dir` holds `system.md` and `settings.json`; `cwd` is an empty dir inside it.
pub fn build_command(
    bin: &ClaudeBinary,
    req: &SessionRequest,
    session_dir: &Path,
    cwd: &Path,
    parent_env: impl Iterator<Item = (OsString, OsString)>,
) -> ClaudeCommand {
    let mut args = bin.prefix_args.clone();
    let mut flag = |f: &str, v: String| {
        args.push(f.into());
        args.push(v);
    };
    flag("--output-format", "stream-json".into());
    flag("--model", req.model.cli_name().into());
    flag("--max-turns", req.max_turns.to_string());
    flag("--mcp-config", mcp_config_json(&req.mcp_url));
    flag("--setting-sources", String::new());
    flag(
        "--settings",
        session_dir.join("settings.json").display().to_string(),
    );
    flag("--tools", String::new());
    flag("--allowedTools", format!("mcp__{MCP_SERVER_NAME}__*"));
    flag("--disallowedTools", DENIED_TOOLS.into());
    flag(
        "--system-prompt-file",
        session_dir.join("system.md").display().to_string(),
    );
    flag("--permission-mode", REQUIRED_PERMISSION_MODE.into());
    flag("--permission-prompts", "none".into());
    for f in [
        "-p",
        "--verbose",
        "--strict-mcp-config",
        "--disable-slash-commands",
        "--no-session-persistence",
    ] {
        args.push(f.into());
    }

    let mut env: Vec<(String, OsString)> = parent_env
        .filter_map(|(k, v)| {
            let k = k.into_string().ok()?;
            ENV_ALLOW_LIST
                .iter()
                .any(|a| a.eq_ignore_ascii_case(&k))
                .then_some((k, v))
        })
        .collect();
    env.extend(
        FIXED_ENV
            .iter()
            .map(|(k, v)| (k.to_string(), OsString::from(v))),
    );
    env.push((TOKEN_ENV.into(), OsString::from(&req.mcp_token)));
    ClaudeCommand {
        program: bin.program.clone(),
        args,
        env,
        cwd: cwd.to_path_buf(),
    }
}
