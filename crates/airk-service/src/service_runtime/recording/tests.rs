// SPDX-License-Identifier: Apache-2.0
use super::*;
use airk_core::{
    catalog_management::CatalogSource,
    index_catalog::{Membership, PathScope, QueryProjectId, ScopeAtom},
};

fn index(byte: u8) -> IndexId {
    IndexId::from_identity(Incarnation::from_bytes([byte; 16]))
}

fn project(byte: u8) -> QueryProjectId {
    QueryProjectId::from_identity(Incarnation::from_bytes([byte; 16]))
}

fn root(byte: u8) -> SourceRootId {
    SourceRootId::from_identity(Incarnation::from_bytes([byte; 16]))
}

fn selection(projects: &[u8]) -> WindowScopeSelection {
    WindowScopeSelection {
        namespace: Incarnation::from_bytes([20; 16]),
        expected_catalog_revision: CatalogRevision::try_from(13).unwrap(),
        index_ids: vec![index(1)],
        project_ids: projects.iter().map(|&p| project(p)).collect(),
    }
}

fn source(source_index: u8, source_root: u8, enabled: bool) -> CatalogItem {
    CatalogItem::Source(CatalogSource {
        id: root(source_root),
        index_id: index(source_index),
        canonical_path: format!("C:/fixture/source-{source_root}"),
        owner: false,
        enabled,
        aliases: Vec::new(),
    })
}

fn page(selection: &WindowScopeSelection, items: Vec<CatalogItem>) -> CatalogPage {
    CatalogPage {
        namespace: selection.namespace,
        revision: selection.expected_catalog_revision,
        items,
        continuation: None,
    }
}

fn member(
    selection: &WindowScopeSelection,
    project_id: QueryProjectId,
    atoms: &[(u8, PathScope, &str)],
) -> CatalogDetail {
    CatalogDetail {
        namespace: selection.namespace,
        revision: selection.expected_catalog_revision,
        item: Some(CatalogItem::Membership(Membership {
            project_id,
            index_id: index(1),
            revision: CatalogRevision::try_from(3).unwrap(),
            scope: atoms
                .iter()
                .map(|&(r, kind, path)| ScopeAtom {
                    source_root_id: root(r),
                    kind,
                    path: path.into(),
                })
                .collect(),
        })),
    }
}

#[test]
fn recording_uses_only_whole_enabled_roots_of_granted_projects() -> Result<()> {
    let selection = selection(&[2, 3]);
    let page = page(
        &selection,
        vec![
            source(1, 1, true),
            source(1, 2, true),
            source(1, 3, true),
            source(1, 4, false),
            source(9, 5, true),
            source(1, 6, true),
        ],
    );
    let mut looked_up = Vec::new();
    let roots = recording_roots(
        index(1),
        &selection,
        selection.expected_catalog_revision,
        page,
        |entity| {
            let CatalogEntity::Membership {
                project_id,
                index_id,
            } = *entity
            else {
                panic!("expected membership lookup")
            };
            assert_eq!(index_id, index(1));
            looked_up.push(project_id);
            let atoms: &[(u8, PathScope, &str)] = if project_id == project(2) {
                &[
                    (1, PathScope::Subtree, ""),
                    (3, PathScope::Subtree, "prefix"),
                    (4, PathScope::Subtree, ""),
                ]
            } else if project_id == project(3) {
                &[
                    (2, PathScope::Subtree, ""),
                    (3, PathScope::Exact, "file.txt"),
                    (5, PathScope::Subtree, ""),
                ]
            } else {
                panic!("recording consulted an ungranted project");
            };
            Ok(member(&selection, project_id, atoms))
        },
    )?;
    assert_eq!(looked_up, [project(2), project(3)]);
    assert_eq!(
        roots.into_keys().collect::<BTreeSet<_>>(),
        BTreeSet::from([root(1), root(2)])
    );
    Ok(())
}

#[test]
fn recording_keeps_partial_grants_without_inventing_whole_roots() {
    for (kind, path) in [
        (PathScope::Subtree, "prefix"),
        (PathScope::Exact, "file.txt"),
    ] {
        let selection = selection(&[2]);
        let result = recording_roots(
            index(1),
            &selection,
            selection.expected_catalog_revision,
            page(&selection, vec![source(1, 1, true)]),
            |_| Ok(member(&selection, project(2), &[(1, kind, path)])),
        );
        assert!(
            result.unwrap().is_empty(),
            "partial grants have no whole roots"
        );
    }
    let selection = selection(&[]);
    let result = recording_roots(
        index(1),
        &selection,
        selection.expected_catalog_revision,
        page(&selection, vec![source(1, 1, true)]),
        |_| panic!("recording looked up membership without any granted project"),
    );
    assert_eq!(result.unwrap().into_keys().collect::<Vec<_>>(), [root(1)]);
}

#[test]
fn recording_refuses_membership_from_another_catalog_revision() {
    let selection = selection(&[2]);
    let result = recording_roots(
        index(1),
        &selection,
        selection.expected_catalog_revision,
        page(&selection, vec![source(1, 1, true)]),
        |_| {
            let mut detail = member(&selection, project(2), &[(1, PathScope::Subtree, "")]);
            detail.revision = CatalogRevision::try_from(14).unwrap();
            Ok(detail)
        },
    );
    assert!(result.is_err());
}

#[test]
fn browser_recording_requires_the_exact_admitted_indexes_and_admin_project() {
    use airk_core::{
        combined_reads::{MemberAvailability, ResolvedMember},
        scoped_reads::ScopeSelectionObservation,
    };
    let selection = selection(&[2]);
    let instance = Incarnation::from_bytes([7; 16]);
    let digest = Sha256Digest::from_bytes([8; 32]);
    let reference = SelectionScopeRef {
        owner: SelectionOwnerKind::Admin,
        scope_identity: digest,
        catalog_revision: selection.expected_catalog_revision,
        service_instance: instance,
        grant_nonce: Incarnation::from_bytes([9; 16]),
    };
    let resolved = ResolvedSelection {
        project_ids: vec![project(2)],
        members: vec![ResolvedMember {
            index_id: index(1),
            memberships: Vec::new(),
            scope: Vec::new(),
        }],
        selection: ScopeSelectionObservation {
            owner: reference.owner,
            scope_identity: digest,
            catalog_revision: reference.catalog_revision,
        },
        member_availability: MemberAvailability::Report,
    };
    let check = |reference: &SelectionScopeRef,
                 requested: &WindowScopeSelection,
                 project_id,
                 scope| {
        check_browser_recording_scope(instance, project_id, reference, &resolved, requested, scope)
    };
    assert_eq!(check(&reference, &selection, project(2), digest), Ok(()));
    assert_eq!(
        check(&reference, &selection, project(3), digest),
        Err(Code::RecordingScopeStale)
    );
    assert_eq!(
        check(
            &reference,
            &selection,
            project(2),
            Sha256Digest::from_bytes([10; 32])
        ),
        Err(Code::RecordingScopeStale)
    );
    let mut wrong = reference;
    wrong.service_instance = Incarnation::from_bytes([11; 16]);
    assert_eq!(
        check(&wrong, &selection, project(2), digest),
        Err(Code::RecordingScopeStale)
    );
    wrong = reference;
    wrong.owner = SelectionOwnerKind::Window;
    assert_eq!(
        check(&wrong, &selection, project(2), digest),
        Err(Code::RecordingScopeStale)
    );
    wrong = reference;
    wrong.catalog_revision = CatalogRevision::try_from(14).unwrap();
    assert_eq!(
        check(&wrong, &selection, project(2), digest),
        Err(Code::RecordingScopeStale)
    );
    let mut multi_index = selection.clone();
    multi_index.index_ids.push(index(2));
    assert_eq!(
        check(&reference, &multi_index, project(2), digest),
        Err(Code::RecordingScopeStale)
    );
    let mut both = resolved;
    both.members.push(ResolvedMember {
        index_id: index(2),
        memberships: Vec::new(),
        scope: Vec::new(),
    });
    assert_eq!(
        check_browser_recording_scope(
            instance,
            project(2),
            &reference,
            &both,
            &multi_index,
            digest
        ),
        Ok(())
    );
    multi_index.index_ids.push(index(2));
    assert_eq!(
        check_browser_recording_scope(
            instance,
            project(2),
            &reference,
            &both,
            &multi_index,
            digest
        ),
        Err(Code::RecordingScopeStale)
    );
}

#[test]
fn multi_index_recording_binds_write_turn_to_nearest_root_and_read_only_to_project_order()
-> Result<()> {
    let temp = airk_host::test_support::tempdir()?;
    let paths = ["documents", "workspace", "workspace/code"];
    for name in paths {
        std::fs::create_dir(temp.path().join(name))?;
    }
    let child = temp.path().join("workspace/code/src");
    std::fs::create_dir(&child)?;
    let members: Vec<RecordingMember> = paths
        .into_iter()
        .zip([3, 2, 1])
        .map(|(name, n)| (index(n), [(root(n), temp.path().join(name))].into()))
        .collect();
    // Decision 88: the write root is the nearest root and the folder below it.
    assert_eq!(
        recording_owner(&members, &child, false),
        Ok((
            index(1),
            false,
            Some(WriteRoot {
                source_root_id: root(1),
                source_root: temp.path().join("workspace/code"),
                write_folder: PathBuf::from("src"),
            })
        ))
    );
    assert_eq!(
        recording_owner(&members, &child, true),
        Ok((index(3), false, None))
    );
    assert_eq!(
        recording_owner(&members, temp.path(), false),
        Ok((index(3), true, None))
    );
    Ok(())
}

#[test]
fn recording_orders_project_defaults_before_remaining_selected_indexes() -> Result<()> {
    let mut selected = selection(&[4, 2, 4]);
    selected.index_ids = [5, 1, 3, 2].map(index).into();
    let mut projects = Vec::new();
    let ordered = ordered_recording_indexes(&selected, |id| {
        projects.push(id);
        Ok(if id == project(2) {
            vec![index(3), index(9)]
        } else {
            vec![index(3), index(2)]
        })
    })?;
    assert_eq!(projects, [project(2), project(4)]);
    assert_eq!(ordered, [index(3), index(2), index(1), index(5)]);
    Ok(())
}

#[cfg(windows)]
#[test]
fn unreadable_nested_root_refuses_a_readable_enclosing_recording_owner() -> Result<()> {
    use std::os::windows::fs::OpenOptionsExt;
    use windows_sys::Win32::Storage::FileSystem::FILE_FLAG_BACKUP_SEMANTICS;
    let folder = airk_host::test_support::tempdir()?;
    let outer = folder.path().canonicalize()?;
    let nested = outer.join("nested");
    std::fs::create_dir(&nested)?;
    let members = [
        (index(1), [(root(1), outer.clone())].into()),
        (index(2), [(root(2), nested.clone())].into()),
    ];
    let exclusive = std::fs::OpenOptions::new()
        .read(true)
        .share_mode(0)
        .custom_flags(FILE_FLAG_BACKUP_SEMANTICS)
        .open(&nested)?;
    assert_eq!(
        recording_owner(&members, &outer, false),
        Err(Code::RecordingScopeStale)
    );
    drop(exclusive);
    assert_eq!(
        recording_owner(&members, &nested, false),
        Ok((
            index(2),
            false,
            Some(WriteRoot {
                source_root_id: root(2),
                source_root: nested.clone(),
                write_folder: PathBuf::new(),
            })
        ))
    );
    Ok(())
}

#[test]
fn host_activity_requires_the_registered_connection_process_session_and_click() -> Result<()> {
    let scratch = airk_ipc::test_support::PrivateTempDir::new()?;
    let inc = |n| Incarnation::from_bytes([n; 16]);
    let id = |n| WorkbenchId::try_from(inc(n)).unwrap();
    let connection = inc(9);
    let registry = Registry::new(inc(1), scratch.path())?;
    let handle = registry.register_fixture(
        TurnBinding {
            service_instance: inc(1),
            owner: inc(2),
            conversation: id(3),
            click: id(4),
            process_owner: inc(5),
            scope: Sha256Digest::from_bytes([6; 32]),
            index: index(7),
            roots: [root(8)].into(),
            other_indexes: Default::default(),
            write_folder_outside_project: false,
            write_root: None,
            cwd: scratch.path().canonicalize()?,
            client: Client::ClaudeCode,
            expected_vendor_session: None,
        },
        || true,
    )?;
    let binding = wire::HostActivityBinding {
        conversation_id: id(3),
        click_id: id(4),
        process_owner_id: inc(5),
        session_id: handle.session(),
    };
    let turn = BoundTurn {
        connection,
        handle,
        process_owner: inc(5),
        conversation: id(3),
        click: id(4),
        client: Client::ClaudeCode,
        participant: None,
        vendor_bound: false,
        vendor_turn: None,
        child_policy: None,
        children: Default::default(),
        recording_index: IndexId::from_identity(inc(10)),
        evidence: Arc::new(evidence::Grant::new(
            WindowScopeSelection {
                namespace: inc(101),
                expected_catalog_revision: CatalogRevision::INITIAL,
                index_ids: vec![IndexId::from_identity(inc(10))],
                project_ids: Vec::new(),
            },
            RecordingSelection::fixture(inc(1), Sha256Digest::from_bytes([1; 32]))?,
        )),
    };
    assert!(turn.admits_activity(connection, binding));
    assert!(!turn.admits_activity(inc(99), binding));
    for other in [
        wire::HostActivityBinding {
            session_id: id(99),
            ..binding
        },
        wire::HostActivityBinding {
            conversation_id: id(99),
            ..binding
        },
        wire::HostActivityBinding {
            click_id: id(99),
            ..binding
        },
        wire::HostActivityBinding {
            process_owner_id: inc(99),
            ..binding
        },
    ] {
        assert!(!turn.admits_activity(connection, other));
    }
    Ok(())
}
