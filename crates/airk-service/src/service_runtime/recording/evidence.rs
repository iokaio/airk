// SPDX-License-Identifier: Apache-2.0
//! Reads fenced to one recording registration and its startup publications.
use super::{Code, LiveConnection, NativePeer, Reply, fresh};
use crate::{
    service_runtime::{
        State,
        tools_call::{self, SelectionGrant, SelectionRead},
    },
    workbench_records::{
        WriteResult,
        binding::{HostObservation, Origin, RecordingSelection},
        reads::Caller,
    },
};
use airk_core::{
    agent_scope::CatalogListing,
    combined_reads::{PublicationVector, QualifiedOrigin, materialize_ranked_origin},
    identity::{RevisionToken, framed_digest},
    index_catalog::IndexId,
    service::{ToolResponseMode, WindowScopeSelection},
    tool_names::{MCP_TOOLS, catalog_name, operation},
    usage::ClientFamily,
    workbench_admission::WorkbenchPublicationBinding,
    workbench_records::{LineRange, McpReadWitness, Observation, SourceLocator},
};
use airk_ipc::workbench_recording::{HostActivityBinding, MAX_FRAME_BYTES, TurnEvidenceRequest};
use serde_json::{Map, Value, json};
use std::{
    sync::{Arc, Mutex},
    time::{Duration, SystemTime, UNIX_EPOCH},
};

const UNAVAILABLE: Code = Code::RecordingBindingMismatch;
const STALE: Code = Code::RecordingScopeStale;
const READ_LIMIT: Duration = Duration::from_secs(12);
const RELEASE_LIMIT: usize = MAX_FRAME_BYTES - 1024;

pub(super) struct Grant {
    native: SelectionGrant,
    selection: RecordingSelection,
    start: Mutex<Option<WorkbenchPublicationBinding>>,
}

impl Grant {
    pub(super) fn new(window: WindowScopeSelection, selection: RecordingSelection) -> Self {
        Self {
            native: SelectionGrant {
                selection: window,
                scope_identity: selection.reference.scope_identity,
                selection_ref: selection.reference,
            },
            selection,
            start: Mutex::new(None),
        }
    }

    fn live(&self) -> Result<(), Code> {
        self.selection.with_live(|| ()).map_err(|_| STALE)
    }

    async fn observe(&self, state: &Arc<State>) -> Result<WorkbenchPublicationBinding, Code> {
        self.live()?;
        let mut arguments = Map::from_iter([
            ("index_ids".into(), json!(self.native.selection.index_ids)),
            ("member_availability".into(), json!("report")),
            ("limit_per_index".into(), json!(1)),
        ]);
        if !self.native.selection.project_ids.is_empty() {
            arguments.insert(
                "project_ids".into(),
                json!(self.native.selection.project_ids),
            );
        }
        let tool = "airk_list_files";
        let context = tools_call::read_context(tool, None).map_err(|_| STALE)?;
        let result = tools_call::selection_read(
            state,
            &self.native,
            tool.into(),
            arguments,
            ToolResponseMode::Full,
            ClientFamily::Workbench,
            context,
            Caller::Loopback,
        )
        .await
        .map_err(|_| STALE)?;
        let observed =
            WorkbenchPublicationBinding::from_snapshot_read(&result).map_err(|_| STALE)?;
        if observed.scope.selection.scope_identity != self.native.scope_identity
            || observed.scope.selection.catalog_revision
                != self.native.selection.expected_catalog_revision
            || observed.publication_vector.first_unobserved().is_some()
        {
            return Err(STALE);
        }
        self.live()?;
        Ok(observed)
    }

    fn baseline(&self) -> Result<WorkbenchPublicationBinding, Code> {
        self.start
            .lock()
            .map_err(|_| UNAVAILABLE)?
            .clone()
            .ok_or(UNAVAILABLE)
    }
}

fn same_publications(a: &WorkbenchPublicationBinding, b: &WorkbenchPublicationBinding) -> bool {
    a.scope == b.scope
        && a.publication_vector.authority == b.publication_vector.authority
        && a.publication_vector.members == b.publication_vector.members
}

impl LiveConnection {
    pub(super) async fn evidence(
        &self,
        peer: &NativePeer,
        binding: HostActivityBinding,
        request: TurnEvidenceRequest,
    ) -> Reply {
        match tokio::time::timeout(READ_LIMIT, self.read_evidence(peer, binding, request)).await {
            Ok(Ok(result)) => Reply::TurnEvidence { result },
            Ok(Err(code)) => code.into(),
            Err(_) => UNAVAILABLE.into(),
        }
    }

    async fn read_evidence(
        &self,
        peer: &NativePeer,
        binding: HostActivityBinding,
        request: TurnEvidenceRequest,
    ) -> Result<Value, Code> {
        let registered = || {
            if !peer.is_live() || !self.witness.live() {
                return Err(Code::RecordingPeerUnverified);
            }
            self.owner
                .turns
                .lock()
                .map_err(|_| UNAVAILABLE)?
                .get(&binding.session_id)
                .filter(|turn| turn.admits_activity(self.connection, binding))
                .cloned()
                .ok_or(UNAVAILABLE)
        };
        let turn = registered()?;
        let grant = &turn.evidence;
        grant.live()?;
        let state = self.owner.state.upgrade().ok_or(STALE)?;
        match request {
            TurnEvidenceRequest::Prepare {} => {
                if grant.start.lock().map_err(|_| UNAVAILABLE)?.is_some() {
                    return Err(UNAVAILABLE);
                }
                let observed = grant.observe(&state).await?;
                registered()?;
                *grant.start.lock().map_err(|_| UNAVAILABLE)? = Some(observed);
                Ok(Value::Null)
            }
            TurnEvidenceRequest::List {} => {
                grant.baseline()?;
                Ok(json!({"tools":airk_mcp::open::agent_catalog()}))
            }
            TurnEvidenceRequest::Call {
                tool,
                mut arguments,
            } => {
                if !MCP_TOOLS.contains(&tool.as_str()) {
                    return Err(UNAVAILABLE);
                }
                let overrides_scope = arguments.keys().any(|name| {
                    matches!(
                        name.as_str(),
                        "project"
                            | "project_ids"
                            | "index_ids"
                            | "index_set_ids"
                            | "workspace"
                            | "_configured_scope"
                    )
                });
                let baseline = grant.baseline()?;
                if !same_publications(&baseline, &grant.observe(&state).await?) {
                    return Err(STALE);
                }
                let argument_bytes = serde_json::to_vec(&arguments).map_err(|_| UNAVAILABLE)?;
                let native = catalog_name(&tool).to_owned();
                if matches!(
                    operation(&native),
                    "find_code" | "related_code" | "read_document"
                ) {
                    // The combined native producer preserves the member and originating revision.
                    if !grant.native.selection.project_ids.is_empty() {
                        arguments.insert(
                            "project_ids".into(),
                            json!(grant.native.selection.project_ids),
                        );
                    }
                    arguments.insert("index_ids".into(), json!(grant.native.selection.index_ids));
                }
                if tool == "trail_query"
                    && arguments
                        .get("session")
                        .is_none_or(|session| session.is_null() || session == "current")
                {
                    arguments.insert("session".into(), json!(binding.session_id));
                    arguments.insert("recording_index".into(), json!(turn.recording_index));
                }
                let mut result = if overrides_scope {
                    airk_mcp::unified::failure(
                        "workbench_turn_scope_override",
                        "This connection uses the scope approved for the turn.",
                    )
                } else {
                    let context =
                        tools_call::read_context(&native, None).map_err(|_| UNAVAILABLE)?;
                    match tools_call::selection_read(
                        &state,
                        &grant.native,
                        native,
                        arguments,
                        ToolResponseMode::Full,
                        ClientFamily::Workbench,
                        context,
                        Caller::Loopback,
                    )
                    .await
                    {
                        Ok(result) => result,
                        Err(SelectionRead::Refused(code)) => {
                            airk_mcp::unified::failure(code, "The scoped read was refused.")
                        }
                        Err(SelectionRead::Failed(_)) => airk_mcp::unified::failure(
                            "workbench_turn_evidence_failed",
                            "The scoped read failed.",
                        ),
                    }
                };
                let mut result_bytes = serde_json::to_vec(&result).map_err(|_| UNAVAILABLE)?;
                if result_bytes.len() > RELEASE_LIMIT {
                    result = airk_mcp::unified::failure(
                        "workbench_turn_evidence_result_limit",
                        "The result exceeded the turn connection budget. Ask for a smaller page.",
                    );
                    result_bytes = serde_json::to_vec(&result).map_err(|_| UNAVAILABLE)?;
                }
                let mut sources = citations(&result)?;
                let catalog = crate::service_runtime::open_reads::listing(&state, true)
                    .await
                    .map_err(|_| STALE)?;
                if catalog.namespace != grant.native.selection.namespace
                    || catalog.revision != Some(grant.native.selection.expected_catalog_revision)
                {
                    return Err(STALE);
                }
                if matches!(
                    tool.as_str(),
                    "find_code" | "related_code" | "read_document"
                ) {
                    append_native_sources(
                        &result["structuredContent"],
                        &catalog,
                        &baseline.publication_vector,
                        &mut sources,
                    )?;
                }
                if !same_publications(&baseline, &grant.observe(&state).await?) {
                    return Err(STALE);
                }
                registered()?;
                let at_ms = SystemTime::now()
                    .duration_since(UNIX_EPOCH)
                    .ok()
                    .and_then(|duration| u64::try_from(duration.as_millis()).ok())
                    .ok_or(UNAVAILABLE)?;
                let publication = baseline
                    .publication_vector
                    .members
                    .iter()
                    .find(|member| member.index_id == turn.recording_index)
                    .and_then(|member| member.current())
                    .map(|revision| revision.token);
                let witness = McpReadWitness {
                    tool,
                    arguments_sha256: framed_digest(
                        b"airk.workbench.mcp-arguments/1",
                        &[&argument_bytes],
                    ),
                    scope_identity: grant.native.scope_identity,
                    catalog_revision: grant.native.selection.expected_catalog_revision,
                    publications: baseline.publication_vector,
                    result_sha256: framed_digest(b"airk.workbench.mcp-result/1", &[&result_bytes]),
                    citations: sources,
                };
                let id = fresh()
                    .and_then(|id| Ok(id.try_into()?))
                    .map_err(|_| UNAVAILABLE)?;
                let receipt = self
                    .owner
                    .registry
                    .append_mcp_read(
                        turn.handle,
                        HostObservation {
                            id,
                            at_ms,
                            publication,
                            gaps: Vec::new(),
                            event: Observation::McpRead(Box::new(witness)),
                            origin: Origin::Host,
                            execution: None,
                        },
                        |source| admits_source(&grant.native.selection, &catalog, source),
                    )
                    .map_err(|_| UNAVAILABLE)?;
                if !matches!(receipt, WriteResult::Accepted(_)) {
                    return Err(UNAVAILABLE);
                }
                grant.live()?;
                Ok(result)
            }
        }
    }
}

fn admits_source(
    selection: &WindowScopeSelection,
    catalog: &CatalogListing,
    source: &SourceLocator,
) -> bool {
    selection.index_ids.contains(&source.index_id)
        && catalog.sources.iter().any(|root| {
            root.enabled && root.index_id == source.index_id && root.id == source.source_root_id
        })
        && (selection.project_ids.is_empty()
            || catalog.memberships.iter().any(|membership| {
                membership.index_id == source.index_id
                    && selection.project_ids.contains(&membership.project_id)
                    && membership.scope.iter().any(|atom| {
                        atom.matches_canonical(source.source_root_id, &source.source_relative_path)
                    })
            }))
}

fn citations(result: &Value) -> Result<Vec<SourceLocator>, Code> {
    let body = &result["structuredContent"];
    let mut citations = Vec::new();
    if let Some(ranking) = body["ranking"].as_array() {
        for hit in ranking {
            if hit.get("origin").is_some() {
                let origin = materialize_ranked_origin(body, hit).map_err(|_| UNAVAILABLE)?;
                push_citation(&mut citations, source_locator(origin))?;
            }
        }
    }
    collect_locators(body, &mut citations)?;
    Ok(citations)
}

fn collect_locators(node: &Value, citations: &mut Vec<SourceLocator>) -> Result<(), Code> {
    match node {
        Value::Array(items) => {
            for child in items {
                collect_locators(child, citations)?;
            }
        }
        Value::Object(fields) => {
            if fields.contains_key("source_root_id") && fields.contains_key("source_relative_path")
            {
                if let Ok(locator) = serde_json::from_value::<SourceLocator>(node.clone()) {
                    return push_citation(citations, locator);
                }
                if let Ok(origin) = serde_json::from_value::<QualifiedOrigin>(node.clone()) {
                    return push_citation(citations, source_locator(origin));
                }
            }
            for child in fields.values() {
                collect_locators(child, citations)?;
            }
        }
        _ => {}
    }
    Ok(())
}

fn append_native_sources(
    body: &Value,
    catalog: &CatalogListing,
    vector: &PublicationVector,
    output: &mut Vec<SourceLocator>,
) -> Result<(), Code> {
    // Find and Related may return canonical member results without a ranking
    // wrapper. The document owner returns one bare result and exact revision.
    let mut add_member = |index: IndexId, reply: &Value| -> Result<(), Code> {
        let publication = vector
            .members
            .iter()
            .find(|member| member.index_id == index)
            .and_then(|member| member.current())
            .ok_or(STALE)?
            .token;
        let rows: Vec<&Value> = match reply["schema"].as_str() {
            Some("airk.agent.find/1") => {
                reply["results"].as_array().into_iter().flatten().collect()
            }
            Some("airk.agent.related/1") => reply
                .get("target")
                .filter(|target| target.is_object())
                .into_iter()
                .chain(reply["locations"].as_array().into_iter().flatten())
                .collect(),
            _ => Vec::new(),
        };
        for hit in rows {
            let path = hit["path"].as_str().ok_or(UNAVAILABLE)?;
            let lines = line_range(&hit["range"], "start", "end").or_else(|| {
                hit["line"]
                    .as_u64()
                    .and_then(|line| u32::try_from(line).ok())
                    .map(|line| LineRange {
                        first: line,
                        last: line,
                    })
            });
            push_citation(
                output,
                indexed_locator(catalog, index, publication, path, lines)?,
            )?;
        }
        Ok(())
    };
    if let Some(members) = body["members"].as_array() {
        for member in members {
            let reply = &member["result"]["structuredContent"];
            if matches!(
                reply["schema"].as_str(),
                Some("airk.agent.find/1" | "airk.agent.related/1")
            ) {
                let index =
                    serde_json::from_value(member["index_id"].clone()).map_err(|_| UNAVAILABLE)?;
                add_member(index, reply)?;
            }
        }
    } else if matches!(
        body["schema"].as_str(),
        Some("airk.agent.find/1" | "airk.agent.related/1")
    ) && let [member] = vector.members.as_slice()
    {
        add_member(member.index_id, body)?;
    }
    if body["schema"] == "airk.agent.document/1"
        && let Some(locations) = body["locations"].as_array().filter(|rows| !rows.is_empty())
    {
        let revision: RevisionToken =
            serde_json::from_value(body["revision"].clone()).map_err(|_| UNAVAILABLE)?;
        let mut owners = vector.members.iter().filter(|member| {
            member
                .current()
                .is_some_and(|publication| publication.token == revision)
        });
        let index = owners.next().ok_or(STALE)?.index_id;
        if owners.next().is_some() {
            return Err(UNAVAILABLE);
        }
        let path = body["path"].as_str().ok_or(UNAVAILABLE)?;
        for location in locations {
            let lines = line_range(location, "start_line", "end_line").ok_or(UNAVAILABLE)?;
            push_citation(
                output,
                indexed_locator(catalog, index, revision, path, Some(lines))?,
            )?;
        }
    }
    Ok(())
}

fn line_range(value: &Value, start: &str, end: &str) -> Option<LineRange> {
    let first = u32::try_from(value[start].as_u64()?).ok()?;
    let last = u32::try_from(value[end].as_u64()?).ok()?;
    (first > 0 && last >= first).then_some(LineRange { first, last })
}

fn indexed_locator(
    catalog: &CatalogListing,
    index: IndexId,
    publication: RevisionToken,
    path: &str,
    lines: Option<LineRange>,
) -> Result<SourceLocator, Code> {
    let backing = catalog
        .indexes
        .iter()
        .find(|entry| entry.id == index && !entry.tombstone)
        .ok_or(STALE)?;
    let sources = catalog
        .sources
        .iter()
        .filter(|source| source.index_id == index && source.enabled);
    let aliases = sources
        .clone()
        .flat_map(|source| {
            source
                .aliases
                .iter()
                .map(|alias| (alias.clone(), source.canonical_path.clone()))
        })
        .collect();
    let location = airk_store::roots::source_location(&backing.backing.root, &aliases, path)
        .map_err(|_| UNAVAILABLE)?;
    let mut roots = sources.filter(|source| source.canonical_path == location.root);
    let source_root_id = roots.next().ok_or(UNAVAILABLE)?.id;
    if roots.next().is_some() {
        return Err(UNAVAILABLE);
    }
    Ok(SourceLocator {
        index_id: index,
        source_root_id,
        publication,
        source_relative_path: location.relative_path,
        content_sha256: None,
        lines,
    })
}

fn source_locator(origin: QualifiedOrigin) -> SourceLocator {
    SourceLocator {
        index_id: origin.index_id,
        source_root_id: origin.source_root_id,
        publication: origin.publication.token,
        source_relative_path: origin.source_relative_path,
        content_sha256: None,
        lines: None,
    }
}

fn push_citation(citations: &mut Vec<SourceLocator>, source: SourceLocator) -> Result<(), Code> {
    if !citations.contains(&source) {
        if citations.len() == McpReadWitness::MAX_CITATIONS {
            return Err(UNAVAILABLE);
        }
        citations.push(source);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use airk_core::identity::{Incarnation, Sha256Digest};

    fn binding() -> WorkbenchPublicationBinding {
        let digest = "12".repeat(32);
        let index = "idx_11111111111111111111111111111111";
        serde_json::from_value(json!({
            "scope":{
                "project_ids":["prj_22222222222222222222222222222222"],
                "index_ids":[index],
                "selection":{"owner":"window","scope_identity":digest,"catalog_revision":12},
                "member_availability":"report",
                "identity":"34".repeat(32),
            },
            "publication_vector":{"authority":"56".repeat(32),"observed_from_unix_ms":1,
                "observed_to_unix_ms":2,"members":[{"index_id":index,"state":"unpublished"}]}
        }))
        .unwrap()
    }

    #[test]
    fn source_citations_respect_exact_files_subtrees_and_selected_project() {
        use airk_core::{
            catalog_management::CatalogSource,
            index_catalog::{Membership, PathScope, ScopeAtom},
        };
        let index = "idx_11111111111111111111111111111111".parse().unwrap();
        let selected = "prj_22222222222222222222222222222222".parse().unwrap();
        let other = "prj_33333333333333333333333333333333".parse().unwrap();
        let root = "src_44444444444444444444444444444444".parse().unwrap();
        let selection = WindowScopeSelection {
            namespace: Incarnation::from_bytes([1; 16]),
            expected_catalog_revision: airk_core::index_catalog::CatalogRevision::INITIAL,
            index_ids: vec![index],
            project_ids: vec![selected],
        };
        let membership = |project_id, kind, path: &str| Membership {
            project_id,
            index_id: index,
            revision: selection.expected_catalog_revision,
            scope: vec![ScopeAtom {
                source_root_id: root,
                kind,
                path: path.into(),
            }],
        };
        let mut catalog = CatalogListing {
            namespace: selection.namespace,
            revision: Some(selection.expected_catalog_revision),
            indexes: Vec::new(),
            projects: Vec::new(),
            memberships: vec![
                membership(selected, PathScope::Subtree, "docs/public"),
                membership(selected, PathScope::Exact, "NOTICE"),
                membership(other, PathScope::Subtree, ""),
            ],
            sources: vec![CatalogSource {
                id: root,
                index_id: index,
                canonical_path: "fixture".into(),
                owner: true,
                enabled: true,
                aliases: Vec::new(),
            }],
        };
        let accepts = |catalog: &CatalogListing, path: &str| {
            admits_source(
                &selection,
                catalog,
                &SourceLocator {
                    index_id: index,
                    source_root_id: root,
                    publication: RevisionToken {
                        incarnation: Incarnation::from_bytes([1; 16]),
                        generation: 1,
                        revision: Sha256Digest::from_bytes([2; 32]),
                    },
                    source_relative_path: path.into(),
                    content_sha256: None,
                    lines: None,
                },
            )
        };
        for path in ["docs/public/example.md", "NOTICE"] {
            assert!(accepts(&catalog, path), "{path}");
        }
        for path in [
            "docs/private/example.md",
            "docs/publicity/advert.md",
            "NOTICE/other",
        ] {
            assert!(!accepts(&catalog, path), "{path}");
        }
        catalog.sources[0].enabled = false;
        assert!(!accepts(&catalog, "NOTICE"));
    }

    #[test]
    fn publication_fence_checks_the_catalog_and_member_heads() {
        let original = binding();
        let mut later = original.clone();
        later.publication_vector.observed_to_unix_ms += 3;
        assert!(same_publications(&original, &later));
        later.publication_vector.authority = Sha256Digest::from_bytes([9; 32]);
        assert!(!same_publications(&original, &later));
        let mut changed = original.clone();
        changed.publication_vector.members[0].state =
            airk_core::combined_reads::PublicationObservation::Unobserved;
        assert!(!same_publications(&original, &changed));
        let mut changed = original.clone();
        changed.scope.selection.catalog_revision =
            airk_core::index_catalog::CatalogRevision::INITIAL;
        assert!(!same_publications(&original, &changed));
    }
}
