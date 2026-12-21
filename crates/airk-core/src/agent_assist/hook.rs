// SPDX-License-Identifier: Apache-2.0
//! The agent programs whose configuration an older AIRK may have added hooks to.
use serde::{Deserialize, Serialize};

/// `Copilot` is GitHub Copilot's CLI and its VS Code agent, which share one user
/// hook configuration.
#[derive(
    Clone,
    Copy,
    Debug,
    PartialEq,
    Eq,
    PartialOrd,
    Ord,
    Hash,
    Serialize,
    Deserialize,
    schemars::JsonSchema,
)]
#[serde(rename_all = "kebab-case")]
pub enum HookClient {
    ClaudeCode,
    Codex,
    Copilot,
}
