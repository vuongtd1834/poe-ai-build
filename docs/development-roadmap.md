# pob-ai Development Roadmap

Living doc. Source of truth for phases: `plans/261209-1053-pob-ai-build-analyzer/plan.md`.
Last updated: 2026-12-09.

## Status Summary

| Phase | Status | Progress |
|---|---|---|
| 0 Spike 0a GO/NO-GO | Provisional GO (Linux). Final GO pending user checks | ~80% |
| 1 Vertical slice (Sorceress) | Code complete. Pending user GUI checks | Code done; sign-off open |
| 2-9 | Pending | 0% |

Effort: plan total 190h. Phase 0 (8h) and Phase 1 (20h budget) are spent; Phase 1 actual hours are not recorded.

## Phases

| # | Phase | Effort | Status | Depends on |
|---|---|---|---|---|
| 0 | Spike 0a GO/NO-GO | 8h | Provisional GO | - |
| 1 | Vertical slice: 1 class end-to-end (Sorceress pilot) | 20h | Code complete, pending GUI checks | 0 (GO) |
| 2 | Tauri scaffold + pinned PoB source | 10h | Pending | 1 |
| 3 | Worker pool, RPC hardening, data dump | 20h | Pending | 2 |
| 4 | Build engine generalized | 50h | Pending | 3 |
| 5 | Optimizer (endgame only) + tiering | 12h | Pending | 4 |
| 6 | Calibration + tuning | 18h | Pending | 5 |
| 7 | MCP + Claude bridge + league diff + orchestrator | 30h | Pending | 6 |
| 8 | UI: ranking board + build detail | 14h | Pending | 7 |
| 9 | Docs + Windows CI + portable release + smoke | 8h | Pending | 8 |

Phases run sequentially (solo dev).

## Phase 0 Detail (Provisional GO)

| Gate | State |
|---|---|
| Load + calc + export on Linux | PASS |
| Restricted stdlib, 0 sandbox denials | PASS (3 escapes found in review, fixed) |
| Build code round-trip (`eN` zlib) | PASS, rel diff 0 |
| 3 calc paths agree | PASS, max rel diff 0 |
| Eval <= 1.0 s (target <= 0.3 s) | PASS, best path ~2 ms |
| RSS <= 700 MB | PASS, 483-493 MB with `setpause 150` |
| Fixture ±1% vs PoB GUI | PENDING user (Windows GUI) |
| GUI re-import of exported code | PENDING user |
| Windows (MSVC) CI run | PENDING (needs GitHub private repo + manual dispatch) |

### Open Items Before Phase 0 Final GO
- [ ] User: compare `src-tauri/tests/fixtures/pob/473b801/*.code.txt` against `.expected.json` in PoB GUI (±1%)
- [ ] User: confirm GUI re-import of exported code
- [ ] User: create GitHub private repo, push, dispatch `spike-windows` workflow
- [ ] User: provide 3-5 PoB-PoE2 build codes with GUI stats (endgame; also feeds Phase 1 step 10 re-bench)

## Phase 1 Detail (Code Complete, Pending GUI Checks)

What is built (`src-tauri/`):
- Worker process with hermetic env, sandbox (9 escape tests), JSON-lines RPC, poison flag.
- Batched `eval_ops` (fast calcFn and snapshot paths), transactional `commit_ops`.
- Dump, tree graph, tree pathing, attribute solver, gem planner, static rare template, skeleton.
- Greedy endgame optimizer (absolute-gain acceptance, log-based score).
- Heuristic shortlist (top 3) and CLI with `--bench`.
- Tests: 43 pass, clippy clean (2026-12-09).

Code review (`reports/code-reviewer-261209-phase-01-vertical-slice.md`): H1, H2, M1-M4, M6 fixed. M5 partial. L10 fixed. Open: L1-L9, L11 (see [System architecture](./system-architecture.md) section 11).

Open items before Phase 1 sign-off:
- [ ] User: import one slice output code (`vertical_slice_cli`) into the Windows GUI; compare stats ±1%
- [ ] User: verify `caster_es` rare template lines import in the GUI (no parse warnings)
- [ ] User: send real endgame build codes (with items and Full DPS flags) to re-run `--bench` (plan step 10)
- [ ] Decide: Lua file naming (`snake_case` in code vs kebab-case rule)
- [ ] Phase 3 input: respawn policy in the CLI (currently poisoned workers fail the rest of a run)

## Phase 1 Inputs (from Spike, consumed)
- Lifted sandbox, host functions, prelude, bridge into `pob_worker/`.
- Eval API = calcFn with full-path `addNodes`, detached attribute nodes (no pre-switch of the live spec).
- Re-benchmark with real items and Full DPS flags: done on a slice build with 10 rare items (spike report, "Phase 1 slice notes"). Real user endgame codes still wanted.

## Cross-Phase Open Questions
- poe.ninja PoE2 unique-price endpoint shape (verify in Phase 2, gate for Phase 4).
- DPS source: `FullDPS` when flagged, else `CombinedDPS` (in code). DoT and minion archetypes are phase 4.
- Windows behaviour of the worker (UNC paths, env allow-list, scratch dir ACL): untested.

## Related
- [Project changelog](./project-changelog.md)
- [System architecture](./system-architecture.md)
- [Code standards](./code-standards.md)
