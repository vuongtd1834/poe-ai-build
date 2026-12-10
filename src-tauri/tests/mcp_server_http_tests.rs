//! The loopback MCP server over real HTTP (raw TCP, so Host/Origin can be forged): auth on the
//! whole router, oversize bodies, JSON-RPC methods, submit rules, call caps, and revocation.

use std::collections::{BTreeMap, BTreeSet};
use std::io::{Read, Write};
use std::net::TcpStream;
use std::sync::Arc;

use pob_ai::mcp_server::mcp_http_server::{start, McpServerHandle};
use pob_ai::mcp_server::mcp_job_context::{McpJobContext, MAX_TOOL_CALLS};
use serde_json::{json, Value};

fn server() -> (McpServerHandle, Arc<McpJobContext>) {
    let ids: BTreeSet<String> = ["a/b/c/es", "d/e/f/life"]
        .into_iter()
        .map(String::from)
        .collect();
    let details = BTreeMap::from([("a/b/c/es".to_string(), "<data>dps 1000</data>".to_string())]);
    let ctx = Arc::new(McpJobContext::new(ids, details));
    (start(ctx.clone()).unwrap(), ctx)
}

/// Send one raw request; returns (status, body).
fn raw(port: u16, path: &str, headers: &[(&str, String)], body: &str) -> (u16, String) {
    let mut s = TcpStream::connect(("127.0.0.1", port)).unwrap();
    let mut req = format!("POST {path} HTTP/1.1\r\nConnection: close\r\nContent-Length: {}\r\nContent-Type: application/json\r\n", body.len());
    for (k, v) in headers {
        req.push_str(&format!("{k}: {v}\r\n"));
    }
    req.push_str("\r\n");
    req.push_str(body);
    s.write_all(req.as_bytes()).unwrap();
    let mut out = String::new();
    let _ = s.read_to_string(&mut out);
    let status = out
        .split(' ')
        .nth(1)
        .and_then(|c| c.parse().ok())
        .unwrap_or(0);
    let body = out.split("\r\n\r\n").nth(1).unwrap_or_default().to_string();
    (status, body)
}

fn good_headers(h: &McpServerHandle) -> Vec<(&'static str, String)> {
    vec![
        ("Host", format!("127.0.0.1:{}", h.port())),
        ("Authorization", format!("Bearer {}", h.token())),
        ("Accept", "application/json, text/event-stream".into()),
    ]
}

fn rpc(h: &McpServerHandle, id: u64, method: &str, params: Value) -> Value {
    let body = json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params}).to_string();
    let (status, text) = raw(h.port(), "/mcp", &good_headers(h), &body);
    assert_eq!(status, 200, "{text}");
    // Body may be chunked; the JSON object is the line that starts with '{'.
    let json_text = text.lines().find(|l| l.starts_with('{')).unwrap_or(&text);
    serde_json::from_str(json_text).unwrap()
}

fn call(h: &McpServerHandle, id: u64, name: &str, args: Value) -> (bool, String) {
    let r = rpc(
        h,
        id,
        "tools/call",
        json!({"name": name, "arguments": args}),
    );
    let res = &r["result"];
    (
        res["isError"].as_bool().unwrap(),
        res["content"][0]["text"].as_str().unwrap().to_string(),
    )
}

#[test]
fn requests_without_exact_host_token_or_with_origin_are_refused() {
    let (h, _) = server();
    let port = h.port();
    let body = r#"{"jsonrpc":"2.0","id":1,"method":"ping"}"#;
    let mut hdr = good_headers(&h);
    assert_eq!(raw(port, "/mcp", &hdr, body).0, 200);
    // Unknown path is still behind the gate.
    assert_eq!(raw(port, "/other", &hdr[..1], body).0, 401);
    hdr[1].1 = "Bearer wrong".into();
    assert_eq!(raw(port, "/mcp", &hdr, body).0, 401);
    hdr.remove(1);
    assert_eq!(raw(port, "/mcp", &hdr, body).0, 401);
    let mut hdr = good_headers(&h);
    hdr[0].1 = format!("evil.example:{port}");
    assert_eq!(raw(port, "/mcp", &hdr, body).0, 403, "DNS rebinding host");
    let mut hdr = good_headers(&h);
    hdr.push(("Origin", "http://evil.example".into()));
    assert_eq!(raw(port, "/mcp", &hdr, body).0, 403, "browser origin");
    let big = format!(
        r#"{{"jsonrpc":"2.0","id":1,"method":"ping","x":"{}"}}"#,
        "a".repeat(100_000)
    );
    assert_eq!(raw(port, "/mcp", &good_headers(&h), &big).0, 413);
}

#[test]
fn initialize_list_and_notifications_follow_mcp() {
    let (h, _) = server();
    let init = rpc(
        &h,
        1,
        "initialize",
        json!({"protocolVersion": "2025-06-18", "capabilities": {}, "clientInfo": {"name": "t", "version": "1"}}),
    );
    assert_eq!(init["result"]["protocolVersion"], "2025-06-18");
    assert_eq!(init["result"]["serverInfo"]["name"], "pob-ai");
    let tools = rpc(&h, 2, "tools/list", json!({}));
    let names: Vec<&str> = tools["result"]["tools"]
        .as_array()
        .unwrap()
        .iter()
        .map(|t| t["name"].as_str().unwrap())
        .collect();
    assert_eq!(
        names,
        ["submit_shortlist", "submit_explanations", "get_details"]
    );
    let note = r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#;
    assert_eq!(raw(h.port(), "/mcp", &good_headers(&h), note).0, 202);
    assert_eq!(
        rpc(&h, 3, "resources/list", json!({}))["error"]["code"],
        -32601
    );
}

#[test]
fn submits_are_validated_and_the_first_valid_one_wins() {
    let (h, ctx) = server();
    let (err, msg) = call(
        &h,
        1,
        "submit_shortlist",
        json!({"combo_ids": ["a/b/c/es", "zzz"]}),
    );
    assert!(err && msg.contains("unknown combo id"));
    let (err, _) = call(
        &h,
        2,
        "submit_shortlist",
        json!({"combo_ids": ["a/b/c/es", "a/b/c/es"]}),
    );
    assert!(err, "duplicates refused");
    let (err, _) = call(
        &h,
        3,
        "submit_shortlist",
        json!({"combo_ids": ["d/e/f/life", "a/b/c/es"]}),
    );
    assert!(!err);
    let (err, msg) = call(
        &h,
        4,
        "submit_shortlist",
        json!({"combo_ids": ["a/b/c/es"]}),
    );
    assert!(err && msg.contains("already"));
    let (err, text) = call(&h, 5, "get_details", json!({"combo_id": "a/b/c/es"}));
    assert!(!err && text.contains("dps 1000"));
    let (err, _) = call(&h, 6, "get_details", json!({"combo_id": "a/b/c/es"}));
    assert!(err, "one get_details per session");
    let long = "x".repeat(3000);
    let (err, _) = call(
        &h,
        7,
        "submit_explanations",
        json!({"items": [{"combo_id": "a/b/c/es", "text": long}]}),
    );
    assert!(err, "oversize explanation");
    assert_eq!(
        ctx.take_shortlist(),
        Some(vec!["d/e/f/life".to_string(), "a/b/c/es".to_string()])
    );
}

#[test]
fn tool_call_cap_and_revocation_close_the_session() {
    let (mut h, _) = server();
    for i in 0..MAX_TOOL_CALLS {
        let _ = call(&h, i as u64, "get_details", json!({"combo_id": "zzz"}));
    }
    let (err, msg) = call(
        &h,
        99,
        "submit_shortlist",
        json!({"combo_ids": ["a/b/c/es"]}),
    );
    assert!(err && msg.contains("limit"));
    let port = h.port();
    let hdr = good_headers(&h);
    h.shutdown();
    // After shutdown the port no longer accepts (or answers 401 if a request raced in).
    let refused = TcpStream::connect(("127.0.0.1", port)).is_err()
        || raw(
            port,
            "/mcp",
            &hdr,
            r#"{"jsonrpc":"2.0","id":1,"method":"ping"}"#,
        )
        .0 != 200;
    assert!(refused);
}

/// Review C1: the server must keep serving long after start (the forced-stop budget only
/// starts at shutdown).
#[test]
fn server_still_answers_after_three_seconds() {
    let (h, _) = server();
    std::thread::sleep(std::time::Duration::from_secs(3));
    let body = r#"{"jsonrpc":"2.0","id":1,"method":"ping"}"#;
    assert_eq!(raw(h.port(), "/mcp", &good_headers(&h), body).0, 200);
}
