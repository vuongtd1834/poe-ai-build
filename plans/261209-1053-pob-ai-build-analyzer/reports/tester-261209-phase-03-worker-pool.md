# Tester report: phase 3 worker pool + phase 2 review fixes (2026-12-09)

## Results
- `cargo test --release --no-fail-fast`: 150 pass, 0 fail, 0 skip (lib 77; integration 73 incl. 5 new). Output `--nocapture`, 0 SKIP lines, so real-PoB tests ran against `spike/pob-headless-spike/pob-src/pob`.
- `cargo clippy --all-targets -- -D warnings`: clean (exit 0).
- `cargo fmt --check`: clean (exit 0) after rustfmt on the 4 new test files.
- `pnpm -s lint && typecheck && test`: pass. Vitest 3 files, 7 tests.

Per target (passed/total):
- lib unit: 77/77
- worker_pool_fake_child (harness=false): 8/8
- pooled_worker_session_real_pob: 1/1 (kill -9 path)
- eval_ops_consistency: 2/2
- worker_review_regression: 4/4
- support_compat: 2/2
- vertical_slice_golden: 2/2
- pob_real_pinned_zip_install: 1/1
- pob_codeload_installer_wiremock: 6/6
- greedy_optimizer 8/8, leagues_client 4/4, lua_sandbox_escape 9/9, price_provider 8/8, rate_limiter 11/11, zlib_roundtrip 2/2
- NEW data_dump_cache_corrupt_disk: 2/2
- NEW data_dump_timing_and_cache_real_pob: 1/1
- NEW pool_shutdown_while_leased_real_pob: 1/1
- NEW pooled_session_mixed_evals_no_drift_real_pob: 1/1

Test time: full run about 3 min. Slowest: vertical_slice 38.7 s, mixed-evals 38.7 s, support_compat 11.1 s, pooled real 7.8 s, fake child 5 s.

## Flakiness (5 runs each, no code changes between)
- worker_pool_fake_child: 5/5 pass, 8/8 each, 5.25–5.31 s per run. Breaker ≥1.4 s, blocking acquire, tree kill all stable.
- pooled_worker_session_real_pob: 5/5 pass, 7.6–7.9 s per run.
- Mixed-evals test: 1 SIGKILL in 4 runs. Coordinator confirmed another agent killed the process (pid 286808), so that run is invalid. Re-runs: 3/3 pass (58.6 s, 39.2 s, 37.6 s), then 38.7 s in the final run.

## Phase 3 success criteria (evidence)
1. kill -9 mid-call → call errors, next succeeds: PASS. Real PoB test `pooled_session_survives_kill_and_fingerprint_stays_quiet` kills the worker with `kill -9`; the call fails and the next call replays on a fresh worker with a matching fingerprint. Fake child: `crash_mid_call_errors_poisons_and_the_pool_replaces_the_worker` PASS.
2. 3 rapid startup failures → startup_failed: PASS. `repeated_startup_failures_open_the_breaker` (≥1.4 s backoff, then fail-fast <200 ms).
3. Dropping pool leaves zero `--pob-worker` processes: PASS. `dropping_the_pool_kills_the_whole_worker_process_tree` (worker + `sleep 300` grandchild gone). After all runs, `ps` shows no pob-ai/worker processes. Note: `pgrep -f -- --pob-worker` matches its own shell wrapper, so use a self-excluding filter.
4. Mixed fast/snapshot evals, no drift: PASS. New test: 1000 single-candidate evals through `PooledBuildSession` (alternating fast alloc and snapshot SetLevel, 500 each), 20 health checks, no error, committed build fingerprint unchanged, worker not recycled (live=1). Old test covered 504 batched evals on a raw worker.
5. Dump time: `dump_data` 0.13–0.14 s (4914 nodes, 8 classes, 966 gems), budget 300 s. Cache: memory hit 0.001 ms, disk hit 20 ms after restart, loader not re-run.

## Coverage gaps: what was added
- Dump cache ignores corrupt disk entries (empty, truncated, wrong shape, binary) → reloads and rewrites; path-separator keys stay in cache dir. New file `tests/data_dump_cache_corrupt_disk_tests.rs`.
- Pool `shutdown` while leased: idle killed at once; leased still serves calls; killed on release; acquire → Closed. New file `tests/pool_shutdown_while_leased_real_pob_tests.rs`.
- Circuit breaker window expiry: already covered by unit test `opens_after_k_failures_in_window_and_recovers_after_it` (pool-level expiry not tested).

## BUG / spec gap (repro verified, not fixed)
- **Crash loop does not open the breaker.** Spec: K=3 failures/crashes in 5 min → `startup_failed`. Code (`worker_pool.rs` `release` and `acquire`) counts only spawn failures. A worker that starts OK and dies on every call respawns forever.
  - Repro (temporary test, since deleted): pool size 1, real PoB. 5× { acquire; `kill -9` the worker pid; `calc()` fails; drop }. Result: all 5 acquires succeed with a new pid each. Breaker never opens.
  - Fix option (not applied): call `breaker.record_failure` when a worker is discarded for crash/poison, or narrow the spec to startup-only.

## Not verified / code-read only
- Pool shutdown race: if `shutdown` runs while a spawn is in flight, `acquire` still returns `Ok` for that worker (the closed check is before the spawn). The worker is killed on release, so no leak, but a closed pool hands out one worker. Code reading only, not reproduced.
- PooledBuildSession health-check recycle path (fingerprint drift → discard + replay, and RSS > RECYCLE_RSS_MB → discard) has no test. Drift cannot be injected through the public API; needs a test hook or fake child with new_build/commit_ops/eval_ops.
- Windows Job Object (KILL_ON_JOB_CLOSE, memory cap) and Windows process-tree kill: not run (Linux only).

## Unresolved questions
1. Breaker scope: should crashes after startup count toward K=3? Spec says "failures/crashes"; code says startup only.
2. Compat matrix "agrees with GUI on 10 spot checks" needs the user's Windows GUI check. Not done here.
3. Should the health-check recycle path get a test hook (drift injection) to cover it?
4. Should the shutdown race (acquire during in-flight spawn returns Ok) be fixed or accepted?
5. Source of the SIGKILL on the mixed test: attributed by the coordinator to another agent. Not independently confirmed; no OOM record in kernel log.
