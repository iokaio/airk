// SPDX-License-Identifier: Apache-2.0
//! The terminal's physical owner holds a native W4 selection.

use super::{ErrorLine, SelectedScopeObservation, VERSION, owner_error};
use crate::workbench::broker::WindowAuthority;
use crate::workbench::window::GrantedScope;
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
    renew_at: Instant,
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
            renew_at,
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
    ) -> Result<Self, ErrorLine> {
        let health = crate::service::request(&root, ControlMethod::Health, VERSION)?;
        let ControlResponse::Health { observation } = health else {
            return Err(crate::service::refusal(&health));
        };
        let clock = observation.catalog_clock.ok_or_else(scope_unavailable)?;
        let instance = observation.instance;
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
                ("index_ids".into(), serde_json::json!(indexes)),
                ("member_availability".into(), "report".into()),
            ]),
            renew_at: next_renew(ttl_ms),
        };
        let selection = WindowScopeSelection {
            namespace: clock.namespace,
            expected_catalog_revision: clock.revision,
            index_ids: indexes,
            project_ids: vec![project],
        };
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
        Ok(scope)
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

    pub fn search(
        &self,
        query: &str,
        cursor: Option<String>,
    ) -> Result<ControlResponse, ErrorLine> {
        // Explicit selectors request ranked, provenance-bearing rows for singleton windows too.
        let mut arguments = self.selection_arguments.clone();
        arguments.insert("query".into(), Value::String(query.to_owned()));
        if let Some(cursor) = cursor {
            arguments.insert("cursor".into(), Value::String(cursor));
        }
        self.tool("airk_search", arguments)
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

    pub fn renewal_due(&self) -> bool {
        Instant::now() >= self.renew_at
    }

    pub fn renew(&mut self) -> Result<(), ErrorLine> {
        if Instant::now() < self.renew_at {
            return Ok(());
        }
        let response = self.request(ControlMethod::WindowRenew {
            window_id: self.window,
            lease: self.lease.clone(),
        })?;
        let ControlResponse::WindowRenewed { ttl_ms } = response else {
            return Err(crate::service::refusal(&response));
        };
        self.renew_at = next_renew(ttl_ms);
        Ok(())
    }
}

impl Drop for Scope {
    fn drop(&mut self) {
        let _ = self.request(ControlMethod::WindowClose {
            window_id: self.window,
            lease: self.lease.clone(),
        });
    }
}

fn next_renew(ttl_ms: u64) -> Instant {
    Instant::now() + Duration::from_millis(ttl_ms.clamp(1, 30_000) / 3)
}

fn scope_unavailable() -> ErrorLine {
    owner_error(
        "workbench_scope_unavailable",
        "The service did not admit the terminal's selected Workbench scope.",
    )
}
