//! Find the Claude Code CLI (audit A8): absolute PATH entries and known install dirs only;
//! never the working dir or the app dir (a planted `claude` there must not run). The user
//! confirms the found path once; it is then stored as `claudePath` in settings.
//! Windows: prefer `claude.exe`; an npm `claude.cmd` shim runs as `node <cli.js>` (no cmd.exe).

use std::path::{Path, PathBuf};

/// How to start the CLI: `program` plus fixed leading args (e.g. node's `cli.js`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ClaudeBinary {
    pub program: PathBuf,
    pub prefix_args: Vec<String>,
}

impl ClaudeBinary {
    /// Path the user confirms and settings store; `resolve(Some(path))` rebuilds `self` from it
    /// (review H1: for an npm shim that is `claude.cmd`, not `node.exe`).
    pub fn confirm_path(&self) -> PathBuf {
        match self.prefix_args.first() {
            // <prefix>/node_modules/@anthropic-ai/claude-code/cli.js -> <prefix>/claude.cmd
            Some(cli) => Path::new(cli)
                .ancestors()
                .nth(4)
                .map(|p| p.join("claude.cmd"))
                .unwrap_or_else(|| self.program.clone()),
            None => self.program.clone(),
        }
    }

    pub fn display(&self) -> String {
        std::iter::once(self.program.display().to_string())
            .chain(self.prefix_args.iter().cloned())
            .collect::<Vec<_>>()
            .join(" ")
    }
}

fn home() -> Option<PathBuf> {
    std::env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" }).map(PathBuf::from)
}

/// Candidate directories: absolute PATH entries, then known install locations.
pub fn search_dirs(path_var: Option<&std::ffi::OsStr>) -> Vec<PathBuf> {
    let mut dirs: Vec<PathBuf> = path_var
        .map(|p| {
            std::env::split_paths(p)
                .filter(|d| d.is_absolute())
                .collect()
        })
        .unwrap_or_default();
    if let Some(h) = home() {
        dirs.push(h.join(".local").join("bin"));
        dirs.push(h.join(".claude").join("local"));
    }
    if cfg!(windows) {
        if let Some(a) = std::env::var_os("APPDATA") {
            dirs.push(PathBuf::from(a).join("npm"));
        }
    } else {
        dirs.push("/usr/local/bin".into());
        dirs.push("/opt/homebrew/bin".into());
    }
    dirs
}

fn find_in(dirs: &[PathBuf], name: &str) -> Option<PathBuf> {
    dirs.iter().map(|d| d.join(name)).find(|p| p.is_file())
}

/// npm shim `<prefix>\claude.cmd` -> `node <prefix>\node_modules\@anthropic-ai\claude-code\cli.js`.
fn from_cmd_shim(shim: &Path, dirs: &[PathBuf]) -> Option<ClaudeBinary> {
    let cli = shim
        .parent()?
        .join("node_modules")
        .join("@anthropic-ai")
        .join("claude-code")
        .join("cli.js");
    let node = find_in(dirs, "node.exe")?;
    cli.is_file().then(|| ClaudeBinary {
        program: node,
        prefix_args: vec![cli.display().to_string()],
    })
}

pub fn resolve_in(dirs: &[PathBuf]) -> Option<ClaudeBinary> {
    if cfg!(windows) {
        if let Some(exe) = find_in(dirs, "claude.exe") {
            return Some(ClaudeBinary {
                program: exe,
                prefix_args: vec![],
            });
        }
        return find_in(dirs, "claude.cmd").and_then(|shim| from_cmd_shim(&shim, dirs));
    }
    find_in(dirs, "claude").map(|program| ClaudeBinary {
        program,
        prefix_args: vec![],
    })
}

/// Resolve from the confirmed setting if it still exists, else search.
pub fn resolve(confirmed: Option<&Path>) -> Option<ClaudeBinary> {
    let dirs = search_dirs(std::env::var_os("PATH").as_deref());
    if let Some(p) = confirmed.filter(|p| p.is_absolute() && p.is_file()) {
        if p.extension().is_some_and(|e| e.eq_ignore_ascii_case("cmd")) {
            return from_cmd_shim(p, &dirs);
        }
        return Some(ClaudeBinary {
            program: p.to_path_buf(),
            prefix_args: vec![],
        });
    }
    resolve_in(&dirs)
}
