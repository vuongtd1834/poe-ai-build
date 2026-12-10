-- Headless bridge, derived from PoB-PoE2 src/HeadlessWrapper.lua (MIT).
-- Differences: host-backed Inflate/Deflate/GetTime/paths, no blocking io.read
-- on startup failure, hermetic CI flag, devMode forced off.
-- Receives cfg: { script_path, runtime_path, user_path }.
local cfg = ...
local host = { inflate = __host.inflate, deflate = __host.deflate, now_ms = __host.now_ms,
	log = __host.log, make_dir = __host.make_dir }
__host = nil -- nothing global left for PoB code to tamper with

-- SimpleGraphic API stubs (rendering/input no-ops) were run by the host just before this
-- chunk (embedded simple_graphic_stubs.lua), so no file outside the manifest is needed.

-- Real implementations for the natives PoB needs for calcs + build codes.
Inflate = host.inflate
Deflate = host.deflate
function GetTime() return host.now_ms() end
function GetScriptPath() return cfg.script_path end
function GetRuntimePath() return cfg.runtime_path end
function GetUserPath() return cfg.user_path end
function GetWorkDir() return cfg.script_path end
function MakeDir(path) return host.make_dir(path) end
function GetVirtualScreenSize() return 1920, 1080 end
function ConPrintf(fmt, ...) host.log(string.format(fmt, ...)) end
function Exit() end
function Restart() end

-- Command-line args table (standalone luajit provides it; Main.lua reads arg[1] for a build path).
arg = {}

-- Callbacks (same as HeadlessWrapper).
__callbackTable__ = {}
function runCallback(name, ...)
	if __callbackTable__[name] then
		return __callbackTable__[name](...)
	elseif __mainObject__ and __mainObject__[name] then
		return __mainObject__[name](__mainObject__, ...)
	end
end

-- lcurl is network: never available to the worker.
local l_require = require
function require(name)
	if name == "lcurl.safe" then return end
	return l_require(name)
end

-- Hermetic launch flags (audit A15). Launch.lua turns devMode on when the
-- manifest has no branch/platform (source checkout); dev mode would point
-- userPath at the script dir. Force it off right before Main initialises.
local orig_pload = PLoadModule
function PLoadModule(name, ...)
	if name == "Modules/Main" and __mainObject__ then __mainObject__.devMode = false end
	return orig_pload(name, ...)
end

dofile("Launch.lua")

__mainObject__.continuousIntegrationMode = nil -- hermetic: CI unset (A15)
-- No update checks from the worker (network is Rust-only).
function __mainObject__:CheckForUpdate() end

runCallback("OnInit")
runCallback("OnFrame")

if __mainObject__.promptMsg then
	error("PoB startup failed: " .. tostring(__mainObject__.promptMsg), 0)
end

build = __mainObject__.main.modes["BUILD"]

function newBuild()
	if GlobalCache and GlobalCache.cachedData then wipeGlobalCache() end
	__mainObject__.main:SetMode("BUILD", false, "pob-ai")
	runCallback("OnFrame")
	build = __mainObject__.main.modes["BUILD"]
end

function loadBuildFromXML(xmlText, name)
	__mainObject__.main:SetMode("BUILD", false, name or "", xmlText)
	runCallback("OnFrame")
	build = __mainObject__.main.modes["BUILD"]
end
