//! Patch notes the user pastes for a league (optional prompt context). Stored sanitized and
//! capped at 50 KB under `<data>/patch-notes/`; never fetched from the web by the app.

use std::path::{Path, PathBuf};

use sha2::{Digest, Sha256};

use crate::fs_atomic::write_atomic;
use crate::llm::untrusted_text::sanitize;

pub const MAX_PATCH_NOTES_CHARS: usize = 50_000;

/// File name for a league: lowercase ASCII alphanumerics and dashes only (no path tricks).
fn file_for(dir: &Path, league: &str) -> PathBuf {
    let key: String = league
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() {
                c.to_ascii_lowercase()
            } else {
                '-'
            }
        })
        .collect();
    // Readable part plus a hash of the exact name: "Hardcore Dawn" and "hardcore-dawn" (or two
    // non-ASCII names) never share a file (tester finding).
    let hash = crate::pob_source::pob_manifest_sha1::hex(&Sha256::digest(league.as_bytes())[..6]);
    let key = key.trim_matches('-');
    dir.join(if key.is_empty() {
        format!("{hash}.txt")
    } else {
        format!("{key}-{hash}.txt")
    })
}

pub struct PatchNotesStore {
    dir: PathBuf,
}

impl PatchNotesStore {
    pub fn new(data_dir: &Path) -> Self {
        Self {
            dir: data_dir.join("patch-notes"),
        }
    }

    /// Save (sanitized, capped); empty text removes the notes.
    pub fn save(&self, league: &str, text: &str) -> std::io::Result<()> {
        let path = file_for(&self.dir, league);
        let clean = sanitize(text, MAX_PATCH_NOTES_CHARS);
        if clean.trim().is_empty() {
            return match std::fs::remove_file(&path) {
                Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e),
                _ => Ok(()),
            };
        }
        std::fs::create_dir_all(&self.dir)?;
        write_atomic(&path, clean.as_bytes())
    }

    pub fn load(&self, league: &str) -> Option<String> {
        std::fs::read_to_string(file_for(&self.dir, league))
            .ok()
            .map(|s| sanitize(&s, MAX_PATCH_NOTES_CHARS))
    }

    /// Short content hash for cache keys ("none" without notes).
    pub fn hash(&self, league: &str) -> String {
        self.load(league).map_or_else(
            || "none".into(),
            |s| crate::pob_source::pob_manifest_sha1::hex(&Sha256::digest(s.as_bytes())[..8]),
        )
    }
}
