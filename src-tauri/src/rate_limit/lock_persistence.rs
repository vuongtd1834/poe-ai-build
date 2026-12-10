//! Persist penalty locks (`key -> unlock epoch ms`) so a restart cannot bypass a ban.
//! Contains only policy keys + timestamps. Atomic write: tmp file + rename.
use std::collections::HashMap;
use std::path::Path;

pub const LOCK_FILE_NAME: &str = "rate-limit-locks.json";

/// Missing/corrupt file -> empty map. Expired entries are dropped.
pub fn load_locks(path: &Path, now_ms: u64) -> HashMap<String, u64> {
    let Ok(text) = std::fs::read_to_string(path) else {
        return HashMap::new();
    };
    let mut map: HashMap<String, u64> = serde_json::from_str(&text).unwrap_or_default();
    map.retain(|_, until| *until > now_ms);
    map
}

pub fn save_locks(path: &Path, locks: &HashMap<String, u64>) -> std::io::Result<()> {
    crate::fs_atomic::write_json_atomic(path, locks)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roundtrip_drops_expired() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("sub").join(LOCK_FILE_NAME);
        let mut m = HashMap::new();
        m.insert("search".to_string(), 5_000);
        m.insert("fetch".to_string(), 500);
        save_locks(&p, &m).unwrap();
        let loaded = load_locks(&p, 1_000);
        assert_eq!(loaded.len(), 1);
        assert_eq!(loaded["search"], 5_000);
    }

    #[test]
    fn missing_or_corrupt_is_empty() {
        let dir = tempfile::tempdir().unwrap();
        assert!(load_locks(&dir.path().join("none.json"), 0).is_empty());
        let p = dir.path().join("bad.json");
        std::fs::write(&p, "{not json").unwrap();
        assert!(load_locks(&p, 0).is_empty());
    }
}
