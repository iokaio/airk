// SPDX-License-Identifier: Apache-2.0
//! Native transfer and archive regressions on disposable Workbench state.

use super::*;
use crate::service::workbench_records::{
    rows as native,
    tests::{FixtureRepository, bind_fixture, installation},
};
use airk_core::{
    identity::Incarnation,
    index_catalog::{IndexId, PathScope, ScopeAtom, SourceRootId},
    workbench_records::{
        ActivityState, ExcerptState, RecordBody, RecordDraft, RetentionMode, SourceLocator,
        TrailEvent, WitnessReference, WorkRecord, payload_digest,
    },
};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

const COMPLETE: &str =
    include_str!("../../../../../airk-core/tests/fixtures/workbench_records/transfer-v3.json");
const PARTIAL: &str = include_str!(
    "../../../../../airk-core/tests/fixtures/workbench_records/transfer-v3-partial.json"
);
const NOW: u64 = 1_796_150_200_000;
const OWNER: &str = "3bee6e20c7ea901de56a8eae94085fe698b3a2899165d7bc3ac80f020e192df4";
const FOREIGN: &str = "b0948bfe33c4f1641d079bdb80b317aa58c8e114c56a8d2716f3e8349b95141f";

fn test_export_scope(full: bool) -> Result<ExportScope> {
    let fixture: Value = serde_json::from_str(COMPLETE)?;
    let mut members = Vec::new();
    for (position, id) in [10, 11]
        .into_iter()
        .enumerate()
        .take(if full { 2 } else { 1 })
    {
        let index: IndexId = format!("idx_{id:032x}").parse()?;
        let root: SourceRootId = format!("src_{:032x}", id + 2).parse()?;
        members.push(ExportMember {
            index,
            origin: serde_json::from_value(fixture["manifest"]["origins"][position].clone())?,
            scope: vec![ScopeAtom {
                source_root_id: root,
                kind: PathScope::Subtree,
                path: "docs".into(),
            }],
        });
    }
    Ok(ExportScope {
        namespace: Incarnation::from_bytes([0xa1; 16]),
        members,
    })
}

fn native_fixture(repo: &FixtureRepository) -> Result<WorkRecord> {
    let fixture: Value = serde_json::from_str(COMPLETE)?;
    let as_native = |item: &Value| {
        let mut row = item["payload"].as_object().unwrap().clone();
        row.extend([
            ("schema".into(), item["source_schema"].clone()),
            ("id".into(), item["id"].clone()),
            (
                "index_id".into(),
                json!("idx_0000000000000000000000000000000a"),
            ),
        ]);
        Value::Object(row)
    };
    let convert = |locator: &mut Value| {
        let fields = locator.as_object_mut().unwrap();
        let remote = fields.remove("origin_scope") == Some(json!(FOREIGN));
        fields.remove("root_scope");
        let index = if remote { 11 } else { 10 };
        fields.insert("index_id".into(), json!(format!("idx_{index:032x}")));
        fields.insert(
            "source_root_id".into(),
            json!(format!("src_{:032x}", index + 2)),
        );
    };
    let mut note = as_native(&fixture["items"][0]);
    for reference in note["body"]["references"].as_array_mut().unwrap() {
        convert(&mut reference["locator"]);
    }
    let note = WorkRecord::decode_project_disposition(&serde_json::to_vec(&note)?)?;
    let mut trail = as_native(&fixture["items"][2]);
    convert(&mut trail["event"]["output"]);
    let trail = TrailEvent::decode_project(&serde_json::to_vec(&trail)?)?;
    let (db, _pin) = repo.connect(true)?.unwrap();
    db.execute(
        "INSERT INTO wb_sequence_head (index_id,session_id,last_sequence) VALUES (?1,?2,?3)",
        rusqlite::params![
            trail.index_id.to_string(),
            trail.session_id.to_string(),
            i64::try_from(trail.sequence)?
        ],
    )?;
    native::insert_record(&db, &note)?;
    native::insert_event(&db, &trail)?;
    Ok(note)
}

#[test]
fn retained_v1_review_note_reopens_and_exports_its_original_citation() -> Result<()> {
    use crate::service::workbench_records::RecordScope;
    use airk_core::workbench_records::RECORD_SCHEMA;

    let payload =
        include_str!("../../../../../airk-core/tests/fixtures/workbench_records/record-v1.jsonl")
            .lines()
            .next()
            .context("retained review note")?;
    let row = WorkRecord::decode(payload.as_bytes())?;
    let digest = payload_digest(RECORD_SCHEMA, payload.as_bytes());
    let (_temp, control) = installation();
    {
        let writer = bind_fixture(&control);
        let (db, _pin) = writer.connect(true)?.context("fixture record store")?;
        db.execute(
            "INSERT INTO wb_record (index_id,id,class,payload_json,payload_sha256) VALUES (?1,?2,'review_note',?3,?4)",
            rusqlite::params![
                row.index_id.to_string(),
                row.id.to_string(),
                payload.as_bytes(),
                digest.as_bytes().as_slice()
            ],
        )?;
    }

    let mut reader = bind_fixture(&control);
    reader.clock = || Ok(NOW);
    let mut scope = test_export_scope(false)?;
    let root = scope.members[0].scope[0].source_root_id;
    let Lookup::Found(reopened) =
        reader.read_record(&RecordScope::new(row.index_id, [root]), row.id)?
    else {
        anyhow::bail!("retained review note was not found");
    };
    let mut expected: Value = serde_json::from_str(payload)?;
    assert_eq!(serde_json::to_value(reopened)?, expected);

    let classes = vec![RecordClass::ReviewNote];
    let exported = reader.export_scoped(&scope, classes.clone(), None)?;
    let decoded = Bundle::decode(&exported.bundle.encode()?)?;
    let mut items = decoded.items();
    let (item, _) = items.next().context("one exported review note")?;
    assert!(items.next().is_none());
    assert!(decoded.omissions().is_empty());

    let fields = expected.as_object_mut().context("retained row fields")?;
    let schema = fields.remove("schema").context("retained row schema")?;
    let id = fields.remove("id").context("retained record ID")?;
    fields.remove("index_id");
    let locator = expected["body"]["references"][0]["locator"]
        .as_object_mut()
        .context("retained citation")?;
    locator.remove("index_id");
    locator.remove("source_root_id");
    locator.insert(
        "root_scope".into(),
        json!(scope.members[0].origin.roots[0].root_scope),
    );
    assert_eq!(
        serde_json::from_slice::<Value>(&item.bytes()?)?,
        json!({"origin_scope":OWNER, "kind":"record", "id":id,
               "source_schema":schema, "payload":expected})
    );

    scope.members[0].scope[0].path = "other".into();
    let withheld = reader.export_scoped(&scope, classes, None)?;
    assert!(withheld.bundle.items().next().is_none());
    assert_eq!(
        serde_json::to_value(withheld.bundle.omissions())?,
        json!([{"origin_scope":OWNER, "kind":"record", "id":id, "class":"review_note",
                "citations":[{"ordinal":0,"reason":"outside_scope"}]}])
    );
    Ok(())
}

fn classes() -> Vec<RecordClass> {
    vec![RecordClass::Activity, RecordClass::ReviewNote]
}

const CASE_WITNESS: &str = "00000000000000000000000000000015";
const REFUSED_MCP: &str = "41414141414141414141414141414141";
const COMPLETED_MCP: &str = "44444444444444444444444444444444";
const MULTI_INDEX_MCP: &str = "45454545454545454545454545454545";
const PUBLIC_WITNESS: &str = "46464646464646464646464646464646";

fn public_witness(index: IndexId) -> Value {
    json!({
        "schema": "airk.workbench.trail-event/1",
        "id": PUBLIC_WITNESS, "index_id": index, "session_id": PUBLIC_WITNESS,
        "turn_id": null, "sequence": 1, "observed_at_ms": NOW, "saved_at_ms": NOW,
        "witness": {"kind": "workbench_host", "client": null, "observation_id": null},
        "status": "observed", "capture": "outline", "publication": null,
        "gaps": [{"kind": "revision_unavailable", "count": null}],
        "retention": {"mode": "until_removed", "expires_at_ms": null},
        "event": {"kind": "gap"}
    })
}

fn mcp_witness(
    id: &str,
    indexes: &[IndexId],
    citations: &[&SourceLocator],
    outcome: Value,
) -> Value {
    let members: Vec<_> = indexes
        .iter()
        .map(|index| json!({"index_id": index, "state": "unpublished", "publication": null}))
        .collect();
    json!({
        "schema": "airk.workbench.trail-event/4",
        "id": id, "index_id": indexes[0], "session_id": id,
        "turn_id": "43434343434343434343434343434343",
        "sequence": 1, "observed_at_ms": NOW, "saved_at_ms": NOW,
        "witness": {"kind": "workbench_host", "client": "claude_code", "observation_id": id},
        "status": "observed", "capture": "outline", "publication": null,
        "gaps": [{"kind": "revision_unavailable", "count": null}],
        "retention": {"mode": "until_removed", "expires_at_ms": null},
        "event": {
            "kind": "mcp_read", "tool": "read_work",
            "arguments_sha256": "ab".repeat(32), "scope_identity": "bc".repeat(32),
            "catalog_revision": 1, "result_sha256": "cd".repeat(32),
            "publications": {
                "authority": "de".repeat(32),
                "observed_from_unix_ms": NOW, "observed_to_unix_ms": NOW, "members": members
            },
            "citations": citations, "outcome": outcome
        }
    })
}

fn insert_trail_fixture(db: &Connection, event: &[u8]) -> Result<TrailEvent> {
    let event = TrailEvent::decode_project(event)?;
    db.execute(
        "INSERT INTO wb_sequence_head (index_id,session_id,last_sequence) VALUES (?1,?2,1)",
        rusqlite::params![event.index_id.to_string(), event.session_id.to_string()],
    )?;
    native::insert_event(db, &event)?;
    Ok(event)
}

#[test]
fn workbench_transfer_v3_private_witnesses_leave_no_export_trace() -> Result<()> {
    let (_temp, control) = installation();
    let mut repo = bind_fixture(&control);
    repo.clock = || Ok(NOW);
    let project = test_export_scope(true)?;
    let narrow = test_export_scope(false)?;
    let member = &project.members[0];
    let indexes = [member.index, project.members[1].index];
    let note = native_fixture(&repo)?;
    let citations: Vec<_> = note
        .body
        .references()
        .into_iter()
        .filter_map(|reference| reference.locator.as_ref())
        .collect();
    let private_ids = [CASE_WITNESS, REFUSED_MCP, COMPLETED_MCP, MULTI_INDEX_MCP];
    let references: Vec<WitnessReference> = private_ids
        .into_iter()
        .chain([PUBLIC_WITNESS])
        .map(|id| {
            Ok(WitnessReference {
                event_id: id.parse()?,
            })
        })
        .collect::<Result<_>>()?;
    let activity = WorkRecord::stamp(
        RecordDraft {
            id: "47474747474747474747474747474747".parse()?,
            index_id: member.index,
            body: RecordBody::Activity {
                session_id: PUBLIC_WITNESS.parse()?,
                through_sequence: 1,
                state: ActivityState::Observed,
                witnesses: references.clone(),
            },
        },
        NOW,
        RetentionMode::UntilRemoved,
        None,
    )?;
    let evidence = WorkRecord::stamp(
        RecordDraft {
            id: "48484848484848484848484848484848".parse()?,
            index_id: member.index,
            body: RecordBody::SelectedEvidence {
                source: citations[0].clone(),
                excerpt: None,
                excerpt_state: ExcerptState::LocationOnly,
                witnesses: references,
            },
        },
        NOW,
        RetentionMode::UntilRemoved,
        None,
    )?;
    let (mut db, _pin) = repo.connect(true)?.unwrap();
    let tx = db.transaction()?;
    insert_trail_fixture(&tx, &serde_json::to_vec(&public_witness(member.index))?)?;
    native::insert_record(&tx, &activity)?;
    native::insert_record(&tx, &evidence)?;
    // Fixture totals are 510 complete entries and two refused foreign rows.
    for number in 1_000..1_507u32 {
        let mut filler = activity.clone();
        filler.id = format!("{number:032x}").parse()?;
        let RecordBody::Activity { witnesses, .. } = &mut filler.body else {
            unreachable!()
        };
        witnesses.clear();
        native::insert_record(&tx, &filler)?;
    }
    tx.commit()?;

    let classes = vec![
        RecordClass::Activity,
        RecordClass::ReviewNote,
        RecordClass::SelectedEvidence,
    ];
    let exports = || -> Result<[Export; 2]> {
        Ok([
            repo.export_scoped(&narrow, classes.clone(), None)?,
            repo.export_scoped(&project, classes.clone(), None)?,
        ])
    };
    let preview = || repo.preview_scoped_exports(&narrow, RecordClass::SelectedEvidence);
    let before = exports()?;
    let before_preview = preview()?;
    let before_trail = repo.preview_scoped_exports(&narrow, RecordClass::Activity)?;
    assert_eq!(before_preview.len(), 1);
    assert_eq!(before_trail.len(), 510);
    let selection = ExportRecord {
        index_id: member.index,
        class: RecordClass::SelectedEvidence,
        id: evidence.id,
        snapshot: before_preview[0].snapshot,
        kind: Kind::Record,
    };
    let single = || repo.export_scoped(&narrow, vec![selection.class], Some(selection));
    let before_single = single()?;

    let tx = db.transaction()?;
    let mut private_events = vec![insert_trail_fixture(
        &tx,
        include_str!(
            "../../../../../airk-core/tests/fixtures/workbench_records/case-witness-v2.jsonl"
        )
        .trim_end()
        .as_bytes(),
    )?];
    for (id, members, sources, outcome) in [
        (
            REFUSED_MCP,
            &indexes[..1],
            &[][..],
            json!({"kind": "refused", "reason": "read_refused"}),
        ),
        (
            COMPLETED_MCP,
            &indexes[..1],
            &citations[..1],
            json!({"kind": "completed"}),
        ),
        (
            MULTI_INDEX_MCP,
            &indexes[..],
            citations.as_slice(),
            json!({"kind": "completed"}),
        ),
    ] {
        let event = mcp_witness(id, members, sources, outcome);
        private_events.push(insert_trail_fixture(&tx, &serde_json::to_vec(&event)?)?);
    }
    for number in 10_000..10_513u32 {
        let id = format!("{number:032x}");
        let event = mcp_witness(
            &id,
            &indexes[..1],
            &[],
            json!({"kind": "refused", "reason": "read_refused"}),
        );
        insert_trail_fixture(&tx, &serde_json::to_vec(&event)?)?;
    }
    tx.commit()?;

    let [partial, full] = exports()?;
    let after_single = single()?;
    for (before, after) in before
        .iter()
        .zip([&partial, &full])
        .chain([(&before_single, &after_single)])
    {
        assert_eq!(after.bundle.encode()?, before.bundle.encode()?);
        assert_eq!(after.receipt(), before.receipt());
    }
    let preview_json = serde_json::to_string(&preview()?)?;
    assert_eq!(preview_json, serde_json::to_string(&before_preview)?);
    let trail_json =
        serde_json::to_string(&repo.preview_scoped_exports(&narrow, RecordClass::Activity)?)?;
    assert_eq!(trail_json, serde_json::to_string(&before_trail)?);

    for (export, schema, entries, citation_omissions, receipt_omissions, omitted_count, outline) in [
        (
            &partial,
            "airk.workbench.transfer/3",
            510,
            2,
            json!([]),
            2,
            1,
        ),
        (&full, "airk.workbench.transfer/3", 512, 0, json!([]), 0, 2),
        (
            &after_single,
            "airk.workbench.transfer/3",
            1,
            0,
            json!([]),
            0,
            0,
        ),
    ] {
        let bytes = export.bundle.encode()?;
        let file: Value = serde_json::from_slice(&bytes)?;
        let receipt = export.receipt();
        assert_eq!(file["schema"], schema);
        assert_eq!(
            receipt["manifest"]["entries"].as_array().unwrap().len(),
            entries
        );
        assert_eq!(export.bundle.omissions().len(), citation_omissions);
        assert_eq!(receipt["omissions"], receipt_omissions);
        assert_eq!(receipt["omitted_count"], omitted_count);
        assert_eq!(receipt["outside_scope_count"], omitted_count);
        assert_eq!(
            receipt["capture_counts"],
            json!({"outline": outline, "full_text": 0, "excluded_by_capture": 0})
        );
    }

    let public_id = PUBLIC_WITNESS.parse()?;
    assert_eq!(
        after_single.receipt()["unbundled_references"],
        json!([{
            "from": {"origin_scope": OWNER, "kind": "record", "id": evidence.id},
            "target": {"origin_scope": OWNER, "kind": "trail_event", "id": PUBLIC_WITNESS}
        }])
    );
    for export in [&partial, &full, &after_single] {
        let file = String::from_utf8(export.bundle.encode()?)?;
        let receipt = export.receipt().to_string();
        for id in private_ids {
            assert!(
                !file.contains(id),
                "private witness {id} in the portable file"
            );
            assert!(!receipt.contains(id));
            assert!(!preview_json.contains(id));
            assert!(!trail_json.contains(id));
        }
        for (item, facts) in export
            .bundle
            .items()
            .filter(|(item, _)| [activity.id, evidence.id].contains(&item.key().id))
        {
            let payload: Value = serde_json::from_str(item.payload().get())?;
            assert_eq!(
                payload["body"]["witnesses"],
                json!([{"event_id": PUBLIC_WITNESS}])
            );
            assert_eq!(facts.witnesses, [public_id]);
            let entry = export
                .bundle
                .manifest()
                .entries
                .iter()
                .find(|entry| entry.key() == item.key())
                .unwrap();
            let bytes = item.bytes()?;
            assert_eq!(entry.bytes, bytes.len());
            assert_eq!(
                entry.sha256.to_string(),
                format!("{:x}", Sha256::digest(&bytes))
            );
        }
    }
    for event in private_events {
        let snapshot = payload_digest(event.schema(), &serde_json::to_vec(&event)?);
        let refusal = repo
            .export_scoped(
                &narrow,
                vec![RecordClass::Activity],
                Some(ExportRecord {
                    index_id: member.index,
                    class: RecordClass::Activity,
                    id: event.id,
                    snapshot,
                    kind: Kind::TrailEvent,
                }),
            )
            .err()
            .context("private trail event was individually exportable")?;
        assert_eq!(refusal.to_string(), "preview_changed");
    }

    Ok(())
}

#[test]
fn workbench_transfer_v3_scope_fences_snapshot_file_and_receipt() -> Result<()> {
    let (_temp, control) = installation();
    let mut repo = bind_fixture(&control);
    repo.clock = || Ok(NOW);
    let note = native_fixture(&repo)?;
    let full = test_export_scope(true)?;
    let narrow = test_export_scope(false)?;
    let complete = repo.export_scoped(&full, classes(), None)?;
    let expected = Bundle::decode(COMPLETE.as_bytes())?;
    assert_eq!(
        complete
            .bundle
            .items()
            .map(|(item, _)| item.bytes())
            .collect::<Result<Vec<_>, _>>()?,
        expected
            .items()
            .filter(|(_, facts)| facts.class != RecordClass::SavedQuery)
            .map(|(item, _)| item.bytes())
            .collect::<Result<Vec<_>, _>>()?
    );
    let preview = repo.preview_scoped_exports(&narrow, RecordClass::ReviewNote)?;
    let preview_json = serde_json::to_string(&preview)?;
    let exported = repo.export_scoped(&narrow, classes(), None)?;
    let file = String::from_utf8(exported.bundle.encode()?)?;
    assert_eq!(file, PARTIAL.trim_end_matches('\n'));
    let receipt = serde_json::to_string(&exported.bundle.manifest())?;
    let selection = ExportRecord {
        index_id: note.index_id,
        class: RecordClass::ReviewNote,
        id: note.id,
        kind: Kind::Record,
        snapshot: preview[0].snapshot,
    };
    let single = repo.export_scoped(&narrow, vec![RecordClass::ReviewNote], Some(selection))?;
    assert_eq!(
        single.bundle.omissions(),
        &exported.bundle.omissions()[0..1]
    );
    let full_snapshot = payload_digest("airk.workbench.record/1", &serde_json::to_vec(&note)?);
    let refusal = repo
        .export_scoped(
            &narrow,
            vec![RecordClass::ReviewNote],
            Some(ExportRecord {
                snapshot: full_snapshot,
                ..selection
            }),
        )
        .err()
        .context("expected stale-scope refusal")?;
    let error = refusal.to_string();
    assert_eq!(error, "preview_changed");
    for projection in [&preview_json, &file, &receipt, &error] {
        for denied in [
            FOREIGN,
            "e1fa2b6d6fe3b311e8a46521b038af7ffd9c7fd905d6f09999b1bc74c290a91d",
            "Withheld index B",
            "Withheld root B",
            "Withheld source text is repeated here.",
            "b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2:9:",
            "eeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeee",
        ] {
            assert!(
                !projection.contains(denied),
                "denied data in transfer projection"
            );
        }
    }
    assert_eq!(
        serde_json::to_value(&preview[0].citation_omission)?,
        serde_json::to_value(&exported.bundle.omissions()[0])?
    );
    Ok(())
}

#[test]
fn workbench_transfer_v3_archive_rolls_back_items_and_replays_exact_bytes() -> Result<()> {
    let (_temp, control) = installation();
    let mut repo = bind_fixture(&control);
    repo.clock = || Ok(NOW);
    repo.set_policy(
        RecordClass::SavedQuery,
        ClassPolicy {
            capture: Some(Capture::FullText),
            ..ClassPolicy::default_for(RecordClass::SavedQuery)
        },
    )?;
    let destination = Sha256Digest::from_bytes([5; 32]);
    let complete = Bundle::decode(COMPLETE.as_bytes())?;
    let recipe = complete
        .items()
        .find(|(_, facts)| facts.class == RecordClass::SavedQuery)
        .unwrap()
        .0
        .clone();
    let single = Bundle::build(
        NOW,
        vec![RecordClass::SavedQuery],
        complete.manifest().origins.clone(),
        vec![recipe],
    )?;
    let binding = ReviewBinding::new(&single, vec![RecordClass::SavedQuery], destination)?;
    assert_eq!(
        repo.apply_import(&single, &binding, destination)?.items[0].outcome,
        Outcome::Imported
    );
    let marker = || -> Result<String> {
        let (db, _pin) = repo.connect_archive(false)?.unwrap();
        Ok(db.query_row(FORMAT.marker_query, [], |row| row.get::<_, String>(0))?)
    };
    let binding = ReviewBinding::new(&complete, complete.manifest().classes.clone(), destination)?;
    assert!(
        repo.apply_import_with(&complete, &binding, destination, || anyhow::bail!(
            "injected rollback"
        ))
        .is_err()
    );
    assert_eq!(marker()?, "airk.workbench.import-store/4");
    let applied = repo.apply_import(&complete, &binding, destination)?;
    assert_eq!(
        applied
            .items
            .iter()
            .map(|item| item.outcome)
            .collect::<Vec<_>>(),
        [
            Outcome::Imported,
            Outcome::AlreadyImported,
            Outcome::Imported
        ]
    );
    assert_eq!(marker()?, "airk.workbench.import-store/4");
    assert!(
        repo.apply_import(&complete, &binding, destination)?
            .items
            .iter()
            .all(|item| item.outcome == Outcome::AlreadyImported)
    );
    let (db, _pin) = repo.connect_archive(false)?.unwrap();
    let admitted: i64 = db.query_row(
        "SELECT COUNT(*) FROM wb_import_item WHERE sender_envelope = 'airk.workbench.transfer/3'",
        [],
        |row| row.get(0),
    )?;
    assert_eq!(admitted, 3);
    drop(db);
    let note_key = Key {
        origin_scope: OWNER.parse()?,
        id: "31313131313131313131313131313131".parse()?,
        kind: Kind::Record,
    };
    let Lookup::Found(note) = repo.reopen_import(note_key)? else {
        anyhow::bail!("retained note missing")
    };
    assert_eq!(note.locators.len(), 2);
    assert_eq!(note.cited_origins[0].origin_scope.to_string(), FOREIGN);
    assert_eq!(
        note.item.bytes()?,
        complete.items().next().unwrap().0.bytes()?
    );
    let mut altered = native_fixture(&repo)?;
    let airk_core::workbench_records::RecordBody::ReviewNote { text, .. } = &mut altered.body
    else {
        anyhow::bail!("expected a review note");
    };
    *text = "A different snapshot reuses the same portable key.".into();
    let changed = Item::from_project_record(Incarnation::from_bytes([0xa1; 16]), &altered)?;
    let changed = Bundle::build(
        NOW,
        vec![RecordClass::ReviewNote],
        complete.manifest().origins.clone(),
        vec![changed],
    )?;
    let changed_review = ReviewBinding::new(&changed, vec![RecordClass::ReviewNote], destination)?;
    assert_eq!(
        repo.preview_import(&changed, &changed_review, destination)?
            .items[0]
            .outcome,
        Outcome::IdentityConflict
    );
    let refused = repo
        .apply_import(&changed, &changed_review, destination)
        .unwrap_err();
    assert_eq!(refused.to_string(), "identity_conflict");

    let repeated = repo.export_scoped_archive(
        &test_export_scope(true)?,
        OWNER.parse()?,
        complete.manifest().classes.clone(),
    )?;
    assert_eq!(
        repeated.bundle.encode()?,
        COMPLETE.trim_end_matches('\n').as_bytes()
    );
    assert!(repo.remove_import(note_key)?);
    let (db, _pin) = repo.connect_archive(false)?.unwrap();
    assert!(
        rows::origin(&db, FOREIGN.parse()?)?.is_some(),
        "trail still uses the cited origin"
    );
    assert!(repo.remove_import(Key {
        kind: Kind::TrailEvent,
        id: "32323232323232323232323232323232".parse()?,
        ..note_key
    })?);
    assert!(
        rows::origin(&db, FOREIGN.parse()?)?.is_none(),
        "last citation removal clears the origin"
    );
    Ok(())
}
