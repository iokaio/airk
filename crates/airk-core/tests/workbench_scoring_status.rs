// SPDX-License-Identifier: Apache-2.0
//! Semantic cases for the CPU-only scoring status wire shape (decision 86).
//! Expectations are hand-written literals, independent of the Rust types.

use airk_core::workbench_scoring::Status;
use serde_json::{Value, json};

fn fixture() -> Value {
    serde_json::from_str(include_str!("../../../fixtures/split/i3/cpu-scoring.json")).unwrap()
}

#[test]
fn cpu_status_settings_readiness_and_refusals_match_the_wire_fixture() {
    use airk_core::{service_resources::ResourceConfiguration, workbench_scoring::ReadRefusal};
    let cases = fixture();
    assert_eq!(
        serde_json::to_value(ResourceConfiguration::default()).unwrap(),
        cases["resources"]
    );
    for readiness in cases["readiness"].as_array().unwrap() {
        let mut expected = cases["status"].clone();
        expected["verification"] = readiness["verification"].clone();
        expected["availability"] = readiness["availability"].clone();
        let status: Status = serde_json::from_value(expected.clone()).unwrap();
        assert_eq!(serde_json::to_value(status).unwrap(), expected);
    }
    let schema = serde_json::to_value(schemars::schema_for!(ReadRefusal)).unwrap();
    assert_eq!(schema["enum"], cases["read_refusals"]);
    for refusal in cases["read_refusals"].as_array().unwrap() {
        let expected = json!({
            "state": "ordinary", "reason": refusal,
            "scope": {"owner": "window", "scope_identity": "03".repeat(32), "catalog_revision": 5}
        });
        let envelope = json!({"_meta": {"airk.workbench.search-scoring/1": expected}});
        let decoded = SearchScoring::from_tool_result(&envelope).unwrap();
        assert_eq!(serde_json::to_value(decoded).unwrap(), expected);
    }
}

#[test]
fn removed_status_fields_are_rejected() {
    let cases = fixture();
    for field in cases["absent_status_fields"].as_array().unwrap() {
        let field = field.as_str().unwrap();
        let mut status = cases["status"].clone();
        status[field] = json!("unexpected");
        assert!(serde_json::from_value::<Status>(status).is_err(), "{field}");
    }
}

use airk_core::workbench_scoring::{ContextScoring, ScoringUse, SearchScoring, coverage_notes};

#[test]
fn coverage_notes_disclose_an_early_stop_shortened_passages_and_a_shortened_query() {
    assert!(coverage_notes(ScoringUse::Search, 10, 10, &[], None).is_empty());
    assert_eq!(
        coverage_notes(
            ScoringUse::Search,
            5,
            10,
            &[("passage 2".into(), 480), ("passage 4".into(), 253)],
            Some(256),
        ),
        [
            "Scored 5 of the first 10 results before the time limit; the rest are in ordinary order.",
            "Long passages were scored on their first tokens: passage 2 (480 tokens), passage 4 (253 tokens).",
            "The query was scored on its first 256 tokens.",
        ]
    );
    assert_eq!(
        coverage_notes(ScoringUse::ScreenContext, 3, 6, &[], None),
        ["Scored 3 of the first 6 screen items before the time limit; the rest are unscored."]
    );
}

#[test]
fn scored_results_carry_the_eligible_count_and_optional_shortening_on_the_wire() {
    let scope = json!({
        "owner": "window", "scope_identity": "03".repeat(32), "catalog_revision": 5
    });
    let whole = json!({
        "state": "scored", "scope": scope, "profile_sha256": "a".repeat(64),
        "availability": "verified", "ordinary_count": 12, "eligible_count": 10,
        "scored": [{"ordinary_rank": 2, "score": 0.75}, {"ordinary_rank": 1, "score": 0.25}]
    });
    let decoded: SearchScoring = serde_json::from_value(whole.clone()).unwrap();
    assert_eq!(serde_json::to_value(&decoded).unwrap(), whole);
    let mut shortened = whole.clone();
    shortened["scored"][0]["scored_passage_tokens"] = json!(480);
    shortened["scored_query_tokens"] = json!(256);
    let decoded: SearchScoring = serde_json::from_value(shortened.clone()).unwrap();
    assert_eq!(serde_json::to_value(&decoded).unwrap(), shortened);
    // The eligible count is required: a scored result must say how many
    // leading hits were offered.
    let mut missing = whole;
    missing.as_object_mut().unwrap().remove("eligible_count");
    assert!(serde_json::from_value::<SearchScoring>(missing).is_err());

    let context = json!({
        "state": "scored", "profile_sha256": "b".repeat(64),
        "ranked_item_ids": ["0a".repeat(16)], "ordinary_count": 3, "eligible_count": 3,
        "truncated": [{"item_id": "0a".repeat(16), "scored_passage_tokens": 300}]
    });
    let decoded: ContextScoring = serde_json::from_value(context.clone()).unwrap();
    assert_eq!(serde_json::to_value(&decoded).unwrap(), context);
}
