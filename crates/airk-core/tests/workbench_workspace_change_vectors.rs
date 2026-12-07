// SPDX-License-Identifier: Apache-2.0
//! Decision 88 retained trail-event/6 vectors. The digests were computed
//! from the fixture bytes with .NET SHA-256 and the published big-endian
//! framing, independently of the Rust encoder.
use airk_core::{
    identity::Sha256Digest,
    workbench_records::{
        CoverageLimit, Observation, TrailEvent, WORKSPACE_TRAIL_SCHEMA, payload_digest,
        transfer::{Item, Refusal},
    },
};
use serde_json::json;

const VECTORS: &str = include_str!("fixtures/workbench_records/trail-event-v6.jsonl");
const DIGESTS: [&str; 4] = [
    "acef7658d07a11c98711c9abb319faacc882944f66d0b47c6e76a662572bc9b5",
    "47341c2afaf5deb808052f74860a3456810f8cc7aec352f0f126eb0b0bbf4d7f",
    "e2099b02b1b6db04e1c6ac10932be36599004a5ccb6496a7b5aa6ba36cee506e",
    "34184542ab2ba240486ef4be3e8142312676d42755d3b47f7c480e2cc9ce0328",
];

fn rows() -> Vec<(&'static str, TrailEvent)> {
    VECTORS
        .lines()
        .map(|line| {
            (
                line,
                TrailEvent::decode(line.as_bytes()).expect("retained /6 row"),
            )
        })
        .collect()
}

#[test]
fn workspace_change_v6_retained_bytes_and_digests() {
    let rows = rows();
    assert_eq!(rows.len(), 4);
    for ((line, row), digest) in rows.iter().zip(DIGESTS) {
        assert_eq!(row.schema(), WORKSPACE_TRAIL_SCHEMA);
        assert_eq!(serde_json::to_string(row).unwrap(), *line);
        assert_eq!(
            payload_digest(WORKSPACE_TRAIL_SCHEMA, line.as_bytes()).to_string(),
            digest
        );
        assert!(row.is_portable());
    }
    let Observation::WorkspaceCoverage(coverage) = &rows[3].1.event else {
        panic!("expected the coverage row")
    };
    assert_eq!(coverage.limits, [CoverageLimit::Time]);
    assert_eq!(
        coverage.summary(),
        "File changes: 1 added, 2 modified, 0 removed. 1 not listed. Only the write folder was observed. Partial: some changes may be missing. Reasons: time budget reached."
    );
    let Observation::WorkspaceChange(change) = &rows[0].1.event else {
        panic!("expected a change row")
    };
    assert_eq!(
        change.summary(Some("src")),
        "Changed during this turn · Modified · lib.rs · +2 −1 · aaaaaaaa → bbbbbbbb"
    );
    let Observation::WorkspaceChange(sensitive) = &rows[1].1.event else {
        panic!("expected a change row")
    };
    assert_eq!(
        sensitive.summary(None),
        "Changed during this turn · Added · .env · contents withheld"
    );
}

#[test]
fn workspace_change_v6_refuses_invalid_shapes() {
    let mutate = |index: usize, edit: &dyn Fn(&mut serde_json::Value)| {
        let mut value: serde_json::Value =
            serde_json::from_str(VECTORS.lines().nth(index).unwrap()).unwrap();
        edit(&mut value);
        TrailEvent::decode(&serde_json::to_vec(&value).unwrap())
    };
    // The host witness carries no client: nothing is attributed to an agent.
    assert!(mutate(0, &|v| v["witness"]["client"] = json!("codex")).is_err());
    assert!(mutate(0, &|v| v["witness"]["kind"] = json!("client_stream")).is_err());
    assert!(mutate(0, &|v| v["status"] = json!("asserted")).is_err());
    // A sensitive row keeps only the path and change kind.
    assert!(mutate(1, &|v| v["event"]["after_sha256"] = json!("d".repeat(64))).is_err());
    // A modified row needs a before hash or its reason, not both.
    assert!(mutate(2, &|v| v["event"]["before_unavailable"] = json!(null)).is_err());
    assert!(mutate(0, &|v| v["event"]["before_unavailable"] = json!("budget")).is_err());
    // Unchanged hashes are not a modification.
    assert!(mutate(0, &|v| v["event"]["after_sha256"] = json!("a".repeat(64))).is_err());
    // Coverage completeness must agree with its limits.
    assert!(mutate(3, &|v| v["event"]["complete"] = json!(true)).is_err());
    assert!(mutate(3, &|v| v["event"]["counts"]["content"] = json!(1)).is_err());
    // An older schema label cannot carry the /6 observation.
    assert!(mutate(0, &|v| v["schema"] = json!("airk.workbench.trail-event/1")).is_err());
    // Paths stay root-relative.
    assert!(mutate(0, &|v| v["event"]["path"] = json!("../outside.rs")).is_err());
}

#[test]
fn workspace_change_v6_is_portable_with_a_root_scope() {
    let origin = Sha256Digest::from_bytes([1; 32]);
    for (_, row) in rows() {
        let item = Item::from_event(origin, &row).expect("portable /6 row");
        let payload = item.payload().get();
        assert!(payload.contains("\"root_scope\":"), "{payload}");
        assert!(!payload.contains("source_root_id"), "{payload}");
        let bytes = item.bytes().unwrap();
        let (decoded, facts) = Item::decode_stored(&bytes).expect("imported /6 row");
        assert_eq!(decoded.bytes().unwrap(), bytes);
        assert!(facts.witness.is_some());
    }
    // A forged schema label on a /6 payload is refused on import.
    let row = &rows()[0].1;
    let item = Item::from_event(origin, row).unwrap();
    let wire = String::from_utf8(item.bytes().unwrap())
        .unwrap()
        .replace("trail-event/6", "trail-event/5");
    assert!(matches!(
        Item::decode_stored(wire.as_bytes()),
        Err(Refusal::UnsupportedPayloadVersion)
    ));
}
