-- Item and skill-gem mutations (set_item / set_skill_group ops), split from build_mutations.lua.
-- Strict: anything PoB cannot parse exactly is an invalid_op, never a silently weaker build.
local M = {}
pobai.gear = M

local function fail(msg) pobai.mut.fail(msg) end

-- PoB item from text; strict: unknown base or any unparsed mod line is an error (templates must be exact).
function M.parse_item(raw)
	local item = new("Item"):Item(raw)
	if not item.base then fail("unknown item base in: " .. tostring(raw):sub(1, 80)) end
	for _, list in ipairs({ item.implicitModLines or {}, item.explicitModLines or {} }) do
		for _, line in ipairs(list) do
			if line.extra then fail("unparsed mod line '" .. tostring(line.line) .. "'") end
		end
	end
	item:NormaliseQuality()
	item:BuildModList()
	return item
end

-- By id when given; by name only if the name is unique (names repeat: Breach variants, Unleash).
local function resolve_gem_id(g)
	if g.id then
		if build.data.gems[g.id] then return g.id end
		fail("unknown gem id '" .. tostring(g.id) .. "'")
	end
	local found
	for id, gem in pairs(build.data.gems) do
		if gem.name == g.name then
			if found then fail("ambiguous gem name '" .. tostring(g.name) .. "' (pass id)") end
			found = id
		end
	end
	return found or fail("unknown gem '" .. tostring(g.name) .. "'")
end

function M.apply_skill_group(op)
	local list = build.skillsTab.socketGroupList
	if op.index < 1 or op.index > #list + 1 then fail("skill group index " .. op.index .. " out of range") end
	local group = { label = "pob-ai", enabled = true, gemList = {}, includeInFullDPS = op.include_in_full_dps or nil }
	for _, g in ipairs(op.gems) do
		group.gemList[#group.gemList + 1] = {
			gemId = resolve_gem_id(g), nameSpec = g.name, level = g.level, quality = g.quality or 0,
			enabled = true, count = 1, enableGlobal1 = true, enableGlobal2 = true, corruptLevel = 0,
		}
	end
	build.skillsTab:ProcessSocketGroup(group)
	list[op.index] = group
	if op.main then build.mainSocketGroup = op.index end
end

function M.apply_item(op)
	local slot = build.itemsTab.slots[op.slot]
	if not slot then fail("unknown slot '" .. tostring(op.slot) .. "'") end
	local item = M.parse_item(op.raw)
	local old = build.itemsTab.items[slot.selItemId]
	build.itemsTab:AddItem(item, true)
	slot:SetSelItemId(item.id)
	if old then build.itemsTab:DeleteItem(old, true) end
	build.itemsTab:PopulateSlots()
end
