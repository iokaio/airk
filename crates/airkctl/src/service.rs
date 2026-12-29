// SPDX-License-Identifier: Apache-2.0
//! The I1 control client (split plan Option A): one framed control request
//! per call over `airk-ipc`, mapped to the I2 exit classes (contracts §3.4).
use crate::contract::{ErrorLine, ExitClass};
use crate::install::Recorded;
use airk_core::{
    identity::Incarnation,
    service::{ControlMethod, ControlResponse},
};
use airk_ipc::install_reader::BoundService;
use std::path::{Path, PathBuf};

/// The refusal `airk-ipc` raises when a `Health` answer names another
/// version, protocol or user.
const IDENTITY_REFUSAL: &str = "incompatible native service identity";
const REGISTRY_BUSY_GUIDANCE: &str =
    "AIRK is already handling other work. Wait for the current work to finish, then try again.";
pub(crate) const REGISTRY_OUTCOME_UNKNOWN: &str = "registry_response_unknown_retry_with_key";

/// Send one control request to the service owning `runtime_dir`.
pub fn request<'a>(
    runtime_dir: impl Into<Target<'a>>,
    method: ControlMethod,
    version: &str,
) -> Result<ControlResponse, ErrorLine> {
    request_fenced(runtime_dir, method, version, None)
}

/// Send one control request that the service answers only while its instance
/// is `expected_instance` (otherwise `service_instance_changed`).
pub fn request_fenced<'a>(
    runtime_dir: impl Into<Target<'a>>,
    method: ControlMethod,
    version: &str,
    expected_instance: Option<Incarnation>,
) -> Result<ControlResponse, ErrorLine> {
    request_fenced_until(runtime_dir, method, version, expected_instance, None)
}

pub(crate) fn request_fenced_until<'a>(
    runtime_dir: impl Into<Target<'a>>,
    method: ControlMethod,
    version: &str,
    expected_instance: Option<Incarnation>,
    deadline: Option<std::time::Instant>,
) -> Result<ControlResponse, ErrorLine> {
    let Target { root, instance } = runtime_dir.into();
    let expected_instance = match (instance, expected_instance) {
        (Some(bound), Some(expected)) if bound != expected => return Err(instance_changed()),
        (bound, expected) => bound.or(expected),
    };
    request_runtime()?
        .block_on(async {
            match deadline {
                Some(until) => {
                    airk_ipc::control::request_once_before(
                        root,
                        method,
                        version,
                        expected_instance,
                        until.into(),
                    )
                    .await
                }
                None => {
                    airk_ipc::control::request_once(root, method, version, expected_instance).await
                }
            }
        })
        .map_err(request_error)
}

/// How often a relayed read looks for its cancellation.
const CANCELLATION_POLL: std::time::Duration = std::time::Duration::from_millis(25);

/// Send one evidence read, or return `None` once `cancelled` holds. Dropping
/// the exchange closes its connection, and the service ends the read.
pub(crate) fn request_cancellable<'a>(
    runtime_dir: impl Into<Target<'a>>,
    method: ControlMethod,
    version: &str,
    expected_instance: Option<Incarnation>,
    cancelled: &dyn Fn() -> bool,
) -> Result<Option<ControlResponse>, ErrorLine> {
    let Target { root, instance } = runtime_dir.into();
    let expected_instance = instance.or(expected_instance);
    request_runtime()?.block_on(async {
        let exchange = airk_ipc::control::request_once(root, method, version, expected_instance);
        tokio::pin!(exchange);
        loop {
            if cancelled() {
                return Ok(None);
            }
            tokio::select! {
                reply = &mut exchange => return reply.map(Some).map_err(request_error),
                () = tokio::time::sleep(CANCELLATION_POLL) => {}
            }
        }
    })
}

/// Where one command sends its requests: a control folder and, when the
/// command chose the installed service, the one instance it may talk to.
#[derive(Clone, Copy, Debug)]
pub struct Target<'a> {
    root: &'a Path,
    instance: Option<Incarnation>,
}

impl<'a> From<&'a Path> for Target<'a> {
    fn from(root: &'a Path) -> Self {
        Self {
            root,
            instance: None,
        }
    }
}

impl<'a> From<&'a PathBuf> for Target<'a> {
    fn from(root: &'a PathBuf) -> Self {
        root.as_path().into()
    }
}

impl<'a> From<&'a ServiceControl> for Target<'a> {
    fn from(control: &'a ServiceControl) -> Self {
        Self {
            root: &control.root,
            instance: control.instance,
        }
    }
}

/// An owned [`Target`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct ServiceControl {
    root: PathBuf,
    instance: Option<Incarnation>,
}

impl ServiceControl {
    /// A control folder the caller named. No install record describes it, so
    /// its requests rest on the endpoint's user, version and protocol checks.
    pub(crate) fn explicit(root: PathBuf) -> Self {
        Self {
            root,
            instance: None,
        }
    }

    /// The control folder whose running `instance` the caller already observed.
    pub(crate) fn observed(root: PathBuf, instance: Incarnation) -> Self {
        Self {
            root,
            instance: Some(instance),
        }
    }

    pub(crate) async fn owner_observation_before(
        &self,
        method: ControlMethod,
        version: &str,
        until: tokio::time::Instant,
    ) -> Option<ControlResponse> {
        airk_ipc::control::request_once_before(&self.root, method, version, self.instance, until)
            .await
            .ok()
    }

    pub(crate) fn instance(&self) -> Option<Incarnation> {
        self.instance
    }
}

impl From<BoundService> for ServiceControl {
    fn from(bound: BoundService) -> Self {
        Self {
            root: bound.control().to_owned(),
            instance: Some(bound.instance()),
        }
    }
}

pub(crate) fn instance_changed() -> ErrorLine {
    refusal(&ControlResponse::Failure {
        code: "service_instance_changed".into(),
    })
}

/// The running service does not report the recorded installation.
pub(crate) fn record_mismatch() -> ErrorLine {
    ErrorLine::new(
        ExitClass::IncompatiblePair,
        "pair_mismatch",
        false,
        "The running AIRK service does not match this installation's record. Run `airk doctor` to check the installation.",
    )
}

/// Bind one command to the recorded service: `Health`, compared with the
/// record before any other request. A failure is a refusal.
pub(crate) fn bind(
    recorded: &Recorded,
    version: &str,
    until: Option<std::time::Instant>,
) -> Result<ServiceControl, ErrorLine> {
    let response = request_runtime()?
        .block_on(async {
            let health = recorded.health(version);
            match until {
                Some(until) => tokio::time::timeout_at(until.into(), health).await?,
                None => health.await,
            }
        })
        .map_err(request_error)?;
    let ControlResponse::Health { observation } = &response else {
        return Err(refusal(&response));
    };
    recorded
        .bind(observation)
        .map(Into::into)
        .ok_or_else(record_mismatch)
}

pub(crate) fn request_runtime() -> Result<tokio::runtime::Runtime, ErrorLine> {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|error| {
            ErrorLine::new(
                ExitClass::Internal,
                "internal",
                false,
                &format!("async runtime: {error}"),
            )
        })
}

pub(crate) fn request_error(error: anyhow::Error) -> ErrorLine {
    if error
        .chain()
        .any(|cause| cause.to_string() == IDENTITY_REFUSAL)
    {
        return ErrorLine::new(
            ExitClass::IncompatiblePair,
            "service_rebind_required",
            false,
            "The AIRK service is another version, protocol or user than this airk.",
        );
    }
    use std::io::ErrorKind;
    match error.chain().find_map(|cause| {
        cause
            .downcast_ref::<std::io::Error>()
            .map(std::io::Error::kind)
    }) {
        Some(ErrorKind::NotFound | ErrorKind::ConnectionRefused) => ErrorLine::new(
            ExitClass::ServiceMissing,
            "service_unavailable",
            true,
            "The AIRK service is not running for this runtime directory.",
        ),
        Some(
            ErrorKind::UnexpectedEof
            | ErrorKind::BrokenPipe
            | ErrorKind::ConnectionReset
            | ErrorKind::ConnectionAborted
            | ErrorKind::NotConnected,
        ) => ErrorLine::new(
            ExitClass::ServiceMissing,
            "service_channel_disconnected",
            true,
            "The AIRK service connection closed before it answered.",
        ),
        _ => ErrorLine::new(
            ExitClass::Internal,
            "service_transport",
            false,
            &format!("The AIRK service request failed: {error:#}"),
        ),
    }
}

/// The I2 error line for an answer that is not the expected success: a typed
/// failure, an incompatible protocol, or an unexpected response. The complete
/// native response is kept.
pub fn refusal(response: &ControlResponse) -> ErrorLine {
    if response.carries_private_transport_secret() {
        return ErrorLine::new(
            ExitClass::Internal,
            "console_private_response_forbidden",
            false,
            "Unexpected private native response was refused.",
        );
    }
    use airk_core::{
        catalog_management::CatalogRevisionChanged,
        service_resources::{PROJECT_RESTART_BACKOFF, PROJECT_RESTART_BACKOFF_MESSAGE},
    };
    let mut line = match response {
        ControlResponse::Retry(airk_core::service::ManagementRetry {
            code,
            retry_after_ms,
        }) => {
            let message = match code.as_str() {
                "registry_busy" => REGISTRY_BUSY_GUIDANCE,
                "selection_busy" | "publication_busy" | "catalog_clock_pending" => {
                    "The service is busy. Try again soon."
                }
                PROJECT_RESTART_BACKOFF => PROJECT_RESTART_BACKOFF_MESSAGE,
                _ => {
                    airk_core::catalog_management::catalog_read_retry_message(code).unwrap_or(code)
                }
            };
            let mut line = ErrorLine::new(ExitClass::Refused, code, true, message);
            line.retry_after_ms = Some(retry_after_ms.get());
            line
        }
        ControlResponse::CatalogIndexNameConflict { code, index_id } => ErrorLine::new(
            ExitClass::Refused,
            code,
            false,
            &format!("Index name is already used by {index_id}."),
        ),
        ControlResponse::Failure { code } if code == REGISTRY_OUTCOME_UNKNOWN => ErrorLine::new(
            ExitClass::OutcomeUnknown,
            code,
            false,
            "The registry did not confirm the request outcome.",
        ),
        ControlResponse::Failure { code }
            if code == "catalog_admission_pending" || code == "catalog_clock_pending" =>
        {
            let message = if code == "catalog_admission_pending" {
                airk_core::catalog_management::CATALOG_SAVE_READ_MESSAGE
            } else {
                "The service is busy. Try again soon."
            };
            ErrorLine::new(ExitClass::Refused, code, true, message)
        }
        ControlResponse::Failure { code } if code == CatalogRevisionChanged::CODE => {
            ErrorLine::new(
                ExitClass::Refused,
                code,
                true,
                CatalogRevisionChanged::REFRESH_MESSAGE,
            )
        }
        ControlResponse::Failure { code } if code == PROJECT_RESTART_BACKOFF => ErrorLine::new(
            ExitClass::Refused,
            code,
            false,
            PROJECT_RESTART_BACKOFF_MESSAGE,
        ),
        ControlResponse::Failure { code } if code == "not_yet_served" => ErrorLine::new(
            ExitClass::UnsupportedCapability,
            code,
            false,
            "This command is not served by this AIRK Service version.",
        ),
        ControlResponse::Failure { code } => ErrorLine::new(
            ExitClass::Refused,
            code,
            code == "registry_busy" || code == "runtime_upgrade_in_progress",
            if code == "registry_busy" {
                REGISTRY_BUSY_GUIDANCE
            } else {
                code
            },
        ),
        ControlResponse::Incompatible { protocol } => ErrorLine::new(
            ExitClass::IncompatiblePair,
            "service_protocol_incompatible",
            false,
            &format!(
                "The AIRK service speaks control protocol {protocol}; airk speaks {}.",
                airk_core::service::PROTOCOL_VERSION
            ),
        ),
        _ => ErrorLine::new(
            ExitClass::Internal,
            "unexpected_response",
            false,
            "The AIRK service answered with an unexpected response.",
        ),
    };
    line.native = serde_json::to_value(response).ok();
    line
}
