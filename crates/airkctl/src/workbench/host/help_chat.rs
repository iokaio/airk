// SPDX-License-Identifier: Apache-2.0
//! Host-owned Release Help over Claude's in-process MCP transport.
use super::{EditMode, History, Refusal, TurnKind, valid_id};
use crate::workbench::HELP_CHAT_SKILL;
use airk_core::{
    service::{ControlMethod, ControlResponse, ToolResponseMode, ToolSelection},
    usage::ClientFamily,
    workbench_packet::VisibleSkill,
};
use serde_json::{Value, json};
use std::{path::PathBuf, sync::mpsc, time::Duration};

pub(super) const UNAVAILABLE: Refusal = "workbench_help_read_only_unavailable";
pub(super) const AUTH_UNAVAILABLE: Refusal = "workbench_help_api_key_required";
const SCOPE_REFUSED: Refusal = "workbench_help_scope_refused";
const SERVER: &str = "airk-help";
const TOOL: &str = "airk_help";
const QUALIFIED_TOOL: &str = "mcp__airk-help__airk_help";
pub(super) const MODE: &str = "dontAsk";

pub(super) fn selected(skill: Option<&VisibleSkill>) -> bool {
    skill.is_some_and(|skill| skill.name == HELP_CHAT_SKILL)
}

pub(super) fn require(
    adapter: &str,
    history: &History,
    kind: TurnKind,
    mode: EditMode,
    includes_context: bool,
) -> Result<(), Refusal> {
    if adapter != "claude" {
        return Err(UNAVAILABLE);
    }
    if history != &History::Fresh
        || kind != TurnKind::ReadOnly
        || mode != EditMode::ReadOnly
        || includes_context
    {
        return Err(SCOPE_REFUSED);
    }
    Ok(())
}

pub(super) fn has_api_key(key: Option<&str>) -> bool {
    key.is_some_and(|key| !key.trim().is_empty())
}

pub(super) fn installed_runtime() -> Option<PathBuf> {
    #[cfg(all(windows, debug_assertions, feature = "test-support"))]
    if super::super::client_folders::fixture_active() {
        return None;
    }
    let crate::install::Discovery::Verified(installation) = crate::install::discover() else {
        return None;
    };
    (std::env::current_exe().ok()?.canonicalize().ok()?
        == installation.airkctl.canonicalize().ok()?)
    .then(|| PathBuf::from(installation.record.locations.state))
}

pub(super) fn arguments() -> Vec<String> {
    [
        "-p".into(),
        "--input-format=stream-json".into(),
        "--output-format=stream-json".into(),
        "--verbose".into(),
        "--include-partial-messages".into(),
        "--replay-user-messages".into(),
        "--bare".into(),
        "--restricted".into(),
        "--strict-mcp-config".into(),
        "--disable-slash-commands".into(),
        "--setting-sources=".into(),
        "--no-session-persistence".into(),
        "--tools".into(),
        String::new(),
        format!("--permission-mode={MODE}"),
        format!("--allowed-tools={QUALIFIED_TOOL}"),
        "--mcp-config".into(),
        json!({"mcpServers":{(SERVER):{"type":"sdk","name":SERVER}}}).to_string(),
    ]
    .into()
}

pub(super) fn probe(id: &str) -> Value {
    json!({"type":"control_request","request_id":id,"request":{"subtype":"mcp_status"}})
}

fn exact_server(value: &Value) -> Option<&Value> {
    let [server] = value.as_array()?.as_slice() else {
        return None;
    };
    (server["name"] == SERVER && server["status"] == "connected" && server["source"] == "sdk")
        .then_some(server)
}

pub(super) fn status_verified(response: &Value) -> bool {
    if response["subtype"] != "success" {
        return false;
    }
    let Some(server) = exact_server(&response["response"]["mcpServers"]) else {
        return false;
    };
    let Some([tool]) = server["tools"].as_array().map(Vec::as_slice) else {
        return false;
    };
    tool["name"] == TOOL || tool["name"] == QUALIFIED_TOOL
}

pub(super) fn version(response: &Value) -> Option<u32> {
    // 2.1.296 is the first protocol version to report its executable
    // version before a user frame. Earlier bare-mode contracts also vary.
    let version = response["claude_code_version"].as_str()?;
    let patch = version.strip_prefix("2.1.")?.parse::<u32>().ok()?;
    (patch >= 296).then_some(patch)
}

pub(super) fn init_verified(frame: &Value, startup_version: Option<u32>) -> bool {
    if startup_version.is_none()
        || version(frame) != startup_version
        || frame["permissionMode"] != MODE
        || exact_server(&frame["mcp_servers"]).is_none()
        || !frame["plugins"].as_array().is_some_and(Vec::is_empty)
    {
        return false;
    }
    let Some(tools) = frame["tools"].as_array() else {
        return false;
    };
    tools.iter().filter(|tool| **tool == QUALIFIED_TOOL).count() == 1
        && tools
            .iter()
            .all(|tool| tool == QUALIFIED_TOOL || tool == "EndConversation")
}

pub(super) struct Session {
    root: PathBuf,
    evidence: Option<crate::workbench::recording::EvidenceRelay>,
    pub version: Option<u32>,
    pub listed: bool,
    pub probe_sent: bool,
    pub runtime_verified: bool,
    pending: Option<mpsc::Receiver<Value>>,
    #[cfg(all(test, windows))]
    pub read_override: Option<fn(PathBuf, String) -> Option<Value>>,
}

impl Session {
    pub fn new(root: PathBuf) -> Self {
        Self {
            root,
            evidence: None,
            version: None,
            listed: false,
            probe_sent: false,
            runtime_verified: false,
            pending: None,
            #[cfg(all(test, windows))]
            read_override: None,
        }
    }

    pub fn configure_evidence(&mut self, evidence: crate::workbench::recording::EvidenceRelay) {
        self.evidence = Some(evidence);
    }

    pub fn handle(&mut self, frame: &Value, prompted: bool) -> Result<Option<Value>, Refusal> {
        let id = frame["request_id"]
            .as_str()
            .filter(|s| valid_id(s))
            .ok_or(UNAVAILABLE)?;
        let request = &frame["request"];
        if request["subtype"] != "mcp_message" || request["server_name"] != SERVER {
            return Err(UNAVAILABLE);
        }
        let message = &request["message"];
        if message["jsonrpc"] != "2.0" {
            return Err(UNAVAILABLE);
        }
        let rpc_id = &message["id"];
        let result = match message["method"].as_str() {
            Some("notifications/initialized") if message.get("id").is_none() => {
                return Ok(Some(reply(id, json!({"jsonrpc":"2.0","result":{}}))));
            }
            Some(method) if rpc_id.is_i64() || rpc_id.as_str().is_some_and(valid_id) => {
                match method {
                    "initialize" => success(
                        rpc_id,
                        json!({
                            "protocolVersion":"2024-11-05",
                            "capabilities":{"tools":{}},
                            "serverInfo":{"name":SERVER,"version":"1"}
                        }),
                    ),
                    "ping" => success(rpc_id, json!({})),
                    "tools/list" => {
                        self.listed = true;
                        success(
                            rpc_id,
                            json!({"tools":[{
                                "name": TOOL, "description":"Look up an AIRK release Help topic.",
                                "inputSchema":{"type":"object","properties":{"topic":{"type":"string"}},
                                    "required":["topic"],"additionalProperties":false},
                                "annotations":{"readOnlyHint":true}
                            }]}),
                        )
                    }
                    "tools/call" => {
                        let params = &message["params"];
                        let topic = params["arguments"]["topic"].as_str().filter(|topic| {
                            !topic.is_empty()
                                && topic.len() <= 80
                                && topic.bytes().all(|byte| {
                                    byte.is_ascii_lowercase()
                                        || byte.is_ascii_digit()
                                        || byte == b'-'
                                })
                        });
                        if prompted
                            && self.runtime_verified
                            && self.pending.is_none()
                            && params["name"] == TOOL
                            && params.as_object().is_some_and(|v| v.len() == 2)
                            && params["arguments"]
                                .as_object()
                                .is_some_and(|v| v.len() == 1)
                            && let Some(topic) = topic
                        {
                            self.read(id.to_owned(), rpc_id.clone(), topic.to_owned())?;
                            return Ok(None);
                        }
                        success(
                            rpc_id,
                            tool_error("Only the release Help topic lookup is available."),
                        )
                    }
                    _ => {
                        json!({"jsonrpc":"2.0","id":rpc_id,"error":{"code":-32601,"message":"Method unavailable"}})
                    }
                }
            }
            _ => return Err(UNAVAILABLE),
        };
        Ok(Some(reply(id, result)))
    }

    fn read(&mut self, id: String, rpc_id: Value, topic: String) -> Result<(), Refusal> {
        let (send, receive) = mpsc::sync_channel(1);
        let root = self.root.clone();
        let evidence = self.evidence.clone();
        let read = read_topic;
        #[cfg(all(test, windows))]
        let read = self.read_override.unwrap_or(read);
        std::thread::Builder::new()
            .name("workbench-release-help".into())
            .spawn(move || {
                let result = if let Some(evidence) = evidence {
                    read_recorded_topic(evidence, &topic)
                } else {
                    read(root, topic.clone())
                }
                .filter(|result| release_reply(result, &topic))
                .unwrap_or_else(|| {
                    tool_error("Release Help could not verify the requested topic.")
                });
                let _ = send.send(reply(&id, success(&rpc_id, result)));
            })
            .map_err(|_| UNAVAILABLE)?;
        self.pending = Some(receive);
        Ok(())
    }

    pub fn take_reply(&mut self) -> Result<Option<Value>, Refusal> {
        let Some(pending) = &self.pending else {
            return Ok(None);
        };
        match pending.try_recv() {
            Ok(reply) => {
                self.pending = None;
                Ok(Some(reply))
            }
            Err(mpsc::TryRecvError::Empty) => Ok(None),
            Err(mpsc::TryRecvError::Disconnected) => Err(UNAVAILABLE),
        }
    }
}

fn read_recorded_topic(
    relay: crate::workbench::recording::EvidenceRelay,
    topic: &str,
) -> Option<Value> {
    use airk_ipc::workbench_recording::TurnEvidenceRequest;
    let runtime = crate::workbench::children::pipe::runtime().ok()?;
    runtime.block_on(async {
        relay
            .call(TurnEvidenceRequest::Call {
                tool: TOOL.to_owned(),
                arguments: serde_json::Map::from_iter([(
                    "topic".into(),
                    Value::String(topic.into()),
                )]),
            })
            .await
            .ok()
    })
}

fn read_topic(root: PathBuf, topic: String) -> Option<Value> {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .ok()?;
    let method = ControlMethod::ToolsCall {
        tool: TOOL.into(),
        arguments: serde_json::Map::from_iter([("topic".into(), Value::String(topic))]),
        selection: ToolSelection::Unselected,
        response_mode: ToolResponseMode::Full,
        usage_client: ClientFamily::Workbench,
        read_attempt: None,
    };
    runtime.block_on(async {
        let response = tokio::time::timeout(
            Duration::from_secs(5),
            airk_ipc::control::request_once(&root, method, env!("CARGO_PKG_VERSION"), None),
        )
        .await
        .ok()?
        .ok()?;
        match response {
            ControlResponse::ToolResult { result } => Some(result),
            _ => None,
        }
    })
}

fn release_reply(result: &Value, topic: &str) -> bool {
    let Some([part]) = result["content"].as_array().map(Vec::as_slice) else {
        return false;
    };
    let Some(body) = part["text"]
        .as_str()
        .and_then(|text| serde_json::from_str::<Value>(text).ok())
    else {
        return false;
    };
    result["isError"] != true
        && part["type"] == "text"
        && body["schema"] == 1
        && body["source"] == "bundled_usage_guidance"
        && body["version"] == env!("CARGO_PKG_VERSION")
        && body["topic"] == topic
}

fn success(id: &Value, result: Value) -> Value {
    json!({"jsonrpc":"2.0","id":id,"result":result})
}

fn reply(id: &str, response: Value) -> Value {
    json!({"type":"control_response","response":{"subtype":"success",
        "request_id":id,"response":{"mcp_response":response}}})
}

fn tool_error(text: &str) -> Value {
    json!({"isError":true,"content":[{"type":"text","text":text}]})
}
