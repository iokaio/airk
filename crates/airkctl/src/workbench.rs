// SPDX-License-Identifier: Apache-2.0
//! Temporary Workbench owner process and private provider transports.
use clap::Subcommand;

pub(crate) const HELP_CHAT_SKILL: &str = "Help chat";

#[cfg(any(windows, target_os = "linux", target_os = "macos"))]
mod acp;
#[cfg(any(windows, target_os = "linux", target_os = "macos"))]
mod agent_feedback;
#[cfg(any(windows, target_os = "linux", target_os = "macos"))]
mod antigravity;
#[cfg(any(windows, target_os = "linux", target_os = "macos"))]
mod auth;
#[cfg(any(windows, target_os = "linux", target_os = "macos"))]
pub(crate) mod broker;
#[cfg(any(windows, target_os = "linux", target_os = "macos"))]
mod children;
#[cfg(any(windows, target_os = "linux", target_os = "macos"))]
mod claims;
#[cfg(any(windows, target_os = "linux", target_os = "macos"))]
mod claude;
#[cfg(windows)]
mod client_folders;
#[cfg(any(windows, target_os = "linux", target_os = "macos"))]
mod evidence_mcp;
#[cfg(all(windows, debug_assertions, feature = "test-support"))]
mod i4_observation;
#[cfg(all(windows, debug_assertions, feature = "test-support"))]
pub use claude::{bind_i4_console_fixture_vendor, capture_i4_console_live_acp};
#[cfg(any(windows, target_os = "linux", target_os = "macos"))]
mod codex;
#[cfg(any(windows, target_os = "linux", target_os = "macos"))]
mod copilot_trust;
#[cfg(any(windows, target_os = "linux", target_os = "macos"))]
mod grok;
#[cfg(any(windows, target_os = "linux", target_os = "macos"))]
mod host;
#[cfg(any(windows, target_os = "linux", target_os = "macos"))]
mod native;
#[cfg(all(test, windows))]
pub(crate) use host::{
    feedback_bridge_fixture, feedback_issue_pid, fixture_process_handle, native_handles,
    require_handles_signalled_until,
};
#[cfg(any(windows, target_os = "linux", target_os = "macos"))]
mod permission_material;
#[cfg(any(windows, target_os = "linux", target_os = "macos"))]
pub(crate) mod permissions;
#[cfg(any(windows, target_os = "linux", target_os = "macos"))]
mod preview;
#[cfg(any(windows, target_os = "linux", target_os = "macos"))]
mod protocol;
#[cfg(any(windows, target_os = "linux", target_os = "macos"))]
#[allow(
    dead_code,
    reason = "No owner starts a recorder now. T03c deletes it with the agent host"
)]
mod recording;
#[cfg(any(windows, target_os = "linux", target_os = "macos"))]
pub(crate) mod window;

#[cfg(any(windows, target_os = "linux", target_os = "macos"))]
pub(crate) fn owner_refusal_message(code: &str) -> &str {
    match code {
        airk_core::workbench_admission::PUBLICATION_UNVERIFIED => {
            "Could not confirm the selected indexes are current. Try again."
        }
        broker::PROTOCOL => "The Workbench owner sent an invalid or uncorrelated reply.",
        airk_core::workbench_admission::SEND_CLAIM_EXPIRED => {
            "This Send expired before it started. Preview again."
        }
        "workbench_send_stopped" => {
            "Stopped before the message was sent. Preview it again to send it."
        }
        broker::BUSY => "The Workbench service is busy. Try again.",
        broker::CAPACITY => "The Workbench owner reached its admission limit.",
        codex::IMPORT_TIMEOUT => codex::IMPORT_MESSAGE,
        antigravity::STARTUP_TIMEOUT => antigravity::STARTUP_TIMEOUT_MESSAGE,
        acp::STARTUP_UNAVAILABLE => {
            "The selected client closed before completing its startup handshake."
        }
        acp::COPILOT_FOLDER_TRUST_REQUIRED => {
            "Run copilot once in the working folder and choose \"Yes, and remember this folder for future sessions\"."
        }
        acp::COPILOT_STARTUP_ACCESS_UNVERIFIED => {
            "Run copilot once in the working folder, choose \"Yes, and remember this folder for future sessions\" and sign in if Copilot asks."
        }
        claude::CHILDREN_UNAVAILABLE => {
            "Claude Code cannot start Workbench sub-agents in this release. Turn off Allow sub-agents, or use Copilot."
        }
        "recording_peer_proof_unavailable" => {
            "Agents cannot start from AIRK Workbench on this computer because its Linux kernel is too old. Linux 6.5 or newer is needed. Search, evidence and records still work. Your draft is kept. On WSL, run wsl --update in Windows."
        }
        evidence_mcp::UNAVAILABLE => {
            "Could not establish the private AIRK tools connection for this turn."
        }
        "workbench_codex_startup_unavailable" => {
            "Codex did not finish starting. Check the CLI before sending again."
        }
        auth::NOT_SIGNED_IN => {
            "The selected client is not signed in. Use its login command in the client list."
        }
        auth::AUTH_UNAVAILABLE => "Could not verify sign-in for the selected client.",
        "workbench_help_read_only_unavailable" => {
            "The selected client could not verify the Help-only tool policy."
        }
        "workbench_help_api_key_required" => {
            "Claude Help chat requires an Anthropic API key. API usage may be billed."
        }
        "workbench_help_scope_refused" => {
            "Help chat requires a fresh read-only turn without project context."
        }
        _ => code,
    }
}

#[cfg(all(windows, feature = "test-support"))]
mod standalone_canary;

/// The processes AIRK starts itself.
#[derive(Subcommand)]
#[command(disable_help_subcommand = true)]
pub(crate) enum Command {
    /// The private owner of agent turns, over inherited pipes.
    OwnerStdio,
    ChildMcp,
    EvidenceMcp,
}

#[cfg(any(windows, target_os = "linux", target_os = "macos"))]
pub(crate) fn skill_executable(agent: &str) -> Option<std::path::PathBuf> {
    claude::configured_executable(agent)
}

#[cfg(not(any(windows, target_os = "linux", target_os = "macos")))]
pub(crate) fn skill_executable(_: &str) -> Option<std::path::PathBuf> {
    None
}

#[cfg(any(windows, target_os = "linux", target_os = "macos"))]
pub(crate) fn open() -> u8 {
    host::open()
}

#[cfg(not(any(windows, target_os = "linux", target_os = "macos")))]
pub(crate) fn open() -> u8 {
    // No platform capability is advertised before the native owner is qualified.
    5
}
