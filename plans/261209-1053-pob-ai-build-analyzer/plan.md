---
title: "pob-ai: PoE2 build analyzer on headless PathOfBuilding engine"
description: "Tauri desktop app ranking PoE2 skill x ascendancy builds S/A/B/C per league/class with budget tiers, scored by headless PoB-PoE2, steered by Claude Code bridge."
status: in-progress
priority: P1
effort: 190h
branch: none
tags: [tauri, rust, react, lua, mlua, pob, poe2, mcp, claude-code, optimizer]
created: 2026-12-09
---

# pob-ai implementation plan

Inputs: [Brainstorm](./reports/brainstorm-261209-pob-ai-build-analyzer.md) · [Research 01](./research/researcher-01-pob-poe2-headless-report.md) · [Research 02](./research/researcher-02-claude-code-bridge-mcp-report.md) · [Audit](./reports/audit-261209-plan-adversarial-review.md) · Reference app `/home/vuongtd/Projects/Personal/poe-filter-local`

## Architecture
- `--pob-worker` child processes (same exe, mlua LuaJIT, restricted stdlib, hermetic env) speak JSON-lines RPC; Rust zlib Inflate/Deflate; process trees in Job Object / pgid.
- Pinned PoB commit installed from one verified codeload zip; baseline commit per league for diff.
- Data dump per commit → Rust engine → greedy optimizer (endgame only) → derived tiers → S/A/B/C.
- App-owned orchestrator (JobEnv, JobSlot, checkpoints); Claude Code `claude -p` only shortlists/explains via thin fail-closed MCP; heuristic fallback. React UI: setup → progress → board → detail.

## Status (2026-12-09)
Phase 0 provisional GO (user checks open). Phase 1 complete (GUI checks pending). Phases 2–3 complete locally (Windows run pending). Phase 4 in progress (core done). Phases 5–9 not started.

## Phases (sequential, solo dev)
| # | Phase | Effort | Status | Depends on |
|---|---|---|---|---|
| 0 | [Spike 0a GO/NO-GO](./phase-00-spike-go-no-go.md) | 8h | in-progress (provisional GO) | - |
| 1 | [Vertical slice: 1 class end-to-end](./phase-01-vertical-slice-single-class.md) | 20h | complete (pending user GUI checks) | 0 (GO) |
| 2 | [Tauri scaffold + pinned PoB source](./phase-02-scaffold-and-pinned-pob-source.md) | 10h | complete locally (Windows run pending) | 1 |
| 3 | [Worker pool, RPC hardening, data dump](./phase-03-worker-pool-rpc-hardening-and-data-dump.md) | 20h | complete locally (Windows run pending) | 2 |
| 4 | [Build engine generalized](./phase-04-build-engine-generalized.md) | 50h | complete locally (review fixes applied; GUI checks pending) | 3 |
| 5 | [Optimizer (endgame) + tiering](./phase-05-optimizer-and-tiering.md) | 12h | complete locally (review fixes applied) | 4 |
| 6 | [Calibration + tuning](./phase-06-calibration-and-tuning.md) | 18h | complete (calibration-261210-results.md; max_evals 2000) | 5 |
| 7 | [MCP + Claude bridge + league diff + orchestrator](./phase-07-mcp-claude-bridge-league-diff-orchestrator.md) | 30h | complete locally (review 6.5→fixes verified; live re-check pending) | 6 |
| 8 | [UI](./phase-08-ui-ranking-board-and-build-detail.md) | 14h | complete locally (review 8/10, M1–M3 fixed; gaps listed in phase file) | 7 |
| 9 | [Docs + Windows CI + portable release + smoke](./phase-09-docs-windows-ci-release-smoke.md) | 8h | in progress (README, CI, release wf, exe worker test done; smoke + tag pending) | 8 |

## Phase 1 results
- 46 tests pass (`cargo test --release`), clippy clean. Bench p95: fast 11.8 ms, snapshot 168.5 ms; RSS 494 MB. All 3 targets met.
- Slice: 3 Sorceress combos (Arc, Comet, Freezing Shards), all valid, optimizer improves all 3, deterministic, codes reload with identical stats.
- Review 7.5/10, no criticals; H1, H2, M1–M6 fixed. Low items carried to phase 3/4/5 todos.
- Reports: [tester](./reports/tester-261209-phase-01-vertical-slice.md) · [code review](./reports/code-reviewer-261209-phase-01-vertical-slice.md)

## Eval budget
- Spike (synthetic): fast ~2 ms, snapshot 70–110 ms, startup ~1.2 s, ~0.5 GB RSS/worker. Phase 1 (real item builds): fast p95 11.8 ms, snapshot p95 168.5 ms. Plan 5 ms/fast eval holds; final re-measure phase 6.
- Endgame: 15 skeleton evals → halving ≈ 18k evals ≈ 90 s CPU (~25 s on 4 workers) + ~40 commits ≈ 10 s + support-swap snapshots ≤ 20 s/combo. Target ≤ 30 min/class; internal ≤ 5 min excl. LLM. RAM caps pool (4 workers ≈ 2 GB).

## Key risks
- Phase 0 NO-GO → luajit sidecar behind same RPC; re-plan phases 1/3.
- PoB internals change per patch → new pin = app update; golden + calibration regression per pin.
- Claude CLI flag drift → min version, preflight error, fail-closed init check, heuristic fallback.

## Global rules
Files < 200 LOC; Rust snake_case, TS kebab-case; network Rust-only; CSP no remote; tests offline; `AppError` only IPC error; i18n en/vi parity; conventional commits.

## Decisions
- Audit 2026-12-09: 16 findings, 15 accepted (A1–A8 critical, A9–A15 high). R1 rejected; A2 OS-sandbox part rejected. Table: [audit](./reports/audit-261209-plan-adversarial-review.md).
- Validation 2026-12-09 (6 Qs): pilot Sorceress; user checks GUI stats + rare templates on Windows; config preset per profile; docs = roadmap + changelog; git init + private GitHub (user creates remote); unique price = allow + "price unknown" badge + curated cheap list.
- Spike revision 1: `eval_ops`/`commit_ops` split; eval budget from ~2 ms; `max_evals` 300 → 2000 (provisional); P1 22h → 20h; pool sizing from measured RSS. Detail: [spike](./reports/spike-261209-pob-headless-results.md).

## Unresolved
User-owned (blocking):
1. Phase 0: Windows GUI ±1% check of `src-tauri/tests/fixtures/pob/473b801` codes + GUI re-import.
2. Phase 0: create private GitHub repo, push, dispatch `spike-windows` workflow.
3. Phase 0/1: real endgame build codes (eval cost re-check).
4. Phase 1: GUI import of 1 slice code; `caster_es` rare template lines.
5. Phase 1: private GitHub remote + push (local `git init` done 2026-12-09, branch `main`, 5 commits).

Open:
6. ~~poe.ninja PoE2 unique-price endpoint~~ answered (phase 2 gate): no endpoint; unique price lookup is a closure, unknown = badge, league start uses `cheap-uniques.json`.
7. Review L2 (fast-path validation failure labelled "snapshot") open → phase 3. L10 (alloc-op helper) fixed: `TreeGraph::alloc_op`. Drift test now 504 evals (criterion 500). 4 extra escape checks live inside `dangerous_globals_and_modules_are_gone` (9 tests, 11 checks).

## Open follow-ups (2026-12-10)
- P4: unique selector (review M5) not wired; worker stdout line length unbounded (review M7).
- P5: candidate poisoning replaced by single retry; greedy tie-break by candidate index; no worker-death fault injection test.
- P5/P6: league-start ascendancy points not modelled; LS res-cap metric not computable.
- P7: cache key completeness (M6), L1–L13; live re-check (C1 fix, `--setting-sources ""` vs `~/CLAUDE.md`).
- P8: gaps listed in phase-08 file.
