# pob-ai Development Roadmap

Living doc. Source of truth for phases: `plans/261209-1053-pob-ai-build-analyzer/plan.md`.
Last updated: 2026-12-10.

## Status Summary

| Phase | Status | Progress |
|---|---|---|
| 0 Spike 0a GO/NO-GO | Provisional GO (Linux). Final GO pending user checks | ~80% |
| 1 Vertical slice (Sorceress) | Code complete. Pending user GUI checks | Code done; sign-off open |
| 2 Tauri scaffold + pinned PoB source | Code present (installer, version store, UI shell). Sign-off not recorded | Code done |
| 3 Worker pool, RPC hardening, data dump | Code present (pool, circuit breaker, replay log, dump cache). Sign-off not recorded | Code done |
| 4 Build engine generalized | Complete locally. Pending user Windows and GUI checks | Code done |
| 5 Optimizer + tiering | Complete locally. Pending user Windows and GUI checks | Code done |
| 6 Calibration + tuning | Complete locally. Pending user Windows and GUI checks | Code done |
| 7 MCP + Claude bridge + league diff + orchestrator | Complete locally. Pending user Windows and GUI checks | Code done |
| 8 UI: ranking board + build detail | Complete locally. Pending user GUI checks | Code done |
| 9 Docs + Windows CI + portable release + smoke | In progress: README, CI, release workflow done. Smoke and `v0.1.0` tag pending | In progress |

Effort: plan total 190h. Phase 0 (8h) and Phase 1 (20h budget) are spent. Actual hours for phases 1-9 are not recorded.
Phases run sequentially (solo dev).

## Phases

| # | Phase | Effort | Status | Depends on |
|---|---|---|---|---|
| 0 | Spike 0a GO/NO-GO | 8h | Provisional GO | - |
| 1 | Vertical slice: 1 class end-to-end (Sorceress pilot) | 20h | Code complete, pending GUI checks | 0 (GO) |
| 2 | Tauri scaffold + pinned PoB source | 10h | Code present | 1 |
| 3 | Worker pool, RPC hardening, data dump | 20h | Code present | 2 |
| 4 | Build engine generalized | 50h | Complete locally | 3 |
| 5 | Optimizer (endgame only) + tiering | 12h | Complete locally | 4 |
| 6 | Calibration + tuning | 18h | Complete locally | 5 |
| 7 | MCP + Claude bridge + league diff + orchestrator | 30h | Complete locally | 6 |
| 8 | UI: ranking board + build detail | 14h | Complete locally | 7 |
| 9 | Docs + Windows CI + portable release + smoke | 8h | In progress | 8 |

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

- Worker process with hermetic env, sandbox (9 escape tests), JSON-lines RPC, poison flag.
- Batched `eval_ops` (fast calcFn and snapshot paths), transactional `commit_ops`.
- Dump, tree graph, tree pathing, attribute solver, gem planner, static rare template, skeleton.
- Greedy endgame optimizer (absolute-gain acceptance, log-based score).
- Heuristic shortlist and `vertical_slice_cli` with `--bench`.

Open items before Phase 1 sign-off:
- [ ] User: import one slice output code (`vertical_slice_cli`) into the Windows GUI; compare stats ±1%
- [ ] User: verify `caster_es` rare template lines import in the GUI (no parse warnings)
- [ ] User: send real endgame build codes (with items and Full DPS flags) to re-run `--bench` (plan step 10)
- [x] Decide: Lua file naming. Decided: `snake_case` accepted for Lua (see [code standards](./code-standards.md) section 5.4)
- [ ] Phase 3 input: respawn policy in the CLI. Superseded by the worker pool (system architecture section 10)

## Phases 4-8 Detail (Complete Locally, Pending User Checks)

| Phase | Delivered |
|---|---|
| 4 Build engine | Combo enumeration (`enumerate_combos`), support fallback on PoB `SupportNotApplied`, rare item kits (weapon, armour, jewellery), scoring profiles (`bossing`, `mapping`, `balanced`, `hardcore`), budget tiers, attribute solver, config presets, unique selector |
| 5 Optimizer | Successive halving (keep 60%, min 6), attribute deficit moves, tier derivation (league start, mid, mirror), S/A/B/C ranking, parallel combo runner, job status (`complete`, `degraded`, `failed`) |
| 6 Calibration | Tier and profile numbers tuned; config presets per profile x tier; calibration regression golden tests |
| 7 MCP, Claude bridge, league, orchestrator | Loopback MCP server (3 tools, caps, bearer gate), Claude CLI bridge with fail-closed init gate and env allow-list, heuristic fallback, league data diff and patch notes, analysis cache and checkpoints, single job slot |
| 8 UI | Analysis setup and progress, ranking board, build detail with copy PoB code, cached results, patch notes editor, LLM status chip, settings and PoB install state, en/vi i18n |

Phase 7 review fixes (security-relevant): MCP server early-stop ordering (C1), `.cmd` shim path (H1), no caching of fallback results (H2), delimiter escape (H3), pipe deadlock (M1/M2), session dir under app data (M4).

Open items:
- [ ] User: Windows run of the worker and the Claude bridge (process tree, Job Object, `.cmd` shim, env allow-list)
- [ ] User: GUI check of the ranking board and build detail with real analysis output
- [ ] User: Claude CLI check: version >= 2.1.259, flags present, subscription login (live test)
- [ ] Re-bench with real endgame codes; confirm tier numbers (phase 6)

## Phase 9 Detail (In Progress)

| Item | State |
|---|---|
| Project README | Done (`README.md`) |
| Docs refresh (this set) | In progress |
| Windows CI (`ci.yml`, windows job) | Done (compile, clippy, release exe as worker, full tests) |
| Portable release (`release-windows.yml`) | Done (tag `v*`, portable zip, Defender scan, draft release) |
| Smoke test on Windows | Pending |
| `v0.1.0` tag and release | Pending |
| Spike dir and `spike-windows.yml` removal | Deferred until Phase 0 final GO |

## Cross-Phase Open Questions
- poe.ninja PoE2 unique-price endpoint shape: verify against the live endpoint (gate for pricing).
- DPS source: `FullDPS` when flagged, else `CombinedDPS` (in code).
- Windows behaviour of the worker (UNC paths, env allow-list, scratch dir ACL, Job Object): untested by the user.
- Claude CLI flag drift across versions: `MIN_CLAUDE_VERSION` and `REQUIRED_FLAGS` must be rechecked on each CLI upgrade.

## Related
- [Project changelog](./project-changelog.md)
- [System architecture](./system-architecture.md)
- [Code standards](./code-standards.md)
