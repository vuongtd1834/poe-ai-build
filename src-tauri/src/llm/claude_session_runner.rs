//! Runs one prepared `claude -p` command (audit A4/A8/A14): process-tree containment, prompt on
//! stdin, stdout read line by line on a thread; the loop enforces wall/idle timeouts, the cancel
//! flag, the fail-closed init gate and the usage-limit abort. The child is always killed and
//! reaped before returning.

use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::RecvTimeoutError;
use std::time::{Duration, Instant};

use super::claude_child_pipes;
use super::claude_command_builder::ClaudeCommand;
use super::isolation_init_check::check_init;
use super::llm_backend_trait::{LlmEvent, LlmFailure, SessionOutcome};
use super::stream_json_parser::{parse_line, StreamEvent};
use crate::pob_worker::process_tree_guard;

/// A stream-json line longer than this is treated as a broken session.
const MAX_LINE_BYTES: u64 = 4 << 20;
const POLL: Duration = Duration::from_millis(200);

/// API retry categories that will not resolve within a session.
fn retry_failure(error: &str) -> Option<LlmFailure> {
    match error {
        "rate_limit" | "billing_error" => Some(LlmFailure::UsageLimited),
        "authentication_failed" => Some(LlmFailure::NotLoggedIn),
        _ => None,
    }
}

/// Failed `result` text -> failure kind (CLI wording, checked case-insensitively).
fn result_failure(text: &str) -> LlmFailure {
    let t = text.to_ascii_lowercase();
    if t.contains("not logged in") || t.contains("/login") || t.contains("invalid api key") {
        LlmFailure::NotLoggedIn
    } else if t.contains("usage limit") || t.contains("rate limit") || t.contains("limit reached") {
        LlmFailure::UsageLimited
    } else {
        LlmFailure::Failed
    }
}

fn fail(failure: LlmFailure, detail: impl Into<String>) -> SessionOutcome {
    SessionOutcome::Failed {
        failure,
        detail: detail.into(),
    }
}

fn spawn(cmd: &ClaudeCommand) -> std::io::Result<Child> {
    let mut c = Command::new(&cmd.program);
    c.args(&cmd.args)
        .env_clear()
        .envs(cmd.env.iter().map(|(k, v)| (k, v)))
        .current_dir(&cmd.cwd)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    process_tree_guard::configure(&mut c);
    let child = c.spawn()?;
    if let Err(e) = process_tree_guard::attach(&child) {
        let mut child = child;
        process_tree_guard::kill_tree(&mut child);
        return Err(e);
    }
    Ok(child)
}

/// Run the session; `required_tools` must all be offered by our MCP server at init.
pub fn run_command(
    cmd: &ClaudeCommand,
    prompt: &str,
    required_tools: &[&str],
    wall: Duration,
    idle: Duration,
    events: &dyn Fn(LlmEvent),
    cancel: &AtomicBool,
) -> SessionOutcome {
    let mut child = match spawn(cmd) {
        Ok(c) => c,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            return fail(LlmFailure::NotInstalled, e.to_string())
        }
        Err(e) => return fail(LlmFailure::Failed, format!("spawn: {e}")),
    };
    let outcome = drive(
        &mut child,
        prompt,
        required_tools,
        wall,
        idle,
        events,
        cancel,
    );
    process_tree_guard::kill_tree(&mut child);
    if let SessionOutcome::Failed { failure, detail } = &outcome {
        log::warn!("claude session failed ({}): {detail}", failure.code());
    }
    outcome
}

fn drive(
    child: &mut Child,
    prompt: &str,
    required_tools: &[&str],
    wall: Duration,
    idle: Duration,
    events: &dyn Fn(LlmEvent),
    cancel: &AtomicBool,
) -> SessionOutcome {
    // Readers start before the prompt is written, and the prompt goes in on its own thread:
    // a CLI that writes first must never block us before the timeout loop (review M1).
    if let Some(err) = child.stderr.take() {
        claude_child_pipes::drain_stderr(err);
    }
    let Some(out) = child.stdout.take() else {
        return fail(LlmFailure::Failed, "no stdout");
    };
    let rx = claude_child_pipes::read_lines(out, MAX_LINE_BYTES);
    if let Some(stdin) = child.stdin.take() {
        claude_child_pipes::write_prompt(stdin, prompt.to_string());
    }
    events(LlmEvent::Started);
    let start = Instant::now();
    let mut last = Instant::now();
    let mut initialized = false;
    let mut turns = 0;
    loop {
        if cancel.load(Ordering::SeqCst) {
            return fail(LlmFailure::Cancelled, "cancelled");
        }
        if start.elapsed() >= wall {
            return fail(LlmFailure::Timeout, "wall timeout");
        }
        if last.elapsed() >= idle {
            return fail(LlmFailure::Timeout, "idle timeout");
        }
        let line = match rx.recv_timeout(POLL) {
            Ok(Ok(l)) => l,
            Ok(Err(e)) => return fail(LlmFailure::Failed, e),
            Err(RecvTimeoutError::Timeout) => continue,
            Err(RecvTimeoutError::Disconnected) => {
                return fail(LlmFailure::Failed, "CLI exited without a result")
            }
        };
        last = Instant::now();
        if line.trim().is_empty() {
            continue;
        }
        let ev = match parse_line(line.trim()) {
            Ok(ev) => ev,
            Err(e) => return fail(LlmFailure::Failed, e),
        };
        match ev {
            StreamEvent::Init(info) => {
                if let Err(e) = check_init(&info, required_tools) {
                    return fail(LlmFailure::IsolationFailed, e);
                }
                initialized = true;
            }
            StreamEvent::Assistant { tool_calls } => {
                if !initialized {
                    return fail(LlmFailure::IsolationFailed, "model turn before init");
                }
                turns += 1;
                events(LlmEvent::Turn { n: turns });
                for name in tool_calls {
                    events(LlmEvent::ToolCalled { name });
                }
            }
            StreamEvent::RateLimited { status } => {
                return fail(
                    LlmFailure::UsageLimited,
                    format!("rate limit status {status}"),
                )
            }
            StreamEvent::ApiRetry { error } => {
                if let Some(f) = retry_failure(&error) {
                    return fail(f, format!("api retry: {error}"));
                }
            }
            StreamEvent::Result {
                is_error,
                subtype,
                turns,
                text,
            } => {
                return if is_error || subtype != "success" {
                    fail(result_failure(&text), format!("result {subtype}"))
                } else {
                    SessionOutcome::Finished { turns }
                };
            }
            StreamEvent::Other => {}
        }
    }
}
