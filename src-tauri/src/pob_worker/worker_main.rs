//! Worker child: boot PoB inside the sandbox, then serve JSON-lines RPC on stdio.
//!
//! Args (fixed, set by `worker_process`): `--pob-worker --pob-root <DIR>`.
//! Hermetic: `CI` unset (ModCache loaded, same as GUI), devMode forced off,
//! private scratch user dir deleted on exit, GC pause 150 (spike: ~490 MB peak).

use std::io::{BufRead, Write};
use std::path::{Path, PathBuf};
use std::time::Instant;

use mlua::chunk::ChunkMode;
use mlua::serde::{DeserializeOptions, SerializeOptions};
use mlua::{Function, Lua, LuaSerdeExt, Table, Value};
use serde_json::Value as Json;

use super::lua_sandbox::{create_sandboxed_lua, lua_path, HermeticConfig};
use super::rpc_protocol::{ReadyInfo, RpcRequest, RpcResponse};
use super::worker_scratch_dir::create_worker_scratch_dir;

/// Worker Lua modules, loaded in order after the bridge. Each extends the global `pobai` table.
const WORKER_MODULES: [(&str, &str); 8] = [
    ("stats_summary.lua", include_str!("lua/stats_summary.lua")),
    ("build_snapshot.lua", include_str!("lua/build_snapshot.lua")),
    ("attribute_switch.lua", include_str!("lua/attribute_switch.lua")),
    ("build_mutations.lua", include_str!("lua/build_mutations.lua")),
    ("item_and_gem_mutations.lua", include_str!("lua/item_and_gem_mutations.lua")),
    ("eval_ops.lua", include_str!("lua/eval_ops.lua")),
    ("data_dump.lua", include_str!("lua/data_dump.lua")),
    ("rpc_dispatch.lua", include_str!("lua/rpc_dispatch.lua")),
];
const BRIDGE: &str = include_str!("lua/headless_bridge.lua");
/// Launch.lua sets 400 (GUI default); 150 keeps peak RSS under the 700 MB budget.
const GC_PAUSE: u32 = 150;

/// Removes the scratch dir when the worker exits (normally or by error).
struct ScratchDir(PathBuf);
impl Drop for ScratchDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

pub fn run() -> i32 {
    let mut args = std::env::args().skip(2);
    let (mut pob_root, mut user_dir) = (None, None);
    while let Some(a) = args.next() {
        match a.as_str() {
            "--pob-root" => pob_root = args.next().map(PathBuf::from),
            // Parent-owned scratch dir (parent deletes it even if this process is killed).
            "--user-dir" => user_dir = args.next().map(PathBuf::from),
            other => {
                eprintln!("pob-worker: unknown argument {other}");
                return 2;
            }
        }
    }
    let Some(pob_root) = pob_root else {
        eprintln!("pob-worker: --pob-root is required");
        return 2;
    };
    match serve(&pob_root, user_dir) {
        Ok(()) => 0,
        Err(e) => {
            eprintln!("pob-worker: {e}");
            1
        }
    }
}

/// Create the sandbox, run the bridge (Launch.lua + Main init) and the worker modules.
pub fn boot_pob(pob_root: &Path, user_dir: &Path) -> Result<(Lua, ReadyInfo), Box<dyn std::error::Error>> {
    let started = Instant::now();
    let pob_root = pob_root.canonicalize()?;
    std::env::set_current_dir(pob_root.join("src"))?;
    let lua = create_sandboxed_lua(&HermeticConfig { pob_root: &pob_root, user_dir, ci: None })?;

    let cfg = lua.create_table()?;
    cfg.set("script_path", lua_path(&pob_root.join("src")))?;
    cfg.set("runtime_path", lua_path(&pob_root.join("runtime")))?;
    cfg.set("user_path", lua_path(user_dir))?;
    run_chunk(&lua, BRIDGE, "headless_bridge.lua", Value::Table(cfg))?;

    let ns = lua.create_table()?;
    ns.set("array_mt", lua.array_metatable())?;
    lua.globals().set("pobai", ns)?;
    for (name, src) in WORKER_MODULES {
        run_chunk(&lua, src, name, Value::Nil)?;
    }
    lua.load(format!("collectgarbage('setpause', {GC_PAUSE})")).exec()?;

    let info: Table = lua.load("return pobai.rpc.version_info()").eval()?;
    let ready = ReadyInfo {
        ready: true,
        pob_version: info.get("pob_version")?,
        tree_version: info.get("tree_version")?,
        startup_ms: started.elapsed().as_secs_f64() * 1000.0,
    };
    Ok((lua, ready))
}

fn run_chunk(lua: &Lua, src: &str, name: &str, arg: Value) -> mlua::Result<()> {
    lua.load(src).set_name(format!("@{name}")).set_mode(ChunkMode::Text).call::<()>(arg)
}

fn serve(pob_root: &Path, user_dir: Option<PathBuf>) -> Result<(), Box<dyn std::error::Error>> {
    // Standalone runs own (and delete) their scratch dir; spawned workers use the parent's.
    let owned = match user_dir {
        Some(_) => None,
        None => Some(ScratchDir(create_worker_scratch_dir()?.canonicalize()?)),
    };
    let user_dir = match (&owned, user_dir) {
        (Some(s), _) => s.0.clone(),
        (None, Some(d)) => d.canonicalize()?,
        (None, None) => unreachable!("one of the two is always set"),
    };
    let mut out = std::io::stdout().lock();
    let (lua, ready) = match boot_pob(pob_root, &user_dir) {
        Ok(v) => v,
        Err(e) => {
            let resp = RpcResponse::err(0, "startup_failed", e.to_string());
            writeln!(out, "{}", serde_json::to_string(&resp)?)?;
            out.flush()?;
            return Err(e);
        }
    };
    writeln!(out, "{}", serde_json::to_string(&RpcResponse::ok(0, serde_json::to_value(&ready)?))?)?;
    out.flush()?;

    let dispatch: Function = lua.load("return pobai.rpc.dispatch").eval()?;
    for line in std::io::stdin().lock().lines() {
        let line = line?;
        if line.trim().is_empty() {
            continue;
        }
        let (resp, shutdown) = handle_line(&lua, &dispatch, &line);
        writeln!(out, "{}", serde_json::to_string(&resp)?)?;
        out.flush()?;
        if shutdown {
            break;
        }
    }
    Ok(())
}

/// Parse one request, call `pobai.rpc.dispatch(method, params)`, map Lua errors to RPC errors.
pub fn handle_line(lua: &Lua, dispatch: &Function, line: &str) -> (RpcResponse, bool) {
    let req: RpcRequest = match serde_json::from_str(line) {
        Ok(r) => r,
        Err(e) => {
            let id = serde_json::from_str::<Json>(line).ok().and_then(|v| v["id"].as_u64()).unwrap_or(0);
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
        return (RpcResponse::ok(req.id, serde_json::json!({ "rss_mb": mem.rss_mb, "peak_rss_mb": mem.peak_rss_mb, "lua_mb": lua_mb })), false);
    }
    let to_lua = SerializeOptions::new().serialize_none_to_null(false).serialize_unit_to_null(false);
    let params = match lua.to_value_with(&req.params, to_lua) {
        Ok(p) => p,
        Err(e) => return (RpcResponse::err(req.id, "parse", e.to_string()), false),
    };
    let from_lua = DeserializeOptions::new().deny_unsupported_types(false).deny_recursive_tables(false);
    let result = dispatch
        .call::<Value>((req.method.as_str(), params))
        .and_then(|v| lua.from_value_with::<Json>(v, from_lua));
    match result {
        Ok(v) => (RpcResponse::ok(req.id, v), false),
        Err(e) => {
            let msg = e.to_string();
            // Lua raises "unknown_method: x" / "invalid_op: ..." for caller errors: return just that line.
            for code in ["unknown_method", "invalid_op", "worker_dirty"] {
                if let Some(pos) = msg.find(&format!("{code}: ")) {
                    let rest = &msg[pos + code.len() + 2..];
                    return (RpcResponse::err(req.id, code, rest.lines().next().unwrap_or(rest)), false);
                }
            }
            (RpcResponse::err(req.id, "lua", msg), false)
        }
    }
}
