// SPDX-License-Identifier: Apache-2.0
//! The production service admission adapter and its Store boundary.

use super::*;
use airk_core::workbench_records::{RecordBody, RecordDraft, WorkRecord};

#[test]
fn binds_the_native_private_workbench_store_only() {
    const RECORDS: &str =
        include_str!("../../../airk-core/tests/fixtures/workbench_records/record-v1.jsonl");
    let temp = airk_host::test_support::tempdir().unwrap();
    let control = temp.path().join("control");
    airk_ipc::endpoint::prepare_root(&control).unwrap();
    let registry = control.join("service-1.4.sqlite3");
    std::fs::write(&registry, b"independent registry fixture").unwrap();

    let mut rows = RECORDS
        .lines()
        .map(|line| WorkRecord::decode(line.as_bytes()).unwrap())
        .map(|row| RecordDraft {
            id: row.id,
            index_id: row.index_id,
            body: row.body,
        });
    let mut note = rows.next().unwrap();
    let evidence = rows.next().unwrap();
    let RecordBody::ReviewNote { references, .. } = &mut note.body else {
        unreachable!();
    };
    references.clear();
    let RecordBody::SelectedEvidence { source, .. } = &evidence.body else {
        unreachable!();
    };
    let scope = RecordScope::new(evidence.index_id, [source.source_root_id]);
    let note_id = note.id;
    let repo = bind(&control).unwrap();
    assert_eq!(
        repo.reopen_disposition(&scope, note_id).unwrap(),
        Lookup::Missing
    );
    assert!(!control.join("workbench-records").exists());
    let WriteResult::Accepted(saved) = repo.save_disposition(&scope, note, vec![evidence]).unwrap()
    else {
        panic!("admitted Workbench write did not commit");
    };
    let workbench = control.join("workbench-records");
    let pin = OpenedDirectory::open(&workbench).unwrap();
    require_private_directory_handle(pin.as_file()).unwrap();
    private_file(&workbench.join("records.sqlite3")).unwrap();

    let reopened = bind(&control)
        .unwrap()
        .reopen_disposition(&scope, note_id)
        .unwrap();
    assert!(
        matches!(reopened, Lookup::Found(row) if row.evidence.len() == 1
        && row.evidence[0].reference == saved.evidence[0]
        && matches!(row.evidence[0].result, Lookup::Found(_)))
    );
    let successor = temp.path().join("successor-control");
    airk_ipc::endpoint::prepare_root(&successor).unwrap();
    std::fs::write(
        successor.join("service-1.4.sqlite3"),
        b"independent successor registry fixture",
    )
    .unwrap();
    assert_eq!(
        bind(&successor)
            .unwrap()
            .reopen_disposition(&scope, note_id)
            .unwrap(),
        Lookup::Missing,
        "same source scope cannot make the predecessor's record visible",
    );
    assert!(!successor.join("workbench-records").exists());
    assert_eq!(
        std::fs::read(registry).unwrap(),
        b"independent registry fixture"
    );
}
