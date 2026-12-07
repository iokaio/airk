// SPDX-License-Identifier: Apache-2.0
//! Semantic cases for the scoring status `fallback_reason` wire field.
//! Expectations are hand-written literals, independent of the Rust enum.

use airk_core::workbench_scoring::{FallbackReason, Status};
use serde_json::{Value, json};

fn base() -> Value {
    json!({
        "schema": "airk.workbench.scoring-status/2",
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

const WIRE_VALUES: [&str; 11] = [
    "no_gpu_route",
    "disabled_by_setting",
    "os_unsupported",
    "prerequisite_missing",
    "prerequisite_mismatch",
    "provider_load_failed",
    "model_verification_failed",
    "device_unavailable",
    "insufficient_memory",
    "session_failed",
    "gpu_warming",
];

#[test]
fn fallback_reason_is_absent_on_the_wire_when_none() {
    let status: Status = serde_json::from_value(base()).unwrap();
    assert_eq!(status.fallback_reason, None);
    let encoded = serde_json::to_value(&status).unwrap();
    assert_eq!(encoded, base());
    assert!(encoded.get("fallback_reason").is_none());
}

#[test]
fn every_fallback_reason_round_trips_with_its_snake_case_name() {
    for wire in WIRE_VALUES {
        let mut value = base();
        value["fallback_reason"] = json!(wire);
        let status: Status = serde_json::from_value(value.clone()).unwrap();
        let reason = status.fallback_reason.expect("reason decodes");
        assert_eq!(reason.as_str(), wire);
        assert_eq!(serde_json::to_value(&status).unwrap(), value);
    }
}

#[test]
fn unknown_null_or_misspelled_fallback_reasons_refuse() {
    for bad in [json!("gpu_off"), json!("NoGpuRoute"), json!(7), json!({})] {
        let mut value = base();
        value["fallback_reason"] = bad.clone();
        assert!(
            serde_json::from_value::<Status>(value).is_err(),
            "{bad} must refuse"
        );
    }
    let mut value = base();
    value["fallback_reason"] = Value::Null;
    let status: Status = serde_json::from_value(value).unwrap();
    assert_eq!(status.fallback_reason, None::<FallbackReason>);
}

#[test]
fn metal_backend_with_apple_vendor_reports_core_ml_without_a_reason() {
    let mut value = base();
    value["active_route"] =
        json!({"vendor": "apple", "backend": "metal", "availability": "verified"});
    let status: Status = serde_json::from_value(value.clone()).unwrap();
    assert_eq!(status.fallback_reason, None);
    assert_eq!(serde_json::to_value(&status).unwrap(), value);
}
