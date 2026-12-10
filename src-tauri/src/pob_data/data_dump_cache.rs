//! Single-flight data-dump cache (audit A14): the dump (tree + gems + support matrix) takes
//! seconds, so concurrent jobs for the same key wait for one load instead of each starting
//! their own, and results persist on disk per key (`<dir>/<key>.json`). Keys must identify
//! the PoB version and class (the dump applies the current class). Errors are never cached.
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use super::data_dump_types::DataDump;

/// Bump when `data_dump.lua` output changes shape or meaning: old disk entries are ignored.
pub const DUMP_FORMAT: u32 = 2;

type Slot = Arc<Mutex<Option<Arc<DataDump>>>>;

pub struct DataDumpCache {
    dir: Option<PathBuf>,
    slots: Mutex<HashMap<String, Slot>>,
}

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

/// File-safe key: format version + caller key with anything but `[A-Za-z0-9._-]` replaced.
pub fn file_key(key: &str) -> String {
    let safe: String = key
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-') {
                c
            } else {
                '_'
            }
        })
        .collect();
    // FNV-1a of the raw key: "a/b" and "a_b" sanitise alike but must not share a file (L11).
    let hash = key.bytes().fold(0xcbf2_9ce4_8422_2325u64, |h, b| {
        (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3)
    });
    format!("v{DUMP_FORMAT}-{safe}-{:08x}", hash as u32)
}

impl DataDumpCache {
    /// `dir = None`: memory only.
    pub fn new(dir: Option<PathBuf>) -> Self {
        Self {
            dir,
            slots: Mutex::new(HashMap::new()),
        }
    }

    fn path(&self, key: &str) -> Option<PathBuf> {
        self.dir
            .as_ref()
            .map(|d| d.join(format!("{}.json", file_key(key))))
    }

    /// Cached dump for `key`, else the disk copy, else `load()` (once, even when called
    /// concurrently: other callers for the same key block until it finishes).
    pub fn get_or_load<E>(
        &self,
        key: &str,
        load: impl FnOnce() -> Result<DataDump, E>,
    ) -> Result<Arc<DataDump>, E> {
        let slot = Arc::clone(lock(&self.slots).entry(key.to_string()).or_default());
        let mut guard = lock(&slot);
        if let Some(d) = guard.as_ref() {
            return Ok(Arc::clone(d));
        }
        let from_disk = self
            .path(key)
            .and_then(|p| std::fs::read(p).ok())
            .and_then(|b| serde_json::from_slice::<DataDump>(&b).ok());
        let dump = match from_disk {
            Some(d) => Arc::new(d),
            None => {
                let d = Arc::new(load()?);
                if let Some(p) = self.path(key) {
                    if let Err(e) = crate::fs_atomic::write_json_atomic(&p, d.as_ref()) {
                        log::warn!("data dump cache write {}: {e}", p.display());
                    }
                }
                d
            }
        };
        *guard = Some(Arc::clone(&dump));
        Ok(dump)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pob_data::data_dump_types::TreeDump;
    use std::sync::atomic::{AtomicUsize, Ordering};

    fn tiny() -> DataDump {
        DataDump {
            tree: TreeDump {
                tree_version: "0_1".into(),
                nodes: vec![],
                classes: vec![],
            },
            gems: vec![],
            uniques: vec![],
        }
    }

    #[test]
    fn concurrent_callers_share_one_load_and_disk_copy_survives_restart() {
        let d = tempfile::tempdir().unwrap();
        let cache = Arc::new(DataDumpCache::new(Some(d.path().to_path_buf())));
        let loads = Arc::new(AtomicUsize::new(0));
        let handles: Vec<_> = (0..8)
            .map(|_| {
                let (cache, loads) = (Arc::clone(&cache), Arc::clone(&loads));
                std::thread::spawn(move || {
                    cache
                        .get_or_load("0.24.0/Sorceress", || {
                            loads.fetch_add(1, Ordering::SeqCst);
                            std::thread::sleep(std::time::Duration::from_millis(100));
                            Ok::<_, String>(tiny())
                        })
                        .unwrap()
                })
            })
            .collect();
        for h in handles {
            assert_eq!(h.join().unwrap().tree.tree_version, "0_1");
        }
        assert_eq!(loads.load(Ordering::SeqCst), 1, "single flight");
        let restarted = DataDumpCache::new(Some(d.path().to_path_buf()));
        let again = restarted
            .get_or_load("0.24.0/Sorceress", || Err::<DataDump, _>("must not load"))
            .unwrap();
        assert_eq!(again.tree.tree_version, "0_1");
        assert!(std::fs::read_dir(d.path()).unwrap().flatten().any(|e| e
            .file_name()
            .to_string_lossy()
            .starts_with(&format!("v{DUMP_FORMAT}-0.24.0_Sorceress-"))));
        assert_ne!(file_key("a/b"), file_key("a_b"));
    }

    #[test]
    fn errors_are_not_cached() {
        let cache = DataDumpCache::new(None);
        assert!(cache
            .get_or_load("k", || Err::<DataDump, _>("boom"))
            .is_err());
        assert!(cache.get_or_load("k", || Ok::<_, String>(tiny())).is_ok());
    }
}
