-- Data dump for the Rust engine: passive tree graph (current class applied) and gems with a
-- support -> active compatibility list computed by PoB's own skill-type matching (audit A11).
local M = {}
pobai.dump = M

local array = pobai.array

local function sorted_keys(t)
	local keys = {}
	for k, v in pairs(t or {}) do
		if v then keys[#keys + 1] = k end
	end
	table.sort(keys, function(a, b) return tostring(a) < tostring(b) end)
	return keys
end

local function copy_list(t)
	local out = {}
	for i, v in ipairs(t or {}) do out[i] = v end
	return array(out)
end

-- +N granted by an attribute node option ("+5 to Strength" -> 5).
local function attribute_bonus(tree_node)
	local opt = tree_node.options and tree_node.options[1]
	local line = opt and opt.stats and opt.stats[1]
	return line and tonumber(line:match("%+(%d+)")) or nil
end

function M.tree()
	local nodes = {}
	for id, n in pairs(build.spec.nodes) do
		local tn = build.spec.tree.nodes[id]
		if tn then
			local linked = {}
			for _, o in ipairs(n.linked or {}) do linked[#linked + 1] = o.id end
			nodes[#nodes + 1] = {
				id = id, name = n.dn or "", type = n.type, ascendancy = n.ascendancyName,
				is_attribute = n.isAttribute or false, attribute_bonus = n.isAttribute and attribute_bonus(tn) or nil,
				linked = array(linked), stats = copy_list(n.sd),
				unlock_constraint = tn.unlockConstraint ~= nil,
				class_start = tn.classesStart and copy_list(tn.classesStart) or nil,
			}
		end
	end
	table.sort(nodes, function(a, b) return a.id < b.id end)
	local classes = {}
	for cid, c in pairs(build.spec.tree.classes) do
		local asc = {}
		for aid, a in pairs(c.classes or {}) do
			asc[#asc + 1] = { id = aid, name = a.name, start_node = a.startNodeId }
		end
		table.sort(asc, function(a, b) return a.id < b.id end)
		classes[#classes + 1] = {
			id = cid, name = c.name, start_node = c.startNodeId, ascendancies = array(asc),
			-- Class base attributes from the tree data: the class's attribute identity (phase 4).
			base_str = c.base_str or 0, base_dex = c.base_dex or 0, base_int = c.base_int or 0,
		}
	end
	table.sort(classes, function(a, b) return a.id < b.id end)
	return { tree_version = build.spec.treeVersion, nodes = array(nodes), classes = array(classes) }
end

local function type_names(types)
	local names = {}
	for name, id in pairs(SkillType) do
		if types and types[id] then names[#names + 1] = name end
	end
	table.sort(names)
	return array(names)
end

-- Same rule as calcLib.canGrantedEffectSupportActiveSkill for a plain gem-granted active skill.
local function supports(support_effect, active_effect)
	if active_effect.cannotBeSupported then return false end
	local types = active_effect.skillTypes or {}
	local exclude, require = support_effect.excludeSkillTypes or {}, support_effect.requireSkillTypes or {}
	if exclude[1] and calcLib.doesTypeExpressionMatch(exclude, types) then return false end
	return not require[1] or calcLib.doesTypeExpressionMatch(require, types, active_effect.minionSkillTypes)
end

function M.gems()
	local gems, actives = {}, {}
	for id, gem in pairs(build.data.gems) do
		local effect = build.data.skills[gem.grantedEffectId]
		if effect then
			local entry = {
				id = id, name = gem.name, support = effect.support or false, tags = array(sorted_keys(gem.tags)),
				req_str = gem.reqStr or 0, req_dex = gem.reqDex or 0, req_int = gem.reqInt or 0,
				max_level = gem.naturalMaxLevel or 20, family = effect.gemFamily and effect.gemFamily[1] or gem.name,
				skill_types = type_names(effect.skillTypes),
				-- Weapon types the skill needs (empty = no weapon requirement, e.g. spells).
				weapon_types = array(sorted_keys(effect.weaponTypes)),
			}
			gems[#gems + 1] = entry
			if not entry.support and gem.tags and gem.tags.grants_active_skill then
				actives[#actives + 1] = { entry = entry, effect = effect }
			end
			entry._effect = effect
		end
	end
	for _, g in ipairs(gems) do
		if g.support then
			local ok = {}
			for _, a in ipairs(actives) do
				if supports(g._effect, a.effect) then ok[#ok + 1] = a.entry.name end
			end
			table.sort(ok)
			g.supports_actives = array(ok)
		end
	end
	for _, g in ipairs(gems) do g._effect = nil end
	table.sort(gems, function(a, b) return a.id < b.id end)
	return array(gems)
end

-- Unique items for the unique selector (audit A13). `supported`: the current variant parses with
-- no unsupported mod line, so the strict `set_item` accepts it. `raw` is PoB's own text.
function M.uniques()
	local out = {}
	for _, list in pairs(data.uniques) do
		for _, raw in pairs(list) do
			local ok, item = pcall(function() return new("Item"):Item(raw, "UNIQUE", true) end)
			if ok and item and item.base and item.name then
				local supported = true
				for _, l in ipairs(item.explicitModLines or {}) do
					if l.extra then supported = false end
				end
				for _, l in ipairs(item.implicitModLines or {}) do
					if l.extra then supported = false end
				end
				out[#out + 1] = {
					name = item.title or item.name, base = item.baseName, type = item.base.type,
					req_level = item.requirements and item.requirements.level or 0,
					supported = supported, raw = "Rarity: UNIQUE\n" .. raw,
				}
			end
		end
	end
	table.sort(out, function(a, b) return a.name < b.name end)
	return array(out)
end

function M.all()
	return { tree = M.tree(), gems = M.gems(), uniques = M.uniques() }
end
