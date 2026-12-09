-- PoE2 attribute nodes (audit A5): each allocated attribute node needs an explicit Str/Dex/Int choice.
-- AllocNode would silently pick Str; an un-switched node in an addNodes override grants nothing.
local M = {}
pobai.attr = M

local OPTION_NAMES = { str = "Strength", dex = "Dexterity", int = "Intelligence" }
local detached_cache = {}

function M.option_index(tree_node, attr)
	local want = OPTION_NAMES[attr]
	if not want then error("invalid_op: bad attr " .. tostring(attr), 0) end
	for i, opt in ipairs(tree_node.options or {}) do
		if opt.name == want then return i end
	end
	error("invalid_op: node " .. tostring(tree_node.id) .. " has no " .. want .. " option", 0)
end

-- Detached node with `attr` applied, built exactly like PassiveSpec:SwitchAttributeNode builds
-- its hashOverride, but without touching the spec. Used as an addNodes key by the fast path.
function M.detached(id, attr)
	local key = id .. ":" .. attr
	local cached = detached_cache[key]
	if cached then return cached end
	local tree_node = build.spec.tree.nodes[id]
	if not (tree_node and tree_node.isAttribute) then error("invalid_op: node " .. tostring(id) .. " is not an attribute node", 0) end
	local idx = M.option_index(tree_node, attr)
	local node = copyTableSafe(tree_node, true, true)
	build.spec:ReplaceNode(node, tree_node.options[idx])
	build.spec.tree:ProcessStats(node)
	node.allocMode = 0
	detached_cache[key] = node
	return node
end

-- Detached nodes belong to one tree; drop them whenever the build is replaced.
function M.reset_cache() detached_cache = {} end

-- Committed switch (same call as the GUI); caller rebuilds paths once after all switches.
function M.switch(id, attr)
	build.spec:SwitchAttributeNode(id, M.option_index(build.spec.tree.nodes[id], attr))
end

-- Current choice of an allocated attribute node, or nil.
function M.current(id)
	local o = build.spec.hashOverrides[id]
	if not o then return nil end
	for attr, name in pairs(OPTION_NAMES) do
		if o.dn == name then return attr end
	end
end
