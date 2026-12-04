// SPDX-License-Identifier: Apache-2.0
//! Native store regressions against isolated installations and subprocess loss.

use super::*;
mod project_disposition;
use crate::store_fs::SetupFileMode;
use airk_core::{
    identity::Incarnation,
    workbench_records::{Conversation, FormatRefusal, Observation, RECORD_SCHEMA, payload_digest},
};
use rusqlite::params;
use std::{process::Output, sync::Barrier, thread, time::Duration};

const TRAIL: &str =
    include_str!("../../../../airk-core/tests/fixtures/workbench_records/trail-event-v1.jsonl");
const RECORD: &str =
    include_str!("../../../../airk-core/tests/fixtures/workbench_records/record-v1.jsonl");
const CONVERSATION: &str =
    include_str!("../../../../airk-core/tests/fixtures/workbench_records/conversation-v1.jsonl");
const STORE: &str = include_str!("../../../tests/fixtures/workbench_records/store-v1.sql");

fn id(value: u8) -> WorkbenchId {
    Incarnation::from_bytes([value; 16]).try_into().unwrap()
}

fn evidence_source() -> SourceLocator {
    let draft = drafts().1;
    let RecordBody::SelectedEvidence { source, .. } = draft.body else {
        unreachable!()
    };
    source
}

fn scope() -> RecordScope {
    let source = evidence_source();
    RecordScope::new(source.index_id, [source.source_root_id])
}

pub(super) fn installation() -> (tempfile::TempDir, PathBuf) {
    let temp = tempfile::tempdir().unwrap();
    let control = temp.path().join("control");
    std::fs::create_dir(&control).unwrap();
    (temp, control)
}

pub(super) type FixtureRepository = RecordRepository<FixtureAdmission>;

pub(super) struct FixtureAdmission {
    root: SetupDirectory,
    path: PathBuf,
}

impl RepositoryAdmission for FixtureAdmission {
    fn open_directory(&self, name: &OsStr, create: bool) -> Result<Option<File>> {
        let directory = if create {
            self.root.create_dir(name)?
        } else if self.path.join(name).try_exists()? {
            self.root.open_dir(name)?
        } else {
            return Ok(None);
        };
        Ok(Some(directory.file))
    }

    fn require_private_file(&self, path: &Path) -> Result<()> {
        let parent = path.parent().unwrap().canonicalize()?;
        SetupDirectory::open_canonical(&parent)?
            .open_file(path.file_name().unwrap(), SetupFileMode::Read)?;
        Ok(())
    }
}

pub(super) fn bind_fixture(control: &Path) -> FixtureRepository {
    RecordRepository::bind(
        control,
        FixtureAdmission {
            root: SetupDirectory::open_canonical(&control.canonicalize().unwrap()).unwrap(),
            path: control.to_owned(),
        },
    )
    .unwrap()
}

fn raw(control: &Path) -> Connection {
    Connection::open(control.join(database::STORE_DIR).join(database::DB_NAME)).unwrap()
}

fn as_draft(record: WorkRecord) -> RecordDraft {
    RecordDraft {
        id: record.id,
        index_id: record.index_id,
        body: record.body,
    }
}

fn drafts() -> (RecordDraft, RecordDraft) {
    let mut fixture = RECORD.lines();
    let mut note = as_draft(WorkRecord::decode(fixture.next().unwrap().as_bytes()).unwrap());
    let RecordBody::ReviewNote { references, .. } = &mut note.body else {
        unreachable!()
    };
    references.clear();
    let evidence = as_draft(WorkRecord::decode(fixture.next().unwrap().as_bytes()).unwrap());
    (note, evidence)
}

fn launch() -> TrailDraft {
    TrailEvent::decode(TRAIL.lines().next().unwrap().as_bytes())
        .unwrap()
        .draft()
}

fn accepted<T: std::fmt::Debug>(result: WriteResult<T>) -> T {
    match result {
        WriteResult::Accepted(value) => value,
        other => panic!("expected Workbench acceptance: {other:?}"),
    }
}

fn found<T: std::fmt::Debug>(result: Lookup<T>) -> T {
    match result {
        Lookup::Found(value) => value,
        other => panic!("expected Workbench record: {other:?}"),
    }
}

fn reopen(repo: &FixtureRepository, scope: &RecordScope, id: WorkbenchId) -> ReopenedDisposition {
    let result = found(repo.reopen_disposition(scope, id).unwrap());
    assert_eq!(result.record.id, id);
    assert_eq!(result.evidence.len(), 1);
    assert_eq!(
        result.evidence[0].reference.locator.as_ref(),
        Some(&evidence_source())
    );
    assert!(matches!(&result.evidence[0].result, Lookup::Found(row)
        if matches!(&row.body, RecordBody::SelectedEvidence { excerpt, .. }
            if excerpt.as_deref() == Some("The export requires a separate archive check."))));
    result
}

async fn worker(control: &Path, mode: &str) -> Output {
    let mut command = tokio::process::Command::new(std::env::current_exe().unwrap());
    command
        .args([
            "--exact",
            "service::workbench_records::tests::child_worker",
            "--nocapture",
        ])
        .env("AIRK_WB_RECORD_TEST_CONTROL", control)
        .env("AIRK_WB_RECORD_TEST_MODE", mode)
        .kill_on_drop(true);
    tokio::time::timeout(Duration::from_secs(30), command.output())
        .await
        .expect("native store child deadline")
        .unwrap()
}

#[test]
fn child_worker() {
    let Some(control) = std::env::var_os("AIRK_WB_RECORD_TEST_CONTROL") else {
        return;
    };
    let scope = scope();
    let repo = bind_fixture(Path::new(&control));
    let (note, evidence) = drafts();
    match std::env::var("AIRK_WB_RECORD_TEST_MODE").unwrap().as_str() {
        "read" => {
            let _ = reopen(&repo, &scope, note.id);
            println!("native Workbench reopen verified");
        }
        "exit_uncommitted" => {
            let never: Result<()> = repo.write(|db, now| {
                let input = launch();
                let policy = ClassPolicy::default_for(RecordClass::Activity);
                let next = rows::next_sequence(db, input.index_id, input.session_id)?;
                let row = TrailEvent::stamp(input, next, now, Capture::Outline, policy.retention)?;
                rows::insert_event(db, &row)?;
                db.cache_flush()?;
                // Exit the whole process with the insertion and sequence uncommitted.
                std::process::exit(86);
            });
            panic!("crash writer returned from transaction: {never:?}");
        }
        "exit_committed" => {
            accepted(repo.save_disposition(&scope, note, vec![evidence]).unwrap());
            std::process::exit(87);
        }
        other => panic!("unknown native fixture child mode {other}"),
    }
}

#[tokio::test]
async fn reopen_same_install_and_fresh_reader() {
    let (_temp, control) = installation();
    let repo = bind_fixture(&control);
    let scope = scope();
    let (note, evidence) = drafts();
    assert_eq!(repo.read_record(&scope, note.id).unwrap(), Lookup::Missing);
    assert!(!control.join(database::STORE_DIR).exists());
    let saved = accepted(
        repo.save_disposition(&scope, note.clone(), vec![evidence])
            .unwrap(),
    );
    assert_eq!(saved.evidence.len(), 1);
    assert!(!saved.evidence_omitted);
    let local = reopen(&repo, &scope, note.id);
    assert_eq!(local.record.saved_at_ms, saved.record.saved_at_ms);
    let reopened = worker(&control, "read").await;
    assert!(reopened.status.success(), "{reopened:?}");
    assert!(
        String::from_utf8(reopened.stdout)
            .unwrap()
            .contains("native Workbench reopen verified")
    );
    let foreign = "idx_ffffffffffffffffffffffffffffffff".parse().unwrap();
    let foreign = RecordScope::new(foreign, []);
    assert_eq!(
        repo.reopen_disposition(&foreign, note.id).unwrap(),
        Lookup::Missing
    );
}

#[test]
fn concurrent_appends_assign_unique_sequences() {
    let (_temp, control) = installation();
    let repo = bind_fixture(&control);
    let scope = scope();
    let start = Barrier::new(6);
    let mut accepted = thread::scope(|group| {
        let repo = &repo;
        let scope = &scope;
        let start = &start;
        let appends: Vec<_> = (1..=6)
            .map(|key| {
                group.spawn(move || {
                    let mut input = launch();
                    input.id = id(key);
                    start.wait();
                    accepted(repo.append(scope, input).unwrap())
                })
            })
            .collect();
        appends
            .into_iter()
            .map(|job| job.join().unwrap())
            .collect::<Vec<_>>()
    });
    accepted.sort_by_key(|row| row.sequence);
    assert_eq!(
        accepted.iter().map(|row| row.sequence).collect::<Vec<_>>(),
        (1..=6).collect::<Vec<_>>()
    );
    for receipt in accepted {
        let row = found(repo.read_event(&scope, receipt.id).unwrap());
        assert_eq!(TrailReceipt::from(&row), receipt);
    }
}

#[tokio::test]
async fn abrupt_loss_reopens_and_same_id_retry_is_idempotent() {
    let (_temp, control) = installation();
    let scope = scope();
    let interrupted = worker(&control, "exit_uncommitted").await;
    assert_eq!(interrupted.status.code(), Some(86), "{interrupted:?}");
    let repo = bind_fixture(&control);
    let input = launch();
    assert_eq!(repo.read_event(&scope, input.id).unwrap(), Lookup::Missing);
    let first = accepted(repo.append(&scope, input.clone()).unwrap());
    assert_eq!(first.sequence, 1);
    assert_eq!(accepted(repo.append(&scope, input).unwrap()), first);
    let lost_reply = worker(&control, "exit_committed").await;
    assert_eq!(lost_reply.status.code(), Some(87), "{lost_reply:?}");
    let (note, evidence) = drafts();
    let reopened = reopen(&repo, &scope, note.id);
    let receipt = accepted(repo.save_disposition(&scope, note, vec![evidence]).unwrap());
    assert_eq!(receipt.record, (&reopened.record).into());
    let db = raw(&control);
    let rows: i64 = db
        .query_row("SELECT COUNT(*) FROM wb_record", [], |r| r.get(0))
        .unwrap();
    assert_eq!(rows, 2);
}

#[test]
fn disabled_classes_omit_payloads_and_do_not_allocate_a_sequence() {
    let (_temp, control) = installation();
    let repo = bind_fixture(&control);
    let scope = scope();
    let (note, mut evidence) = drafts();
    let initial = accepted(repo.save_record(&scope, evidence.clone()).unwrap());
    evidence.id = id(50);
    let RecordBody::SelectedEvidence { excerpt, .. } = &mut evidence.body else {
        unreachable!()
    };
    *excerpt = Some("disabled-private-workbench-canary".into());
    repo.set_policy(
        RecordClass::SelectedEvidence,
        ClassPolicy {
            enabled: false,
            ..ClassPolicy::default_for(RecordClass::SelectedEvidence)
        },
    )
    .unwrap();
    assert_eq!(
        repo.save_record(&scope, evidence.clone()).unwrap(),
        WriteResult::RecordingOff
    );
    let receipt = accepted(
        repo.save_disposition(&scope, note.clone(), vec![evidence.clone()])
            .unwrap(),
    );
    assert!(receipt.evidence_omitted);
    assert!(receipt.evidence.is_empty());
    repo.set_policy(
        RecordClass::ReviewNote,
        ClassPolicy {
            enabled: false,
            ..ClassPolicy::default_for(RecordClass::ReviewNote)
        },
    )
    .unwrap();
    let other = RecordDraft { id: id(51), ..note };
    assert_eq!(
        repo.save_disposition(&scope, other, vec![evidence.clone()])
            .unwrap(),
        WriteResult::RecordingOff
    );
    repo.set_policy(
        RecordClass::Activity,
        ClassPolicy {
            enabled: false,
            ..ClassPolicy::default_for(RecordClass::Activity)
        },
    )
    .unwrap();
    let mut input = launch();
    let Observation::CommandLaunch { command_text, .. } = &mut input.event else {
        unreachable!()
    };
    *command_text = Some("disabled-private-workbench-canary".into());
    assert_eq!(
        repo.append(&scope, input).unwrap(),
        WriteResult::RecordingOff
    );
    let db = raw(&control);
    let records: Vec<(String, Vec<u8>)> = db
        .prepare("SELECT id, payload_json FROM wb_record")
        .unwrap()
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))
        .unwrap()
        .collect::<rusqlite::Result<_>>()
        .unwrap();
    assert_eq!(records.len(), 2);
    assert!(
        records
            .iter()
            .any(|(key, _)| key == &initial.id.to_string())
    );
    assert!(
        !records
            .iter()
            .any(|(key, body)| key == &evidence.id.to_string()
                || String::from_utf8_lossy(body).contains("disabled-private-workbench-canary"))
    );
    let (events, heads): (i64, i64) = db
        .query_row(
            "SELECT (SELECT COUNT(*) FROM wb_trail_event), (SELECT COUNT(*) FROM wb_sequence_head)",
            [],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .unwrap();
    assert_eq!((events, heads), (0, 0));
}

#[test]
fn default_outline_saves_no_conversation_text_or_digest() {
    let (_temp, control) = installation();
    let repo = bind_fixture(&control);
    let scope = scope();
    let full = Conversation::decode(CONVERSATION.lines().nth(1).unwrap().as_bytes()).unwrap();
    let input = RecordDraft {
        id: id(20),
        index_id: scope.index,
        body: RecordBody::Conversation { conversation: full },
    };
    let outline = accepted(repo.save_record(&scope, input.clone()).unwrap());
    assert_eq!(outline.capture, Some(Capture::Outline));
    let row = found(repo.read_record(&scope, outline.id).unwrap());
    let RecordBody::Conversation { conversation } = &row.body else {
        unreachable!()
    };
    let expected = Conversation::decode(CONVERSATION.lines().next().unwrap().as_bytes()).unwrap();
    assert_eq!(conversation, &expected);
    let db = raw(&control);
    let (bytes, digest): (Vec<u8>, Vec<u8>) = db
        .query_row(
            "SELECT payload_json, payload_sha256 FROM wb_record WHERE id=?1",
            [outline.id.to_string()],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .unwrap();
    let json = String::from_utf8(bytes).unwrap();
    assert!(json.contains(r#""prompt":null,"reply":null"#));
    assert!(json.contains(r#""attachment":null,"attachment_sha256":null"#));
    assert!(!json.contains("Résumé") && !json.contains("8d27af174f08b5262"));
    assert_eq!(
        payload_digest(RECORD_SCHEMA, json.as_bytes()).as_bytes(),
        digest.as_slice()
    );
    repo.set_policy(
        RecordClass::Conversation,
        ClassPolicy {
            capture: Some(Capture::FullText),
            ..ClassPolicy::default_for(RecordClass::Conversation)
        },
    )
    .unwrap();
    let full = RecordDraft {
        id: id(21),
        ..input
    };
    let full_saved = accepted(repo.save_record(&scope, full).unwrap());
    assert_eq!(full_saved.capture, Some(Capture::FullText));
    let restored = found(repo.read_record(&scope, full_saved.id).unwrap());
    assert!(
        matches!(restored.body, RecordBody::Conversation { conversation }
        if conversation.turns[0].sent_packet.as_ref().unwrap().attachment.as_deref() == Some("Résumé 🔎\n"))
    );
}

#[test]
fn activity_capture_is_admitted_and_outline_retry_preserves_original() {
    let (_temp, control) = installation();
    let repo = bind_fixture(&control);
    let scope = scope();
    let mut full = launch();
    let Observation::CommandLaunch { command_text, .. } = &mut full.event else {
        unreachable!()
    };
    *command_text = Some("private argument".into());
    let failure = repo.append(&scope, full.clone()).unwrap_err();
    assert_eq!(
        failure.downcast_ref::<FormatRefusal>(),
        Some(&FormatRefusal::OutlineContainsTrailText)
    );
    let raw_db = raw(&control);
    let row_counts: (i64, i64) = raw_db
        .query_row(
            "SELECT (SELECT COUNT(*) FROM wb_sequence_head), (SELECT COUNT(*) FROM wb_trail_event)",
            [],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .unwrap();
    assert_eq!(row_counts, (0, 0));
    repo.set_policy(
        RecordClass::Activity,
        ClassPolicy {
            capture: Some(Capture::FullText),
            ..ClassPolicy::default_for(RecordClass::Activity)
        },
    )
    .unwrap();
    let original = accepted(repo.append(&scope, full.clone()).unwrap());
    let stored = found(repo.read_event(&scope, original.id).unwrap());
    assert!(
        matches!(&stored.event, Observation::CommandLaunch { command_text: Some(s), .. }
        if s == "private argument")
    );
    repo.set_policy(
        RecordClass::Activity,
        ClassPolicy::default_for(RecordClass::Activity),
    )
    .unwrap();
    let failure = repo.append(&scope, full).unwrap_err();
    assert_eq!(
        failure.downcast_ref::<FormatRefusal>(),
        Some(&FormatRefusal::OutlineContainsTrailText)
    );
    let retry = accepted(repo.append(&scope, launch()).unwrap());
    assert_eq!(retry, original);
    assert_eq!(found(repo.read_event(&scope, original.id).unwrap()), stored);
    let changed = TrailDraft {
        observed_at_ms: 42,
        ..launch()
    };
    assert!(
        repo.append(&scope, changed)
            .unwrap_err()
            .to_string()
            .contains("ID conflict")
    );
}

#[test]
fn keeping_disposition_retains_locator_when_evidence_expires() {
    let (_temp, control) = installation();
    let mut repo = bind_fixture(&control);
    let scope = scope();
    let (note, evidence) = drafts();
    repo.clock = || Ok(1_796_150_000_000);
    repo.set_policy(
        RecordClass::ReviewNote,
        ClassPolicy {
            retention: RetentionMode::UntilRemoved,
            ..ClassPolicy::default_for(RecordClass::ReviewNote)
        },
    )
    .unwrap();
    let original = accepted(
        repo.save_disposition(&scope, note.clone(), vec![evidence.clone()])
            .unwrap(),
    );
    repo.clock = || Ok(1_803_926_000_000);
    let kept = found(repo.reopen_disposition(&scope, note.id).unwrap());
    assert_eq!(kept.evidence[0].reference, original.evidence[0]);
    assert_eq!(kept.evidence[0].result, Lookup::Expired);
    let db = raw(&control);
    db.execute(
        "DELETE FROM wb_record WHERE id=?1",
        [evidence.id.to_string()],
    )
    .unwrap();
    let kept = found(repo.reopen_disposition(&scope, note.id).unwrap());
    assert_eq!(
        kept.evidence[0].reference.locator.as_ref(),
        Some(&evidence_source())
    );
    assert_eq!(kept.evidence[0].result, Lookup::Missing);
}

fn retained_store_v1(control: &Path) -> Connection {
    let folder = SetupDirectory::open_canonical(&control.canonicalize().unwrap())
        .unwrap()
        .create_dir(OsStr::new(database::STORE_DIR))
        .unwrap();
    drop(
        folder
            .open_file(OsStr::new(database::DB_NAME), SetupFileMode::CreateNew)
            .unwrap(),
    );
    let db = raw(control);
    db.execute_batch(STORE).unwrap();
    db
}

#[test]
fn recipe_policy_upgrades_retained_v1_without_changing_record_bytes() {
    let (_temp, control) = installation();
    let repo = bind_fixture(&control);
    let scope = scope();
    let payload = RECORD.lines().next().unwrap().as_bytes();
    let original = WorkRecord::decode(payload).unwrap();
    let digest = payload_digest(RECORD_SCHEMA, payload);
    let db = retained_store_v1(&control);
    db.execute(
        "INSERT INTO wb_record (index_id, id, class, payload_json, payload_sha256) VALUES (?1, ?2, 'review_note', ?3, ?4)",
        params![scope.index.to_string(), original.id.to_string(), payload, digest.as_bytes().as_slice()],
    ).unwrap();
    db.execute(
        "INSERT INTO wb_class_policy VALUES ('review_note', 0, 'until_removed', NULL)",
        [],
    )
    .unwrap();
    let version = || {
        db.query_row("SELECT version FROM wb_format", [], |row| {
            row.get::<_, String>(0)
        })
        .unwrap()
    };

    assert_eq!(
        found(repo.read_record(&scope, original.id).unwrap()),
        original
    );
    assert_eq!(version(), "airk.workbench.store/1");
    repo.set_policy(
        RecordClass::SavedQuery,
        ClassPolicy::default_for(RecordClass::SavedQuery),
    )
    .unwrap();
    assert_eq!(version(), "airk.workbench.store/2");
    assert_eq!(
        found(repo.read_record(&scope, original.id).unwrap()),
        original
    );
    let retained: (Vec<u8>, Vec<u8>) = db
        .query_row(
            "SELECT payload_json, payload_sha256 FROM wb_record",
            [],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .unwrap();
    assert_eq!(retained, (payload.to_vec(), digest.as_bytes().to_vec()));
    let policy = repo
        .read_snapshot(|snapshot| snapshot.class_policy(RecordClass::ReviewNote))
        .unwrap();
    assert!(!policy.enabled);
}

#[test]
fn saved_query_capture_is_admitted_by_its_own_policy() {
    let (_temp, control) = installation();
    let repo = bind_fixture(&control);
    let scope = scope();
    let original_id = id(84);
    let body = serde_json::from_value(serde_json::json!({
        "class": "saved_query",
        "recipe": {
            "title": "Filtered local query",
            "capture": "full_text",
            "inputs": { "query": "wb_probe", "path_prefix": "api/", "mode": "lexical" }
        }
    }))
    .unwrap();
    let input = RecordDraft {
        id: original_id,
        index_id: scope.index,
        body,
    };
    let first = accepted(repo.save_record(&scope, input.clone()).unwrap());
    assert_eq!(first.capture, Some(Capture::FullText));
    assert_eq!(
        found(repo.read_record(&scope, original_id).unwrap()).body,
        input.body
    );

    repo.set_policy(
        RecordClass::SavedQuery,
        ClassPolicy {
            capture: Some(Capture::Outline),
            ..ClassPolicy::default_for(RecordClass::SavedQuery)
        },
    )
    .unwrap();
    let next = RecordDraft {
        id: id(85),
        ..input
    };
    let written = accepted(repo.save_record(&scope, next.clone()).unwrap());
    let retry = accepted(repo.save_record(&scope, next.clone()).unwrap());
    assert_eq!(written.saved_at_ms, retry.saved_at_ms);
    assert_eq!(written.capture, Some(Capture::Outline));
    let outline = found(repo.read_record(&scope, next.id).unwrap());
    assert!(matches!(outline.body, RecordBody::SavedQuery { recipe } if recipe.inputs.is_none()));
}

#[test]
fn refuses_unknown_store_and_row_versions() {
    let (_temp, control) = installation();
    let repo = bind_fixture(&control);
    let scope = scope();
    let (note, _) = drafts();
    let db = retained_store_v1(&control);
    db.execute(
        "UPDATE wb_format SET version='airk.workbench.store/999'",
        [],
    )
    .unwrap();
    let path = control.join(database::STORE_DIR).join(database::DB_NAME);
    let before = std::fs::read(&path).unwrap();
    assert!(
        repo.read_record(&scope, note.id)
            .unwrap_err()
            .is::<UnsupportedStoreVersion>()
    );
    assert!(
        repo.save_record(&scope, note.clone())
            .unwrap_err()
            .is::<UnsupportedStoreVersion>()
    );
    assert_eq!(std::fs::read(path).unwrap(), before);
    db.execute("UPDATE wb_format SET version='airk.workbench.store/1'", [])
        .unwrap();
    let payload = RECORD
        .lines()
        .next()
        .unwrap()
        .replace("airk.workbench.record/1", "airk.workbench.record/2");
    let digest = payload_digest(RECORD_SCHEMA, payload.as_bytes());
    db.execute(
        "INSERT INTO wb_record (index_id, id, class, payload_json, payload_sha256) VALUES (?1, ?2, ?3, ?4, ?5)",
        params![scope.index.to_string(), note.id.to_string(), "review_note", payload.as_bytes(), digest.as_bytes().as_slice()],
    ).unwrap();
    assert_eq!(
        repo.read_record(&scope, note.id)
            .unwrap_err()
            .downcast_ref::<FormatRefusal>(),
        Some(&FormatRefusal::UnknownVersion)
    );
}

#[test]
fn workbench_trail_removal_refuses_changed_review_and_only_clears_the_selected_session()
-> Result<()> {
    use airk_core::workbench_records::trail_management::TrailRemovalRefusal;

    let (_temp, control) = installation();
    let repo = bind_fixture(&control);
    let scope = scope();
    let mut first = launch();
    first.id = id(80);
    first.session_id = id(81);
    accepted(repo.append(&scope, first.clone())?);

    let mut other = first.clone();
    other.id = id(82);
    other.session_id = id(83);
    accepted(repo.append(&scope, other.clone())?);
    let first_plan = repo.preview_trail_removal(&scope, first.session_id)?;
    assert_eq!((first_plan.event_count, first_plan.last_sequence), (1, 1));

    let mut late = first.clone();
    late.id = id(84);
    accepted(repo.append(&scope, late)?);
    assert_eq!(
        repo.apply_trail_removal(&scope, &first_plan, |publish| publish())
            .unwrap_err()
            .downcast_ref::<TrailRemovalRefusal>(),
        Some(&TrailRemovalRefusal::PreviewChanged),
    );
    let plan = repo.preview_trail_removal(&scope, first.session_id)?;
    assert_eq!((plan.event_count, plan.last_sequence), (2, 2));
    assert!(
        repo.apply_trail_removal(&scope, &plan, |_| Err(
            TrailRemovalRefusal::OutsideScope.into()
        ))
        .is_err()
    );
    assert_eq!(repo.preview_trail_removal(&scope, first.session_id)?, plan);
    assert_eq!(
        repo.apply_trail_removal(&scope, &plan, |publish| publish())?,
        2
    );
    assert_eq!(
        repo.apply_trail_removal(&scope, &plan, |publish| publish())
            .unwrap_err()
            .downcast_ref::<TrailRemovalRefusal>(),
        Some(&TrailRemovalRefusal::PreviewChanged),
    );
    repo.read_snapshot(|snapshot| {
        assert_eq!(snapshot.sequence_head(&scope, first.session_id)?, Some(2));
        let mut sessions = Vec::new();
        assert!(!snapshot.scan_sessions(&scope, None, |event| {
            sessions.push(event.session_id);
            Ok(())
        })?);
        assert_eq!(sessions, [other.session_id]);
        Ok(())
    })?;
    first.id = id(85);
    assert_eq!(accepted(repo.append(&scope, first)?).sequence, 3);
    Ok(())
}

#[test]
fn workbench_snapshot_keeps_range_order_and_samples_expiry_per_page() {
    let (_temp, control) = installation();
    let mut repo = bind_fixture(&control);
    let scope = scope();
    let mut first = launch();
    first.id = id(70);
    first.session_id = id(71);
    repo.clock = || Ok(1_796_150_000_000);
    let first_receipt = accepted(repo.append(&scope, first.clone()).unwrap());
    let mut second = first.clone();
    second.id = id(72);
    repo.clock = || Ok(1_796_150_000_001);
    accepted(repo.append(&scope, second).unwrap());
    let (note, _) = drafts();
    let note_id = note.id;
    accepted(repo.save_record(&scope, note).unwrap());

    let fence = repo
        .read_snapshot(|snapshot| {
            assert_eq!(snapshot.now_ms, 1_796_150_000_001);
            let head = snapshot.sequence_head(&scope, first.session_id)?.unwrap();
            assert_eq!(head, 2);
            let mut sequences = Vec::new();
            snapshot.scan_trail(&scope, first.session_id, 0, head, |event| {
                assert!(!event.retention.expired_at(snapshot.now_ms));
                sequences.push(event.sequence);
                Ok(false)
            })?;
            assert_eq!(sequences, [1]);
            assert_eq!(
                snapshot.retained_record(&scope, note_id)?.unwrap().id,
                note_id
            );
            Ok(head)
        })
        .unwrap();
    let mut third = first.clone();
    third.id = id(73);
    repo.clock = || Ok(1_803_926_000_000);
    accepted(repo.append(&scope, third).unwrap());
    repo.read_snapshot(|snapshot| {
        assert_eq!(
            snapshot.now_ms,
            first_receipt.retention.expires_at_ms.unwrap()
        );
        assert_eq!(snapshot.sequence_head(&scope, first.session_id)?, Some(3));
        let mut rows = Vec::new();
        snapshot.scan_trail(&scope, first.session_id, 0, fence, |event| {
            rows.push((event.sequence, event.retention.expired_at(snapshot.now_ms)));
            Ok(true)
        })?;
        assert_eq!(rows, [(1, true), (2, false)]);
        let mut next = Vec::new();
        snapshot.scan_trail(&scope, first.session_id, 1, fence, |event| {
            next.push(event.sequence);
            Ok(true)
        })?;
        assert_eq!(next, [2]);
        Ok(())
    })
    .unwrap();
}
