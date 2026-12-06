// SPDX-License-Identifier: Apache-2.0
//! Antigravity ACP uses a private session worker and the user's normal CLI profile.
use super::protocol::EditMode;
use serde_json::Value;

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
