-- Eval paths (audit A12, spike 0a):
--   fast     calcs.getMiscCalculator calcFn with an override; build untouched (~2 ms synthetic)
--   snapshot snapshot -> apply -> recalc -> read -> restore -> recalc (~70-110 ms)
--   commit   snapshot -> apply -> recalc; on error restore (transactional)
-- calcFn is rebuilt lazily after every committed change (generation counter).
local M = {}
pobai.eval = M

pobai.generation = 0
local calc_fn, calc_fn_generation = nil, -1

function M.invalidate()
	pobai.generation = pobai.generation + 1
	pobai.attr.reset_cache()
end

-- Restore after a snapshot eval / failed commit. If restoring itself fails the build is in
-- an unknown state: raise worker_dirty (never a per-candidate error) so Rust respawns (review M2).
local function restore_or_dirty(snap)
	local ok, err = pcall(function()
		pobai.snap.restore(snap)
		pobai.snap.recalc()
	end)
	if not ok then
		M.invalidate()
		error("worker_dirty: restore failed: " .. tostring(err), 0)
	end
end

local function current_calc_fn()
	if calc_fn_generation ~= pobai.generation then
		calc_fn = build.calcsTab.calcs.getMiscCalculator(build)
		calc_fn_generation = pobai.generation
	end
	return calc_fn
end

local function eval_fast(override)
	-- useFullDPS = true: same DPS roll-up the committed build shows (Full DPS flags respected).
	return pobai.stats.summary(current_calc_fn()(override, true))
end

local function apply_all(ops)
	for _, op in ipairs(ops) do pobai.mut.apply(op) end
	pobai.snap.recalc()
end

local function eval_snapshot(ops)
	local snap = pobai.snap.take()
	local ok, res = pcall(function()
		apply_all(ops)
		return pobai.stats.main_summary()
	end)
	restore_or_dirty(snap)
	if not ok then error(res, 0) end
	return res
end

-- One candidate: { path = "fast"|"snapshot", stats = ... } or { path, error = "..." }.
-- force_snapshot is for consistency tests (fast vs snapshot on the same ops).
function M.eval_one(ops, force_snapshot)
	-- Route first so a validation error on a fast candidate is labelled "fast" (review L2).
	local path = (not force_snapshot and pobai.mut.is_fast(ops)) and "fast" or "snapshot"
	local ok, res = pcall(function()
		if path == "fast" then return eval_fast(pobai.mut.fast_override(ops)) end
		return eval_snapshot(ops)
	end)
	if ok then return { path = path, stats = res } end
	if tostring(res):find("worker_dirty:", 1, true) then error(res, 0) end
	return { path = path, error = tostring(res) }
end

-- Health check (review H2): a forced full recalc of the committed build and a fast-path eval
-- with an empty override. Both must equal the committed stats, else live tree state or the
-- cached calcFn drifted.
function M.fingerprint()
	pobai.snap.recalc()
	return { full = pobai.stats.main_summary(), fast = eval_fast({}) }
end

function M.eval_batch(candidates, force_snapshot)
	local results = {}
	for i, ops in ipairs(candidates) do results[i] = M.eval_one(ops, force_snapshot) end
	return pobai.array(results)
end

function M.commit(ops)
	local snap = pobai.snap.take()
	local ok, err = pcall(apply_all, ops)
	if not ok then
		restore_or_dirty(snap)
		error(err, 0)
	end
	M.invalidate()
	return pobai.stats.main_summary()
end
