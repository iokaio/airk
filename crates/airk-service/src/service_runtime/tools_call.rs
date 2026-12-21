// SPDX-License-Identifier: Apache-2.0
//! The M3 `ToolsCall` handler (split step 3a.2b; `docs/split/contracts.md`
//! §2.2): it resolves the selection as `--service-project` with
//! `--service-runtime-dir` did, then runs the shared CLI call path
//! (`airk_frontend::tool_call`). It lives with the service dispatch because it
//! uses the same project clients and front-end resolution the dispatch
//! already uses.
use airk_core::{
    identity::Incarnation,
    read_scope::ReadAudience,
    service::{
        ControlResponse, ManagementRetry, REGISTRY_BUSY_RETRY_MS, ToolResponseMode, ToolSelection,
        WindowLease,
    },
};
use airk_frontend::tool_call::{
    call_with_context, is_local_help, local_help, project_backend, require_envelope,
};
use airk_kernel::location_resolution::BaseChoice;
use airk_mcp::{read_attempt::ReadAttemptContext, remote::RemoteTools, response::ResponseMode};
use anyhow::{Result, ensure};
use serde_json::{Map, Value};
use std::{path::Path, sync::Arc};

mod impact;
pub(super) use impact::OPERATION as REVIEW_OPERATION;

/// Decode a supplied original parent before any scope/backend work. None is
/// the current standalone default, minted once here rather than after selection.
/// Both are held to the tool's ceiling: Answer's 605 s, 125 s for the others.
/// Find and Read end at their operation's own limit, which is the deadline of
/// the whole call: its admission, its read and the outer writer.
pub(super) fn read_context(
    tool: &str,
    attempt: Option<airk_core::read_attempt::ReadAttemptBudget>,
) -> Result<ReadAttemptContext> {
    let context = match attempt {
        Some(attempt) => airk_host::read_attempt::decode_for_tool(attempt, tool)?,
        None => ReadAttemptContext::for_standalone_tools_call(tool, Default::default()),
    }
    .within_operation(tool);
    require_live(&context)?;
    Ok(context)
}
pub(super) fn require_live(context: &ReadAttemptContext) -> Result<()> {
    ensure!(
        !context.cancellation().is_cancelled() && std::time::Instant::now() < context.deadline(),
        "Original canonical read deadline or cancellation before dispatch/delivery"
    );
    Ok(())
}
/// The longest M2/M3 failure message, as the CLI's error line bounded it.
const MAX_MESSAGE_CHARS: usize = 4096;

fn response_mode(mode: ToolResponseMode) -> ResponseMode {
    match mode {
        ToolResponseMode::Terse => ResponseMode::Terse,
        ToolResponseMode::Full => ResponseMode::Full,
    }
}

/// The failure message: the full error chain, bounded as the CLI's error line
/// bounded it.
pub(super) fn failure_message(error: &anyhow::Error) -> String {
    format!("{error:#}")
        .chars()
        .take(MAX_MESSAGE_CHARS)
        .collect()
}

pub(super) fn failed(error: &anyhow::Error) -> ControlResponse {
    ControlResponse::ToolCallFailed {
        message: failure_message(error),
    }
}

/// A one-shot CLI process released its connections by exiting; the service
/// releases them explicitly. A cleanup failure never replaces a result.
pub(super) async fn released<T>(backend: &dyn RemoteTools, result: Result<T>) -> Result<T> {
    backend.close();
    let cleanup = backend.shutdown().await;
    match (result, cleanup) {
        (Err(error), Err(cleanup)) => {
            Err(error.context(format!("tool session cleanup also failed: {cleanup:#}")))
        }
        (result, _) => result,
    }
}

/// Answer M3 for the service whose control root is `control`.
pub(super) async fn response(
    control: &Path,
    tool: String,
    arguments: Map<String, Value>,
    selection: ToolSelection,
    mode: ToolResponseMode,
    client: airk_core::usage::ClientFamily,
    context: ReadAttemptContext,
) -> ControlResponse {
    if let Err(error) = require_live(&context) {
        return failed(&error);
    }
    // The A2 grant belongs to an admin session; the pipe has none.
    if selection == ToolSelection::Admin {
        return ControlResponse::Failure {
            code: "admin_scope_not_granted".into(),
        };
    }
    // Open reads are dispatched to `open_reads::response`, which needs the
    // service's agent plane; a call that reaches here bypassed the dispatch.
    if matches!(selection, ToolSelection::Open { .. }) {
        return ControlResponse::Failure {
            code: super::scope_grant::SCOPE_UNAVAILABLE.into(),
        };
    }
    if let ToolSelection::Project { binding } = &selection
        && is_local_help(&tool)
        && airk_frontend::service_frontend::saved(
            control,
            Some(*binding),
            Path::new(""),
            Path::new(""),
            "",
        )
        .is_err()
    {
        return ControlResponse::Failure {
            code: super::scope_grant::SCOPE_UNAVAILABLE.into(),
        };
    }
    match run(control, tool, arguments, selection, mode, client, context).await {
        Ok(result) => ControlResponse::ToolResult { result },
        Err(error) => failed(&error),
    }
}

/// M3 under a window's W4 grant (selection authority §3.2; U99 Q3, Q5):
/// sweep and resolve the grant, run the full catalog check with the windows
/// lock released, then read through the in-process selection connection and
/// the canonical handlers. The original request bounds the idle hold. Refusals are
/// the existing codes: `window_unknown`, `window_lease_invalid`,
/// `window_scope_not_granted`, `scoped_read_unavailable`.
pub(super) async fn window_response(
    state: &Arc<super::State>,
    window: (Incarnation, WindowLease),
    tool: String,
    arguments: Map<String, Value>,
    mode: ToolResponseMode,
    client: airk_core::usage::ClientFamily,
    context: ReadAttemptContext,
) -> (ControlResponse, Option<Arc<super::window_plane::ReadGrant>>) {
    let (window_id, lease) = window;
    if let Err(error) = require_live(&context) {
        return (failed(&error), None);
    }
    // The deadline that ends the hold ends the admission below too.
    #[cfg(all(windows, debug_assertions, feature = "test-i4-fixture"))]
    let _ = super::evidence_read::delivery_gate::hold(
        super::evidence_read::delivery_gate::Step::Window,
        &context,
    )
    .await;
    let control = state.control_root.clone();
    let (resolved, dropped) = super::window_plane::read_unlocked(
        &state.windows,
        &window_id,
        &lease,
        context.cancellation(),
        || {
            context
                .deadline()
                .saturating_duration_since(std::time::Instant::now())
        },
        |selection| super::blocking_scope_check(control, selection, Some(&context)),
    )
    .await;
    super::revoke_dropped(state, dropped);
    let read = match resolved {
        Ok(read) => read,
        Err(code) if code == "registry_busy" => return (ControlResponse::registry_busy(), None),
        Err(code) => return (ControlResponse::Failure { code }, None),
    };
    let response = async {
        use crate::workbench_records::reads::Caller;
        let grant = SelectionGrant {
            selection: read.grant.selection.clone(),
            scope_identity: read.grant.scope_identity,
            selection_ref: read.grant.selection_ref,
        };
        let caller = if read.one_shot {
            Caller::Owner
        } else {
            Caller::OwnerWindow(grant.selection_ref.grant_nonce)
        };
        let result = match selection_read(
            state,
            &grant,
            tool,
            arguments,
            mode,
            client,
            context.clone(),
            caller,
        )
        .await
        {
            Ok(result) => result,
            Err(error) => return error.into_response(),
        };
        if let Err(error) = require_live(&context) {
            return failed(&error);
        }
        if let Err(code) = read.confirm_delivery() {
            return ControlResponse::Failure { code };
        }
        if super::source_delivery::retain_selection(state, &context, grant.selection_ref).is_err() {
            return ControlResponse::Failure {
                code: super::scope_grant::SCOPE_UNAVAILABLE.into(),
            };
        }
        ControlResponse::ToolResult { result }
    }
    .await;
    (response, Some(read))
}

/// An in-memory selection grant (a window's W4 or an admin session's A2) as
/// its owning plane resolved and rechecked it. The nonce inside
/// `selection_ref` reaches only the in-process admission and gate calls.
pub(super) struct SelectionGrant {
    pub(super) selection: airk_core::service::WindowScopeSelection,
    pub(super) scope_identity: airk_core::identity::Sha256Digest,
    pub(super) selection_ref: airk_core::scoped_reads::SelectionScopeRef,
}

impl SelectionGrant {
    /// This grant as the authority of an evidence read: its groups' rules
    /// within the folders it names, or those folders whole.
    fn held(&self) -> super::evidence_read::Held {
        let selection = &self.selection;
        let (base, within) = if selection.project_ids.is_empty() {
            let folders = selection.index_ids.clone();
            let groups = Vec::new();
            (BaseChoice { folders, groups }, None)
        } else {
            let folders = Vec::new();
            let groups = selection.project_ids.clone();
            (
                BaseChoice { folders, groups },
                Some(selection.index_ids.clone()),
            )
        };
        super::evidence_read::Held::new(base, within, self.selection_ref)
    }

    /// Who reads: a window and Admin are the owner's, an open lease is an
    /// agent's.
    fn audience(&self) -> airk_core::read_scope::ReadAudience {
        use airk_core::{read_scope::ReadAudience, scoped_reads::SelectionOwnerKind};
        match self.selection_ref.owner {
            SelectionOwnerKind::Agent => ReadAudience::Agent,
            _ => ReadAudience::Owner,
        }
    }
}

/// A selection or open backend that could not be set up before any query
/// was submitted (change-log entry 67). A typed pre-query transient keeps
/// its own retryable code; every other failure is the scope refusal, and no
/// error text is returned.
pub(super) fn setup_refusal(error: anyhow::Error) -> SelectionRead {
    let code = super::connection_failure_code(&error, super::scope_grant::SCOPE_UNAVAILABLE);
    if code == "registry_busy" {
        let retry_after_ms = error
            .downcast_ref::<RegistrySetupBusy>()
            .map_or(REGISTRY_BUSY_RETRY_MS, |busy| busy.0);
        return SelectionRead::Retry(ManagementRetry {
            code: code.into(),
            retry_after_ms,
        });
    }
    SelectionRead::Refused(code)
}

/// The CatalogDetail request was busy before the query could be submitted.
#[derive(Debug)]
pub(super) struct RegistrySetupBusy(pub(super) std::num::NonZeroU64);

impl std::fmt::Display for RegistrySetupBusy {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str("registry busy during read setup")
    }
}
impl std::error::Error for RegistrySetupBusy {}

pub(super) enum SelectionRead {
    Refused(&'static str),
    Retry(ManagementRetry),
    Failed(anyhow::Error),
}
impl SelectionRead {
    pub(super) fn into_response(self) -> ControlResponse {
        match self {
            Self::Refused(code) => ControlResponse::Failure { code: code.into() },
            Self::Retry(retry) => ControlResponse::Retry(retry),
            Self::Failed(error) => failed(&error),
        }
    }
}

/// One read under a selection grant, through the canonical handlers. One
/// index reads through one in-process selection connection whose every
/// connect re-runs admission (exact revision, live nonce, authority build).
/// Several indexes read through the combined facade (§3.6), whose members
/// are such connections and whose final receipt is issued in process.
#[allow(clippy::too_many_arguments)]
pub(super) async fn selection_read(
    state: &Arc<super::State>,
    grant: &SelectionGrant,
    tool: String,
    arguments: Map<String, Value>,
    mode: ToolResponseMode,
    client: airk_core::usage::ClientFamily,
    mut context: ReadAttemptContext,
    caller: crate::workbench_records::reads::Caller,
) -> std::result::Result<Value, SelectionRead> {
    require_live(&context).map_err(SelectionRead::Failed)?;
    if is_local_help(&tool) {
        return local_help(arguments).map_err(SelectionRead::Failed);
    }
    if crate::workbench_records::reads::is_read(&tool) {
        let listing = super::open_reads::listing_before_query(state, true).await?;
        let admitted = super::workbench_reads::Admission {
            listing: &listing,
            indexes: &grant.selection.index_ids,
            identity: grant.scope_identity,
            revision: grant.selection.expected_catalog_revision,
            caller,
            related: super::workbench_reads::RelatedScope::Private { grant },
        };
        return super::workbench_reads::call(state, admitted, tool, arguments, context).await;
    }
    if airk_core::tool_names::operation(&tool) == "search" {
        super::source_delivery::retain_selection(state, &context, grant.selection_ref)
            .map_err(SelectionRead::Failed)?;
    }
    // The evidence tools run on the one executor, inside the grant and under
    // its custody.
    if super::evidence_read::is_tool(&tool) {
        super::source_delivery::retain_selection(state, &context, grant.selection_ref)
            .map_err(SelectionRead::Failed)?;
        return Ok(super::evidence_read::tool(
            state,
            grant.held(),
            grant.audience(),
            &tool,
            arguments,
            mode,
            client,
            context,
        )
        .await);
    }
    let (backend, arguments) = match grant.selection.index_ids.as_slice() {
        [index_id] if !uses_combined_arguments(&tool, &arguments) => {
            if matches!(
                airk_core::tool_names::operation(&tool),
                "status" | "diagnostics"
            ) && let Err(error) = whole_corpus(state, grant, *index_id, &context).await
            {
                if error.is::<airk_catalog_control::catalog_authority::PartialCorpusScope>() {
                    let scope = airk_mcp::remote::ScopedScope::Selection {
                        window_scope_selection: grant.selection.clone(),
                        scope_identity: grant.scope_identity,
                    };
                    return Ok(airk_mcp::remote::scoped_scope_setup_failure(
                        &scope,
                        super::scope_grant::SCOPE_UNAVAILABLE,
                        false,
                        None,
                    ));
                }
                return Err(setup_refusal(error));
            }
            let standalone_lexical = context.can_bind_standalone_lexical_repair()
                && airk_core::tool_names::operation(&tool) == "search"
                && arguments.get("mode").and_then(Value::as_str) == Some("lexical")
                && !["revision", "publication", "limit_per_index"]
                    .iter()
                    .any(|key| arguments.contains_key(*key));
            let arguments = match single_index_arguments(arguments) {
                Ok(arguments) => arguments,
                Err(refusal) => return Ok(refusal),
            };
            if standalone_lexical
                && context.can_bind_standalone_lexical_repair()
                && let Ok(id) = airk_kernel::service_broker::new_instance_id()
            {
                context = context
                    .bind_standalone_lexical_repair(id, grant.selection_ref, *index_id)
                    .map_err(SelectionRead::Failed)?;
            }
            (
                single_selection_backend(state, grant, *index_id, client).await?,
                arguments,
            )
        }
        _ => (
            combined_selection_backend(state, grant, client, &context).await?,
            arguments,
        ),
    };
    if airk_core::tool_names::operation(&tool) == REVIEW_OPERATION {
        let maps = super::evidence_read::Reads {
            state: Arc::clone(state),
            held: grant.held(),
            audience: grant.audience(),
            client,
        };
        return review_through(backend, maps, arguments, context).await;
    }
    read_through(backend, tool, arguments, mode, context).await
}

/// That the grant covers the whole folder, which its totals need.
async fn whole_corpus(
    state: &super::State,
    grant: &SelectionGrant,
    index_id: airk_core::index_catalog::IndexId,
    context: &ReadAttemptContext,
) -> Result<()> {
    use airk_catalog_control::catalog_authority::{self, SelectionConnectRequest};
    use airk_store::service::registry::{SavedScopeExpired, ServiceRegistry, catalog::look};

    let request = Arc::new(SelectionConnectRequest {
        selection_ref: grant.selection_ref,
        window_selection: grant.selection.clone(),
        index_id,
    });
    let covered = look::looking(&state.eyes, context.deadline(), |look| {
        let (control, request) = (state.control_root.clone(), Arc::clone(&request));
        async move {
            tokio::task::spawn_blocking(move || {
                let mut registry = ServiceRegistry::open_saved(&control)?.under(look);
                request.require_look(&registry)?;
                let authority =
                    catalog_authority::build_selection_read_authority(&mut registry, &request)?;
                catalog_authority::require_whole_corpus(
                    &mut registry,
                    request.window_selection.namespace,
                    &authority,
                )
            })
            .await?
        }
    });
    super::evidence_read::while_awaited(context, covered)
        .await
        .ok_or(SavedScopeExpired)?
}

/// A backend's setup, for as long as its read goes on.
async fn setup<T>(
    context: &ReadAttemptContext,
    resolve: impl std::future::Future<Output = Result<T>>,
) -> std::result::Result<T, SelectionRead> {
    super::evidence_read::while_awaited(context, resolve)
        .await
        .unwrap_or_else(|| Err(airk_store::service::registry::SavedScopeExpired.into()))
        .map_err(setup_refusal)
}

pub(super) fn human_search_client(client: airk_core::usage::ClientFamily) -> bool {
    use airk_core::usage::ClientFamily;
    matches!(
        client,
        ClientFamily::Cli | ClientFamily::Workbench | ClientFamily::Vscode | ClientFamily::Explorer
    )
}

/// Explicit subset controls keep the original selection authority but need
/// the canonical combined owner even when it currently resolves one index.
/// Presence (including malformed/empty values) routes to its native validator.
pub(super) fn uses_combined_arguments(tool: &str, arguments: &Map<String, Value>) -> bool {
    ["project_ids", "index_ids", "member_availability"]
        .iter()
        .any(|key| arguments.contains_key(*key))
        || (airk_core::tool_names::operation(tool) == "query_scope"
            && arguments.get("include_watch").is_some_and(|flag| {
                flag.as_bool() != Some(false)
                    || arguments.get("view").and_then(Value::as_str) != Some("indexes")
            }))
        || (airk_core::tool_names::operation(tool) == "search"
            && (arguments.contains_key("exact_path")
                || arguments.contains_key("source_root_id")
                || retired_search_arguments(arguments)))
}

fn retired_search_arguments(arguments: &Map<String, Value>) -> bool {
    arguments.contains_key("semantic")
        || matches!(
            arguments.get("mode").and_then(Value::as_str),
            Some("vector" | "hybrid")
        )
}

/// U107: a one-index selection or open read applies `limit_per_index` as
/// its member's `limit` (the combined rule with one member: the per-index
/// count under the overall cap); its native tool never sees the control. A
/// refusal is the tool error a combined read gives.
pub(super) fn single_index_arguments(
    mut arguments: Map<String, Value>,
) -> std::result::Result<Map<String, Value>, Value> {
    use airk_core::combined_reads::{LIMIT_PER_INDEX_TOO_LARGE, per_index_cap};
    let Some(value) = arguments.remove("limit_per_index") else {
        return Ok(arguments);
    };
    let invalid = || {
        airk_mcp::unified::failure(
            "invalid_native_arguments",
            "limit_per_index must be an integer 1..100 and limit an integer 1..100.",
        )
    };
    let per_index = value
        .as_u64()
        .and_then(|value| usize::try_from(value).ok())
        .filter(|value| (1..=100).contains(value))
        .ok_or_else(invalid)?;
    let limit = match arguments.get("limit") {
        None => None,
        Some(limit) => Some(
            limit
                .as_u64()
                .and_then(|value| usize::try_from(value).ok())
                .ok_or_else(invalid)?,
        ),
    };
    if per_index_cap(1, limit, per_index).is_err() {
        return Err(airk_mcp::unified::failure(
            LIMIT_PER_INDEX_TOO_LARGE,
            "limit_per_index exceeds limit or 100.",
        ));
    }
    arguments.insert("limit".into(), per_index.into());
    Ok(arguments)
}

/// One call through a selection or open backend and the canonical
/// handlers, then the backend's release (a cleanup failure never replaces
/// a result).
pub(super) async fn read_through(
    backend: Arc<dyn RemoteTools>,
    tool: String,
    arguments: Map<String, Value>,
    mode: ToolResponseMode,
    context: ReadAttemptContext,
) -> std::result::Result<Value, SelectionRead> {
    require_live(&context).map_err(SelectionRead::Failed)?;
    let result = call_with_context(
        backend.as_ref(),
        tool,
        arguments,
        response_mode(mode),
        context.clone(),
    )
    .await;
    finished(backend, result, context).await
}

/// One Workbench review through a selection or open backend. `maps` holds the
/// same authority for the map of each changed file.
pub(super) async fn review_through(
    backend: Arc<dyn RemoteTools>,
    maps: super::evidence_read::Reads,
    arguments: Map<String, Value>,
    context: ReadAttemptContext,
) -> std::result::Result<Value, SelectionRead> {
    let before = match maps.review_availability(&context).await {
        Ok(before) => before,
        Err(error) => {
            return released(
                backend.as_ref(),
                Ok(super::evidence_read::tool_failure(&error)),
            )
            .await
            .map_err(SelectionRead::Failed);
        }
    };
    let result = impact::review(backend.as_ref(), &maps, arguments, context.clone()).await;
    let result = result.and_then(|reply| require_envelope(&reply).map(|()| reply));
    let result = released(backend.as_ref(), result).await;
    let before = before.filter(|_| result.as_ref().is_ok_and(|reply| reply["isError"] != true));
    if let Err(error) = maps.finish_review(&context, before).await {
        return Ok(super::evidence_read::tool_failure(&error));
    }
    result.map_err(SelectionRead::Failed)
}

/// Check the reply of a finished call and release its backend.
async fn finished(
    backend: Arc<dyn RemoteTools>,
    result: Result<Value>,
    context: ReadAttemptContext,
) -> std::result::Result<Value, SelectionRead> {
    let result = result.and_then(|result| require_envelope(&result).map(|()| result));
    let result = released(backend.as_ref(), result)
        .await
        .map_err(SelectionRead::Failed);
    require_live(&context).map_err(SelectionRead::Failed)?;
    result
}

fn setup_failure_log(
    log: airk_host::service_logs::Log,
) -> airk_frontend::project_client::SetupFailureLog {
    Arc::new(move |code| {
        log.record_code(
            airk_core::service_logs::LogKind::ConnectionFailed,
            None,
            None,
            Some(code),
        );
    })
}

/// The service's in-process admission of one selection member: a fresh
/// `connect_selection` then `take_in_process` on every call.
fn selection_connect(
    state: &Arc<super::State>,
) -> airk_frontend::combined_frontend::SelectionConnect {
    use crate::{catalog_authority::SelectionConnectRequest, project_client::SelectionGrantFuture};
    let owner = Arc::clone(state);
    Arc::new(
        move |request: SelectionConnectRequest| -> SelectionGrantFuture {
            let owner = Arc::clone(&owner);
            Box::pin(async move {
                owner
                    .management
                    .connect_selection(request)
                    .await?
                    .take_in_process()
            })
        },
    )
}

pub(super) async fn single_selection_backend(
    state: &Arc<super::State>,
    grant: &SelectionGrant,
    index_id: airk_core::index_catalog::IndexId,
    client: airk_core::usage::ClientFamily,
) -> std::result::Result<Arc<dyn RemoteTools>, SelectionRead> {
    let registration = selection_backing(
        &state.control_root,
        grant.selection.namespace,
        grant.selection_ref.catalog_revision,
        index_id,
    )
    .await
    .map_err(setup_refusal)?;
    let request = airk_catalog_control::catalog_authority::SelectionConnectRequest {
        selection_ref: grant.selection_ref,
        window_selection: grant.selection.clone(),
        index_id,
    };
    let admit = selection_connect(state);
    let connect: airk_frontend::project_client::SelectionConnector = Arc::new(
        move || -> airk_frontend::project_client::SelectionGrantFuture { admit(request.clone()) },
    );
    let inner = airk_frontend::project_client::selection_tools(
        state.control_root.clone(),
        registration.binding,
        airk_frontend::project_client::SelectionSession {
            log_setup_failure: setup_failure_log(state.log.clone()),
            window_selection: grant.selection.clone(),
            scope_identity: grant.scope_identity,
            index_id,
            connect,
        },
    )
    .map_err(SelectionRead::Failed)?;
    inner.client(client);
    project_backend(
        inner,
        registration.binding.to_string(),
        &registration.collection,
    )
    .map_err(SelectionRead::Failed)
}

/// For indexes.status only, borrow the existing whole-index reader under an
/// independent, request-local lease. The original Admin grant still guards
/// the HTTP delivery and is never used to authorize a different read. The
/// folder is resolved for its owner, because a person sees the status of a
/// folder whether or not agents may read it.
pub(super) async fn admin_index_status(
    state: &Arc<super::State>,
    grant: &SelectionGrant,
    context: ReadAttemptContext,
) -> std::result::Result<Value, SelectionRead> {
    use airk_core::scoped_reads::{ScopeReadRefused, SelectionOwnerKind, SelectionScopeRef};

    let [index] = grant.selection.index_ids.as_slice() else {
        return Err(setup_refusal(ScopeReadRefused.into()));
    };
    if grant.selection_ref.owner != SelectionOwnerKind::Admin
        || !grant.selection.project_ids.is_empty()
    {
        return Err(setup_refusal(ScopeReadRefused.into()));
    }
    super::source_delivery::retain_selection(state, &context, grant.selection_ref)
        .map_err(setup_refusal)?;
    let namespace = grant.selection.namespace;
    let revision = grant.selection_ref.catalog_revision;
    let listing = super::open_reads::listing_before_query(state, true).await?;
    if listing.namespace != namespace || listing.revision != Some(revision) {
        return Err(setup_refusal(ScopeReadRefused.into()));
    }
    let member = owner_folder(&listing, *index)?;
    let identity = super::agent_plane::open_scope_identity(namespace, revision, &[*index])
        .map_err(SelectionRead::Failed)?;
    let reference = SelectionScopeRef {
        owner: SelectionOwnerKind::Agent,
        grant_nonce: airk_kernel::service_broker::new_instance_id()
            .map_err(|error| SelectionRead::Failed(error.into()))?,
        scope_identity: identity,
        ..grant.selection_ref
    };
    let gate = state
        .catalog_gate
        .as_ref()
        .ok_or_else(|| setup_refusal(ScopeReadRefused.into()))?;
    gate.register_selection(&reference).map_err(setup_refusal)?;
    context
        .retain_lifetime_guard(Arc::new(IndexStatusLease {
            state: Arc::clone(state),
            nonce: reference.grant_nonce,
        }))
        .map_err(SelectionRead::Failed)?;
    let backend = folder_backend(
        state,
        reference,
        namespace,
        *index,
        Some((member, ReadAudience::Owner)),
        airk_core::usage::ClientFamily::Unknown,
    )
    .await?;
    read_through(
        backend,
        "airk_status".into(),
        Map::new(),
        ToolResponseMode::Full,
        context,
    )
    .await
}

/// The owner's index status of one registered folder (`ToolSelection::Project`
/// over the pipe): that folder whole, under the owner's custody, whether or not
/// agents may read it. `None` is a registration that the catalog does not list.
pub(super) async fn project_index_status(
    state: &Arc<super::State>,
    binding: airk_core::service::ProjectBinding,
    arguments: Map<String, Value>,
    mode: ToolResponseMode,
    client: airk_core::usage::ClientFamily,
    context: ReadAttemptContext,
) -> std::result::Result<Option<Value>, SelectionRead> {
    let listing = super::open_reads::listing_before_query(state, true).await?;
    let (Some(index), Some(revision)) = (listing.folder_of(binding), listing.revision) else {
        return Ok(None);
    };
    let member = owner_folder(&listing, index)?;
    let owner = super::evidence_read::custody(
        state,
        &context,
        None,
        ReadAudience::Owner,
        listing.namespace,
        revision,
    )
    .map_err(|error| from_evidence(&error))?;
    let identity = super::agent_plane::open_scope_identity(listing.namespace, revision, &[index])
        .map_err(SelectionRead::Failed)?;
    let (reader, _reading) = owner
        .reader(state, identity)
        .map_err(|error| from_evidence(&error))?;
    let backend = folder_backend(
        state,
        reader,
        listing.namespace,
        index,
        Some((member, ReadAudience::Owner)),
        client,
    )
    .await?;
    read_through(backend, "airk_status".into(), arguments, mode, context)
        .await
        .map(Some)
}

/// The evidence executor's custody refusal in this module's form.
fn from_evidence(error: &airk_core::evidence_read::EvidenceReadError) -> SelectionRead {
    match error.retry_after_ms.and_then(std::num::NonZeroU64::new) {
        Some(retry_after_ms) => SelectionRead::Retry(ManagementRetry {
            code: error.code.clone(),
            retry_after_ms,
        }),
        None => setup_refusal(airk_core::scoped_reads::ScopeReadRefused.into()),
    }
}

/// A resolved selection of one folder and the digest of the read's scope.
type Member = (
    airk_core::scoped_reads::MemberSelection,
    airk_core::identity::Sha256Digest,
);

/// One whole folder as its owner reads it.
fn owner_folder(
    listing: &airk_core::agent_scope::CatalogListing,
    index: airk_core::index_catalog::IndexId,
) -> std::result::Result<Member, SelectionRead> {
    use airk_kernel::location_resolution::{
        BaseChoice, Proofs, ReadSelection, Step, Target, Within,
    };
    let refused = || setup_refusal(airk_core::scoped_reads::ScopeReadRefused.into());
    let selection = ReadSelection {
        listing,
        base: &BaseChoice {
            folders: vec![index],
            groups: Vec::new(),
        },
        within: Within::default(),
        audience: ReadAudience::Owner,
        availability: None,
        request: &airk_core::location_selection::LocationRequest::default(),
        target: Target::Selection,
    };
    // Without a typed location nothing has to be proved.
    let Ok(Step::Done(resolution)) = selection.step(&Proofs::default()) else {
        return Err(refused());
    };
    let scope = resolution.scope.digest().map_err(SelectionRead::Failed)?;
    resolution
        .member(index)
        .map(|read| (read.base.clone(), scope))
        .ok_or_else(refused)
}

struct IndexStatusLease {
    state: Arc<super::State>,
    nonce: Incarnation,
}

impl Drop for IndexStatusLease {
    fn drop(&mut self) {
        super::revoke_scopes(
            &self.state,
            super::revoke_nonces_in_gate(self.state.catalog_gate.as_ref(), vec![self.nonce]),
        );
    }
}

/// U105/U106(d): one index of an open read through the same selection backend,
/// whole or as far as `member` resolves it ([`open_folder_session`]).
/// `selection_ref` is the agent plane's live lease; every connect and reconnect
/// re-runs the in-process open admission (exact revision, live agent nonce,
/// authority build). The session's selection names the one index and no
/// project.
pub(super) async fn folder_backend(
    state: &Arc<super::State>,
    selection_ref: airk_core::scoped_reads::SelectionScopeRef,
    namespace: airk_core::identity::Incarnation,
    index_id: airk_core::index_catalog::IndexId,
    member: Option<(Member, ReadAudience)>,
    client: airk_core::usage::ClientFamily,
) -> std::result::Result<Arc<dyn RemoteTools>, SelectionRead> {
    let (session, registration) =
        open_folder_session(state, selection_ref, namespace, index_id, member, client).await?;
    project_backend(
        session,
        registration.binding.to_string(),
        &registration.collection,
    )
    .map_err(SelectionRead::Failed)
}

/// A folder whose policy is still being applied is busy for its owner, as any
/// other catalog change in flight is. An agent's refusal does not tell.
fn admission_failure(error: anyhow::Error, audience: Option<ReadAudience>) -> anyhow::Error {
    use airk_catalog_control::{
        catalog_admission::CatalogAdmissionPending, catalog_authority::PolicyApplying,
    };
    if audience == Some(ReadAudience::Owner) && error.is::<PolicyApplying>() {
        return CatalogAdmissionPending.into();
    }
    error
}

/// The session itself, for a typed native read that is no MCP tool. `member`
/// is the executor's resolved selection of this folder with its scope digest,
/// and whom it was resolved for; without it the session reads every enabled
/// root less the agent denials.
pub(super) async fn open_folder_session(
    state: &Arc<super::State>,
    selection_ref: airk_core::scoped_reads::SelectionScopeRef,
    namespace: airk_core::identity::Incarnation,
    index_id: airk_core::index_catalog::IndexId,
    member: Option<(Member, ReadAudience)>,
    client: airk_core::usage::ClientFamily,
) -> std::result::Result<
    (
        Arc<airk_frontend::project_client::Backend>,
        airk_core::service::ProjectRegistration,
    ),
    SelectionRead,
> {
    let registration = selection_backing(
        &state.control_root,
        namespace,
        selection_ref.catalog_revision,
        index_id,
    )
    .await
    .map_err(setup_refusal)?;
    let (member, audience) = member.unzip();
    let request = airk_catalog_control::catalog_authority::OpenConnectRequest {
        selection_ref,
        namespace,
        index_id,
        member,
    };
    let owner = Arc::clone(state);
    let connect: airk_frontend::project_client::SelectionConnector = Arc::new(
        move || -> airk_frontend::project_client::SelectionGrantFuture {
            let owner = Arc::clone(&owner);
            let request = request.clone();
            Box::pin(async move {
                owner
                    .management
                    .connect_open(request)
                    .await
                    .map_err(|error| admission_failure(error, audience))?
                    .take_in_process()
            })
        },
    );
    let inner = airk_frontend::project_client::selection_tools(
        state.control_root.clone(),
        registration.binding,
        airk_frontend::project_client::SelectionSession {
            log_setup_failure: setup_failure_log(state.log.clone()),
            window_selection: airk_core::service::WindowScopeSelection {
                namespace,
                expected_catalog_revision: selection_ref.catalog_revision,
                index_ids: vec![index_id],
                project_ids: Vec::new(),
            },
            scope_identity: selection_ref.scope_identity,
            index_id,
            connect,
        },
    )
    .map_err(SelectionRead::Failed)?;
    inner.client(client);
    Ok((inner, registration))
}

/// Several indexes: the combined facade over the selection (§3.6), the same
/// one `--combined-session` reads through. Its current snapshot must be
/// authorized at exactly the grant's revision, or the read refuses as a
/// whole (`scoped_read_unavailable`).
pub(super) async fn combined_selection_backend(
    state: &Arc<super::State>,
    grant: &SelectionGrant,
    client: airk_core::usage::ClientFamily,
    context: &ReadAttemptContext,
) -> std::result::Result<Arc<dyn RemoteTools>, SelectionRead> {
    let Some(gate) = state.catalog_gate.clone() else {
        return Err(SelectionRead::Refused(
            super::scope_grant::SCOPE_UNAVAILABLE,
        ));
    };
    let scope = airk_frontend::combined_frontend::SelectionScope {
        log_setup_failure: setup_failure_log(state.log.clone()),
        selection_ref: grant.selection_ref,
        window_selection: grant.selection.clone(),
        connect: selection_connect(state),
        issue: selection_issue(gate, state.instance),
        eyes: state.eyes.clone(),
    };
    let inner = airk_frontend::combined_frontend::resolve_selection(
        state.control_root.clone(),
        scope,
        context.deadline(),
        state.log.clone(),
    );
    let inner = setup(context, inner).await?;
    inner.client(client);
    match airk_mcp::unified::Unified::combined(Arc::clone(&inner)) {
        Ok(backend) => Ok(Arc::new(backend)),
        Err(error) => {
            let _ = released(inner.as_ref(), Ok(())).await;
            Err(SelectionRead::Failed(error))
        }
    }
}

/// Combined open reads retain the agent lease. A directly selected index
/// uses whole-index admission and a set member uses membership admission.
pub(super) async fn open_combined_backend(
    state: &Arc<super::State>,
    selection_ref: airk_core::scoped_reads::SelectionScopeRef,
    namespace: airk_core::identity::Incarnation,
    selection: airk_core::agent_scope::ResolvedOpenScope,
    client: airk_core::usage::ClientFamily,
    context: &ReadAttemptContext,
) -> std::result::Result<Arc<dyn RemoteTools>, SelectionRead> {
    let Some(gate) = state.catalog_gate.clone() else {
        return Err(SelectionRead::Refused(
            super::scope_grant::SCOPE_UNAVAILABLE,
        ));
    };
    let owner = Arc::clone(state);
    let scope = airk_frontend::combined_frontend::OpenScope {
        log_setup_failure: setup_failure_log(state.log.clone()),
        selection_ref,
        namespace,
        scope: selection,
        connect_selection: selection_connect(state),
        connect: Arc::new(
            move |request: airk_catalog_control::catalog_authority::OpenConnectRequest|
                  -> airk_frontend::project_client::SelectionGrantFuture {
                let owner = Arc::clone(&owner);
                Box::pin(async move {
                    owner
                        .management
                        .connect_open(request)
                        .await?
                        .take_in_process()
                })
            },
        ),
        issue: selection_issue(gate, state.instance),
        eyes: state.eyes.clone(),
    };
    let inner = airk_frontend::combined_frontend::resolve_open(
        state.control_root.clone(),
        scope,
        context.deadline(),
        state.log.clone(),
    );
    let inner = setup(context, inner).await?;
    inner.client(client);
    match airk_mcp::unified::Unified::combined(Arc::clone(&inner)) {
        Ok(backend) => Ok(Arc::new(backend)),
        Err(error) => {
            let _ = released(inner.as_ref(), Ok(())).await;
            Err(SelectionRead::Failed(error))
        }
    }
}

/// The in-process final-delivery receipt of a combined selection read: the
/// gate's clock at exactly the selection's revision, then an issue ticket
/// and the live nonce checked together under the gate lock.
fn selection_issue(
    gate: airk_catalog_control::catalog_admission::NativeCatalogAdmission,
    instance: airk_core::identity::Incarnation,
) -> airk_frontend::combined_frontend::SelectionIssue {
    use airk_core::scoped_reads::ScopeReadRefused;
    Arc::new(
        move |selection: &airk_core::scoped_reads::SelectionScopeRef,
              scope_identity: airk_core::identity::Sha256Digest,
              result_digest: airk_core::identity::Sha256Digest|
              -> Result<airk_core::service::CombinedDeliveryReceipt> {
            let clock = gate.catalog_clock().ok_or(ScopeReadRefused)?;
            ensure!(
                clock.revision == selection.catalog_revision,
                ScopeReadRefused
            );
            let ticket = gate.begin_issue(clock.namespace, clock.revision)?;
            gate.with_live_selection(ticket, selection, || {
                airk_core::service::CombinedDeliveryReceipt {
                    schema: 1,
                    service_instance: instance,
                    namespace: clock.namespace,
                    catalog_revision: clock.revision,
                    scope_identity,
                    result_digest,
                }
            })
        },
    )
}

/// The selected index's backing project, read at exactly the grant's
/// catalog revision (never rolled forward): present, not retired, import
/// complete.
async fn selection_backing(
    control: &Path,
    namespace: airk_core::identity::Incarnation,
    catalog_revision: airk_core::index_catalog::CatalogRevision,
    index_id: airk_core::index_catalog::IndexId,
) -> Result<airk_core::service::ProjectRegistration> {
    use airk_core::{catalog_management::CatalogEntity, service::ControlMethod};
    let response = super::request(
        control,
        ControlMethod::CatalogDetail {
            entity: CatalogEntity::Index { id: index_id },
            expected_catalog_revision: Some(catalog_revision),
        },
    )
    .await?;
    checked_selection_backing(response, namespace, catalog_revision, index_id)
}

fn checked_selection_backing(
    response: ControlResponse,
    namespace: airk_core::identity::Incarnation,
    catalog_revision: airk_core::index_catalog::CatalogRevision,
    index_id: airk_core::index_catalog::IndexId,
) -> Result<airk_core::service::ProjectRegistration> {
    use airk_core::{
        catalog_management::CatalogItem, index_catalog::SourceImportState,
        scoped_reads::ScopeReadRefused,
    };
    let detail = match response {
        ControlResponse::CatalogDetail { detail, .. } => detail,
        ControlResponse::Retry(retry) if retry.code == "registry_busy" => {
            return Err(RegistrySetupBusy(retry.retry_after_ms).into());
        }
        ControlResponse::Failure { code } if code == "registry_busy" => {
            return Err(RegistrySetupBusy(REGISTRY_BUSY_RETRY_MS).into());
        }
        _ => return Err(ScopeReadRefused.into()),
    };
    ensure!(
        detail.namespace == namespace && detail.revision == catalog_revision,
        ScopeReadRefused
    );
    let Some(CatalogItem::Index(index)) = detail.item else {
        return Err(ScopeReadRefused.into());
    };
    index.validate()?;
    ensure!(
        index.id == index_id
            && !index.tombstone
            && index.source_import == SourceImportState::Complete,
        ScopeReadRefused
    );
    Ok(index.backing)
}

async fn run(
    control: &Path,
    tool: String,
    arguments: Map<String, Value>,
    selection: ToolSelection,
    mode: ToolResponseMode,
    client: airk_core::usage::ClientFamily,
    context: ReadAttemptContext,
) -> Result<Value> {
    require_live(&context)?;
    if matches!(
        selection,
        ToolSelection::Unselected | ToolSelection::Project { .. }
    ) && is_local_help(&tool)
    {
        return local_help(arguments);
    }
    // The same resolution as the CLI's selections with `--service-runtime-dir`:
    // read-only, never starting or electing a service.
    let (backend, arguments): (Arc<dyn RemoteTools>, _) = match selection {
        ToolSelection::Unselected => {
            anyhow::bail!("project binding required")
        }
        // Dispatched to `window_response` before this point; it needs the
        // service's window plane and in-process admission.
        ToolSelection::Window { .. } => {
            anyhow::bail!("window scope reads are served by the service dispatch")
        }
        // Answered by `response` before this point.
        ToolSelection::Admin => {
            anyhow::bail!("admin scope reads are served only by the admin plane")
        }
        // Dispatched to `open_reads::response` before this point; it needs
        // the service's agent plane and in-process open admission.
        ToolSelection::Open { .. } => {
            anyhow::bail!("open agent reads are served by the service dispatch")
        }
        ToolSelection::Project { binding } => {
            let project =
                airk_frontend::service_frontend::resolve_control(control, binding).await?;
            if airk_core::tool_names::operation(&tool) == "search"
                && retired_search_arguments(&arguments)
            {
                return Ok(airk_mcp::unified::failure(
                    "invalid_native_arguments",
                    "Search accepts lexical mode.",
                ));
            }
            let registration = project.registration;
            let inner = airk_frontend::project_client::tools(project.control, registration.binding);
            inner.client(client);
            let backend = project_backend(
                inner,
                registration.binding.to_string(),
                &registration.collection,
            )?;
            (backend, arguments)
        }
    };
    let result = async {
        let result = call_with_context(
            backend.as_ref(),
            tool,
            arguments,
            response_mode(mode),
            context.clone(),
        )
        .await?;
        require_envelope(&result)?;
        Ok(result)
    }
    .await;
    let result = released(backend.as_ref(), result).await;
    require_live(&context)?;
    result
}

#[cfg(test)]
mod tests;
