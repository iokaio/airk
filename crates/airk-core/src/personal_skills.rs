// SPDX-License-Identifier: Apache-2.0
//! Reviewed installation of the shipped skills into a client's personal
//! folder: requests, states and results. The operation itself is
//! `airk_ipc::personal_skills`; its contract is beside it.
//!
//! No request can name a path. A client and `shared` select one of the known
//! folders.
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use std::{fmt, str::FromStr};

/// A client whose personal skill folder its vendor documents.
#[derive(
    Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Deserialize, Serialize, JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum SkillClient {
    Codex,
    Claude,
    Vscode,
    Copilot,
    Grok,
    Antigravity,
}

impl SkillClient {
    pub const ALL: [Self; 6] = [
        Self::Codex,
        Self::Claude,
        Self::Vscode,
        Self::Copilot,
        Self::Grok,
        Self::Antigravity,
    ];

    /// The name that commands and requests use.
    pub const fn id(self) -> &'static str {
        match self {
            Self::Codex => "codex",
            Self::Claude => "claude",
            Self::Vscode => "vscode",
            Self::Copilot => "copilot",
            Self::Grok => "grok",
            Self::Antigravity => "antigravity",
        }
    }

    /// The name that a person reads.
    pub const fn label(self) -> &'static str {
        match self {
            Self::Codex => "Codex",
            Self::Claude => "Claude Code",
            Self::Vscode => "VS Code",
            Self::Copilot => "Copilot CLI",
            Self::Grok => "Grok CLI",
            Self::Antigravity => "Antigravity CLI",
        }
    }
}

impl FromStr for SkillClient {
    type Err = SkillRefusal;

    fn from_str(text: &str) -> Result<Self, SkillRefusal> {
        Self::ALL
            .into_iter()
            .find(|client| client.id() == text)
            .ok_or_else(|| {
                SkillRefusal::new(
                    "skill_client_unknown",
                    "AIRK knows no personal skill folder for this client.",
                )
            })
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum SkillAction {
    Install,
    Update,
    Remove,
}

/// Which skills an operation covers. For an update or a removal, `all` and
/// `recommended` cover only skills that AIRK installed in this folder.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize, JsonSchema)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum SkillSelection {
    // Serde refuses an unknown member only in a variant with braces.
    All {},
    Recommended {},
    Names { names: Vec<String> },
}

/// One known folder.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SkillFolder {
    pub client: SkillClient,
    /// `~/.agents/skills` instead of the client's own folder.
    #[serde(default)]
    pub shared: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SkillOperation {
    pub client: SkillClient,
    #[serde(default)]
    pub shared: bool,
    pub action: SkillAction,
    pub selection: SkillSelection,
}

impl SkillOperation {
    pub const fn folder(&self) -> SkillFolder {
        SkillFolder {
            client: self.client,
            shared: self.shared,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SkillApply {
    pub client: SkillClient,
    #[serde(default)]
    pub shared: bool,
    pub action: SkillAction,
    pub selection: SkillSelection,
    /// The identity of the review that the user approved.
    pub request_id: String,
    /// The client's name, for a removal.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub confirm: Option<String>,
}

impl SkillApply {
    pub fn new(operation: SkillOperation, request_id: String, confirm: Option<String>) -> Self {
        let SkillOperation {
            client,
            shared,
            action,
            selection,
        } = operation;
        Self {
            client,
            shared,
            action,
            selection,
            request_id,
            confirm,
        }
    }

    pub fn operation(&self) -> SkillOperation {
        SkillOperation {
            client: self.client,
            shared: self.shared,
            action: self.action,
            selection: self.selection.clone(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SkillCompare {
    pub client: SkillClient,
    #[serde(default)]
    pub shared: bool,
    pub name: String,
}

/// What stands in the folder under one skill's name.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum SkillState {
    Missing,
    /// The files equal this release.
    Current,
    /// AIRK's own unchanged copy, with other files than this release.
    Older,
    /// AIRK's own copy, which someone changed.
    Modified,
    /// Something that AIRK did not install.
    Conflicting,
    /// Something that AIRK does not judge or change; see the reason.
    Unsupported,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum SkillReason {
    /// The entry is a link or another redirection.
    Linked,
    /// The entry could not be read completely.
    Unreadable,
    /// Another account can change the folder or a file in it.
    WritableByOthers,
    /// The entry is not a folder.
    NotAFolder,
    /// AIRK has no receipt for this folder.
    NoReceipt,
    /// The receipt exists and cannot be read, so it proves nothing.
    ReceiptUnreadable,
    /// A later AIRK installed this copy.
    NewerRelease,
    /// AIRK installed it, and this release has no skill of this name.
    NotInRelease,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum SkillFileState {
    Changed,
    Missing,
    Extra,
}

/// A file that differs from AIRK's receipt, or from the release when there is
/// no receipt.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SkillFileRow {
    /// Relative to the skill's folder, with `/`.
    pub path: String,
    pub state: SkillFileState,
}

/// Which of two copies with one name the client uses.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum SkillPrecedence {
    This,
    Other,
    Unknown,
}

/// The same skill name in another folder that this client reads.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SkillOtherCopy {
    pub path: String,
    pub wins: SkillPrecedence,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SkillRow {
    pub name: String,
    pub recommended: bool,
    pub state: SkillState,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<SkillReason>,
    /// An unchanged copy that AIRK installed. Only such a copy can be updated
    /// or removed.
    pub managed: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub installed_release: Option<String>,
    pub files: Vec<SkillFileRow>,
    pub other_copies: Vec<SkillOtherCopy>,
}

/// Why the folder is where it is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize, JsonSchema)]
pub enum SkillFolderSource {
    #[serde(rename = "default")]
    Default,
    #[serde(rename = "CLAUDE_CONFIG_DIR")]
    ClaudeConfigDir,
    #[serde(rename = "COPILOT_HOME")]
    CopilotHome,
}

/// The folder of one inventory, review or result.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SkillDestination {
    pub client: SkillClient,
    pub shared: bool,
    pub path: String,
    pub chosen_by: SkillFolderSource,
    pub exists: bool,
    /// The known clients that read this folder. Others may read it too.
    pub readers: Vec<SkillClient>,
    /// Other folders that this client reads and that AIRK did not look into,
    /// because another account can change them or a link leads there.
    pub not_checked: Vec<String>,
}

/// Whether AIRK knows one of the three facts about an installed skill.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum SkillFact {
    Verified,
    /// Something must be looked at first.
    NeedsReview,
    /// AIRK cannot see it. The user checks it in the client.
    NotObserved,
}

/// Three separate facts. Files on the disk prove neither of the others.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SkillChecks {
    pub files: SkillFact,
    pub client_discovery: SkillFact,
    pub verified_read: SkillFact,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SkillInventory {
    pub release: String,
    pub destination: SkillDestination,
    pub skills: Vec<SkillRow>,
    /// An AIRK program of this account is changing skills now. A path in
    /// `left_behind` can then be the one that it is using.
    pub running: bool,
    /// Staging folders that a run left when it stopped or could not clear up.
    /// They can hold copies of skills that AIRK moved there, and AIRK does not
    /// touch them again. A path goes away when nothing stands there.
    pub left_behind: Vec<String>,
    pub checks: SkillChecks,
}

/// What a review would do with one selected skill.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum SkillPlan {
    Install,
    Update,
    Remove,
    /// The skill already has the requested state.
    Unchanged,
    /// The skill does not have the requested state and is left alone.
    Kept,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SkillChange {
    pub plan: SkillPlan,
    pub skill: SkillRow,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SkillPlanCounts {
    pub install: usize,
    pub update: usize,
    pub remove: usize,
    pub unchanged: usize,
    pub kept: usize,
}

/// The exact proposal. Computing it writes nothing.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SkillReview {
    pub request_id: String,
    pub expires_at_unix_ms: u64,
    pub action: SkillAction,
    pub release: String,
    pub destination: SkillDestination,
    pub changes: Vec<SkillChange>,
    pub counts: SkillPlanCounts,
    /// What the user must type for a removal.
    pub confirm: Option<String>,
    /// As in the inventory.
    pub left_behind: Vec<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum SkillOutcome {
    Installed,
    Updated,
    Removed,
    Unchanged,
    Kept,
    Failed,
    /// Not attempted, because an earlier skill failed or the session ended.
    Pending,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SkillOutcomeRow {
    /// Read from the disk after the change.
    pub outcome: SkillOutcome,
    /// Why the skill failed. A skill that did change can have one too, when
    /// the disk did not confirm that the change is durable.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<SkillRefusal>,
    /// Read from the disk after the change.
    pub skill: SkillRow,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SkillOutcomeCounts {
    pub installed: usize,
    pub updated: usize,
    pub removed: usize,
    pub unchanged: usize,
    pub kept: usize,
    pub failed: usize,
    pub pending: usize,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SkillResult {
    pub action: SkillAction,
    pub release: String,
    pub destination: SkillDestination,
    pub results: Vec<SkillOutcomeRow>,
    pub counts: SkillOutcomeCounts,
    /// Every selected skill has the requested state, and none failed.
    pub complete: bool,
    /// As in the inventory.
    pub left_behind: Vec<String>,
    pub checks: SkillChecks,
}

/// One file of a comparison. A text is absent when the file is missing, too
/// large for a skill or not text, and when `omitted` says so.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SkillComparedFile {
    pub path: String,
    pub release_text: Option<String>,
    pub local_text: Option<String>,
    /// A text was left out because the comparison reached its size limit.
    pub omitted: bool,
    /// Absent when both files are equal.
    pub state: Option<SkillFileState>,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SkillComparison {
    pub release: String,
    pub destination: SkillDestination,
    pub skill: SkillRow,
    /// Empty when the entry cannot be compared; the skill's reason says why.
    pub files: Vec<SkillComparedFile>,
}

/// Why nothing was done. The code is stable, the message is not.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SkillRefusal {
    pub code: String,
    pub message: String,
    /// The same request may succeed later without a change.
    pub retryable: bool,
}

impl SkillRefusal {
    pub fn new(code: &str, message: impl Into<String>) -> Self {
        Self {
            code: code.into(),
            message: message.into(),
            retryable: false,
        }
    }

    pub fn retryable(mut self) -> Self {
        self.retryable = true;
        self
    }

    /// The caller asked for something that this command cannot mean, rather
    /// than something that the disk does not allow now.
    pub fn is_usage(&self) -> bool {
        matches!(
            self.code.as_str(),
            "skill_name_invalid"
                | "skill_name_unknown"
                | "skill_client_unknown"
                | "skill_selection_invalid"
                | "skill_shared_unsupported"
                | "invalid_request_id"
        )
    }
}

impl fmt::Display for SkillRefusal {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for SkillRefusal {}
