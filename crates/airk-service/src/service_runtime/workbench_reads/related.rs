// SPDX-License-Identifier: Apache-2.0
//! Attach exact-publication 1A leads to a bounded admitted trail page.

use super::{State, tools_call};
use airk_core::{
    combined_reads::{
        agent_evidence::{AGENT_EVIDENCE_SCHEMA, AgentCodeOperation, AgentCoverage, AgentEvidence},
        materialize_ranked_origin,
    },
    identity::Incarnation,
    index_catalog::SourceRootId,
    scoped_reads::SelectionScopeRef,
    service::ToolResponseMode,
    usage::ClientFamily,
    workbench_records::{LineRange, SourceLocator, reads::*},
};
use airk_mcp::read_attempt::ReadAttemptContext;
use serde::Deserialize;
use serde_json::{Value, json};
use std::{
    collections::BTreeSet,
    sync::Arc,
    time::{Duration, Instant},
};

pub(in crate::service_runtime) enum RelatedScope<'a> {
    Open {
        selection: SelectionScopeRef,
        namespace: Incarnation,
        scope: &'a airk_core::agent_scope::ResolvedOpenScope,
        client: ClientFamily,
    },
    Private {
        grant: &'a tools_call::SelectionGrant,
        client: ClientFamily,
    },
}

impl RelatedScope<'_> {
    pub(super) fn membership_projects(
        &self,
        index: airk_core::index_catalog::IndexId,
    ) -> Option<&[airk_core::index_catalog::QueryProjectId]> {
        match self {
            Self::Open { scope, .. } => scope.membership_projects(index),
            Self::Private { grant, .. } => Some(&grant.selection.project_ids)
                .filter(|projects| !projects.is_empty())
                .map(Vec::as_slice),
        }
    }
}

pub(super) async fn attach(
    state: &Arc<State>,
    authority: RelatedScope<'_>,
    roots: &BTreeSet<SourceRootId>,
    context: &ReadAttemptContext,
    bounds: ReadBounds,
    result: &mut TrailQueryResult,
) {
    let TrailQueryOutcome::Page(page) = &mut result.result else {
        return;
    };
    let Some(seed) = page.summary.edited_locations.first().cloned() else {
        return;
    };
    // The 1A target selector is a path string. An exact single root makes it
    // unambiguous without rebinding a recorded location to a different root.
    if roots.len() != 1 || !roots.contains(&seed.source_root_id) {
        return;
    }
    let context = context
        .clone()
        .narrowed(Instant::now() + Duration::from_secs(2))
        .for_call("related_code");
    let backend = match authority {
        RelatedScope::Open {
            selection,
            namespace,
            scope,
            client,
        } => {
            let project_ids = scope.membership_projects(seed.index_id);
            let restricted = airk_core::agent_scope::ResolvedOpenScope {
                index_ids: vec![seed.index_id],
                direct_index_ids: if project_ids.is_none() {
                    vec![seed.index_id]
                } else {
                    Vec::new()
                },
                project_ids: project_ids.unwrap_or_default().to_vec(),
            };
            tools_call::open_combined_backend(state, selection, namespace, restricted, client).await
        }
        RelatedScope::Private { grant, client } => {
            tools_call::combined_selection_backend(state, grant, client).await
        }
    };
    let Ok(backend) = backend else {
        return;
    };
    let args = json!({
        "target":seed.source_relative_path, "origin_publication":seed.publication,
        "limit":8, "max_bytes":8192, "deadline_ms":1000,
    })
    .as_object()
    .expect("related query is an object")
    .clone();
    let Ok(response) = tools_call::read_through(
        backend,
        "related_code".into(),
        args,
        ToolResponseMode::Full,
        context,
    )
    .await
    else {
        return;
    };
    add(page, &seed, &response["structuredContent"], bounds);
}

fn add(page: &mut TrailPage, seed: &SourceLocator, body: &Value, bounds: ReadBounds) {
    let Ok(evidence) = AgentEvidence::deserialize(&body["agent_evidence"]) else {
        return;
    };
    if evidence.schema != AGENT_EVIDENCE_SCHEMA
        || evidence.operation != AgentCodeOperation::RelatedCode
    {
        return;
    }
    let Some(member) = evidence
        .members
        .iter()
        .find(|member| member.index_id == seed.index_id)
    else {
        return;
    };
    if !matches!(
        member.coverage,
        AgentCoverage::Complete | AgentCoverage::Partial
    ) {
        return;
    }
    page.lead_coverage =
        if member.coverage == AgentCoverage::Complete && page.summary.edited_locations.len() == 1 {
            LeadCoverage::Complete
        } else {
            LeadCoverage::Partial
        };
    let rows: Vec<_> = page.events.iter().map(|event| event.row.clone()).collect();
    for hit in &member.locations {
        let rank = json!({"index_id":member.index_id, "origin":hit.origin});
        let Ok(origin) = materialize_ranked_origin(body, &rank) else {
            page.lead_coverage = LeadCoverage::Partial;
            continue;
        };
        if origin.source_root_id != seed.source_root_id
            || origin.publication.token != seed.publication
        {
            page.lead_coverage = LeadCoverage::Partial;
            continue;
        }
        let (Ok(first), Ok(last)) = (
            u32::try_from(hit.indexed_range.start),
            u32::try_from(hit.indexed_range.end),
        ) else {
            page.lead_coverage = LeadCoverage::Partial;
            continue;
        };
        if first == 0 || last < first {
            page.lead_coverage = LeadCoverage::Partial;
            continue;
        }
        let locator = SourceLocator {
            index_id: origin.index_id,
            source_root_id: origin.source_root_id,
            publication: origin.publication.token,
            source_relative_path: origin.source_relative_path,
            content_sha256: None,
            lines: Some(LineRange { first, last }),
        };
        if locator.source_relative_path == seed.source_relative_path
            || has_witnessed_open(&locator, &rows)
            || page
                .related_leads
                .iter()
                .any(|lead| lead.locator == locator)
        {
            continue;
        }
        page.related_leads.push(RelatedLead {
            locator,
            basis: LeadBasis::RelatedOpenNotWitnessed,
        });
        if !bounds.fits(&json!({"schema":TRAIL_QUERY_SCHEMA,"result":page})) {
            page.related_leads.pop();
            page.lead_coverage = LeadCoverage::Partial;
            break;
        }
    }
}
