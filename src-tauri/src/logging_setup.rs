//! File logging with size-based rotation (5MB x 3 files) under `<install dir>/logs`
//! (next to the exe), falling back to `<data>/logs` when the install dir is read-only
//! (e.g. a per-machine install under Program Files).
//! Item text is never logged; rejected trade queries are logged only at debug level.
use log::{LevelFilter, Log, Metadata, Record};
use std::fs::{self, File, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

const MAX_BYTES: u64 = 5 * 1024 * 1024;
const KEEP: usize = 3;

struct RotatingLogger {
    path: PathBuf,
    file: Mutex<File>,
}

fn rotate(path: &Path) {
    for i in (1..KEEP).rev() {
        let from = path.with_extension(format!("log.{i}"));
        let to = path.with_extension(format!("log.{}", i + 1));
        let _ = fs::rename(from, to);
    }
    let _ = fs::rename(path, path.with_extension("log.1"));
}

impl Log for RotatingLogger {
    fn enabled(&self, _: &Metadata) -> bool {
        true
    }
    fn log(&self, r: &Record) {
        let Ok(mut f) = self.file.lock() else { return };
        if f.metadata().map(|m| m.len()).unwrap_or(0) >= MAX_BYTES {
            rotate(&self.path);
            if let Ok(nf) = OpenOptions::new()
                .create(true)
                .append(true)
                .open(&self.path)
            {
                *f = nf;
            }
        }
        let ts = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0);
        let line = crate::log_redaction::redact(&r.args().to_string());
        let _ = writeln!(f, "{ts} {} {}: {line}", r.level(), r.target());
    }
    fn flush(&self) {
        if let Ok(mut f) = self.file.lock() {
            let _ = f.flush();
        }
    }
}

/// Change verbosity at runtime (Settings "debug" toggle).
pub fn apply_debug(debug: bool) {
    log::set_max_level(if debug {
        LevelFilter::Debug
    } else {
        LevelFilter::Info
    });
}

/// `<exe dir>/logs` first, then `<data>/logs`.
fn candidate_log_dirs(data_dir: &Path) -> Vec<PathBuf> {
    let exe_dir = std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(Path::to_path_buf));
    exe_dir
        .into_iter()
        .chain(std::iter::once(data_dir.to_path_buf()))
        .map(|d| d.join("logs"))
        .collect()
}

/// Open `<dir>/app.log` in the first writable dir.
fn open_log_file(dirs: &[PathBuf]) -> Option<(PathBuf, File)> {
    dirs.iter().find_map(|dir| {
        fs::create_dir_all(dir).ok()?;
        let path = dir.join("app.log");
        let file = OpenOptions::new()
            .create(true)
            .append(true)
            .open(&path)
            .ok()?;
        Some((path, file))
    })
}

/// Install the global logger. Errors are ignored (logging must never block startup).
pub fn init(data_dir: &Path, debug: bool) {
    let Some((path, file)) = open_log_file(&candidate_log_dirs(data_dir)) else {
        return;
    };
    let shown = path.display().to_string();
    let logger = RotatingLogger {
        path,
        file: Mutex::new(file),
    };
    if log::set_boxed_logger(Box::new(logger)).is_ok() {
        apply_debug(debug);
        log::info!(
            "pob-ai v{} started, log file: {shown}",
            env!("CARGO_PKG_VERSION")
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rotate_moves_current_to_dot_1() {
        let d = std::env::temp_dir().join(format!("pobai-log-{}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(&d).unwrap();
        let p = d.join("app.log");
        fs::write(&p, "x").unwrap();
        rotate(&p);
        assert!(!p.exists());
        assert!(d.join("app.log.1").exists());
    }

    #[test]
    fn install_dir_first_then_data_dir() {
        let dirs = candidate_log_dirs(Path::new("/data/app"));
        assert_eq!(dirs.last().unwrap(), &PathBuf::from("/data/app/logs"));
        let exe_dir = std::env::current_exe()
            .unwrap()
            .parent()
            .unwrap()
            .join("logs");
        assert_eq!(dirs[0], exe_dir);
    }

    #[test]
    fn falls_back_when_first_dir_unusable() {
        let d = std::env::temp_dir().join(format!("pobai-logdir-{}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(&d).unwrap();
        // A regular file where the first dir should be: create_dir_all fails there.
        let blocker = d.join("blocked");
        fs::write(&blocker, "x").unwrap();
        let good = d.join("good");
        let (path, _) = open_log_file(&[blocker.join("logs"), good.clone()]).unwrap();
        assert_eq!(path, good.join("app.log"));
        let _ = fs::remove_dir_all(&d);
    }
}
