// SPDX-License-Identifier: Apache-2.0
//! Reads fenced to one recording registration and its startup publications.
use super::{BoundTurn, Code, LiveConnection, NativePeer, Registry, Reply};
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
    identity::{Incarnation, RevisionToken, Sha256Digest, framed_digest},
    index_catalog::IndexId,
    service::{ToolResponseMode, WindowScopeSelection},
    tool_names::{MCP_TOOLS, catalog_name, operation},
    usage::ClientFamily,
    workbench_admission::WorkbenchPublicationBinding,
    workbench_records::{
        LineRange, McpOutcome, McpReadWitness, McpRefusal, Observation, SourceLocator,
    },
};
use airk_ipc::workbench_recording::{
    HostActivityBinding, MAX_FRAME_BYTES, TurnEvidenceInput, TurnEvidenceRequest,
};
use serde_json::{Map, Value, json};
use std::{
    collections::BTreeMap,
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
    pending: Mutex<Option<(Incarnation, Candidate)>>,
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
            pending: Mutex::new(None),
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

    pub(super) fn recording_publication(&self, index: IndexId) -> Option<RevisionToken> {
        let start = self.start.lock().ok()?;
        let member = start
            .as_ref()?
            .publication_vector
            .members
            .iter()
            .find(|member| member.index_id == index)?;
        member.current().map(|publication| publication.token)
    }

    /// What this turn's channel lists: the tools that it also answers.
    fn list(&self) -> Result<Value, Code> {
        self.live()?;
        self.baseline()?;
        let mut tools = airk_mcp::open::agent_catalog();
        tools.retain(|tool| offered(&tool.name));
        Ok(json!({"tools": tools}))
    }

    fn baseline(&self) -> Result<WorkbenchPublicationBinding, Code> {
        self.start
            .lock()
            .map_err(|_| UNAVAILABLE)?
            .clone()
            .ok_or(UNAVAILABLE)
    }
}

/// Find and Read answer only through the evidence executor, whose reply must
/// be checked again at its delivery. A recording reply is stored and released
/// by the recording owner, which has no such check, so this channel refuses
/// both and does not list them.
fn offered(tool: &str) -> bool {
    !crate::service_runtime::evidence_read::is_tool(catalog_name(tool))
}

fn same_publications(a: &WorkbenchPublicationBinding, b: &WorkbenchPublicationBinding) -> bool {
    a.scope == b.scope
        && a.publication_vector.authority == b.publication_vector.authority
        && a.publication_vector.members == b.publication_vector.members
}

struct Attempt {
    tool: String,
    arguments_sha256: Sha256Digest,
    arguments: Result<Map<String, Value>, McpRefusal>,
}

impl Attempt {
    fn parse(input: TurnEvidenceInput) -> Self {
        use serde_json::value::RawValue;
        let json = match input {
            TurnEvidenceInput::Parameters { json } => json,
            TurnEvidenceInput::Malformed { frame_sha256 } => {
                return Self {
                    tool: "<unknown>".into(),
                    arguments_sha256: frame_sha256,
                    arguments: Err(McpRefusal::Malformed),
                };
            }
        };
        let raw = json.as_deref().unwrap_or("null");
        let fields = serde_json::from_str::<BTreeMap<String, Box<RawValue>>>(raw);
        let name = fields
            .as_ref()
            .ok()
            .and_then(|fields| fields.get("name"))
            .and_then(|name| serde_json::from_str::<String>(name.get()).ok());
        let tool = name
            .as_deref()
            .filter(|name| {
                !name.is_empty()
                    && name.len() <= 96
                    && name.bytes().all(|byte| {
                        byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'-' | b'.')
                    })
            })
            .unwrap_or("<unknown>")
            .to_owned();
        let args = fields
            .as_ref()
            .ok()
            .and_then(|fields| fields.get("arguments"))
            .map(|args| args.get());
        let digest_input = args.unwrap_or(if fields.is_ok() { "{}" } else { raw });
        let arguments_sha256 = framed_digest(
            b"airk.workbench.mcp-arguments/1",
            &[digest_input.as_bytes()],
        );
        let arguments = fields
            .as_ref()
            .map_err(|_| McpRefusal::Malformed)
            .and_then(|fields| {
                if name.is_none()
                    || fields
                        .keys()
                        .any(|key| !matches!(key.as_str(), "name" | "arguments" | "_meta"))
                {
                    return Err(McpRefusal::Malformed);
                }
                let arguments = serde_json::from_str::<Map<String, Value>>(args.unwrap_or("{}"))
                    .map_err(|_| McpRefusal::Malformed)?;
                if !MCP_TOOLS.contains(&tool.as_str()) {
                    return Err(McpRefusal::UnknownTool);
                }
                if !offered(&tool) {
                    return Err(McpRefusal::ReadRefused);
                }
                if arguments.keys().any(|name| {
                    matches!(
                        name.as_str(),
                        "project"
                            | "project_ids"
                            | "index_ids"
                            | "index_set_ids"
                            | "workspace"
                            | "_configured_scope"
                    )
                }) {
                    return Err(McpRefusal::ScopeOverride);
                }
                Ok(arguments)
            });
        Self {
            tool,
            arguments_sha256,
            arguments,
        }
    }
}

struct Candidate {
    tool: String,
    arguments_sha256: Sha256Digest,
    result: Value,
    outcome: McpOutcome,
    sources: Vec<SourceLocator>,
}

impl Candidate {
    fn refuse(&mut self, reason: McpRefusal) {
        let code = match reason {
            McpRefusal::Malformed => "workbench_turn_mcp_malformed",
            McpRefusal::UnknownTool => "workbench_turn_mcp_unknown_tool",
            McpRefusal::ScopeOverride => "workbench_turn_scope_override",
            McpRefusal::Revoked => "workbench_turn_mcp_revoked",
            McpRefusal::ScopeStale => "workbench_turn_mcp_scope_stale",
            McpRefusal::ReadFailed => "workbench_turn_evidence_failed",
            McpRefusal::ReadRefused => "workbench_turn_mcp_read_refused",
            McpRefusal::ResultLimit => "workbench_turn_evidence_result_limit",
        };
        self.outcome = McpOutcome::Refused { reason };
        self.result = airk_mcp::unified::failure(code, "The Workbench AIRK call was refused.");
        self.sources.clear();
    }
}

impl LiveConnection {
    pub(super) async fn evidence(
        &self,
        peer: &NativePeer,
        binding: HostActivityBinding,
        request: TurnEvidenceRequest,
    ) -> Reply {
        match self.read_evidence(peer, binding, request).await {
            Ok(result) => Reply::TurnEvidence { result },
            Err(code) => code.into(),
        }
    }

    async fn read_evidence(
        &self,
        peer: &NativePeer,
        binding: HostActivityBinding,
        request: TurnEvidenceRequest,
    ) -> Result<Value, Code> {
        if !peer.is_live() || !self.witness.live() {
            return Err(Code::RecordingPeerUnverified);
        }
        let turn = self
            .owner
            .turns
            .lock()
            .map_err(|_| UNAVAILABLE)?
            .get(&binding.session_id)
            .filter(|turn| turn.admits_activity(self.connection, binding))
            .cloned()
            .ok_or(UNAVAILABLE)?;
        let grant = &turn.evidence;
        let state = self.owner.state.upgrade().ok_or(STALE)?;
        match request {
            TurnEvidenceRequest::Prepare {} => {
                if grant.start.lock().map_err(|_| UNAVAILABLE)?.is_some() {
                    return Err(UNAVAILABLE);
                }
                let observed = tokio::time::timeout(READ_LIMIT, grant.observe(&state))
                    .await
                    .map_err(|_| STALE)??;
                *grant.start.lock().map_err(|_| UNAVAILABLE)? = Some(observed);
                Ok(Value::Null)
            }
            TurnEvidenceRequest::List {} => grant.list(),
            TurnEvidenceRequest::Call { id, input, revoked } => {
                let baseline = grant.baseline()?;
                if grant.pending.lock().map_err(|_| UNAVAILABLE)?.is_some() {
                    return Err(UNAVAILABLE);
                }
                let Attempt {
                    tool,
                    arguments_sha256,
                    arguments,
                } = Attempt::parse(input);
                let mut candidate = Candidate {
                    tool,
                    arguments_sha256,
                    result: Value::Null,
                    outcome: McpOutcome::Completed,
                    sources: Vec::new(),
                };
                let evaluated = if revoked {
                    Err(McpRefusal::Revoked)
                } else {
                    match arguments {
                        Ok(arguments) => tokio::time::timeout(
                            READ_LIMIT,
                            evaluate(
                                &state,
                                grant,
                                &turn,
                                binding,
                                &baseline,
                                &candidate.tool,
                                arguments,
                            ),
                        )
                        .await
                        .unwrap_or(Err(McpRefusal::ReadFailed)),
                        Err(refusal) => Err(refusal),
                    }
                };
                match evaluated {
                    Ok((result, sources)) => {
                        candidate.result = result;
                        candidate.sources = sources;
                    }
                    Err(refusal) => candidate.refuse(refusal),
                }
                *grant.pending.lock().map_err(|_| UNAVAILABLE)? = Some((id, candidate));
                Ok(Value::Null)
            }
            TurnEvidenceRequest::Finish { id, revoked } => {
                let baseline = grant.baseline()?;
                let mut candidate = grant
                    .pending
                    .lock()
                    .map_err(|_| UNAVAILABLE)?
                    .take_if(|(staged, _)| *staged == id)
                    .ok_or(UNAVAILABLE)?
                    .1;
                if revoked {
                    candidate.refuse(McpRefusal::Revoked);
                } else if candidate.outcome == McpOutcome::Completed
                    && !tokio::time::timeout(READ_LIMIT, grant.observe(&state))
                        .await
                        .is_ok_and(|observed| {
                            observed.is_ok_and(|observed| same_publications(&baseline, &observed))
                        })
                {
                    candidate.refuse(McpRefusal::ScopeStale);
                }
                if !peer.is_live() || !self.witness.live() {
                    return Err(Code::RecordingPeerUnverified);
                }
                let append = |candidate: &Candidate| {
                    append_outcome(
                        &self.owner.registry,
                        turn.handle,
                        turn.recording_index,
                        id,
                        &baseline,
                        candidate,
                    )
                };
                let result = append(&candidate);
                if result.is_err() && candidate.outcome == McpOutcome::Completed {
                    let reason = if grant.live().is_err() {
                        McpRefusal::ScopeStale
                    } else {
                        McpRefusal::ReadFailed
                    };
                    candidate.refuse(reason);
                    return append(&candidate);
                }
                result
            }
        }
    }
}

async fn evaluate(
    state: &Arc<State>,
    grant: &Grant,
    turn: &BoundTurn,
    binding: HostActivityBinding,
    baseline: &WorkbenchPublicationBinding,
    tool: &str,
    mut arguments: Map<String, Value>,
) -> Result<(Value, Vec<SourceLocator>), McpRefusal> {
    let stale = McpRefusal::ScopeStale;
    if !same_publications(baseline, &grant.observe(state).await.map_err(|_| stale)?) {
        return Err(stale);
    }
    let native = catalog_name(tool).to_owned();
    // Related reads through the combined facade, which takes the grant as
    // arguments.
    let related = operation(&native) == "related_code";
    if related {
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
    let failure = McpRefusal::ReadFailed;
    let context = tools_call::read_context(&native, None).map_err(|_| failure)?;
    let result = tools_call::selection_read(
        state,
        &grant.native,
        native,
        arguments,
        ToolResponseMode::Full,
        ClientFamily::Workbench,
        context,
        Caller::Loopback,
    )
    .await
    .map_err(|error| match error {
        SelectionRead::Refused(_) => McpRefusal::ReadRefused,
        SelectionRead::Retry(_) | SelectionRead::Failed(_) => failure,
    })?;
    if result["isError"] == true {
        return Err(McpRefusal::ReadRefused);
    }
    if serde_json::to_vec(&result).map_err(|_| failure)?.len() > RELEASE_LIMIT {
        return Err(McpRefusal::ResultLimit);
    }
    let mut sources = citations(&result).map_err(|_| failure)?;
    if related || !sources.is_empty() {
        let catalog = crate::service_runtime::open_reads::listing(state, true)
            .await
            .map_err(|_| stale)?;
        if catalog.namespace != grant.native.selection.namespace
            || catalog.revision != Some(grant.native.selection.expected_catalog_revision)
        {
            return Err(stale);
        }
        if related {
            append_native_sources(
                &result["structuredContent"],
                &catalog,
                &baseline.publication_vector,
                &mut sources,
            )
            .map_err(|_| failure)?;
        }
        if !sources
            .iter()
            .all(|source| admits_source(&grant.native.selection, &catalog, source))
        {
            return Err(McpRefusal::ReadRefused);
        }
    }
    Ok((result, sources))
}

fn append_outcome(
    registry: &Registry,
    handle: crate::workbench_records::binding::TurnHandle,
    recording_index: IndexId,
    id: Incarnation,
    baseline: &WorkbenchPublicationBinding,
    candidate: &Candidate,
) -> Result<Value, Code> {
    let at_ms = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .ok()
        .and_then(|duration| u64::try_from(duration.as_millis()).ok())
        .ok_or(UNAVAILABLE)?;
    let publication = baseline
        .publication_vector
        .members
        .iter()
        .find(|member| member.index_id == recording_index)
        .and_then(|member| member.current())
        .map(|revision| revision.token);
    let result = serde_json::to_vec(&candidate.result).map_err(|_| UNAVAILABLE)?;
    let witness = McpReadWitness {
        tool: candidate.tool.clone(),
        arguments_sha256: candidate.arguments_sha256,
        scope_identity: baseline.scope.selection.scope_identity,
        catalog_revision: baseline.scope.selection.catalog_revision,
        publications: baseline.publication_vector.clone(),
        result_sha256: framed_digest(b"airk.workbench.mcp-result/1", &[&result]),
        citations: candidate.sources.clone(),
        outcome: Some(candidate.outcome),
    };
    let receipt = registry
        .append_mcp_read(
            handle,
            HostObservation {
                id: id.try_into().map_err(|_| UNAVAILABLE)?,
                at_ms,
                publication,
                gaps: Vec::new(),
                event: Observation::McpRead(Box::new(witness)),
                origin: Origin::Host,
                execution: None,
            },
        )
        .map_err(|_| UNAVAILABLE)?;
    if !matches!(receipt, WriteResult::Accepted(_)) {
        return Err(UNAVAILABLE);
    }
    Ok(candidate.result.clone())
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
            || super::super::workbench_reads::subtree_memberships(catalog)
                .iter()
                .any(|membership| {
                    membership.index_id == source.index_id
                        && selection.project_ids.contains(&membership.project_id)
                        && membership.scope.iter().any(|atom| {
                            atom.matches_canonical(
                                source.source_root_id,
                                &source.source_relative_path,
                            )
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
    // Related may return canonical member results without a ranking wrapper.
    let mut add_member = |index: IndexId, reply: &Value| -> Result<(), Code> {
        let publication = vector
            .members
            .iter()
            .find(|member| member.index_id == index)
            .and_then(|member| member.current())
            .ok_or(STALE)?
            .token;
        let rows: Vec<&Value> = match reply["schema"].as_str() {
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
            if reply["schema"] == "airk.agent.related/1" {
                let index =
                    serde_json::from_value(member["index_id"].clone()).map_err(|_| UNAVAILABLE)?;
                add_member(index, reply)?;
            }
        }
    } else if body["schema"] == "airk.agent.related/1"
        && let [member] = vector.members.as_slice()
    {
        add_member(member.index_id, body)?;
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
    fn retained_refusals_preserve_independently_hashed_scope_escape_and_invalid_arguments()
    -> anyhow::Result<()> {
        use crate::workbench_records::{
            binding::TurnBinding,
            reads::{Owner, Scope, TrailMember},
        };
        use airk_core::{
            index_catalog::CatalogRevision,
            service::ProjectRegistration,
            workbench_records::{Client, reads::TRAIL_QUERY_TOOL},
        };

        let temp = airk_ipc::test_support::PrivateTempDir::new()?;
        let control = temp.path().join("control");
        airk_ipc::endpoint::prepare_root(&control)?;
        let instance = Incarnation::from_bytes([1; 16]);
        let mut baseline = binding();
        baseline.scope.selection.catalog_revision = CatalogRevision::INITIAL;
        let scope_id = baseline.scope.selection.scope_identity;
        let index = baseline.publication_vector.members[0].index_id;
        let id = |n| Incarnation::from_bytes([n; 16]);
        let registry = Registry::new(instance, &control)?;
        let selection = RecordingSelection::fixture(instance, scope_id)?;
        let turn = registry.register(
            TurnBinding {
                service_instance: instance,
                owner: id(2),
                conversation: id(3).try_into()?,
                click: id(4).try_into()?,
                process_owner: id(5),
                scope: scope_id,
                index,
                roots: Default::default(),
                other_indexes: Default::default(),
                write_folder_outside_project: false,
                write_root: None,
                cwd: temp.path().canonicalize()?,
                client: Client::Codex,
                expected_vendor_session: None,
            },
            selection.clone(),
            || true,
        )?;
        assert!(
            selection
                .gate
                .revoke_selection(&[selection.reference.grant_nonce])?
                .is_empty()
        );

        let cases = [
            (
                r#"{"name":"related_code","arguments":{ "workspace" : "other", "query":"private" }}"#,
                "related_code",
                McpRefusal::ScopeOverride,
                "scope_override",
                "47bedcd51dc11e9df5e49ed5a4262ad966e4bd1ad3c30ac758c508eab0d85b1f",
            ),
            (
                r#"{"name":"find_code","arguments":["bad"]}"#,
                "find_code",
                McpRefusal::Malformed,
                "malformed",
                "c16d50e3c92eb84fe44ec05fba6fb59d10433cea89dcd1f200888925545e93c3",
            ),
            (
                r#"{"name":"invented_tool","arguments":{ "x": 1 }}"#,
                "invented_tool",
                McpRefusal::UnknownTool,
                "unknown_tool",
                "f58fa3d97c1631a76653f105086d11b82b2273ce582c2232eff8d6c7c4bf7f81",
            ),
        ];
        for (position, (params, _, expected, _, _)) in cases.iter().enumerate() {
            let attempt = Attempt::parse(TurnEvidenceInput::Parameters {
                json: Some((*params).to_owned()),
            });
            assert_eq!(attempt.arguments, Err(*expected));
            let mut candidate = Candidate {
                tool: attempt.tool,
                arguments_sha256: attempt.arguments_sha256,
                result: Value::Null,
                outcome: McpOutcome::Completed,
                sources: Vec::new(),
            };
            candidate.refuse(attempt.arguments.unwrap_err());
            let reply = append_outcome(
                &registry,
                turn,
                index,
                id(30 + position as u8),
                &baseline,
                &candidate,
            )
            .map_err(|code| anyhow::anyhow!("unexpected recorder refusal: {code:?}"))?;
            assert_eq!(reply["isError"], true);
            assert!(!reply.to_string().contains("\"private\""));
        }

        let owner = Owner::new()?;
        let context = tools_call::read_context(TRAIL_QUERY_TOOL, None)?;
        let scope = Scope {
            instance,
            identity: scope_id,
            index,
            roots: Default::default(),
            trail_members: BTreeMap::from([(
                index,
                TrailMember {
                    backing: ProjectRegistration::new(
                        "fixture".into(),
                        "data".into(),
                        "main".into(),
                    )?,
                    roots: Vec::new(),
                    whole_roots: Default::default(),
                    paths: Some(Vec::new()),
                },
            )]),
            exact_mcp_session: true,
            current: None,
            list_project: None,
        };
        let reopened = owner.read(
            &control,
            &scope,
            Caller::Owner,
            TRAIL_QUERY_TOOL,
            Map::from_iter([("session".into(), json!(turn.session()))]),
            &context,
        )?;
        let rows = reopened["result"]["events"].as_array().unwrap();
        assert_eq!(rows.len(), cases.len());
        for (row, (_, tool, _, reason, digest)) in rows.iter().zip(cases) {
            assert_eq!(row["row"]["schema"], "airk.workbench.trail-event/4");
            let event = &row["row"]["event"];
            assert_eq!(event["tool"], tool);
            assert_eq!(event["arguments_sha256"], digest);
            assert_eq!(event["scope_identity"], json!(scope_id));
            assert_eq!(event["catalog_revision"], json!(CatalogRevision::INITIAL));
            assert_eq!(event["outcome"], json!({"kind":"refused","reason":reason}));
            assert_eq!(event["citations"], json!([]));
        }
        Ok(())
    }

    /// Find and Read are refused on this channel under either spelling and
    /// before any read, whatever scope they name, and are not listed. Another
    /// tool still passes (Related, the healthy control).
    #[test]
    fn find_and_read_are_refused_and_not_listed() {
        let parsed = |params: &str| {
            Attempt::parse(TurnEvidenceInput::Parameters {
                json: Some(params.into()),
            })
            .arguments
        };
        for refused in [
            r#"{"name":"find_code","arguments":{"query":"payout"}}"#,
            r#"{"name":"find_code","arguments":{"query":"payout","workspace":"other"}}"#,
            r#"{"name":"read_document","arguments":{"path":"docs/payouts.md"}}"#,
        ] {
            assert_eq!(parsed(refused), Err(McpRefusal::ReadRefused), "{refused}");
        }
        assert!(parsed(r#"{"name":"related_code","arguments":{"target":"pay"}}"#).is_ok());
        for name in ["find_code", "airk_find_code", "read_document"] {
            assert!(!offered(name), "{name}");
        }
        assert!(offered("related_code"));
    }

    /// The list that a bound turn gets, from the grant that also answers its
    /// calls: it has neither Find nor Read and keeps the others. A turn whose
    /// grant ended, or that was never prepared, gets no list.
    #[test]
    fn a_bound_turn_lists_exactly_the_tools_that_it_answers() -> anyhow::Result<()> {
        let instance = Incarnation::from_bytes([1; 16]);
        let baseline = binding();
        let selection =
            RecordingSelection::fixture(instance, baseline.scope.selection.scope_identity)?;
        let window = WindowScopeSelection {
            namespace: Incarnation::from_bytes([2; 16]),
            expected_catalog_revision: airk_core::index_catalog::CatalogRevision::INITIAL,
            index_ids: vec![baseline.publication_vector.members[0].index_id],
            project_ids: Vec::new(),
        };
        let grant = Grant::new(window, selection.clone());
        assert_eq!(grant.list(), Err(UNAVAILABLE));
        *grant.start.lock().unwrap() = Some(baseline);
        let list = grant
            .list()
            .map_err(|code| anyhow::anyhow!("no list: {code:?}"))?;
        let names: Vec<&str> = list["tools"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|tool| tool["name"].as_str())
            .collect();
        let known = airk_mcp::open::agent_catalog();
        assert_eq!(names.len() + 2, known.len(), "{names:?}");
        assert!(names.contains(&"related_code"), "{names:?}");
        for tool in &known {
            let params = json!({"name": tool.name, "arguments": {}}).to_string();
            let answers = Attempt::parse(TurnEvidenceInput::Parameters { json: Some(params) })
                .arguments
                != Err(McpRefusal::ReadRefused);
            assert_eq!(
                answers,
                names.contains(&tool.name.as_ref()),
                "{}",
                tool.name
            );
        }
        let nonces = [selection.reference.grant_nonce];
        assert!(selection.gate.revoke_selection(&nonces)?.is_empty());
        assert_eq!(grant.list(), Err(STALE));
        Ok(())
    }

    #[test]
    fn source_citations_respect_whole_path_components_and_the_selected_group() {
        use airk_core::{catalog_management::CatalogSource, index_catalog::QueryProject};
        use airk_host::catalog_test_fixture::subtree_member;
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
        let group = |id| QueryProject {
            id,
            name: "Fixture".into(),
            definition_revision: selection.expected_catalog_revision,
            scope_revision: selection.expected_catalog_revision,
            defaults_revision: selection.expected_catalog_revision,
            default_indexes: Vec::new(),
            description: None,
            group: Default::default(),
        };
        let member = |project, subtrees: &[_]| {
            subtree_member(
                project,
                index,
                selection.expected_catalog_revision,
                subtrees,
            )
        };
        let mut catalog = CatalogListing {
            namespace: selection.namespace,
            revision: Some(selection.expected_catalog_revision),
            indexes: Vec::new(),
            projects: vec![group(selected), group(other)],
            memberships: vec![
                member(selected, &[(root, "docs/public"), (root, "legal")]),
                member(other, &[(root, "")]),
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
        for path in ["docs/public/example.md", "legal/NOTICE"] {
            assert!(accepts(&catalog, path), "{path}");
        }
        for path in [
            "docs/private/example.md",
            "docs/publicity/advert.md",
            "NOTICE",
        ] {
            assert!(!accepts(&catalog, path), "{path}");
        }
        catalog.sources[0].enabled = false;
        assert!(!accepts(&catalog, "legal/NOTICE"));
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
