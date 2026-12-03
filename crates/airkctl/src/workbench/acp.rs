// SPDX-License-Identifier: Apache-2.0
//! Agent Client Protocol v1 over the Workbench owner's private stdio link.
use super::claude;
use super::protocol::EditMode;
use crate::contract::workbench_owner::{WorkbenchBilling, WorkbenchClientCapability};
use serde_json::{Value, json};
use std::path::Path;

pub(super) const ADAPTER_VERSION: &str = "acp/1";

pub(super) fn copilot_arguments(mode: EditMode) -> Vec<String> {
    let tools = if mode == EditMode::ReadOnly {
        "view,grep,glob"
    } else {
        "view,grep,glob,edit,create"
    };
    [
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
    .collect()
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

    pub fn destination(self) -> &'static str {
        match self {
            Self::Copilot => "GitHub Copilot subscription",
            Self::Grok => "Grok subscription",
            Self::Antigravity => "Google Antigravity subscription",
        }
    }

    /// Only modes with a tested tool restriction and observable effective settings
    /// may receive workspace context. Provider mode names alone are insufficient.
    pub fn supported(self, mode: EditMode) -> bool {
        matches!(
            (self, mode),
            (
                Self::Copilot,
                EditMode::AskBeforeEditing | EditMode::ReadOnly
            )
        )
    }

    fn expected_mode(self, mode: EditMode) -> Option<&'static str> {
        match (self, mode) {
            (Self::Copilot, EditMode::AskBeforeEditing | EditMode::ReadOnly) => Some(COPILOT_AGENT),
            (Self::Antigravity, EditMode::Automatic) => Some("accept-edits"),
            (Self::Antigravity, EditMode::AskBeforeEditing) => Some("default"),
            (Self::Antigravity, EditMode::ReadOnly) => Some("plan"),
            _ => None,
        }
    }

    fn approved_session(self, session: &Value) -> bool {
        match self {
            Self::Copilot => {
                session["models"]["currentModelId"] == COPILOT_MODEL
                    && config_value(session, "allow_all") == Some("off")
            }
            Self::Grok => false,
            Self::Antigravity => session["_meta"]["antigravity"]["tier"]["id"]
                .as_str()
                .is_some_and(|id| !id.is_empty()),
        }
    }
}

const INITIALIZE: u64 = 1;
const NEW_SESSION: u64 = 2;
const SET_MODE: u64 = 3;
const PROMPT: u64 = 4;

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
}

pub(super) enum Update {
    Ignore,
    Send(Value),
    Ready(String),
    Text(String),
    Permission(Permission),
    Finished { failed: bool },
    Lost,
}

impl Session {
    pub fn new(client: Client) -> Self {
        Self {
            client,
            stage: Stage::Initialize,
            vendor_id: None,
            prompt_id: PROMPT - 1,
        }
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
        if frame.get("error").is_some() || !frame["result"].is_object() {
            return if self.stage == Stage::Prompt && frame["error"].is_object() {
                Update::Finished { failed: true }
            } else {
                Update::Lost
            };
        }
        let result = &frame["result"];
        match self.stage {
            Stage::Initialize if result["protocolVersion"] == 1 => {
                self.stage = Stage::Session;
                Update::Send(request(
                    NEW_SESSION,
                    "session/new",
                    json!({"cwd":cwd,"mcpServers":[]}),
                ))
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
                    || (config_value(result, "allow_all") == Some("off")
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
                Some("end_turn" | "cancelled" | "max_tokens" | "max_turn_requests" | "refusal") => {
                    Update::Finished {
                        failed: result["stopReason"] != "end_turn",
                    }
                }
                _ => Update::Lost,
            },
            Stage::Initialize => Update::Lost,
        }
    }

    pub fn prompt(&mut self, session: &str, content: Vec<String>) -> Option<Value> {
        self.prompt_id = self.prompt_id.checked_add(1)?;
        Some(prompt(self.prompt_id, session, content))
    }

    fn new_session(&mut self, result: &Value, mode: EditMode) -> Update {
        let Some(id) = result["sessionId"].as_str().filter(|id| valid_id(id)) else {
            return Update::Lost;
        };
        let Some(expected) = self.client.expected_mode(mode) else {
            return Update::Lost;
        };
        if !self.client.approved_session(result) {
            return Update::Lost;
        }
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
                    Some("agent_message_chunk") if self.stage == Stage::Prompt => {
                        match (
                            update["content"]["type"].as_str(),
                            update["content"]["text"].as_str(),
                        ) {
                            (Some("text"), Some(text)) => Update::Text(text.into()),
                            _ => Update::Ignore,
                        }
                    }
                    Some("current_mode_update") => {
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
                    Some("config_option_update") => {
                        if update["configOptions"].as_array().is_some_and(|options| {
                            options.iter().any(|option| {
                                (self.client == Client::Copilot
                                    && ((option["id"] == "allow_all"
                                        && option["currentValue"] != "off")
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
                Permission::parse(frame).map_or(Update::Lost, Update::Permission)
            }
            // Never service unknown calls or permission requests for other sessions.
            _ if frame.get("id").is_some() => Update::Lost,
            _ => Update::Ignore,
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
    pub path: Option<String>,
    pub edit: bool,
    pub approve_once: Option<String>,
    pub reject_once: Option<String>,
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
        let mut seen = std::collections::BTreeSet::new();
        for option in options {
            let id = option["optionId"]
                .as_str()
                .filter(|value| valid_id(value))?;
            if !seen.insert(id) {
                return None;
            }
        }
        let select = |kind| {
            options
                .iter()
                .find(|option| option["kind"] == kind)
                .and_then(|option| option["optionId"].as_str())
                .map(str::to_owned)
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
            path,
            edit: call["kind"] == "edit",
            approve_once: select("allow_once"),
            reject_once: select("reject_once"),
        })
    }

    pub fn reply(&self, allow: bool) -> Value {
        let selected = if allow {
            &self.approve_once
        } else {
            &self.reject_once
        };
        let outcome = selected.as_ref().map_or_else(
            || json!({"outcome":"cancelled"}),
            |id| json!({"outcome":"selected","optionId":id}),
        );
        json!({"jsonrpc":"2.0","id":self.rpc_id,"result":{"outcome":outcome}})
    }
}

pub(super) fn picker_clients() -> Vec<WorkbenchClientCapability> {
    let build = |id: &str,
                 adapter_version: &str,
                 destination: &str,
                 modes: &[EditMode],
                 reason: Option<&str>| {
        let executable = claude::configured_executable(id)
            .and_then(|path| path.into_os_string().into_string().ok());
        let available = executable.is_some() && !modes.is_empty();
        let label = if modes.is_empty() || available {
            reason
        } else {
            Some("Client executable unavailable")
        };
        WorkbenchClientCapability {
            adapter_id: id.into(),
            adapter_version: adapter_version.into(),
            destination: destination.into(),
            executable,
            available,
            edit_modes: if available {
                modes.to_vec()
            } else {
                Vec::new()
            },
            status_label: label.map(str::to_owned),
            write_root_enforced: false,
            children_available: available && matches!(id, "claude" | "copilot"),
            billing: WorkbenchBilling::Unknown,
        }
    };
    use EditMode::{AskBeforeEditing, Automatic, ReadOnly};
    vec![
        build(
            "claude",
            claude::ADAPTER_VERSION,
            claude::NATIVE_DESTINATION,
            &[Automatic, AskBeforeEditing, ReadOnly],
            None,
        ),
        build(
            "copilot",
            ADAPTER_VERSION,
            Client::Copilot.destination(),
            &[AskBeforeEditing, ReadOnly],
            Some("Ask before editing"),
        ),
        build(
            "grok",
            ADAPTER_VERSION,
            Client::Grok.destination(),
            &[],
            Some("Edit mode unverified"),
        ),
        build(
            "agy",
            ADAPTER_VERSION,
            Client::Antigravity.destination(),
            &[],
            Some("Edit mode unverified. Windows tool limits unavailable."),
        ),
        build(
            "codex",
            "app-server",
            "Codex",
            &[],
            Some("Open in terminal or copy verified prompt and attachment"),
        ),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn picker_reports_unverified_modes_and_never_claims_root_enforcement() {
        let entries = serde_json::to_value(picker_clients()).unwrap();
        let entries = entries.as_array().unwrap();
        assert_eq!(entries.len(), 5);
        let get = |id: &str| {
            entries
                .iter()
                .find(|entry| entry["adapter_id"] == id)
                .unwrap()
        };
        for id in ["grok", "agy", "codex"] {
            let entry = get(id);
            assert_eq!(entry["available"], false);
            assert_eq!(entry["edit_modes"], json!([]));
        }
        assert_eq!(get("grok")["status_label"], "Edit mode unverified");
        let copilot = get("copilot");
        if copilot["available"] == true {
            assert_eq!(
                copilot["edit_modes"],
                json!(["ask_before_editing", "read_only"])
            );
        }
        assert!(
            entries
                .iter()
                .all(|entry| entry["write_root_enforced"] == false)
        );
        for id in ["claude", "copilot"] {
            assert_eq!(get(id)["children_available"], get(id)["available"]);
        }
        for id in ["grok", "agy", "codex"] {
            assert_eq!(get(id)["children_available"], false);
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
        let created = json!({"jsonrpc":"2.0","id":2,"result":{"sessionId":"grok-test"}});
        assert!(matches!(session.update(&created, mode, cwd), Update::Lost));
    }

    #[test]
    fn copilot_rechecks_permissions_and_model_after_mode_configuration() {
        let cwd = Path::new("C:/fixture");
        let mode = EditMode::AskBeforeEditing;
        let default_options = || {
            vec![
                json!({"id":"mode","currentValue":COPILOT_AGENT}),
                json!({"id":"allow_all","currentValue":"off"}),
                json!({"id":"model","currentValue":COPILOT_MODEL}),
            ]
        };
        for scenario in [
            "verified",
            "allow all",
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
                    {"id":"allow_all","currentValue":"off"},
                    {"id":"mode","currentValue":"different","options":[{"value":COPILOT_AGENT}]}
                ]
            }});
            let Update::Send(request) = session.update(&created, mode, cwd) else {
                panic!("mode config request was not emitted");
            };
            assert_eq!(request["method"], "session/set_config_option");
            let mut options = default_options();
            match scenario {
                "allow all" => options[1]["currentValue"] = json!("on"),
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
