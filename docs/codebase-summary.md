# pob-ai Codebase Summary

Module map for the Phase 1 vertical slice. Built by reading the source on 2026-12-09. The repomix compaction was not generated in this run (tool unavailable). LOC counts are code lines per file at that date.

## Repository Layout

| Path | Purpose |
|---|---|
| `src-tauri/` | Rust crate `pob-ai` (lib `pob_ai`, bin `pob-ai`). Phase 1 code |
| `src-tauri/src/pob_worker/` | Sandboxed PoB worker: parent process handle, RPC, Lua modules |
| `src-tauri/src/pob_data/` | Data dump types and passive tree graph |
| `src-tauri/src/build_engine/` | Skeleton build: tree, attributes, gems, rare templates, scoring |
| `src-tauri/src/optimizer/` | Greedy endgame optimizer and combo runner |
| `src-tauri/src/llm/` | Heuristic combo shortlist (Claude bridge arrives in phase 7) |
| `src-tauri/examples/vertical_slice_cli/` | CLI: shortlist, optimize, export; `--bench` |
| `src-tauri/tests/` | Integration tests; fixtures under `tests/fixtures/pob/473b801/` |
| `spike/pob-headless-spike/` | Phase 0 spike (throwaway). Holds the pinned PoB checkout (`pob-src/`, gitignored) |
| `.github/workflows/spike-windows.yml` | Windows spike CI (manual dispatch) |
| `docs/` | Project docs |
| `plans/` | Plans and reports |

## Module Map: `src-tauri/src/`

| File | LOC | Role |
|---|---|---|
| `main.rs` | 10 | Binary entry. Worker branch first; otherwise exits (app not built yet) |
| `lib.rs` | 10 | Declares `build_engine`, `llm`, `optimizer`, `pob_data`, `pob_worker` |
| **pob_worker/** | | |
| `mod.rs` | 14 | Module list; `WORKER_FLAG = "--pob-worker"` |
| `worker_main.rs` | 186 | Child: boots PoB, serves JSON-lines RPC, maps Lua errors to codes |
| `worker_process.rs` | 203 | Parent handle: spawn, env allow-list, `call`, typed wrappers, poison flag, `Drop` |
| `rpc_protocol.rs` | 117 | Wire types: request, response, error, `ReadyInfo`, `StatsSummary`, `EvalResult`, `lua_list` |
| `build_ops.rs` | 120 | `BuildOp`, `GemSpec`, `Attr`, fast/snapshot routing (`is_fast_path`) |
| `lua_sandbox.rs` | 79 | Creates the restricted LuaJIT state; `HermeticConfig`; `lua_path` |
| `lua_host_functions.rs` | 194 | `__host` functions: inflate/deflate (8 MiB cap), clock, log, path policy |
| `worker_scratch_dir.rs` | 18 | Creates the private 0700 scratch dir (parent-owned) |
| `process_memory_usage.rs` | 56 | RSS and peak RSS for the `memory` method (Linux, Windows) |
| **pob_worker/lua/** | | Loaded in this order by `worker_main.rs`; each sets `pobai.<ns>` |
| `sandbox_prelude.lua` | 144 | Narrows io/os/jit/package/load; text-only chunks; runs first |
| `headless_bridge.lua` | 82 | Boots PoB `Launch.lua`/`Main`; devMode off; drops `__host` |
| `stats_summary.lua` | 63 | `pobai.stats`: main stats, DPS key choice, warnings |
| `build_snapshot.lua` | 34 | `pobai.snap`: take/restore undo states, `set_level`, `recalc` |
| `attribute_switch.lua` | 50 | `pobai.attr`: detached attribute nodes for fast evals; cache reset |
| `build_mutations.lua` | 152 | `pobai.mut`: apply ops to the live build; `fast_override`; connectivity check |
| `item_and_gem_mutations.lua` | 62 | `pobai.gear`: strict item parse, skill group apply, gem id resolution |
| `eval_ops.lua` | 91 | `pobai.eval`: fast/snapshot eval, transactional commit, `worker_dirty` |
| `data_dump.lua` | 113 | `pobai.dump`: tree nodes, classes, gems with support compatibility |
| `rpc_dispatch.lua` | 93 | `pobai.rpc`: method table (`ping`, `info`, `new_build`, ...) |
| **pob_data/** | | |
| `mod.rs` | 5 | Module list |
| `data_dump_types.rs` | 129 | `DataDump`, `TreeDump`, `TreeNode`, `ClassInfo`, `GemInfo`, `BuildInfo` |
| `tree_graph.rs` | 189 | `TreeGraph`: adjacency, reach, connectivity, removable leaves, `alloc_op` |
| **build_engine/** | | |
| `mod.rs` | 11 | Module list |
| `combo_types.rs` | 66 | `ComboSpec`, `ComboSource`, `Defence`; `make_id` |
| `skeleton_builder.rs` | 113 | `build_skeleton`: new build, gems, config, template, tree, attributes |
| `tree_pathing.rs` | 94 | `plan_tree`: path to targets, fill within budget |
| `attribute_solver.rs` | 95 | `solve_attributes`: cover ReqStr/ReqDex/ReqInt with attribute flips |
| `gem_planner.rs` | 104 | `plan_main_group`: main skill plus supports (<= 5) |
| `node_valuation.rs` | 99 | `NodeValuation::for_combo`: per-node value for pathing |
| `scoring_profiles.rs` | 94 | `ScoringProfile` (`bossing`, `balanced`), `score`, `is_valid`, `shortfall` |
| `rare_item_templates.rs` | 67 | Loads `data/rare-item-templates.json`; `template_ops` |
| `data/rare-item-templates.json` | n/a | Static rare item text for the pilot archetype (user GUI check pending) |
| **optimizer/** | | |
| `mod.rs` | 6 | Module list |
| `build_session.rs` | 55 | `BuildSession` trait (implemented by `WorkerProcess`); `EngineError` |
| `move_generator.rs` | 160 | `MoveKind` (AttributeFix, TreeAdd, TreeSwap, SupportSwap); candidate ops |
| `greedy_optimizer.rs` | 129 | `optimize`: one batched eval per iteration, absolute-gain acceptance |
| `combo_runner.rs` | 78 | `run_combo`: skeleton, optimize, export code; `ComboResult` |
| **llm/** | | |
| `mod.rs` | 4 | Module list |
| `heuristic_shortlist.rs` | 137 | `shortlist`, `damage_tags`: pre-score and filter main skills |

## Examples and Tests

| File | LOC | Role |
|---|---|---|
| `examples/vertical_slice_cli/main.rs` | 124 | CLI args, shortlist, run combos, JSON output |
| `examples/vertical_slice_cli/vertical_slice_bench.rs` | 80 | `--bench`: fast and snapshot timings per candidate |
| `tests/common/mod.rs` | 48 | `pob_root()` from `POB_SRC_DIR` or spike checkout; `spawn_worker()` |
| `tests/lua_sandbox_escape_tests.rs` | 135 | 9 offline sandbox denial tests |
| `tests/eval_ops_consistency_tests.rs` | 148 | fast == snapshot == commit; no drift over 300 evals |
| `tests/greedy_optimizer_tests.rs` | 267 | Optimizer with a fake session (no PoB) |
| `tests/worker_review_regression_tests.rs` | 87 | Duplicate gem names, snapshot == commit, poison and scratch cleanup |
| `tests/vertical_slice_golden_tests.rs` | 65 | Template lines parse in PoB; slice determinism (needs PoB) |
| `tests/zlib_code_roundtrip_tests.rs` | 47 | Pinned fixture codes reproduce stats; export round trip (needs PoB) |
| `tests/fixtures/pob/473b801/` | n/a | Synthetic Sorceress fixtures (`.code.txt`, `.expected.json`) |

Test totals (2026-12-09): 43 pass, clippy clean (tester and reviewer reports).

## Key Dependencies (`src-tauri/Cargo.toml`)

| Crate | Use |
|---|---|
| `mlua` 0.12 (`luajit`, `vendored`, `serde`) | LuaJIT built from source; Rust <-> Lua values |
| `flate2` 1.1 | zlib for PoB build codes (pure Rust backend) |
| `serde`, `serde_json`, `thiserror` | RPC types, errors |
| `windows-sys` (Windows only) | Process memory query |

## Related
- [System architecture](./system-architecture.md)
- [Code standards](./code-standards.md)
- [Project overview and PDR](./project-overview-pdr.md)
