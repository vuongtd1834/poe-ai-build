# pob-ai Deployment Guide

Dev run only. Packaging, portable release, and Windows CI arrive in phase 9.

## Prerequisites
- Rust toolchain (stable, release build). LuaJIT is vendored; no system Lua needed.
- PoB-PoE2 source, pinned: v0.24.0, commit `473b801a0c64ab8d735f92077334e49134c4c8c5`.
  Fetch steps and hash checks: [spike README](../spike/pob-headless-spike/README.md). The checkout lands in `spike/pob-headless-spike/pob-src/pob/` (gitignored). The `--pob` dir must contain `src/Launch.lua`.

## Run Tests

```bash
cd src-tauri && cargo test --release
```

PoB-dependent tests use `POB_SRC_DIR` if set, else the spike checkout. Without PoB they print `SKIP` and pass, so check the output.

## Run the Vertical Slice

```bash
cd src-tauri
cargo run --release --example vertical_slice_cli -- --pob ../spike/pob-headless-spike/pob-src/pob --top 3 [--bench]
```

| Flag | Meaning |
|---|---|
| `--pob DIR` | PoB root (or set `POB_SRC_DIR`; dev/test only) |
| `--top N` | Shortlisted combos to run (default 3) |
| `--bench` | Add fast and snapshot timings for the first build |
| `--class`, `--profile`, `--combo Ascendancy:Skill`, `--max-evals N`, `--show-log` | Optional |

Output: JSON on stdout (stats, PoB code per combo). Logs and errors on stderr. Import the `code` value into PoB-PoE2 (GUI) to compare stats.

## Notes
- Runs one worker child process per invocation. No pool yet.
- Scratch dirs are created under the OS temp dir and removed on exit.
- Windows: not yet verified for the worker (phase 0/1 open item).

## Related
- [System architecture](./system-architecture.md)
- [Development roadmap](./development-roadmap.md)
