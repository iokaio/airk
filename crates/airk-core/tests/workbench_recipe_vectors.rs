// SPDX-License-Identifier: Apache-2.0
//! Retained record and transfer behavior for Workbench recipe classes.

use airk_core::{
    identity::Sha256Digest,
    workbench_records::{
        Capture, RecordBody, RecordClass, RecordDraft, RetentionMode, WorkRecord,
        require_unique_json_keys,
        transfer::{Bundle, Item, Origin},
    },
};
use anyhow::Result;
use serde_json::{Value, json};
use std::str::FromStr;

const RECORDS: &str = include_str!("fixtures/workbench_records/recipes-v1.jsonl");
const CASES: &str = include_str!("fixtures/workbench_records/recipe-cases-v1.json");

#[test]
fn recipe_records_keep_exact_inputs_across_bundle_validation() -> Result<()> {
    let source: Vec<_> = RECORDS
        .lines()
        .map(|line| WorkRecord::decode(line.as_bytes()))
        .collect::<Result<_, _>>()?;
    assert_eq!(source.len(), 2);
    let classes = vec![RecordClass::ReusableReadPlan, RecordClass::SavedQuery];
    assert_eq!(
        source
            .iter()
            .map(|row| row.body.class())
            .collect::<Vec<_>>(),
        classes
    );
    let scope = Sha256Digest::from_str(&"51".repeat(32))?;
    let origin = Origin {
        origin_scope: scope,
        workspace: "Recipe fixture".into(),
        index: "Fixture index".into(),
        roots: vec![],
    };
    let items = source
        .iter()
        .map(|row| Item::from_record(scope, row))
        .collect::<Result<_, _>>()?;
    let bundle = Bundle::build(1710000000002, classes.clone(), vec![origin], items)?;
    let bytes = bundle.encode()?;
    let text = std::str::from_utf8(&bytes)?;
    let cases: Value = serde_json::from_str(CASES)?;
    for case in cases["bundles"].as_array().unwrap() {
        let from = case["from"].as_str().unwrap();
        assert_eq!(text.matches(from).count(), 1, "{}", case["case"]);
        let invalid = text.replacen(from, case["to"].as_str().unwrap(), 1);
        let Err(refusal) = Bundle::decode(invalid.as_bytes()) else {
            panic!("accepted invalid bundle ({})", case["case"]);
        };
        assert_eq!(refusal.code(), case["refusal"], "{}", case["case"]);
    }
    let round_trip = Bundle::decode(&bytes)?;
    assert_eq!(round_trip.encode()?, bytes);
    assert_eq!(round_trip.manifest().classes, classes);
    for ((item, facts), source) in round_trip.items().zip(source) {
        assert_eq!(facts.class, source.body.class());
        assert_eq!(facts.capture, Some(Capture::FullText));
        assert!(facts.locators.is_empty() && facts.references.is_empty());
        let item = serde_json::to_value(item)?;
        let expected = serde_json::to_value(source)?;
        assert_eq!(item["payload"]["body"], expected["body"]);
        assert_eq!(item["payload"]["retention"], expected["retention"]);
    }
    assert!(
        Bundle::decode(&vec![
            b' ';
            airk_core::workbench_records::transfer::MAX_BYTES + 1
        ])
        .is_err()
    );
    Ok(())
}

#[test]
fn recipe_records_refuse_scope_and_stale_selectors_and_apply_outline_capture() -> Result<()> {
    let records: Vec<Value> = RECORDS
        .lines()
        .map(serde_json::from_str)
        .collect::<Result<_, _>>()?;
    let cases: Value = serde_json::from_str(CASES)?;
    assert_eq!(cases["schema"], "airk.workbench.recipe-cases/1");
    for case in cases["records"].as_array().unwrap() {
        let mut record = records
            .iter()
            .find(|record| record["body"]["class"] == case["record"])
            .unwrap()
            .clone();
        let path = case["path"].as_str().unwrap();
        let value = match case["repeat_ascii_bytes"].as_u64() {
            Some(len) => json!("x".repeat(usize::try_from(len)?)),
            None => case["value"].clone(),
        };
        if let Some(field) = record.pointer_mut(path) {
            *field = value;
        } else {
            let (parent, key) = path.rsplit_once('/').unwrap();
            record
                .pointer_mut(parent)
                .unwrap()
                .as_object_mut()
                .unwrap()
                .insert(key.into(), value);
        }
        assert_eq!(
            WorkRecord::decode(&serde_json::to_vec(&record)?)
                .unwrap_err()
                .code(),
            case["refusal"],
            "{}",
            case["case"]
        );
    }
    assert!(require_unique_json_keys(br#"{"query":"exact","query":"other"}"#).is_err());

    let search = WorkRecord::decode(RECORDS.lines().nth(1).unwrap().as_bytes())?;
    assert!(matches!(search.body, RecordBody::SavedQuery { .. }));
    let draft = RecordDraft {
        id: search.id,
        index_id: search.index_id,
        body: search.body,
    };
    let outline = WorkRecord::stamp(
        draft.clone(),
        1710000000000,
        RetentionMode::Days90,
        Some(Capture::Outline),
    )?;
    assert!(outline.matches_retry(draft, Some(Capture::FullText)));
    let body = serde_json::to_value(outline)?["body"].clone();
    assert_eq!(body["recipe"]["capture"], "outline");
    assert!(body["recipe"]["inputs"].is_null());
    Ok(())
}
