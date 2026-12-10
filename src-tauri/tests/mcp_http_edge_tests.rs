//! MCP HTTP edge cases: batch arrays, invalid JSON, GET, Host header variants, token length,
//! oversized bodies, and concurrent requests against one live session server.

use std::collections::{BTreeMap, BTreeSet};
use std::io::{Read, Write};
use std::net::TcpStream;
use std::sync::Arc;

use pob_ai::mcp_server::mcp_http_server::{start, McpServerHandle};
use pob_ai::mcp_server::mcp_job_context::McpJobContext;
use serde_json::json;

/// Raw HTTP/1.1 request; returns (status, body). `headers` are extra lines.
fn send(port: u16, method: &str, body: &str, headers: &[(&str, String)]) -> (u16, String) {
    let mut s = TcpStream::connect(("127.0.0.1", port)).unwrap();
    let mut req = format!(
        "{method} /mcp HTTP/1.1\r\nConnection: close\r\nContent-Length: {}\r\nContent-Type: application/json\r\n",
        body.len()
    );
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

fn good(h: &McpServerHandle) -> Vec<(&'static str, String)> {
    vec![
        ("Host", format!("127.0.0.1:{}", h.port())),
        ("Authorization", format!("Bearer {}", h.token())),
        ("Accept", "application/json, text/event-stream".into()),
    ]
}

fn server() -> McpServerHandle {
    let ids: BTreeSet<String> = ["a/b".to_string()].into_iter().collect();
    let ctx = Arc::new(McpJobContext::new(ids, BTreeMap::new()));
    start(ctx).unwrap()
}

const PING: &str = r#"{"jsonrpc":"2.0","id":1,"method":"ping"}"#;

#[test]
fn batch_array_is_refused_with_400() {
    let h = server();
    let batch = format!("[{PING},{PING}]");
    let (status, body) = send(h.port(), "POST", &batch, &good(&h));
    assert_eq!(status, 400, "{body}");
}

#[test]
fn invalid_json_is_refused_with_400() {
    let h = server();
    for body in ["{", "not json", "", "{\"jsonrpc\":"] {
        let (status, _) = send(h.port(), "POST", body, &good(&h));
        assert_eq!(status, 400, "body {body:?}");
    }
}

#[test]
fn body_over_64kib_is_refused() {
    let h = server();
    let pad = "a".repeat(70 * 1024);
    let body = format!(r#"{{"jsonrpc":"2.0","id":1,"method":"ping","pad":"{pad}"}}"#);
    let (status, _) = send(h.port(), "POST", &body, &good(&h));
    assert!(status == 413 || status == 400, "status {status}");
    assert_ne!(status, 200);
}

/// Documented behaviour: the route is POST-only. Without a bearer token a GET is 401 (the auth
/// gate wraps the whole router); with a valid token it is 405. Never 200.
#[test]
fn get_is_rejected_and_documented() {
    let h = server();
    let host = vec![("Host", format!("127.0.0.1:{}", h.port()))];
    let (status, _) = send(h.port(), "GET", "", &host);
    assert_eq!(status, 401, "unauthenticated GET with exact Host");
    let (status, _) = send(h.port(), "GET", "", &good(&h));
    assert_eq!(status, 405, "authenticated GET");
}

#[test]
fn host_header_variants_are_exact() {
    let h = server();
    let port = h.port();
    let with_host = |host: String| {
        let mut hdr = good(&h);
        hdr[0] = ("Host", host);
        send(port, "POST", PING, &hdr).0
    };
    assert_eq!(with_host(format!("localhost:{port}")), 200);
    assert_eq!(with_host(format!("[::1]:{port}")), 200);
    assert_eq!(with_host(format!("127.0.0.1:{port}")), 200);
    assert_eq!(with_host("127.0.0.1".into()), 403, "no port");
    assert_eq!(
        with_host(format!("127.0.0.1:{}", port + 1)),
        403,
        "other port"
    );
    assert_eq!(with_host(format!("evil.example:{port}")), 403);
    assert_eq!(with_host(format!("localhost.evil:{port}")), 403);
    assert_eq!(with_host(format!("[::1]:{port}.evil")), 403);
}

#[test]
fn tokens_of_other_length_or_prefix_are_rejected() {
    let h = server();
    let port = h.port();
    let token = h.token().to_string();
    for bad in [
        token[..token.len() - 1].to_string(),
        format!("{token}0"),
        token[..10].to_string(),
        String::new(),
    ] {
        let mut hdr = good(&h);
        hdr[1] = ("Authorization", format!("Bearer {bad}"));
        assert_eq!(send(port, "POST", PING, &hdr).0, 401, "token {bad:?}");
    }
    // Scheme must be exactly "Bearer ".
    let mut hdr = good(&h);
    hdr[1] = ("Authorization", format!("Basic {token}"));
    assert_eq!(send(port, "POST", PING, &hdr).0, 401);
}

#[test]
fn concurrent_requests_all_get_answers() {
    let h = Arc::new(server());
    let threads: Vec<_> = (0..24)
        .map(|i| {
            let h = h.clone();
            std::thread::spawn(move || {
                let body = json!({"jsonrpc": "2.0", "id": i, "method": "tools/list"}).to_string();
                send(h.port(), "POST", &body, &good(&h))
            })
        })
        .collect();
    for t in threads {
        let (status, body) = t.join().unwrap();
        assert_eq!(status, 200, "{body}");
        assert!(body.contains("submit_shortlist"), "{body}");
    }
}

#[test]
fn concurrent_submits_accept_exactly_one() {
    let ids: BTreeSet<String> = (0..10).map(|i| format!("c{i}")).collect();
    let ctx = Arc::new(McpJobContext::new(ids, BTreeMap::new()));
    let h = start(ctx.clone()).unwrap();
    let port = h.port();
    let hdr = good(&h);
    let threads: Vec<_> = (0..10)
        .map(|i| {
            let hdr = hdr.clone();
            std::thread::spawn(move || {
                let body = json!({"jsonrpc": "2.0", "id": i, "method": "tools/call",
                    "params": {"name": "submit_shortlist",
                               "arguments": {"combo_ids": [format!("c{i}")]}}})
                .to_string();
                let (status, text) = send(port, "POST", &body, &hdr);
                assert_eq!(status, 200);
                text.contains("\"isError\":false")
            })
        })
        .collect();
    let accepted = threads
        .into_iter()
        .map(|t| t.join().unwrap())
        .filter(|&ok| ok)
        .count();
    assert_eq!(accepted, 1, "first valid submit wins, the rest are refused");
    assert_eq!(ctx.take_shortlist().map(|v| v.len()), Some(1));
}
