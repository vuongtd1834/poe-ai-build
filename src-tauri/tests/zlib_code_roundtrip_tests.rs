//! Build codes (audit A10): pinned fixtures decode to the recorded stats, and a code
//! exported by the worker reloads to identical stats (zlib, `eN` prefix, url-safe base64).

mod common;

use std::path::PathBuf;

use pob_ai::pob_worker::rpc_protocol::StatsSummary;
use serde_json::Value as Json;

fn fixture_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/pob/473b801")
}

#[test]
fn pinned_fixture_codes_reproduce_recorded_stats() {
    let Some(mut w) = common::spawn_worker() else {
        return;
    };
    for name in ["sorceress-synthetic-light", "sorceress-synthetic-heavy"] {
        let code = std::fs::read_to_string(fixture_dir().join(format!("{name}.code.txt"))).unwrap();
        let expected: Json = serde_json::from_str(
            &std::fs::read_to_string(fixture_dir().join(format!("{name}.expected.json"))).unwrap(),
        )
        .unwrap();
        assert!(code.trim().starts_with("eN"), "{name}: zlib code expected");
        let got = w.load_code(code.trim()).unwrap();
        for (key, want) in expected["stats"].as_object().unwrap() {
            let want = want.as_f64().unwrap();
            let have = got.stat(key);
            let rel = (have - want).abs() / want.abs().max(1e-9);
            assert!(
                rel <= 1e-9 || (have - want).abs() < 1e-9,
                "{name} {key}: {have} vs {want}"
            );
        }
    }
}

#[test]
fn exported_code_round_trips_with_identical_stats() {
    let Some(mut w) = common::spawn_worker() else {
        return;
    };
    let code =
        std::fs::read_to_string(fixture_dir().join("sorceress-synthetic-heavy.code.txt")).unwrap();
    let loaded: StatsSummary = w.load_code(code.trim()).unwrap();
    let exported = w.export_code().unwrap();
    assert!(exported.starts_with("eN"));
    assert!(
        !exported.contains('+') && !exported.contains('/'),
        "url-safe base64"
    );
    let reloaded = w.load_code(&exported).unwrap();
    let (d, key) = common::max_rel_diff(&loaded, &reloaded);
    assert!(d <= 1e-12, "round trip drift {d} on {key}");
    assert_eq!(loaded.warnings, reloaded.warnings);

    let bad = w.load_code("eNnot-a-real-code").unwrap_err().to_string();
    assert!(
        bad.contains("invalid_op") && bad.contains("bad build code"),
        "{bad}"
    );
}
