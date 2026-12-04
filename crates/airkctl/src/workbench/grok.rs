// SPDX-License-Identifier: Apache-2.0
//! Grok's private ACP launch. The installed Windows client has not witnessed an effective edit mode.
use super::protocol::EditMode;
#[cfg(windows)]
use std::path::PathBuf;

pub(super) const DESTINATION: &str = "Grok subscription";
pub(super) const SIGN_IN: &str = "Sign in with grok login in a terminal.";
pub(super) const UNAVAILABLE: &str =
    "Grok has no verified ACP edit mode. Sign in with grok login in a terminal.";
pub(super) const EDIT_MODES: &[EditMode] = &[];

#[cfg(windows)]
pub(super) fn executable() -> Option<PathBuf> {
    super::client_folders::executable(
        airk_process::user_folders::KnownFolder::Profile,
        ".grok/bin/grok.exe",
    )
}

pub(super) fn arguments() -> Vec<String> {
    [
        "--no-auto-update",
        "--no-subagents",
        "--no-memory",
        "--disable-web-search",
        "agent",
        "--no-leader",
        "stdio",
    ]
    .map(str::to_owned)
    .into()
}
