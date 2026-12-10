# pob-ai Code Standards

Conventions for `src-tauri/` (Rust), `src/` (TypeScript/React), and the worker Lua modules. Covers code through Phase 8. Architecture detail: [System architecture](./system-architecture.md).

## 1. General Rules

| Rule | Standard |
|---|---|
| File size | Code files under 200 LOC. Split by concern before adding more. Exceptions in section 8 |
| Principles | YAGNI, KISS, DRY |
| Errors | `Result` in Rust with `thiserror` enums per boundary. `pcall` in Lua at the RPC boundary. `AppError` is the only IPC error type |
| Try/catch | Wrap every external call (process, file, network, IPC). Handle the error, never swallow it silently |
| Comments | Explain why, not what. Note non-obvious PoB quirks inline. Each Rust file opens with a `//!` doc that states its role and the audit item it serves |
| Commits | Conventional commits: `feat:`, `fix:`, `docs:`, `refactor:`, `test:`, `chore:`. No AI references |
| Secrets | Never commit `.env*`, keys, tokens, or credentials. Logs are redacted (section 9) |

## 2. Repository Layout

| Path | Purpose |
|---|---|
| `src-tauri/src/` | Crate source. Modules: `analysis/`, `build_engine/`, `commands/`, `league/`, `llm/`, `mcp_server/`, `optimizer/`, `pob_data/`, `pob_source/`, `pob_worker/`, `price/`, `rate_limit/`, `settings/`, `trade/` |
| `src-tauri/src/pob_worker/lua/` | Worker Lua modules (`pobai.<ns>`), embedded with `include_str!` |
| `src-tauri/src/build_engine/data/` | Static data embedded at compile time (rare item templates) |
| `src-tauri/src/llm/prompts/` | Fixed system prompts (`shortlist-system.md`, `explain-system.md`) |
| `src-tauri/examples/` | Runnable examples (`vertical_slice_cli`) |
| `src-tauri/tests/` | Integration tests; `common/mod.rs` for shared helpers; `fixtures/pob/<pin>/` golden fixtures |
| `src/` | React + TypeScript UI: `features/<area>/`, `ui/`, `i18n/` |
| `scripts/` | CI helpers: `fetch-pob-source-for-ci.sh`, `check-anti-ban-rules.sh` |
| `.github/workflows/` | CI and release. Least privilege, pinned action SHAs |
| `spike/pob-headless-spike/` | Phase 0 spike (throwaway). Pinned PoB at `pob-src/pob` (gitignored) |
| `docs/` | Project docs |
| `plans/` | Plans and reports (`plans/<yymmdd-hhmm-slug>/`) |

## 3. Rust

- Files, modules, functions, variables: `snake_case` (`worker_process.rs`, `analysis_cache.rs`). Types `PascalCase`. Consts `SCREAMING_SNAKE_CASE`.
- Module files: `mod.rs` lists `pub mod` children. One concept per file, named for what it does (`worker_scratch_dir.rs`, `claude_session_runner.rs`).
- Toolchain pinned in CI: `RUST_TOOLCHAIN: 1.91.0`. Required before merge: `cargo fmt --check`, `cargo clippy --all-targets --locked -- -D warnings`, `cargo test --release --locked`.
- Network calls only in Rust. Never from Lua or the UI.
- Paths to Lua: always via `lua_path()` (forward slashes, no `\\?\` prefix). Never format paths into Lua source.
- Pass values to Lua as globals or function args (`lua.globals().set(...)`, `call` args), not string interpolation.
- Test code may format only constant, non-path values (e.g. module names) into Lua source.
- Serde: RPC structs use `snake_case` fields and `#[serde(tag = "op", rename_all = "snake_case")]` for `BuildOp`. Settings use `camelCase` (`claudePath`, `llmEnabled`). Lua tables that may be empty are read with `lua_list`.
- Versioned constants (`TIERS_VERSION`, `WEIGHTS_VERSION`, `CONFIG_PRESET_VERSION`) are part of the engine version. Bump the version when a number changes; the cache key depends on it.

```rust
// Good: path passed as a Lua global
lua.globals().set("ROOT", lua_path(&root))?;

// Bad: path pasted into source (breaks on Windows paths, injection risk)
lua.load(&format!("ROOT = '{}'", root.display())).exec()?;
```

## 4. TypeScript / React

- File names `kebab-case` (`ranking-board.tsx`, `use-analysis-job.ts`, `tauri-bridge.ts`).
- Components `PascalCase`. Functions and variables `camelCase`.
- Feature code lives in `src/features/<area>/`. Shared shell and bridge code lives in `src/ui/`.
- Typed IPC only: call Tauri through `ui/tauri-bridge.ts`. Contract types mirror the Rust wire types.
- No network calls from the UI. CSP stays `'self'` plus `ipc:` (no remote hosts).
- Render LLM and PoB-derived text as plain text. No `innerHTML` or `dangerouslySetInnerHTML`.
- i18n: `en` and `vi` key parity required (`i18n-key-parity.test.ts`).
- Tests: unit tests in `src/ui/__tests__/` and next to the code. Use the fake bridge (`fake-bridge.ts`) for UI flows.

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
- A new module must be added to `WORKER_MODULES` and listed above. Load order matters (later modules use earlier ones only through `pobai.*` at load time).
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

### 5.4 File naming (accepted deviation)

Lua files use `snake_case` (`eval_ops.lua`), not the kebab-case rule in `development-rules.md`. Accepted for this project: the names are loaded by `include_str!` and listed in `WORKER_MODULES`, so a rename is a code change with no gain. Do not rename existing files. New non-Rust, non-TS files may use kebab-case.

## 6. Error Contract

| Source | Shape | Rust maps to |
|---|---|---|
| Lua `invalid_op: msg` | Raised by `fail()` | `Rpc { code: "invalid_op" }` |
| Lua `worker_dirty: msg` | Restore failed | `Rpc { code: "worker_dirty" }`, poison |
| Lua `unknown_method: m` | Dispatch miss | `Rpc { code: "unknown_method" }` |
| Other Lua error | Any | `Rpc { code: "lua" }` |
| Per-candidate eval error | Inside `eval_ops` result | `EvalResult.error` (not an RPC error) |
| LLM session failure | Session outcome | `LlmFailure` code; job falls back to heuristic, not an error |

Lua must not raise `worker_dirty` for a per-candidate problem. Only for an unknown build state.

## 7. Testing

- Unit tests run offline: no network, no live poe.ninja, no GUI, no real Claude CLI.
- PoB-dependent tests use `tests/common/mod.rs`: `pob_root()` reads `POB_SRC_DIR` (must contain `src/Launch.lua`), else the spike checkout. Without either, the test prints `SKIP` and passes.
- A skipped PoB test looks green. CI fetches the pinned PoB source (`scripts/fetch-pob-source-for-ci.sh`) so these tests run there.
- Sandbox escape tests must assert denial, not just absence of error (`tests/lua_sandbox_escape_tests.rs`).
- Golden tests reproduce `.expected.json` for the pinned commit. Tolerance ±1% vs PoB GUI (manual check until the user's GUI run).
- Optimizer and analysis tests use a fake `BuildSession` or fake LLM backend (`analysis_orchestrator_fake_backend_tests.rs`). These are unit seams, not mocks of PoB calc results.
- Network tests use wiremock (`*_wiremock_tests.rs`), never live endpoints.
- No fake data to pass builds. Real PoB runs for calc tests.
- Run lint and tests before push. Do not ignore failures.

## 8. Size Exceptions (to split)

Counts are `wc -l` at the phase 8 state. Files over 200 lines need a split plan before more code goes in.

| File | LOC | Plan |
|---|---|---|
| `src-tauri/src/build_engine/rare_item_templates.rs` | 274 | Split template loading and kit selection from scaling and item text |
| `src-tauri/src/build_engine/gem_planner.rs` | 222 | Split support ranking from main-group planning |
| `src-tauri/src/build_engine/scoring_profiles.rs` | 219 | Split profile table from score and validity |
| `src-tauri/src/build_engine/enumerate_combos.rs` | 215 | Split tag helpers from enumeration |
| `src-tauri/src/optimizer/tier_derivation.rs` | 218 | Split tier build from trim and fill logic |
| `src-tauri/src/optimizer/pooled_build_session.rs` | 222 | Split replay and fingerprint checks from the session |
| `src-tauri/src/optimizer/move_generator.rs` | 203 | Split by move kind |
| `src-tauri/src/pob_worker/worker_process.rs` | 233 | Move `WorkerError`, `unwrap_response` and typed wrappers into modules |
| `src-tauri/src/pob_worker/worker_pool.rs` | 208 | Split spawn and backoff from lease handling |
| `src-tauri/src/pob_worker/lua_host_functions.rs` | 221 | Split inflate/deflate from path policy and logging |
| `src-tauri/src/rate_limit/policy_bucket.rs` | 233 | Split rule state from decision logic |
| `src-tauri/src/optimizer/move_generator_tests.rs` | 448 | Test file: split by move kind |
| `src-tauri/src/pob_worker/lua/simple_graphic_stubs.lua` | 555 | Stub library; keep as one file, document why |

## 9. Security

### 9.1 Untrusted text

Text from outside the app is data, never instructions. This covers patch notes, PoB data strings (names, mod lines), poe.ninja names, and model output.

`llm/untrusted_text.rs`:
- `sanitize(s, max_chars)`: drops control characters except newline and tab, drops invisible and bidi characters (soft hyphen, bidi controls and isolates, zero-width and BOM, variation selectors, Unicode tag characters U+E0000-E007F), caps length and appends ` [truncated]`.
- `delimit(label, s, max_chars)`: wraps sanitized text in `<data source="label">...</data>`. Label keeps only `[A-Za-z0-9_-]`. `<` and `>` in the body become `&lt;` and `&gt;`, so no tag can close the block (review H3).

Rules:
- Every prompt input from outside goes through `delimit`. System prompts are fixed files in `llm/prompts/`.
- Patch notes are sanitized when stored and capped at 50 000 chars.
- Model output goes through `explanation_validator.rs` (`clean_explanation`) before display: links, shell-like lines and build-code-like blobs are removed; capped at 1200 chars.
- Model output is plain text in the UI (section 4). Never render it as HTML or Markdown with links.

### 9.2 MCP and LLM boundary

- Fail-closed: the session is killed before the first model turn unless the init event matches the allowed tool, server, plugin, skill, and permission set (`isolation_init_check.rs`).
- Thin tool surface: three MCP tools with hard caps (system architecture section 16). The model's only output channel is a tool call.
- Loopback only (`127.0.0.1`). `Host` must match our port. `Origin` header is refused. Bearer token: 256-bit, compared in constant time, revoked before results are read.
- The CLI runs with the built-in tools removed, hooks disabled, no settings sources, and no session persistence. Flags are never dropped (`REQUIRED_FLAGS`).
- Claude binary: absolute PATH entries and known install dirs only. The user confirms the path once.

### 9.3 Environment allow-lists

- Worker child: parent calls `env_clear()`. Only `PATH`, `TMPDIR`, `TMP`, `TEMP`, `SYSTEMROOT`, `WINDIR` pass through. `CI` is unset.
- Claude child: only the `ENV_ALLOW_LIST` in `claude_command_builder.rs` (login, temp, locale, Windows start-up vars), plus `FIXED_ENV` and the session token. `ANTHROPIC_*`, `NODE_OPTIONS`, `*_PROXY`, `CLAUDE_CONFIG_DIR` never reach the child.
- Any new child process gets an explicit allow-list. Do not inherit the parent env.

### 9.4 Other rules

- Inflate output capped at 8 MiB. Treat pasted build codes as untrusted.
- Temp user dirs: private (0700 on Unix), unique per run, owned by the parent, deleted on drop.
- Writes are atomic (`fs_atomic.rs`): unique temp file plus rename.
- Logs pass through `log_redaction.rs` (Authorization headers, bearer tokens, token-like env assignments, Anthropic key prefixes). Never log spawn env or args.
- `POB_SRC_DIR` and `--pob` are dev/test inputs only, never user settings.
- Outbound requests: trade2 and poe.ninja go through Rust clients with timeouts and the rate limiter. No retries on trade2.
- CI: `permissions: contents: read`, `persist-credentials: false`, pinned SHAs, zip and manifest SHA-256 verified.
- CSP: no remote hosts. Anti-ban static check (`scripts/check-anti-ban-rules.sh`) blocks input-hook and process-memory APIs, session cookie and credential names, remote CSP hosts, and http/shell/fs capabilities.

## 10. Pins and Data

- PoB pin: PoB-PoE2 v0.24.0, commit `473b801a0c64ab8d735f92077334e49134c4c8c5`. One commit, one verified zip. New pin = app update.
- Each pin has golden fixtures and a calibration run before release.
- Static data (rare item templates) is pinned to the same PoB commit and tested to parse in PoB (`rare_template_parse_real_pob_tests.rs`).
- Document any PoB internal dependency in `docs/system-architecture.md`.

## Related
- [System architecture](./system-architecture.md)
- [Codebase summary](./codebase-summary.md)
- [Development roadmap](./development-roadmap.md)
- [Project changelog](./project-changelog.md)
