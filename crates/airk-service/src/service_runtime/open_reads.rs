// SPDX-License-Identifier: Apache-2.0
//! U105/U110 open agent reads (`docs/split/open-agent-access.md` step 5,
//! contracts §2.9): M3 `ToolSelection::Open` and the `list_scopes` tool.
//! Native owner reads can select indexes or sets over the pipe. The loopback
//! adapter serves release Help and refuses evidence during the Trim transition.
//!
//! The scope decision is `airk_core::agent_scope` over a catalog listing read
//! here at one revision: the call's named indexes and sets, or else the
//! stored default of its workspace folder. A resolved scope is leased
//! through the agent plane. Set scopes use the canonical membership-backed
//! reader and direct indexes retain whole-index admission.
use super::{
    State, agent_plane, revoke_agent_dropped, root_probes::RootProbes, tools_call, workbench_reads,
};
use crate::workbench_records::reads::{self, Caller};
use airk_core::{
    agent_scope::{self, CatalogListing},
    agent_workspace::{self, WorkspaceDefaults},
    catalog_management::{CatalogItem, CatalogKind, CatalogPageRequest, MAX_PAGE_BYTES},
    group_rules::{RootObservation, RuleMode, RuleReview, review},
    identity::Incarnation,
    index_catalog::{MAX_SELECTION, SourceImportState},
    service::{ControlResponse, ToolResponseMode, ToolSelection},
};
use airk_kernel::location_resolution::ReadSelection;
use airk_mcp::read_attempt::ReadAttemptContext;
use airk_store::service::registry::catalog::{RootLook, look_at};
use serde_json::{Map, Value, json};
use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
    sync::Arc,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

/// How long a listing waits for the registry, as the grant check waits.
const REGISTRY_WAIT: Duration = Duration::from_secs(2);
/// Bounds the page loops of one listing (a defensive stop, not a budget).
const MAX_LISTING_PAGES: usize = 4096;
/// The agent budget is full of other connections' live leases.
pub(super) const AGENT_SELECTION_CAPACITY: &str = "agent_selection_capacity";

/// One open read as M3 (or the HTTPS open backend) asked for it.
pub(super) struct OpenCall {
    pub(super) index_names: Vec<String>,
    pub(super) set_names: Vec<String>,
    /// U110: the caller's workspace folder, whose stored default applies
    /// when no index or set is named.
    pub(super) workspace: Option<String>,
    /// The agent connection's configured scope (its `X-AIRK-Scope` header):
    /// one index set or index, by id or name. It applies when the call
    /// names nothing, before any workspace default.
    pub(super) configured_scope: Option<String>,
    pub(super) tool: String,
    pub(super) arguments: Map<String, Value>,
    pub(super) mode: ToolResponseMode,
    pub(super) client: airk_core::usage::ClientFamily,
}

/// During Trim, only release Help is available over the agent transports.
fn loopback_help_allowed(call: &OpenCall) -> bool {
    airk_frontend::tool_call::is_local_help(&call.tool)
        && call.index_names.is_empty()
        && call.set_names.is_empty()
        && call.workspace.is_none()
}

fn refused(code: &str) -> ControlResponse {
    ControlResponse::Failure { code: code.into() }
}

/// The catalog at one revision: every index, index set and membership and,
/// with `sources`, every live index's sources. Blocking; refused unless the
/// catalog is activated, of a supported contract and not fenced.
fn read_listing(
    control: &Path,
    sources: bool,
    report_busy: bool,
) -> Result<CatalogListing, &'static str> {
    let unavailable = |error| {
        if report_busy && airk_store::service::registry::is_read_contention(&error) {
            "registry_busy"
        } else {
            agent_scope::SCOPE_UNAVAILABLE
        }
    };
    let mut registry = airk_store::service::registry::ServiceRegistry::open_saved_before(
        control,
        Some(Instant::now() + REGISTRY_WAIT),
    )
    .map_err(unavailable)?;
    let catalog = registry
        .catalog_state()
        .map_err(unavailable)?
        .ok_or(agent_scope::SCOPE_UNAVAILABLE)?;
    let pending = registry
        .catalog_pending_fence()
        .map_err(unavailable)?
        .is_some();
    if pending
        || !catalog.activated
        || catalog.authority_contract != 1
        || catalog.policy_contract
            > airk_store::service::registry::catalog::SUPPORTED_POLICY_CONTRACT
    {
        return Err(agent_scope::SCOPE_UNAVAILABLE);
    }
    let mut page = |kind, index_id| -> Result<Vec<CatalogItem>, &'static str> {
        let mut items = Vec::new();
        let mut after = None;
        for _ in 0..MAX_LISTING_PAGES {
            let page = registry
                .catalog_page(&CatalogPageRequest {
                    kind,
                    index_id,
                    project_id: None,
                    after: after.take(),
                    expected_catalog_revision: Some(catalog.revision),
                    limit: MAX_SELECTION,
                    max_bytes: MAX_PAGE_BYTES,
                })
                .map_err(unavailable)?;
            if page.namespace != catalog.namespace || page.revision != catalog.revision {
                return Err(agent_scope::SCOPE_UNAVAILABLE);
            }
            items.extend(page.items);
            match page.continuation {
                Some(next) => after = Some(next),
                None => return Ok(items),
            }
        }
        Err(agent_scope::SCOPE_UNAVAILABLE)
    };
    let mut listing = CatalogListing {
        namespace: catalog.namespace,
        revision: Some(catalog.revision),
        indexes: Vec::new(),
        projects: Vec::new(),
        memberships: Vec::new(),
        sources: Vec::new(),
    };
    for kind in [
        CatalogKind::Indexes,
        CatalogKind::Projects,
        CatalogKind::Memberships,
    ] {
        for item in page(kind, None)? {
            match item {
                CatalogItem::Index(index) => listing.indexes.push(index),
                CatalogItem::Project(project) => listing.projects.push(project),
                CatalogItem::Membership(membership) => listing.memberships.push(membership),
                _ => return Err(agent_scope::SCOPE_UNAVAILABLE),
            }
        }
    }
    if sources {
        let live: Vec<_> = listing
            .indexes
            .iter()
            .filter(|index| !index.tombstone)
            .map(|index| index.id)
            .collect();
        for id in live {
            for item in page(CatalogKind::Sources, Some(id))? {
                let CatalogItem::Source(source) = item else {
                    return Err(agent_scope::SCOPE_UNAVAILABLE);
                };
                listing.sources.push(source);
            }
        }
    }
    Ok(listing)
}

pub(super) async fn listing(state: &State, sources: bool) -> Result<CatalogListing, &'static str> {
    let control = state.control_root.clone();
    tokio::task::spawn_blocking(move || read_listing(&control, sources, false))
        .await
        .unwrap_or(Err(agent_scope::SCOPE_UNAVAILABLE))
}

/// Only pre-query setup exposes contention as a retryable scope read.
pub(super) async fn listing_before_query(
    state: &State,
    sources: bool,
) -> Result<CatalogListing, tools_call::SelectionRead> {
    let control = state.control_root.clone();
    tokio::task::spawn_blocking(move || read_listing(&control, sources, true))
        .await
        .unwrap_or(Err(agent_scope::SCOPE_UNAVAILABLE))
        .map_err(|code| {
            if code == "registry_busy" {
                tools_call::setup_refusal(
                    tools_call::RegistrySetupBusy(airk_core::service::REGISTRY_BUSY_RETRY_MS)
                        .into(),
                )
            } else {
                tools_call::SelectionRead::Refused(code)
            }
        })
}

/// The listing with every reason that holds now for the rules this read uses,
/// or nothing when no reason is new. The stored reasons come from the last full
/// scan, and a folder that is gone gets no scan, so a read of a group looks at
/// its reviewed places itself. It stores nothing.
///
/// The listing already has everything that says where to look, so nothing holds
/// the registry meanwhile. If the catalog changes, the issue and the selection
/// that the read holds since the listing end, and nothing is delivered.
///
/// A place on a drive that does not answer keeps this waiting until the read of
/// `context` ends. Nothing is opened for a read that has ended. The caller then
/// gives its own refusal for that (`evidence_read::while_awaited`), whatever this
/// returns.
pub(super) async fn review_places(
    probes: &RootProbes,
    selection: &ReadSelection<'_>,
    context: &ReadAttemptContext,
) -> Result<Option<CatalogListing>, tools_call::SelectionRead> {
    review_places_with(probes, selection, context, look_at).await
}

/// [`review_places`] with the look itself given, so that a test can hold it.
async fn review_places_with(
    probes: &RootProbes,
    selection: &ReadSelection<'_>,
    context: &ReadAttemptContext,
    look: impl Fn(&Path, &[String], &dyn Fn() -> bool) -> Option<RootLook> + Clone + Send + 'static,
) -> Result<Option<CatalogListing>, tools_call::SelectionRead> {
    let listing = selection.listing;
    let mut places: BTreeMap<_, Vec<_>> = BTreeMap::new();
    for (group, rule) in selection.rules_in_use() {
        places
            .entry((rule.at.index_id, rule.at.source_root_id))
            .or_default()
            .push((group, rule));
    }
    let mut found = Vec::new();
    for ((index_id, source), rules) in places {
        let index = (listing.indexes.iter()).find(|index| index.id == index_id && !index.tombstone);
        // While the sources change, the folder itself is not ready to read.
        if index.is_some_and(|index| index.source_import != SourceImportState::Complete) {
            continue;
        }
        let root = (listing.sources.iter())
            .find(|root| root.id == source && root.index_id == index_id && root.enabled)
            .filter(|_| index.is_some());
        let (root, directories) = match root {
            None => (RootObservation::Removed, vec![false; rules.len()]),
            Some(root) => {
                let root = PathBuf::from(&root.canonical_path);
                let paths: Vec<_> = rules.iter().map(|(_, rule)| rule.at.path.clone()).collect();
                let (at, look) = (root.clone(), look.clone());
                let seen = probes
                    .run(&root, context, move |waits| look(&at, &paths, waits))
                    .await
                    .flatten()
                    .ok_or(tools_call::SelectionRead::Refused(
                        agent_scope::SCOPE_UNAVAILABLE,
                    ))?;
                let root = seen.witness.map_or(RootObservation::Unproven, |witness| {
                    RootObservation::Present {
                        witness,
                        boundaries: None,
                    }
                });
                (root, seen.directories)
            }
        };
        for ((group, rule), exists) in rules.into_iter().zip(directories) {
            // The read proves a repository from the publication that it uses.
            let mode = match rule.mode {
                RuleMode::Repository => RuleMode::Subtree,
                mode => mode,
            };
            let reviewed = Some(rule.reviewed_root);
            if let Some(reason) = review(mode, &rule.at.path, reviewed, &root, exists) {
                found.push((group, rule.id, reason));
            }
        }
    }
    if found.is_empty() {
        return Ok(None);
    }
    let mut listing = listing.clone();
    for (group, id, review) in found {
        let rules = listing
            .memberships
            .iter_mut()
            .filter(|member| member.project_id == group)
            .flat_map(|member| &mut member.rules);
        for rule in rules.filter(|rule| rule.id == id) {
            rule.review = Some(review);
        }
        for project in listing.projects.iter_mut().filter(|at| at.id == group) {
            project.group.review.push(RuleReview { id, review });
        }
    }
    Ok(Some(listing))
}

/// Answer one open read (M3 `ToolSelection::Open`).
pub(super) async fn response(state: &Arc<State>, call: OpenCall) -> ControlResponse {
    match tools_call::read_context(&call.tool, None) {
        Ok(context) => response_with_context(state, call, context).await,
        Err(error) => tools_call::failed(&error),
    }
}

pub(super) fn response_loopback(call: OpenCall, context: ReadAttemptContext) -> ControlResponse {
    if let Err(error) = tools_call::require_live(&context) {
        return tools_call::failed(&error);
    }
    if !loopback_help_allowed(&call) {
        return refused(agent_scope::SCOPE_UNAVAILABLE);
    }
    let response = help_response(call.arguments, Caller::Loopback);
    match tools_call::require_live(&context) {
        Ok(()) => response,
        Err(error) => tools_call::failed(&error),
    }
}

pub(super) async fn response_with_context(
    state: &Arc<State>,
    call: OpenCall,
    context: ReadAttemptContext,
) -> ControlResponse {
    if let Err(error) = tools_call::require_live(&context) {
        return tools_call::failed(&error);
    }
    let result = if super::evidence_read::is_tool(&call.tool) {
        // Find and Read end at their own time limit, setup included. An entry
        // over a transport took it already; a call from inside the service
        // takes it here.
        let context = context.clone().within_operation(&call.tool);
        super::evidence_read::bounded(&context, async {
            Ok(response_inner(state, call, context.clone()).await)
        })
        .await
        .unwrap_or_else(|error| ControlResponse::ToolResult {
            result: super::evidence_read::tool_failure(&error),
        })
    } else {
        response_inner(state, call, context.clone()).await
    };
    if let Err(error) = tools_call::require_live(&context) {
        return tools_call::failed(&error);
    }
    result
}
/// The live lease of a resolved scope for the local caller.
fn lease(
    state: &Arc<State>,
    identity: airk_core::identity::Sha256Digest,
    revision: airk_core::index_catalog::CatalogRevision,
) -> Result<airk_core::scoped_reads::SelectionScopeRef, &'static str> {
    let (leased, dropped) = match state.agents.lock() {
        Ok(mut agents) => agents.lease(state.native_caller, identity, revision),
        Err(_) => return Err(agent_scope::SCOPE_UNAVAILABLE),
    };
    revoke_agent_dropped(state, dropped);
    leased.map_err(|error| match error {
        agent_plane::LeaseRefused::Capacity => AGENT_SELECTION_CAPACITY,
        agent_plane::LeaseRefused::Stale | agent_plane::LeaseRefused::Unavailable => {
            agent_scope::SCOPE_UNAVAILABLE
        }
    })
}

/// The named base and its lease, or the code of the refusal. Whether the agent
/// may read any of the base is not known yet, so a lease that cannot be had,
/// for want of room too, says no more than a name that does not exist.
fn leased_base(
    listing: &CatalogListing,
    named: Result<agent_scope::NamedScope, &'static str>,
    lease: impl FnOnce(
        airk_core::identity::Sha256Digest,
        airk_core::index_catalog::CatalogRevision,
    ) -> Result<airk_core::scoped_reads::SelectionScopeRef, &'static str>,
) -> Result<
    (
        agent_scope::NamedScope,
        airk_core::scoped_reads::SelectionScopeRef,
    ),
    &'static str,
> {
    let unavailable = agent_scope::SCOPE_UNAVAILABLE;
    let base = named?;
    let revision = listing.revision.ok_or(unavailable)?;
    let identity =
        agent_plane::base_identity(listing.namespace, revision, &base).map_err(|_| unavailable)?;
    let selection = lease(identity, revision).map_err(|_| unavailable)?;
    Ok((base, selection))
}

/// Find and Read run on the one executor as the agent, under the agent's own
/// lease. The base holds every folder and group that the call named: a group
/// stays even when its folders are also named, so its saved exclusions apply.
/// Availability, and only then the state of each group, is the executor's to
/// decide. This entry can refuse only a name, and it does so in the
/// executor's own form.
async fn evidence(
    state: &Arc<State>,
    listing: &CatalogListing,
    named: Result<agent_scope::NamedScope, &'static str>,
    call: OpenCall,
    context: ReadAttemptContext,
) -> ControlResponse {
    use super::evidence_read;
    let refuse = |code| ControlResponse::ToolResult {
        result: evidence_read::agent_refusal(code),
    };
    let (base, selection) = match leased_base(listing, named, |identity, revision| {
        lease(state, identity, revision)
    }) {
        Ok(leased) => leased,
        Err(code) => return refuse(code),
    };
    if super::source_delivery::retain_selection(state, &context, selection).is_err() {
        return refuse(agent_scope::SCOPE_UNAVAILABLE);
    }
    let mut arguments = call.arguments;
    // A human workspace read may name no group and ask for a report: that is
    // its whole stored default, which this base already is.
    if call.workspace.is_some()
        && call.index_names.is_empty()
        && call.set_names.is_empty()
        && tools_call::human_search_client(call.client)
        && arguments
            .get("project_ids")
            .and_then(Value::as_array)
            .is_some_and(Vec::is_empty)
        && arguments.get("member_availability").and_then(Value::as_str) == Some("report")
        && !arguments.contains_key("index_ids")
    {
        arguments.remove("project_ids");
        arguments.remove("member_availability");
    }
    let held = evidence_read::Held::new(
        airk_kernel::location_resolution::BaseChoice {
            folders: base.index_ids,
            groups: base.project_ids,
        },
        None,
        selection,
    );
    ControlResponse::ToolResult {
        result: evidence_read::tool(
            state,
            held,
            airk_core::read_scope::ReadAudience::Agent,
            &call.tool,
            arguments,
            call.mode,
            call.client,
            context,
        )
        .await,
    }
}

async fn response_inner(
    state: &Arc<State>,
    call: OpenCall,
    context: ReadAttemptContext,
) -> ControlResponse {
    let caller = Caller::Owner;
    let selection = ToolSelection::Open {
        index_ids: call.index_names.clone(),
        index_set_ids: call.set_names.clone(),
        workspace: call.workspace.clone(),
    };
    if let Err(error) = selection.validate() {
        return tools_call::failed(&error);
    }
    let help = airk_frontend::tool_call::is_local_help(&call.tool);
    let named = !call.index_names.is_empty() || !call.set_names.is_empty();
    if call.tool == airk_mcp::open::LIST_SCOPES {
        return list(state, &call).await;
    }
    let listing = match listing_before_query(state, reads::is_read(&call.tool)).await {
        Ok(listing) => listing,
        Err(error) => return error.into_response(),
    };
    // U110: the local caller names its scope, or names a workspace whose
    // stored default applies; nothing else is ambient.
    let stored_default;
    let configured: [String; 1];
    let mut scope = json!({"source": "named"});
    let requested = if !help
        && !named
        && let Some(name) = call.configured_scope.as_deref()
    {
        // The connection's configured scope: an index set by that id or
        // name, else an index (an `idx_` id names an index).
        configured = [name.to_owned()];
        scope = json!({"source": "configured", "name": name});
        if name.starts_with("idx_") || agent_scope::names_index_only(&listing, name) {
            agent_scope::Requested::Named {
                indexes: &configured,
                sets: &[],
            }
        } else {
            agent_scope::Requested::Named {
                indexes: &[],
                sets: &configured,
            }
        }
    } else if !named {
        let Some(workspace) = call.workspace.as_deref() else {
            return scope_required(None);
        };
        let defaults = match load_workspace_defaults(state, listing.namespace).await {
            Ok(defaults) => defaults,
            Err(error) => return tools_call::failed(&error),
        };
        let Some(entry) = defaults.matching(workspace) else {
            return if help {
                refused(agent_scope::SCOPE_UNAVAILABLE)
            } else {
                scope_required(Some(workspace))
            };
        };
        stored_default = entry.clone();
        scope = json!({"source": "workspace_default", "workspace_folder": stored_default.folder});
        agent_scope::Requested::Defaults {
            indexes: &stored_default.index_ids,
            sets: &stored_default.index_set_ids,
        }
    } else {
        match agent_scope::requested(&call.index_names, &call.set_names) {
            Ok(requested) => requested,
            Err(code) => return refused(code),
        }
    };
    if super::evidence_read::is_tool(&call.tool) {
        let named = agent_scope::named_scope(&listing, requested);
        return evidence(state, &listing, named, call, context).await;
    }
    let selected = match agent_scope::resolve_scope(&listing, requested) {
        Ok(selected) => selected,
        Err(airk_core::service_http::open_refusal::SCOPE_NAME_UNKNOWN)
            if airk_core::tool_names::operation(&call.tool) == "trail_query" =>
        {
            return match reads::not_indexed(call.arguments) {
                Ok(result) => ControlResponse::ToolResult {
                    result: airk_mcp::unified::success(result),
                },
                Err(error) => tools_call::failed(&error),
            };
        }
        Err(_) if help => return refused(agent_scope::SCOPE_UNAVAILABLE),
        Err(code) => return refused(code),
    };
    let Some(revision) = listing.revision else {
        return refused(agent_scope::SCOPE_UNAVAILABLE);
    };
    let index_ids = &selected.index_ids;
    let index_ids_text: Vec<String> = index_ids.iter().map(ToString::to_string).collect();
    let identity =
        match agent_plane::resolved_scope_identity(listing.namespace, revision, &selected) {
            Ok(identity) => identity,
            Err(error) => return tools_call::failed(&error),
        };
    let selection_ref = match lease(state, identity, revision) {
        Ok(selection_ref) => selection_ref,
        Err(code) => return refused(code),
    };
    if help {
        return help_response(call.arguments, caller);
    }
    if reads::is_read(&call.tool) {
        let admitted = workbench_reads::Admission {
            listing: &listing,
            indexes: index_ids,
            identity,
            revision,
            caller,
            related: workbench_reads::RelatedScope::Open {
                selection: selection_ref,
                scope: &selected,
            },
        };
        return match workbench_reads::call(state, admitted, call.tool, call.arguments, context)
            .await
        {
            Ok(result) => ControlResponse::ToolResult { result },
            Err(error) => error.into_response(),
        };
    }
    let mut arguments = call.arguments;
    // Human workspace reads may request a combined projection while leaving
    // the index list to the stored-default admission.
    if call.workspace.is_some()
        && !named
        && tools_call::human_search_client(call.client)
        && arguments
            .get("project_ids")
            .and_then(Value::as_array)
            .is_some_and(Vec::is_empty)
        && arguments.get("member_availability").and_then(Value::as_str) == Some("report")
        && !arguments.contains_key("index_ids")
    {
        arguments.insert("index_ids".into(), json!(index_ids_text));
        arguments.insert("project_ids".into(), json!(selected.project_ids));
    }
    if matches!(
        airk_core::tool_names::operation(&call.tool),
        "answer" | "search"
    ) && let Err(error) =
        super::source_delivery::retain_selection(state, &context, selection_ref)
    {
        return tools_call::failed(&error);
    }
    let explicit_subset = tools_call::uses_combined_arguments(&call.tool, &arguments);
    if let [index_id] = index_ids.as_slice()
        && !explicit_subset
        && let Some(project_ids) = selected.membership_projects(*index_id)
    {
        let grant = tools_call::SelectionGrant {
            selection: airk_core::service::WindowScopeSelection {
                namespace: listing.namespace,
                expected_catalog_revision: revision,
                index_ids: index_ids.clone(),
                project_ids: project_ids.to_vec(),
            },
            scope_identity: identity,
            selection_ref,
        };
        return match tools_call::selection_read(
            state,
            &grant,
            call.tool,
            arguments,
            call.mode,
            call.client,
            context,
            caller,
        )
        .await
        {
            Ok(mut result) => {
                scope["index_ids"] = json!(index_ids_text);
                with_scope(&mut result, scope);
                ControlResponse::ToolResult { result }
            }
            Err(error) => error.into_response(),
        };
    }
    if index_ids.len() == 1 && !explicit_subset {
        arguments = match tools_call::single_index_arguments(arguments) {
            Ok(arguments) => arguments,
            Err(result) => return ControlResponse::ToolResult { result },
        };
    }
    let open_base = airk_kernel::location_resolution::BaseChoice {
        folders: selected.direct_index_ids.clone(),
        groups: selected.project_ids.clone(),
    };
    let backend = match index_ids.as_slice() {
        [index_id] if !explicit_subset => {
            tools_call::folder_backend(
                state,
                selection_ref,
                listing.namespace,
                *index_id,
                None,
                call.client,
            )
            .await
        }
        _ => {
            tools_call::open_combined_backend(
                state,
                selection_ref,
                listing.namespace,
                selected,
                call.client,
                &context,
            )
            .await
        }
    };
    let read = match backend {
        Ok(backend)
            if airk_core::tool_names::operation(&call.tool) == tools_call::REVIEW_OPERATION =>
        {
            let maps = super::evidence_read::Reads {
                state: Arc::clone(state),
                held: super::evidence_read::Held::new(open_base, None, selection_ref),
                audience: airk_core::read_scope::ReadAudience::Agent,
                client: call.client,
            };
            tools_call::review_through(backend, maps, arguments, context).await
        }
        Ok(backend) => {
            tools_call::read_through(backend, call.tool, arguments, call.mode, context).await
        }
        Err(refusal) => Err(refusal),
    };
    match read {
        Ok(mut result) => {
            // U110: every open read reports how its scope was chosen.
            scope["index_ids"] = json!(index_ids_text);
            with_scope(&mut result, scope);
            ControlResponse::ToolResult { result }
        }
        Err(error) => error.into_response(),
    }
}

/// `list_scopes`: its only argument is `cursor` and it takes no scope.
async fn list(state: &State, call: &OpenCall) -> ControlResponse {
    if !call.index_names.is_empty() || !call.set_names.is_empty() {
        return ControlResponse::ToolResult {
            result: airk_mcp::unified::failure(
                "INVALID_SCHEMA",
                "list_scopes takes no index or index set selection.",
            ),
        };
    }
    let cursor = match (call.arguments.len(), call.arguments.get("cursor")) {
        (0, None) => None,
        (1, Some(Value::String(cursor))) if !cursor.is_empty() && cursor.len() <= 64 => {
            Some(cursor.clone())
        }
        _ => {
            return ControlResponse::ToolResult {
                result: airk_mcp::unified::failure(
                    "INVALID_SCHEMA",
                    "list_scopes accepts only cursor (a next_cursor string).",
                ),
            };
        }
    };
    let listing = match listing_before_query(state, true).await {
        Ok(listing) => listing,
        Err(error) => return error.into_response(),
    };
    let mut body = match agent_scope::list_page(&listing, cursor.as_deref(), MAX_PAGE_BYTES) {
        Ok(body) => body,
        Err(code) => return refused(code),
    };
    // U110: the first page also lists the stored workspace defaults and,
    // for a named workspace, the one that applies to it.
    if cursor.is_none() {
        let defaults = match load_workspace_defaults(state, listing.namespace).await {
            Ok(defaults) => defaults,
            Err(error) => return tools_call::failed(&error),
        };
        if let Some(object) = body.as_object_mut() {
            if let Some(workspace) = call.workspace.as_deref() {
                object.insert(
                    "workspace_default".into(),
                    json!(defaults.matching(workspace)),
                );
            }
            object.insert("workspace_defaults".into(), json!(defaults.entries));
        }
    }
    ControlResponse::ToolResult {
        result: airk_mcp::unified::success(body),
    }
}

/// U110: add `read_scope` to a read result's structured copy and, when its text
/// copy is a JSON object (the full document, or a terse rendering of it), to
/// the text copy too, so every copy of the one result names its scope (not
/// on a receipt-bound multi-index body). A
/// distinct key: some results already carry their own top-level `scope`.
fn with_scope(result: &mut Value, scope: Value) {
    if result.get("isError").and_then(Value::as_bool) == Some(true) {
        return;
    }
    let text = result
        .pointer("/content/0/text")
        .and_then(Value::as_str)
        .and_then(|text| serde_json::from_str::<Value>(text).ok());
    // A delivered multi-index body is bound byte for byte by its delivery
    // receipt (no transport may add a field); it names its open scope in
    // `selection.scope_identity` instead.
    let receipt_bound =
        |body: Option<&Value>| body.is_some_and(|body| body.get("delivery_observation").is_some());
    if receipt_bound(result.get("structuredContent")) || receipt_bound(text.as_ref()) {
        return;
    }
    if let Some(structured) = result
        .get_mut("structuredContent")
        .and_then(Value::as_object_mut)
    {
        structured.insert("read_scope".into(), scope.clone());
    }
    // The text copy is annotated whether or not a structured copy exists
    // (native worker replies may carry only a JSON text body).
    if let Some(Value::Object(mut text)) = text {
        text.insert("read_scope".into(), scope);
        result["content"][0]["text"] = Value::String(Value::Object(text).to_string());
    }
}

fn help_response(arguments: Map<String, Value>, caller: Caller) -> ControlResponse {
    let mut catalog = if matches!(caller, Caller::Loopback) {
        airk_mcp::open::agent_catalog()
    } else {
        Vec::new()
    };
    catalog.extend(airk_mcp::open::local_catalog());
    let answer = airk_mcp::help::call_with_catalog(Value::Object(arguments), catalog);
    match serde_json::to_value(answer) {
        Ok(mut result) => {
            complete_help_envelope(&mut result);
            ControlResponse::ToolResult { result }
        }
        Err(error) => tools_call::failed(&error.into()),
    }
}

/// U110: an open Help answer carries the same structured copy as every other
/// public envelope: when only a JSON text body is present (help refusals),
/// it is also exposed as `structuredContent`.
fn complete_help_envelope(result: &mut Value) {
    if result.get("structuredContent").is_some() {
        return;
    }
    let body = result
        .pointer("/content/0/text")
        .and_then(Value::as_str)
        .and_then(|text| serde_json::from_str::<Value>(text).ok())
        .filter(Value::is_object);
    if let (Some(body), Some(envelope)) = (body, result.as_object_mut()) {
        envelope.insert("structuredContent".into(), body);
    }
}

/// U110: the refusal of a read that named no scope it could use.
fn scope_required(workspace: Option<&str>) -> ControlResponse {
    // Neither the agent nor its model chooses a scope: the user configures
    // one (user decision, 27 November 2026).
    let message = match workspace {
        Some(workspace) => format!(
            "This agent connection has no configured scope, and no default scope is stored for {workspace:?} or a folder containing it. Ask the user to run airk mcp connect <client> --in <folder or group>, or to save a workspace default with airk group default --workspace <path> --in <folder or group>. From the CLI, pass --in."
        ),
        None => "This agent connection has no configured scope. Ask the user to run airk mcp connect <client> --in <folder or group>, or to save a workspace default with airk group default --workspace <path> --in <folder or group>. From the CLI, pass --in.".to_owned(),
    };
    ControlResponse::ToolResult {
        result: airk_mcp::unified::failure(
            airk_core::service_http::open_refusal::SCOPE_REQUIRED,
            &message,
        ),
    }
}

/// The service's private HTTP directory, which holds the defaults file.
fn workspace_root(state: &State) -> anyhow::Result<std::path::PathBuf> {
    let root = state.control_root.join("http-1");
    airk_ipc::endpoint::prepare_root(&root)?;
    Ok(root)
}

/// Serializes read-modify-write of the defaults file within the service.
static WORKSPACE_DEFAULTS: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

fn read_workspace_defaults(
    root: &Path,
    namespace: Incarnation,
) -> anyhow::Result<WorkspaceDefaults> {
    let Some(bytes) = airk_ipc::private_record::read_private(
        root,
        agent_workspace::FILE,
        agent_workspace::MAX_FILE_BYTES,
    )?
    else {
        return Ok(WorkspaceDefaults::empty(namespace));
    };
    let stored: WorkspaceDefaults = serde_json::from_slice(&bytes)
        .map_err(|_| anyhow::anyhow!("invalid workspace defaults file"))?;
    stored.validate()?;
    // Defaults of another catalog namespace (a recreated catalog) never apply.
    Ok(if stored.namespace == namespace {
        stored
    } else {
        WorkspaceDefaults::empty(namespace)
    })
}

/// The stored workspace defaults of `namespace`.
pub(super) async fn load_workspace_defaults(
    state: &State,
    namespace: Incarnation,
) -> anyhow::Result<WorkspaceDefaults> {
    let root = workspace_root(state)?;
    let _serial = WORKSPACE_DEFAULTS.lock().await;
    tokio::task::spawn_blocking(move || read_workspace_defaults(&root, namespace)).await?
}

/// `WorkspaceScopeDefault`: check the ids against the current catalog, then
/// set or clear the default of each folder and answer every stored default.
pub(super) async fn set_workspace_default(
    state: &Arc<State>,
    request: agent_workspace::WorkspaceScopeDefaultRequest,
) -> ControlResponse {
    let agent_workspace::WorkspaceScopeDefaultRequest {
        folders,
        index_ids,
        index_set_ids,
    } = request;
    let listing = match listing(state, false).await {
        Ok(listing) => listing,
        Err(code) => return refused(code),
    };
    if (!index_ids.is_empty() || !index_set_ids.is_empty())
        && let Err(code) = agent_scope::validate_defaults(&listing, &index_ids, &index_set_ids)
    {
        return refused(code);
    }
    let root = match workspace_root(state) {
        Ok(root) => root,
        Err(error) => return tools_call::failed(&error),
    };
    let _serial = WORKSPACE_DEFAULTS.lock().await;
    let namespace = listing.namespace;
    let written = tokio::task::spawn_blocking(move || -> anyhow::Result<WorkspaceDefaults> {
        let mut defaults = read_workspace_defaults(&root, namespace)?;
        let now = u64::try_from(SystemTime::now().duration_since(UNIX_EPOCH)?.as_millis())?;
        defaults.apply(&folders, &index_ids, &index_set_ids, now)?;
        airk_ipc::private_record::write_private(
            &root,
            agent_workspace::FILE,
            &serde_json::to_vec(&defaults)?,
            agent_workspace::MAX_FILE_BYTES,
            true,
        )?;
        Ok(defaults)
    })
    .await;
    match written {
        Ok(Ok(defaults)) => workspace_defaults_document(defaults),
        Ok(Err(error)) => tools_call::failed(&error),
        Err(error) => tools_call::failed(&error.into()),
    }
}

/// `WorkspaceScopeDefaults`: every stored default of the current catalog.
pub(super) async fn workspace_defaults_response(state: &Arc<State>) -> ControlResponse {
    let listing = match listing(state, false).await {
        Ok(listing) => listing,
        Err(code) => return refused(code),
    };
    match load_workspace_defaults(state, listing.namespace).await {
        Ok(defaults) => workspace_defaults_document(defaults),
        Err(error) => tools_call::failed(&error),
    }
}

fn workspace_defaults_document(defaults: WorkspaceDefaults) -> ControlResponse {
    ControlResponse::WorkspaceScopeDefaults(agent_workspace::WorkspaceScopeDefaultsResult {
        entries: defaults.entries,
    })
}

#[cfg(test)]
mod retained_source_tests {
    use super::*;
    use airk_core::{
        index_catalog::{IndexId, SourceRootId},
        service::ProjectRegistration,
    };

    #[test]
    fn trim_loopback_admits_only_unscoped_release_help() {
        let mut call = OpenCall {
            index_names: Vec::new(),
            set_names: Vec::new(),
            workspace: None,
            configured_scope: Some("Payouts".into()),
            tool: "airk_help".into(),
            arguments: Map::new(),
            mode: ToolResponseMode::Terse,
            client: airk_core::usage::ClientFamily::Unknown,
        };
        assert!(loopback_help_allowed(&call));
        call.index_names.push("Work".into());
        assert!(!loopback_help_allowed(&call));
        call.index_names.clear();
        call.set_names.push("Payouts".into());
        assert!(!loopback_help_allowed(&call));
        call.set_names.clear();
        call.workspace = Some("/fixture/work".into());
        assert!(!loopback_help_allowed(&call));

        for tool in [
            "list_scopes",
            "airk_read_work",
            "airk_trail_query",
            "airk_search",
        ] {
            call.tool = tool.into();
            assert!(!loopback_help_allowed(&call));
            call.workspace = None;
            assert!(!loopback_help_allowed(&call));
        }
    }

    #[test]
    fn clean_break_rejects_predecessor_defaults_and_usage_policy() -> anyhow::Result<()> {
        use anyhow::Context;

        let original = airk_host::test_support::tempdir()?;
        let successor = airk_host::test_support::tempdir()?;
        let first = super::super::first_start::ensure_catalog(
            airk_store::service::ServiceLease::acquire(original.path())?,
        )?;
        let next = super::super::first_start::ensure_catalog(
            airk_store::service::ServiceLease::acquire(successor.path())?,
        )?;
        let workspace = "/fixture/workspace";
        let index = IndexId::from_identity(Incarnation::from_bytes([42; 16]));
        let old_collection = first.root().join("collections-1.2/project");
        let new_collection = next.root().join("collections-1.2/project");
        let backing = ProjectRegistration::new(
            workspace.into(),
            "/fixture/old-data".into(),
            "project".into(),
        )?;
        let connection = rusqlite::Connection::open(first.root().join("service-1.4.sqlite3"))?;
        connection.execute(
            "INSERT INTO index_definitions VALUES(?1,?2,NULL,?3,?4,'collections-1.4',?5,'Old index',1,1,0,NULL,0,'complete')",
            rusqlite::params![
                index.to_string(),
                backing.binding.to_string(),
                backing.root,
                backing.data_root,
                backing.collection,
            ],
        )?;
        drop(connection);
        let old = read_listing(first.root(), true, false).map_err(anyhow::Error::msg)?;
        let new = read_listing(next.root(), true, false).map_err(anyhow::Error::msg)?;
        assert_ne!(old.namespace, new.namespace);
        assert!(new.indexes.is_empty());
        assert!(new.projects.is_empty());
        assert!(new.sources.is_empty());

        let defaults_root = first.root().join("http-1");
        airk_ipc::endpoint::prepare_root(&defaults_root)?;
        let mut defaults = WorkspaceDefaults::empty(old.namespace);
        defaults.apply(&[workspace.to_owned()], &[index], &[], 100)?;
        let raw = serde_json::to_vec(&defaults)?;
        airk_ipc::private_record::write_private(
            &defaults_root,
            agent_workspace::FILE,
            &raw,
            agent_workspace::MAX_FILE_BYTES,
            false,
        )?;
        let stored = read_workspace_defaults(&defaults_root, old.namespace)?;
        let entry = stored
            .matching(workspace)
            .expect("predecessor workspace default");
        assert_eq!(
            agent_scope::resolve(
                &old,
                agent_scope::Requested::Defaults {
                    indexes: &entry.index_ids,
                    sets: &entry.index_set_ids,
                },
            )
            .map_err(anyhow::Error::msg)?,
            [index],
        );
        // The same intact file, even if present, cannot bind the second catalog.
        assert_eq!(
            read_workspace_defaults(&defaults_root, new.namespace)?,
            WorkspaceDefaults::empty(new.namespace),
        );
        assert!(agent_scope::index_by_name(&new, &index.to_string()).is_err());
        assert_eq!(
            std::fs::read(defaults_root.join(agent_workspace::FILE))?,
            raw
        );

        use airk_core::{Snapshot, SnapshotStore, usage::*};
        use airk_store::usage::{self, UsageStore};

        let mut original_snapshot = Snapshot::empty(workspace.into());
        original_snapshot.collection = "project".into();
        airk_store::FileStore::new(&old_collection).save(&original_snapshot)?;
        let scope = UsageScope {
            collection: "project".into(),
            root_binding: [7; 32],
        };
        let old_policy = UsagePolicy {
            aggregate_retention_days: 7,
            ..Default::default()
        };
        let usage_store = UsageStore::open(&old_collection, &scope, &old_policy)?
            .context("predecessor usage recorder")?;
        usage::configure(&old_collection, &old_policy)?;
        usage_store.record(&UsageObservation {
            schema_version: USAGE_SCHEMA_VERSION,
            event_id: [34; 16],
            scope: scope.clone(),
            unix_ms: usage::unix_ms(),
            generation: Some(1),
            operation: UsageOperation::Search,
            client: ClientFamily::Codex,
            content_kind: ContentKind::Markdown,
            outcome: UsageOutcome::Success,
            elapsed_us: 10,
            cache: CacheObservation::Unknown,
            returned_items: 1,
            truncated: false,
            response_representation: ResponseRepresentation::LogicalResultJson,
            response_utf8_bytes: Some(400),
            baseline_unavailable: None,
            baseline: Some(ContextBaseline {
                kind: BaselineKind::FullReturnedSources,
                generation: 1,
                representation: ResponseRepresentation::LogicalResultJson,
                utf8_bytes: 80,
                unique_sources: 1,
            }),
            index_work: None,
            resources: None,
        })?;
        assert_eq!(usage::policy(&old_collection)?.aggregate_retention_days, 7);
        let old_usage = UsageStore::read(&old_collection, &scope, 0, u64::MAX / 2)?;
        assert_eq!(
            old_usage.lifetime.context("predecessor aggregate")?.calls,
            1
        );
        assert_eq!(usage::policy(&new_collection)?.aggregate_retention_days, 30);
        let new_usage = UsageStore::read(&new_collection, &scope, 0, u64::MAX / 2)?;
        assert!(new_usage.buckets.is_empty());
        assert!(new_usage.lifetime.is_none());
        Ok(())
    }

    #[test]
    fn historical_retained_sources_refuse_the_real_open_catalog_listing() -> anyhow::Result<()> {
        for variant in ["ordinary", "source", "root"] {
            let owner = airk_host::test_support::tempdir()?;
            let lease = airk_store::service::ServiceLease::acquire(owner.path())?;
            let lease = super::super::first_start::ensure_catalog(lease)?;
            let control = lease.root();
            let connection = rusqlite::Connection::open(control.join("service-1.4.sqlite3"))?;
            let index = IndexId::from_identity(Incarnation::from_bytes([91; 16]));
            let source = SourceRootId::from_identity(Incarnation::from_bytes([92; 16]));
            let archive = "/fixture/.airk/agent-edits/v1/private-transaction";
            let root = if variant == "root" {
                archive
            } else {
                "/fixture/source"
            };
            let source_path = if variant == "source" {
                archive
            } else {
                "/fixture/source"
            };
            let backing = ProjectRegistration::new(
                root.into(),
                "/fixture/.airk/data".into(),
                "archive-read".into(),
            )?;
            connection.execute("INSERT INTO index_definitions VALUES(?1,?2,NULL,?3,?4,'collections-1.4',?5,'Fixture',1,1,0,NULL,0,'complete')",
                rusqlite::params![index.to_string(), backing.binding.to_string(), backing.root, backing.data_root, backing.collection])?;
            connection.execute(
                "INSERT INTO index_sources VALUES(?1,?2,?3,1,1)",
                rusqlite::params![source.to_string(), index.to_string(), source_path],
            )?;
            if variant == "ordinary" {
                let ordinary = read_listing(control, true, false).map_err(anyhow::Error::msg)?;
                assert_eq!(ordinary.sources.len(), 1);
                assert_eq!(ordinary.sources[0].canonical_path, "/fixture/source");
            } else {
                assert!(
                    matches!(
                        read_listing(control, variant == "source", false),
                        Err(agent_scope::SCOPE_UNAVAILABLE)
                    ),
                    "historical {variant} must refuse"
                );
            }
            assert_eq!(
                connection.query_row(
                    "SELECT backing_root FROM index_definitions WHERE id=?1",
                    [index.to_string()],
                    |row| row.get::<_, String>(0)
                )?,
                root
            );
            assert_eq!(
                connection.query_row(
                    "SELECT canonical_path FROM index_sources WHERE id=?1",
                    [source.to_string()],
                    |row| row.get::<_, String>(0)
                )?,
                source_path
            );
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests;
