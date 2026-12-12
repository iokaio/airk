// SPDX-License-Identifier: Apache-2.0
//! Antigravity ACP uses a private session worker and the user's normal CLI profile.
use super::protocol::EditMode;
use serde_json::Value;
use std::time::Duration;

// Windows 1.5.21 recorded token-cache refresh warnings through 11.3 s of
// session/new and was cut off by the 15 s admission budget. See the
// Antigravity single live read attempt and startup timing in the Workbench ledger.
pub(super) const STARTUP_LIMIT: Duration = Duration::from_secs(45);
pub(super) const STARTUP_TIMEOUT: &str = "workbench_antigravity_startup_timeout";
pub(super) const STARTUP_TIMEOUT_MESSAGE: &str = "Antigravity did not finish starting within 45 seconds. Workbench did not send your message. Run agy in the working folder to check startup, then preview and send again.";

pub(super) const DESTINATION: &str = "Google Antigravity subscription";
pub(super) const SIGN_IN: &str = "Sign in with agy acp --login in a terminal.";
#[cfg(windows)]
pub(super) const LIMITS: &str = "Full access only. Antigravity ACP can edit without approval. Workbench child controls are unavailable.";
#[cfg(not(windows))]
pub(super) const LIMITS: &str = "Antigravity Workbench turns are supported on Windows only.";
#[cfg(windows)]
pub(super) const EDIT_MODES: &[EditMode] = &[EditMode::FullAccess];
#[cfg(not(windows))]
pub(super) const EDIT_MODES: &[EditMode] = &[];

pub(super) fn arguments() -> Vec<String> {
    [
        "acp",
        "--stdio",
        "--process-per-session",
        "--dangerously-skip-permissions",
        "--disable-telemetry",
        "--include-default-customizations=false",
    ]
    .map(str::to_owned)
    .into()
}

pub(super) fn expected_mode(mode: EditMode) -> Option<&'static str> {
    match mode {
        EditMode::FullAccess => None,
        EditMode::Automatic => Some("accept-edits"),
        EditMode::AskBeforeEditing => Some("default"),
        EditMode::ReadOnly => Some("plan"),
    }
}

pub(super) fn signed_in_session(session: &Value) -> bool {
    session["_meta"]["antigravity"]["tier"]["id"]
        .as_str()
        .is_some_and(|id| !id.is_empty())
}
