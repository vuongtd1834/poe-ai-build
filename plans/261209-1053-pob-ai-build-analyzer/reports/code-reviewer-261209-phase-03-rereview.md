# Code Re-review: Phase 3 (worker pool) after the fixes for the earlier review

Date 2026-12-09. Read-only. Earlier report: `code-reviewer-261209-phase-03-worker-pool.md` (score 7.5).
**Score: 8.5/10. Critical issues: 0.**

## Scope / verification
- Files read:
  - `worker_pool.rs`, `worker_pool_lease.rs`, `worker_process.rs`, `worker_process_typed_calls.rs`, `process_tree_guard.rs`, `worker_main.rs` (args and watchdog), `worker_process_config.rs`, `worker_rpc_line_handler.rs`, `circuit_breaker.rs`;
  - `optimizer/{pooled_build_session, session_replay_log, worker_fingerprint, build_session}.rs`;
  - Lua `eval_ops.lua`, `rpc_dispatch.lua`, `build_snapshot.lua` (recalc), `stats_summary.lua` (KEYS);
  - `data_dump_cache.rs`, `pob_version_store.rs` (active_pin), `.github/workflows/ci.yml`, Cargo.toml target deps;
  - tests `worker_pool_fake_child_tests.rs`, `pool_shutdown_while_leased_real_pob_tests.rs`, and the pooled real-PoB tests.
- Tests run myself (no concurrent cargo at the time):
  - `worker_pool_fake_child_tests`: 11/11 (incl. `breaker_open_fails_every_waiter`, `crash_loop_opens_the_breaker`, `worker_exits_when_its_parent_dies`).
  - lib unit tests: 84/84.
  - `pooled_worker_session_real_pob_tests`: 1/1.
  - `pooled_session_mixed_evals_no_drift_real_pob_tests`: 1/1 (1000 evals, 20 health checks, 46 s).
  - `pool_shutdown_while_leased_real_pob_tests`: 1/1.
  - `cargo clippy --release --tests --examples --locked -D warnings`: clean.
  - `cargo fmt --check`: clean.
- Note: the first compile attempt failed in `src/build_engine/*` (non-exhaustive `Defence::Evasion` match, E0061). Another agent was editing those files at the time; they were modified at 17:20-17:21. A rerun a minute later compiled. Not phase 3, not counted.

## Fix verification
| Item | Status | Notes |
|---|---|---|
| H1 lost wakeup | **Fixed** | `notify_all` on the breaker-open early return (`worker_pool.rs:113`), on spawn failure (:144) and on release (:183). The test has 3 waiters on size 1 and would hang under the old `notify_one`. |
| H2 fingerprint RPC | **Fixed** | `M.fingerprint` = `snap.recalc()` + `main_summary()`, plus `eval_fast({})`. Recalc does not bump `pobai.generation`, so the fast half really exercises the *cached* calcFn, which is the point. Health check compares both. Gap: no drift-injection test (see T1). |
| M1 replay failure | **Fixed** | Discard + `WorkerDirty` (`pooled_build_session.rs:62-76`). A replay mismatch is also discarded. |
| M2 failed start | **Partly** | Log cleared before start: done. Eval/commit with no start is not rejected; see N4. |
| M3 error mapping | **Fixed** | `Closed→Cancelled`, `StartupFailed→StartupFailed`, `WorkerDirty` variant. Mapping to `AppError` is still absent, but EngineError never reaches IPC yet (phase 5). |
| M4 crash accounting | **Fixed** (with caveat N5) | `release` records poisoned workers. The test covers it. |
| M5 batch cost | **Fixed** | `eval_chunks`: fast=1, snapshot=8, budget 64. The Rust `is_fast_path` matches the Lua `is_fast` rule (same 4 ops, ≤1 item). No unit test for `eval_chunks` (T3). |
| M6 Windows CI | **Fixed, but will fail as written** | See N1. |
| M7 checkpoint | **Fixed** (with caveat N2) | Fold every 25 commits. Fold fidelity is backed by `vertical_slice_golden_tests` (an optimized build reloads within 1e-6) and `zlib_code_roundtrip_tests` (1e-12). No test of the checkpoint-then-respawn path (T2). |
| L1/L7 | **Mostly** | The `reaped` guard stops a double kill on the poison path. The doc comment is fixed. Residual: N6. |
| L2/L3 | **Fixed** | `--parent-pid` plus a real reparent test. The watchdog removes the scratch dir. Caveat: N7. |
| L4 | **Fixed** | `worker_dirty` is matched first. |
| L5 | **Fixed** | Post-spawn `closed` re-check: the `if self.lock().closed` temporary drops before `release` locks again, so no self-deadlock. Parallel idle drop via `thread::scope`. |
| L10 | **Fixed** | Dex is in both the Rust keys and the Lua KEYS. A missing `rss_mb` logs a warning. |
| L11 | **Fixed** | FNV-1a suffix (truncated to 32 bit, fine for a handful of keys). Old-name v2 files are left orphaned on disk (harmless). |
| P2 M2 active_pin | **Fixed** | current → previous. |
| P2 M3 comment | **Fixed** | |

## Critical
None.

## High
None.

## Medium (new, introduced by the fixes)
**N1. The `windows-compile` job fails `clippy -D warnings` on test-only cfg leftovers.** Certain from reading; not runnable here.
- `tests/pool_shutdown_while_leased_real_pob_tests.rs:7-10`: the only test is `#[cfg(unix)]`. On Windows, the `PathBuf`, `JobEnv`, `PoolConfig`, `PoolError` and `WorkerPool` imports are unused (`unused_imports`).
- `tests/worker_pool_fake_child_tests.rs:254`: `let mut list` is only mutated by two `#[cfg(unix)]` pushes, so Windows gets `unused_mut`.
- Fix: add `#![cfg(unix)]` at the top of the pool-shutdown test file, and `#[cfg_attr(not(unix), allow(unused_mut))]` on `list` (or build the list with `extend` inside a cfg block).
- Also expect more fallout on the first Windows run that cannot be found by reading. Treat that first run as the real verification of M6.

**N2. A checkpoint export failure makes a successful commit return `Err`** (`pooled_build_session.rs:175-182`).
- `log.committed()` has already recorded the commit, and the worker applied it. Then `export_code()?` fails (a timeout poisons the worker, or an RPC error), and `commit` reports failure.
- Today greedy aborts on any error, so the effect is a spurious job failure. A future retry layer (phase 5) that re-commits would double-apply the ops: alloc of an already-allocated node, or a duplicate skill group.
- Fix: make the checkpoint best-effort.

```rust
if self.log.committed(ops, &s) {
    match self.with_worker(|w| w.export_code()) {
        Ok(code) => self.log.fold(code),
        Err(e) => log::warn!("checkpoint skipped: {e}"), // log stays unfolded, retried next commit
    }
}
```

## Low
**N3. An RPC failure in the health check surfaces as the eval's error and keeps the worker** (`pooled_build_session.rs:106-107`).
- A `lua` error from `fingerprint` or `memory` returns `EngineError::Worker(Rpc)` for an eval that itself succeeded, and the suspect worker stays leased.
- Fix: map any health-check failure to `discard_worker()` + `WorkerDirty`.

**N4. Eval/commit are still allowed with no committed start** (M2 remainder).
- After a failed `new_build`/`load_code`, `log.start == None`. `commit` then pushes into `commits` (`session_replay_log.rs:244-248`), but `replay` returns `Ok(None)` without replaying them (:258-260).
- The check `(Some(base), None)` is then skipped, so a respawned worker silently runs on PoB's default build.
- It cannot happen through current callers, which all `?` on the start.
- Fix: `eval`/`commit`/`calc`/`info` return `EngineError::Plan("no build loaded")` when `log.start.is_none()`. Optionally, `replay` errors if `start` is None but `commits` is non-empty.

**N5. The pool-wide breaker now also trips on timeouts, protocol errors and `worker_dirty`** (`worker_pool.rs:170-175`).
- 3 such events in 5 min (with up to 8 workers) fail the whole job, and healthy idle workers are refused too (`is_open` is checked before `idle.pop`). That matches A14 and is acceptable without the per-candidate poison set.
- Two small fixes:
  1. `PoolError::StartupFailed`'s Display says "failed to start repeatedly", which is misleading for a crash loop. Reword it to "failed repeatedly".
  2. `last_error = "PoB worker crashed or hung"` overwrites the more specific message. Consider keeping the WorkerError text, which would need a cause on `WorkerProcess`.

**N6. L1 residual.**
- `Drop` (`worker_process.rs:217-227`) and `read_response` on `Closed` (:203) reap the child via `try_wait` without setting `reaped`. `kill()` then `killpg`s a pgid whose leader is already reaped.
- The window for pgid reuse is microseconds and it is harmless in practice.
- Fix: set `reaped`, or skip `libc::kill(-pgid)` when `try_wait` returned `Some`. Note the trade-off: the killpg is what kills surviving grandchildren. The ideal is to killpg *before* the reap.

**N7. The watchdog deletes whatever `--user-dir` it was given** (`process_tree_guard.rs:71-73`, `worker_main.rs:75`).
- A manual `--pob-worker --user-dir <real dir>` run from a terminal falls back to `getppid()` = the shell. Closing the terminal then `remove_dir_all`s that dir.
- It is an internal flag, so the risk is low.
- Fix: only remove the dir if its file name starts with `pob-worker-` (the `create_worker_scratch_dir` prefix).

## Test gaps
- **T1** (H2 asked for it): no test injects drift and asserts that `fingerprint` trips. For example: mutate `build.spec` without `invalidate`, or hand-break the cached calcFn via a debug RPC or the fake child. Today only the "never trips when healthy" direction is tested.
- **T2**: no test does more than `CHECKPOINT_EVERY` commits, then a kill, then an eval that replays from the folded code. This is the only path that executes `Start::Code` from a fold.
- **T3**: no unit tests for the pure helpers `eval_chunks` (budget boundaries, all-snapshot, empty) and `ReplayLog` (fold resets commits, `committed` threshold). Both are cheap to add.
- **T4**: no session-level test of M1: replay RPC error → `WorkerDirty` and a discarded worker. The fake child could fail `load_code`.

## Edge cases checked (no issue)
- `acquire` post-spawn `closed` check: the plain `if` releases the temporary guard before `release()` locks again, so there is no deadlock.
- Breaker open via `release` (crash): `notify_all` at the end of `release` wakes waiters, and they fail through the open check.
- A poisoned worker discarded inside `worker()` (replay timeout) is counted once (in `release`). A spawn-time poison is counted once (in the `acquire` Err branch, not in `release`).
- `eval_chunks` cannot produce an empty chunk; one snapshot (8) is always under the budget (64).
- The fingerprint's forced `OnFrame` recalc does not refresh the calcFn (no generation bump), so the fast half tests the stale cache as intended.
- Fold fidelity: the existing reload tests cover the tree, attrs, gems, items and level ops used by the optimizer.

## Positive
- Tight, minimal fixes. The `ReplayLog` extraction is clean.
- The `WorkerDirty`/`Cancelled`/`StartupFailed` variants make failure kinds explicit.
- The parent-death test uses a real reparenting (`sh` + `$$`), not a mock.
- The breaker-waiter test reproduces the exact H1 interleaving.
- The cost-based chunking is simple, and its routing mirrors the worker's.

## Recommended actions
1. N1: fix the two Windows lint leftovers before the first push; watch the first `windows-compile` run.
2. N2: make the checkpoint best-effort.
3. T1 + T2 tests (drift injection; checkpoint + respawn).
4. N3, N4 (small guards), then N5 wording, N7 prefix guard, N6, T3/T4.

## Metrics
- Linting: 0 on Linux. Windows: ≥2 expected warnings, which become errors under `-D` (N1).
- Tests run: 98 (11 fake-child, 84 unit, 3 real-PoB pool), all pass.
- File size: `worker_process.rs` 230, `worker_pool.rs` 208 (L13 deferred).

## Unresolved questions
1. Should the breaker's K scale with pool size, or count consecutive failures, now that it counts crashes and timeouts (N5)? With 8 workers, 3 unrelated timeouts in 5 min end the job.
2. Is a retry layer on `WorkerDirty`/`Worker(Crash)` planned for phase 5? If so, N2 becomes a correctness bug (double commit), not just a spurious failure.
