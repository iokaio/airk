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
    assert_eq!(roots, BTreeSet::from([root(1), root(2)]));
    Ok(())
}

#[test]
fn recording_refuses_prefix_only_file_only_and_index_only_grants() {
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
        assert!(result.is_err(), "a partial root grant admitted recording");
    }
    let selection = selection(&[]);
    let result = recording_roots(
        index(1),
        &selection,
        selection.expected_catalog_revision,
        page(&selection, vec![source(1, 1, true)]),
        |_| panic!("recording looked up membership without any granted project"),
    );
    assert!(result.is_err());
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
fn browser_recording_requires_one_index_and_the_exact_admin_project() {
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
    let check =
        |reference: &SelectionScopeRef, requested: &WindowScopeSelection, project_id, scope| {
            browser_recording_index(instance, project_id, reference, &resolved, requested, scope)
        };
    assert_eq!(
        check(&reference, &selection, project(2), digest),
        Ok(index(1))
    );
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
}
