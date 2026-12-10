-- RPC method table. Rust calls pobai.rpc.dispatch(method, params) once per request line.
-- Caller errors raise "invalid_op: ..." / "unknown_method: ..."; anything else maps to "lua".
local M = {}
pobai.rpc = M

local array = pobai.array
local handlers = {}

function M.version_info()
	return { pob_version = tostring(__mainObject__ and __mainObject__.versionNumber or "?"), tree_version = tostring(build.spec.treeVersion) }
end

local function find_class(name)
	for id, class in pairs(build.spec.tree.classes) do
		if class.name == name then return id, class end
	end
	error("invalid_op: unknown class '" .. tostring(name) .. "'", 0)
end

local function decode_code(code)
	local b64 = code:gsub("%s", ""):gsub("-", "+"):gsub("_", "/")
	local xml, err = Inflate(common.base64.decode(b64))
	if not xml then error("invalid_op: bad build code: " .. tostring(err), 0) end
	return xml
end

handlers.ping = function() return "pong" end

handlers.info = function()
	local spec = build.spec
	local used, asc_used = spec:CountAllocNodes()
	local allocated, attrs = {}, {}
	for id, n in pairs(spec.allocNodes) do
		allocated[#allocated + 1] = id
		local attr = n.isAttribute and pobai.attr.current(id)
		if attr then attrs[#attrs + 1] = { node = id, attr = attr } end
	end
	table.sort(allocated)
	table.sort(attrs, function(a, b) return a.node < b.node end)
	-- Same budget rule as Build.lua: level - 1 + quest points (+ extra), capped at the level-100 maximum.
	local acts = build.acts or {}
	local quest = acts[#acts] and acts[#acts].questPoints or 0
	local extra = build.calcsTab.mainOutput and build.calcsTab.mainOutput.ExtraPoints or 0
	local available = math.min(build.characterLevel - 1 + quest + extra, 99 + (build.maxWeaponSets or 0) + extra)
	return {
		class = spec.curClassName, ascendancy = spec.curAscendClassName, level = build.characterLevel,
		points_used = used, points_available = available, ascendancy_points_used = asc_used,
		ascendancy_points_available = 8, allocated = array(allocated), attrs = array(attrs),
		skill_groups = #build.skillsTab.socketGroupList, main_group = build.mainSocketGroup,
		generation = pobai.generation,
	}
end

handlers.new_build = function(p)
	pobai.eval.invalidate() -- first: a failure below must not leave the old calcFn live (review M1)
	newBuild()
	local class_id, class = find_class(p.class)
	build.spec:SelectClass(class_id)
	if p.ascendancy and p.ascendancy ~= "" then
		local found
		for aid, asc in pairs(class.classes) do
			if asc.name == p.ascendancy then build.spec:SelectAscendClass(aid); found = true end
		end
		if not found then error("invalid_op: unknown ascendancy '" .. tostring(p.ascendancy) .. "'", 0) end
	end
	pobai.snap.set_level(p.level or 90)
	pobai.snap.recalc()
	return pobai.stats.main_summary()
end

handlers.load_code = function(p)
	local xml = decode_code(p.code)
	pobai.eval.invalidate()
	loadBuildFromXML(xml, p.name or "pob-ai")
	return pobai.stats.main_summary()
end

handlers.export_code = function()
	local packed, err = Deflate(build:SaveDB("code"))
	if not packed then error("export failed: " .. tostring(err), 0) end
	return (common.base64.encode(packed):gsub("+", "-"):gsub("/", "_"))
end

handlers.calc = function() return pobai.stats.main_summary() end
handlers.commit_ops = function(p) return pobai.eval.commit(p.ops or {}) end
handlers.eval_ops = function(p) return pobai.eval.eval_batch(p.candidates or {}, p.force_snapshot) end
handlers.dump_data = function() return pobai.dump.all() end
handlers.fingerprint = function() return pobai.eval.fingerprint() end

function M.dispatch(method, params)
	local h = handlers[method]
	if not h then error("unknown_method: " .. tostring(method), 0) end
	return h(params or {})
end
