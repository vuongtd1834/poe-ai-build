# Phase 0 — Spike 0a: headless PoB-PoE2 GO/NO-GO (narrowed) <!-- audit A1 -->

## Context Links
- [Research 01](./research/researcher-01-pob-poe2-headless-report.md), [Audit](./reports/audit-261209-plan-adversarial-review.md) (A1, A2, A5, A9, A10, A12, A15)
- Upstream PoB-PoE2: `src/HeadlessWrapper.lua` (40, 47–51), `src/_SimpleGraphic.def.lua` (401–411), `src/Launch.lua` (~47–64), `src/Modules/Main.lua` (82–84, 123, 313–315, 370–373), `src/Classes/PassiveSpec.lua` (228–236, 353–364, 1023–1025)
- Next: [Phase 1 vertical slice](./phase-01-vertical-slice-single-class.md)

## Overview
- Priority: P1 (blocks all). Status: in-progress (provisional GO on Linux; awaiting user GUI check + Windows run). Effort: 8h.
- Only answers "can it work, how fast, on Windows": load PoB in mlua, calc 1 GUI-matched fixture ±1%, export → GUI re-import, end-to-end ms/eval via 3 calc paths, Windows run. Data map, mutation probes, archetype key dumps move just-in-time into the slice. <!-- audit A1 -->

## Key Insights
- Installed PoB lacks HeadlessWrapper → ship own bridge derived from upstream (MIT).
- Codes are **zlib**, not raw deflate: `Inflate` auto-detects zlib/gzip; `Deflate(data, isGzip)` = zlib L9 or gzip; failure returns `nil, err` (never ""). Fixture = real GUI-exported code (starts `eN`). <!-- audit A10 -->
- Restricted Lua stdlib from the first line of PoB code; spike records what PoB headless actually needs (io write? debug? jit?). <!-- audit A2 -->
- Hermetic run: `CI` set explicitly and recorded in fixture; `launch.devMode=false` (or manifest with branch/platform); temp userPath; startup `io.read` prompt path must not block. <!-- audit A15 -->
- "Eval" = end-to-end: apply change + calc + revert + re-sync. <!-- audit A12 -->

## Requirements
- Pinned PoB-PoE2 commit (40-char SHA) checked out manually at `spike/pob-headless-spike/vendor/` (gitignored). <!-- audit A3 -->
- `Lua::new_with(StdLib minus FFI/DEBUG/JIT/PACKAGE C loaders)` (verify mlua LuaJIT StdLib flags); `io.open` read-only shim; `string.dump` removed; text chunks only. <!-- audit A2 -->
- Load 1 GUI build (+ its exported code), calc, compare ≥ 6 key stats to GUI (±1%).
- Export via `build:SaveDB("code")` → imports in GUI.
- Benchmark 3 calc paths end-to-end (node toggle + revert): <!-- audit A12 -->
  1. `build.buildFlag=true; runCallback("OnFrame")`
  2. direct `calcs.perform` on `initEnv`
  3. `calcs.getMiscCalculator` with overrides (addNodes/removeNodes/repItem)
- Note: attribute node API (`SwitchAttributeNode`, `<AttributeOverride>`) exists/works; DPS keys for 1 hit build. <!-- audit A5, A9 -->
- Same results on Windows (MSVC).

## Architecture
```
spike bin ── mlua (restricted StdLib) ── host globals: Inflate/Deflate(zlib,gzip), ConPrintf/print -> stderr,
             io.open RO shim, Get*Path -> abs, utf8 shim
          └─ lua/headless_bridge.lua (HeadlessWrapper-derived), cwd=<pob>/src, CI=<fixed>, userPath=<tmp>
```

## Related Code Files
Create (spike only):
- `/home/vuongtd/Projects/Personal/pob-ai/spike/pob-headless-spike/{Cargo.toml,README.md}`
- `/home/vuongtd/Projects/Personal/pob-ai/spike/pob-headless-spike/src/{main.rs,lua_host_functions.rs,lua_restricted_stdlib.rs}`
- `/home/vuongtd/Projects/Personal/pob-ai/spike/pob-headless-spike/lua/headless_bridge.lua`
- `/home/vuongtd/Projects/Personal/pob-ai/.github/workflows/spike-windows.yml` (workflow_dispatch, `permissions: contents: read`, `persist-credentials: false`) <!-- audit A3 -->
Output:
- `/home/vuongtd/Projects/Personal/pob-ai/plans/261209-1053-pob-ai-build-analyzer/reports/spike-261209-pob-headless-results.md`
- `/home/vuongtd/Projects/Personal/pob-ai/src-tauri/tests/fixtures/pob/<commit-short>/{name}.xml|.code.txt|.expected.json` (records `CI` value, GUI config) <!-- audit A15 -->

## Implementation Steps
1. Checkout pinned commit; record SHA, manifest version, SHA-256 of manifest.xml.
2. Grep host fn / require usage; list shims needed.
3. Restricted StdLib + host fns (zlib per A10) + io.open shim; bridge from HeadlessWrapper; set CI, devMode, userPath before Launch.
4. Load fixture → calc → compare to GUI → `.expected.json`.
5. SaveDB code → GUI import; decode real GUI code (zlib) round-trip.
6. Bench 3 calc paths end-to-end (100 iterations each), startup ms, RSS.
7. Windows via workflow; compare numbers.
8. Report: GO/NO-GO, chosen calc path, stdlib needs, attr-node API note, open questions for slice.

## Todo List
- [x] Pinned commit vendored, SHA + manifest SHA-256 recorded
- [x] Restricted StdLib + io.open RO shim; needs recorded <!-- audit A2 -->
- [x] zlib/gzip Inflate/Deflate, `nil, err` on failure <!-- audit A10 -->
- [x] Hermetic flags (CI, devMode, userPath) <!-- audit A15 -->
- [ ] 1 fixture ±1% vs GUI; code export imports in GUI
  - Pending: user imports `src-tauri/tests/fixtures/pob/473b801/*.code.txt` into Windows PoB-PoE2 GUI, compares stats vs `.expected.json` (±1%), confirms GUI re-import of exported code. Owner: user (Windows GUI).
- [x] 3-path end-to-end eval benchmark <!-- audit A12 -->
- [ ] Windows run
  - Pending: `.github/workflows/spike-windows.yml` written, not run. Needs GitHub private repo + manual `workflow_dispatch`, then compare MSVC numbers. Owner: user (repo + dispatch).
- [x] Report + GO/NO-GO (provisional GO; final pending the two unticked items)

## Implementation notes (spike, 2026-12-09)
- Source dir is `pob-src/` (gitignored), not the spec's dir name: project hook blocks that name.
- Calc path 3a `calcs.getMiscCalculator` for optimizer evals; path 1 (`try_ops`-style snapshot/restore) only for commit + final stats.
- Attribute nodes: pre-switch (`SwitchAttributeNode` + `BuildAllDependsAndPaths`) before `addNodes`; `AllocNode` defaults to Str.
- `addNodes` takes the full path, not just the target node.
- GC `setpause 150` after init (peak RSS 483–493 MB vs 640–662 MB default).
- `CI` left unset (identical stats, ModCache loaded). devMode forced false by wrapping `PLoadModule` before `Modules/Main`.
- Shims: `lua-utf8` → `string` alias; `arg = {}`; `#@` first-line header → `--` prefix.
- DPS source: `CombinedDPS`/`TotalDPS` (`FullDPS` = 0 unless Full DPS flags set).
- Bench used synthetic no-item builds; real endgame builds with items expected slower.
- Open, low (Phase 1): `Inflate` arg-type errors raise instead of `nil, err`; per-file sha1 check; NaN stats skipped in diff. Closed in phase 1 (`nil, err`, NaN, UNC verified in code); per-file sha1 moves to phase 2.

## Success Criteria (GO)
- Linux + Windows: load, calc, export; fixture within 1%; GUI re-import OK.
- Best path end-to-end eval ≤ 1.0 s (target ≤ 0.3 s); RSS ≤ 700 MB. <!-- audit A12 -->
- PoB runs with restricted stdlib (no FFI/debug/package C loaders) or exact minimal exceptions documented. <!-- audit A2 -->
NO-GO: Windows mlua build fails, native dep unshimmable, eval > 2 s, PoB needs FFI. Fallback: luajit sidecar behind same RPC.

## Risk Assessment
- mlua vendored LuaJIT on MSVC → try alternate features; else sidecar fallback.
- PoB needs `debug`/`jit` libs → allow only specific functions, document.
- GUI expected stats need a human on Windows → document exact GUI config. **User provides 3–5 build codes + records GUI stats (DPS/Life/ES/resists/EHP) on Windows PoB-PoE2 GUI.** <!-- Updated: Validation Session 1 - fixture owner = user on Windows -->

## Security Considerations
- Restricted stdlib + RO io shim from first PoB line (A2). OS-level sandbox rejected (overkill v1).
- CI workflow read-only token, no persisted credentials.

## Next Steps
- GO → [Phase 1 vertical slice](./phase-01-vertical-slice-single-class.md) lifts host fns, sandbox, bridge (Revision 1 file map).
- Phase 1 may start on provisional GO only with explicit user go-ahead; GUI check + Windows run stay open until done.
