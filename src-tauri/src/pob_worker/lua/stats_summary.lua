-- Stats summary for one calc output: selected numbers, ranking DPS, PoB sidebar warnings.
-- Shared by every eval path so fast, snapshot and committed results are comparable.
local M = {}
pobai.stats = M

-- Mark a Lua list so it serialises as a JSON array even when empty.
function pobai.array(t) return setmetatable(t, pobai.array_mt) end

local KEYS = {
	"TotalDPS", "CombinedDPS", "FullDPS", "TotalDot", "TotalDotDPS", "AverageHit", "Speed", "CritChance",
	"Life", "LifeUnreserved", "EnergyShield", "Mana", "ManaUnreserved", "Spirit", "SpiritUnreserved",
	"Evasion", "Armour", "Ward", "MovementSpeedMod", "EffectiveMovementSpeedMod", "AreaOfEffectRadiusMetres",
	"FireResist", "ColdResist", "LightningResist", "ChaosResist",
	"TotalEHP", "PhysicalMaximumHitTaken", "FireMaximumHitTaken", "ColdMaximumHitTaken",
	"LightningMaximumHitTaken", "ChaosMaximumHitTaken",
	"Str", "Dex", "Int", "ReqStr", "ReqDex", "ReqInt",
}

-- Main socket group flagged for Full DPS => rank on FullDPS (A9), else CombinedDPS.
local function main_group_full_dps()
	local group = build.skillsTab.socketGroupList[build.mainSocketGroup or 1]
	return group and group.includeInFullDPS
end

-- PoB's own warnings (Build.lua sidebar): "<stat>: <message>", e.g. "ReqInt: You do not meet ...".
function M.warnings(output)
	local list, seen = {}, {}
	for _, sd in ipairs(build.displayStats) do
		if sd.stat and sd.warnFunc then
			local v = output[sd.stat]
			if sd.childStat and type(v) == "table" then v = v[sd.childStat] end
			if v ~= nil and type(v) ~= "table" then
				local ok_c, show = pcall(function() return not sd.condFunc or sd.condFunc(v, output) end)
				if ok_c and show then
					local ok_w, msg = pcall(sd.warnFunc, v, output)
					local line = ok_w and type(msg) == "string" and (sd.stat .. ": " .. msg)
					if line and not seen[line] then
						seen[line] = true
						list[#list + 1] = line
					end
				end
			end
		end
	end
	return pobai.array(list)
end

-- Socketed supports PoB did not apply to any active skill of their group (audit A11):
-- "SupportNotApplied: <gem>". Read from the last full calc (mainEnv); fast-path evals never
-- change gems, snapshot evals recalc first, so this always matches the evaluated state.
function M.unapplied_supports()
	local env = build.calcsTab.mainEnv
	local list = {}
	if not (env and env.player) then return list end
	local by_instance, by_group = {}, {}
	for _, skill in ipairs(env.player.activeSkillList or {}) do
		local own = skill.activeEffect and skill.activeEffect.srcInstance
		for _, eff in ipairs(skill.effectList or {}) do
			local ge = eff.grantedEffect
			-- Supports that grant their own skill (Poison Spores) support it: not a real application.
			if ge and ge.support and not (own and eff.srcInstance == own) then
				if eff.srcInstance then by_instance[eff.srcInstance] = true end
				if skill.socketGroup and not (own and own.gemData and own.gemData.grantedEffect and own.gemData.grantedEffect.support) then
					by_group[skill.socketGroup] = by_group[skill.socketGroup] or {}
					by_group[skill.socketGroup][ge.id] = true
				end
			end
		end
	end
	for index, group in ipairs(build.skillsTab.socketGroupList) do
		if group.enabled or index == build.mainSocketGroup then
			for _, gem in ipairs(group.gemList or {}) do
				local ge = gem.gemData and gem.gemData.grantedEffect
				local applied = by_instance[gem] or (by_group[group] and ge and by_group[group][ge.id])
				if ge and ge.support and gem.enabled and not applied then
					list[#list + 1] = "SupportNotApplied: " .. (gem.gemData.name or ge.name or "?")
				end
			end
		end
	end
	return list
end

function M.summary(output)
	local stats = {}
	for _, k in ipairs(KEYS) do
		local v = output[k]
		if type(v) == "number" and v == v then stats[k] = v end -- skip NaN
	end
	local source = "CombinedDPS"
	if main_group_full_dps() and (output.FullDPS or 0) > 0 then
		source = "FullDPS"
	elseif type(output.CombinedDPS) ~= "number" then
		source = "TotalDPS"
	end
	local warnings = M.warnings(output)
	for _, w in ipairs(M.unapplied_supports()) do warnings[#warnings + 1] = w end
	return { dps = stats[source] or 0, dps_source = source, stats = stats, warnings = warnings }
end

function M.main_summary() return M.summary(build.calcsTab.mainOutput) end
