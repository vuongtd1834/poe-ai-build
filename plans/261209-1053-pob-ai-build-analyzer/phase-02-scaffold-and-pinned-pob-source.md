# Phase 2 — Tauri scaffold from poe-filter-local + pinned PoB source install

## Context Links
- Reference: `/home/vuongtd/Projects/Personal/poe-filter-local` (docs/system-architecture.md, docs/code-standards.md, package.json, src-tauri/{Cargo.toml,tauri.conf.json}, .github/workflows/*)
- [Audit](./reports/audit-261209-plan-adversarial-review.md) (A1, A3, A7, A13, A14)
- Prev: [Phase 1](./phase-01-vertical-slice-single-class.md) · Next: [Phase 3](./phase-03-worker-pool-rpc-hardening-and-data-dump.md)

## Overview
- Priority: P1. Status: complete locally (Windows GUI run pending, user). Effort: 10h. Depends: phase 1.
- Open lows: L1 (version root dir writable), L6 (core:default capability), L9 (map boot failure → needs_install), L11 (busy message wording).
- Wrap slice crate in Tauri 2 + React 19 app; copy reference modules; install the **pinned** PoB commit from one codeload zip, verified. New PoB = app update with new pin. <!-- audit A3 -->

## Key Insights
- Reference `trade_leagues.rs` hangs off `TradeClient` + `rate_limit/` → copy `rate_limit/` whole, trim `trade/` to leagues.
- Pin `PINNED_POB_COMMIT` (40-char SHA) + embedded SHA-256 of its manifest.xml; hard-coded base URL (ignore manifest `<Source url>`). <!-- audit A3 -->
- `BASELINE_POB_COMMIT` per league const for league diff; downloaded on demand (fresh install gets non-empty diff). <!-- audit A3 -->
- Cut: tags API, ref picker, reuse-by-sha1, resumable download, LRU, `pobRef`, `pobCustomDir` (unsandboxed exec surface). <!-- audit A3 -->

## Requirements
Functional
- Scaffold boots (`pnpm tauri dev`), copied modules compile + their tests pass; UA `pob-ai/<version>`.
- Settings v1 only: `language`, `league`, `claudePath: Option` (confirmed via native dialog, phase 7), `llmEnabled: bool`. Weights/worker count = consts. <!-- audit A1 -->
- `AppError` add: `pob{message}`, `llm{reason,message}`, `cancelled`, `busy` (Rust serde test + TS type + ui-error en/vi). <!-- audit A14 -->
- PoB install: GET `https://codeload.github.com/PathOfBuildingCommunity/PathOfBuilding-PoE2/zip/<commit>` → extract allow-listed prefixes (`src/`, `runtime/lua/`, `manifest.xml`) → manifest SHA-256 == embedded → each file sha1 == manifest → version matches `^\d+(\.\d+){1,3}$` → `<data>/pob/<commit-short>/` read-only. <!-- audit A3, A15 -->
- Commands: `pob_status`, `pob_install(kind: current|baseline(league))`, `leagues_list(force)`, `get_settings`, `save_settings`; event `pob-install-progress`.
- Install returns `AppError::Busy` while a job holds a lease; install mutex. <!-- audit A7, A14 -->
Non-functional
- Zip caps: total uncompressed ≤ 1 GB, per-entry ≤ 64 MB, entry count cap; every write path canonicalized under `<data>/pob/`. <!-- audit A3 -->
- Logs redact `Authorization`/token vars; never log spawn env/args. <!-- audit A3 -->

## Architecture
```
pob_source/
  pob_pinned_refs.rs         PINNED_POB_COMMIT, PINNED_MANIFEST_SHA256, BASELINES: &[(league, commit, manifest_sha256)]
  pob_manifest_parser.rs     manifest.xml -> {version, files[{name,part,sha1}]}
  pob_codeload_installer.rs  download zip (stream to temp) -> safe extract -> verify -> rename into place
  pob_version_store.rs       state.json {current, baselines}, leases (Arc count), prune non-leased, self-heal
```
Self-heal at startup: current dir missing/corrupt → previous valid → reinstall pinned. `state.json` written (atomic) before any prune; prune only non-leased dirs. <!-- audit A7 -->

## Related Code Files
Create (copy+adapt):
- `/home/vuongtd/Projects/Personal/pob-ai/{package.json,tsconfig.json,vite.config.ts,vitest.config.ts,eslint.config.js,index.html,.gitignore,LICENSE,NOTICE}`
- `/home/vuongtd/Projects/Personal/pob-ai/src-tauri/{tauri.conf.json,build.rs,capabilities/default.json}`
- `/home/vuongtd/Projects/Personal/pob-ai/src-tauri/src/{app_error.rs,app_paths.rs,fs_atomic.rs,http_client.rs,logging_setup.rs}`
- `/home/vuongtd/Projects/Personal/pob-ai/src-tauri/src/settings/{mod.rs,settings_model.rs,settings_store.rs}`
- `/home/vuongtd/Projects/Personal/pob-ai/src-tauri/src/rate_limit/*`, `src-tauri/src/trade/{mod.rs,trade_leagues.rs,trade_response_types.rs,upstream_error_mapper.rs}`, `src-tauri/src/price/*`
- `/home/vuongtd/Projects/Personal/pob-ai/src-tauri/src/pob_source/{mod.rs,pob_pinned_refs.rs,pob_manifest_parser.rs,pob_codeload_installer.rs,pob_version_store.rs}`
- `/home/vuongtd/Projects/Personal/pob-ai/src-tauri/src/commands/{mod.rs,settings_commands.rs,league_commands.rs,pob_source_commands.rs}`
- `/home/vuongtd/Projects/Personal/pob-ai/src-tauri/tests/{pob_codeload_installer_wiremock_tests.rs,pob_version_store_tests.rs}` + `tests/fixtures/pob-zip/` (tiny synthetic zip + manifest)
- `/home/vuongtd/Projects/Personal/pob-ai/src/{main.tsx,app.tsx}`, `src/i18n/*`, `src/ui/{tauri-bridge.ts,tauri-contract-types.ts,bridge-context.tsx,ui-error.ts,error-banner.tsx}`, `src/ui/__tests__/fake-bridge.ts`
- `/home/vuongtd/Projects/Personal/pob-ai/scripts/check-anti-ban-rules.sh`, `.github/workflows/ci.yml`
Modify: `/home/vuongtd/Projects/Personal/pob-ai/src-tauri/{Cargo.toml,src/lib.rs,src/main.rs}` (worker branch stays first)

## Implementation Steps
1. Copy configs/frontend shell; add Tauri deps (+ `zip`, `sha1`, `sha2`, `quick-xml`); keep `main.rs` worker branch first.
2. Copy shared Rust modules + tests; strip clipboard/window/trade search; `fs_atomic` rename with retry (Windows AV locks). <!-- audit A14 -->
3. Settings trimmed to 4 fields; sanitize. <!-- audit A1 -->
4. AppError variants (incl. `busy`) end-to-end.
5. Installer per Architecture; reject entries with `..`, absolute, backslash, symlink; set dir read-only after verify. <!-- audit A3, A15 -->
6. Version store: leases, Busy, prune, self-heal. <!-- audit A7 -->
7. Log redaction layer in `logging_setup.rs` + test. <!-- audit A3 -->
8. CI: `permissions: contents: read`, `actions/checkout` `persist-credentials: false`; anti-ban script + checks for `0.0.0.0` bind and `.credentials.json|CLAUDE_CODE_OAUTH_TOKEN` in prod code. <!-- audit A3 -->
9. **Gate for phase 4:** live-verify poe.ninja PoE2 unique-price endpoint shape (manual, not test) → `reports/ninja-unique-price-endpoint-check.md`. Builds endpoint (protobuf) not needed in v1. <!-- audit A13 -->
10. Tests (wiremock + temp dirs): manifest hash mismatch abort, sha1 mismatch abort, zip-slip entry rejected, size cap, Busy while leased, prune keeps leased, self-heal.

## Todo List
- [x] Scaffold boots; shared modules + tests
- [x] Settings (4 fields) <!-- audit A1 -->
- [x] AppError pob/llm/cancelled/busy <!-- audit A14 -->
- [x] Pinned refs consts + baselines per league <!-- audit A3 -->
- [x] Codeload installer: safe extract, caps, manifest SHA-256, sha1, read-only <!-- audit A3 -->
- [x] Version store: leases, Busy, prune, self-heal <!-- audit A7 -->
- [x] Log redaction <!-- audit A3 -->
- [x] CI least-privilege + anti-ban extras <!-- audit A3 -->
- [x] poe.ninja unique-price endpoint check (gate) <!-- audit A13 --> — outcome: no PoE2 unique endpoint; uniques get `price_unknown` badge (see `reports/ninja-unique-price-endpoint-check.md`)
- [x] Tests green (local; Windows CI run pending)

## Success Criteria
- lint/typecheck/vitest/fmt/clippy/cargo test/anti-ban green in CI.
- Fresh install of pinned commit verified end-to-end; tampered manifest or file → install aborted, nothing activated.

## Risk Assessment
- Codeload zip large (whole repo) → stream to disk, extract allow-listed prefixes only; one-time per pin.
- Manifest file list ≠ zip contents (e.g. runtime dlls) → verify only allow-listed parts; missing required file → abort.
- Pin goes stale vs live league → app update cadence; documented.

## Security Considerations
- Hard-coded host + pinned SHA + embedded manifest hash (A3); zip-slip/bomb guards; read-only version dirs; no user-chosen PoB dir.
- Least-privilege CI; secrets never logged.

## Next Steps
- [Phase 3](./phase-03-worker-pool-rpc-hardening-and-data-dump.md) pool + hardening on installed root via lease.
