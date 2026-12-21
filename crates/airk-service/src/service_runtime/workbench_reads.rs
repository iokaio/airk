// SPDX-License-Identifier: Apache-2.0
//! Admit a catalog snapshot before dispatching the canonical Workbench read owner.

mod related;
#[cfg(test)]
mod tests;
pub(super) use related::RelatedScope;

use super::{
    State,
    tools_call::{self, SelectionRead},
};
use crate::workbench_records::reads::{Caller, Scope, TrailMember};
use airk_core::{
    agent_scope::CatalogListing,
    catalog_management::CatalogSource,
    identity::Sha256Digest,
    index_catalog::{
        CatalogRevision, IndexId, Membership, PathScope, QueryProjectId, ScopeAtom, SourceRootId,
    },
    service::ControlResponse,
    workbench_records::reads::{
        ProjectWorkList, ProjectWorkListResult, READ_WORK_TOOL, ReadRefusal, TrailQuery,
        TrailQueryResult, WorkList, WorkListProject, WorkListResult,
    },
};
use airk_mcp::read_attempt::ReadAttemptContext;
use serde_json::{Map, Value};
use std::{
    collections::{BTreeMap, BTreeSet},
    sync::Arc,
};

/// Every group member as stored Workbench scope atoms. Workbench recording,
/// record transfer and chat scope only; a group with a repository or
/// exclusion rule, or in review, gives none. Native reads use effective arms.
pub(super) fn subtree_memberships(listing: &CatalogListing) -> Vec<Membership> {
    listing
        .memberships
        .iter()
        .filter_map(|member| {
            listing
                .projects
                .iter()
                .find(|project| project.id == member.project_id)?
                .subtree_atoms(member)
                .ok()
        })
        .collect()
}

pub(super) struct Admission<'a> {
    pub listing: &'a CatalogListing,
    pub indexes: &'a [IndexId],
    pub identity: Sha256Digest,
    pub revision: CatalogRevision,
    pub caller: Caller,
    pub related: RelatedScope<'a>,
}

fn membership_atoms<'a>(
    index: IndexId,
    projects: &[QueryProjectId],
    memberships: impl IntoIterator<Item = &'a Membership>,
) -> impl Iterator<Item = &'a ScopeAtom> {
    memberships
        .into_iter()
        .filter(move |member| member.index_id == index && projects.contains(&member.project_id))
        .flat_map(|member| &member.scope)
}

fn whole_roots<'a>(atoms: impl IntoIterator<Item = &'a ScopeAtom>) -> BTreeSet<SourceRootId> {
    atoms
        .into_iter()
        .filter(|atom| atom.kind == PathScope::Subtree && atom.path.is_empty())
        .map(|atom| atom.source_root_id)
        .collect()
}

pub(super) fn whole_membership_roots<'a>(
    index: IndexId,
    projects: &[QueryProjectId],
    memberships: impl IntoIterator<Item = &'a Membership>,
) -> BTreeSet<SourceRootId> {
    whole_roots(membership_atoms(index, projects, memberships))
}

fn enabled_sources(
    listing: &CatalogListing,
    index: IndexId,
) -> impl Iterator<Item = &CatalogSource> {
    listing
        .sources
        .iter()
        .filter(move |source| source.index_id == index && source.enabled)
}

fn restrict_roots(
    admission: &Admission<'_>,
    index: IndexId,
    is_trail: bool,
    roots: &mut BTreeSet<SourceRootId>,
) -> Result<bool, SelectionRead> {
    let whole = admission
        .related
        .membership_projects(index)
        .map(|projects| {
            whole_membership_roots(index, projects, &subtree_memberships(admission.listing))
        });
    let exact_mcp_session =
        is_trail && (roots.is_empty() || whole.as_ref().is_some_and(|set| !roots.is_subset(set)));
    // Trail receipts without locators require whole roots. Only a private
    // grant can proceed to the exact retained MCP witness check.
    if exact_mcp_session && matches!(&admission.related, RelatedScope::Open { .. }) {
        return Err(SelectionRead::Refused("scoped_read_unavailable"));
    }
    if let Some(whole) = whole {
        roots.retain(|root| whole.contains(root));
        if roots.is_empty() && !exact_mcp_session {
            return Err(SelectionRead::Refused("scoped_read_unavailable"));
        }
    }
    Ok(exact_mcp_session)
}

fn trail_members(admission: &Admission<'_>) -> BTreeMap<IndexId, TrailMember> {
    let private = matches!(&admission.related, RelatedScope::Private { .. });
    let memberships = subtree_memberships(admission.listing);
    admission
        .listing
        .indexes
        .iter()
        .filter(|entry| admission.indexes.contains(&entry.id) && !entry.tombstone)
        .map(|entry| {
            let roots: Vec<_> = enabled_sources(admission.listing, entry.id)
                .cloned()
                .collect();
            let (whole_roots, paths) = match admission.related.membership_projects(entry.id) {
                Some(projects) => {
                    let mut paths: Vec<_> = membership_atoms(entry.id, projects, &memberships)
                        .cloned()
                        .collect();
                    let whole = whole_roots(&paths);
                    if !private {
                        paths.retain(|atom| whole.contains(&atom.source_root_id));
                    }
                    (whole, Some(paths))
                }
                None => (roots.iter().map(|root| root.id).collect(), None),
            };
            (
                entry.id,
                TrailMember {
                    backing: entry.backing.clone(),
                    roots,
                    whole_roots,
                    paths,
                },
            )
        })
        .collect()
}

fn recording_owners(admission: &Admission<'_>) -> impl Iterator<Item = (IndexId, bool)> {
    admission.indexes.iter().copied().filter_map(|index| {
        let mut roots: BTreeSet<_> = enabled_sources(admission.listing, index)
            .map(|root| root.id)
            .collect();
        if roots.is_empty() {
            return None;
        }
        let exact_mcp_session = restrict_roots(admission, index, true, &mut roots).ok()?;
        Some((index, exact_mcp_session))
    })
}

pub(super) async fn call(
    state: &Arc<State>,
    admission: Admission<'_>,
    tool: String,
    arguments: Map<String, Value>,
    context: ReadAttemptContext,
) -> Result<Value, SelectionRead> {
    let operation = airk_core::tool_names::operation(&tool);
    let is_trail = operation == "trail_query";
    if admission.listing.revision != Some(admission.revision) {
        return Err(SelectionRead::Refused("catalog_revision_changed"));
    }
    let selection = match &admission.related {
        RelatedScope::Open { selection, .. } => *selection,
        RelatedScope::Private { grant, .. } => grant.selection_ref,
    };
    let gate = state
        .catalog_gate
        .as_ref()
        .ok_or(SelectionRead::Refused("scoped_read_unavailable"))?;
    let issue = gate
        .begin_issue(admission.listing.namespace, admission.revision)
        .map_err(SelectionRead::Failed)?;
    gate.with_live_selection(issue, &selection, || ())
        .map_err(SelectionRead::Failed)?;
    let query = is_trail
        .then(|| serde_json::from_value::<TrailQuery>(Value::Object(arguments.clone())))
        .transpose()
        .map_err(|error| SelectionRead::Failed(error.into()))?;
    let list_view = arguments
        .get("view")
        .and_then(Value::as_str)
        .filter(|_| operation == READ_WORK_TOOL);
    let (index, list_project) = match list_view {
        Some(view @ ("list" | "project_list")) => {
            let is_project = view == "project_list";
            if is_project && !admission.caller.can_browse_project() {
                return Err(SelectionRead::Refused("scoped_read_unavailable"));
            }
            if !is_project && admission.indexes.len() != 1 {
                return Err(SelectionRead::Refused("workbench_single_index_required"));
            }
            let arguments = Value::Object(arguments.clone());
            let request: WorkList = if is_project {
                serde_json::from_value::<ProjectWorkList>(arguments).map(Into::into)
            } else {
                serde_json::from_value(arguments)
            }
            .map_err(|error| SelectionRead::Failed(error.into()))?;
            request.validate().map_err(SelectionRead::Failed)?;
            let members: crate::workbench_records::reads::ListMembers = admission
                .indexes
                .iter()
                .filter_map(|&index| {
                    admit_project(
                        &admission,
                        index,
                        &enabled_roots(&admission, index),
                        &request,
                    )
                    .map(|member| (index, member))
                })
                .collect();
            let Some((&index, _)) = members.first_key_value() else {
                if request.cursor.is_some() {
                    let reason = ReadRefusal::CursorExpired;
                    let expired = if is_project {
                        serde_json::to_value(ProjectWorkListResult::refused(reason))
                    } else {
                        serde_json::to_value(WorkListResult::refused(reason))
                    }
                    .map_err(|error| SelectionRead::Failed(error.into()))?;
                    return gate
                        .with_live_selection(issue, &selection, || {
                            airk_mcp::unified::success(expired)
                        })
                        .map_err(SelectionRead::Failed);
                }
                return Err(SelectionRead::Refused("scoped_read_unavailable"));
            };
            (index, Some(members))
        }
        _ => (
            select_recording_index(state, &admission, query.as_ref()).await?,
            None,
        ),
    };
    let index = &index;
    let mut roots = list_project.as_ref().map_or_else(
        || enabled_roots(&admission, *index),
        |members| {
            members[index]
                .atoms
                .iter()
                .map(|atom| atom.source_root_id)
                .collect()
        },
    );
    let exact_mcp_session =
        list_project.is_none() && restrict_roots(&admission, *index, is_trail, &mut roots)?;
    let scope = Scope {
        instance: state.instance,
        identity: admission.identity,
        index: *index,
        roots,
        current: None,
        list_project,
        exact_mcp_session,
        trail_members: if is_trail || operation == READ_WORK_TOOL {
            trail_members(&admission)
        } else {
            Default::default()
        },
    };
    let caller = admission.caller;
    let roots = scope.roots.clone();
    let bounds = query
        .map(|query| query.validate())
        .transpose()
        .map_err(SelectionRead::Failed)?
        .filter(|_| context.tool_availability_refusal("related_code").is_none());
    let owner = Arc::clone(state);
    let read_context = context.clone();
    let mut result = tokio::task::spawn_blocking(move || {
        owner.workbench_reads.read(
            &owner.control_root,
            &scope,
            caller,
            &tool,
            arguments,
            &read_context,
        )
    })
    .await
    .map_err(|error| SelectionRead::Failed(error.into()))?
    .map_err(SelectionRead::Failed)?;
    if let Some(bounds) = bounds {
        let mut trail: TrailQueryResult =
            serde_json::from_value(result).map_err(|error| SelectionRead::Failed(error.into()))?;
        related::attach(
            state,
            admission.related,
            &roots,
            &context,
            bounds,
            &mut trail,
        )
        .await;
        result =
            serde_json::to_value(trail).map_err(|error| SelectionRead::Failed(error.into()))?;
    }
    tools_call::require_live(&context).map_err(SelectionRead::Failed)?;
    gate.with_live_selection(issue, &selection, || airk_mcp::unified::success(result))
        .map_err(SelectionRead::Failed)
}

async fn select_recording_index(
    state: &State,
    admission: &Admission<'_>,
    query: Option<&TrailQuery>,
) -> Result<IndexId, SelectionRead> {
    use airk_core::workbench_records::reads::SessionSelector;
    use airk_store::service::workbench_records::RecordScope;
    let unavailable = || SelectionRead::Refused("scoped_read_unavailable");
    if let Some(hint) = query.and_then(|q| q.recording_index) {
        return admission
            .indexes
            .contains(&hint)
            .then_some(hint)
            .ok_or_else(unavailable);
    }
    if let [index] = admission.indexes {
        return Ok(*index);
    }
    let Some(query) = query else {
        return Err(SelectionRead::Refused("workbench_single_index_required"));
    };
    let owners: Vec<_> = recording_owners(admission).collect();
    let first = owners
        .first()
        .map(|(index, _)| *index)
        .ok_or_else(unavailable)?;
    let Some(SessionSelector::Exact(session)) = query.session else {
        return Ok(first);
    };
    let control = state.control_root.clone();
    let identity = admission.identity;
    // The supplied session is a locator. Partial owners also require a
    // retained scope witness before treating it as a matching index.
    tokio::task::spawn_blocking(move || {
        crate::workbench_records::bind(&control)?.read_snapshot(|snapshot| {
            let mut found = None;
            for (index, exact_mcp_session) in owners {
                let scope = RecordScope::new(index, []);
                let matches = if !exact_mcp_session {
                    snapshot.sequence_head(&scope, session)?.is_some()
                } else {
                    snapshot.trail_has_mcp_scope(&scope, session, identity)?
                };
                if matches {
                    anyhow::ensure!(found.is_none(), "ambiguous recording session");
                    found = Some(index);
                }
            }
            Ok(found.unwrap_or(first))
        })
    })
    .await
    .map_err(|error| SelectionRead::Failed(error.into()))?
    .map_err(SelectionRead::Failed)
}

fn enabled_roots(admission: &Admission<'_>, index: IndexId) -> BTreeSet<SourceRootId> {
    enabled_sources(admission.listing, index)
        .map(|source| source.id)
        .collect()
}

fn admit_project(
    admission: &Admission<'_>,
    index: IndexId,
    enabled_roots: &BTreeSet<SourceRootId>,
    request: &WorkList,
) -> Option<WorkListProject> {
    if let Some(projects) = admission.related.membership_projects(index)
        && !projects.contains(&request.project_id)
    {
        return None;
    }
    if !admission
        .listing
        .projects
        .iter()
        .any(|project| project.id == request.project_id)
    {
        return None;
    }
    let memberships = subtree_memberships(admission.listing);
    let membership = memberships.into_iter().find(|membership| {
        membership.project_id == request.project_id && membership.index_id == index
    })?;
    let mut atoms = membership.scope;
    atoms.retain(|atom| enabled_roots.contains(&atom.source_root_id));
    if atoms.is_empty() {
        return None;
    }
    atoms.sort_unstable();
    let whole_index = enabled_roots.iter().all(|root| {
        atoms.iter().any(|atom| {
            atom.source_root_id == *root && atom.kind == PathScope::Subtree && atom.path.is_empty()
        })
    });
    Some(WorkListProject {
        project_id: request.project_id,
        catalog_revision: admission.revision,
        atoms,
        whole_index,
    })
}

pub(super) async fn policy(state: &Arc<State>, full_text: Option<bool>) -> ControlResponse {
    let state = Arc::clone(state);
    match tokio::task::spawn_blocking(move || state.workbench_reads.policy(full_text)).await {
        Ok(Ok(response)) => response,
        Ok(Err(_)) | Err(_) => ControlResponse::Failure {
            code: "workbench_record_disclosure_unavailable".into(),
        },
    }
}
