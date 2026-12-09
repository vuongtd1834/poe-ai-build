# Audit 2026-12-09 — adversarial review (4 lenses), user decision: APPLY ALL accepted

15 accepted (8 Critical, 7 High), 1 rejected. Lenses: Security (SEC), Assumption (ASM), Failure (FM), Scope (SC).

## Accepted

### A1 [C] Re-estimate + vertical slice + trims (SC1,2,3,10)
- Split Phase 0 → **0a GO/NO-GO (~8h)**: load PoB in mlua, calc 1 GUI-matched fixture ±1%, export/re-import code, ms/eval (3 calc paths, see A12), Windows run. Data map / mutation probes move just-in-time into slice.
- New phase after 0a: **Vertical slice (~20–25h)**: single worker (no pool), vendored/manual PoB dir, hardcoded ComboSpec for 1 class, skeleton (tree+gems+static rare template), 1 greedy loop endgame only, heuristic shortlist (llmMode=off first), prints PoB code importable in GUI. Generalize after.
- Phase 3 ~50h, Phase 5 ~30h, add explicit calibration/tuning ~15–20h. Total ≈ 190–210h.
- Trim: settings v1 = language, league, Claude path (confirmed via native dialog), LLM on/off; weights const in `scoring_profiles.rs`; release = portable zip only; smoke ≈ 6–8 items (install, PoB download, LLM-off run, Claude run, copy-code import, cancel, kill-app-mid-run leaves no children); docs = README + system-architecture (+ code-standards).
- Solo dev: drop "parallelization" framing; sequential order with slice first.

### A2 [C] Lua sandbox before any PoB code (SEC1)
- `Lua::new_with(StdLib::{BASE,TABLE,STRING,MATH,BIT,...} minus FFI/DEBUG/JIT/PACKAGE C loaders)` (verify mlua LuaJIT StdLib flags). Apply BEFORE Launch.lua.
- `io.open` → Rust shim: read-only, canonical path under PoB root; writes only per-worker scratch dir. `os` → clock/time/date only. Text chunks only, remove `string.dump`, `loadstring` of binary.
- Contract test: each escape primitive errors. Spike 0a confirms what PoB headless actually needs (io write? debug? jit?).
- OS-level sandbox (Landlock/restricted token): REJECTED part — overkill personal app.

### A3 [C] Supply chain + CI + secrets (SEC2,7,8,9; SC7; SC8a)
- Pin `PINNED_POB_COMMIT` (40-char SHA) + embedded SHA-256 of its manifest.xml; download single codeload zip of that commit; extract; verify per-file sha1 vs verified manifest. Hard-code base URL (ignore manifest `<Source url>`). Validate version `^\d+(\.\d+){1,3}$`; canonicalize every write path under `<data>/pob/`. New PoB = app update with new pin. Cut: tags API/ref picker, reuse-by-sha1, resumable, LRU, `pobRef` setting.
- **Drop `pobCustomDir` in v1** (unsandboxed exec surface).
- League diff baseline: pin `BASELINE_POB_COMMIT` per league const, download on demand (fixes empty diff on fresh install).
- Decode caps: inflate output ≤ 8MB everywhere; `pob_decode_preview` debug-only.
- CI: `permissions: contents: read`, `persist-credentials: false`; golden tests job without token; release doesn't restore test caches; re-verify cached PoB vs embedded hash.
- Fixture scrubber test (UUID, email, /home/, C:\Users\, org/account keys); log layer redacts Authorization / token vars; never log spawn env/args.

### A4 [C] Claude/MCP boundary fail-closed (SEC3,4,5,6,10; SC8b)
- Child env: `env_clear()` + allow-list (PATH, HOME/USERPROFILE, APPDATA/LOCALAPPDATA, SystemRoot, TEMP/TMP, LANG, isolation vars, MCP token var). Test: ANTHROPIC_BASE_URL/AUTH_TOKEN/API_KEY, NODE_OPTIONS, *_PROXY, CLAUDE_CONFIG_DIR never forwarded.
- cwd = fresh random temp dir per session, deleted after; assert no `.claude`/`.mcp.json`. Prefer narrowest `--setting-sources` verified (empty or none) + `--settings <app-generated file>`; NOT project,local from app-writable dir.
- Fail closed: parse `system/init`; require tools ⊆ {mcp__pob-ai__*}, plugins empty, mcp_servers == [pob-ai] connected, permission mode as requested → else kill before first assistant turn. Add `--disallowedTools Bash,Edit,Write,Read,WebFetch,WebSearch,Task`. Missing required flag in installed CLI → preflight error (min version), never drop flag. Builder unit test: never emits command without isolation flags.
- `llmModel` allow-list (sonnet|opus|haiku|verified ids) or hardcode.
- Thin MCP: put job context (top-60 combos, diff summary) in stdin prompt; tools = `submit_shortlist`, `submit_explanations`, ≤1 `get_details`. One token per app run (or per session), `Mutex<Option<JobContext>>` instead of registry. Auth layer on whole router (deny fallback), exact Host match (127.0.0.1/localhost/[::1] with port), reject Origin; schemars caps (names ≤20, items ≤15, strings ≤2KB); per-session tool-call cap.
- Untrusted text (patch notes, PoB strings, ninja names): strip control/bidi/zero-width, delimit as data, cap sizes. Validate explanations server-side (length, strip URLs/shell-like strings/PoB-code-like). UI label "AI-generated, may be wrong". Shortlist only selects enumerated combo ids.
- Token: prefer `${VAR}` header expansion; never on disk; if fallback needed → per-session temp dir, user-only ACL on Windows, drop guard + startup sweep.

### A5 [C] PoE2 attribute nodes (ASM1)
- `alloc` op gains `attr: str|dex|int` (or `set_attribute_nodes` op) → PoB `SwitchAttributeNode`, saved as `<AttributeOverride>`. Dump `isAttribute`. Attribute solver after pathing: sum gem+item+weapon reqs per tier, assign attribute nodes to cover deficit. Halving: don't prune on AttrReqUnmet before one deficit-fix pass. Spike 0a/slice verifies.
- Ref: PoB-PoE2 `src/Classes/PassiveSpec.lua` ~228–236, 353–364, 1023–1025.

### A6 [C] Score math (ASM2)
- Optimizer accept: `s - cur > min_gain_abs` (e.g. 0.005 ≈ 0.5% on log scale). Tier gap guard additive: `best - score > ln(2)·Σw` → cap. Drop `ref` normalization (or fixed per-version const). Tests with negative scores via fake evaluator.

### A7 [C] JobEnv pinning (FM1)
- At Preparing: immutable `JobEnv {pob_root, pob_version, dump_path, settings snapshot, config preset version, max_evals}`; pool spawns only with it; worker ready banner reports pobVersion, mismatch → reject. Install/prune disabled while job runs (UI + command returns Busy). Prune only non-leased dirs; state.json written before prune; startup self-heal (current missing → previous → pinned).

### A8 [C] Process-tree cleanup (FM2, SEC6)
- Windows: all children (workers, claude chain) in Job Object `KILL_ON_JOB_CLOSE` (+ optional per-worker memory limit). Unix: process group/setsid, kill group, Linux `PR_SET_PDEATHSIG`. Worker watchdog thread polls parent PID → exit.
- Resolve `claude` absolute path from PATH entries + known install locations only (never cwd/app dir); show + user confirms once; prefer `claude.exe`; for `.cmd` resolve to `node <cli.js>`. Smoke: kill app in Task Manager mid-run / cancel during shortlist → no worker/node left.

### A9 [H] PoB Config + DPS source (ASM3)
- Explicit config preset per profile × tier: enemy type (boss/pinnacle/normal), enemy level, charges, small set of standard-uptime conditions; versioned in `engineVersion`; shown in UI. `set_skill_group` gets `includeInFullDPS`, always true for main group. StatsSummary DPS source by archetype (hit / DoT / minion `output.Minion.*`). Spike dumps keys.
- Ref: `src/Modules/ConfigOptions.lua` 1982/1978/113/815/821; `Calcs.lua` 314/414/539.

### A10 [H] zlib, not raw deflate (ASM4)
- `Inflate`: zlib/gzip auto-detect (`ZlibDecoder`/`GzDecoder`); `Deflate(data,isGzip)`: `ZlibEncoder` L9 or `GzEncoder`; return `nil, err` on failure. Fixture: real GUI-exported code (starts `eN`). Ref `src/_SimpleGraphic.def.lua` 401–411.

### A11 [H] Support compatibility via PoB logic (ASM5)
- Dump `skillTypes` + require/add/exclude exprs, or precompute compat matrix in Lua at dump time using PoB's own matching. Enforce PoE2 one-copy-per-support across groups. `stats_summary.lua` warns when socketed support doesn't apply.

### A12 [H] Eval cost + worker state integrity (ASM6, SC4, FM3)
- Spike benchmarks 3 paths: OnFrame/buildFlag, direct `calcs.perform` on initEnv, `calcs.getMiscCalculator` with overrides (addNodes/removeNodes/repItem). "Eval" unit = end-to-end incl revert + re-sync. GO bar on end-to-end cost; budget per profile or score 4 profiles from one trace.
- try_ops: inverse only for alloc/dealloc; other moves → snapshot reload (base XML kept in Lua). Transactional: error mid-apply → worker reloads snapshot / marks dirty. Delete items added by item ops.
- Worker generation id; base hash per (slot, generation). Release-mode periodic fingerprint check (every ~50 calls). Response id mismatch → kill worker. Lua `io.write`/`io.stdout` redirected (`io.output(io.stderr)`), consider dedicated pipe.

### A13 [H] Items / tiers simplification + prices (SC5,6; ASM9)
- Static rare template table `(slot, defence archetype, tier) -> [literal mod lines]` verified once in GUI; drop `mod_tier_filter.rs`, mods from dump, rare-mod-swap & weapon-base-swap moves.
- Optimize **endgame only**; derive league start/mid/mirror deterministically (trim lowest-value leaves to point budget, lower gem levels, swap template tier, drop uniques over cap) → eval once each; deficit-fix only league start (gates rank). v1 moves: tree swap/add, support swap, deficit fix.
- poe.ninja PoE2 unique-price endpoint check moved before phase 3 (design input). Price unknown → allowed with "price unknown" badge (not excluded); optional curated cheap-unique list. Validation panel out of v1 unless builds endpoint confirmed (protobuf).

### A14 [H] Failure policy (FM4,5,6,7,8,9,10)
- Timeout per RPC method (dump_data ≥300s). Per-job poisoned candidate set (op hash). Circuit breaker: K startup failures/crashes in M min → fail job `AppError::Pob{startup_failed}`, backoff between spawns. Memory cap via Job Object/RLIMIT_AS (verify mlua memory limit under LuaJIT).
- Checkpoint after each stage (`write_json_atomic` `<jobKey>.partial.json`: shortlist + source, skeleton scores, survivors, finished results); offer Resume on same JobEnv; timeouts on monotonic clock, treat long jump as pause.
- Failed eval → retry once on another worker; failed ≠ invalid; result `status: complete|degraded{failedCombos}`; failed combos excluded from percentile base, banner; degraded not written to main cache key; fail job if > X% fail.
- Claude: session wall-clock (shortlist 5 min, explain 3 min) + idle 90s → kill tree; first `api_retry` with rate_limit/authentication_failed/billing_error → abort `usage_limited` → heuristic fallback. Revoke token first then read submitted value; first valid submit wins; store `source=llm|heuristic`. Explanations stored separately + "Explain only" re-run.
- Cache key = hash(league, pob commit, class, profile, engineVersion, weights const version, tiers const, price snapshot id, shortlist source+model, patch-notes hash, max_evals used). Show cache age.
- MCP shutdown order: revoke → abort handlers → forced shutdown 2s. Handlers hold Arc<JobContext>.
- Global `JobSlot` → second start `AppError::Busy`; single-flight dump; all caches via `write_json_atomic`; install mutex; rename with retry.

### A15 [H] Hermetic worker + release-exe test (ASM7,8)
- Worker `env_clear()` + allow-list; set `CI` explicitly & identically in app and tests (record in fixtures); force `launch.devMode=false` or write manifest with branch/platform; per-worker temp userPath; replace startup `io.read` prompt path with error response; version dir read-only after verify.
- `--pob-worker` branch = first statement in `main()` before plugin/logger init; Windows CI builds real Tauri exe `--release` and runs worker integration test against it (GUI subsystem + piped stdio); Defender scan of artifact in release workflow.
- Refs: `src/Launch.lua` ~47–64, `Main.lua` 82–84/123/313–315/370–373, `HeadlessWrapper.lua` 40, 47–51.

## Rejected
- ASM10 "`--permission-prompts` flag doesn't exist": official headless doc (code.claude.com/docs/en/headless) documents `--permission-prompts none` (v2.1.259+); also `permissions.denyInsteadOfPrompting` setting. Keep: 5A verifies via real fixture; if unsupported in installed version → preflight error (A4), never silent drop.
- SEC1 OS-level sandbox part (Landlock/seccomp/restricted token) — overkill for personal app; Lua-level env + Job Object suffice v1.
