//! One JSON-lines request inside the worker: parse, built-in methods (shutdown, memory), else
//! `pobai.rpc.dispatch(method, params)` with Lua errors mapped to RPC error codes.
use mlua::serde::{DeserializeOptions, SerializeOptions};
use mlua::{Function, Lua, LuaSerdeExt, Value};
use serde_json::Value as Json;

use super::rpc_protocol::{RpcRequest, RpcResponse};

/// Parse one request, call `pobai.rpc.dispatch(method, params)`, map Lua errors to RPC errors.
pub fn handle_line(lua: &Lua, dispatch: &Function, line: &str) -> (RpcResponse, bool) {
    let req: RpcRequest = match serde_json::from_str(line) {
        Ok(r) => r,
        Err(e) => {
            let id = serde_json::from_str::<Json>(line)
                .ok()
                .and_then(|v| v["id"].as_u64())
                .unwrap_or(0);
            return (RpcResponse::err(id, "parse", e.to_string()), false);
        }
    };
    if req.method == "shutdown" {
        return (RpcResponse::ok(req.id, Json::Bool(true)), true);
    }
    if req.method == "memory" {
        // Host-side: Lua cannot see process memory. Includes Lua heap size for leak checks.
        let mem = super::process_memory_usage::current_memory_usage();
        let lua_mb = lua.used_memory() as f64 / (1024.0 * 1024.0);
        return (
            RpcResponse::ok(
                req.id,
                serde_json::json!({ "rss_mb": mem.rss_mb, "peak_rss_mb": mem.peak_rss_mb, "lua_mb": lua_mb }),
            ),
            false,
        );
    }
    let to_lua = SerializeOptions::new()
        .serialize_none_to_null(false)
        .serialize_unit_to_null(false);
    let params = match lua.to_value_with(&req.params, to_lua) {
        Ok(p) => p,
        Err(e) => return (RpcResponse::err(req.id, "parse", e.to_string()), false),
    };
    let from_lua = DeserializeOptions::new()
        .deny_unsupported_types(false)
        .deny_recursive_tables(false);
    let result = dispatch
        .call::<Value>((req.method.as_str(), params))
        .and_then(|v| lua.from_value_with::<Json>(v, from_lua));
    match result {
        Ok(v) => (RpcResponse::ok(req.id, v), false),
        Err(e) => {
            let msg = e.to_string();
            // Lua raises "unknown_method: x" / "invalid_op: ..." for caller errors: return just that line.
            // worker_dirty first: it must never be downgraded to a caller error (review L4).
            for code in ["worker_dirty", "unknown_method", "invalid_op"] {
                if let Some(pos) = msg.find(&format!("{code}: ")) {
                    let rest = &msg[pos + code.len() + 2..];
                    return (
                        RpcResponse::err(req.id, code, rest.lines().next().unwrap_or(rest)),
                        false,
                    );
                }
            }
            (RpcResponse::err(req.id, "lua", msg), false)
        }
    }
}
