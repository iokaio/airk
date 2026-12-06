// SPDX-License-Identifier: Apache-2.0
//! The vendor-facing stdio server for the exact turn read route.
use super::{
    children::pipe::{self, ToolEndpoint},
    native::ChildJob,
    recording::EvidenceRelay,
};
use airk_core::{identity::Incarnation, tool_names::MCP_TOOLS};
use airk_ipc::workbench_recording::TurnEvidenceRequest;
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
const FRAME_LIMIT: usize = airk_ipc::workbench_recording::MAX_FRAME_BYTES - 1024;

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Frame {
    id: Incarnation,
    request: TurnEvidenceRequest,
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

pub(super) fn bind(job: Arc<ChildJob>, relay: EvidenceRelay) -> anyhow::Result<ToolEndpoint> {
    ToolEndpoint::bind(job, move |_, frame: Frame| {
        let relay = relay.clone();
        async move {
            if matches!(frame.request, TurnEvidenceRequest::Prepare {}) {
                return None;
            }
            let result = relay.call(frame.request).await;
            Some(Reply {
                id: frame.id,
                result,
            })
        }
    })
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct McpRequest {
    jsonrpc: String,
    method: String,
    id: Option<Value>,
    params: Option<Value>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Call {
    name: String,
    #[serde(default)]
    arguments: serde_json::Map<String, Value>,
    #[serde(default, rename = "_meta")]
    _meta: Option<Value>,
}

pub(super) fn serve(input: &mut dyn Read, output: &mut dyn Write) -> u8 {
    let Some(locator) = std::env::var(LOCATOR)
        .ok()
        .filter(|value| value.len() <= 160)
    else {
        return 1;
    };
    let Ok(runtime) = pipe::runtime() else {
        return 8;
    };
    let relay = |request| {
        let id = super::protocol::new_id().ok()?;
        let reply: Reply = pipe::invoke_tool(&runtime, &locator, &Frame { id, request }).ok()?;
        (reply.id == id).then(|| reply.result.ok()).flatten()
    };
    if relay(TurnEvidenceRequest::List {}).is_none() {
        return 1;
    }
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

fn response(line: &[u8], relay: &impl Fn(TurnEvidenceRequest) -> Option<Value>) -> Option<Value> {
    let error = |id, code, message| json!({"jsonrpc":"2.0","id":id,"error":{"code":code,"message":message}});
    let Ok(frame) = serde_json::from_slice::<McpRequest>(line) else {
        return Some(error(Value::Null, -32600, "Invalid MCP request"));
    };
    let id = frame.id?;
    if frame.jsonrpc != "2.0" || !(id.is_i64() || id.is_string()) {
        return Some(error(Value::Null, -32600, "Invalid MCP request"));
    }
    let result = match frame.method.as_str() {
        "initialize" => {
            let requested = frame
                .params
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
        "tools/list" => match relay(TurnEvidenceRequest::List {}) {
            Some(list) => list,
            None => return Some(error(id, -32000, UNAVAILABLE)),
        },
        "tools/call" => {
            let call = frame
                .params
                .and_then(|params| serde_json::from_value::<Call>(params).ok());
            let Some(call) = call.filter(|call| MCP_TOOLS.contains(&call.name.as_str())) else {
                return Some(error(id, -32602, "Unknown AIRK tool or invalid arguments"));
            };
            relay(TurnEvidenceRequest::Call {
                tool: call.name,
                arguments: call.arguments,
            })
            .unwrap_or_else(
                || json!({"isError":true,"content":[{"type":"text","text":UNAVAILABLE}]}),
            )
        }
        _ => return Some(error(id, -32601, "Unknown MCP method")),
    };
    Some(json!({"jsonrpc":"2.0","id":id,"result":result}))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dispatch_rejects_unknown_tools_and_preserves_the_exact_result() {
        let refuse = response(br#"{"jsonrpc":"2.0","id":1,"method":"tools/call","params":{"name":"search","arguments":{}}}"#, &|_| {
            panic!("unknown tool reached the relay")
        }).unwrap();
        assert_eq!(refuse["error"]["code"], -32602);
        let expected = json!({"isError":false,"structuredContent":{"result":"scoped fixture"}});
        let passed = response(br#"{"jsonrpc":"2.0","id":"call","method":"tools/call","params":{"name":"find_code","arguments":{"query":"payout"}}}"#, &|request| {
            let TurnEvidenceRequest::Call { tool, arguments } = request else { panic!("expected read") };
            assert_eq!(tool, "find_code");
            assert_eq!(arguments["query"], "payout");
            Some(expected.clone())
        }).unwrap();
        assert_eq!(passed["id"], "call");
        assert_eq!(passed["result"], expected);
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
