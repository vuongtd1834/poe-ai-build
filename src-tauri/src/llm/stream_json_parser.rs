//! `claude -p --output-format stream-json --verbose` lines -> the few events the bridge needs.
//! Unknown event types are ignored (the CLI adds new ones often); malformed lines are errors.

use serde_json::Value;

/// What `system/init` says about the session (checked by `isolation_init_check`).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct InitInfo {
    pub tools: Vec<String>,
    /// (name, status) per configured MCP server.
    pub mcp_servers: Vec<(String, String)>,
    pub has_mcp_errors: bool,
    /// (name, path) per loaded plugin; the CLI's own plugins have path "builtin".
    pub plugins: Vec<(String, String)>,
    pub skills: Vec<String>,
    pub slash_commands: Vec<String>,
    pub permission_mode: String,
    pub api_key_source: String,
    pub version: String,
}

#[derive(Debug, Clone, PartialEq)]
pub enum StreamEvent {
    Init(InitInfo),
    /// One assistant message: tool names it calls (text is not kept: untrusted, unused).
    Assistant {
        tool_calls: Vec<String>,
    },
    /// `rate_limit_event` with a status other than "allowed".
    RateLimited {
        status: String,
    },
    /// `system/api_retry` with its error category.
    ApiRetry {
        error: String,
    },
    Result {
        is_error: bool,
        subtype: String,
        turns: u32,
        text: String,
    },
    Other,
}

fn strings(v: &Value) -> Vec<String> {
    v.as_array()
        .map(|a| {
            a.iter()
                .filter_map(|x| x.as_str().or_else(|| x.get("name").and_then(Value::as_str)))
                .map(str::to_string)
                .collect()
        })
        .unwrap_or_default()
}

fn str_of(v: &Value, key: &str) -> String {
    v.get(key)
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string()
}

fn pairs(v: &Value, a: &str, b: &str) -> Vec<(String, String)> {
    v.as_array()
        .map(|arr| arr.iter().map(|x| (str_of(x, a), str_of(x, b))).collect())
        .unwrap_or_default()
}

fn init(v: &Value) -> InitInfo {
    InitInfo {
        tools: strings(&v["tools"]),
        mcp_servers: pairs(&v["mcp_servers"], "name", "status"),
        has_mcp_errors: v
            .get("mcp_server_errors")
            .and_then(Value::as_array)
            .is_some_and(|a| !a.is_empty()),
        plugins: pairs(&v["plugins"], "name", "path"),
        skills: strings(&v["skills"]),
        slash_commands: strings(&v["slash_commands"]),
        permission_mode: str_of(v, "permissionMode"),
        api_key_source: str_of(v, "apiKeySource"),
        version: str_of(v, "claude_code_version"),
    }
}

pub fn parse_line(line: &str) -> Result<StreamEvent, String> {
    let v: Value = serde_json::from_str(line).map_err(|e| format!("bad stream-json line: {e}"))?;
    let kind = v.get("type").and_then(Value::as_str).unwrap_or_default();
    let subtype = v.get("subtype").and_then(Value::as_str).unwrap_or_default();
    Ok(match (kind, subtype) {
        ("system", "init") => StreamEvent::Init(init(&v)),
        ("system", "api_retry") => StreamEvent::ApiRetry {
            error: str_of(&v, "error"),
        },
        ("assistant", _) => StreamEvent::Assistant {
            tool_calls: v["message"]["content"]
                .as_array()
                .map(|c| {
                    c.iter()
                        .filter(|b| b.get("type").and_then(Value::as_str) == Some("tool_use"))
                        .map(|b| str_of(b, "name"))
                        .collect()
                })
                .unwrap_or_default(),
        },
        ("rate_limit_event", _) => {
            let status = str_of(&v["rate_limit_info"], "status");
            if status.is_empty() || status == "allowed" || status == "allowed_warning" {
                StreamEvent::Other
            } else {
                StreamEvent::RateLimited { status }
            }
        }
        ("result", _) => StreamEvent::Result {
            is_error: v.get("is_error").and_then(Value::as_bool).unwrap_or(true),
            subtype: subtype.to_string(),
            turns: v.get("num_turns").and_then(Value::as_u64).unwrap_or(0) as u32,
            text: str_of(&v, "result"),
        },
        _ => StreamEvent::Other,
    })
}
