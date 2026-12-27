// SPDX-License-Identifier: Apache-2.0
//! `airk service stop|restart` (U85; split step 3b.1e-3): M19 keyed by a
//! fresh `RequestEpoch` key, then wait for the reported process to exit;
//! a restart then starts the installed service (`crate::start`).
use crate::contract::{ErrorLine, ExitClass};
use airk_core::{
    identity::Incarnation,
    service::{ControlMethod, ControlResponse, RequestKey},
    service_lifecycle::{LifecycleAction, LifecycleRecord},
};
use std::{path::Path, time::Duration};

/// How long a stopping service has to exit after it accepted the request:
/// the service's worst stop (about 60.25 s; airk-service
/// `service_runtime::stop_budget`, which tests this bound) with margin.
pub const EXIT: Duration = Duration::from_secs(90);

/// An accepted request whose process has exited.
pub struct Stopped {
    pub accepted: ControlResponse,
    pub record: LifecycleRecord,
    pub instance: Incarnation,
}

fn unknown(code: &str, message: impl Into<String>) -> ErrorLine {
    ErrorLine::new(ExitClass::OutcomeUnknown, code, false, &message.into())
}

/// Stop the service owning `control` (or drain it for a restart) and wait for
/// its process to exit.
pub fn stop(control: &Path, version: &str, action: LifecycleAction) -> Result<Stopped, ErrorLine> {
    stop_target(control, version, action, None, None)
}

/// As [`stop`], for one instance: another one that answers now is refused
/// (`service_instance_changed`) and keeps running.
pub(crate) fn stop_instance(
    control: &Path,
    version: &str,
    action: LifecycleAction,
    expected: Option<Incarnation>,
) -> Result<Stopped, ErrorLine> {
    stop_target(control, version, action, expected, None)
}

pub(crate) fn stop_portable(
    package: &airk_ipc::portable::Package,
    version: &str,
) -> Result<Stopped, ErrorLine> {
    let control = package
        .existing_control()
        .map_err(|error| {
            ErrorLine::new(
                ExitClass::Refused,
                "portable_storage_unverified",
                false,
                &format!("{error:#}"),
            )
        })?
        .ok_or_else(|| {
            ErrorLine::new(
                ExitClass::ServiceMissing,
                "service_unavailable",
                false,
                "The extracted AIRK service is stopped.",
            )
        })?;
    let _transition = package.lock_transition().map_err(|error| {
        ErrorLine::new(
            ExitClass::Refused,
            "portable_transition_in_progress",
            false,
            &format!("{error:#}"),
        )
    })?;
    let stopped = stop_target(
        &control,
        version,
        LifecycleAction::Stop,
        None,
        Some(package.service_digest()),
    )?;
    #[cfg(unix)]
    if !airk_ipc::endpoint::retire_endpoint_namespace(&control).map_err(|error| {
        ErrorLine::new(
            ExitClass::Refused,
            "portable_endpoint_retirement_incomplete",
            false,
            &format!("AIRK stopped. Its runtime socket directory could not be retired: {error:#}"),
        )
    })? {
        return Err(ErrorLine::new(
            ExitClass::Refused,
            "portable_endpoint_retirement_incomplete",
            false,
            "AIRK stopped. Runtime endpoint cleanup is incomplete.",
        ));
    }
    Ok(stopped)
}

fn stop_target(
    control: &Path,
    version: &str,
    action: LifecycleAction,
    expected_instance: Option<Incarnation>,
    expected_image: Option<airk_core::identity::Sha256Digest>,
) -> Result<Stopped, ErrorLine> {
    let health = if expected_image.is_some() {
        crate::service::request_runtime()?
            .block_on(airk_ipc::control::observe_health(control, version, None))
            .map_err(crate::service::request_error)?
    } else {
        crate::service::request(control, ControlMethod::Health, version)?
    };
    let instance = match health {
        ControlResponse::Health { observation } => {
            if expected_image
                .is_some_and(|digest| digest.to_string() != observation.executable_sha256)
            {
                return Err(ErrorLine::new(
                    ExitClass::Refused,
                    "portable_service_conflict",
                    false,
                    "The package control endpoint belongs to another AIRK image.",
                ));
            }
            observation.instance
        }
        other => return Err(crate::service::refusal(&other)),
    };
    if expected_instance.is_some_and(|expected| expected != instance) {
        return Err(crate::service::instance_changed());
    }
    let (namespace, epoch) = match crate::service::request_fenced(
        control,
        ControlMethod::RequestEpoch,
        version,
        Some(instance),
    )? {
        ControlResponse::RequestEpoch { namespace, epoch } => (namespace, epoch),
        other => return Err(crate::service::refusal(&other)),
    };
    let mut nonce = [0u8; 16];
    getrandom::fill(&mut nonce).map_err(|error| {
        ErrorLine::new(
            ExitClass::Internal,
            "internal",
            false,
            &format!("request nonce: {error}"),
        )
    })?;
    let caller = airk_ipc::endpoint::caller_identity().map_err(|error| {
        ErrorLine::new(
            ExitClass::Internal,
            "internal",
            false,
            &format!("caller identity: {error:#}"),
        )
    })?;
    let method = ControlMethod::Lifecycle {
        action,
        caller,
        key: RequestKey {
            namespace,
            epoch,
            nonce: Incarnation::from_bytes(nonce),
        },
    };
    let accepted = match crate::service::request_fenced(control, method, version, Some(instance)) {
        Ok(response) => response,
        // The request may have been recorded before the transport failed.
        Err(line) if line.class == ExitClass::Internal => {
            return Err(unknown("service_request_outcome_unknown", line.message));
        }
        Err(line) => return Err(line),
    };
    let ControlResponse::LifecycleAccepted {
        record, process_id, ..
    } = &accepted
    else {
        return Err(crate::service::refusal(&accepted));
    };
    let record = record.clone();
    match airk_process::detached::wait_for_exit(*process_id, EXIT) {
        Ok(true) => Ok(Stopped {
            accepted,
            record,
            instance,
        }),
        Ok(false) => Err(unknown(
            "lifecycle_exit_unobserved",
            format!(
                "The AIRK service accepted the request but did not exit within {} seconds.",
                EXIT.as_secs()
            ),
        )),
        Err(error) => Err(unknown(
            "lifecycle_exit_unobserved",
            format!("process {process_id}: {error}"),
        )),
    }
}
