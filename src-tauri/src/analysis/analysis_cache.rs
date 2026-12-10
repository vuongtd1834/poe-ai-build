//! Finished analyses and per-job checkpoints under `<data>/analyses/` (atomic JSON writes).
//! The cache key covers everything that changes the numbers (audit A7/A14); degraded or failed
//! jobs are never cached. A checkpoint keeps the shortlist so a resumed job does not pay for a
//! second LLM session; it is only used with the same key (same PoB version and engine).

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use super::analysis_types::{AnalysisRequest, AnalysisResult, ShortlistSource};
use crate::build_engine::combo_types::ComboSpec;
use crate::fs_atomic::write_json_atomic;
use crate::optimizer::build_job_types::JobStatus;

pub struct KeyInputs<'a> {
    pub req: &'a AnalysisRequest,
    pub pob_version: &'a str,
    pub engine_version: &'a str,
    pub price_snapshot: &'a str,
    pub patch_notes_hash: &'a str,
}

pub fn cache_key(k: &KeyInputs) -> String {
    let r = k.req;
    let text = format!(
        "v1|{}|{}|{}|{}|{}|{}|llm={}:{}:{}|{}|{}|evals={}|n={}",
        r.league,
        k.pob_version,
        r.class,
        r.profile,
        k.engine_version,
        k.price_snapshot,
        r.use_llm,
        r.explain,
        r.model.cli_name(),
        k.patch_notes_hash,
        "shortlist60",
        r.limits.max_evals,
        r.combo_count
    );
    crate::pob_source::pob_manifest_sha1::hex(&Sha256::digest(text.as_bytes())[..12])
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Checkpoint {
    pub key: String,
    pub combos: Vec<ComboSpec>,
    pub source: ShortlistSource,
}

pub struct AnalysisCache {
    dir: PathBuf,
}

impl AnalysisCache {
    pub fn new(data_dir: &Path) -> Self {
        Self {
            dir: data_dir.join("analyses"),
        }
    }

    /// Keys are hex: no path tricks possible, but check anyway.
    fn path(&self, key: &str, ext: &str) -> Option<PathBuf> {
        key.chars()
            .all(|c| c.is_ascii_hexdigit())
            .then(|| self.dir.join(format!("{key}.{ext}")))
    }

    pub fn load(&self, key: &str) -> Option<AnalysisResult> {
        let text = std::fs::read_to_string(self.path(key, "json")?).ok()?;
        serde_json::from_str(&text).ok()
    }

    /// Store a complete result; returns false when it is not cacheable.
    pub fn store(&self, r: &AnalysisResult) -> std::io::Result<bool> {
        // Only complete runs that got what they asked for: an LLM fallback or a failed
        // explanation must be retried next time, not served from cache (review H2).
        let fell_back = matches!(
            r.shortlist_source,
            ShortlistSource::Heuristic {
                llm_failure: Some(_)
            }
        );
        if !matches!(r.job.status, JobStatus::Complete) || fell_back || r.explain_failure.is_some()
        {
            return Ok(false);
        }
        let Some(p) = self.path(&r.key, "json") else {
            return Ok(false);
        };
        std::fs::create_dir_all(&self.dir)?;
        write_json_atomic(&p, r)?;
        self.clear_checkpoint(&r.key);
        Ok(true)
    }

    pub fn save_checkpoint(&self, c: &Checkpoint) -> std::io::Result<()> {
        let Some(p) = self.path(&c.key, "partial.json") else {
            return Ok(());
        };
        std::fs::create_dir_all(&self.dir)?;
        write_json_atomic(&p, c)
    }

    pub fn load_checkpoint(&self, key: &str) -> Option<Checkpoint> {
        let text = std::fs::read_to_string(self.path(key, "partial.json")?).ok()?;
        serde_json::from_str::<Checkpoint>(&text)
            .ok()
            .filter(|c| c.key == key)
    }

    pub fn clear_checkpoint(&self, key: &str) {
        if let Some(p) = self.path(key, "partial.json") {
            let _ = std::fs::remove_file(p);
        }
    }

    /// Cached results, newest first (for the history list).
    pub fn list(&self) -> Vec<AnalysisResult> {
        let Ok(rd) = std::fs::read_dir(&self.dir) else {
            return vec![];
        };
        let mut out: Vec<AnalysisResult> = rd
            .flatten()
            .filter(|e| {
                let n = e.file_name();
                let n = n.to_string_lossy();
                n.ends_with(".json") && !n.ends_with(".partial.json")
            })
            .filter_map(|e| std::fs::read_to_string(e.path()).ok())
            .filter_map(|t| serde_json::from_str(&t).ok())
            .collect();
        out.sort_by(|a: &AnalysisResult, b| b.created_at_ms.cmp(&a.created_at_ms));
        out
    }
}
