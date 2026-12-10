# pob-ai Project Overview and PDR

Last updated: 2026-12-10. Plan: `plans/261209-1053-pob-ai-build-analyzer/plan.md`.

## Overview

pob-ai is a Tauri desktop app (Rust backend, React UI) that ranks Path of Exile 2 skill x ascendancy builds (S/A/B/C) per league and class, with budget tiers (league start, mid, endgame, mirror). Builds are scored by a headless PathOfBuilding-PoE2 (PoB) engine running in sandboxed LuaJIT worker processes. An optional Claude Code CLI bridge shortlists combos and writes explanations through a fail-closed MCP server; a deterministic heuristic path runs without it.

Current state: Phases 1-8 are implemented locally. Phase 9 (docs, Windows CI, portable release, smoke test) is in progress. Pending: user Windows and GUI checks. See [roadmap](./development-roadmap.md).

## Goals and Scope

| In scope | Out of scope (for now) |
|---|---|
| Endgame builds, one class per analysis, with league-start, mid and mirror derivations | Leveling and campaign builds |
| Score via PoB calc (DPS, EHP, resists, max hit) under four profiles (`bossing`, `mapping`, `balanced`, `hardcore`) | Live trade pricing beyond poe.ninja unique prices |
| Ranked list with PoB codes that import into PoB-PoE2 | Editing PoB in-app |
| Optional Claude shortlist and explanations, heuristic fallback | Autonomous LLM actions (the model only submits data through MCP tools) |
| Pinned PoB version per app release, league baselines for diffs | Auto-updating PoB |

## Functional Requirements

| ID | Requirement | Phase | Status |
|---|---|---|---|
| FR-1 | Load and calc a PoB build headlessly | 0 | Done (spike) |
| FR-2 | Round-trip PoB build codes (export, import) | 0-1 | Done (code); GUI check pending |
| FR-3 | Batched evaluation of candidate moves | 1 | Done |
| FR-4 | Combo enumeration, shortlist, and greedy endgame optimizer | 1, 4, 5 | Done (code); Windows and GUI checks pending |
| FR-5 | Tree, attribute, gem, and rare-item skeleton for a combo | 1, 4 | Done (rare kits by weapon type, armour and jewellery) |
| FR-6 | Desktop app with analysis setup, ranking board and build detail | 2, 8 | Done (code); GUI check pending |
| FR-7 | Claude bridge for shortlist and explanations (fail-closed, heuristic fallback) | 7 | Done (code); live CLI check pending |
| FR-8 | League diff against per-league PoB baselines, patch notes | 7 | Done (code) |
| FR-9 | Cache completed analyses; resume after the shortlist | 7 | Done (code) |
| FR-10 | Portable Windows release with malware scan | 9 | Workflow done; first release pending |

## Non-Functional Requirements

| ID | Requirement | Target | Measured |
|---|---|---|---|
| NFR-1 | Sandbox: PoB code cannot reach host capabilities | All escape tests deny | 9 tests pass (phase 1) |
| NFR-2 | Fast eval latency (real build) | p95 <= 20 ms | Batch 1 p95 11.8 ms (phase 1) |
| NFR-3 | Snapshot eval latency | p95 <= 300 ms | Batch 1 p95 168.5 ms (phase 1) |
| NFR-4 | Worker peak RSS | <= 700 MB | ~494 MB (phase 1); pool recycles above 1500 MB RSS; Windows cap 2560 MiB |
| NFR-5 | Stats match PoB GUI | ±1% | Pending user check |
| NFR-6 | Wall time per class, excl. LLM | <= 5 min internal; <= 30 min hard | 14-24 s for a 3-combo slice (phase 1); not re-measured for the full job |
| NFR-7 | Supply chain: PoB source pinned and hash-verified | One commit; zip SHA-256, manifest, per-file SHA-1 | Implemented (phase 2 installer); Windows run pending |
| NFR-8 | Hermetic worker and LLM environments | Env allow-lists; CI unset in worker | Done (tests and code) |
| NFR-9 | No outbound network from Lua or UI | Rust only | Done (CSP and code review) |
| NFR-10 | LLM output cannot run, link, or inject | Plain text, delimited input, fail-closed init gate | Done (code); live test pending |

## Constraints and Dependencies
- PoB-PoE2 pinned at v0.24.0 (`473b801`). Each PoB patch changes internals: new pin = app update, with golden fixtures and calibration.
- LuaJIT vendored via `mlua`. Rust toolchain 1.91.0 pinned in CI. Node 22 and pnpm 10 for the UI.
- Windows is the user's target. Linux is the dev environment so far.
- Claude Code CLI is optional. Minimum version 2.1.259 and required flags are checked before use.
- Trade and poe.ninja calls are rate-limited (trade2: no retries). Tests run offline.

## Success Criteria (Phase 1, carried forward)
1. Three Sorceress combos produce valid builds (no attribute, spirit, or weapon warnings), import in the GUI, stats ±1%. Status: GUI check pending.
2. The optimizer improves the skeleton score on at least 2 of 3 combos. Status: covered by golden test.
3. 500 batched evals leave the committed build unchanged; fast == snapshot on every routed kind. Status: covered by tests.
4. Fast p95 <= 20 ms; snapshot p95 <= 300 ms; worker RSS <= 700 MB. Status: met in phase 1 bench.

## Key Risks
- PoB internals change per patch (mitigation: pin, golden fixtures, calibration).
- Eval cost on heavier endgame builds (mitigation: bench with real codes; pool sizing by RAM).
- Claude CLI flag drift (mitigation: version and flag preflight, fail-closed init gate, heuristic fallback).
- Windows-only behaviour untested (worker Job Object, scratch dir ACL, UNC paths, `.cmd` shim).
- Scope creep (phase time boxes in the plan).

## Open Questions
- poe.ninja PoE2 unique-price endpoint shape: verify against the live endpoint.
- Phase 0 final GO and phase 1 sign-off depend on user GUI checks and a Windows run.
- Spike directory and `spike-windows.yml` removal: after Phase 0 final GO.
- Real endgame build codes (with items and Full DPS flags) are needed to re-run the bench and confirm tier numbers.

## Related
- [System architecture](./system-architecture.md)
- [Codebase summary](./codebase-summary.md)
- [Code standards](./code-standards.md)
- [Development roadmap](./development-roadmap.md)
- [Project changelog](./project-changelog.md)
- [Deployment guide](./deployment-guide.md)
