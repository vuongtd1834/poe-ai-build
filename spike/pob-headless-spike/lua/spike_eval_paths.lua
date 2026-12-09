-- Eval-path benchmark functions (audit A12). Loaded after spike_probe.lua.
local calcs, recalc, pick = spike._calcs, spike._recalc, spike._pick

-- Bench delta: a regular node plus its whole path (what AllocNode would add).
-- Attribute nodes on the path get option 1 first, exactly like AllocNode's default.
-- Only a delta that moves at least one compared stat is accepted (otherwise path
-- agreement would be vacuous: a path ignoring addNodes would also "agree").
local bench_node, bench_add, base_fingerprint

local function path_delta(node)
	local add = {}
	for _, n in ipairs(node.path) do
		if n.isAttribute then build.spec:SwitchAttributeNode(n.id, 1) end
		add[n] = true
	end
	build.spec:BuildAllDependsAndPaths()
	return add
end

local function direct_eval(add)
	local env = calcs().initEnv(build, "CALCULATOR", { addNodes = add })
	calcs().perform(env)
	return pick(env.player.output)
end

local function stats_differ(a, b)
	for k, v in pairs(a) do
		if b[k] ~= v then return true end
	end
	return false
end

function spike.pick_bench_node()
	local candidates = {}
	for _, node in pairs(build.spec.nodes) do
		if not node.alloc and node.path and node.type == "Normal" and not node.ascendancyName and not node.isAttribute then
			candidates[#candidates + 1] = node
		end
	end
	table.sort(candidates, function(x, y)
		if #x.path ~= #y.path then return #x.path < #y.path end
		return x.id < y.id
	end)
	base_fingerprint = pick(build.calcsTab.mainOutput)
	for i = 1, math.min(#candidates, 80) do
		local add = path_delta(candidates[i])
		if stats_differ(direct_eval(add), base_fingerprint) then
			bench_node, bench_add = candidates[i], add
			return bench_node.id, #bench_node.path, i
		end
	end
	error("no bench node changes any compared stat")
end

-- After a path ran: base build state must be untouched (same main stats as before).
function spike.base_intact()
	return not stats_differ(base_fingerprint, pick(build.calcsTab.mainOutput))
		and not stats_differ(pick(build.calcsTab.mainOutput), base_fingerprint)
end

-- Path 1: mutate spec + full OnFrame recalc, then revert + re-sync.
-- Revert restores the exact spec snapshot: DeallocNode alone would leave the
-- in-between path nodes allocated when the path is longer than one node.
function spike.eval_onframe()
	local snapshot = build.spec:CreateUndoState()
	build.spec:AllocNode(bench_node)
	recalc()
	local out = pick(build.calcsTab.mainOutput)
	build.spec:RestoreUndoState(snapshot)
	recalc()
	return out
end

-- Path 2: direct initEnv(override) + perform; build state untouched, nothing to revert.
function spike.eval_direct() return direct_eval(bench_add) end

-- Path 3: misc calculator. 3a still runs a full initEnv + perform per call (only
-- the DB caches are shared, so ~= path 2); 3b reuses the previous env (accelerated).
local calc_fn
function spike.prepare_misc() calc_fn = calcs().getMiscCalculator(build) end
function spike.eval_misc()
	return pick(calc_fn({ addNodes = bench_add }, false))
end
function spike.eval_misc_fast()
	return pick(calc_fn({ addNodes = bench_add }, false, {}))
end
