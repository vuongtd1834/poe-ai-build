-- Sandbox prelude: runs BEFORE any PoB code (audit A2).
-- Receives a config table: { env = { CI = "..." }, package_path = "..." }.
-- Strips dangerous stdlib entry points, enforces text-only chunks, and routes
-- all file access through the host path policy. Host functions are captured in
-- locals here, so later Lua code overwriting the __host table cannot bypass them.
local cfg = ...
local path_allowed, host_log = __host.path_allowed, __host.log
__host.path_allowed = nil -- policy check stays private to this prelude
local raw_open, raw_load = io.open, load
local raw_remove, raw_rename = os.remove, os.rename
local sfmt, tconcat, select, tostring = string.format, table.concat, select, tostring

-- Records sandbox denials so the spike report can list what PoB actually needs.
__sandbox_denials = {}
local function deny(what)
	__sandbox_denials[#__sandbox_denials + 1] = what
	return nil, "sandbox: " .. what .. " denied"
end

local function is_binary(chunk)
	return type(chunk) == "string" and chunk:byte(1) == 27
end

-- stdout is the protocol channel: everything printed goes to stderr.
function print(...)
	local parts = {}
	for i = 1, select("#", ...) do parts[i] = tostring((select(i, ...))) end
	host_log(tconcat(parts, "\t"))
end

-- Text-only loaders (no bytecode), file loads checked against the policy.
-- Mode "t" is forced for strings AND reader functions / buffers; LuaJIT's
-- loadstring is an alias of load, so route it through the same wrapper.
function load(chunk, name, mode, env)
	if is_binary(chunk) then return deny("binary chunk") end
	return raw_load(chunk, name, "t", env)
end
function loadstring(s, name) return load(s, name) end
-- Reads the file itself: PoB files start with "#@ SimpleGraphic", which current
-- LuaJIT parses as a (bad) line directive. Commenting it out keeps line numbers.
function loadfile(path, mode, env)
	if path == nil then return deny("loadfile(stdin)") end
	if not path_allowed(path, false) then return deny("loadfile " .. path) end
	local f, err = raw_open(path, "rb")
	if not f then return nil, err end
	local text = f:read("*a")
	f:close()
	if is_binary(text) then return deny("binary chunk " .. path) end
	if text:byte(1) == 35 then text = "--" .. text end -- '#'
	return raw_load(text, "@" .. path, "t", env)
end
function dofile(path)
	local fn, err = loadfile(path)
	if not fn then error(err, 2) end
	return fn()
end
string.dump = nil

-- io: open/lines via policy; no popen, no stdin reads, writes go to stderr.
local io_open = function(path, mode)
	mode = mode or "r"
	local write = mode:find("[wa+]") ~= nil
	if not path_allowed(path, write) then
		return deny(sfmt("io.open %s (%s)", tostring(path), mode))
	end
	return raw_open(path, mode)
end
io = {
	open = io_open,
	lines = function(path, ...)
		if path == nil then error("sandbox: io.lines(stdin) denied", 2) end
		local f, err = io_open(path, "r")
		if not f then error(err, 2) end
		return f:lines(...)
	end,
	write = function(...) host_log(tconcat({ ... })) end,
	read = function() deny("io.read"); return nil end,
}

-- os: hermetic getenv, file ops confined to write roots, no exec/exit.
local env = cfg.env or {}
local os_time, os_clock, os_date, os_difftime = os.time, os.clock, os.date, os.difftime
os = {
	time = os_time, clock = os_clock, date = os_date, difftime = os_difftime,
	getenv = function(name) return env[name] end,
	remove = function(path)
		if not path_allowed(path, true) then return deny("os.remove " .. tostring(path)) end
		return raw_remove(path)
	end,
	rename = function(a, b)
		if not (path_allowed(a, true) and path_allowed(b, true)) then
			return deny("os.rename " .. tostring(a))
		end
		return raw_rename(a, b)
	end,
}

-- package: preload + one Lua searcher over a FIXED path list that loads through
-- the sandboxed loadfile (policy + text-only). LuaJIT's built-in file searcher
-- opens files in C and accepts bytecode, so it is dropped with the C loaders.
local search_patterns = {}
for pattern in cfg.package_path:gmatch("[^;]+") do search_patterns[#search_patterns + 1] = pattern end
local preload_loader = package.loaders[1]
local function sandboxed_lua_searcher(name)
	local rel = name:gsub("%.", "/")
	local tried = {}
	for _, pattern in ipairs(search_patterns) do
		local file = pattern:gsub("%?", function() return rel end)
		local f = path_allowed(file, false) and raw_open(file, "rb")
		if f then
			f:close()
			local fn, err = loadfile(file)
			if not fn then error(sfmt("error loading module '%s' from '%s':\n\t%s", name, file, tostring(err)), 2) end
			return fn
		end
		tried[#tried + 1] = "\n\tno file '" .. file .. "'"
	end
	return tconcat(tried)
end
package.loaders = { preload_loader, sandboxed_lua_searcher }
package.loadlib = nil
package.cpath = ""
package.path = cfg.package_path -- informational only; the searcher uses search_patterns
-- Drop LuaJIT pre-registered modules (jit.util, jit.profile, string.buffer, ffi, ...).
-- lua-utf8 is a C module in the GUI runtime; PoB only uses it for number
-- formatting (reverse/gsub/find/sub with ASCII separators), so alias string.
package.preload = {
	["lua-utf8"] = function() return setmetatable({}, { __index = string }) end,
}

-- jit: PoB's Launch.lua calls jit.opt.start; keep opt/version/status only.
if jit then
	jit = { opt = jit.opt, version = jit.version, version_num = jit.version_num,
		status = jit.status, on = jit.on, off = jit.off, flush = jit.flush,
		os = jit.os, arch = jit.arch }
	package.loaded["jit"] = jit
end

-- Remove remaining escape hatches from package.loaded.
package.loaded["io"] = io
package.loaded["os"] = os
for _, name in ipairs({ "debug", "ffi", "jit.util", "jit.profile", "string.buffer", "table.new", "table.clear" }) do
	package.loaded[name] = nil
end
