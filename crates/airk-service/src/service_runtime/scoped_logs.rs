// SPDX-License-Identifier: Apache-2.0
//! One bounded log read of a registered folder for its owner.
use airk_core::{service::ControlResponse, service_logs::ScopedLogRequest};
use airk_store::service::registry::{ServiceRegistry, is_read_contention};
use std::{
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

pub(super) async fn read(control: PathBuf, request: ScopedLogRequest) -> ControlResponse {
    if request.validate().is_err() {
        return failure("diagnostic_log_limit_invalid");
    }
    tokio::task::spawn_blocking(move || {
        let operation = || {
            admit(&control, request)?;
            let page = airk_host::service_logs::scoped_recent(&control, request)
                .map_err(|_| Refusal::Unavailable)?;
            admit(&control, request)?;
            Ok(ControlResponse::ScopedLogs { page })
        };
        operation().unwrap_or_else(Refusal::response)
    })
    .await
    .unwrap_or_else(|_| failure("diagnostic_logs_unavailable"))
}

fn admit(control: &Path, request: ScopedLogRequest) -> std::result::Result<(), Refusal> {
    // The retry hint is for positively identified lock contention only.
    let deadline = Instant::now() + Duration::from_millis(250);
    let admitted = ServiceRegistry::with_saved_before(control, Some(deadline), None, |registry| {
        registry.is_registered(request.project)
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
