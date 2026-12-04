// SPDX-License-Identifier: Apache-2.0
//! Temporary Workbench owner process and private provider transports.
use airk_core::{
    index_catalog::QueryProjectId,
    workbench_records::{RetentionMode, WorkbenchId, reads::WorkReadClass},
};
use clap::Subcommand;
use std::io::Write;

pub(crate) const HELP_CHAT_SKILL: &str = "Help chat";

#[cfg(any(windows, target_os = "linux", target_os = "macos"))]
mod acp;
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
#[cfg(all(windows, debug_assertions, feature = "test-support"))]
mod i4_observation;
#[cfg(all(windows, debug_assertions, feature = "test-support"))]
pub use claude::bind_i4_console_fixture_vendor;
#[cfg(any(windows, target_os = "linux", target_os = "macos"))]
mod codex;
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
pub(crate) mod permissions;
#[cfg(any(windows, target_os = "linux", target_os = "macos"))]
mod preview;
#[cfg(any(windows, target_os = "linux", target_os = "macos"))]
mod protocol;
#[cfg(any(windows, target_os = "linux", target_os = "macos"))]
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
        broker::BUSY => "The Workbench service is busy. Try again.",
        broker::CAPACITY => "The Workbench owner reached its admission limit.",
        codex::IMPORT_TIMEOUT => codex::IMPORT_MESSAGE,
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

#[derive(Subcommand)]
pub(crate) enum Command {
    #[command(hide = true)]
    OwnerStdio,
    /// List adapter destinations, sign-in status and available edit modes.
    Clients,
    /// Control children under the live coordinating agent.
    Agent {
        #[command(subcommand)]
        action: AgentCommand,
    },
    #[command(hide = true)]
    ChildMcp,
    /// Prepare a local 1B preview without sending or acquiring owner authority.
    Preview {
        #[command(flatten)]
        binding: PreviewBinding,
        /// Read exact UTF-8 prompt bytes from a file on the direct CLI. Omit to read stdin.
        #[arg(long)]
        prompt_file: Option<std::path::PathBuf>,
        /// Read a complete native TurnDraft JSON from stdin, including evidence and history.
        #[arg(long, conflicts_with_all = ["scope_id", "destination", "prompt_file"])]
        draft: bool,
    },
    /// Send a reviewed preview using a verified live terminal owner.
    Send {
        #[arg(long)]
        preview_file: std::path::PathBuf,
    },
}

#[derive(Subcommand)]
pub(crate) enum GeneralCommand {
    /// Describe a Workbench project and its index and source readiness.
    Project {
        /// Catalog project ID, including its prj_ prefix.
        id: Option<QueryProjectId>,
    },
    /// Open an exact indexed citation or inspect its dated saved-source witness.
    Citation {
        #[command(subcommand)]
        action: CitationCommand,
    },
    /// Read a scoped Workbench activity trail.
    Trail {
        #[command(flatten)]
        input: ReadInput,
    },
    /// Export an exact subset of retained UI results.
    Result {
        #[command(subcommand)]
        action: ResultCommand,
    },
    /// Read AIRK Help without starting an agent.
    Help {
        /// Topic name. Use --args or --args-file to ask a question or select a continuation.
        #[arg(conflicts_with_all = ["args", "args_file"])]
        topic: Option<String>,
        #[command(flatten)]
        input: ReadInput,
    },
}

#[derive(clap::Args, Default)]
pub(crate) struct ReadInput {
    /// Native JSON argument object, up to 64 KiB.
    #[arg(long, conflicts_with = "args_file")]
    pub args: Option<String>,
    /// Read the native JSON argument object from a regular file.
    #[arg(long)]
    pub args_file: Option<std::path::PathBuf>,
    #[command(flatten)]
    pub scope: ReadScope,
}

#[derive(clap::Args, Default)]
pub(crate) struct ReadScope {
    /// Read a whole index by name or ID (repeatable).
    #[arg(long = "index")]
    pub indexes: Vec<String>,
    /// Read an index set by name or ID (repeatable).
    #[arg(long = "set")]
    pub sets: Vec<String>,
    /// Read the saved scope of this absolute workspace folder.
    #[arg(long)]
    pub workspace: Option<String>,
}

#[derive(Subcommand)]
pub(crate) enum ResultCommand {
    /// Read one complete retained UI export from stdin and emit selected results.
    Export {
        #[command(subcommand)]
        source: ExportSource,
    },
}

#[derive(Subcommand)]
pub(crate) enum ExportSource {
    /// Render complete or selected Workbench evidence or records from a retained capture on stdin.
    Retained,
    /// Filter the browser's accepted index or index-set pages by ID or name.
    Catalog {
        /// The browser's substring filter. Matching ignores case and surrounding whitespace.
        #[arg(long)]
        filter: String,
        /// Output format for the selected rows.
        #[arg(long, value_enum, default_value = "json")]
        format: ExportFormat,
    },
    /// Select observations from a complete VS Code Management export.
    Management {
        /// Observation ID to keep. Repeat for multiple observations.
        #[arg(long, required = true)]
        select: Vec<String>,
        /// Output format for the selected observations.
        #[arg(long, value_enum, default_value = "json")]
        format: ExportFormat,
    },
}

#[derive(Clone, Copy, clap::ValueEnum)]
pub(crate) enum ExportFormat {
    Json,
    Markdown,
}

#[derive(Subcommand)]
pub(crate) enum CitationCommand {
    /// Open retained lines at the cited pathname and publication, with saved-source verification.
    Open {
        #[command(flatten)]
        source: CitationSource,
        /// First retained line, one-based.
        #[arg(long, value_parser = clap::value_parser!(u32).range(1..))]
        start_line: u32,
        /// Last retained line, inclusive.
        #[arg(long, value_parser = clap::value_parser!(u32).range(1..))]
        end_line: u32,
    },
    /// Read the cited source location and its native saved-source observation.
    Verify {
        #[command(flatten)]
        source: CitationSource,
        /// Refuse when current saved bytes cannot be verified.
        #[arg(long)]
        require_match: bool,
    },
}

#[derive(clap::Args)]
pub(crate) struct CitationSource {
    /// Exact collection-relative indexed path from the citation.
    pub path: String,
    /// Originating catalog index ID.
    #[arg(long)]
    pub index: airk_core::index_catalog::IndexId,
    /// Exact cited publication token.
    #[arg(long)]
    pub revision: airk_core::identity::RevisionToken,
    /// Expected content hash retained in the citation.
    #[arg(long)]
    pub known_hash: airk_core::identity::Sha256Digest,
}

#[derive(clap::Args)]
pub(crate) struct RecordReadInput {
    /// ID of the accepted record snapshot.
    pub id: WorkbenchId,
    /// Native reference page size.
    #[arg(long)]
    pub limit: Option<u16>,
    /// Native response byte budget.
    #[arg(long)]
    pub max_bytes: Option<u32>,
    #[command(flatten)]
    pub scope: ReadScope,
}

#[derive(clap::ValueEnum, Clone, Copy)]
pub(crate) enum RecordReadClass {
    Decision,
    Brief,
    ReviewNote,
    SelectedEvidence,
    ChangeReport,
    Activity,
    SavedQuery,
    ReusableReadPlan,
}

impl From<RecordReadClass> for WorkReadClass {
    fn from(class: RecordReadClass) -> Self {
        match class {
            RecordReadClass::Decision => Self::Decision,
            RecordReadClass::Brief => Self::Brief,
            RecordReadClass::ReviewNote => Self::ReviewNote,
            RecordReadClass::SelectedEvidence => Self::SelectedEvidence,
            RecordReadClass::ChangeReport => Self::ChangeReport,
            RecordReadClass::Activity => Self::Activity,
            RecordReadClass::SavedQuery => Self::SavedQuery,
            RecordReadClass::ReusableReadPlan => Self::ReusableReadPlan,
        }
    }
}

#[derive(clap::Args)]
pub(crate) struct RecordListInput {
    /// Restrict results to these record classes (repeatable).
    #[arg(long = "class", value_enum)]
    pub classes: Vec<RecordReadClass>,
    /// Restrict results to this saved retention mode.
    #[arg(long, value_enum)]
    pub retention: Option<RecordListRetention>,
    /// Native record page size.
    #[arg(long)]
    pub limit: Option<u16>,
    /// Native response byte budget.
    #[arg(long)]
    pub max_bytes: Option<u32>,
    /// Continue a list page with the same native selection and filters.
    #[arg(long)]
    pub cursor: Option<String>,
    #[command(flatten)]
    pub scope: ReadScope,
}

#[derive(clap::ValueEnum, Clone, Copy)]
pub(crate) enum RecordListRetention {
    #[value(name = "days_90")]
    Days90,
    #[value(name = "until_removed")]
    UntilRemoved,
}

impl From<RecordListRetention> for RetentionMode {
    fn from(retention: RecordListRetention) -> Self {
        match retention {
            RecordListRetention::Days90 => Self::Days90,
            RecordListRetention::UntilRemoved => Self::UntilRemoved,
        }
    }
}

#[derive(Subcommand)]
pub(crate) enum RecordsCommand {
    /// Read saved work using the complete native argument object.
    Read {
        #[command(flatten)]
        input: ReadInput,
    },
    /// Change record capture, retention or loopback disclosure.
    Settings {
        #[command(subcommand)]
        action: RecordSettingsCommand,
    },
    /// Run an explicit record operation from a JSON request on stdin.
    #[command(hide = true)]
    Owner,
    /// List one page of saved records for a catalog Project.
    ///
    /// A one-shot command needs --index, --set or --workspace resolving to one index.
    /// An I2 session can reuse its admitted window scope.
    List(RecordListInput),
    /// Show one saved record and its citations.
    ///
    /// A one-shot command needs --index, --set or --workspace resolving to one index.
    /// An I2 session can reuse its admitted window scope.
    Show {
        #[arg(value_enum)]
        class: RecordReadClass,
        #[command(flatten)]
        input: RecordReadInput,
    },
    /// Trace one page of direct references, including retained locators.
    ///
    /// A one-shot command needs --index, --set or --workspace resolving to one index.
    /// An I2 session can reuse its admitted window scope.
    Trace {
        #[arg(value_enum)]
        class: RecordReadClass,
        #[command(flatten)]
        input: RecordReadInput,
        /// Continue a reference page from the same native selection.
        #[arg(long)]
        cursor: Option<String>,
    },
}

#[derive(Subcommand)]
pub(crate) enum IndexCommand {
    /// Read the selected index's publication, coverage and progress.
    Status {
        #[command(flatten)]
        input: ReadInput,
        #[command(flatten)]
        reply: crate::evidence::ReplyOptions,
    },
    /// Pause indexing in one admitted index.
    Pause {
        #[command(flatten)]
        scope: ReadScope,
    },
    /// Resume indexing in one admitted index.
    Resume {
        #[command(flatten)]
        scope: ReadScope,
    },
    /// Read or configure watch for this project.
    Watch {
        #[arg(value_parser = ["status", "on", "off"])]
        mode: String,
        #[command(flatten)]
        scope: ReadScope,
    },
}

#[derive(Subcommand)]
pub(crate) enum SettingsCommand {
    /// Show the global settings document and its revision.
    Show,
    /// Read or validate one project setting view.
    Project {
        #[arg(value_parser = ["extraction_policy", "vector_selection", "vector_status", "roots", "scan_limits", "quota_policy", "quota_status"])]
        view: String,
        #[arg(long)]
        validate_file: Option<std::path::PathBuf>,
    },
    /// Apply the revision-checked owner settings request from stdin.
    Apply,
    /// Review or change a saved agent level or the Full access acknowledgement.
    Permission {
        agent: airk_core::agent_assist::settings::workbench_permissions::AgentCli,
        #[arg(value_enum, default_value = "show")]
        action: PermissionAction,
        /// Current revision from settings permission <agent> show. Required for changes.
        #[arg(long)]
        expected_revision: Option<String>,
        /// I acknowledge that Full access lets the agent edit files and run commands without asking.
        #[arg(long)]
        accept_risk: bool,
    },
    /// Set the limit for child starts per turn on the owner channel.
    ChildLimit {
        /// Maximum logical child starts per turn with Allow sub-agents enabled.
        limit: u32,
        /// Revision returned by settings show.
        #[arg(long)]
        expected_revision: String,
        /// Confirm the exact limit above four after reviewing the model use and cost caution.
        #[arg(long)]
        accept_caution_for: Option<u32>,
    },
    /// Enable or disable an on-demand tool that replaces hook output.
    Tool {
        #[arg(value_enum)]
        tool: SettingsTool,
        #[arg(value_enum)]
        state: SettingState,
        /// Revision returned by settings show.
        #[arg(long)]
        expected_revision: String,
    },
}

#[derive(clap::ValueEnum, Clone, Copy, PartialEq, Eq)]
pub(crate) enum PermissionAction {
    Show,
    FullAccess,
    Automatic,
    AskBeforeEditing,
    Clear,
    AcknowledgeFullAccess,
    RevokeFullAccess,
}

impl PermissionAction {
    pub(crate) fn change(
        self,
    ) -> Option<airk_core::agent_assist::settings::workbench_permissions::PermissionChange> {
        use airk_core::agent_assist::settings::workbench_permissions::{
            PermissionChange as Change, PermissionLevel as Level,
        };
        Some(match self {
            Self::Show => return None,
            Self::FullAccess => Change::Save {
                level: Level::FullAccess,
            },
            Self::Automatic => Change::Save {
                level: Level::Automatic,
            },
            Self::AskBeforeEditing => Change::Save {
                level: Level::AskBeforeEditing,
            },
            Self::Clear => Change::Clear,
            Self::AcknowledgeFullAccess => Change::AcknowledgeFullAccess,
            Self::RevokeFullAccess => Change::RevokeFullAccess,
        })
    }
}

#[derive(clap::ValueEnum, Clone, Copy)]
pub(crate) enum SettingsTool {
    SessionMap,
    CoveringTests,
    Related,
}

// The acquisition stamp is passed through to the service without
// interpreting its revision or selecting a target on the client.
#[derive(clap::Args)]
pub(crate) struct ScoringBinding {
    /// Configuration revision returned by scoring status.
    #[arg(long)]
    expected_revision: String,
    /// Profile digest offered by the service on this machine.
    #[arg(long)]
    profile_sha256: airk_core::identity::Sha256Digest,
}

#[derive(Subcommand)]
pub(crate) enum ScoringCommand {
    /// Review the exact profile and confirm or cancel the download.
    On {
        #[arg(long)]
        screen_context: bool,
    },
    /// Turn scoring off and review optional cache removal.
    Off {
        #[arg(long)]
        screen_context: bool,
    },
    /// Submit the exact download already confirmed by the owner interface.
    #[command(hide = true)]
    Enable {
        #[command(flatten)]
        binding: ScoringBinding,
        #[arg(long)]
        screen_context: bool,
    },
    /// Show enabled settings, local availability and ordinary retrieval.
    Status,
    /// Request an explicit model download for the offered profile.
    Provision(ScoringBinding),
    /// Import an exact offer from a local directory.
    Import {
        #[command(flatten)]
        binding: ScoringBinding,
        /// Directory containing the profile files.
        directory: String,
    },
    /// Cancel acquisition for the offered profile.
    Cancel(ScoringBinding),
    /// Recover an interrupted acquisition.
    Recover(ScoringBinding),
    /// Remove the offered profile's local cached assets.
    Remove(ScoringBinding),
}

impl ScoringCommand {
    pub(crate) fn request(self) -> Option<airk_core::workbench_scoring::Request> {
        use airk_core::workbench_scoring::{Request, ScoringUse};
        Some(match self {
            Self::On { .. } | Self::Off { .. } => return None,
            Self::Enable {
                binding,
                screen_context,
            } => Request::Enable {
                expected_revision: binding.expected_revision,
                profile_sha256: binding.profile_sha256,
                purpose: if screen_context {
                    ScoringUse::ScreenContext
                } else {
                    ScoringUse::Search
                },
            },
            ScoringCommand::Status => Request::Status,
            ScoringCommand::Provision(ScoringBinding {
                expected_revision,
                profile_sha256,
            }) => Request::Provision {
                expected_revision,
                profile_sha256,
            },
            ScoringCommand::Import {
                binding:
                    ScoringBinding {
                        expected_revision,
                        profile_sha256,
                    },
                directory,
            } => Request::Import {
                expected_revision,
                profile_sha256,
                directory,
            },
            ScoringCommand::Cancel(ScoringBinding {
                expected_revision,
                profile_sha256,
            }) => Request::Cancel {
                expected_revision,
                profile_sha256,
            },
            ScoringCommand::Recover(ScoringBinding {
                expected_revision,
                profile_sha256,
            }) => Request::Recover {
                expected_revision,
                profile_sha256,
            },
            ScoringCommand::Remove(ScoringBinding {
                expected_revision,
                profile_sha256,
            }) => Request::Remove {
                expected_revision,
                profile_sha256,
            },
        })
    }
}

impl SettingsTool {
    pub(crate) fn key(self) -> &'static str {
        match self {
            Self::SessionMap => "tools.map.enabled",
            Self::CoveringTests => "tools.coveringTests.enabled",
            Self::Related => "tools.related.enabled",
        }
    }
}

#[derive(clap::ValueEnum, Clone, Copy)]
pub(crate) enum SettingState {
    On,
    Off,
}

#[derive(Subcommand)]
pub(crate) enum RecordSettingsCommand {
    /// Set capture or retention for new records of one class on the owner channel.
    Set {
        #[arg(value_enum)]
        class: SettingsRecordClass,
        /// Revision returned by settings show.
        #[arg(long)]
        expected_revision: String,
        /// Activity and conversation capture level.
        #[arg(long, value_parser = ["outline", "full_text"], required_unless_present = "retention")]
        capture: Option<String>,
        /// Retention for this record class.
        #[arg(long, value_parser = ["days_90", "until_removed"], required_unless_present = "capture")]
        retention: Option<String>,
    },
    /// Read or change saved-work disclosure on the owner channel.
    Disclosure {
        /// Local programs running as you can read saved records when full text is enabled.
        #[arg(long, action = clap::ArgAction::Set)]
        full_text: Option<bool>,
    },
}

#[derive(clap::ValueEnum, Clone, Copy)]
pub(crate) enum SettingsRecordClass {
    Activity,
    Conversation,
    Brief,
    Decision,
    SelectedEvidence,
    ChangeReport,
    ReviewNote,
    SavedQuery,
    ReusableReadPlan,
}

impl SettingsRecordClass {
    pub(crate) fn key_segment(self) -> &'static str {
        match self {
            Self::Activity => "activity",
            Self::Conversation => "conversation",
            Self::Brief => "brief",
            Self::Decision => "decision",
            Self::SelectedEvidence => "selectedEvidence",
            Self::ChangeReport => "changeReport",
            Self::ReviewNote => "reviewNote",
            Self::SavedQuery => "savedQuery",
            Self::ReusableReadPlan => "reusableReadPlan",
        }
    }

    pub(crate) fn supports_capture(self) -> bool {
        matches!(
            self,
            Self::Activity | Self::Conversation | Self::SavedQuery | Self::ReusableReadPlan
        )
    }
}

#[derive(Clone, clap::Args)]
pub(crate) struct ConsoleOptions {
    /// Explicitly open the interactive terminal console.
    #[arg(long, conflicts_with = "web")]
    pub console: bool,
    /// Open the browser Workbench using the existing project route.
    #[arg(long)]
    pub web: bool,
    /// Catalog project supplied by the global selector.
    #[arg(skip)]
    pub project: Option<QueryProjectId>,
    /// Included catalog index ID (repeatable).
    #[arg(long, conflicts_with = "web")]
    pub index: Vec<airk_core::index_catalog::IndexId>,
    /// Adapter ID from workbench clients (default: claude).
    #[arg(long, conflicts_with = "web")]
    pub adapter: Option<String>,
    /// Override the selected agent's saved or factory permission for this conversation.
    #[arg(long, value_enum, conflicts_with = "web")]
    pub edit_mode: Option<ConsoleEditMode>,
}

#[derive(clap::ValueEnum, Clone, Copy)]
pub(crate) enum ConsoleEditMode {
    FullAccess,
    Automatic,
    AskBeforeEditing,
    ReadOnly,
}

#[cfg(any(windows, target_os = "linux", target_os = "macos"))]
impl From<ConsoleEditMode> for airk_core::workbench_admission::EditMode {
    fn from(mode: ConsoleEditMode) -> Self {
        match mode {
            ConsoleEditMode::FullAccess => Self::FullAccess,
            ConsoleEditMode::Automatic => Self::Automatic,
            ConsoleEditMode::AskBeforeEditing => Self::AskBeforeEditing,
            ConsoleEditMode::ReadOnly => Self::ReadOnly,
        }
    }
}

#[derive(clap::Args)]
pub(crate) struct PreviewBinding {
    /// Canonical scope identity for the local draft. This does not admit the scope.
    #[arg(long, requires = "destination")]
    pub scope_id: Option<String>,
    /// Proposed route to show in the draft preview. The host verifies the route before Send.
    #[arg(long, requires = "scope_id")]
    pub destination: Option<String>,
}

impl Command {
    pub(crate) fn needs_native_owner(&self) -> bool {
        matches!(
            self,
            Self::OwnerStdio
                | Self::Clients
                | Self::Agent { .. }
                | Self::ChildMcp
                | Self::Send { .. }
                | Self::Preview {
                    prompt_file: Some(_),
                    ..
                }
        )
    }
}

#[derive(Subcommand)]
pub(crate) enum AgentCommand {
    Start {
        #[arg(long)]
        adapter: String,
        #[arg(long)]
        child_request_id: String,
        #[arg(long, required = true)]
        prompt_stdin: bool,
    },
    Send {
        #[arg(long)]
        child_id: String,
        #[arg(long)]
        message_id: String,
        #[arg(long, required = true)]
        message_stdin: bool,
    },
    Read {
        #[arg(long)]
        child_id: String,
        #[arg(long)]
        cursor: Option<String>,
    },
    Wait {
        #[arg(long)]
        child_id: String,
        #[arg(long)]
        deadline_ms: u64,
        #[arg(long)]
        cursor: Option<String>,
    },
    Stop {
        #[arg(long)]
        child_id: String,
    },
    List,
}

pub(crate) fn child_mcp(input: &mut dyn std::io::Read, output: &mut dyn Write) -> u8 {
    #[cfg(any(windows, target_os = "linux", target_os = "macos"))]
    {
        children::mcp::serve(input, output)
    }
    #[cfg(not(any(windows, target_os = "linux", target_os = "macos")))]
    {
        let _ = (input, output);
        1
    }
}

pub(crate) fn agent(
    command: AgentCommand,
    input: &mut dyn std::io::Read,
    output: &mut dyn Write,
) -> u8 {
    #[cfg(any(windows, target_os = "linux", target_os = "macos"))]
    if let Some(code) = children::command(command, input, output) {
        return code;
    }
    #[cfg(not(any(windows, target_os = "linux", target_os = "macos")))]
    let _ = (command, input);
    let mut bytes = [0; 16];
    if getrandom::fill(&mut bytes).is_err() {
        return 8;
    }
    let id = airk_core::identity::Incarnation::from_bytes(bytes);
    use crate::contract::workbench_agent::{
        WORKBENCH_AGENT_PROTOCOL, WorkbenchAgentOutcome, WorkbenchAgentReplyFrame,
    };
    let reply = WorkbenchAgentReplyFrame {
        protocol: WORKBENCH_AGENT_PROTOCOL,
        id,
        outcome: WorkbenchAgentOutcome::Refused {
            code: "workbench_child_authority_refused".into(),
            retryable: false,
        },
    };
    if serde_json::to_writer(&mut *output, &reply).is_err() || writeln!(output).is_err() {
        return 8;
    }
    1
}

#[cfg(all(test, windows))]
pub(crate) fn run(command: Command, output: &mut dyn Write) -> u8 {
    let Command::Agent { action } = command else {
        unreachable!("coordinator fixture must use an Agent command");
    };
    agent(action, &mut std::io::empty(), output)
}

#[cfg(any(windows, target_os = "linux", target_os = "macos"))]
pub(crate) fn skill_executable(agent: &str) -> Option<std::path::PathBuf> {
    claude::configured_executable(agent)
}

#[cfg(any(windows, target_os = "linux", target_os = "macos"))]
pub(crate) fn client_routes() -> Vec<airk_core::workbench_owner::WorkbenchClientCapability> {
    acp::picker_clients(None)
}

pub(crate) fn clients(output: &mut dyn Write) -> u8 {
    use serde_json::json;
    #[cfg(any(windows, target_os = "linux", target_os = "macos"))]
    let clients = {
        let mut clients = acp::picker_clients(Some(auth::check));
        // A one-shot picker has no live recording owner for the child route.
        for client in &mut clients {
            client.children_available = false;
        }
        clients
    };
    #[cfg(not(any(windows, target_os = "linux", target_os = "macos")))]
    let clients: Vec<serde_json::Value> = Vec::new();
    let reply = json!({"schema":"airk.workbench.clients/1","clients":clients});
    if serde_json::to_writer(&mut *output, &reply).is_err() || writeln!(output).is_err() {
        8
    } else {
        0
    }
}

#[cfg(any(windows, target_os = "linux", target_os = "macos"))]
pub(crate) use host::open_browser;

#[cfg(any(windows, target_os = "linux", target_os = "macos"))]
pub(crate) fn open() -> u8 {
    host::open()
}

#[cfg(not(any(windows, target_os = "linux", target_os = "macos")))]
pub(crate) fn open() -> u8 {
    // No platform capability is advertised before the native owner is qualified.
    5
}
