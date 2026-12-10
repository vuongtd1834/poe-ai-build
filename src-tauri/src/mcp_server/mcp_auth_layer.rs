//! Request gate for the loopback MCP server (audit A4), applied to the whole router including
//! the fallback: exact loopback Host with our port, no Origin (blocks browser pages doing DNS
//! rebinding or cross-site POSTs), and the session's bearer token compared in constant time.
//! A revoked session rejects everything.

use axum::http::{header, HeaderMap, StatusCode};
use subtle::ConstantTimeEq;

/// Generate a 256-bit random token (hex).
pub fn new_token() -> Result<String, String> {
    let mut b = [0u8; 32];
    getrandom::fill(&mut b).map_err(|e| e.to_string())?;
    Ok(b.iter().map(|x| format!("{x:02x}")).collect())
}

fn host_ok(headers: &HeaderMap, port: u16) -> bool {
    let Some(host) = headers.get(header::HOST).and_then(|h| h.to_str().ok()) else {
        return false;
    };
    ["127.0.0.1", "localhost", "[::1]"]
        .iter()
        .any(|h| host == format!("{h}:{port}"))
}

fn bearer_ok(headers: &HeaderMap, token: &str) -> bool {
    let Some(v) = headers
        .get(header::AUTHORIZATION)
        .and_then(|h| h.to_str().ok())
        .and_then(|v| v.strip_prefix("Bearer "))
    else {
        return false;
    };
    // Lengths are public (fixed 64 hex chars); content compared in constant time.
    v.len() == token.len() && bool::from(v.as_bytes().ct_eq(token.as_bytes()))
}

/// `Err(status)` for any request that must not reach a handler.
pub fn check_request(
    headers: &HeaderMap,
    token: &str,
    port: u16,
    revoked: bool,
) -> Result<(), StatusCode> {
    if !host_ok(headers, port) || headers.contains_key(header::ORIGIN) {
        return Err(StatusCode::FORBIDDEN);
    }
    if revoked || token.is_empty() || !bearer_ok(headers, token) {
        return Err(StatusCode::UNAUTHORIZED);
    }
    Ok(())
}
