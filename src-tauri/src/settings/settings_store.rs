//! Atomic JSON settings store with corrupt-file recovery (`.bak` + defaults).
//! One `SettingsStore` (Tauri managed state) owns every read-modify-write behind a mutex, so
//! UI saves and Rust-owned updates (Claude CLI path) can never lose each other's updates.
use super::settings_model::{LoadedSettings, Settings};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, MutexGuard};

pub const SETTINGS_FILE: &str = "settings.json";

pub fn settings_path(data_dir: &Path) -> PathBuf {
    data_dir.join(SETTINGS_FILE)
}

pub struct SettingsStore {
    dir: PathBuf,
    lock: Mutex<()>,
    /// Set when a corrupt file was backed up; taken once by the UI (`load_for_ui`).
    recovered: AtomicBool,
}

impl SettingsStore {
    pub fn new(dir: PathBuf) -> Self {
        Self {
            dir,
            lock: Mutex::new(()),
            recovered: AtomicBool::new(false),
        }
    }

    fn guard(&self) -> MutexGuard<'_, ()> {
        self.lock.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Missing file -> defaults. Corrupt file -> rename to `.bak`, defaults, `recovered=true`.
    pub fn load(&self) -> LoadedSettings {
        let _g = self.guard();
        self.load_unlocked()
    }

    /// Load for the UI: `recovered` is true exactly once after a corrupt-file recovery, even
    /// when the recovery already happened at startup (the file is gone by the time the UI asks).
    pub fn load_for_ui(&self) -> LoadedSettings {
        let mut loaded = self.load();
        loaded.recovered |= self.recovered.swap(false, Ordering::SeqCst);
        loaded
    }

    fn load_unlocked(&self) -> LoadedSettings {
        let path = settings_path(&self.dir);
        let Ok(raw) = std::fs::read_to_string(&path) else {
            return LoadedSettings {
                settings: Settings::default(),
                recovered: false,
            };
        };
        match serde_json::from_str::<Settings>(&raw) {
            Ok(settings) => LoadedSettings {
                settings: settings.sanitized(),
                recovered: false,
            },
            Err(_) => {
                let _ = std::fs::rename(&path, path.with_extension("json.bak"));
                self.recovered.store(true, Ordering::SeqCst);
                LoadedSettings {
                    settings: Settings::default(),
                    recovered: true,
                }
            }
        }
    }

    /// Atomic read-modify-write under the lock; returns the persisted (sanitized) settings.
    pub fn update(&self, f: impl FnOnce(&mut Settings)) -> std::io::Result<Settings> {
        let _g = self.guard();
        let mut settings = self.load_unlocked().settings;
        f(&mut settings);
        let settings = settings.sanitized();
        let json = serde_json::to_vec_pretty(&settings).map_err(std::io::Error::other)?;
        crate::fs_atomic::write_atomic(&settings_path(&self.dir), &json)?;
        Ok(settings)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn store(name: &str) -> (SettingsStore, PathBuf) {
        let d = std::env::temp_dir().join(format!("pobai-settings-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        (SettingsStore::new(d.clone()), d)
    }

    #[test]
    fn missing_file_gives_defaults() {
        let (s, _) = store("missing");
        let l = s.load();
        assert_eq!(l.settings, Settings::default());
        assert!(!l.recovered);
    }

    #[test]
    fn corrupt_file_backed_up() {
        let (s, d) = store("corrupt");
        std::fs::write(settings_path(&d), "{not json").unwrap();
        let l = s.load();
        assert!(l.recovered);
        assert_eq!(l.settings, Settings::default());
        assert!(d.join("settings.json.bak").exists());
        assert!(!settings_path(&d).exists());
    }

    #[test]
    fn recovered_flag_survives_startup_load_and_is_reported_once_to_ui() {
        let (s, d) = store("recovered-once");
        std::fs::write(settings_path(&d), "{not json").unwrap();
        assert!(s.load().recovered); // startup (lib.rs)
        assert!(!s.load().recovered); // file already moved aside
        assert!(s.load_for_ui().recovered); // UI still told, once
        assert!(!s.load_for_ui().recovered);
    }

    #[test]
    fn update_roundtrip_and_sanitize() {
        let (s, _) = store("roundtrip");
        let saved = s
            .update(|c| {
                c.league = "Dawn".into();
                c.language = "xx".into();
                c.llm_enabled = true;
            })
            .unwrap();
        assert_eq!(saved.language, "en");
        let l = s.load();
        assert_eq!(l.settings, saved);
        assert!(!l.recovered);
    }

    #[test]
    fn hand_edited_language_is_sanitized_on_load() {
        let (s, d) = store("lang");
        std::fs::write(
            settings_path(&d),
            r#"{"language": "klingon", "claudePath": "rel/claude"}"#,
        )
        .unwrap();
        let l = s.load().settings;
        assert_eq!((l.language.as_str(), l.claude_path), ("en", None));
    }

    #[test]
    fn concurrent_updates_do_not_lose_fields() {
        let (s, _) = store("concurrent");
        let s = std::sync::Arc::new(s);
        let a = {
            let s = s.clone();
            std::thread::spawn(move || {
                for _ in 0..30 {
                    s.update(|c| c.league = "Dawn".into()).unwrap();
                }
            })
        };
        let b = {
            let s = s.clone();
            std::thread::spawn(move || {
                for _ in 0..30 {
                    s.update(|c| c.llm_enabled = true).unwrap();
                }
            })
        };
        a.join().unwrap();
        b.join().unwrap();
        let l = s.load().settings;
        assert_eq!(l.league, "Dawn");
        assert!(l.llm_enabled);
    }
}
