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
    let home = PathBuf::from(std::env::var_os("USERPROFILE")?);
    if !home.is_absolute() {
        return None;
    }
    let path = home.join(".grok/bin/grok.exe").canonicalize().ok()?;
    path.is_file().then_some(path)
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
