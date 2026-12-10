# pob-ai System Architecture

Status: Phases 1-8 implemented locally in `src-tauri/` (Rust) and `src/` (React). Phase 9 (docs, CI, portable release) in progress. Last updated 2026-12-10.
Scope: what the code does today. Items not yet built are listed in section 20.

## 1. Components

| Component | Location | Role |
|---|---|---|
| App entry | `src-tauri/src/main.rs`, `lib.rs` | Worker branch first (`--pob-worker`); otherwise Tauri app (`lib::run`) |
| Tauri commands | `src-tauri/src/commands/` | Thin IPC wrappers over services (section 17) |
| Analysis service | `src-tauri/src/analysis/` | One analysis at a time: lease PoB, pool, dump, cache, orchestrate |
| Worker child | `src-tauri/src/pob_worker/` | Sandboxed LuaJIT state running PoB, JSON-lines RPC on stdio |
| Worker pool | `pob_worker/worker_pool*.rs`, `pool_sizing.rs` | Up to 8 workers of one `JobEnv`, spawn circuit breaker, leases |
| PoB source | `src-tauri/src/pob_source/` | Pinned PoB download, manifest verification, version store, leases |
| Data dump | `src-tauri/src/pob_data/` | `DataDump` types, dump cache, passive `TreeGraph` |
| Build engine | `src-tauri/src/build_engine/` | Combo enumeration, skeleton build, pathing, attributes, gems, rare kits, scoring |
| Optimizer | `src-tauri/src/optimizer/` | Per-combo stages, successive halving, greedy endgame, tiers, ranking |
| LLM bridge | `src-tauri/src/llm/` | Claude Code CLI sessions, isolation, shortlist and explanation prompts |
| MCP server | `src-tauri/src/mcp_server/` | Per-session loopback MCP endpoint the CLI calls back into |
| League context | `src-tauri/src/league/` | Data diff against baseline, patch notes store |
| Price | `src-tauri/src/price/` | poe.ninja unique prices with memory and disk cache |
| Trade | `src-tauri/src/trade/` | trade2 leagues list only |
| Rate limit | `src-tauri/src/rate_limit/` | Header-driven limiter for outbound trade requests |
| Settings | `src-tauri/src/settings/` | `settings.json` model and store |
| Frontend | `src/` | React + TypeScript UI (section 19) |
| CLI example | `src-tauri/examples/vertical_slice_cli/` | End-to-end run, JSON on stdout (dev tool) |

Dev only: PoB root given by `--pob` or `POB_SRC_DIR`. Never a user setting.

## 2. Data Directory

App data lives under the OS app-data dir, `pob-ai` subfolder (`app_paths.rs`).

| Path | Content |
|---|---|
| `settings.json` | `language` (`en`/`vi`), `league`, `claudePath` (user-confirmed), `llmEnabled` |
| `pob/` | Installed PoB versions, `state.json` {current, previous, baselines} (section 11) |
| `analyses/` | Finished analyses `<key>.json` and checkpoints `<key>.partial.json` (section 17) |
| `patch-notes/` | User-pasted patch notes per league, capped at 50 000 chars |
| `llm-sessions/` | Per-session temp dirs for Claude CLI (system prompt, settings, empty cwd), removed after each session |

## 3. Worker Process Model

```
parent (app / CLI)                       child: same exe, --pob-worker
-----------------                        -----------------------------
create scratch dir (0700, parent-owned)
spawn: exe --pob-worker --pob-root R
       --user-dir S   env_clear + allow-list
stdin  ---- JSON request lines --------> read line -> dispatch -> Lua
stdout <--- JSON response lines --------- one response per request, same id
                                          stdout = protocol only (PoB logs -> stderr)
Drop: send shutdown (id 0), wait 2 s, kill (whole tree); remove scratch dir
```

Boot sequence in the child (`worker_main.rs`):
1. Create sandboxed Lua state (`lua_sandbox.rs`), `set_current_dir(<PoB>/src)`.
2. Run `lua/headless_bridge.lua` (boots PoB `Launch.lua` and `Main`; devMode forced off; CI unset).
3. Run worker modules in order: `stats_summary`, `build_snapshot`, `attribute_switch`, `build_mutations`, `item_and_gem_mutations`, `eval_ops`, `data_dump`, `rpc_dispatch`.
4. `collectgarbage('setpause', 150)` (PoB default 400 gives ~660 MB RSS).
5. Write ready banner (response `id` 0): `{ready, pob_version, tree_version, startup_ms}`. On boot failure, write `startup_failed` with id 0 and exit.

## 4. JSON-Lines RPC

Request: `{"id": <u64>, "method": "<name>", "params": {...}}`, one per line.
Response: `{"id": <u64>, "result": ...}` or `{"id": <u64>, "error": {"code", "message"}}`, one per line.
Ids: `0` is reserved for the banner and `shutdown`.

| Method | Params | Result | Notes |
|---|---|---|---|
| `ping` | none | `"pong"` | Liveness |
| `info` | none | class, ascendancy, level, points and ascendancy points used/available, allocated nodes, attrs, skill groups, main group, generation | Points budget = level - 1 + quest points + ExtraPoints, capped at the level-100 maximum |
| `new_build` | `class`, `ascendancy` (`""` = none), `level` (default 90) | stats | Invalidates calcFn before any change |
| `load_code` | `code` (PoB build code), `name`? | stats | Base64 decode, inflate (8 MiB cap), load XML |
| `export_code` | none | string | PoB build code (deflate + base64) |
| `calc` | none | stats | Current build totals |
| `commit_ops` | `ops`: BuildOp[] | stats | Applies for real; transactional (section 7) |
| `eval_ops` | `candidates`: BuildOp[][], `force_snapshot`? | `EvalResult[]` | Read-only; one result per candidate |
| `dump_data` | none | DataDump | Tree graph for the current class; gems with support compatibility (PoB skill-type matching) |
| `memory` | none | `{rss_mb, peak_rss_mb, lua_mb}` | Answered by the Rust loop, not Lua |
| `shutdown` | none | `true` | Ends the read loop; child exits |

Stats result (`StatsSummary`): `{dps, dps_source, stats{...}, warnings[...]}`.
`dps` is `FullDPS` when the main group has Full DPS and the value is > 0, else `CombinedDPS` (`dps_source` records which).

Eval result (`EvalResult`): `{path: "fast"|"snapshot", stats?, error?}`. A per-candidate error stays inside the result and never fails the batch.

BuildOp (serde tag `op`, snake_case):

| `op` | Fields | Path |
|---|---|---|
| `alloc` | `nodes` (exact set), `attrs` (`[{node, attr}]`, required for attribute nodes) | fast |
| `dealloc` | `nodes` (exact set) | fast |
| `set_attr` | `node`, `attr` (`str`/`dex`/`int`) | fast |
| `set_item` | `slot`, `raw` (PoB item text) | fast (max one per op list) |
| `set_skill_group` | `index` (1-based; count + 1 appends), `gems` (`[{id?, name, level, quality?}]`), `main`, `include_in_full_dps` | snapshot |
| `set_config` | `var`, `value` | snapshot |
| `set_level` | `level` (clamped 1..100) | snapshot |

Node ops name exact node sets. The worker validates connectivity and never re-paths, so eval and commit see identical nodes.
Gems resolve by `id` (`data.gems` key) when given. Names repeat (Breach variants, Unleash), so an ambiguous name is rejected.

## 5. Error Codes

| Code | Raised by | Meaning | Worker after |
|---|---|---|---|
| `parse` | `worker_main.rs` | Request line is not valid JSON, or params do not convert | Usable |
| `unknown_method` | `rpc_dispatch.lua` | Method not in the table | Usable |
| `invalid_op` | `pobai.mut.fail` and caller checks | Caller input rejected | Usable; commit rolled back |
| `lua` | Any other Lua error | PoB or internal failure | Usable; commit rolled back |
| `worker_dirty` | Restore failed (`eval_ops.lua`) | Build state unknown | Poisoned; pool replaces it |
| `startup_failed` | `worker_main.rs` boot | Sandbox or PoB boot failed (id 0) | Child exits |

Parent-side errors (`WorkerError`, not on the wire): `Spawn`, `Io`, `Protocol` (id mismatch, bad line, closed stdout, poisoned), `Rpc{code, message}`.

Lua raises `invalid_op: ...` or `worker_dirty: ...` as message prefixes. `worker_main.rs` maps the prefix to the code and returns the rest of the first line.

## 6. Poisoning and Recovery

- The parent checks the response id before reading `error`. A mismatch is a `Protocol` error, not a server error.
- `WorkerProcess.poisoned` is set after any `Protocol`/`Io` error and after `worker_dirty`.
- A poisoned worker fails every later call with `Protocol("... respawn")`. The pool drops it; it is never returned to the idle list.
- Not poisoned: `invalid_op`, `unknown_method`, `lua`, `parse` (the stream stays in sync), and per-candidate eval errors.
- Transactional commit: snapshot, apply; on error restore and re-raise. If restore itself fails, the worker raises `worker_dirty`.
- Recovery is in the pool layer (section 10): a fresh worker replays the session's replay log (section 13.4), so a crash mid-combo costs one retry, not a failed run.

## 7. Fast vs Snapshot Eval Paths

Routing (`build_ops.rs` `is_fast_path`, mirrored by `pobai.mut.fast_override`): fast when every op is `alloc`, `dealloc`, `set_attr`, or `set_item`, and there is at most one `set_item`. Otherwise snapshot. `force_snapshot` overrides routing (consistency tests only).

| Path | Mechanics | Cost (real endgame build, Linux, phase 0/1 measurements) |
|---|---|---|
| fast | `calcs.getMiscCalculator(build)` calcFn with override `{addNodes, removeNodes, repSlotName, repItem}`, `useFullDPS = true`. Attribute nodes are detached copies with the chosen attribute, so the live spec is not mutated. calcFn rebuilt lazily after `generation` changes | Batch 1: mean 6.1 ms, p95 11.8 ms |
| snapshot | Take undo states (spec, skills, items, config, level), apply, recalc, read stats, restore, recalc | Batch 1: mean 97.8 ms, p95 168.5 ms |
| commit | Snapshot, apply, recalc; on error restore; on success bump `generation` (invalidates calcFn) | Same as snapshot |

Invariants (`tests/eval_ops_consistency_tests.rs`, `tests/worker_review_regression_tests.rs`):
- fast == snapshot == commit within relative diff 1e-9 for every fast op kind.
- Snapshot-routed ops (support swap, config, level) evaluate identically to a real commit.
- 300+ batched evals leave the committed build unchanged (no drift).
- A failed commit leaves the build fully restored.

Memory: ~490 MB worker RSS (peak 494 MB), Lua heap ~257 MB.

## 8. Sandbox and Hermetic Environment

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

Hermetic environment (`worker_process.rs`, `job_env.rs`, `worker_main.rs`):
- Parent calls `env_clear()`; only `PATH`, `TMPDIR`, `TMP`, `TEMP`, `SYSTEMROOT`, `WINDIR` pass through.
- `CI` unset in the child (ModCache loads, same as GUI). devMode forced off by wrapping `PLoadModule`.
- `io.read` is denied. The child reads only the RPC stdin.

Tests: `tests/lua_sandbox_escape_tests.rs` (9 tests) run offline; they assert each escape attempt is denied.

## 9. Scratch Dir and Process Tree Containment

- Parent creates `pob-worker-<pid>-<nanos hex>` under the OS temp dir with `create_dir` (fails if the path exists) and mode `0700` (Unix). Passed to the child as `--user-dir`. Removed on `Drop`, after shutdown or kill. A spawn failure also removes it.
- Unix: each worker leads its own process group. `kill_tree` signals the group. The worker's watchdog exits when its parent dies. `PR_SET_PDEATHSIG` is avoided on purpose (it fires when the spawning thread exits).
- Windows: every worker joins one process-wide Job Object with `KILL_ON_JOB_CLOSE`, so the OS kills all workers when the app exits or crashes. Per-process memory cap 2560 MiB (`WORKER_MEMORY_LIMIT_BYTES`).
- Windows: no explicit ACL on the scratch dir; relies on the per-user temp dir. Unverified until a Windows run.

## 10. Worker Pool

Source: `pob_worker/worker_pool.rs`, `worker_pool_lease.rs`, `pool_sizing.rs`, `circuit_breaker.rs`, `job_env.rs`.

| Rule | Value / behaviour |
|---|---|
| Size | `min(cores - 1, (available RAM - 2 GB) / 600 MB, 8)`, at least 1. Constants, not settings |
| Recycle | Worker replaced when RSS exceeds 1500 MB (`RECYCLE_RSS_MB`) |
| Environment | `JobEnv`: every worker of a job runs the same PoB version and root |
| Spawn | Numbered by generation; checked against the ready banner |
| Failure | Failed spawns back off; K failures in a window open the circuit breaker and the job fails with `startup_failed` |
| Lease | `PooledWorker` guard returns the worker on drop; poisoned or recycled workers are discarded |

`WorkerPool` backs `PooledBuildSession` (section 13.4), one session per pool slot.

## 11. PoB Source Install and Pinning

| Item | Detail |
|---|---|
| Pin | PoB-PoE2 v0.24.0, commit `473b801a0c64ab8d735f92077334e49134c4c8c5` (`pob_source/pob_pinned_refs.rs`). New pin = app update |
| Download | Codeload zip of the pinned commit, streamed to a temp file |
| Verify | Zip manifest SHA-256 compared to the compiled-in pin; per-file SHA-1 for manifest-listed engine files |
| Extract | Only manifest-listed engine files (no images); zip-slip safe extraction (`pob_zip_safe_extract.rs`) |
| Stage | Staging dir made read-only, then renamed into `<data>/pob/<version>/` |
| Store | `state.json` {current, previous, baselines}. Written atomically before any prune. Leased dirs never pruned |
| Locks | Installs refused with `Busy` while another install runs or a job holds a lease. Lock order: installing, then leases |
| Startup | Self-heal of the store on start |

Baselines: `baseline_for(league)` maps a league to its pinned PoB baseline for the data diff (section 14).

## 12. Build Engine (Generalized)

Source: `src-tauri/src/build_engine/`. Input is a `ComboSpec` (class, ascendancy, main damage skill, defence). Output is a committed skeleton build in the worker. Every name is validated against the data dump before use (audit A4).

### 12.1 Combo enumeration

`enumerate_combos.rs`: every (ascendancy x main damage skill x defence) a class can build with a weapon kit that has templates. Deterministic tag pre-score; `TOP_COMBOS = 60` kept. Element set: `lightning, cold, fire, chaos, physical`. `is_main_damage_skill` and `damage_tags` filter gems. The LLM or heuristic shortlist only selects from this list, never invents combos.

`ComboSpec` id: `class/ascendancy/main-skill/defence` (lowercase). `Defence`: `EnergyShield`, `Life`, `Evasion`, `Hybrid`.

### 12.2 Skeleton builder

`skeleton_builder.rs`, order of commits:

1. Class and level (`new_build`, level 90 for endgame).
2. Config preset (`config_presets.rs`, per profile x tier, versioned by `CONFIG_PRESET_VERSION`; conservative: no uptime assumptions the engine cannot prove).
3. Rare item templates (`template_ops`) and main skill group (`gem_planner.rs`).
4. Main tree: targets first, then value fill (`tree_pathing.rs`, `node_valuation.rs`).
5. Ascendancy pass.
6. Attribute solver (`attribute_solver.rs`): cover ReqStr/ReqDex/ReqInt by flipping attribute nodes; leftovers go to the class's primary attribute (`class_profiles.rs`).

Each step is a commit, so a bad template line or gem fails loudly with the worker's error.

### 12.3 Gem planner and support fallback

- `gem_planner.rs`: main group = active gem plus supports compatible by PoB's own matching (`supports_actives`), one support per family across the build, ranked by tag overlap. Remaining compatible supports are swap alternatives.
- `support_fallback.rs`: PoB reports `SupportNotApplied: <gem>` for supports a weapon or other gem makes inapplicable at runtime. Those are replaced by the next compatible alternates. PoB's verdict on the built group is final.

### 12.4 Rare item kits

`rare_item_templates.rs` loads `data/rare-item-templates.json` (literal PoB item text, embedded at compile time, pinned to a PoB commit).

- Weapon kit chosen by the main skill's weapon type (`kit_for_weapon_types`).
- Armour set chosen by defence and class attributes (`kit_for_class`).
- Jewellery.
- Per tier: `rare_scale` multiplies the numbers and `item_level` is rewritten (no mod-tier engine in v1). Templates must parse exactly in PoB (`rare_template_parse_real_pob_tests.rs`).

`unique_selector.rs`: unique candidates for armour and jewellery slots, only uniques PoB fully supports. Weapons come from the kit. Price rule: known price must fit the tier cap; unknown price allowed with a `price_unknown` badge, except at league start (hand-curated cheap list only).

### 12.5 Scoring profiles

`scoring_profiles.rs`, `WEIGHTS_VERSION = 4`. Score = sum of w * ln(1 + stat). No reference normalisation. Candidates are accepted by absolute score gain.

| Profile | w_dps | w_ehp | w_max_hit | w_move_speed | w_aoe |
|---|---|---|---|---|---|
| `bossing` | 0.60 | 0.25 | 0.15 | 0 | 0 |
| `mapping` | 0.45 | 0.20 | 0.10 | 0.15 | 0.10 |
| `balanced` | 0.45 | 0.30 | 0.25 | 0 | 0 |
| `hardcore` | 0.25 | 0.35 | 0.40 | 0 | 0 |

`w_penalty` applies the log-scale validity penalty. Weights sum to 1 per profile and are constants (no settings override). Max hit is the weakest of five damage types. `is_valid` fails a build on any `Req*`, `SpiritUnreserved`, `ManaUnreserved` or `SupportNotApplied` warning. Validity is a log-scale penalty, so an invalid build always scores below the same build without the gap.

### 12.6 Budget tiers

`budget_tiers.rs` (`TIERS_VERSION = 1`). Endgame is built and optimized; other tiers are derived from it (section 13.5).

| Tier | Char level | Gem level | Supports | Rare scale | Item level | Unique cap (div) | Min ele res |
|---|---|---|---|---|---|---|---|
| `league_start` | 70 | 16 | 3 | 0.45 | 65 | 0.2 | 60 |
| `mid` | 85 | 19 | 4 | 0.75 | 75 | 5 | 75 |
| `endgame` | 92 | 20 | 5 | 1.0 | 82 | 50 | 75 |
| `mirror` | 97 | 21 | 5 | 1.25 | 84 | none | 75 |

Values are the phase 4 table; phase 6 calibration tunes them. Bump `TIERS_VERSION` when changing one. It is part of the engine version.

### 12.7 Tree pathing and node valuation

`tree_pathing.rs`: attach required targets (nearest first), then spend remaining points on the best value-per-point paths. Paths come from `TreeGraph` (PoB rules), so each chunk is a connected extension the worker accepts as an `alloc` op. `node_valuation.rs` gives a cheap keyword prior per node; PoB evals decide what is kept.

### 12.8 Engine version

`build_engine::engine_version()` combines the versioned constants (`TIERS_VERSION`, `WEIGHTS_VERSION`, `CONFIG_PRESET_VERSION`, template and dump format versions). It is part of the analysis cache key (section 17).

## 13. Optimizer and Analysis Job

Source: `src-tauri/src/optimizer/`. One analysis job runs on the pool (`build_job_runner.rs`).

### 13.1 Job flow

```
combos (<= 24 default, from shortlist)
  |  stage 1, parallel per pool slot: skeleton_stage
  |     skeleton -> if invalid, one attribute-deficit pass -> score
  v
successive_halving: keep best 60% (min 6) of scored skeletons
  |  stage 2, parallel: optimize_stage
  |     skeleton code -> greedy endgame optimize -> derive tiers
  v
job_outcome_ranking: rank_and_sort -> S/A/B/C letters
  v
JobResult {status, combos[]}
```

Per-combo status (`ComboStatus`): `Ok`, `Invalid` (PoB still reports a requirement or reservation problem), `Pruned` (below the halving cut), `Failed { error }` (engine error twice, after one retry on another worker).

Job status (`JobStatus`): `Complete`, `Degraded { failed_combos }`, `Failed { failed_combos }`. More than 30% failed (`MAX_FAILED_SHARE`) fails the job. A failed combo is reported, not fatal.

`with_retry` (`combo_stages.rs`): worker trouble (crash, io, protocol, timeout, dirty) is retried once on a fresh worker. Deterministic RPC errors are not retried. Cancel is never retried.

### 13.2 Successive halving

`successive_halving.rs`: `KEEP_FRACTION = 0.6`, `MIN_KEEP = 6`. Keeps the best scores, ties go to the lower index, non-finite and failed skeletons never survive. Callers run one deficit-fix pass on invalid skeletons first, so a combo is not pruned for an attribute gap a few node flips would close.

### 13.3 Greedy endgame optimizer

`greedy_optimizer.rs`: one batched eval per iteration. `move_generator.rs` emits candidates in deterministic order; the best VALID candidate by absolute gain is committed. A valid build never accepts an invalid candidate.

| `Limits` field | Default |
|---|---|
| `max_evals` | 2000 (fast) |
| `max_snapshot_evals` | 200 |
| `max_iters` | 40 |
| `min_gain_abs` | 0.005 |
| `deficit_only` | false (true for league-start derivation and the halving repair pass) |

Move kinds (`MoveKind`): `AttributeFix`, `TreeAdd`, `TreeSwap`, `SupportSwap`. `AttributeFix` runs first (`attribute_deficit_moves.rs`):
1. Flip allocated attribute nodes from attributes with surplus. A donor gives at most `floor(surplus / bonus)` nodes, so it never becomes short itself.
2. If flips cannot cover the gap, allocate the nearest unallocated attribute nodes set to the missing attribute: with free points as an add, else swapped for the least valuable removable branch.

### 13.4 Pooled session and replay

- `pooled_build_session.rs`: `BuildSession` over `WorkerPool`. One session per pool slot.
- `session_replay_log.rs`: the committed build is a replay log (start: new build or PoB code, then every committed op list). A fresh worker replays it to reach the same state. Every `CHECKPOINT_EVERY = 25` commits the log is folded into an exported PoB code, so a respawn costs at most a load plus 25 commits.
- `worker_fingerprint.rs`: stable stats of the committed build. Compared after replays and every `CHECK_EVERY = 50` evals (with an RSS check). Drift or bloat discards the worker; the next call replays.
- `parallel_combo_runner.rs` (`run_parallel`): one session per slot, combos pulled from a shared counter (a slow combo never blocks others). Panics are isolated per combo. Job-level errors (cancel, closed pool, workers that cannot start) stop the stage.
- `combo_runner.rs` (`run_combo`): skeleton, optimize, export code. Shared with the CLI and golden tests.

### 13.5 Tier derivation

`tier_derivation.rs` (audit A13): only the endgame build is optimized. `derive_tiers` produces `league_start`, `mid` and `mirror` from the endgame code, each evaluated once:
- Level and passive points: trim the lowest-value removable leaves, or fill new points.
- Gem level, quality and support count (`tier_group`), rare template tier (`rare_scale`), config preset, attribute solver.
- League start also gets a deficit-fix loop, capped at `TIER_FIX_EVALS = 30`, because it gates the rank.

`tier_assignment.rs` (`assign_ranks`): rank letters `S`, `A`, `B`, `C` from the endgame score percentile among combos with results, on a log scale:
- A build ln 2 * W below the best is `C`.
- With fewer than 4 results, a gap over 0.1 * W cannot be `S`.
- A combo whose league-start build is invalid is never better than `B`.

### 13.6 Ranking

`job_outcome_ranking.rs` (`rank_and_sort`): final order of outcomes; ranking uses the assigned letters and endgame score.

## 14. League Diff and Patch Notes

Source: `src-tauri/src/league/`, `pob_source/pob_pinned_refs.rs`.

- `data_diff.rs`: compares the league baseline dump (pinned, verified install) with the current dump. Covers gems, uniques, and notable/keystone passives, by name. Output sorted (deterministic prompts).
- `diff_summary.rs`: short text form for the shortlist prompt and the UI. Capped (25 names per section). Names come from PoB data, so the caller wraps them as untrusted text (section 15.3).
- No baseline (no pin for the league): the summary says there is no baseline data and no diff is made.
- `patch_notes_store.rs`: user-pasted notes per league, sanitized and capped at 50 000 chars under `<data>/patch-notes/`. The app never fetches patch notes from the web.

## 15. Claude Bridge and Isolation

Source: `src-tauri/src/llm/`. The LLM is optional. The heuristic shortlist always works. Claude runs short isolated `claude -p` sessions, using the user's installed CLI and its subscription login.

### 15.1 Binary resolution

`claude_binary_resolver.rs`:
- Searches absolute PATH entries and known install dirs only. Never the working dir or the app dir, so a planted `claude` there cannot run.
- The user confirms the found path once (`llm_confirm_claude_path`). It is stored as `claudePath` in settings. `resolve(confirmed)` uses it if it is still an absolute existing file, else searches again.
- Windows: `claude.exe` preferred. An npm `claude.cmd` shim is parsed to run `node <cli.js>` directly (no cmd.exe).

### 15.2 Version and flags

`claude_code_bridge.rs`: `MIN_CLAUDE_VERSION = 2.1.259` (first CLI with `--permission-prompts`). Older CLIs are refused. A CLI whose `--help` lacks any `REQUIRED_FLAGS` entry is refused, never run with a dropped flag.

`claude_command_builder.rs` is the only place that builds the command line and env. Every isolation flag is always emitted:

| Flag | Effect |
|---|---|
| `-p --output-format stream-json --verbose` | Non-interactive, JSON event lines |
| `--model <cli name>` | `AllowedModel`: sonnet (default), opus, haiku |
| `--max-turns N` | 9 (shortlist) or 6 (explain) |
| `--mcp-config <json>` | Only the `pob-ai` HTTP server, `Authorization: Bearer ${POBAI_MCP_TOKEN}` |
| `--strict-mcp-config` | Ignore every other MCP source |
| `--setting-sources ""` + `--settings settings.json` | No user or project settings; file holds `{"disableAllHooks":true}` |
| `--tools ""` | No built-in tools |
| `--allowedTools mcp__pob-ai__*` | Only our MCP tools |
| `--disallowedTools Bash,Edit,Write,Read,WebFetch,WebSearch,Task,Agent,NotebookEdit` | Defence in depth |
| `--system-prompt-file system.md` | Fixed system prompt from `prompts/` |
| `--permission-mode dontAsk --permission-prompts none` | Never prompts |
| `--disable-slash-commands --no-session-persistence` | No skills, commands, or saved sessions |

Environment:
- Allow-list only: `PATH`, `HOME`, `USERPROFILE`, `APPDATA`, `LOCALAPPDATA`, `SystemRoot`, `TEMP`, `TMP`, `TMPDIR`, `LANG`, `LC_ALL`, `USER`, `USERNAME`, `LOGNAME`, and Windows start-up vars (`ComSpec`, `PATHEXT`, `SystemDrive`, `WINDIR`, `ProgramFiles*`, `ProgramW6432`, `CLAUDE_CODE_GIT_BASH_PATH`). Matching is case-insensitive.
- Never passed: `ANTHROPIC_*`, `NODE_OPTIONS`, `*_PROXY`, `CLAUDE_CONFIG_DIR`.
- Fixed (`FIXED_ENV`): `CLAUDE_CODE_DISABLE_AUTO_MEMORY=1`, `DISABLE_AUTOUPDATER=1`, `CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC=1`, `ENABLE_TOOL_SEARCH=false` (full tool list at init).
- `POBAI_MCP_TOKEN` carries the session token. It is never written to disk or the command line.

Session root: `<data>/llm-sessions/` (set once at start). Each session gets a fresh random temp dir with `system.md`, `settings.json`, and an empty cwd, removed afterwards.

### 15.3 Session runner and fail-closed gate

`claude_session_runner.rs` (`run_command`), with `claude_child_pipes.rs` for pipe threads:
- Process tree containment (section 9). Prompt is written to stdin on its own thread; stderr is drained to EOF (tail logged); stdout is split into lines of at most 4 MiB on a channel. No pipe can block the loop's timeout or cancel checks.
- Loop enforces: wall timeout (300 s shortlist, 180 s explain), idle timeout (90 s without stdout), cancel flag, usage-limit abort.
- Fail-closed init gate (`isolation_init_check.rs`): on the `system/init` event the session is killed before the first model turn unless:
  - `tools` lists only `mcp__pob-ai__*` tools, and all required tools are present;
  - exactly one MCP server, `pob-ai`, is connected with no errors;
  - every plugin is built in (path `builtin`), and no skills or slash commands are loaded;
  - permission mode is `dontAsk`.
- The child is always killed and reaped before returning.

Failure codes (`LlmFailure`): `NotInstalled`, `NotLoggedIn`, `UsageLimited`, `IsolationFailed`, `Timeout`, `Cancelled`, `Failed`. The job falls back to the heuristic path. A session failure is not a job error.

### 15.4 Stream parsing and output validation

- `stream_json_parser.rs`: maps `stream-json` lines to the few events the bridge needs. Unknown event types are ignored; malformed lines are errors.
- The model's only output channel is the MCP tool it calls. The session outcome carries status only. The submitted value is read from the job context after the token is revoked (section 16).
- `explanation_validator.rs` (`clean_explanation`): plain prose only. Links, shell-like lines, and build-code-like blobs are removed. Capped at 1200 chars.

## 16. MCP Server

Source: `src-tauri/src/mcp_server/`. One server per LLM session.

| Property | Value |
|---|---|
| Bind | `127.0.0.1:<random port>`, path `/mcp`, streamable HTTP with JSON responses only (no SSE, no server-initiated messages) |
| Runtime | Own thread, single-threaded tokio runtime |
| Body cap | 64 KiB |
| Protocol versions | `2025-06-18`, `2025-03-26`, `2024-11-05` |
| Methods | `initialize`, `tools/list`, `tools/call`, `ping` |

Request gate (`mcp_auth_layer.rs`), applied to the whole router including the fallback:
- `Host` must be exactly `127.0.0.1:<port>`, `localhost:<port>` or `[::1]:<port>`. Otherwise 403.
- `Origin` header present: 403 (blocks browser pages doing DNS rebinding or cross-site POSTs).
- Bearer token: 256-bit random hex per session, compared in constant time. Missing or wrong: 401.
- Revoked session: every request 401.

Tools (`pob_tool_router.rs`), three only:

| Tool | Purpose | Limit |
|---|---|---|
| `submit_shortlist` | Combo ids to analyze, best first | Once; max 20 ids (`MAX_SHORTLIST`) |
| `submit_explanations` | One short plain-text explanation per ranked combo | Once; max 15 (`MAX_EXPLANATIONS`) |
| `get_details` | Extra data for one combo id | 1 call per session (`MAX_DETAIL_CALLS`) |

Shared caps (`mcp_job_context.rs`): strings at most 2048 chars (`MAX_STRING`); 12 tool calls per session (`MAX_TOOL_CALLS`). Tool errors return as `isError` results so the model can correct itself. Protocol errors return as JSON-RPC errors.

`McpJobContext` is the only state the server touches. The first valid submit wins; later submits are refused.

Shutdown order (review C1 fix): revoke token (every request 401), stop accepting, then let in-flight requests finish for at most 2 s (`FORCED_STOP`). Only then does the job read submitted values.

## 17. Analysis Orchestrator, Cache, Checkpoint

Source: `src-tauri/src/analysis/`.

### 17.1 Service and slot

- `analysis_service.rs` (`AnalysisService`): builds the immutable job environment (leased PoB version, its worker pool, cached data dumps, optional league baseline dump), then runs the orchestrator.
- `job_slot.rs`: one analysis at a time per app. A second start gets `Busy`.
- `analysis_commands.rs` (`analysis_start`): takes `class`, `profile`, `explain`, `model`. Sets `use_llm` from whether a Claude binary is configured. Progress is emitted as `analysis-event`.

### 17.2 Orchestrator flow

`analysis_orchestrator.rs` (`run_analysis`):

1. Scoring profile lookup.
2. Cache key (below). Cache hit: return the stored result.
3. `league_diff` stage: data diff and summary text.
4. `shortlist` stage: load checkpoint if present (same key), else `choose_combos`. LLM shortlist via `llm_session_stage` when `useLlm`; otherwise heuristic (`heuristic_shortlist.rs`). Checkpoint saved unless the shortlist fell back after an LLM failure.
5. `build` stage: `run_job` (section 13).
6. `explain` stage: only when `useLlm && explain` and the job is not `Failed`. Failure is recorded as `explain_failure`, not fatal.
7. Store result in cache. Emit `done`.

Each LLM session (`llm_session_stage.rs`): start MCP server with a fresh token, run the CLI session, revoke and stop the server, then read what was submitted. Failures fall back to the heuristic path.

Events (`AnalysisEvent`, serde): `Stage { stage }` (`league_diff`, `shortlist`, `build`, `explain`, `done`), `Job(JobEvent)` (progress), `Llm(LlmEvent)`.

### 17.3 Cache key

`analysis_cache.rs` (`cache_key`): SHA-256 over `v1|league|pob_version|class|profile|engine_version|price_snapshot|llm=use_llm:explain:model|patch_notes_hash|shortlist60|max_evals|combo_count`, truncated to 12 bytes (24 hex chars). Covers everything that changes the numbers.

### 17.4 What is cached

| Item | File | Rule |
|---|---|---|
| Result | `analyses/<key>.json` | Only when `JobStatus::Complete`, no heuristic fallback after LLM failure, and no `explain_failure` |
| Checkpoint | `analyses/<key>.partial.json` | Shortlist only, not written after a fallback. Used only with the same key |

Degraded or failed jobs are never cached, so they are retried next time. Keys are hex-checked before building a path. Writes are atomic (`fs_atomic.rs`). Deleted when the result is stored. `list()` returns cached results newest first.

### 17.5 Tauri command surface

Registered in `lib.rs` (`generate_handler!`):

| Command | Module | Purpose |
|---|---|---|
| `get_settings`, `save_settings` | settings_commands | Read/write `settings.json` |
| `leagues_list` | league_commands | trade2 league ids (24 h cache) |
| `pob_status`, `pob_install` | pob_source_commands | Installed version state; install with `pob-install-progress` events |
| `analysis_start`, `analysis_cancel` | analysis_commands | Run one analysis; cooperative cancel |
| `analysis_list_cached` | analysis_commands | History list |
| `patch_notes_get`, `patch_notes_save` | analysis_commands | Patch notes per league |
| `llm_find_claude`, `llm_confirm_claude_path`, `llm_preflight` | llm_commands | CLI discovery, user confirmation, version and flags check |

`AppError` is the only IPC error type.

## 18. Frontend (Phase 8)

Source: `src/`. React and TypeScript. No network calls from the UI. Tauri CSP: `default-src 'self'`, `connect-src 'self' ipc: http://ipc.localhost`, `object-src 'none'`, `frame-ancestors 'none'`. Anti-ban static check (`scripts/check-anti-ban-rules.sh`) fails the build on remote CSP hosts, http/shell/fs capabilities, and forbidden input or memory APIs.

| Area | Files | Role |
|---|---|---|
| Bridge | `ui/tauri-bridge.ts`, `ui/bridge-context.tsx`, `ui/tauri-contract-types.ts`, `ui/analysis-contract-types.ts` | Typed invoke/listen wrappers; test fake in `ui/__tests__/fake-bridge.ts` |
| Analysis | `features/analysis/` | Setup panel (league, class, profile, LLM options), progress panel, cached results list, patch notes editor, `use-analysis-job.ts` hook |
| Ranking | `features/ranking/` | Ranking board, build summary card, degraded-result banner |
| Build detail | `features/build-detail/` | Detail view, stats table, copy PoB code button |
| Status | `features/status/llm-status-chip.tsx` | Claude availability and state |
| Shell | `ui/settings-panel.tsx`, `ui/pob-engine-panel.tsx`, `ui/error-banner.tsx`, `ui/app.css` | Settings, PoB install state, error display |
| i18n | `i18n/en.json`, `i18n/vi.json` | Key parity enforced by `i18n-key-parity.test.ts` |

Rendering rules: LLM and PoB-derived text is rendered as plain text only. No `innerHTML` or `dangerouslySetInnerHTML` in `src/`. Build codes are shown and copied as text.

## 19. CI and Release

| Workflow | Trigger | Jobs |
|---|---|---|
| `.github/workflows/ci.yml` | push, pull_request | **check** (ubuntu): pnpm lint, typecheck, anti-ban check, test, build; `cargo fmt --check`; `cargo clippy --all-targets --locked -D warnings`; `cargo test --release --locked`. **windows** (windows-latest): `pnpm tauri build --no-bundle`, clippy, release exe as PoB worker (`release_exe_worker_integration_tests`, `POBAI_EXE`), full test suite |
| `.github/workflows/release-windows.yml` | tag `v*` | Release exe (`--no-bundle`), portable zip `pob-ai-<ver>-windows-x64-portable.zip`, Windows Defender scan (`MpCmdRun`; threat or failure stops the release), draft GitHub release with the zip only (no NSIS/MSI installer) |
| `.github/workflows/spike-windows.yml` | manual dispatch | Phase 0 spike, kept until Phase 0 GO is confirmed |

Common rules: `permissions: contents: read`, `persist-credentials: false`, actions pinned by SHA, Rust toolchain pinned (`RUST_TOOLCHAIN: 1.91.0`). PoB source fetched by `scripts/fetch-pob-source-for-ci.sh` with manifest SHA-256 verified, so PoB-dependent tests run and do not skip. Release jobs do not restore test caches.

## 20. Not Built Yet and Open Items

| Item | State |
|---|---|
| Phase 0 final GO | Pending user checks (fixture ±1% vs PoB GUI, GUI re-import, Windows run) |
| Phase 1 sign-off | Pending user GUI checks (stats, code import, rare template lines) |
| Real endgame bench (plan step 10) | Pending user build codes |
| Windows run of worker (scratch dir ACL, UNC paths, Job Object) | Unverified |
| Smoke test on Windows and `v0.1.0` tag | Phase 9, pending |
| Spike dir (`spike/pob-headless-spike/`) and `spike-windows.yml` removal | Deferred until Phase 0 GO |

Review items from the phase 1 review (`plans/261209-1053-pob-ai-build-analyzer/reports/code-reviewer-261209-phase-01-vertical-slice.md`) that were fixed: H1 gem lookup, H2 RPC desync, M1 cache invalidation, M2 failed restore, M3 level config, M4 snapshot test, M6 scratch dir. Still open from that review: L1 (NUL bytes in path policy, not found in code), L2 (eval path label on validation failure), L3 (no result-length check in optimizer), L4-L9 and L11 (phase 3-5 follow-ups; re-verify in later reviews).

Phase 7 review fixes (security-relevant): C1 MCP forced-stop ordering, H1 `.cmd` shim path, H2 no caching of fallback results, H3 delimiter escape, M1/M2 pipe deadlock, M4 session dir under app data.

## Related
- [Codebase summary](./codebase-summary.md)
- [Code standards](./code-standards.md)
- [Deployment guide](./deployment-guide.md)
- [Development roadmap](./development-roadmap.md)
- [Project changelog](./project-changelog.md)
