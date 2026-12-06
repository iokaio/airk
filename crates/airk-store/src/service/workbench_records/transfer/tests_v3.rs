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
    workbench_records::{TrailEvent, WorkRecord, payload_digest},
};
use serde_json::{Value, json};

const COMPLETE: &str =
    include_str!("../../../../../airk-core/tests/fixtures/workbench_records/transfer-v3.json");
const LEGACY: &str =
    include_str!("../../../../../airk-core/tests/fixtures/workbench_records/transfer-v2.json");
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

fn classes() -> Vec<RecordClass> {
    vec![RecordClass::Activity, RecordClass::ReviewNote]
}

#[test]
fn workbench_transfer_v3_keeps_mcp_read_witnesses_local() -> Result<()> {
    let (_temp, control) = installation();
    let mut repo = bind_fixture(&control);
    repo.clock = || Ok(NOW);
    let project = test_export_scope(true)?;
    let member = &project.members[0];
    let native_scope = crate::service::workbench_records::RecordScope::new(
        member.index,
        member.scope.iter().map(|atom| atom.source_root_id),
    );
    let id = "41414141414141414141414141414141";
    let session = "42424242424242424242424242424242";
    let wire = json!({
        "schema": "airk.workbench.trail-event/4",
        "id": id, "index_id": member.index, "session_id": session,
        "turn_id": "43434343434343434343434343434343",
        "sequence": 1, "observed_at_ms": NOW, "saved_at_ms": NOW,
        "witness": {"kind": "workbench_host", "client": "claude_code", "observation_id": id},
        "status": "observed", "capture": "outline", "publication": null,
        "gaps": [{"kind": "revision_unavailable", "count": null}],
        "retention": {"mode": "until_removed", "expires_at_ms": null},
        "event": {
            "kind": "mcp_read", "tool": "find_code",
            "arguments_sha256": "ab".repeat(32), "scope_identity": "bc".repeat(32),
            "catalog_revision": 1, "result_sha256": "cd".repeat(32),
            "publications": {
                "authority": "de".repeat(32),
                "observed_from_unix_ms": NOW, "observed_to_unix_ms": NOW,
                "members": [{"index_id": member.index, "state": "unpublished", "publication": null}]
            },
            "citations": [], "outcome": {"kind": "refused", "reason": "read_refused"}
        }
    });
    let event = TrailEvent::decode_project(&serde_json::to_vec(&wire)?)?;
    let (db, _pin) = repo.connect(true)?.unwrap();
    db.execute(
        "INSERT INTO wb_sequence_head (index_id,session_id,last_sequence) VALUES (?1,?2,1)",
        rusqlite::params![member.index.to_string(), session],
    )?;
    native::insert_event(&db, &event)?;
    let classes = vec![RecordClass::Activity];
    assert!(
        repo.preview_scoped_exports(&project, RecordClass::Activity)?
            .is_empty()
    );
    for export in [
        repo.export_native(&native_scope, member.origin.clone(), classes.clone())?,
        repo.export_scoped(&project, classes, None)?,
    ] {
        assert!(export.bundle.items().next().is_none());
        assert!(export.bundle.omissions().is_empty());
        assert_eq!(
            serde_json::to_value(export.omissions)?,
            json!([{"key": null, "reason": "local_mcp_read"}])
        );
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
fn workbench_transfer_v3_archive_rolls_back_marker_and_replays_exact_bytes() -> Result<()> {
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
    let legacy = Bundle::decode(LEGACY.as_bytes())?;
    let binding = ReviewBinding::new(&legacy, vec![RecordClass::SavedQuery], destination)?;
    assert_eq!(
        repo.apply_import(&legacy, &binding, destination)?.items[0].outcome,
        Outcome::Imported
    );
    let marker = || -> Result<String> {
        let (db, _pin) = repo.connect_archive(false)?.unwrap();
        Ok(db.query_row(FORMAT.marker_query, [], |row| row.get::<_, String>(0))?)
    };
    let complete = Bundle::decode(COMPLETE.as_bytes())?;
    let binding = ReviewBinding::new(&complete, complete.manifest().classes.clone(), destination)?;
    assert!(
        repo.apply_import_with(&complete, &binding, destination, || anyhow::bail!(
            "injected rollback"
        ))
        .is_err()
    );
    assert_eq!(marker()?, "airk.workbench.import-store/2");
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
    assert_eq!(marker()?, "airk.workbench.import-store/3");
    assert!(database::open_format(&repo.control_path, &repo.admission, false, FORMAT).is_err());
    assert!(
        repo.apply_import(&complete, &binding, destination)?
            .items
            .iter()
            .all(|item| item.outcome == Outcome::AlreadyImported)
    );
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
