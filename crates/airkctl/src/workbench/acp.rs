// SPDX-License-Identifier: Apache-2.0
//! Agent Client Protocol v1 over the Workbench owner's private stdio link.
use super::{
    agent_feedback, antigravity, auth, claude, codex, copilot_trust, grok, protocol::EditMode,
};
use crate::contract::workbench_owner::{WorkbenchBilling, WorkbenchClientCapability};
use airk_core::service_events::workbench_lifecycle::{
    WorkbenchAgentFailure, WorkbenchAgentFailureReason, WorkbenchProposedChange,
};
use serde_json::{Value, json};
use std::{
    collections::{BTreeMap, BTreeSet},
    path::Path,
    thread,
    time::Duration,
};

pub(super) const ADAPTER_VERSION: &str = "acp/1";
pub(super) const STARTUP_UNAVAILABLE: &str = "workbench_acp_startup_unavailable";
pub(super) const COPILOT_FOLDER_TRUST_REQUIRED: &str = "workbench_copilot_folder_trust_required";
pub(super) const COPILOT_STARTUP_ACCESS_UNVERIFIED: &str =
    "workbench_copilot_startup_access_unverified";

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum CopilotStartupRefusal {
    FolderTrustRequired,
    StartupAccessUnverified,
}

impl CopilotStartupRefusal {
    pub fn code(self) -> &'static str {
        match self {
            Self::FolderTrustRequired => COPILOT_FOLDER_TRUST_REQUIRED,
            Self::StartupAccessUnverified => COPILOT_STARTUP_ACCESS_UNVERIFIED,
        }
    }

    pub fn feedback(self, frame: &Value, cwd: &Path) -> WorkbenchAgentFailure {
        self.feedback_for(copilot_trust::Shell::host(), frame, cwd)
    }

    pub fn feedback_for(
        self,
        shell: copilot_trust::Shell,
        frame: &Value,
        cwd: &Path,
    ) -> WorkbenchAgentFailure {
        let steps =
            copilot_trust::TrustSteps::new(shell, cwd, self == Self::StartupAccessUnverified);
        let recovery = steps.recovery();
        let error = &frame["error"];
        let (reason, diagnostic) = match self {
            Self::FolderTrustRequired => (
                WorkbenchAgentFailureReason::FolderTrust,
                folder_trust_diagnostic(error),
            ),
            Self::StartupAccessUnverified => (
                WorkbenchAgentFailureReason::AgentError,
                error["message"].as_str(),
            ),
        };
        let fallback = match self {
            Self::FolderTrustRequired => "Copilot requires folder trust for this folder.",
            Self::StartupAccessUnverified => {
                "Copilot could not verify startup access to this folder."
            }
        };
        WorkbenchAgentFailure {
            reason,
            message: agent_feedback::display(diagnostic.unwrap_or(fallback), 1024),
            recovery,
            code: Some(self.code().into()),
            steps: steps.steps,
            command: steps.command,
        }
    }
}

fn folder_trust_signal(text: &str) -> bool {
    let text = text.to_ascii_lowercase();
    [
        "confirm folder trust",
        "do you trust the files in this folder?",
        "folder trust required",
        "working directory is not trusted",
    ]
    .iter()
    .any(|signal| text.contains(signal))
}

fn folder_trust_diagnostic(error: &Value) -> Option<&str> {
    let data = &error["data"];
    [
        error["message"].as_str(),
        data.as_str(),
        data["message"].as_str(),
    ]
    .into_iter()
    .flatten()
    .find(|text| folder_trust_signal(text))
}

fn copilot_startup_error(error: &Value, configured_profile: bool) -> Option<CopilotStartupRefusal> {
    if folder_trust_diagnostic(error).is_some() {
        Some(CopilotStartupRefusal::FolderTrustRequired)
    } else if configured_profile && authentication_required(error) {
        Some(CopilotStartupRefusal::StartupAccessUnverified)
    } else {
        None
    }
}

fn authentication_required(error: &Value) -> bool {
    error["code"] == -32000 && error["message"] == "Authentication required"
}

pub(super) fn copilot_arguments(mode: EditMode) -> Vec<String> {
    let tools = match mode {
        EditMode::ReadOnly => "view,grep,glob",
        EditMode::FullAccess => "view,grep,glob,apply_patch,bash,powershell",
        EditMode::AskBeforeEditing | EditMode::Automatic => "view,grep,glob,apply_patch",
    };
    let mut args: Vec<String> = [
        "--acp",
        "--model",
        COPILOT_MODEL,
        "--no-auto-update",
        "--disable-builtin-mcps",
        "--no-custom-instructions",
        "--sync-session=off",
        "--disallow-temp-dir",
        "--available-tools",
        tools,
    ]
    .into_iter()
    .map(str::to_owned)
    .collect();
    if mode == EditMode::FullAccess {
        args.push("--allow-all".into());
    }
    args
}

fn copilot_allow_all(mode: EditMode) -> &'static str {
    if mode == EditMode::FullAccess {
        "on"
    } else {
        "off"
    }
}

const COPILOT_AGENT: &str = "https://agentclientprotocol.com/protocol/session-modes#agent";
const COPILOT_MODEL: &str = "mai-code-2";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Client {
    Copilot,
    Grok,
    Antigravity,
}

impl Client {
    pub fn from_id(id: &str) -> Option<Self> {
        match id {
            "copilot" => Some(Self::Copilot),
            "grok" => Some(Self::Grok),
            "agy" => Some(Self::Antigravity),
            _ => None,
        }
    }

    pub fn startup_limit(self) -> Duration {
        match self {
            Self::Copilot | Self::Grok => Duration::from_secs(15),
            Self::Antigravity => antigravity::STARTUP_LIMIT,
        }
    }

    pub fn destination(self) -> &'static str {
        match self {
            Self::Copilot => "GitHub Copilot subscription",
            Self::Grok => grok::DESTINATION,
            Self::Antigravity => antigravity::DESTINATION,
        }
    }

    /// Only modes with a tested tool restriction and observable effective settings
    /// may receive workspace context. Provider mode names alone are insufficient.
    pub fn supported(self, mode: EditMode) -> bool {
        self.edit_modes().contains(&mode)
    }

    fn edit_modes(self) -> &'static [EditMode] {
        admitted_modes(match self {
            Self::Copilot => "copilot",
            Self::Grok => "grok",
            Self::Antigravity => "agy",
        })
    }

    pub fn arguments(self, mode: EditMode) -> Vec<String> {
        match self {
            Self::Copilot => copilot_arguments(mode),
            Self::Grok => grok::arguments(),
            Self::Antigravity => antigravity::arguments(),
        }
    }

    fn sign_in_hint(self) -> Option<&'static str> {
        match self {
            Self::Copilot => Some("Sign in with copilot login in a terminal."),
            Self::Grok => Some(grok::SIGN_IN),
            Self::Antigravity => Some(antigravity::SIGN_IN),
        }
    }

    fn uses_full_access_bypass(self, mode: EditMode) -> bool {
        mode == EditMode::FullAccess && matches!(self, Self::Grok | Self::Antigravity)
    }

    fn expected_mode(self, mode: EditMode) -> Option<&'static str> {
        match (self, mode) {
            (
                Self::Copilot,
                EditMode::FullAccess | EditMode::AskBeforeEditing | EditMode::ReadOnly,
            ) => Some(COPILOT_AGENT),
            (Self::Antigravity, mode) => antigravity::expected_mode(mode),
            _ => None,
        }
    }

    fn approved_session(self, session: &Value, mode: EditMode) -> bool {
        match self {
            Self::Copilot => {
                session["models"]["currentModelId"] == COPILOT_MODEL
                    && config_value(session, "allow_all") == Some(copilot_allow_all(mode))
            }
            Self::Grok => mode == EditMode::FullAccess,
            Self::Antigravity => antigravity::signed_in_session(session),
        }
    }
}

const INITIALIZE: u64 = 1;
const NEW_SESSION: u64 = 2;
const SET_MODE: u64 = 3;
const PROMPT: u64 = 4;
const MAX_PERMISSION_REQUESTS: usize = 128;

#[cfg(all(windows, debug_assertions, feature = "test-support"))]
fn observe_i4_prompt_error(error: &Value) {
    let code = error["code"]
        .as_i64()
        .and_then(|code| i32::try_from(code).ok());
    let message = error["message"]
        .as_str()
        .unwrap_or_default()
        .to_ascii_lowercase();
    let class = if message.contains("resource_exhausted")
        || message.contains("quota")
        || message.contains("rate limit")
    {
        "quota"
    } else if message.contains("unavailable") || message.contains("overloaded") {
        "unavailable"
    } else if message.contains("mcp") {
        "mcp"
    } else if message.contains("session not found") || message.contains("invalid session") {
        "session"
    } else if message.contains("permission denied") || message.contains("permission_denied") {
        "permission"
    } else {
        "unknown"
    };
    super::claude::observe_i4_acp(super::claude::I4AcpObservation::PromptError { code, class });
}

fn request(id: u64, method: &str, params: Value) -> Value {
    json!({"jsonrpc":"2.0","id":id,"method":method,"params":params})
}

pub(super) fn initialize() -> Value {
    request(
        INITIALIZE,
        "initialize",
        json!({"protocolVersion":1,"clientCapabilities":{},"clientInfo":{
            "name":"airk-workbench","version":env!("CARGO_PKG_VERSION")
        }}),
    )
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Stage {
    Initialize,
    Session,
    Mode { response: bool, observed: bool },
    ModeConfig,
    Prompt,
}

pub(super) struct Session {
    client: Client,
    stage: Stage,
    vendor_id: Option<String>,
    prompt_id: u64,
    evidence_server: Option<Value>,
    configured_profile: bool,
    permission_requests: BTreeSet<String>,
    proposed_changes: BTreeMap<String, BTreeMap<String, WorkbenchProposedChange>>,
}

pub(super) enum Update {
    Ignore,
    Send(Value),
    Ready(String),
    Text(String),
    ToolProgress,
    ThoughtProgress,
    Permission(Permission),
    Finished { failed: bool },
    SignInRequired(&'static str),
    CopilotRefused(CopilotStartupRefusal),
    Failure(agent_feedback::Diagnostic, bool),
    Lost,
}

impl Session {
    #[cfg(test)]
    pub fn new(client: Client) -> Self {
        Self::for_launch(client, false)
    }

    pub fn for_launch(client: Client, configured_profile: bool) -> Self {
        Self {
            client,
            configured_profile,
            stage: Stage::Initialize,
            vendor_id: None,
            prompt_id: PROMPT - 1,
            evidence_server: None,
            permission_requests: BTreeSet::new(),
            proposed_changes: BTreeMap::new(),
        }
    }

    pub fn configure_evidence(&mut self, server: Option<Value>) {
        self.evidence_server = server;
    }

    /// Scope response and update traffic to the single outstanding operation and
    /// the new session on this private process. A bare write cannot acknowledge it.
    pub fn update(&mut self, frame: &Value, mode: EditMode, cwd: &Path) -> Update {
        if frame["jsonrpc"] != "2.0" {
            return Update::Lost;
        }
        if let Some(method) = frame["method"].as_str() {
            return self.notification(frame, method, mode);
        }
        let id = match self.stage {
            Stage::Initialize => INITIALIZE,
            Stage::Session => NEW_SESSION,
            Stage::Mode { .. } | Stage::ModeConfig => SET_MODE,
            Stage::Prompt => self.prompt_id,
        };
        if frame["id"] != id {
            return Update::Ignore;
        }
        #[cfg(all(windows, debug_assertions, feature = "test-support"))]
        match self.stage {
            Stage::Initialize => super::claude::observe_i4_acp_frame("received", "initialize"),
            Stage::Session => {
                super::claude::observe_i4_acp_frame("received", "session/new");
                super::claude::observe_i4_acp(super::claude::I4AcpObservation::SessionNewReply);
            }
            Stage::Prompt => super::claude::observe_i4_acp_frame("received", "session/prompt"),
            Stage::Mode { .. } | Stage::ModeConfig => {}
        }
        if matches!(self.stage, Stage::Initialize | Stage::Session) && frame.get("result").is_none()
        {
            let error = &frame["error"];
            if self.client == Client::Copilot
                && let Some(refusal) = copilot_startup_error(error, self.configured_profile)
            {
                return Update::CopilotRefused(refusal);
            }
            if authentication_required(error)
                && let Some(hint) = self.client.sign_in_hint()
            {
                return Update::SignInRequired(hint);
            }
        }
        if frame.get("error").is_some() {
            #[cfg(all(windows, debug_assertions, feature = "test-support"))]
            if self.stage == Stage::Prompt && frame["error"].is_object() {
                observe_i4_prompt_error(&frame["error"]);
            }
            return match agent_feedback::rpc_error(frame) {
                Some(diagnostic) => Update::Failure(diagnostic, self.stage == Stage::Prompt),
                None if self.stage == Stage::Prompt => Update::Finished { failed: true },
                None => Update::Lost,
            };
        }
        if !frame["result"].is_object() {
            return Update::Lost;
        }
        let result = &frame["result"];
        match self.stage {
            Stage::Initialize if result["protocolVersion"] == 1 => {
                self.stage = Stage::Session;
                let servers = self.evidence_server.iter().collect::<Vec<_>>();
                #[cfg(all(windows, debug_assertions, feature = "test-support"))]
                let servers =
                    if self.client == Client::Antigravity && super::claude::i4_acp_empty_mcp() {
                        Vec::new()
                    } else {
                        servers
                    };
                let mut params = json!({"cwd":cwd, "mcpServers":servers});

                if self.client == Client::Grok && self.client.uses_full_access_bypass(mode) {
                    params["_meta"] = json!({"yoloMode":true});
                }
                Update::Send(request(NEW_SESSION, "session/new", params))
            }
            Stage::Session => self.new_session(result, mode),
            Stage::Mode { observed, .. } => {
                self.stage = Stage::Mode {
                    response: true,
                    observed,
                };
                self.finish_mode()
            }
            Stage::ModeConfig => {
                let observed = config_value(result, "mode");
                let copilot_policy_confirmed = self.client != Client::Copilot
                    || (config_value(result, "allow_all") == Some(copilot_allow_all(mode))
                        && config_value(result, "model") == Some(COPILOT_MODEL));
                if copilot_policy_confirmed
                    && observed.is_some()
                    && observed == self.client.expected_mode(mode)
                {
                    self.stage = Stage::Prompt;
                    Update::Ready(self.vendor_id.clone().expect("session with configuration"))
                } else {
                    Update::Lost
                }
            }
            Stage::Prompt => match result["stopReason"].as_str() {
                Some(
                    reason @ ("end_turn" | "cancelled" | "max_tokens" | "max_turn_requests"
                    | "refusal"),
                ) => {
                    #[cfg(all(windows, debug_assertions, feature = "test-support"))]
                    if let Some(reason) = [
                        "end_turn",
                        "cancelled",
                        "max_tokens",
                        "max_turn_requests",
                        "refusal",
                    ]
                    .into_iter()
                    .find(|reason| result["stopReason"] == *reason)
                    {
                        super::claude::observe_i4_acp(
                            super::claude::I4AcpObservation::PromptStop { reason },
                        );
                    }
                    if matches!(reason, "max_tokens" | "max_turn_requests") {
                        Update::Failure(
                            agent_feedback::Diagnostic::read(
                                reason,
                                Some(WorkbenchAgentFailureReason::UsageLimit),
                            )
                            .expect("nonempty ACP stop reason"),
                            true,
                        )
                    } else {
                        Update::Finished {
                            failed: reason != "end_turn",
                        }
                    }
                }
                _ => Update::Lost,
            },
            Stage::Initialize => Update::Lost,
        }
    }

    pub fn prompt(&mut self, session: &str, content: Vec<String>) -> Option<Value> {
        self.prompt_id = self.prompt_id.checked_add(1)?;
        self.proposed_changes.clear();
        Some(prompt(self.prompt_id, session, content))
    }

    fn new_session(&mut self, result: &Value, mode: EditMode) -> Update {
        let Some(id) = result["sessionId"].as_str().filter(|id| valid_id(id)) else {
            return Update::Lost;
        };
        if !self.client.approved_session(result, mode) {
            return Update::Lost;
        }
        if self.client.uses_full_access_bypass(mode) {
            self.vendor_id = Some(id.into());
            self.stage = Stage::Prompt;
            return Update::Ready(id.into());
        }
        let Some(expected) = self.client.expected_mode(mode) else {
            return Update::Lost;
        };
        self.vendor_id = Some(id.into());
        if result["modes"]["currentModeId"] == expected {
            self.stage = Stage::Prompt;
            return Update::Ready(id.into());
        }
        if result["configOptions"].as_array().is_some_and(|options| {
            options.iter().any(|option| {
                option["id"] == "mode"
                    && option["options"]
                        .as_array()
                        .is_some_and(|modes| modes.iter().any(|mode| mode["value"] == expected))
            })
        }) {
            self.stage = Stage::ModeConfig;
            return Update::Send(request(
                SET_MODE,
                "session/set_config_option",
                json!({"sessionId":id,"configId":"mode","value":expected}),
            ));
        }
        if result["modes"]["availableModes"]
            .as_array()
            .is_some_and(|modes| modes.iter().any(|mode| mode["id"] == expected))
        {
            self.stage = Stage::Mode {
                response: false,
                observed: false,
            };
            return Update::Send(request(
                SET_MODE,
                "session/set_mode",
                json!({"sessionId":id,"modeId":expected}),
            ));
        }
        Update::Lost
    }

    fn finish_mode(&mut self) -> Update {
        if self.stage
            == (Stage::Mode {
                response: true,
                observed: true,
            })
            && let Some(id) = &self.vendor_id
        {
            self.stage = Stage::Prompt;
            return Update::Ready(id.clone());
        }
        Update::Ignore
    }

    fn notification(&mut self, frame: &Value, method: &str, mode: EditMode) -> Update {
        let params = &frame["params"];
        let own_session =
            self.vendor_id.is_some() && params["sessionId"].as_str() == self.vendor_id.as_deref();
        match method {
            "session/update" if own_session => {
                let update = &params["update"];
                match update["sessionUpdate"].as_str() {
                    Some(kind @ ("agent_message_chunk" | "agent_thought_chunk"))
                        if self.stage == Stage::Prompt
                            && self.prompt_id >= PROMPT
                            && frame.get("id").is_none()
                            && update["content"]["type"] == "text" =>
                    {
                        match update["content"]["text"]
                            .as_str()
                            .filter(|text| !text.is_empty())
                        {
                            Some(_) if kind == "agent_thought_chunk" => Update::ThoughtProgress,
                            Some(text) => Update::Text(text.into()),
                            None => Update::Ignore,
                        }
                    }
                    Some("tool_call" | "tool_call_update")
                        if self.stage == Stage::Prompt
                            && self.prompt_id >= PROMPT
                            && frame.get("id").is_none()
                            && update["toolCallId"].as_str().is_some_and(valid_id) =>
                    {
                        // A permission request can be a partial update of this tool call.
                        // Retain only bounded live change material, never the entire frame.
                        let id = update["toolCallId"]
                            .as_str()
                            .expect("validated tool call ID");
                        if matches!(update["status"].as_str(), Some("completed" | "failed")) {
                            self.proposed_changes.remove(id);
                        } else if let Some(content) = update.get("content") {
                            self.remember_changes(id, content);
                        }
                        // Only the correlated prompt reply can complete the turn.
                        Update::ToolProgress
                    }
                    Some("current_mode_update") if !self.client.uses_full_access_bypass(mode) => {
                        if update["currentModeId"].as_str() != self.client.expected_mode(mode) {
                            return Update::Lost;
                        }
                        if let Stage::Mode { response, .. } = self.stage {
                            self.stage = Stage::Mode {
                                response,
                                observed: true,
                            };
                            return self.finish_mode();
                        }
                        Update::Ignore
                    }
                    Some("config_option_update") if !self.client.uses_full_access_bypass(mode) => {
                        if update["configOptions"].as_array().is_some_and(|options| {
                            options.iter().any(|option| {
                                (self.client == Client::Copilot
                                    && ((option["id"] == "allow_all"
                                        && option["currentValue"] != copilot_allow_all(mode))
                                        || (option["id"] == "model"
                                            && option["currentValue"] != COPILOT_MODEL)))
                                    || (option["id"] == "mode"
                                        && option["currentValue"].as_str()
                                            != self.client.expected_mode(mode))
                            })
                        }) {
                            Update::Lost
                        } else {
                            Update::Ignore
                        }
                    }
                    _ => Update::Ignore,
                }
            }
            "session/request_permission" if own_session && self.stage == Stage::Prompt => {
                let Some(mut permission) = Permission::parse(frame) else {
                    return Update::Lost;
                };
                if self.permission_requests.len() == MAX_PERMISSION_REQUESTS
                    || !self
                        .permission_requests
                        .insert(permission.rpc_id.to_string())
                {
                    return Update::Lost;
                }
                let call = &params["toolCall"];
                if self.client == Client::Copilot
                    && permission.edit
                    && permission.review.is_none()
                    && let Some(path) = permission.path.as_deref()
                    && call["rawInput"]["fileName"] == path
                {
                    // Copilot includes the permission's own patch here even when
                    // its tool updates and permission content carry no ACP diff.
                    permission.review = call["rawInput"]["diff"]
                        .as_str()
                        .filter(|diff| !diff.is_empty())
                        .map(super::permission_material::patch);
                }
                if let Some(id) = call["toolCallId"].as_str()
                    && let Some(path) = permission.path.as_deref()
                    && let Some(paths) = self.proposed_changes.get_mut(id)
                {
                    let previous = paths.remove(path);
                    if paths.is_empty() {
                        self.proposed_changes.remove(id);
                    }
                    if permission.review.is_none() && call["content"].is_null() {
                        permission.review = previous;
                    }
                }
                Update::Permission(permission)
            }
            // Never service unknown calls or permission requests for other sessions.
            _ if frame.get("id").is_some() => Update::Lost,
            _ => Update::Ignore,
        }
    }

    fn remember_changes(&mut self, id: &str, content: &Value) {
        self.proposed_changes.remove(id);
        let used = self
            .proposed_changes
            .values()
            .map(BTreeMap::len)
            .sum::<usize>();
        let mut changes = BTreeMap::new();
        for (path, review) in super::permission_material::acp_diffs(content) {
            if !valid_id(path)
                || used + changes.len() == MAX_PERMISSION_REQUESTS
                || changes.insert(path.to_owned(), review).is_some()
            {
                return;
            }
        }
        if !changes.is_empty() {
            self.proposed_changes.insert(id.to_owned(), changes);
        }
    }
}

fn config_value<'a>(observed: &'a Value, id: &str) -> Option<&'a str> {
    let mut matching = observed["configOptions"]
        .as_array()?
        .iter()
        .filter(|option| option["id"] == id);
    let option = matching.next()?;
    if matching.next().is_some() {
        return None;
    }
    option["currentValue"].as_str()
}

fn valid_id(id: &str) -> bool {
    !id.is_empty() && id.len() <= 4096 && !id.contains('\0')
}

fn prompt(id: u64, session: &str, content: Vec<String>) -> Value {
    let blocks: Vec<_> = content
        .into_iter()
        .map(|text| json!({"type":"text","text":text}))
        .collect();
    request(
        id,
        "session/prompt",
        json!({"sessionId":session,"prompt":blocks}),
    )
}

pub(super) struct Permission {
    pub rpc_id: Value,
    pub review: Option<airk_core::service_events::workbench_lifecycle::WorkbenchProposedChange>,
    pub path: Option<String>,
    pub edit: bool,
    pub title: Option<String>,
    approve_once: Option<PermissionChoice>,
    reject_once: Option<PermissionChoice>,
}

struct PermissionChoice {
    id: String,
    label: String,
}

impl Permission {
    fn parse(frame: &Value) -> Option<Self> {
        let id = frame.get("id")?;
        if !id.is_i64() && !id.as_str().is_some_and(valid_id) {
            return None;
        }
        let params = &frame["params"];
        let call = &params["toolCall"];
        let options = params["options"].as_array()?;
        let mut seen = BTreeSet::new();
        let mut once = BTreeSet::new();
        for option in options {
            let id = option["optionId"]
                .as_str()
                .filter(|value| valid_id(value))?;
            if !seen.insert(id) {
                return None;
            }
            if let Some(kind @ ("allow_once" | "reject_once")) = option["kind"].as_str()
                && !once.insert(kind)
            {
                return None;
            }
        }
        let select = |kind| {
            options
                .iter()
                .find(|option| option["kind"] == kind)
                .map(|option| PermissionChoice {
                    id: option["optionId"]
                        .as_str()
                        .expect("validated option ID")
                        .into(),
                    label: option["name"]
                        .as_str()
                        .map(|text| agent_feedback::display(text, 128))
                        .filter(|label| !label.trim().is_empty())
                        .unwrap_or_else(|| match kind {
                            "allow_once" => "Allow once".into(),
                            _ => "Deny".into(),
                        }),
                })
        };
        let location = call["locations"]
            .as_array()
            .filter(|paths| paths.len() == 1);
        let path = location
            .and_then(|paths| paths[0]["path"].as_str())
            .filter(|value| valid_id(value))
            .map(str::to_owned);
        Some(Self {
            rpc_id: id.clone(),
            review: path
                .as_deref()
                .and_then(|path| super::permission_material::acp(path, &call["content"])),
            path,
            edit: call["kind"] == "edit",
            title: call["title"]
                .as_str()
                .map(|title| agent_feedback::display(title, 512))
                .filter(|title| !title.trim().is_empty()),
            approve_once: select("allow_once"),
            reject_once: select("reject_once"),
        })
    }

    pub fn label(&self, allow: bool) -> Option<&str> {
        let choice = if allow {
            &self.approve_once
        } else {
            &self.reject_once
        };
        choice.as_ref().map(|choice| choice.label.as_str())
    }

    pub fn reply(&self, allow: bool) -> Value {
        let selected = if allow {
            &self.approve_once
        } else {
            &self.reject_once
        };
        let outcome = selected.as_ref().map_or_else(
            || json!({"outcome":"cancelled"}),
            |choice| json!({"outcome":"selected","optionId":choice.id}),
        );
        json!({"jsonrpc":"2.0","id":self.rpc_id,"result":{"outcome":outcome}})
    }
}

type Probe = fn(&str, &Path) -> auth::Status;

pub(super) fn admitted_modes(id: &str) -> &'static [EditMode] {
    use airk_core::workbench_owner::agent_catalog::{self, AgentPlatform};

    agent_catalog::admitted_modes(id, AgentPlatform::current())
}

/// Claude is excluded until its coordinator server survives safe mode (1.9.x).
pub(super) fn children_available(id: &str) -> bool {
    id == "copilot"
}

pub(super) fn picker_clients(probe: Option<Probe>) -> Vec<WorkbenchClientCapability> {
    thread::scope(|scope| {
        let probes: Vec<_> = airk_core::workbench_owner::agent_catalog::workbench_adapters()
            .map(|id| {
                (
                    id,
                    scope.spawn(move || {
                        let executable = claude::configured_executable(id);
                        let status = executable
                            .as_deref()
                            .zip(probe)
                            .map(|(path, check)| check(id, path));
                        let version = executable
                            .as_deref()
                            .filter(|_| probe.is_some())
                            .and_then(|path| auth::version(id, path));
                        (
                            executable.and_then(|path| path.into_os_string().into_string().ok()),
                            status,
                            version,
                        )
                    }),
                )
            })
            .collect();
        probes
            .into_iter()
            .map(|(id, probe)| {
                let (executable, status, version) = probe.join().unwrap_or_default();
                let mut client = picker_client(id, executable, status);
                client.vendor_version = version;
                client
            })
            .collect()
    })
}

fn picker_client(
    id: &str,
    executable: Option<String>,
    status: Option<auth::Status>,
) -> WorkbenchClientCapability {
    let modes = admitted_modes(id);
    let (version, destination, reason) = match id {
        "claude" => (claude::ADAPTER_VERSION, claude::NATIVE_DESTINATION, None),
        "copilot" => (
            ADAPTER_VERSION,
            Client::Copilot.destination(),
            Some("Ask before editing"),
        ),
        "grok" => (
            ADAPTER_VERSION,
            Client::Grok.destination(),
            Some(grok::LIMITS),
        ),
        "agy" => (
            ADAPTER_VERSION,
            Client::Antigravity.destination(),
            Some(antigravity::LIMITS),
        ),
        "codex" => (codex::ADAPTER_VERSION, codex::DESTINATION, None),
        _ => unreachable!("picker identity has a fixed owner"),
    };
    let available =
        executable.is_some() && status != Some(auth::Status::SignedOut) && !modes.is_empty();
    let status_label = match status {
        Some(auth::Status::SignedOut) => Some(auth::login_command(id).map_or_else(
            || "Not signed in. Complete sign-in in the agent CLI.".to_owned(),
            |command| format!("Not signed in. Run `{command}`."),
        )),
        Some(auth::Status::SignedIn(route)) => Some(match reason {
            Some(reason) => format!("{route}. {reason}"),
            None => route.into(),
        }),
        Some(auth::Status::Unavailable) => Some(match reason {
            Some(reason) => format!("Sign-in unverified. {reason}"),
            None => "Sign-in and billing route unverified".into(),
        }),
        None if executable.is_none() => Some("Client executable unavailable".into()),
        None if id == "copilot" => Some("Sign-in unverified. Ask before editing".into()),
        None => reason.map(str::to_owned),
    };
    WorkbenchClientCapability {
        permission: None,
        vendor_version: None,
        adapter_id: id.into(),
        adapter_version: version.into(),
        destination: destination.into(),
        executable,
        available,
        edit_modes: if available {
            modes.to_vec()
        } else {
            Vec::new()
        },
        status_label,
        write_root_enforced: false,
        children_available: available && children_available(id),
        billing: WorkbenchBilling::Unknown,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn copilot_recorded_permission_request_shows_its_exact_patch() {
        let mut frames: Vec<Value> =
            include_str!("../../tests/fixtures/copilot-acp-edit/permission.jsonl")
                .lines()
                .map(|line| serde_json::from_str(line).unwrap())
                .collect();
        let mut session = Session::new(Client::Copilot);
        session.stage = Stage::Prompt;
        session.vendor_id = Some("fixture-session".into());
        session.prompt_id = PROMPT;
        // The capture client used a different number for its prompt.
        frames[4]["id"] = json!(PROMPT);
        let mode = EditMode::AskBeforeEditing;
        let cwd = Path::new(".");
        assert!(matches!(
            session.update(&frames[0], mode, cwd),
            Update::ToolProgress
        ));
        let Update::Permission(permission) = session.update(&frames[1], mode, cwd) else {
            panic!("permission request absent");
        };
        assert_eq!(permission.reply(false), frames[2]);
        assert_eq!(permission.label(true), Some("Allow once"));
        let review = permission.review.expect("Copilot sent a proposed patch");
        assert_eq!(review.sections.len(), 1);
        assert!(matches!(
            review.sections[0].label,
            airk_core::service_events::workbench_lifecycle::WorkbenchChangeLabel::Patch
        ));
        assert_eq!(
            review.sections[0].text,
            "@@ -1,1 +1,1 @@\n-original sample\n+edited sample\n"
        );
        assert!(matches!(
            session.update(&frames[3], mode, cwd),
            Update::ToolProgress
        ));
        assert!(matches!(
            session.update(&frames[4], mode, cwd),
            Update::Finished { failed: false }
        ));

        let mut unmatched = frames[1].clone();
        unmatched["id"] = json!(1);
        unmatched["params"]["toolCall"]["rawInput"]["fileName"] = json!("another.txt");
        let Update::Permission(permission) = session.update(&unmatched, mode, cwd) else {
            panic!("a mismatched review should not prevent a permission question");
        };
        assert!(permission.review.is_none());
    }

    #[test]
    fn copilot_tool_update_can_supply_two_permissions_without_crossing_paths() {
        let mut session = Session::new(Client::Copilot);
        session.stage = Stage::Prompt;
        session.vendor_id = Some("active".into());
        session.prompt_id = PROMPT;
        let mode = EditMode::AskBeforeEditing;
        let cwd = Path::new(".");
        let update = json!({"jsonrpc":"2.0","method":"session/update","params":{
            "sessionId":"active","update":{"sessionUpdate":"tool_call_update","toolCallId":"shared",
                "content":[{"type":"diff","path":"first.txt","oldText":"old a","newText":"new a"},
                    {"type":"diff","path":"second.txt","oldText":"old b","newText":"new b"}]}}});
        assert!(matches!(
            session.update(&update, mode, cwd),
            Update::ToolProgress
        ));
        let ask = |id, path, tool| {
            json!({"jsonrpc":"2.0","id":id,"method":"session/request_permission","params":{
            "sessionId":"active","toolCall":{"toolCallId":tool,"kind":"edit","locations":[{"path":path}]},
            "options":[{"kind":"reject_once","optionId":"deny"}]}})
        };
        for (id, path, tool, expected) in [
            (10, "second.txt", "different", None),
            (11, "unknown.txt", "shared", None),
            (12, "second.txt", "shared", Some("new b")),
            (13, "first.txt", "shared", Some("new a")),
            (14, "second.txt", "shared", None),
        ] {
            let Update::Permission(permission) = session.update(&ask(id, path, tool), mode, cwd)
            else {
                panic!("the request is still valid when no matching change is known");
            };
            assert_eq!(permission.path.as_deref(), Some(path));
            assert_eq!(
                permission
                    .review
                    .as_ref()
                    .map(|review| review.sections[1].text.as_str()),
                expected
            );
        }
    }

    #[test]
    fn copilot_launch_arguments_match_each_permission_mode() {
        for (mode, tools_and_permission) in [
            (EditMode::ReadOnly, &["view,grep,glob"][..]),
            (
                EditMode::AskBeforeEditing,
                &["view,grep,glob,apply_patch"][..],
            ),
            (EditMode::Automatic, &["view,grep,glob,apply_patch"][..]),
            (
                EditMode::FullAccess,
                &["view,grep,glob,apply_patch,bash,powershell", "--allow-all"][..],
            ),
        ] {
            let mut expected = vec![
                "--acp",
                "--model",
                "mai-code-2",
                "--no-auto-update",
                "--disable-builtin-mcps",
                "--no-custom-instructions",
                "--sync-session=off",
                "--disallow-temp-dir",
                "--available-tools",
            ];
            expected.extend_from_slice(tools_and_permission);
            assert_eq!(Client::Copilot.arguments(mode), expected, "{mode:?}");
        }
    }

    #[test]
    fn copilot_opens_a_private_stdio_server_and_reports_authentication_refusal() {
        let mut session = Session::new(Client::Copilot);
        let cwd = Path::new("C:/fixture");
        let server = json!({"name":"airk-workbench","command":"C:/AIRK/airk.exe",
            "args":["workbench","evidence-mcp"],"env":[{"name":"AIRK_WORKBENCH_EVIDENCE_PIPE","value":"opaque"}]});
        session.configure_evidence(Some(server.clone()));
        let initialized = json!({"jsonrpc":"2.0","id":INITIALIZE,"result":{"protocolVersion":1}});
        let Update::Send(request) = session.update(&initialized, EditMode::ReadOnly, cwd) else {
            panic!("expected a session request");
        };
        assert_eq!(request["method"], "session/new");
        assert_eq!(request["params"]["mcpServers"], json!([server]));
        let refusal = json!({"jsonrpc":"2.0","id":NEW_SESSION,
            "error":{"code":-32000,"message":"Authentication required"}});
        assert!(matches!(
            session.update(&refusal, EditMode::ReadOnly, cwd),
            Update::SignInRequired(_)
        ));
    }

    #[test]
    fn copilot_distinguishes_folder_trust_from_ambiguous_profile_access() {
        let cwd = Path::new("C:/fixture/project");
        let auth = json!({"jsonrpc":"2.0","id":INITIALIZE,
            "error":{"code":-32000,"message":"Authentication required"}});
        let required = json!({"jsonrpc":"2.0","id":INITIALIZE,"error":{
            "code":-32000,"message":"Authentication required",
            "data":{"message":"Confirm folder trust"}
        }});
        let mut isolated = Session::new(Client::Copilot);
        assert!(matches!(
            isolated.update(&auth, EditMode::ReadOnly, cwd),
            Update::SignInRequired(_)
        ));
        let mut configured = Session::for_launch(Client::Copilot, true);
        let Update::CopilotRefused(unverified) = configured.update(&auth, EditMode::ReadOnly, cwd)
        else {
            panic!("configured Copilot must report unverified startup access");
        };
        let feedback = unverified.feedback(&auth, cwd);
        assert_eq!(
            feedback.code.as_deref(),
            Some("workbench_copilot_startup_access_unverified")
        );
        assert_eq!(feedback.reason, WorkbenchAgentFailureReason::AgentError);
        assert_eq!(feedback.message, "Authentication required");

        let Update::CopilotRefused(trust) = configured.update(&required, EditMode::ReadOnly, cwd)
        else {
            panic!("an explicit folder trust signal must take priority");
        };
        let feedback = trust.feedback_for(copilot_trust::Shell::PowerShell, &required, cwd);
        assert_eq!(
            feedback.code.as_deref(),
            Some("workbench_copilot_folder_trust_required")
        );
        assert_eq!(feedback.reason, WorkbenchAgentFailureReason::FolderTrust);
        assert_eq!(feedback.message, "Confirm folder trust");
        assert_eq!(
            feedback.command.as_deref(),
            Some("Set-Location -LiteralPath 'C:/fixture/project'; copilot")
        );
        assert_eq!(feedback.steps.len(), 3);
        assert!(
            feedback
                .recovery
                .contains("Set-Location -LiteralPath 'C:/fixture/project'; copilot")
        );
        let unverified = unverified.feedback_for(copilot_trust::Shell::PowerShell, &auth, cwd);
        assert_eq!(
            unverified.steps.last().map(String::as_str),
            Some(copilot_trust::SIGN_IN_STEP)
        );
        let mut crossed = required.clone();
        crossed["id"] = json!(NEW_SESSION);
        assert!(matches!(
            configured.update(&crossed, EditMode::ReadOnly, cwd),
            Update::Ignore
        ));
    }

    /// Rust-emitted semantic cases. The console test and the web Edge test
    /// both render these failures, so the two surfaces stay in parity.
    #[test]
    fn copilot_trust_feedback_cases() {
        use copilot_trust::Shell;
        let trust = json!({"jsonrpc":"2.0","id":INITIALIZE,"error":{
            "code":-32000,"message":"Authentication required",
            "data":{"message":"Confirm folder trust"}
        }});
        let auth = json!({"jsonrpc":"2.0","id":INITIALIZE,
            "error":{"code":-32000,"message":"Authentication required"}});
        let cases: Vec<Value> = [
            (
                "powershell_folder_trust",
                CopilotStartupRefusal::FolderTrustRequired,
                &trust,
                Shell::PowerShell,
                r"C:\Fixture\o'neil $HOME `tick` project",
            ),
            (
                "posix_startup_access_unverified",
                CopilotStartupRefusal::StartupAccessUnverified,
                &auth,
                Shell::Posix,
                "/fixture/o'neil $HOME `tick` project",
            ),
            (
                "posix_command_refused",
                CopilotStartupRefusal::FolderTrustRequired,
                &trust,
                Shell::Posix,
                "/fixture/line\nbreak",
            ),
        ]
        .into_iter()
        .map(|(name, refusal, frame, shell, folder)| {
            let failure = refusal.feedback_for(shell, frame, Path::new(folder));
            json!({
                "name":name,"folder":folder,
                "console_lines":failure.recovery_lines(),"failure":failure,
            })
        })
        .collect();
        assert_eq!(
            cases[0]["failure"]["command"],
            r"Set-Location -LiteralPath 'C:\Fixture\o''neil $HOME `tick` project'; copilot"
        );
        assert_eq!(
            cases[1]["failure"]["command"],
            r"cd '/fixture/o'\''neil $HOME `tick` project' && copilot"
        );
        assert!(cases[2]["failure"].get("command").is_none());
        let value = json!({"schema":"airk.workbench.copilot-trust-feedback-cases/1","cases":cases});
        let text = serde_json::to_string_pretty(&value).unwrap() + "\n";
        let path = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../fixtures/split/i2/workbench_lifecycle/copilot_trust_feedback.json");
        if std::env::var_os("AIRK_WRITE_COPILOT_TRUST_CASES").as_deref()
            == Some(std::ffi::OsStr::new("1"))
        {
            std::fs::write(&path, &text).unwrap();
        }
        let saved = std::fs::read_to_string(&path)
            .unwrap_or_default()
            .replace("\r\n", "\n");
        assert!(
            saved == text,
            "regenerate with AIRK_WRITE_COPILOT_TRUST_CASES=1 cargo test -p airkctl --lib copilot_trust_feedback_cases"
        );
    }

    #[test]
    fn grok_and_antigravity_forward_the_turn_stdio_descriptor_in_full_access() {
        let initialized = json!({"jsonrpc":"2.0","id":INITIALIZE,"result":{"protocolVersion":1}});
        let server = json!({"name":"airk-workbench","command":"C:/AIRK/airk.exe",
            "args":["workbench","evidence-mcp"],
            "env":[{"name":"AIRK_WORKBENCH_EVIDENCE_PIPE","value":"fixture-locator"}]});
        for client in [Client::Grok, Client::Antigravity] {
            let mut session = Session::new(client);
            session.configure_evidence(Some(server.clone()));
            let Update::Send(message) =
                session.update(&initialized, EditMode::FullAccess, Path::new("C:/fixture"))
            else {
                panic!("expected ACP session/new")
            };
            assert_eq!(message["method"], "session/new");
            assert_eq!(message["params"]["mcpServers"], json!([server]));
        }
    }

    #[test]
    fn workbench_picker_does_not_infer_permissions_from_an_executable_or_hooks() {
        let executable = Some("C:/fixture/client.exe".to_owned());
        let copilot = picker_client(
            "copilot",
            executable.clone(),
            Some(auth::Status::Unavailable),
        );
        assert_eq!(
            copilot.edit_modes,
            [
                EditMode::FullAccess,
                EditMode::AskBeforeEditing,
                EditMode::ReadOnly
            ]
        );
        assert!(!copilot.write_root_enforced);
        assert!(copilot.status_label.unwrap().contains("Sign-in unverified"));
        assert!(matches!(copilot.billing, WorkbenchBilling::Unknown));
        for id in ["grok", "agy"] {
            let entry = picker_client(id, executable.clone(), Some(auth::Status::Unavailable));
            assert_eq!(entry.available, cfg!(windows));
            if cfg!(windows) {
                assert_eq!(entry.edit_modes, [EditMode::FullAccess]);
            } else {
                assert!(entry.edit_modes.is_empty());
            }
            assert!(!entry.children_available && !entry.write_root_enforced);
        }
    }

    #[test]
    fn workbench_picker_explains_unsupported_modes_without_a_login_instruction() {
        let rows = if cfg!(windows) {
            [
                (
                    "grok",
                    "Sign-in unverified. Full access only. Grok ACP cannot verify a restricted permission mode. Workbench child controls are unavailable.",
                ),
                (
                    "agy",
                    "Sign-in unverified. Full access only. Antigravity ACP can edit without approval. Workbench child controls are unavailable.",
                ),
            ]
        } else {
            [
                (
                    "grok",
                    "Sign-in unverified. Grok Workbench turns are supported on Windows only.",
                ),
                (
                    "agy",
                    "Sign-in unverified. Antigravity Workbench turns are supported on Windows only.",
                ),
            ]
        };
        for (id, label) in rows {
            let entry = picker_client(
                id,
                Some("C:/fixture/client.exe".to_owned()),
                Some(auth::Status::Unavailable),
            );
            assert_eq!(entry.available, cfg!(windows));
            assert_eq!(entry.status_label.as_deref(), Some(label));
        }
    }

    #[test]
    fn workbench_acp_keeps_login_guidance_for_explicit_authentication_refusal() {
        for (client, hint) in [
            (Client::Grok, "Sign in with grok login in a terminal."),
            (
                Client::Antigravity,
                "Sign in with agy acp --login in a terminal.",
            ),
        ] {
            let mut session = Session::new(client);
            let frame = json!({
                "jsonrpc": "2.0",
                "id": INITIALIZE,
                "error": {"code": -32000, "message": "Authentication required"}
            });
            assert!(matches!(
                session.update(&frame, EditMode::ReadOnly, Path::new(".")),
                Update::SignInRequired(actual) if actual == hint
            ));
        }
    }

    #[test]
    fn workbench_picker_preserves_signed_out_and_unsupported_states() {
        let executable = Some("C:/fixture/client.exe".to_owned());
        for (id, command) in [
            ("claude", "claude auth login"),
            ("copilot", "copilot login"),
            ("grok", "grok login"),
            ("agy", "agy acp --login"),
            ("codex", "codex login"),
        ] {
            let entry = picker_client(id, executable.clone(), Some(auth::Status::SignedOut));
            assert!(!entry.available);
            assert!(entry.edit_modes.is_empty());
            assert_eq!(
                entry.status_label.unwrap(),
                format!("Not signed in. Run `{command}`.")
            );
        }
        let entry = picker_client(
            "codex",
            executable.clone(),
            Some(auth::Status::SignedIn("OpenAI API key")),
        );
        assert!(entry.available);
        assert_eq!(
            entry.edit_modes,
            [
                EditMode::FullAccess,
                EditMode::Automatic,
                EditMode::AskBeforeEditing,
                EditMode::ReadOnly
            ]
        );
        assert!(!entry.write_root_enforced && !entry.children_available);
        assert_eq!(
            picker_client(
                "agy",
                executable,
                Some(auth::Status::SignedIn("Subscription"))
            )
            .available,
            cfg!(windows)
        );
    }

    #[test]
    fn passive_copilot_picker_displays_unverified_sign_in() {
        // This is the same passive picker the terminal uses. A known executable
        // says nothing about the current vendor sign-in.
        let entry = picker_client("copilot", Some("C:/fixture/copilot.exe".into()), None);
        assert!(entry.available);
        let detail = entry.status_label.unwrap();
        assert!(
            detail.contains("Sign-in unverified"),
            "Available · {detail}"
        );
        assert!(detail.contains("Ask before editing"));
    }

    #[test]
    fn picker_reports_unverified_modes_and_never_claims_root_enforcement() {
        let executable = Some("C:/fixture/client.exe".to_owned());
        for id in ["claude", "copilot", "grok", "agy", "codex"] {
            let entry = picker_client(id, executable.clone(), None);
            assert!(!entry.write_root_enforced);
            assert_eq!(entry.children_available, entry.available && id == "copilot");
            match id {
                "grok" | "agy" => {
                    assert_eq!(entry.available, cfg!(windows));
                    if cfg!(windows) {
                        assert_eq!(entry.edit_modes, [EditMode::FullAccess]);
                    } else {
                        assert!(entry.edit_modes.is_empty());
                    }
                }
                "copilot" => {
                    assert_eq!(
                        entry.edit_modes,
                        [
                            EditMode::FullAccess,
                            EditMode::AskBeforeEditing,
                            EditMode::ReadOnly
                        ]
                    );
                }
                _ => {}
            }
        }
    }

    #[test]
    fn full_access_acp_uses_vendor_bypass_and_preserves_the_private_server() {
        let cwd = Path::new("C:/fixture");
        let mode = EditMode::FullAccess;
        let server = json!({"name":"airk-workbench","command":"C:/fixture/airk.exe","args":["workbench","evidence-mcp"],"env":[]});
        for client in [Client::Grok, Client::Antigravity] {
            let mut session = Session::new(client);
            session.configure_evidence(Some(server.clone()));
            let Update::Send(request) = session.update(
                &json!({"jsonrpc":"2.0","id":1,"result":{"protocolVersion":1}}),
                mode,
                cwd,
            ) else {
                panic!("expected session admission request")
            };
            assert_eq!(request["params"]["mcpServers"], json!([server]));
            assert_eq!(
                request["params"]["_meta"]["yoloMode"].as_bool(),
                (client == Client::Grok).then_some(true)
            );
            assert_eq!(
                client
                    .arguments(mode)
                    .iter()
                    .any(|arg| arg == "--dangerously-skip-permissions"),
                client == Client::Antigravity
            );
            let result = json!({"jsonrpc":"2.0","id":2,"result":{
                "sessionId":"fixture-vendor-session",
                "_meta":{"antigravity":{"tier":{"id":"fixture-subscription"}}}
            }});
            assert!(
                matches!(session.update(&result, mode, cwd), Update::Ready(id) if id == "fixture-vendor-session")
            );
            let mode_update = json!({"jsonrpc":"2.0","method":"session/update","params":{
                "sessionId":"fixture-vendor-session","update":{"sessionUpdate":"current_mode_update","currentModeId":"default"}
            }});
            assert!(matches!(
                session.update(&mode_update, mode, cwd),
                Update::Ignore
            ));
        }
    }

    #[test]
    fn grok_does_not_release_prompt_without_an_effective_mode() {
        let mut session = Session::new(Client::Grok);
        let cwd = Path::new("C:/fixture");
        let mode = EditMode::AskBeforeEditing;
        let initialize = json!({"jsonrpc":"2.0","id":1,"result":{"protocolVersion":1}});
        assert!(matches!(
            session.update(&initialize, mode, cwd),
            Update::Send(_)
        ));
        let created = json!({"jsonrpc":"2.0","id":2,"result":{
            "sessionId":"grok-test",
            "configOptions":[
                {"id":"model","category":"model","currentValue":"grok-4.7"},
                {"id":"reasoning_effort","category":"thought_level","currentValue":"high"}
            ],
            "_meta":{"x.ai/sessionConfig":{"options":[{"id":"high","category":"mode"}]}}
        }});
        assert!(matches!(session.update(&created, mode, cwd), Update::Lost));
    }

    #[test]
    fn copilot_rechecks_permissions_and_model_after_mode_configuration() {
        let cwd = Path::new("C:/fixture");
        for (mode, expected, wrong) in [
            (EditMode::AskBeforeEditing, "off", "on"),
            (EditMode::FullAccess, "on", "off"),
        ] {
            let default_options = || {
                vec![
                    json!({"id":"mode","currentValue":COPILOT_AGENT}),
                    json!({"id":"allow_all","currentValue":expected}),
                    json!({"id":"model","currentValue":COPILOT_MODEL}),
                ]
            };
            for scenario in [
                "verified",
                "opposite allow state",
                "changed model",
                "no allow state",
                "no model",
                "duplicate model",
            ] {
                let mut session = Session::new(Client::Copilot);
                let initialize = json!({"jsonrpc":"2.0","id":1,"result":{"protocolVersion":1}});
                assert!(matches!(
                    session.update(&initialize, mode, cwd),
                    Update::Send(_)
                ));
                let created = json!({"jsonrpc":"2.0","id":2,"result":{
                    "sessionId":"copilot-test",
                    "models":{"currentModelId":COPILOT_MODEL},
                    "modes":{"currentModeId":"different"},
                    "configOptions":[
                        {"id":"allow_all","currentValue":expected},
                        {"id":"mode","currentValue":"different","options":[{"value":COPILOT_AGENT}]}
                    ]
                }});
                let Update::Send(request) = session.update(&created, mode, cwd) else {
                    panic!("mode config request was not emitted");
                };
                assert_eq!(request["method"], "session/set_config_option");
                let mut options = default_options();
                match scenario {
                    "opposite allow state" => options[1]["currentValue"] = json!(wrong),
                    "changed model" => options[2]["currentValue"] = json!("other-model"),
                    "no allow state" => {
                        options.remove(1);
                    }
                    "no model" => {
                        options.remove(2);
                    }
                    "duplicate model" => {
                        options.push(json!({"id":"model","currentValue":"other-model"}))
                    }
                    _ => {}
                }
                let configured = json!({"jsonrpc":"2.0","id":3,"result":{"configOptions":options}});
                match session.update(&configured, mode, cwd) {
                    Update::Ready(id) if scenario == "verified" => assert_eq!(id, "copilot-test"),
                    Update::Lost if scenario != "verified" => {}
                    _ => panic!("incorrect dispatch permission for {scenario}"),
                }
            }
        }
    }

    #[test]
    fn antigravity_requires_matching_effective_mode_from_config_reply() {
        let cwd = Path::new("C:/fixture");
        let mode = EditMode::Automatic;
        for actual in ["default", "accept-edits"] {
            let mut session = Session::new(Client::Antigravity);
            let initialize = json!({"jsonrpc":"2.0","id":1,"result":{"protocolVersion":1}});
            assert!(matches!(
                session.update(&initialize, mode, cwd),
                Update::Send(_)
            ));
            let created = json!({"jsonrpc":"2.0","id":2,"result":{
                "sessionId":"agy-test",
                "_meta":{"antigravity":{"tier":{"id":"fixture-subscription"}}},
                "modes":{"currentModeId":"default"},
                "configOptions":[{"id":"mode","currentValue":"default","options":[{"value":"accept-edits"}]}]
            }});
            let Update::Send(request) = session.update(&created, mode, cwd) else {
                panic!("the adapter must request the advertised mode");
            };
            assert_eq!(request["method"], "session/set_config_option");
            assert_eq!(request["params"]["value"], "accept-edits");
            let changed = json!({"jsonrpc":"2.0","id":3,"result":{
                "configOptions":[{"id":"mode","currentValue":actual}]
            }});
            match session.update(&changed, mode, cwd) {
                Update::Ready(id) if actual == "accept-edits" => assert_eq!(id, "agy-test"),
                Update::Lost if actual == "default" => {}
                _ => panic!("incorrect readiness for {actual}"),
            }
        }
    }
}
