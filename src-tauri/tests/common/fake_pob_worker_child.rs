//! Fake `--pob-worker` child for pool / process tests (no PoB, no Lua): the test binary runs
//! this when started with `--pob-worker` (harness = false). The worker env is
//! cleared by the parent, so the behaviour is chosen by the last component of `--pob-root`:
//! - `ok`: ready banner (echoes `--gen`), then serves requests (see `respond`).
//! - `fail_start`: exits before the banner.  `hang_start`: never prints the banner.
//! - `bad_gen`: banner with the wrong generation.  `old_version`: banner with PoB "0.0.1".
//!
//! Methods in `ok` mode: `calc` (fixed stats), `memory`, `crash` (exit 9 mid-call), `hang`,
//! `wrong_id` (answers another id), `spawn_child` (starts `sleep 300`, returns its pid),
//! `shutdown`.
use std::io::{BufRead, Write};

pub fn run() {
    let args: Vec<String> = std::env::args().collect();
    let arg = |flag: &str| {
        args.iter()
            .position(|a| a == flag)
            .and_then(|i| args.get(i + 1))
            .cloned()
            .unwrap_or_default()
    };
    let mode = std::path::Path::new(&arg("--pob-root"))
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let gen: u64 = arg("--gen").parse().unwrap_or(0);
    // Same parent-death watchdog as the real worker (`worker_main`).
    pob_ai::pob_worker::process_tree_guard::spawn_parent_watchdog(
        arg("--parent-pid").parse().ok(),
        None,
    );
    match mode.as_str() {
        "fail_start" => std::process::exit(1),
        "hang_start" => loop {
            std::thread::sleep(std::time::Duration::from_secs(60));
        },
        _ => {}
    }
    let banner_gen = if mode == "bad_gen" { gen + 1 } else { gen };
    let version = if mode == "old_version" {
        "0.0.1"
    } else {
        "9.9.9"
    };
    let mut out = std::io::stdout().lock();
    let ready = serde_json::json!({"id": 0, "result": {"ready": true, "pobVersion": version,
        "treeVersion": "0_0", "startupMs": 1.0, "gen": banner_gen}});
    writeln!(out, "{ready}").unwrap();
    out.flush().unwrap();
    for line in std::io::stdin().lock().lines().map_while(Result::ok) {
        let req: serde_json::Value = serde_json::from_str(&line).unwrap_or_default();
        let id = req["id"].as_u64().unwrap_or(0);
        let method = req["method"].as_str().unwrap_or("");
        let reply = respond(id, method);
        writeln!(out, "{reply}").unwrap();
        out.flush().unwrap();
        if method == "shutdown" {
            break;
        }
    }
}

// `spawn_child` leaks its child on purpose: the test checks the process-tree kill reaps it.
#[allow(clippy::zombie_processes)]
fn respond(id: u64, method: &str) -> serde_json::Value {
    let ok = |result: serde_json::Value| serde_json::json!({"id": id, "result": result});
    match method {
        "calc" => ok(
            serde_json::json!({"dps": 100.0, "dps_source": "CombinedDPS",
            "stats": {"Life": 1000.0}, "warnings": []}),
        ),
        "memory" => ok(serde_json::json!({"rss_mb": 10.0, "peak_rss_mb": 10.0, "lua_mb": 0.0})),
        "crash" => std::process::exit(9),
        "hang" => loop {
            std::thread::sleep(std::time::Duration::from_secs(60));
        },
        "wrong_id" => serde_json::json!({"id": id + 1000, "result": true}),
        "spawn_child" => {
            let child = std::process::Command::new("sleep")
                .arg("300")
                .spawn()
                .expect("spawn sleep");
            ok(serde_json::json!(child.id()))
        }
        "shutdown" => ok(serde_json::json!(true)),
        other => {
            serde_json::json!({"id": id, "error": {"code": "unknown_method", "message": other}})
        }
    }
}
