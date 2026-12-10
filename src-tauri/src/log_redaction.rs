//! Secret redaction for every log line (audit A3): `Authorization` headers, bearer tokens,
//! token-like env assignments and Anthropic key prefixes are masked before hitting disk.
//! Callers must still never log spawn env/args; this is the safety net.

/// Env/header names whose value is always masked (case-insensitive match on the name).
const SECRET_NAMES: [&str; 8] = [
    "authorization",
    "api-key",
    "apikey",
    "claude_code_oauth_token",
    "anthropic_api_key",
    "api_key",
    "token",
    "secret",
];
const MASK: &str = "[REDACTED]";

/// Mask secrets in one log line.
pub fn redact(line: &str) -> String {
    let mut out = String::with_capacity(line.len());
    let mut rest = line;
    while let Some(Secret { value_start, quote }) = next_secret(rest) {
        out.push_str(&rest[..value_start]);
        out.push_str(MASK);
        let tail = &rest[value_start..];
        // Quoted values end at the closing quote (spaces included); bare ones at a separator.
        let end = match quote {
            Some(q) => tail.find(q),
            None => tail
                .find(|c: char| c.is_whitespace() || c == '"' || c == '\'' || c == ',' || c == ';'),
        }
        .unwrap_or(tail.len());
        rest = &tail[end..];
    }
    out.push_str(rest);
    out
}

struct Secret {
    value_start: usize,
    /// Closing quote of a quoted value.
    quote: Option<char>,
}

/// Auth schemes kept in clear before the masked credential (`Authorization: Basic [REDACTED]`).
const AUTH_SCHEMES: [&str; 4] = ["bearer ", "basic ", "digest ", "token "];

/// Next secret in `s`. Handles `NAME=value`, `NAME: value`, JSON `"NAME": "value"`,
/// `Bearer value` and bare `sk-ant-...` keys. ASCII-only lowercasing keeps byte offsets valid.
fn next_secret(s: &str) -> Option<Secret> {
    let lower = s.to_ascii_lowercase();
    // (match start, value start, quote)
    let mut best: Option<(usize, usize, Option<char>)> = None;
    let mut consider = |cand: Option<(usize, usize, Option<char>)>| {
        if let Some(c) = cand {
            if best.is_none_or(|b| c.0 < b.0) {
                best = Some(c);
            }
        }
    };
    for name in SECRET_NAMES {
        let mut from = 0;
        while let Some(i) = lower[from..].find(name) {
            let at = from + i;
            // JSON keys: `"NAME": value` -> step over the closing quote of the key.
            let quote = usize::from(s[at + name.len()..].starts_with('"'));
            let after = &s[at + name.len() + quote..];
            let sep = after.len() - after.trim_start_matches([' ', ':', '=']).len();
            if sep > 0 && after[..sep].contains([':', '=']) {
                let mut v = at + name.len() + quote + sep;
                let q = s[v..].chars().next().filter(|c| *c == '"' || *c == '\'');
                if q.is_some() {
                    v += 1; // quoted value: keep the quotes, mask the inside
                }
                // `Authorization: Bearer xyz` -> mask the credential, keep the scheme word.
                let rest_lower = &lower[v..];
                if let Some(scheme) = AUTH_SCHEMES.iter().find(|p| rest_lower.starts_with(**p)) {
                    v += scheme.len();
                }
                consider(Some((at, v, q)));
                break;
            }
            from = at + name.len();
        }
    }
    consider(
        lower
            .find("bearer ")
            .map(|i| (i, i + "bearer ".len(), None)),
    );
    consider(lower.find("sk-ant-").map(|i| (i, i, None)));
    best.map(|(_, value_start, quote)| Secret { value_start, quote })
}

#[cfg(test)]
mod tests {
    use super::redact;

    #[test]
    fn masks_headers_env_and_keys() {
        assert_eq!(
            redact("Authorization: Bearer abc.def"),
            "Authorization: Bearer [REDACTED]"
        );
        assert_eq!(
            redact("env SESSION_TOKEN=xyz123 rest"),
            "env SESSION_TOKEN=[REDACTED] rest"
        );
        assert_eq!(
            redact(r#"{"ANTHROPIC_API_KEY": "q1"}"#),
            r#"{"ANTHROPIC_API_KEY": "[REDACTED]"}"#
        );
        assert_eq!(redact("key sk-ant-api03-zzz done"), "key [REDACTED] done");
        assert_eq!(
            redact("a token=1 and secret: 2"),
            "a token=[REDACTED] and secret: [REDACTED]"
        );
    }

    #[test]
    fn masks_quoted_values_with_spaces_other_schemes_and_api_key_headers() {
        assert_eq!(
            redact(r#"{"token": "abc def", "n": 1}"#),
            r#"{"token": "[REDACTED]", "n": 1}"#
        );
        assert_eq!(
            redact("Authorization: Basic eHl6"),
            "Authorization: Basic [REDACTED]"
        );
        assert_eq!(redact("x-api-key: k123 next"), "x-api-key: [REDACTED] next");
        assert_eq!(
            redact("Tiếng Việt token=ü1 ok"),
            "Tiếng Việt token=[REDACTED] ok"
        );
    }

    #[test]
    fn leaves_ordinary_lines_alone() {
        for line in [
            "worker 3 ready in 1100 ms",
            "tokens used 42",
            "league Dawn of the Hunt",
        ] {
            assert_eq!(redact(line), line);
        }
    }
}
