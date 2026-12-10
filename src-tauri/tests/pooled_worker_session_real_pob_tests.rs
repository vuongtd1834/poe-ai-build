//! `PooledBuildSession` against real PoB (phase 3 success criteria): the fingerprint check
//! never trips on a healthy worker, and a worker killed with SIGKILL mid-session costs exactly
//! one failed call; the next call replays the committed build on a fresh worker.
//! Gated on the PoB source like the other real-PoB tests.

mod common;

use std::path::PathBuf;

use pob_ai::optimizer::build_session::BuildSession;
use pob_ai::optimizer::pooled_build_session::{
    fingerprint_matches, PooledBuildSession, CHECK_EVERY,
};
use pob_ai::pob_worker::build_ops::{BuildOp, GemSpec};
use pob_ai::pob_worker::job_env::JobEnv;
use pob_ai::pob_worker::worker_pool::{PoolConfig, WorkerPool};

fn spark_group() -> BuildOp {
    BuildOp::SetSkillGroup {
        index: 1,
        gems: vec![GemSpec {
            id: None,
            name: "Spark".into(),
            level: 20,
            quality: 0,
        }],
        main: true,
        include_in_full_dps: true,
    }
}

#[test]
fn pooled_session_survives_kill_and_fingerprint_stays_quiet() {
    let Some(root) = common::pob_root() else {
        eprintln!("SKIP: no PoB source");
        return;
    };
    let exe = PathBuf::from(env!("CARGO_BIN_EXE_pob-ai"));
    let pool = WorkerPool::new(
        JobEnv::for_source_dir(root, exe, false),
        PoolConfig::with_size(1),
    );
    let mut s = PooledBuildSession::new(pool.clone());
    s.new_build("Sorceress", "Stormweaver", 90).unwrap();
    let committed = s.commit(&[spark_group()]).unwrap();
    assert!(committed.dps > 0.0);

    // > CHECK_EVERY eval calls: the health check runs and must not trip.
    let candidate = vec![vec![BuildOp::SetLevel { level: 91 }]];
    for _ in 0..CHECK_EVERY + 2 {
        let r = s.eval(&candidate).unwrap();
        assert_eq!(r.len(), 1);
    }
    assert!(fingerprint_matches(&committed, &s.calc().unwrap()));

    // Kill the worker out from under the session.
    let pid = s.worker_pid().expect("session holds a worker");
    let status = std::process::Command::new("kill")
        .args(["-9", &pid.to_string()])
        .status();
    if !status.map(|s| s.success()).unwrap_or(false) {
        eprintln!("SKIP kill part: no `kill` command");
        return;
    }
    std::thread::sleep(std::time::Duration::from_millis(200));
    assert!(
        s.calc().is_err(),
        "the call that hits the dead worker fails"
    );
    let replayed = s.calc().expect("next call replays on a fresh worker");
    assert!(
        fingerprint_matches(&committed, &replayed),
        "{committed:?}\n{replayed:?}"
    );
    assert_ne!(s.worker_pid(), Some(pid));
    assert_eq!(pool.live(), 1);
}
