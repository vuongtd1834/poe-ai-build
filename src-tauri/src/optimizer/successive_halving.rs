//! Successive halving between the skeleton stage and the expensive endgame optimization:
//! keep the best `KEEP_FRACTION` of the skeletons (at least `MIN_KEEP`). Callers run one
//! deficit-fix pass on invalid skeletons first, so a combo is never pruned for an attribute
//! gap a few node flips would close (audit A5).

pub const KEEP_FRACTION: f64 = 0.6;
pub const MIN_KEEP: usize = 6;

/// Indices of the survivors, best first (ties: lower index). `None` = skeleton failed.
pub fn survivors(scores: &[Option<f64>]) -> Vec<usize> {
    let mut ranked: Vec<(usize, f64)> = scores
        .iter()
        .enumerate()
        // Non-finite scores (should not happen) never survive: NaN would sort first.
        .filter_map(|(i, s)| s.filter(|v| v.is_finite()).map(|s| (i, s)))
        .collect();
    ranked.sort_by(|a, b| b.1.total_cmp(&a.1).then(a.0.cmp(&b.0)));
    let keep = ((ranked.len() as f64 * KEEP_FRACTION).ceil() as usize)
        .max(MIN_KEEP)
        .min(ranked.len());
    ranked.into_iter().take(keep).map(|(i, _)| i).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_sixty_percent_but_at_least_six_and_skips_failures() {
        let ten: Vec<_> = (0..10).map(|i| Some(i as f64)).collect();
        assert_eq!(survivors(&ten), vec![9, 8, 7, 6, 5, 4]);
        let twenty: Vec<_> = (0..20).map(|i| Some(-(i as f64))).collect();
        assert_eq!(survivors(&twenty).len(), 12);
        assert_eq!(
            survivors(&twenty)[0],
            0,
            "negative scores: higher is better"
        );
        let few = vec![Some(1.0), None, Some(3.0)];
        assert_eq!(
            survivors(&few),
            vec![2, 0],
            "failed skeletons are not survivors"
        );
    }
}
