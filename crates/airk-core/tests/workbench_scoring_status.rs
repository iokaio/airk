// SPDX-License-Identifier: Apache-2.0
//! Semantic cases for the CPU-only scoring status wire shape (decision 86).
//! Expectations are hand-written literals, independent of the Rust types.

use airk_core::workbench_scoring::Status;
use serde_json::{Value, json};

fn base() -> Value {
    json!({
        "schema": "airk.workbench.scoring-status/3",
        "configuration_revision": "absent",
        "search_enabled": true,
        "screen_context_enabled": true,
        "target": "aarch64-apple-darwin",
        "model": "Alibaba-NLP/gte-reranker-modernbert-base",
        "model_revision": "f7481e6055501a30fb19d090657df9ec1f79ab2c",
        "catalog_sha256": "a".repeat(64),
        "verification": "verified",
        "active_route": {"vendor": "other", "backend": "cpu", "availability": "verified"},
        "ordinary_retrieval": true
    })
}

#[test]
fn the_cpu_status_round_trips_without_gpu_fields() {
    let status: Status = serde_json::from_value(base()).unwrap();
    assert_eq!(serde_json::to_value(&status).unwrap(), base());
    let mut idle = base();
    idle["active_route"] = Value::Null;
    let status: Status = serde_json::from_value(idle.clone()).unwrap();
    assert_eq!(serde_json::to_value(&status).unwrap(), idle);
}

#[test]
fn the_removed_gpu_fields_refuse() {
    let mut reason = base();
    reason["fallback_reason"] = json!("no_gpu_route");
    assert!(serde_json::from_value::<Status>(reason).is_err());
    let mut detail = base();
    detail["active_route"]["detail"] = json!("shape helpers on CPU");
    assert!(serde_json::from_value::<Status>(detail).is_err());
}

use airk_core::workbench_scoring::{ContextScoring, ScoringUse, SearchScoring, coverage_notes};

#[test]
fn coverage_notes_disclose_an_early_stop_shortened_passages_and_a_shortened_query() {
    assert!(coverage_notes(ScoringUse::Search, 8, 8, &[], None).is_empty());
    assert_eq!(
        coverage_notes(
            ScoringUse::Search,
            5,
            8,
            &[("passage 2".into(), 480), ("passage 4".into(), 253)],
            Some(256),
        ),
        [
            "Scored 5 of the first 8 results before the time limit; the rest are in ordinary order.",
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
        "owner": "window", "scope_identity": "03".repeat(32), "catalog_revision": 0
    });
    let whole = json!({
        "state": "scored", "scope": scope, "profile_sha256": "a".repeat(64),
        "availability": "verified", "ordinary_count": 12, "eligible_count": 8,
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
