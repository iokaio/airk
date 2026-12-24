// SPDX-License-Identifier: Apache-2.0
//! Counting, saving and the reply. The database itself is tested in
//! `airk_store::service::agent_usage`, and the live service in
//! `airk-cli/tests/combined_reads/agent_usage.rs`.
use super::*;
use airk_core::identity::Incarnation;
use std::{fs, path::Path};

const DATABASE: &str = "agent-usage-1.sqlite3";
const MONDAY: &str = "2026-12-21";
const TUESDAY: &str = "2026-12-22";

struct Service {
    usage: Usage,
    log: airk_host::service_logs::Guard,
    root: tempfile::TempDir,
}

fn service() -> Service {
    service_in(airk_host::test_support::tempdir().unwrap())
}

fn service_in(root: tempfile::TempDir) -> Service {
    let control = control(&root);
    airk_host::local_ipc::prepare_root(&control).unwrap();
    let (log, guard) =
        airk_host::service_logs::Log::start(control.clone(), Incarnation::from_bytes([1; 16]));
    Service {
        usage: Usage::new(control, log),
        log: guard,
        root,
    }
}

fn control(root: &tempfile::TempDir) -> PathBuf {
    root.path().canonicalize().unwrap().join("control")
}

fn day(text: &str) -> UtcDay {
    text.parse().unwrap()
}

fn folder(byte: u8) -> IndexId {
    IndexId::from_identity(Incarnation::from_bytes([byte; 16]))
}

fn call(client: ClientFamily, tool: &str, folders: &[u8], failed: bool) -> Answered {
    Answered {
        client,
        tool: tool.into(),
        folders: folders.iter().map(|byte| folder(*byte)).collect(),
        failed,
    }
}

fn apply(operation: CatalogOperation) -> ControlMethod {
    use airk_core::{
        catalog_management::CatalogRequest, identity::Sha256Digest, index_catalog::CatalogRevision,
        service::RequestKey,
    };
    let nonce = Incarnation::from_bytes([11; 16]);
    ControlMethod::CatalogApply {
        request: CatalogRequest {
            caller: nonce,
            key: RequestKey {
                namespace: nonce,
                epoch: 1,
                nonce,
            },
            expected_catalog_revision: CatalogRevision::INITIAL,
            operation,
        },
        preview_digest: Sha256Digest::from_bytes([12; 32]),
    }
}

fn retirement(reason: IndexRetirementReason) -> ControlMethod {
    use airk_core::index_catalog::CatalogRevision;
    apply(CatalogOperation::RetireIndex {
        id: folder(1),
        expected_definition_revision: CatalogRevision::INITIAL,
        expected_source_revision: CatalogRevision::INITIAL,
        reason,
    })
}

#[test]
fn catalog_apply_distinguishes_purge_from_ordinary_retirement() {
    use airk_core::index_catalog::CatalogRevision;
    assert_eq!(
        purged(&apply(CatalogOperation::PurgeIndex {
            id: folder(2),
            expected_definition_revision: CatalogRevision::INITIAL,
        })),
        Some(folder(2))
    );
    assert_eq!(
        purged(&retirement(IndexRetirementReason::ConfirmedMissingSource {
            registration_epoch: 1,
            configuration_epoch: 1,
        })),
        Some(folder(1))
    );
    assert_eq!(purged(&retirement(IndexRetirementReason::Explicit)), None);
}

#[tokio::test]
async fn catalog_apply_reply_waits_for_the_committed_retirement_usage_purge() {
    use airk_core::catalog_management::CatalogReceipt;
    let Service {
        usage,
        log: _log,
        root,
    } = service();
    let usage = Arc::new(usage);
    let day = today();
    let stored = AgentUsageFile::new(control(&root));
    usage.count(day, search(&[1, 2]));
    usage.save(day);
    let confirmed = || {
        retirement(IndexRetirementReason::ConfirmedMissingSource {
            registration_epoch: 1,
            configuration_epoch: 1,
        })
    };
    // The public method can replay a saved result. First admission of a
    // confirmed missing source belongs to the watcher, not public IPC.
    let applied = |method| async move {
        let ControlMethod::CatalogApply { request, .. } = method else {
            unreachable!()
        };
        ControlResponse::CatalogApplied {
            receipt: CatalogReceipt {
                schema: 1,
                operation_id: request.key.nonce,
                caller: request.caller,
                request_digest: request.identity().unwrap(),
                key: request.key,
                catalog_revision: request.expected_catalog_revision,
                authority_fence_required: true,
            },
            fenced_receipt: None,
        }
    };
    let refused = management_reply(&usage, confirmed(), |_| async {
        ControlResponse::Failure {
            code: "refused".into(),
        }
    })
    .await;
    assert!(matches!(refused, ControlResponse::Failure { .. }));
    management_reply(&usage, retirement(IndexRetirementReason::Explicit), applied).await;
    assert_eq!(count(&stored.read(day).unwrap(), Some(1)), (1, 0));

    let response = management_reply(&usage, confirmed(), applied).await;
    assert!(matches!(response, ControlResponse::CatalogApplied { .. }));
    let after = stored.read(day).unwrap();
    assert_eq!(count(&after, Some(1)), (0, 0));
    assert_eq!(count(&after, Some(2)), (1, 0));
    assert_eq!(count(&after, None), (1, 0));
}

fn search(folders: &[u8]) -> Answered {
    call(ClientFamily::Codex, "search", folders, false)
}

/// What the 30 days have for Codex's searches, in all or in one folder.
fn count(stored: &Stored, of: Option<u8>) -> (u64, u64) {
    let row = (
        ClientFamily::Codex,
        "search".to_owned(),
        of.map(self::folder),
    );
    stored.periods[1]
        .get(&row)
        .map_or((0, 0), |calls| (calls.calls, calls.failed))
}

fn look(service: &Service, on: &str) -> Stored {
    service.usage.look(day(on)).unwrap()
}

/// Nothing can be saved while a directory has the name of the database.
fn block(root: &Path) -> PathBuf {
    let path = root.join(DATABASE);
    fs::create_dir(&path).unwrap();
    path
}

#[test]
fn a_call_counts_once_and_once_in_each_folder() {
    let service = service();
    let monday = day(MONDAY);
    service.usage.count(monday, search(&[1, 2, 3]));
    let refused = call(ClientFamily::Codex, "search", &[2], true);
    service.usage.count(monday, refused);
    // Refused before a folder was chosen: the agent's own row only.
    let nowhere = call(ClientFamily::Codex, "search", &[], true);
    service.usage.count(monday, nowhere);
    for saved in [false, true] {
        if saved {
            service.usage.save(monday);
        }
        let stored = look(&service, MONDAY);
        assert_eq!(count(&stored, None), (3, 2));
        assert_eq!(count(&stored, Some(1)), (1, 0));
        assert_eq!(count(&stored, Some(2)), (2, 1));
        assert_eq!(count(&stored, Some(3)), (1, 0));
        assert_eq!(stored.incomplete, None);
    }
}

#[test]
fn a_name_of_an_airk_surface_is_an_unknown_agent() {
    let service = service();
    for client in [
        ClientFamily::NativeScheduler,
        ClientFamily::Explorer,
        ClientFamily::Workbench,
        ClientFamily::ConnectionTest,
        ClientFamily::Cli,
    ] {
        let help = call(client, "airk_help", &[], false);
        service.usage.count(day(MONDAY), help);
    }
    let stored = look(&service, MONDAY);
    let rows: Vec<_> = stored.periods[0]
        .iter()
        .map(|((agent, _, _), calls)| (*agent, calls.calls))
        .collect();
    assert_eq!(
        rows,
        [
            (ClientFamily::Unknown, 3),
            (ClientFamily::Cli, 1),
            (ClientFamily::ConnectionTest, 1),
        ]
    );
}

#[test]
fn a_day_that_changes_between_two_saves_keeps_each_call_on_its_day() {
    let service = service();
    // The service looks as soon as it starts, and coverage begins there.
    look(&service, MONDAY);
    service.usage.count(day(MONDAY), search(&[1]));
    service.usage.count(day(TUESDAY), search(&[1]));
    service.usage.count(day(TUESDAY), search(&[1]));
    service.usage.save(day(TUESDAY));
    // Thirty days after Monday only Tuesday's calls are left.
    let later = UtcDay::from_number(day(MONDAY).number() + 30);
    assert_eq!(count(&look(&service, TUESDAY), None), (3, 0));
    assert_eq!(count(&service.usage.look(later).unwrap(), Some(1)), (2, 0));
}

#[test]
fn a_crash_loses_the_calls_since_the_last_save_and_no_others() {
    let service = service();
    service.usage.count(day(MONDAY), search(&[1]));
    service.usage.save(day(MONDAY));
    service.usage.count(day(MONDAY), search(&[1, 2]));
    let Service { usage, log, root } = service;
    drop((usage, log));
    let stored = look(&service_in(root), MONDAY);
    assert_eq!(count(&stored, None), (1, 0));
    assert_eq!(count(&stored, Some(2)), (0, 0));
}

/// A save that waits for the disk holds the file. The next call is counted all
/// the same, in memory.
#[test]
fn a_call_never_waits_for_a_save() {
    let service = service();
    let saving = service.usage.file();
    service.usage.count(day(MONDAY), search(&[1]));
    drop(saving);
    assert_eq!(count(&look(&service, MONDAY), None), (1, 0));
}

#[test]
fn a_failing_save_reserves_its_keys_while_calls_keep_arriving() {
    let service = service();
    let usage = &service.usage;
    let monday = day(MONDAY);
    let overdue = UtcDay::from_number(monday.number() - 30);
    let future = monday.next().next();
    let mut initial = search(&[]);
    initial.folders = (0..MAX_WAITING as u128 - 3)
        .map(|number| IndexId::from_identity(Incarnation::from_bytes(number.to_be_bytes())))
        .collect();
    usage.count(monday, initial);
    usage.count(overdue, search(&[]));
    usage.waiting().batch.lost.insert(overdue);
    usage.waiting().batch.lost.insert(future);
    std::thread::scope(|scope| {
        let timeout = Duration::from_secs(10);
        let (started, arrived) = std::sync::mpsc::channel();
        let (finish, release) = std::sync::mpsc::channel();
        scope.spawn(move || {
            let _file = usage.file();
            usage.save_batch(monday, false, |batch| {
                assert_eq!(batch.counted.len(), MAX_WAITING - 1);
                started.send(()).unwrap();
                release.recv_timeout(timeout).unwrap();
                Err(std::io::Error::other("test save failed").into())
            });
        });
        arrived.recv_timeout(timeout).unwrap();
        usage.count(monday, call(ClientFamily::Codex, "airk_help", &[], false));
        usage.count(monday, call(ClientFamily::Grok, "search", &[1], false));
        {
            let waiting = usage.waiting();
            assert_eq!(waiting.in_flight + waiting.batch.counted.len(), MAX_WAITING);
            assert_eq!(waiting.batch.lost, BTreeSet::from([monday]));
        }
        finish.send(()).unwrap();
    });
    let waiting = usage.waiting();
    assert!(waiting.failing);
    assert_eq!(waiting.in_flight, 0);
    assert_eq!(waiting.batch.counted.len(), MAX_WAITING - 1);
    assert_eq!(waiting.batch.lost, BTreeSet::from([monday]));
    assert!(waiting.batch.counted.keys().all(|key| key.day == monday));
}

#[test]
fn counts_wait_for_a_save_that_works_and_the_failure_is_logged_once() {
    let service = service();
    let monday = day(MONDAY);
    let blocked = block(&control(&service.root));
    service.usage.count(monday, search(&[1]));
    service.usage.save(monday);
    service.usage.count(monday, search(&[1, 2]));
    service.usage.save(monday);
    assert!(service.usage.waiting().failing);
    // The owner's read says so with a code. It shows no wrong numbers.
    assert!(service.usage.look(monday).is_err());

    fs::remove_dir(blocked).unwrap();
    let stored = look(&service, MONDAY);
    assert_eq!((count(&stored, None), stored.incomplete), ((2, 0), None));
    assert_eq!(count(&stored, Some(1)), (2, 0));

    let Service { usage, log, root } = service;
    drop((usage, log));
    let told = logged(&control(&root));
    assert_eq!(told.matches("usage_counts_not_saved").count(), 1, "{told}");
}

/// Everything that the service wrote beside its counts.
fn logged(control: &Path) -> String {
    let mut text = String::new();
    let mut folders = vec![control.to_owned()];
    while let Some(folder) = folders.pop() {
        for entry in fs::read_dir(folder).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                folders.push(path);
            } else if path.file_name().is_some_and(|name| name != DATABASE) {
                text += &String::from_utf8_lossy(&fs::read(path).unwrap());
            }
        }
    }
    text
}

#[test]
fn calls_without_room_in_memory_make_their_day_incomplete() {
    let service = service();
    let monday = day(MONDAY);
    let blocked = block(&control(&service.root));
    let folders: BTreeSet<_> = (0..MAX_WAITING as u128 - 1)
        .map(|number| IndexId::from_identity(Incarnation::from_bytes(number.to_be_bytes())))
        .collect();
    let mut large = search(&[]);
    large.folders = folders;
    service.usage.count(monday, large);
    assert_eq!(service.usage.waiting().batch.counted.len(), MAX_WAITING);
    service.usage.count(monday, search(&[1]));
    service.usage.save(monday);
    assert_eq!(service.usage.waiting().batch.counted.len(), MAX_WAITING);

    fs::remove_dir(blocked).unwrap();
    let stored = look(&service, MONDAY);
    assert_eq!(count(&stored, None), (1, 0));
    assert_eq!(stored.incomplete, Some(UsageLoss::NotSaved));
    // There is room again, and the day stays marked.
    service.usage.count(monday, search(&[1]));
    let stored = look(&service, MONDAY);
    assert_eq!(count(&stored, None), (2, 0));
    assert_eq!(stored.incomplete, Some(UsageLoss::NotSaved));
}

#[test]
fn nothing_is_counted_while_another_version_owns_the_file() {
    let service = service();
    let monday = day(MONDAY);
    let path = control(&service.root).join(DATABASE);
    rusqlite::Connection::open(&path)
        .unwrap()
        .execute_batch("CREATE TABLE another(version TEXT);")
        .unwrap();
    let before = fs::read(&path).unwrap();
    for _ in 0..2 {
        service.usage.count(monday, search(&[1]));
        service.usage.save(monday);
    }
    assert!(service.usage.waiting().batch.is_empty());
    let stored = look(&service, MONDAY);
    assert_eq!(stored.incomplete, Some(UsageLoss::OtherVersion));
    assert_eq!(count(&stored, None), (0, 0));
    assert_eq!(fs::read(&path).unwrap(), before);
    // Counting begins with the first save that finds the place free.
    fs::remove_file(&path).unwrap();
    service.usage.save(monday);
    service.usage.count(monday, search(&[1]));
    let stored = look(&service, MONDAY);
    assert_eq!((count(&stored, None), stored.incomplete), ((1, 0), None));
}

#[test]
fn a_purged_folder_leaves_every_reply_at_once_and_the_file_with_the_next_save() {
    let service = service();
    let monday = day(MONDAY);
    service.usage.count(monday, search(&[1, 2]));
    service.usage.save(monday);
    // Another program holds the file for longer than a save waits.
    let other = rusqlite::Connection::open(control(&service.root).join(DATABASE)).unwrap();
    other.execute_batch("BEGIN IMMEDIATE").unwrap();
    service.usage.forget([folder(1)]);
    let stored = look(&service, MONDAY);
    assert_eq!(count(&stored, Some(1)), (0, 0));
    assert_eq!(count(&stored, Some(2)), (1, 0));
    assert_eq!(count(&stored, None), (1, 0));
    assert_eq!(stored.incomplete, Some(UsageLoss::NotSaved));
    other.execute_batch("COMMIT").unwrap();
    drop(other);
    service.usage.save(monday);
    let Service { usage, log, root } = service;
    drop((usage, log));
    let stored = look(&service_in(root), MONDAY);
    assert_eq!(count(&stored, Some(1)), (0, 0));
    assert_eq!((count(&stored, None), stored.incomplete), ((1, 0), None));
}

fn period(rows: impl IntoIterator<Item = (Option<IndexId>, &'static str, u64)>) -> Period {
    rows.into_iter()
        .map(|(folder, tool, calls)| {
            let calls = Calls { calls, failed: 0 };
            ((ClientFamily::Codex, tool.to_owned(), folder), calls)
        })
        .collect()
}

#[test]
fn the_reply_names_folders_with_a_stored_index_and_keeps_every_total() {
    let today = day(MONDAY);
    let rows = || {
        period([
            (None, "search", 9),
            // This version has no such tool. Its calls belong to the sum.
            (None, "an_older_tool", 4),
            (Some(folder(1)), "search", 3),
            (Some(folder(2)), "search", 2),
            (Some(folder(3)), "search", 1),
        ])
    };
    let mut stored = Stored::empty(today);
    stored.periods = [rows(), rows()];
    let folders = [(folder(1), false), (folder(2), true)].into();
    let (reply, gone) = reply(stored, &folders, today);
    assert_eq!(gone, [folder(3)].into());
    assert_eq!(reply.tools, agent_tools::names().collect::<Vec<_>>());
    assert_eq!([reply.periods[0].days, reply.periods[1].days], [7, 30]);
    for period in &reply.periods {
        let rows: Vec<_> = period
            .rows
            .iter()
            .map(|row| (row.tool.as_str(), row.of, row.calls))
            .collect();
        let in_folder = |byte, removed| UsageOf::Folder {
            index_id: folder(byte),
            removed,
        };
        assert_eq!(
            rows,
            [
                ("an_older_tool", UsageOf::Agent {}, 4),
                ("search", UsageOf::Agent {}, 9),
                ("search", in_folder(1, false), 3),
                ("search", in_folder(2, true), 2),
            ]
        );
        assert_eq!(period.folders_left_out, 0);
    }
}

#[test]
fn a_long_reply_leaves_out_the_quietest_folders_and_says_how_many() {
    let today = day(MONDAY);
    let id = |number: u128| IndexId::from_identity(Incarnation::from_bytes(number.to_be_bytes()));
    let all = MAX_FOLDER_ENTRIES as u128 + 3;
    // Each folder has two tools. Together they decide which one stays.
    let rows = (1..=all).flat_map(|number| {
        let calls = u64::try_from(number).unwrap();
        [
            (Some(id(number)), "search", calls),
            (Some(id(number)), "read_source", 1),
        ]
    });
    let mut stored = Stored::empty(today);
    stored.periods[0] = period(rows.chain([(None, "search", 1)]));
    let folders = (1..=all).map(|number| (id(number), false)).collect();
    let (reply, gone) = reply(stored, &folders, today);
    assert!(gone.is_empty());
    let [week, month] = &reply.periods[..] else {
        panic!("two periods");
    };
    assert_eq!((week.folders_left_out, month.folders_left_out), (3, 0));
    assert_eq!(week.rows.len(), 2 * MAX_FOLDER_ENTRIES + 1);
    let kept = |number| {
        week.rows
            .iter()
            .any(|row| matches!(row.of, UsageOf::Folder { index_id, .. } if index_id == id(number)))
    };
    assert!(!kept(1) && !kept(3) && kept(4) && kept(all));
    assert!(week.rows.iter().any(|row| row.of == UsageOf::Agent {}));
}
