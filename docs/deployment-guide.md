# pob-ai Deployment Guide

Covers local development, CI, and the Windows portable release. The end-user quick start and the release smoke checklist are in the root [README](../README.md).

## Prerequisites

| Tool | Version | Notes |
|---|---|---|
| Rust | 1.91.0 (CI pin) | `rustup toolchain install 1.91.0 --component rustfmt,clippy` |
| Node.js | 22 | CI uses Node 22 |
| pnpm | 10 | `pnpm install --frozen-lockfile` |
| Claude Code CLI | 2.1.259 or newer | Optional. Needed only for LLM shortlists and explanations |
| WebView2 | current | Windows runtime for the Tauri window (preinstalled on current Windows) |

LuaJIT is vendored; no system Lua is needed. Linux needs the Tauri GTK/WebKit packages (listed in `ci.yml`).

## PoB-PoE2 Source

| Context | How |
|---|---|
| End user | The app downloads the pinned commit (v0.24.0, `473b801a0c64ab8d735f92077334e49134c4c8c5`) from the in-app PoB install button. It verifies the zip and manifest SHA-256 and per-file SHA-1 before use |
| CI | `scripts/fetch-pob-source-for-ci.sh <dir>` fetches and verifies the same pin and prints `POB_SRC_DIR=...` for later steps |
| Local tests | Set `POB_SRC_DIR` to a checkout that contains `src/Launch.lua`. Without it, PoB-dependent tests print `SKIP` and pass, so check the output |

`POB_SRC_DIR` and `--pob` are dev and test inputs only. They are never user settings.

## Development

```sh
pnpm install
pnpm tauri dev                      # desktop app with Vite dev server
pnpm lint && pnpm typecheck && pnpm test

cd src-tauri
cargo clippy --all-targets --locked -- -D warnings
cargo fmt --check
POB_SRC_DIR=/path/to/pob cargo test --release --locked
```

Static checks that CI also runs:
- `scripts/check-anti-ban-rules.sh`: forbidden input-hook and process-memory APIs, credential names, remote CSP hosts, http/shell/fs capabilities.

### Vertical slice CLI (phase 1 tool, still built)

```bash
cd src-tauri
cargo run --release --example vertical_slice_cli -- --pob /path/to/pob --top 3 [--bench]
```

| Flag | Meaning |
|---|---|
| `--pob DIR` | PoB root (or set `POB_SRC_DIR`; dev and test only) |
| `--top N` | Shortlisted combos to run (default 3) |
| `--bench` | Add fast and snapshot timings for the first build |
| `--class`, `--profile`, `--combo Ascendancy:Skill`, `--max-evals N`, `--show-log` | Optional |

Output is JSON on stdout (stats and PoB code per combo). Logs and errors go to stderr. Import the `code` value into PoB-PoE2 to compare stats.

## CI

| Workflow | Trigger | What it runs |
|---|---|---|
| `.github/workflows/ci.yml` | push, pull request | Linux: lint, typecheck, anti-ban check, UI tests, build, `cargo fmt --check`, clippy with `-D warnings`, `cargo test --release --locked`. Windows: `pnpm tauri build --no-bundle`, clippy, release exe as PoB worker, full test suite |
| `.github/workflows/release-windows.yml` | tag `v*` | Release exe, portable zip, Defender scan, draft GitHub release |
| `.github/workflows/spike-windows.yml` | manual dispatch | Phase 0 spike (kept until Phase 0 final GO) |

All workflows use `permissions: contents: read`, `persist-credentials: false`, and actions pinned by commit SHA.

## Release

1. Bump the app version in the Cargo and Tauri manifests (keep them in sync) and add the release entry to the [project changelog](./project-changelog.md).
2. Tag: `git tag v0.1.0 && git push origin v0.1.0` (after CI is green on `main`).
3. `release-windows.yml` builds `pob-ai.exe` with `pnpm tauri build --no-bundle`, zips it as `pob-ai-<version>-windows-x64-portable.zip`, and runs Windows Defender (`MpCmdRun`). A threat or scan failure stops the job.
4. The job creates a draft GitHub release with the zip only. No NSIS or MSI installer is produced.
5. Run the Windows smoke checklist in the [README](../README.md). Record PASS or FAIL for each item.
6. Publish the draft.

Release jobs do not restore test caches.

## Runtime Data and Cleanup

| Item | Location | Notes |
|---|---|---|
| App data | OS app-data dir, `pob-ai/` | `settings.json`, `pob/`, `analyses/`, `patch-notes/`, `llm-sessions/` (system architecture section 2) |
| Worker scratch dirs | OS temp dir, `pob-worker-<pid>-<nanos>` | Parent-owned, 0700 on Unix, removed on drop |
| LLM session dirs | `<data>/llm-sessions/` | Fresh per session, removed after each session |
| Spike checkout | `spike/pob-headless-spike/pob-src/` | Gitignored, dev only |

Worker processes are contained: Unix process groups, Windows Job Object with kill-on-close (system architecture section 9).

## Known Limits
- Windows run of the worker and the Claude bridge is pending (Job Object, scratch dir ACL, `.cmd` shim, UNC paths).
- PoB is not bundled. First run needs internet access to fetch the pinned commit.
- Claude sessions use the user's CLI login and count toward the user's plan usage.

## Related
- [Root README](../README.md)
- [System architecture](./system-architecture.md)
- [Code standards](./code-standards.md)
- [Development roadmap](./development-roadmap.md)
