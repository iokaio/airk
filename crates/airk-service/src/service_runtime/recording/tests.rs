// SPDX-License-Identifier: Apache-2.0
use super::*;
use airk_core::identity::Sha256Digest;
use airk_core::{
    catalog_management::CatalogSource,
    index_catalog::{QueryProject, QueryProjectId},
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

/// The entry of a group with these subtrees, or its member in the folder.
fn detail(
    selection: &WindowScopeSelection,
    entity: &CatalogEntity,
    subtrees: &[(u8, &str)],
) -> CatalogDetail {
    let scope = CatalogRevision::try_from(3).unwrap();
    let item = match *entity {
        CatalogEntity::Project { id } => CatalogItem::Project(QueryProject {
            id,
            name: "Fixture".into(),
            definition_revision: CatalogRevision::INITIAL,
            scope_revision: scope,
            defaults_revision: CatalogRevision::INITIAL,
            default_indexes: Vec::new(),
            description: None,
            group: Default::default(),
        }),
        CatalogEntity::Membership {
            project_id,
            index_id,
        } => {
            assert_eq!(index_id, index(1));
            let subtrees: Vec<_> = subtrees.iter().map(|&(r, path)| (root(r), path)).collect();
            CatalogItem::Membership(airk_host::catalog_test_fixture::subtree_member(
                project_id, index_id, scope, &subtrees,
            ))
        }
        _ => panic!("expected a group lookup"),
    };
    CatalogDetail {
        namespace: selection.namespace,
        revision: selection.expected_catalog_revision,
        item: Some(item),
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
            let project_id = match *entity {
                CatalogEntity::Membership { project_id, .. } => {
                    looked_up.push(project_id);
                    project_id
                }
                CatalogEntity::Project { id } => id,
                _ => panic!("expected a group lookup"),
            };
            let subtrees: &[(u8, &str)] = if project_id == project(2) {
                &[(1, ""), (3, "prefix"), (4, "")]
            } else if project_id == project(3) {
                &[(2, ""), (3, "other"), (5, "")]
            } else {
                panic!("recording consulted an ungranted project");
            };
            Ok(detail(&selection, entity, subtrees))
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
    let partial = selection(&[2]);
    let result = recording_roots(
        index(1),
        &partial,
        partial.expected_catalog_revision,
        page(&partial, vec![source(1, 1, true)]),
        |entity| Ok(detail(&partial, entity, &[(1, "prefix")])),
    );
    assert!(
        result.unwrap().is_empty(),
        "partial grants have no whole roots"
    );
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
        |entity| {
            let mut detail = detail(&selection, entity, &[(1, "")]);
            detail.revision = CatalogRevision::try_from(14).unwrap();
            Ok(detail)
        },
    );
    assert!(result.is_err());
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
