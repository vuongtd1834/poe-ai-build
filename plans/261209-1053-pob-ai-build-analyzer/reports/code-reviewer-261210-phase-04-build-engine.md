# Code review: Phase 4 build engine (generalized)

Date 2026-12-10. Score **7/10**. Critical: **0**. High: 3. Medium: 7. Low: 9.

## Scope
- build_engine/{budget_tiers,config_presets,class_profiles,enumerate_combos,rare_item_templates,unique_selector,scoring_profiles,node_valuation,gem_planner,skeleton_builder,combo_types}.rs, data/{rare-item-templates,cheap-uniques}.json, llm/heuristic_shortlist.rs, optimizer/combo_runner.rs, lua/{data_dump,stats_summary}.lua, pob_data/data_dump_types.rs (~2.8k LOC)
- Checked against pinned PoB source (spike/pob-headless-spike/pob-src): ConfigOptions.lua, Item.lua, Data/Skills, Data/Bases, Data/Uniques, TreeData/0_5/tree.json, BuildDisplayStats.lua
- `cargo test --lib`: 85/85 pass. `cargo clippy --lib`: 1 error in `optimizer/tier_derivation.rs:105` (`BuildOp::Dealloc { node }`, variant now has `nodes`) — in-flight phase 5 edit, not phase 4 code, but the tree does not compile right now.

## Verified correct
- `enemyIsBoss` values: PoB list is `None`/`Boss`/`Pinnacle`/`Uber`, `defaultIndex = 3` (Pinnacle). The values and the "PoB default is Pinnacle" comment are correct. `set_config` -> `configTab.input[var]=val; BuildModList()` runs the `apply` function.
- Class base attributes: tree.json has `base_str/dex/int` per class (7/7/15, 11/11/7, ...). `ClassProfile` tie logic and the hybrid armour kinds are right.
- weaponTypes: kit names match PoB (`Staff` = Warstaff/quarterstaff base type, `Talisman`, `Crossbow`, ...). Empty weaponTypes covers spells only (the only attack+damage skill without weaponTypes is Caltrops).
- Unique `supported` detection: the dump and the strict `set_item` both reject any `extra` line in implicit/explicit lists across ALL variants, so they agree. Inactive-variant lines that PoB can't parse cause a false negative (conservative, acceptable). The default variant (`#variantList`, the current one) gets evaluated.
- Curated names all exist in PoB data with exact spelling (incl. `Meginord's Girdle`).
- Determinism: dump sorted (nodes/gems/classes/asc by id, skill types sorted); enumerate sorts by `total_cmp` and then the id.

## High
**H1. Tier scaling makes the resist expectation impossible to meet at league start and mid.** `scale_line` scales the resist lines by `rare_scale`, but `min_elemental_res` stays at 60/75, and PoB's default `resistancePenalty` is -60 for every tier. The fire total in the templates is 40+35+40+20 = 135 -> 75 after the penalty at endgame (exactly capped, no margin). At LS (×0.45) that is 61 -> **~1%** against a minimum of 60. At mid (×0.75) it is 101 -> **41%** against 75. Every LS/mid build starts with a fixed shortfall (mid ≈ 2.5 score ≈ 65× DPS-equivalent for bossing). The optimizer and the phase-5 deficit loop will then spend passive points on resist because of how the templates are scaled, not because of anything about the build. Resist is the cheapest affix in the game.
Fix: don't scale resist lines (mark lines `"~"` = no-scale, or a per-line `scale: false`), or scale them with a floor of about 0.9. Add a unit test: for each tier, template resist sum - 60 >= min_elemental_res.

**H2. LS templates use level-79/80 bases with unscaled attribute requirements.** Examples: Fanatic Bow lvl 79 / 163 Dex, Fanatic Greathammer 163 Str, Feathered Raiment lvl 80 / 121 Int. Meanwhile the attribute mods on the gear get scaled ×0.45 (+40 Dex -> 18). PoB has no level-requirement warning (BuildDisplayStats only warns on Req*/Spirit/Mana/Life/accuracy), so LS skeletons quietly use gear you can't equip at level 70, and attack builds risk `ReqDex/ReqStr`. The golden "every tier" test covers only one Sorceress spell combo, so this isn't covered.
Fix: per-tier base override in the JSON (e.g. `"bases": {"league_start": "Recurve Bow"}`), and extend the golden test: every tier × top 3 for Ranger + Warrior.

**H3. Attribute frontier nodes are missing and nothing compensates.** `solve_attributes` and `move_generator::attribute_fixes` only flip existing attribute nodes. Phase 5 tier derivation trims points, and `deficit_only` sets `tree_adds: 0`, so an LS deficit larger than the flip capacity can't be fixed (and H2 makes such deficits likely). **Must-have before phase 5.** Either add an "add cheapest attribute frontier node / swap lowest-value leaf" move, or prove with a sweep (top 60 × 2 classes × 4 tiers) that it never happens. Note that the phase-4 success criterion says top 60 × 2 classes, but the golden test runs top 3 × 4 classes, endgame only.

## Medium
**M1. Scoring with `ln1` on small stats isn't scale-free.** The elasticity of ln(1+x) is x/(1+x). Move speed mod ~1.3 gives 0.57, so the 0.15 weight acts like ~0.085. AoE at 2–4 m gives 0.67–0.8. DPS and EHP are ≈1. So mapping under-weights move speed by ~45% and AoE by ~25%. Fix: use `ln(v.max(ε))` for ratio and metre stats (ε=0.01), and keep `ln(1+v)` for DPS/EHP/max-hit. That changes weights, so bump `WEIGHTS_VERSION`.

**M2. Penalty weight.** `w_penalty=2` with Σw=1 is fine for attributes and spirit, which are hard-invalid anyway, so the penalty only adds a gradient. For resist, 0.5×2 = 1.0 per ln(damage-taken ratio). At the cap, 1% resist ≈ 6.5% DPS (bossing) / 8.4% (mapping). That's defensible, but it double-counts with TotalEHP, which already includes resists. It's acceptable once H1 is fixed. Consider w_penalty_res ≈ 0.5 overall. The HC max-hit floor of 4000 is constant across tiers, so LS HC is always penalised. Scores are only comparable within profile×tier (constant offsets), so phase 5 S/A/B/C must not compare across tiers.

**M3. Enumeration diversity.** Two-attribute classes get 3 defences × N asc per skill, and pre_score differences are small (0.05 per defence rank, affinity 0–0.6), so the top 60 can collapse to ~6–7 skills or one ascendancy. Ascendancies with no affinity entry (Lich, Abyssal Lich, Disciple of Varashta, Spirit Walker) and Chronomancer's flat +0.2 for everything skew the order. Ties are broken alphabetically by id (deterministic but arbitrary). Fix: round-robin per ascendancy, or cap the number of combos per (skill) and per (asc) before truncating. Ranking is deterministic.

**M4. The first kit that matches wins, whatever the class.** Shockwave Slam and Shockwave Totem (all weapon types including Bow) map to `bow` for a Str class. {1H Mace, 2H Mace} always maps to `mace_2h`, so the `mace_1h` kit is unreachable. Barrage and Ice-Tipped Arrows ({Bow, Spear}) always get bow. Fix: choose the kit by class attribute fit (kit weapon req vs `ClassProfile`), or enumerate one combo per feasible kit.

**M5. Unique selector isn't wired up.** `unique_candidates` has no non-test caller, but the plan todo is [x]. With no price endpoint, mid and endgame allow every supported unique (the cap is effectively off), chase uniques included. Policy is confirmed, but consider a curated "expensive" deny list next to `cheap-uniques.json`.

**M6. Versions aren't composed.** `CONFIG_PRESET_VERSION`, `WEIGHTS_VERSION`, `TIERS_VERSION` and the template `version` aren't read anywhere: there's no `engine_version`. That's a plan requirement (A9). Add `engine_version()` now so phase-5 caches and results get keyed correctly.

**M7. Untrusted dump size and content (security).** `worker_child_io` uses unbounded `BufReader::lines()` (pre-existing). The dump line is the largest frame: the tree plus ~160 KB of unique raw text across all types (flasks, jewels, weapons, soulcores) that the selector never uses. A compromised or sandbox-escaped Lua could OOM the parent with one line. Fix: cap the line length (e.g. 32 MB, read via `take`). Filter uniques in Lua to `slots_for` types. Validate dump strings (length, control/bidi chars) before UI display. `raw` only ever goes back to PoB's text parser, which is data, not code, so that part is fine.

## Low
- L1 `scale_line`: decimals break ("0.5%" -> "1.2%" because the digit runs are scaled separately). Any future non-scaling number (e.g. "Level 20", "Has 2 sockets", "1 Added Passive") would get scaled. Add a test asserting that template mod lines have no '.'.
- L2 Mirror ×1.25 goes past legal affix maxima (MS 30 -> 38%, resist 40 -> 50, 150% phys -> 188%). The numbers look unrealistic.
- L3 `dedup_by` keeps whichever same-name unique sorts first. Lua `table.sort` isn't stable and `pairs` order varies, so the `raw` kept for duplicate names (Grand Spectrum ×3) isn't deterministic. Sort by (name, raw) in Lua.
- L4 `combo_id` normalisation can collide ("Ice-Tipped" vs "Ice Tipped"; '/' in names). This is cosmetic at the moment.
- L5 node_valuation " bow" misses lines that start with "Bow ..." (lowercased, no leading space). Use word-boundary matching.
- L6 `is_valid` ignores `LifeUnreserved` (≤0, blood-magic style).
- L7 `attribute_fixes` hardcodes 5.0 (already tracked as phase-5 L5).
- L8 `heuristic_shortlist::shortlist` is a pass-through wrapper (fine if phase 7 will extend it, otherwise YAGNI).
- L9 The config preset sets only `enemyIsBoss`. The plan lists enemy level, charges and conditions. PoB defaults (off) are the conservative choice. Document this in the UI assumption list.

## Open plan items: must-have before phase 5?
| Item | Verdict |
|---|---|
| Attribute frontier nodes | **Must-have** (H3): phase 5 LS derivation trims points and the deficit loop can only flip existing nodes. |
| Tier-aware templates (H1/H2) | **Must-have**: phase 5 tier derivation consumes them directly. |
| Gem one-copy across groups | Not yet: v1 has one group and swaps keep distinct families. Needed when a second group (aura/herald) appears. |
| Spirit budget | Not yet: no spirit consumers are emitted. Needed together with the gem item above. |
| Weapon-set points | Not a blocker: it changes absolute numbers (~+20 points), not validity. Do it before phase 6 calibration. |
| Golden sweep to the success criterion (top 60 × 2 classes) | Should run before phase 5 to settle H3. |

## Positive
- Strict `set_item` and the dump's `supported` use the same rule, so silently weaker builds can't happen.
- Everything is const and versioned. Templates are embedded and pinned to a commit, and checked by a real-PoB parse test.
- Enumeration and gem planning are deterministic, with explicit tie-breaks. The LLM only picks from enumerated ids and its hints are validated.
- The tests are good and small: scoring negatives, shortfalls, HC floor, tier monotonicity, template slot clashes.

## Unresolved questions
1. LS bossing uses `Boss`, not `Pinnacle` as the plan line says. Intentional? (The golden test relies on it.)
2. Should resist lines be tier-independent (H1), or should `min_elemental_res` per tier be lowered to match the scaled templates?
3. Does PoB's `points_available` include weapon-set passive points? If not, how many points is each build missing at 92?
4. Is the phase-5 tier_derivation compile break being fixed by the concurrent agent?
