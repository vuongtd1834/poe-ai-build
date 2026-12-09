//! Per-worker PoB user directory (Settings.xml etc.), private, never reused, deleted on exit.

/// Fresh, unpredictable, owner-only temp dir. `create_dir` (not `_all`) fails if the
/// path already exists, so a pre-planted directory or symlink is never reused.
pub fn create_worker_scratch_dir() -> std::io::Result<std::path::PathBuf> {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let dir = std::env::temp_dir().join(format!("pob-worker-{}-{nanos:x}", std::process::id()));
    std::fs::create_dir(&dir)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o700))?;
    }
    Ok(dir)
}
