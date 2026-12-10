//! Session runner edge cases with a fake CLI (`/bin/sh`): cancel mid-session, wall timeout with
//! a chatty child, oversized stream line, model turn before init, api_retry categories.
#![cfg(unix)]

use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use pob_ai::llm::claude_command_builder::ClaudeCommand;
use pob_ai::llm::claude_session_runner::run_command;
use pob_ai::llm::llm_backend_trait::{LlmFailure, SessionOutcome};

const INIT: &str = r#"{"type":"system","subtype":"init","tools":["mcp__pob-ai__submit_shortlist"],"mcp_servers":[{"name":"pob-ai","status":"connected"}],"plugins":[],"skills":[],"slash_commands":[],"permissionMode":"dontAsk"}"#;
const TURN: &str = r#"{"type":"assistant","message":{"content":[{"type":"tool_use","name":"mcp__pob-ai__submit_shortlist","input":{}}]}}"#;
const SUCCESS: &str =
    r#"{"type":"result","subtype":"success","is_error":false,"num_turns":1,"result":"ok"}"#;

/// Write `lines` to a file in `dir`, then run `sh -c "cat >/dev/null; cat <file>; <tail>"`.
fn scripted(dir: &Path, lines: &[&str], tail: &str) -> ClaudeCommand {
    let file: PathBuf = dir.join("session.jsonl");
    std::fs::write(&file, lines.join("\n") + "\n").unwrap();
    ClaudeCommand {
        program: "/bin/sh".into(),
        args: vec![
            "-c".into(),
            format!("cat >/dev/null; cat '{}'; {tail}", file.display()),
        ],
        env: vec![("PATH".into(), OsString::from("/usr/bin:/bin"))],
        cwd: dir.to_path_buf(),
    }
}

fn run(cmd: &ClaudeCommand, wall: Duration, idle: Duration, cancel: &AtomicBool) -> SessionOutcome {
    run_command(
        cmd,
        "prompt",
        &["submit_shortlist"],
        wall,
        idle,
        &|_| {},
        cancel,
    )
}

fn failure(o: &SessionOutcome) -> Option<LlmFailure> {
    match o {
        SessionOutcome::Failed { failure, .. } => Some(*failure),
        _ => None,
    }
}

#[test]
fn cancel_flag_raised_mid_session_stops_it_promptly() {
    let dir = tempfile::tempdir().unwrap();
    let cmd = scripted(dir.path(), &[INIT, TURN], "sleep 30");
    let cancel = Arc::new(AtomicBool::new(false));
    let c2 = cancel.clone();
    let raiser = std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(800));
        c2.store(true, Ordering::SeqCst);
    });
    let t = Instant::now();
    let o = run(
        &cmd,
        Duration::from_secs(60),
        Duration::from_secs(60),
        &cancel,
    );
    raiser.join().unwrap();
    assert_eq!(failure(&o), Some(LlmFailure::Cancelled));
    assert!(t.elapsed() < Duration::from_secs(10), "{:?}", t.elapsed());
}

#[test]
fn cancel_flag_already_set_never_waits_for_the_child() {
    let dir = tempfile::tempdir().unwrap();
    let cmd = scripted(dir.path(), &[INIT], "sleep 30");
    let t = Instant::now();
    let o = run(
        &cmd,
        Duration::from_secs(60),
        Duration::from_secs(60),
        &AtomicBool::new(true),
    );
    assert_eq!(failure(&o), Some(LlmFailure::Cancelled));
    assert!(t.elapsed() < Duration::from_secs(5));
}

#[test]
fn wall_timeout_wins_over_a_child_that_keeps_talking() {
    // Output every 100 ms keeps the idle timer fresh; only the wall clock can stop it.
    let dir = tempfile::tempdir().unwrap();
    let chatter = r#"while :; do echo '{"type":"rate_limit_event","rate_limit_info":{"status":"allowed"}}'; sleep 0.1; done"#;
    let cmd = scripted(dir.path(), &[INIT], chatter);
    let t = Instant::now();
    let o = run(
        &cmd,
        Duration::from_secs(1),
        Duration::from_secs(10),
        &AtomicBool::new(false),
    );
    assert_eq!(failure(&o), Some(LlmFailure::Timeout));
    assert!(t.elapsed() < Duration::from_secs(6), "{:?}", t.elapsed());
}

#[test]
fn stream_line_over_4_mib_fails_the_session() {
    let dir = tempfile::tempdir().unwrap();
    let big = "head -c 4300000 /dev/zero | tr '\\0' a; echo; sleep 30";
    let cmd = scripted(dir.path(), &[INIT], big);
    let o = run(
        &cmd,
        Duration::from_secs(60),
        Duration::from_secs(60),
        &AtomicBool::new(false),
    );
    match &o {
        SessionOutcome::Failed { failure, detail } => {
            assert_eq!(*failure, LlmFailure::Failed);
            assert!(detail.contains("too long"), "{detail}");
        }
        other => panic!("{other:?}"),
    }
}

#[test]
fn model_turn_before_init_is_an_isolation_failure() {
    let dir = tempfile::tempdir().unwrap();
    let cmd = scripted(dir.path(), &[TURN, INIT], "sleep 30");
    let o = run(
        &cmd,
        Duration::from_secs(60),
        Duration::from_secs(60),
        &AtomicBool::new(false),
    );
    assert_eq!(failure(&o), Some(LlmFailure::IsolationFailed));
}

#[test]
fn api_retry_authentication_failed_means_not_logged_in() {
    let dir = tempfile::tempdir().unwrap();
    let retry = r#"{"type":"system","subtype":"api_retry","error":"authentication_failed"}"#;
    let cmd = scripted(dir.path(), &[INIT, retry], "sleep 30");
    let o = run(
        &cmd,
        Duration::from_secs(60),
        Duration::from_secs(60),
        &AtomicBool::new(false),
    );
    assert_eq!(failure(&o), Some(LlmFailure::NotLoggedIn));
}

#[test]
fn api_retry_billing_and_rate_limit_abort_as_usage_limited() {
    for error in ["billing_error", "rate_limit"] {
        let dir = tempfile::tempdir().unwrap();
        let retry = format!(r#"{{"type":"system","subtype":"api_retry","error":"{error}"}}"#);
        let cmd = scripted(dir.path(), &[INIT, &retry], "sleep 30");
        let o = run(
            &cmd,
            Duration::from_secs(60),
            Duration::from_secs(60),
            &AtomicBool::new(false),
        );
        assert_eq!(failure(&o), Some(LlmFailure::UsageLimited), "{error}");
    }
}

#[test]
fn transient_api_retry_does_not_end_the_session() {
    let dir = tempfile::tempdir().unwrap();
    let retry = r#"{"type":"system","subtype":"api_retry","error":"server_error"}"#;
    let cmd = scripted(dir.path(), &[INIT, retry, TURN, SUCCESS], "true");
    let o = run(
        &cmd,
        Duration::from_secs(60),
        Duration::from_secs(60),
        &AtomicBool::new(false),
    );
    assert_eq!(o, SessionOutcome::Finished { turns: 1 });
}

#[test]
fn success_subtype_with_is_error_true_is_a_failure() {
    let dir = tempfile::tempdir().unwrap();
    let bad = r#"{"type":"result","subtype":"success","is_error":true,"num_turns":1,"result":""}"#;
    let cmd = scripted(dir.path(), &[INIT, bad], "true");
    let o = run(
        &cmd,
        Duration::from_secs(60),
        Duration::from_secs(60),
        &AtomicBool::new(false),
    );
    assert_eq!(failure(&o), Some(LlmFailure::Failed));
}

#[test]
fn child_exiting_without_result_is_a_failure() {
    let dir = tempfile::tempdir().unwrap();
    let cmd = scripted(dir.path(), &[INIT, TURN], "exit 0");
    let o = run(
        &cmd,
        Duration::from_secs(60),
        Duration::from_secs(60),
        &AtomicBool::new(false),
    );
    match &o {
        SessionOutcome::Failed { failure, detail } => {
            assert_eq!(*failure, LlmFailure::Failed);
            assert!(detail.contains("without a result"), "{detail}");
        }
        other => panic!("{other:?}"),
    }
}

/// BUG (suspected): the prompt is written to stdin before the timeout/cancel loop starts, so a
/// child that never reads stdin blocks `write_all` (once the 64 KiB pipe is full) with no
/// wall/idle/cancel handling. Expected: Timeout after ~2 s. Observed: blocks until the child exits.
#[test]
fn child_that_never_reads_stdin_still_hits_the_wall_timeout() {
    let cmd = ClaudeCommand {
        program: "/bin/sh".into(),
        args: vec!["-c".into(), "sleep 30".into()],
        env: vec![("PATH".into(), OsString::from("/usr/bin:/bin"))],
        cwd: std::env::temp_dir(),
    };
    let prompt = "x".repeat(200 * 1024);
    let t = Instant::now();
    let o = run_command(
        &cmd,
        &prompt,
        &["submit_shortlist"],
        Duration::from_secs(2),
        Duration::from_secs(2),
        &|_| {},
        &AtomicBool::new(false),
    );
    assert_eq!(failure(&o), Some(LlmFailure::Timeout));
    assert!(t.elapsed() < Duration::from_secs(10), "{:?}", t.elapsed());
}
