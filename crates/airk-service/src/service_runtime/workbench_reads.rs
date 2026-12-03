// SPDX-License-Identifier: Apache-2.0
//! Admit a catalog snapshot before dispatching the canonical Workbench read owner.

mod related;
pub(super) use related::RelatedScope;

use super::{
    State,
    tools_call::{self, SelectionRead},
};
use crate::workbench_records::reads::{Caller, Scope};
use airk_core::{
    agent_scope::CatalogListing,
    identity::Sha256Digest,
    index_catalog::{
        CatalogRevision, IndexId, Membership, PathScope, QueryProjectId, SourceRootId,
    },
    service::ControlResponse,
    workbench_records::reads::{
        READ_WORK_TOOL, ReadRefusal, TrailQuery, TrailQueryResult, WorkList, WorkListProject,
        WorkListResult,
    },
};
use airk_mcp::read_attempt::ReadAttemptContext;
use serde_json::{Map, Value};
use std::{collections::BTreeSet, sync::Arc};

pub(super) struct Admission<'a> {
    pub listing: &'a CatalogListing,
    pub indexes: &'a [IndexId],
    pub identity: Sha256Digest,
    pub revision: CatalogRevision,
    pub caller: Caller,
    pub related: RelatedScope<'a>,
}

pub(super) fn whole_membership_roots<'a>(
    index: IndexId,
    projects: &[QueryProjectId],
    memberships: impl IntoIterator<Item = &'a Membership>,
) -> BTreeSet<SourceRootId> {
    memberships
        .into_iter()
        .filter(|member| member.index_id == index && projects.contains(&member.project_id))
        .flat_map(|member| &member.scope)
        .filter(|atom| atom.kind == PathScope::Subtree && atom.path.is_empty())
        .map(|atom| atom.source_root_id)
        .collect()
}

pub(super) async fn call(
    state: &Arc<State>,
    admission: Admission<'_>,
    tool: String,
    arguments: Map<String, Value>,
    context: ReadAttemptContext,
) -> Result<Value, SelectionRead> {
    let [index] = admission.indexes else {
        return Err(SelectionRead::Refused("workbench_single_index_required"));
    };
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
    let mut roots: BTreeSet<_> = admission
        .listing
        .sources
        .iter()
        .filter(|source| source.index_id == *index && source.enabled)
        .map(|source| source.id)
        .collect();
    let list_project = if airk_core::tool_names::operation(&tool) == READ_WORK_TOOL
        && arguments.get("view").and_then(Value::as_str) == Some("list")
    {
        let request: WorkList = serde_json::from_value(Value::Object(arguments.clone()))
            .map_err(|error| SelectionRead::Failed(error.into()))?;
        request.validate().map_err(SelectionRead::Failed)?;
        let Some(project) = admit_project(&admission, *index, &roots, &request) else {
            if request.cursor.is_some() {
                let expired =
                    serde_json::to_value(WorkListResult::refused(ReadRefusal::CursorExpired))
                        .map_err(|error| SelectionRead::Failed(error.into()))?;
                return gate
                    .with_live_selection(issue, &selection, || airk_mcp::unified::success(expired))
                    .map_err(SelectionRead::Failed);
            }
            return Err(SelectionRead::Refused("scoped_read_unavailable"));
        };
        roots = project
            .atoms
            .iter()
            .map(|atom| atom.source_root_id)
            .collect();
        Some(project)
    } else {
        None
    };
    if list_project.is_none()
        && let RelatedScope::Private { grant, .. } = &admission.related
        && !grant.selection.project_ids.is_empty()
    {
        // The 1D read contracts admit entire roots. A prefix or file grant
        // never authorizes the rest of that root or its unlocated prose.
        let whole = whole_membership_roots(
            *index,
            &grant.selection.project_ids,
            &admission.listing.memberships,
        );
        // Trail receipts and execution observations lack a root locator.
        // A session identifier cannot authorize them in a partial index.
        if airk_core::tool_names::operation(&tool) == "trail_query" && !roots.is_subset(&whole) {
            return Err(SelectionRead::Refused("scoped_read_unavailable"));
        }
        roots.retain(|root| whole.contains(root));
        if roots.is_empty() {
            return Err(SelectionRead::Refused("scoped_read_unavailable"));
        }
    }
    let scope = Scope {
        instance: state.instance,
        identity: admission.identity,
        index: *index,
        roots,
        current: None,
        list_project,
    };
    let caller = admission.caller;
    let roots = scope.roots.clone();
    let bounds = (airk_core::tool_names::operation(&tool) == "trail_query")
        .then(|| serde_json::from_value::<TrailQuery>(Value::Object(arguments.clone())))
        .transpose()
        .map_err(|error| SelectionRead::Failed(error.into()))?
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

fn admit_project(
    admission: &Admission<'_>,
    index: IndexId,
    enabled_roots: &BTreeSet<SourceRootId>,
    request: &WorkList,
) -> Option<WorkListProject> {
    if let RelatedScope::Private { grant, .. } = &admission.related
        && !grant.selection.project_ids.is_empty()
        && !grant.selection.project_ids.contains(&request.project_id)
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
    let membership = admission.listing.memberships.iter().find(|membership| {
        membership.project_id == request.project_id && membership.index_id == index
    })?;
    let mut atoms = membership.scope.clone();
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
