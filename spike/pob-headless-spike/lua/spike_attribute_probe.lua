-- Attribute-node probes (audit A5). Loaded after spike_probe.lua.
local calcs, recalc, pick = spike._calcs, spike._recalc, spike._pick

-- Nearest unallocated attribute node (PoE2: Str/Dex/Int choice per node).
local function nearest_attribute_node()
	local target
	for _, node in pairs(build.spec.nodes) do
		if node.isAttribute and node.options and not node.alloc and node.path then
			if not target or #node.path < #target.path or (#node.path == #target.path and node.id < target.id) then
				target = node
			end
		end
	end
	return target
end

-- Choose an attribute option. The override only reaches spec.nodes on rebuild.
local function switch_attribute(node, index)
	build.spec:SwitchAttributeNode(node.id, index)
	build.spec:BuildAllDependsAndPaths()
end

-- A5: an attribute node evaluated via addNodes override (no spec mutation) must
-- match allocating it for real with the same option. Returns both Int values.
function spike.attribute_override_probe()
	local node = nearest_attribute_node()
	if not node then return { node = -1 } end
	local last = #node.options
	local snapshot = build.spec:CreateUndoState()
	switch_attribute(node, last)
	local env = calcs().initEnv(build, "CALCULATOR", { addNodes = { [node] = true } })
	calcs().perform(env)
	local via_override = pick(env.player.output)
	build.spec.attributeIndex = last
	build.spec:AllocNode(node)
	recalc()
	local via_alloc = pick(build.calcsTab.mainOutput)
	build.spec:RestoreUndoState(snapshot)
	build.spec.attributeIndex = nil
	recalc()
	return { node = node.id, path_len = #node.path, option = last,
		override_int = via_override.Int, alloc_int = via_alloc.Int,
		override_life = via_override.Life, alloc_life = via_alloc.Life }
end

-- A5: allocate the nearest attribute node, then flip first -> last option.
function spike.attribute_probe()
	local node = nearest_attribute_node()
	if not node then return { node = -1 } end
	build.spec:AllocNode(node)
	switch_attribute(node, 1); recalc()
	local a = pick(build.calcsTab.mainOutput)
	switch_attribute(node, #node.options); recalc()
	local b = pick(build.calcsTab.mainOutput)
	return { node = node.id, options = #node.options,
		first_str = a.Str, first_int = a.Int, last_str = b.Str, last_int = b.Int }
end
