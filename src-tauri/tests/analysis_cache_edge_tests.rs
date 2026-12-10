//! Analysis cache: cache-key sensitivity, non-hex keys never touch disk, degraded/failed results
//! are not stored, checkpoint key mismatch is ignored, corrupt files are misses, list order.

use std::collections::BTreeMap;

use pob_ai::analysis::analysis_cache::{cache_key, AnalysisCache, Checkpoint, KeyInputs};
use pob_ai::analysis::analysis_types::{AnalysisRequest, AnalysisResult, ShortlistSource};
use pob_ai::optimizer::build_job_types::{JobResult, JobStatus};

const K1: &str = "aaaaaaaaaaaaaaaaaaaaaaaa";
const K2: &str = "bbbbbbbbbbbbbbbbbbbbbbbb";
const K3: &str = "0123456789abcdef01234567";

fn req() -> AnalysisRequest {
    AnalysisRequest::new("League", "Witch", "bossing")
}

fn key_of(r: &AnalysisRequest, engine: &str, prices: &str, notes: &str) -> String {
    cache_key(&KeyInputs {
        req: r,
        pob_version: "pob-1",
        engine_version: engine,
        price_snapshot: prices,
        patch_notes_hash: notes,
    })
}

fn result(key: &str, status: JobStatus, created: u64) -> AnalysisResult {
    AnalysisResult {
        key: key.into(),
        league: "League".into(),
        class: "Witch".into(),
        profile: "bossing".into(),
        pob_version: "pob-1".into(),
        engine_version: "e1".into(),
        shortlist_source: ShortlistSource::Heuristic { llm_failure: None },
        diff: None,
        job: JobResult {
            status,
            combos: vec![],
        },
        explanations: BTreeMap::new(),
        explain_failure: None,
        created_at_ms: created,
    }
}

fn checkpoint(key: &str) -> Checkpoint {
    Checkpoint {
        key: key.into(),
        combos: vec![],
        source: ShortlistSource::Llm {
            model: "sonnet".into(),
        },
    }
}

#[test]
fn cache_key_is_24_hex_and_changes_with_every_input() {
    let base = req();
    let k = key_of(&base, "e1", "p1", "n1");
    assert_eq!(k.len(), 24);
    assert!(k.chars().all(|c| c.is_ascii_hexdigit()));
    assert_eq!(k, key_of(&base, "e1", "p1", "n1"), "deterministic");

    assert_ne!(k, key_of(&base, "e2", "p1", "n1"), "engine version");
    assert_ne!(k, key_of(&base, "e1", "p2", "n1"), "price snapshot");
    assert_ne!(k, key_of(&base, "e1", "p1", "n2"), "patch notes");

    let mut r = base.clone();
    r.use_llm = true;
    assert_ne!(k, key_of(&r, "e1", "p1", "n1"), "llm on/off");

    let mut r = base.clone();
    r.model = pob_ai::llm::llm_backend_trait::AllowedModel::Opus;
    assert_ne!(k, key_of(&r, "e1", "p1", "n1"), "model");

    let mut r = base.clone();
    r.explain = true;
    assert_ne!(k, key_of(&r, "e1", "p1", "n1"), "explain flag");

    let mut r = base.clone();
    r.limits.max_evals += 1;
    assert_ne!(k, key_of(&r, "e1", "p1", "n1"), "max_evals");

    let mut r = base.clone();
    r.combo_count += 1;
    assert_ne!(k, key_of(&r, "e1", "p1", "n1"), "combo count");

    let mut r = base.clone();
    r.profile = "mapping".into();
    assert_ne!(k, key_of(&r, "e1", "p1", "n1"), "profile");
}

#[test]
fn non_hex_keys_never_touch_disk() {
    let dir = tempfile::tempdir().unwrap();
    let cache = AnalysisCache::new(dir.path());
    let evil = "../escape";
    assert!(!cache.store(&result(evil, JobStatus::Complete, 1)).unwrap());
    cache.save_checkpoint(&checkpoint(evil)).unwrap();
    assert!(cache.load(evil).is_none());
    assert!(cache.load_checkpoint(evil).is_none());
    cache.clear_checkpoint(evil);
    assert!(!dir.path().join("escape.json").exists());
    assert!(!dir.path().parent().unwrap().join("escape.json").exists());
    assert!(cache.list().is_empty(), "nothing written");
}

#[test]
fn degraded_and_failed_results_are_never_stored() {
    let dir = tempfile::tempdir().unwrap();
    let cache = AnalysisCache::new(dir.path());
    for status in [
        JobStatus::Degraded { failed_combos: 1 },
        JobStatus::Failed { failed_combos: 3 },
    ] {
        assert!(!cache.store(&result(K1, status, 1)).unwrap());
    }
    assert!(cache.load(K1).is_none());
    assert!(cache.list().is_empty());
}

#[test]
fn complete_result_is_stored_and_its_checkpoint_cleared() {
    let dir = tempfile::tempdir().unwrap();
    let cache = AnalysisCache::new(dir.path());
    cache.save_checkpoint(&checkpoint(K1)).unwrap();
    assert!(cache.load_checkpoint(K1).is_some());
    assert!(cache.store(&result(K1, JobStatus::Complete, 5)).unwrap());
    assert_eq!(cache.load(K1).unwrap().created_at_ms, 5);
    assert!(cache.load_checkpoint(K1).is_none());
}

#[test]
fn checkpoint_copied_under_another_key_is_ignored() {
    let dir = tempfile::tempdir().unwrap();
    let cache = AnalysisCache::new(dir.path());
    cache.save_checkpoint(&checkpoint(K1)).unwrap();
    let analyses = dir.path().join("analyses");
    std::fs::copy(
        analyses.join(format!("{K1}.partial.json")),
        analyses.join(format!("{K2}.partial.json")),
    )
    .unwrap();
    assert!(cache.load_checkpoint(K2).is_none(), "embedded key mismatch");
    assert!(cache.load_checkpoint(K1).is_some(), "original still valid");
}

#[test]
fn corrupt_cache_files_are_misses_and_skipped_by_list() {
    let dir = tempfile::tempdir().unwrap();
    let cache = AnalysisCache::new(dir.path());
    cache.store(&result(K1, JobStatus::Complete, 1)).unwrap();
    let analyses = dir.path().join("analyses");
    std::fs::write(analyses.join(format!("{K2}.json")), "{not json").unwrap();
    std::fs::write(analyses.join(format!("{K3}.partial.json")), "garbage").unwrap();
    assert!(cache.load(K2).is_none());
    assert!(cache.load_checkpoint(K3).is_none());
    let listed = cache.list();
    assert_eq!(listed.len(), 1);
    assert_eq!(listed[0].key, K1);
}

#[test]
fn list_is_newest_first_and_ignores_checkpoints() {
    let dir = tempfile::tempdir().unwrap();
    let cache = AnalysisCache::new(dir.path());
    cache.store(&result(K1, JobStatus::Complete, 10)).unwrap();
    cache.store(&result(K2, JobStatus::Complete, 30)).unwrap();
    cache.store(&result(K3, JobStatus::Complete, 20)).unwrap();
    cache.save_checkpoint(&checkpoint(K1)).unwrap();
    let keys: Vec<String> = cache.list().into_iter().map(|r| r.key).collect();
    assert_eq!(keys, vec![K2, K3, K1]);
}

#[test]
fn list_on_missing_dir_is_empty() {
    let dir = tempfile::tempdir().unwrap();
    assert!(AnalysisCache::new(&dir.path().join("nope"))
        .list()
        .is_empty());
}
