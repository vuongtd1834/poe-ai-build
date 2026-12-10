//! The UI test fixture must still deserialize into the Rust `AnalysisResult`: catches drift
//! between `src/ui/analysis-contract-types.ts` and the serde types (phase 8 review).

use pob_ai::analysis::analysis_types::AnalysisResult;

#[test]
fn ui_fixture_matches_rust_analysis_result() {
    let path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../src/ui/__tests__/fixtures/analysis-result-sample.json"
    );
    let text = std::fs::read_to_string(path).expect("fixture present");
    let r: AnalysisResult = serde_json::from_str(&text).expect("fixture matches AnalysisResult");
    assert!(!r.job.combos.is_empty());
    // Round trip keeps every top-level key the UI reads.
    let back = serde_json::to_value(&r).unwrap();
    let orig: serde_json::Value = serde_json::from_str(&text).unwrap();
    for k in orig.as_object().unwrap().keys() {
        assert!(back.get(k).is_some(), "key {k} lost in round trip");
    }
}
