// SPDX-License-Identifier: Apache-2.0
//! Stdio projection of the private coordinator operations. No shared MCP catalog.
use super::pipe;
use crate::contract::{
    MAX_REQUEST_FRAME_BYTES,
    workbench_agent::{
        WORKBENCH_AGENT_PROTOCOL, WorkbenchAgentRequest, WorkbenchAgentRequestFrame,
    },
};
use serde::Deserialize;
use serde_json::{Value, json, value::RawValue};
use std::{
    io::{BufRead, BufReader, Read, Write},
    path::Path,
};

pub(in crate::workbench) const SERVER: &str = "airk-child";
pub(in crate::workbench) const TOOLS: [(&str, &str); 6] = [
    (
        "start",
        "Start a child with the supplied prompt. The host freezes the child packet.",
    ),
    ("send", "Send a message to an idle child in this turn."),
    (
        "read",
        "Read one child's observations after an optional cursor.",
    ),
    (
        "wait",
        "Wait for new observations of one child until the supplied deadline.",
    ),
    ("stop", "Stop one child and observe its drain state."),
    ("list", "List the children attached to this turn."),
];

pub(in crate::workbench) fn configuration(
    executable: &Path,
    locator: &str,
    copilot: bool,
) -> Value {
    let mut server = json!({
        "type":if copilot {"local"} else {"stdio"},
        "command":executable,
        "args":["workbench","child-mcp"],
        "env":{ (pipe::LOCATOR): locator },
    });
    if copilot {
        server["tools"] = json!(TOOLS.map(|(name, _)| name));
    }
    json!({"mcpServers":{SERVER:server}})
}

fn tools() -> Option<Value> {
    let schema = serde_json::to_value(schemars::schema_for!(WorkbenchAgentRequest)).ok()?;
    let tools = TOOLS
        .into_iter()
        .map(|(name, description)| {
            let mut input = schema["oneOf"]
                .as_array()?
                .iter()
                .find_map(|variant| variant["properties"].get(name))?
                .clone();
            if let Some(definitions) = schema.get("$defs") {
                input["$defs"] = definitions.clone();
            }
            Some(json!({"name":name,"description":description,"inputSchema":input}))
        })
        .collect::<Option<Vec<_>>>()?;
    Some(json!({"tools":tools}))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Request<'a> {
    jsonrpc: &'a str,
    method: &'a str,
    id: Option<Value>,
    #[serde(borrow)]
    params: Option<&'a RawValue>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ToolCall<'a> {
    name: &'a str,
    #[serde(borrow)]
    arguments: Option<&'a RawValue>,
    #[serde(default, rename = "_meta")]
    _meta: Option<Value>,
}

fn error(id: Value, code: i32, message: &str) -> Value {
    json!({"jsonrpc":"2.0","id":id,"error":{"code":code,"message":message}})
}

fn response(
    line: &[u8],
    call: impl FnOnce(
        WorkbenchAgentRequestFrame,
    ) -> anyhow::Result<crate::contract::workbench_agent::WorkbenchAgentReplyFrame>,
) -> Option<Value> {
    let Ok(request) = serde_json::from_slice::<Request>(line) else {
        return Some(error(Value::Null, -32600, "Invalid request"));
    };
    let id = request.id?;
    if request.jsonrpc != "2.0" || !(id.is_i64() || id.is_string()) {
        return Some(error(Value::Null, -32600, "Invalid request"));
    }
    let result = match request.method {
        "initialize" => {
            let version = request
                .params
                .and_then(|params| serde_json::from_str::<Value>(params.get()).ok())
                .and_then(|value| value["protocolVersion"].as_str().map(str::to_owned))
                .filter(|version| {
                    matches!(
                        version.as_str(),
                        "2024-11-05" | "2025-03-26" | "2025-06-18" | "2025-11-25"
                    )
                })
                .unwrap_or_else(|| "2025-11-25".into());
            Some(
                json!({"protocolVersion":version,"capabilities":{"tools":{}},
                "serverInfo":{"name":SERVER,"version":"1"}}),
            )
        }
        "ping" => Some(json!({})),
        "tools/list" => tools(),
        "tools/call" => tool_result(request.params, call),
        _ => return Some(error(id, -32601, "Method not found")),
    };
    Some(match result {
        Some(result) => json!({"jsonrpc":"2.0","id":id,"result":result}),
        None => error(id, -32602, "Invalid params"),
    })
}

fn tool_result(
    params: Option<&RawValue>,
    call: impl FnOnce(
        WorkbenchAgentRequestFrame,
    ) -> anyhow::Result<crate::contract::workbench_agent::WorkbenchAgentReplyFrame>,
) -> Option<Value> {
    use crate::contract::workbench_agent::WorkbenchAgentOutcome;
    let params: ToolCall = serde_json::from_str(params?.get()).ok()?;
    let (name, _) = TOOLS.iter().find(|(name, _)| *name == params.name)?;
    let args = params.arguments.map_or("{}", RawValue::get);
    let request = serde_json::from_str(&format!(r#"{{"{name}":{args}}}"#)).ok()?;
    let reply = call(frame(request).ok()?);
    let outcome = reply
        .map(|reply| reply.outcome)
        .unwrap_or_else(|_| super::refused("workbench_child_authority_refused"));
    let is_error = matches!(outcome, WorkbenchAgentOutcome::Refused { .. });
    let text = serde_json::to_string(&outcome).ok()?;
    Some(json!({"isError":is_error,"content":[{"type":"text","text":text}]}))
}

pub(super) fn frame(
    request: WorkbenchAgentRequest,
) -> Result<WorkbenchAgentRequestFrame, &'static str> {
    let frame = WorkbenchAgentRequestFrame {
        protocol: WORKBENCH_AGENT_PROTOCOL,
        id: super::super::protocol::new_id()?,
        request,
    };
    frame.validate()?;
    Ok(frame)
}

pub(in crate::workbench) fn serve(input: &mut dyn Read, output: &mut dyn Write) -> u8 {
    let Some(locator) = pipe::locator() else {
        return 1;
    };
    let Ok(runtime) = pipe::runtime() else {
        return 8;
    };
    let Ok(probe) = frame(WorkbenchAgentRequest::List {}) else {
        return 8;
    };
    if !pipe::invoke(&runtime, &locator, &probe).is_ok_and(|reply| {
        matches!(
            reply.outcome,
            crate::contract::workbench_agent::WorkbenchAgentOutcome::Children { .. }
        )
    }) {
        return 1;
    }
    let mut input = BufReader::new(input);
    loop {
        let mut line = Vec::new();
        match input
            .by_ref()
            .take((MAX_REQUEST_FRAME_BYTES + 1) as u64)
            .read_until(b'\n', &mut line)
        {
            Ok(0) => return 0,
            Ok(1..=MAX_REQUEST_FRAME_BYTES) if line.last() == Some(&b'\n') => {}
            _ => return 1,
        }
        let result = response(&line, |request| pipe::invoke(&runtime, &locator, &request));
        if let Some(result) = result
            && (serde_json::to_writer(&mut *output, &result).is_err()
                || writeln!(output).is_err()
                || output.flush().is_err())
        {
            return 8;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn child_mcp_configuration_names_one_native_server() {
        let executable = std::env::current_exe().unwrap();
        for (copilot, transport) in [(false, "stdio"), (true, "local")] {
            let config = configuration(&executable, "fixture-locator", copilot);
            let servers = config["mcpServers"].as_object().unwrap();
            assert_eq!(servers.len(), 1);
            let server = &servers["airk-child"];
            assert_eq!(server["type"], transport);
            assert_eq!(
                server["command"],
                serde_json::to_value(&executable).unwrap()
            );
            assert_eq!(server["args"], json!(["workbench", "child-mcp"]));
            assert_eq!(
                server["env"],
                json!({"AIRK_WORKBENCH_CHILD_PIPE":"fixture-locator"})
            );
            if copilot {
                assert_eq!(
                    server["tools"],
                    json!(["start", "send", "read", "wait", "stop", "list"])
                );
            }
        }
    }

    #[test]
    fn child_mcp_uses_closed_inputs_and_has_no_approval_or_shell_tool() {
        let tools = tools().unwrap()["tools"].as_array().unwrap().clone();
        let roster: Vec<_> = tools
            .iter()
            .map(|tool| tool["name"].as_str().unwrap())
            .collect();
        assert_eq!(roster, ["start", "send", "read", "wait", "stop", "list"]);
        assert!(
            tools
                .iter()
                .all(|tool| tool["inputSchema"]["additionalProperties"] == false)
        );
        for bad in [
            json!({"name":"decide_permission","arguments":{}}),
            json!({"name":"list","arguments":{"command":"whoami","args":[]}}),
            json!({"name":"list","arguments":{"read_scope":"other"}}),
        ] {
            let request = json!({"jsonrpc":"2.0","id":1,"method":"tools/call","params":bad});
            let response = response(request.to_string().as_bytes(), |_| {
                panic!("unexpected dispatch")
            })
            .unwrap();
            assert_eq!(response["error"]["code"], -32602);
        }
    }
}
