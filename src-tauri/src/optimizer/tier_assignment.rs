//! Rank letters for optimized combos (audit A6, A14): percentile of the endgame score among
//! the combos that produced a result (failed combos are excluded from the base), with two
//! guards on the log scale: a build ln 2 · W below the best (half its "value") is C, and with
//! fewer than 4 results a gap over 0.1 · W cannot be S. A combo whose league-start build is
//! invalid is never better than B.

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum Rank {
    S,
    A,
    B,
    C,
}

#[derive(Debug, Clone, PartialEq)]
pub struct RankInput {
    pub endgame_score: f64,
    pub league_start_valid: bool,
}

/// Rank per input, same order as `items`. `total_weight` = Σ profile weights (W).
pub fn assign_ranks(items: &[RankInput], total_weight: f64) -> Vec<Rank> {
    let n = items.len();
    let mut order: Vec<usize> = (0..n).collect();
    // Best first; ties keep input order (inputs are already deterministic).
    order.sort_by(|&a, &b| {
        items[b]
            .endgame_score
            .total_cmp(&items[a].endgame_score)
            .then(a.cmp(&b))
    });
    let best = order
        .first()
        .map(|&i| items[i].endgame_score)
        .unwrap_or(0.0);
    let mut ranks = vec![Rank::C; n];
    for (pos, &i) in order.iter().enumerate() {
        let r = &items[i];
        let p = pos as f64 / n as f64;
        let mut t = if p < 0.15 {
            Rank::S
        } else if p < 0.40 {
            Rank::A
        } else if p < 0.75 {
            Rank::B
        } else {
            Rank::C
        };
        let gap = best - r.endgame_score;
        if !r.league_start_valid {
            t = t.max(Rank::B);
        }
        if gap > std::f64::consts::LN_2 * total_weight {
            t = Rank::C;
        }
        if n < 4 && gap > 0.1 * total_weight {
            t = t.max(Rank::A);
        }
        ranks[i] = t;
    }
    ranks
}

#[cfg(test)]
mod tests {
    use super::*;

    fn item(score: f64, ls: bool) -> RankInput {
        RankInput {
            endgame_score: score,
            league_start_valid: ls,
        }
    }

    #[test]
    fn percentiles_with_guards() {
        // 10 combos, scores 10.0 down to 9.1 (all within ln2 of the best).
        let items: Vec<_> = (0..10).map(|i| item(10.0 - 0.1 * i as f64, true)).collect();
        let r = assign_ranks(&items, 1.0);
        assert_eq!(r[0], Rank::S);
        assert_eq!(r[1], Rank::S); // 1/10 = 0.10 < 0.15
        assert_eq!(r[2], Rank::A);
        assert_eq!(r[4], Rank::B);
        assert_eq!(r[9], Rank::C);
    }

    #[test]
    fn invalid_league_start_caps_at_b_and_big_gap_is_c() {
        let items = vec![
            item(10.0, false),
            item(9.9, true),
            item(5.0, true),
            item(9.8, true),
        ];
        let r = assign_ranks(&items, 1.0);
        assert_eq!(r[0], Rank::B, "best but league start invalid");
        assert_eq!(r[2], Rank::C, "more than ln2·W below the best");
    }

    #[test]
    fn small_sets_and_negative_scores() {
        let items = vec![item(-2.0, true), item(-2.5, true)];
        let r = assign_ranks(&items, 1.0);
        assert_eq!(
            r,
            vec![Rank::S, Rank::B],
            "negative scores rank like positive ones"
        );
        assert!(assign_ranks(&[], 1.0).is_empty());
    }
}
