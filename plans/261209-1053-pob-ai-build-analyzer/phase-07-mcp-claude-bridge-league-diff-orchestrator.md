# Phase 7 — Thin MCP server + fail-closed Claude Code bridge + league diff + orchestrator

## Context Links
- [Research 02](./research/researcher-02-claude-code-bridge-mcp-report.md), [Audit](./reports/audit-261209-plan-adversarial-review.md) (A3, A4, A7, A8, A14; ASM10 rejected → keep `--permission-prompts none`, verify)
- [Phase 3](./phase-03-worker-pool-rpc-hardening-and-data-dump.md) (JobEnv, process_tree_guard), [Phase 5](./phase-05-optimizer-and-tiering.md), [Phase 6](./phase-06-calibration-and-tuning.md)
- Next: [Phase 8](./phase-08-ui-ranking-board-and-build-detail.md)

## Overview
- Review fixes (2026-12-10): C1 MCP server early stop, H1 .cmd confirm path, H2 no cache/checkpoint of LLM fallbacks, H3 `<>` escaping + tag chars, M1/M2 pipe threads (claude_child_pipes.rs), M3 env list, M4 session dir under <data>/llm-sessions + ENABLE_TOOL_SEARCH=false, M5 js/data links, M7 isolation-failed submissions discarded; tester bugs (patch-notes file hash, shell-word false positives, bare domains) fixed. Verified by phase 8 reviewer. Open: M6 cache key completeness, L1–L13 (see reports/code-reviewer-261210-phase-07-bridge.md), live re-check of C1 + `--setting-sources ""` vs ~/CLAUDE.md.
- Priority: P1. Status: pending. Effort: 30h (re-estimated). Depends: phase 6. <!-- audit A1 -->
- App owns the job. LLM = 2 short sessions (shortlist ≤ 9 turns, explain ≤ 6). Context goes in the stdin prompt; MCP is thin. Any isolation doubt → fail closed → heuristic fallback. <!-- audit A4 -->

## Key Insights
- Tools: `submit_shortlist`, `submit_explanations`, `get_details` (≤ 1 call/session). Job context (top-60 combos, diff summary, sanitized patch-note excerpt) in prompt, delimited as data. <!-- audit A4 -->
- `Mutex<Option<JobContext>>` + one token per session (no session registry). <!-- audit A4 -->
- Shortlist selects enumerated `comboId`s only (+ validated hints). <!-- audit A4 -->
- After session: revoke token → then read submitted value; first valid submit wins; `source=llm|heuristic` stored. <!-- audit A14 -->

## Requirements
- `LlmBackend` trait (below); `ClaudeCodeBridge`; fake backend for tests; heuristic fallback.
- Child env: `env_clear()` + allow-list {PATH, HOME/USERPROFILE, APPDATA, LOCALAPPDATA, SystemRoot, TEMP/TMP, LANG, CLAUDE_CODE_DISABLE_* isolation vars, POBAI_MCP_TOKEN}. Never forward ANTHROPIC_*, NODE_OPTIONS, *_PROXY, CLAUDE_CONFIG_DIR. <!-- audit A4 -->
- cwd = fresh random temp dir per session, asserted empty of `.claude`/`.mcp.json`, deleted after. <!-- audit A4 -->
- Claude binary: absolute path from PATH entries + known install dirs (never cwd/app dir); user confirms once via native dialog → `claudePath`; prefer `claude.exe`; `.cmd` → `node <cli.js>`. <!-- audit A8 -->
- Model: hardcoded allow-list {sonnet, opus, haiku}, default sonnet. <!-- audit A4 -->
- Timeouts: shortlist 5 min, explain 3 min wall; idle 90 s → kill tree. First `api_retry` with rate_limit|authentication_failed|billing_error → abort `usage_limited` → heuristic. <!-- audit A14 -->
- League diff: baseline = `BASELINE_POB_COMMIT[league]` installed on demand, dumped under its own lease → diff gems/uniques/tree. <!-- audit A3 -->
- Orchestrator: global `JobSlot` (second start → `Busy`); immutable `JobEnv` at Preparing; checkpoint per stage; Resume; degraded handling. <!-- audit A7, A14 -->

## Architecture
```rust
#[async_trait] pub trait LlmBackend: Send + Sync {
  fn id(&self) -> &'static str;
  async fn preflight(&self) -> Result<BackendStatus, AppError>;    // installed, version >= MIN, flags supported
  async fn run_session(&self, req: SessionRequest, tx: mpsc::Sender<LlmEvent>, cancel: CancellationToken)
      -> Result<SessionOutcome, AppError>;  // Llm{not_installed|not_logged_in|usage_limited|isolation_failed|timeout|failed}
}
pub struct SessionRequest { kind: Shortlist|Explain, system_prompt, user_prompt, mcp_url, mcp_token /*redacted Debug*/,
                            max_turns, model: AllowedModel, wall_timeout, idle_timeout }
```
Spawn (builder unit test: never emits a command without isolation flags; missing flag in installed CLI → preflight error, never drop): <!-- audit A4 -->
```
<abs claude> -p --output-format stream-json --verbose --model <allowed> --max-turns <n>
  --strict-mcp-config --mcp-config <inline json, header "Bearer ${POBAI_MCP_TOKEN}">
  --setting-sources <narrowest verified: "" if valid> --settings <session tmp>/settings.json
  --tools "" --allowedTools "mcp__pob-ai__*" --disallowedTools Bash,Edit,Write,Read,WebFetch,WebSearch,Task
  --system-prompt-file <session tmp>/system.md --permission-mode dontAsk --permission-prompts none
  --disable-slash-commands
stdin = prompt; cwd = session tmp; child in process_tree_guard (Job Object / pgid)        # A8
fail-closed on system/init: tools ⊆ {mcp__pob-ai__*}, plugins == [], mcp_servers == [pob-ai connected],
  permissionMode == requested -> else kill before first assistant turn                     # A4
```
MCP server (rmcp streamable HTTP, axum): bind 127.0.0.1:0 per session; auth layer on **whole router** (deny fallback), constant-time bearer, exact Host ∈ {127.0.0.1, localhost, [::1]}:port, reject any Origin; schemars caps (names ≤ 20, items ≤ 15, strings ≤ 2 KB); per-session tool-call cap 12. Shutdown: revoke → abort handlers → forced 2 s; handlers hold `Arc<JobContext>`. Token via `${VAR}` expansion, never on disk (fallback: per-session temp file, user-only ACL, drop guard, startup sweep). <!-- audit A4, A14 -->
Orchestrator:
```
Preparing(JobEnv lease, dump, prices) -> LeagueDiff -> Shortlist(LLM|heuristic) -> Skeleton -> Halving
 -> Optimize(endgame) -> DeriveTiers -> Tier -> Explain(optional, stored separately) -> Done|Degraded|Failed|Cancelled
checkpoint after each stage: <data>/analyses/<jobKey>.partial.json (write_json_atomic); Resume only with same JobEnv
cacheKey = hash(league, pob commit, class, profile, engineVersion, WEIGHTS/TIERS/CONFIG_PRESET/TEMPLATES versions,
                price snapshot id, shortlist source+model, patch-notes hash, max_evals)   # degraded never cached
timeouts on monotonic clock; large jump = pause (not timeout)                              # A14
```

## Related Code Files
Create:
- `/home/vuongtd/Projects/Personal/pob-ai/src-tauri/src/llm/{llm_backend_trait.rs,claude_command_builder.rs,claude_code_bridge.rs,claude_binary_resolver.rs,stream_json_parser.rs,claude_preflight.rs,isolation_init_check.rs,untrusted_text.rs,explanation_validator.rs}`, `llm/prompts/{shortlist-system.md,explain-system.md}`
- `/home/vuongtd/Projects/Personal/pob-ai/src-tauri/src/mcp_server/{mod.rs,mcp_http_server.rs,mcp_auth_layer.rs,pob_tool_router.rs,tool_params.rs}` (no session_registry) <!-- audit A4 -->
- `/home/vuongtd/Projects/Personal/pob-ai/src-tauri/src/league/{mod.rs,data_diff.rs,diff_summary.rs,patch_notes_store.rs}`
- `/home/vuongtd/Projects/Personal/pob-ai/src-tauri/src/analysis/{mod.rs,analysis_job.rs,analysis_orchestrator.rs,job_slot.rs,analysis_checkpoint.rs,analysis_cache.rs,analysis_events.rs,ranking_types.rs}`
- `/home/vuongtd/Projects/Personal/pob-ai/src-tauri/src/commands/{analysis_commands.rs,llm_commands.rs}` (start, cancel, resume, explain_only, get_result, list_cached; preflight, confirm_claude_path)
- Tests: `/home/vuongtd/Projects/Personal/pob-ai/src-tauri/tests/{claude_command_builder_tests.rs,child_env_allowlist_tests.rs,isolation_init_check_tests.rs,stream_json_parser_fixture_tests.rs,fixture_scrubber_tests.rs,mcp_auth_layer_tests.rs,mcp_tools_http_tests.rs,untrusted_text_tests.rs,data_diff_tests.rs,orchestrator_fake_backend_tests.rs,analysis_checkpoint_tests.rs}`
- `/home/vuongtd/Projects/Personal/pob-ai/src-tauri/tests/fixtures/claude/{session-ok,not-logged-in,rate-limited,mcp-failed,isolation-violation}.jsonl`
Modify: `/home/vuongtd/Projects/Personal/pob-ai/src-tauri/Cargo.toml` (+ rmcp pinned exact, axum, async-trait, tokio-util, schemars, getrandom, subtle, tempfile), `lib.rs`, `commands/league_commands.rs`

## Implementation Steps
1. Verify rmcp version/API (docs-seeker); verify every CLI flag + `--settings` keys + `${VAR}` header expansion + `--setting-sources ""` on installed CLI; set `MIN_CLAUDE_VERSION`. <!-- audit A4 -->
2. Capture real stream-json fixtures; scrubber test asserts no UUID/email//home//C:\Users\/org-account keys. <!-- audit A3 -->
3. Binary resolver + native-dialog confirm; command builder + env allow-list + tests. <!-- audit A4, A8 -->
4. Parser + `isolation_init_check` (fail closed) + timeouts/idle/usage-limit abort. <!-- audit A4, A14 -->
5. MCP server: auth on whole router, Host/Origin, caps, call cap, shutdown order; HTTP tests (401/403, oversize, cap). <!-- audit A4, A14 -->
6. `untrusted_text.rs` (strip control/bidi/zero-width, cap, delimit) for patch notes/PoB/ninja strings; `explanation_validator.rs` (length, strip URLs/shell-like/PoB-code-like). <!-- audit A4 -->
7. League diff on baseline lease + summary + patch notes store (cap 50 KB). <!-- audit A3 -->
8. Orchestrator: JobSlot, JobEnv, checkpoints/resume, cache key, degraded, explain-only re-run. <!-- audit A7, A14 -->
9. Fake backend + orchestrator tests: happy, LLM fail → heuristic, isolation violation → heuristic, cancel, resume, Busy, cache hit.

## Todo List
- [ ] Verify flags/rmcp; MIN_CLAUDE_VERSION <!-- audit A4 -->
- [ ] Fixtures + scrubber test <!-- audit A3 -->
- [ ] Resolver + confirm + builder + env allow-list <!-- audit A4, A8 -->
- [ ] Fail-closed init check, timeouts, usage-limit abort <!-- audit A4, A14 -->
- [ ] Thin MCP (3 tools, caps, Host/Origin, shutdown order) <!-- audit A4, A14 -->
- [ ] Untrusted text + explanation validation <!-- audit A4 -->
- [ ] League diff on pinned baseline <!-- audit A3 -->
- [ ] Orchestrator: JobSlot, JobEnv, checkpoint/resume, cache key, degraded <!-- audit A7, A14 -->
- [ ] Explain-only re-run <!-- audit A14 -->
- [ ] Fake-backend tests

## Success Criteria
- Manual: real session submits valid shortlist ≤ 9 turns; init shows only pob-ai tools, no plugins; a user hook in `~/.claude/settings.json` does not fire.
- Isolation violation fixture → session killed before first assistant turn, heuristic used.
- Cancel/kill app during shortlist → no `claude`/`node` process remains. <!-- audit A8 -->
- All tests offline.

## Risk Assessment
- CLI flag drift → min version + preflight error with upgrade hint; never silent drop.
- `--setting-sources ""` invalid → narrowest verified alternative documented; init check still gates.
- Pro usage limit → immediate abort to heuristic (no retry loops).

## Security Considerations
- No credential handling; env allow-list; fresh temp cwd; fail-closed init; thin capped MCP; per-session token never on disk; untrusted text sanitized and delimited; outputs validated server-side. <!-- audit A4 -->

## Next Steps
- [Phase 8](./phase-08-ui-ranking-board-and-build-detail.md) UI wiring.
