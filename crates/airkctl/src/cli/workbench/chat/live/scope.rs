// SPDX-License-Identifier: Apache-2.0
//! The terminal's physical owner holds a native W4 selection.

use super::{ErrorLine, SelectedScopeObservation, VERSION, owner_error};
use crate::workbench::broker::WindowAuthority;
use crate::workbench::window::{GrantedScope, LeaseRenewal};
use airk_core::{
    identity::Incarnation,
    index_catalog::{IndexId, QueryProjectId},
    service::{
        ControlMethod, ControlResponse, ToolResponseMode, ToolSelection, WindowLease,
        WindowScopeSelection,
    },
    usage::ClientFamily,
};
use serde_json::{Map, Value};
use std::{
    path::PathBuf,
    time::{Duration, Instant},
};

pub(super) struct Scope {
    root: PathBuf,
    instance: Incarnation,
    window: Incarnation,
    lease: WindowLease,
    grant: Option<GrantedScope>,
    selection_arguments: Map<String, Value>,
    renewal: Option<LeaseRenewal>,
    refresh_at: Instant,
    last_busy_report: Option<Instant>,
}

impl Scope {
    #[cfg(all(test, windows))]
    pub(super) fn fixture(root: PathBuf, renew_at: Instant) -> Self {
        Self {
            root,
            instance: Incarnation::from_bytes([1; 16]),
            window: Incarnation::from_bytes([2; 16]),
            lease: WindowLease::from_bytes([3; 32]),
            grant: None,
            selection_arguments: Map::new(),
            renewal: None,
            refresh_at: renew_at,
            last_busy_report: None,
        }
    }

    #[cfg(all(test, windows))]
    pub(super) fn fixture_grant(
        &mut self,
        selection: WindowScopeSelection,
        identity: airk_core::identity::Sha256Digest,
    ) {
        self.selection_arguments = Map::from_iter([
            (
                "project_ids".into(),
                serde_json::json!(selection.project_ids),
            ),
            ("index_ids".into(), serde_json::json!(selection.index_ids)),
            ("member_availability".into(), "report".into()),
        ]);
        self.grant = Some(GrantedScope {
            selection,
            identity,
        });
    }

    pub fn open(
        root: PathBuf,
        project: QueryProjectId,
        indexes: Vec<IndexId>,
        returning: Option<(&Scope, &SelectedScopeObservation)>,
    ) -> Result<Self, ErrorLine> {
        let health = crate::service::request(&root, ControlMethod::Health, VERSION)?;
        let ControlResponse::Health { observation } = health else {
            return Err(crate::service::refusal(&health));
        };
        let clock = observation.catalog_clock.ok_or_else(scope_unavailable)?;
        let instance = observation.instance;
        let selection = WindowScopeSelection {
            namespace: clock.namespace,
            expected_catalog_revision: clock.revision,
            index_ids: indexes,
            project_ids: vec![project],
        };
        if let Some((old, original)) = returning
            && (instance != old.instance || old.return_selection(original)? != selection)
        {
            return Err(return_changed());
        }
        let response = crate::service::request_fenced(
            &root,
            ControlMethod::WindowOpen {
                label: "Workbench terminal".into(),
                owner_pid: std::process::id(),
            },
            VERSION,
            Some(instance),
        )?;
        let ControlResponse::WindowOpened {
            window_id,
            lease,
            ttl_ms,
            service_instance,
        } = response
        else {
            return Err(crate::service::refusal(&response));
        };
        if service_instance != instance {
            return Err(scope_unavailable());
        }
        let mut scope = Self {
            root,
            instance,
            window: window_id,
            lease,
            grant: None,
            selection_arguments: Map::from_iter([
                ("project_ids".into(), serde_json::json!([project])),
                ("index_ids".into(), serde_json::json!(selection.index_ids)),
                ("member_availability".into(), "report".into()),
            ]),
            renewal: None,
            refresh_at: next_renew(ttl_ms),
            last_busy_report: None,
        };
        scope.renewal = Some(LeaseRenewal::window(
            &scope.root,
            instance,
            window_id,
            &scope.lease,
            ttl_ms,
        )?);
        let response = scope.request(ControlMethod::WindowScopeGrant {
            window_id,
            lease: scope.lease.clone(),
            selection: selection.clone(),
        })?;
        let ControlResponse::WindowScopeGranted {
            scope_identity,
            catalog_revision,
            ..
        } = response
        else {
            return Err(crate::service::refusal(&response));
        };
        if catalog_revision != selection.expected_catalog_revision {
            return Err(scope_unavailable());
        }
        scope.grant = Some(GrantedScope {
            selection,
            identity: scope_identity,
        });
        #[cfg(feature = "test-i4-fixture")]
        if let Some(path) = std::env::var_os("AIRK_TEST_CONSOLE_WINDOW_OBSERVATIONS") {
            use std::io::Write;
            let record = || -> std::io::Result<()> {
                let mut output = std::fs::OpenOptions::new().append(true).open(path)?;
                writeln!(output, "{}", scope.window)
            };
            record().map_err(|_| {
                owner_error(
                    "fixture_observation_failed",
                    "Could not record the fixture window ID.",
                )
            })?;
        }
        Ok(scope)
    }

    pub(super) fn index_definition(
        &self,
        index: IndexId,
    ) -> Result<airk_core::index_catalog::IndexDefinition, ErrorLine> {
        use airk_core::catalog_management::{CatalogEntity, CatalogItem};
        let selection = &self.grant.as_ref().ok_or_else(scope_unavailable)?.selection;
        if !selection.index_ids.contains(&index) {
            return Err(scope_unavailable());
        }
        match self.request(ControlMethod::CatalogDetail {
            entity: CatalogEntity::Index { id: index },
            expected_catalog_revision: Some(selection.expected_catalog_revision),
        })? {
            ControlResponse::CatalogDetail { detail, .. }
                if detail.namespace == selection.namespace
                    && detail.revision == selection.expected_catalog_revision =>
            {
                match detail.item {
                    Some(CatalogItem::Index(def)) if def.id == index && !def.tombstone => Ok(def),
                    _ => Err(scope_unavailable()),
                }
            }
            other => Err(crate::service::refusal(&other)),
        }
    }

    pub(super) fn folder_name(&self, path: &str) -> Option<String> {
        let selection = &self.grant.as_ref()?.selection;
        // A name is presentation only. Keep the native folder whenever a single
        // label cannot be established under the current catalog revision.
        let mut names = selection.index_ids.iter().filter_map(|id| {
            let index = self.index_definition(*id).ok()?;
            #[cfg(windows)]
            let matches =
                airk_core::agent_assist::locate::same_path(&index.backing.root, path, false);
            #[cfg(not(windows))]
            let matches = std::path::Path::new(&index.backing.root) == std::path::Path::new(path);
            matches.then_some(index.name)
        });
        let name = names.next()?;
        names.next().is_none().then_some(name)
    }

    pub fn authority(&self) -> WindowAuthority<'_> {
        WindowAuthority {
            instance: self.instance,
            window_id: self.window,
            lease: &self.lease,
            epoch: 0,
            generation: 1,
            scope: self.grant.as_ref(),
            root: Some(&self.root),
            request: None,
        }
    }

    pub(super) fn request(&self, method: ControlMethod) -> Result<ControlResponse, ErrorLine> {
        if matches!(
            method,
            ControlMethod::Pause { .. }
                | ControlMethod::Enqueue { .. }
                | ControlMethod::ClientRequestPrepare { .. }
                | ControlMethod::ClientRequestSubmit { .. }
        ) {
            return Err(owner_error(
                "workbench_index_management_handoff_required",
                "Open ordinary index management before changing indexing.",
            ));
        }
        crate::service::request_fenced(&self.root, method, VERSION, Some(self.instance))
    }

    pub fn tool(
        &self,
        tool: &str,
        arguments: Map<String, Value>,
    ) -> Result<ControlResponse, ErrorLine> {
        self.request(ControlMethod::ToolsCall {
            tool: tool.into(),
            arguments,
            selection: ToolSelection::Window {
                window_id: self.window,
                lease: self.lease.clone(),
            },
            response_mode: ToolResponseMode::Full,
            usage_client: ClientFamily::Cli,
            read_attempt: None,
        })
    }

    pub(super) fn release_help(
        &self,
        arguments: Map<String, Value>,
    ) -> Result<ControlResponse, ErrorLine> {
        self.request(ControlMethod::ToolsCall {
            tool: "airk_help".into(),
            arguments,
            selection: ToolSelection::Unselected,
            response_mode: ToolResponseMode::Full,
            usage_client: ClientFamily::Cli,
            read_attempt: None,
        })
    }

    pub fn search(
        &self,
        query: &str,
        cursor: Option<String>,
    ) -> Result<ControlResponse, ErrorLine> {
        // Explicit selectors request ranked, provenance-bearing rows for singleton windows too.
        let mut arguments = self.selection_arguments.clone();
        arguments.insert("query".into(), Value::String(query.to_owned()));
        // Match the default `airk search` byte budget, including on continuations.
        arguments.insert("max_bytes".into(), 8192.into());
        if let Some(cursor) = cursor {
            arguments.insert("cursor".into(), Value::String(cursor));
        }
        self.tool("airk_search", arguments)
    }

    pub(super) fn return_selection(
        &self,
        original: &SelectedScopeObservation,
    ) -> Result<WindowScopeSelection, ErrorLine> {
        // The ordinary index job can publish a new revision. The original window,
        // catalog revision, resolved scope and complete membership must still match.
        let live = self.observe().map_err(|_| return_changed())?;
        let grant = self.grant.as_ref().ok_or_else(return_changed)?;
        if &live != original || !grant.matches(original) {
            return Err(return_changed());
        }
        Ok(grant.selection.clone())
    }

    /// Read the live W4 catalog, which does not open member publications.
    fn grant_page(
        &self,
        grant: &GrantedScope,
        cursor: Option<&str>,
        expected: Option<&super::search::SearchBinding>,
    ) -> Result<Value, ErrorLine> {
        let [project] = grant.selection.project_ids.as_slice() else {
            return Err(return_changed());
        };
        let mut args = serde_json::json!({"view":"indexes","project_id":project,"limit":32});
        // Singleton discovery ordinarily returns the index's frozen observation.
        // The indexes view with watch state reads the live catalog for singleton windows too.
        if grant.selection.index_ids.len() == 1 {
            args["include_watch"] = true.into();
        }
        if let Some(cursor) = cursor {
            args["cursor"] = cursor.into();
        }
        let response = self.tool("airk_query_scope", super::native_arguments(args)?)?;
        let ControlResponse::ToolResult { result } = response else {
            return Err(crate::service::refusal(&response));
        };
        let body = super::super::super::native_body(&result);
        if result["isError"] == true {
            return Err(super::super::super::native_read_failure(&body));
        }
        let selected: SelectedScopeObservation =
            serde_json::from_value(body["selection"].clone()).map_err(|_| scope_unavailable())?;
        if body["schema"] != "airk.query-scope/1"
            || body["view"] != "indexes"
            || !grant.matches(&selected)
            || expected.is_some_and(|binding| {
                selected != binding.scope
                    || body["scope_identity"] != serde_json::json!(binding.authority())
            })
        {
            return Err(return_changed());
        }
        Ok(body.into_owned())
    }

    pub(super) fn confirm_read_scope(
        &self,
        binding: &super::search::SearchBinding,
        passages: &[super::search::Passage],
    ) -> Result<(), ErrorLine> {
        let grant = self
            .grant
            .as_ref()
            .filter(|g| g.matches(&binding.scope))
            .ok_or_else(return_changed)?;
        let mut pending: Vec<_> = passages.iter().collect();
        let mut seen = std::collections::BTreeSet::new();
        let mut cursor = None;
        loop {
            let page = self.grant_page(grant, cursor.as_deref(), Some(binding))?;
            if pending.is_empty() {
                return Ok(());
            }
            for row in page["items"].as_array().ok_or_else(scope_unavailable)? {
                let member: airk_core::index_catalog::Membership =
                    serde_json::from_value(row["membership"]["membership"].clone())
                        .map_err(|_| scope_unavailable())?;
                if row["index_id"] != serde_json::json!(member.index_id)
                    || !grant.selection.project_ids.contains(&member.project_id)
                    || !grant.selection.index_ids.contains(&member.index_id)
                    || member.validate().is_err()
                {
                    return Err(scope_unavailable());
                }
                for passage in pending
                    .iter()
                    .filter(|p| p.origin.index_id == member.index_id)
                {
                    if !member.scope.iter().any(|atom| {
                        atom.matches_canonical(
                            passage.origin.source_root_id,
                            &passage.origin.source_relative_path,
                        )
                    }) {
                        return Err(outside_read_scope());
                    }
                }
                pending.retain(|p| p.origin.index_id != member.index_id);
            }
            if pending.is_empty() {
                return Ok(());
            }
            let next = page["cursor"]
                .as_str()
                .filter(|s| seen.insert((*s).to_owned()))
                .ok_or_else(outside_read_scope)?;
            cursor = Some(next.to_owned());
        }
    }

    pub(super) fn live_read_grant(&self) -> Result<(), ErrorLine> {
        let grant = self.grant.as_ref().ok_or_else(return_changed)?;
        self.grant_page(grant, None, None).map(drop)
    }

    pub fn observe(&self) -> Result<SelectedScopeObservation, ErrorLine> {
        self.search_binding().map(|binding| binding.scope)
    }

    pub fn search_binding(&self) -> Result<super::search::SearchBinding, ErrorLine> {
        // Require the combined owner even for one index. The singleton
        // discovery projection does not carry SelectedScopeObservation.
        // Use the admitted selection, independent of individual status reads.
        let response = self.tool("airk_status", self.selection_arguments.clone())?;
        let ControlResponse::ToolResult { result } = response else {
            return Err(crate::service::refusal(&response));
        };
        let body = super::super::super::native_body(&result);
        if result["isError"] == true {
            let error = &body["error"];
            let code = error["code"].as_str();
            let observation_timed_out = code == Some("combined_status_timeout")
                && error["stage"] == "observation"
                && error["fresh_brokerage_required"] == true;
            if observation_timed_out || code == Some(airk_core::agent_scope::SCOPE_UNAVAILABLE) {
                // Corpus Status refuses partial roots. Confirm the actual live
                // window grant through the catalog before retaining a scope
                // without a verified publication observation.
                let grant = self.grant.as_ref().ok_or_else(return_changed)?;
                let page = self.grant_page(grant, None, None)?;
                return super::search::SearchBinding::unverified_catalog(&page)
                    .ok_or_else(scope_unavailable);
            }
            if matches!(
                code,
                Some(
                    "combined_plan_deadline_exhausted"
                        | "member_deadline_exhausted"
                        | "member_observation_unavailable"
                        | "combined_read_unavailable"
                )
            ) {
                let mut error = super::ErrorLine::new(
                    super::ExitClass::Refused,
                    airk_core::workbench_admission::PUBLICATION_UNVERIFIED,
                    true,
                    "Could not confirm the selected indexes are current. Try again.",
                );
                error.native = Some(body.into_owned());
                return Err(error);
            }
            return Err(super::super::super::native_read_failure(&body));
        }

        let binding = super::search::SearchBinding::read(&body).ok_or_else(scope_unavailable)?;
        if !self
            .grant
            .as_ref()
            .is_some_and(|grant| grant.matches(&binding.scope))
        {
            return Err(owner_error(
                "workbench_scope_changed",
                "The window scope changed. Search again.",
            ));
        }
        Ok(binding)
    }

    pub(super) fn live_reconnect_scope(
        &self,
        control: &std::path::Path,
    ) -> Result<Option<SelectedScopeObservation>, ErrorLine> {
        let health = crate::service::request(control, ControlMethod::Health, VERSION)?;
        let ControlResponse::Health { observation } = health else {
            return Err(crate::service::refusal(&health));
        };
        if observation.instance != self.instance {
            return Ok(None);
        }
        match self.request(ControlMethod::WindowRenew {
            window_id: self.window,
            lease: self.lease.clone(),
            connection_class: None,
        })? {
            ControlResponse::WindowRenewed { .. } => self.observe().map(Some),
            ControlResponse::Failure { code } if code == "window_unknown" => Ok(None),
            other => Err(crate::service::refusal(&other)),
        }
    }

    pub(super) fn report_busy(&mut self) {
        let now = Instant::now();
        if self
            .last_busy_report
            .is_none_or(|at| now.duration_since(at) >= Duration::from_secs(30))
        {
            self.last_busy_report = Some(now);
            let _ = self.report_connection(Some(
                airk_core::service::WindowConnectionClass::OwnerReplyTimeout,
            ));
        }
    }

    pub fn renewal_due(&self) -> bool {
        Instant::now() >= self.refresh_at
    }

    pub fn renew(&mut self) -> Result<(), ErrorLine> {
        if self.renewal_due() {
            self.refresh_at = next_renew(30_000);
        }
        self.renewal.as_ref().map_or(Ok(()), LeaseRenewal::check)
    }

    pub(super) fn report_connection(
        &mut self,
        connection_class: Option<airk_core::service::WindowConnectionClass>,
    ) -> Result<(), ErrorLine> {
        let response = self.request(ControlMethod::WindowRenew {
            window_id: self.window,
            lease: self.lease.clone(),
            connection_class,
        })?;
        let ControlResponse::WindowRenewed { ttl_ms } = response else {
            return Err(crate::service::refusal(&response));
        };
        self.refresh_at = next_renew(ttl_ms);
        Ok(())
    }
}

impl Drop for Scope {
    fn drop(&mut self) {
        drop(self.renewal.take());
        let _ = self.request(ControlMethod::WindowClose {
            window_id: self.window,
            lease: self.lease.clone(),
        });
    }
}

fn next_renew(ttl_ms: u64) -> Instant {
    Instant::now() + Duration::from_millis(ttl_ms.clamp(1, 30_000) / 3)
}

pub(super) fn return_changed() -> ErrorLine {
    owner_error(
        "workbench_scope_changed",
        "The original window scope is no longer current. Reopen the project and select its indexes before searching again.",
    )
}

fn outside_read_scope() -> ErrorLine {
    owner_error(
        "workbench_search_out_of_scope",
        "The returned source is outside the live window grant.",
    )
}

fn scope_unavailable() -> ErrorLine {
    owner_error(
        "workbench_scope_unavailable",
        "The service did not admit the terminal's selected Workbench scope.",
    )
}

#[cfg(all(test, windows))]
#[tokio::test]
async fn console_paints_search_notice_and_sends_w2_before_the_held_read_replies()
-> anyhow::Result<()> {
    use super::PAGE_TITLES;
    use super::terminal::{Screen, before_read, plain_test_frame};
    use std::sync::{Arc, mpsc};
    let temp = tempfile::tempdir()?;
    let root = temp.path().join("control");
    let mut scope = Scope::fixture(root.clone(), Instant::now());
    scope.renewal = Some(
        LeaseRenewal::window(&root, scope.instance, scope.window, &scope.lease, 30_000).unwrap(),
    );
    let scope = Arc::new(scope);
    let call = scope.clone();
    let tick = scope.renewal.as_ref().unwrap().tick_handle();
    let (painted, notice) = mpsc::channel();
    crate::workbench::window::renewal_test::while_reading(
        &root,
        || {
            // The service has received the real request and still holds its reply.
            let frame: String = notice.try_recv().expect("notice painted before IPC");
            assert!(frame.contains("Searching…"));
            assert!(!frame.contains("Indexed passages"));
            tick();
        },
        move || {
            let pending = Screen::new(
                PAGE_TITLES.search,
                "Field notes",
                "Workbench",
                super::command_notice("/search relay"),
            );
            before_read(
                &pending,
                |screen| {
                    painted
                        .send(plain_test_frame(screen, "/search relay"))
                        .unwrap();
                    Ok(())
                },
                || call.search("relay", None),
            )?
        },
        move || drop(scope),
    )
    .await
}

#[cfg(all(test, windows))]
#[tokio::test]
async fn down_keeps_the_passage_list_visible_during_scope_check() -> anyhow::Result<()> {
    use super::PAGE_TITLES;
    use super::terminal::{Event, Input, Screen, plain_test_frame};
    use std::sync::{Arc, Mutex};

    let temp = tempfile::tempdir()?;
    let root = temp.path().join("control");
    let mut scope = Scope::fixture(root.clone(), Instant::now());
    scope.renewal = Some(
        LeaseRenewal::window(&root, scope.instance, scope.window, &scope.lease, 30_000).unwrap(),
    );
    let scope = Arc::new(scope);
    let call = scope.clone();
    let tick = scope.renewal.as_ref().unwrap().tick_handle();
    let list = Screen::new(
        PAGE_TITLES.search,
        "Field notes",
        "Indexed passages",
        "1. Power relay\n2. Relay timing",
    );
    let frame = Arc::new(Mutex::new(plain_test_frame(&list, "")));
    let screen = frame.clone();
    crate::workbench::window::renewal_test::while_reading(
        &root,
        || {
            // The service holds the scope request. The list must still be painted.
            let frame = frame.lock().unwrap();
            assert!(frame.contains("1. Power relay"));
            assert!(frame.contains("2. Relay timing"));
            assert!(!frame.contains("Checking project scope…"));
            tick();
        },
        move || {
            let pending = Screen::new(
                PAGE_TITLES.search,
                "Field notes",
                "Workbench",
                "Checking project scope…",
            );
            let event = Event::Key(Input::Down);
            assert!(event.checks_scope());
            event.before_scope_check(
                Some(&pending),
                |pending| {
                    *screen.lock().unwrap() = plain_test_frame(pending, "");
                    Ok(())
                },
                || call.tool("airk_status", call.selection_arguments.clone()),
            )?
        },
        move || drop(scope),
    )
    .await
}
