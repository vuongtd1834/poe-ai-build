//! One analysis job over the worker pool (phase 5): skeleton every combo in parallel, prune by
//! successive halving, optimize the survivors' endgame builds and derive their other tiers in
//! parallel, then rank. One `PooledBuildSession` per pool slot; combos are pulled from a
//! shared counter, so a slow combo never blocks the others.

use std::sync::atomic::AtomicBool;
use std::sync::Arc;

use super::build_job_types::{
    job_status, ComboOutcome, ComboStatus, JobEvent, JobRequest, JobResult,
};
use super::build_session::EngineError;
use super::combo_stages::{optimize_stage, skeleton_stage, with_retry, StageCtx};
pub use super::job_outcome_ranking::rank_and_sort;
use super::parallel_combo_runner::{run_parallel, stage_error};
use super::successive_halving::survivors;
use crate::pob_data::data_dump_types::DataDump;
use crate::pob_data::tree_graph::TreeGraph;
use crate::pob_worker::worker_pool::WorkerPool;

type EventSink<'a> = &'a (dyn Fn(JobEvent) + Sync);

pub fn run_job(
    pool: &Arc<WorkerPool>,
    dump: &DataDump,
    req: &JobRequest,
    cancel: &AtomicBool,
    events: EventSink,
) -> Result<JobResult, EngineError> {
    let g = TreeGraph::new(&dump.tree);
    let ctx = StageCtx {
        dump,
        g: &g,
        profile: &req.profile,
        limits: &req.limits,
    };
    let n = req.combos.len();
    let mut outcomes: Vec<ComboOutcome> = req
        .combos
        .iter()
        .map(|c| ComboOutcome {
            combo: c.clone(),
            status: ComboStatus::Pruned,
            skeleton_score: None,
            endgame: None,
            tiers: vec![],
            rank: None,
            notes: vec![],
        })
        .collect();

    // Stage 1: skeletons.
    events(JobEvent::Stage {
        stage: "skeleton",
        total: n,
    });
    let progress = |stage: &'static str, total: usize| {
        move |done: usize| events(JobEvent::Progress { stage, done, total })
    };
    let skeletons = run_parallel(
        pool,
        &req.combos,
        cancel,
        |s, combo| with_retry(|| skeleton_stage(s, &ctx, combo, cancel)),
        progress("skeleton", n),
    );
    stage_error(&skeletons, cancel)?;
    let mut scores = vec![None; n];
    for (i, r) in skeletons.iter().enumerate() {
        match r {
            Some(Ok(sk)) => {
                scores[i] = Some(sk.score);
                outcomes[i].skeleton_score = Some(sk.score);
                outcomes[i].notes = sk.notes.clone();
            }
            Some(Err(e)) => {
                outcomes[i].status = ComboStatus::Failed {
                    error: e.to_string(),
                }
            }
            None => {}
        }
    }

    // Stage 2: endgame optimization + tier derivation for the survivors.
    let keep = survivors(&scores);
    events(JobEvent::Stage {
        stage: "optimize",
        total: keep.len(),
    });
    let optimized = run_parallel(
        pool,
        &keep,
        cancel,
        |s, &i| {
            let Some(Ok(sk)) = &skeletons[i] else {
                unreachable!("survivors have a skeleton")
            };
            with_retry(|| optimize_stage(s, &ctx, &req.combos[i], sk, cancel))
        },
        progress("optimize", keep.len()),
    );
    stage_error(&optimized, cancel)?;
    for (&i, r) in keep.iter().zip(optimized) {
        match r {
            Some(Ok(st)) => {
                outcomes[i].status = if st.endgame.valid {
                    ComboStatus::Ok
                } else {
                    ComboStatus::Invalid
                };
                outcomes[i].endgame = Some(st.endgame);
                outcomes[i].tiers = st.tiers;
            }
            Some(Err(e)) => {
                outcomes[i].status = ComboStatus::Failed {
                    error: e.to_string(),
                }
            }
            None => {}
        }
    }

    rank_and_sort(&mut outcomes, req.profile.total_weight());
    Ok(JobResult {
        status: job_status(&outcomes),
        combos: outcomes,
    })
}
