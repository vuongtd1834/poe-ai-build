# Phase 3 — Worker pool, RPC hardening, process-tree cleanup, full data dump

## Context Links
- [Phase 1 slice](./phase-01-vertical-slice-single-class.md) (worker, RPC subset, sandbox), [Phase 2](./phase-02-scaffold-and-pinned-pob-source.md) (version store leases)
- [Research 01 §1, §4, §6](./research/researcher-01-pob-poe2-headless-report.md), [Audit](./reports/audit-261209-plan-adversarial-review.md) (A2, A5, A7, A8, A11, A12, A14, A15)
- Next: [Phase 4](./phase-04-build-engine-generalized.md)

## Overview
- Priority: P1. Status: complete locally (Windows run pending; windows-compile CI job added, never run). Effort: 20h. Depends: phase 2.
- Re-review 8.5/10, 0 critical. Open: N5 (breaker counts crashes pool-wide), T1-T4 test gaps, L8/L9, L12 (per-file sha1 in CI fetch), L13 (3 files 200-230 LOC).
- Turn slice's single worker into a robust pool bound to an immutable `JobEnv`; kill whole process trees; failure policy; full data dump with PoB-native support compatibility.

## Key Insights
- Pool spawns only with `JobEnv {pob_root, pob_version, dump_path, ...}`; worker ready banner reports pobVersion → mismatch rejected. <!-- audit A7 -->
- Windows Job Object `KILL_ON_JOB_CLOSE` (+ per-worker memory limit); Unix process group/setsid + kill group, Linux `PR_SET_PDEATHSIG`; worker watchdog polls parent PID → exit. Shared by workers and Claude chain. <!-- audit A8 -->
- Worker state integrity: generation id per spawn, base hash per (slot, generation), fingerprint check every ~50 calls, response id mismatch → kill. <!-- audit A12 -->
- Support compat computed by PoB's own matching at dump time (not re-implemented in Rust). <!-- audit A11 -->

## Requirements
Functional
- Methods: `ping`, `info`, `dump_data`, `new_build`, `load_code`, `load_xml`, `apply_ops`, `commit_ops`, `eval_ops`, `calc`, `fingerprint`, `export_code`, `export_xml`, `shutdown`.
- Per-method timeouts: startup 120 s, `dump_data` ≥ 300 s, calc/commit_ops 30 s, eval_ops 30 s per batch (≤ 64 candidates). <!-- audit A14 -->
- Circuit breaker: K=3 startup failures/crashes in M=5 min → fail job `AppError::Pob{startup_failed}`; backoff between spawns. <!-- audit A14 -->
- Memory cap via Job Object / `RLIMIT_AS` (verify LuaJIT tolerance; else mlua memory limit if supported). <!-- audit A14 -->
- Pool size = `min(cores-1, (avail_ram-2GB)/rss_est, 8)` (const cap; no setting); `rss_est` = 0.6 GB (spike peak ~0.49 GB + margin; phase 1 step 10 updates). <!-- audit A1 -->
  - Spike 0a update: worker sets GC `setpause 150` after init (peak RSS 483–493 MB vs 640–662 MB default); startup 1.1–1.2 s, build load 0.5–1.4 s.
- Full dump: classes/asc, tree (`isAttribute`, kinds, links, asc, weapon-set flag), gems (skillTypes, weapon reqs, spirit, max level), support→active compat matrix from PoB logic, uniques, bases. **No mods** (static templates). <!-- audit A5, A11, A13 -->
- Dump single-flight per version; written via `write_json_atomic`. <!-- audit A14 -->
Non-functional
- stdout = protocol only (`io.output(io.stderr)`, print/ConPrintf → stderr); stderr drained in own task. <!-- audit A12 -->

## Architecture
RPC (JSON lines):
```
-> {"id":7,"gen":3,"method":"eval_ops","params":{"candidates":[[op,...],...]}}
<- {"id":7,"result":[{"path":"fast","stats":{...},"warnings":["SupportNotApplied:..."]},{"error":{...}}]}
<- {"id":7,"error":{"code":"invalid_id"|"lua"|"dirty","message":"..."}}
ready: {"id":0,"result":{"ready":true,"pobVersion":"0.x.y","commit":"abcd1234","gen":3}}   # parent checks vs JobEnv
id or gen mismatch -> parent kills worker                                                # A12
StatsSummary: dps{source: hit|dot|minion, value}, life, es, ehp, maxHit{...}, res{...}, spirit{used,max},
  moveSpeed, warnings[]   # DPS source by archetype, minion via output.Minion.*            # A9
```
```
pob_worker/ worker_pool.rs (JobEnv-bound, semaphore, respawn, recycle 200 loads/RSS), pool_sizing.rs,
            process_tree_guard.rs (JobObject | pgid+PDEATHSIG), circuit_breaker.rs, worker_process.rs (+gen, timeouts)
            worker_main.rs (+ parent watchdog thread)
pob_data/   data_dump_cache.rs (single-flight), tree_graph.rs
```

## Related Code Files
Create:
- `/home/vuongtd/Projects/Personal/pob-ai/src-tauri/src/pob_worker/{worker_pool.rs,pool_sizing.rs,process_tree_guard.rs,circuit_breaker.rs,job_env.rs}`
- `/home/vuongtd/Projects/Personal/pob-ai/src-tauri/src/pob_data/data_dump_cache.rs`
- `/home/vuongtd/Projects/Personal/pob-ai/src-tauri/tests/{worker_pool_fake_child_tests.rs,process_tree_guard_tests.rs,circuit_breaker_tests.rs,rpc_protocol_tests.rs,pob_golden_stats_tests.rs,support_compat_tests.rs}`
Modify (from slice):
- `/home/vuongtd/Projects/Personal/pob-ai/src-tauri/src/pob_worker/{worker_main.rs,worker_process.rs,rpc_protocol.rs,lua_sandbox.rs}`
- `/home/vuongtd/Projects/Personal/pob-ai/src-tauri/src/pob_worker/lua/{rpc_dispatch.lua,build_mutations.lua,stats_summary.lua,data_dump.lua}`
- `/home/vuongtd/Projects/Personal/pob-ai/src-tauri/Cargo.toml` (+ `sysinfo`, `windows-sys` Job Object, `libc`)
- `/home/vuongtd/Projects/Personal/pob-ai/scripts/fetch-pob-source-for-ci.sh` (create; pinned commit, re-verify vs embedded hash) <!-- audit A3 -->

## Implementation Steps
1. `job_env.rs` (immutable, holds version-store lease); pool constructor requires it. <!-- audit A7 -->
2. `process_tree_guard.rs`: assign each child to Job Object (Windows) / own pgid + PDEATHSIG (Linux) / pgid (macOS); `worker_main` watchdog thread exits when parent PID gone. <!-- audit A8 -->
3. `worker_process.rs`: gen id, per-method timeouts (monotonic clock), id/gen check → kill. <!-- audit A12, A14 -->
4. `worker_pool.rs`: acquire guard, respawn via circuit breaker, recycle, fingerprint every ~50 calls (calc of base vs cached base stats → mismatch = kill + respawn). <!-- audit A12, A14 -->
5. Lua: `commit_ops` transactional (slice semantics) + delete items added; `eval_ops` restores snapshot / unswitches attrs even on error; mark dirty on unexpected error → parent reloads base. <!-- audit A12 -->
6. `data_dump.lua`: compat matrix via PoB support matching; `stats_summary.lua` warns `SupportNotApplied` when socketed support doesn't apply; DPS source per archetype. <!-- audit A11, A9 -->
7. Sandbox contract tests re-run under pool (every spawn uses same restricted StdLib). <!-- audit A2 -->
8. CI fetch script → cached `POB_SRC_DIR`; golden tests env-gated (no network in tests).
9. Tests: fake child (crash, hang, id mismatch, startup failures → breaker), process tree killed on guard drop, golden stats ±1%, compat matrix spot checks vs GUI.

## Todo List
- [x] JobEnv + lease <!-- audit A7 -->
- [x] Process tree guard + watchdog <!-- audit A8 --> (watchdog deletes only `pob-worker-*` dirs, N7)
- [x] Per-method timeouts, gen/id checks <!-- audit A12, A14 -->
- [x] Pool: respawn, breaker, recycle, fingerprint <!-- audit A12, A14 --> (health-check RPC error → discard + WorkerDirty, N3; N5 open)
- [x] Memory cap <!-- audit A14 -->
- [x] Transactional commit_ops, side-effect-free eval_ops + dirty handling (delivered in phase 1: `worker_dirty`, poison on protocol error, id-first check H2) <!-- audit A12 -->
- [x] Per-method timeouts + gen check (id check done in phase 1)
- [x] Phase 1 follow-ups: L1 reject NUL byte in `PathPolicy::allows`; L2 fast/snapshot routing decided up front (`is_fast`); L9 double `BuildModList` in snapshot; L11 `ConfigTab` placeholders in undo state (test `config_snapshot_evals_restore_the_committed_build_exactly`). Confirmed closed by phase 3 review.
- [x] Full dump: compat matrix, isAttribute, no mods <!-- audit A5, A11, A13 -->
- [x] Single-flight dump cache <!-- audit A14 -->
- [x] CI source fetch + re-verify; golden tests (env-gated). Open: L12 per-file sha1 in fetch script.

Open test gaps (T1-T4): drift injection; >25-commit checkpoint replay after kill; `eval_chunks`/`ReplayLog` unit tests; replay error → WorkerDirty session test.

## Success Criteria
- Kill -9 worker mid-call → that call errors, next succeeds; 3 rapid startup failures → job fails `startup_failed`.
- Dropping pool / killing app leaves zero `--pob-worker` processes (Linux + Windows).
- 1000 `eval_ops` candidates (mixed fast/snapshot): no drift; fingerprint never trips on healthy worker.
- Dump < 300 s; compat matrix agrees with GUI on 10 spot checks.

## Risk Assessment
- `RLIMIT_AS` breaks LuaJIT allocator → use RSS polling + kill instead on Linux.
- Compat matrix size large → store sparse (support → [active skillIds]).
- Fingerprint false positives (GetTime=0 caches) → compare stable stat subset only.

## Security Considerations
- Restricted stdlib each spawn; env allow-list; fixed args; root from lease only (under `<data>/pob/`). <!-- audit A2, A15 -->
- No orphaned processes after crash (A8).

## Next Steps
- [Phase 4](./phase-04-build-engine-generalized.md) generalizes engine over full dump.
