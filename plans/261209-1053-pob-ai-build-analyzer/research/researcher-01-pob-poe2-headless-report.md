# Research 01: PathOfBuilding-PoE2 headless

Method: GitHub API + raw.githubusercontent (git clone timed out). [U] = unverified/from memory.

## 0. Source tree (master, PoE2 repo)
- `src/HeadlessWrapper.lua`, `src/_SimpleGraphic.def.lua`, `src/Launch.lua`, `UpdateCheck.lua`, `UpdateApply.lua`, `GameVersions.lua`; dirs `src/Data/`, `Classes/`, `Modules/`, `Assets/`, `Export/`, `TreeData/`.
- Root: `manifest.xml`, `manifest.cfg`, `runtime/`, `runtime-win32.zip`, `spec/`, `tests/`, `changelog.txt`.

## 1. HeadlessWrapper
- Flow: `dofile("_SimpleGraphic.def.lua")` (stubs) → `dofile("Launch.lua")` → `runCallback("OnInit")` → `runCallback("OnFrame")`. Launch.lua calls SetMainObject; build = `__mainObject__.main.modes["BUILD"]`.
- Real impls in wrapper: LoadModule, PLoadModule, PCall, SetCallback/GetCallback/runCallback, SetMainObject; helpers `newBuild()`, `loadBuildFromXML(xml,name)`, `loadBuildFromJSON` (dkjson); `require` override returns nothing for `lcurl.safe`.
- Stubs: rendering, window/input, GetScreenSize 1920x1080, **GetTime 0** (time caches frozen), paths "", fs/process no-ops, image handles.
- Native deps: **zlib** Inflate/Deflate (pob-mcp: LuaJIT FFI raw deflate windowBits -15, level 9; silently returns "" if lib missing → make loud). lcurl stubbed. dkjson pure Lua. sha1/base64 in PoB Common [U].
- **pob-ai choice:** implement `Inflate`/`Deflate` in Rust (flate2 raw deflate) and register as Lua globals via mlua → no zlib DLL, no FFI.
- stdout reserved for protocol; redirect print/ConPrintf to stderr/log.
- `__mainObject__.continuousIntegrationMode = os.getenv("CI")` skips ModCache load (startup speed vs accuracy: check).

## 2. Distribution / versioning
- `manifest.xml`: `<Version number="0.24.0"/>`; `<Source part="default|runtime|program|tree" url="https://raw.githubusercontent.com/PathOfBuildingCommunity/PathOfBuilding-PoE2/{branch}/src/">`; `<File name part sha1/>` entries.
- Updater = manifest-driven per-file download from raw.githubusercontent + sha1 verify.
- **pob-ai source manager:** fetch `manifest.xml` at tag/ref → download every File part=program/tree/default → verify sha1 → store `<data>/pob/<version>/src/`. Or download tag source archive (codeload zip) and verify against manifest. Version = manifest `<Version number>`.
- Release assets format on GitHub Releases: [U] check.

## 3. Build XML + code
- Code: decode = strip ws, `-`→`+`, `_`→`/`, base64 decode, raw inflate. Encode = `build:SaveDB("code")` XML → raw deflate L9 → base64 → `+`→`-`, `/`→`_` (padding [U]).
- XML [U for PoE2 specifics]: root `<PathOfBuilding2>`?; `<Build level className ascendClassName mainSocketGroup targetVersion>`, `<Tree activeSpec><Spec treeVersion classId ascendClassId nodes=... >` (weapon-set nodes PoE2 [U]), `<Skills><SkillSet><Skill slot enabled mainActiveSkill><Gem nameSpec skillId level quality enabled/>`, `<Items><ItemSet><Slot name itemId/>` + `<Item id>` raw text, `<Config><Input name value/>`.
- **Preferred:** don't hand-write XML; mutate build via PoB Lua API in worker, then `SaveDB`. Wrong gem/class id = silent failure → validate ids.

## 4. Driving calcs
- Load: `main:SetMode("BUILD", false, name, xml)` + OnFrame. New: `newBuild()`.
- Recalc: `build.buildFlag = true; runCallback("OnFrame")`; after gem/item mutation also ProcessSocketGroup / `configTab:BuildModList()`.
- Output: `build.calcsTab.mainOutput[key]`; verified keys Life, EnergyShield, Fire/Cold/Lightning/ChaosResist, ChaosInoculation. TotalDPS/CombinedDPS/TotalEHP [U] → dump keys at spike.
- Fast incremental calc: not found in pob-mcp (full frame recalc). poe-optimizer 0.2s claim unverified → [U] PoB has `calcs.getMiscCalculator`-style; benchmark at spike.

## 5. Data
- `src/Data/` (Skills, Gems, Uniques, ModItem*, Bases [U names]), `src/TreeData/<ver>/` (tree; class/ascendancy ids), `src/Classes/`, `src/Modules/` (Calcs, Build, Common).
- PoE2 specifics (weapon-set passives, spirit, support limits, uncut gems) [U] → verify at spike.
- **Approach:** query data via Lua worker RPC (`data.skills`, `data.uniques`, tree nodes) — no Lua parsing in Rust.

## 6. Pitfalls
- Heavy startup (Launch + Data + ModCache) → long-lived workers, measure.
- One Lua state handles sequential builds (pob-mcp) — leaks untested → recycle worker every N builds.
- Memory/worker unknown (expect 100s MB) → pool size = f(RAM, cores).
- LuaJIT ok for PoB (5.1 API). mlua `luajit` + `vendored` features.
- Windows: run with cwd=`<pob>/src`, absolute paths, PoB uses `/`.
- GetTime=0.

## Unresolved
1. GitHub Releases asset format (src included?).
2. PoE2 XML root + weapon-set/spec attributes.
3. mainOutput keys for DPS/EHP/max hit.
4. Sequential-load memory growth (benchmark).
5. Incremental calc API + real ms/eval.
6. PoE2 mechanics data locations.
