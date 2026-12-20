// SPDX-License-Identifier: Apache-2.0
//! Inert native construction of frozen read authority. This issues no credential.
//! The two authority sources are an in-memory W4/A2 selection and a U105 open
//! agent read; reviewed catalog grants were removed (change-log entry 68 part 3).
use airk_core::{
    catalog_management::{CatalogEntity, CatalogItem, CatalogSource},
    group_rules::GroupMember,
    identity::Incarnation,
    index_catalog::{
        IndexDefinition, IndexId, MAX_SELECTION, MAX_SOURCE_ROOTS, Membership, PathScope,
        QueryProject, QueryProjectId, SourceImportState, unique_bounded,
    },
    scoped_reads::{ScopeReadRefused, SelectionScopeRef, SourceDescriptor},
    service::WindowScopeSelection,
};
use airk_kernel::scoped_reads::{OpenReadAuthority, SelectionReadAuthority};
use airk_store::service::registry::{ServiceRegistry, catalog};
use anyhow::{Result, ensure};
use std::collections::{BTreeMap, BTreeSet};

/// One index of an in-memory W4/A2 selection grant, as the owning plane
/// resolved it (selection authority spec §3.2 step 4). Carried only on the
/// in-process admission call; never on a `ControlMethod`. The read projects
/// are computed by the builder, never supplied.
#[derive(Clone, Debug)]
pub struct SelectionConnectRequest {
    pub selection_ref: SelectionScopeRef,
    pub window_selection: WindowScopeSelection,
    pub index_id: IndexId,
}
impl SelectionConnectRequest {
    /// The index is one of the selection's; the selection names at least one
    /// project (§3.5) and was granted at exactly the ref's revision.
    fn validate(&self) -> Result<()> {
        let selection = &self.window_selection;
        unique_bounded(&selection.index_ids, MAX_SELECTION)?;
        unique_bounded(&selection.project_ids, MAX_SELECTION)?;
        ensure!(
            selection.index_ids.contains(&self.index_id)
                && !selection.project_ids.is_empty()
                && selection.expected_catalog_revision == self.selection_ref.catalog_revision,
            ScopeReadRefused
        );
        Ok(())
    }
}

/// Build the read authority of one index of a selection grant at exactly the
/// grant's catalog revision. Read-only (`catalog_state`/`catalog_detail`);
/// it writes nothing and creates no `GrantId` (§3.8). The caller holds the
/// gate's issue ticket at that same revision and rechecks it at delivery.
pub fn build_selection_read_authority(
    registry: &mut ServiceRegistry,
    request: &SelectionConnectRequest,
) -> Result<SelectionReadAuthority> {
    Ok(CatalogReadPlan::new(
        registry,
        request.window_selection.namespace,
        request.selection_ref,
    )
    .selection_member(request)?
    .authority)
}

/// Catalog data used by one native admission. Worker issue and delivery retain their live gates.
pub struct CatalogReadPlan<'a> {
    registry: &'a mut ServiceRegistry,
    namespace: Incarnation,
    selection: SelectionScopeRef,
    projects: BTreeMap<QueryProjectId, (QueryProject, Vec<GroupMember>)>,
    policy_indexes: BTreeMap<IndexId, IndexDefinition>,
    window: BTreeMap<IndexId, ObservedReadMember<SelectionReadAuthority>>,
}

/// The validated authority and the catalog descriptions of precisely its sources.
pub struct ObservedReadMember<A> {
    index: IndexDefinition,
    sources: Vec<CatalogSource>,
    authority: A,
}

impl<A> ObservedReadMember<A> {
    pub fn authority(&self) -> &A {
        &self.authority
    }

    pub fn into_parts(self) -> (IndexDefinition, Vec<CatalogSource>, A) {
        (self.index, self.sources, self.authority)
    }
}

impl<'a> CatalogReadPlan<'a> {
    pub fn new(
        registry: &'a mut ServiceRegistry,
        namespace: Incarnation,
        selection: SelectionScopeRef,
    ) -> Self {
        Self {
            registry,
            namespace,
            selection,
            projects: BTreeMap::new(),
            policy_indexes: BTreeMap::new(),
            window: BTreeMap::new(),
        }
    }

    fn check_catalog(&self) -> Result<()> {
        let state = self.registry.catalog_state()?.ok_or(ScopeReadRefused)?;
        let capabilities = catalog::capabilities();
        ensure!(
            state.activated
                && state.namespace == self.namespace
                && state.revision == self.selection.catalog_revision
                && state.authority_contract == 1
                && state.policy_contract
                    <= airk_store::service::registry::catalog::SUPPORTED_POLICY_CONTRACT
                && capabilities.supports(state.schema, 1, state.policy_contract),
            ScopeReadRefused
        );
        Ok(())
    }

    fn detail(&mut self, entity: CatalogEntity) -> Result<Option<CatalogItem>> {
        let result = self
            .registry
            .catalog_detail(&entity, Some(self.selection.catalog_revision))?;
        ensure!(
            result.namespace == self.namespace
                && result.revision == self.selection.catalog_revision,
            ScopeReadRefused
        );
        Ok(result.item)
    }

    fn index(&mut self, id: IndexId) -> Result<IndexDefinition> {
        self.check_catalog()?;
        let Some(CatalogItem::Index(index)) = self.detail(CatalogEntity::Index { id })? else {
            return Err(ScopeReadRefused.into());
        };
        require_policy_ready(self.registry, &index)?;
        if index.policy.is_some() {
            self.policy_indexes.insert(id, index.clone());
        }
        Ok(index)
    }

    /// Membership, source definitions and policy references are versioned by
    /// the catalog. A referenced policy's application receipt can change at
    /// the same revision, including for a member omitted by later narrowing.
    pub fn delivery_policies(self) -> Vec<IndexDefinition> {
        self.policy_indexes.into_values().collect()
    }

    pub fn check_delivery(&self, policies: &[IndexDefinition]) -> Result<()> {
        self.check_catalog()?;
        ensure!(
            self.registry.catalog_pending_fence()?.is_none(),
            ScopeReadRefused
        );
        for index in policies {
            require_policy_ready(self.registry, index)?;
        }
        self.check_catalog()?;
        ensure!(
            self.registry.catalog_pending_fence()?.is_none(),
            ScopeReadRefused
        );
        Ok(())
    }

    pub fn projects(&self, ids: &[QueryProjectId]) -> Result<Vec<QueryProject>> {
        ids.iter()
            .map(|id| {
                self.projects
                    .get(id)
                    .map(|(project, _)| project.clone())
                    .ok_or_else(|| ScopeReadRefused.into())
            })
            .collect()
    }

    pub fn selection_member(
        &mut self,
        request: &SelectionConnectRequest,
    ) -> Result<ObservedReadMember<SelectionReadAuthority>> {
        request.validate()?;
        ensure!(
            request.selection_ref == self.selection
                && request.window_selection.namespace == self.namespace,
            ScopeReadRefused
        );
        let index = self.index(request.index_id)?;
        let mut memberships = Vec::new();
        let mut source_ids = BTreeSet::new();
        let selected = &request.window_selection.project_ids;
        for id in selected {
            if !self.projects.contains_key(id) {
                ensure!(self.projects.len() < MAX_SELECTION, ScopeReadRefused);
                let group = self
                    .registry
                    .catalog_group(*id, Some(self.selection.catalog_revision))?;
                ensure!(group.0.id == *id, ScopeReadRefused);
                self.projects.insert(*id, group);
            }
            let (project, members) = &self.projects[id];
            // One rule that this reader cannot apply, or that needs review,
            // refuses the whole group and not only the folder that holds it.
            project.require_plain()?;
            if let Some(member) = members
                .iter()
                .find(|member| member.index_id == request.index_id)
            {
                let member = project.plain_atoms(member)?;
                source_ids.extend(member.scope.iter().map(|atom| atom.source_root_id));
                ensure!(source_ids.len() <= MAX_SOURCE_ROOTS, ScopeReadRefused);
                memberships.push(member);
            }
        }
        let mut sources = Vec::with_capacity(source_ids.len());
        for id in source_ids {
            let Some(CatalogItem::Source(source)) = self.detail(CatalogEntity::Source { id })?
            else {
                return Err(ScopeReadRefused.into());
            };
            ensure!(source.id == id, ScopeReadRefused);
            sources.push(source);
        }
        let projects = self.projects(selected)?;
        let authority =
            validate_selection_snapshot(request, &index, &projects, &memberships, &sources)?;
        Ok(ObservedReadMember {
            index,
            sources,
            authority,
        })
    }

    /// Retain each original member before a Window or Admin request narrows the roster.
    pub fn observe_window_member(
        &mut self,
        request: &SelectionConnectRequest,
    ) -> Result<&SelectionReadAuthority> {
        ensure!(self.window.len() < MAX_SELECTION, ScopeReadRefused);
        let member = self.selection_member(request)?;
        let std::collections::btree_map::Entry::Vacant(slot) = self.window.entry(request.index_id)
        else {
            return Err(ScopeReadRefused.into());
        };
        Ok(&slot.insert(member).authority)
    }

    /// Recheck applied policy while projecting the child from this plan's own observation.
    pub fn window_child(
        &mut self,
        index_id: IndexId,
        projects: &[QueryProjectId],
    ) -> Result<ObservedReadMember<SelectionReadAuthority>> {
        let mut member = self.window.remove(&index_id).ok_or(ScopeReadRefused)?;
        require_policy_ready(self.registry, &member.index)?;
        member.restrict_projects(projects)?;
        Ok(member)
    }

    pub fn require_whole_corpus(&mut self, authority: &SelectionReadAuthority) -> Result<()> {
        ensure!(authority.selection == self.selection, ScopeReadRefused);
        require_whole_corpus(self.registry, self.namespace, authority)
    }

    pub fn direct_member(
        &mut self,
        request: &OpenConnectRequest,
    ) -> Result<ObservedReadMember<OpenReadAuthority>> {
        request.validate()?;
        ensure!(
            request.namespace == self.namespace && request.selection_ref == self.selection,
            ScopeReadRefused
        );
        let index = self.index(request.index_id)?;
        let mut sources = catalog_sources(
            self.registry,
            self.namespace,
            self.selection.catalog_revision,
            request.index_id,
        )?;
        let authority = validate_open_snapshot(request, &index, &sources)?;
        sources.retain(|source| source.enabled);
        sources.sort_by_key(|source| source.id);
        Ok(ObservedReadMember {
            index,
            sources,
            authority,
        })
    }
}

impl ObservedReadMember<SelectionReadAuthority> {
    fn restrict_projects(&mut self, projects: &[QueryProjectId]) -> Result<()> {
        let authority = &mut self.authority;
        if projects == authority.project_ids {
            return Ok(());
        }
        unique_bounded(projects, MAX_SELECTION)?;
        ensure!(
            !projects.is_empty() && projects.iter().all(|id| authority.project_ids.contains(id)),
            ScopeReadRefused
        );
        // Child fingerprints include wire order. Preserve each Project's atom order and
        // place the Projects and their revisions in the requested child order.
        let order: BTreeMap<_, _> = projects.iter().copied().zip(0..).collect();
        authority.atoms.retain(|(id, _)| order.contains_key(id));
        authority.atoms.sort_by_key(|(id, _)| order[id]);
        authority
            .membership_revisions
            .retain(|(id, _)| order.contains_key(id));
        authority
            .membership_revisions
            .sort_by_key(|(id, _)| order[id]);
        authority.project_ids = projects.to_vec();
        let roots: BTreeSet<_> = authority
            .atoms
            .iter()
            .map(|(_, atom)| atom.source_root_id)
            .collect();
        authority
            .sources
            .retain(|source| roots.contains(&source.source_root_id));
        self.sources.retain(|source| roots.contains(&source.id));
        authority.validate()
    }
}

/// Pure checks of `build_selection_read_authority` over the observed catalog
/// items: those of `validate_snapshot` minus the grant, plus: every read
/// project has a current membership of the index with a non-empty scope (an
/// empty scope grants nothing, F7/N6), the read-project subset is non-empty,
/// the import is complete and every source is enabled and owned by the index.
fn validate_selection_snapshot(
    request: &SelectionConnectRequest,
    index: &IndexDefinition,
    projects: &[QueryProject],
    memberships: &[Membership],
    sources: &[CatalogSource],
) -> Result<SelectionReadAuthority> {
    request.validate()?;
    index.validate()?;
    let selected = &request.window_selection.project_ids;
    ensure!(
        index.id == request.index_id
            && !index.tombstone
            && index.source_import == SourceImportState::Complete
            && projects.len() == selected.len(),
        ScopeReadRefused
    );
    for id in selected {
        projects
            .iter()
            .find(|project| project.id == *id)
            .ok_or(ScopeReadRefused)?
            .validate()?;
    }
    let mut project_ids = Vec::new();
    let mut atoms = Vec::new();
    let mut membership_revisions = Vec::new();
    for id in selected {
        let Some(member) = memberships
            .iter()
            .find(|m| m.project_id == *id && m.index_id == request.index_id)
        else {
            continue;
        };
        member.validate()?;
        if member.scope.is_empty() {
            continue;
        }
        project_ids.push(*id);
        atoms.extend(member.scope.iter().map(|atom| (*id, atom.clone())));
        membership_revisions.push((*id, member.revision));
    }
    ensure!(
        !project_ids.is_empty()
            && memberships.iter().all(|member| {
                member.index_id == request.index_id && selected.contains(&member.project_id)
            }),
        ScopeReadRefused
    );
    let used: BTreeSet<_> = atoms.iter().map(|(_, atom)| atom.source_root_id).collect();
    ensure!(sources.len() <= MAX_SOURCE_ROOTS, ScopeReadRefused);
    let mut descriptors = Vec::new();
    for source in sources {
        ensure!(
            source.index_id == request.index_id && source.enabled,
            ScopeReadRefused
        );
        // Sources of dropped (empty-scope) memberships are not loaded twice;
        // only the used set is described, and it must be complete below.
        if used.contains(&source.id) {
            descriptors.push(SourceDescriptor {
                source_root_id: source.id,
                original_root: source.canonical_path.clone(),
            });
        }
    }
    let authority = SelectionReadAuthority {
        schema: 1,
        backing: index.backing.binding,
        index_id: request.index_id,
        project_ids,
        selection: request.selection_ref,
        atoms,
        sources: descriptors,
        membership_revisions,
        source_revision: index.source_revision,
        policy_epoch: index.policy.as_ref().map_or(0, |policy| policy.epoch.get()),
        policy_digest: index.policy.as_ref().map(|policy| policy.digest),
    };
    // Kernel validation: source set equals the atom union, per-project atoms
    // and revisions, nothing newer than the grant's revision, 48 KiB.
    authority.validate()?;
    Ok(authority)
}

/// One named index of a U105 open agent read (U106(d)), as the service's
/// agent plane resolved it: the agent-owned selection ref (its live nonce
/// was registered with the gate) and the namespace it was resolved in.
/// Carried only on the in-process admission call; never on a `ControlMethod`.
#[derive(Clone, Debug)]
pub struct OpenConnectRequest {
    pub selection_ref: SelectionScopeRef,
    pub namespace: Incarnation,
    pub index_id: IndexId,
}
impl OpenConnectRequest {
    fn validate(&self) -> Result<()> {
        ensure!(
            self.selection_ref.owner == airk_core::scoped_reads::SelectionOwnerKind::Agent,
            ScopeReadRefused
        );
        Ok(())
    }
}

/// Bound on source pages read for one index: 17 retained sources plus the
/// page that proves completion.
const MAX_OPEN_SOURCE_PAGES: usize = MAX_SOURCE_ROOTS + 1;

/// Build the read authority of one whole index for an open agent read at
/// exactly the selection's catalog revision: the index is live, its import
/// is complete, its policy is ready and every enabled source is read whole
/// (one Subtree `""` atom each). Read-only (`catalog_state`,
/// `catalog_detail`, `catalog_page`); it writes nothing and creates no grant.
/// The caller holds the gate's issue ticket at that same revision.
pub fn build_open_read_authority(
    registry: &mut ServiceRegistry,
    request: &OpenConnectRequest,
) -> Result<OpenReadAuthority> {
    Ok(
        CatalogReadPlan::new(registry, request.namespace, request.selection_ref)
            .direct_member(request)?
            .authority,
    )
}

/// A valid selection cannot observe corpus totals when any enabled root has
/// no whole-root atom. This refusal is knowable before a worker is admitted.
#[derive(Debug)]
pub struct PartialCorpusScope;

impl std::fmt::Display for PartialCorpusScope {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(airk_core::agent_scope::SCOPE_UNAVAILABLE)
    }
}

impl std::error::Error for PartialCorpusScope {}

pub fn require_whole_corpus(
    registry: &mut ServiceRegistry,
    namespace: Incarnation,
    authority: &SelectionReadAuthority,
) -> Result<()> {
    let sources = catalog_sources(
        registry,
        namespace,
        authority.selection.catalog_revision,
        authority.index_id,
    )?;
    ensure!(
        sources
            .iter()
            .filter(|source| source.enabled)
            .all(|source| {
                authority.atoms.iter().any(|(_, atom)| {
                    atom.source_root_id == source.id
                        && atom.kind == PathScope::Subtree
                        && atom.path.is_empty()
                })
            }),
        PartialCorpusScope
    );
    Ok(())
}

fn catalog_sources(
    registry: &mut ServiceRegistry,
    namespace: Incarnation,
    revision: airk_core::index_catalog::CatalogRevision,
    index_id: IndexId,
) -> Result<Vec<CatalogSource>> {
    let mut sources = Vec::new();
    let mut after = None;
    for _ in 0..MAX_OPEN_SOURCE_PAGES {
        let page = registry.catalog_page(&airk_core::catalog_management::CatalogPageRequest {
            kind: airk_core::catalog_management::CatalogKind::Sources,
            index_id: Some(index_id),
            project_id: None,
            after: after.take(),
            expected_catalog_revision: Some(revision),
            limit: MAX_SELECTION,
            max_bytes: airk_core::catalog_management::MAX_PAGE_BYTES,
        })?;
        ensure!(
            page.namespace == namespace && page.revision == revision,
            ScopeReadRefused
        );
        for item in page.items {
            let CatalogItem::Source(source) = item else {
                return Err(ScopeReadRefused.into());
            };
            sources.push(source);
            ensure!(sources.len() <= MAX_SOURCE_ROOTS, ScopeReadRefused);
        }
        match page.continuation {
            Some(next) => after = Some(next),
            None => return Ok(sources),
        }
    }
    Err(ScopeReadRefused.into())
}

/// Pure checks of `build_open_read_authority`: the index is live and
/// complete, a foreign source refuses, disabled sources are not read, and at
/// least one enabled source remains.
fn validate_open_snapshot(
    request: &OpenConnectRequest,
    index: &IndexDefinition,
    sources: &[CatalogSource],
) -> Result<OpenReadAuthority> {
    request.validate()?;
    index.validate()?;
    ensure!(
        index.id == request.index_id
            && !index.tombstone
            && index.source_import == SourceImportState::Complete
            && sources.len() <= MAX_SOURCE_ROOTS,
        ScopeReadRefused
    );
    let mut descriptors = Vec::new();
    for source in sources {
        ensure!(source.index_id == request.index_id, ScopeReadRefused);
        if source.enabled {
            descriptors.push(SourceDescriptor {
                source_root_id: source.id,
                original_root: source.canonical_path.clone(),
            });
        }
    }
    descriptors.sort_by_key(|source| source.source_root_id);
    let authority = OpenReadAuthority {
        schema: 1,
        backing: index.backing.binding,
        index_id: request.index_id,
        selection: request.selection_ref,
        sources: descriptors,
        source_revision: index.source_revision,
        policy_epoch: index.policy.as_ref().map_or(0, |policy| policy.epoch.get()),
        policy_digest: index.policy.as_ref().map(|policy| policy.digest),
    };
    // Kernel validation: agent owner, at least one source, unique roots,
    // nothing newer than the selection's revision, 48 KiB.
    authority.validate()?;
    Ok(authority)
}

/// Empty-policy indexes retain the existing metadata-only fast path. A policy
/// reference is usable only after its native removal report binds the exact
/// saved policy. Physical reclamation may continue without reviving evidence.
pub(crate) fn require_policy_ready(
    registry: &ServiceRegistry,
    index: &IndexDefinition,
) -> Result<()> {
    let Some(reference) = &index.policy else {
        return Ok(());
    };
    let snapshot = registry
        .catalog_policy_status(index.id)?
        .ok_or(ScopeReadRefused)?;
    ensure!(
        snapshot.policy.index_id == index.id
            && snapshot.policy.owner_binding == index.backing.binding
            && snapshot.policy.epoch == reference.epoch
            && snapshot.policy.identity()? == reference.digest
            && snapshot.application.as_ref().is_some_and(|report| {
                report.policy_digest == reference.digest
                    && report.operation_id == snapshot.operation_id
            }),
        ScopeReadRefused
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use airk_core::{
        identity::Sha256Digest,
        index_catalog::{CatalogRevision, PathScope, QueryProjectId, ScopeAtom, SourceRootId},
        service::ProjectRegistration,
    };

    #[derive(Clone)]
    struct Fixture {
        namespace: Incarnation,
        catalog_revision: CatalogRevision,
        index_id: IndexId,
        project_ids: Vec<QueryProjectId>,
        index: IndexDefinition,
        projects: Vec<QueryProject>,
        members: Vec<Membership>,
        sources: Vec<CatalogSource>,
    }
    impl Fixture {
        fn new() -> Result<Self> {
            let identity = Incarnation::from_bytes([1; 16]);
            let project_id = QueryProjectId::from_identity(identity);
            let index_id = IndexId::from_identity(identity);
            let source_id = SourceRootId::from_identity(identity);
            let revision = CatalogRevision::INITIAL;
            let root = std::env::current_dir()?.to_string_lossy().into_owned();
            let backing = ProjectRegistration::new(root.clone(), root.clone(), "fixture".into())?;
            let member = Membership {
                project_id,
                index_id,
                revision,
                scope: vec![ScopeAtom {
                    source_root_id: source_id,
                    kind: PathScope::Subtree,
                    path: String::new(),
                }],
            };
            Ok(Self {
                namespace: identity,
                catalog_revision: revision,
                index_id,
                project_ids: vec![project_id],
                index: IndexDefinition {
                    id: index_id,
                    name: "Fixture".into(),
                    backing,
                    definition_revision: revision,
                    source_revision: revision,
                    policy: None,
                    tombstone: false,
                    source_import: SourceImportState::Complete,
                    description: None,
                },
                projects: vec![QueryProject {
                    id: project_id,
                    name: "Project".into(),
                    definition_revision: revision,
                    scope_revision: revision,
                    defaults_revision: revision,
                    default_indexes: Vec::new(),
                    description: None,
                    group: Default::default(),
                }],
                members: vec![member],
                sources: vec![CatalogSource {
                    id: source_id,
                    index_id,
                    canonical_path: root,
                    owner: true,
                    enabled: true,
                    aliases: Vec::new(),
                }],
            })
        }
    }

    fn selection_request(f: &Fixture) -> SelectionConnectRequest {
        SelectionConnectRequest {
            selection_ref: SelectionScopeRef {
                owner: airk_core::scoped_reads::SelectionOwnerKind::Window,
                grant_nonce: Incarnation::from_bytes([0x5c; 16]),
                service_instance: Incarnation::from_bytes([0xe1; 16]),
                scope_identity: Sha256Digest::from_bytes([0x33; 32]),
                catalog_revision: f.catalog_revision,
            },
            window_selection: WindowScopeSelection {
                namespace: f.namespace,
                expected_catalog_revision: f.catalog_revision,
                index_ids: vec![f.index_id],
                project_ids: f.project_ids.clone(),
            },
            index_id: f.index_id,
        }
    }
    fn build_selection(
        f: &Fixture,
        request: &SelectionConnectRequest,
    ) -> Result<SelectionReadAuthority> {
        validate_selection_snapshot(request, &f.index, &f.projects, &f.members, &f.sources)
    }

    #[test]
    fn selection_authority_reads_current_membership_atoms_at_the_grant_revision() -> Result<()> {
        let f = Fixture::new()?;
        let request = selection_request(&f);
        let authority = build_selection(&f, &request)?;
        let project = QueryProjectId::from_identity(Incarnation::from_bytes([1; 16]));
        let source = SourceRootId::from_identity(Incarnation::from_bytes([1; 16]));
        // The current membership's atom (path ""), never the reviewed grant's
        // narrowed "selected" atom: a selection has no reviewed grant.
        assert_eq!(authority.project_ids, vec![project]);
        assert_eq!(
            authority.atoms,
            vec![(
                project,
                ScopeAtom {
                    source_root_id: source,
                    kind: PathScope::Subtree,
                    path: String::new(),
                }
            )]
        );
        assert_eq!(
            authority.membership_revisions,
            vec![(project, CatalogRevision::INITIAL)]
        );
        assert_eq!(authority.sources.len(), 1);
        assert_eq!(authority.sources[0].source_root_id, source);
        assert_eq!(authority.backing, f.index.backing.binding);
        assert_eq!(authority.selection, request.selection_ref);
        assert_eq!((authority.policy_epoch, authority.policy_digest), (0, None));
        Ok(())
    }

    #[test]
    fn window_child_uses_only_its_requested_projects_sources_and_original_grant() -> Result<()> {
        let mut fixture = Fixture::new()?;
        let first = fixture.project_ids[0];
        let second = QueryProjectId::from_identity(Incarnation::from_bytes([2; 16]));
        let third = QueryProjectId::from_identity(Incarnation::from_bytes([3; 16]));
        let other = source(&fixture, 2, true);
        fixture.sources.push(other.clone());
        for (id, root, path) in [
            (second, other.id, "docs"),
            (third, fixture.sources[0].id, "src/v1"),
        ] {
            let mut project = fixture.projects[0].clone();
            project.id = id;
            fixture.projects.push(project);
            let mut member = fixture.members[0].clone();
            member.project_id = id;
            member.scope[0].source_root_id = root;
            member.scope[0].path = path.into();
            fixture.members.push(member);
        }
        fixture.members[0].scope[0].path = "src".into();
        fixture.project_ids = vec![third, second, first];
        let request = selection_request(&fixture);
        let observed = || -> Result<_> {
            Ok(ObservedReadMember {
                index: fixture.index.clone(),
                sources: fixture.sources.clone(),
                authority: build_selection(&fixture, &request)?,
            })
        };
        let mut child = observed()?;
        child.restrict_projects(&[first, third])?;
        let root = fixture.sources[0].id;
        assert_eq!(child.sources, vec![fixture.sources[0].clone()]);
        assert_eq!(child.authority.project_ids, [first, third]);
        assert_eq!(
            child.authority.membership_revisions,
            [
                (first, CatalogRevision::INITIAL),
                (third, CatalogRevision::INITIAL)
            ]
        );
        assert_eq!(
            child
                .authority
                .atoms
                .iter()
                .map(|(id, atom)| (*id, atom.source_root_id, atom.path.as_str()))
                .collect::<Vec<_>>(),
            [(first, root, "src"), (third, root, "src/v1")]
        );
        assert_eq!(child.authority.selection, request.selection_ref);

        // Compare the complete child bytes to the ordinary one-index construction
        // at the same revision, including descriptor and Project order.
        let mut narrowed = fixture.clone();
        narrowed.project_ids = vec![first, third];
        narrowed.projects.retain(|p| p.id != second);
        narrowed.members.retain(|m| m.project_id != second);
        narrowed.sources.retain(|s| s.id != other.id);
        let expected = build_selection(&narrowed, &selection_request(&narrowed))?;
        assert_eq!(
            serde_json::to_vec(&child.authority)?,
            serde_json::to_vec(&expected)?
        );

        let foreign = QueryProjectId::from_identity(Incarnation::from_bytes([8; 16]));
        for ids in [vec![], vec![first, first], vec![first, foreign]] {
            assert!(observed()?.restrict_projects(&ids).is_err());
        }
        Ok(())
    }

    #[test]
    fn selection_authority_drops_empty_scope_memberships_and_refuses_an_empty_subset() -> Result<()>
    {
        let mut f = Fixture::new()?;
        let second = QueryProjectId::from_identity(Incarnation::from_bytes([2; 16]));
        let mut project = f.projects[0].clone();
        project.id = second;
        f.projects.push(project);
        let mut empty = f.members[0].clone();
        empty.project_id = second;
        empty.scope.clear();
        f.members.push(empty);
        let mut request = selection_request(&f);
        request.window_selection.project_ids.push(second);
        let first = QueryProjectId::from_identity(Incarnation::from_bytes([1; 16]));
        assert_eq!(build_selection(&f, &request)?.project_ids, vec![first]);
        // A selected project with no membership of the index is not read.
        let mut absent = f.clone();
        absent.members.pop();
        assert_eq!(build_selection(&absent, &request)?.project_ids, vec![first]);
        // With every membership empty or absent, the subset is empty: refused.
        let mut none = f.clone();
        none.members[0].scope.clear();
        assert!(build_selection(&none, &request).is_err());
        let mut gone = f;
        gone.members.clear();
        assert!(build_selection(&gone, &request).is_err());
        Ok(())
    }

    #[test]
    fn selection_authority_refuses_foreign_retired_unready_or_projectless_selections() -> Result<()>
    {
        let f = Fixture::new()?;
        let base = selection_request(&f);
        let mut outside = base.clone();
        outside.index_id = IndexId::from_identity(Incarnation::from_bytes([9; 16]));
        assert!(build_selection(&f, &outside).is_err(), "index outside");
        let mut projectless = base.clone();
        projectless.window_selection.project_ids.clear();
        assert!(build_selection(&f, &projectless).is_err(), "no project");
        let mut drifted = base.clone();
        drifted.selection_ref.catalog_revision = CatalogRevision::INITIAL.next()?;
        assert!(build_selection(&f, &drifted).is_err(), "revision drift");
        let mut retired = f.clone();
        retired.index.tombstone = true;
        assert!(build_selection(&retired, &base).is_err(), "retired");
        let mut pending = f.clone();
        pending.index.source_import = SourceImportState::PendingMetadata;
        assert!(build_selection(&pending, &base).is_err(), "import pending");
        let mut disabled = f.clone();
        disabled.sources[0].enabled = false;
        assert!(build_selection(&disabled, &base).is_err(), "disabled");
        let mut foreign = f.clone();
        foreign.sources[0].index_id = IndexId::from_identity(Incarnation::from_bytes([8; 16]));
        assert!(build_selection(&foreign, &base).is_err(), "foreign source");
        let mut unknown = f.clone();
        unknown.projects.clear();
        assert!(build_selection(&unknown, &base).is_err(), "unknown project");
        let mut missing = f;
        missing.sources.clear();
        assert!(build_selection(&missing, &base).is_err(), "missing source");
        Ok(())
    }

    fn open_request(f: &Fixture) -> OpenConnectRequest {
        OpenConnectRequest {
            selection_ref: SelectionScopeRef {
                owner: airk_core::scoped_reads::SelectionOwnerKind::Agent,
                grant_nonce: Incarnation::from_bytes([0x6a; 16]),
                service_instance: Incarnation::from_bytes([0xe1; 16]),
                scope_identity: Sha256Digest::from_bytes([0x44; 32]),
                catalog_revision: f.catalog_revision,
            },
            namespace: f.namespace,
            index_id: f.index_id,
        }
    }
    fn source(f: &Fixture, byte: u8, enabled: bool) -> CatalogSource {
        let mut source = f.sources[0].clone();
        source.id = SourceRootId::from_identity(Incarnation::from_bytes([byte; 16]));
        source.canonical_path = format!("{}/extra-{byte}", f.sources[0].canonical_path);
        source.owner = false;
        source.enabled = enabled;
        source
    }

    /// U106(d): one Subtree "" atom per enabled source; memberships, grants
    /// and project defaults play no part.
    #[test]
    fn open_authority_reads_every_enabled_source_whole() -> Result<()> {
        let f = Fixture::new()?;
        let request = open_request(&f);
        let mut sources = vec![source(&f, 9, true), f.sources[0].clone()];
        sources.push(source(&f, 8, false));
        let authority = validate_open_snapshot(&request, &f.index, &sources)?;
        let mut expected = vec![
            f.sources[0].id,
            SourceRootId::from_identity(Incarnation::from_bytes([9; 16])),
        ];
        expected.sort();
        assert_eq!(
            authority
                .sources
                .iter()
                .map(|source| source.source_root_id)
                .collect::<Vec<_>>(),
            expected,
            "every enabled source, the disabled one excluded"
        );
        assert_eq!(authority.selection, request.selection_ref);
        assert_eq!(authority.backing, f.index.backing.binding);
        assert_eq!(authority.source_revision, f.index.source_revision);
        assert_eq!((authority.policy_epoch, authority.policy_digest), (0, None));
        authority.fingerprint()?;
        Ok(())
    }

    #[test]
    fn open_authority_refuses_foreign_retired_incomplete_and_non_agent_reads() -> Result<()> {
        let f = Fixture::new()?;
        let request = open_request(&f);
        let build = |index: IndexDefinition, sources: Vec<CatalogSource>| {
            validate_open_snapshot(&request, &index, &sources)
        };
        let mut foreign = f.sources[0].clone();
        foreign.index_id = IndexId::from_identity(Incarnation::from_bytes([7; 16]));
        assert!(build(f.index.clone(), vec![f.sources[0].clone(), foreign]).is_err());
        let mut retired = f.index.clone();
        retired.tombstone = true;
        assert!(build(retired, f.sources.clone()).is_err(), "tombstoned");
        let mut pending = f.index.clone();
        pending.source_import = SourceImportState::PendingMetadata;
        assert!(build(pending, f.sources.clone()).is_err(), "incomplete");
        let mut other = f.index.clone();
        other.id = IndexId::from_identity(Incarnation::from_bytes([7; 16]));
        assert!(build(other, f.sources.clone()).is_err(), "other index");
        assert!(
            build(f.index.clone(), vec![source(&f, 9, false)]).is_err(),
            "no enabled source"
        );
        assert!(build(f.index.clone(), Vec::new()).is_err(), "no source");
        for owner in [
            airk_core::scoped_reads::SelectionOwnerKind::Window,
            airk_core::scoped_reads::SelectionOwnerKind::Admin,
        ] {
            let mut window = open_request(&f);
            window.selection_ref.owner = owner;
            assert!(
                validate_open_snapshot(&window, &f.index, &f.sources).is_err(),
                "{owner:?}"
            );
        }
        // A source revision newer than the selection's revision refuses.
        let mut newer = f.index.clone();
        newer.source_revision = CatalogRevision::INITIAL.next()?;
        assert!(
            build(newer, f.sources.clone()).is_err(),
            "newer source revision"
        );
        Ok(())
    }

    #[test]
    fn open_builder_does_not_create_or_upgrade_a_legacy_catalog() -> Result<()> {
        let f = Fixture::new()?;
        let directory = airk_host::test_support::tempdir()?;
        let mut registry = ServiceRegistry::open(directory.path(), f.namespace)?;
        assert!(build_open_read_authority(&mut registry, &open_request(&f)).is_err());
        assert!(registry.catalog_state()?.is_none());
        Ok(())
    }
}
