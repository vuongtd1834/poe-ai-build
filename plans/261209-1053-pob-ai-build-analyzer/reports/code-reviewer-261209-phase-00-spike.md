# Code Review: Phase 0 spike (pob-headless-spike)

## Scope
- Files: spike/pob-headless-spike/{Cargo.toml,README.md,src/*.rs (6),lua/*.lua (4)}, .github/workflows/spike-windows.yml, .gitignore (~1.1k LOC)
- Spec: phase-00-spike-go-no-go.md, audit A2/A3/A10/A12/A15
- Verification: `cargo test --release` 12/12 pass; `clippy --all-targets` clean; spike run light+heavy on Linux (iters 2-3);
  scratch harness (in scratchpad, includes the real `lua_restricted_stdlib.rs` + `lua_host_functions.rs` + prelude) ran escape probes; action SHAs checked with `git ls-remote`.
- Note: src files were being edited while the review ran (tests were added to process_memory_usage/spike_cli_args); findings were re-checked against the current code at 12:34.

## Score: 6/10
The spike does its job: PoB loads, calcs, round-trips codes, needs zero sandbox denials, heavy profile peaks at 494 MB RSS.
But the A2 sandbox, which Phase 1 will reuse, has 3 confirmed escapes. All 3 are cheap to fix.

## Critical (all reproduced with the harness)
C1. **The path policy can be switched off from Lua.** `sandbox_prelude.lua:6` stores `local host = __host`, then calls
   `host.path_allowed(...)` at call time (lines 42, 62, 86, 90). `__host` is a global, mutable table.
   Probe: `__host.path_allowed=function() return true end; io.open(OUTSIDE,'w')` → result "WROTE OUTSIDE" (file created outside the roots).
   Fix: copy each function into a local first (`local path_allowed, log = __host.path_allowed, __host.log`). Pass host fns to the prelude/bridge
   as chunk args, or `__host = nil` once the bridge has taken what it needs. Better still: do the check and the open in Rust.
C2. **Bytecode loads through `loadstring`.** The `loadstring` wrapper (prelude:30-33) only looks at string chunks. It calls
   `raw_loadstring(s, name)` without a mode. LuaJIT `loadstring` == `load` (lib_base.c:447), so a reader function or a
   `string.buffer` passes with mode NULL ("bt"). Probes: `loadstring(function() ... return BC end)` → "BYTECODE RAN";
   `loadstring(require'string.buffer'.new():put(BC))` → "BYTECODE RAN". Bytecode is the classic LuaJIT memory-corruption escape.
   Fix: `function loadstring(s, name) return load(s, name) end` (load already forces "t"). Add a reader-fn test case.
C3. **`require` skips the text-only rule and the path policy.** The Lua searcher uses C `luaL_loadfile` (lib_package.c:376 → mode NULL),
   so it reads files directly without going through `loadfile`/`io.open`. `package.path` can be changed and the user dir can be written.
   Probe: write BC to `USER/evil.lua` via the allowed io.open, set `package.path=USER..'/?.lua'`, `require'evil'` → "true BYTECODE RAN".
   Fix: replace `package.loaders[2]` with a Lua searcher that uses the sandboxed `loadfile` and a `package_path` held in an upvalue (ignore
   later changes to `package.path`). Contract test: bytecode via require fails.

## High
H1. **`jit.util`, `jit.profile` and `string.buffer` can still be loaded via `package.preload`.** LuaJIT pre-registers them (lib_jit.c:763-767,
   lib_string.c:686). The prelude only clears `package.loaded[...]`, and the test only checks the global `jit.util == nil`.
   Probe: `require'jit.util'` → ok and `funcinfo` is a function. This exposes internals and addresses, and string.buffer enabled C2.
   Fix: `package.preload["jit.util"]=nil` (and the same for jit.profile and string.buffer, unless PoB needs one). Test with `pcall(require, ...)`.
H2. **The Windows unit tests will fail, and the spike runs will never start.** `lua_restricted_stdlib.rs:118,125` put `root.display()` into
   Lua string literals. On Windows, `temp_dir().canonicalize()` returns `\\?\C:\Users\...`. LuaJIT treats `\C`/`\U` as an error
   (lj_lex.c:260-270, "invalid escape sequence"), so `.unwrap()` panics. The "Unit tests" step fails, so the "Spike runs" step never runs (A12 "Same results on Windows").
   Fix: use `lua_path(&root)` in the tests, or pass the paths in as Lua globals or args instead of formatting them into the source.
H3. **The 3-path cross-check proves nothing (A12).** In both the light and heavy runs, the bench node changed **none** of the 24 picked
   stats: every path's stats == `base_stats`, so a path that ignored `addNodes` would still report `max_rel_diff=0`. In addition,
   `max_relative_diff` only compares keys present in both sets, and paths 2/3 have no `FullDPS` (path 1 does). That gap is silently skipped.
   Fix: pick a bench node whose allocation changes at least one picked stat (assert delta vs base != 0). Report the keys that differ between sets.
H4. **Path 1 does not undo its change when the bench path is longer than one node (A12 state integrity).** `AllocNode` allocates the whole `node.path`. `DeallocNode` frees only
   `node.depends` (downstream nodes; PassiveSpec.lua:1063-1074). So the intermediate path nodes stay allocated after the first call, and later calls
   time a 1-node delta while the base build stays changed for path 2/3 and the attribute probes. This did not trigger here (path_len=1 in both
   runs), but GUI fixtures may hit it. `attribute_override_probe` has the same problem, and it also compares override(node only) with alloc(full path).
   Fix: snapshot `allocNodes` and `hashOverrides` before the change and restore them exactly. Assert that `CountAllocNodes` and a stats fingerprint match after each path.

## Medium
M1. In the CI step "Spike runs" (pwsh, 3 `cargo run` lines), the runner checks only the final `$LASTEXITCODE`. A failure in run 1 or 2 is hidden.
    Add `if ($LASTEXITCODE) { exit $LASTEXITCODE }` after each line, or set `$PSNativeCommandUseErrorActionPreference = $true`.
M2. `MAX_INFLATE_BYTES` = 64 MiB, but A3 says "inflate output <= 8MB everywhere". Lower it, or record the exception.
M3. The temp userPath is predictable (`/tmp/pob-headless-spike-{pid}`), created 0775 by default, and never deleted (10+ leftover dirs seen after
    the review runs). On a shared temp dir, someone could create that path first as a symlink, and canonicalize would then move the write root.
    Phase 1: use a random 0700 TempDir per worker, removed on drop.
M4. CI pins the codeload zip SHA-256, but GitHub does not guarantee archive bytes stay stable (risk of flaky failures). The README records the
    manifest.xml SHA-256, but CI never checks it. A3 asks for per-file sha1 checks against the verified manifest. Fine for the spike; required in Phase 2.
M5. The path 3a label says "base pass once", but the plain call runs a full `initEnv(build,...)+perform` with no cache reuse (Calcs.lua:132-135),
    so it is effectively path 2. Only 3b (`fastCalcOptions={}`) reuses the env and DBs. Results 2.0 vs 2.0 ms match this; fix the label/comment.
    Path 1 does two full OnFrame recalcs per eval (176-273 ms vs 2-9 ms). Keep that in mind when reading the GO numbers.

## Low
- NUL in a path: Rust sees `..\0` as a normal component, but C `fopen` cuts the string at the NUL. `io.open(USER..'/..\0','r')` opens the
  parent directory (verified; only a directory handle, no content). Reject `\0`. Open the canonical resolved path, not the caller's string (TOCTOU hardening).
- `--iters 0` panics: `bench_path` indexes `samples[0]` on an empty vec (eval_path_benchmark.rs:54). Validate `iters >= 1`.
- NaN or inf stats are silently skipped by `max_relative_diff` (NaN `>` is false, inf-inf = NaN).
- `__host.inflate/deflate` raise an error on wrong argument types (e.g. `Deflate(data, 1)`) instead of returning `nil, err`. Minor, but differs from A10.
- `lua_path` turns `\\?\UNC\srv\share` into `UNC/srv/share` (broken). Handle `//?/UNC/` → `//`.
- The `process_memory_usage` test asserts rss > 0, so it fails on macOS (the fallback returns 0). Gate it with cfg.
- The `lua-utf8` → `string` alias has no `utf8.next` (EditControl.lua:555/569, keyboard only; headless OK). Note this for Phase 1.
- The report JSON includes the full build code. README `> report.json` writes into a directory that is not gitignored.
- The spec says `vendor/` but the code uses `pob-src/` (works around the hook). Update the spec/README wording so they agree.

## Positive
- Pinned action SHAs match the tags (checkout v7.0.1 = 3d3c42e5..., upload-artifact v7.0.2 = cf430e03...). `contents: read`,
  `persist-credentials: false`, dispatch only, no caches, `--locked`, zip hash checked before extract.
- mlua safe mode replaces C searchers 3/4 and loadlib. ffi/debug are never opened. string.dump is nil (it lives in the shared string metatable `__index`, so it is gone there too).
  `load` forces "t". `loadfile` is text-only and keeps line numbers via the `#` → `--` trick. os/io are rebuilt as allow-lists. getenv is hermetic.
- A15 is correct as written: the PLoadModule wrapper sets devMode=false after Launch.lua:63 and before Main.Init (Launch.lua:73-76, Main.lua:82).
  CheckForUpdate is a no-op. promptMsg → error instead of io.read. CI is passed in explicitly. `sandbox_denials` is empty, so PoB needs no extra permissions.
- A10: zlib/gzip are auto-detected. The `take(MAX+1)` bomb guard is correct. Truncated or corrupt streams error out (flate2 zio.rs:196-208). Level 9. `nil, err` on bad data.
- All Rust files are under 200 LOC. Errors propagate via `?`, there is no `unwrap` in runtime paths except `--iters 0`, and the unsafe Windows FFI block is small with a SAFETY comment.

## Recommended actions (priority)
1. Fix C1-C3 + H1 in the prelude. Add contract tests: `__host` tamper, loadstring reader/buffer, require bytecode, preload modules.
2. Fix H2 (Windows test literals) before dispatching the workflow. Fix M1 in the same edit.
3. Fix H3/H4: pick a bench node that changes stats, restore state exactly, check a fingerprint after each path. Then re-run the benchmark.
4. M2/M3 when lifting into Phase 1.

## Unresolved questions
- Windows run not executed here; H2 was found by reading the code and the LuaJIT lexer source.
- Is the 2 ms path 2 vs 88 ms per OnFrame recalc gap real for GUI fixtures (likely BuildOutput extras: CALCS env, FullDPS)? Re-check once H3 is fixed.
