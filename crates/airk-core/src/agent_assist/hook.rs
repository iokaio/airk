// SPDX-License-Identifier: Apache-2.0
//! The neutral hook event and reply (`airk.agent.hook/1`): what a client
//! adapter (`airk hook <client> <event>`) sends the service for one client
//! hook event, and what the service answers. Client field names never reach
//! the service; each adapter translates its client's input into this form and
//! the reply back into its client's output. Contract: `CONTRACT.md` decision A4.
pub use super::prompt::intent;
pub use super::prompt::{
    PreparedPrompt, PromptClues, PromptDetector, extract_prompt, extract_prompt_with_detectors,
    prepare_prompt,
};
use super::receipt::CommandResultExtension;
use serde::{Deserialize, Serialize};
mod evidence;
pub mod failure_link;
pub use evidence::{
    EvidenceCandidate, EvidenceSource, IndexedObservation, IndexedRevision, ToolEvidence,
};

pub const HOOK_SCHEMA: &str = "airk.agent.hook/1";
/// Bytes of context one addition after a tool may carry (about 400 tokens).
pub const MAX_TOOL_ADDITION_BYTES: usize = 1_600;
/// Paths one event may name; more are cut, never silently: the count is kept.
pub const MAX_EVENT_PATHS: usize = 32;
/// Upper bound on line fingerprints in one hook request.
pub const MAX_OBSERVED_LINES: usize = 256;

/// Fingerprints contain no file text. A CR before LF belongs to the line ending.
pub fn line_sha256(line: &str) -> String {
    use sha2::{Digest, Sha256};
    format!(
        "{:x}",
        Sha256::digest(line.strip_suffix('\r').unwrap_or(line).as_bytes())
    )
}
/// Bytes of one identifier or path field.
pub const MAX_FIELD_BYTES: usize = 4_096;

/// The clients with an adapter. `Copilot` is GitHub Copilot's CLI and its VS Code agent, which share
/// one hook runtime and one user hook configuration (decision A4, amended for Phase 6).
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

impl HookClient {
    pub fn parse(name: &str) -> Option<Self> {
        match name {
            "claude-code" => Some(Self::ClaudeCode),
            "codex" => Some(Self::Codex),
            "copilot" => Some(Self::Copilot),
            _ => None,
        }
    }
    pub fn name(self) -> &'static str {
        match self {
            Self::ClaudeCode => "claude-code",
            Self::Codex => "codex",
            Self::Copilot => "copilot",
        }
    }
    /// The client's name in the settings' `map.clientCap.*`.
    pub fn family(self) -> &'static str {
        match self {
            Self::ClaudeCode => "claude",
            Self::Codex => "codex",
            Self::Copilot => "copilot",
        }
    }
}

/// Why a session (re)started; `Compact` means the conversation was just summarized.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StartSource {
    Startup,
    Resume,
    Clear,
    Compact,
    Other,
}

/// What a tool did, as far as AIRK cares.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ToolKind {
    /// The tool changed the named files.
    Edit,
    /// The tool read the named files.
    Read,
    /// The tool searched; the named paths are what it returned, when the client says.
    Search,
    /// Anything else, including running tests or commands.
    Other,
}

/// The six events of section 6.10, plus the end of a session.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum HookEventKind {
    SessionStart {
        source: StartSource,
    },
    SubagentStart {
        agent_type: Option<String>,
    },
    UserPromptSubmit {
        /// Identifiers and paths the adapter found in the prompt (never the prompt text); used only
        /// when `hooks.prompt.useNames` is on (decision A14).
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        names: Vec<String>,
        #[serde(default, skip_serializing_if = "PromptClues::is_empty")]
        clues: PromptClues,
    },
    PreToolUse {
        tool: ToolKind,
        paths: Vec<String>,
    },
    PostToolUse {
        tool: ToolKind,
        paths: Vec<String>,
    },
    PreCompact,
    SessionEnd,
}

/// A filename or inclusive one-based range actually returned by a successful read or search.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Observation {
    pub path: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub first_line: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_line: Option<u32>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub line_sha256: Vec<String>,
}

impl Observation {
    pub fn valid(&self) -> bool {
        !self.path.is_empty()
            && self.path.len() <= MAX_FIELD_BYTES
            && !self.path.chars().any(char::is_control)
            && match (self.first_line, self.last_line) {
                (None, None) => self.line_sha256.is_empty(),
                (Some(first), Some(last)) => {
                    first > 0
                        && first <= last
                        && self.line_sha256.len() <= MAX_OBSERVED_LINES
                        && self.line_sha256.len() as u64 == u64::from(last - first) + 1
                        && self.line_sha256.iter().all(|digest| {
                            digest.len() == 64
                                && digest
                                    .bytes()
                                    .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
                        })
                }
                _ => false,
            }
    }
}

/// One client hook event, in neutral form.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct HookEvent {
    pub schema: String,
    pub client: HookClient,
    /// The client's session identifier.
    pub session: String,
    /// The sub-agent identifier, when the event comes from inside a sub-agent.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub agent: Option<String>,
    /// The client's working folder, absolute.
    pub cwd: String,
    pub event: HookEventKind,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub observations: Vec<Observation>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tool_evidence: Option<ToolEvidence>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub failure_link: Option<failure_link::FailureLinkEvidence>,
    /// A parsed command result, independent of the read/search observations.
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "CommandResultExtension::deserialize_present"
    )]
    pub command_result: Option<CommandResultExtension>,
    /// The settings profile the session runs under (`AIRK_ASSIST_PROFILE`; decision A14).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub profile: Option<String>,
}

/// The service's answer: text to add to the agent's context, or nothing.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct HookReply {
    pub schema: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub add: Option<String>,
    /// Why nothing was added, or what was: a short code for logs and `airk agents sessions`.
    pub reason: HookReason,
    /// The settings that produced the reply (decision A14).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub settings: Option<SettingsStamp>,
}

/// Which settings were in force: the profile (empty for none), their digest and the trace label.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SettingsStamp {
    pub profile: String,
    pub digest: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub label: String,
}

impl SettingsStamp {
    pub fn of(resolved: &super::settings::Resolved) -> Self {
        Self {
            profile: resolved.profile.clone(),
            digest: resolved.digest.clone(),
            label: resolved.settings.trace_label.clone(),
        }
    }
}

/// Most prompt names one event carries, and the longest.
pub const MAX_PROMPT_NAMES: usize = 32;
pub const MAX_PROMPT_NAME_BYTES: usize = 128;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum HookReason {
    Added,
    NotIndexed,
    Silenced,
    NothingToAdd,
    AlreadySupplied,
    BudgetSpent,
    Observed,
    Ended,
    Failed,
    /// The event or the fact is switched off in the settings.
    Disabled,
    /// The addition was not ready by its deadline and was dropped.
    Late,
    /// Shadow mode: the addition was worked out and traced, not added.
    Shadow,
}

impl HookReply {
    pub fn nothing(reason: HookReason) -> Self {
        Self {
            schema: HOOK_SCHEMA.into(),
            add: None,
            reason,
            settings: None,
        }
    }
    pub fn added(text: String) -> Self {
        Self {
            schema: HOOK_SCHEMA.into(),
            add: Some(text),
            reason: HookReason::Added,
            settings: None,
        }
    }
}

impl HookEvent {
    /// Bound and check an event before the service acts on it.
    pub fn validate(&self) -> anyhow::Result<()> {
        anyhow::ensure!(
            self.schema == HOOK_SCHEMA,
            "hook event schema must be {HOOK_SCHEMA}"
        );
        for field in [Some(&self.session), self.agent.as_ref(), Some(&self.cwd)]
            .into_iter()
            .flatten()
        {
            anyhow::ensure!(
                !field.is_empty() && field.len() <= MAX_FIELD_BYTES,
                "hook event field out of bounds"
            );
            anyhow::ensure!(!field.contains('\0'), "hook event field contains NUL");
        }
        if !self.observations.is_empty() {
            anyhow::ensure!(
                matches!(
                    self.event,
                    HookEventKind::PostToolUse {
                        tool: ToolKind::Read | ToolKind::Search,
                        ..
                    }
                ) && self.observations.len() <= MAX_EVENT_PATHS
                    && self.observations.iter().all(Observation::valid)
                    && self
                        .observations
                        .iter()
                        .map(|o| o.line_sha256.len())
                        .sum::<usize>()
                        <= MAX_OBSERVED_LINES,
                "invalid hook observations"
            );
        }
        if let Some(command_result) = &self.command_result {
            anyhow::ensure!(
                matches!(
                    self.event,
                    HookEventKind::PostToolUse {
                        tool: ToolKind::Other,
                        ..
                    }
                ) && command_result.validate().is_ok(),
                "invalid hook command result"
            );
        }
        if let Some(evidence) = &self.failure_link {
            anyhow::ensure!(evidence.valid(&self.event), "invalid failure link evidence");
        }
        if let Some(evidence) = &self.tool_evidence {
            anyhow::ensure!(
                matches!(self.event, HookEventKind::PostToolUse { tool, .. }
                    if evidence.valid(self.client, tool, &self.observations)),
                "invalid hook tool evidence"
            );
        }
        if let Some(profile) = &self.profile {
            anyhow::ensure!(
                !profile.is_empty()
                    && profile.len() <= 64
                    && profile
                        .chars()
                        .all(|c| c.is_ascii_alphanumeric() || "._-".contains(c)),
                "hook event profile must be 1 to 64 letters, digits, '.', '_' or '-'"
            );
        }
        if let HookEventKind::UserPromptSubmit { names, clues } = &self.event {
            anyhow::ensure!(clues.valid(), "hook event prompt clues are invalid");
            anyhow::ensure!(
                names.len() <= MAX_PROMPT_NAMES,
                "hook event names too many prompt names"
            );
            for name in names {
                anyhow::ensure!(
                    super::prompt::code_name(name),
                    "hook event prompt name out of bounds"
                );
            }
        }
        if let HookEventKind::PreToolUse { paths, .. } | HookEventKind::PostToolUse { paths, .. } =
            &self.event
        {
            anyhow::ensure!(
                paths.len() <= MAX_EVENT_PATHS,
                "hook event names too many paths"
            );
            for path in paths {
                anyhow::ensure!(
                    !path.is_empty() && path.len() <= MAX_FIELD_BYTES && !path.contains('\0'),
                    "hook event path out of bounds"
                );
            }
        }
        Ok(())
    }
}
