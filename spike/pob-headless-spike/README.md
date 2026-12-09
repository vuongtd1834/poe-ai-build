# pob-headless-spike (Phase 0)

Throwaway spike: runs PathOfBuilding-PoE2 headless inside a restricted mlua/LuaJIT state,
calcs a build, round-trips its build code, and benchmarks three calc paths. Code that
survives moves into the app in Phase 1.

## Pinned PoB source
- PoB-PoE2 `v0.24.0` = `473b801a0c64ab8d735f92077334e49134c4c8c5`
- codeload zip SHA-256 `c89c336ff1bc92714acd9a86a80cefc9fc01e3605a41c60b108de0ba349a9a17`
- `manifest.xml` SHA-256 `26b90935bb28779ff61df755e928e1798aeebe5f48e57c7c7c84ee5047f6f48c`

```bash
mkdir -p pob-src && cd pob-src
curl -sSL -o pob.zip https://codeload.github.com/PathOfBuildingCommunity/PathOfBuilding-PoE2/zip/473b801a0c64ab8d735f92077334e49134c4c8c5
sha256sum pob.zip   # must match above
unzip -q pob.zip && mv PathOfBuilding-PoE2-473b801a0c64ab8d735f92077334e49134c4c8c5 pob
```
`pob-src/` is gitignored.

## Run
```bash
cargo test --release
mkdir -p reports
cargo run --release -- --pob pob-src/pob --profile heavy --gc-pause 150 --iters 100 > reports/heavy.json   # reports/ is gitignored
cargo run --release -- --pob pob-src/pob --fixture my-build.code.txt   # GUI-exported code or .xml
```
Flags: `--ci VALUE|--no-ci` (hermetic `CI` env seen by PoB), `--user-dir DIR` (default: fresh private temp dir, deleted after the run),
`--profile light|heavy` (synthetic Sorceress/Stormweaver when no fixture).
JSON report on stdout; PoB logs on stderr.

## Layout
- `src/lua_restricted_stdlib.rs`: Lua state (no ffi/debug, no C modules) + prelude
- `src/lua_host_functions.rs`: zlib/gzip Inflate/Deflate, clock, stderr log, path policy
- `lua/sandbox_prelude.lua`: io/os/jit/load* narrowing, text-only chunks, hermetic getenv
- `lua/headless_bridge.lua`: HeadlessWrapper-derived bridge (MIT, PoB community)
- `lua/spike_probe.lua`, `lua/spike_attribute_probe.lua`: fixtures, code round-trip, eval paths
- Windows: `.github/workflows/spike-windows.yml` (manual dispatch)
