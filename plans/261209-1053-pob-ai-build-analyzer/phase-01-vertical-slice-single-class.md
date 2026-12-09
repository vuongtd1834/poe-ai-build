# Phase 1 — Vertical slice: 1 class, 1 worker, endgame build → importable PoB code <!-- audit A1 -->

## Context Links
- [Phase 0 spike report](./reports/spike-261209-pob-headless-results.md) (primary input, Revision 1; "Phase 1 slice notes" section = step 10 bench + step 13 notes), [Audit](./reports/audit-261209-plan-adversarial-review.md) (A1, A2, A5, A6, A9, A10, A12, A13, A15)
- Spike code lifted: `spike/pob-headless-spike/{src,lua}/`
- Reviews: [tester report](./reports/tester-261209-phase-01-vertical-slice.md) (pre-fix run, 43 pass) · [code review](./reports/code-reviewer-261209-phase-01-vertical-slice.md) (7.5/10, no criticals)
- Phase 0 reviews: `reports/{tester,code-reviewer}-261209-phase-00-spike.md`
- [Brainstorm §3.3](./reports/brainstorm-261209-pob-ai-build-analyzer.md)
- Next: [Phase 2 scaffold](./phase-02-scaffold-and-pinned-pob-source.md)

## Overview
- Priority: P1. Status: **complete (pending user GUI checks)**. Effort: 20h planned (was 22h: sandbox/host fns/bridge already built + reviewed in spike). Depends: phase 0 GO (provisional; user go-ahead given).
- Thinnest end-to-end path at final module paths: single worker child (no pool), dev-only `POB_SRC_DIR` (spike `pob-src/` pin `473b801`), hardcoded ComboSpec for **Sorceress** <!-- Validation Session 1 -->, skeleton (tree + attr nodes + gems + static rare template), one greedy loop (endgame only), prints stats + PoB code that imports in GUI. Then heuristic shortlist (`llmMode=off`). No Tauri/React yet.

## Results (2026-12-09)
- Tests: 46 pass under `cargo test --release`; clippy clean. Tester run (pre-fix) was 43 pass; 3 regression tests added in `tests/worker_review_regression_tests.rs` after review.
- Real-build bench (step 10, item-equipped slice builds, 1 worker): fast p95 11.8 ms (target ≤ 20), snapshot p95 168.5 ms (target ≤ 300), RSS 494 MB (target ≤ 700). All 3 targets met.
- Slice (3 Sorceress/Stormweaver combos: Arc, Comet, Freezing Shards): all valid; optimizer improves all 3; deterministic; exported codes reload with identical stats.
- Review fixes applied: H1 gem resolve by id + ambiguous names rejected; H2 worker poisoned on protocol error (id checked first); M1 invalidate before load/new_build, attribute cache reset; M2 `worker_dirty` on failed restore; M3 `set_level` clamps + rebuilds config; M4 snapshot eval == commit test; M5 honest bench p95; M6 parent-owned scratch dir.
- Open, user-owned: GUI import of 1 slice output code; `caster_es` rare template lines GUI check; `git init` + GitHub private remote (not done, user has not answered).

## Key Insights (Revision 1: from spike)
- **Lift, don't rewrite**: spike sandbox/host fns/bridge passed review (3 escapes + 4 high fixed, 7 escape tests). Move files, rename, keep tests.
- **Two eval paths** (replaces `try_ops`): <!-- audit A12 -->
  - `eval_ops` = read-only `calcs.getMiscCalculator` calcFn with override (~2 ms synthetic). Override supports only `addNodes`/`removeNodes` (full path), `repSlotName`+`repItem`/`repRune`, `conditions`, `mainSocketGroup`, `weaponSet`, `spec` (CalcSetup.lua 866–1230).
  - Gem/support/config ops are not overridable → snapshot path: `CreateUndoState` → apply → `OnFrame` → read → `RestoreUndoState` → `OnFrame` (~70–110 ms).
  - `commit_ops` = apply for real + recalc; error mid-apply → restore snapshot. Recreate calcFn after every commit.
- **Batch**: at ~2 ms/eval, JSON-lines round-trip is a real share of cost → `eval_ops` takes `candidates: [[op]]`, returns one result per candidate (one RPC per greedy iteration).
- **Attribute nodes** (A5): `AllocNode` defaults to Str. An `addNodes` override with an un-switched attribute node gives *no* attribute. Before calcFn: `SwitchAttributeNode` + `spec:BuildAllDependsAndPaths()` for every attribute node in the delta, then clear overrides + rebuild after. Chosen: pre-switch (`attribute_switch.lua`). `override.spec` clone not evaluated. <!-- audit A5 -->
- **DPS source** (A9): `FullDPS`=0 unless group flagged; slice sets `includeInFullDPS` on main group and ranks on `FullDPS`, falls back to `CombinedDPS` when 0; record which in result. <!-- audit A9 -->
- **Worker runtime**: GC `setpause 150` after init (peak RSS ~490 MB vs ~660 MB); `CI` unset; devMode forced off via `PLoadModule` wrap; startup ~1.2 s, build load ≤ 1.4 s.
- `--pob-worker` branch is the first statement in `main()`. <!-- audit A15 -->
- Score = Σ w·ln(stat), no ref normalization; accept by absolute gain. <!-- audit A6 -->

## Requirements
- CLI: `cargo run --example vertical_slice_cli -- --class sorceress --profile bossing` → stdout stats JSON + PoB code.
- Worker RPC (subset): `ping`, `dump_data` (tree incl. `isAttribute`, gems, uniques needed), `new_build`, `load_code`, `apply_ops`/`commit_ops`, `eval_ops` (batched), `calc`, `export_code`.
- Ops: `set_class`, `set_level`, `alloc{nodes, attr?: str|dex|int, weaponSet?}`, `dealloc`, `set_skill_group{gems, isMain, includeInFullDPS}`, `set_rare{slot, base, mods}`, `set_unique`, `set_config`. <!-- audit A5, A9 -->
- Op routing in `eval_ops`: all ops ∈ {alloc, dealloc, set_rare, set_unique} → calcFn; else snapshot path. Result marks `path: fast|snapshot`.
- Config preset (bossing endgame) hardcoded + DPS key per archetype. <!-- audit A9 -->
- Static rare template for pilot archetype, mod lines verified once in GUI by user. <!-- audit A13 -->
- Greedy moves: tree swap/add, support swap, deficit fix (res, attr). <!-- audit A13 -->
- Close spike low items: `Inflate`/`Deflate` arg-type errors → `nil, err` (no raise); `lua_path` handles `\\?\UNC\`; stat diff treats NaN as mismatch.

## Architecture
```
main.rs: if args.get(1)=="--pob-worker" { return pob_worker::worker_main::run() }   // first statement
example vertical_slice_cli -> WorkerProcess(spawn self --pob-worker, env_clear+allow-list, kill_on_drop)
  -> dump -> tree_graph -> skeleton(ComboSpec) -> greedy(endgame, eval_ops batches, commit_ops) -> export_code
```
```
eval_ops({candidates}):                     # read-only on the committed build
  for ops in candidates:
    if fast_path(ops): preswitch_attr(ops); r = calcFn(override(ops)); unswitch_attr()
    else:              snap = CreateUndoState(); apply(ops); OnFrame(); r = stats(); RestoreUndoState(snap); OnFrame()
    results.push(r | {error})               # per-candidate error, never aborts batch
commit_ops({ops}): snap = CreateUndoState(); apply(ops); OnFrame()
                   on error: RestoreUndoState(snap); OnFrame(); return error
                   calcFn = getMiscCalculator(build)    # recreate after commit
```

## Related Code Files
Lift (copy + rename; spike crate stays as reference until phase 9 removes it). Delivered.

| Spike | Final |
|---|---|
| `src/lua_restricted_stdlib.rs` | `src-tauri/src/pob_worker/lua_sandbox.rs` |
| `src/lua_host_functions.rs` | `src-tauri/src/pob_worker/lua_host_functions.rs` |
| `src/private_temp_dir.rs` | `src-tauri/src/pob_worker/worker_scratch_dir.rs` |
| `src/process_memory_usage.rs` | `src-tauri/src/pob_worker/process_memory_usage.rs` (pool sizing, phase 3) |
| `src/lua_sandbox_escape_tests.rs` | `src-tauri/tests/lua_sandbox_escape_tests.rs` |
| `lua/{sandbox_prelude,headless_bridge}.lua` | `src-tauri/src/pob_worker/lua/` |
| `lua/spike_eval_paths.lua`, `spike_attribute_probe.lua` | logic folded into `lua/{eval_ops,attribute_switch}.lua` |

Create:
- `src-tauri/{Cargo.toml,src/main.rs,src/lib.rs}` (mlua `luajit,vendored,serde`, flate2, base64, serde, serde_json, thiserror, log, tokio)
- `src-tauri/src/pob_worker/{mod.rs,worker_main.rs,worker_process.rs,rpc_protocol.rs,build_ops.rs}`
- `src-tauri/src/pob_worker/lua/{rpc_dispatch.lua,build_mutations.lua,eval_ops.lua,attribute_switch.lua,stats_summary.lua,data_dump.lua}`
- `src-tauri/src/pob_data/{mod.rs,data_dump_types.rs,tree_graph.rs}`
- `src-tauri/src/build_engine/{mod.rs,combo_types.rs,tree_pathing.rs,attribute_solver.rs,gem_planner.rs,rare_item_templates.rs,skeleton_builder.rs,scoring_profiles.rs}` + `data/rare-item-templates.json`
- `src-tauri/src/optimizer/{mod.rs,greedy_optimizer.rs,move_generator.rs}`, `src-tauri/src/llm/heuristic_shortlist.rs`
- `src-tauri/examples/vertical_slice_cli.rs`
- `src-tauri/tests/{zlib_code_roundtrip_tests.rs,eval_ops_consistency_tests.rs,vertical_slice_golden_tests.rs,greedy_optimizer_tests.rs,worker_review_regression_tests.rs}`
Keep: `src-tauri/tests/fixtures/pob/473b801/*` (spike synthetic fixtures; add real codes when user sends them).

## Implementation Steps
1. [ ] `git init` + GitHub private remote — **pending user** (not done; user has not answered). [x] Crate skeleton; `main.rs` worker branch first. <!-- audit A15 -->
2. [x] Lift spike files per table; low items fixed (see Todo). Escape tests: 9 in `lua_sandbox_escape_tests.rs`; the 4 added escapes (`package.loadlib`, `os.execute`, `io.popen`, `string.dump`) are asserted inside `dangerous_globals_and_modules_are_gone`, not separate tests. <!-- audit A2, A10 -->
3. [x] Worker hermetic env: `env_clear()` + allow-list, `CI` unset, scratch user dir (0700, deleted on exit; parent-owned after M6), `io.output(io.stderr)`, `io.read` → error, GC `setpause 150` after init. <!-- audit A15, A12 -->
4. [x] RPC dispatch + `eval_ops` (batched, fast/snapshot routing) + `commit_ops` + `attribute_switch.lua`. Tests: fast == snapshot == commit per candidate (rel diff ≤ 1e-9); M4 added snapshot == commit. Drift test runs 42 × 12 = 504 batched candidate evals. <!-- audit A12, A5 -->
5. [x] Minimal `data_dump.lua` (tree with `isAttribute`, gems with skillTypes, uniques) + `tree_graph.rs`.
6. [x] `tree_pathing.rs` + `attribute_solver.rs`: sum gem+item+weapon reqs → assign attr on attribute nodes to cover deficit; emit full-path `alloc` ops. <!-- audit A5 -->
7. [x] `gem_planner.rs` minimal; `includeInFullDPS=true` on main group; DPS key rule (FullDPS → CombinedDPS fallback). <!-- audit A9 -->
8. [x] Static rare template JSON for pilot archetype. [ ] User verifies `caster_es` mod lines import in GUI. <!-- audit A13 -->
9. [x] `scoring_profiles.rs` (A6 math) + `greedy_optimizer.rs` endgame only (one batched `eval_ops` per iteration).
10. [x] **Real-build bench** on slice output, appended to spike report: fast p95 11.8 ms, snapshot p95 168.5 ms, RSS 494 MB. Feeds phase 5 `max_evals` + phase 3 pool sizing. Real user endgame codes still wanted.
11. [~] CLI prints stats + code [x]. [ ] User imports code in GUI, compares ±1% (pending user).
12. [x] `heuristic_shortlist.rs`: top-N (asc × skill) by tag pre-score for Sorceress; slice run over top 3.
13. [x] Slice notes appended to spike report (data map, mutation facts, DPS keys per archetype, weapon-set facts).

## Todo List
- [x] Crate + worker-first main <!-- audit A15 -->
- [x] Lift spike sandbox/host fns/bridge + escape tests (9 tests, 4 extra escapes asserted) <!-- audit A2 -->
- [x] Low items: Inflate `nil, err`, UNC path, NaN diff <!-- audit A10 -->
- [x] Hermetic worker env + GC setpause <!-- audit A15 -->
- [x] `eval_ops` batched (fast/snapshot) + `commit_ops` transactional <!-- audit A12 -->
- [x] Attribute pre-switch <!-- audit A5 -->
- [x] Minimal dump + tree graph
- [x] Tree pathing + attribute solver <!-- audit A5 -->
- [x] Gem planner + includeInFullDPS + DPS key rule <!-- audit A9 -->
- [x] Static rare template (pilot) built; [ ] GUI verification of `caster_es` lines (user) <!-- audit A13 -->
- [x] Scoring (A6) + greedy endgame
- [x] Code review fixes: H1, H2, M1–M6, with regression tests <!-- review 2026-12-09 -->
- [x] Real-build bench appended to spike report
- [ ] CLI output imports in GUI (user)
- [x] Heuristic shortlist top 3
- [ ] `git init` + GitHub private remote (user)

## Success Criteria
- [x] 3 Sorceress combos → valid builds (no AttrReqUnmet/SpiritOverflow/weapon warnings).
- [ ] Stats ±1% and GUI import of the 3 codes (only 1 slice code sent to user; pending user).
- [x] Optimizer improves skeleton score on 3 of 3 (criterion ≥ 2).
- [x] 500 batched `eval_ops` without base drift (test: 504 = 42 × 12).
- [x] fast == snapshot on every candidate kind it routes.
- [x] `eval_ops` fast p95 11.8 ms ≤ 20 ms; snapshot p95 168.5 ms ≤ 300 ms.
- [x] All sandbox escape tests error; worker peak RSS 494 MB ≤ 700 MB.

## Follow-ups (open low items from code review, not fixed in phase 1)
- Phase 3 (worker/RPC): L1 reject NUL byte in `PathPolicy::allows`; L2 fast-override validation failure labelled `path="snapshot"` (set path from routing first; not in user list, from review, confirm); L9 `configTab:BuildModList()` runs twice per snapshot; L11 `ConfigTab` placeholders not in undo state (verify via `set_config` test).
- Phase 4 (engine generalized): L6 shortlist `dedup_by` only removes adjacent duplicates (fix with H1 gem-id dedupe); L7 connectivity rule rejects imported leap/extended nodes; L8 timeless-jewel attribute nodes diverge fast vs commit (route through snapshot); move_generator unit tests missing (tree add/swap with synthetic `TreeDump`).
- Phase 5 (optimizer): L3 check results count == candidates and score drift guard; L4 rank valid candidates first when current build invalid; L5 cap attribute donors by `floor(surplus/attribute_bonus)`. (User asked for phase 3/4; placed in phase 5 because `greedy_optimizer`/`move_generator` are phase 5 scope.)

## Risk Assessment
- Tree pathing nonsense → targets hardcoded in ComboSpec for slice; generalize in phase 4.
- Attribute pre-switch mutates live spec → if unswitch misses a case, base drifts; fingerprint test in step 4 catches; fall back to snapshot path for attr deltas.
- Item builds much slower than synthetic → measured: within budget (step 10). Re-plan phase 5 limits from step 10 numbers.
- Slice scope creep → time-box 20h; generalization deferred to phases 3–5.

## Security Considerations
- Sandbox before Launch.lua; worker env allow-list; decode cap 8 MiB. `POB_SRC_DIR` is dev/test only, never a user setting. <!-- audit A3 -->
- Do not weaken lifted sandbox (captured locals, text-only loaders, fixed-root searcher, `__host = nil`); escape tests run in CI.

## Next Steps
- **User:** GUI import of 1 slice code + `caster_es` rare template check; decide `git init` + GitHub private remote.
- [Phase 2](./phase-02-scaffold-and-pinned-pob-source.md) wraps slice in Tauri app + pinned source download (per-file sha1 check, A3). Phase 2 can start on code now; GitHub repo and poe.ninja check are user inputs.

## Unresolved
- Escape test count: plan said 7 ported + 4 added (11); file has 9 tests, 4 extra escapes folded into one test.
