//! Claude CLI discovery and preflight. The webview can never set an arbitrary executable path:
//! `llm_confirm_claude_path` only stores the path the resolver itself found (audit A8), after
//! the user confirmed it in the UI.

use std::path::Path;
use std::sync::Arc;

use tauri::State;

use crate::llm::claude_binary_resolver::resolve;
use crate::llm::claude_code_bridge::ClaudeCodeBridge;
use crate::llm::llm_backend_trait::{BackendStatus, LlmBackend};
use crate::settings::settings_store::SettingsStore;
use crate::AppError;

/// Path the resolver finds (PATH and known install dirs), for the UI to show and confirm.
#[tauri::command]
pub fn llm_find_claude() -> Option<String> {
    resolve(None).map(|b| b.confirm_path().display().to_string())
}

#[tauri::command]
pub fn llm_confirm_claude_path(
    settings: State<'_, Arc<SettingsStore>>,
    path: String,
) -> Result<(), AppError> {
    let found = resolve(None).map(|b| b.confirm_path().display().to_string());
    if found.as_deref() != Some(path.as_str()) {
        return Err(AppError::Llm {
            reason: "not_found".into(),
            message: "path does not match the discovered Claude CLI".into(),
        });
    }
    settings
        .update(|s| s.claude_path = Some(path))
        .map(|_| ())
        .map_err(|e| AppError::io("settings", e))
}

#[tauri::command]
pub async fn llm_preflight(
    settings: State<'_, Arc<SettingsStore>>,
) -> Result<BackendStatus, AppError> {
    let confirmed = settings.load().settings.claude_path;
    tokio::task::spawn_blocking(move || {
        match confirmed
            .as_deref()
            .and_then(|p| resolve(Some(Path::new(p))))
        {
            Some(bin) => ClaudeCodeBridge { bin }.preflight(),
            None => BackendStatus {
                installed: false,
                version: None,
                path: None,
                problem: Some("Claude CLI not confirmed".into()),
            },
        }
    })
    .await
    .map_err(|e| AppError::io("preflight task", e))
}
