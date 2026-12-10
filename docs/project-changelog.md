# Project Changelog

All notable changes to pob-ai. Newest first. Format: date, phase, summary.

## Unreleased — Phases 4-9: engine, optimizer, Claude bridge, UI, CI and release

**Status:** Phases 4-8 complete locally, pending user Windows and GUI checks. Phase 9 in progress (README, CI, release workflow done; smoke test and `v0.1.0` tag pending).
**Code:** `src-tauri/` (Rust), `src/` (React + TypeScript), `.github/workflows/`.

### Added
- **Build engine (phase 4):** combo enumeration (ascendancy x main skill x defence), support fallback on PoB `SupportNotApplied`, rare item kits (weapon, armour, jewellery), four scoring profiles (`bossing`, `mapping`, `balanced`, `hardcore`), four budget tiers, config presets per profile x tier, unique selector with price rule.
- **Optimizer (phase 5):** successive halving (keep 60%, min 6), attribute deficit moves, tier derivation (league start, mid, mirror), S/A/B/C ranking, parallel combo runner with per-combo retry, job status `complete` / `degraded` / `failed` (failed share over 30% fails the job).
- **Worker pool (phase 3 follow-through):** pool sized by cores and RAM (max 8), spawn circuit breaker, RSS recycling, replay log for crash recovery, periodic fingerprint checks.
- **Calibration (phase 6):** tier and profile numbers tuned; golden regression tests.
- **Claude bridge and MCP server (phase 7):** `claude -p` sessions with fail-closed init gate, env allow-list, isolation flags, per-session loopback MCP server with bearer token and three tools with hard caps; heuristic fallback when the LLM is off or fails.
- **League context (phase 7):** data diff against the league baseline PoB version; patch notes store (50 000 char cap).
- **Analysis orchestrator (phase 7):** one job at a time, cache keyed on inputs (PoB version, engine version, prices, patch notes, LLM settings), shortlist checkpoints, cache only for complete non-fallback results.
- **UI (phase 8):** analysis setup and progress, ranking board, build detail with copy of PoB code, cached results, patch notes editor, LLM status chip, settings, PoB install state; English and Vietnamese.
- **CI and release (phase 9):** Linux and Windows CI jobs (lint, typecheck, anti-ban check, tests, release exe run as PoB worker); tag-triggered portable zip with Windows Defender scan and draft release.
- **Docs:** project README; system architecture, code standards and roadmap refreshed to phase 9.

### Security fixes (phase 7 review)
- **C1:** MCP server stop order. Token revoked first, then in-flight requests get at most 2 s; the job reads submitted values only after revoke.
- **H1:** Claude CLI `.cmd` shim on Windows resolved to a safe run path (no cmd.exe).
- **H2:** Fallback shortlists and failed explanations are no longer cached. A later run retries the LLM.
- **H3:** Untrusted text delimiter cannot be closed by input: `<` and `>` escaped in `<data>` blocks.
- **M1/M2:** Pipe deadlock. stderr is drained, stdin is written on its own thread, stdout is read on a channel, so timeouts and cancel always run.
- **M4:** LLM session directories live under app data (`<data>/llm-sessions`), not the system temp dir.

### Changed
- Scoring profiles extended from `bossing` and `balanced` to four; `WEIGHTS_VERSION` 4.
- Engine version now includes tier, weight, and config preset versions; cache entries from earlier versions are not reused.

### Known Gaps
- No Windows run yet for the worker, Job Object, scratch dir ACL, or the Claude bridge.
- Phase 1 review items L1-L9, L11 still open where not fixed in later phases (see [System architecture](./system-architecture.md) section 20).
- Spike directory and `spike-windows.yml` remain until Phase 0 final GO.
- No `v0.1.0` release yet.

## 2026-12-09 — Phase 1: Vertical slice (1 class, 1 worker, CLI)

**Status:** code complete. Pending user GUI checks (stats ±1%, code import, rare template lines).
**Code:** `src-tauri/` (Rust crate `pob-ai`). No UI yet.

### Added
- Worker child process (`--pob-worker`): sandboxed LuaJIT PoB boot, hermetic env allow-list, GC pause 150.
- JSON-lines RPC: `ping`, `info`, `new_build`, `load_code`, `export_code`, `calc`, `commit_ops`, `eval_ops` (batched), `dump_data`, `memory`, `shutdown`.
- Error codes: `parse`, `unknown_method`, `invalid_op`, `lua`, `worker_dirty`, `startup_failed`. Poisoned worker flag.
- Eval paths: fast (calcFn with detached attribute nodes) and snapshot; transactional `commit_ops`.
- Parent-owned 0700 scratch dir, removed on drop.
- Data dump, tree graph and pathing, attribute solver, gem planner (by gem id), static rare template (`caster_es`), skeleton builder.
- Greedy endgame optimizer (absolute gain, log-based score, `bossing` and `balanced` profiles).
- Heuristic shortlist (top 3, Sorceress) and `vertical_slice_cli` with `--bench`.
- Tests: 43 pass, clippy clean. Sandbox escape tests (9), eval consistency, optimizer, golden and round-trip (PoB-gated).

### Fixed (code review H1, H2, M1-M4, M6)
- Gem lookup by name picked the wrong variant (Lightning Bolt, Unleash). Now resolves by id; ambiguous names rejected.
- RPC id mismatch no longer taken as an error reply. Protocol errors poison the worker.
- Cache invalidated first on `new_build`; failed restore now raises `worker_dirty`.
- `set_level` rebuilds config (clamp 1..100).
- Snapshot-path evals tested against commit for support swap, config, and level.
- Scratch dir owned by the parent (no leak on kill).

### Known Gaps
- Review M5 partial: per-candidate timing only for batch size 1.
- Review L1 (NUL bytes in path policy), L2 (path label), L3 (optimizer result-length check) open.
- CLI does not respawn a poisoned worker (phase 3).
- Windows run of the worker not done (scratch dir ACL, UNC paths).
- `worker_process.rs` is 203 LOC (over the 200 limit).

### Reports
- `plans/261209-1053-pob-ai-build-analyzer/reports/code-reviewer-261209-phase-01-vertical-slice.md`
- `plans/261209-1053-pob-ai-build-analyzer/reports/tester-261209-phase-01-vertical-slice.md`
- `plans/261209-1053-pob-ai-build-analyzer/reports/spike-261209-pob-headless-results.md` (Phase 1 slice notes)

## 2026-12-09 — Phase 0: Spike 0a (headless PoB-PoE2)

**Status:** provisional GO on Linux. Final GO pending user GUI checks and Windows CI run.
**Code:** `spike/pob-headless-spike/` (throwaway; survivors move to app in Phase 1).

### Added
- Headless PoB-PoE2 runner in a restricted mlua 0.12.3 / LuaJIT (luajit-src 210.7.5) state.
- Pinned PoB-PoE2 **v0.24.0**, commit `473b801a0c64ab8d735f92077334e49134c4c8c5`. Zip SHA-256 and `manifest.xml` SHA-256 verified.
- Build code round-trip: export → zlib decode → reload. Stats identical (rel diff 0).
- Three calc paths benchmarked; all agree (max rel diff 0). Bench delta verified to move stats, so agreement is not vacuous.
- Synthetic golden fixtures (`src-tauri/tests/fixtures/pob/473b801/`): `sorceress-synthetic-light` and `-heavy`, each with `.code.txt` and `.expected.json`.
- Windows MSVC workflow `.github/workflows/spike-windows.yml` (manual dispatch, read-only token, pinned SHAs, manifest hash check).
- 15 unit tests (incl. 7 sandbox escape tests), clippy clean.

### Benchmarks (100 iters, `--no-ci --gc-pause 150`)

| Path | Light mean / p95 (ms) | Heavy mean / p95 (ms) |
|---|---|---|
| 1 snapshot + AllocNode + restore | 71 / 161 | 107 / 237 |
| 2 `initEnv(override)` + `perform` | 1.3 / 1.7 | 3.7 / 9.4 |
| 3a `getMiscCalculator` calcFn | 1.4 / 1.7 | 1.9 / 2.1 |
| 3b accelerated `fastCalcOptions` | 1.8 / 3.3 | 2.7 / 5.7 |

- Chosen: **3a** for optimizer evals. Path 1 only for commit and final stats.
- Startup 1.1–1.2 s. Build load 0.5–1.4 s. Lua heap 190–265 MB.
- RSS peak 483–493 MB with `setpause 150` (640–662 MB with PoB default 400).

### Sandbox Hardening (after code review, 6/10 → fixed)
- `__host.path_allowed` no longer overwritable: policy captured in prelude locals, `__host` set to nil after bridge init.
- `loadstring` routed through text-only `load` (bytecode blocked).
- `require` bypass closed: `package.loaders` replaced with preload + sandboxed Lua searcher over fixed paths.
- `jit.util`, `jit.profile`, `string.buffer` removed. Only `lua-utf8` shim remains (aliases `string`).
- Test paths passed as Lua globals, never pasted into Lua source.
- Failed paths: bench rejects deltas that change no stat; revert uses undo state and checks `base_intact`.
- Process hygiene: pwsh exit checks; inflate output capped at 8 MiB; private 0700 temp user dir deleted after run; `--iters 0` and bad `--profile` exit 2.

### Gotchas Recorded
- Leading `#@ SimpleGraphic` line parsed as LuaJIT line directive. Loader comments it out.
- Source manifest lacks branch/platform → `devMode=true`. Forced off before `Modules/Main` init.
- Attribute nodes must be pre-switched (override + `BuildAllDependsAndPaths`) before calcFn, or eval is wrong.
- `addNodes` adds only listed nodes; optimizer must pass the full path.
- 14 `missing node` log lines on tree load (upstream data, benign).
- `FullDPS` = 0 unless socket groups flagged for Full DPS.

### Open (low, Phase 1)
- Per-file SHA-1 manifest check (A3).
- UNC `\\?\UNC\` path handling.
- `Inflate` arg-type errors raise instead of returning `nil, err`.
- NaN stats skipped in diff.

### Deviations
- Pinned source directory is `pob-src/` (spec named a different directory; a project hook blocks that name).

### Pending
- User: ±1% check of fixtures against PoB GUI; GUI re-import of exported code.
- User: GitHub private repo, push, dispatch `spike-windows`.
- Eval cost on real endgame builds with items (expected higher, still far under 0.3 s).

### Reports
- `plans/261209-1053-pob-ai-build-analyzer/reports/spike-261209-pob-headless-results.md`
