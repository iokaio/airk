// SPDX-License-Identifier: Apache-2.0
//! The shared read types against hand-written cases. No expected value is
//! produced from the types: an accepted case must survive a round trip
//! unchanged, and a refused case must not decode at all.

use airk_core::{
    evidence_report::{CoverageState, EvidenceCitation, ReadStatus},
    location_selection::{Location, LocationMode, LocationRequest, LocationSet},
    project_profile::{
        Claim, ClaimBasis, ClaimGap, ProfileFocus, Property, Relation, RelationshipFocus,
        SubjectKind,
    },
    repository_boundaries::{
        BoundaryGapReason, BoundaryLimit, RepositoryEvidence, SourceBoundaries,
    },
    result_page::{HitKind, MatchMode, ResultCategory, ResultFilters, ResultOrder, ResultTotal},
};
use anyhow::{Context, Result, bail, ensure};
use serde::{Serialize, de::DeserializeOwned};
use serde_json::{Map, Value, json};

fn round_trip<T: DeserializeOwned + Serialize>(value: &Value) -> Result<Value> {
    // Through text, as a transport delivers it.
    let decoded: T = serde_json::from_str(&value.to_string())?;
    Ok(serde_json::to_value(decoded)?)
}

fn decode(kind: &str, value: &Value) -> Result<Value> {
    match kind {
        "location" => round_trip::<Location>(value),
        "location_request" => round_trip::<LocationRequest>(value),
        "location_set" => round_trip::<LocationSet>(value),
        "source_boundaries" => round_trip::<SourceBoundaries>(value),
        "result_filters" => round_trip::<ResultFilters>(value),
        "result_total" => round_trip::<ResultTotal>(value),
        "read_status" => round_trip::<ReadStatus>(value),
        "citation" => round_trip::<EvidenceCitation>(value),
        "claim" => round_trip::<Claim>(value),
        other => bail!("no shared type is named {other}"),
    }
}

/// `types` lists every type the file must both accept and refuse.
fn check(document: &str, types: &[&str]) -> Result<()> {
    let document: Value = serde_json::from_str(document)?;
    for (list, accepted) in [("accept", true), ("refuse", false)] {
        let cases = document[list].as_array().context("missing case list")?;
        for kind in types {
            ensure!(
                cases.iter().any(|case| case["type"] == json!(kind)),
                "{list} has no {kind} case"
            );
        }
        for case in cases {
            let kind = case["type"].as_str().context("case has no type")?;
            let name = case["case"].as_str().context("case has no name")?;
            ensure!(types.contains(&kind), "unexpected type {kind}");
            match (accepted, decode(kind, &case["value"])) {
                (true, Ok(encoded)) => assert_eq!(encoded, case["value"], "{kind}: {name}"),
                (true, Err(error)) => bail!("{kind}: {name}: {error:#}"),
                (false, Ok(_)) => bail!("{kind}: {name}: was accepted"),
                (false, Err(_)) => {}
            }
        }
    }
    Ok(())
}

#[test]
fn locations_are_literal_and_an_empty_list_is_not_the_base() -> Result<()> {
    check(
        include_str!("fixtures/read_contract/locations.json"),
        &["location", "location_request", "location_set"],
    )?;
    let absent: LocationRequest = serde_json::from_value(json!({}))?;
    assert_eq!(absent.include, None);
    Ok(())
}

#[test]
fn boundaries_keep_localized_and_unlocalized_gaps_apart() -> Result<()> {
    check(
        include_str!("fixtures/read_contract/boundaries.json"),
        &["source_boundaries"],
    )
}

#[test]
fn filters_and_totals_are_closed() -> Result<()> {
    check(
        include_str!("fixtures/read_contract/results.json"),
        &["result_filters", "result_total"],
    )
}

#[test]
fn coverage_agrees_with_its_gaps_and_a_restricted_gap_says_nothing_more() -> Result<()> {
    check(
        include_str!("fixtures/read_contract/evidence.json"),
        &["read_status", "citation"],
    )
}

#[test]
fn a_gap_list_holds_at_most_256_distinct_gaps() {
    let status = |gaps: u64| {
        let gaps: Vec<_> = (1..=gaps)
            .map(|files| {
                json!({"reason": "extraction_failed", "files": files,
                    "index_id": "idx_11111111111111111111111111111111"})
            })
            .collect();
        round_trip::<ReadStatus>(&json!({"scope": "folder:Exporter", "members": [],
            "selection": {"include": []}, "coverage": "partial", "coverage_gaps": gaps}))
    };
    assert!(status(256).is_ok());
    assert!(status(257).is_err());
}

#[test]
fn a_claim_shows_what_its_basis_requires() -> Result<()> {
    check(
        include_str!("fixtures/read_contract/claims.json"),
        &["claim"],
    )
}

/// The decoder's own list of legal words, taken from its refusal.
fn words<T: DeserializeOwned + Serialize>(expected: &Value) -> Result<()> {
    let expected: Vec<String> = serde_json::from_value(expected.clone())?;
    for word in &expected {
        assert_eq!(round_trip::<T>(&json!(word))?, json!(word));
    }
    let Err(refusal) = round_trip::<T>(&json!("no_such_word")) else {
        bail!("an unknown word was accepted");
    };
    let refusal = refusal.to_string();
    let listed: Vec<_> = refusal.split('`').skip(1).step_by(2).skip(1).collect();
    assert_eq!(listed, expected);
    Ok(())
}

#[test]
fn every_vocabulary_is_exactly_the_reviewed_one() -> Result<()> {
    let mut document: Map<String, Value> =
        serde_json::from_str(include_str!("fixtures/read_contract/vocabulary.json"))?;
    let mut take = |name: &str| document.remove(name).with_context(|| name.to_owned());
    words::<LocationMode>(&take("location_mode")?)?;
    words::<RepositoryEvidence>(&take("repository_evidence")?)?;
    words::<BoundaryGapReason>(&take("boundary_gap_reason")?)?;
    words::<BoundaryLimit>(&take("boundary_limit")?)?;
    words::<MatchMode>(&take("match_mode")?)?;
    words::<HitKind>(&take("hit_kind")?)?;
    words::<ResultCategory>(&take("result_category")?)?;
    words::<ResultOrder>(&take("result_order")?)?;
    words::<CoverageState>(&take("coverage_state")?)?;
    words::<ProfileFocus>(&take("profile_focus")?)?;
    words::<RelationshipFocus>(&take("relationship_focus")?)?;
    words::<SubjectKind>(&take("subject_kind")?)?;
    words::<ClaimBasis>(&take("claim_basis")?)?;
    words::<Property>(&take("property")?)?;
    words::<Relation>(&take("relation")?)?;
    words::<ClaimGap>(&take("claim_gap")?)?;
    assert!(document.is_empty(), "unread vocabulary: {document:?}");
    Ok(())
}
