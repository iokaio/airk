// SPDX-License-Identifier: Apache-2.0
//! Inert native construction of frozen read authority. This issues no credential.
//! The two authority sources are an in-memory W4/A2 selection and a U105 open
//! agent read; reviewed catalog grants were removed (change-log entry 68 part 3).
use airk_core::{
    agent_availability::AvailabilitySnapshot,
    catalog_management::{CatalogEntity, CatalogItem, CatalogSource},
    catalog_policy::PolicySnapshot,
    group_rules::GroupMember,
    identity::Incarnation,
    index_catalog::{
        CatalogRevision, IndexDefinition, IndexId, MAX_SELECTION, MAX_SOURCE_ROOTS,
        PolicyReference, QueryProject, QueryProjectId, SourceImportState, unique_bounded,
    },
    location_selection::Location,
    read_scope::{EffectiveMember, EffectiveScope, GroupRevision, ReadAudience, ResolvedBase},
    scoped_reads::{
        MemberSelection, ReadArm, ScopeReadRefused, SelectionOwnerKind, SelectionScopeRef,
        SourceDescriptor,
    },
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
    /// Under a look: that it holds what this connection asks about the registered
    /// directories, so that it can be asked before the connection.
    pub fn require_look(&self, registry: &ServiceRegistry) -> Result<()> {
        registry.require_look(
            &self.window_selection.project_ids,
            self.selection_ref.owner == SelectionOwnerKind::Agent,
        )
    }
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
        let availability = if self.selection.owner == SelectionOwnerKind::Agent {
            Some(self.registry.agent_availability_snapshot()?)
        } else {
            None
        };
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
            // The same rule as the resolver's: only a rule inside what this
            // read asks for, and an agent may reach, can hold it for review.
            let set = project.location_set_within(members, |rule| {
                rule.at.index_id == request.index_id
                    && availability
                        .as_ref()
                        .is_none_or(|snapshot| snapshot.permits(&rule.at))
            })?;
            let arms = ReadArm::of_set(&set, request.index_id);
            if members
                .iter()
                .any(|member| member.index_id == request.index_id)
            {
                source_ids.extend(arms.iter().map(|arm| arm.include.at.source_root_id));
                ensure!(source_ids.len() <= MAX_SOURCE_ROOTS, ScopeReadRefused);
                memberships.push(GrantedArms {
                    project_id: *id,
                    revision: project.scope_revision,
                    arms,
                    exclude: ReadArm::saved_exclusions(&set, request.index_id),
                });
            }
        }
        let withheld = availability
            .as_ref()
            .map(|snapshot| agent_denials(snapshot, request.index_id))
            .transpose()?;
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
        let authority = validate_selection_snapshot(
            request,
            &index,
            &projects,
            &memberships,
            &sources,
            withheld,
        )?;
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
        let withheld = match request.member {
            Some(_) => None,
            None => Some(agent_denials(
                &self.registry.agent_availability_snapshot()?,
                request.index_id,
            )?),
        };
        let authority = validate_open_snapshot(request, &index, &sources, withheld)?;
        let read = authority.member.roots();
        sources.retain(|source| source.enabled && read.contains(&source.id));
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
        authority.arms.retain(|(id, _)| order.contains_key(id));
        authority.arms.sort_by_key(|(id, _)| order[id]);
        authority
            .membership_revisions
            .retain(|(id, _)| order.contains_key(id));
        authority
            .membership_revisions
            .sort_by_key(|(id, _)| order[id]);
        authority.project_ids = projects.to_vec();
        let roots: BTreeSet<_> = authority
            .arms
            .iter()
            .map(|(_, arm)| arm.include.at.source_root_id)
            .collect();
        authority
            .sources
            .retain(|source| roots.contains(&source.source_root_id));
        self.sources.retain(|source| roots.contains(&source.id));
        authority.scope = selection_scope(
            authority.selection.owner,
            &authority.membership_revisions,
            authority.availability_revision,
            &authority.member()?,
            authority.source_revision,
            authority.policy_epoch,
            authority.policy_digest,
        )?;
        authority.validate()
    }
}

/// One selected project's arms of the requested folder at its group revision,
/// and the group's saved exclusions there, which end the whole member.
#[derive(Clone)]
pub(crate) struct GrantedArms {
    project_id: QueryProjectId,
    revision: CatalogRevision,
    arms: Vec<ReadArm>,
    exclude: Vec<Location>,
}

/// The shared denials of one folder for an agent, with the service-wide fence.
/// A folder that agents cannot reach at all refuses.
pub(crate) fn agent_denials(
    snapshot: &AvailabilitySnapshot,
    index_id: IndexId,
) -> Result<(u64, Vec<Location>)> {
    let denials = snapshot.folder(index_id).ok_or(ScopeReadRefused)?;
    let mut withheld: Vec<Location> = denials.iter().map(|denial| denial.at.clone()).collect();
    withheld.sort();
    withheld.dedup();
    Ok((snapshot.revision, withheld))
}

/// `airk/read-scope/1` of one member of a grant: the selected groups at their
/// revisions, or the folder of an open read, with the fence for an agent.
fn selection_scope(
    owner: SelectionOwnerKind,
    groups: &[(QueryProjectId, CatalogRevision)],
    availability_revision: Option<u64>,
    member: &MemberSelection,
    source_revision: CatalogRevision,
    policy_epoch: u64,
    policy_digest: Option<airk_core::identity::Sha256Digest>,
) -> Result<airk_core::identity::Sha256Digest> {
    let base = match groups {
        [] => ResolvedBase::Folder {
            index_id: member.index_id,
        },
        [(group_id, revision)] => ResolvedBase::Group {
            group_id: *group_id,
            revision: *revision,
        },
        many => ResolvedBase::Selection {
            folders: Vec::new(),
            groups: many
                .iter()
                .map(|(group_id, revision)| GroupRevision {
                    group_id: *group_id,
                    revision: *revision,
                })
                .collect(),
        },
    };
    EffectiveScope {
        audience: if owner == SelectionOwnerKind::Agent {
            ReadAudience::Agent
        } else {
            ReadAudience::Owner
        },
        base,
        availability_revision,
        members: vec![EffectiveMember {
            index_id: member.index_id,
            source_revision,
            policy_epoch,
            policy_digest,
            include: member.include(),
            exclude: Vec::new(),
        }],
    }
    .canonical()?
    .digest()
}

/// Pure checks of `build_selection_read_authority` over the observed catalog
/// items: those of `validate_snapshot` minus the grant, plus: every read
/// project has arms in the index (a project whose rules reach nothing here
/// grants nothing, F7/N6), the read-project subset is non-empty, the import is
/// complete and every source is enabled and owned by the index.
fn validate_selection_snapshot(
    request: &SelectionConnectRequest,
    index: &IndexDefinition,
    projects: &[QueryProject],
    memberships: &[GrantedArms],
    sources: &[CatalogSource],
    withheld: Option<(u64, Vec<Location>)>,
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
    let mut arms = Vec::new();
    let mut saved: Vec<Location> = Vec::new();
    let mut membership_revisions = Vec::new();
    for id in selected {
        let Some(member) = memberships.iter().find(|m| m.project_id == *id) else {
            continue;
        };
        // A selected group's exclusions hold for the whole union, also where
        // the group itself grants nothing.
        saved.extend(member.exclude.iter().cloned());
        if member.arms.is_empty() {
            continue;
        }
        project_ids.push(*id);
        arms.extend(member.arms.iter().map(|arm| (*id, arm.clone())));
        membership_revisions.push((*id, member.revision));
    }
    ensure!(
        !project_ids.is_empty()
            && memberships
                .iter()
                .all(|member| selected.contains(&member.project_id)),
        ScopeReadRefused
    );
    let used: BTreeSet<_> = arms
        .iter()
        .map(|(_, arm)| arm.include.at.source_root_id)
        .collect();
    ensure!(sources.len() <= MAX_SOURCE_ROOTS, ScopeReadRefused);
    let mut descriptors = Vec::new();
    for source in sources {
        ensure!(
            source.index_id == request.index_id && source.enabled,
            ScopeReadRefused
        );
        // Sources of dropped memberships are not loaded twice; only the used
        // set is described, and it must be complete below.
        if used.contains(&source.id) {
            descriptors.push(SourceDescriptor {
                source_root_id: source.id,
                original_root: source.canonical_path.clone(),
            });
        }
    }
    // Saved exclusions of every selected project end the whole union (read
    // contract, section 2, step 6), and so do an agent's shared denials,
    // which compare names differently and stay a list of their own.
    let (availability_revision, withheld) = match withheld {
        Some((revision, withheld)) => (Some(revision), withheld),
        None => (None, Vec::new()),
    };
    saved.sort();
    saved.dedup();
    let mut authority = SelectionReadAuthority {
        schema: SelectionReadAuthority::SCHEMA,
        backing: index.backing.binding,
        index_id: request.index_id,
        project_ids,
        selection: request.selection_ref,
        arms,
        exclude: saved,
        withheld,
        availability_revision,
        scope: airk_core::identity::Sha256Digest::from_bytes([0; 32]),
        sources: descriptors,
        membership_revisions,
        source_revision: index.source_revision,
        policy_epoch: index.policy.as_ref().map_or(0, |policy| policy.epoch.get()),
        policy_digest: index.policy.as_ref().map(|policy| policy.digest),
    };
    authority.scope = selection_scope(
        authority.selection.owner,
        &authority.membership_revisions,
        authority.availability_revision,
        &authority.member()?,
        authority.source_revision,
        authority.policy_epoch,
        authority.policy_digest,
    )?;
    // Kernel validation: source set equals the arm union, per-project arms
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
    /// What one member of an `EvidenceRead` may reach, as the executor
    /// resolved it, with that read's scope digest. Absent for an open agent
    /// read, which reads every enabled root less the agent denials.
    pub member: Option<(MemberSelection, airk_core::identity::Sha256Digest)>,
}
impl OpenConnectRequest {
    /// Whether the connection depends on the registered directories. The scope of
    /// a resolved member is decided, and the read that resolved it proves it
    /// again before delivery.
    pub fn needs_look(&self) -> bool {
        self.member.is_none()
    }
    /// See [`SelectionConnectRequest::require_look`].
    pub fn require_look(&self, registry: &ServiceRegistry) -> Result<()> {
        registry.require_look(&[], self.needs_look())
    }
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
                authority.exclude.is_empty()
                    && authority.withheld.is_empty()
                    && authority.arms.iter().any(|(_, arm)| {
                        arm.include.at.source_root_id == source.id
                            && arm.include.at.path.is_empty()
                            && arm.include.repository.is_none()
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
    withheld: Option<(u64, Vec<Location>)>,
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
    let policy_epoch = index.policy.as_ref().map_or(0, |policy| policy.epoch.get());
    let policy_digest = index.policy.as_ref().map(|policy| policy.digest);
    let (member, scope) = match (&request.member, withheld) {
        (Some((member, scope)), None) => {
            // The executor's member names only enabled roots of this folder.
            ensure!(
                member.index_id == request.index_id
                    && member.roots().iter().all(|root| descriptors
                        .iter()
                        .any(|source| source.source_root_id == *root)),
                ScopeReadRefused
            );
            (member.clone(), *scope)
        }
        (None, Some((revision, withheld))) => {
            let mut member = MemberSelection::whole(
                request.index_id,
                descriptors.iter().map(|source| source.source_root_id),
            );
            member.withheld = withheld;
            let scope = selection_scope(
                SelectionOwnerKind::Agent,
                &[],
                Some(revision),
                &member,
                index.source_revision,
                policy_epoch,
                policy_digest,
            )?;
            (member, scope)
        }
        _ => return Err(ScopeReadRefused.into()),
    };
    let read = member.roots();
    descriptors.retain(|source| read.contains(&source.source_root_id));
    let authority = OpenReadAuthority {
        schema: OpenReadAuthority::SCHEMA,
        backing: index.backing.binding,
        index_id: request.index_id,
        selection: request.selection_ref,
        member,
        scope,
        sources: descriptors,
        source_revision: index.source_revision,
        policy_epoch,
        policy_digest,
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
    policy_applied(&snapshot, index, reference)
}

fn policy_applied(
    snapshot: &PolicySnapshot,
    index: &IndexDefinition,
    reference: &PolicyReference,
) -> Result<()> {
    ensure!(
        snapshot.policy.index_id == index.id
            && snapshot.policy.owner_binding == index.backing.binding
            && snapshot.policy.epoch == reference.epoch
            && snapshot.policy.identity()? == reference.digest,
        ScopeReadRefused
    );
    if snapshot.application.as_ref().is_some_and(|report| {
        report.policy_digest == reference.digest && report.operation_id == snapshot.operation_id
    }) {
        return Ok(());
    }
    // A job that failed or was canceled ends the wait, so the refusal is final.
    ensure!(snapshot.last_error.is_none(), ScopeReadRefused);
    Err(anyhow::Error::new(ScopeReadRefused).context(PolicyApplying))
}

/// The folder's saved policy is not applied yet. To a caller that does not look
/// for it, this is the [`ScopeReadRefused`] that it stands on, with the same
/// text: only the folder's owner may learn why.
#[derive(Clone, Copy, Debug)]
pub struct PolicyApplying;
impl std::fmt::Display for PolicyApplying {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        ScopeReadRefused.fmt(f)
    }
}
impl std::error::Error for PolicyApplying {}

#[cfg(test)]
mod tests {
    use super::*;
    use airk_core::{
        identity::Sha256Digest,
        index_catalog::{CatalogRevision, QueryProjectId, SourceRootId},
        scoped_reads::ReadArm,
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
        members: Vec<GrantedArms>,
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
            let member = GrantedArms {
                project_id,
                revision,
                arms: vec![ReadArm::below(Location {
                    index_id,
                    source_root_id: source_id,
                    path: String::new(),
                })],
                exclude: Vec::new(),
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
                    index_data: None,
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
        validate_selection_snapshot(request, &f.index, &f.projects, &f.members, &f.sources, None)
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
            authority.arms,
            vec![(
                project,
                ReadArm::below(Location {
                    index_id: f.index_id,
                    source_root_id: source,
                    path: String::new(),
                })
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
            member.arms[0].include.at.source_root_id = root;
            member.arms[0].include.at.path = path.into();
            fixture.members.push(member);
        }
        fixture.members[0].arms[0].include.at.path = "src".into();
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
                .arms
                .iter()
                .map(|(id, arm)| (
                    *id,
                    arm.include.at.source_root_id,
                    arm.include.at.path.as_str()
                ))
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
        empty.arms.clear();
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
        none.members[0].arms.clear();
        assert!(build_selection(&none, &request).is_err());
        let mut gone = f;
        gone.members.clear();
        assert!(build_selection(&gone, &request).is_err());
        Ok(())
    }

    /// Section 2, step 6: a group that grants nothing here still closes what it
    /// excludes, whichever sibling group grants the folder.
    #[test]
    fn a_group_that_grants_nothing_still_applies_its_exclusions() -> Result<()> {
        let mut f = Fixture::new()?;
        let first = f.project_ids[0];
        let second = QueryProjectId::from_identity(Incarnation::from_bytes([2; 16]));
        let mut project = f.projects[0].clone();
        project.id = second;
        f.projects.push(project);
        let private = Location {
            path: "private".into(),
            ..f.members[0].arms[0].include.at.clone()
        };
        let mut closing = f.members[0].clone();
        closing.project_id = second;
        closing.arms.clear();
        closing.exclude = vec![private.clone()];
        f.members.push(closing);
        f.project_ids.push(second);
        let authority = build_selection(&f, &selection_request(&f))?;
        assert_eq!(authority.project_ids, vec![first]);
        assert_eq!(authority.exclude, vec![private]);
        assert_eq!(authority.withheld, Vec::new());
        // Without that group the same folder has no exclusion.
        f.members.pop();
        assert_eq!(
            build_selection(&f, &selection_request(&f))?.exclude,
            Vec::new()
        );
        Ok(())
    }

    /// B1: an agent's shared denials stay a list of their own, because they
    /// cover every spelling that may name the directory. An owner's exclusion
    /// of the same name compares exactly.
    #[test]
    fn agent_denials_cover_other_spellings_and_owner_exclusions_do_not() -> Result<()> {
        use airk_core::{
            agent_availability::{AvailabilitySnapshot, FolderPolicy, RootOverlap},
            scoped_reads::SelectionOwnerKind,
        };
        let mut f = Fixture::new()?;
        let build = Location {
            path: "build".into(),
            ..f.members[0].arms[0].include.at.clone()
        };
        let snapshot = |available| {
            AvailabilitySnapshot::project(
                41,
                &[FolderPolicy {
                    index_id: f.index_id,
                    roots: [f.sources[0].id].into(),
                    available,
                    exclusions: vec![build.clone()],
                }],
                &[],
                &BTreeSet::new(),
            )
        };
        let denials = agent_denials(&snapshot(true), f.index_id)?;
        assert_eq!(denials, (41, vec![build.clone()]));
        assert!(agent_denials(&snapshot(false), f.index_id).is_err());
        let foreign = IndexId::from_identity(Incarnation::from_bytes([9; 16]));
        assert!(agent_denials(&snapshot(true), foreign).is_err());

        // Another folder registers `apps` of this one and excludes `build`
        // there. The denial reaches this registration under its own path.
        let inner = SourceRootId::from_identity(Incarnation::from_bytes([7; 16]));
        let overlapping = AvailabilitySnapshot::project(
            42,
            &[
                FolderPolicy {
                    index_id: f.index_id,
                    roots: [f.sources[0].id].into(),
                    available: true,
                    exclusions: Vec::new(),
                },
                FolderPolicy {
                    index_id: foreign,
                    roots: [inner].into(),
                    available: true,
                    exclusions: vec![Location {
                        index_id: foreign,
                        source_root_id: inner,
                        path: "build".into(),
                    }],
                },
            ],
            &[RootOverlap {
                outer: f.sources[0].id,
                inner,
                path: "apps".into(),
            }],
            &BTreeSet::new(),
        );
        assert_eq!(
            agent_denials(&overlapping, f.index_id)?,
            (
                42,
                vec![Location {
                    path: "apps/build".into(),
                    ..build.clone()
                }]
            )
        );

        let admits = |authority: &SelectionReadAuthority, path: &str| -> Result<bool> {
            let root = &authority.sources[0].original_root;
            let (scope, _) = authority.member()?.compile(
                Sha256Digest::from_bytes([1; 32]),
                &authority.sources,
                &BTreeMap::new(),
                root,
                &BTreeMap::new(),
            )?;
            let admitted = scope.allows_path(path);
            assert_eq!(scope.allows_source(root, path), admitted, "{path}");
            Ok(admitted)
        };
        let mut request = selection_request(&f);
        request.selection_ref.owner = SelectionOwnerKind::Agent;
        let agent = validate_selection_snapshot(
            &request,
            &f.index,
            &f.projects,
            &f.members,
            &f.sources,
            Some(denials),
        )?;
        assert_eq!(agent.exclude, Vec::new());
        assert_eq!(agent.withheld, vec![build.clone()]);
        assert_eq!(agent.availability_revision, Some(41));
        for path in ["build/payments.rs", "Build/payments.rs", "BUILD/x/y.rs"] {
            assert!(!admits(&agent, path)?, "{path}");
        }
        assert!(admits(&agent, "builder/payments.rs")?);

        f.members[0].exclude = vec![build];
        let owner = build_selection(&f, &selection_request(&f))?;
        assert_eq!(owner.withheld, Vec::new());
        assert!(!admits(&owner, "build/payments.rs")?);
        assert!(admits(&owner, "Build/payments.rs")?);
        // The two audiences never share a scope identity.
        assert_ne!(agent.scope, owner.scope);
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
            member: None,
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

    /// Reads wait for the policy that is saved, and only for its own report. A
    /// policy still being applied is a refusal that its owner can tell apart.
    #[test]
    fn a_policy_that_is_being_applied_is_told_apart_from_a_refusal() -> Result<()> {
        use airk_core::{
            catalog_policy::SourcePolicyApplyReport,
            source_policy::{POLICY_SCHEMA, SourcePolicy, SourceRoot},
        };
        let f = Fixture::new()?;
        let policy = SourcePolicy {
            schema: POLICY_SCHEMA.into(),
            index_id: f.index_id,
            owner_binding: f.index.backing.binding,
            namespace: "collections-1.4".into(),
            collection: f.index.backing.collection.clone(),
            epoch: CatalogRevision::INITIAL,
            roots: vec![SourceRoot {
                id: f.sources[0].id,
                canonical_path: f.sources[0].canonical_path.clone(),
                aliases: Vec::new(),
                owner: true,
            }],
            positive_includes: None,
            denies: Vec::new(),
            generated_files: None,
        };
        let reference = PolicyReference {
            epoch: policy.epoch,
            digest: policy.identity()?,
        };
        let operation = Incarnation::from_bytes([7; 16]);
        let report = |operation_id, policy_digest| SourcePolicyApplyReport {
            observed_unix_ms: 1,
            policy_digest,
            operation_id,
            removal_publication: None,
            no_index: true,
            removed_artifacts: 0,
            retired_components: Vec::new(),
            physical_cleanup_pending: false,
            reclaimed_files: 0,
            reclaimed_bytes: None,
            cleanup_error: None,
        };
        let state = |application, last_error: Option<&str>| {
            let snapshot = PolicySnapshot {
                schema: 1,
                operation_id: operation,
                policy: policy.clone(),
                job: Sha256Digest::from_bytes([8; 32]),
                application,
                application_job: None,
                last_error: last_error.map(Into::into),
                size_adjustment_open: false,
                remembered: Vec::new(),
            };
            match policy_applied(&snapshot, &f.index, &reference) {
                Ok(()) => "applied",
                Err(error) => {
                    assert!(error.is::<ScopeReadRefused>());
                    assert_eq!(error.to_string(), ScopeReadRefused.to_string());
                    if error.is::<PolicyApplying>() {
                        "applying"
                    } else {
                        "refused"
                    }
                }
            }
        };
        assert_eq!(
            state(Some(report(operation, reference.digest)), None),
            "applied"
        );
        assert_eq!(state(None, None), "applying");
        // The report of the policy before this one says nothing about it.
        let earlier = report(
            Incarnation::from_bytes([6; 16]),
            Sha256Digest::from_bytes([5; 32]),
        );
        assert_eq!(state(Some(earlier), None), "applying");
        // The job ended without applying it, so nothing is under way.
        assert_eq!(state(None, Some("policy_application_canceled")), "refused");
        // Another policy than the one the folder names.
        let mut other = f.index.clone();
        other.id = IndexId::from_identity(Incarnation::from_bytes([9; 16]));
        let snapshot = PolicySnapshot {
            schema: 1,
            operation_id: operation,
            policy: policy.clone(),
            job: Sha256Digest::from_bytes([8; 32]),
            application: None,
            application_job: None,
            last_error: None,
            size_adjustment_open: false,
            remembered: Vec::new(),
        };
        let refused = policy_applied(&snapshot, &other, &reference).unwrap_err();
        assert!(refused.is::<ScopeReadRefused>() && !refused.is::<PolicyApplying>());
        Ok(())
    }

    /// U106(d): one Subtree "" atom per enabled source; memberships, grants
    /// and project defaults play no part.
    #[test]
    fn open_authority_reads_every_enabled_source_whole() -> Result<()> {
        let f = Fixture::new()?;
        let request = open_request(&f);
        let mut sources = vec![source(&f, 9, true), f.sources[0].clone()];
        sources.push(source(&f, 8, false));
        let nothing_denied = Some((41, Vec::new()));
        let authority = validate_open_snapshot(&request, &f.index, &sources, nothing_denied)?;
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
            validate_open_snapshot(&request, &index, &sources, Some((41, Vec::new())))
        };
        assert!(build(f.index.clone(), f.sources.clone()).is_ok());
        assert!(
            validate_open_snapshot(&request, &f.index, &f.sources, None).is_err(),
            "an agent without an availability snapshot"
        );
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
                validate_open_snapshot(&window, &f.index, &f.sources, Some((41, Vec::new())))
                    .is_err(),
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
