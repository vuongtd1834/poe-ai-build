-- Build mutations (ops from build_ops.rs). Two consumers:
--   apply(op)          mutate the live build (commit and snapshot eval paths)
--   fast_override(ops) express ops as a calcFn override without touching the build
-- Node ops name exact node sets; both consumers validate the SAME connectivity rule.
local M = {}
pobai.mut = M

function M.fail(msg) error("invalid_op: " .. msg, 0) end
local fail = M.fail

local function spec_node(id)
	local n = build.spec.nodes[id]
	if not n then fail("unknown node " .. tostring(id)) end
	return n
end

local function attr_map(op)
	local m = {}
	for _, c in ipairs(op.attrs or {}) do m[c.node] = c.attr end
	return m
end

-- Every node of `set` ([id] = node) must reach an allocated class/ascendancy start through `set`,
-- moving only between nodes of the same ascendancy (nil for the main tree), as PoB pathing does.
function M.check_connected(set)
	local seen, queue, head = {}, {}, 1
	for id, n in pairs(set) do
		if n.type == "ClassStart" or n.type == "AscendClassStart" then
			seen[id] = true
			queue[#queue + 1] = n
		end
	end
	while queue[head] do
		local n = queue[head]
		head = head + 1
		for _, o in ipairs(n.linked) do
			if set[o.id] and not seen[o.id] and n.ascendancyName == o.ascendancyName then
				seen[o.id] = true
				queue[#queue + 1] = o
			end
		end
	end
	for id in pairs(set) do
		if not seen[id] then fail("node " .. id .. " would be disconnected") end
	end
end

-- Allocated set after the node ops of `ops` ([id] = spec node), validated.
local function resulting_set(ops)
	local set = {}
	for id, n in pairs(build.spec.allocNodes) do set[id] = n end
	local touched = false
	for _, op in ipairs(ops) do
		if op.op == "alloc" then
			local attrs = attr_map(op)
			for _, id in ipairs(op.nodes) do
				local n = spec_node(id)
				if set[id] then fail("node " .. id .. " already allocated") end
				if n.isAttribute and not attrs[id] then fail("attribute node " .. id .. " needs attr") end
				if n.type == "ClassStart" or n.type == "AscendClassStart" then fail("cannot alloc start node " .. id) end
				set[id] = n
			end
			touched = true
		elseif op.op == "dealloc" then
			for _, id in ipairs(op.nodes) do
				local n = spec_node(id)
				if not set[id] then fail("node " .. id .. " not allocated") end
				if n.type == "ClassStart" or n.type == "AscendClassStart" then fail("cannot dealloc start node " .. id) end
				set[id] = nil
			end
			touched = true
		elseif op.op == "set_attr" then
			local n = spec_node(op.node)
			if not (set[op.node] and n.isAttribute) then fail("set_attr needs an allocated attribute node: " .. op.node) end
		end
	end
	if touched then M.check_connected(set) end
	return set
end

-- Mutate the live build. Node ops validate first, then allocate exactly the listed nodes.
function M.apply(op)
	local spec = build.spec
	if op.op == "alloc" or op.op == "dealloc" or op.op == "set_attr" then
		resulting_set({ op })
		if op.op == "alloc" then
			local attrs = attr_map(op)
			for _, id in ipairs(op.nodes) do
				local n = spec.nodes[id]
				n.alloc, n.allocMode = true, 0
				spec.allocNodes[id] = n
				if n.isAttribute then pobai.attr.switch(id, attrs[id]) end
			end
		elseif op.op == "dealloc" then
			for _, id in ipairs(op.nodes) do
				local n = spec.nodes[id]
				if n.isAttribute then spec.hashOverrides[id] = nil end
				spec:DeallocSingleNode(n)
			end
		else
			pobai.attr.switch(op.node, op.attr)
		end
		spec:BuildAllDependsAndPaths()
	elseif op.op == "set_skill_group" then
		pobai.gear.apply_skill_group(op)
	elseif op.op == "set_item" then
		pobai.gear.apply_item(op)
	elseif op.op == "set_config" then
		build.configTab.input[op.var] = op.value
		build.configTab:BuildModList()
	elseif op.op == "set_level" then
		pobai.snap.set_level(op.level)
	else
		fail("unknown op '" .. tostring(op.op) .. "'")
	end
	build.buildFlag = true
end

local FAST_OPS = { alloc = true, dealloc = true, set_attr = true, set_item = true }

-- calcFn override for `ops`, or nil when an op needs the snapshot path.
-- Fast-path routing: only tree/attr ops plus at most one item swap.
function M.is_fast(ops)
	local items = 0
	for _, op in ipairs(ops) do
		if not FAST_OPS[op.op] then return false end
		if op.op == "set_item" then items = items + 1 end
	end
	return items <= 1
end

-- calcFn override for fast ops (callers route with is_fast first); validates like commit.
function M.fast_override(ops)
	resulting_set(ops)
	local add, remove, override = {}, {}, {}
	for _, op in ipairs(ops) do
		if op.op == "alloc" then
			local attrs = attr_map(op)
			for _, id in ipairs(op.nodes) do
				local n = build.spec.nodes[id]
				add[n.isAttribute and pobai.attr.detached(id, attrs[id]) or n] = true
			end
		elseif op.op == "dealloc" then
			for _, id in ipairs(op.nodes) do remove[build.spec.nodes[id]] = true end
		elseif op.op == "set_attr" then
			remove[build.spec.nodes[op.node]] = true
			add[pobai.attr.detached(op.node, op.attr)] = true
		else
			local slot = build.itemsTab.slots[op.slot]
			if not slot then fail("unknown slot '" .. tostring(op.slot) .. "'") end
			override.repSlotName, override.repItem = op.slot, pobai.gear.parse_item(op.raw)
		end
	end
	if next(add) then override.addNodes = add end
	if next(remove) then override.removeNodes = remove end
	return override
end
