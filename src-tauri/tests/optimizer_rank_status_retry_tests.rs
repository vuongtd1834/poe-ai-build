//! Phase 5 unit tests without PoB: rank letters (`assign_ranks`), halving survivors, job
//! status thresholds (> 30% failed fails the job), the combo-stage retry policy and the
//! ordering of a finished job (`rank_and_sort`).

use pob_ai::build_engine::budget_tiers::Tier;
use pob_ai::build_engine::combo_types::{ComboSource, ComboSpec, Defence};
use pob_ai::optimizer::build_job_runner::rank_and_sort;
use pob_ai::optimizer::build_job_types::{
    job_status, ComboOutcome, ComboStatus, EndgameBuild, JobStatus, MAX_FAILED_SHARE,
};
use pob_ai::optimizer::build_session::EngineError;
use pob_ai::optimizer::combo_stages::{retryable, with_retry};
use pob_ai::optimizer::successive_halving::{survivors, MIN_KEEP};
use pob_ai::optimizer::tier_assignment::{assign_ranks, Rank, RankInput};
use pob_ai::optimizer::tier_derivation::TierBuild;
use pob_ai::pob_worker::rpc_protocol::StatsSummary;
use pob_ai::pob_worker::worker_process::WorkerError;

fn combo(id: &str) -> ComboSpec {
    ComboSpec {
        combo_id: id.into(),
        class_name: "Sorceress".into(),
        ascendancy: String::new(),
        main_skill: "Spark".into(),
        defence: Defence::Life,
        damage_tags: vec![],
        keystones: vec![],
        target_notables: vec![],
        item_template: "wand+evasion".into(),
        source: ComboSource::Heuristic,
        pre_score: 0.0,
    }
}

fn outcome(id: &str, status: ComboStatus) -> ComboOutcome {
    ComboOutcome {
        combo: combo(id),
        status,
        skeleton_score: None,
        endgame: None,
        tiers: vec![],
        rank: None,
        notes: vec![],
    }
}

fn failed() -> ComboStatus {
    ComboStatus::Failed {
        error: "worker died".into(),
    }
}

fn endgame(score: f64) -> EndgameBuild {
    EndgameBuild {
        score,
        valid: true,
        code: String::new(),
        dps: 0.0,
        evals: 0,
        warnings: vec![],
        stats: Default::default(),
        gems: vec![],
    }
}

fn league_start(valid: bool) -> TierBuild {
    TierBuild {
        tier: Tier::LeagueStart,
        score: 0.0,
        valid,
        code: String::new(),
        stats: StatsSummary {
            dps: 0.0,
            dps_source: String::new(),
            stats: Default::default(),
            warnings: vec![],
        },
    }
}

fn item(score: f64, league_start_valid: bool) -> RankInput {
    RankInput {
        endgame_score: score,
        league_start_valid,
    }
}

fn outcomes_with_failed(total: usize, failed_count: usize) -> Vec<ComboOutcome> {
    (0..total)
        .map(|i| {
            let status = if i < failed_count {
                failed()
            } else {
                ComboStatus::Ok
            };
            outcome(&format!("c{i}"), status)
        })
        .collect()
}

// ---- assign_ranks ----

#[test]
fn assign_ranks_empty_input_gives_no_ranks() {
    assert!(assign_ranks(&[], 1.0).is_empty());
    assert!(assign_ranks(&[], 0.0).is_empty());
}

#[test]
fn assign_ranks_single_item_is_s() {
    assert_eq!(assign_ranks(&[item(-3.0, true)], 1.0), vec![Rank::S]);
}

#[test]
fn assign_ranks_all_league_start_invalid_never_better_than_b() {
    let items: Vec<_> = (0..8).map(|i| item(10.0 - 0.1 * i as f64, false)).collect();
    let r = assign_ranks(&items, 1.0);
    assert!(r.iter().all(|&x| x >= Rank::B), "{r:?}");
    assert_eq!(r[0], Rank::B, "best would be S, capped to B");
    assert_eq!(r[7], Rank::C);
}

#[test]
fn assign_ranks_ties_keep_input_order() {
    let items = vec![item(5.0, true); 4];
    assert_eq!(
        assign_ranks(&items, 1.0),
        vec![Rank::S, Rank::A, Rank::B, Rank::C]
    );
}

#[test]
fn assign_ranks_zero_total_weight_makes_any_positive_gap_c() {
    // Sorted: idx0 (10.0), idx2 (10.0, tie keeps order after idx0), idx1 (9.999), idx3 (3.0).
    // Weight 0 -> ln2*W = 0, so any gap > 0 drops to C; a zero gap keeps its percentile.
    let items = vec![
        item(10.0, true),
        item(9.999, true),
        item(10.0, true),
        item(3.0, true),
    ];
    assert_eq!(
        assign_ranks(&items, 0.0),
        vec![Rank::S, Rank::C, Rank::A, Rank::C]
    );
}

#[test]
fn assign_ranks_zero_total_weight_all_equal_keeps_percentiles() {
    let items = vec![item(1.0, true); 4];
    assert_eq!(
        assign_ranks(&items, 0.0),
        vec![Rank::S, Rank::A, Rank::B, Rank::C]
    );
}

#[test]
fn assign_ranks_small_set_gap_over_tenth_of_weight_is_at_least_a() {
    // n = 2 < 4: second item gap 0.5 > 0.1 * W (W = 1) -> cannot be S (lifted to at least A).
    // Gap 0.5 < ln2 * W, so the big-gap guard does not apply; its percentile (0.5) gives B,
    // which is already worse than A, so the result stays B.
    let r = assign_ranks(&[item(10.0, true), item(9.5, true)], 1.0);
    assert_eq!(r[0], Rank::S, "best item has gap 0");
    assert_eq!(r[1], Rank::B);
}

// ---- survivors (successive halving) ----

#[test]
fn survivors_empty_or_all_failed_is_empty() {
    assert!(survivors(&[]).is_empty());
    assert!(survivors(&[None, None, None]).is_empty());
}

#[test]
fn survivors_fewer_than_min_keep_keeps_every_valid_skeleton_best_first() {
    let scores = vec![Some(1.0), None, Some(2.0), Some(0.5)];
    assert_eq!(survivors(&scores), vec![2, 0, 3]);
}

#[test]
fn survivors_ties_keep_lower_index_and_min_keep_applies() {
    // 8 equal finite scores: ceil(8 * 0.6) = 5, raised to MIN_KEEP = 6.
    let scores = vec![Some(1.0); 8];
    assert_eq!(MIN_KEEP, 6);
    assert_eq!(survivors(&scores), vec![0, 1, 2, 3, 4, 5]);
}

#[test]
fn survivors_keep_fraction_boundary() {
    // 10 valid -> ceil(6.0) = 6; 11 valid -> ceil(6.6) = 7.
    assert_eq!(survivors(&[Some(0.0); 10]).len(), 6);
    assert_eq!(survivors(&[Some(0.0); 11]).len(), 7);
}

#[test]
fn survivors_failed_skeletons_never_survive_even_when_few() {
    let mut scores = vec![None; 10];
    scores[4] = Some(-1.0);
    scores[7] = Some(-2.0);
    assert_eq!(survivors(&scores), vec![4, 7]);
}

// ---- job_status thresholds ----

#[test]
fn job_status_no_failures_is_complete() {
    assert_eq!(
        job_status(&outcomes_with_failed(10, 0)),
        JobStatus::Complete
    );
    assert_eq!(job_status(&[]), JobStatus::Complete);
}

#[test]
fn job_status_exactly_thirty_percent_failed_is_degraded() {
    assert_eq!(MAX_FAILED_SHARE, 0.3);
    assert_eq!(
        job_status(&outcomes_with_failed(10, 3)),
        JobStatus::Degraded { failed_combos: 3 }
    );
    assert_eq!(
        job_status(&outcomes_with_failed(20, 6)),
        JobStatus::Degraded { failed_combos: 6 }
    );
    assert_eq!(
        job_status(&outcomes_with_failed(30, 9)),
        JobStatus::Degraded { failed_combos: 9 }
    );
}

#[test]
fn job_status_just_over_thirty_percent_fails_the_job() {
    assert_eq!(
        job_status(&outcomes_with_failed(10, 4)),
        JobStatus::Failed { failed_combos: 4 }
    );
    // 3 of 9 = 33.3%, one failure more than 30% of 9 (2.7).
    assert_eq!(
        job_status(&outcomes_with_failed(9, 3)),
        JobStatus::Failed { failed_combos: 3 }
    );
}

#[test]
fn job_status_all_failed_fails_the_job() {
    assert_eq!(
        job_status(&outcomes_with_failed(3, 3)),
        JobStatus::Failed { failed_combos: 3 }
    );
}

#[test]
fn job_status_pruned_combos_do_not_count_as_failed() {
    let v = vec![
        outcome("a", ComboStatus::Pruned),
        outcome("b", ComboStatus::Pruned),
        outcome("c", ComboStatus::Invalid),
    ];
    assert_eq!(job_status(&v), JobStatus::Complete);
}

// ---- retry policy ----

fn worker_error() -> EngineError {
    EngineError::Worker(WorkerError::Protocol("bad line".into()))
}

#[test]
fn retryable_is_true_only_for_worker_and_dirty_state() {
    assert!(retryable(&worker_error()));
    assert!(retryable(&EngineError::WorkerDirty("eval count".into())));
    assert!(!retryable(&EngineError::Plan("no such gem".into())));
    assert!(!retryable(&EngineError::Cancelled));
    assert!(!retryable(&EngineError::StartupFailed(
        "breaker open".into()
    )));
}

#[test]
fn retryable_rpc_errors_only_when_worker_dirty_code() {
    let rpc = |code: &str| {
        EngineError::Worker(WorkerError::Rpc {
            code: code.into(),
            message: "m".into(),
        })
    };
    assert!(retryable(&rpc("worker_dirty")));
    assert!(!retryable(&rpc("invalid_op")), "deterministic RPC error");
    assert!(!retryable(&rpc("lua_error")), "deterministic Lua error");
}

#[test]
fn with_retry_retries_worker_error_exactly_once_then_returns_it() {
    let mut calls = 0;
    let r: Result<u32, EngineError> = with_retry(|| {
        calls += 1;
        Err(worker_error())
    });
    assert!(matches!(r, Err(EngineError::Worker(_))));
    assert_eq!(calls, 2, "one retry, no third attempt");
}

#[test]
fn with_retry_returns_the_second_attempt_result() {
    let mut calls = 0;
    let r: Result<u32, EngineError> = with_retry(|| {
        calls += 1;
        if calls == 1 {
            Err(worker_error())
        } else {
            Ok(7)
        }
    });
    assert!(matches!(r, Ok(7)));
    assert_eq!(calls, 2);
}

#[test]
fn with_retry_retries_worker_dirty_exactly_once() {
    let mut calls = 0;
    let r: Result<u32, EngineError> = with_retry(|| {
        calls += 1;
        Err(EngineError::WorkerDirty("replay mismatch".into()))
    });
    assert!(matches!(r, Err(EngineError::WorkerDirty(_))));
    assert_eq!(calls, 2);
}

#[test]
fn with_retry_never_retries_plan_cancelled_or_startup_errors() {
    let cases = [
        EngineError::Plan("bad gem".into()),
        EngineError::Cancelled,
        EngineError::StartupFailed("breaker open".into()),
    ];
    for err in cases {
        let mut calls = 0;
        let r: Result<u32, EngineError> = with_retry(|| {
            calls += 1;
            Err(match &err {
                EngineError::Plan(m) => EngineError::Plan(m.clone()),
                EngineError::Cancelled => EngineError::Cancelled,
                EngineError::StartupFailed(m) => EngineError::StartupFailed(m.clone()),
                _ => unreachable!(),
            })
        });
        assert!(r.is_err());
        assert_eq!(calls, 1, "{err}");
    }
}

#[test]
fn with_retry_success_on_first_attempt_does_not_retry() {
    let mut calls = 0;
    let r: Result<u32, EngineError> = with_retry(|| {
        calls += 1;
        Ok(1)
    });
    assert!(matches!(r, Ok(1)));
    assert_eq!(calls, 1);
}

// ---- rank_and_sort ----

#[test]
fn rank_and_sort_orders_ranked_then_pruned_then_failed() {
    let mut ok_low = outcome("a-ok-low", ComboStatus::Ok);
    ok_low.endgame = Some(endgame(1.0));
    ok_low.tiers = vec![league_start(true)];
    let mut ok_high_invalid_ls = outcome("b-ok-high", ComboStatus::Ok);
    ok_high_invalid_ls.endgame = Some(endgame(5.0));
    ok_high_invalid_ls.tiers = vec![league_start(false)];
    let mut pruned_high = outcome("c-pruned-high", ComboStatus::Pruned);
    pruned_high.skeleton_score = Some(9.0);
    let mut pruned_low = outcome("e-pruned-low", ComboStatus::Pruned);
    pruned_low.skeleton_score = Some(2.0);
    let failed_one = outcome("d-failed", failed());

    let mut v = vec![
        failed_one,
        pruned_low,
        ok_low,
        pruned_high,
        ok_high_invalid_ls,
    ];
    rank_and_sort(&mut v, 1.0);
    let ids: Vec<&str> = v.iter().map(|o| o.combo.combo_id.as_str()).collect();
    // Two optimized combos: the higher endgame would be S but its league start is invalid, so
    // it is capped at B; the other is 4.0 below the best (> ln2 * W) and falls to C.
    assert_eq!(
        ids,
        [
            "b-ok-high",
            "a-ok-low",
            "c-pruned-high",
            "e-pruned-low",
            "d-failed"
        ]
    );
    assert_eq!(v[0].rank, Some(Rank::B));
    assert_eq!(v[1].rank, Some(Rank::C));
    assert!(v[2].rank.is_none() && v[3].rank.is_none() && v[4].rank.is_none());
}
