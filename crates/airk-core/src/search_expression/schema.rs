// SPDX-License-Identifier: Apache-2.0
use super::*;
use serde_json::{Value, json};
use std::path::Path;

fn schema_document() -> Value {
    let mut generator = schemars::generate::SchemaSettings::draft2020_12()
        .for_serialize()
        .into_generator();
    generator.subschema_for::<SearchExpressionRequest>();
    generator.subschema_for::<SearchExpressionReply>();
    json!({
        "$schema": "https://json-schema.org/draft/2020-12/schema",
        "title": "AIRK search expression contract",
        "search_expression_contract": 1,
        "roots": ["SearchExpressionRequest", "SearchExpressionReply"],
        "expression_vocabulary": {
            "keys": EXPRESSION_KEYS,
            "kind": KIND_VALUES,
            "match": MATCH_VALUES,
            "type": TYPE_VALUES,
        },
        "$defs": generator.definitions(),
    })
}

fn semantic_cases() -> Value {
    let examples = [
        (
            "terms-and-filters",
            json!({"op":"parse","expr":"settle_batch kind:reference language:rust NOT type:tests"}),
        ),
        (
            "single-quote-phrase",
            json!({"op":"parse","expr":"'settlement date' NOT ext:.md"}),
        ),
        (
            "unsupported-lowercase-not",
            json!({"op":"parse","expr":"café not type:tests"}),
        ),
        (
            "unsupported-field",
            json!({"op":"parse","expr":"payout NOT language:rust"}),
        ),
        (
            "pasted-qualified-name",
            json!({"op":"parse","expr":"Auth::authenticate"}),
        ),
        (
            "quoted-qualified-name",
            json!({"op":"parse","expr":"\"Auth::authenticate\" match:terms"}),
        ),
        (
            "quoted-language",
            json!({"op":"parse","expr":"form language:\"visual basic\""}),
        ),
        (
            "format-literal-terms",
            json!({"op":"format","fields":{"query":"Auth::authenticate","match":"terms"}}),
        ),
        (
            "format-ordered-filters",
            json!({"op":"format","fields":{"query":"payout","match":"exact","kind":"text","filters":{"extensions":[".ts",".rs"],"exclude_extensions":[".md"],"languages":["C++","rust"],"exclude_categories":["tests"]}}}),
        ),
        (
            "format-invalid-suffix",
            json!({"op":"format","fields":{"query":"payout","filters":{"exclude_extensions":[".MD"]}}}),
        ),
        (
            "format-missing-query",
            json!({"op":"format","fields":{"query":""}}),
        ),
    ];
    let cases: Vec<_> = examples
        .into_iter()
        .map(|(id, request)| {
            let typed =
                serde_json::from_value(request.clone()).expect("well-formed example request");
            json!({ "id": id, "request": request, "reply": handle(typed) })
        })
        .collect();
    json!({ "schema": SEARCH_EXPRESSION_OPERATION, "cases": cases })
}

fn verify_output(path: &Path, value: Value) {
    let observed = serde_json::to_string_pretty(&value).unwrap() + "\n";
    if std::env::var_os("AIRK_WRITE_CONTRACT_SCHEMA").is_some_and(|value| value == "1") {
        std::fs::write(path, &observed).unwrap();
    }
    let expected = std::fs::read_to_string(path)
        .unwrap_or_default()
        .replace("\r\n", "\n");
    assert!(
        expected == observed,
        "{} differs from Rust output; set AIRK_WRITE_CONTRACT_SCHEMA=1 to rewrite it",
        path.display()
    );
}

#[test]
fn search_expression_schema_matches_rust() {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../packages/contracts-gen/search_expression.schema.json");
    verify_output(&path, schema_document());
}

#[test]
fn search_expression_cases_match_rust() {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../packages/contracts-gen/search_expression.cases.json");
    verify_output(&path, semantic_cases());
}
