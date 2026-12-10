# Phase 9 — Docs, Windows CI (release-exe worker test), portable release, smoke

## Context Links
- Reference: `/home/vuongtd/Projects/Personal/poe-filter-local/docs/{deployment-guide.md,system-architecture.md,code-standards.md}`, `.github/workflows/{ci.yml,release-windows.yml}`
- [Audit](./reports/audit-261209-plan-adversarial-review.md) (A1, A3, A8, A15)
- Prev: [Phase 8](./phase-08-ui-ranking-board-and-build-detail.md)

## Overview
- Priority: P2. Status: in progress (2026-12-10): README, ci.yml windows job (release exe as worker + full tests), release-windows.yml, release_exe_worker_integration_tests.rs (passes locally) done; CI never run (no remote); smoke + v0.1.0 tag pending. Effort: 8h. Depends: phase 8.
- Minimal docs, Windows CI that exercises the real release exe as worker, portable-zip-only release, 7-item smoke. <!-- audit A1 -->

## Key Insights
- GUI-subsystem exe + piped stdio + `--pob-worker` must be tested on the actual `--release` Tauri exe on Windows, not only `cargo test`. <!-- audit A15 -->
- PoB not bundled (downloaded pinned at runtime); NOTICE credits PoB (bridge derived from HeadlessWrapper, MIT).

## Requirements
- Docs v1: `README.md` (incl. Claude Code prerequisite + `MIN_CLAUDE_VERSION`, smoke checklist), `docs/system-architecture.md`, `docs/code-standards.md` (Lua sandbox, worker stdout, env allow-list, MCP/LLM rules). <!-- audit A1 -->
- `ci.yml`: `permissions: contents: read`; checkout `persist-credentials: false`; ubuntu job (lint, typecheck, anti-ban, vitest, build, fmt, clippy, cargo test + golden with cached PoB re-verified vs embedded hash); windows job builds Tauri exe `--release` and runs worker integration test against that exe. Golden jobs need no token. <!-- audit A3, A15 -->
- `release-windows.yml`: tag `v*` → portable zip only (no NSIS/MSI); does not restore test caches; Defender scan of exe (`MpCmdRun.exe -Scan -ScanType 3 -File`) before upload; `contents: write` only in that job. <!-- audit A1, A3, A15 -->

## Architecture
```
.github/workflows/ci.yml               check-linux, check-windows (release exe + worker integration test)
.github/workflows/release-windows.yml  tag v* -> build -> Defender scan -> draft release + portable zip
scripts/fetch-pob-source-for-ci.sh     (phase 3) pinned commit, hash re-verify
```

## Related Code Files
Create:
- `/home/vuongtd/Projects/Personal/pob-ai/README.md`
- `/home/vuongtd/Projects/Personal/pob-ai/docs/{system-architecture.md,code-standards.md}`
- `/home/vuongtd/Projects/Personal/pob-ai/.github/workflows/release-windows.yml`
- `/home/vuongtd/Projects/Personal/pob-ai/src-tauri/tests/release_exe_worker_integration_tests.rs` (env `POBAI_EXE` → spawn exe `--pob-worker`, ping + calc fixture, kill-parent → child exits) <!-- audit A15, A8 -->
Modify:
- `/home/vuongtd/Projects/Personal/pob-ai/.github/workflows/ci.yml`, `/home/vuongtd/Projects/Personal/pob-ai/NOTICE`
Delete:
- `/home/vuongtd/Projects/Personal/pob-ai/.github/workflows/spike-windows.yml`, `/home/vuongtd/Projects/Personal/pob-ai/spike/` (keep spike report)
Kept (validation): compact `docs/project-roadmap.md` + `docs/project-changelog.md`, updated briefly after each phase per project rule <!-- Updated: Validation Session 1 - keep roadmap+changelog -->. Removed vs original plan: PDR/codebase-summary/deployment-guide docs, NSIS/MSI bundles, 15-item smoke list. <!-- audit A1 -->

## Implementation Steps
1. Docs via `docs-manager` agent from real code (architecture: worker RPC, JobEnv, MCP/LLM isolation, AppError table, data-on-disk, events).
2. CI least-privilege + windows release-exe job + integration test. <!-- audit A3, A15 -->
3. Release workflow: portable zip, Defender scan, no test-cache restore. <!-- audit A1, A3, A15 -->
4. Smoke checklist in README (Windows, PASS/FAIL + date): <!-- audit A1, A8 -->
   1. Install/launch portable exe (WebView2 OK).
   2. PoB pinned download: progress, verified, version shown.
   3. LLM-off run of 1 class completes ≤ 30 min, ranking shown.
   4. Claude run: preflight ready, ≤ 15 turns, user hook in `~/.claude/settings.json` does not fire.
   5. Copy PoB code (each tier) → imports in PoB-PoE2 GUI, stats within 1%.
   6. Cancel mid-optimize and during shortlist → stops ≤ 2 s.
   7. Kill app in Task Manager mid-run → no `pob-ai --pob-worker`, `claude`, or `node` children remain.
5. Tag `v0.1.0` → draft → smoke → publish manually.

## Todo List
- [ ] README + system-architecture + code-standards + roadmap + changelog <!-- Updated: Validation Session 1 - keep roadmap+changelog --> <!-- audit A1 -->
- [x] CI least-privilege, cache re-verify <!-- audit A3 -->
- [x] Windows release-exe worker integration test <!-- audit A15 -->
- [x] Release: portable zip only, Defender scan <!-- audit A1, A15 -->
- [ ] Remove spike workflow/dir (deferred: keep until Phase 0 GO confirmed; local PoB source lives under spike/)
- [ ] 7-item smoke recorded <!-- audit A1, A8 -->

## Success Criteria
- Both CI jobs green; draft release has portable zip that passed Defender scan.
- Smoke 7/7 PASS recorded in README.

## Risk Assessment
- Windows golden flaky on timing → assert values only.
- Defender false positive on unsigned exe → document; investigate before publish.

## Security Considerations
- Least-privilege tokens; release job isolated from test caches; anti-ban + credential-guard checks in CI. <!-- audit A3 -->

## Next Steps
- Backlog: API-key LlmBackend, patch notes fetch, validation panel (poe.ninja builds protobuf), more template tiers, SQLite history if needed.
