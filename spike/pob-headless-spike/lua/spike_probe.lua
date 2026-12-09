-- Spike probe: build setup, stat extraction, code round-trip and the three
-- end-to-end eval paths (audit A12). Rust drives timing; this file only does work.
spike = {}

local STAT_KEYS = {
	"TotalDPS", "CombinedDPS", "FullDPS", "TotalDot", "AverageHit", "Speed", "CritChance",
	"Life", "EnergyShield", "Mana", "Spirit", "Ward", "Evasion", "Armour",
	"FireResist", "ColdResist", "LightningResist", "ChaosResist",
	"TotalEHP", "PhysicalMaximumHitTaken", "FireMaximumHitTaken",
	"Str", "Dex", "Int",
}

local function calcs() return build.calcsTab.calcs end

local function recalc()
	build.buildFlag = true
	runCallback("OnFrame")
end

-- Pick a stat subset from an output table (numbers only, JSON friendly).
local function pick(output)
	local out = {}
	for _, k in ipairs(STAT_KEYS) do
		if type(output[k]) == "number" then out[k] = output[k] end
	end
	return out
end

local function class_id_by_name(name)
	for id, class in pairs(build.spec.tree.classes) do
		if class.name == name then return id, class end
	end
	error("class not found: " .. name)
end

-- Nearest unallocated regular (non-attribute, non-ascendancy) node by path length, ties by id.
local function nearest_normal_node()
	local best
	for _, node in pairs(build.spec.nodes) do
		if not node.alloc and node.path and node.type == "Normal"
			and not node.ascendancyName and not node.isAttribute then
			if not best or #node.path < #best.path or (#node.path == #best.path and node.id < best.id) then
				best = node
			end
		end
	end
	return best
end

-- Allocate `count` nearest regular nodes (paths pull in attribute nodes, Str by default).
local function alloc_nearest(count)
	for _ = 1, count do
		local node = nearest_normal_node()
		if not node then break end
		build.spec:AllocNode(node)
	end
end

-- Synthetic Sorceress fixture (until user GUI fixtures arrive).
function spike.setup_synthetic(class_name, ascend_name, skill_text, node_count)
	newBuild()
	local class_id, class = class_id_by_name(class_name)
	build.spec:SelectClass(class_id)
	for aid, asc in pairs(class.classes) do
		if asc.name == ascend_name then build.spec:SelectAscendClass(aid) end
	end
	build.characterLevel = 90
	build.characterLevelAutoMode = false
	alloc_nearest(node_count)
	-- Socket groups are separated by a blank line; the first group is the main skill.
	for group in (skill_text .. "\n\n"):gmatch("(.-)\n\n") do
		if group:find("%S") then build.skillsTab:PasteSocketGroup(group) end
	end
	build.mainSocketGroup = 1
	recalc()
	return #build.skillsTab.socketGroupList
end

function spike.load_xml(xml, name) loadBuildFromXML(xml, name or "fixture") end

function spike.decode_code(code)
	local b64 = code:gsub("%s", ""):gsub("-", "+"):gsub("_", "/")
	local raw = common.base64.decode(b64)
	local xml, err = Inflate(raw)
	if not xml then error("decode failed: " .. tostring(err)) end
	return xml
end

function spike.export_code()
	local packed, err = Deflate(build:SaveDB("code"))
	if not packed then error("export failed: " .. tostring(err)) end
	return (common.base64.encode(packed):gsub("+", "-"):gsub("/", "_"))
end

function spike.main_stats() return pick(build.calcsTab.mainOutput) end

-- All numeric output keys containing a DPS-ish token (A9: which keys exist for hit builds).
function spike.dps_keys()
	local keys = {}
	for k, v in pairs(build.calcsTab.mainOutput) do
		if type(v) == "number" and (k:find("DPS") or k:find("Dot") or k:find("Hit")) then
			keys[#keys + 1] = k
		end
	end
	table.sort(keys)
	return table.concat(keys, ",")
end

-- Shared helpers for spike_attribute_probe.lua.
spike._calcs, spike._recalc, spike._pick = calcs, recalc, pick

function spike.info()
	local s = build.spec
	return {
		class = s.curClassName, ascend = s.curAscendClassName, tree = s.treeVersion,
		alloc = s:CountAllocNodes(), groups = #build.skillsTab.socketGroupList,
		attr_api = type(s.SwitchAttributeNode) == "function",
	}
end
