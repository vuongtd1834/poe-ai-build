# Tester report: Phase 1 vertical slice (2026-12-09)

Env: Linux x86_64, 12 cores, Rust 1.91, PoB 0.24.0 from spike checkout.

## 1. Tests (`cargo test --release --all-targets`)
Result: **43 passed, 0 failed, 0 ignored**. Build ~45s cold.

| Target | Passed | Time |
|---|---|---|
| lib unit tests | 20 | 0.00s |
| eval_ops_consistency_tests | 2 | 4.84s |
| lua_sandbox_escape_tests | 9 | 0.00s |
| vertical_slice_golden_tests | 2 | 38.3s (slowest) |
| zlib_code_roundtrip_tests | 2 | 2.07s |
| greedy_optimizer_tests (NEW) | 8 | 0.00s |

Clippy (`cargo clippy --all-targets`): exit 0, **no warnings**, 0.58s.
Coverage: **not measured**. `cargo-llvm-cov` and `tarpaulin` not installed.

## 2. Slice run (`--pob spike/.../pob --top 3 --bench`)
Exit 0, wall 23s, peak RSS 511 MB (`/usr/bin/time`), bench `peak_rss_mb` 499.5 (< 700 OK).

| combo | final_valid | dps | final_score | skeleton_score | code |
|---|---|---|---|---|---|
| Stormweaver/Arc | true | 2368.1 | 12.44 | 9.83 | eN... |
| Stormweaver/Comet | true | 6006.5 | 13.46 | 13.27 | eN... |
| Stormweaver/Freezing Shards | true | 875.5 | 11.45 | 8.95 | eN... |

- All checks pass: valid, dps>0, final>=skeleton, code prefix `eN`, no per-result `error`, no warnings.
- Optimize: 3.6-7.5s per combo; evals 66-132.
- Bench (`mean_ms` / `p95_ms` as emitted): fast batch1 7.2/18.1, fast batch8 3.4/3.9, fast batch32 5.8/9.7, snapshot batch8 99.5/104.3. Fast path ~29x faster than snapshot at batch 8.
- Worker startup 1.1s, Lua mem 173 MB.

## 3. Error scenarios (CLI)
| Input | Exit | Message | Verdict |
|---|---|---|---|
| `--top 0` | 2 | `--top must be >= 1` | OK |
| `--top abc` | 2 | `--top must be a number` | OK |
| `--bogus` | 2 | `unknown argument --bogus` | OK |
| `--combo NoColon` | 2 | `expects Ascendancy:Skill` | OK |
| `--profile nope` | **1** | `vertical slice failed: unknown profile nope` | **Expected 2** (see Issues) |
| `--combo Nope:Spark` | 1 | `combo Nope:Spark not in the shortlist for Sorceress` | OK |
| no `--pob`, no env | 1 | `pass --pob DIR or set POB_SRC_DIR` | OK |
| `--pob /nonexistent` | 1 | `worker startup_failed: No such file or directory` | OK, no hang (0.1s) |
| `--pob <empty dir>` | 1 | same as above | OK, no hang |
| `--pob <dir with bogus Launch.lua>` | 1 | same as above | OK, no hang |

Note: bad PoB root message is terse (raw os error 2). Could name the missing file.

## 4. Leftovers
- `--pob-worker` processes after runs: **none**.
- `$TMPDIR` (/tmp) `pob-worker-*` dirs: **none** (worker ScratchDir cleanup works).
- 25 `/tmp/pob-headless-spike-*` dirs exist. All predate this session's test run (created 12:22-12:34 local, from phase-00 spike). Not created by these runs. Left untouched.

## 5. Greedy optimizer coverage (new tests)
Added `src-tauri/tests/greedy_optimizer_tests.rs` (~190 lines). Uses fake `BuildSession`, no PoB. Deterministic.
Covers:
- best gain wins, ties go to earlier candidate, stops on non-positive gain (trace, iterations, evals, commits)
- `min_gain_abs` threshold blocks commit (gain ~0.98 < 1.0)
- `max_evals` truncates batch and stops
- `max_iters` cap
- invalid candidate never accepted when current valid (higher-value "Bad" gem skipped)
- cancel before start -> `Cancelled`, zero evals
- cancel mid-run -> `Cancelled` at next iteration
- identical inputs -> bit-identical traces

All 8 pass first run. Hand-computed expected values matched.

Gap: `move_generator.rs` still has no unit tests. Untested:
- `attribute_fixes`: donor selection (surplus >= 5), `needed` count, dedupe of n=1 vs n=needed
- `branch()`: chain walk stops at notable/keystone/start/degree!=2
- `best_paths`: ratio sort, tie-break by node id, `max_len` cap
- `TreeAdd` and `TreeSwap` candidates (only support swaps hit by greedy tests, since tree empty)
Feasible with synthetic `TreeDump` (`TreeGraph::new` is pub). Not added this pass (scope). Recommend next.

## Issues
1. **`--profile nope` exits 1, not 2.** Profile validated in `run()` (examples/vertical_slice_cli/main.rs:64), not in `parse_args`. Fix: validate in parse_args. Not changed (impl file, out of scope).
2. Coverage not measured. Install `cargo-llvm-cov` to get line/branch/function %.
3. 25 stale `/tmp/pob-headless-spike-*` dirs from spike; cleanup or fix spike harness to remove on exit.

## Critical blockers
None. All tests pass, slice valid, no leaks from worker.

## Unresolved questions
- Should `--profile` bad value be exit 2 (usage) or 1 (runtime)? Plan says bad args -> 2.
- Install coverage tool (`cargo-llvm-cov`) to get numbers? Needs approval for install.
- Add move_generator unit tests now or in phase 2?
- Remove the 25 spike scratch dirs in /tmp? Left in place.
