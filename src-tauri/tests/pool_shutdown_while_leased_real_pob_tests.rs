//! Worker pool `shutdown` while a worker is leased (phase 3, audit A8): idle workers die at once,
//! the leased worker keeps serving calls, is killed when released, and no further acquire
//! succeeds. Gated on the PoB source like the other real-PoB tests.
#![cfg(unix)]

mod common;

use std::path::PathBuf;

use pob_ai::pob_worker::job_env::JobEnv;
use pob_ai::pob_worker::worker_pool::{PoolConfig, PoolError, WorkerPool};

/// True while `pid` runs (zombies count as gone).
#[cfg(unix)]
fn alive(pid: u32) -> bool {
    std::fs::read_to_string(format!("/proc/{pid}/stat"))
        .map(|s| !s.split(") ").nth(1).unwrap_or("").starts_with('Z'))
        .unwrap_or(false)
}

#[cfg(unix)]
#[test]
fn shutdown_spares_the_leased_worker_until_release_then_kills_it() {
    let Some(root) = common::pob_root() else {
        eprintln!("SKIP: no PoB source");
        return;
    };
    let exe = PathBuf::from(env!("CARGO_BIN_EXE_pob-ai"));
    let pool = WorkerPool::new(
        JobEnv::for_source_dir(root, exe, false),
        PoolConfig::with_size(2),
    );
    let leased = pool.acquire().unwrap();
    let idle = pool.acquire().unwrap();
    let idle_pid = idle.pid();
    drop(idle); // back to the idle list
    let leased_pid = leased.pid();
    assert_eq!(pool.live(), 2);

    pool.shutdown();
    assert_eq!(pool.live(), 1, "shutdown kills idle workers at once");
    assert!(!alive(idle_pid), "idle worker process gone");
    assert!(
        matches!(pool.acquire(), Err(PoolError::Closed)),
        "no new lease after shutdown"
    );

    let mut leased = leased;
    leased
        .calc()
        .expect("leased worker still serves calls after shutdown");
    assert!(alive(leased_pid));

    drop(leased);
    assert_eq!(
        pool.live(),
        0,
        "released worker is not returned to a closed pool"
    );
    assert!(!alive(leased_pid), "leased worker killed on release");
}
