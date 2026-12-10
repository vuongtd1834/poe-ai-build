//! Settings commands. `get_settings` reports a corrupt-file recovery once; `save_settings` merges
//! UI edits onto the stored file (Rust-owned `claudePath` kept) and returns what was persisted.
use crate::settings::{settings_model::*, settings_store::SettingsStore};
use crate::AppError;
use std::sync::Arc;
use tauri::State;

#[tauri::command]
pub fn get_settings(store: State<'_, Arc<SettingsStore>>) -> LoadedSettings {
    store.load_for_ui()
}

#[tauri::command]
pub fn save_settings(
    store: State<'_, Arc<SettingsStore>>,
    settings: Settings,
) -> Result<Settings, AppError> {
    store
        .update(|s| s.merge_user_edits(&settings))
        .map_err(|e| AppError::io("save settings", e))
}
