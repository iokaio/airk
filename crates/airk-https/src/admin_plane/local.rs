// SPDX-License-Identifier: Apache-2.0
//! The browser's own reads: installed programs and one index's status. Each
//! acquires its native scope for the one request.
#[cfg(test)]
mod tests;

use super::*;
use airk_core::{
    agent_scope::CatalogListing,
    workbench_owner::inventory::{self, WorkbenchClientInventory},
};
use contract::local::{self, LocalRequest};
use http_body_util::combinators::BoxBody;
use serde_json::json;

pub type BrowserCatalog = Arc<
    dyn Fn() -> Pin<Box<dyn Future<Output = Result<CatalogListing, &'static str>> + Send>>
        + Send
        + Sync,
>;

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

    /// The status of one folder for its owner: the canonical
    /// `airk_status` tool read
    /// over a single-index selection of the current catalog, held for this
    /// request only. The session's Search grant is neither read nor replaced.
    pub(super) async fn index_status(&self, body: &[u8]) -> Result<HttpResponse, AdminCode> {
        use airk_endpoint::admin_contract::Authorization;

        let request = local::decode_object::<local::IndexStatusRequest>(body)?;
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
            airk_mcp::read_attempt::ReadAttemptContext::for_tool(&tool, Default::default())
                .within_operation(&tool);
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
        let response = native(operation, response);
        Ok(response.map(|inner| {
            ScopedBody {
                inner,
                _scope: hold,
            }
            .boxed()
        }))
    }
}

fn scope_refusal(operation: &str) -> HttpResponse {
    native(
        operation,
        ControlResponse::Failure {
            code: "scoped_read_unavailable".into(),
        },
    )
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
