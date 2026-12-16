// SPDX-License-Identifier: Apache-2.0
//! Publish bounded provider diagnostics without forwarding credentials or terminal controls.
use airk_core::{
    service_events::workbench_lifecycle::{WorkbenchAgentFailure, WorkbenchAgentFailureReason},
    workbench_packet::redact_agent_diagnostic,
};
use std::path::Path;

type Reason = WorkbenchAgentFailureReason;

pub(super) struct Diagnostic {
    reason: Reason,
    message: String,
}

impl Diagnostic {
    pub fn read(raw: &str, reason: Option<Reason>) -> Option<Self> {
        let text = raw.trim();
        if text.is_empty() {
            return None;
        }
        Some(Self {
            reason: reason.unwrap_or_else(|| classify(text)),
            message: display(text, 1024),
        })
    }

    pub fn actionable(&self) -> bool {
        self.reason != Reason::AgentError
    }

    pub fn feedback(self, adapter: &str, cwd: &Path) -> WorkbenchAgentFailure {
        if self.reason == Reason::FolderTrust && adapter == "copilot" {
            let steps = super::copilot_trust::TrustSteps::new(
                super::copilot_trust::Shell::host(),
                cwd,
                false,
            );
            return WorkbenchAgentFailure {
                reason: self.reason,
                message: self.message,
                recovery: steps.recovery(),
                code: None,
                steps: steps.steps,
                command: steps.command,
            };
        }
        let folder = display(&cwd.display().to_string(), 1024);
        let terminal = format!("Run {adapter:?} in {folder}.");
        let recovery = match self.reason {
            Reason::FolderTrust => format!(
                "{terminal} Review the CLI's folder trust prompt and choose whether to trust this folder. Complete the choice in the CLI, then return to Workbench."
            ),
            Reason::Permission => format!(
                "{terminal} Read the permission request and decide in the CLI. For a new Workbench turn, review the selected edit mode and working folder."
            ),
            Reason::SignIn => super::auth::login_command(adapter).map_or_else(
                || format!(
                    "{terminal} Follow the agent's sign-in instructions, then return to Workbench."
                ),
                |command| format!(
                    "Run {command:?} in a terminal and complete the agent's sign-in, then return to Workbench."
                ),
            ),
            Reason::UsageLimit => {
                let command = match adapter {
                    "codex" => "codex, then /status",
                    "grok" => "grok usage",
                    "copilot" => "copilot, then /usage",
                    "agy" => "agy, then /usage",
                    _ => "claude, then /usage",
                };
                format!(
                    "Run {command} in a terminal and check when the limit resets before retrying."
                )
            }
            Reason::Configuration => {
                let command = match adapter {
                    "claude" => "claude doctor",
                    "codex" => "codex doctor",
                    "copilot" => "copilot config",
                    "grok" => "grok inspect",
                    _ => "agy, then /config",
                };
                format!(
                    "In {folder}, run {command} and address the reported setting before retrying."
                )
            }
            Reason::AgentError | Reason::ExitWithoutDiagnostic => format!(
                "{terminal} Review any startup prompt or error in that terminal before retrying."
            ),
        };
        WorkbenchAgentFailure {
            reason: self.reason,
            message: self.message,
            recovery,
            code: None,
            steps: Vec::new(),
            command: None,
        }
    }
}

fn classify(text: &str) -> Reason {
    let text = text.to_ascii_lowercase();
    let has = |words: &[&str]| words.iter().any(|word| text.contains(word));
    if has(&[
        "folder trust",
        "trust this folder",
        "trust the files",
        "workspace trust",
        "untrusted folder",
        "not a trusted directory",
        "not trusted",
    ]) {
        Reason::FolderTrust
    } else if has(&[
        "authentication",
        "unauthorized",
        "not signed in",
        "not logged in",
        "sign in",
        "login required",
        "credentials",
        "oauth",
        "account access",
        "account required",
    ]) {
        Reason::SignIn
    } else if has(&[
        "rate limit",
        "usage limit",
        "limit reached",
        "quota",
        "max_tokens",
        "max_turn_requests",
        "too many requests",
        "http 429",
        "capacity limit",
        "out of credits",
        "subscription limit",
    ]) {
        Reason::UsageLimit
    } else if has(&[
        "config",
        "settings",
        "unknown option",
        "unexpected argument",
        "invalid model",
        "unsupported model",
        "unknown model",
    ]) {
        Reason::Configuration
    } else if has(&["permission", "approval", "access denied"]) {
        Reason::Permission
    } else {
        Reason::AgentError
    }
}

pub(super) fn startup_timeout() -> Diagnostic {
    Diagnostic {
        reason: Reason::AgentError,
        message: "The agent did not get ready in time. Workbench did not send your message.".into(),
    }
}

pub(super) fn connection_closed() -> Diagnostic {
    Diagnostic {
        reason: Reason::ExitWithoutDiagnostic,
        message: "The agent connection closed before Workbench received a final turn result."
            .into(),
    }
}

pub(super) fn acknowledgement_timeout() -> Diagnostic {
    Diagnostic {
        reason: Reason::AgentError,
        message: "Workbench stopped the agent because it did not acknowledge the message in time."
            .into(),
    }
}

pub(super) fn without_diagnostic() -> Diagnostic {
    Diagnostic {
        reason: Reason::ExitWithoutDiagnostic,
        message: "The agent stopped responding without a diagnostic.".into(),
    }
}

pub(super) fn display(raw: &str, max_chars: usize) -> String {
    // Screen credentials before trimming the text for either surface.
    redact_agent_diagnostic(raw).chars()
        .filter(|c| !c.is_control() && !matches!(c, '\u{200b}'..='\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2060}'..='\u{206f}'))
        .take(max_chars)
        .collect()
}

pub(super) fn rpc_error(frame: &serde_json::Value) -> Option<Diagnostic> {
    let error = frame.get("error")?.as_object()?;
    Diagnostic::read(error.get("message")?.as_str()?, None)
}
