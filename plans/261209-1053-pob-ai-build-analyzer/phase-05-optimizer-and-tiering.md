# Phase 5 — Optimizer (endgame only), tier derivation, halving, S/A/B/C

## Context Links
- [Phase 4](./phase-04-build-engine-generalized.md) (skeleton, scoring, tiers), [Phase 3](./phase-03-worker-pool-rpc-hardening-and-data-dump.md) (pool, eval_ops/commit_ops)
- [Audit](./reports/audit-261209-plan-adversarial-review.md) (A5, A6, A12, A13, A14)
- Next: [Phase 6 calibration](./phase-06-calibration-and-tuning.md)

## Overview
- Priority: P1. Status: pending. Effort: 12h.
- Generalize slice greedy loop onto pool. **Optimize endgame only**; derive league start / mid / mirror deterministically and eval once each; deficit-fix only league start (it gates rank). <!-- audit A13 -->

## Key Insights
- v1 moves: tree swap/add, support swap, deficit fix (res, attr, spirit). Rare-mod-swap and weapon-base-swap cut. <!-- audit A13 -->
- Accept by absolute log-score gain (scores may be negative). <!-- audit A6 -->
- Failed eval ≠ invalid build: retry once on another worker; poison op-hash for this job; degraded result if some combos fail. <!-- audit A14 -->
- Halving must not prune `AttrReqUnmet` before one deficit-fix pass. <!-- audit A5 -->
- Eval unit = one `eval_ops` candidate: fast path (calcFn, ~2 ms synthetic) for tree/item moves, snapshot path (~70–110 ms) for support/gem moves; `max_evals` derived from phase 1 step 10 numbers. <!-- audit A12 -->
- Greedy iteration = one batched `eval_ops` per worker + one `commit_ops` for the winner.

## Requirements
- `Evaluator` trait; pool evaluator caches base per (worker slot, generation, base hash). <!-- audit A12 -->
- Limits: endgame `max_evals` (default 2000 fast-path, provisional; snapshot-path moves capped 200/combo), `max_iters` 40, `min_gain_abs` 0.005, batch ≤ 64 candidates.
- Successive halving: skeleton score → deficit-fix pass on invalid → drop bottom 40% (keep ≥ 6).
- Tier derivation from endgame optimum: trim lowest-value leaves to point budget (+ re-run attribute solver), lower gem levels/support count, swap template tier, drop uniques over cap → eval once; league start gets deficit-fix loop (≤ 30 evals). <!-- audit A13, A5 -->
- Result per combo: `status: ok|invalid|failed`; job `status: complete|degraded{failedCombos}`; fail job if > 30% combos failed. <!-- audit A14 -->
- Cancel checked every iteration; progress events.

## Architecture
```
optimizer/ evaluator_trait.rs, pool_evaluator.rs, move_generator.rs, greedy_optimizer.rs,
           successive_halving.rs, tier_derivation.rs, tier_assignment.rs, poisoned_candidates.rs
```
Greedy loop (A6 math):
```
fn optimize(base, ctx, profile, limits, cancel):
  cur = base; cur_s = score(eval(base)); evals = 1
  for it in 0..limits.max_iters:
    if cancel: return Err(Cancelled)
    cands = move_generator(cur, ctx).filter(|c| !poisoned(hash(c))).take(batch)   # deficit fixes first
    if cands.empty(): break
    res = evaluator.eval_batch(cur, cands)        # Err -> retry once other worker; 2nd Err -> poison hash
    evals += cands.len()
    (best, s) = argmax valid res by score (tie: lower op hash)
    if best.none() or s - cur_s <= limits.min_gain_abs: break      # absolute gain, works for negative scores
    cur = apply(cur, best); cur_s = s; emit progress
    if evals >= limits.max_evals: break
  return (cur, cur_s, trace)
```
Tier assignment (A6 additive guard; failed excluded):
```
fn assign_tiers(rs):              # rs = combos with status ok|invalid (failed excluded from percentile base)
  sort desc by endgame_score; n = len; best = rs[0].score; W = Σ weights(profile)
  for (i, r) in enumerate(rs):
    p = i / n
    t = S if p < .15 else A if p < .40 else B if p < .75 else C
    if !r.league_start_valid: t = max(t, B)
    if best - r.score > ln(2) * W: t = C          # additive gap guard on log scale
    if n < 4 and best - r.score > 0.1 * W: t = max(t, A)
```

## Related Code Files
Create: `/home/vuongtd/Projects/Personal/pob-ai/src-tauri/src/optimizer/{evaluator_trait.rs,pool_evaluator.rs,successive_halving.rs,tier_derivation.rs,tier_assignment.rs,poisoned_candidates.rs}`
Modify (from slice): `/home/vuongtd/Projects/Personal/pob-ai/src-tauri/src/optimizer/{mod.rs,greedy_optimizer.rs,move_generator.rs}`
Tests: `/home/vuongtd/Projects/Personal/pob-ai/src-tauri/tests/{greedy_optimizer_fake_evaluator_tests.rs,tier_assignment_tests.rs,tier_derivation_tests.rs,successive_halving_tests.rs,optimizer_golden_tests.rs}`
Removed vs original plan: per-tier optimization, rare-mod-swap, weapon-base-swap moves. <!-- audit A13 -->

## Implementation Steps
1. Evaluator trait + deterministic fake (supports negative scores, injected failures). <!-- audit A6, A14 -->
2. Pool evaluator: base cache keyed (slot, gen, base hash); re-load on mismatch. <!-- audit A12 -->
3. Move generator (3 move kinds, deficit-first, tier caps).
4. Greedy loop per pseudocode + poisoned set + retry-once. <!-- audit A14 -->
5. Halving with deficit-fix pass before prune. <!-- audit A5 -->
6. Tier derivation + league-start deficit loop. <!-- audit A13 -->
7. Tier assignment + status/degraded handling. <!-- audit A6, A14 -->
8. Golden (env-gated): pilot class end-to-end; record wall time → feeds phase 6.

## Todo List
- [ ] Evaluator trait + fake (negative scores, failures) <!-- audit A6, A14 -->
- [ ] Pool evaluator base cache per generation <!-- audit A12 -->
- [ ] Move generator (tree swap/add, support swap, deficit fix) <!-- audit A13 -->
- [ ] Greedy loop absolute-gain accept <!-- audit A6 -->
- [ ] Poisoned candidates + retry once + degraded <!-- audit A14 -->
- [ ] Halving (no prune before deficit fix) <!-- audit A5 -->
- [ ] Tier derivation (eval once; LS deficit fix) <!-- audit A13 -->
- [ ] Tier assignment additive guard <!-- audit A6 -->
- [ ] Golden + timing
- [ ] Phase 1 follow-ups: L3 check results count == candidates + score drift guard; L4 rank valid candidates first when current build invalid; L5 cap attribute donors by `floor(surplus/attribute_bonus)` (not hardcoded 5.0)

## Success Criteria
- Fake tests: converges, respects max_evals, deterministic, cancel < 1 iteration, negative-score cases correct, injected failures → degraded not crash.
- Pilot class: endgame optimized ≥ skeleton for all survivors; all 4 tiers produced; ≤ 30 min with auto pool size.

## Risk Assessment
- Local optima → accepted v1; LLM explanation notes oddities.
- Derived tiers invalid (attr after trim) → attribute solver re-run + LS deficit loop; mid/mirror flagged if invalid.

## Security Considerations
- Total evals capped; cancel honored; no new surfaces.

## Next Steps
- [Phase 6](./phase-06-calibration-and-tuning.md) tunes constants on real runs.
