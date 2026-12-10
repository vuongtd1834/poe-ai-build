# Phase 4 — Build engine generalized: enumerate, tree + attributes, gems, items, config presets, scoring

## Context Links
- [Phase 1 slice](./phase-01-vertical-slice-single-class.md) (pilot versions of these modules), [Phase 3](./phase-03-worker-pool-rpc-hardening-and-data-dump.md) (dump, compat matrix)
- [Brainstorm §3.3](./reports/brainstorm-261209-pob-ai-build-analyzer.md), [Audit](./reports/audit-261209-plan-adversarial-review.md) (A1, A4, A5, A6, A9, A11, A13)
- `reports/ninja-unique-price-endpoint-check.md` (phase 2 gate)
- Next: [Phase 5](./phase-05-optimizer-and-tiering.md)

## Overview
- Priority: P1 (hardest). Status: in progress (core done; remaining items below). Effort: 50h (re-estimated). <!-- audit A1 -->
- Generalize slice modules to all classes/archetypes. Deterministic: `ComboSpec` + tier → op list. Endgame is the built/optimized tier; other tiers derived (phase 5). <!-- audit A13 -->

## Key Insights
- LLM/heuristic only **selects enumerated combo ids** (+ validated hints); engine owns everything else. <!-- audit A4 -->
- Attribute nodes are part of pathing: attribute solver covers gem+item+weapon reqs per tier. <!-- audit A5 -->
  - Spike 0a update: attribute solver output must be applied as pre-switch + rebuild before calcFn eval (`addNodes` alone yields wrong Str/Life).
- Support validity from PoB's compat matrix + PoE2 one-copy-per-support across groups. <!-- audit A11 -->
- DPS depends on PoB Config → explicit preset per profile × tier, versioned. <!-- audit A9 -->
- Rares = static literal templates (verified once in GUI); no mod-tier engine. <!-- audit A13 -->

## Requirements
- `enumerate_combos(class)`: (asc × active skill × defence archetype) with weapon feasibility → stable `comboId`; tag pre-score; top 60.
- `ComboSpec {comboId, classId, ascendId, mainSkillId, defence, damageTags[], keystoneIds[≤5], targetNotableIds[≤10], keyUniqueNames[≤5], rationale≤2KB, source: llm|heuristic}`; hints validated against dump. <!-- audit A4, A14 -->
- Tree pathing (all classes, asc subtree, weapon-set points per slice facts) + attribute solver. <!-- audit A5 -->
- Gem planner: compat matrix, one copy per support across groups, spirit budget, `includeInFullDPS` true on main. <!-- audit A11, A9 -->
- Config presets **per profile (confirmed)**: Bossing = pinnacle boss, Mapping = normal enemy, charges/conditions on only if build self-generates them; assumptions shown in UI <!-- Updated: Validation Session 1 - config preset per profile -->. Profile × tier → enemy type (boss/pinnacle/normal), enemy level, charges, small set of standard-uptime conditions; `CONFIG_PRESET_VERSION` part of `engineVersion`; exposed to UI. <!-- audit A9 -->
- Static rare templates `(slot, defence archetype, tier) -> [literal mod lines]` JSON; uniques by price cap; **price unknown → allowed with `priceUnknown` badge**; plus hand-curated `cheap-uniques.json` allowed at league start when no price endpoint <!-- Updated: Validation Session 1 - unique price fallback confirmed -->. <!-- audit A13 -->
- Scoring: weights const in `scoring_profiles.rs` (`WEIGHTS_VERSION`), no settings override. <!-- audit A1 -->

## Architecture
```
build_engine/ combo_types.rs, budget_tiers.rs, enumerate_combos.rs, node_valuation.rs, tree_pathing.rs,
  attribute_solver.rs, gem_planner.rs, config_presets.rs, rare_item_templates.rs (+ data/rare-item-templates.json),
  unique_selector.rs, skeleton_builder.rs, scoring_profiles.rs
price/ninja_unique_prices.rs
```
Tree pathing:
```
fn path_tree(g, start, targets, budget, value) -> Set<Node>:
  alloc={start}; rem=budget
  loop:
    dist,prev = multi_source_bfs(g, alloc)          # skip other asc nodes
    t = argmax_{t∉alloc, dist[t]<=rem} (value[t]+Σvalue(path))/dist[t]; if none: break
    alloc += path(prev,t); rem -= dist[t]
  while rem>0: alloc += argmax value over frontier(alloc); rem -= 1
  return alloc
attribute_solver(alloc, reqs): deficit = reqs - (base attrs + items + tree)
  for n in alloc where n.isAttribute: attr[n] = argmax deficit share         # emitted as alloc{attr}  (A5)
  if deficit remains: add cheapest attribute frontier nodes (swap lowest-value leaves if no points)
```
Scoring (A6, no ref normalization):
```
score = Σ_k w_k * ln(max(stat_k, 1))      # differences are scale-free; Σw = 1 per profile
penalty: -0.05 per % res below tier min; invalid if AttrReqUnmet|SpiritOverflow|MissingWeaponType (after deficit fix)
Bossing {dps:.60, ehp:.25, maxHit:.15}  Mapping {dps:.45, moveSpeed:.15, ehp:.20, maxHit:.10, aoeProxy:.10}
Balanced {dps:.45, ehp:.30, maxHit:.25} HC {dps:.25, ehp:.35, maxHit:.40} + maxHit floor
```
Budget tiers (initial, tuned in phase 6):
| tier | level | gem lvl/q | supports | rare template | unique cap |
|---|---|---|---|---|---|
| league start | 70 | 16/0 | 3 | `ls` | ≤ 0.2 div |
| mid | 85 | 19/10 | 4 | `mid` | ≤ 5 div |
| endgame | 92 | 20/20 | 5 | `end` | ≤ 50 div |
| mirror | 97 | 21/20 | 5 | `mirror` | any |
Unknown price → allowed in all tiers, badge shown. <!-- audit A13 -->

## Related Code Files
Create: `/home/vuongtd/Projects/Personal/pob-ai/src-tauri/src/build_engine/{budget_tiers.rs,enumerate_combos.rs,node_valuation.rs,config_presets.rs,unique_selector.rs}`, `/home/vuongtd/Projects/Personal/pob-ai/src-tauri/src/price/ninja_unique_prices.rs`
Modify (from slice): `/home/vuongtd/Projects/Personal/pob-ai/src-tauri/src/build_engine/{combo_types.rs,tree_pathing.rs,attribute_solver.rs,gem_planner.rs,rare_item_templates.rs,skeleton_builder.rs,scoring_profiles.rs}`, `build_engine/data/rare-item-templates.json`, `/home/vuongtd/Projects/Personal/pob-ai/src-tauri/src/llm/heuristic_shortlist.rs`
Tests: `/home/vuongtd/Projects/Personal/pob-ai/src-tauri/tests/{enumerate_combos_tests.rs,tree_pathing_tests.rs,attribute_solver_tests.rs,gem_planner_tests.rs,config_presets_tests.rs,scoring_profiles_tests.rs,skeleton_builder_golden_tests.rs,ninja_unique_prices_wiremock.rs}`, `tests/fixtures/ninja/unique-overview-sample.json`
Removed vs original plan: `mod_tier_filter.rs`, mods in dump. <!-- audit A13 -->

## Implementation Steps
1. Tier table + `comboId` scheme (hash of asc+skill+defence, stable across runs).
2. Enumerate + pre-score; heuristic shortlist uses it (`source=heuristic`).
3. Node valuation keyword table per damage tag/defence.
4. Generalize tree pathing (all classes, asc, weapon-set) + attribute solver; tests on mini graph incl. attr assignment. <!-- audit A5 -->
5. Gem planner on compat matrix; one-copy rule; spirit. <!-- audit A11 -->
6. Config presets table + version; `set_config` ops emitted by skeleton. <!-- audit A9 -->
7. Rare templates for all archetypes × 4 tiers × slots; verify each template set once by GUI import. <!-- audit A13 -->
8. Unique prices (endpoint per gate report) + selector with `priceUnknown`. <!-- audit A13 -->
9. Skeleton builder → ops; scoring (A6) incl. negative-score tests.
10. Golden (env-gated): 2 classes × 3 combos endgame → valid, imports in GUI.

## Todo List
- [x] Tier table + comboId (`budget_tiers.rs`, TIERS_VERSION 1)
- [x] Enumerate + pre-score + heuristic shortlist (all classes, 4 defence archetypes; gems without attribute req excluded)
- [x] Node valuation (attacks, weapons, evasion/armour)
- [ ] Tree pathing + attribute solver generalized <!-- audit A5 --> — open: frontier attribute nodes when short; weapon-set passive points
- [ ] Gem planner (compat, one-copy, spirit, includeInFullDPS) <!-- audit A11, A9 --> — open: one-copy across groups; spirit budget (v1 main group only)
- [x] Config presets versioned (`config_presets.rs`, CONFIG_PRESET_VERSION 1) <!-- audit A9 -->
- [ ] Static rare templates all archetypes, GUI-verified <!-- audit A13 --> — v2: 8 kits × 6 armour + jewellery; 192 combos parse in real PoB (test). Open: user GUI spot-check (10 codes)
- [x] Unique prices + selector, unknown = badge <!-- audit A13 --> — outcome: no ninja endpoint; price lookup is a closure; `cheap-uniques.json` league-start rule
- [x] Skeleton builder + scoring (A6) tests <!-- audit A6 --> (WEIGHTS_VERSION 2; SupportNotApplied invalidates)
- [x] Golden skeleton tests (4 classes: Sorceress, Ranger, Warrior, Monk; each tier valid, DPS mid < endgame < mirror)
- [ ] Phase 1 follow-ups: L7 connectivity for imported leap/extended nodes; L8 timeless-jewel attribute nodes routed via snapshot; move_generator unit tests (tree add/swap with synthetic `TreeDump`). L6 (dedupe on id) done in `enumerate_combos`. L7/L8 concern imported builds → moved to phase 7 (analyze imported build).
- [x] Dump format 2 (class base attrs, gem weapon_types, uniques + supported flag)
- [ ] Phase 4 tester + code-review passes (after items above)

## Success Criteria
- Every enumerated top-60 combo for 2 classes yields a valid endgame skeleton (no attr/spirit/weapon/SupportNotApplied warnings) after attribute solver.
- Exported codes import in GUI (spot-check 10); skeleton build < 50 ms (excl. PoB).

## Risk Assessment
- PoE2 tree heuristics weak for some classes → phase 6 calibration; LLM hints (keystones/notables) as targets.
- Template maintenance per patch → small JSON, GUI-verify checklist per pin bump.
- Unique endpoint absent → all uniques `priceUnknown`, caps disabled (documented).

## Security Considerations
- LLM hints validated against dump ids/names only; free text never reaches PoB. <!-- audit A4 -->
- ninja names = untrusted text: strip control/bidi/zero-width before use/display. <!-- audit A4 -->

## Next Steps
- [Phase 5](./phase-05-optimizer-and-tiering.md) optimizes endgame, derives other tiers.
