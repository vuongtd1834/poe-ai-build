//! Phase 0 spike: run PathOfBuilding-PoE2 headless inside a restricted mlua/LuaJIT
//! state, calc one build, round-trip its build code, and benchmark the calc paths.
//! Prints one JSON report on stdout; PoB logging goes to stderr.
//!
//! Usage: pob-headless-spike [--pob DIR] [--fixture FILE.xml|FILE.code.txt]
//!                           [--iters N] [--ci VALUE|--no-ci] [--user-dir DIR]
//!                           [--profile light|heavy] [--gc-pause N]

mod eval_path_benchmark;
mod spike_cli_args;
mod lua_host_functions;
mod lua_restricted_stdlib;
#[cfg(test)]
mod lua_sandbox_escape_tests;
mod private_temp_dir;
mod process_memory_usage;

use std::time::Instant;

use mlua::chunk::ChunkMode;
use mlua::{Lua, Table, Value};
use serde_json::{json, Value as Json};

use spike_cli_args::{parse_args, synthetic_profile, Args};
use eval_path_benchmark::{bench_path, key_mismatch, max_relative_diff, spike_fn, table_to_stats, PATHS};
use lua_restricted_stdlib::{create_sandboxed_lua, lua_path, HermeticConfig};
use process_memory_usage::current_memory_usage;

const BRIDGE: &str = include_str!("../lua/headless_bridge.lua");
const PROBE: &str = include_str!("../lua/spike_probe.lua");
const EVAL_PATHS: &str = include_str!("../lua/spike_eval_paths.lua");
const ATTR_PROBE: &str = include_str!("../lua/spike_attribute_probe.lua");

fn run_chunk(lua: &Lua, src: &str, name: &str, arg: Value) -> mlua::Result<()> {
    lua.load(src).set_name(format!("@{name}")).set_mode(ChunkMode::Text).call::<()>(arg)
}

fn call_stats(lua: &Lua, name: &str) -> mlua::Result<eval_path_benchmark::Stats> {
    table_to_stats(spike_fn(lua, name)?.call::<Table>(())?)
}

fn to_json<T: mlua::IntoLua>(lua: &Lua, v: T) -> Json {
    serde_json::to_value(v.into_lua(lua).unwrap_or(Value::Nil)).unwrap_or(Json::Null)
}

fn run(args: Args) -> Result<Json, Box<dyn std::error::Error>> {
    let owns_user_dir = args.user_dir.is_none();
    let user_dir = match args.user_dir.clone() {
        Some(d) => {
            std::fs::create_dir_all(&d)?;
            d
        }
        None => private_temp_dir::create_private_temp_dir()?,
    };
    let user_dir = user_dir.canonicalize()?;
    let result = run_in(&args, &user_dir);
    if owns_user_dir {
        let _ = std::fs::remove_dir_all(&user_dir);
    }
    result
}

fn run_in(args: &Args, user_dir: &std::path::Path) -> Result<Json, Box<dyn std::error::Error>> {
    let pob_root = args.pob.canonicalize()?;
    let user_dir = user_dir.to_path_buf();
    let fixture_text = args.fixture.as_ref().map(std::fs::read_to_string).transpose()?;
    std::env::set_current_dir(pob_root.join("src"))?;

    let t0 = Instant::now();
    let cfg = HermeticConfig { pob_root: &pob_root, user_dir: &user_dir, ci: args.ci.clone() };
    let lua = create_sandboxed_lua(&cfg)?;
    let bridge_cfg = lua.create_table()?;
    bridge_cfg.set("script_path", lua_path(&pob_root.join("src")))?;
    bridge_cfg.set("runtime_path", lua_path(&pob_root.join("runtime")))?;
    bridge_cfg.set("user_path", lua_path(&user_dir))?;
    bridge_cfg.set("ci", args.ci.clone())?;
    run_chunk(&lua, BRIDGE, "headless_bridge.lua", Value::Table(bridge_cfg))?;
    run_chunk(&lua, PROBE, "spike_probe.lua", Value::Nil)?;
    run_chunk(&lua, EVAL_PATHS, "spike_eval_paths.lua", Value::Nil)?;
    run_chunk(&lua, ATTR_PROBE, "spike_attribute_probe.lua", Value::Nil)?;
    // Launch.lua sets setpause 400 (GUI-friendly, memory hungry); workers may tighten it.
    if let Some(p) = args.gc_pause {
        lua.load(format!("collectgarbage('setpause', {p})")).exec()?;
    }
    let startup_ms = t0.elapsed().as_secs_f64() * 1000.0;
    let mem_after_startup = current_memory_usage();

    // Load fixture (XML or build code) or the synthetic Sorceress build.
    let t1 = Instant::now();
    let fixture_kind = match &fixture_text {
        Some(text) if text.trim_start().starts_with('<') => {
            spike_fn(&lua, "load_xml")?.call::<()>(text.as_str())?;
            "xml"
        }
        Some(code) => {
            let xml: String = spike_fn(&lua, "decode_code")?.call(code.trim())?;
            spike_fn(&lua, "load_xml")?.call::<()>(xml)?;
            "code"
        }
        None => {
            let (nodes, skills) = synthetic_profile(&args.profile)?;
            spike_fn(&lua, "setup_synthetic")?.call::<()>(("Sorceress", "Stormweaver", skills, nodes))?;
            "synthetic"
        }
    };
    let load_ms = t1.elapsed().as_secs_f64() * 1000.0;
    let info = to_json(&lua, spike_fn(&lua, "info")?.call::<Table>(())?);
    let base_stats = call_stats(&lua, "main_stats")?;
    let dps_keys: String = spike_fn(&lua, "dps_keys")?.call(())?;

    // Build code round-trip: export -> decode -> reload -> identical stats.
    let code: String = spike_fn(&lua, "export_code")?.call(())?;
    let xml: String = spike_fn(&lua, "decode_code")?.call(code.as_str())?;
    spike_fn(&lua, "load_xml")?.call::<()>(xml)?;
    let rt_stats = call_stats(&lua, "main_stats")?;
    let (rt_diff, rt_key) = max_relative_diff(&base_stats, &rt_stats);

    // Bench the 3 paths on the same node toggle and cross-check their numbers.
    // The bench delta is chosen so it changes at least one stat (non-vacuous agreement);
    // after every path the base build must be intact.
    let (bench_node, bench_path_len, bench_rank): (i64, i64, i64) = spike_fn(&lua, "pick_bench_node")?.call(())?;
    spike_fn(&lua, "prepare_misc")?.call::<()>(())?;
    let base_intact = spike_fn(&lua, "base_intact")?;
    let mut timings = Vec::new();
    let mut intact = Vec::new();
    for (label, f) in PATHS {
        timings.push(bench_path(&lua, label, f, args.iters)?);
        intact.push(json!({ "path": label, "base_intact": base_intact.call::<bool>(())? }));
    }
    let reference = &timings[0].stats;
    let (delta_vs_base, delta_key) = max_relative_diff(&rt_stats, reference);
    let agreement: Vec<Json> = timings
        .iter()
        .map(|t| {
            let (d, k) = max_relative_diff(reference, &t.stats);
            json!({ "path": t.path, "max_rel_diff_vs_path1": d, "worst_key": k,
                    "keys_not_in_both": key_mismatch(reference, &t.stats) })
        })
        .collect();

    let attr_override = to_json(&lua, spike_fn(&lua, "attribute_override_probe")?.call::<Table>(())?);
    let attr_probe = to_json(&lua, spike_fn(&lua, "attribute_probe")?.call::<Table>(())?);
    let denials = to_json(&lua, lua.globals().get::<Table>("__sandbox_denials")?);

    Ok(json!({
        "fixture_kind": fixture_kind,
        "ci": args.ci,
        "profile": if fixture_kind == "synthetic" { Some(args.profile.as_str()) } else { None },
        "gc_pause": args.gc_pause,
        "startup_ms": startup_ms,
        "fixture_load_ms": load_ms,
        "build": info,
        "base_stats": base_stats,
        "dps_keys": dps_keys,
        "code_roundtrip": { "code_len": code.len(), "code_prefix": &code[..code.len().min(12)],
                            "max_rel_diff": rt_diff, "worst_key": rt_key, "code": code },
        "bench_node": bench_node,
        "bench_path_len": bench_path_len,
        "bench_candidate_rank": bench_rank,
        "bench_delta_vs_base": { "max_rel_diff": delta_vs_base, "key": delta_key },
        "base_intact_after_path": intact,
        "timings": timings,
        "path_agreement": agreement,
        "attribute_probe": attr_probe,
        "attribute_override_probe": attr_override,
        "memory": { "after_startup": mem_after_startup, "end": current_memory_usage(),
                    "lua_used_mb": lua.used_memory() as f64 / (1024.0 * 1024.0) },
        "sandbox_denials": denials,
    }))
}

fn main() {
    let args = match parse_args() {
        Ok(a) => a,
        Err(e) => {
            eprintln!("error: {e}");
            std::process::exit(2);
        }
    };
    match run(args) {
        Ok(report) => println!("{}", serde_json::to_string_pretty(&report).unwrap_or_default()),
        Err(e) => {
            eprintln!("spike failed: {e}");
            std::process::exit(1);
        }
    }
}
