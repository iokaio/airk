// SPDX-License-Identifier: Apache-2.0
//! Grok's private ACP launch. The installed Windows client has not witnessed an effective edit mode.
use super::protocol::EditMode;

pub(super) const DESTINATION: &str = "Grok subscription";
pub(super) const SIGN_IN: &str = "Sign in with grok login in a terminal.";
pub(super) const UNAVAILABLE: &str = "Grok has no verified ACP edit mode.";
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
