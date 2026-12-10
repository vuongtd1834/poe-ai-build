-- Whole-build snapshot/restore for the snapshot eval path and transactional commits:
-- tree, skill groups, items, config, level. Restore is exact; callers recalc after.
local M = {}
pobai.snap = M

function M.take()
	return {
		spec = build.spec:CreateUndoState(), skills = build.skillsTab:CreateUndoState(),
		items = build.itemsTab:CreateUndoState(), config = build.configTab:CreateUndoState(),
		-- Config placeholders are not part of ConfigTab's undo state (review L11).
		placeholder = copyTable(build.configTab.configSets[build.configTab.activeConfigSetId].placeholder or {}),
		level = build.characterLevel, level_auto = build.characterLevelAutoMode,
	}
end

function M.restore(s)
	build.spec:RestoreUndoState(s.spec)
	build.skillsTab:RestoreUndoState(s.skills)
	build.itemsTab:RestoreUndoState(s.items)
	local config_set = build.configTab.configSets[build.configTab.activeConfigSetId]
	config_set.placeholder = copyTable(s.placeholder)
	build.characterLevel, build.characterLevelAutoMode = s.level, s.level_auto
	-- After level + placeholders: RestoreUndoState's own BuildModList ran too early for them (L9).
	build.configTab:RestoreUndoState(s.config)
	build.buildFlag = true
end

-- Same as Build.lua's level box: clamp 1..100, manual mode, rebuild level-scaled config.
function M.set_level(level)
	build.characterLevel = math.max(1, math.min(100, math.floor(tonumber(level) or 1)))
	build.characterLevelAutoMode = false
	build.configTab:BuildModList()
end

function M.recalc()
	build.buildFlag = true
	runCallback("OnFrame")
end
