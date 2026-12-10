//! `LlmBackend` over the user's installed Claude Code CLI (subscription login). Each session
//! gets a fresh random temp dir (system prompt, settings, empty cwd) removed afterwards; the
//! MCP token travels only in the child's environment.

use std::process::{Command, Stdio};
use std::sync::atomic::AtomicBool;
use std::sync::Arc;
use std::time::Duration;

use super::claude_binary_resolver::ClaudeBinary;
use super::claude_command_builder::{build_command, SETTINGS_JSON};
use super::claude_session_runner::run_command;
use super::llm_backend_trait::{
    BackendStatus, LlmBackend, LlmEvent, LlmFailure, SessionKind, SessionOutcome, SessionRequest,
};

/// `--permission-prompts` first shipped in 2.1.259 (research 02); older CLIs are refused.
pub const MIN_CLAUDE_VERSION: (u32, u32, u32) = (2, 1, 259);

/// Flags the builder relies on; a CLI whose `--help` lacks one is refused (never dropped).
const REQUIRED_FLAGS: &[&str] = &[
    "--strict-mcp-config",
    "--mcp-config",
    "--setting-sources",
    "--settings",
    "--tools",
    "--disallowedTools",
    "--permission-mode",
    "--permission-prompts",
    "--disable-slash-commands",
    "--no-session-persistence",
];

static SESSION_ROOT: std::sync::OnceLock<std::path::PathBuf> = std::sync::OnceLock::new();

/// Set once at app start (`<data>/llm-sessions`); tests fall back to the system temp dir.
pub fn set_session_root(dir: std::path::PathBuf) {
    let _ = SESSION_ROOT.set(dir);
}

fn session_root() -> std::path::PathBuf {
    SESSION_ROOT
        .get()
        .cloned()
        .unwrap_or_else(|| std::env::temp_dir().join("pobai-llm-sessions"))
}

pub struct ClaudeCodeBridge {
    pub bin: ClaudeBinary,
}

/// "2.1.341 (Claude Code)" -> (2, 1, 341).
pub fn parse_version(s: &str) -> Option<(u32, u32, u32)> {
    let v = s.split_whitespace().next()?;
    let mut it = v.split('.').map(|p| p.parse::<u32>().ok());
    Some((it.next()??, it.next()??, it.next()??))
}

/// Run `bin <args>` with a timeout; stdout as text.
fn run_cli(bin: &ClaudeBinary, args: &[&str], timeout: Duration) -> Result<String, String> {
    let mut child = Command::new(&bin.program)
        .args(&bin.prefix_args)
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| e.to_string())?;
    let out = child.stdout.take();
    let reader = std::thread::spawn(move || {
        let mut s = String::new();
        if let Some(mut o) = out {
            let _ = std::io::Read::read_to_string(&mut o, &mut s);
        }
        s
    });
    let start = std::time::Instant::now();
    loop {
        match child.try_wait() {
            Ok(Some(_)) => break,
            Ok(None) if start.elapsed() < timeout => std::thread::sleep(Duration::from_millis(50)),
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return Err("CLI did not answer in time".into());
            }
        }
    }
    reader.join().map_err(|_| "reader panicked".to_string())
}

impl ClaudeCodeBridge {
    fn session_files(&self, req: &SessionRequest) -> std::io::Result<tempfile::TempDir> {
        // Under the app data dir, not world-writable /tmp: no planted CLAUDE.md in a parent
        // directory can reach the session (review M4).
        let root = session_root();
        std::fs::create_dir_all(&root)?;
        let dir = tempfile::Builder::new()
            .prefix("pobai-claude-")
            .tempdir_in(&root)?;
        std::fs::write(dir.path().join("system.md"), &req.system_prompt)?;
        std::fs::write(dir.path().join("settings.json"), SETTINGS_JSON)?;
        let cwd = dir.path().join("cwd");
        std::fs::create_dir(&cwd)?;
        // Fresh dir: nothing the CLI could pick up as project config may exist (audit A4).
        if cwd.join(".claude").exists() || cwd.join(".mcp.json").exists() {
            return Err(std::io::Error::other("session dir not empty"));
        }
        Ok(dir)
    }
}

pub fn required_tools(kind: SessionKind) -> &'static [&'static str] {
    match kind {
        SessionKind::Shortlist => &["submit_shortlist"],
        SessionKind::Explain => &["submit_explanations"],
    }
}

impl LlmBackend for ClaudeCodeBridge {
    fn id(&self) -> &'static str {
        "claude-code"
    }

    fn preflight(&self) -> BackendStatus {
        let mut status = BackendStatus {
            installed: true,
            version: None,
            path: Some(self.bin.display()),
            problem: None,
        };
        let version = match run_cli(&self.bin, &["--version"], Duration::from_secs(15)) {
            Ok(v) => v.trim().to_string(),
            Err(e) => {
                status.installed = false;
                status.problem = Some(e);
                return status;
            }
        };
        status.version = Some(version.clone());
        match parse_version(&version) {
            Some(v) if v >= MIN_CLAUDE_VERSION => {}
            _ => {
                let (a, b, c) = MIN_CLAUDE_VERSION;
                status.problem = Some(format!("Claude Code {a}.{b}.{c} or newer is required"));
                return status;
            }
        }
        let help = run_cli(&self.bin, &["--help"], Duration::from_secs(15)).unwrap_or_default();
        if let Some(f) = REQUIRED_FLAGS.iter().find(|f| !help.contains(*f)) {
            status.problem = Some(format!("installed CLI lacks {f}"));
        }
        status
    }

    fn run_session(
        &self,
        req: &SessionRequest,
        events: &dyn Fn(LlmEvent),
        cancel: &Arc<AtomicBool>,
    ) -> SessionOutcome {
        let dir = match self.session_files(req) {
            Ok(d) => d,
            Err(e) => {
                return SessionOutcome::Failed {
                    failure: LlmFailure::IsolationFailed,
                    detail: format!("session dir: {e}"),
                }
            }
        };
        let cmd = build_command(
            &self.bin,
            req,
            dir.path(),
            &dir.path().join("cwd"),
            std::env::vars_os(),
        );
        // `dir` is dropped (deleted) after the child has been reaped.
        run_command(
            &cmd,
            &req.user_prompt,
            required_tools(req.kind),
            req.wall_timeout,
            req.idle_timeout,
            events,
            cancel,
        )
    }
}
