# Brainstorm: pob-ai — AI phân tích build PoE2 dựa trên engine PoB

Date: 2026-12-09 · Status: agreed, chờ plan

## 1. Problem & requirements

- Desktop app: AI tự phân tích build theo league + class dựa trên **source/engine PoB-PoE2**, không dựa guide KoL.
- Output: ranking **S/A/B/C** các combo skill × ascendancy của 1 class + mỗi build có **budget tier** (league start / mid / endgame / mirror) → xuất **PoB code** import được vào app PoB-PoE2.
- Stack theo `poe-filter-local`: Tauri 2 + React 19 + TS + Vite + Rust (reqwest rustls, thiserror, tokio), i18n en/vi, network chỉ qua Rust, CSP chặn remote, `fs_atomic`, settings store, logging rotate.

### Quyết định đã chốt
| Chủ đề | Chốt |
|---|---|
| Game | PoE2 (PathOfBuilding-PoE2) |
| Tier | Ranking S/A/B/C + Budget tier |
| Mức AI | Hybrid: LLM chọn hướng, engine dựng + tối ưu, PoB calc chấm điểm |
| PoB source | Auto-download release PoB-PoE2 từ GitHub, cache theo version; fallback PoB user đã cài |
| Data ngoài | poe.ninja giá item; patch notes league; poe.ninja builds **chỉ để validate sau** |
| Scoring | Profile có trọng số (Bossing/Mapping/Balanced/HC) |
| LLM | v1: **Claude Code bridge** (spawn `claude -p` user đã login Pro); provider interface để thêm API key sau |
| Thời gian/class | 10–30 phút; LLM ~5–15 lượt |
| Rare item | Template mod theo tier; unique định giá bằng poe.ninja |

## 2. Feasibility evidence
- PoB có `HeadlessWrapper.lua` (dùng cho test suite); bản cài release không kèm file này → phải tự ship bridge.
- `pob-mcp` (Python, PoE2): fork HeadlessWrapper → `pob_bridge.lua`, chạy luajit subprocess JSON-RPC stdio; cần zlib cho build code.
- `poe2-agent` (Rust crate): `mlua` nhúng Lua, `dofile HeadlessWrapper.lua`, đọc `build.calcsTab.mainOutput`; Inflate chưa làm.
- `poe-optimizer`: ~0.2s/candidate với incremental calc, worker persistent; **không hỗ trợ tạo build từ đầu** → đây là phần khó nhất của pob-ai.

## 3. Evaluated approaches

### 3.1 LLM integration (với Claude Pro)
| Option | Pros | Cons |
|---|---|---|
| **A. Claude Code bridge** (chọn) | Dùng quota Pro; hợp lệ (user login binary Claude Code nguyên bản); agent loop + MCP sẵn | Quota Pro thấp; không dùng được `--bare` (bare không đọc OAuth) → `~/.claude` (hooks, CLAUDE.md, skills) bị nạp; latency spawn |
| B. API key (Console) | Full control (tool runner, caching, structured output), ổn định | Trả tiền theo token |
| C. Chỉ MCP server | 0 code LLM | Không có AI UX trong app |
| ✗ Đọc OAuth token từ `~/.claude` gọi API | — | **Cấm** theo legal-and-compliance ("may not collect, store, or intermediate Claude.ai credentials") |

→ Lõi = MCP tool server trong app; A cho v1; B dùng lại cùng tool registry; C có sẵn miễn phí.

### 3.2 Chạy PoB engine
| Option | Pros | Cons |
|---|---|---|
| luajit.exe sidecar (như pob-mcp) | Đã chứng minh | Thêm binary ngoài, lo bản luajit |
| mlua in-process | 1 binary, nhanh | Lua crash/leak/global state ảnh hưởng app; khó song song |
| **Chính app binary ở mode `--pob-worker` (mlua vendored LuaJIT), process con, JSON-RPC stdio** (chọn) | 1 binary, cô lập crash, pool song song N worker, restart khi lỗi | Phải tự shim host funcs (Inflate/Deflate qua flate2, lua-utf8, stub lcurl/graphics) |

### 3.3 Tạo build từ đầu (core khó nhất)
- Full search mọi combo: không khả thi (search space, token).
- **Pipeline chọn:**
  1. **Enumerate** (deterministic, từ data PoB qua worker): skill gems của class/weapon × ascendancy, lọc theo tag tương thích.
  2. **League diff**: diff data PoB version cũ↔mới (gem stats, uniques, tree) + patch notes → "buff/nerf/new".
  3. **LLM shortlist** (1–3 lượt): chọn ~10–15 combo + concept (keystone, cơ chế, unique chủ chốt) kèm lý do.
  4. **Skeleton builder**: tree pathing (Steiner-tree heuristic tới notable/keystone mục tiêu trong ngân sách điểm, tính cả ascendancy + weapon-set passives), gem/support theo tag + spirit, items theo template budget tier.
  5. **Optimizer**: greedy add/remove/swap node, support, unique; chấm bằng PoB calc theo profile; ràng buộc resist cap/EHP tối thiểu.
  6. **Score → tier** S/A/B/C (percentile trong class); LLM viết giải thích (1–2 lượt).
  7. **Validate**: so với poe.ninja builds (chỉ hiển thị, không ảnh hưởng điểm).

## 4. Final architecture

```
React UI: chọn league/class/profile → ranking board S/A/B/C → build detail (tier tabs) → Copy PoB code
  │ invoke/events
Rust core
 ├─ pob_source/   tải + verify + cache release PoB-PoE2 theo tag; fallback install dir
 ├─ pob_worker/   pool process con (--pob-worker, mlua+LuaJIT), RPC: load_xml, calc, query_data, export_code
 ├─ build_engine/ enumerate, skeleton (tree pathing, gems, item templates), scoring profiles
 ├─ optimizer/    greedy search, budget constraints
 ├─ league/       PoB data diff, patch notes ingest
 ├─ price/        poe.ninja (reuse từ poe-filter-local), builds validate
 ├─ mcp_server/   localhost HTTP (127.0.0.1, port ngẫu nhiên, bearer token), tool registry dùng chung
 └─ llm/          trait LlmBackend: ClaudeCodeBridge (v1, spawn `claude -p --output-format stream-json --mcp-config ...`), ApiKey (sau)
```

Reuse từ poe-filter-local: scaffold Tauri/Vite/CI, `http_client`, `fs_atomic`, `settings_store`, `logging_setup`, `app_error`, i18n + key-parity test, poe.ninja provider, league list, anti-ban script.

## 5. Risks & mitigations
| Risk | Mức | Mitigation |
|---|---|---|
| Headless PoB-PoE2 lỗi trên Windows / thiếu native module | Cao | **Phase 0 spike** go/no-go: load PoB-PoE2 trong mlua, calc 1 XML, so số với PoB GUI, đo ms/eval |
| PoB đổi nội bộ mỗi patch → bridge vỡ | Cao | Pin version đã test; contract test bridge cho mỗi version; fallback version cũ |
| Skeleton builder ra build vô nghĩa (tree PoE2 phức tạp) | Cao | Bắt đầu với 1 class; test fixture so với build tay; LLM review skeleton trước khi optimize |
| Quota Pro cạn | TB | LLM chỉ chiến lược (≤15 lượt/class); cache kết quả theo (league, PoB version, class, profile); hiển thị usage |
| `claude -p` nạp `~/.claude` user (hooks/CLAUDE.md) làm lệch hành vi | TB | cwd riêng trong app data; restrict tools chỉ MCP của app; system prompt riêng; kiểm chứng flags (`--strict-mcp-config`, `--allowedTools`, `--system-prompt`...) ở CLI reference khi implement |
| "Tối ưu" = tối ưu số PoB; PoB không đo clear speed/playability | TB | Nói rõ trong UI; profile Mapping dùng proxy AoE; LLM ghi chú playability |
| Rare template không phản ánh giá thật | TB | Ghi rõ là ước lượng; tier = ràng buộc mod tier + giá unique |
| Lisence | Thấp | PoB MIT → NOTICE attribution |
| Anti-ban | Thấp | Không tương tác game; chỉ GitHub + poe.ninja qua Rust, rate-limit sẵn |

## 6. Success metrics
- 100% PoB code xuất ra import được vào PoB-PoE2 GUI; DPS/EHP lệch ≤1% so với GUI.
- Phân tích 1 class ≤30 phút, ≤15 lượt LLM.
- Build tier league start đạt resist cap + EHP tối thiểu theo profile.
- Ranking: hiển thị overlap với top poe.ninja (chỉ tham khảo, không phải target).

## 7. Next steps (phase gợi ý)
0. Spike headless PoB-PoE2 (mlua, Win+Linux, timing) — go/no-go
1. Scaffold từ poe-filter-local + PoB source manager
2. PoB worker pool + RPC + data query
3. Build engine: enumerate, skeleton, item templates, scoring profiles
4. Optimizer
5. MCP server + Claude Code bridge + league diff/patch notes + ranking workflow
6. UI ranking board / build detail / copy code / validate panel; docs, Windows CI

## Unresolved questions
- Patch notes: user dán tay hay app tự fetch (nguồn nào, ToS)?
- Bridge spec tối thiểu: flags `claude -p` nào cô lập được `~/.claude` mà vẫn dùng OAuth — cần verify thực tế.
- PoE2 tree pathing: weapon-set passives / ascendancy constraints cụ thể của PoB-PoE2 hiện tại — làm rõ ở spike.
- Có cần lưu lịch sử phân tích giữa các league (SQLite) hay JSON cache đủ cho v1?
