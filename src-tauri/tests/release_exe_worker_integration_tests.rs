//! Phase 9 (audit A15): the real `--release` Tauri exe (GUI subsystem on Windows) must work as
//! the PoB worker over piped stdio. CI builds the exe, then runs this test with `POBAI_EXE` set
//! to it; locally the test skips unless both `POBAI_EXE` and the PoB source are present.
//! Kill-parent cleanup is covered by `process_tree_guard` tests and smoke item 7.

mod common;

use std::path::PathBuf;

use pob_ai::optimizer::build_session::BuildSession;
use pob_ai::optimizer::pooled_build_session::PooledBuildSession;
use pob_ai::pob_worker::build_ops::{BuildOp, GemSpec};
use pob_ai::pob_worker::job_env::JobEnv;
use pob_ai::pob_worker::worker_pool::{PoolConfig, WorkerPool};

#[test]
fn release_exe_runs_as_pob_worker() {
    let Some(exe) = std::env::var_os("POBAI_EXE").map(PathBuf::from) else {
        eprintln!("SKIP: POBAI_EXE not set");
        return;
    };
    let Some(root) = common::pob_root() else {
        eprintln!("SKIP: no PoB source");
        return;
    };
    assert!(exe.is_file(), "POBAI_EXE is not a file: {}", exe.display());
    let pool = WorkerPool::new(
        JobEnv::for_source_dir(root, exe, false),
        PoolConfig::with_size(1),
    );
    let mut s = PooledBuildSession::new(pool.clone());
    s.new_build("Sorceress", "Stormweaver", 90)
        .expect("release exe worker starts and creates a build");
    let stats = s
        .commit(&[BuildOp::SetSkillGroup {
            index: 1,
            gems: vec![GemSpec {
                id: None,
                name: "Spark".into(),
                level: 20,
                quality: 0,
            }],
            main: true,
            include_in_full_dps: true,
        }])
        .expect("calc through the release exe");
    assert!(stats.dps > 0.0, "Spark DPS must be positive: {}", stats.dps);
    let code = s.export_code().expect("export a build code");
    assert!(!code.is_empty());
}
