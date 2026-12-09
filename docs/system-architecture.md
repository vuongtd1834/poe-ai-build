# pob-ai System Architecture

Status: Phase 1 vertical slice implemented in `src-tauri/` (CLI only, no UI). Last updated 2026-12-09.
Scope of this doc: what the code does today. Planned app layers (Tauri, pool, MCP, UI) are in section 9.

## 1. Components

| Component | Location | Role |
|---|---|---|
| Entry point | `src-tauri/src/main.rs` | Worker branch first (`--pob-worker`); app UI not built yet |
| Worker child | `src-tauri/src/pob_worker/` | Sandboxed LuaJIT state running PoB, JSON-lines RPC on stdio |
| Worker parent | `pob_worker/worker_process.rs` | Spawn, hermetic env, typed calls, poison flag, drop cleanup |
| Data dump | `src-tauri/src/pob_data/` | `DataDump` types and the passive `TreeGraph` |
| Build engine | `src-tauri/src/build_engine/` | Skeleton: pathing, attributes, gems, rare templates, scoring |
| Optimizer | `src-tauri/src/optimizer/` | Greedy endgame loop over a `BuildSession` |
| Shortlist | `src-tauri/src/llm/` | Heuristic combo shortlist (`llmMode=off`) |
| Example CLI | `src-tauri/examples/vertical_slice_cli/` | End-to-end run, JSON on stdout |

Pinned PoB source: PoB-PoE2 v0.24.0, commit `473b801`. Dev only: root given by `--pob` or `POB_SRC_DIR`.

## 2. Worker Process Model

```
parent (CLI / app)                       child: same exe, --pob-worker
-----------------                        -----------------------------
create scratch dir (0700, parent-owned)
spawn: exe --pob-worker --pob-root R
       --user-dir S   env_clear + allow-list
stdin  ---- JSON request lines --------> read line -> dispatch -> Lua
stdout <--- JSON response lines --------- one response per request, same id
                                          stdout = protocol only (PoB logs -> stderr)
Drop: send shutdown (id 0), wait 2 s, kill; remove scratch dir
```

Boot sequence in the child (`worker_main.rs`):
1. Create sandboxed Lua state (`lua_sandbox.rs`), `set_current_dir(<PoB>/src)`.
2. Run `lua/headless_bridge.lua` (boots PoB `Launch.lua` and `Main`; devMode forced off; CI unset).
3. Run worker modules in order: `stats_summary`, `build_snapshot`, `attribute_switch`, `build_mutations`, `item_and_gem_mutations`, `eval_ops`, `data_dump`, `rpc_dispatch`.
4. `collectgarbage('setpause', 150)` (PoB default 400 gives ~660 MB RSS).
5. Write ready banner (response `id` 0): `{ready, pob_version, tree_version, startup_ms}`. On boot failure, write `startup_failed` with id 0 and exit.

Phase 1 limits: one worker, no pool, no timeouts or respawn policy (phase 3).

## 3. JSON-Lines RPC

Request: `{"id": <u64>, "method": "<name>", "params": {...}}`, one per line.
Response: `{"id": <u64>, "result": ...}` or `{"id": <u64>, "error": {"code", "message"}}`, one per line.
Ids: `0` is reserved for the banner and `shutdown`.

| Method | Params | Result | Notes |
|---|---|---|---|
| `ping` | none | `"pong"` | Liveness |
| `info` | none | class, ascendancy, level, points_used, points_available, ascendancy_points_used, ascendancy_points_available (8), allocated (node ids), attrs (`[{node, attr}]`), skill_groups, main_group, generation | Points budget = level - 1 + quest points + ExtraPoints, capped at the level-100 maximum |
| `new_build` | `class`, `ascendancy` (`""` = none), `level` (default 90) | stats | Invalidates calcFn before any change |
| `load_code` | `code` (PoB build code), `name`? | stats | Base64 decode, inflate (8 MiB cap), load XML |
| `export_code` | none | string | PoB build code (deflate + base64) |
| `calc` | none | stats | Current build totals |
| `commit_ops` | `ops`: BuildOp[] | stats | Applies for real; transactional (see 5) |
| `eval_ops` | `candidates`: BuildOp[][], `force_snapshot`? | `EvalResult[]` | Read-only; one result per candidate |
| `dump_data` | none | DataDump | Tree graph for the current class; gems with support compatibility (PoB skill-type matching) |
| `memory` | none | `{rss_mb, peak_rss_mb, lua_mb}` | Answered by the Rust loop, not Lua |
| `shutdown` | none | `true` | Ends the read loop; child exits |

Stats result (`StatsSummary`): `{dps, dps_source, stats{...}, warnings[...]}`.
`dps` is `FullDPS` when the main group has Full DPS and the value is > 0, else `CombinedDPS` (`dps_source` records which).

Eval result (`EvalResult`): `{path: "fast"|"snapshot", stats?, error?}`. A per-candidate error is inside the result and never fails the batch.

BuildOp (serde tag `op`, snake_case):

| `op` | Fields | Path |
|---|---|---|
| `alloc` | `nodes` (exact set), `attrs` (`[{node, attr}]`, required for attribute nodes) | fast |
| `dealloc` | `nodes` (exact set) | fast |
| `set_attr` | `node`, `attr` (`str`/`dex`/`int`) | fast |
| `set_item` | `slot`, `raw` (PoB item text) | fast (max one per op list) |
| `set_skill_group` | `index` (1-based; index = count + 1 appends), `gems` (`[{id?, name, level, quality?}]`), `main`, `include_in_full_dps` | snapshot |
| `set_config` | `var`, `value` | snapshot |
| `set_level` | `level` (clamped 1..100) | snapshot |

Node ops name exact node sets. The worker validates connectivity and never re-paths, so eval and commit see identical nodes.
Gems resolve by `id` (`data.gems` key) when given. Names repeat (Breach variants, Unleash), so an ambiguous name is rejected.

## 4. Error Codes

| Code | Raised by | Meaning | Worker after |
|---|---|---|---|
| `parse` | `worker_main.rs` | Request line is not valid JSON, or params do not convert | Usable |
| `unknown_method` | `rpc_dispatch.lua` | Method not in the table | Usable |
| `invalid_op` | `pobai.mut.fail` and caller checks (bad class, ascendancy, code, slot, gem, node, item text) | Caller input rejected | Usable; commit rolled back |
| `lua` | Any other Lua error | PoB or internal failure | Usable; commit rolled back |
| `worker_dirty` | Restore failed (`eval_ops.lua`) | Build state unknown | Poisoned; parent must respawn |
| `startup_failed` | `worker_main.rs` boot | Sandbox or PoB boot failed (id 0) | Child exits |

Parent-side errors (`WorkerError`, not on the wire): `Spawn`, `Io`, `Protocol` (id mismatch, bad line, closed stdout, poisoned), `Rpc{code, message}`.

Lua raises `invalid_op: ...` or `worker_dirty: ...` as message prefixes. `worker_main.rs` maps the prefix to the code and returns the rest of the first line.

## 5. Poisoning and Respawn Rule

- The parent checks the response id before reading `error`. A mismatch is a `Protocol` error, not a server error.
- `WorkerProcess.poisoned` is set after any `Protocol`/`Io` error and after `worker_dirty`.
- A poisoned worker fails every later call immediately with `Protocol("... respawn")`. The owner must drop it and spawn a new one.
- Not poisoned: `invalid_op`, `unknown_method`, `lua`, `parse` (the stream stays in sync), and per-candidate eval errors.
- Transactional commit: snapshot, apply; on error restore and re-raise. If restore itself fails, the worker raises `worker_dirty`.
- Known gap: the CLI does not respawn. After a poisoning error, every remaining combo in that run fails with the respawn message (phase 3 owns the policy).

## 6. Fast vs Snapshot Eval Paths

Routing (`build_ops.rs` `is_fast_path`, mirrored by `pobai.mut.fast_override`): fast when every op is `alloc`, `dealloc`, `set_attr`, or `set_item`, and there is at most one `set_item`. Otherwise snapshot. `force_snapshot` overrides routing (consistency tests only).

| Path | Mechanics | Cost (real endgame build, Linux, spike slice notes) |
|---|---|---|
| fast | `calcs.getMiscCalculator(build)` calcFn with override `{addNodes, removeNodes, repSlotName, repItem}`, `useFullDPS = true`. Attribute nodes are detached copies with the chosen attribute, so the live spec is not mutated. calcFn rebuilt lazily after `generation` changes | Batch 1: mean 6.1 ms, p95 11.8 ms. Batch 8: mean 4.6 ms |
| snapshot | Take undo states (spec, skills, items, config, level), apply, recalc, read stats, restore, recalc | Batch 1: mean 97.8 ms, p95 168.5 ms |
| commit | Snapshot, apply, recalc; on error restore; on success bump `generation` (invalidates calcFn) | Same as snapshot |

Invariants (covered by `tests/eval_ops_consistency_tests.rs` and `tests/worker_review_regression_tests.rs`):
- fast == snapshot == commit within relative diff 1e-9 for every fast op kind.
- Snapshot-routed ops (support swap, config, level) evaluate identically to a real commit.
- 300+ batched evals leave the committed build unchanged (no drift).
- A failed commit leaves the build fully restored.

Memory: ~490 MB worker RSS (peak 494 MB), Lua heap ~257 MB.

## 7. Sandbox and Hermetic Environment

PoB code is untrusted relative to the host. The sandbox is in-process (Lua level). OS-level sandboxing was rejected in audit A2.

| Area | Allowed | Denied (tests assert denial) |
|---|---|---|
| base | `load`/`loadstring` text only; `loadfile`/`dofile` via path policy | Bytecode (`\27`) in any loader |
| io | `open`, `lines` via policy; `write` to stderr | `io.popen`, stdin reads |
| os | `getenv` (hermetic map), `time`, `clock`, `date`, `difftime`, `remove`/`rename` in user dir | `os.execute`, `os.exit` |
| package | Preload plus sandboxed Lua searcher over fixed roots (`src/`, `runtime/lua/`) | `package.loadlib`, `package.cpath`, C modules |
| jit | `opt`, `version`, `status` | `jit.util`, `jit.profile`, `string.buffer` |
| global | `pcall`, tables, math, bit, string (no `string.dump`) | `ffi`, `debug`, network |

Host access goes through `__host` (inflate/deflate with 8 MiB cap, `now_ms`, log, path policy, make_dir). The bridge captures host functions as locals, then sets `__host = nil`. Path policy: read = PoB root; write = the parent-provided user dir only.

Hermetic environment (`worker_process.rs`, `worker_main.rs`):
- Parent calls `env_clear()`; only `PATH`, `TMPDIR`, `TMP`, `TEMP`, `SYSTEMROOT`, `WINDIR` pass through.
- `CI` unset in the child (ModCache loads, same as GUI). devMode forced off by wrapping `PLoadModule`.
- `io.read` is denied. The child reads only the RPC stdin.

Tests: `tests/lua_sandbox_escape_tests.rs` (9 tests) run offline; they assert each escape attempt is denied.

## 8. Parent-Owned Scratch Dir

- Parent creates `pob-worker-<pid>-<nanos hex>` under the OS temp dir with `create_dir` (fails if the path exists, so nothing is reused) and mode `0700` (Unix only; `#[cfg(unix)]`).
- Passed to the child as `--user-dir`. The parent deletes it on `Drop`, after shutdown or after a kill. A spawn failure also removes it.
- The child deletes its own dir only in standalone runs (no `--user-dir`).
- Windows: the code sets no ACL on the dir. Relies on the per-user temp dir. Verify in the Windows run (phase 0/1 open item).

## 9. Data Flow: Shortlist to Export

```
dump_data (worker)  ->  DataDump {tree, gems}
   |                         |
   |                  TreeGraph::new (pob_data/tree_graph.rs)
   v                         |
shortlist (llm/heuristic_shortlist.rs)
   pre-score per (ascendancy x main skill), skip tags/skill types that cannot be a damage main skill
   -> ComboSpec[] (top N, default 3)
   |
   v  run_combo (optimizer/combo_runner.rs), one combo at a time
build_skeleton (build_engine/skeleton_builder.rs)
   new_build(class, ascendancy, 90)
   plan_main_group (gem_planner.rs): main skill + <= 5 supports
   bossing_config_ops (enemyIsBoss = Pinnacle) + template_ops (static rare set)
   commit: main socket group flagged main + includeInFullDPS
   plan_tree (tree_pathing.rs): keystones + notables, then fill; ascendancy pass
   solve_attributes (attribute_solver.rs): cover ReqStr/ReqDex/ReqInt, flips via SetAttr
   |
   v  optimize (optimizer/greedy_optimizer.rs)
   per iteration: generate_moves (AttributeFix, TreeAdd, TreeSwap, SupportSwap)
     -> eval_ops batch -> best VALID candidate by absolute gain (scoring_profiles.rs)
     -> commit -> repeat until gain <= 0.005, 40 iterations, 2000 evals, 200 snapshot evals
   |
   v
export_code -> ComboResult {stats, code, notes, trace, timings}
```

Profiles: `bossing` (w_dps 1.0, w_ehp 0.5) and `balanced` (0.8, 0.8). Ascendancy points: 8. Endgame level: 90.

## 10. Planned (Not Built)

From `plans/261209-1053-pob-ai-build-analyzer/plan.md`. Not in code yet:
- Tauri desktop app, React UI (phases 2, 8).
- Worker pool, timeouts, respawn policy, Job Object / pgid cleanup (phase 3).
- Generalized engine and data dump, pinned PoB download with per-file SHA-1 (phases 2-4).
- Optimizer tiers, calibration, poe.ninja prices (phases 5-6).
- MCP server and Claude Code bridge, fail-closed (phase 7).

## 11. Open Items From Code Review (2026-12-09)

Source: `plans/261209-1053-pob-ai-build-analyzer/reports/code-reviewer-261209-phase-01-vertical-slice.md`.

| Item | State |
|---|---|
| H1 gem lookup by name | Fixed: `GemSpec.id`, ambiguous names rejected |
| H2 RPC desync not fatal | Fixed: id-first check, poison flag |
| M1 cache invalidation | Fixed: invalidate first; cache reset in `invalidate()` |
| M2 failed restore reported as candidate error | Fixed: `worker_dirty` |
| M3 level change skips config rebuild | Fixed: `set_level` rebuilds config |
| M4 no snapshot == commit test | Fixed: `snapshot_path_evals_match_real_commits` |
| M5 bench p95 over batch averages | Partial: per-candidate only for batch 1 |
| M6 scratch dir leak on kill | Fixed: parent-owned, removed on `Drop` |
| L1 NUL bytes pass path policy | Open (not found in code) |
| L2 eval path label on validation failure | Open |
| L3 no result-length check in optimizer | Open |
| L10 duplicated alloc-op builder | Fixed: `TreeGraph::alloc_op` |
| L4-L9, L11 | Open (phase 3/4/5 follow-ups) |

## Related
- [Codebase summary](./codebase-summary.md)
- [Code standards](./code-standards.md)
- [Deployment guide](./deployment-guide.md)
- [Development roadmap](./development-roadmap.md)
- [Project changelog](./project-changelog.md)
