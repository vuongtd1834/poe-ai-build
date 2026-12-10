//! On-disk cache of one (league, overview): `<root>/<league-slug>/<overview>.json`. Public data only.
use super::price_entry::PriceEntry;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CachedOverview {
    pub fetched_at_ms: u64,
    pub entries: Vec<PriceEntry>,
}

impl CachedOverview {
    /// Fresh while age < ttl. Clock skew backwards counts as fresh-age 0.
    pub fn is_fresh(&self, now_ms: u64, ttl_ms: u64) -> bool {
        now_ms.saturating_sub(self.fetched_at_ms) < ttl_ms
    }
}

fn slug(s: &str) -> String {
    s.chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() {
                c.to_ascii_lowercase()
            } else {
                '-'
            }
        })
        .collect()
}

pub fn cache_path(root: &Path, league: &str, overview: &str) -> PathBuf {
    root.join(slug(league))
        .join(format!("{}.json", slug(overview)))
}

/// Unreadable/corrupt cache behaves as a miss.
pub fn load(root: &Path, league: &str, overview: &str) -> Option<CachedOverview> {
    let raw = std::fs::read_to_string(cache_path(root, league, overview)).ok()?;
    serde_json::from_str(&raw).ok()
}

/// Atomic write (tmp + rename).
pub fn save(root: &Path, league: &str, overview: &str, c: &CachedOverview) -> std::io::Result<()> {
    crate::fs_atomic::write_json_atomic(&cache_path(root, league, overview), c)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ttl_boundaries() {
        let c = CachedOverview {
            fetched_at_ms: 1000,
            entries: vec![],
        };
        assert!(c.is_fresh(1999, 1000));
        assert!(!c.is_fresh(2000, 1000));
        assert!(c.is_fresh(500, 1000));
    }

    #[test]
    fn roundtrip_and_corrupt() {
        let d = tempfile::tempdir().unwrap();
        assert!(load(d.path(), "Runes of Aldur", "Currency").is_none());
        let c = CachedOverview {
            fetched_at_ms: 7,
            entries: vec![],
        };
        save(d.path(), "Runes of Aldur", "Currency", &c).unwrap();
        assert_eq!(
            load(d.path(), "Runes of Aldur", "Currency")
                .unwrap()
                .fetched_at_ms,
            7
        );
        std::fs::write(cache_path(d.path(), "Runes of Aldur", "Currency"), "{bad").unwrap();
        assert!(load(d.path(), "Runes of Aldur", "Currency").is_none());
    }

    #[test]
    fn slug_blocks_path_traversal() {
        let p = cache_path(Path::new("/r"), "../x", "a/b");
        assert_eq!(p, PathBuf::from("/r/---x/a-b.json"));
    }
}
