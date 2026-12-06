// SPDX-License-Identifier: Apache-2.0
//! Independent byte and semantic vectors for the Workbench v2 formats.

use airk_core::workbench_records::{
    CONVERSATION_SCHEMA, Conversation, ExecutionEvidence, FormatRefusal, RECORD_SCHEMA,
    TRAIL_SCHEMA, TrailEvent, WorkRecord, execution_evidence, payload_digest,
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

const TRAIL: &str = include_str!("fixtures/workbench_records/trail-event-v1.jsonl");
const RECORD: &str = include_str!("fixtures/workbench_records/record-v1.jsonl");
const CONVERSATION: &str = include_str!("fixtures/workbench_records/conversation-v1.jsonl");
const SEMANTICS: &str = include_str!("fixtures/workbench_records/contract-cases-v1.json");

const TRAIL_HASHES: [&str; 4] = [
    "caf3711b9cf9265210c098507fb6609758571bdf3f8e71f80f323a0dccf949ba",
    "f3025f637b37cbe16c37683c2546d1810864a259949ba15806b0dfad3be97610",
    "78b219176bf0d1da0c255140dcec3e1cc1a6c46d5021674bd5a28ee8270b3526",
    "24986a527547c885d8cc0eb99e0b36a11000b830175667ece5baa8bb087cd323",
];
const RECORD_HASHES: [&str; 2] = [
    "36ba77a4ad52cadad362971e5e0962efb04952801fa6948eb9f3eea4b5860234",
    "4e5084e0b060cafb79fd6805686f03b480c1938ecc44c80f496e148bb875ea20",
];
const CONVERSATION_HASHES: [&str; 2] = [
    "3137bbd479ef6ef1bc67c2865275954833017bdfb8da2e6fb58e58896f649a5c",
    "23a5467b43ec6008566456ff1ca48c4ca2e4f604d43e5ec60a1f5ad17fbebc6e",
];

fn vectors<T: Serialize>(
    source: &str,
    schema: &str,
    expected_hashes: &[&str],
    decode: fn(&[u8]) -> Result<T, FormatRefusal>,
) -> (Vec<T>, Vec<Value>) {
    let lines: Vec<_> = source.lines().collect();
    assert_eq!(lines.len(), expected_hashes.len());
    lines
        .into_iter()
        .zip(expected_hashes)
        .map(|(bytes, expected_hash)| {
            let parsed = decode(bytes.as_bytes())
                .unwrap_or_else(|error| panic!("{schema}: {error}: {bytes}"));
            assert_eq!(serde_json::to_string(&parsed).unwrap(), bytes);
            let sha256 = payload_digest(schema, bytes.as_bytes()).to_string();
            assert_eq!(&sha256, expected_hash);
            let vector = json!({"utf8": bytes, "payload_sha256": sha256, "payload": parsed});
            (parsed, vector)
        })
        .unzip()
}

#[derive(Deserialize, Serialize)]
struct Cases {
    schema: String,
    interpretation_cases: Vec<InterpretationCase>,
    refusal_cases: Vec<RefusalCase>,
}

#[derive(Deserialize, Serialize)]
struct InterpretationCase {
    trail_prefix: usize,
    #[serde(flatten)]
    expected: ExecutionEvidence,
}

#[derive(Deserialize, Serialize)]
struct RefusalCase {
    format: String,
    reason: String,
    #[serde(flatten)]
    input: RefusalInput,
}

#[derive(Deserialize, Serialize)]
#[serde(untagged)]
enum RefusalInput {
    Raw { payload_utf8: String },
    Structured { payload: Value },
}

#[test]
fn workbench_record_contract_vectors() {
    let (events, trail) = vectors(TRAIL, TRAIL_SCHEMA, &TRAIL_HASHES, TrailEvent::decode);
    let (_, records) = vectors(RECORD, RECORD_SCHEMA, &RECORD_HASHES, WorkRecord::decode);
    let (_, conversations) = vectors(
        CONVERSATION,
        CONVERSATION_SCHEMA,
        &CONVERSATION_HASHES,
        Conversation::decode,
    );
    let semantics: Cases = serde_json::from_str(SEMANTICS).unwrap();
    assert_eq!(semantics.schema, "airk.workbench.contract-cases/1");
    assert_eq!(semantics.interpretation_cases.len(), 4);
    assert_eq!(semantics.refusal_cases.len(), 8);
    for case in &semantics.interpretation_cases {
        let first = &events[0];
        let execution = "0000000000000000000000000000000f".parse().unwrap();
        let actual = execution_evidence(
            &events[..case.trail_prefix],
            first.index_id,
            first.session_id,
            execution,
        );
        assert_eq!(actual, case.expected, "prefix {}", case.trail_prefix);
    }
    for case in &semantics.refusal_cases {
        let bytes = match &case.input {
            RefusalInput::Raw { payload_utf8 } => payload_utf8.as_bytes().to_vec(),
            RefusalInput::Structured { payload } => serde_json::to_vec(payload).unwrap(),
        };
        let failure = match case.format.as_str() {
            "trail" => TrailEvent::decode(&bytes).unwrap_err(),
            "record" => WorkRecord::decode(&bytes).unwrap_err(),
            "conversation" => Conversation::decode(&bytes).unwrap_err(),
            other => panic!("unrecognized fixture format {other}"),
        };
        assert_eq!(failure.code(), case.reason);
    }
    if std::env::var_os("AIRK_WORKBENCH_EMIT_CASES").is_some() {
        let cases = json!({
            "schema": semantics.schema,
            "trail": trail,
            "records": records,
            "conversations": conversations,
            "interpretation_cases": semantics.interpretation_cases,
            "refusal_cases": semantics.refusal_cases
        });
        println!("{}", serde_json::to_string_pretty(&cases).unwrap());
    }
}

#[test]
fn retained_mcp_rows_distinguish_versions_three_and_four() {
    let mut row: Value = serde_json::from_str(TRAIL.lines().next().unwrap()).unwrap();
    row["witness"]["observation_id"] = json!("00000000000000000000000000000022");
    row["event"] = json!({
        "kind": "mcp_read",
        "tool": "find_code",
        "arguments_sha256": "1".repeat(64),
        "scope_identity": "2".repeat(64),
        "catalog_revision": 1,
        "publications": {
            "authority": "3".repeat(64),
            "observed_from_unix_ms": 1796150000000_u64,
            "observed_to_unix_ms": 1796150000001_u64,
            "members": [{
                "index_id": "idx_0000000000000000000000000000000a",
                "state": "unpublished"
            }]
        },
        "result_sha256": "4".repeat(64),
        "citations": []
    });
    row["schema"] = json!("airk.workbench.trail-event/3");
    let legacy = TrailEvent::decode(&serde_json::to_vec(&row).unwrap()).unwrap();
    assert_eq!(legacy.schema(), "airk.workbench.trail-event/3");
    assert_eq!(serde_json::to_value(legacy).unwrap(), row);

    row["event"]["outcome"] = json!({"kind":"completed"});
    assert!(TrailEvent::decode(&serde_json::to_vec(&row).unwrap()).is_err());
    row["schema"] = json!("airk.workbench.trail-event/4");
    let current = TrailEvent::decode(&serde_json::to_vec(&row).unwrap()).unwrap();
    assert_eq!(current.schema(), "airk.workbench.trail-event/4");
    assert_eq!(serde_json::to_value(current).unwrap(), row);
}

#[test]
fn case_witness_v2_encoding_and_run_commitments() {
    use airk_core::workbench_records::{
        CASE_TRAIL_SCHEMA, Observation, TrailEvent, payload_digest,
    };
    let vector = include_str!("fixtures/workbench_records/case-witness-v2.jsonl").trim_end();
    let row = TrailEvent::decode(vector.as_bytes()).expect("decode retained v2 case witness");
    assert_eq!(row.schema(), CASE_TRAIL_SCHEMA);
    assert_eq!(serde_json::to_string(&row).unwrap(), vector);
    assert_eq!(TrailEvent::decode_project(vector.as_bytes()).unwrap(), row);
    use airk_core::{
        identity::Sha256Digest,
        workbench_records::transfer::{Item, Refusal},
    };
    assert!(matches!(
        Item::from_event(Sha256Digest::from_bytes([1; 32]), &row),
        Err(Refusal::UnsupportedPayloadVersion)
    ));
    assert_eq!(
        payload_digest(CASE_TRAIL_SCHEMA, vector.as_bytes()).to_string(),
        "b98f1e23cec7da7394b0314fca6769923623facf1b5f7dee2113951d064a79dc",
    );
    let Observation::CaseWitness(receipt) = &row.event else {
        panic!("expected the retained case witness")
    };
    assert_eq!(
        receipt.case_id.to_string(),
        "6b6b4f2a6f54fafe7168312be76216f872c048b94e7b97c21797dac788d2bd9e",
    );
    let mut changed: serde_json::Value = serde_json::from_str(vector).unwrap();
    changed["event"]["output"]["content_sha256"] = serde_json::json!("e".repeat(64));
    assert!(TrailEvent::decode(&serde_json::to_vec(&changed).unwrap()).is_err());
    changed = serde_json::from_str(vector).unwrap();
    changed["witness"]["kind"] = serde_json::json!("typed_receipt");
    assert!(TrailEvent::decode(&serde_json::to_vec(&changed).unwrap()).is_err());
}

#[test]
fn mcp_v3_requires_its_typed_witness_and_preserves_the_exact_citation() {
    use airk_core::{
        evidence::RevisionEnvelope,
        identity::{Incarnation, RevisionToken, Sha256Digest},
        workbench_records::{MCP_TRAIL_SCHEMA, Observation},
    };
    let mut row: Value = serde_json::from_str(TRAIL.lines().next().unwrap()).unwrap();
    let revision = RevisionToken {
        incarnation: Incarnation::from_bytes([4; 16]),
        generation: 6,
        revision: Sha256Digest::from_bytes([9; 32]),
    };
    let index = row["index_id"].clone();
    row["schema"] = json!(MCP_TRAIL_SCHEMA);
    row["witness"]["kind"] = json!("workbench_host");
    row["witness"]["client"] = json!("codex");
    row["witness"]["observation_id"] = json!("000000000000000000000000000000ff");
    row["status"] = json!("observed");
    row["publication"] = json!(revision);
    row["event"] = json!({
        "kind":"mcp_read", "tool":"find_code",
        "arguments_sha256":"12".repeat(32), "scope_identity":"34".repeat(32),
        "catalog_revision":17,
        "publications":{"authority":"45".repeat(32),"observed_from_unix_ms":7,
            "observed_to_unix_ms":8,"members":[{"index_id":index,"state":"published",
                "publication":RevisionEnvelope::new("fixture".into(),revision)}]},
        "result_sha256":"56".repeat(32),
        "citations":[{"index_id":index,"source_root_id":"src_22222222222222222222222222222222",
            "publication":revision,"source_relative_path":"payout.py",
            "content_sha256":null,"lines":{"first":3,"last":5}}]
    });
    let durable = TrailEvent::decode(&serde_json::to_vec(&row).unwrap()).unwrap();
    assert_eq!(durable.schema(), MCP_TRAIL_SCHEMA);
    let Observation::McpRead(read) = durable.event else {
        panic!("expected MCP witness")
    };
    assert_eq!(read.tool, "find_code");
    assert_eq!(read.citations[0].source_relative_path, "payout.py");
    assert_eq!(read.citations[0].lines.unwrap().first, 3);
    row["schema"] = json!(TRAIL_SCHEMA);
    assert!(TrailEvent::decode(&serde_json::to_vec(&row).unwrap()).is_err());
    row["schema"] = json!(MCP_TRAIL_SCHEMA);
    row["event"]["tool"] = json!("search");
    assert!(TrailEvent::decode(&serde_json::to_vec(&row).unwrap()).is_err());
}
