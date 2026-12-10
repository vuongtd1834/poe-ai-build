//! Replace supports PoB reports as not applied (`SupportNotApplied: <gem>` warning) with the
//! next compatible alternates. The static compatibility list (audit A11) cannot see skill
//! types a weapon or another gem adds at runtime (calibration: Culmination II on a
//! quarterstaff Glacial Cascade), so PoB's own verdict on the built group is final.

use super::gem_planner::GemPlan;
use crate::optimizer::build_session::{BuildSession, EngineError};
use crate::pob_worker::build_ops::BuildOp;
use crate::pob_worker::rpc_protocol::StatsSummary;

const MAX_ROUNDS: usize = 3;

fn unapplied(stats: &StatsSummary) -> Vec<String> {
    stats
        .warnings
        .iter()
        .filter_map(|w| w.strip_prefix("SupportNotApplied: "))
        .map(str::to_string)
        .collect()
}

/// Commit replacement groups until PoB applies every support (or alternates run out);
/// `plan` is updated to the group in the build. Returns the latest stats.
pub fn replace_unapplied_supports(
    s: &mut dyn BuildSession,
    plan: &mut GemPlan,
    mut stats: StatsSummary,
) -> Result<StatsSummary, EngineError> {
    let size = plan.gems.len();
    for _ in 0..MAX_ROUNDS {
        let bad = unapplied(&stats);
        if bad.is_empty() {
            break;
        }
        // Index 0 is the active skill; only supports are replaced.
        let active = plan.gems[0].clone();
        let mut supports: Vec<_> = plan.gems[1..]
            .iter()
            .filter(|g| !bad.contains(&g.name))
            .cloned()
            .collect();
        plan.alternates.retain(|g| !bad.contains(&g.name));
        while supports.len() + 1 < size && !plan.alternates.is_empty() {
            supports.push(plan.alternates.remove(0));
        }
        plan.gems = std::iter::once(active).chain(supports).collect();
        stats = s.commit(&[BuildOp::SetSkillGroup {
            index: 1,
            gems: plan.gems.clone(),
            main: true,
            include_in_full_dps: true,
        }])?;
    }
    Ok(stats)
}
