# poe.ninja PoE2 unique-price endpoint check (phase 2 step 9, gate for phase 4)

Date: 2026-12-09. Manual live probe, UA `pob-ai/0.1.0`, no auth, ~15 requests total.

## Results
| Request | Status | Body |
|---|---|---|
| `GET /poe2/api/economy/exchange/current/overview?league=Standard&type=Currency` | 200 | full overview (25 KB), shape known (poe-filter-local) |
| same path, `type=UniqueWeapon / UniqueArmour / UniqueAccessory / Uniques`, leagues Standard, Forbidden Rites, Runes of Aldur | 200 | empty: `{"core":{"items":[],"rates":{},...},"lines":[],"items":[]}` |
| `GET /poe2/api/economy/stash/current/item/overview?league=…&type=UniqueWeapon` (PoE1-style) | 404 | problem+json |
| `GET /poe2/api/economy/unique/current/overview?…` | 404 | – |
| `GET /api/data/itemoverview?…&game=poe2` | 404 | `not found` |
| `GET /poe2/api/data/index-state` | 200 | `economyLeagues` = Standard, Hardcore, both `indexed:false`; old leagues: Forbidden Rites, Runes of Aldur |
| `GET /poe2/economy` (HTML) | 200 | bot-check page only, no API paths visible |

## Conclusion
- No machine-readable PoE2 unique-price endpoint is available today (exchange API has no unique types; stash-style API absent). Between leagues, no economy league is indexed either.
- **Gate outcome (per validation decision 2026-12-09):** phase 4 does NOT depend on live unique prices. Uniques are allowed in builds with a **"price unknown" badge**; budget tiers use a **curated cheap-unique list** (static JSON, per pin) instead of prices. Currency overview (`type=Currency`) stays usable for divine↔exalted conversion if needed.
- Re-check when a new league starts (poe.ninja may add unique types to the exchange API). Code path: `price/overview_category_map.rs` (unique categories → None today).

## Unresolved questions
1. Does poe.ninja expose PoE2 unique prices under a not-yet-public path (SPA bundle hidden behind bot check)? Not pursued: scraping the bundle is brittle and against the anti-ban spirit.
