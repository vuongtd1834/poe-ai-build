# pob-ai Code Standards

Conventions for the Phase 1 code in `src-tauri/` and the Phase 0 spike. Rust, Lua, and (from Phase 2) TypeScript.

## 1. General Rules

| Rule | Standard |
|---|---|
| File size | < 200 LOC per code file. Split by concern before adding more. Current exceptions in section 8 |
| Principles | YAGNI, KISS, DRY |
| Errors | `Result` in Rust; `pcall` in Lua at the RPC boundary. `AppError` is the only IPC error type (Phase 2) |
| Comments | Explain why, not what. Note non-obvious PoB quirks inline. Each Rust file opens with a `//!` doc |
| Commits | Conventional commits: `feat:`, `fix:`, `docs:`, `refactor:`, `test:`, `chore:`. No AI references |
| Secrets | Never commit `.env*`, keys, or credentials |

## 2. Repository Layout

| Path | Purpose |
|---|---|
| `src-tauri/src/` | Crate source, split into `pob_worker/`, `pob_data/`, `build_engine/`, `optimizer/`, `llm/` |
| `src-tauri/src/pob_worker/lua/` | Worker Lua modules (`pobai.<ns>`), embedded with `include_str!` |
| `src-tauri/examples/` | Runnable examples (`vertical_slice_cli`) |
| `src-tauri/tests/` | Integration tests; `common/mod.rs` for shared helpers |
| `src-tauri/tests/fixtures/pob/<pin>/` | Golden fixtures per PoB pin (`*.code.txt`, `*.expected.json`) |
| `spike/pob-headless-spike/` | Phase 0 spike (throwaway). Pinned PoB at `pob-src/pob` (gitignored) |
| `.github/workflows/` | CI. Least privilege, pinned action SHAs |
| `docs/` | Project docs |
| `plans/` | Plans and reports (`plans/<yymmdd-hhmm-slug>/`) |

## 3. Rust

- Files, modules, functions, variables: `snake_case` (`worker_process.rs`, `build_snapshot.lua` is Lua, see 5). Types `PascalCase`. Consts `SCREAMING_SNAKE_CASE`.
- Module files: `mod.rs` lists `pub mod` children. One concept per file (e.g. `worker_scratch_dir.rs`, `tree_pathing.rs`).
- Errors: `thiserror` enums per boundary (`WorkerError`, `EngineError`). Map Lua errors by message prefix (section 6).
- Toolchain pinned in CI: `RUST_TOOLCHAIN: 1.91.0` in `.github/workflows/spike-windows.yml`; app CI in phase 9. `cargo clippy --release --tests --examples` clean. `cargo fmt` before commit.
- Network calls only in Rust. Never from Lua or the UI.
- Paths to Lua: always via `lua_path()` (forward slashes, no `\\?\` prefix). Never format paths into Lua source.
- Pass values to Lua as globals or function args (`lua.globals().set(...)`, `call` args), not string interpolation.
- Test code may format only constant, non-path values (e.g. module names) into Lua source.
- Serde: RPC structs use `snake_case` fields and `#[serde(tag = "op", rename_all = "snake_case")]` for `BuildOp`. Lua tables that may be empty are read with `lua_list`.

```rust
// Good: path passed as a Lua global
lua.globals().set("ROOT", lua_path(&root))?;

// Bad: path pasted into source (breaks on Windows paths, injection risk)
lua.load(&format!("ROOT = '{}'", root.display())).exec()?;
```

## 4. TypeScript / React (Phase 2+, no code yet)

- `kebab-case` file names (`ranking-board.tsx`, `build-detail.tsx`).
- Components `PascalCase`. Functions and variables `camelCase`.
- CSP: no remote resources. No network calls from the UI.
- i18n: `en` and `vi` key parity required.

## 5. Lua

### 5.1 Module pattern

Each worker module is one file that owns one `pobai` namespace:

```lua
-- Purpose line: what the module owns and who calls it.
local M = {}
pobai.mut = M          -- publish the namespace on the shared `pobai` table

function M.apply(op) ... end
return M               -- optional; modules run as chunks and publish via pobai.<ns>
```

Namespaces in load order (`worker_main.rs` `WORKER_MODULES`):

| File | Namespace | Owns |
|---|---|---|
| `stats_summary.lua` | `pobai.stats` | Main stats, DPS key choice, warnings |
| `build_snapshot.lua` | `pobai.snap` | Undo states, level, recalc |
| `attribute_switch.lua` | `pobai.attr` | Detached attribute nodes, cache reset |
| `build_mutations.lua` | `pobai.mut` | Op apply, fast override, connectivity |
| `item_and_gem_mutations.lua` | `pobai.gear` | Item parse, skill groups, gem ids |
| `eval_ops.lua` | `pobai.eval` | Fast/snapshot eval, commit, `generation` |
| `data_dump.lua` | `pobai.dump` | Tree, classes, gems dump |
| `rpc_dispatch.lua` | `pobai.rpc` | Method table |

Rules:
- A new module must be added to `WORKER_MODULES` and listed above. Load order matters (later modules call earlier ones at load time only through `pobai.*`).
- Modules call `fail(msg)` (`pobai.mut.fail`) for caller errors. That raises `invalid_op: msg`.
- Only PoB-level Lua in `pobai.*`. Host functions stay in the bridge.

### 5.2 Sandbox rules

| Convention | Where |
|---|---|
| Sandbox prelude runs first, before any PoB code | `lua/sandbox_prelude.lua` |
| Host functions captured as locals, then `__host = nil` | `lua/headless_bridge.lua` |
| Text-only chunks. Reject `\27` bytecode in every loader | Prelude `load`, `loadfile` |
| File access only through the path policy | Prelude `io`, `os`, `loadfile` |
| No `ffi`, `debug`, C modules, `io.popen`, `os.execute` | Never load |
| `#!`/`#@` first-line handling via prelude (comment out, keep line numbers) | `loadfile` |

### 5.3 Eval rules (PoB calc)

- Attribute nodes: never mutate the live spec on the fast path. Use the detached copy with the chosen attribute.
- `addNodes` takes the full path. Only listed nodes are added.
- Gems resolve by `id` (`data.gems` key). Names repeat. Ambiguous names are `invalid_op`.
- Items are strict: `new("Item"):Item(raw)`, then reject unknown bases and any `line.extra` (unparsed mod line). Templates must parse exactly.
- Level changes go through `pobai.snap.set_level` (clamp 1..100, rebuild config).
- Every new op needs a consistency test: fast == snapshot == commit, when the op can take the fast path.

## 6. Error Contract

| Source | Shape | Rust maps to |
|---|---|---|
| Lua `invalid_op: msg` | Raised by `fail()` | `Rpc { code: "invalid_op" }` |
| Lua `worker_dirty: msg` | Restore failed | `Rpc { code: "worker_dirty" }`, poison |
| Lua `unknown_method: m` | Dispatch miss | `Rpc { code: "unknown_method" }` |
| Other Lua error | Any | `Rpc { code: "lua" }` |
| Per-candidate eval error | Inside `eval_ops` result | `EvalResult.error` (not an RPC error) |

Lua must not raise `worker_dirty` for a per-candidate problem. Only for an unknown build state.

## 7. Testing

- Unit tests run offline. No network, no live poe.ninja, no GUI.
- PoB-dependent tests use `tests/common/mod.rs`: `pob_root()` reads `POB_SRC_DIR` (must contain `src/Launch.lua`), else falls back to `spike/pob-headless-spike/pob-src/pob`. Without either, the test prints `SKIP` and passes.
- Caution: a skipped PoB test looks green. CI must set `POB_SRC_DIR` once the pin is fetched (phase 2/3).
- Sandbox escape tests must assert denial, not just absence of error (`tests/lua_sandbox_escape_tests.rs`).
- Golden tests reproduce `.expected.json` for the pinned commit. Tolerance ±1% vs PoB GUI (manual check until Windows CI runs).
- Optimizer tests use a fake `BuildSession` (no PoB). That is a unit seam, not a mock of PoB calc results.
- No fake data to pass builds. Real PoB runs for calc tests.
- Run tests before push. Do not ignore failures.

## 8. Size Exceptions (to split)

| File | LOC | Plan |
|---|---|---|
| `src-tauri/src/pob_worker/worker_process.rs` | 203 | Move `WorkerError` and `unwrap_response` into a separate module (phase 3 pool work) |
| `src-tauri/tests/greedy_optimizer_tests.rs` | 267 | Split by theme: gain rules, limits, invariants |

## 9. Security

- Hermetic worker env: explicit allow-list (`PATH`, `TMPDIR`, `TMP`, `TEMP`, `SYSTEMROOT`, `WINDIR`). `CI` unset in the child.
- Inflate output capped at 8 MiB. Treat pasted build codes as untrusted.
- Temp user dirs: private (0700 on Unix), unique per run, owned by the parent, deleted on drop.
- `POB_SRC_DIR` and `--pob` are dev/test inputs only, never user settings.
- CI: `permissions: contents: read`, `persist-credentials: false`, pinned SHAs, zip and manifest SHA-256 verified.
- CSP: no remote. Claude/MCP boundary: fail-closed, thin tool surface.

## 10. Pins and Data

- PoB pin: PoB-PoE2 v0.24.0, commit `473b801a0c64ab8d735f92077334e49134c4c8c5`. One commit, one verified zip. New pin = app update.
- Each pin has golden fixtures and a calibration run before release.
- Document any PoB internal dependency in `docs/system-architecture.md`.
- Known file-name deviation: Lua files use `snake_case` (e.g. `eval_ops.lua`), while `development-rules.md` asks for kebab-case for non-Rust files. Open question for the team; follow the existing files until decided.

## Related
- [System architecture](./system-architecture.md)
- [Codebase summary](./codebase-summary.md)
- [Development roadmap](./development-roadmap.md)
- [Project changelog](./project-changelog.md)
