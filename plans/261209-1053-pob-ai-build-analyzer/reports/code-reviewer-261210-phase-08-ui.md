# Code Review: Phase 08 UI + Phase 07 fix verification

## Scope
- A: src/app.tsx, src/ui/{analysis-contract-types,tauri-bridge}.ts, src/features/{analysis,ranking,build-detail,status}/*, i18n, tests (~1160 LOC TS).
- B: Phase 7 fixes C1, H1, H2, H3, M1-M5, M7.
- Checks: tsc 0 errors; vitest 12/12 (act() warnings only); eslint 0; clippy -D warnings clean; cargo tests 1+14+11+5 pass.

## Score: 8/10

## Contract check (TS vs Rust serde)
All match: camelCase top-level AnalysisResult, snake_case nested (ComboSpec, EndgameBuild, TierBuild, StatsSummary), flattened `status` tags (ComboStatus/JobStatus), `source` tag (ShortlistSource), `kind`+`event`/`type` merged tags (AnalysisEvent/JobEvent/LlmEvent), Rank uppercase, Tier/Defence snake_case, AllowedModel lowercase, PROFILES equal, StartArgs wrapped as `{ args }`. No dangerouslySetInnerHTML/innerHTML; model text rendered as React text; i18n escapeValue:false is safe under React.

## Critical
None.

## High
None.

## Medium
- M1 use-analysis-job.ts:39 — `start` resets to initialJob before backend accepts; a `busy` reject or a Cancel wipes the shown result. Fix: keep `result` on start (`{...initialJob, running:true, startedAt, result: s.result}`) or restore on failed.
- M2 copy-pob-code-button.tsx:8-16 — no readonly-textarea fallback (spec line 53/74); failure is silent (WebKitGTK may deny clipboard). Fix: on catch render `<textarea readOnly value={code}>` auto-selected + message; clear timeout on unmount.
- M3 build-detail-view.tsx:57 / app.tsx — `explainFailure` never surfaced; user who asked for explanations sees nothing. Fix: show `detail.explainFailed` note when `result.explainFailure`.
- M4 Spec gaps: Resume offer (checkpoint auto-reused silently, analysis_orchestrator.rs:94), Re-run on cached result, "Explain only" re-run, uniques + price-unknown badge, config preset name (detail.configNote is generic), shortlist source in progress panel, Claude path field in Settings (moved into chip), not-logged-in/too-old chip states only via raw `problem` string.

## Low
- llm-status-chip.tsx:51 — `llmConfirmClaudePath().then` has no rejection handler (unhandled rejection, no UI error). :28-31 early return skips `alive=false` cleanup.
- ranking-board.tsx:38 — rank-null combos (invalid/pruned) not visible anywhere; :40 aria-label on role-less div is ignored by AT (use `role="group"`); :20 cache age static, minutes only.
- build-detail-view.tsx:27-39 — tabs lack tabpanel/aria-controls/arrow keys.
- analysis-progress-panel.tsx:5 — orchestrator emits `build` stage (analysis_orchestrator.rs:126) not in STAGES → stepper shows no current step briefly; panel lacks aria-live.
- use-analysis-job.ts:63-76 — async listen registration; Start pressed before it resolves misses early events.
- Fixture analysis-result-sample.json not validated by Rust; add a Rust test deserializing it into AnalysisResult to catch drift.
- Tests: wrap async updates in act/findBy to drop warnings.

## Phase 7 fixes
- C1 OK: select! on serve vs stop_rx; FORCED_STOP starts after notify_one (permit stored); dropped handle also stops.
- H1 OK: confirm_path maps cli.js → `<prefix>/claude.cmd`; resolve(Some(.cmd)) rebuilds node+cli.js; unit test present. Fragile ancestors().nth(4) — consider storing shim path in ClaudeBinary.
- H2 OK: store() skips non-complete, fallback, explain_failure; fallback shortlist not checkpointed. Note: degraded runs never cached (acceptable).
- H3 OK: `<`/`>` escaped; tag chars E0000-E007F stripped. Residual low: fullwidth ＜＞ not normalized.
- M1/M2 OK: readers before stdin; stdin on own thread; stderr drained to EOF keeping tail.
- M3 OK (ComSpec, PATHEXT, SystemDrive, WINDIR, ProgramFiles*, GIT_BASH_PATH). HOMEDRIVE/HOMEPATH still absent (low).
- M4 OK: session root `<data>/llm-sessions` set in lib.rs:47; ENABLE_TOOL_SEARCH=false. Residual: parent chain still includes user home (~/CLAUDE.md) — loading under `--setting-sources ""` unverified.
- M5 OK: javascript:/data:/vbscript: dropped, angle brackets stripped.
- M7 OK: IsolationFailed discards both submissions (llm_session_stage.rs:41-47).
No regressions found.

## Unresolved questions
- Is silent shortlist-checkpoint reuse the intended "Resume", or must UI offer it explicitly?
- Is moving Claude path confirmation from Settings into the status chip an accepted deviation from spec line 27?
- Does Claude CLI load ~/CLAUDE.md from cwd ancestors with `--setting-sources ""`?
