# pob-ai Codebase Summary

Module map as of phase 9 (2026-12-10). Built by reading the source tree and key modules. The repomix compaction was not generated in this run. Per-file line counts for files over 200 LOC are in [code standards](./code-standards.md) section 8.

## Repository Layout

| Path | Purpose |
|---|---|
| `src-tauri/` | Rust crate `pob-ai` (Tauri desktop backend, PoB worker, optimizer, LLM bridge) |
| `src/` | React + TypeScript UI (`features/`, `ui/`, `i18n/`) |
| `scripts/` | CI helpers: PoB source fetch (manifest-verified), anti-ban static check |
| `.github/workflows/` | `ci.yml` (Linux and Windows), `release-windows.yml` (tag, portable zip), `spike-windows.yml` (manual, Phase 0) |
| `spike/pob-headless-spike/` | Phase 0 spike (throwaway). Holds the pinned PoB checkout (`pob-src/`, gitignored) |
| `docs/` | Project docs |
| `plans/` | Plans and reports |
| `README.md` | Project overview, use, develop, release smoke checklist |

## Rust Modules: `src-tauri/src/`

| Module | Files | Role |
|---|---|---|
| `lib.rs`, `main.rs` | 2 | Tauri builder and handler registration; worker branch (`--pob-worker`) first in `main` |
| `app_error.rs`, `app_paths.rs`, `fs_atomic.rs`, `http_client.rs`, `logging_setup.rs`, `log_redaction.rs` | 6 | Shared: `AppError`, data dir, atomic writes, HTTP clients, logs with redaction |
| `commands/` | 6 | Tauri IPC wrappers: settings, leagues, PoB source, analysis, patch notes, LLM |
| `analysis/` | 8 | Analysis service, orchestrator, LLM stages, cache and checkpoints, job slot, types |
| `build_engine/` | 15 | Combo enumeration and types, skeleton, tree pathing, attribute solver, gem planner, support fallback, rare kits, unique selector, scoring profiles, budget tiers, config presets, class profiles, node valuation |
| `optimizer/` | 18 | Build job (runner, types, ranking), combo stages, parallel runner, successive halving, greedy optimizer, move generator, attribute deficit moves, tier derivation and assignment, pooled session, replay log, fingerprint |
| `pob_worker/` | 19 | Worker parent (process, typed calls, RPC protocol), child (`worker_main`), pool (lease, sizing, circuit breaker), process tree guard, Lua sandbox and host functions, data build ops |
| `pob_worker/lua/` | 11 | Worker Lua modules (`pobai.<ns>`), load order in `worker_main.rs` |
| `pob_data/` | 4 | Data dump types, dump cache, passive `TreeGraph` |
| `pob_source/` | 13 | Pinned PoB refs, codeload installer, zip-safe extract, manifest parser and SHA-1, version store and cleanup |
| `llm/` | 13 | Claude binary resolver, command builder (flags, env), session runner, child pipes, bridge, init gate, stream parser, prompts, untrusted text, explanation validator, heuristic shortlist |
| `mcp_server/` | 5 | Loopback MCP HTTP server, auth gate, job context, tool router |
| `league/` | 4 | Data diff, diff summary, patch notes store |
| `price/` | 7 | poe.ninja provider (memory and disk cache), overview map, price types |
| `trade/` | 4 | trade2 leagues client and error mapping |
| `rate_limit/` | 7 | Header-driven limiter, policy buckets, async gate, persistence |
| `settings/` | 3 | Settings model and store (`settings.json`, camelCase) |

Totals: about 15 600 lines of Rust and Lua under `src-tauri/src/` (`wc -l`, including test helpers in `optimizer/`), and about 1 540 lines of TypeScript and TSX under `src/`.

## Tests: `src-tauri/tests/`

| Group | Examples | Needs PoB |
|---|---|---|
| Sandbox | `lua_sandbox_escape_tests.rs` (9 denial tests) | No |
| Eval and worker | `eval_ops_consistency_tests.rs`, `worker_review_regression_tests.rs`, `pooled_worker_session_real_pob_tests.rs` | Yes (real calc) |
| Optimizer | `greedy_optimizer_tests.rs`, `optimizer_rank_status_retry_tests.rs`, `move_generator_tests.rs` (in `src-tauri/src/optimizer/`) | No (fake session) |
| Build engine | `enumerate_combos_real_pob_tests.rs`, `skeleton_builder_golden_tests.rs`, `rare_template_parse_real_pob_tests.rs`, `support_compat_tests.rs`, `config_presets_real_pob_tests.rs` | Yes |
| Calibration | `calibration_regression_golden_tests.rs`, `build_job_runner_golden_tests.rs` | Yes |
| Analysis | `analysis_orchestrator_fake_backend_tests.rs`, `analysis_cache_edge_tests.rs`, `analysis_llm_fallback_cache_tests.rs` | No |
| LLM bridge | `claude_bridge_unit_tests.rs`, `claude_session_runner_edge_tests.rs`, `stream_json_parser_edge_tests.rs`, `explanation_validator_adversarial_tests.rs`, `claude_bridge_live_tests.rs` | Live test needs the Claude CLI |
| MCP | `mcp_server_http_tests.rs`, `mcp_http_edge_tests.rs`, `mcp_job_context_race_tests.rs` | No |
| League and network | `league_data_diff_tests.rs`, `league_patch_notes_store_tests.rs`, `leagues_client_wiremock_tests.rs`, `price_provider_wiremock_tests.rs`, `pob_codeload_installer_wiremock_tests.rs`, `rate_limiter_tests.rs` | No (wiremock) |
| Release | `release_exe_worker_integration_tests.rs` (`POBAI_EXE`), `pob_real_pinned_zip_install_tests.rs` | Yes |

Frontend tests: `src/ui/__tests__/` (analysis flow, shell) and `src/i18n/*.test.ts` (key parity, init).

Test totals are not recorded in this summary. Run `cargo test --release` for the current count.

## Frontend: `src/`

| Area | Files |
|---|---|
| Entry | `main.tsx`, `app.tsx` |
| Bridge and contracts | `ui/tauri-bridge.ts`, `ui/bridge-context.tsx`, `ui/tauri-contract-types.ts`, `ui/analysis-contract-types.ts`, `ui/ui-error.ts` |
| Shell | `ui/settings-panel.tsx`, `ui/pob-engine-panel.tsx`, `ui/error-banner.tsx`, `ui/app.css` |
| Analysis | `features/analysis/` (setup, progress, cached results, patch notes editor, `use-analysis-job.ts`) |
| Ranking | `features/ranking/` (board, build summary card, degraded banner) |
| Build detail | `features/build-detail/` (detail view, stats table, copy PoB code) |
| Status | `features/status/llm-status-chip.tsx` |
| i18n | `i18n/en.json`, `i18n/vi.json`, `i18n/i18n-init.ts` |

## Key Dependencies

| Crate or package | Use |
|---|---|
| `tauri` | Desktop shell, IPC commands and events |
| `mlua` (`luajit`, `vendored`, `serde`) | LuaJIT built from source; Rust <-> Lua values |
| `flate2` | zlib for PoB build codes |
| `serde`, `serde_json`, `thiserror` | Wire types, errors |
| `tokio`, `axum`, `subtle`, `getrandom` | MCP server runtime, routing, constant-time token compare, token generation |
| `reqwest` | Outbound HTTP (trade2, poe.ninja, PoB codeload) |
| `sha2` | Cache keys, manifest hashes |
| `log` | Logging with redaction |
| `windows-sys` (Windows only) | Process memory query, Job Object |
| React, TypeScript, pnpm | UI and build |

## Related
- [System architecture](./system-architecture.md)
- [Code standards](./code-standards.md)
- [Project overview and PDR](./project-overview-pdr.md)
