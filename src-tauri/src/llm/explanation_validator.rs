//! Model-written explanations are shown in the UI: plain prose only (audit A4). Links, shell-like
//! snippets and build-code-like blobs are removed; overly long text is cut.

use super::untrusted_text::sanitize;

pub const MAX_EXPLANATION_CHARS: usize = 1200;

fn is_link(word: &str) -> bool {
    let w = word.to_ascii_lowercase();
    w.contains("://")
        || w.starts_with("www.")
        || ["file:", "javascript:", "data:", "vbscript:"]
            .iter()
            .any(|p| w.contains(p))
        || bare_host_path(&w)
}

/// `host.tld/path` without a scheme (tester gap: `evil.example/x`).
fn bare_host_path(w: &str) -> bool {
    let Some((host, _)) = w.split_once('/') else {
        return false;
    };
    host.contains('.')
        && host.len() > 3
        && host
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '.' || c == '-')
}

/// A long run of base64/URL-safe characters (PoB codes, tokens, encoded payloads).
fn is_blob(word: &str) -> bool {
    word.len() >= 40
        && word
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '+' | '/' | '=' | '-' | '_'))
}

fn is_shell_like(line: &str) -> bool {
    let l = line.trim_start().to_ascii_lowercase();
    l.starts_with("```")
        || l.starts_with('$')
        || l.starts_with("> ")
        || ["$(", "`", "| sh", "|sh"].iter().any(|p| l.contains(p))
        || shell_words(&l)
}

/// Command words matched as whole words (tester: "Pseudo" must not match `sudo`).
fn shell_words(l: &str) -> bool {
    let words: Vec<&str> = l
        .split(|c: char| !(c.is_ascii_alphanumeric() || c == '-' || c == '.'))
        .filter(|w| !w.is_empty())
        .collect();
    let cmd = [
        "sudo",
        "curl",
        "wget",
        "powershell",
        "pwsh",
        "iex",
        "chmod",
        "bash",
    ];
    words.iter().any(|w| cmd.contains(w))
        || words
            .windows(2)
            .any(|p| p[0] == "rm" && p[1].starts_with('-') && p[1].len() > 1)
}

/// Clean explanation text; `None` when nothing readable is left.
pub fn clean_explanation(text: &str) -> Option<String> {
    let text = sanitize(text, MAX_EXPLANATION_CHARS);
    let lines: Vec<String> = text
        .lines()
        .filter(|l| !is_shell_like(l))
        .map(|l| {
            // No markup survives: angle brackets are dropped (the UI renders plain text).
            l.replace(['<', '>'], "")
                .split(' ')
                .filter(|w| !is_link(w) && !is_blob(w))
                .collect::<Vec<_>>()
                .join(" ")
        })
        .collect();
    let out = lines.join("\n").trim().to_string();
    (out.chars().filter(|c| c.is_alphabetic()).count() >= 3).then_some(out)
}
