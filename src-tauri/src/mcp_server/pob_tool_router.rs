//! MCP JSON-RPC methods for the pob-ai server: `initialize`, `tools/list`, `tools/call`, `ping`.
//! Three tools only (audit A4): `submit_shortlist`, `submit_explanations`, `get_details`.
//! Tool errors go back as `isError` results (the model can correct itself); protocol errors as
//! JSON-RPC errors.

use serde_json::{json, Value};

use super::mcp_job_context::{
    Explanation, McpJobContext, MAX_EXPLANATIONS, MAX_SHORTLIST, MAX_STRING,
};

const PROTOCOL_VERSIONS: &[&str] = &["2025-06-18", "2025-03-26", "2024-11-05"];

fn tools() -> Value {
    json!([
        {
            "name": "submit_shortlist",
            "description": "Submit the combo ids to analyze, best first. Call once.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "combo_ids": {"type": "array", "items": {"type": "string", "maxLength": 200},
                                  "minItems": 1, "maxItems": MAX_SHORTLIST}
                },
                "required": ["combo_ids"], "additionalProperties": false
            }
        },
        {
            "name": "submit_explanations",
            "description": "Submit one short plain-text explanation per ranked combo. Call once.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "items": {"type": "array", "minItems": 1, "maxItems": MAX_EXPLANATIONS,
                        "items": {"type": "object", "properties": {
                            "combo_id": {"type": "string", "maxLength": 200},
                            "text": {"type": "string", "maxLength": MAX_STRING}},
                          "required": ["combo_id", "text"], "additionalProperties": false}}
                },
                "required": ["items"], "additionalProperties": false
            }
        },
        {
            "name": "get_details",
            "description": "Extra data for one combo id. At most one call per session.",
            "inputSchema": {
                "type": "object",
                "properties": {"combo_id": {"type": "string", "maxLength": 200}},
                "required": ["combo_id"], "additionalProperties": false
            }
        }
    ])
}

fn text_result(text: impl Into<String>, is_error: bool) -> Value {
    json!({"content": [{"type": "text", "text": text.into()}], "isError": is_error})
}

fn strings(v: &Value) -> Option<Vec<String>> {
    v.as_array()?
        .iter()
        .map(|x| x.as_str().map(str::to_string))
        .collect()
}

fn call_tool(ctx: &McpJobContext, params: &Value) -> Value {
    if !ctx.take_call() {
        return text_result("tool call limit reached; stop now", true);
    }
    let args = &params["arguments"];
    let res = match params["name"].as_str().unwrap_or_default() {
        "submit_shortlist" => strings(&args["combo_ids"])
            .ok_or_else(|| "combo_ids must be an array of strings".to_string())
            .and_then(|ids| ctx.submit_shortlist(ids))
            .map(|n| format!("accepted {n} combos")),
        "submit_explanations" => args["items"]
            .as_array()
            .and_then(|a| {
                a.iter()
                    .map(|it| {
                        Some(Explanation {
                            combo_id: it["combo_id"].as_str()?.to_string(),
                            text: it["text"].as_str()?.to_string(),
                        })
                    })
                    .collect::<Option<Vec<_>>>()
            })
            .ok_or_else(|| "items must be objects with combo_id and text".to_string())
            .and_then(|items| ctx.submit_explanations(items))
            .map(|n| format!("accepted {n} explanations")),
        "get_details" => {
            let id = args["combo_id"].as_str().unwrap_or_default();
            if !ctx.take_detail_call() {
                Err("get_details already used in this session".into())
            } else {
                ctx.details
                    .get(id)
                    .cloned()
                    .ok_or_else(|| "unknown combo id".to_string())
            }
        }
        _ => Err("unknown tool".into()),
    };
    match res {
        Ok(text) => text_result(text, false),
        Err(e) => text_result(e, true),
    }
}

/// Handle one JSON-RPC message; `None` for notifications (HTTP 202, no body).
pub fn handle_message(ctx: &McpJobContext, msg: &Value) -> Option<Value> {
    let id = msg.get("id").cloned()?;
    let method = msg["method"].as_str().unwrap_or_default();
    let params = &msg["params"];
    let result = match method {
        "initialize" => {
            let asked = params["protocolVersion"].as_str().unwrap_or_default();
            let version = PROTOCOL_VERSIONS
                .iter()
                .find(|v| **v == asked)
                .unwrap_or(&PROTOCOL_VERSIONS[0]);
            json!({
                "protocolVersion": version,
                "capabilities": {"tools": {"listChanged": false}},
                "serverInfo": {"name": "pob-ai", "version": env!("CARGO_PKG_VERSION")}
            })
        }
        "ping" => json!({}),
        "tools/list" => json!({"tools": tools()}),
        "tools/call" => call_tool(ctx, params),
        _ => {
            return Some(json!({"jsonrpc": "2.0", "id": id,
                "error": {"code": -32601, "message": "method not found"}}))
        }
    };
    Some(json!({"jsonrpc": "2.0", "id": id, "result": result}))
}
