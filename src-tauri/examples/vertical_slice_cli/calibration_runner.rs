//! Phase 6 calibration runner (`--all-classes`): one full job per class on a worker pool,
//! writes `<out>/<class>/<profile>.json` and appends a row per class to `<out>/timing.csv`.

use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
use std::time::Instant;

use pob_ai::build_engine::enumerate_combos::enumerate_combos;
use pob_ai::build_engine::scoring_profiles::ScoringProfile;
use pob_ai::optimizer::build_job_runner::run_job;
use pob_ai::optimizer::build_job_types::{ComboStatus, JobRequest};
use pob_ai::optimizer::build_session::BuildSession;
use pob_ai::optimizer::greedy_optimizer::Limits;
use pob_ai::pob_worker::job_env::JobEnv;
use pob_ai::pob_worker::worker_pool::{PoolConfig, WorkerPool};
use pob_ai::pob_worker::worker_process::WorkerProcess;

pub struct CalibrationArgs {
    pub pob: PathBuf,
    pub out: PathBuf,
    pub profile: String,
    pub top: usize,
    pub pool: Option<usize>,
    pub max_evals: Option<usize>,
    pub classes: Option<Vec<String>>,
    pub show_log: bool,
}

const CSV_HEADER: &str =
    "class,profile,combos,wall_s,ok,invalid,pruned,failed,evals,ms_per_eval,pool,top_warnings";

pub fn run(a: &CalibrationArgs) -> Result<(), Box<dyn std::error::Error>> {
    let profile = ScoringProfile::by_name(&a.profile).ok_or("unknown profile")?;
    let mut w = WorkerProcess::spawn_self(&a.pob, a.show_log)?;
    w.new_build("Sorceress", "", 90)?;
    let dump = w.dump()?;
    drop(w);
    let classes: Vec<String> = a
        .classes
        .clone()
        .unwrap_or_else(|| dump.tree.classes.iter().map(|c| c.name.clone()).collect());
    let cfg = match a.pool {
        Some(n) => PoolConfig::with_size(n),
        None => PoolConfig::for_this_machine(),
    };
    let pool_size = cfg.size;
    let pool = WorkerPool::new(
        JobEnv::for_source_dir(a.pob.clone(), std::env::current_exe()?, a.show_log),
        cfg,
    );
    std::fs::create_dir_all(&a.out)?;
    let csv_path = a.out.join("timing.csv");
    let new_csv = !csv_path.exists();
    let mut csv = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(&csv_path)?;
    if new_csv {
        writeln!(csv, "{CSV_HEADER}")?;
    }
    let mut limits = Limits::default();
    if let Some(m) = a.max_evals {
        limits.max_evals = m;
    }
    for class in &classes {
        let req = JobRequest {
            combos: enumerate_combos(&dump, class, a.top),
            profile: profile.clone(),
            limits: limits.clone(),
        };
        let t0 = Instant::now();
        let progress = |e| eprintln!("{class}: {}", serde_json::to_string(&e).unwrap_or_default());
        let result = run_job(&pool, &dump, &req, &AtomicBool::new(false), &progress)?;
        let wall = t0.elapsed().as_secs_f64();
        write_json(
            &a.out.join(class).join(format!("{}.json", a.profile)),
            &result,
        )?;
        let count =
            |f: fn(&ComboStatus) -> bool| result.combos.iter().filter(|c| f(&c.status)).count();
        let evals: usize = result
            .combos
            .iter()
            .filter_map(|c| c.endgame.as_ref())
            .map(|e| e.evals)
            .sum();
        let mut warnings: Vec<String> = result
            .combos
            .iter()
            .filter_map(|c| c.endgame.as_ref())
            .flat_map(|e| {
                e.warnings
                    .iter()
                    .map(|w| w.split(':').next().unwrap_or("").to_string())
            })
            .collect();
        warnings.sort();
        warnings.dedup();
        writeln!(
            csv,
            "{class},{},{},{wall:.1},{},{},{},{},{evals},{:.2},{pool_size},{}",
            a.profile,
            req.combos.len(),
            count(|s| *s == ComboStatus::Ok),
            count(|s| *s == ComboStatus::Invalid),
            count(|s| *s == ComboStatus::Pruned),
            count(|s| matches!(s, ComboStatus::Failed { .. })),
            if evals > 0 {
                wall * 1000.0 / evals as f64
            } else {
                0.0
            },
            warnings.join("|"),
        )?;
        eprintln!("{class}: done in {wall:.1} s");
    }
    Ok(())
}

fn write_json(
    path: &Path,
    value: &impl serde::Serialize,
) -> Result<(), Box<dyn std::error::Error>> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    std::fs::write(path, serde_json::to_string_pretty(value)?)?;
    Ok(())
}
