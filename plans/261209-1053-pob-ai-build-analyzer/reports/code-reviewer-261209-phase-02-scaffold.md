# Code Review: Phase 2 (Tauri scaffold + pinned PoB source)

Date 2026-12-09. Read-only review of uncommitted phase-2 changes. **Score: 8/10**

## Scope
- pob_source/* (7 files), commands/*, lib.rs, main.rs, app_error.rs, log_redaction.rs, logging_setup.rs, settings/*, fs_atomic.rs, http_client.rs, app_paths.rs, worker_main.rs + stubs, frontend src/ui + i18n, tauri.conf.json, capabilities, ci.yml, anti-ban script, tests.
- Validation run: `pob_codeload_installer_wiremock_tests` 5/5 pass; `pnpm test` 7/7 pass; anti-ban script pass; i18n en/vi key parity OK (jq diff); CI action SHAs checked with `git ls-remote`: checkout v7.0.1, pnpm/action-setup v6.1.1 (tag deref) and setup-node v7.2.0 all match. Full `cargo test`/clippy not run.
- Redaction checked on non-ASCII input with a scratch copy (`ĐÂY token=giá…`, `tökén=`, `ü sk-ant-ü`): no panics. ASCII-only lowercasing keeps byte offsets aligned, so every slice lands on a char boundary.

## Overall
The installer is solid: hard-coded host, the manifest SHA-256 is checked against the pin before its file list is trusted, every entry name is validated (including entries that are not extracted), the actual bytes read are capped (not only the declared size), extraction goes to a staging dir and is then renamed, the tree is made read-only, and tests confirm nothing is activated on failure.
**Can a hostile zip or a MITM make the app run unverified Lua? No.** TLS (rustls) plus the pinned manifest SHA-256 plus a sha1 check on each extracted file mean only manifest-listed, hash-matching files reach disk. Stubs and bridge are compiled in.
The main gaps are in the version store's concurrency and cleanup (A7), not in extraction.

## Critical
None.

## High
**H1. A lease can be taken during an install, and a reinstall deletes the live dir** (A7 contract)
- `pob_version_store.rs:128-161`: `lease()`, `lease_current()` and `lease_baseline()` never check `installing`. `begin_install` only refuses leases that exist *before* the install starts.
- `pob_codeload_installer.rs:180-183`: `remove_dir_all_force(&final_dir)` runs unconditionally. `pob_source_commands.rs:84-118`: there is no "already installed" short-circuit. The UI hides the button, but IPC still accepts `{kind:"current"}` or a baseline that is already valid.
- Race: install starts, then a job calls `lease_current()` on the valid pinned dir, then that dir is deleted and renamed under the running worker (Unix; on Windows the replace fails instead). This is latent now and becomes live in phase 3.
- Fix:
  1. In `lease()`, take the `installing` lock first (same lock order as `begin_install`) and return `Busy` while an install runs.
  2. In `install_pin`, if `verify_installed(dir_of(pin))` holds, call `record_install` and return without downloading.
  3. Add a test: `begin_install()` then `lease_current()` returns `Busy`.

## Medium
**M1. Stale staging is never pruned (dead code).**
- `prune` is only called from `record_install`, inside `install_pin` while `_slot` is held (`pob_install_service.rs:25,47`). So `installing == true` and `is_stale_staging` is always false (`pob_version_store.rs:226,233`).
- `.staging-<short>-<otherpid>` left by a crash (hundreds of MB) and `.download-*.zip` (~400 MB, if the process is killed mid-download) stay forever.
- Fix: in prune, skip only the current process's own staging name (`.staging-*-{std::process::id()}`). Add a startup `cleanup_leftovers()` in `setup` that also removes `.download-*.zip`.

**M2. `status()` and `lease_current()` pick different engines.**
- `pob_version_store.rs:117-118`: `status()` falls back to `valid(current)` even when current != pinned (after an app update). `lease_current()` (`:143-146`) does not.
- Result: `active_version` is `Some(old)` but the lease fails.
- Fix: one `fn active_pin(&self) -> Option<PinnedRef>` used by both.

**M3. Test gaps.**
- `pob_codeload_installer_wiremock_tests.rs:201-212`: the comment says "survives prune while leased", but the lease is dropped before the install and the stray dir is never leased. "Prune keeps leased" (plan step 10) is not tested.
- Also untested: symlink entry, actual bytes larger than the declared size (the `take` cap), `max_total_bytes`, lease during an install, baseline install via `pob_install`.

**M4. Redaction leaks** (`log_redaction.rs:24-27,59-62`).
- `"token": "abc def"`: `def` leaks (verified).
- `Authorization: Basic xyz`: only `Basic` is masked, `xyz` leaks.
- `x-api-key: abc`: not matched at all.
- Fix: for a quoted value, end at the closing quote. For `authorization`, mask to end of line or next quote. Add `api-key` to `SECRET_NAMES`.

**M5. `fs_atomic` gaps** (`fs_atomic.rs:17`).
- Plan step 2 "rename with retry (Windows AV locks)" is not implemented.
- There is no `sync_all` before rename. After a power loss, `state.json` can be empty, state resets, and the next prune drops baselines.
- Fix: `File::sync_all` on the tmp file; retry rename 3-5 times with backoff on `PermissionDenied` (Windows).

**M6. Whole-request 30-minute timeout** (`pob_source_commands.rs:64,104`).
- The ~400 MB zip fails below ~230 KB/s, and there is no resume.
- Fix: `connect_timeout(30s)` + `read_timeout(60s)`, no total timeout.

**M7. Files over the 200-LOC rule.**
- `pob_version_store.rs` 242, `pob_zip_safe_extract.rs` 212, `pob_codeload_installer.rs` 208.
- Fix: split prune and self-heal into `pob_version_store_prune.rs`; move inline tests to `tests/`.

## Low
- **L1** `pob_install_fs_helpers.rs:41-49`: `walk` skips the root, so on Unix the version root dir stays writable. Call `set_readonly(root, true)` after the walk (`remove_dir_all_force` already clears it first).
- **L2** `pob_install_service.rs:41`: the `?` on a `JoinError` returns before `remove_file(&zip_path)` (`:45`). Bind the result first, then clean up.
- **L3** `pob_zip_safe_extract.rs:127`: one IPC event per file (~1.5k). Throttle to about 1%.
- **L4** Download client follows redirects to any host (reqwest default). Hashes protect integrity, but `redirect(Policy::none())` matches the "hard-coded host" intent.
- **L5** `pob_status` is a sync command, so it runs on the main thread, and it SHA-256s `manifest.xml` on every call (`valid()`). Make it `async` or cache the verification.
- **L6** Least privilege:
  - `capabilities/default.json`: `core:default` already includes event/window and also menu/tray/path/image/resources/app. List only what the UI uses (`core:event:default`, plus `core:app:default` if needed).
  - CSP: add `base-uri 'none'; object-src 'none'; frame-ancestors 'none'`.
- **L7** `pob-engine-panel.tsx:154-158`: the `listen` unlisten leaks if the component unmounts before the promise resolves. Use a `cancelled` flag and call `u()` on late resolve.
- **L8** `Cargo.toml` `crate-type = ["staticlib","cdylib","rlib"]`: mobile-template leftover (YAGNI, slower link). `rlib` is enough for desktop.
- **L9** `verify_installed` is shallow (manifest + marker + `Launch.lua`). A tree with one file quarantined by antivirus still passes. Acceptable, but phase 3 should map a worker boot failure to `needs_install`.
- **L10** The CRLF-normalized sha1 accepts line-ending variants of the verified bytes. Not exploitable (only Lua newline handling differs). Document it.
- **L11** `en.json` `error.busy` says "another task is using the engine", but it is also returned for a concurrent install. Make it generic.

## Positive observations
- `relative_entry_name` rejects `..`, `.`, absolute paths, backslash, `:`, NUL and foreign roots for every entry. Symlink mode is rejected for all entries.
- Manifest bytes are hashed once in memory and the same bytes are written, so there is no TOCTOU between check and use. `<Source url>` is ignored.
- RAII `InstallSlot`, consistent lock order, `state.json` written atomically before prune, and leased dirs are skipped in prune.
- AppError serde tests cover all 9 variants; the TS union and `toUiError` mirror them exactly. i18n parity test covers keys and placeholders.
- `main.rs`: worker branch is still the first statement. Stubs are vendored with attribution in NOTICE.
- CI: `contents: read`, `persist-credentials: false`, SHA-pinned actions (verified), and the codeload zip is sha256-checked.

## Recommended actions (priority)
1. H1: Busy on lease during install, plus idempotent install short-circuit and a test.
2. M1: Clean up stale staging and download leftovers (prune own-PID only, plus a startup sweep).
3. M2: Single `active_pin()` for both `status()` and `lease_current()`.
4. M3: Add the missing tests (prune keeps leased, symlink, actual > declared size, total cap).
5. M4: Redaction fixes for quoted values, Basic auth and `x-api-key`.
6. M5/M6: `fsync` + Windows rename retry; switch to a read timeout.
7. M7: Split files over 200 LOC.

## Plan TODO status
All phase-02 todos are implemented except plan step 2 "rename with retry" (M5). "Version store: leases, Busy, prune, self-heal" is partial (H1, M1, M2). The plan file checkboxes are still unticked; I left them for the lead to update after the fixes.

## Unresolved questions
1. The baseline pin (0.23.1) `manifest_sha256` is not verified by any test or CI step. Should CI fetch that zip too, or will phase 7 cover it?
2. Should the reinstall of a valid pinned engine (a "repair" action) exist at all? If not, refuse it in the command; if yes, it needs the H1 fix.
3. GitHub does not guarantee codeload zips are byte-identical over time, so CI's `POB_ZIP_SHA256` may break spuriously. Is that acceptable as an early warning, or should CI verify only the manifest SHA-256 (as the app does)?
