// SPDX-License-Identifier: Apache-2.0
//! The JSON Schema of the evidence wire, generated from the Rust types as they
//! serialize. `scripts/dev/contract_types.py evidence` renders the TypeScript
//! from the checked-in copy, so no client writes these types by hand.
//!
//! An operation added to [`EvidenceOperation`](super::EvidenceOperation) and
//! [`EvidenceResult`](super::EvidenceResult) reaches the schema through the
//! roots below. A new top-level request or reply is a new root.
use super::{EvidenceReadError, EvidenceReadReply, EvidenceReadRequest};
use crate::location_tree::{LocationTreeReply, LocationTreeRequest};

pub fn schema_document() -> serde_json::Value {
    let mut generator = schemars::generate::SchemaSettings::draft2020_12()
        .for_serialize()
        .into_generator();
    generator.subschema_for::<EvidenceReadRequest>();
    generator.subschema_for::<EvidenceReadReply>();
    generator.subschema_for::<EvidenceReadError>();
    generator.subschema_for::<LocationTreeRequest>();
    generator.subschema_for::<LocationTreeReply>();
    serde_json::json!({
        "$schema": "https://json-schema.org/draft/2020-12/schema",
        "title": "AIRK evidence read contract",
        "evidence_contract": 1,
        "roots": [
            "EvidenceReadRequest",
            "EvidenceReadReply",
            "EvidenceReadError",
            "LocationTreeRequest",
            "LocationTreeReply"
        ],
        "$defs": generator.definitions(),
    })
}

/// The checked-in schema is the reviewed output. A mismatch fails, and the
/// file is rewritten only when `AIRK_WRITE_CONTRACT_SCHEMA=1` is set.
#[test]
fn evidence_schema_matches_the_checked_in_copy() {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../packages/contracts-gen/evidence.schema.json");
    let observed = serde_json::to_string_pretty(&schema_document()).unwrap() + "\n";
    if std::env::var_os("AIRK_WRITE_CONTRACT_SCHEMA").is_some_and(|value| value == "1") {
        std::fs::write(&path, &observed).unwrap();
    }
    let expected = std::fs::read_to_string(&path)
        .unwrap_or_default()
        .replace("\r\n", "\n");
    assert!(
        expected == observed,
        "{} differs from the Rust types; set AIRK_WRITE_CONTRACT_SCHEMA=1 to rewrite it",
        path.display()
    );
}

/// Each of these decodes through a checked form that refuses an unknown
/// member. Its schema says so too, which adds nothing to the wire.
#[test]
fn checked_types_are_closed_in_the_schema() {
    let schema = schema_document();
    for name in [
        "Claim",
        "EvidenceCitation",
        "LineLimit",
        "MissingEvidence",
        "ProfileReply",
        "ProfileRequest",
        "ReadStatus",
        "RenamedImportSite",
        "SectionTotal",
    ] {
        assert_eq!(
            schema["$defs"][name]["additionalProperties"],
            serde_json::json!(false),
            "{name}"
        );
    }
}

/// Rust-owned cases for the same coverage gap in owner and agent replies.
#[test]
fn evidence_member_cases_match_the_checked_in_copy() {
    use crate::{
        evidence_report::{CoverageGap, UnavailableCause},
        identity::Incarnation,
        index_catalog::IndexId,
    };
    let index_id = IndexId::from_identity(Incarnation::from_bytes([0x1a; 16]));
    let owner = CoverageGap::MemberUnavailable {
        index_id,
        cause: Some(UnavailableCause::PolicyApplying),
    };
    let agent = CoverageGap::MemberUnavailable {
        index_id,
        cause: None,
    };
    let mut future = serde_json::to_value(&agent).unwrap();
    future["cause"] = serde_json::json!("future_cause");
    assert_eq!(
        serde_json::from_value::<CoverageGap>(future.clone()).unwrap(),
        agent
    );
    let observed = serde_json::to_string_pretty(&serde_json::json!({
        "owner": owner,
        "agent": agent,
        "unrecognized_cause": future
    }))
    .unwrap()
        + "\n";
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../packages/contracts-gen/evidence-member-cases.json");
    if std::env::var_os("AIRK_WRITE_CONTRACT_SCHEMA").is_some_and(|value| value == "1") {
        std::fs::write(&path, &observed).unwrap();
    }
    let expected = std::fs::read_to_string(&path)
        .unwrap_or_default()
        .replace("\r\n", "\n");
    assert_eq!(
        expected,
        observed,
        "{} differs from the Rust cases",
        path.display()
    );
}
