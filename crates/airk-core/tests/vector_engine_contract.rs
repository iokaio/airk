// SPDX-License-Identifier: Apache-2.0
//! Wire identity and independent semantic case for the shared Management refusal.
use airk_core::{identity::RevisionToken, readiness::VectorEngineReindexRequired};
use serde_json::{Value, json};
use std::{fs, path::Path};

#[test]
fn previous_vector_engine_wire_case() {
    let token = "airk-r1:79bfd9a098a3b500afde39b3d79a0305:4:614df4ccbc98515c1da95b5e37b49c9dc4d7aaf44cecea857b0b9aefdeffc476";
    let refusal = VectorEngineReindexRequired::new(
        "local".into(),
        token.parse::<RevisionToken>().unwrap(),
        None,
    );
    let expected = json!({"error":{
        "code":"vector_engine_reindex_required","collection":"local","indexed_revision":token,
        "expected_engine":"candle-cpu","action":"reindex","retryable":false,
        "message":"This index was built with a previous vector engine. Open Management and reindex it to search again."
    }});
    assert_eq!(refusal.receipt(), expected);
    let parsed: VectorEngineReindexRequired =
        serde_json::from_value(expected["error"].clone()).unwrap();
    parsed.validate().unwrap();
    assert_eq!(parsed, refusal);
    let known = VectorEngineReindexRequired::new(
        "local".into(),
        refusal.indexed_revision,
        Some("previous".into()),
    );
    assert_eq!(known.receipt()["error"]["recorded_engine"], "previous");
}

#[test]
fn vector_engine_schema() {
    let mut generator = schemars::generate::SchemaSettings::draft2020_12().into_generator();
    generator.subschema_for::<VectorEngineReindexRequired>();
    generator.subschema_for::<airk_core::readiness::VectorIdentity>();
    let schema = json!({
        "$schema":"https://json-schema.org/draft/2020-12/schema",
        "title":"AIRK vector publication identity and refusal",
        "vector_engine_contract":1, "roots":["VectorEngineReindexRequired","VectorIdentity"],
        "$defs":generator.definitions()
    });
    if let Some(path) = std::env::var_os("AIRK_VECTOR_ENGINE_SCHEMA_OUTPUT") {
        fs::write(path, serde_json::to_string_pretty(&schema).unwrap() + "\n").unwrap();
    } else {
        let path = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../packages/contracts-gen/vector_engine.schema.json");
        assert_eq!(
            schema,
            serde_json::from_slice::<Value>(&fs::read(path).unwrap()).unwrap()
        );
    }
}
