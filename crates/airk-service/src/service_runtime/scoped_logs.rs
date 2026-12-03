// SPDX-License-Identifier: Apache-2.0
//! One bounded project log read under the explicit owner project or the native Admin grant.
use airk_core::{
    scoped_reads::SelectionScopeRef,
    service::{ControlResponse, WindowScopeSelection},
    service_logs::ScopedLogRequest,
};
use airk_store::service::registry::{ServiceRegistry, is_read_contention};
use std::{
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

pub(super) async fn read_selected(
    state: Option<std::sync::Arc<super::State>>,
    request: ScopedLogRequest,
    selection: WindowScopeSelection,
    grant: SelectionScopeRef,
    context: airk_mcp::read_attempt::ReadAttemptContext,
) -> ControlResponse {
    let Some(state) = state else {
        return Refusal::OutsideScope.response();
    };
    if super::source_delivery::retain_selection(&state, &context, grant).is_err() {
        return Refusal::OutsideScope.response();
    }
    read(
        state.control_root.clone(),
        request,
        Some((selection, grant)),
    )
    .await
}

pub(super) async fn read(
    control: PathBuf,
    request: ScopedLogRequest,
    grant: Option<(WindowScopeSelection, SelectionScopeRef)>,
) -> ControlResponse {
    if request.validate().is_err() {
        return failure("diagnostic_log_limit_invalid");
    }
    tokio::task::spawn_blocking(move || {
        let operation = || {
            admit(&control, request, grant.as_ref())?;
            let page = airk_host::service_logs::scoped_recent(&control, request)
                .map_err(|_| Refusal::Unavailable)?;
            admit(&control, request, grant.as_ref())?;
            Ok(ControlResponse::ScopedLogs { page })
        };
        operation().unwrap_or_else(Refusal::response)
    })
    .await
    .unwrap_or_else(|_| failure("diagnostic_logs_unavailable"))
}

fn admit(
    control: &Path,
    request: ScopedLogRequest,
    grant: Option<&(WindowScopeSelection, SelectionScopeRef)>,
) -> std::result::Result<(), Refusal> {
    // The retry hint is for positively identified lock contention only.
    let deadline = Instant::now() + Duration::from_millis(250);
    let admitted = ServiceRegistry::with_saved_before(control, Some(deadline), None, |registry| {
        if !registry.is_registered(request.project)? {
            return Ok(false);
        }
        let Some((selection, grant)) = grant else {
            return Ok(true);
        };
        let observed =
            super::scope_grant::observe_selection(registry, selection, Some(request.project))?;
        Ok(observed == Ok((grant.scope_identity, grant.catalog_revision)))
    });
    match admitted {
        Ok(true) => Ok(()),
        Err(error) if is_read_contention(&error) => Err(Refusal::Busy),
        _ => Err(Refusal::OutsideScope),
    }
}

enum Refusal {
    Busy,
    OutsideScope,
    Unavailable,
}

impl Refusal {
    fn response(self) -> ControlResponse {
        match self {
            Self::Busy => ControlResponse::registry_busy(),
            Self::OutsideScope => failure("scoped_read_unavailable"),
            Self::Unavailable => failure("diagnostic_logs_unavailable"),
        }
    }
}

fn failure(code: &str) -> ControlResponse {
    ControlResponse::Failure { code: code.into() }
}
