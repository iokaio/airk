// SPDX-License-Identifier: Apache-2.0
//! The Windows Full-access Grok ACP launch.
use super::protocol::EditMode;

pub(super) const DESTINATION: &str = "Grok subscription";
pub(super) const SIGN_IN: &str = "Sign in with grok login in a terminal.";
#[cfg(windows)]
pub(super) const LIMITS: &str = "Full access only. Grok ACP cannot verify a restricted permission mode. Workbench child controls are unavailable.";
#[cfg(not(windows))]
pub(super) const LIMITS: &str = "Grok Workbench turns are supported on Windows only.";
#[cfg(windows)]
pub(super) const EDIT_MODES: &[EditMode] = &[EditMode::FullAccess];
#[cfg(not(windows))]
pub(super) const EDIT_MODES: &[EditMode] = &[];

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
