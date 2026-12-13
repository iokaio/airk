// SPDX-License-Identifier: Apache-2.0
//! Shared Workbench adapter admission data.

use crate::workbench_admission::EditMode;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AgentPlatform {
    Windows,
    Linux,
    Macos,
    Other,
}

impl AgentPlatform {
    pub fn current() -> Self {
        match std::env::consts::OS {
            "windows" => Self::Windows,
            "linux" => Self::Linux,
            "macos" => Self::Macos,
            _ => Self::Other,
        }
    }
}

/// Modes enforced by the adapter for the selected platform.
pub fn admitted_modes(id: &str, platform: AgentPlatform) -> &'static [EditMode] {
    use EditMode::{AskBeforeEditing, Automatic, FullAccess, ReadOnly};

    match (id, platform) {
        ("claude" | "codex", _) => &[FullAccess, Automatic, AskBeforeEditing, ReadOnly],
        ("copilot", _) => &[FullAccess, AskBeforeEditing, ReadOnly],
        ("grok" | "agy", AgentPlatform::Windows) => &[FullAccess],
        _ => &[],
    }
}
