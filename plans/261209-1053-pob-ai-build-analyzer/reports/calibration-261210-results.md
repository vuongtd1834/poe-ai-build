# Calibration 261210: results (phase 6)

Runner: `cargo run --release --example vertical_slice_cli -- --all-classes --out <dir> --profile <p> --top N --max-evals M --pool 3`
(writes `<dir>/<class>/<profile>.json` + `timing.csv`). PoB pin v0.24.0 (473b801). Linux, 3 workers.

## Runs

| Run | Profile | Combos/class | max_evals | Result |
|---|---|---|---|---|
| 1 (baseline) | balanced | 12 | 300 | 0 failed. Corpse skills dominated (Detonate Dead 60-94k DPS on 5 caster classes); spells only; "None" ascendancy picked; Mace 1H never; Ranger only 9 combos |
| 2 (after fixes) | bossing | 24 | 600 | 0 failed, 0 invalid, 15 ok + 9 pruned per class; varied skills incl. attacks |

### Run 2 timing (`timing.csv`)

| Class | wall s | evals | ms/eval* |
|---|---|---|---|
| Witch | 70.0 | 880 | 79.6 |
| Ranger | 69.5 | 1088 | 63.9 |
| Warrior | 185.8 | 2144 | 86.6 |
| Sorceress | 63.3 | 1062 | 59.6 |
| Huntress | 84.9 | 946 | 89.8 |
| Mercenary | 92.7 | 990 | 93.7 |
| Monk | 61.2 | 836 | 73.2 |
| Druid | 94.3 | 1502 | 62.8 |

*wall × pool / evals: includes skeleton builds, snapshot evals, tier derivation; not pure eval cost (column name kept for CSV compatibility).

### Run 2 acceptance metrics

| Metric | Target | Run 2 |
|---|---|---|
| Optimized combos valid (endgame) | ≥ 90% | 120/120 (100%) |
| League start valid | ≥ 90% res-cap hit | 120/120 valid; res-cap rate not in output (stats not serialized) — open |
| Wall time per class | ≤ 30 min | 1.0-3.1 min (24 combos, pool 3) |
| GUI import within 1% (5/class) | user | open (user, Windows GUI) |

Top combos per class (run 2, rank S): Witch blood-mage Hexblast/His Vile Intrusion; Druid oracle Hexblast; Ranger deadeye Electrocuting Arrow; Huntress amazon Blood Hunt; Mercenary gemling Plasma Blast; Monk invoker Storm Wave/Ice Strike; Warrior Perfect Strike (all 3 ascendancies); Sorceress stormweaver Ice Strike/Storm Wave.

## Failure taxonomy and fixes (run 1 → run 2)

| Finding | Cause | Fix |
|---|---|---|
| Corpse skills inflate DPS | PoB assumes a corpse with default life is always there | `TargetsDestructibleCorpses` excluded from main skills |
| No attack skills | Attacks lack the `Damage` skill type | main skill = `Damage` or `Attack` |
| "None" ascendancy combos | PoB's no-ascendancy entry enumerated | filtered |
| `SupportNotApplied` (Culmination II on quarterstaff Glacial Cascade) | static support compatibility misses runtime types | `support_fallback`: replace supports PoB reports unapplied |
| Mace 1H never chosen; class-blind kit | first matching kit wins | `kit_for_class` prefers kits using the class's attributes |
| One skill/ascendancy fills the list; defence archetypes missing | pre-score gaps small | per-skill 3 / per-ascendancy 50% quotas + every defence kept |
| Skeleton planning 75-160 ms | full-tree BFS + path alloc per point | depth-limited BFS, allocation-free path scoring: 8 ms median |
| AoE term −0.46 for skills without radius (mapping) | ln floor 0.01 | floor 1 m; absent move speed neutral (WEIGHTS_VERSION 4) |

## Decisions

- `max_evals` stays 2000 (safety cap): greedy converges on `min_gain_abs` first; run 2 used ≤ 2144 evals per *job* (≈ 140 per optimized combo) at max 600.
- Halving keep 60% / min 6 unchanged (15 of 24 optimized).
- Regression golden: `tests/calibration_regression_golden_tests.rs` + `tests/fixtures/calibration/regression-golden.json` (top combo per class, endgame skeleton, bossing; band ±0.15). Regenerate with `POBAI_REGEN_GOLDEN=1` after intended score changes.

## Watch list

- Hexblast tops Witch/Druid (30-38k): check PoB config assumptions (curse/doom on enemy) in GUI.
- Huntress top *pre-score* combo (Elemental Sundering) has a low skeleton score (3.5): pre-score overrates it; halving prunes it in jobs.
- Run 2 predates WEIGHTS_VERSION 4 and the P5 review fixes; re-run mapping + bossing before release.

## Unresolved questions

1. League start res-cap metric needs tier stats in the output (add resist summary to `TierBuild` serialization?).
2. GUI spot-checks (5 codes/class) — user, Windows.
3. Hexblast / Perfect Strike numbers plausible in GUI?
