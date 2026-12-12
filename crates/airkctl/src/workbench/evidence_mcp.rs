// SPDX-License-Identifier: Apache-2.0
//! The vendor-facing stdio server for the exact turn read route.
use super::{
    children::pipe::{self, ToolEndpoint},
    native::ChildJob,
    recording::EvidenceRelay,
};
use airk_core::{
    identity::{Incarnation, framed_digest},
    tool_names::MCP_TOOLS,
};
use airk_ipc::workbench_recording::TurnEvidenceInput;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    io::{BufRead, BufReader, Read, Write},
    path::PathBuf,
    sync::Arc,
};

pub(super) const SERVER: &str = "airk-workbench";
const LOCATOR: &str = "AIRK_WORKBENCH_EVIDENCE_PIPE";
pub(super) const UNAVAILABLE: &str = "workbench_turn_evidence_unavailable";
// The raw UTF-8 parameters travel within a JSON string on I1. Keep
// room for escaping and the complete private recording envelope.
const FRAME_LIMIT: usize = (airk_ipc::workbench_recording::MAX_FRAME_BYTES - 2048) / 2;

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Frame {
    id: Incarnation,
    request: ToolRequest,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Reply {
    id: Incarnation,
    result: Result<Value, airk_ipc::workbench_recording::Code>,
}

pub(super) struct Configuration {
    executable: PathBuf,
    locator: String,
}

impl Configuration {
    // The verified vendor starts this stdio helper inside its own turn leaf.
    // The descriptor only names the private endpoint; membership proves access.
    pub fn for_endpoint(locator: String) -> anyhow::Result<Self> {
        Ok(Self {
            executable: std::env::current_exe()?.canonicalize()?,
            locator,
        })
    }

    pub fn claude(&self) -> Value {
        json!({
            "type":"stdio","command":self.executable,"args":["workbench","evidence-mcp"],
            "env":{LOCATOR:self.locator},
        })
    }

    pub fn codex(&self) -> String {
        // JSON double-quoted strings are compatible TOML basic strings for
        // the absolute native executable and ASCII locator.
        let command = json!(self.executable);
        let locator = json!(self.locator);
        format!(
            "mcp_servers={{ {SERVER}={{ command={command}, args=[\"workbench\",\"evidence-mcp\"], env={{ {LOCATOR}={locator} }} }} }}"
        )
    }

    pub fn acp(&self) -> Value {
        json!({
            "name":SERVER,"command":self.executable,"args":["workbench","evidence-mcp"],
            "env":[{"name":LOCATOR,"value":self.locator}]
        })
    }

    pub fn claude_tools() -> String {
        MCP_TOOLS
            .map(|tool| format!("mcp__{SERVER}__{tool}"))
            .join(",")
    }
}

pub(super) struct Endpoint {
    native: ToolEndpoint,
    relay: EvidenceRelay,
}

impl Endpoint {
    pub fn locator(&self) -> &str {
        &self.native.locator
    }

    pub fn revoke(&self) {
        self.relay.revoke();
    }
}

pub(super) fn bind(job: Arc<ChildJob>, relay: EvidenceRelay) -> anyhow::Result<Endpoint> {
    let relay = relay.leaf();
    let authority = relay.clone();
    let endpoint_relay = relay.clone();
    let native = ToolEndpoint::bind_until(
        job,
        async move { authority.generation_closed().await },
        move |_, frame: Frame| {
            let relay = endpoint_relay.clone();
            async move {
                if relay.generation_is_closed() {
                    return None;
                }
                let result = match frame.request {
                    ToolRequest::List => relay.tools().await,
                    ToolRequest::Call(input) => relay.call(input).await,
                };
                (!relay.generation_is_closed()).then_some(Reply {
                    id: frame.id,
                    result,
                })
            }
        },
    )?;
    Ok(Endpoint { native, relay })
}

/// Claude Code's safe mode drops every configured MCP server except the
/// in-process `sdk` kind, so the turn connection travels over the vendor's
/// own control channel. The host already owns that pipe to the exact child.
pub(super) struct SdkServer {
    relay: EvidenceRelay,
    requests: std::sync::mpsc::Sender<(String, Vec<u8>)>,
    answer: std::sync::mpsc::Sender<Value>,
    replies: std::sync::mpsc::Receiver<Value>,
}

impl SdkServer {
    pub fn descriptor() -> Value {
        json!({"type":"sdk","name":SERVER})
    }

    /// One worker answers messages in arrival order, as the stdio server does.
    pub fn start(relay: EvidenceRelay) -> anyhow::Result<Self> {
        let relay = relay.leaf();
        let (requests, queue) = std::sync::mpsc::channel::<(String, Vec<u8>)>();
        let (answer, replies) = std::sync::mpsc::channel();
        let refusals = answer.clone();
        let worker = relay.clone();
        std::thread::Builder::new()
            .name("workbench-evidence-sdk".into())
            .spawn(move || {
                let runtime = pipe::runtime().ok();
                for (id, message) in queue {
                    let reply = sdk_reply(&id, &message, |request| {
                        let runtime = runtime
                            .as_ref()
                            .ok_or_else(|| anyhow::anyhow!("evidence runtime unavailable"))?;
                        if worker.generation_is_closed() {
                            return Ok(None);
                        }
                        Ok(runtime
                            .block_on(async {
                                match request {
                                    ToolRequest::List => worker.tools().await,
                                    ToolRequest::Call(input) => worker.call(input).await,
                                }
                            })
                            .ok())
                    });
                    if answer.send(reply).is_err() {
                        return;
                    }
                }
            })?;
        Ok(Self {
            relay,
            requests,
            answer: refusals,
            replies,
        })
    }

    /// Returns true when the frame belongs to this server. The host reads it
    /// only from the stdout pipe of the exact child it launched for the turn.
    /// `calls_open` is true only after that child's init frame reported this
    /// server connected and bound the vendor session, while the turn is live.
    /// Before then the handshake and catalog are served, but a tool call is
    /// refused without reaching the relay, so it returns no data.
    pub fn accept(&self, frame: &Value, calls_open: bool) -> bool {
        let request = &frame["request"];
        if frame["type"] != "control_request"
            || request["subtype"] != "mcp_message"
            || request["server_name"] != SERVER
        {
            return false;
        }
        let Some(id) = frame["request_id"]
            .as_str()
            .filter(|id| !id.is_empty() && id.len() <= 256 && !id.chars().any(char::is_control))
        else {
            return true;
        };
        let Ok(message) = serde_json::to_vec(&request["message"]) else {
            return true;
        };
        if !calls_open && request["message"]["method"] == "tools/call" {
            let refusal = json!({"jsonrpc":"2.0","id":request["message"]["id"],
                "error":{"code":-32000,"message":UNAVAILABLE}});
            let _ = self.answer.send(control_reply(id, refusal));
            return true;
        }
        let _ = self.requests.send((id.to_owned(), message));
        true
    }

    pub fn take_replies(&self) -> Vec<Value> {
        self.replies.try_iter().collect()
    }

    pub fn revoke(&self) {
        self.relay.revoke();
    }
}

fn sdk_reply(
    request_id: &str,
    message: &[u8],
    relay: impl Fn(ToolRequest) -> anyhow::Result<Option<Value>>,
) -> Value {
    let mcp = if message.len() > FRAME_LIMIT {
        json!({"jsonrpc":"2.0","id":null,"error":{"code":-32600,"message":"Invalid MCP request"}})
    } else {
        match response(message, &relay) {
            Ok(Some(reply)) => reply,
            // Claude answers every control request; a notification gets an empty result.
            Ok(None) => json!({"jsonrpc":"2.0","result":{}}),
            Err(_) => {
                let id = serde_json::from_slice::<Value>(message)
                    .ok()
                    .map_or(Value::Null, |message| message["id"].clone());
                json!({"jsonrpc":"2.0","id":id,"error":{"code":-32000,"message":UNAVAILABLE}})
            }
        }
    };
    control_reply(request_id, mcp)
}

fn control_reply(request_id: &str, mcp: Value) -> Value {
    json!({"type":"control_response","response":{"subtype":"success",
        "request_id":request_id,"response":{"mcp_response":mcp}}})
}

/// The Claude init frame must report the turn server as connected.
pub(super) fn claude_init_connected(frame: &Value) -> bool {
    frame["mcp_servers"].as_array().is_some_and(|servers| {
        servers
            .iter()
            .filter(|server| server["name"] == SERVER)
            .any(|server| server["status"] == "connected")
    })
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
enum ToolRequest {
    List,
    Call(TurnEvidenceInput),
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct McpRequest {
    jsonrpc: String,
    method: String,
    id: Option<Value>,
    params: Option<Box<serde_json::value::RawValue>>,
}

pub(super) fn serve(input: &mut dyn Read, output: &mut dyn Write) -> u8 {
    let Some(locator) = std::env::var(LOCATOR)
        .ok()
        .filter(|value| value.len() <= 160)
    else {
        return 1;
    };
    #[cfg(all(windows, debug_assertions, feature = "test-support"))]
    super::claude::observe_i4_acp(super::claude::I4AcpObservation::BridgeEntered);
    serve_on(&locator, input, output)
}

pub(super) fn serve_on(locator: &str, input: &mut dyn Read, output: &mut dyn Write) -> u8 {
    let Ok(runtime) = pipe::runtime() else {
        return 8;
    };
    let relay = |request| {
        let id = super::protocol::new_id().map_err(anyhow::Error::msg)?;
        let reply: Reply = pipe::invoke_tool(&runtime, locator, &Frame { id, request })?;
        anyhow::ensure!(reply.id == id, "Workbench evidence reply binding mismatch");
        Ok(reply.result.ok())
    };
    let mut reader = BufReader::new(input);
    loop {
        let mut line = Vec::new();
        match reader
            .by_ref()
            .take((FRAME_LIMIT + 1) as u64)
            .read_until(b'\n', &mut line)
        {
            Ok(0) => return 0,
            Ok(1..=FRAME_LIMIT) if line.last() == Some(&b'\n') => {}
            _ => return 1,
        }
        match response(&line, &relay) {
            Ok(Some(response)) => {
                if serde_json::to_writer(&mut *output, &response).is_err()
                    || writeln!(output).is_err()
                    || output.flush().is_err()
                {
                    return 8;
                }
            }
            Ok(None) => {}
            Err(_) => return 1,
        }
    }
}

fn response(
    line: &[u8],
    relay: &impl Fn(ToolRequest) -> anyhow::Result<Option<Value>>,
) -> anyhow::Result<Option<Value>> {
    let error = |id, code, message| json!({"jsonrpc":"2.0","id":id,"error":{"code":code,"message":message}});
    let malformed = || {
        let refusal = relay(ToolRequest::Call(TurnEvidenceInput::Malformed {
            frame_sha256: framed_digest(b"airk.workbench.mcp-frame/1", &[line]),
        }))?;
        let mut response = error(Value::Null, -32600, "Invalid MCP request");
        if let Some(refusal) = refusal {
            response["error"]["data"] = refusal;
        }
        Ok(Some(response))
    };
    let Ok(frame) = serde_json::from_slice::<McpRequest>(line) else {
        return malformed();
    };
    if frame.jsonrpc != "2.0"
        || frame
            .id
            .as_ref()
            .is_some_and(|id| !(id.is_i64() || id.is_string()))
    {
        return malformed();
    }
    if frame.method == "tools/call" {
        let result = if frame.id.is_some() {
            relay(ToolRequest::Call(TurnEvidenceInput::Parameters {
                json: frame.params.map(|raw| raw.get().to_owned()),
            }))?
            .unwrap_or_else(
                || json!({"isError":true,"content":[{"type":"text","text":UNAVAILABLE}]}),
            )
        } else {
            return malformed();
        };
        return Ok(frame
            .id
            .map(|id| json!({"jsonrpc":"2.0","id":id,"result":result})));
    }
    let Some(id) = frame.id else {
        return Ok(None);
    };
    let result = match frame.method.as_str() {
        "initialize" => {
            relay(ToolRequest::List)?;
            let params = frame
                .params
                .as_ref()
                .and_then(|raw| serde_json::from_str::<Value>(raw.get()).ok());
            let requested = params
                .as_ref()
                .and_then(|params| params["protocolVersion"].as_str());
            let version = requested
                .filter(|version| {
                    matches!(
                        *version,
                        "2024-11-05" | "2025-03-26" | "2025-06-18" | "2025-11-25"
                    )
                })
                .unwrap_or("2025-11-25");
            json!({"protocolVersion":version,"capabilities":{"tools":{}},"serverInfo":{"name":SERVER,"version":"1"}})
        }
        "ping" => {
            relay(ToolRequest::List)?;
            json!({})
        }
        "tools/list" => match relay(ToolRequest::List)? {
            Some(list) => {
                #[cfg(all(windows, debug_assertions, feature = "test-support"))]
                super::claude::observe_i4_acp(super::claude::I4AcpObservation::BridgeServedList);
                list
            }
            None => return Ok(Some(error(id, -32000, UNAVAILABLE))),
        },
        _ => return Ok(Some(error(id, -32601, "Unknown MCP method"))),
    };
    Ok(Some(json!({"jsonrpc":"2.0","id":id,"result":result})))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dispatch_preserves_unknown_and_invalid_arguments_for_witnessing() {
        let rejected =
            json!({"isError":true,"structuredContent":{"error":{"code":"fixture_refusal"}}});
        for params in [
            r#"{"name":"unknown_tool","arguments":{ "x": 1 }}"#,
            r#"{"name":"find_code","arguments":["invalid"]}"#,
        ] {
            let message =
                format!(r#"{{"jsonrpc":"2.0","id":1,"method":"tools/call","params":{params}}}"#);
            let reply = response(message.as_bytes(), &|request| {
                let ToolRequest::Call(TurnEvidenceInput::Parameters { json: Some(raw) }) = request
                else {
                    panic!("the entire tool attempt must reach the service");
                };
                assert_eq!(raw, params);
                Ok(Some(rejected.clone()))
            })
            .unwrap()
            .unwrap();
            assert_eq!(reply["result"], rejected);
        }
        let raw = br#"{"jsonrpc":"2.0","method":"tools/call""#;
        let reply = response(raw, &|request| {
            assert!(matches!(
                request,
                ToolRequest::Call(TurnEvidenceInput::Malformed { .. })
            ));
            Ok(Some(rejected.clone()))
        })
        .unwrap()
        .unwrap();
        assert_eq!(reply["error"]["code"], -32600);
        assert_eq!(reply["error"]["data"], rejected);
    }

    #[test]
    fn a_lost_pipe_produces_no_mcp_response() {
        for request in [
            br#"{"jsonrpc":"2.0","id":1,"method":"initialize"}"#.as_slice(),
            br#"{"jsonrpc":"2.0","id":2,"method":"ping"}"#.as_slice(),
            br#"{"jsonrpc":"2.0","id":3,"method":"tools/list"}"#.as_slice(),
            br#"{"jsonrpc":"2.0","id":4,"method":"tools/call","params":{"name":"airk_help"}}"#
                .as_slice(),
            br#"{"jsonrpc":"2.0","id":5,"method":"tools/call""#.as_slice(),
        ] {
            let error =
                response(request, &|_| anyhow::bail!("fixture pipe disconnected")).unwrap_err();
            assert_eq!(error.to_string(), "fixture pipe disconnected");
        }
    }

    #[test]
    fn original_parameters_survive_the_untagged_recording_frame() -> anyhow::Result<()> {
        use airk_ipc::workbench_recording::{
            Frame as RecordingFrame, HostActivityBinding, Request, RequestFrame,
            TurnEvidenceRequest,
        };
        let id = Incarnation::from_bytes([22; 16]);
        let observed = id.try_into()?;
        let raw = r#"{"name":"find_code","arguments":{ "query": "quoted \"value\"" }}"#;
        let frame = RequestFrame::new(
            id,
            Request::TurnEvidence {
                binding: HostActivityBinding {
                    conversation_id: observed,
                    click_id: observed,
                    session_id: observed,
                    process_owner_id: id,
                },
                request: TurnEvidenceRequest::Call {
                    id,
                    input: TurnEvidenceInput::Parameters {
                        json: Some(raw.to_owned()),
                    },
                    revoked: false,
                },
            },
        );
        let RecordingFrame::Request(decoded) =
            serde_json::from_slice(&serde_json::to_vec(&frame)?)?
        else {
            anyhow::bail!("expected a native recording request");
        };
        let Request::TurnEvidence {
            request:
                TurnEvidenceRequest::Call {
                    input: TurnEvidenceInput::Parameters { json: Some(held) },
                    ..
                },
            ..
        } = decoded.request
        else {
            anyhow::bail!("expected exact submitted tool parameters");
        };
        assert_eq!(held, raw);
        Ok(())
    }

    #[test]
    fn vendor_configuration_passes_only_the_private_bridge_locator() {
        let descriptor = Configuration {
            executable: PathBuf::from(r"C:\AIRK\airk.exe"),
            locator: "123:456:test-endpoint".to_owned(),
        };
        assert_eq!(
            descriptor.claude()["args"],
            json!(["workbench", "evidence-mcp"])
        );
        assert_eq!(descriptor.claude()["env"][LOCATOR], "123:456:test-endpoint");
        assert_eq!(
            descriptor.acp()["env"],
            json!([{"name":LOCATOR,"value":"123:456:test-endpoint"}])
        );
        assert!(descriptor.codex().contains("mcp_servers={ airk-workbench="));
        assert_eq!(Configuration::claude_tools().split(',').count(), 6);
    }
}
