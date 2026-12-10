//! Pinned PoB install (audit A3): download the codeload zip of one pinned commit (streamed to a
//! temp file), check the manifest's SHA-256 against the compiled-in pin, then extract only
//! manifest-listed engine files (no images: the worker renders nothing) with per-file sha1
//! checks into a staging dir that is made read-only and renamed into place.
pub use super::pob_codeload_download::download_zip;
use super::pob_install_fs_helpers::{remove_dir_all_force, set_read_only_recursive};
use super::pob_manifest_parser::{parse_manifest, ManifestFile};
use super::pob_pinned_refs::{PinnedRef, ZIP_ROOT_PREFIX};
use super::pob_zip_safe_extract::{extract_verified, hex, ExtractLimits};
use crate::AppError;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::io::Read;
use std::path::{Path, PathBuf};

/// Written last into every verified install; its presence + content marks a complete dir.
pub const INSTALL_MARKER: &str = "pob-install.json";
const MAX_MANIFEST_BYTES: u64 = 4 << 20;
/// Asset types PoB only draws; never loaded headless.
const SKIPPED_EXTENSIONS: [&str; 5] = [".png", ".jpg", ".dds", ".dds.zst", ".webp"];

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct InstallMarker {
    pub commit: String,
    pub version: String,
    pub manifest_sha256: String,
    pub files: usize,
}

/// Progress for the `pob-install-progress` event.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(tag = "stage", rename_all = "snake_case")]
pub enum InstallProgress {
    Downloading { bytes: u64, total: Option<u64> },
    Verifying,
    Extracting { done: usize, total: usize },
    Done { commit: String, version: String },
}

pub fn codeload_url(base: &str, pin: &PinnedRef) -> String {
    format!("{base}{}", pin.commit)
}

fn zip_root(pin: &PinnedRef) -> String {
    format!("{ZIP_ROOT_PREFIX}{}", pin.commit)
}

/// Raw manifest bytes from the zip (size-capped).
fn read_manifest(zip_path: &Path, root: &str) -> Result<Vec<u8>, String> {
    let file = std::fs::File::open(zip_path).map_err(|e| format!("open zip: {e}"))?;
    let mut zip = zip::ZipArchive::new(std::io::BufReader::new(file))
        .map_err(|e| format!("read zip: {e}"))?;
    let entry = zip
        .by_name(&format!("{root}/manifest.xml"))
        .map_err(|_| "zip has no manifest.xml".to_string())?;
    let mut buf = Vec::new();
    entry
        .take(MAX_MANIFEST_BYTES + 1)
        .read_to_end(&mut buf)
        .map_err(|e| format!("read manifest: {e}"))?;
    if buf.len() as u64 > MAX_MANIFEST_BYTES {
        return Err("manifest.xml too large".into());
    }
    Ok(buf)
}

fn wanted_files(files: &[ManifestFile]) -> HashMap<String, String> {
    files
        .iter()
        .filter_map(|f| f.install_path().map(|p| (p, f.sha1.clone())))
        .filter(|(p, _)| {
            !SKIPPED_EXTENSIONS
                .iter()
                .any(|ext| p.to_ascii_lowercase().ends_with(ext))
        })
        .collect()
}

/// Verify + extract `zip_path` for `pin` into `<versions_dir>/<short>`; returns that dir.
/// Nothing is activated on failure: the staging dir is removed and no final dir appears.
pub fn install_from_zip(
    zip_path: &Path,
    pin: &PinnedRef,
    versions_dir: &Path,
    limits: ExtractLimits,
    mut on_progress: impl FnMut(InstallProgress),
) -> Result<PathBuf, AppError> {
    on_progress(InstallProgress::Verifying);
    let root = zip_root(pin);
    let manifest_bytes = read_manifest(zip_path, &root).map_err(AppError::pob)?;
    let sha256 = hex(&Sha256::digest(&manifest_bytes));
    if sha256 != pin.manifest_sha256 {
        return Err(AppError::pob(format!(
            "manifest SHA-256 {sha256} does not match pin {}",
            pin.manifest_sha256
        )));
    }
    let manifest = parse_manifest(
        std::str::from_utf8(&manifest_bytes).map_err(|_| AppError::pob("manifest is not UTF-8"))?,
    )
    .map_err(AppError::pob)?;
    if manifest.version != pin.version {
        return Err(AppError::pob(format!(
            "manifest version {} != pinned {}",
            manifest.version, pin.version
        )));
    }
    let wanted = wanted_files(&manifest.files);
    if !wanted.keys().any(|p| p == "src/Launch.lua") {
        return Err(AppError::pob("manifest lists no src/Launch.lua"));
    }

    let final_dir = versions_dir.join(pin.short());
    let staging = versions_dir.join(super::pob_version_store_cleanup::staging_dir_name(
        pin.short(),
    ));
    let _ = remove_dir_all_force(&staging);
    std::fs::create_dir_all(&staging).map_err(|e| AppError::io("pob staging dir", e))?;
    let result = (|| -> Result<(), AppError> {
        // ~1.5k files: report every 50th and the last one only.
        extract_verified(zip_path, &root, &wanted, &staging, limits, |done, total| {
            if done % 50 == 0 || done == total {
                on_progress(InstallProgress::Extracting { done, total })
            }
        })
        .map_err(AppError::pob)?;
        std::fs::write(staging.join("manifest.xml"), &manifest_bytes)
            .map_err(|e| AppError::io("write manifest", e))?;
        let marker = InstallMarker {
            commit: pin.commit.into(),
            version: pin.version.into(),
            manifest_sha256: sha256.clone(),
            files: wanted.len(),
        };
        crate::fs_atomic::write_json_atomic(&staging.join(INSTALL_MARKER), &marker)
            .map_err(|e| AppError::io("write install marker", e))?;
        set_read_only_recursive(&staging).map_err(|e| AppError::io("set read-only", e))?;
        if final_dir.exists() {
            remove_dir_all_force(&final_dir).map_err(|e| AppError::io("replace old install", e))?;
        }
        std::fs::rename(&staging, &final_dir).map_err(|e| AppError::io("activate install", e))
    })();
    if let Err(e) = result {
        let _ = remove_dir_all_force(&staging);
        return Err(e);
    }
    on_progress(InstallProgress::Done {
        commit: pin.commit.into(),
        version: pin.version.into(),
    });
    Ok(final_dir)
}

/// Quick integrity check of an installed dir: marker matches the pin and the manifest bytes still
/// hash to the pin (full per-file re-hash is left to reinstall).
pub fn verify_installed(dir: &Path, pin: &PinnedRef) -> bool {
    let marker: Option<InstallMarker> = std::fs::read_to_string(dir.join(INSTALL_MARKER))
        .ok()
        .and_then(|t| serde_json::from_str(&t).ok());
    let manifest_ok = std::fs::read(dir.join("manifest.xml"))
        .map(|b| hex(&Sha256::digest(&b)) == pin.manifest_sha256)
        .unwrap_or(false);
    manifest_ok
        && marker.is_some_and(|m| m.commit == pin.commit && m.version == pin.version)
        && dir.join("src/Launch.lua").is_file()
}
