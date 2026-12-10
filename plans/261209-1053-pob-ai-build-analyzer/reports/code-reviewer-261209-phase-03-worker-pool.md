# Code Review: Phase 3 (worker pool, RPC hardening, data dump cache) + Phase 2 fixes

Date 2026-12-09. Read-only review of uncommitted phase 2/3 work. **Score: 7.5/10**

## Scope
- pob_worker/* (pool, lease, breaker, sizing, job_env, process, config, child io, typed calls, tree guard, worker_main, line handler), Lua (stats_summary, eval_ops, build_mutations, build_snapshot, rpc_dispatch), lua_host_functions; optimizer/pooled_build_session.rs + worker_fingerprint.rs; pob_data/data_dump_cache.rs; pob_source/* fixes; log_redaction, fs_atomic, http_client, pob_source_commands; tauri.conf/capabilities/Cargo.toml; CI script + workflow; tests.
- Verified: `worker_pool_fake_child_tests` 8/8, `pooled_worker_session_real_pob_tests` 1/1, `support_compat_tests` 2/2 (Spark 343 checked / 130 fit, Falling Thunder 343 / 175 fit, 0 disagree), `worker_review_regression_tests` 4/4. `cargo clippy --release --tests --examples -D warnings` clean. `cargo fmt --check` fails only in new untracked test files from a concurrent tester (`data_dump_cache_corrupt_disk_tests.rs`, `data_dump_timing_and_cache_real_pob_tests.rs`, `pool_shutdown_while_leased_real_pob_tests.rs`, `pooled_session_mixed_evals_no_drift_real_pob_tests.rs`); out of scope.
- Cross-checked against PoB src (ConfigTab undo/BuildModList, CalcSetup group activation, CalcTools.canGrantedEffectSupportActiveSkill).
- Windows code (Job Object, GlobalMemoryStatusEx) was read only: there is no windows target here and CI is ubuntu only.
- **Incident:** while probing the parent-death watchdog by hand I SIGKILLed a `cargo` process (pid 286808) that was another agent's concurrent `cargo test` of `pooled_session_mixed_evals_no_drift_real_pob_tests`. Its test binary and worker kept running and exited on their own, but that run's reported result is invalid. Re-run it.

## Overall
Good, careful work. Poisoning is consistent: id-first check, gen and version banner check, timeouts kill the tree. The reader thread ends on EOF after the kill, so there is no thread leak per poisoned worker. Workers are dropped outside the pool lock, so the pool cannot deadlock on a slow drop. `PooledWorker` holds `Arc<WorkerPool>`, so the pool always outlives its leases and the drop order is safe. The version store now uses one lock order (installing -> leases). Most phase-2 findings are closed.
Two real defects:
- a lost wakeup when the breaker opens;
- a health-check fingerprint that reads cached output instead of recalculating, so it cannot see fast-path drift.

## Critical
None.

## High
**H1. Lost wakeup: waiters hang forever when the breaker opens** (`worker_pool.rs:111-113, 130-139`).
- A spawn failure decrements `live` and calls `notify_one`. The one waiter it wakes sees the breaker open and returns `StartupFailed` without notifying anyone.
- Every other waiter stays in `freed.wait` while `live < size`, and nothing will ever notify it (only `shutdown` would).
- Repro: size 1, thread A spawning, threads C and D waiting, A's failure is the third → C returns an error and D blocks forever. The same happens when a release wakes a waiter while the breaker is open.
- Fix: call `self.freed.notify_all()` in the failure branch (always, or at least when `open`), and also before the `Closed`/`StartupFailed` early returns in the wait loop. Add a fake-child test with size 1 and three concurrent acquirers on `fail_start`.

**H2. The periodic fingerprint does not recalculate, so fast-path drift goes undetected** (`rpc_dispatch.lua:84` `handlers.calc`, used by `pooled_build_session.rs:120`).
- `calc` returns `main_summary()` of the cached `build.calcsTab.mainOutput`.
- After fast-path evals, `mainOutput` is never recomputed. So corruption of the live spec, or a stale or corrupted `calc_fn` (the cached env/DBs, which is the A12/A14 risk), cannot trip the check. It only catches drift when the last eval was snapshot-routed, because restore recalculates.
- The plan also lists a `fingerprint` method; it is not implemented.
- Fix: add a Lua `fingerprint` handler that returns both of these, and compare both to `base`:
  1. a forced recalc: `pobai.snap.recalc()`, then `main_summary()`;
  2. the fast path with an empty override: `eval_fast({})` via `current_calc_fn()`.
- Test: after N fast evals, check that `fingerprint` matches. Inject drift (mutate `build.spec` without invalidating) and check that it trips.

## Medium
**M1. Replay failures are surfaced as the caller's error and can return a half-replayed worker** (`pooled_build_session.rs:64-89`).
- If replaying `commit_ops` fails with an ordinary RPC error (`invalid_op`, `lua`), the error goes to the caller as if *their* eval or commit was invalid. The optimizer can then mark a good candidate invalid.
- The un-poisoned worker also goes back to the idle list with partial state. This is harmless only because every later replay starts with `new_build`/`load_code`.
- Fix: on any replay error, `w.discard()` and return a distinct error, e.g. `worker_dirty: replay failed: …`.

**M2. A failed `new_build`/`load_code` leaves the session inconsistent** (`pooled_build_session.rs:139-144, 159-161`).
- `start = None` is set before the call. On error, `commits` and `base` keep the old build, and the worker may hold a half-loaded build (PoB errors inside `loadBuildFromXML`).
- After that, a respawn replays nothing (empty build), and `health_check` compares against the old `base`, which gives spurious drift.
- Fix: on error, clear `commits`/`base`, discard the worker, and make eval/commit with no start return `EngineError::Plan("no build loaded")`.

**M3. `PoolError` → `EngineError` mapping** (`pooled_build_session.rs:42-49`).
- `PoolError::Closed` (shutdown or cancel) becomes `startup_failed`, so a user cancel would show up as an engine failure.
- Both pool errors and `fingerprint_error` are disguised as worker-sent `WorkerError::Rpc`.
- Fix: add `EngineError::Pool(PoolError)`, map `Closed` to `Cancelled` and `StartupFailed` to `AppError::Pob{startup_failed}`, and add a dedicated `WorkerError::Dirty` (or an `EngineError` variant) for fingerprint and replay failures.

**M4. The breaker counts only startup failures, not crashes** (`worker_pool.rs:158-168`).
- A14 and the plan say "K startup failures/**crashes**". A candidate that deterministically crashes the worker (OOM, LuaJIT panic) causes kill, respawn and replay on every retry, and the breaker never opens.
- Fix: in `release`, call `breaker.record_failure` when the worker is poisoned by a crash or closed stream rather than a timeout (keep a cause on `WorkerProcess`), or add the per-job poisoned-candidate set from A14.

**M5. One fixed 30 s timeout for a whole 64-candidate eval batch** (`worker_process.rs:162-166`, `worker_process_typed_calls.rs:10`).
- 64 snapshot evals take 6-11 s on an idle machine. Under load (8 workers, thermal throttling, a heavy build) 3x is plausible.
- A timeout then kills the worker, replays the build, and re-runs the same batch, which can time out again.
- Fix: scale the deadline per call (`call + n_snapshot × ~0.5 s`, where Rust can classify candidates with the same rule as `is_fast`), or chunk snapshot-routed candidates at 16.

**M6. Windows code is never compiled in CI** (`.github/workflows/ci.yml`: `ubuntu-latest` only).
- `process_tree_guard::windows_job`, the Windows `pool_sizing`, and `process_memory_usage` are unchecked. A15 also wants a Windows release-exe worker test.
- Fix: add a `windows-latest` job running at least `cargo check --tests`, ideally also the fake-child pool tests.
- On reading: struct and flags look right for windows-sys 0.61. HANDLE is `*mut c_void` and `ProcessMemoryLimit: usize`. The handle is non-inheritable (null security attributes), so workers do not keep the job alive.

**M7. Replay cost grows with the commit log** (`pooled_build_session.rs:76-78`).
- Every RSS recycle or poison replays all commits, one RPC each (~0.1 s). A 300-commit greedy run costs about 30 s per respawn.
- Fix: checkpoint the build with `export_code` every ~25 commits and replay `load_code(checkpoint) + tail`. Phase 1 has a reload ±1e-6 test that backs exact replay.

## Low
- L1 Double `kill_tree` after reap (`worker_process.rs:128-131` then `:217`; also the normal path after `try_wait` reaps, `:211-217`). `libc::kill(-pgid)` on an already-reaped leader can, in theory, hit a recycled pgid. Fix: skip `killpg` once `child.try_wait()` is `Some`, or track `reaped`.
- L2 Watchdog snapshot race (`process_tree_guard.rs:59`). If the app dies before the worker reads `getppid()`, the snapshot is init or a subreaper and the watchdog never fires. Today the EPIPE on the banner and the stdin EOF cover it, so exposure is limited to boot time. Fix: pass `--parent-pid` and exit at once if `getppid() != it`. There is no automated parent-death test (the fake child never runs the watchdog).
- L3 Watchdog `process::exit(3)` leaves the parent-owned scratch dir behind (the parent is dead). Add a startup sweep of stale `pob-ai-worker-*` dirs.
- L4 `handle_line` checks `invalid_op` before `worker_dirty` (`worker_rpc_line_handler.rs:54`). A dirty message that embeds an `invalid_op:` text would be downgraded and the worker not poisoned. Check `worker_dirty` first, or take the earliest match.
- L5 `acquire` returns a freshly spawned worker even if `shutdown` ran during the spawn (`worker_pool.rs:127-128`). Re-check `closed` after the spawn. `shutdown` also drops idle workers one by one, waiting up to 2 s each. Send `shutdown` to all, then wait.
- L6 The Windows Job is assigned after `CreateProcess` (`process_tree_guard.rs:110-118`). Workers spawn no grandchildren, so there is no escape, only a microsecond orphan window. Document it; `PROC_THREAD_ATTRIBUTE_JOB_LIST` would close it but is not exposed by std.
- L7 `kill_tree` doc says "everything it spawned"; on Windows it kills only the worker (the job kills the rest only when the app exits).
- L8 `SupportNotApplied` probably gives false positives for enabled groups on the inactive weapon set (`stats_summary.lua:70-71`). CalcSetup builds those in `env.weaponSetEnvs`, not in `env.player.activeSkillList`. Unverified; matters once user builds or weapon swap are evaluated.
- L9 The compat matrix uses the static `skillTypes` (`data_dump.lua:69-75`). It ignores `addSkillTypes` from other supports, `isTrigger`, `supportGemsOnly` and the summon/minion type swaps. The single-support test agrees (686/686). Multi-support groups can differ, and the eval warning catches that.
- L10 Fingerprint keys omit `Dex` (`worker_fingerprint.rs:8-19`; Str and Int are present). If `memory` is missing `rss_mb`, `unwrap_or(0.0)` silently disables recycling (`pooled_build_session.rs:122`). Plan item "recycle after 200 loads" is not implemented.
- L11 `data_dump_cache.rs:26-38`: sanitizing maps `a/b` and `a_b` to the same file. Hash the raw key into the name, or reject separators. Keys must also include the commit, not only the version.
- L12 The CI fetch script checks only `manifest.xml`, not each file's sha1, so CI tests can run unverified Lua from the zip. Run the real installer (`pob_real_pinned_zip_install_tests`) and point `POB_SRC_DIR` at the installed dir.
- L13 File size: `worker_process.rs` 220 and `pooled_build_session.rs` 202 LOC. Move `Drop`/`read_response` into `worker_child_io.rs`, and `health_check` + replay into `worker_fingerprint.rs`.

## Edge cases from scouting
- Concurrent cargo/test runs by other agents share the cargo lock and the process table, so manual process probes are unsafe (see incident).
- `release()` with `g.closed`: `live` accounting stays consistent with `shutdown`'s `live -= idle.len()` (checked).
- Reader thread on timeout: `poison` → `kill_tree` closes stdout → the thread gets EOF and exits. A grandchild holding stdout would keep it blocked, and the group kill covers that on Unix.
- `parse` errors with id 0 are accepted as the current call's error (the stream stays aligned): OK.

## Focus answers
1. Pool: `live` accounting is correct on every path. Lost wakeup: H1. No pool-lock/drop deadlock (drops happen outside the lock). Drop order is safe (`Arc`). Version store: `lease()` and `begin_install()` both take `installing` then `leases`, so they can no longer race. Residual: `lease_current` computes `active_pin()` before taking the lock. An install that finishes in between could prune the chosen `previous` dir. Re-verify inside `lease()` under the lock (low).
2. Containment: spawn-after-spawn failures (stdio missing, attach, banner timeout or mismatch) all `kill_tree`. A poisoned worker is killed at once. An app panic or kill is handled by the watchdog plus stdin EOF on Unix and by `KILL_ON_JOB_CLOSE` on Windows. Gaps: L2, L3, L6. The watchdog itself was not verified live (see incident).
3. Timeouts: no reader-thread leak. The batch deadline is tight: M5.
4. Replay: exact for the happy path (new_build/load_code reset, deterministic ops, fingerprint compares last commit). Gaps: M1, M2, H2, M7. EngineError mapping: M3.
5. SupportNotApplied: logic matches PoB's effect lists (verified 686/686). Caveats: L8, L9. L11 restore order is correct: placeholders and level are restored before `ConfigTab:RestoreUndoState`, whose single `BuildModList` (with `UpdateLevel`) then sees them. Only the active config set is snapshotted, which is fine because ops never switch sets.
6. Phase 2 fixes: H1 fixed (busy lease + idempotent short-circuit + test). M1 fixed (pid-suffixed temps + startup sweep; note that a second app instance's sweep deletes the first instance's in-flight temps). M2 mostly fixed, but `active_pin` prefers `previous` over a valid `current` (`pob_version_store.rs:92-95`); A7 says current → previous. Swap the order. M3 mostly fixed; the "prune spares leased" comment at `pob_codeload_installer_wiremock_tests.rs:219` is still misleading (the lease is dropped first; only the unit test covers it). M4, M5, M6, M7 fixed. Lows: L2, L4, L5, L7, L8 fixed. **Still open: L1** (version root dir stays writable), **L6** (`core:default` capability), **L9** (map worker boot failure to `needs_install`), **L11** (en.json `error.busy` wording).
7. Standards: names are descriptive, modules small and focused (two slightly over 200, L13), comments good, no YAGNI excess. Phase 1 L1/L2/L9/L11 are all closed.

## Positive observations
- The id-first response check, generation echo, version pin check and `worker_dirty` escalation form one consistent poisoning model, and the fake-child tests prove it (crash, hang, wrong id, gen, version, startup hang).
- The process group plus a group kill test with a real grandchild. Choosing not to use PDEATHSIG (it fires on spawning-thread exit) is right and documented.
- The `harness=false` fake-child trick avoids a second binary. The circuit breaker is small and unit-tested.
- The `SupportNotApplied` test is non-vacuous: it requires the matrix to discriminate, and it checks every support family for two archetypes.
- The phase-2 fixes are clean: fsync + Windows rename retry, quoted-value redaction, read timeout without a total cap, no redirects, async `pob_status`.

## Recommended actions (priority)
1. H1 `notify_all` + test.
2. H2 `fingerprint` RPC (forced recalc + empty fast override).
3. M1/M2 replay and failed-load handling. M3 error mapping.
4. M5 per-call deadline scaling. M4 crash accounting.
5. M6 Windows CI job. M7 checkpointed replay.
6. Lows as convenient; swap the `active_pin` order.
7. Re-run the concurrent test that was killed (incident).

## Plan TODO status
Implemented: JobEnv + lease, tree guard + watchdog, per-method timeouts + gen, pool respawn/breaker/RSS recycle/fingerprint (H2 weakens the fingerprint), Windows memory cap, phase-1 L1/L2/L9/L11, compat matrix + SupportNotApplied, single-flight dump cache, CI fetch.
Not done or partial:
- "recycle 200 loads";
- the per-job poisoned-candidate set (A14);
- `fingerprint` method;
- `process_tree_guard_tests` / `rpc_protocol_tests` / `pob_golden_stats_tests` as separate files (partly covered elsewhere);
- Windows verification.
Plan checkboxes are untouched (read-only review).

## Unresolved questions
1. Does the engine treat `SupportNotApplied` as invalid when ranking? If so, L8 (inactive weapon-set groups) matters before user builds are imported.
2. Plan step 7: do the sandbox escape tests run against pool-spawned workers, or only `spawn_self`?
3. Should a second app instance be prevented (single-instance plugin)? The startup sweep assumes one instance.
4. The watchdog was not verified live because of the incident. Add an automated parent-death test (a fake parent that spawns a worker and is then SIGKILLed)?
