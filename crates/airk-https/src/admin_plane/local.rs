// SPDX-License-Identifier: Apache-2.0
//! Scoped browser routes. Browser queries acquire native scope per request.
#[cfg(test)]
mod tests;

use super::*;
use airk_core::{
    agent_scope::CatalogListing,
    index_catalog::{IndexId, MAX_SELECTION, QueryProjectId, SourceImportState},
    workbench_owner::inventory::{self, WorkbenchClientInventory},
    workbench_records::reads::{ReadWorkOutcome, ReadWorkResult, WorkView},
};
use contract::local::{self, LocalRequest, LocalRoute, Space};
use http_body_util::combinators::BoxBody;
use serde::Deserialize;
use serde_json::json;

pub type BrowserCatalog = Arc<
    dyn Fn() -> Pin<Box<dyn Future<Output = Result<CatalogListing, &'static str>> + Send>>
        + Send
        + Sync,
>;

pub type BrowserWorkbench = Arc<
    dyn Fn(
            QueryProjectId,
            local::workbench::BrowserWorkbenchCall,
        ) -> Pin<Box<dyn Future<Output = Result<Value, &'static str>> + Send>>
        + Send
        + Sync,
>;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct BrowserSearch {
    selection: WindowScopeSelection,
    method: ControlMethod,
}

/// The tool `airk index status` calls (`airkctl::cli::workbench::index`).
const INDEX_STATUS_TOOL: &str = "airk_status";

struct SelectionHold {
    authority: SelectionAuthority,
    nonce: Incarnation,
}

impl Drop for SelectionHold {
    fn drop(&mut self) {
        (self.authority.revoke)(vec![self.nonce]);
    }
}

struct ScopedBody {
    inner: BoxBody<Bytes, std::convert::Infallible>,
    _scope: Arc<SelectionHold>,
}

impl Body for ScopedBody {
    type Data = Bytes;
    type Error = std::convert::Infallible;

    fn poll_frame(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
    ) -> Poll<Option<Result<Frame<Bytes>, Self::Error>>> {
        Pin::new(&mut self.inner).poll_frame(cx)
    }

    fn is_end_stream(&self) -> bool {
        self.inner.is_end_stream()
    }

    fn size_hint(&self) -> SizeHint {
        self.inner.size_hint()
    }
}

pub(super) fn transport_facts<'a>(
    facts: &'a RequestFacts,
    uri: &http::Uri,
    peer: Option<&ConnectionPeer>,
) -> LocalRequest<'a> {
    LocalRequest {
        target: &facts.target,
        origin_form: uri.scheme().is_none() && uri.authority().is_none(),
        loopback_connection: peer.is_some_and(ConnectionPeer::is_loopback),
        listener_port: facts.listener_port,
        method: &facts.method,
        host: &facts.host,
        origin: &facts.origin,
        fetch_site: &facts.fetch_site,
        request_header: &facts.request_header,
        content_type: &facts.content_type,
        content_length: facts.content_length,
        upgrade: facts.upgrade,
        peer: facts.peer,
    }
}

const INVENTORY_FILESYSTEM_BUDGET: std::time::Duration = std::time::Duration::from_secs(2);

pub(super) fn installed_clients() -> WorkbenchClientInventory {
    use inventory::{InventorySearch, SearchSkipReason};

    let passive = airk_process::user_folders::bounded_user_lookup(
        INVENTORY_FILESYSTEM_BUDGET,
        passive_inventory,
    )
    .unwrap_or_else(|| {
        let mut searched = InventorySearch::default();
        searched.skip(None, SearchSkipReason::LookupTimedOut);
        WorkbenchClientInventory::live(Vec::new(), searched)
    });
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    return inventory_with_login_path(passive, airk_process::bounded_command::login_path);
    #[cfg(not(any(target_os = "linux", target_os = "macos")))]
    passive
}

fn passive_inventory() -> WorkbenchClientInventory {
    use inventory::InventorySearch;
    let mut clients: Vec<inventory::WorkbenchClientInstallation> = Vec::new();
    let mut searched = InventorySearch::default();

    #[cfg(windows)]
    {
        use airk_process::user_folders::{self, KnownFolder};
        use inventory::SearchSkipReason;

        let paths = user_folders::windows_search_folders();
        if !paths.saved_path_read {
            searched.skip(None, SearchSkipReason::SavedUserPathUnavailable);
        }
        let local = user_folders::local_discovery_path;
        let roots = [
            user_folders::known_folder(KnownFolder::Profile).ok(),
            user_folders::known_folder(KnownFolder::LocalAppData).ok(),
            user_folders::known_folder(KnownFolder::RoamingAppData).ok(),
        ];
        let current = std::env::current_dir().ok();
        for agent in airk_core::workbench_owner::agent_catalog::discoverable() {
            let id = agent.id.as_str();
            if clients.iter().any(|row| row.adapter_id == id) {
                continue;
            }
            let path = inventory::windows_executable(id, |folder, relative| {
                let root = roots[match folder {
                    inventory::ClientFolder::Profile => 0,
                    inventory::ClientFolder::Local => 1,
                    inventory::ClientFolder::Roaming => 2,
                }]
                .as_ref()?;
                let candidate = root.join(relative);
                let folder = candidate.parent()?;
                let name = candidate.file_name()?.to_str()?;
                let recorded = searched
                    .folders
                    .iter()
                    .any(|prior| std::path::Path::new(prior) == folder);
                if !recorded && !searched.record(folder, current.as_deref(), |_| true) {
                    return None;
                }
                inventory::resolve_windows_candidate(id, folder, name, |_| true)
            });
            if let Some(executable) = path.and_then(|path| path.into_os_string().into_string().ok())
            {
                clients.push(inventory::WorkbenchClientInstallation {
                    adapter_id: id.into(),
                    executable,
                });
            }
        }
        inventory::scan_folders(
            &mut clients,
            &mut searched,
            paths.folders,
            local,
            |folder, name| {
                ["exe", "cmd"].into_iter().find_map(|extension| {
                    inventory::resolve_windows_candidate(
                        name,
                        folder,
                        &format!("{name}.{extension}"),
                        local,
                    )
                })
            },
        );
    }
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    {
        use airk_process::user_folders;
        let home = user_folders::home().ok();
        let prefix = home.as_deref().and_then(user_folders::npm_prefix);
        let path = std::env::var_os("PATH").unwrap_or_default();
        let common = inventory::unix_search_folders(home.as_deref(), prefix);
        scan_unix(
            &mut clients,
            &mut searched,
            std::env::split_paths(&path).chain(common),
        );
    }
    WorkbenchClientInventory::live(clients, searched)
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
fn scan_unix(
    clients: &mut Vec<inventory::WorkbenchClientInstallation>,
    searched: &mut inventory::InventorySearch,
    folders: impl IntoIterator<Item = std::path::PathBuf>,
) {
    inventory::scan_folders(
        clients,
        searched,
        folders,
        |_| true,
        |folder, name| airk_process::user_folders::path_executable_in(name, [folder]),
    );
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
fn inventory_with_login_path(
    mut passive: WorkbenchClientInventory,
    probe: impl FnOnce()
        -> Result<Vec<std::path::PathBuf>, airk_process::bounded_command::LoginPathSkip>,
) -> WorkbenchClientInventory {
    use airk_process::bounded_command::LoginPathSkip;
    use inventory::SearchSkipReason;

    if !passive.has_unfound_programs() {
        return passive;
    }
    let searched = passive.searched.get_or_insert_with(Default::default);
    let folders = match probe() {
        Ok(folders) => folders,
        Err(reason) => {
            searched.skip(
                None,
                match reason {
                    LoginPathSkip::UnsupportedShell => SearchSkipReason::ShellUnsupported,
                    LoginPathSkip::ShellNotTrusted => SearchSkipReason::ShellNotTrusted,
                    LoginPathSkip::TerminalPresent => SearchSkipReason::ShellTerminalPresent,
                    LoginPathSkip::TimedOut => SearchSkipReason::ShellTimedOut,
                    LoginPathSkip::Failed => SearchSkipReason::ShellFailed,
                    LoginPathSkip::OutputNotUsable => SearchSkipReason::ShellOutputNotUsable,
                },
            );
            return passive;
        }
    };
    let mut clients = passive.clients.clone();
    let mut search = searched.clone();
    if let Some((clients, search)) =
        airk_process::user_folders::bounded_user_lookup(INVENTORY_FILESYSTEM_BUDGET, move || {
            scan_unix(&mut clients, &mut search, folders);
            (clients, search)
        })
    {
        passive.clients = clients;
        *searched = search;
    } else {
        searched.skip(None, SearchSkipReason::LookupTimedOut);
    }
    passive
}

impl AdminPlane {
    pub fn with_browser_catalog(mut self, reader: BrowserCatalog) -> Self {
        self.browser_catalog = Some(reader);
        self
    }

    pub fn with_browser_workbench(mut self, call: BrowserWorkbench) -> Self {
        self.browser_workbench = Some(call);
        self
    }

    pub fn with_browser_event_source(mut self, source: BrowserEventSource) -> Self {
        self.browser_event_source = Some(source);
        self
    }

    pub(super) async fn handle_project<B>(
        &self,
        request: Request<B>,
        peer: &ConnectionPeer,
        route: LocalRoute<'_>,
        draining: bool,
    ) -> HttpResponse
    where
        B: Body<Data = Bytes> + Send + 'static,
        B::Error: Into<Box<dyn std::error::Error + Send + Sync>>,
    {
        if route.requires_retained_peer()
            && let Err(code) = peer.workbench_peer().await
        {
            return refusal(code);
        }
        if draining && route.is_api() {
            return refusal(AdminCode::ServiceDraining);
        }
        let result = match route {
            LocalRoute::Call {
                operation: local::RESULT_EXPORT_OPERATION,
                ..
            } => {
                let _permit = match self.admit_admin_request() {
                    Ok(permit) => permit,
                    Err(code) => return refusal(code),
                };
                let limit = local::project_call_body_limit(local::RESULT_EXPORT_OPERATION);
                match read_body(request.into_body(), limit).await {
                    Ok(body) => render_export(&body).await,
                    Err(code) => Err(code),
                }
            }
            LocalRoute::Shell { .. } => return static_asset(assets::SHELL, ResponseKind::Shell),
            LocalRoute::Call {
                space: Space::Project(project),
                operation,
            } => {
                let permit = match self.admit_admin_request() {
                    Ok(permit) => permit,
                    Err(code) => return refusal(code),
                };
                let limit = local::project_call_body_limit(operation);
                let result = match read_body(request.into_body(), limit).await {
                    Ok(body) => self.project_call(project, operation, &body).await,
                    Err(code) => Err(code),
                };
                drop(permit);
                result
            }
            LocalRoute::Events {
                space: Space::Project(project),
            } => {
                let _permit = match self.admit_admin_request() {
                    Ok(permit) => permit,
                    Err(code) => return refusal(code),
                };
                match read_body(request.into_body(), MAX_REQUEST_BODY_BYTES).await {
                    Ok(body) => project_events(self, project, peer, &body).await,
                    Err(code) => Err(code),
                }
            }
            _ => Err(AdminCode::AdminNotFound),
        };
        result.unwrap_or_else(refusal)
    }

    pub(super) async fn client_inventory(
        &self,
        body: &[u8],
        observe: fn() -> WorkbenchClientInventory,
    ) -> Result<HttpResponse, AdminCode> {
        use airk_endpoint::admin_contract::Authorization;

        if serde_json::from_slice::<Value>(body).ok() != Some(json!({})) {
            return Err(AdminCode::AdminMalformedRequest);
        }
        self.require_native_admission()?;
        let operation = local::CLIENT_INVENTORY_OPERATION;
        let table = operations::table().map_err(|_| AdminCode::AdminInternal)?;
        let row = table
            .admin_row(operation)
            .ok_or(AdminCode::AdminOperationUnknown)?;
        if row.method != "WorkbenchClientInventory"
            || operations::served(&row.method) != operations::Served::ClientInventory
            || !row.authorization.contains(&Authorization::AdminLocalRead)
        {
            return Err(AdminCode::AdminInternal);
        }
        let observed = tokio::task::spawn_blocking(observe)
            .await
            .map_err(|_| AdminCode::AdminInternal)?;
        let result = serde_json::to_value(observed).map_err(|_| AdminCode::AdminInternal)?;
        Ok(success_review(operation, result, None, None))
    }

    pub(super) async fn scoring_status(&self, body: &[u8]) -> Result<HttpResponse, AdminCode> {
        use airk_core::workbench_scoring::Request as ScoringRequest;
        use airk_endpoint::admin_contract::Authorization;

        local::decode_scoring_status(body)?;
        self.require_native_admission()?;
        let operation = local::SCORING_STATUS_OPERATION;
        let table = operations::table().map_err(|_| AdminCode::AdminInternal)?;
        let row = table
            .admin_row(operation)
            .ok_or(AdminCode::AdminOperationUnknown)?;
        if row.method != "WorkbenchScoring.Status"
            || !row.authorization.contains(&Authorization::AdminLocalRead)
        {
            return Err(AdminCode::AdminInternal);
        }
        self.read(
            operation,
            None,
            ControlMethod::WorkbenchScoring {
                request: ScoringRequest::Status,
            },
            None,
            SelectedReadCaller::Browser,
        )
        .await
    }

    /// The Admin Indexes page's status of one catalog index: the canonical
    /// `airk_status` tool read (the one `airk index status --index` runs)
    /// over a single-index selection of the current catalog, held for this
    /// request only. The session's Search grant is neither read nor replaced.
    pub(super) async fn index_status(&self, body: &[u8]) -> Result<HttpResponse, AdminCode> {
        use airk_endpoint::admin_contract::Authorization;

        let request = local::decode_index_status(body)?;
        self.require_native_admission()?;
        let operation = local::INDEX_STATUS_OPERATION;
        let table = operations::table().map_err(|_| AdminCode::AdminInternal)?;
        let row = table
            .admin_row(operation)
            .ok_or(AdminCode::AdminOperationUnknown)?;
        if row.method != "IndexStatus"
            || !row.authorization.contains(&Authorization::AdminLocalRead)
        {
            return Err(AdminCode::AdminInternal);
        }
        let catalog = self
            .browser_catalog
            .as_ref()
            .ok_or(AdminCode::NotYetServed)?;
        let listing = match catalog().await {
            Ok(listing) => listing,
            Err("registry_busy") => return Ok(native(operation, ControlResponse::registry_busy())),
            Err(code) => {
                return Ok(native(
                    operation,
                    ControlResponse::Failure { code: code.into() },
                ));
            }
        };
        let Some(revision) = listing.revision else {
            return Ok(scope_refusal(operation));
        };
        let selection = WindowScopeSelection {
            namespace: listing.namespace,
            expected_catalog_revision: revision,
            index_ids: vec![request.index_id],
            project_ids: vec![],
        };
        let method = ControlMethod::ToolsCall {
            tool: INDEX_STATUS_TOOL.into(),
            arguments: serde_json::Map::new(),
            selection: ToolSelection::Admin,
            response_mode: airk_core::service::ToolResponseMode::Full,
            usage_client: airk_core::usage::ClientFamily::Unknown,
            read_attempt: None,
        };
        self.browser_read(
            operation,
            selection,
            method,
            SelectedReadCaller::BrowserIndexStatus,
        )
        .await
    }

    async fn project_call(
        &self,
        project: QueryProjectId,
        operation: &str,
        body: &[u8],
    ) -> Result<HttpResponse, AdminCode> {
        if browser_owner_policy(operation) {
            return Ok(settings_owner_required(operation));
        }
        match operation {
            "project.describe" => {
                if body.iter().find(|byte| !byte.is_ascii_whitespace()) != Some(&b'{')
                    || serde_json::from_slice::<Value>(body).ok() != Some(json!({}))
                {
                    return Err(AdminCode::AdminMalformedRequest);
                }
                let catalog = self
                    .browser_catalog
                    .as_ref()
                    .ok_or(AdminCode::NotYetServed)?;
                match catalog().await {
                    Ok(listing) => {
                        let value =
                            tokio::task::spawn_blocking(move || describe(&listing, project))
                                .await
                                .map_err(|_| AdminCode::AdminInternal)?;
                        Ok(success(operation, value))
                    }
                    Err(code) => Ok(native(
                        operation,
                        ControlResponse::Failure { code: code.into() },
                    )),
                }
            }
            local::RECORD_DETAILS_OPERATION => {
                let request = local::decode_record_details(body)?;
                let reference = request.reference;
                let index = request.index_id;
                let catalog = self
                    .browser_catalog
                    .as_ref()
                    .ok_or(AdminCode::NotYetServed)?;
                let listing = match catalog().await {
                    Ok(listing) => listing,
                    Err(code) => {
                        return Ok(native(
                            operation,
                            ControlResponse::Failure { code: code.into() },
                        ));
                    }
                };
                let Some(revision) = listing.revision else {
                    return Ok(scope_refusal(operation));
                };
                let selection = WindowScopeSelection {
                    namespace: listing.namespace,
                    expected_catalog_revision: revision,
                    index_ids: vec![index],
                    project_ids: vec![project],
                };
                let arguments = serde_json::to_value(request.into_read_work())
                    .map_err(|_| AdminCode::AdminInternal)?;
                let Value::Object(arguments) = arguments else {
                    return Err(AdminCode::AdminInternal);
                };
                let method = ControlMethod::ToolsCall {
                    tool: "read_work".into(),
                    arguments,
                    selection: ToolSelection::Admin,
                    response_mode: airk_core::service::ToolResponseMode::Full,
                    usage_client: airk_core::usage::ClientFamily::Unknown,
                    read_attempt: None,
                };
                self.browser_read(
                    operation,
                    selection,
                    method,
                    SelectedReadCaller::BrowserDetail(reference),
                )
                .await
            }
            "logs.project_recent" => {
                let ControlMethod::ScopedLogs { request } =
                    serde_json::from_slice(body).map_err(|_| AdminCode::AdminMalformedRequest)?
                else {
                    return Err(AdminCode::AdminMalformedRequest);
                };
                self.browser_scoped_logs(project, operation, request).await
            }
            "search.call" => {
                if body.iter().find(|byte| !byte.is_ascii_whitespace()) != Some(&b'{') {
                    return Err(AdminCode::AdminMalformedRequest);
                }
                let request: BrowserSearch =
                    serde_json::from_slice(body).map_err(|_| AdminCode::AdminMalformedRequest)?;
                if request.selection.project_ids.as_slice() != [project] {
                    return Ok(scope_refusal(operation));
                }
                self.browser_read(
                    operation,
                    request.selection,
                    request.method,
                    SelectedReadCaller::Browser,
                )
                .await
            }
            _ => {
                let request = local::workbench::decode(operation, body)?;
                let handler = self
                    .browser_workbench
                    .as_ref()
                    .ok_or(AdminCode::NotYetServed)?;
                match handler(project, request).await {
                    Ok(result) => Ok(success(operation, result)),
                    Err(code) => Ok(native(
                        operation,
                        ControlResponse::Failure { code: code.into() },
                    )),
                }
            }
        }
    }

    async fn browser_scoped_logs(
        &self,
        project: QueryProjectId,
        operation: &str,
        request: airk_core::service_logs::ScopedLogRequest,
    ) -> Result<HttpResponse, AdminCode> {
        let catalog = self
            .scoped_log_catalog
            .as_ref()
            .ok_or(AdminCode::NotYetServed)?;
        let listing = match catalog().await {
            Ok(listing) => listing,
            Err("registry_busy") => return Ok(native(operation, ControlResponse::registry_busy())),
            Err(code) => {
                return Ok(native(
                    operation,
                    ControlResponse::Failure { code: code.into() },
                ));
            }
        };
        let Some(revision) = listing.revision else {
            return Ok(scope_refusal(operation));
        };
        let Some(index) = listing.indexes.iter().find(|index| {
            !index.tombstone
                && index.backing.binding == request.project
                && listing
                    .memberships
                    .iter()
                    .any(|member| member.project_id == project && member.index_id == index.id)
        }) else {
            return Ok(scope_refusal(operation));
        };
        let selection = WindowScopeSelection {
            namespace: listing.namespace,
            expected_catalog_revision: revision,
            index_ids: vec![index.id],
            project_ids: vec![project],
        };
        let check = self.scope_check.as_ref().ok_or(AdminCode::NotYetServed)?;
        let authority = self.selection.as_ref().ok_or(AdminCode::NotYetServed)?;
        let reader = self
            .scoped_log_reader
            .as_ref()
            .ok_or(AdminCode::NotYetServed)?;
        let (scope_identity, catalog_revision) = match check(selection.clone(), None).await {
            Ok(checked) => checked,
            Err(code) => return Ok(native(operation, ControlResponse::Failure { code })),
        };
        let Some((reference, hold)) =
            self.hold_browser_selection(authority, scope_identity, catalog_revision)?
        else {
            return Ok(scope_refusal(operation));
        };
        let context = self.read_parent.clone().ok_or(AdminCode::AdminInternal)?;
        context
            .retain_lifetime_guard(hold)
            .map_err(|_| AdminCode::AdminInternal)?;
        let response = reader(request, selection, reference, context).await;
        Ok(native(operation, response))
    }

    fn hold_browser_selection(
        &self,
        authority: &SelectionAuthority,
        scope_identity: Sha256Digest,
        catalog_revision: CatalogRevision,
    ) -> Result<Option<(SelectionScopeRef, Arc<SelectionHold>)>, AdminCode> {
        let random = (self.random)().ok_or(AdminCode::AdminInternal)?;
        let mut nonce = [0; 16];
        nonce.copy_from_slice(&random[..16]);
        let reference = SelectionScopeRef {
            owner: SelectionOwnerKind::Admin,
            grant_nonce: Incarnation::from_bytes(nonce),
            service_instance: self.instance,
            scope_identity,
            catalog_revision,
        };
        Ok((authority.register)(&reference).then(|| {
            let hold = Arc::new(SelectionHold {
                authority: authority.clone(),
                nonce: reference.grant_nonce,
            });
            (reference, hold)
        }))
    }

    async fn browser_read(
        &self,
        operation: &str,
        selection: WindowScopeSelection,
        method: ControlMethod,
        caller: SelectedReadCaller,
    ) -> Result<HttpResponse, AdminCode> {
        let ControlMethod::ToolsCall {
            tool,
            arguments,
            response_mode,
            usage_client,
            selection: ToolSelection::Admin,
            read_attempt: None,
            ..
        } = method
        else {
            return Err(AdminCode::AdminMalformedRequest);
        };
        let check = self.scope_check.as_ref().ok_or(AdminCode::NotYetServed)?;
        let authority = self.selection.as_ref().ok_or(AdminCode::NotYetServed)?;
        let reader = self
            .selection_reader
            .as_ref()
            .ok_or(AdminCode::NotYetServed)?;
        let parent =
            airk_mcp::read_attempt::ReadAttemptContext::for_tool(&tool, Default::default());
        let parent = self.read_parent.as_ref().map_or_else(
            || parent.clone(),
            |transport| transport.narrowed(parent.deadline()),
        );
        let parent = match &self.delivery_guard_factory {
            Some(factory) => parent.with_delivery_guard_factory(factory.clone()),
            None => parent,
        };
        let context = parent;
        let (scope_identity, catalog_revision) =
            match check(selection.clone(), Some(context.clone())).await {
                Ok(checked) => checked,
                Err(code) => return Ok(native(operation, ControlResponse::Failure { code })),
            };
        let random = (self.random)().ok_or(AdminCode::AdminInternal)?;
        let mut nonce = [0; 16];
        nonce.copy_from_slice(&random[..16]);
        let selection_ref = SelectionScopeRef {
            owner: SelectionOwnerKind::Admin,
            grant_nonce: Incarnation::from_bytes(nonce),
            service_instance: self.instance,
            scope_identity,
            catalog_revision,
        };
        if !(authority.register)(&selection_ref) {
            return Ok(scope_refusal(operation));
        }
        let hold = Arc::new(SelectionHold {
            authority: authority.clone(),
            nonce: selection_ref.grant_nonce,
        });
        // The transport can still be flushing after Hyper has consumed the
        // final frame. Keep the selection on the original delivery context.
        context
            .retain_lifetime_guard(hold.clone())
            .map_err(|_| AdminCode::AdminInternal)?;
        let response = reader(SelectedRead {
            caller,
            read_attempt: None,
            parent_context: Some(context),
            selection,
            scope_identity,
            selection_ref,
            tool,
            arguments,
            mode: response_mode,
            client: usage_client,
        })
        .await;
        let response = match (caller, response) {
            (
                SelectedReadCaller::BrowserDetail(reference),
                ControlResponse::ToolResult { mut result },
            ) if result["isError"].as_bool() == Some(false) => {
                let result: ReadWorkResult =
                    serde_json::from_value(result["structuredContent"].take())
                        .map_err(|_| AdminCode::AdminInternal)?;
                if let ReadWorkOutcome::Page(page) = &result.result
                    && (page.reference != reference
                        || page.view != WorkView::Detail
                        || !page.references.is_empty()
                        || page.next_cursor.is_some())
                {
                    return Err(AdminCode::AdminInternal);
                }
                let result = serde_json::to_value(result).map_err(|_| AdminCode::AdminInternal)?;
                success(operation, result)
            }
            (_, response) => native(operation, response),
        };
        Ok(response.map(|inner| {
            ScopedBody {
                inner,
                _scope: hold,
            }
            .boxed()
        }))
    }
}

async fn project_events(
    plane: &AdminPlane,
    project: QueryProjectId,
    peer: &ConnectionPeer,
    body: &[u8],
) -> Result<HttpResponse, AdminCode> {
    let request = local::decode_events(Space::Project(project), body)?;
    let contract::workbench_events::AdminEventStreamRequest::Workbench(request) = request else {
        return Err(AdminCode::AdminNotFound);
    };
    peer.workbench_peer().await?;
    let source = plane
        .browser_event_source
        .as_ref()
        .and_then(|lookup| lookup(project))
        .ok_or(AdminCode::NotYetServed)?;
    events::open_workbench(plane, project, source, request.workbench)
}

fn scope_refusal(operation: &str) -> HttpResponse {
    native(
        operation,
        ControlResponse::Failure {
            code: "scoped_read_unavailable".into(),
        },
    )
}

async fn render_export(body: &[u8]) -> Result<HttpResponse, AdminCode> {
    let request =
        airk_core::workbench_export::decode(body).map_err(|_| AdminCode::AdminMalformedRequest)?;
    let document =
        tokio::task::spawn_blocking(move || airk_core::workbench_export::render(&request))
            .await
            .map_err(|_| AdminCode::AdminInternal)?
            .map_err(|_| AdminCode::AdminMalformedRequest)?;
    Ok(success(
        local::RESULT_EXPORT_OPERATION,
        json!({"document":document}),
    ))
}

fn describe(listing: &CatalogListing, project: QueryProjectId) -> Value {
    let Some(definition) = listing
        .projects
        .iter()
        .find(|candidate| candidate.id == project)
    else {
        return json!({"state":"not_found","project_id":project});
    };
    let mut membership = listing
        .memberships
        .iter()
        .filter(|row| row.project_id == project);
    let members: Vec<_> = membership
        .by_ref()
        .take(MAX_SELECTION)
        .map(|row| member_description(listing, row.index_id, &row.scope))
        .collect();
    let members_truncated = membership.next().is_some();
    let state = if !members_truncated && members.iter().all(|member| member["state"] == "unindexed")
    {
        "unindexed"
    } else if !members_truncated && members.iter().all(|member| member["state"] == "catalogued") {
        "catalogued"
    } else {
        "partial"
    };
    json!({"state":state,"project_id":project,"name":definition.name,
        "namespace":listing.namespace,"catalog_revision":listing.revision,"members":members,
        "members_truncated":members_truncated})
}

fn member_description(
    listing: &CatalogListing,
    id: IndexId,
    admitted: &[airk_core::index_catalog::ScopeAtom],
) -> Value {
    let Some(index) = listing
        .indexes
        .iter()
        .find(|index| index.id == id && !index.tombstone)
    else {
        return json!({"index_id":id,"state":"missing"});
    };
    let roots: Vec<_> = listing.sources.iter()
        .filter(|source| source.enabled && source.index_id == id
            && admitted.iter().any(|atom| atom.source_root_id == source.id))
        .map(|source| {
            let exists = std::fs::metadata(&source.canonical_path).is_ok_and(|info| info.is_dir());
            json!({"id":source.id,"path":source.canonical_path,"state":if exists {"present"} else {"missing"}})
        })
        .collect();
    let state = if index.source_import == SourceImportState::PendingMetadata || roots.is_empty() {
        "unindexed"
    } else if roots.iter().any(|root| root["state"] == "missing") {
        "missing"
    } else {
        "catalogued"
    };
    json!({"index_id":id,"name":index.name,"state":state,"roots":roots})
}

#[cfg(test)]
mod inventory_npm_test {
    use super::*;

    #[test]
    fn custom_npm_prefix_resolves_an_existing_shim_target_as_data() {
        let scratch = tempfile::tempdir().unwrap();
        let prefix = scratch.path().join("custom-npm");
        let target = prefix.join("node_modules/@anthropic-ai/claude-code/bin/claude.exe");
        std::fs::create_dir_all(target.parent().unwrap()).unwrap();
        std::fs::write(&target, "fixture data, not an executable image").unwrap();
        let shim = prefix.join("claude.cmd");
        let wrapper = concat!(
            "@ECHO off\r\nGOTO start\r\n:find_dp0\r\nSET dp0=%~dp0\r\nEXIT /b\r\n",
            ":start\r\nSETLOCAL\r\nCALL :find_dp0\r\n",
            "\"%dp0%\\node_modules\\@anthropic-ai\\claude-code\\bin\\claude.exe\"   %*\r\n",
        );
        std::fs::write(&shim, wrapper).unwrap();
        assert_eq!(
            inventory::resolve_windows_candidate("claude", &prefix, "claude.cmd", |_| true),
            Some(target.canonicalize().unwrap())
        );
        std::fs::write(&shim, format!("{wrapper}echo unknown\r\n")).unwrap();
        assert!(
            inventory::resolve_windows_candidate("claude", &prefix, "claude.cmd", |_| true)
                .is_none()
        );
        std::fs::write(&shim, wrapper).unwrap();
        std::fs::remove_file(target).unwrap();
        assert!(
            inventory::resolve_windows_candidate("claude", &prefix, "claude.cmd", |_| true)
                .is_none()
        );
    }
}

#[cfg(all(test, any(target_os = "linux", target_os = "macos")))]
mod inventory_probe_tests {
    use super::*;
    use airk_process::bounded_command::LoginPathSkip;

    #[test]
    fn inventory_shell_skips_have_distinct_folderless_reasons_and_preserve_passive_rows() {
        for (skip, reason) in [
            (LoginPathSkip::UnsupportedShell, "shell_unsupported"),
            (LoginPathSkip::ShellNotTrusted, "shell_not_trusted"),
            (LoginPathSkip::TerminalPresent, "shell_terminal_present"),
            (LoginPathSkip::TimedOut, "shell_timed_out"),
            (LoginPathSkip::Failed, "shell_failed"),
            (LoginPathSkip::OutputNotUsable, "shell_output_not_usable"),
        ] {
            let passive = WorkbenchClientInventory::live(
                vec![inventory::WorkbenchClientInstallation {
                    adapter_id: "codex".to_owned(),
                    executable: "/fixture/bin/codex".to_owned(),
                }],
                inventory::InventorySearch {
                    folders: vec!["/fixture/bin".to_owned()],
                    skipped: Vec::new(),
                },
            );
            let result =
                serde_json::to_value(inventory_with_login_path(passive, || Err(skip))).unwrap();
            assert_eq!(
                result["clients"],
                serde_json::json!([{"adapter_id":"codex","executable":"/fixture/bin/codex"}])
            );
            assert_eq!(
                result["searched"],
                serde_json::json!({
                    "folders": ["/fixture/bin"],
                    "skipped": [{"folder": null, "reason": reason}],
                })
            );
        }
    }

    #[test]
    fn inventory_does_not_probe_for_configuration_only_catalog_entries() {
        let clients = ["claude", "copilot", "grok", "agy", "codex", "gemini"]
            .into_iter()
            .map(|id| inventory::WorkbenchClientInstallation {
                adapter_id: id.into(),
                executable: format!("/fixture/bin/{id}"),
            })
            .collect();
        let passive = WorkbenchClientInventory::live(clients, Default::default());
        let result = inventory_with_login_path(passive, || panic!("all executable agents found"));
        assert_eq!(result.clients.len(), 6);
    }
}
