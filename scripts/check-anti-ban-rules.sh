#!/usr/bin/env bash
# Static anti-ban / least-privilege guard (ported from poe-filter-local, phase 2 extras):
# production code (src/, src-tauri/src/) must not use input hooks, input injection, process/log
# reads, session cookies, wildcard binds or Claude credential files/tokens. Docs, plans, tests
# are not scanned. Also checks CSP/capabilities have no remote hosts or extra plugins.
set -u
cd "$(dirname "$0")/.."

PATTERN='SetWindowsHookEx|SendInput|keybd_event|mouse_event|enigo|rdev|uiohook|robotjs|POESESSID|ReadProcessMemory|OpenProcess|Client\.txt|0\.0\.0\.0|\.credentials\.json|CLAUDE_CODE_OAUTH_TOKEN'
fail=0

hits=$(grep -rEn --include='*.rs' --include='*.ts' --include='*.tsx' --include='*.json' --include='*.lua' \
  --exclude='*.test.ts' --exclude='*.test.tsx' --exclude-dir=__tests__ --exclude-dir=__fixtures__ \
  --exclude-dir=fixtures --exclude-dir=tests --exclude-dir=node_modules \
  "$PATTERN" src src-tauri/src 2>/dev/null || true)
if [ -n "$hits" ]; then
  echo "anti-ban: forbidden API/word found:"; echo "$hits"; fail=1
fi

dep_hits=$(grep -nEi '^(enigo|rdev|device_query|inputbot|uiohook|tauri-plugin-(shell|http|fs))' src-tauri/Cargo.toml || true)
if [ -n "$dep_hits" ]; then echo "anti-ban: forbidden crate in Cargo.toml:"; echo "$dep_hits"; fail=1; fi

# Webview CSP must not allow remote hosts (all network goes through Rust).
if grep -E '"csp"' src-tauri/tauri.conf.json | grep -Eo 'https?://[^ ;"]+' | grep -Ev 'ipc\.localhost|localhost' | grep -q .; then
  echo "anti-ban: remote host in CSP"; fail=1
fi
if grep -Eq '"(http|shell|fs):' src-tauri/capabilities/*.json; then
  echo "anti-ban: http/shell/fs capability granted to the webview"; fail=1
fi

if [ "$fail" -eq 0 ]; then echo "anti-ban check passed"; fi
exit "$fail"
