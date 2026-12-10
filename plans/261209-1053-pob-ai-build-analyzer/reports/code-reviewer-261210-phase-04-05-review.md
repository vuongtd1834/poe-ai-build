# Code review: Phase 4 re-review + Phase 5 first review

Date 2026-12-10. Uncommitted tree vs HEAD 39b0628.
- **Phase 4: 9.0/10**: 0 critical, 0 high, 1 medium-high (the H3 swap bug, confirmed by a failing test). **Below the 9.5 bar.** One fix gets it there.
- **Phase 5: 8.3/10**: 0 critical, 0 high, 6 medium, 6 low.

## Scope / checks
- Phase 4 fixes: rare_item_templates.rs, data/rare-item-templates.json (v2), attribute_deficit_moves.rs, enumerate_combos.rs, support_fallback.rs, tree_graph.rs (reach_within/path_sum), tree_pathing.rs, scoring_profiles.rs, build_engine/mod.rs (engine_version), tests/skeleton_builder_golden_tests.rs
- Phase 5: tier_assignment, successive_halving, tier_derivation, build_job_types, combo_stages, build_job_runner, greedy_optimizer, pooled_build_session (interaction), examples/vertical_slice_cli/calibration_runner.rs, tests/build_job_runner_golden_tests.rs
- `cargo test --lib`: **99 pass / 1 fail**. The failure is `optimizer::move_generator::tests::attribute_node_add_never_deallocs_the_node_it_attaches_to`, a regression test the tester added at 10:51 for exactly finding P4-M1 below.
- `cargo clippy --tests --examples`: lib clean. 3 warnings in test files (`.err().expect()` in greedy_optimizer_tests.rs:388; `vec!` in optimizer_rank_status_retry_tests.rs:190-191).
- Real-PoB integration tests were not run: a calibration run and another agent's `cargo test --release` were active at the time.

## Phase 4 fix verification
| Item | Status |
|---|---|
| H1 resist not scaled | **Fixed.** `keeps_numbers` (rare_item_templates.rs:91) keeps resist lines. The golden test asserts resist ≥ tier minimum at every tier. |
| H2 attribute reqs at LS | **Fixed (alternative approach).** Attribute lines keep their numbers, so requirements are met at the same rate as endgame. Bases are still lvl 79/80 at LS: base damage/defence is not scaled, so LS absolute numbers are a bit inflated (residual Low P4-L1). Every-tier golden covers Sorceress/Ranger/Warrior, top-1 each (review asked top-3). |
| L1 decimals | **Fixed.** Decimal-aware `flush`, with a test. |
| H3 attribute frontier nodes | **Implemented, with one bug** (P4-M1). |
| L5/L7 donor quota | **Fixed.** floor(surplus/bonus) per donor (attribute_deficit_moves.rs:38). |
| M3 diversity | **Fixed.** pick_diverse + ensure_every_defence are deterministic. Edge: with n < number of defences the replacement can evict a just-restored defence. Irrelevant at n = 60. |
| M4 kit by class | **Fixed for class fit.** `mace_1h` is still unreachable when `Two Hand Mace` is also listed (JSON order). Low. |
| Calibration filters (Attack, corpse, "None" asc) | Correct. support_fallback.rs is fine: bounded 3 rounds, active gem kept. |
| Perf reach_within/path_sum | **Correct.** Equivalent to the old fill (depth = min(budget, max_fill_path), d > 0 = unallocated). The tie epsilon over HashMap iteration is theoretically order-dependent, but only for near-ties within 1e-12 (pre-existing, Low). |
| M1 ln_floor, WEIGHTS_VERSION 3, engine_version() | Done. New side effect: P5-M5. `engine_version()` has no caller yet (Low). |
| M2 penalty weight | Unchanged, w_penalty 2. Acceptable now that H1 is fixed. **Close.** |
| M5 unique selector unwired | Still unwired. tier_derivation.rs:7 documents "v1 does not choose uniques". **Downgrade to Low/deferred.** Uncheck the plan todo or note the deferral. |
| M7 unbounded dump line | **Still open.** worker_child_io.rs:25 uses `BufReader::lines()`. Keep Medium (security hardening), required before release, not a blocker for phase 5/6. |
| Lows L3, L4, L5, L6, L8, L9 | Still open (L3: unique_selector.rs:90 dedup; L5: node_valuation.rs:45 " bow"). All Low. |

### P4-M1 (medium-high, blocks the bar): the attribute-node swap can disconnect its own path
`attribute_deficit_moves.rs:61-99`. Paths come from `reach(&alloc)` over the **full** allocation, but the swap variant then deallocates the cheapest branch `b`. If the path attaches to a node in `b` (likely: the cheapest branch is a frontier leaf, which is exactly where nearby attribute nodes hang), the alloc is disconnected. The Lua connectivity check rejects it, so the candidate turns into a wasted eval, and H3's no-free-points case silently fails. The check at :93 (`b ∩ p`) is dead code: `p` is unallocated and `b` is allocated, so they never overlap. The tester's failing test reproduces it.

Fix: validate the post-swap set. Better still, try the next cheapest branch.
```rust
let mut after: BTreeSet<u32> = alloc.iter().copied().filter(|id| !b.contains(id)).collect();
after.extend(p.iter().copied());
if !ctx.g.is_connected(&after) { continue; }   // replaces the dead b∩p check
```
Taking the 2-3 cheapest branches (not just `min_by`) keeps the fix useful when the cheapest one is the attach point.

### P4-L1: LS bases still lvl 79/80
Base implicit damage/defence is unscaled at LS. That's acceptable for v1, since PoB doesn't enforce level. List it in the UI assumptions.

## Phase 5 findings

### Medium
**P5-M1. `retryable` retries deterministic `invalid_op` errors** (combo_stages.rs:130-132). `EngineError::Worker(WorkerError::Rpc{code:"invalid_op"|"unknown_method"|"lua"})` is a plan or data error: bad template line, unknown gem, rejected dealloc. Running it again gives the same error, which doubles the cost of a whole skeleton or endgame stage (up to 2000 evals). It also runs on the *same* worker, because Rpc errors don't poison it, so "retry on another worker" (build_job_types.rs:30) isn't what happens. Fix:
```rust
pub fn retryable(e: &EngineError) -> bool {
    match e {
        EngineError::WorkerDirty(_) => true,
        EngineError::Worker(WorkerError::Rpc { code, .. }) => code == "worker_dirty",
        EngineError::Worker(_) => true, // io / protocol / timeout / spawn
        _ => false,
    }
}
```

**P5-M2. A tier-derivation failure throws away a good endgame build** (combo_stages.rs:124). `derive_tiers(...)?` is inside `optimize_stage`. Any LS/mid/mirror error (trim dealloc rejected, template op, timeout) marks the combo `Failed` and drops the optimized endgame. `with_retry` then re-runs the full optimization. Fix: run derivation separately, e.g. `let tiers = derive_tiers(...).unwrap_or_else(|e| { notes.push(format!("tier derivation failed: {e}")); vec![] })`, or retry only the derivation. With no LS tier, rank is already capped at B, which is a conservative outcome.

**P5-M3. A panic in one combo kills the whole job** (build_job_runner.rs:45). Inside `thread::scope`, a panic in `f` from real data propagates to `run_job` and then to the Tauri command. Possible sources: `support_fallback.rs:36` `plan.gems[0]`, `unreachable!` at build_job_runner.rs:131, future indexing. Fix: `std::panic::catch_unwind(AssertUnwindSafe(|| f(&mut session, &items[i])))`. On `Err`, store a Failed result (needs `T` = `Result<_, EngineError>`, or map the panic to an error in the caller closure) and replace the session (`session = PooledBuildSession::new(..)`) so a half-used worker isn't reused.

**P5-M4. Derived mid/mirror tiers lose deficit-fix attribute nodes** (tier_derivation.rs:64-83, 136). `trim_to_budget` drops the lowest-value removable leaves first. Attribute leaves added by `new_nodes` (dead ends, value ≈ 0-0.3) are exactly those. The solver re-run can only re-flip, and only LS gets the deficit loop. Mid (lvl 85 vs 92, ~7 points trimmed) will often come out `Invalid`. Fix: skip attribute leaves in the trim while any non-attribute leaf exists, and/or run the deficit-only loop (≈15 evals) for every derived tier, not just LS.

**P5-M5. Mapping score penalises non-area skills by a fixed ~0.46** (scoring_profiles.rs:81). When PoB doesn't report `AreaOfEffectRadiusMetres` (pure projectile/strike skills, likely nil → 0), `ln_floor(0) = ln 0.01 = -4.6`, × 0.10 = -0.46. That's 66% of the ln2·W C-guard, so mapping halving and ranks are biased by an arbitrary ε. Previously (ln1) the gap was ~0.1. Fix: floor at a realistic radius (e.g. `v.max(1.0)` metres), or drop the AoE term when the stat is absent (`s.stats.get(..)` is None). Verify which skills lack the key in a calibration JSON.

**P5-M6. Invalid endgame builds can rank S** (build_job_runner.rs:170-172, tier_assignment.rs:24-63). `ComboStatus::Invalid` (PoB Req/Spirit/SupportNotApplied warning on the endgame build) enters the percentile base with no cap. A small attribute gap costs only about 2·ln(121/116) ≈ 0.08. This follows the spec (`ok|invalid` in the base), but showing an unequippable build as S is misleading. Fix: add `endgame_valid` to `RankInput` and cap invalid at C (or B), keeping it in the base per spec. Small change, plus one test.

### Low
- P5-L1 Ascendancy points are hardcoded to 8 (rpc_dispatch.lua:48) for every tier. The LS (lvl 70) build keeps the full ascendancy, which overstates LS power. Tier param `ascendancy_points` (LS 6?) plus trim of ascendancy leaves.
- P5-L2 Cancellation: `derive_tiers` (tier_derivation.rs:164-173) and `build_skeleton` never check `cancel`. Worst case is a few seconds of latency. Add `if cancel.load(..) { return Err(Cancelled) }` per tier. `PoolError::Closed → Cancelled` mid-job turns every remaining combo into Failed "cancelled" and the job into `Failed` rather than `Err(Cancelled)`, because the cancel flag isn't set. Check `pool.is_closed()` after each stage, or set the flag.
- P5-L3 `StartupFailed` (breaker open) isn't retried, which is correct, but the job keeps pulling combos that fail instantly. Abort the stage on the first StartupFailed.
- P5-L4 Batch ≤ 64 candidates (spec) isn't enforced. The current generator emits at most ~49. Add `cands.truncate(64)` or a debug_assert. Snapshot cap overshoot is ≤ 10 per batch (greedy_optimizer.rs:100).
- P5-L5 calibration_runner.rs `ms_per_eval` = wall / candidate count across a parallel pool, including skeleton and derivation time. Rename to `wall_ms_per_eval` or compute from per-combo timings. Add `engine_version()` to JobResult/the JSON so calibration outputs can be compared.
- P5-L6 Files over 200 LOC without tests inline: build_job_runner.rs 207. Move `rank_and_sort` into tier_assignment.rs (113). The others over 200 are due to inline tests or a test file (move_generator_tests.rs 402, fine).

### Candidate poisoning vs single retry: verdict
**Adequate for v1, with P5-M1 fixed.** `eval_ops` already pcall-wraps each candidate, so per-candidate Lua errors never reach the retry (`r.stats = None`, skipped). Only crashes, timeouts and hangs escape. For those, a deterministic poison candidate fails both attempts and the combo is reported Failed. A14 "reported, not fatal" holds via the 30% rule, at a cost of 2×30 s timeouts plus a re-run. Poisoning would only rescue those rare combos. Two things are needed: log the batch op-hashes on `Timeout` so calibration can tell whether poison candidates exist, and fix the plan text (spec line 15/41 and the `poisoned_candidates.rs` todo) to describe the implemented design.

### Verified correct (Phase 5)
- run_parallel: index-keyed output, AtomicUsize work stealing, poison-tolerant mutex, scoped threads (no `'static`), `threads ≥ 1` with empty input fine. The closure bounds (`Fn + Sync`, `T: Send`) are sound.
- Determinism: every stage restarts from `new_build`/`load_code`. Per-thread worker reuse doesn't leak state (fingerprint every 50 evals). Sorts use total_cmp plus index/id tie-breaks. Halving, ranks and the final order are stable.
- Greedy: validity before score, results-count guard, absolute gain, max_evals truncation, cancel each iteration.
- Halving: 60%, at least 6, failed skeletons excluded, deficit pass before prune (spec A5).
- Tier assignment matches the spec pseudocode exactly. The tester's suite covers the edge cases.
- with_retry is idempotent because each stage starts from a clean committed build (`start_with` clears the replay log).

## Recommended actions (priority)
1. P4-M1: connectivity check in attribute_deficit_moves swap. Makes the failing test pass. **Phase 4 → ≥ 9.5.**
2. P5-M1 retry classification; P5-M2 keep endgame when derivation fails; P5-M3 catch_unwind per combo.
3. P5-M5 AoE floor (before the mapping calibration run); P5-M6 cap invalid endgame rank; P5-M4 mid-tier attribute trim.
4. Lows as time allows. Update the phase-5 plan todo/poisoning text.

## Metrics
- Lib tests 99/100 (1 known-red regression test for P4-M1). Clippy lib: 0. Tests: 3 warnings.
- New/changed LOC reviewed ≈ 2.4k.

## Unresolved questions
1. Does PoB omit `AreaOfEffectRadiusMetres` for pure projectile skills (P5-M5)? Check one bow combo's stats in the calibration output.
2. Intended LS ascendancy points: 6 or 8 (P5-L1)?
3. Should Invalid endgame combos be ranked at all (spec says yes), and if so, what is the cap?
