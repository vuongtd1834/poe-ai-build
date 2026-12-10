//! End-to-end install of one pinned ref: Busy guard -> download -> verified extract (blocking
//! pool) -> record + prune. Shared by the Tauri command and tests (base URL injectable).
use super::pob_codeload_installer::{
    codeload_url, download_zip, install_from_zip, verify_installed, InstallProgress,
};
use super::pob_pinned_refs::PinnedRef;
use super::pob_version_store::PobVersionStore;
use super::pob_version_store_cleanup::download_file_name;
use super::pob_zip_safe_extract::ExtractLimits;
use crate::AppError;
use std::path::PathBuf;
use std::sync::Arc;

pub type ProgressFn = Arc<dyn Fn(InstallProgress) + Send + Sync>;

/// Install `pin` (`baseline_key` None = the app's engine). Returns the installed root.
pub async fn install_pin(
    store: &PobVersionStore,
    http: &reqwest::Client,
    base_url: &str,
    pin: PinnedRef,
    baseline_key: Option<&str>,
    limits: ExtractLimits,
    on_progress: ProgressFn,
) -> Result<PathBuf, AppError> {
    let _slot = store.begin_install()?;
    let dir = store.versions_dir().to_path_buf();
    // Already installed and intact: just record it (no "repair" re-download; review H1).
    if verify_installed(&dir.join(pin.short()), &pin) {
        store.record_install(&pin, baseline_key)?;
        return Ok(dir.join(pin.short()));
    }
    std::fs::create_dir_all(&dir).map_err(|e| AppError::io("pob dir", e))?;
    let zip_path = dir.join(download_file_name(pin.short()));
    let progress = on_progress.clone();
    let downloaded = download_zip(http, &codeload_url(base_url, &pin), &zip_path, move |p| {
        progress(p)
    })
    .await;
    let installed = match downloaded {
        Ok(_) => {
            let zip = zip_path.clone();
            tokio::task::spawn_blocking(move || {
                install_from_zip(&zip, &pin, &dir, limits, |p| on_progress(p))
            })
            .await
            .unwrap_or_else(|e| Err(AppError::pob(format!("install task: {e}"))))
        }
        Err(e) => Err(e),
    };
    // Always delete the temp zip, success or not.
    let _ = std::fs::remove_file(&zip_path);
    let root = installed?;
    store.record_install(&pin, baseline_key)?;
    log::info!("pob {} ({}) installed", pin.version, pin.short());
    Ok(root)
}
