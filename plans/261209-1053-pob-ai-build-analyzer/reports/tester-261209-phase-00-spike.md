# Tester Report: Phase 0 spike (pob-headless-spike)

Date: 2026-12-09. Env: Linux, release build, LuaJIT vendored, PoB src at spike/pob-headless-spike/pob-src/pob (untouched).

## Verdict
PASS. All unit tests, integration runs, fixture comparison and error paths pass. 2 tests added (gap fill). No production behavior changed. 2 minor findings (below).

## 1. Unit tests: `cargo test --release`
- Before: 9 run, 9 pass, 0 fail.
- After adding 3 tests: 12 run, 12 pass, 0 fail, 0 ignored. Repeated 3x: stable. Runtime < 0.01s.
- Added tests (real, no mocks):
  - `spike_cli_args::tests::light_and_heavy_profiles_have_expected_shape`
  - `spike_cli_args::tests::unknown_profile_is_rejected_with_hint`
  - `process_memory_usage::tests::current_process_reports_sane_rss`
- File sizes after: all src/*.rs < 200 LOC (max 178).

## 2. Integration runs (`cargo run --release -q -- ...`)
All exit 0, stdout valid JSON, stderr = PoB log only.

| Run | Exit | Startup ms | Load ms | Peak RSS MB (end) | Code len | code_prefix |
|---|---|---|---|---|---|---|
| light, iters 20 | 0 | 1126 | 440 | 498.5 | 4040 | eNqtW21z2rgT |
| heavy, iters 20, gc-pause 150, ci 1 | 0 | 1110 | 1238 | 487.7 | 5256 | eNrtHNlW47jy |
| fixture sorceress-synthetic-heavy.code.txt, iters 20 | 0 | 1197 | 240 | 511.7 | 5320 | eNrtXEtX27oT |

Checks per report:
- path_agreement max_rel_diff (paths 1, 2, 3a, 3b vs path 1): 0.0 for all, all 3 runs.
- code_roundtrip.max_rel_diff: 0.0 for all 3 runs.
- code_prefix starts with "eN": yes.
- sandbox_denials: `{}` for all.
- attribute_override_probe override_int == alloc_int: 40==40 (light), 56==56 (heavy), 56==56 (fixture).
- memory.end.peak_rss_mb < 700: 498.5, 487.7, 511.7. Pass.
- Fixture base_stats vs `sorceress-synthetic-heavy.expected.json`: 24/24 keys, worst rel diff 0 (threshold 1e-9). Pass. Heavy synthetic run also matches expected 24/24.
- Determinism: 2nd light run gave identical base_stats and identical code string.

Timing (mean ms per eval, 20 iters, light run): path1 onframe 86.1, path2 direct 1.70, path3a misc 1.52, path3b misc-accel 2.93. Heavy run: 115.4 / 8.0 / 3.4 / 6.1. Path 1 is ~50x slower than path 2 on the same toggle.

## 3. Error paths
| Case | Exit | Output |
|---|---|---|
| `--iters x` | 2 | `error: --iters: invalid digit found in string` |
| `--bogus` | 2 | `error: unknown argument: --bogus` |
| `--iters` (no value) | 2 | `error: missing value for --iters` |
| `--fixture` garbage text | 1 | `spike failed: runtime error: spike_probe.lua:85: decode failed: inflate failed: corrupt deflate stream` (Lua traceback follows, no Rust panic) |
| `--fixture` random binary | 1 | `spike failed: stream did not contain valid UTF-8` |
| `--fixture` truncated code | 1 | decode failed (Lua traceback), no panic |
| `--pob /nonexistent` | 1 | `spike failed: No such file or directory (os error 2)` |
| `--fixture /nonexistent` | 1 | `spike failed: No such file or directory (os error 2)` |

No panics in any case. Stdout empty on all error paths.

## Findings
1. Minor: `--profile medium` is validated after PoB startup (about 1s wasted), exits 1, not 2. Should be an arg-parse error (exit 2). Not a bug in behavior, a UX/consistency gap. Not changed (production behavior).
2. Info: every run prints 14 `missing node NNNNN` lines on stderr (PoB tree 0_5 vs node ids used). Does not affect stats (match expected), but worth checking against the pinned tree data.
3. Info: `expected.json` has `gui_verified: false`. Stats are headless-only; GUI cross-check still open.

## Critical issues
None blocking.

## Recommendations / next steps
1. Move `--profile` validation into parse_args (exit 2 before PoB load). Small change, needs approval since it touches CLI semantics.
2. Investigate the 14 "missing node" warnings against the pinned PoE2 tree data.
3. Get GUI verification of expected.json stats (user step, per expected.json note).
4. Consider `parse_args` refactor to take an iterator so arg errors get unit tests (currently untested, needs std::env).

## Unresolved questions
- Are the "missing node" warnings expected for PoB 0_5 tree, or a sign of a version mismatch?
- Should `--profile` bad value be exit 2 (preferred) or stay exit 1?
