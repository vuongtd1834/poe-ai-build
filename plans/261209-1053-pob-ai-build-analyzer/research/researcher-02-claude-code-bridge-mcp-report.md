# Research 02: Claude Code subprocess bridge + Rust MCP server

Sources: code.claude.com/docs/en/cli-reference, /headless, /env-vars, /mcp; github.com/modelcontextprotocol/rust-sdk; docs.rs rmcp. UNVERIFIED = not confirmed in fetched text.

## 1. Isolate `claude -p` from ~/.claude, keep subscription OAuth
- Never `--bare` (bare never reads OAuth/keychain, needs ANTHROPIC_API_KEY).
- Child env: `env_remove("ANTHROPIC_API_KEY")` (it overrides subscription in -p). Never set CLAUDE_CODE_OAUTH_TOKEN. Avoid CLAUDE_CONFIG_DIR (may log out; UNVERIFIED).
- Candidate command:
```
claude -p "<prompt>" \
  --strict-mcp-config --mcp-config '<inline-json>' \
  --setting-sources project,local \
  --tools "" \
  --system-prompt-file <path> \
  --permission-mode dontAsk --permission-prompts none \
  --allowedTools "mcp__pob-ai__*" \
  --model <alias> --max-turns 20 \
  --disable-slash-commands \
  --output-format stream-json --verbose
```
- `--strict-mcp-config`: only `--mcp-config` servers. `--setting-sources` omit `user` → drops ~/.claude/settings.json hooks/plugins (empty value validity UNVERIFIED). `--system-prompt-file` replaces default prompt. `--tools ""` disables built-ins (only MCP remain); `--allowedTools` only pre-approves. `--permission-prompts none` needs v2.1.259+. `--max-budget-usd` = client estimate, not quota.
- Multi-turn: `--input-format stream-json` + `--replay-user-messages` (stdin message shape UNVERIFIED) or `--resume <session_id>`.
- Run with cwd = app data dir (no project .claude).

| Item | Suppress |
|---|---|
| CLAUDE.md (user/project/memory) | `CLAUDE_CODE_DISABLE_CLAUDE_MDS=1` |
| User hooks, plugins | exclude `user` from `--setting-sources` |
| Skills/commands | `--disable-slash-commands`; `CLAUDE_CODE_DISABLE_BUNDLED_SKILLS=1` |
| Auto memory | `CLAUDE_CODE_DISABLE_AUTO_MEMORY=1` |
| Background tasks | `CLAUDE_CODE_DISABLE_BACKGROUND_TASKS=1` |
| .mcp.json | `--strict-mcp-config` |
| Nonessential traffic | `CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC=1` |

## 2. stream-json events
- Exit 0 ok / non-zero fail; flag errors on stderr pre-run; in-run failures (auth) as `result` on stdout. SIGTERM → 143 (turn unrecorded); SIGINT ends turn cleanly.
- `system/init`: model, tools, `mcp_servers[{name,status}]`, `mcp_server_errors[]` (absent if none), plugins, capabilities. Gate: our server connected, no errors.
- `system/api_retry`: attempt, max_retries, retry_delay_ms, error_status, error ∈ {authentication_failed, oauth_org_not_allowed, account_on_hold, billing_error, rate_limit, overloaded, invalid_request, model_not_found, server_error, max_output_tokens, cloud_credential_error, unknown}.
- `system/permission_denied`; `assistant` / `user` (tool_result) with `parent_tool_use_id`; `stream_event` text_delta (with `--include-partial-messages`).
- `result`: total_cost_usd, session_id, permission_denials, optional structured_output. Exact subtype/is_error/usage field names UNVERIFIED → capture real fixture.
- Not logged in: `authentication_failed` / result error + non-zero exit. Preflight auth-status command name UNVERIFIED.
- Usage limit: no dedicated category documented; expect `rate_limit` (429) or result error text. UNVERIFIED.

## 3. Rust MCP server: `rmcp`
- Crate `rmcp` 3.x (3.12.x seen; verify). Features: `server`, `macros`, `transport-streamable-http-server` (Tower service), `transport-io`. Axum separate dep, mount via `route_service`.
- Auth: bearer token axum middleware; bind 127.0.0.1:0; token passed via `${MCP_TOKEN}` expansion in --mcp-config headers (child env). Check rmcp Host/Origin (DNS-rebinding) defaults.
```rust
#[derive(Clone)] struct PobTools;
#[tool_router] impl PobTools {
  #[tool(description = "Start analysis job, returns job_id")]
  fn start_analysis(&self, Parameters(p): Parameters<StartParams>) -> String { /* enqueue */ }
}
#[tool_handler(name = "pob-ai", version = "0.1.0")] impl ServerHandler for PobTools {}
let svc = StreamableHttpService::new(|| Ok(PobTools), LocalSessionManager::default().into(),
  StreamableHttpServerConfig::default().with_json_response(true));
let app = axum::Router::new().route_service("/mcp", svc); // + auth layer
```
- mcp-config: `{"mcpServers":{"pob-ai":{"type":"http","url":"http://127.0.0.1:PORT/mcp","headers":{"Authorization":"Bearer ${MCP_TOKEN}"}}}}` (`type` required).

## 4. Long-running tools
- HTTP: per-request first-byte timer max(60s, tool timeout, MCP_TIMEOUT); idle 5 min (progress resets); MCP_TOOL_TIMEOUT global; startup MCP_TIMEOUT 30s.
- `-p`: no auto-backgrounding by default; backgrounded call result lost; MCP tasks don't survive `-p` exit.
- **Design: start/poll** — `start_*` returns job_id <1s; `get_job_status(job_id)`; `get_job_result(job_id)`. Each call well under 60s. Raise `--max-turns` for polling. Better: keep LLM out of the long loop — app orchestrates long jobs itself, LLM only gets summarized results.

## 5. Pro usage limits
- Rolling 5h window + weekly cap, shared across claude.ai/Code/Desktop; exact numbers not documented (UNVERIFIED). No quota API. Surface: banner on rate_limit/result error; show total_cost_usd as estimate only.

## Unresolved
1. `--setting-sources` empty value valid?
2. Exact `result` fields + usage-limit signal → capture fixture.
3. stdin stream-json message shape.
4. rmcp exact version, header access in tools, Host/Origin guard defaults.
5. Auth-status CLI command name.
