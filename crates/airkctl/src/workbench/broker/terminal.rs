// SPDX-License-Identifier: Apache-2.0
//! In-process terminal ownership. The foreground chat owns confirmation and rendering.
use super::{Broker, GrantedScope, WindowAuthority};
use crate::contract::{
    ErrorLine, ExitClass,
    workbench_owner::{WorkbenchOwnerKind, WorkbenchOwnerOutcome, WorkbenchOwnerRequest},
};
use airk_core::{
    identity::{Incarnation, Sha256Digest},
    service::{
        ControlMethod, ControlResponse, ToolResponseMode, ToolSelection, WindowLease,
        WindowScopeSelection,
    },
};
use serde_json::{Map, Value};
use std::{io::IsTerminal, path::PathBuf};

/// One foreground console holds the W4 lease and launches its Workbench host.
/// All credentials remain inside this native owner.
pub struct TerminalWorkbenchOwner {
    root: PathBuf,
    instance: Incarnation,
    id: Incarnation,
    lease: WindowLease,
    generation: u64,
    scope: Option<GrantedScope>,
    broker: Broker,
}

impl TerminalWorkbenchOwner {
    pub fn open(selection: WindowScopeSelection) -> Result<Self, ErrorLine> {
        if !std::io::stdin().is_terminal() {
            return Err(unavailable(
                "Workbench owner requires an interactive terminal.",
            ));
        }
        Self::open_scoped(selection, "Workbench terminal")
    }

    #[cfg(windows)]
    pub(crate) fn open_case(selection: WindowScopeSelection) -> Result<Self, ErrorLine> {
        Self::open_scoped(selection, "Workbench case witness")
    }

    fn open_scoped(selection: WindowScopeSelection, label: &str) -> Result<Self, ErrorLine> {
        let crate::install::Discovery::Verified(installation) = crate::install::discover() else {
            return Err(unavailable(
                "Workbench owner requires a verified native service.",
            ));
        };
        let root = PathBuf::from(&installation.record.locations.state);
        let instance =
            match crate::service::request(&root, ControlMethod::Health, env!("CARGO_PKG_VERSION"))?
            {
                ControlResponse::Health { observation } => observation.instance,
                other => return Err(crate::service::refusal(&other)),
            };
        let (id, lease) = match crate::service::request_fenced(
            &root,
            ControlMethod::WindowOpen {
                label: label.into(),
                owner_pid: std::process::id(),
            },
            env!("CARGO_PKG_VERSION"),
            Some(instance),
        )? {
            ControlResponse::WindowOpened {
                service_instance,
                window_id,
                lease,
                ..
            } if service_instance == instance => (window_id, lease),
            other => return Err(crate::service::refusal(&other)),
        };
        let mut owner = Self {
            root,
            instance,
            id,
            lease,
            generation: 0,
            scope: None,
            broker: Broker::default(),
        };
        owner.select_scope(selection)?;
        Ok(owner)
    }

    pub fn select_scope(
        &mut self,
        selection: WindowScopeSelection,
    ) -> Result<Sha256Digest, ErrorLine> {
        match self.native(ControlMethod::WindowScopeGrant {
            window_id: self.id,
            lease: self.lease.clone(),
            selection: selection.clone(),
        })? {
            ControlResponse::WindowScopeGranted {
                scope_identity,
                catalog_revision,
                ..
            } if catalog_revision == selection.expected_catalog_revision => {
                self.generation = self.generation.wrapping_add(1);
                self.scope = Some(GrantedScope {
                    selection,
                    identity: scope_identity,
                });
                Ok(scope_identity)
            }
            reply => Err(crate::service::refusal(&reply)),
        }
    }

    #[cfg(windows)]
    pub(crate) fn case_credentials(&self) -> (Incarnation, Incarnation, WindowLease) {
        (self.instance, self.id, self.lease.clone())
    }

    pub fn scope_identity(&self) -> Option<Sha256Digest> {
        self.scope.as_ref().map(|scope| scope.identity)
    }

    /// Obtain evidence and the complete selection observation under this W4 grant.
    pub fn read(
        &self,
        tool: String,
        arguments: Map<String, Value>,
    ) -> Result<ControlResponse, ErrorLine> {
        if !matches!(
            airk_core::tool_names::operation(&tool),
            "search"
                | "find_code"
                | "related_code"
                | "help"
                | "trail_query"
                | "read_work"
                | "read_document"
        ) {
            return Err(unavailable(
                "This operation does not use the Workbench read route.",
            ));
        }
        self.native(ControlMethod::ToolsCall {
            tool,
            arguments,
            selection: ToolSelection::Window {
                window_id: self.id,
                lease: self.lease.clone(),
            },
            response_mode: ToolResponseMode::Full,
            usage_client: airk_core::usage::ClientFamily::Workbench,
            read_attempt: None,
        })
    }

    /// Call from the console owner after its visible confirmation for a claim.
    pub fn request(&mut self, request: WorkbenchOwnerRequest) -> WorkbenchOwnerOutcome {
        if !std::io::stdin().is_terminal() {
            self.broker.close();
            return super::refused("workbench_owner_unverified");
        }
        let authority = WindowAuthority {
            instance: self.instance,
            window_id: self.id,
            lease: &self.lease,
            epoch: 0,
            generation: self.generation,
            scope: self.scope.as_ref(),
            root: Some(&self.root),
            request: None,
        };
        self.broker.request(
            &authority,
            WorkbenchOwnerKind::TerminalConsole,
            request,
            || std::io::stdin().is_terminal(),
        )
    }

    /// Renew W1 and advance the active Workbench owner lease together.
    pub fn renew(&mut self) -> Result<WorkbenchOwnerOutcome, ErrorLine> {
        match self.native(ControlMethod::WindowRenew {
            connection_class: None,
            window_id: self.id,
            lease: self.lease.clone(),
        }) {
            Ok(ControlResponse::WindowRenewed { .. }) => {
                Ok(self.request(WorkbenchOwnerRequest::RenewOwner {}))
            }
            other => {
                self.broker.close();
                self.scope = None;
                Err(match other {
                    Ok(reply) => crate::service::refusal(&reply),
                    Err(error) => error,
                })
            }
        }
    }

    fn native(&self, method: ControlMethod) -> Result<ControlResponse, ErrorLine> {
        crate::service::request_fenced(
            &self.root,
            method,
            env!("CARGO_PKG_VERSION"),
            Some(self.instance),
        )
    }
}

impl Drop for TerminalWorkbenchOwner {
    fn drop(&mut self) {
        self.broker.close();
        let _ = self.native(ControlMethod::WindowClose {
            window_id: self.id,
            lease: self.lease.clone(),
        });
    }
}

fn unavailable(message: &str) -> ErrorLine {
    ErrorLine::new(
        ExitClass::Refused,
        "workbench_terminal_owner_unavailable",
        false,
        message,
    )
}
