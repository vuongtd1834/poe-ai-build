//! Data dump cache with damaged disk entries (phase 3, audit A14): an empty, truncated, or
//! wrong-shape file under the cache key is ignored, the dump is loaded again and the file is
//! rewritten as a valid entry. No worker needed (loader is a stub).

use pob_ai::pob_data::data_dump_cache::{file_key, DataDumpCache, DUMP_FORMAT};
use pob_ai::pob_data::data_dump_types::{DataDump, TreeDump};

const KEY: &str = "0.24.0/Sorceress";

fn stub() -> DataDump {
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

/// Each damaged payload must be ignored: the loader runs, the result is the fresh dump, and the
/// disk file is replaced by one that a restarted cache reads back without loading.
#[test]
fn damaged_disk_entries_are_ignored_reloaded_and_overwritten() {
    let damaged: [(&str, &[u8]); 4] = [
        ("empty", b""),
        ("truncated", b"{\"tree\":{\"tree_version\":\"0_"),
        ("wrong shape", b"{\"unexpected\":true}"),
        ("not json", b"\x00\xff garbage"),
    ];
    for (label, payload) in damaged {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join(format!("{}.json", file_key(KEY)));
        std::fs::write(&file, payload).unwrap();

        let cache = DataDumpCache::new(Some(dir.path().to_path_buf()));
        let mut loaded = 0;
        let got = cache
            .get_or_load(KEY, || {
                loaded += 1;
                Ok::<_, String>(stub())
            })
            .unwrap_or_else(|e| panic!("{label}: {e}"));
        assert_eq!(loaded, 1, "{label}: damaged entry must trigger a load");
        assert_eq!(got.tree.tree_version, "0_1", "{label}");

        // The rewritten file is valid: a restarted cache serves it without loading.
        let restarted = DataDumpCache::new(Some(dir.path().to_path_buf()));
        let again = restarted
            .get_or_load(KEY, || {
                Err::<DataDump, _>(format!("{label}: rewrite not valid"))
            })
            .unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(again.tree.tree_version, "0_1", "{label}");
    }
}

/// Keys are sanitised before becoming file names: path separators cannot escape the cache dir.
#[test]
fn keys_with_path_separators_stay_inside_the_cache_dir() {
    let dir = tempfile::tempdir().unwrap();
    let cache = DataDumpCache::new(Some(dir.path().to_path_buf()));
    cache
        .get_or_load("../../escape/Sorceress", || Ok::<_, String>(stub()))
        .unwrap();
    let entries: Vec<_> = std::fs::read_dir(dir.path())
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    assert_eq!(entries.len(), 1, "exactly one entry: {entries:?}");
    assert!(
        entries[0].starts_with(&format!("v{DUMP_FORMAT}-")),
        "{entries:?}"
    );
    assert!(!dir.path().parent().unwrap().join("escape").exists());
}
