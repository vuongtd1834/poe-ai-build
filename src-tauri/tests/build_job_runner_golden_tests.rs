//! Phase 5 golden: a whole job on the pinned PoB over a 3-worker pool: skeletons for 8 combos,
//! halving keeps 6, endgame optimization + tier derivation, ranks. Records wall time (feeds the
//! phase 6 calibration). Reduced eval limits keep the test under a few minutes.

mod common;

use std::path::PathBuf;
use std::sync::atomic::AtomicBool;
use std::sync::Mutex;
use std::time::Instant;

use pob_ai::build_engine::budget_tiers::Tier;
use pob_ai::build_engine::enumerate_combos::enumerate_combos;
use pob_ai::build_engine::scoring_profiles::ScoringProfile;
use pob_ai::optimizer::build_job_runner::run_job;
use pob_ai::optimizer::build_job_types::{ComboStatus, JobEvent, JobRequest, JobStatus};
use pob_ai::optimizer::build_session::BuildSession;
use pob_ai::optimizer::greedy_optimizer::Limits;
use pob_ai::pob_worker::job_env::JobEnv;
use pob_ai::pob_worker::worker_pool::{PoolConfig, WorkerPool};

#[test]
fn sorceress_job_end_to_end_on_a_pool() {
    let Some(root) = common::pob_root() else {
        eprintln!("SKIP: no PoB source");
        return;
    };
    let mut w = common::spawn_worker().unwrap();
    w.new_build("Sorceress", "", 90).unwrap();
    let dump = w.dump().unwrap();
    drop(w);

    let exe = PathBuf::from(env!("CARGO_BIN_EXE_pob-ai"));
    let pool = WorkerPool::new(
        JobEnv::for_source_dir(root, exe, false),
        PoolConfig::with_size(3),
    );
    let req = JobRequest {
        combos: enumerate_combos(&dump, "Sorceress", 8),
        profile: ScoringProfile::by_name("bossing").unwrap(),
        limits: Limits {
            max_evals: 150,
            max_snapshot_evals: 20,
            max_iters: 15,
            ..Limits::default()
        },
    };
    let events = Mutex::new(Vec::new());
    let sink = |e: JobEvent| events.lock().unwrap().push(e);
    let t0 = Instant::now();
    let result = run_job(&pool, &dump, &req, &AtomicBool::new(false), &sink).unwrap();
    eprintln!("job wall time: {:.1} s", t0.elapsed().as_secs_f64());

    assert_eq!(result.status, JobStatus::Complete);
    assert_eq!(result.combos.len(), 8);
    let optimized: Vec<_> = result
        .combos
        .iter()
        .filter(|c| c.endgame.is_some())
        .collect();
    assert_eq!(optimized.len(), 6, "halving keeps 60% (min 6)");
    for c in &optimized {
        let eg = c.endgame.as_ref().unwrap();
        eprintln!(
            "{:?} {} endgame {:.3} dps {:.0} | tiers {:?}",
            c.rank,
            c.combo.combo_id,
            eg.score,
            eg.dps,
            c.tiers
                .iter()
                .map(|t| (t.tier, t.valid, t.score))
                .collect::<Vec<_>>()
        );
        assert!(c.rank.is_some());
        assert_eq!(c.status, ComboStatus::Ok, "{}", c.combo.combo_id);
        assert!(
            c.skeleton_score.unwrap() <= eg.score + 1e-9,
            "optimizing never loses"
        );
        let tiers: Vec<Tier> = c.tiers.iter().map(|t| t.tier).collect();
        assert_eq!(tiers, [Tier::LeagueStart, Tier::Mid, Tier::Mirror]);
        assert!(c.tiers.iter().all(|t| !t.code.is_empty()));
    }
    let pruned = result
        .combos
        .iter()
        .filter(|c| c.status == ComboStatus::Pruned)
        .count();
    assert_eq!(pruned, 2);
    // Ranked combos come first and in rank order.
    let ranks: Vec<_> = result
        .combos
        .iter()
        .take(6)
        .map(|c| c.rank.unwrap())
        .collect();
    assert!(ranks.windows(2).all(|p| p[0] <= p[1]), "{ranks:?}");
    let ev = events.lock().unwrap();
    assert!(ev.iter().any(|e| matches!(
        e,
        JobEvent::Progress {
            stage: "optimize",
            done: 6,
            ..
        }
    )));
}
