//! PoB engine commands: `pob_status` and `pob_install` (pinned engine or a league baseline).
//! Progress is emitted as `pob-install-progress` events.
use crate::pob_source::pob_codeload_installer::InstallProgress;
use crate::pob_source::pob_install_service::install_pin;
use crate::pob_source::pob_pinned_refs::{baseline_for, CODELOAD_BASE_URL, PINNED_POB};
use crate::pob_source::pob_version_store::{PobStatus, PobVersionStore};
use crate::pob_source::pob_zip_safe_extract::ExtractLimits;
use crate::AppError;
use serde::Deserialize;
use std::sync::Arc;
use tauri::{AppHandle, Emitter, State};

pub const INSTALL_PROGRESS_EVENT: &str = "pob-install-progress";

#[derive(Debug, Clone, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum InstallKind {
    Current,
    Baseline { league: String },
}

/// Hashes the manifest of each candidate engine: run off the main thread.
#[tauri::command]
pub async fn pob_status(store: State<'_, Arc<PobVersionStore>>) -> Result<PobStatus, AppError> {
    let store = Arc::clone(&store);
    tokio::task::spawn_blocking(move || store.status())
        .await
        .map_err(|e| AppError::pob(format!("status task: {e}")))
}

#[tauri::command]
pub async fn pob_install(
    app: AppHandle,
    store: State<'_, Arc<PobVersionStore>>,
    kind: InstallKind,
) -> Result<PobStatus, AppError> {
    let (pin, key) = match &kind {
        InstallKind::Current => (PINNED_POB, None),
        InstallKind::Baseline { league } => {
            let pin = baseline_for(league)
                .ok_or_else(|| AppError::pob(format!("no baseline pinned for '{league}'")))?;
            (
                pin,
                Some(
                    if crate::pob_source::pob_pinned_refs::BASELINES
                        .iter()
                        .any(|(l, _)| l == league)
                    {
                        league.as_str()
                    } else {
                        "*"
                    },
                ),
            )
        }
    };
    let http = crate::http_client::build_download_client()?;
    let emitter = app.clone();
    let progress = Arc::new(move |p: InstallProgress| {
        let _ = emitter.emit(INSTALL_PROGRESS_EVENT, p);
    });
    install_pin(
        &store,
        &http,
        CODELOAD_BASE_URL,
        pin,
        key,
        ExtractLimits::default(),
        progress,
    )
    .await?;
    let store = Arc::clone(&store);
    tokio::task::spawn_blocking(move || store.status())
        .await
        .map_err(|e| AppError::pob(format!("status task: {e}")))
}
