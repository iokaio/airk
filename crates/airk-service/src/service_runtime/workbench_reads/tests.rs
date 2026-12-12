// SPDX-License-Identifier: Apache-2.0
use super::*;
use airk_core::{
    agent_scope::ResolvedOpenScope,
    identity::Incarnation,
    index_catalog::{IndexDefinition, QueryProject, SourceImportState},
    scoped_reads::{SelectionOwnerKind, SelectionScopeRef},
    service::{ProjectRegistration, WindowScopeSelection},
    usage::ClientFamily,
    workbench_records::reads::WorkListView,
};

const PARTIAL: IndexId = IndexId::from_identity(Incarnation::from_bytes([1; 16]));
const WHOLE: IndexId = IndexId::from_identity(Incarnation::from_bytes([2; 16]));
const LIMITED_ROOT: SourceRootId = SourceRootId::from_identity(Incarnation::from_bytes([3; 16]));
const FULL_ROOT: SourceRootId = SourceRootId::from_identity(Incarnation::from_bytes([4; 16]));
const DISABLED_ROOT: SourceRootId = SourceRootId::from_identity(Incarnation::from_bytes([5; 16]));
const CHOSEN: QueryProjectId = QueryProjectId::from_identity(Incarnation::from_bytes([6; 16]));
const OTHER: QueryProjectId = QueryProjectId::from_identity(Incarnation::from_bytes([7; 16]));
const NAMESPACE: Incarnation = Incarnation::from_bytes([8; 16]);
const IDENTITY: Sha256Digest = Sha256Digest::from_bytes([9; 32]);

fn fixture() -> CatalogListing {
    let revision = CatalogRevision::INITIAL;
    let project = |id, name: &str| QueryProject {
        id,
        name: name.into(),
        definition_revision: revision,
        scope_revision: revision,
        defaults_revision: revision,
        default_indexes: Vec::new(),
        description: None,
    };
    let index = |id, name: &str| IndexDefinition {
        id,
        name: name.into(),
        backing: ProjectRegistration::new(name.into(), format!("{name}-data"), "main".into())
            .unwrap(),
        definition_revision: revision,
        source_revision: revision,
        policy: None,
        tombstone: false,
        source_import: SourceImportState::Complete,
        description: None,
    };
    let membership = |project_id, index_id, scope| Membership {
        project_id,
        index_id,
        revision,
        scope,
    };
    let source = |id, index_id, path: &str, enabled| CatalogSource {
        id,
        index_id,
        canonical_path: path.into(),
        owner: true,
        enabled,
        aliases: Vec::new(),
    };
    CatalogListing {
        namespace: NAMESPACE,
        revision: Some(revision),
        indexes: vec![index(PARTIAL, "limited"), index(WHOLE, "whole")],
        projects: vec![project(CHOSEN, "chosen"), project(OTHER, "other")],
        memberships: vec![
            membership(
                CHOSEN,
                PARTIAL,
                vec![ScopeAtom {
                    source_root_id: LIMITED_ROOT,
                    kind: PathScope::Exact,
                    path: "allowed.txt".into(),
                }],
            ),
            membership(
                OTHER,
                PARTIAL,
                vec![ScopeAtom {
                    source_root_id: LIMITED_ROOT,
                    kind: PathScope::Subtree,
                    path: String::new(),
                }],
            ),
            membership(
                CHOSEN,
                WHOLE,
                vec![
                    ScopeAtom {
                        source_root_id: FULL_ROOT,
                        kind: PathScope::Subtree,
                        path: String::new(),
                    },
                    ScopeAtom {
                        source_root_id: DISABLED_ROOT,
                        kind: PathScope::Subtree,
                        path: String::new(),
                    },
                ],
            ),
        ],
        sources: vec![
            source(LIMITED_ROOT, PARTIAL, "limited", true),
            source(FULL_ROOT, WHOLE, "whole", true),
            source(DISABLED_ROOT, WHOLE, "disabled", false),
        ],
    }
}

fn scope_ref(owner: SelectionOwnerKind) -> SelectionScopeRef {
    SelectionScopeRef {
        owner,
        grant_nonce: Incarnation::from_bytes([10; 16]),
        service_instance: Incarnation::from_bytes([11; 16]),
        scope_identity: IDENTITY,
        catalog_revision: CatalogRevision::INITIAL,
    }
}

fn open_scope(direct_index_ids: Vec<IndexId>) -> ResolvedOpenScope {
    ResolvedOpenScope {
        index_ids: vec![PARTIAL, WHOLE],
        direct_index_ids,
        project_ids: vec![CHOSEN],
    }
}

fn private_grant() -> tools_call::SelectionGrant {
    tools_call::SelectionGrant {
        selection: WindowScopeSelection {
            namespace: NAMESPACE,
            expected_catalog_revision: CatalogRevision::INITIAL,
            index_ids: vec![PARTIAL, WHOLE],
            project_ids: vec![CHOSEN],
        },
        scope_identity: IDENTITY,
        selection_ref: scope_ref(SelectionOwnerKind::Window),
    }
}

fn open_read<'a>(listing: &'a CatalogListing, scope: &'a ResolvedOpenScope) -> Admission<'a> {
    Admission {
        listing,
        indexes: &scope.index_ids,
        identity: IDENTITY,
        revision: CatalogRevision::INITIAL,
        caller: Caller::Loopback,
        related: RelatedScope::Open {
            selection: scope_ref(SelectionOwnerKind::Agent),
            namespace: NAMESPACE,
            scope,
            client: ClientFamily::Cli,
        },
    }
}

fn private_read<'a>(
    listing: &'a CatalogListing,
    grant: &'a tools_call::SelectionGrant,
) -> Admission<'a> {
    Admission {
        listing,
        indexes: &grant.selection.index_ids,
        identity: IDENTITY,
        revision: CatalogRevision::INITIAL,
        caller: Caller::Owner,
        related: RelatedScope::Private {
            grant,
            client: ClientFamily::Workbench,
        },
    }
}

#[test]
fn open_and_private_work_lists_use_the_selected_memberships() {
    let listing = fixture();
    let open = open_scope(Vec::new());
    let private = private_grant();
    let roots = BTreeSet::from([LIMITED_ROOT]);
    let mut request = WorkList {
        view: WorkListView::List,
        project_id: CHOSEN,
        classes: None,
        retention: None,
        limit: None,
        max_bytes: None,
        cursor: None,
    };
    for admission in [open_read(&listing, &open), private_read(&listing, &private)] {
        request.project_id = CHOSEN;
        let project = admit_project(&admission, PARTIAL, &roots, &request).unwrap();
        assert_eq!(project.atoms.len(), 1);
        assert_eq!(project.atoms[0].path, "allowed.txt");
        assert!(!project.whole_index);
        request.project_id = OTHER;
        assert!(admit_project(&admission, PARTIAL, &roots, &request).is_none());
    }
    let direct = open_scope(vec![PARTIAL]);
    assert!(
        admit_project(&open_read(&listing, &direct), PARTIAL, &roots, &request)
            .unwrap()
            .whole_index
    );
}

#[test]
fn partial_open_trail_is_refused_and_its_index_is_not_a_recording_owner() {
    let listing = fixture();
    let scope = open_scope(Vec::new());
    let admission = open_read(&listing, &scope);
    let mut roots = BTreeSet::from([LIMITED_ROOT]);
    assert!(matches!(
        restrict_roots(&admission, PARTIAL, true, &mut roots),
        Err(SelectionRead::Refused("scoped_read_unavailable"))
    ));
    assert_eq!(
        recording_owners(&admission).collect::<Vec<_>>(),
        [(WHOLE, false)]
    );

    let direct = open_scope(vec![PARTIAL]);
    assert_eq!(
        recording_owners(&open_read(&listing, &direct)).collect::<Vec<_>>(),
        [(PARTIAL, false), (WHOLE, false)]
    );
}

#[test]
fn partial_private_index_can_only_resolve_an_exact_mcp_recording() {
    let listing = fixture();
    let grant = private_grant();
    let admission = private_read(&listing, &grant);
    let mut roots = BTreeSet::from([LIMITED_ROOT]);
    assert!(matches!(
        restrict_roots(&admission, PARTIAL, true, &mut roots),
        Ok(true)
    ));
    assert!(roots.is_empty());
    assert_eq!(
        recording_owners(&admission).collect::<Vec<_>>(),
        [(PARTIAL, true), (WHOLE, false)]
    );
    let mut roots = BTreeSet::from([LIMITED_ROOT]);
    assert!(matches!(
        restrict_roots(&admission, PARTIAL, false, &mut roots),
        Err(SelectionRead::Refused("scoped_read_unavailable"))
    ));
}

#[test]
fn trail_members_use_each_indexes_own_selected_paths() {
    let listing = fixture();
    let open = open_scope(Vec::new());
    let private = private_grant();
    let members = trail_members(&private_read(&listing, &private));
    let partial = &members[&PARTIAL];
    assert!(partial.whole_roots.is_empty());
    assert_eq!(
        partial.paths.as_deref(),
        Some(
            [ScopeAtom {
                source_root_id: LIMITED_ROOT,
                kind: PathScope::Exact,
                path: "allowed.txt".into(),
            }]
            .as_slice()
        )
    );
    let whole = &members[&WHOLE];
    assert!(whole.whole_roots.contains(&FULL_ROOT));
    assert_eq!(
        whole
            .roots
            .iter()
            .map(|source| source.id)
            .collect::<Vec<_>>(),
        [FULL_ROOT]
    );

    let members = trail_members(&open_read(&listing, &open));
    assert!(members[&PARTIAL].paths.as_ref().unwrap().is_empty());
    assert!(members[&WHOLE].whole_roots.contains(&FULL_ROOT));
    let direct = open_scope(vec![PARTIAL]);
    let members = trail_members(&open_read(&listing, &direct));
    assert_eq!(
        members[&PARTIAL].whole_roots,
        BTreeSet::from([LIMITED_ROOT])
    );
    assert!(members[&PARTIAL].paths.is_none());
}
