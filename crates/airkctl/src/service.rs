// SPDX-License-Identifier: Apache-2.0
//! The I1 control client (split plan Option A): one framed control request
//! per call over `airk-ipc`, mapped to the I2 exit classes (contracts §3.4).
use crate::contract::{ErrorLine, ExitClass};
use airk_core::service::{ControlMethod, ControlResponse};
use std::path::Path;

/// The refusal `airk-ipc` raises when a `Health` answer names another
/// version, protocol or user.
const IDENTITY_REFUSAL: &str = "incompatible native service identity";
const REGISTRY_BUSY_GUIDANCE: &str =
    "AIRK is already handling other work. Wait for the current work to finish, then try again.";
pub(crate) const REGISTRY_OUTCOME_UNKNOWN: &str = "registry_response_unknown_retry_with_key";

/// Send one control request to the service owning `runtime_dir`.
pub fn request(
    runtime_dir: &Path,
    method: ControlMethod,
    version: &str,
) -> Result<ControlResponse, ErrorLine> {
    request_fenced(runtime_dir, method, version, None)
}

/// Send one control request that the service answers only while its instance
/// is `expected_instance` (otherwise `service_instance_changed`).
pub fn request_fenced(
    runtime_dir: &Path,
    method: ControlMethod,
    version: &str,
    expected_instance: Option<airk_core::identity::Incarnation>,
) -> Result<ControlResponse, ErrorLine> {
    request_fenced_until(runtime_dir, method, version, expected_instance, None)
}

pub(crate) fn request_fenced_until(
    runtime_dir: &Path,
    method: ControlMethod,
    version: &str,
    expected_instance: Option<airk_core::identity::Incarnation>,
    deadline: Option<std::time::Instant>,
) -> Result<ControlResponse, ErrorLine> {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|error| {
            ErrorLine::new(
                ExitClass::Internal,
                "internal",
                false,
                &format!("async runtime: {error}"),
            )
        })?;
    runtime
        .block_on(async {
            match deadline {
                Some(until) => {
                    airk_ipc::control::request_once_before(
                        runtime_dir,
                        method,
                        version,
                        expected_instance,
                        until.into(),
                    )
                    .await
                }
                None => {
                    airk_ipc::control::request_once(runtime_dir, method, version, expected_instance)
                        .await
                }
            }
        })
        .map_err(|error| {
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
        })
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
    use airk_core::catalog_management::CatalogRevisionChanged;
    let mut line = match response {
        ControlResponse::Retry(airk_core::service::ManagementRetry {
            code,
            retry_after_ms,
        }) => {
            let message = if code == "registry_busy" {
                REGISTRY_BUSY_GUIDANCE
            } else {
                code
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
        ControlResponse::Failure { code } if code == CatalogRevisionChanged::CODE => {
            ErrorLine::new(
                ExitClass::Refused,
                code,
                false,
                CatalogRevisionChanged::REFRESH_MESSAGE,
            )
        }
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
