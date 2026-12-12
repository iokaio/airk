// SPDX-License-Identifier: Apache-2.0
//! Exercise transfer through resident-service file and repository admission.

use super::*;
use airk_core::workbench_records::transfer::Key;

const FIXTURE: &[u8] = include_bytes!(
    "../../../../airk-core/tests/fixtures/workbench_records/transfer-single-v3.json"
);

#[test]
fn transfer_native_admission_preserves_private_archive_and_review_scope() -> Result<()> {
    let temp = airk_host::test_support::tempdir()?;
    let control = temp.path().join("control");
    airk_ipc::endpoint::prepare_root(&control)?;
    let peer = temp.path().join("peer");
    airk_ipc::endpoint::prepare_root(&peer)?;
    let input = control.join("transfer.json");
    let input_parent = OpenedDirectory::open(&control)?;
    airk_ipc::private_record::write_owner_at(
        &input_parent,
        "transfer.json",
        FIXTURE,
        MAX_BYTES,
        false,
    )?;
    let decoded = read_bundle(&input)?;
    let source = bind(&control)?;
    let sink = bind(&peer)?;
    let source_binding = framed_digest(b"test-install", &[b"source"]);
    let sink_binding = framed_digest(b"test-install", &[b"sink"]);
    let classes = vec![RecordClass::ChangeReport];
    let review = ReviewBinding::new(&decoded, classes.clone(), source_binding)?;
    let reviews = Reviews::default();
    let review_id = reviews.issue(ReviewTarget::Import(review))?;
    let ReviewTarget::Import(kept) = reviews.get(review_id)? else {
        anyhow::bail!("import review changed kind");
    };
    assert!(sink.apply_import(&decoded, &kept, sink_binding).is_err());
    assert!(!peer.join("workbench-records").exists());
    source.apply_import(&decoded, &kept, source_binding)?;
    let origin = decoded.manifest().origins[0].origin_scope;
    let selected = airk_store::service::workbench_records::transfer::ExportScope {
        namespace: Incarnation::from_bytes([0xa1; 16]),
        members: vec![
            airk_store::service::workbench_records::transfer::ExportMember {
                index: "idx_0000000000000000000000000000000a".parse()?,
                origin: decoded.manifest().origins[0].clone(),
                scope: vec![airk_core::index_catalog::ScopeAtom {
                    source_root_id: "src_0000000000000000000000000000000c".parse()?,
                    kind: airk_core::index_catalog::PathScope::Subtree,
                    path: String::new(),
                }],
            },
        ],
    };
    let transfer = source.export_scoped_archive(&selected, origin, classes.clone())?;
    let output = peer.join("import.json");
    let parent = OpenedDirectory::open(&peer)?;
    airk_ipc::private_record::write_owner_at(
        &parent,
        "import.json",
        &transfer.bundle.encode()?,
        MAX_BYTES,
        false,
    )?;
    let transferred = read_bundle(&output)?;
    let review = ReviewBinding::new(&transferred, classes, sink_binding)?;
    sink.apply_import(&transferred, &review, sink_binding)?;
    let key: Key = transferred
        .items()
        .next()
        .context("expected transferred evidence")?
        .0
        .key();
    assert!(matches!(sink.reopen_import(key)?, Lookup::Found(_)));
    airk_ipc::private_record::private_file(&peer.join("workbench-records/imports.sqlite3"))?;
    assert!(!peer.join("workbench-records/records.sqlite3").exists());
    Ok(())
}

#[test]
fn transfer_owner_request_refuses_policy_overrides_and_metadata_relay() {
    assert!(serde_json::from_value::<Request>(json!({
        "action":"reopen_import","key":{"id":"00000000000000000000000000000025","kind":"record","origin_scope":"a".repeat(64)},
        "full_text":true,
    })).is_err());
    let method = airk_core::service::ControlMethod::WorkbenchRecordsOwner {
        request: Request::RemoveImport {
            key: serde_json::from_value(json!({"id":"00000000000000000000000000000025",
                "kind":"record","origin_scope":"a".repeat(64)}))
            .unwrap(),
        },
    };
    assert_eq!(
        method.metadata_relay_refusal(),
        Some("console_method_not_reviewed")
    );
}
