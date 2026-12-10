//! greedy optimizer with a fake BuildSession (no PoB worker): deterministic gem-swap
//! scenarios. Values per gem are fixed; dps = sum of main-group gem values. "Bad" gems
//! carry a Req warning, so any candidate containing one is invalid.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use pob_ai::build_engine::scoring_profiles::ScoringProfile;
use pob_ai::optimizer::build_session::{BuildSession, EngineError};
use pob_ai::optimizer::greedy_optimizer::{optimize, Limits, OptimizeInput, OptimizeOutcome};
use pob_ai::pob_data::data_dump_types::{BuildInfo, DataDump, TreeDump};
use pob_ai::pob_data::tree_graph::TreeGraph;
use pob_ai::pob_worker::build_ops::{Attr, BuildOp, GemSpec};
use pob_ai::pob_worker::rpc_protocol::{EvalResult, StatsSummary};

fn gem_value(name: &str) -> f64 {
    match name {
        "Main" => 10.0,
        "X" | "Y" => 5.0,
        "A" => 20.0,
        "B" => 40.0,
        "Bad" => 1000.0,
        other => panic!("unknown gem {other}"),
    }
}

fn gem(name: &str) -> GemSpec {
    GemSpec {
        id: None,
        name: name.into(),
        level: 1,
        quality: 0,
    }
}

/// Stats for a main group: dps = sum of gem values; invalid if any gem is "Bad".
fn stats_for_group(gems: &[GemSpec]) -> StatsSummary {
    let dps: f64 = gems.iter().map(|g| gem_value(&g.name)).sum();
    let warnings = if gems.iter().any(|g| g.name == "Bad") {
        vec!["ReqStr: 10 more needed".to_string()]
    } else {
        vec![]
    };
    let stats = [
        ("FireResist", 75.0),
        ("ColdResist", 75.0),
        ("LightningResist", 75.0),
    ]
    .into_iter()
    .map(|(k, v)| (k.to_string(), v))
    .collect();
    StatsSummary {
        dps,
        dps_source: "FullDPS".into(),
        stats,
        warnings,
    }
}

fn stats_for_ops(ops: &[BuildOp]) -> Result<StatsSummary, String> {
    match ops {
        [BuildOp::SetSkillGroup { gems, .. }] => Ok(stats_for_group(gems)),
        other => Err(format!(
            "fake session only supports SetSkillGroup, got {other:?}"
        )),
    }
}

struct FakeSession {
    committed: StatsSummary,
    eval_batch_sizes: Vec<usize>,
    commits: usize,
    /// Raised by the first `eval` call (simulates a user cancel mid-run).
    cancel_on_eval: Option<Arc<AtomicBool>>,
}

impl FakeSession {
    fn new(initial_group: &[GemSpec]) -> Self {
        Self {
            committed: stats_for_group(initial_group),
            eval_batch_sizes: vec![],
            commits: 0,
            cancel_on_eval: None,
        }
    }
    fn eval_calls(&self) -> usize {
        self.eval_batch_sizes.len()
    }
}

impl BuildSession for FakeSession {
    fn new_build(&mut self, _: &str, _: &str, _: u32) -> Result<StatsSummary, EngineError> {
        Err(EngineError::Plan("fake: new_build unused".into()))
    }
    fn eval(&mut self, candidates: &[Vec<BuildOp>]) -> Result<Vec<EvalResult>, EngineError> {
        if let Some(flag) = self.cancel_on_eval.take() {
            flag.store(true, Ordering::Relaxed);
        }
        self.eval_batch_sizes.push(candidates.len());
        Ok(candidates
            .iter()
            .map(|ops| match stats_for_ops(ops) {
                Ok(stats) => EvalResult {
                    path: "snapshot".into(),
                    stats: Some(stats),
                    error: None,
                },
                Err(e) => EvalResult {
                    path: "snapshot".into(),
                    stats: None,
                    error: Some(e),
                },
            })
            .collect())
    }
    fn commit(&mut self, ops: &[BuildOp]) -> Result<StatsSummary, EngineError> {
        self.commits += 1;
        self.committed = stats_for_ops(ops).map_err(EngineError::Plan)?;
        Ok(self.committed.clone())
    }
    fn info(&mut self) -> Result<BuildInfo, EngineError> {
        // No tree: zero points, so only support swaps are generated.
        Ok(BuildInfo {
            class: "Sorceress".into(),
            ascendancy: None,
            level: 90,
            points_used: 0,
            points_available: 0,
            ascendancy_points_used: 0,
            ascendancy_points_available: 0,
            allocated: vec![],
            attrs: vec![],
            skill_groups: 1,
            generation: 0,
        })
    }
    fn calc(&mut self) -> Result<StatsSummary, EngineError> {
        Ok(self.committed.clone())
    }
    fn dump(&mut self) -> Result<DataDump, EngineError> {
        Err(EngineError::Plan("fake: dump unused".into()))
    }
    fn export_code(&mut self) -> Result<String, EngineError> {
        Err(EngineError::Plan("fake: export_code unused".into()))
    }
}

fn empty_graph() -> TreeGraph {
    TreeGraph::new(&TreeDump {
        tree_version: "test".into(),
        nodes: vec![],
        classes: vec![],
    })
}

/// Run `optimize` on a fresh fake session. Returns outcome and the session for inspection.
fn run(
    initial: &[GemSpec],
    alternates: &[GemSpec],
    limits: Limits,
    cancel: &AtomicBool,
) -> (Result<OptimizeOutcome, EngineError>, FakeSession) {
    let g = empty_graph();
    let value = |_: u32| 0.0;
    let profile = ScoringProfile::by_name("bossing").expect("bossing profile");
    let mut session = FakeSession::new(initial);
    let input = OptimizeInput {
        g: &g,
        value: &value,
        profile: &profile,
        primary: Attr::Str,
        main_group: initial.to_vec(),
        alternates: alternates.to_vec(),
        limits,
    };
    let out = optimize(&mut session, input, cancel);
    (out, session)
}

fn names(gems: &[GemSpec]) -> Vec<&str> {
    gems.iter().map(|g| g.name.as_str()).collect()
}

fn main_group() -> Vec<GemSpec> {
    ["Main", "X", "Y"].iter().map(|n| gem(n)).collect()
}

#[test]
fn greedy_picks_best_gain_ties_to_earlier_candidate_and_stops_on_negative_gain() {
    let alts = [gem("A"), gem("B")];
    let cancel = AtomicBool::new(false);
    let (out, session) = run(&main_group(), &alts, Limits::default(), &cancel);
    let out = out.expect("optimize ok");

    // Iter 1: (A,2)=(A,1)=35 < (B,2)=(B,1)=55; tie goes to earlier (B,2). Iter 2 takes A into slot 1.
    // Iter 3: every candidate loses to current 70 -> break.
    assert_eq!(out.iterations, 3);
    assert_eq!(out.evals, 12);
    assert_eq!(
        out.snapshot_evals, 12,
        "SetSkillGroup is never a fast-path op"
    );
    assert_eq!(names(&out.main_group), ["Main", "A", "B"]);
    assert_eq!(out.trace.len(), 2);
    assert!(out.trace.iter().all(|t| t.kind == "SupportSwap"));
    assert!(
        out.trace[1].score > out.trace[0].score,
        "trace scores must increase"
    );
    assert!(out.final_score > out.start_score);
    assert_eq!(session.commits, 2, "only positive-gain moves are committed");
    assert_eq!(session.eval_calls(), 3);
    assert_eq!(
        out.final_score,
        ScoringProfile::by_name("bossing")
            .unwrap()
            .score(&stats_for_group(&out.main_group))
    );
}

#[test]
fn gain_below_min_gain_abs_stops_without_commit() {
    let alts = [gem("A"), gem("B")];
    let cancel = AtomicBool::new(false);
    // Best first-iteration gain is ln(56) - ln(21) ~= 0.98 (log score), below the 1.0 threshold.
    let limits = Limits {
        min_gain_abs: 1.0,
        ..Limits::default()
    };
    let (out, session) = run(&main_group(), &alts, limits, &cancel);
    let out = out.expect("optimize ok");

    assert_eq!(out.iterations, 1);
    assert_eq!(out.evals, 4);
    assert!(out.trace.is_empty());
    assert_eq!(session.commits, 0);
    assert_eq!(out.final_score, out.start_score);
    assert_eq!(names(&out.main_group), ["Main", "X", "Y"]);
}

#[test]
fn max_evals_truncates_batch_and_stops() {
    let alts = [gem("A"), gem("B")];
    let cancel = AtomicBool::new(false);
    let limits = Limits {
        max_evals: 3,
        ..Limits::default()
    };
    let (out, session) = run(&main_group(), &alts, limits, &cancel);
    let out = out.expect("optimize ok");

    assert_eq!(out.evals, 3);
    assert_eq!(out.iterations, 1);
    assert_eq!(session.eval_batch_sizes, vec![3]);
    // Truncated batch still picks the best remaining candidate: (B,2) at index 2.
    assert_eq!(names(&out.main_group), ["Main", "X", "B"]);
}

#[test]
fn max_iters_caps_iterations() {
    let alts = [gem("A"), gem("B")];
    let cancel = AtomicBool::new(false);
    let limits = Limits {
        max_iters: 1,
        ..Limits::default()
    };
    let (out, _) = run(&main_group(), &alts, limits, &cancel);
    let out = out.expect("optimize ok");
    assert_eq!(out.iterations, 1);
    assert_eq!(out.trace.len(), 1);
}

#[test]
fn never_accepts_invalid_candidate_when_current_is_valid() {
    // "Bad" has the highest value (1000) but every candidate with it is invalid.
    let alts = [gem("A"), gem("Bad")];
    let cancel = AtomicBool::new(false);
    let (out, _) = run(&main_group(), &alts, Limits::default(), &cancel);
    let out = out.expect("optimize ok");

    assert!(!out.main_group.iter().any(|g| g.name == "Bad"));
    assert!(out.trace.iter().all(|t| t.score.is_finite()));
    // Iter 1: (A,2)=(A,1)=35 chosen (earlier wins). Iter 2: only Y-candidates remain, gain 0 -> stop.
    assert_eq!(names(&out.main_group), ["Main", "X", "A"]);
    assert_eq!(out.iterations, 2);
    assert_eq!(out.evals, 8);
}

#[test]
fn cancel_before_start_returns_cancelled_without_evaluating() {
    let cancel = AtomicBool::new(true);
    let (out, session) = run(&main_group(), &[gem("A")], Limits::default(), &cancel);
    assert!(matches!(out, Err(EngineError::Cancelled)));
    assert_eq!(session.eval_calls(), 0);
    assert_eq!(session.commits, 0);
}

#[test]
fn cancel_during_run_returns_cancelled_at_next_iteration() {
    let cancel = Arc::new(AtomicBool::new(false));
    let g = empty_graph();
    let value = |_: u32| 0.0;
    let profile = ScoringProfile::by_name("bossing").expect("bossing profile");
    let mut session = FakeSession::new(&main_group());
    session.cancel_on_eval = Some(cancel.clone());
    let input = OptimizeInput {
        g: &g,
        value: &value,
        profile: &profile,
        primary: Attr::Str,
        main_group: main_group(),
        alternates: vec![gem("A"), gem("B")],
        limits: Limits::default(),
    };
    let out = optimize(&mut session, input, &cancel);
    assert!(matches!(out, Err(EngineError::Cancelled)));
    assert_eq!(
        session.eval_calls(),
        1,
        "first iteration evaluated, second aborted before eval"
    );
}

#[test]
fn identical_inputs_give_identical_traces() {
    let alts = [gem("A"), gem("B")];
    let cancel = AtomicBool::new(false);
    let (a, _) = run(&main_group(), &alts, Limits::default(), &cancel);
    let (b, _) = run(&main_group(), &alts, Limits::default(), &cancel);
    let (a, b) = (a.expect("a"), b.expect("b"));
    assert_eq!(names(&a.main_group), names(&b.main_group));
    assert_eq!(a.trace.len(), b.trace.len());
    for (x, y) in a.trace.iter().zip(&b.trace) {
        assert_eq!(
            (x.kind.as_str(), x.gain.to_bits(), x.score.to_bits()),
            (y.kind.as_str(), y.gain.to_bits(), y.score.to_bits())
        );
    }
}

/// Wraps `FakeSession` but drops the last answer of every eval batch (worker lost track).
struct ShortAnswerSession(FakeSession);

impl BuildSession for ShortAnswerSession {
    fn new_build(&mut self, a: &str, b: &str, c: u32) -> Result<StatsSummary, EngineError> {
        self.0.new_build(a, b, c)
    }
    fn eval(&mut self, candidates: &[Vec<BuildOp>]) -> Result<Vec<EvalResult>, EngineError> {
        let mut r = self.0.eval(candidates)?;
        r.pop();
        Ok(r)
    }
    fn commit(&mut self, ops: &[BuildOp]) -> Result<StatsSummary, EngineError> {
        self.0.commit(ops)
    }
    fn info(&mut self) -> Result<BuildInfo, EngineError> {
        self.0.info()
    }
    fn calc(&mut self) -> Result<StatsSummary, EngineError> {
        self.0.calc()
    }
    fn dump(&mut self) -> Result<DataDump, EngineError> {
        self.0.dump()
    }
    fn export_code(&mut self) -> Result<String, EngineError> {
        self.0.export_code()
    }
}

#[test]
fn short_eval_answer_is_worker_dirty_and_nothing_is_committed() {
    let g = empty_graph();
    let value = |_: u32| 0.0;
    let profile = ScoringProfile::by_name("bossing").expect("bossing profile");
    let main = main_group();
    let mut session = ShortAnswerSession(FakeSession::new(&main));
    let input = OptimizeInput {
        g: &g,
        value: &value,
        profile: &profile,
        primary: Attr::Str,
        main_group: main.clone(),
        alternates: vec![gem("A"), gem("B")],
        limits: Limits::default(),
    };
    let cancel = AtomicBool::new(false);
    let Err(err) = optimize(&mut session, input, &cancel) else {
        panic!("3 answers for 4 candidates must fail");
    };
    assert!(matches!(err, EngineError::WorkerDirty(_)), "{err}");
    assert_eq!(session.0.commits, 0, "no candidate may be committed");
}

#[test]
fn deficit_only_limits_skip_support_swaps_control_accepts_them() {
    let alts = [gem("A"), gem("B")];
    let cancel = AtomicBool::new(false);

    let deficit = Limits {
        deficit_only: true,
        ..Limits::default()
    };
    let (out, session) = run(&main_group(), &alts, deficit, &cancel);
    let out = out.expect("deficit-only run");
    assert_eq!(
        session.eval_calls(),
        0,
        "no deficit move exists: nothing evaluated"
    );
    assert_eq!(out.evals, 0);
    assert_eq!(out.final_score, out.start_score);
    assert!(out.trace.is_empty());

    // Control: the same state with normal limits takes the large support gain.
    let (out, session) = run(&main_group(), &alts, Limits::default(), &cancel);
    let out = out.expect("normal run");
    assert!(session.eval_calls() > 0);
    assert!(out.final_score > out.start_score);
    assert!(!out.trace.is_empty());
}
