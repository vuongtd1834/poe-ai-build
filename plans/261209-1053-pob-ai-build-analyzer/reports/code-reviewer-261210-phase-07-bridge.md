# Code Review: Phase 07 Claude bridge, MCP server, league diff, orchestrator

Date: 2026-12-10. Scope: uncommitted vs 39b0628. Read-only review. Live Claude test not run.

## Scope
- Files: src/llm/{llm_backend_trait,stream_json_parser,isolation_init_check,claude_command_builder,claude_binary_resolver,claude_session_runner,claude_code_bridge,untrusted_text,explanation_validator,prompt_builder}.rs, prompts/*.md, src/mcp_server/*.rs, src/league/*.rs, src/analysis/*.rs, src/commands/{analysis,llm}_commands.rs, lib.rs, Cargo.toml
- LOC: ~2,870
- Checks: `cargo test --test claude_bridge_unit_tests --test mcp_server_http_tests --test analysis_orchestrator_fake_backend_tests`: 13 + 4 + 3 pass. `cargo clippy --lib` plus those 3 tests: clean. (`clippy --tests` fails only in the tester's new `tests/mcp_http_edge_tests.rs:169`, which was being edited during the review (11:12), so not a phase 7 source issue.)
- Repro: scratch crate pinned to the lock versions (tokio 1.54.1, axum 0.8.9) using the exact `start()` serve/timeout pattern (C1).

## Score: 6.5 / 10
The security design is strong: env allow-list with `env_clear`, every isolation flag always emitted, a fail-closed init gate, the token kept off disk, argv and logs, constant-time bearer check, exact Host match, Origin rejected, revocation before reads, a 64 KiB body limit, and submit caps. Two functional bugs mean the LLM path cannot work in real use: C1 everywhere and H1 on Windows npm installs. Neither is a security hole, because both fail closed and fall back to the heuristic path. H2 then caches those fallbacks for good.

## Critical

**C1. The MCP server shuts itself down 2 s after it starts.** `mcp_http_server.rs:130-137`. `tokio::time::timeout(FORCED_STOP, serve.await)` wraps the whole serve future, and tokio sets the deadline when `timeout()` is called. Repro: a request at t=0.3 s gets 200, the server thread exits at 2 s, and a request at t=2.8 s gets ECONNREFUSED with no shutdown requested. A real session (CLI start, MCP connect, model turn, tool call) takes much longer than 2 s. Result: the tool call fails (or init reports MCP `failed` and the gate returns `IsolationFailed`), and every LLM analysis falls back to the heuristic. The fake-backend and HTTP tests pass only because they finish within 2 s. The "verified live once" run must predate this code; `claude_bridge_live_tests.rs` would fail now.
Fix: start the 2 s budget only after stop is requested.
```rust
let notify = Arc::new(tokio::sync::Notify::new());
let n = notify.clone();
let serve = axum::serve(listener, app).with_graceful_shutdown(async move { n.notified().await });
tokio::pin!(serve);
tokio::select! {
    _ = &mut serve => {}
    _ = stop_rx => {
        notify.notify_one();
        let _ = tokio::time::timeout(FORCED_STOP, serve).await;
    }
}
```
Add a regression test: sleep 3 s, then `ping` must return 200. Then re-run `POBAI_LIVE_CLAUDE=1` once.

## High

**H1. Windows npm installs break after the user confirms the path.** `llm_commands.rs:18,28-36` and `claude_binary_resolver.rs:88-98`. For a `claude.cmd` shim the resolver returns `program = node.exe` with `prefix_args = [cli.js]`. `llm_find_claude` and `llm_confirm_claude_path` compare and store only `program`, so `node.exe` is saved. Later `resolve(Some(node.exe))` returns `{node.exe, []}`, and sessions run `node.exe --output-format ...` (fails, and preflight reports `CLI did not answer` or a version error). The UI also shows "node.exe" as the Claude path.
Fix: store the shim or exe path the resolver found (keep the discovered `claude.cmd` path in `ClaudeBinary`, e.g. a `source: PathBuf` field), and compare and store that. Or compare against `display()` and persist both parts. Add a unit test: confirm, then resolve, round-trips for the `.cmd` case (use a temp dir with fake `claude.cmd`, `node.exe` and `node_modules/.../cli.js`; the path logic is not Windows-only).

**H2. Heuristic fallbacks are cached under the LLM key, so the LLM is never retried.** `analysis_cache.rs:26-41`, `analysis_orchestrator.rs:94-109,153`. The key uses the *requested* `use_llm`/`explain`, not the outcome. The spec (phase-07 line 57) says "shortlist source+model". Any transient failure (timeout, usage limit, C1) stores `Heuristic{llm_failure: Some}` or `explain_failure: Some` as a complete result, and every later run returns it until the engine version changes. The checkpoint has the same problem: a fallback shortlist is checkpointed and resume never retries the LLM.
Fix: in `store()`, skip caching when `shortlist_source` is `Heuristic{llm_failure: Some(_)}` or `explain_failure.is_some()`. Alternatively cache it with a "degraded" flag and ignore it on lookup when the LLM is available. Do not save a checkpoint when the shortlist came from an LLM failure.

**H3. Prompt delimiter can be closed with a different case, and invisible tag characters are not stripped.** `untrusted_text.rs:6-10,33-34`.
- `replace("</data", ...)` is case-sensitive. `</DATA>` or `</Data >` in patch notes or PoB strings passes through, and models treat tags case-insensitively.
- `is_invisible` misses the Unicode tag block U+E0000–E007F (the known "ASCII smuggling" injection), variation selectors U+FE00–FE0F and U+E0100–E01EF, U+2028/2029, U+180E, and other Cf-category characters.
Fix: wrap data in a per-session random nonce tag (`<data-{8 hex} source=..>` … `</data-{8 hex}>`) that the text cannot predict, and/or replace every `<` in the data body with `‹`. Strip all `general_category == Cf` characters plus the tag and variation-selector ranges (a small range table works; no new dependency needed). Extend the unit test with `</DATA>` and `\u{E0041}` cases.

## Medium

**M1. Pipe ordering can deadlock outside every timeout.** `claude_session_runner.rs:113-124`. `stdin.write_all(prompt)` runs before the stderr drain and the stdout reader start, and before the timeout loop. Prompts reach about 30 KB (candidates 12k + diff 6k + notes 12k chars). If the CLI writes stderr or stdout before it has consumed stdin, both sides block. The risk is real on Windows, where Rust anonymous pipes have a 4 KiB buffer. Wall timeout, idle timeout and cancel cannot fire because the loop has not started. The fake CLI does `cat >/dev/null` first, which hides this.
Fix: spawn the stderr and stdout threads first, then write stdin on its own thread (dropping it closes the pipe).

**M2. The stderr reader closes its pipe after 16 KiB.** `claude_session_runner.rs:119-123`. `take(16K).read_to_end` returns and drops the read end, so later CLI stderr writes get EPIPE. Node and Bun can crash on an unhandled stream error, which surfaces as a misleading "CLI exited without a result". The captured bytes are also thrown away, though the comment says "kept for diagnostics".
Fix: keep reading and discard everything past the cap. Join the thread after `kill_tree` and attach a sanitized tail to the `log::warn!` detail.

**M3. Windows and macOS env allow-list gaps (not verified live).** `claude_command_builder.rs:18-28`. Only Linux was verified live. On Windows, Claude Code locates Git Bash via PATH, `ProgramFiles` or `CLAUDE_CODE_GIT_BASH_PATH`. Node and child spawns commonly need `ComSpec`, `PATHEXT`, `SystemDrive`, `WINDIR`, `USERNAME`, `HOMEDRIVE`/`HOMEPATH`. macOS keychain login may need `USER`/`LOGNAME`, and `TMPDIR` is per-user there.
Fix: add `ComSpec, PATHEXT, SystemDrive, WINDIR, ProgramFiles, ProgramFiles(x86), ProgramW6432, CLAUDE_CODE_GIT_BASH_PATH, USERNAME, HOMEDRIVE, HOMEPATH, USER, LOGNAME, TMPDIR, LC_ALL`. Keep `ANTHROPIC_*`, `NODE_OPTIONS`, `*_PROXY` and `CLAUDE_CONFIG_DIR` out. Check during the phase 8 Windows GUI pass. (Excluding `CLAUDE_CONFIG_DIR` means users with a custom config dir get `not_logged_in`; document this.)

**M4. Session dir lives under the shared system temp.** `claude_code_bridge.rs:80`. The cwd is `/tmp/pobai-claude-XXXX/cwd`, so its parent chain includes world-writable `/tmp`. A planted `/tmp/CLAUDE.md` (Linux multi-user) could be read as project memory if `--setting-sources ""` does not gate CLAUDE.md loading. That is not verified, and the init event does not report it. The impact is prompt injection only (3 tools), but it is avoidable.
Fix: create session dirs under the user-owned `<data>/llm-sessions/`, or verify once live that a CLAUDE.md in the parent is ignored. Also consider `ENABLE_TOOL_SEARCH=false` in `FIXED_ENV`, so a CLI default change does not add a `ToolSearch` tool (the gate would fail closed and kill every session).

**M5. Explanation cleaning leaves dangerous markup for the phase 8 UI.** `explanation_validator.rs:8-11,42-55`. `[x](javascript:...)`, `data:` URIs and `<img src=x onerror=...>` survive: `is_link` only catches `://`, `www.` and `file:`, and HTML tags are kept. In a Tauri webview with IPC access, any `innerHTML`/`v-html`/markdown rendering turns into XSS.
Fix: also drop `javascript:`, `data:`, `vbscript:` and `mailto:`, strip `<`/`>`, and drop the markdown link syntax `](`. Record "render as text only" as a phase 8 requirement.

**M6. Cache key is incomplete or ambiguous.** `analysis_cache.rs:26-41`.
- The baseline PoB version is missing (the diff and the LLM shortlist depend on it).
- `"shortlist60"` is a literal instead of `CANDIDATE_COUNT`.
- Fields are `|`-joined free text (league and class come from the user), so values can collide.
- Only `limits.max_evals` is included; the other fields are fine today only because `Limits::default()` is always used.
Fix: hash a `serde_json` array of all fields, including `baseline_version`, `CANDIDATE_COUNT` and the full `Limits`. Add the real price snapshot id once prices are wired (deviation 6).

**M7. A submission is accepted even when the session failed isolation.** `llm_session_stage.rs:41-44`, `analysis_llm_stages.rs:82`. "First valid submit counts even if the session failed" is reasonable for timeouts. For `IsolationFailed` the submission should be discarded.
Fix: in `run_session`, call `ctx.take_shortlist()`/`take_explanations()` and drop the values when the failure is `IsolationFailed`.

## Low
- L1 `claude_session_runner.rs:217-227`: a success `Result` before `Init` returns `Finished`. Require `initialized`. Also at 202-204: treat a `tool_use` name without the `mcp__pob-ai__` prefix as `IsolationFailed` (defense in depth).
- L2 `claude_session_runner.rs:34-43`: `result_failure` classifies on the `result` text, which can be model-written (e.g. `error_max_turns`). The model can steer the code to `usage_limited`/`not_logged_in`, which only affects the UI message. Classify from `api_retry` and `subtype` first.
- L3 `claude_code_bridge.rs:46-54`: preflight `run_cli` inherits the full parent env (`NODE_OPTIONS`, `ANTHROPIC_*`) and the app cwd, and runs without the process-tree guard. Reuse the allow-listed env and the empty session cwd.
- L4 `analysis_commands.rs:52-60`: no preflight (version and flag check) before a run. An old CLI fails only at spawn. Cache the preflight per path and mtime.
- L5 `analysis_commands.rs:48` with `analysis_llm_stages.rs:50-81`: `class` is length-checked only and is used in the prompt outside the delimiter. An unknown class still starts an LLM session with zero candidates before the "no buildable combos" error. Validate class against the dump's classes and skip the LLM when `candidates` is empty.
- L6 `analysis_service.rs:124-125`: notes and hash are read separately (TOCTOU with `patch_notes_save`). Hash the loaded string.
- L7 `analysis_service.rs:95-99`: a cancel between slot acquire and storing the flag is lost, and the dump preparation is not cancellable.
- L8 `pob_tool_router.rs:91-100`: `get_details` with an unknown id uses up the one detail call. Check the id first.
- L9 `mcp_http_server.rs:22`: 64 KiB is below a legal maximum submit (15 × 2048 non-ASCII chars, JSON-escaped). Raise to 160 KiB or cap bytes in the schema.
- L10 `patch_notes_store.rs:14-26`: a league with no alphanumerics maps to `.txt`. Fall back to a hash.
- L11 Windows `kill_tree` kills only the direct child (grandchildren live until the app exits). Acceptable with tools off; note it.
- L12 `claude_session_runner.rs` is 232 LOC (>200). Split the stdout reader thread and the failure classifiers into `claude_stdout_line_reader.rs`.
- L13 The plan TODO "Explain-only re-run" (phase-07 line 93) is not implemented, and the spec's checkpoint "after each stage" was reduced (deviation 4).

## Deviations
1. Hand-rolled MCP over axum: **accept.** Small surface (initialize, ping, tools/list, tools/call), tested, fewer dependencies. GET/DELETE get 405 from axum, which is valid for clients that don't use SSE. C1 is not caused by the SDK choice but must be fixed.
2. Sync trait + AtomicBool: **accept.** Cancel is polled every 200 ms. The stdin write and preflight are not cancellable (M1, L3).
3. "builtin" plugins: **accept, with hardening.** The path is reported by the CLI. Plugins could add hooks (disabled by settings) or MCP servers (gate requires exactly one). Also allow-list the exact builtin plugin names seen on 2.1.341 so a change gets noticed.
4. Checkpoint after shortlist only: **accept**, given the PoB job is deterministic, but do not checkpoint LLM-failure fallbacks (H2).
5. claude_path limited to the resolver path: **accept** as an A8 control, but it is broken for `.cmd` (H1).
6. Price snapshot "none": **accept** for now. It must become the real id in the key once prices are wired (M6).

## Positive observations
- `env_clear()` plus a case-insensitive allow-list. The token lives only in the child env; argv carries the literal `${POBAI_MCP_TOKEN}`. `Debug` redacts the token; failure logs carry no token.
- The builder emits every flag unconditionally, and tests assert this. Preflight refuses CLIs that lack a required flag instead of dropping it.
- The init gate is thorough: only MCP tools, required tools present, exactly one connected server, no MCP errors, no skills or slash commands, `dontAsk` mode.
- The MCP gate covers the whole router including the fallback. Bearer is compared in constant time, Host must match exactly, any Origin is rejected (DNS rebinding), revocation is checked before handlers run, and the body limit applies after auth. Submits are validated against enumerated ids with no duplicates; first submit wins. Shutdown joins the thread before anyone reads the context.
- Bounded stream-json line length, idle and wall timeouts, process-group kill plus reap, the usage-limit abort, and fixtures scrubbed of personal data.
- Patch-note file names are sanitized; cache paths are hex-only; JSON writes are atomic.

## Recommended actions (priority)
1. C1: fix the server lifetime, add the >2 s test, re-run the live test.
2. H1: fix the `.cmd` round-trip.
3. H2: stop caching and checkpointing fallbacks.
4. H3: nonce delimiters and Cf/tag stripping.
5. M1/M2: pipe ordering and continuous stderr drain.
6. M3/M4: check Windows env and session dir location in the phase 8 Windows pass.
7. M5–M7, then the Low items.

## Metrics
- Tests: 20/20 pass across the 3 phase 7 suites. Live test not run (per instructions).
- Clippy: 0 warnings in phase 7 code.
- Files >200 LOC: 1 (`claude_session_runner.rs`, 232).

## Unresolved questions
- Does `--setting-sources ""` stop CLAUDE.md loading (user `~/.claude/CLAUDE.md` and parent-dir files)? Not visible in init. Verify live once.
- Was the "verified live once" run made before the current `mcp_http_server::start`? With C1 it cannot pass now.
- Does Claude Code 2.1.341 on Windows start with the current env allow-list (Git Bash lookup)? Check during the phase 8 GUI pass.
