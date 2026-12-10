// SPDX-License-Identifier: Apache-2.0
use super::*;
use airk_core::workbench_records::SnapshotStatus;

fn evidence_set() -> Vec<RecordDraft> {
    (0..3u8)
        .map(|i| {
            let mut evidence = drafts().1;
            evidence.id = id(100 + i);
            evidence.index_id = format!("idx_{:032x}", 10 + i).parse().unwrap();
            let RecordBody::SelectedEvidence { source, .. } = &mut evidence.body else {
                unreachable!()
            };
            source.index_id = evidence.index_id;
            evidence
        })
        .collect()
}

fn check<'a>(
    evidence: &'a [RecordDraft],
    missing: Option<(IndexId, CitationUnavailable)>,
) -> impl Fn(&SourceLocator) -> std::result::Result<SnapshotStatus, CitationUnavailable> + 'a {
    move |locator| {
        if let Some((index, reason)) = missing
            && index == locator.index_id
        {
            return Err(reason);
        }
        match evidence
            .iter()
            .find(|item| item.index_id == locator.index_id)
            .map(|row| &row.body)
        {
            Some(RecordBody::SelectedEvidence { source, .. }) if source == locator => {
                Ok(SnapshotStatus::Current)
            }
            _ => Err(CitationUnavailable::OutOfScope),
        }
    }
}

#[test]
fn one_project_note_retains_three_indexes_and_rechecks_removed_member() {
    let (_temp, control) = installation();
    let repo = bind_fixture(&control);
    let owner = scope();
    let note = drafts().0;
    let evidence = evidence_set();
    let permit = check(&evidence, None);
    let project = DispositionScope::Project {
        owner: &owner,
        check: &permit,
    };
    let receipt = accepted(
        repo.save_disposition(project, note.clone(), evidence.clone())
            .unwrap(),
    );
    assert_eq!(
        receipt
            .evidence
            .iter()
            .map(|r| r.locator.as_ref().unwrap().index_id)
            .collect::<Vec<_>>(),
        evidence.iter().map(|e| e.index_id).collect::<Vec<_>>()
    );
    assert_eq!(
        receipt,
        accepted(
            repo.save_disposition(project, note.clone(), evidence.clone())
                .unwrap()
        )
    );
    let opened = found(
        repo.reopen_project_disposition(&owner, note.id, &permit)
            .unwrap(),
    );
    assert_eq!(opened.citations.len(), 3);
    for (actual, expected) in opened.citations.iter().zip(&evidence) {
        assert!(
            matches!(actual,ProjectCitation::Available(row, airk_core::workbench_records::SnapshotStatus::Current) if row.id==expected.id && row.index_id==expected.index_id)
        );
    }
    let removed = check(
        &evidence,
        Some((evidence[1].index_id, CitationUnavailable::OutOfScope)),
    );
    let reopened = found(
        repo.reopen_project_disposition(&owner, note.id, &removed)
            .unwrap(),
    );
    assert_eq!(reopened.citations.len(), 3);
    assert_eq!(
        reopened.citations[1],
        ProjectCitation::Unavailable {
            id: evidence[1].id,
            reason: CitationUnavailable::OutOfScope
        }
    );
    assert!(reopened.note.body.references().is_empty());
}

#[test]
fn foreign_or_mismatched_member_refuses_every_row_in_a_project_save() {
    for reason in [
        CitationUnavailable::OutOfScope,
        CitationUnavailable::InvalidSnapshot,
    ] {
        let (_temp, control) = installation();
        let repo = bind_fixture(&control);
        let owner = scope();
        let note = drafts().0;
        let evidence = evidence_set();
        let refuse = check(&evidence, Some((evidence[2].index_id, reason)));
        let error = repo
            .save_disposition(
                DispositionScope::Project {
                    owner: &owner,
                    check: &refuse,
                },
                note.clone(),
                evidence.clone(),
            )
            .unwrap_err();
        assert_eq!(error.downcast_ref::<CitationUnavailable>(), Some(&reason));
        assert_eq!(repo.read_record(&owner, note.id).unwrap(), Lookup::Missing);
        for row in &evidence {
            assert_eq!(
                repo.read_record(&RecordScope::new(row.index_id, []), row.id)
                    .unwrap(),
                Lookup::Missing
            );
        }
    }
}

#[test]
fn single_index_disposition_still_rejects_a_foreign_evidence_locator() {
    let (_temp, control) = installation();
    let repo = bind_fixture(&control);
    let note = drafts().0;
    let foreign = evidence_set().pop().unwrap();
    assert!(
        repo.save_disposition(&scope(), note.clone(), vec![foreign])
            .is_err()
    );
    assert_eq!(
        repo.read_record(&scope(), note.id).unwrap(),
        Lookup::Missing
    );
}

fn transfer_rows() -> (
    tempfile::TempDir,
    FixtureRepository,
    RecordScope,
    RecordDraft,
    WorkbenchId,
) {
    let (temp, control) = installation();
    let repo = bind_fixture(&control);
    let owner = scope();
    let mixed = drafts().0;
    let evidence = evidence_set();
    let permit = check(&evidence, None);
    accepted(
        repo.save_disposition(
            DispositionScope::Project {
                owner: &owner,
                check: &permit,
            },
            mixed.clone(),
            evidence.clone(),
        )
        .unwrap(),
    );
    let mut eligible = drafts().0;
    eligible.id = id(91);
    accepted(
        repo.save_disposition(&owner, eligible.clone(), Vec::new())
            .unwrap(),
    );
    (temp, repo, owner, mixed, eligible.id)
}

fn transfer_origin(owner: &RecordScope) -> airk_core::workbench_records::transfer::Origin {
    transfer::native_origin(
        Incarnation::from_bytes([7; 16]),
        owner.index,
        "Fixture project".into(),
        "Documents".into(),
        [(evidence_source().source_root_id, "Reference".into())],
    )
    .unwrap()
}

fn transfer_scope(owner: &RecordScope) -> transfer::ExportScope {
    use airk_core::index_catalog::{PathScope, ScopeAtom};
    transfer::ExportScope {
        namespace: Incarnation::from_bytes([7; 16]),
        members: vec![transfer::ExportMember {
            index: owner.index,
            origin: transfer_origin(owner),
            scope: owner
                .roots
                .iter()
                .map(|id| ScopeAtom {
                    source_root_id: *id,
                    kind: PathScope::Subtree,
                    path: String::new(),
                })
                .collect(),
        }],
    }
}

#[test]
fn single_index_export_counts_mixed_note_and_keeps_eligible_records() {
    let (_temp, repo, owner, mixed, eligible) = transfer_rows();
    let export = repo
        .export_scoped(&transfer_scope(&owner), vec![RecordClass::ReviewNote], None)
        .unwrap();
    assert_eq!(export.bundle.omissions().len(), 1);
    assert_eq!(export.bundle.omissions()[0].id, mixed.id);
    assert_eq!(
        export
            .bundle
            .items()
            .map(|(item, _)| item.key().id)
            .collect::<Vec<_>>(),
        vec![eligible]
    );
}

#[test]
fn mixed_note_download_refuses_with_typed_reason_after_snapshot_check() {
    use airk_core::workbench_records::transfer::Refusal;
    let (_temp, repo, owner, mixed, eligible) = transfer_rows();
    let picker = repo
        .browser_transfer_preview(&owner, RecordClass::ReviewNote)
        .unwrap();
    assert_eq!(
        picker.iter().map(|item| item.id).collect::<Vec<_>>(),
        vec![eligible]
    );
    // The index picker must never disclose a foreign-index reference or its snapshot.
    // Exercise the download boundary with the known immutable row digest separately.
    let db = repo.connect(false).unwrap().unwrap().0;
    let row = rows::project_disposition(&db, owner.index, mixed.id)
        .unwrap()
        .unwrap();
    let digest = payload_digest(RECORD_SCHEMA, &serde_json::to_vec(&row).unwrap());
    let download = |snapshot| {
        repo.browser_transfer_detail(
            &owner,
            transfer_origin(&owner),
            RecordClass::ReviewNote,
            mixed.id,
            snapshot,
        )
        .err()
        .unwrap()
    };
    assert_eq!(
        download(digest).downcast_ref::<Refusal>(),
        Some(&Refusal::MultiIndexExportUnavailable)
    );
    assert_eq!(
        download(airk_core::identity::Sha256Digest::from_bytes([0; 32])).downcast_ref::<Refusal>(),
        Some(&Refusal::PreviewChanged)
    );
}

fn disabled_recording_retry(out_of_scope: bool) {
    let (_temp, control) = installation();
    let repo = bind_fixture(&control);
    let owner = scope();
    let note = drafts().0;
    let original = evidence_set().pop().unwrap();
    let original_rows = [original.clone()];
    let initial = check(&original_rows, None);
    let project = DispositionScope::Project {
        owner: &owner,
        check: &initial,
    };
    accepted(
        repo.save_disposition(project, note.clone(), original_rows.to_vec())
            .unwrap(),
    );
    let stored = found(
        repo.reopen_project_disposition(&owner, note.id, &initial)
            .unwrap(),
    );
    repo.set_policy(
        RecordClass::SelectedEvidence,
        ClassPolicy {
            enabled: false,
            ..ClassPolicy::default_for(RecordClass::SelectedEvidence)
        },
    )
    .unwrap();

    let mut replacement = original.clone();
    let RecordBody::SelectedEvidence { source, .. } = &mut replacement.body else {
        unreachable!()
    };
    if out_of_scope {
        assert_ne!(replacement.index_id, owner.index);
        replacement.index_id = owner.index;
        source.index_id = owner.index;
    } else {
        source.publication.generation += 1;
        source.publication.revision = airk_core::identity::Sha256Digest::from_bytes([0x59; 32]);
    }
    let live = source.clone();
    let check_now = |locator: &SourceLocator| {
        if *locator == live {
            Ok(SnapshotStatus::Current)
        } else if out_of_scope {
            Err(CitationUnavailable::OutOfScope)
        } else {
            Ok(SnapshotStatus::Changed)
        }
    };
    let current = DispositionScope::Project {
        owner: &owner,
        check: &check_now,
    };
    let same = repo.save_disposition(current, note.clone(), vec![original]);
    if out_of_scope {
        assert_eq!(
            same.unwrap_err().downcast_ref::<CitationUnavailable>(),
            Some(&CitationUnavailable::OutOfScope)
        );
    } else {
        accepted(same.unwrap());
    }
    // Same note, evidence ID and admitted replacement. The original receipt is outside the live selection.
    assert!(
        repo.save_disposition(current, note.clone(), vec![replacement])
            .is_err()
    );
    assert_eq!(
        found(
            repo.reopen_project_disposition(&owner, note.id, &initial)
                .unwrap()
        ),
        stored
    );
}

#[test]
fn disabled_evidence_retry_refuses_a_replacement_for_an_out_of_scope_retained_citation() {
    disabled_recording_retry(true);
}

#[test]
fn disabled_evidence_retry_refuses_a_replacement_for_a_stale_retained_citation() {
    disabled_recording_retry(false);
}

#[test]
fn multi_index_trail_export_counts_each_foreign_row_and_preserves_eligible_activity() -> Result<()>
{
    use airk_core::workbench_records::transfer::{Item, Refusal};
    let (_temp, control) = installation();
    let repo = bind_fixture(&control);
    let owner = scope();
    let local = launch();
    let session = local.session_id;
    let local_id = local.id;
    accepted(repo.append(&owner, local)?);
    let mut located = TRAIL
        .lines()
        .map(|line| TrailEvent::decode(line.as_bytes()).unwrap())
        .find(|row| row.event.locator().is_some())
        .unwrap()
        .draft();
    located.session_id = session;
    for byte in [31, 32] {
        located.id = id(byte);
        let foreign = IndexId::from_identity(Incarnation::from_bytes([byte; 16]));
        let location = match &mut located.event {
            Observation::OutputAssertion { output, .. } => output,
            Observation::FileAction { source, .. } => source,
            _ => unreachable!(),
        };
        location.index_id = foreign;
        let root = location.source_root_id;
        assert!(repo.append(&owner, located.clone()).is_err());
        accepted(
            repo.append_project_event(&owner, located.clone(), |source| {
                ensure!(
                    source.index_id == foreign && source.source_root_id == root,
                    "outside_scope"
                );
                Ok(())
            })?,
        );
        let db = repo.connect(false)?.unwrap().0;
        let retained = rows::project_event(&db, owner.index, located.id)?.unwrap();
        assert_eq!(retained.index_id, owner.index);
        assert_eq!(retained.event.locator().unwrap().index_id, foreign);
        let Err(reason) = Item::from_event(transfer_origin(&owner).origin_scope, &retained) else {
            panic!("foreign row exported")
        };
        assert_eq!(reason, Refusal::MultiIndexExportUnavailable);
        let digest = payload_digest(
            airk_core::workbench_records::TRAIL_SCHEMA,
            &serde_json::to_vec(&retained)?,
        );
        let download = |expected| {
            repo.browser_transfer_detail(
                &owner,
                transfer_origin(&owner),
                RecordClass::Activity,
                located.id,
                expected,
            )
            .err()
            .unwrap()
        };
        assert_eq!(
            download(digest).downcast_ref::<Refusal>(),
            Some(&Refusal::MultiIndexExportUnavailable)
        );
        assert_eq!(
            download(airk_core::identity::Sha256Digest::from_bytes([0; 32]))
                .downcast_ref::<Refusal>(),
            Some(&Refusal::PreviewChanged)
        );
    }
    let result = repo.export_scoped(&transfer_scope(&owner), vec![RecordClass::Activity], None)?;
    assert_eq!(result.bundle.omissions().len(), 2);
    assert_eq!(result.receipt()["outside_scope_count"], 2);
    assert_eq!(
        result
            .bundle
            .items()
            .map(|(item, _)| item.key().id)
            .collect::<Vec<_>>(),
        [local_id]
    );
    Ok(())
}
