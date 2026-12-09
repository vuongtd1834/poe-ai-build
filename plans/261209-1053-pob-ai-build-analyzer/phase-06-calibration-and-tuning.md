# Phase 6 — Calibration and tuning (explicit block) <!-- audit A1 -->

## Context Links
- [Phase 4](./phase-04-build-engine-generalized.md) (tiers, presets, templates, weights), [Phase 5](./phase-05-optimizer-and-tiering.md) (limits, tiering)
- [Audit](./reports/audit-261209-plan-adversarial-review.md) (A1, A9, A12, A13), [Brainstorm §6 metrics](./reports/brainstorm-261209-pob-ai-build-analyzer.md)
- Next: [Phase 7](./phase-07-mcp-claude-bridge-league-diff-orchestrator.md)

## Overview
- Priority: P1. Status: pending. Effort: 18h. Depends: phase 5.
- Run the engine (heuristic shortlist, `llmMode=off`) over all classes × 4 profiles, compare with GUI and sanity expectations, tune constants. Output = versioned constants + regression set. No new features.

## Key Insights
- All tunables are consts with versions (`TIERS_VERSION`, `WEIGHTS_VERSION`, `CONFIG_PRESET_VERSION`, `TEMPLATES_VERSION`) → bump on change → cache keys invalidate (phase 7). <!-- audit A14 -->
- `max_evals` set from measured end-to-end ms/eval on 16 GB box with auto pool size; target ≤ 30 min/class. <!-- audit A12 -->
  - Revision 1: plan now assumes 5 ms/fast eval (spike ~2 ms synthetic), `max_evals` 2000 provisional; phase 1 step 10 measures item builds, finalize here.
- Rankings are only as good as config presets; check DPS source per archetype (hit/DoT/minion) on each class. <!-- audit A9 -->

## Requirements
- Dev runner: extend `examples/vertical_slice_cli.rs` → `--all-classes --profile <p> --out <dir>` writes per-class result JSON + timing CSV.
- Tune: budget tier table, config presets, profile weights, node valuation keywords, rare templates, halving ratio, `max_evals`/`min_gain_abs`, tier percentiles.
- Acceptance metrics (per class, endgame): ≥ 90% shortlisted combos valid; league start res-cap hit ≥ 90%; 5 random codes per class import in GUI within 1% stats; wall time ≤ 30 min.
- Regression set: 1 fixed combo per class × endgame → expected score band, stored as golden.

## Architecture
```
examples/vertical_slice_cli.rs (dev runner) -> engine + pool -> results/<class>/<profile>.json, timing.csv
calibration report -> plans/.../reports/calibration-261209-results.md
golden -> src-tauri/tests/fixtures/calibration/<commit-short>/*.json  (env-gated test)
```

## Related Code Files
Modify:
- `/home/vuongtd/Projects/Personal/pob-ai/src-tauri/examples/vertical_slice_cli.rs`
- `/home/vuongtd/Projects/Personal/pob-ai/src-tauri/src/build_engine/{budget_tiers.rs,config_presets.rs,scoring_profiles.rs,node_valuation.rs}`, `build_engine/data/rare-item-templates.json`
- `/home/vuongtd/Projects/Personal/pob-ai/src-tauri/src/optimizer/{greedy_optimizer.rs,successive_halving.rs,tier_assignment.rs}` (consts only)
Create:
- `/home/vuongtd/Projects/Personal/pob-ai/src-tauri/tests/calibration_regression_golden_tests.rs`
- `/home/vuongtd/Projects/Personal/pob-ai/src-tauri/tests/fixtures/calibration/<commit-short>/`
- `/home/vuongtd/Projects/Personal/pob-ai/plans/261209-1053-pob-ai-build-analyzer/reports/calibration-261209-results.md`

## Implementation Steps
1. Runner flags + JSON/CSV output.
2. Baseline run all classes, Balanced profile; list failures by cause (attr, spirit, res, SupportNotApplied, nonsense tree).
3. Fix by tuning consts/templates/keywords (no new mechanisms unless blocking → note in report).
4. Per profile: verify config preset + DPS source; GUI spot-check 5 codes/class. <!-- audit A9 -->
5. Time calibration → set `max_evals` per pool size bucket. <!-- audit A12 -->
6. Freeze versions; write regression golden + report.

## Todo List
- [ ] Runner all-classes mode
- [ ] Baseline run + failure taxonomy
- [ ] Tune tiers/presets/weights/keywords/templates <!-- audit A9, A13 -->
- [ ] GUI spot-checks (5/class)
- [ ] max_evals from timing <!-- audit A12 -->
- [ ] Version bumps + regression golden + report

## Success Criteria
- Acceptance metrics met for all classes (or documented exceptions with reason).
- Regression golden test passes in CI (env-gated with cached PoB source).

## Risk Assessment
- Tuning is open-ended → hard time-box 18h; remaining issues → backlog in report.
- Overfitting to one profile → check all 4 profiles on 2 classes minimum.

## Security Considerations
- Dev runner is an example binary, not shipped; same sandbox/env rules.

## Next Steps
- [Phase 7](./phase-07-mcp-claude-bridge-league-diff-orchestrator.md) adds LLM + orchestrator on calibrated engine.
