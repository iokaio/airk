// SPDX-License-Identifier: Apache-2.0
//! Read the catalog definitions and membership predicates for a selected or open scope.
use super::*;
use airk_catalog_control::catalog_authority::CatalogReadPlan;

/// Each read project's current non-empty membership of the authority's
/// index, in the shape the shared resolver reads a reviewed grant's frozen
/// memberships in.
fn granted_memberships(authority: &SelectionReadAuthority) -> Result<Vec<GrantedMembership>> {
    authority
        .project_ids
        .iter()
        .map(|project| {
            let revision = authority
                .membership_revisions
                .iter()
                .find(|(id, _)| id == project)
                .map(|(_, revision)| *revision)
                .ok_or(ScopeReadRefused)?;
            Ok(GrantedMembership {
                membership: Membership {
                    project_id: *project,
                    index_id: authority.index_id,
                    revision,
                    scope: authority
                        .atoms
                        .iter()
                        .filter(|(id, _)| id == project)
                        .map(|(_, atom)| atom.clone())
                        .collect(),
                },
                source_revision: authority.source_revision,
                policy_epoch: authority.policy_epoch,
                policy_digest: authority.policy_digest,
            })
        })
        .collect()
}

/// The selection snapshot (§3.6), read at exactly the selection's catalog
/// revision, never rolled forward. Every selected index is first built over
/// all selected projects, so an index without a non-empty membership refuses
/// the whole read (§3.2 step 3). A selected project with no non-empty
/// membership of any selected index adds nothing, as for one index. Each
/// member's child authority covers only its resolved projects.
pub(super) fn read_selection_snapshot(
    root: &Path,
    selection_ref: &SelectionScopeRef,
    window: &WindowScopeSelection,
    selected: &QuerySelection,
    require_whole_corpus: bool,
) -> Result<Snapshot<SelectionReadAuthority, SelectionRequest>> {
    read_selection_snapshot_with(
        root,
        selection_ref,
        window,
        selected,
        require_whole_corpus,
        |plan, request| plan.observe_window_member(request),
    )
}

pub(super) fn read_selection_snapshot_with(
    root: &Path,
    selection_ref: &SelectionScopeRef,
    window: &WindowScopeSelection,
    selected: &QuerySelection,
    require_whole_corpus: bool,
    mut observe_member: impl for<'plan> FnMut(
        &'plan mut CatalogReadPlan<'_>,
        &SelectionRequest,
    ) -> Result<&'plan SelectionReadAuthority>,
) -> Result<Snapshot<SelectionReadAuthority, SelectionRequest>> {
    selected.validate()?;
    let revision = selection_ref.catalog_revision;
    ensure!(
        window.expected_catalog_revision == revision
            && !window.project_ids.is_empty()
            && selected
                .project_ids
                .iter()
                .all(|id| window.project_ids.contains(id))
            && selected
                .index_ids
                .as_ref()
                .is_none_or(|ids| ids.iter().all(|id| window.index_ids.contains(id))),
        ScopeReadRefused
    );
    let mut registry =
        ServiceRegistry::open_saved_before(root, Some(Instant::now() + Duration::from_secs(2)))?;
    ensure!(
        registry.catalog_pending_fence()?.is_none(),
        ScopeReadRefused
    );
    let state = registry.catalog_state()?.ok_or(ScopeReadRefused)?;
    ensure!(
        state.activated
            && state.authority_contract == 1
            && state.policy_contract
                <= airk_store::service::registry::catalog::SUPPORTED_POLICY_CONTRACT
            && state.namespace == window.namespace
            && state.revision == revision,
        ScopeReadRefused
    );
    let request = |index_id: IndexId, project_ids: Vec<QueryProjectId>| SelectionRequest {
        selection_ref: *selection_ref,
        window_selection: WindowScopeSelection {
            project_ids,
            ..window.clone()
        },
        index_id,
    };
    let mut plan = CatalogReadPlan::new(&mut registry, window.namespace, *selection_ref);
    let mut memberships = Vec::new();
    for index_id in &window.index_ids {
        let parent = request(*index_id, window.project_ids.clone());
        memberships.extend(granted_memberships(observe_member(&mut plan, &parent)?)?);
    }
    let resolved =
        selected.resolve_observed_memberships(&memberships, selection_ref.observation())?;
    let projects = plan.projects(&resolved.project_ids)?;
    let mut members = Vec::with_capacity(resolved.members.len());
    for member in &resolved.members {
        let child = request(member.index_id, member.project_ids());
        let narrowed = plan.window_child(member.index_id, &child.window_selection.project_ids)?;
        if require_whole_corpus {
            plan.require_whole_corpus(narrowed.authority())?;
        }
        let (index, sources, authority) = narrowed.into_parts();
        members.push(Member {
            index,
            authority,
            sources,
            selection: child,
        });
    }
    let policies = plan.delivery_policies().into();
    ensure!(
        registry.catalog_state()?.as_ref() == Some(&state)
            && registry.catalog_pending_fence()?.is_none(),
        ScopeReadRefused
    );
    let fingerprints = members
        .iter()
        .map(|member| Ok((member.index.id, member.authority.fingerprint()?)))
        .collect::<Result<Vec<_>>>()?;
    // A new domain: a selection snapshot never equals a catalog one. The
    // public selection identity stands where the grant does in the catalog
    // identity; the nonce enters only through the member fingerprints.
    let selection = serde_json::to_vec(&(
        window.namespace,
        selection_ref.owner,
        selection_ref.scope_identity,
        revision,
    ))?;
    let resolved_bytes = serde_json::to_vec(&resolved)?;
    let digest = |domain: &[u8], fingerprints: &[(IndexId, Sha256Digest)]| -> Result<_> {
        Ok(framed_digest(
            domain,
            &[
                &selection,
                &serde_json::to_vec(fingerprints)?,
                &resolved_bytes,
            ],
        ))
    };
    let identity = digest(b"airk/combined-selection-authority/1", &fingerprints)?;
    // The Admin request's live nonce still binds its children and receipt.
    // Only its continuation can span another independently admitted request.
    let cursor_identity = if selection_ref.owner == SelectionOwnerKind::Admin {
        let cursor_fingerprints = members
            .iter()
            .map(|member| {
                let fingerprint = member
                    .authority
                    .http_cursor_fingerprint()?
                    .ok_or(ScopeReadRefused)?;
                Ok((member.index.id, fingerprint))
            })
            .collect::<Result<Vec<_>>>()?;
        digest(b"airk/combined-admin-cursor/1", &cursor_fingerprints)?
    } else {
        identity
    };
    Ok(Snapshot {
        namespace: window.namespace,
        revision,
        resolved,
        projects,
        members,
        delivery: DeliveryScope {
            selection: *selection_ref,
            namespace: window.namespace,
            identity,
            policies,
        },
        cursor_identity,
    })
}

/// Read the open snapshot at exactly the agent lease's catalog revision.
pub(super) fn read_open_snapshot(
    root: &Path,
    selection_ref: &SelectionScopeRef,
    namespace: Incarnation,
    scope: &airk_core::agent_scope::ResolvedOpenScope,
    selected: &QuerySelection,
    require_whole_corpus: bool,
) -> Result<Snapshot<OpenMemberAuthority, OpenMemberRequest>> {
    ensure!(
        selection_ref.owner == airk_core::scoped_reads::SelectionOwnerKind::Agent,
        ScopeReadRefused
    );
    let revision = selection_ref.catalog_revision;
    let mut registry =
        ServiceRegistry::open_saved_before(root, Some(Instant::now() + Duration::from_secs(2)))?;
    ensure!(
        registry.catalog_pending_fence()?.is_none(),
        ScopeReadRefused
    );
    let state = registry.catalog_state()?.ok_or(ScopeReadRefused)?;
    ensure!(
        state.activated
            && state.authority_contract == 1
            && state.policy_contract
                <= airk_store::service::registry::catalog::SUPPORTED_POLICY_CONTRACT
            && state.namespace == namespace
            && state.revision == revision,
        ScopeReadRefused
    );
    let mut plan = CatalogReadPlan::new(&mut registry, namespace, *selection_ref);
    let mut members = Vec::new();
    let mut bases = Vec::new();
    let mut memberships = Vec::new();
    let indexes = selected.index_ids.as_deref().unwrap_or(&scope.index_ids);
    for index_id in indexes {
        if scope.membership_projects(*index_id).is_some() {
            let child = SelectionRequest {
                selection_ref: *selection_ref,
                window_selection: WindowScopeSelection {
                    namespace,
                    expected_catalog_revision: revision,
                    index_ids: vec![*index_id],
                    project_ids: selected.project_ids.clone(),
                },
                index_id: *index_id,
            };
            let (index, sources, authority) = plan.selection_member(&child)?.into_parts();
            if require_whole_corpus {
                plan.require_whole_corpus(&authority)?;
            }
            memberships.extend(granted_memberships(&authority)?);
            members.push(Member {
                index,
                authority: OpenMemberAuthority::Membership(authority),
                sources,
                selection: OpenMemberRequest::Membership(child),
            });
            continue;
        }
        let child = OpenRequest {
            selection_ref: *selection_ref,
            namespace,
            index_id: *index_id,
        };
        let (index, sources, authority) = plan.direct_member(&child)?.into_parts();
        bases.push((
            *index_id,
            authority
                .sources
                .iter()
                .map(|source| source.source_root_id)
                .collect::<Vec<_>>(),
        ));
        members.push(Member {
            index,
            authority: OpenMemberAuthority::Direct(authority),
            sources,
            selection: OpenMemberRequest::Direct(child),
        });
    }
    let resolved =
        selected.resolve_open_members(&bases, &memberships, selection_ref.observation())?;
    let projects = plan.projects(&resolved.project_ids)?;
    members.sort_by_key(|member| member.index.id);
    let policies = plan.delivery_policies().into();
    ensure!(
        registry.catalog_state()?.as_ref() == Some(&state)
            && registry.catalog_pending_fence()?.is_none(),
        ScopeReadRefused
    );
    let fingerprints = members
        .iter()
        .map(|member| Ok((member.index.id, member.authority.member_fingerprint()?)))
        .collect::<Result<Vec<_>>>()?;
    let identity = framed_digest(
        b"airk/combined-open-authority/1",
        &[
            &serde_json::to_vec(&(
                namespace,
                selection_ref.owner,
                selection_ref.scope_identity,
                revision,
            ))?,
            &serde_json::to_vec(&fingerprints)?,
            &serde_json::to_vec(&resolved)?,
        ],
    );
    Ok(Snapshot {
        namespace,
        revision,
        resolved,
        projects,
        members,
        delivery: DeliveryScope {
            selection: *selection_ref,
            namespace,
            identity,
            policies,
        },
        cursor_identity: identity,
    })
}
