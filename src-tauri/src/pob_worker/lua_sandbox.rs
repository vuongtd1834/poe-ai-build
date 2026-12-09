//! Restricted LuaJIT state for running PoB (audit A2).
//!
//! Loaded libs: base, table, string, math, bit, io, os, package, jit. Never loaded:
//! ffi, debug. mlua safe mode drops C module loaders. Then `sandbox_prelude.lua`
//! narrows io/os/jit/load* before the first line of PoB code runs.

use std::collections::BTreeMap;
use std::path::Path;

use mlua::chunk::ChunkMode;
use mlua::{Lua, LuaOptions, Result as LuaResult, StdLib};

use super::lua_host_functions::{register_host_functions, PathPolicy};

const SANDBOX_PRELUDE: &str = include_str!("lua/sandbox_prelude.lua");

/// Everything that makes a worker run reproducible: same inputs, same numbers.
pub struct HermeticConfig<'a> {
    pub pob_root: &'a Path,
    pub user_dir: &'a Path,
    /// Value for `os.getenv("CI")`; `None` means unset (ModCache is loaded).
    pub ci: Option<String>,
}

/// Path string for Lua: forward slashes, no Windows verbatim prefix (`\\?\` or
/// `\\?\UNC\`), which would break once PoB appends `/`-separated parts.
pub fn lua_path(p: &Path) -> String {
    let s = p.to_string_lossy().replace('\\', "/");
    if let Some(unc) = s.strip_prefix("//?/UNC/") {
        return format!("//{unc}");
    }
    s.strip_prefix("//?/").map(str::to_string).unwrap_or(s)
}

/// Std libs PoB actually needs; FFI and DEBUG stay out (safe `new_with` refuses them anyway).
fn allowed_libs() -> StdLib {
    StdLib::TABLE
        | StdLib::STRING
        | StdLib::MATH
        | StdLib::BIT
        | StdLib::IO
        | StdLib::OS
        | StdLib::PACKAGE
        | StdLib::JIT
}

/// Build the sandboxed Lua state with host functions and the prelude applied.
pub fn create_sandboxed_lua(cfg: &HermeticConfig) -> LuaResult<Lua> {
    let lua = Lua::new_with(allowed_libs(), LuaOptions::default())?;

    let policy = PathPolicy {
        read_roots: vec![cfg.pob_root.to_path_buf()],
        write_roots: vec![cfg.user_dir.to_path_buf()],
    };
    register_host_functions(&lua, policy)?;

    let root = lua_path(cfg.pob_root);
    let package_path = [
        format!("{root}/src/?.lua"),
        format!("{root}/runtime/lua/?.lua"),
        format!("{root}/runtime/lua/?/init.lua"),
    ]
    .join(";");

    let mut env = BTreeMap::new();
    if let Some(ci) = &cfg.ci {
        env.insert("CI".to_string(), ci.clone());
    }

    let prelude_cfg = lua.create_table()?;
    prelude_cfg.set("env", lua.create_table_from(env)?)?;
    prelude_cfg.set("package_path", package_path)?;

    lua.load(SANDBOX_PRELUDE)
        .set_name("@sandbox_prelude.lua")
        .set_mode(ChunkMode::Text)
        .call::<()>(prelude_cfg)?;
    Ok(lua)
}
