# Phase 8 — UI: setup, progress, ranking board, build detail, settings

## Context Links
- Reference UI: `/home/vuongtd/Projects/Personal/poe-filter-local/src/ui/` (`tauri-bridge.ts`, `bridge-context.tsx`, `app-state-reducer.ts`, `use-app-controller.ts`, `settings-dialog.tsx`, `error-banner.tsx`, `__tests__/fake-bridge.ts`), `src/i18n/`
- [Phase 7](./phase-07-mcp-claude-bridge-league-diff-orchestrator.md) commands/events/`ranking_types.rs`; [Phase 2](./phase-02-scaffold-and-pinned-pob-source.md) pob/league commands
- [Audit](./reports/audit-261209-plan-adversarial-review.md) (A1, A4, A7, A9, A13, A14)
- Next: [Phase 9](./phase-09-docs-windows-ci-release-smoke.md)

## Overview
- Status (2026-12-10): complete locally. Review 8/10 (reports/code-reviewer-261210-phase-08-ui.md); M1 result kept on busy/cancel, M2 clipboard textarea fallback, M3 explainFailure note fixed; unranked combos listed; Rust test checks UI fixture vs serde.
- Open gaps (deferred): explicit Resume (checkpoint reused silently), Re-run on cached result, Explain-only re-run (also P7 L13), uniques/price-unknown badge, config preset name, shortlist source in progress panel, Claude path confirm lives in status chip (not Settings), friendly not-logged-in/version-too-old text, live cache age, tab keyboard nav.
- Priority: P1. Status: pending. Effort: 14h. Depends: phase 7 (sequential, solo). <!-- audit A1 -->
- React 19 single window; components tested against fake bridge.

## Key Insights
- `@tauri-apps/api` only in `tauri-bridge.ts`.
- Results are static JSON per cache key → mostly read-only rendering.
- Be explicit: scores = PoB numbers under a shown config preset; rares = templates; LLM text "AI-generated, may be wrong". <!-- audit A4, A9 -->
- Validation panel (poe.ninja builds) out of v1. <!-- audit A13 -->

## Requirements
- Setup panel: league, class, profile (Bossing/Mapping/Balanced/HC), patch notes textarea (per league), Start/Cancel; cached result shown with **cache age** + Re-run; **Resume** offered when a checkpoint matches. <!-- audit A14 -->
- Start disabled + "busy" message when a job runs (`AppError::Busy`). <!-- audit A14 -->
- PoB status: pinned version, install progress; install disabled while job runs. <!-- audit A7 -->
- LLM status chip: ready / not installed / not logged in / version too old / off.
- Progress: stage stepper, done/total, elapsed, LLM turns, shortlist source (LLM or heuristic). <!-- audit A14 -->
- Ranking board S/A/B/C; degraded banner listing failed combos. <!-- audit A14 -->
- Build detail: tier tabs → stats (DPS + source hit/DoT/minion, EHP, max hit, res, spirit, move speed), gems, uniques (+ price or "price unknown" badge), config preset used, LLM rationale (labelled AI-generated, plain text), "Explain only" re-run, Copy PoB code per tier. <!-- audit A9, A13, A4, A14 -->
- Settings (4 fields only): language, league, Claude path (Locate → Rust resolver + native confirm), LLM on/off. <!-- audit A1, A8 -->
- i18n en/vi parity; components < 200 LOC; no remote resources.

## Architecture
```
src/ui/          tauri-bridge.ts, tauri-contract-types.ts, app-state-reducer.ts, use-app-controller.ts, settings-dialog.tsx
src/features/analysis/     analysis-setup-panel.tsx, league-class-profile-selects.tsx, patch-notes-editor.tsx,
                           analysis-progress-panel.tsx, resume-or-cached-banner.tsx, use-analysis-job.ts
src/features/ranking/      ranking-board.tsx, ranking-tier-column.tsx, build-summary-card.tsx, degraded-result-banner.tsx
src/features/build-detail/ build-detail-view.tsx, budget-tier-tabs.tsx, build-stats-table.tsx,
                           build-gems-and-uniques-list.tsx, llm-rationale-section.tsx, copy-pob-code-button.tsx
src/features/status/       pob-version-status.tsx, llm-status-chip.tsx
```

## Related Code Files
Create: files above under `/home/vuongtd/Projects/Personal/pob-ai/src/`, tests `/home/vuongtd/Projects/Personal/pob-ai/src/features/**/__tests__/*.test.tsx`, fixture `/home/vuongtd/Projects/Personal/pob-ai/src/ui/__tests__/fixtures/analysis-result-sample.json`
Modify: `/home/vuongtd/Projects/Personal/pob-ai/src/app.tsx`, `src/ui/{tauri-bridge.ts,tauri-contract-types.ts,ui-error.ts,app-state-reducer.ts}`, `src/ui/__tests__/fake-bridge.ts`, `src/i18n/{en.json,vi.json}`, `src/ui/app.css`
Removed vs original plan: `validation-panel.tsx`, `settings-profile-weights-editor.tsx`, worker-count/PoB-ref/custom-dir settings. <!-- audit A1, A3, A13 -->

## Implementation Steps
1. Contract types mirror Rust (camelCase) incl. `status`, `source`, `configPreset`, `priceUnknown`, `cacheAgeMs`, `busy`.
2. Reducer/controller (ignore events of other jobIds).
3. Status chips + PoB panel.
4. Setup panel + resume/cached banner + busy state. <!-- audit A14 -->
5. Progress panel + cancel.
6. Ranking board + degraded banner.
7. Build detail (tabs, stats with DPS source + preset, uniques badge, AI label, explain-only, copy with readonly-textarea fallback).
8. Settings dialog (4 fields).
9. i18n + Vitest.

## Todo List
- [x] Contract types + fake bridge fixture
- [x] Reducer/controller
- [x] Status chips, PoB panel (install disabled during job) <!-- audit A7 -->
- [ ] Setup panel, cache age, resume, busy <!-- audit A14 -->
- [x] Progress panel (+ shortlist source) <!-- audit A14 -->
- [x] Ranking board + degraded banner <!-- audit A14 -->
- [ ] Build detail (preset, DPS source, price unknown, AI label, explain-only) <!-- audit A4, A9, A13, A14 -->
- [ ] Settings 4 fields <!-- audit A1 -->
- [x] i18n + tests

## Success Criteria
- lint/typecheck/vitest + i18n parity green.
- Manual: pilot run from UI → ranking → copy code → GUI import OK; resume after app restart mid-run works.

## Risk Assessment
- Schema churn → single `ranking_types.rs` ↔ `tauri-contract-types.ts`, Rust serde snapshot test.
- Clipboard blocked → readonly textarea fallback.

## Security Considerations
- LLM/ninja/patch text rendered as plain text only (no `dangerouslySetInnerHTML`/markdown HTML). <!-- audit A4 -->
- CSP unchanged; Claude path chosen via Rust resolver + native confirm only. <!-- audit A8 -->

## Next Steps
- [Phase 9](./phase-09-docs-windows-ci-release-smoke.md).
