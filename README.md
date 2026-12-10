# pob-ai

Desktop app (Windows first) that finds strong Path of Exile 2 builds for a league. It runs the real
Path of Building (PoE2 community fork) calculations headless, generates and optimizes builds per
class, ranks them S/A/B/C, and gives a PoB code for every tier (league start, mid, endgame,
mirror). Claude Code can optionally pick the shortlist and explain the top builds.

All numbers come from Path of Building. Gear is modelled with rare item templates, not real
items, so treat results as a starting point and check them in the PoB GUI.

## Requirements

- Windows 10/11 x64 with WebView2 (preinstalled on current Windows). Linux works for development.
- Internet on first run: the app downloads a pinned PoB-PoE2 commit (v0.24.0, `473b801`) and
  verifies it against a SHA-256 compiled into the app. PoB is not bundled.
- Optional, for AI shortlists and explanations: [Claude Code](https://docs.claude.com/en/docs/claude-code)
  CLI, version **2.1.259 or newer** (`MIN_CLAUDE_VERSION`), logged in. The app finds `claude` on
  `PATH` or in the usual install folders and asks you to confirm the path once. Each session
  runs isolated: no hooks, settings, plugins, skills or built-in tools; only the app's own MCP
  tools on `127.0.0.1` with a per-session token. Sessions count toward your Claude plan usage.

## Use

1. Settings: language (English/Tiếng Việt), league, and whether to use Claude.
2. Install the PoB engine (one click, progress shown).
3. Pick class and scoring profile (bossing, mapping, balanced, hardcore), optionally paste the
   league's patch notes, and start. One class takes roughly 1–3 minutes on an 8-core PC.
4. Open a build in the ranking board; copy the PoB code of any tier and import it in PoB.

Results are cached per league, PoB version, class, profile and engine version.

## Develop

```sh
pnpm install
pnpm tauri dev          # app
pnpm lint && pnpm typecheck && pnpm test
cd src-tauri
cargo clippy --all-targets -- -D warnings
POB_SRC_DIR=/path/to/pob cargo test --release   # PoB tests skip without POB_SRC_DIR
```

`scripts/fetch-pob-source-for-ci.sh <dir>` downloads and verifies the pinned PoB source and
prints `POB_SRC_DIR=...`. More: `docs/system-architecture.md`, `docs/code-standards.md`.

Release: push a `v*` tag; `.github/workflows/release-windows.yml` builds the exe, scans it with
Defender and drafts a GitHub release with a portable zip. Run the smoke checklist, then publish.

## Release smoke checklist (Windows)

Record PASS/FAIL and the date for each item before publishing a release.

| # | Check | Result |
|---|---|---|
| 1 | Unzip portable build, launch exe (WebView2 OK) | |
| 2 | PoB pinned download: progress, verified, version shown | |
| 3 | Claude off: one class completes in ≤ 30 min, ranking shown | |
| 4 | Claude on: preflight ready, shortlist ≤ 9 turns and explain ≤ 6, a user hook in `~/.claude/settings.json` does not fire | |
| 5 | Copy PoB code for each tier → imports in PoB-PoE2 GUI, stats within 1% | |
| 6 | Cancel mid-optimize and during shortlist → stops within 2 s | |
| 7 | Kill app in Task Manager mid-run → no `pob-ai --pob-worker`, `claude` or `node` children remain | |

## License and credits

See `NOTICE`. Path of Building Community (PoE2) is MIT licensed; the headless bridge is derived
from its `HeadlessWrapper.lua`. Not affiliated with Grinding Gear Games.
