//! Worker pool + worker process hardening against a fake child (common/fake_pob_worker_child.rs,
//! run by this same binary when started with `--pob-worker`; harness = false, own runner):
//! crash, hang (timeout), id mismatch, generation / version checks, startup failures opening the
//! circuit breaker, blocking at pool size, and process-tree kill (phase 3, audit A8/A12/A14).

use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use pob_ai::pob_worker::job_env::JobEnv;
use pob_ai::pob_worker::worker_pool::{PoolConfig, PoolError, WorkerPool};
use pob_ai::pob_worker::worker_process::{
    SpawnExpectations, WorkerError, WorkerProcess, WorkerSpawnConfig, WorkerTimeouts,
};
use serde_json::json;

#[path = "common/fake_pob_worker_child.rs"]
mod fake_pob_worker_child;

/// This test binary is also the fake worker (see `main`).
fn fake_exe() -> PathBuf {
    std::env::current_exe().unwrap()
}

fn quick() -> WorkerTimeouts {
    WorkerTimeouts {
        startup: Duration::from_secs(5),
        dump: Duration::from_secs(5),
        call: Duration::from_millis(600),
    }
}

fn pool(mode: &str, size: usize) -> Arc<WorkerPool> {
    let env = JobEnv::for_source_dir(PathBuf::from("/fake").join(mode), fake_exe(), false);
    let cfg = PoolConfig {
        timeouts: quick(),
        breaker_window: Duration::from_secs(60),
        ..PoolConfig::with_size(size)
    };
    WorkerPool::new(env, cfg)
}

fn spawn(mode: &str, expect: SpawnExpectations) -> Result<WorkerProcess, WorkerError> {
    let cfg = WorkerSpawnConfig {
        exe: fake_exe(),
        pob_root: PathBuf::from("/fake").join(mode),
        show_log: false,
    };
    WorkerProcess::spawn_with(
        &cfg,
        &SpawnExpectations {
            timeouts: quick(),
            ..expect
        },
    )
}

#[cfg(unix)]
fn alive(pid: u32) -> bool {
    // Zombies still have /proc entries: read the state letter.
    std::fs::read_to_string(format!("/proc/{pid}/stat"))
        .map(|s| !s.split(") ").nth(1).unwrap_or("").starts_with('Z'))
        .unwrap_or(false)
}

fn crash_mid_call_errors_poisons_and_the_pool_replaces_the_worker() {
    let p = pool("ok", 1);
    {
        let mut w = p.acquire().unwrap();
        assert!(w.call("calc", json!({})).is_ok());
        assert!(w.call("crash", json!({})).is_err());
        assert!(w.is_poisoned());
        let e = w.call("calc", json!({})).unwrap_err().to_string();
        assert!(e.contains("poisoned"), "{e}");
    }
    assert_eq!(p.live(), 0, "poisoned worker is not returned to the pool");
    let mut w = p.acquire().unwrap();
    assert!(
        w.call("calc", json!({})).is_ok(),
        "next call succeeds on a fresh worker"
    );
}

fn hung_call_times_out_and_kills_the_worker() {
    let mut w = spawn("ok", SpawnExpectations::default()).unwrap();
    let t0 = Instant::now();
    let e = w.call("hang", json!({})).unwrap_err();
    assert!(
        matches!(e, WorkerError::Timeout(ref m) if m == "hang"),
        "{e}"
    );
    assert!(t0.elapsed() < Duration::from_secs(3));
    assert!(w.is_poisoned());
}

fn response_for_another_id_is_a_protocol_error() {
    let mut w = spawn("ok", SpawnExpectations::default()).unwrap();
    let e = w.call("wrong_id", json!({})).unwrap_err();
    assert!(
        matches!(e, WorkerError::Protocol(ref m) if m.contains("id")),
        "{e}"
    );
    assert!(w.is_poisoned());
}

fn ordinary_rpc_errors_keep_the_worker_usable() {
    let mut w = spawn("ok", SpawnExpectations::default()).unwrap();
    assert!(matches!(
        w.call("nope", json!({})),
        Err(WorkerError::Rpc { .. })
    ));
    assert!(!w.is_poisoned());
    assert!(w.call("calc", json!({})).is_ok());
}

fn ready_banner_must_match_generation_and_pinned_version() {
    let e = spawn(
        "bad_gen",
        SpawnExpectations {
            generation: 7,
            ..Default::default()
        },
    )
    .err()
    .unwrap();
    assert!(e.to_string().contains("gen"), "{e}");
    let expect = SpawnExpectations {
        pob_version: Some("9.9.9".into()),
        ..Default::default()
    };
    assert!(spawn("ok", expect.clone()).is_ok());
    let e = spawn("old_version", expect).err().unwrap();
    assert!(e.to_string().contains("pinned"), "{e}");
    let e = spawn("hang_start", SpawnExpectations::default())
        .err()
        .unwrap();
    assert!(
        matches!(e, WorkerError::Timeout(ref m) if m == "startup"),
        "{e}"
    );
}

fn repeated_startup_failures_open_the_breaker() {
    let p = pool("fail_start", 2);
    let t0 = Instant::now();
    let e = p.acquire().err().unwrap();
    assert!(matches!(e, PoolError::StartupFailed(_)), "{e}");
    // 3 attempts with 0 + 0.5 s + 1 s backoff.
    assert!(
        t0.elapsed() >= Duration::from_millis(1400),
        "{:?}",
        t0.elapsed()
    );
    assert_eq!(p.live(), 0);
    // Breaker stays open: fail fast.
    let t1 = Instant::now();
    assert!(matches!(p.acquire(), Err(PoolError::StartupFailed(_))));
    assert!(t1.elapsed() < Duration::from_millis(200));
}

fn acquire_blocks_at_pool_size_until_a_worker_is_released() {
    let p = pool("ok", 1);
    let first = p.acquire().unwrap();
    let first_pid = first.pid();
    let p2 = Arc::clone(&p);
    let waiter = std::thread::spawn(move || p2.acquire().unwrap().pid());
    std::thread::sleep(Duration::from_millis(300));
    assert!(!waiter.is_finished(), "second acquire waits");
    drop(first);
    assert_eq!(waiter.join().unwrap(), first_pid, "idle worker reused");
    assert_eq!(p.live(), 1);
    p.shutdown();
    assert_eq!(p.live(), 0);
    assert!(matches!(p.acquire(), Err(PoolError::Closed)));
}

#[cfg(unix)]
fn dropping_the_pool_kills_the_whole_worker_process_tree() {
    let p = pool("ok", 1);
    let (worker_pid, grandchild) = {
        let mut w = p.acquire().unwrap();
        let gc = w.call("spawn_child", json!({})).unwrap().as_u64().unwrap() as u32;
        (w.pid(), gc)
    };
    assert!(alive(worker_pid) && alive(grandchild));
    drop(p);
    let deadline = Instant::now() + Duration::from_secs(5);
    while (alive(worker_pid) || alive(grandchild)) && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(50));
    }
    assert!(!alive(worker_pid), "worker killed");
    assert!(
        !alive(grandchild),
        "grandchild killed with the process group"
    );
}

/// Review H1: when the breaker opens, every blocked acquirer must fail, not sleep forever.
fn breaker_open_fails_every_waiter() {
    let p = pool("fail_start", 1);
    let (tx, rx) = std::sync::mpsc::channel();
    for _ in 0..3 {
        let (p, tx) = (Arc::clone(&p), tx.clone());
        std::thread::spawn(move || tx.send(p.acquire().err()).unwrap());
    }
    for i in 0..3 {
        let e = rx
            .recv_timeout(Duration::from_secs(15))
            .unwrap_or_else(|_| panic!("waiter {i} still blocked"));
        assert!(matches!(e, Some(PoolError::StartupFailed(_))), "{e:?}");
    }
}

/// Audit A14 / review M4: workers that keep crashing open the breaker too.
fn crash_loop_opens_the_breaker() {
    let p = pool("ok", 1);
    for _ in 0..3 {
        let mut w = p.acquire().unwrap();
        assert!(w.call("crash", json!({})).is_err());
    }
    assert!(matches!(p.acquire(), Err(PoolError::StartupFailed(_))));
    assert_eq!(p.live(), 0);
}

/// Audit A8: a worker whose parent died (reparented) exits on its own.
#[cfg(unix)]
fn worker_exits_when_its_parent_dies() {
    use std::io::Read;
    use std::process::{Command, Stdio};
    // `sh` starts the worker (stdin kept open via `<&0`), prints its pid and exits.
    let mut sh = Command::new("sh")
        .arg("-c")
        .arg(r#""$0" --pob-worker --pob-root /fake/ok --parent-pid $$ <&0 >/dev/null 2>&1 & echo $!"#)
        .arg(fake_exe())
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let _keep_stdin_open = sh.stdin.take();
    let mut out = String::new();
    sh.stdout.take().unwrap().read_to_string(&mut out).unwrap();
    sh.wait().unwrap();
    let pid: u32 = out.trim().parse().unwrap();
    let deadline = Instant::now() + Duration::from_secs(5);
    while alive(pid) && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(50));
    }
    assert!(!alive(pid), "orphaned worker {pid} still running");
}

type TestFn = fn();

fn tests() -> Vec<(&'static str, TestFn)> {
    #[cfg_attr(not(unix), allow(unused_mut))]
    let mut list: Vec<(&'static str, TestFn)> = vec![
        (
            "crash_mid_call_errors_poisons_and_the_pool_replaces_the_worker",
            crash_mid_call_errors_poisons_and_the_pool_replaces_the_worker,
        ),
        (
            "hung_call_times_out_and_kills_the_worker",
            hung_call_times_out_and_kills_the_worker,
        ),
        (
            "response_for_another_id_is_a_protocol_error",
            response_for_another_id_is_a_protocol_error,
        ),
        (
            "ordinary_rpc_errors_keep_the_worker_usable",
            ordinary_rpc_errors_keep_the_worker_usable,
        ),
        (
            "ready_banner_must_match_generation_and_pinned_version",
            ready_banner_must_match_generation_and_pinned_version,
        ),
        (
            "repeated_startup_failures_open_the_breaker",
            repeated_startup_failures_open_the_breaker,
        ),
        (
            "acquire_blocks_at_pool_size_until_a_worker_is_released",
            acquire_blocks_at_pool_size_until_a_worker_is_released,
        ),
        (
            "breaker_open_fails_every_waiter",
            breaker_open_fails_every_waiter,
        ),
        ("crash_loop_opens_the_breaker", crash_loop_opens_the_breaker),
    ];
    #[cfg(unix)]
    list.push((
        "worker_exits_when_its_parent_dies",
        worker_exits_when_its_parent_dies,
    ));
    #[cfg(unix)]
    list.push((
        "dropping_the_pool_kills_the_whole_worker_process_tree",
        dropping_the_pool_kills_the_whole_worker_process_tree,
    ));
    list
}

/// Fake worker when spawned with `--pob-worker`; else a tiny parallel test runner
/// (`cargo test --test worker_pool_fake_child_tests [filter]`).
fn main() {
    if std::env::args().nth(1).as_deref() == Some("--pob-worker") {
        fake_pob_worker_child::run();
        return;
    }
    let filter = std::env::args().skip(1).find(|a| !a.starts_with('-'));
    let selected: Vec<_> = tests()
        .into_iter()
        .filter(|(name, _)| filter.as_deref().is_none_or(|f| name.contains(f)))
        .collect();
    println!("\nrunning {} tests", selected.len());
    let handles: Vec<_> = selected
        .into_iter()
        .map(|(name, f)| (name, std::thread::spawn(f)))
        .collect();
    let mut failed = Vec::new();
    for (name, h) in handles {
        let ok = h.join().is_ok();
        println!("test {name} ... {}", if ok { "ok" } else { "FAILED" });
        if !ok {
            failed.push(name);
        }
    }
    if !failed.is_empty() {
        println!("\nfailures: {failed:?}");
        std::process::exit(1);
    }
    println!("\ntest result: ok");
}
