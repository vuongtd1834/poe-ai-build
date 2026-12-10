//! Streamed, size-capped download of a codeload zip to a temp file. The client comes from
//! `http_client::build_download_client` (connect + read timeouts, no whole-request cap, no
//! redirects), so slow links finish while stalled ones fail.
use super::pob_codeload_installer::InstallProgress;
use crate::AppError;
use futures_util::StreamExt;
use std::io::Write;
use std::path::Path;

const MAX_ZIP_BYTES: u64 = 2 << 30;

/// Stream `url` into `dest` (size-capped). Honest UA comes from the shared client.
/// A partial `dest` is left for the caller to delete.
pub async fn download_zip(
    http: &reqwest::Client,
    url: &str,
    dest: &Path,
    mut on_progress: impl FnMut(InstallProgress),
) -> Result<u64, AppError> {
    crate::http_client::log_outbound_request("pob-codeload");
    let resp = http.get(url).send().await.map_err(|e| AppError::Network {
        message: format!("pob download: {e}"),
    })?;
    let status = resp.status().as_u16();
    if !(200..300).contains(&status) {
        return Err(AppError::Upstream {
            status,
            message: "pob download failed".into(),
        });
    }
    let total = resp.content_length();
    let mut file = std::fs::File::create(dest).map_err(|e| AppError::io("pob download temp", e))?;
    let mut bytes = 0u64;
    let mut stream = resp.bytes_stream();
    while let Some(chunk) = stream.next().await {
        let chunk = chunk.map_err(|e| AppError::Network {
            message: format!("pob download: {e}"),
        })?;
        bytes += chunk.len() as u64;
        if bytes > MAX_ZIP_BYTES {
            return Err(AppError::pob(format!(
                "pob zip larger than {MAX_ZIP_BYTES} bytes"
            )));
        }
        file.write_all(&chunk)
            .map_err(|e| AppError::io("pob download write", e))?;
        // One event per MiB: the zip is ~400 MB and arrives in small chunks.
        if bytes >> 20 != (bytes - chunk.len() as u64) >> 20 {
            on_progress(InstallProgress::Downloading { bytes, total });
        }
    }
    file.flush()
        .map_err(|e| AppError::io("pob download flush", e))?;
    Ok(bytes)
}
