// SPDX-License-Identifier: Apache-2.0
//! Passive executable discovery shared by the Workbench picker and Admin.
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

/// The Workbench adapters in picker order.
pub const ADAPTERS: [&str; 5] = ["claude", "copilot", "grok", "agy", "codex"];

#[derive(Debug, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct WorkbenchClientInstallation {
    pub adapter_id: String,
    pub executable: String,
}

#[derive(Debug, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct WorkbenchClientInventory {
    pub clients: Vec<WorkbenchClientInstallation>,
}

/// Observe installation only. This does not invoke the executable or read its account.
pub fn installed(locate: impl Fn(&str) -> Option<PathBuf>) -> WorkbenchClientInventory {
    let clients = ADAPTERS
        .into_iter()
        .filter_map(|adapter| {
            Some(WorkbenchClientInstallation {
                adapter_id: adapter.to_owned(),
                executable: locate(adapter)?.into_os_string().into_string().ok()?,
            })
        })
        .collect();
    WorkbenchClientInventory { clients }
}

/// Windows folder classes resolved by the caller using the native process token.
#[derive(Clone, Copy)]
pub enum ClientFolder {
    Profile,
    Local,
    Roaming,
}

pub fn windows_executable(
    adapter: &str,
    locate: impl Fn(ClientFolder, &str) -> Option<PathBuf>,
) -> Option<PathBuf> {
    use ClientFolder::{Local, Profile, Roaming};
    let candidates: &[(ClientFolder, &str)] = match adapter {
        "claude" => &[
            (
                Roaming,
                "npm/node_modules/@anthropic-ai/claude-code/bin/claude.exe",
            ),
            (Profile, ".local/bin/claude.exe"),
        ],
        "copilot" => &[(
            Roaming,
            "npm/node_modules/@github/copilot/node_modules/@github/copilot-win32-x64/copilot.exe",
        )],
        "codex" => &[
            (Local, "Programs/OpenAI/Codex/bin/codex.exe"),
            (
                Roaming,
                "npm/node_modules/@openai/codex/node_modules/@openai/codex-win32-x64/vendor/x86_64-pc-windows-msvc/bin/codex.exe",
            ),
            (
                Roaming,
                "npm/node_modules/@openai/codex/vendor/x86_64-pc-windows-msvc/bin/codex.exe",
            ),
            (Profile, ".codex/packages/standalone/current/bin/codex.exe"),
        ],
        "gemini" => &[(Roaming, "npm/node_modules/@google/gemini-cli/dist/index.js")],
        "grok" => &[(Profile, ".grok/bin/grok.exe")],
        "agy" => &[(Local, "agy/bin/agy.exe")],
        _ => return None,
    };
    candidates
        .iter()
        .find_map(|&(folder, relative)| locate(folder, relative))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn installation_roster_preserves_all_supported_ids_in_order() {
        let observed = installed(|id| Some(PathBuf::from(format!("/fixture/{id}"))));
        assert_eq!(
            serde_json::to_value(observed).unwrap(),
            serde_json::json!({"clients": [
                {"adapter_id":"claude","executable":"/fixture/claude"},
                {"adapter_id":"copilot","executable":"/fixture/copilot"},
                {"adapter_id":"grok","executable":"/fixture/grok"},
                {"adapter_id":"agy","executable":"/fixture/agy"},
                {"adapter_id":"codex","executable":"/fixture/codex"}
            ]})
        );
        assert!(installed(|_| None).clients.is_empty());
    }

    #[test]
    fn windows_codex_uses_standard_install_before_the_standalone_pointer() {
        let standard = "Programs/OpenAI/Codex/bin/codex.exe";
        let standalone = ".codex/packages/standalone/current/bin/codex.exe";
        assert_eq!(
            windows_executable("codex", |folder, relative| match (folder, relative) {
                (ClientFolder::Local, path) if path == standard => Some(PathBuf::from("standard")),
                (ClientFolder::Profile, path) if path == standalone =>
                    Some(PathBuf::from("standalone")),
                _ => None,
            }),
            Some(PathBuf::from("standard")),
        );
        assert_eq!(
            windows_executable("codex", |folder, relative| {
                (matches!(folder, ClientFolder::Profile) && relative == standalone)
                    .then(|| PathBuf::from("standalone"))
            }),
            Some(PathBuf::from("standalone")),
        );
    }
}
