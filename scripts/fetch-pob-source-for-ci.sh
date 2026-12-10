#!/usr/bin/env bash
# Fetch the pinned PoB-PoE2 source for CI tests (audit A3), verified the same way the app does:
# the commit and manifest SHA-256 are read from src-tauri/src/pob_source/pob_pinned_refs.rs
# (single source of truth), and the manifest inside the codeload zip must hash to the pin.
# Zip bytes themselves are not pinned: GitHub does not promise byte-identical archives.
# Every baseline pin's manifest is checked too (raw file only, no zip download).
#
# Usage: scripts/fetch-pob-source-for-ci.sh <dest-dir>
# Prints POB_ZIP=... and POB_SRC_DIR=... lines (append them to $GITHUB_ENV in CI).
set -euo pipefail

dest="${1:?usage: $0 <dest-dir>}"
refs="$(dirname "$0")/../src-tauri/src/pob_source/pob_pinned_refs.rs"
repo="PathOfBuildingCommunity/PathOfBuilding-PoE2"

# All (commit, manifest_sha256) pairs in file order; the first one is PINNED_POB.
mapfile -t commits < <(grep -oE 'commit: "[0-9a-f]{40}"' "$refs" | grep -oE '[0-9a-f]{40}')
mapfile -t hashes < <(grep -oE 'manifest_sha256: "[0-9a-f]{64}"' "$refs" | grep -oE '[0-9a-f]{64}')
if [ "${#commits[@]}" -eq 0 ] || [ "${#commits[@]}" -ne "${#hashes[@]}" ]; then
  echo "could not parse pins from $refs" >&2
  exit 1
fi

check_sha256() { # <file> <expected> <label>
  local got
  # Hash stdin: with a backslashed path (Windows) sha256sum escapes the name and prefixes "\".
  got="$(sha256sum < "$1" | cut -d' ' -f1)"
  if [ "$got" != "$2" ]; then
    echo "$3: manifest SHA-256 $got != pinned $2" >&2
    exit 1
  fi
}

mkdir -p "$dest"
# Baselines: manifest only.
for i in "${!commits[@]}"; do
  [ "$i" -eq 0 ] && continue
  curl -fsSL -o "$dest/manifest-${commits[$i]}.xml" \
    "https://raw.githubusercontent.com/$repo/${commits[$i]}/manifest.xml"
  check_sha256 "$dest/manifest-${commits[$i]}.xml" "${hashes[$i]}" "baseline ${commits[$i]}"
done

commit="${commits[0]}"
src="$dest/PathOfBuilding-PoE2-$commit"
if [ ! -f "$src/src/Launch.lua" ]; then
  curl -fsSL -o "$dest/pob.zip" "https://codeload.github.com/$repo/zip/$commit"
  rm -rf "$src"
  unzip -q "$dest/pob.zip" -d "$dest"
fi
check_sha256 "$src/manifest.xml" "${hashes[0]}" "pinned $commit"
echo "POB_ZIP=$dest/pob.zip"
echo "POB_SRC_DIR=$src"
