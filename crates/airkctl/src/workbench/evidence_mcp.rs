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
    let endpoint_relay = relay.clone();
    let native = bind_endpoint(job, move |request| {
        let relay = endpoint_relay.clone();
        async move {
            match request {
                ToolRequest::List => relay.tools().await,
                ToolRequest::Call(input) => relay.call(input).await,
            }
        }
    })?;
    Ok(Endpoint { native, relay })
}

fn bind_endpoint<F, Fut>(job: Arc<ChildJob>, mut forward: F) -> anyhow::Result<ToolEndpoint>
where
    F: FnMut(ToolRequest) -> Fut + Send + 'static,
    Fut: std::future::Future<Output = Result<Value, airk_ipc::workbench_recording::Code>>
        + Send
        + 'static,
{
    ToolEndpoint::bind(job, move |_, frame: Frame| {
        let result = forward(frame.request);
        async move {
            Some(Reply {
                id: frame.id,
                result: result.await,
            })
        }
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
    serve_on(&locator, input, output)
}

pub(super) fn serve_on(locator: &str, input: &mut dyn Read, output: &mut dyn Write) -> u8 {
    let Ok(runtime) = pipe::runtime() else {
        return 8;
    };
    let relay = |request| {
        let id = super::protocol::new_id().ok()?;
        let reply: Reply = pipe::invoke_tool(&runtime, locator, &Frame { id, request }).ok()?;
        (reply.id == id).then(|| reply.result.ok()).flatten()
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
        if let Some(response) = response(&line, &relay)
            && (serde_json::to_writer(&mut *output, &response).is_err()
                || writeln!(output).is_err()
                || output.flush().is_err())
        {
            return 8;
        }
    }
}

fn response(line: &[u8], relay: &impl Fn(ToolRequest) -> Option<Value>) -> Option<Value> {
    let error = |id, code, message| json!({"jsonrpc":"2.0","id":id,"error":{"code":code,"message":message}});
    let malformed = || {
        let refusal = relay(ToolRequest::Call(TurnEvidenceInput::Malformed {
            frame_sha256: framed_digest(b"airk.workbench.mcp-frame/1", &[line]),
        }));
        let mut response = error(Value::Null, -32600, "Invalid MCP request");
        if let Some(refusal) = refusal {
            response["error"]["data"] = refusal;
        }
        Some(response)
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
            }))
            .unwrap_or_else(
                || json!({"isError":true,"content":[{"type":"text","text":UNAVAILABLE}]}),
            )
        } else {
            return malformed();
        };
        return frame
            .id
            .map(|id| json!({"jsonrpc":"2.0","id":id,"result":result}));
    }
    let id = frame.id?;
    let result = match frame.method.as_str() {
        "initialize" => {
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
        "ping" => json!({}),
        "tools/list" => match relay(ToolRequest::List) {
            Some(list) => list,
            None => return Some(error(id, -32000, UNAVAILABLE)),
        },
        _ => return Some(error(id, -32601, "Unknown MCP method")),
    };
    Some(json!({"jsonrpc":"2.0","id":id,"result":result}))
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
                Some(rejected.clone())
            })
            .unwrap();
            assert_eq!(reply["result"], rejected);
        }
        let raw = br#"{"jsonrpc":"2.0","method":"tools/call""#;
        let reply = response(raw, &|request| {
            assert!(matches!(
                request,
                ToolRequest::Call(TurnEvidenceInput::Malformed { .. })
            ));
            Some(rejected.clone())
        })
        .unwrap();
        assert_eq!(reply["error"]["code"], -32600);
        assert_eq!(reply["error"]["data"], rejected);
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
