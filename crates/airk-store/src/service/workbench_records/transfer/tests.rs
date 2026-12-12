// SPDX-License-Identifier: Apache-2.0
//! Transfer conformance against independent fixtures and disposable databases.

use super::*;
use crate::service::workbench_records::tests::{bind_fixture, installation};
use serde_json::{Value, json};

const TRANSFER: &str = include_str!(
    "../../../../../airk-core/tests/fixtures/workbench_records/transfer-single-v3.json"
);
const CASES: &str = include_str!(
    "../../../../../airk-core/tests/fixtures/workbench_records/transfer-cases-v3.json"
);
const APPLY_AT: u64 = 1_796_150_200_000;

fn destination() -> Sha256Digest {
    Sha256Digest::from_bytes([0xa2; 32])
}

fn sender_scope(bundle: &Bundle) -> Result<ExportScope> {
    use airk_core::index_catalog::{PathScope, ScopeAtom};
    let root = "src_0000000000000000000000000000000c".parse()?;
    Ok(ExportScope {
        namespace: airk_core::identity::Incarnation::from_bytes([0xa1; 16]),
        members: vec![ExportMember {
            index: "idx_0000000000000000000000000000000a".parse()?,
            origin: bundle.manifest().origins[0].clone(),
            scope: vec![ScopeAtom {
                source_root_id: root,
                kind: PathScope::Subtree,
                path: String::new(),
            }],
        }],
    })
}

fn case(cases: &Value, name: &str) -> Value {
    cases["cases"]
        .as_array()
        .unwrap()
        .iter()
        .find(|case| case["case"] == name)
        .unwrap()
        .clone()
}

#[test]
fn transfer_store_layout_matches_retained_contract() {
    assert_eq!(
        FORMAT.schema,
        include_str!("../../../../tests/fixtures/workbench_records/import-store-v4.sql")
    );
}

const RECIPE_RECORDS: &str =
    include_str!("../../../../../airk-core/tests/fixtures/workbench_records/recipes-v1.jsonl");
const RECIPE_CASES: &str =
    include_str!("../../../../../airk-core/tests/fixtures/workbench_records/recipe-cases-v1.json");
const RECIPE_AT: u64 = 1_710_000_000_002;

fn recipe_bundle(changed_title: Option<&str>) -> Result<Bundle> {
    use airk_core::workbench_records::WorkRecord;

    let mut record: Value = serde_json::from_str(RECIPE_RECORDS.lines().nth(1).unwrap())?;
    if let Some(title) = changed_title {
        record["body"]["recipe"]["title"] = json!(title);
    }
    let record = WorkRecord::decode(&serde_json::to_vec(&record)?)?;
    let origin = Origin {
        origin_scope: Sha256Digest::from_bytes([0x51; 32]),
        workspace: "Recipe fixture".into(),
        index: "Fixture index".into(),
        roots: vec![],
    };
    let item = Item::from_record(origin.origin_scope, &record)?;
    Ok(Bundle::build(
        RECIPE_AT,
        vec![RecordClass::SavedQuery],
        vec![origin],
        vec![item],
    )?)
}

#[test]
fn recipe_archive_fences_capture_conflicts_and_duplicates() -> Result<()> {
    let (_owner, control) = installation();
    let mut repo = bind_fixture(&control);
    repo.clock = || Ok(RECIPE_AT);
    let cases: Value = serde_json::from_str(RECIPE_CASES)?;
    let outcomes = &cases["archive"];
    let bundle = recipe_bundle(None)?;
    let binding = ReviewBinding::new(&bundle, vec![RecordClass::SavedQuery], destination())?;
    let policy = ClassPolicy {
        capture: serde_json::from_value(outcomes["capture_refused"]["policy_capture"].clone())?,
        ..ClassPolicy::default_for(RecordClass::SavedQuery)
    };
    repo.set_policy(RecordClass::SavedQuery, policy)?;
    let refused = repo.apply_import(&bundle, &binding, destination())?;
    assert_eq!(
        serde_json::to_value(refused.items[0].outcome)?,
        outcomes["capture_refused"]["expected"]
    );
    assert!(repo.connect_archive(false)?.is_none());

    repo.set_policy(
        RecordClass::SavedQuery,
        ClassPolicy::default_for(RecordClass::SavedQuery),
    )?;
    let applied = repo.apply_import(&bundle, &binding, destination())?;
    assert_eq!(applied.items[0].outcome, Outcome::Imported);
    let duplicate = repo.apply_import(&bundle, &binding, destination())?;
    assert_eq!(
        serde_json::to_value(duplicate.items[0].outcome)?,
        outcomes["already_imported"]["expected"]
    );

    let conflict = &outcomes["identity_conflict"];
    let changed = recipe_bundle(conflict["changed_title"].as_str())?;
    let changed_binding =
        ReviewBinding::new(&changed, vec![RecordClass::SavedQuery], destination())?;
    assert_eq!(
        serde_json::to_value(
            repo.preview_import(&changed, &changed_binding, destination())?
                .items[0]
                .outcome
        )?,
        conflict["expected"]
    );
    let refusal = repo
        .apply_import(&changed, &changed_binding, destination())
        .unwrap_err();
    assert_eq!(refusal.to_string(), conflict["expected"]);
    let Lookup::Found(item) = repo.reopen_import(applied.items[0].key)? else {
        panic!("the accepted recipe must survive a conflicting import");
    };
    let original = bundle.items().next().unwrap().0;
    assert_eq!(item.item.bytes()?, original.bytes()?);
    Ok(())
}

#[test]
fn archive_refuses_retired_and_unknown_versions_without_changing_bytes() -> Result<()> {
    use super::super::UnsupportedStoreVersion;

    let retained = Bundle::decode(TRANSFER.as_bytes())?;
    let (item, facts) = retained
        .items()
        .find(|(_, f)| !f.witnesses.is_empty())
        .unwrap();
    let origin = retained
        .manifest()
        .origins
        .iter()
        .find(|origin| origin.origin_scope == item.key().origin_scope)
        .unwrap();
    let bundle = recipe_bundle(None)?;
    let binding = ReviewBinding::new(&bundle, vec![RecordClass::SavedQuery], destination())?;
    let (_owner, control) = installation();
    let mut repo = bind_fixture(&control);
    repo.clock = || Ok(RECIPE_AT);
    let dir = control.join(database::STORE_DIR);
    std::fs::create_dir(&dir)?;
    let path = dir.join(FORMAT.database);
    for (version, layout) in [
        (
            "airk.workbench.import-store/1",
            include_str!("../../../../tests/fixtures/workbench_records/import-store-v1.sql"),
        ),
        (
            "airk.workbench.import-store/2",
            include_str!("../../../../tests/fixtures/workbench_records/import-store-v2.sql"),
        ),
        (
            "airk.workbench.import-store/3",
            include_str!("../../../../tests/fixtures/workbench_records/import-store-v2.sql"),
        ),
        (
            "airk.workbench.import-store/999",
            include_str!("../../../../tests/fixtures/workbench_records/import-store-v2.sql"),
        ),
    ] {
        let db = Connection::open(&path)?;
        db.execute_batch(layout)?;
        db.execute("UPDATE wb_import_format SET version=?1", [version])?;
        let bytes = item.bytes()?;
        let digest = transfer::raw_digest(&bytes);
        db.execute(
            "INSERT INTO wb_import_origin VALUES(?1,?2,?3)",
            rusqlite::params![
                origin.origin_scope.to_string(),
                origin.workspace,
                origin.index
            ],
        )?;
        db.execute(
            "INSERT INTO wb_import_item VALUES(?1,'record',?2,?3,NULL,?4,?5)",
            rusqlite::params![
                origin.origin_scope.to_string(),
                item.key().id.to_string(),
                facts.class.code(),
                bytes,
                digest.as_bytes().as_slice()
            ],
        )?;
        drop(db);
        let before = std::fs::read(&path)?;
        for refusal in [
            repo.preview_import(&bundle, &binding, destination())
                .unwrap_err(),
            repo.reopen_import(item.key()).unwrap_err(),
            repo.apply_import(&bundle, &binding, destination())
                .unwrap_err(),
            repo.remove_import(item.key()).unwrap_err(),
            repo.export_scoped_archive(
                &sender_scope(&retained)?,
                origin.origin_scope,
                vec![facts.class],
            )
            .err()
            .expect("retired archive cannot re-export"),
        ] {
            assert!(
                refusal.is::<UnsupportedStoreVersion>(),
                "{version}: {refusal}"
            );
            assert_eq!(
                refusal.downcast_ref::<Refusal>(),
                Some(&Refusal::UnsupportedArchiveVersion)
            );
            assert!(
                refusal
                    .to_string()
                    .contains("airk.workbench.import-store/4")
            );
        }
        assert_eq!(std::fs::read(&path)?, before, "{version}");
        std::fs::remove_file(&path)?;
    }
    Ok(())
}

#[test]
fn transfer_v3_archive_round_trips_an_unbundled_portable_witness() -> Result<()> {
    let (_installation, control) = installation();
    let fixture = Bundle::decode(TRANSFER.as_bytes())?;
    let class = RecordClass::SelectedEvidence;
    let witness = "00000000000000000000000000000004".parse()?;
    let (record, _) = fixture
        .items()
        .find(|(_, facts)| facts.class == class && facts.witnesses == [witness])
        .expect("independent evidence fixture references the portable event");
    let origin = record.key().origin_scope;
    let bundle = Bundle::build(
        APPLY_AT,
        vec![class],
        fixture.manifest().origins.clone(),
        vec![record.clone()],
    )?;
    let review = ReviewBinding::new(&bundle, vec![class], destination())?;
    {
        let mut repo = bind_fixture(&control);
        repo.clock = || Ok(APPLY_AT);
        assert_eq!(
            repo.apply_import(&bundle, &review, destination())?.items[0].outcome,
            Outcome::Imported
        );
    }

    let mut reopened = bind_fixture(&control);
    reopened.clock = || Ok(APPLY_AT);
    let export = reopened.export_scoped_archive(&sender_scope(&bundle)?, origin, vec![class])?;
    assert_eq!(export.bundle.encode()?, bundle.encode()?);
    assert_eq!(export.unbundled_references.len(), 1);
    assert_eq!(export.unbundled_references[0].target.id, witness);
    Ok(())
}

#[test]
fn transfer_round_trip_reopens_excerpt_without_index_and_keeps_witness_unverified() -> Result<()> {
    let (_former, source) = installation();
    let (_latter, dest) = installation();
    let bundle = Bundle::decode(TRANSFER.as_bytes())?;
    let source_origin = bundle.manifest().origins[0].origin_scope;
    let mut sender = bind_fixture(&source);
    let mut receiver = bind_fixture(&dest);
    sender.clock = || Ok(APPLY_AT);
    receiver.clock = || Ok(APPLY_AT);
    let cases: Value = serde_json::from_str(CASES)?;
    let expected = case(&cases, "archive_without_source_index");
    let evidence: Key = serde_json::from_value(expected["item"].clone())?;
    let witness_case = case(&cases, "imported_digest_valid_output_assertion");
    let report: Key = serde_json::from_value(witness_case["report"].clone())?;
    let binding = ReviewBinding::new(&bundle, bundle.manifest().classes.clone(), destination())?;
    let preview = sender.preview_import(&bundle, &binding, destination())?;
    assert!(!source.join("workbench-records").exists());
    assert_eq!(preview.items.len(), 8);
    assert_eq!(
        preview
            .items
            .iter()
            .filter(|item| item.outcome == Outcome::CaptureRefused)
            .count(),
        2
    );
    sender.apply_import(&bundle, &binding, destination())?;

    let export = sender.export_scoped_archive(
        &sender_scope(&bundle)?,
        source_origin,
        bundle.manifest().classes.clone(),
    )?;
    let reencoded = export.bundle.encode()?;
    let imported = Bundle::decode(&reencoded)?;
    let binding = ReviewBinding::new(
        &imported,
        imported.manifest().classes.clone(),
        destination(),
    )?;
    let apply = receiver.apply_import(&imported, &binding, destination())?;
    assert!(
        apply
            .items
            .iter()
            .all(|item| item.outcome == Outcome::Imported)
    );
    drop(receiver);
    let mut receiver = bind_fixture(&dest);
    receiver.clock = || Ok(APPLY_AT);
    let Lookup::Found(excerpt) = receiver.reopen_import(evidence)? else {
        panic!("expected retained excerpt")
    };
    let payload: Value = serde_json::from_str(excerpt.item.payload().get())?;
    assert_eq!(payload["body"]["excerpt"], cases["archive_excerpt"]);
    let resolved = serde_json::to_value(excerpt.locators)?;
    assert_eq!(
        resolved[0]["resolution"]["status"],
        expected["expected"]["locator"]
    );
    assert_eq!(
        resolved[0]["resolution"]["source_reason"],
        expected["expected"]["source_reason"]
    );
    let Lookup::Found(report) = receiver.reopen_import(report)? else {
        panic!("expected report")
    };
    let linked: Vec<_> = report
        .references
        .iter()
        .flat_map(|link| &link.witnesses)
        .collect();
    let witness: Key = serde_json::from_value(witness_case["witness"].clone())?;
    let expected = &witness_case["expected"];
    assert!(!linked.is_empty());
    for actual in linked {
        let value = serde_json::to_value(actual)?;
        assert_eq!(actual.id, witness.id);
        assert_eq!(value["status"], expected["archived_status"]);
        assert_eq!(value["witness"]["kind"], expected["archived_witness"]);
        assert_eq!(value["reported_output"], expected["reported_outcome"]);
        assert_eq!(
            value["witness_verification"],
            expected["witness_verification"]
        );
    }

    let mut altered = reencoded;
    let at = altered
        .windows(7)
        .position(|slice| slice == b"archive")
        .unwrap();
    altered[at] = b'A';
    assert!(matches!(
        Bundle::decode(&altered),
        Err(Refusal::ManifestMismatch)
    ));
    Ok(())
}

#[test]
fn transfer_partial_failure_rolls_back_and_retry_deduplicates_scoped_ids() -> Result<()> {
    let (_installation, dest) = installation();
    let bundle = Bundle::decode(TRANSFER.as_bytes())?;
    let mut receiver = bind_fixture(&dest);
    receiver.clock = || Ok(APPLY_AT);
    let binding = ReviewBinding::new(&bundle, vec![RecordClass::SelectedEvidence], destination())?;
    let mut tentative = 0;
    let interrupted = receiver.apply_import_with(&bundle, &binding, destination(), || {
        tentative += 1;
        anyhow::bail!("interrupted after first tentative insert")
    });
    assert_eq!(tentative, 1);
    assert!(
        interrupted
            .unwrap_err()
            .to_string()
            .contains("interrupted after first tentative insert")
    );
    let (db, _pin) = receiver.connect_archive(false)?.unwrap();
    for table in ["wb_import_item", "wb_import_root", "wb_import_origin"] {
        let count: i64 =
            db.query_row(&format!("SELECT count(*) FROM {table}"), [], |r| r.get(0))?;
        assert_eq!(count, 0, "{table}");
    }
    drop(db);
    let applied = receiver.apply_import(&bundle, &binding, destination())?;
    let keys: Vec<_> = applied
        .items
        .into_iter()
        .filter(|item| item.outcome == Outcome::Imported)
        .map(|item| item.key)
        .collect();
    assert_eq!(keys.len(), 2);
    assert_eq!(keys[0].id, keys[1].id);
    assert_ne!(keys[0].origin_scope, keys[1].origin_scope);
    assert_eq!(
        receiver
            .apply_import(&bundle, &binding, destination())?
            .items
            .into_iter()
            .filter(|item| item.outcome == Outcome::AlreadyImported)
            .count(),
        2
    );
    assert!(receiver.remove_import(keys[0])?);
    let outcomes = receiver.apply_import(&bundle, &binding, destination())?;
    assert_eq!(
        outcomes
            .items
            .iter()
            .find(|item| item.key == keys[0])
            .unwrap()
            .outcome,
        Outcome::Removed
    );
    assert_eq!(
        outcomes
            .items
            .iter()
            .find(|item| item.key == keys[1])
            .unwrap()
            .outcome,
        Outcome::AlreadyImported
    );
    Ok(())
}

#[test]
fn transfer_outline_export_contains_no_private_conversation_bytes() -> Result<()> {
    let (_installation, source) = installation();
    let bundle = Bundle::decode(TRANSFER.as_bytes())?;
    let mut repo = bind_fixture(&source);
    repo.clock = || Ok(APPLY_AT);
    let mut policy = ClassPolicy::default_for(RecordClass::Conversation);
    policy.capture = Some(Capture::FullText);
    repo.set_policy(RecordClass::Conversation, policy)?;
    let origin = bundle.manifest().origins[0].origin_scope;
    let classes = vec![RecordClass::Conversation];
    let binding = ReviewBinding::new(&bundle, classes.clone(), destination())?;
    repo.apply_import(&bundle, &binding, destination())?;
    let full = repo.export_scoped_archive(&sender_scope(&bundle)?, origin, classes.clone())?;
    assert_eq!(full.bundle.items().count(), 2);
    repo.set_policy(
        RecordClass::Conversation,
        ClassPolicy::default_for(RecordClass::Conversation),
    )?;
    assert!(repo.check_export_delivery(&full).is_err());
    let outline = repo.export_scoped_archive(&sender_scope(&bundle)?, origin, classes)?;
    assert_eq!(outline.omissions.len(), 1);
    assert_eq!(outline.omissions[0].reason, OmissionReason::CaptureExcluded);
    assert_eq!(outline.bundle.items().count(), 1);
    let value: Value = serde_json::from_slice(&outline.bundle.encode()?)?;
    let turn = &value["items"][0]["payload"]["body"]["conversation"]["turns"][0];
    for pointer in [
        "/prompt",
        "/reply",
        "/sent_packet/attachment",
        "/sent_packet/attachment_sha256",
    ] {
        assert_eq!(turn.pointer(pointer), Some(&Value::Null));
    }
    assert_eq!(
        repo.apply_import(&bundle, &binding, destination())?
            .items
            .iter()
            .find(|item| item.capture == Some(Capture::FullText)
                && item.class == RecordClass::Conversation)
            .unwrap()
            .outcome,
        Outcome::CaptureRefused
    );
    Ok(())
}

#[test]
fn transfer_refuses_predecessor_unknown_or_changed_manifest() {
    assert!(matches!(
        Bundle::decode(b"SQLite format 3\x00"),
        Err(Refusal::BundleUnrecognized)
    ));
    let unknown = TRANSFER.replacen("airk.workbench.transfer/3", "airk.workbench.transfer/2", 1);
    assert!(matches!(
        Bundle::decode(unknown.as_bytes()),
        Err(Refusal::UnsupportedBundleVersion)
    ));
    let changed = TRANSFER.replacen("Release QA", "Release QB", 1);
    assert!(matches!(
        Bundle::decode(changed.as_bytes()),
        Err(Refusal::ManifestMismatch)
    ));
    // A duplicate object field is refused even when its values are identical.
    let duplicate = TRANSFER.replacen(
        r#""workspace":"Release QA""#,
        r#""workspace":"Release QA","workspace":"Release QA""#,
        1,
    );
    assert!(matches!(
        Bundle::decode(duplicate.as_bytes()),
        Err(Refusal::BundleMalformed)
    ));
    assert_eq!(json!(Outcome::AlreadyImported), "already_imported");
}

#[test]
fn transfer_report_reopens_local_witness_and_browser_exports_only_explicit_snapshot() -> Result<()>
{
    use crate::service::workbench_records::{RecordScope, WriteResult, rows as native};
    use airk_core::workbench_records::{
        RecordBody, RecordDraft, RetentionMode, TrailEvent, WorkRecord,
    };
    const RECORDS: &str = include_str!(
        "../../../../../airk-core/tests/fixtures/workbench_records/change-report-v1.jsonl"
    );
    const NOTE: &str =
        include_str!("../../../../../airk-core/tests/fixtures/workbench_records/record-v1.jsonl");
    const EVENTS: &str = include_str!(
        "../../../../../airk-core/tests/fixtures/workbench_records/trail-event-v1.jsonl"
    );
    let cases: Value = serde_json::from_str(CASES)?;
    let (_installation, control) = installation();
    let mut repo = bind_fixture(&control);
    repo.clock = || Ok(1_796_150_000_000);
    let mut records: Vec<_> = RECORDS
        .lines()
        .map(|line| WorkRecord::decode(line.as_bytes()))
        .collect::<Result<_, _>>()?;
    let report = records.pop().unwrap();
    let scope = RecordScope::new(
        report.index_id,
        ["src_0000000000000000000000000000000c".parse()?],
    );
    let draft = || RecordDraft {
        id: report.id,
        index_id: report.index_id,
        body: report.body.clone(),
    };
    assert!(repo.save_record(&scope, draft()).is_err());
    let mut policy = ClassPolicy::default_for(RecordClass::ChangeReport);
    policy.retention = RetentionMode::UntilRemoved;
    repo.set_policy(RecordClass::ChangeReport, policy)?;
    repo.write(|db, _| {
        native::insert_record(
            db,
            &WorkRecord::decode(NOTE.lines().next().unwrap().as_bytes())?,
        )?;
        for record in &records {
            native::insert_record(db, record)?;
        }
        let event = TrailEvent::decode(EVENTS.lines().last().unwrap().as_bytes())?;
        for expected in 1..=event.sequence {
            assert_eq!(
                native::next_sequence(db, event.index_id, event.session_id)?,
                expected
            );
        }
        native::insert_event(db, &event)?;
        Ok(())
    })?;
    assert!(matches!(
        repo.save_record(&scope, draft())?,
        WriteResult::Accepted(_)
    ));
    let Lookup::Found(saved) = repo.reopen_report(&scope, report.id)? else {
        panic!("expected report")
    };
    assert_eq!(saved.report, report);
    let line = RECORDS.lines().last().unwrap().as_bytes();
    assert_eq!(
        airk_core::workbench_records::payload_digest(
            airk_core::workbench_records::RECORD_SCHEMA,
            line
        )
        .to_string(),
        cases["report_digest"]
    );
    let saved_witnesses: Vec<_> = saved
        .references
        .iter()
        .flat_map(|link| &link.witnesses)
        .collect();
    assert!(!saved_witnesses.is_empty());
    assert!(
        saved_witnesses
            .iter()
            .all(|witness| witness.witness_verification == WitnessVerification::LocalAdmitted)
    );

    let previews = repo.browser_transfer_preview(&scope, RecordClass::ChangeReport)?;
    assert_eq!(previews.len(), 1);
    let summary = serde_json::to_string(&previews)?;
    let RecordBody::ChangeReport { requested, .. } = &report.body else {
        panic!("expected change report")
    };
    assert!(!summary.contains(&requested[0].text));
    assert!(
        repo.browser_transfer_preview(&scope, RecordClass::Conversation)
            .is_err()
    );
    let namespace = "a1a1a1a1a1a1a1a1a1a1a1a1a1a1a1a1".parse()?;
    let origin = native_origin(
        namespace,
        report.index_id,
        "Release QA".into(),
        "Documentation".into(),
        [(
            "src_0000000000000000000000000000000c".parse()?,
            "Repository".into(),
        )],
    )?;
    assert!(
        repo.browser_transfer_detail(
            &scope,
            origin.clone(),
            RecordClass::ChangeReport,
            report.id,
            destination()
        )
        .is_err()
    );
    let download = repo.browser_transfer_detail(
        &scope,
        origin,
        RecordClass::ChangeReport,
        report.id,
        previews[0].snapshot,
    )?;
    assert_eq!(download.items().count(), 1);
    assert_eq!(download.items().next().unwrap().0.key().id, report.id);

    repo.clock = || Ok(1_803_926_000_000);
    let Lookup::Found(saved) = repo.reopen_report(&scope, report.id)? else {
        panic!("expected retained report")
    };
    assert!(
        saved
            .references
            .iter()
            .any(|link| link.status == LinkStatus::Expired)
    );
    assert!(
        saved
            .references
            .iter()
            .filter(|link| link.status == LinkStatus::Expired)
            .all(|link| link.witnesses.is_empty())
    );
    Ok(())
}
