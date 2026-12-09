# Spike 0a results: headless PoB-PoE2 in mlua/LuaJIT

Date 2026-12-09 · Code `spike/pob-headless-spike` · Linux x86_64 (12 cores) · Rust 1.91, mlua 0.12.3, luajit-src 210.7.5

## Verdict: provisional GO (Linux). Final GO pending 2 user checks + Windows run
| Gate | Result |
|---|---|
| Load + calc + export on Linux | PASS |
| Restricted stdlib (no ffi/debug/C modules) | PASS, 0 sandbox denials; 3 escapes found in review fixed + regression-tested |
| Code round-trip (export → decode → reload) | PASS, stats identical (rel diff 0), code starts `eN` (zlib) |
| 3 calc paths agree | PASS, max rel diff 0; bench delta proven non-vacuous (moves CritChance/Str ~9%), base build intact after every path |
| Eval ≤ 1.0 s (target ≤ 0.3 s) | PASS, best path ~2 ms |
| RSS ≤ 700 MB | PASS: 483–493 MB peak with `setpause 150` (640–662 MB with PoB default 400) |
| Fixture ±1% vs GUI | **PENDING user**: import `src-tauri/tests/fixtures/pob/473b801/*.code.txt` in Windows GUI, compare to `.expected.json` |
| GUI re-import of exported code | **PENDING user** (same step) |
| Windows (MSVC) | **PENDING**: `.github/workflows/spike-windows.yml` needs GitHub private repo + manual dispatch |

## Pin
PoB-PoE2 v0.24.0 `473b801a0c64ab8d735f92077334e49134c4c8c5`; zip SHA-256 `c89c336f…9a17`; manifest.xml SHA-256 `26b90935…f48c`; manifest `<Version number="0.24.0"/>`, no branch/platform → Launch.lua would enable devMode (handled, see below). Tree version `0_5`.

## Numbers (100 iters, `--no-ci --gc-pause 150`)
Synthetic Sorceress/Stormweaver lvl 90, no items. light = 29 nodes + Spark; heavy = 126 nodes, 6 groups (Spark + 5 supports, Arc, Herald, Archmage, Mana Flare, Arcane Surge).

| Path (end-to-end: apply + calc + read [+ revert]) | light mean / p95 ms | heavy mean / p95 ms |
|---|---|---|
| 1 snapshot + `AllocNode` + `OnFrame` + `RestoreUndoState` + `OnFrame` | 71 / 161 | 107 / 237 |
| 2 `initEnv(override)` + `perform` | 1.3 / 1.7 | 3.7 / 9.4 |
| 3a `getMiscCalculator` calcFn (full initEnv+perform per call, shared DB caches) | 1.4 / 1.7 | 1.9 / 2.1 |
| 3b same, accelerated `fastCalcOptions` (reuses previous env) | 1.8 / 3.3 | 2.7 / 5.7 |

Bench delta = nearest regular node whose full path (2 nodes, incl. 1 attribute node) changes >= 1 stat.

Startup (bridge + Launch + Main init + tree) 1.1–1.2 s; build load 0.5–1.4 s; Lua heap 190–265 MB after runs.
`CI=1` vs unset: identical stats, startup −60 ms → **leave CI unset** (ModCache loaded, same as GUI).

## Chosen calc path
**3a `calcs.getMiscCalculator(build)`** for optimizer evals: `calcFn({addNodes=..., removeNodes=..., repSlotName/repItem=...}, false)`. Cost ~ path 2 (each call is a full initEnv + perform; only DB caches shared) but one API covers nodes/items/gems. Re-create calcFn after every committed change. Path 1 (snapshot/restore) only for commit + final stats. 3b (env reuse) brings no gain at this size; recheck on real builds.

## Stdlib PoB headless actually needs
- base (load/loadstring text-only, pcall, setmetatable…), table, string (minus `string.dump`), math, bit
- io: `open` (via policy; reads pob root, writes temp user dir only), `lines`; nothing else
- os: `getenv` (hermetic map: CI only), `time/clock/date/difftime`, `remove/rename` (user dir only)
- package: Lua searchers only, path = `src/`, `runtime/lua/`
- jit: only `jit.opt.start` (Launch.lua); `jit.util`/`jit.profile` removed
- **Not needed:** ffi, debug, C modules, io.popen, os.execute/exit
- Shims: `lua-utf8` (C module) → alias of `string` (only used for number formatting); `arg = {}` (Main.lua reads `arg[1]`)

## Gotchas found
1. **`#@ SimpleGraphic` first line**: current LuaJIT treats non-`#!` first-line `#` as a line directive → syntax error. Sandbox `loadfile` reads the text and prefixes `--` (line numbers kept). PoB's pinned CI LuaJIT (2460b3f) is older and skipped it.
2. **devMode**: source manifest lacks branch/platform → `devMode=true` → userPath = script dir. Fix: wrap `PLoadModule` to force `launch.devMode=false` just before `Modules/Main` init; `CheckForUpdate` no-op.
3. **Attribute nodes (A5)**: `AllocNode` switches attribute nodes on its path to `spec.attributeIndex or 1` (Str). `SwitchAttributeNode` only stores `hashOverrides`; it takes effect after `spec:BuildAllDependsAndPaths()`. An `addNodes` override with an un-switched attribute node gives *no* attribute → wrong eval (seen: Str/Life mismatch before fix). Rule: pre-switch (override + rebuild) every attribute node in a delta before calcFn. Verified: override Int == alloc Int (56/56).
4. `addNodes` adds only listed nodes, not the path → optimizer must pass the full path.
5. GC: Launch sets `setpause 400` → peak RSS ~660 MB. Worker should set `setpause 150` (or periodic step) after init.
6. 14× `missing node <id>` log lines from `PassiveTree.lua:312` on tree load (upstream data, benign).
7. `FullDPS` = 0 unless socket groups are flagged for Full DPS → DPS source for ranking = `CombinedDPS`/`TotalDPS` of main skill (A9); revisit with Full DPS flags in Phase 1.

## DPS keys (main hit spell)
`TotalDPS`, `CombinedDPS`, `AverageHit`, `TotalDot`, `TotalDotDPS`, `WithIgniteDPS/WithPoisonDPS/WithBleedDPS`, `CullingDPS`, `ReservationDPS`, `FullDPS/FullDotDPS`; defence `TotalEHP`, `<Type>MaximumHitTaken`, `Life/EnergyShield/Mana/Spirit`, resists.

## Review + fixes (code-reviewer 6/10; all critical/high fixed)
Reports: `tester-261209-phase-00-spike.md` (PASS), `code-reviewer-261209-phase-00-spike.md`.
- C1 `__host.path_allowed` overwritable -> policy fn captured in prelude locals, removed from `__host`; bridge captures host fns then sets `__host = nil`.
- C2 bytecode via `loadstring(reader)` -> `loadstring` routed through text-only `load`.
- C3 `require` bypass (C file searcher accepts bytecode, honours mutable `package.path`) -> `package.loaders = {preload, sandboxed Lua searcher over fixed paths via sandboxed loadfile}`.
- H1 `jit.util`/`jit.profile`/`string.buffer` via preload -> `package.preload` replaced (only `lua-utf8` shim).
- H2 Windows test paths pasted into Lua source -> tests pass paths as globals (`src/lua_sandbox_escape_tests.rs`, 7 escape tests).
- H3 vacuous agreement -> bench delta must change >= 1 stat; `keys_not_in_both` reported (only `FullDPS`, path 1 only).
- H4 path-1 revert leaked path nodes -> `CreateUndoState`/`RestoreUndoState`; `base_intact` checked after each path.
- M1 pwsh per-run exit checks; M2 inflate cap 8 MiB; M3 private 0700 unique temp user dir, deleted after run; M4 manifest.xml SHA-256 verified in CI; M5 3a comment corrected; `--iters 0` / bad `--profile` -> exit 2.
- Open (low, Phase 1): per-file sha1 manifest check (A3), UNC `\\?\UNC\` paths, `Inflate` arg-type errors raise instead of `nil, err`, NaN stats skipped in diff.
- Deviation: pinned source dir is `pob-src/` (spec named a different dir; a project hook blocks that name).

Totals: 15 unit tests pass, clippy clean, golden fixtures reproduce exactly.

## Next (Phase 1 inputs)
- Lift `lua_restricted_stdlib.rs`, `lua_host_functions.rs`, `sandbox_prelude.lua`, `headless_bridge.lua` into the worker.
- Eval API = calcFn with full-path addNodes + attribute pre-switch; recreate calcFn per commit.
- Real fixtures with items (weapon/rares) needed to re-benchmark: synthetic builds have no items.

## Phase 1 slice notes (appended 2026-12-09)
Code: `src-tauri/` (`pob_worker/`, `pob_data/`, `build_engine/`, `optimizer/`, `llm/`, `examples/vertical_slice_cli/`).

### Real-build bench (step 10)
Build: Sorceress/Stormweaver lvl 90, 113 points + 8 asc, 10 rare template items, main group Arc/Comet + 5 supports flagged Full DPS. Release, Linux x86_64. ms per candidate end to end (RPC incl.).

One sample per RPC call (batch wall / batch size): batch 1 = true per-candidate p95; larger batches = p95 of batch averages (fixed after review M5).

| Path | batch | RPC calls | mean ms | p95 ms | max ms |
|---|---|---|---|---|---|
| fast (calcFn, tree add) | 1 | 100 | 6.1 | 11.8 | 32.4 |
| fast | 8 | 20 | 4.6 | 5.0 | 17.9 |
| fast | 32 | 6 | 4.5 | 8.0 | 8.0 |
| snapshot (level change) | 1 | 20 | 97.8 | 168.5 | 177.1 |
| snapshot | 8 | 3 | 82.7 | 94.2 | 94.2 |

Worker RSS 490 MB (peak 494), Lua heap 257 MB. Targets met: fast p95 ≤ 20 ms, snapshot p95 ≤ 300 ms, RSS ≤ 700 MB. No real user codes yet: user-sent endgame builds still wanted. Full slice (3 combos, skeleton + optimize + export, 1 worker): 14–24 s wall.

### Mutation facts
- Fast path covers alloc/dealloc/set_attr/one set_item. Attribute nodes: detached copy of the tree node with the option applied (same as `SwitchAttributeNode` builds its hashOverride), used as the `addNodes` key → no live-spec mutation, no `BuildAllDependsAndPaths`. `override.spec` clone not needed. Fast == snapshot == commit (rel diff ≤ 1e-9) for every fast op kind, incl. attribute nodes as Int/Dex, dealloc, set_attr, item swap (`tests/eval_ops_consistency_tests.rs`).
- calcFn must be called with `useFullDPS = true` so fast evals use the same Full DPS roll-up as the committed build.
- Node ops name exact node sets; worker validates connectivity (same rule as Rust `TreeGraph`) and never re-paths, so eval and commit see identical nodes.
- Items: `new("Item"):Item(raw)` (not `new("Item", raw)`); unparsed mod lines show as `line.extra` → worker rejects them (strict templates).
- Skill groups built directly (gemId resolved from `data.gems` by name) + `ProcessSocketGroup`; no UI paste path.
- Snapshot = spec + skills + items + config undo states + level; restore exact (300 evals, 0 drift; failed commit fully rolled back).
- Points budget = PoB's rule: `level - 1 + questPoints + ExtraPoints`, capped at `99 + maxWeaponSets + extra`; ascendancy 8.

### DPS keys per archetype
- Hit spell with Full DPS flag: `FullDPS` (> 0 once `includeInFullDPS` set on main group); fallback `CombinedDPS`. DoT/minion archetypes not covered by the slice (phase 4).

### Weapon sets
- Slice allocates everything with `allocMode = 0` (no weapon-set points). Weapon-set passives deferred to phase 4.

### Shortlist / optimizer observations
- Main skill filter needs PoB `SkillType.Damage` and no `AppliesCurse`/`Cooldown`/`Triggered`/`Persistent`/`Minion`/`Aura`/`Buff` (else curses like Elemental Weakness rank with 0 DPS).
- Skeleton spends all points; gains come mostly from support swaps (+2.0 score on Arc/Freezing Shards); tree swaps add ~0.01–0.02 each.

## Unresolved questions
1. User: GUI stats for the 2 synthetic codes (±1%) and confirmation that they import cleanly.
2. User: create GitHub private repo, push, dispatch `spike-windows`.
3. ~~Eval cost on real endgame builds~~ measured on item-equipped slice builds (above); real user endgame codes still wanted.
4. User: import 1 slice output code (`vertical_slice_cli`) + verify `caster_es` rare template lines in the Windows GUI.
