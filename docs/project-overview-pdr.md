# pob-ai Project Overview and PDR

Last updated: 2026-12-09. Plan: `plans/261209-1053-pob-ai-build-analyzer/plan.md`.

## Overview

pob-ai is a Tauri desktop app (Rust backend, React UI planned) that ranks Path of Exile 2 skill x ascendancy builds (S/A/B/C) per league and class, with budget tiers. Builds are scored by a headless PathOfBuilding-PoE2 (PoB) engine running in sandboxed LuaJIT worker processes. A Claude Code bridge is planned to shortlist and explain builds; a heuristic fallback runs without it.

Current state: Phase 1 vertical slice (one class, one worker, CLI) is code complete. No UI yet.

## Goals and Scope

| In scope (MVP) | Out of scope (for now) |
|---|---|
| Endgame builds, one class at a time, bossing profile | Leveling and campaign builds |
| Score via PoB calc (DPS, EHP, resists) | Live trade pricing beyond poe.ninja unique prices |
| Importable PoB codes as output | Editing PoB in-app |
| Pinned PoB version per app release | Auto-updating PoB |

## Functional Requirements

| ID | Requirement | Phase | Status |
|---|---|---|---|
| FR-1 | Load and calc a PoB build headlessly | 0 | Done (spike) |
| FR-2 | Round-trip PoB build codes (export, import) | 0-1 | Done (code); GUI check pending |
| FR-3 | Batched evaluation of candidate moves | 1 | Done |
| FR-4 | Shortlist combos (heuristic) and run a greedy endgame optimizer | 1 | Done (top 3, Sorceress) |
| FR-5 | Tree, attribute, gem, and rare-item skeleton for a combo | 1 | Done (Sorceress, static rare template) |
| FR-6 | Desktop app with ranking board and build detail | 8 | Pending |
| FR-7 | Claude bridge for shortlist and explanations (fail-closed) | 7 | Pending |
| FR-8 | League diff and per-league baselines | 7 | Pending |

## Non-Functional Requirements

| ID | Requirement | Target | Measured (2026-12-09) |
|---|---|---|---|
| NFR-1 | Sandbox: PoB code cannot reach host capabilities | All escape tests deny | 9 tests pass |
| NFR-2 | Fast eval latency (real build) | p95 <= 20 ms | Batch 1 p95 11.8 ms |
| NFR-3 | Snapshot eval latency | p95 <= 300 ms | Batch 1 p95 168.5 ms |
| NFR-4 | Worker peak RSS | <= 700 MB | ~494 MB |
| NFR-5 | Stats match PoB GUI | ±1% | Pending user check |
| NFR-6 | Wall time per class, excl. LLM (plan target) | <= 5 min internal; <= 30 min hard | Slice, 3 combos, 1 worker: 14-24 s |
| NFR-7 | Supply chain: PoB source pinned and hash-verified | One commit, SHA-256 checked | Zip and manifest verified (spike); per-file SHA-1 pending (phase 2) |
| NFR-8 | Hermetic worker environment | Env allow-list, CI unset | Done |

## Constraints and Dependencies
- PoB-PoE2 pinned at v0.24.0 (`473b801`). Each PoB patch changes internals: new pin = app update, with golden fixtures and calibration.
- LuaJIT vendored via `mlua`. Rust toolchain only.
- Windows is the user's target. Linux is the dev environment so far.
- Claude CLI is optional (Phase 7). Min version and preflight check planned.
- Network calls only in Rust. Tests run offline.

## Success Criteria for Phase 1 (plan)
1. Three Sorceress combos produce valid builds (no attribute, spirit, or weapon warnings), import in the GUI, stats ±1%.
2. The optimizer improves the skeleton score on at least 2 of 3 combos.
3. 500 batched evals leave the committed build unchanged; fast == snapshot on every routed kind.
4. Fast p95 <= 20 ms; snapshot p95 <= 300 ms; worker RSS <= 700 MB.

Status: criteria 2-4 are covered by tests and bench (golden test asserts improvement; batch and drift tests). Criterion 1 needs the user's GUI check.

## Key Risks
- PoB internals change per patch (mitigation: pin, golden fixtures, calibration).
- Eval cost on heavier endgame builds (mitigation: bench with real codes).
- Claude CLI flag drift (mitigation: preflight, fail-closed bridge, heuristic fallback).
- Scope creep in the vertical slice (time-boxed to 20h).

## Open Questions
- poe.ninja PoE2 unique-price endpoint shape (verify in Phase 2).
- Phase 0 final GO depends on user GUI checks and a Windows run.
- Lua file naming convention (see [code standards](./code-standards.md) section 10).
- Root `README.md` is missing. The project rules say to read it first; add it in Phase 2.

## Related
- [System architecture](./system-architecture.md)
- [Codebase summary](./codebase-summary.md)
- [Development roadmap](./development-roadmap.md)
- [Project changelog](./project-changelog.md)
- [Deployment guide](./deployment-guide.md)
