// SPDX-License-Identifier: Apache-2.0
//! Antigravity ACP uses a private session worker and the user's normal CLI profile.
use super::protocol::EditMode;
use serde_json::Value;
#[cfg(windows)]
use std::path::PathBuf;

pub(super) const DESTINATION: &str = "Google Antigravity subscription";
pub(super) const SIGN_IN: &str = "Sign in with agy acp --login in a terminal.";
#[cfg(windows)]
pub(super) const UNAVAILABLE: &str = "Antigravity's Windows tool and child limits are unverified. Sign in with agy acp --login in a terminal.";
#[cfg(any(target_os = "linux", target_os = "macos"))]
pub(super) const UNAVAILABLE: &str =
    "Antigravity tool and child limits are unverified. Sign in with agy acp --login in a terminal.";
pub(super) const EDIT_MODES: &[EditMode] = &[];

#[cfg(windows)]
pub(super) fn executable() -> Option<PathBuf> {
    use airk_process::user_folders::{KnownFolder, known_folder};
    let local = known_folder(KnownFolder::LocalAppData).ok()?;
    let path = local.join("agy/bin/agy.exe").canonicalize().ok()?;
    path.is_file().then_some(path)
}

pub(super) fn arguments() -> Vec<String> {
    [
        "acp",
        "--stdio",
        "--process-per-session",
        "--sandbox",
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
