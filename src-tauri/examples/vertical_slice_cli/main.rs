//! Phase 1 vertical slice: one class, one worker, heuristic shortlist -> skeleton ->
//! greedy endgame optimize -> stats + importable PoB code (JSON on stdout).
//!
//! cargo run --release --example vertical_slice_cli -- [--pob DIR] [--class Sorceress]
//!     [--profile bossing] [--top 3] [--combo Ascendancy:Skill] [--max-evals N] [--bench] [--show-log]
//! Calibration (phase 6): --all-classes --out DIR [--classes A,B] [--pool N] [--top N]
//!     [--profile p] [--max-evals N] -> per-class job JSON + timing.csv on a worker pool.
//! PoB source: --pob, else POB_SRC_DIR (dev/test only, never a user setting).

use std::path::PathBuf;
use std::sync::atomic::AtomicBool;

use pob_ai::build_engine::scoring_profiles::ScoringProfile;
use pob_ai::llm::heuristic_shortlist::shortlist;
use pob_ai::optimizer::build_session::BuildSession;
use pob_ai::optimizer::combo_runner::run_combo;
use pob_ai::optimizer::greedy_optimizer::Limits;
use pob_ai::pob_data::tree_graph::TreeGraph;
use pob_ai::pob_worker::worker_process::WorkerProcess;
use pob_ai::pob_worker::WORKER_FLAG;
use serde_json::json;

mod calibration_runner;
mod vertical_slice_bench;

struct Args {
    pob: Option<PathBuf>,
    class: String,
    profile: String,
    top: usize,
    combo: Option<(String, String)>,
    max_evals: Option<usize>,
    bench: bool,
    show_log: bool,
    all_classes: bool,
    out: Option<PathBuf>,
    pool: Option<usize>,
    classes: Option<Vec<String>>,
}

fn parse_args() -> Result<Args, String> {
    let mut a = Args {
        pob: None,
        class: "Sorceress".into(),
        profile: "bossing".into(),
        top: 3,
        combo: None,
        max_evals: None,
        bench: false,
        show_log: false,
        all_classes: false,
        out: None,
        pool: None,
        classes: None,
    };
    let mut it = std::env::args().skip(1);
    while let Some(flag) = it.next() {
        let mut val = || it.next().ok_or_else(|| format!("{flag} needs a value"));
        match flag.as_str() {
            "--pob" => a.pob = Some(PathBuf::from(val()?)),
            "--class" => a.class = val()?,
            "--profile" => a.profile = val()?,
            "--top" => a.top = val()?.parse().map_err(|_| "--top must be a number")?,
            "--max-evals" => {
                a.max_evals = Some(val()?.parse().map_err(|_| "--max-evals must be a number")?)
            }
            "--combo" => {
                let v = val()?;
                let (asc, skill) = v
                    .split_once(':')
                    .ok_or("--combo expects Ascendancy:Skill")?;
                a.combo = Some((asc.into(), skill.into()));
            }
            "--bench" => a.bench = true,
            "--all-classes" => a.all_classes = true,
            "--out" => a.out = Some(PathBuf::from(val()?)),
            "--pool" => a.pool = Some(val()?.parse().map_err(|_| "--pool must be a number")?),
            "--classes" => a.classes = Some(val()?.split(',').map(str::to_string).collect()),
            "--show-log" => a.show_log = true,
            "--help" | "-h" => {
                return Err("usage: see the header of examples/vertical_slice_cli/main.rs".into())
            }
            other => return Err(format!("unknown argument {other}")),
        }
    }
    if a.top == 0 {
        return Err("--top must be >= 1".into());
    }
    if ScoringProfile::by_name(&a.profile).is_none() {
        return Err(format!(
            "unknown profile {} (bossing | mapping | balanced | hardcore)",
            a.profile
        ));
    }
    Ok(a)
}

fn run(args: Args) -> Result<serde_json::Value, Box<dyn std::error::Error>> {
    let pob = args
        .pob
        .clone()
        .or_else(|| std::env::var_os("POB_SRC_DIR").map(PathBuf::from))
        .ok_or("pass --pob DIR or set POB_SRC_DIR")?;
    let profile = ScoringProfile::by_name(&args.profile)
        .ok_or_else(|| format!("unknown profile {}", args.profile))?;
    if args.all_classes || args.classes.is_some() {
        calibration_runner::run(&calibration_runner::CalibrationArgs {
            pob,
            out: args.out.clone().ok_or("--all-classes needs --out DIR")?,
            profile: args.profile.clone(),
            top: args.top,
            pool: args.pool,
            max_evals: args.max_evals,
            classes: args.classes.clone(),
            show_log: args.show_log,
        })?;
        return Ok(json!({ "calibration": "done" }));
    }
    let mut w = WorkerProcess::spawn_self(&pob, args.show_log)?;
    let ready = w.ready.clone();

    // Dump with the class selected (switchable nodes resolve per class); no ascendancy yet.
    w.new_build(&args.class, "", 90)?;
    let dump = w.dump()?;
    let g = TreeGraph::new(&dump.tree);
    let mut combos = shortlist(
        &dump,
        &args.class,
        if args.combo.is_some() {
            usize::MAX
        } else {
            args.top
        },
    );
    if let Some((asc, skill)) = &args.combo {
        combos.retain(|c| &c.ascendancy == asc && &c.main_skill == skill);
        if combos.is_empty() {
            return Err(format!(
                "combo {asc}:{skill} not in the shortlist for {}",
                args.class
            )
            .into());
        }
    }
    let mut limits = Limits::default();
    if let Some(m) = args.max_evals {
        limits.max_evals = m;
    }
    let cancel = AtomicBool::new(false);
    let mut results = Vec::new();
    for combo in &combos {
        match run_combo(&mut w, combo, &dump, &g, &profile, limits.clone(), &cancel) {
            Ok(r) => results.push(serde_json::to_value(r)?),
            Err(e) => results.push(json!({ "combo_id": combo.combo_id, "error": e.to_string() })),
        }
    }
    let bench = if args.bench {
        Some(vertical_slice_bench::bench_current_build(&mut w, &g)?)
    } else {
        None
    };
    Ok(json!({
        "pob": ready,
        "class": args.class,
        "profile": profile,
        "shortlist": combos.iter().map(|c| json!({ "combo_id": c.combo_id, "pre_score": c.pre_score })).collect::<Vec<_>>(),
        "results": results,
        "bench": bench,
    }))
}

fn main() {
    // Worker branch first: this example spawns itself as the PoB worker (audit A15).
    if std::env::args().nth(1).as_deref() == Some(WORKER_FLAG) {
        std::process::exit(pob_ai::pob_worker::worker_main::run());
    }
    let args = match parse_args() {
        Ok(a) => a,
        Err(e) => {
            eprintln!("error: {e}");
            std::process::exit(2);
        }
    };
    match run(args) {
        Ok(v) => println!("{}", serde_json::to_string_pretty(&v).unwrap_or_default()),
        Err(e) => {
            eprintln!("vertical slice failed: {e}");
            std::process::exit(1);
        }
    }
}
