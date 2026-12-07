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
