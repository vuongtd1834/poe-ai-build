#!/usr/bin/env bash
# CI helper: run a command, and on failure re-emit its last output lines as a GitHub `::error::`
# annotation (annotations are readable via the public API; raw job logs need auth).
# Usage: scripts/run-with-error-annotation.sh <command> [args...]
set -uo pipefail
log="$(mktemp)"
"$@" 2>&1 | tee "$log"
status=${PIPESTATUS[0]}
if [ "$status" -ne 0 ]; then
  msg="$(tail -n 60 "$log" | sed -e 's/%/%25/g' -e 's/\r/%0D/g' | awk 'BEGIN{ORS="%0A"} {print}')"
  echo "::error title=$1 failed ($status)::$msg"
fi
rm -f "$log"
exit "$status"
