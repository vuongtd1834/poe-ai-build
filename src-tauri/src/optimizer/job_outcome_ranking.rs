//! Final ranking and ordering of a finished job's combo outcomes (phase 5).

use super::build_job_types::{ComboOutcome, ComboStatus};
use super::tier_assignment::{assign_ranks, Rank, RankInput};
use crate::build_engine::budget_tiers::Tier;

/// Ranks for optimized combos (failed / pruned excluded from the percentile base), then order:
/// ranked by (rank, endgame score), then pruned by skeleton score, then failed.
pub fn rank_and_sort(outcomes: &mut [ComboOutcome], total_weight: f64) {
    let ranked: Vec<usize> = (0..outcomes.len())
        // Only finite endgame scores are ranked (NaN would disable the gap guards).
        .filter(|&i| {
            outcomes[i]
                .endgame
                .as_ref()
                .is_some_and(|e| e.score.is_finite())
        })
        .collect();
    let inputs: Vec<RankInput> = ranked
        .iter()
        .map(|&i| RankInput {
            endgame_score: outcomes[i].endgame.as_ref().map_or(f64::MIN, |e| e.score),
            league_start_valid: outcomes[i]
                .tiers
                .iter()
                .any(|t| t.tier == Tier::LeagueStart && t.valid),
        })
        .collect();
    for (&i, rank) in ranked.iter().zip(assign_ranks(&inputs, total_weight)) {
        // An endgame build PoB flags as broken (unmet requirements, unapplied supports) is
        // never recommended above C (review P5-M6).
        let valid = outcomes[i].endgame.as_ref().is_some_and(|e| e.valid);
        outcomes[i].rank = Some(if valid { rank } else { Rank::C });
    }
    let key = |o: &ComboOutcome| {
        let group = match o.status {
            ComboStatus::Ok | ComboStatus::Invalid => 0,
            ComboStatus::Pruned => 1,
            ComboStatus::Failed { .. } => 2,
        };
        let score = o
            .endgame
            .as_ref()
            .map(|e| e.score)
            .or(o.skeleton_score)
            .unwrap_or(f64::MIN);
        (group, o.rank, -score)
    };
    outcomes.sort_by(|a, b| {
        let (ka, kb) = (key(a), key(b));
        ka.0.cmp(&kb.0)
            .then(ka.1.cmp(&kb.1))
            .then(ka.2.total_cmp(&kb.2))
            .then(a.combo.combo_id.cmp(&b.combo.combo_id))
    });
}
