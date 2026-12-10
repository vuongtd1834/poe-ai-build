//! Single resolver for the app data dir (`%APPDATA%/pob-ai` on Windows).
//! Used by limiter locks, caches, settings, logs. Pure `join_data_dir` is unit-testable.
use std::path::{Path, PathBuf};
use tauri::{AppHandle, Manager};

pub const APP_DIR_NAME: &str = "pob-ai";

/// Append the app dir name to a platform base dir (e.g. %APPDATA%), unless already present.
pub fn join_data_dir(base: &Path) -> PathBuf {
    if base.file_name().is_some_and(|n| n == APP_DIR_NAME) {
        base.to_path_buf()
    } else {
        base.join(APP_DIR_NAME)
    }
}

/// Resolve and create the app data dir. Windows: %APPDATA%/pob-ai; Linux dev: XDG data dir.
pub fn app_data_dir(app: &AppHandle) -> Result<PathBuf, crate::AppError> {
    let base = app.path().data_dir().map_err(|e| crate::AppError::Io {
        message: format!("data dir: {e}"),
    })?;
    let dir = join_data_dir(&base);
    std::fs::create_dir_all(&dir).map_err(|e| crate::AppError::Io {
        message: format!("create {}: {e}", dir.display()),
    })?;
    Ok(dir)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn appends_dir_name() {
        assert_eq!(
            join_data_dir(Path::new("/a/b")),
            PathBuf::from("/a/b/pob-ai")
        );
    }

    #[test]
    fn idempotent() {
        let p = Path::new("/a/pob-ai");
        assert_eq!(join_data_dir(p), p);
    }
}
