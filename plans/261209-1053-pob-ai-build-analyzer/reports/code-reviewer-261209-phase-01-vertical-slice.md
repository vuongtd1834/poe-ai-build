# Code Review: Phase 1 vertical slice (src-tauri)

## Scope
- Files: src-tauri/{Cargo.toml, src/**/*.rs, src/pob_worker/lua/*.lua, examples/vertical_slice_cli/*, tests/*} (~4.1k LOC src+examples, ~0.55k tests)
- Spec: plan.md Rev 1, phase-01, audit A2/A5/A6/A10/A12/A15, spike report "Phase 1 slice notes", spike review
- Cross-checked against PoB src (PassiveSpec, CalcSetup, Calcs.getMiscCalculator, SkillsTab/ItemsTab/ConfigTab undo, Build.lua)
- Verification: `cargo test --release` 43/43 pass (20 unit, 2 consistency, 8 greedy, 9 escape, 2 golden, 2 zlib); `cargo clippy --release --tests --examples` clean.
  Live worker probe via `cargo run --release -q -- --pob-worker --pob-root <spike pob>` + JSON lines (gem resolution, dump duplicates).

## Score: 7.5/10
Clean, small modules, good docs, real tests (non-vacuous fast==snapshot==commit, 300-eval drift check, failed-commit rollback, determinism, reload ±1e-6).
The lifted sandbox is intact. Main gaps: gem resolution by name (confirmed wrong gem), RPC desync/poison handling, cache invalidation on failure paths,
and the snapshot path has no equivalence test even though support swaps are where most of the gain comes from.

## Critical
None.

## High
H1. **Gem lookup by name selects the wrong gem (confirmed).** `build_mutations.lua:94-99` `gem_id_by_name` takes the first `pairs(build.data.gems)` hit. The dump has duplicate names:
   `Lightning Bolt` (SkillGemLightningBolt and SkillGemUniqueBreachLightningBolt, both active spells with Damage), `Unleash` (one active, one support), `Mace Strike` x3, `Spear Stab` x2.
   Probe: 4 of 4 runs committed `gemId=".../SkillGemUniqueBreachLightningBolt"` (the unique-item variant). Rust's `plan_main_group` `.find` on the id-sorted dump picks the regular gem.
   So Rust plans one skill and the worker evaluates and exports another. `pairs` order is also not guaranteed, which threatens determinism.
   Fix: add `id` to `GemSpec` (the dump `id` = data.gems key), resolve with `build.data.gems[id]` in Lua, and keep `name` only for display.
   Exclude `UniqueBreach`/item-granted variants from the shortlist. Add a test for a duplicate-name gem.
H2. **RPC desync is not fatal (A12: "id mismatch -> kill worker").** `worker_process.rs:268-276` returns `resp.error` before it checks `resp.id`, so an error line for another request (e.g. a `parse` error with id 0) is taken as the current call's error.
   After any `Protocol` error the `WorkerProcess` stays usable, and the stream stays misaligned. `examples/vertical_slice_cli/main.rs:86-89` moves on to the next combo with the same worker after any error.
   Fix: check the id first. Add `poisoned: bool`, set it on Protocol/Io errors (and on `worker_corrupt`, see M2). Calls on a poisoned worker fail fast, and the caller respawns.

## Medium
M1. **Cache invalidation on failure paths.**
   (a) `rpc_dispatch.lua:54-76`: `new_build` calls `newBuild()` and only calls `pobai.eval.invalidate()` at the end. An unknown class/ascendancy (or a PoB error during `load_code`'s SetMode/OnFrame) leaves a replaced or half-loaded build with the old calcFn (old cached Player/Enemy DBs).
   The next fast eval then mixes the two states. Fix: call `invalidate()` first (and again at the end).
   (b) `attribute_switch.lua:34,47-60`: `detached_cache` is keyed only by `id:attr` and is never cleared. A `load_code` with another tree version (PoB ships several) reuses nodes copied from the old tree.
   Fix: clear the cache in `M.invalidate()` when `build.spec.tree` changed, or key it by the tree in a weak table.
M2. **A failed restore is reported as an ordinary candidate error.** `eval_ops.lua:34-44`: `restore`+`recalc` run inside `eval_one`'s pcall (lines 50-57). If the restore raises, the result is `{error=...}` and the build is left corrupted with no signal to the parent.
   The same applies to `M.commit`'s rollback (lines 71-75). Fix: wrap restore in its own pcall. On failure raise `worker_corrupt: ...` past the batch, and have Rust map it to poison + respawn (H2).
M3. **Level changes skip `configTab:BuildModList()`.** `build_mutations.lua:157-159` (`set_level`) and `rpc_dispatch.lua:65-66` (`new_build`) set `characterLevel` directly. The GUI handler (Build.lua:209-215) clamps the level to 1..100 and rebuilds the config.
   Without that, `configTab.enemyLevel` and the level-scaled placeholders (ConfigOptions 1995/2036) stay stale. Snapshot evals of `set_level` (the bench, and phase-5 tier derivation) then compute against the wrong enemy level.
   The skeleton is only correct because a `set_config` commit follows. Fix: clamp the level, then call `build.configTab:BuildModList()` in both places.
M4. **Snapshot path has no equivalence test.** `eval_ops_consistency_tests.rs` checks fast==snapshot==commit for fast ops only. For snapshot-routed ops (set_skill_group, set_config, set_level) it checks failure and rollback, but never eval == commit.
   The slice notes say support swaps give most of the gain. Fix: add a test where `eval_ops([[set_skill_group swap]])` stats == `commit_ops` stats, and the same for set_config and set_level.
   Also compare `info.attrs` (not only `allocated`) after a failed commit.
M5. **Bench p95 is over batch averages.** `vertical_slice_bench.rs:31` pushes one value (batch ms / n) repeated n times. For batch 32 x 3 reps, "p95" = mean (spike report: 3.7/3.7).
   The plan criterion "fast p95 <= 20 ms" is not actually measured. Fix: return per-candidate `ms` from the worker (`host.now_ms` around each `eval_one`) and take p95 over those. Keep RPC overhead as a separate number.
M6. **Scratch dir lifecycle.** The worker creates the dir itself (`worker_main.rs:103`), so it leaks whenever the worker is killed (Drop's 2 s timeout -> `kill`, crash, OOM).
   The name is pid+nanos, so the "unpredictable" comment in `worker_scratch_dir.rs:3` overstates it. `create_dir` followed by `chmod` is fine, but `DirBuilder::mode(0o700)` is atomic.
   Fix: the parent creates a random 0700 dir, passes `--user-dir`, and removes it after `wait()` in Drop. The worker keeps its own cleanup as a second line of defence.

## Low
- L1 NUL bytes in paths still pass `PathPolicy::allows` (`lua_host_functions.rs:29-55`; carried over from the spike review). `USER/..\0` resolves inside the root, but C `fopen` truncates it to `USER/..` (directory handle only). Reject `'\0'`.
- L2 `eval_ops.lua:49-59`: when `fast_override` validation fails, the result is labelled `path="snapshot"`. Set the path from `pobai.mut` routing before validating.
- L3 `greedy_optimizer.rs:96-117`: no check that `results.len() == cands.len()` (a longer reply panics at `cands[i]`). There is also no drift guard comparing the committed score with the evaluated `best_score` (cheap detector for fast/commit divergence; log it or fail).
- L4 `greedy_optimizer.rs:100-111`: when the current build is invalid, candidates are ranked by score only. Rank valid candidates first (lexicographic), so a deficit fix wins even when it costs DPS.
- L5 `move_generator.rs:224-231`: deficit fix takes `needed` donors from any attribute with >= 5 surplus. It can push the donor attribute below its requirement, and it hardcodes 5.0 instead of the dump `attribute_bonus`. Cap donors per attribute at floor(surplus/bonus).
- L6 `heuristic_shortlist.rs:86-87`: `dedup_by` only removes adjacent duplicates. Duplicate names give duplicate combo_ids when the pre-scores differ (see H1).
- L7 Connectivity check (`build_mutations.lua:24-45`) validates the whole allocated set with the strict rule. A loaded user build with intuitive-leap-like or `allocExtendedNodes` would reject every node op. This is fine for generated builds; flag it for phases 4/6.
- L8 The detached attribute node copies the tree node (`attribute_switch.lua:54`), so spec-level conquest edits (Timeless jewels, PassiveSpec ~1637+) are not applied in the fast path. The fast path then differs from commit for attribute nodes in a timeless radius. Future user builds; route those nodes through the snapshot path.
- L9 `build_snapshot.lua:19`: `configTab:BuildModList()` runs a second time, because `RestoreUndoState` already calls it (ConfigTab.lua:1305). Small cost on every snapshot eval.
- L10 DRY: the "alloc op with attrs for attribute nodes" builder exists 4 times (`skeleton_builder.rs:45`, `move_generator.rs:172`, bench, tests). Move it to `build_ops.rs` or `tree_graph`.
- L11 `ConfigTab` placeholders are not in the undo state. A snapshot eval of a `set_config` whose `apply` sets placeholders may not be fully reverted when the restored input lacks that var. Unverified; covered if M4's set_config test includes it.

## Focus answers
1. Sandbox: **not weakened.** The prelude is identical to the reviewed fix (captured locals, `path_allowed` removed, text-only load/loadstring/loadfile, fixed-root Lua searcher, preload wiped, jit narrowed). The bridge sets `__host=nil`. `pobai` holds PoB-level Lua only, with no host capability.
   `memory` is Rust-side (`/proc/self/status`, `used_memory`). lcurl is stubbed. Build codes: PoB base64, then Inflate capped at 8 MiB, then PoB's XML parser inside the sandbox. PoB never `loadstring`s build content (only tree files). No host path is reachable beyond the policy (except L1).
2. Eval paths: the override keys match CalcSetup 1082-1116 (addNodes runs first, so `removeNodes[live]` + `addNodes[detached]` correctly swaps attribute nodes, and dealloc+realloc nets out). repItem is fine (templates are 1H, so the 2H Weapon 2 logic in the override has no commit-side twin yet).
   The snapshot covers mainSocketGroup and skill_number (SkillsTab undo), item ids/itemSets/slots (ItemsTab undo), spec overrides/weaponSets, config input and level. Gaps: placeholders (L11), configTab level (M3), invalidation on failure (M1), detached cache (M1b).
3. Protocol: stdout is clean (single locked writer; print/io.write/ConPrintf go to stderr; no io.stdout). Gaps: id-check order, no poison (H2), no timeouts (phase 3 by design), scratch leak on kill (M6). Drop sends shutdown, waits 2 s, then kills. Stdin EOF ends the worker if the parent dies.
4. Engine: Rust pathing matches PoB `nodeDist==0 and not other.ascendancyName` (PassiveSpec:1464). Leaf-chain removal keeps the tree connected. Swap ops (dealloc then alloc) validate the same way per op and as a set. Acceptance is absolute (A6). Determinism holds on the Rust side (BTree/sorted ties); the Lua gem lookup is the exception (H1).
5. Security: env allow-list (PATH/TMP*/SYSTEMROOT/WINDIR); `CI` unset in Lua; no network; decode cap 8 MiB; `POB_SRC_DIR` example/test-only. OK.
6. Standards: every file is < 200 LOC (build_mutations.lua 199, at the limit). Names are descriptive snake_case. Comments are good. YAGNI respected (no unused tokio/base64/log deps).

## Positive
- Two eval paths with batch routing and per-candidate errors. `useFullDPS=true` matches the committed roll-up.
- The detached attribute node avoids live-spec mutation (better than the plan's pre-switch).
- The strict item parse rejects `line.extra`. The worker validates connectivity and never re-paths, which gives eval/commit node identity.
- Tests are meaningful: non-vacuous delta check, NaN/missing keys count as a mismatch, 300-eval drift check, half-failed commit rollback, golden determinism + reload.
- The spike Low items (Inflate/Deflate `nil,err`, UNC path, NaN diff) are closed. The 4 escape tests the audit asked for were added.

## Recommended actions
1. H1 gem id in GemSpec + test; H2 id-first check + poison flag + respawn in the CLI.
2. M1 invalidate-first + detached cache reset; M2 `worker_corrupt` escalation.
3. M3 level/config rebuild; M4 snapshot==commit test (support swap, config, level).
4. M5 per-candidate timing, then re-run the bench and update the spike report table.
5. M6 parent-owned scratch dir; L1 NUL reject; the remaining Lows as convenient.
6. Plan: phase-01 status is still "pending" with an unchecked todo list. Update it once the user's GUI checks (import, ±1%, template lines) are done.

## Metrics
- Tests: 43 pass; clippy clean. Type coverage: Rust fully typed; the Lua boundary uses serde with `lua_list` for empty tables.
- Linting issues: 0.

## Unresolved questions
1. Is the Lua `pairs` order over `data.gems` stable in the vendored LuaJIT build (4/4 identical here), or seeded per state? This doesn't change H1 (wrong variant either way).
2. Should Breach/unique-granted gem variants ever be candidates (needs an item), or be excluded at dump time?
3. M3: confirm the Pinnacle placeholder enemy level for character levels < 82 (affects how much the stale enemy level matters for tier derivation).
4. Windows run of the worker (UNC/verbatim paths, env allow-list) is still pending (spike-windows dispatch).
