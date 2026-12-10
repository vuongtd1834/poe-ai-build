//! Persisted user settings v1 (audit A1): four fields, no secrets. Weights and worker count are
//! consts, never settings. `claude_path` is only set after a native-dialog confirm (phase 7).
use serde::{Deserialize, Serialize};

pub const LANGUAGES: [&str; 2] = ["en", "vi"];
/// Longest accepted league id / CLI path (hand-edited files are clamped, not trusted).
const MAX_TEXT_LEN: usize = 512;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Settings {
    /// "en" | "vi"
    pub language: String,
    /// Trade league id (empty = not chosen yet).
    pub league: String,
    /// Absolute path of the `claude` CLI, confirmed by the user; None = not configured.
    pub claude_path: Option<String>,
    /// Use Claude for shortlists/explanations; false = heuristic only.
    pub llm_enabled: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            language: "en".into(),
            league: String::new(),
            claude_path: None,
            llm_enabled: false,
        }
    }
}

fn clean_text(s: &str) -> String {
    s.chars()
        .filter(|c| !c.is_control())
        .take(MAX_TEXT_LEN)
        .collect::<String>()
        .trim()
        .to_string()
}

impl Settings {
    /// Normalise hand-edited or odd UI values: unknown language -> en, control chars dropped,
    /// relative or empty CLI paths -> None.
    pub fn sanitized(mut self) -> Self {
        if !LANGUAGES.contains(&self.language.as_str()) {
            self.language = "en".into();
        }
        self.league = clean_text(&self.league);
        self.claude_path = self
            .claude_path
            .map(|p| clean_text(&p))
            .filter(|p| !p.is_empty() && std::path::Path::new(p).is_absolute());
        self
    }

    /// Apply the UI-editable subset. `claude_path` is Rust-owned: it changes only through the
    /// native-dialog command (phase 7), so a stale UI copy can never set or clear it.
    pub fn merge_user_edits(&mut self, edits: &Settings) {
        self.language = edits.language.clone();
        self.league = edits.league.clone();
        self.llm_enabled = edits.llm_enabled;
    }
}

/// Result of loading settings; `recovered` tells the UI a corrupt file was reset.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LoadedSettings {
    pub settings: Settings,
    pub recovered: bool,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn four_fields_and_no_secrets() {
        let v = serde_json::to_value(Settings::default()).unwrap();
        let mut keys: Vec<_> = v.as_object().unwrap().keys().cloned().collect();
        keys.sort();
        assert_eq!(keys, vec!["claudePath", "language", "league", "llmEnabled"]);
    }

    #[test]
    fn sanitize_language_text_and_path() {
        let s = Settings {
            language: "fr".into(),
            league: " Dawn\u{7}\n".into(),
            claude_path: Some("claude".into()),
            llm_enabled: true,
        }
        .sanitized();
        assert_eq!(s.language, "en");
        assert_eq!(s.league, "Dawn");
        assert_eq!(s.claude_path, None, "relative path rejected");
        assert!(s.llm_enabled);
    }

    #[test]
    fn merge_keeps_rust_owned_claude_path() {
        let abs = if cfg!(windows) {
            "C:\\bin\\claude.exe"
        } else {
            "/usr/bin/claude"
        };
        let mut stored = Settings {
            claude_path: Some(abs.into()),
            ..Settings::default()
        };
        let edits = Settings {
            language: "vi".into(),
            league: "Dawn".into(),
            claude_path: None,
            llm_enabled: true,
        };
        stored.merge_user_edits(&edits);
        assert_eq!(
            (
                stored.language.as_str(),
                stored.league.as_str(),
                stored.llm_enabled
            ),
            ("vi", "Dawn", true)
        );
        assert_eq!(stored.claude_path.as_deref(), Some(abs));
    }

    #[test]
    fn partial_json_uses_defaults() {
        let s: Settings = serde_json::from_str(r#"{"league":"Dawn"}"#).unwrap();
        assert_eq!(
            (s.league.as_str(), s.language.as_str(), s.llm_enabled),
            ("Dawn", "en", false)
        );
    }
}
