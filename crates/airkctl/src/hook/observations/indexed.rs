// SPDX-License-Identifier: Apache-2.0
//! Associate AIRK envelopes with MCP tool calls or a foreground JSON CLI invocation.

use crate::hook::indexed_result::{indexed_result_kind, project_indexed_result};
use airk_core::{
    agent_assist::hook::{HookClient, HookEventKind, ToolEvidence, ToolKind},
    tool_names,
};
use serde_json::Value;
use std::borrow::Cow;

pub(in crate::hook) fn indexed_kind(name: &str) -> Option<ToolKind> {
    indexed_result_kind(mcp_operation(name)?)
}

fn mcp_operation(name: &str) -> Option<&str> {
    let operation = name.strip_prefix("mcp__airk__")?;
    tool_names::on_mcp(operation).then_some(operation)
}

pub(in crate::hook) fn cli_kind(client: HookClient, input: &Value) -> Option<ToolKind> {
    indexed_result_kind(cli_operation(client, input)?)
}

fn cli_operation(client: HookClient, input: &Value) -> Option<&str> {
    if client != HookClient::ClaudeCode
        || input["tool_name"] != "Bash"
        || input.pointer("/tool_input/run_in_background") == Some(&Value::Bool(true))
    {
        return None;
    }
    let command = input.pointer("/tool_input/command")?.as_str()?;
    if !plain_shell(command) {
        return None;
    }
    let mut words = command.split_ascii_whitespace();
    if !matches!(words.next()?, "airkctl" | "airkctl.exe" | "rk" | "rk.cmd") {
        return None;
    }
    let first = words.next()?;
    let global_json = first == "--output";
    let tools = if global_json {
        if words.next()? != "json" {
            return None;
        }
        words.next()?
    } else {
        first
    };
    if tools != "tools" || words.next()? != "call" {
        return None;
    }
    let tool = words.next()?;
    if !global_json
        && !words
            .collect::<Vec<_>>()
            .windows(2)
            .any(|pair| pair == ["--output", "json"])
    {
        return None;
    }
    indexed_result_kind(tool).map(|_| tool)
}

fn plain_shell(command: &str) -> bool {
    if command.len() > 4096 || command.contains(['\n', '\r', '$', '`', '\\']) {
        return false;
    }
    let mut quote = None;
    for byte in command.bytes() {
        if let Some(end) = quote {
            if byte == end {
                quote = None;
            }
        } else if matches!(byte, b'\'' | b'"') {
            quote = Some(byte);
        } else if !byte.is_ascii_alphanumeric() && !b" \t_./:=-".contains(&byte) {
            return false;
        }
    }
    quote.is_none()
}

pub(super) fn capture(
    client: HookClient,
    event: &HookEventKind,
    input: &Value,
) -> Option<ToolEvidence> {
    if input["is_error"] == true || input.get("error").is_some() {
        return None;
    }
    let name = input["tool_name"]
        .as_str()
        .or_else(|| input["toolName"].as_str())?;
    let (tool, response) = if let Some(tool) = mcp_operation(name) {
        (tool, mcp_response(input)?)
    } else {
        let tool = cli_operation(client, input)?;
        let response = &input["tool_response"];
        if response["interrupted"] != false
            || response["isImage"] != false
            || response["stderr"] != ""
            || [
                "backgroundTaskId",
                "timedOutAfterMs",
                "persistedOutputSize",
                "persistedOutputPath",
            ]
            .iter()
            .any(|key| response.get(key).is_some())
        {
            return None;
        }
        (
            tool,
            Cow::Owned(serde_json::from_str(response["stdout"].as_str()?).ok()?),
        )
    };
    if !matches!(event, HookEventKind::PostToolUse { tool: observed, .. } if Some(*observed) == indexed_result_kind(tool))
    {
        return None;
    }
    project_indexed_result(tool, &response)
}

fn mcp_response(input: &Value) -> Option<Cow<'_, Value>> {
    if let Some(response) = input.get("tool_response") {
        return Some(Cow::Borrowed(response));
    }
    let result = &input["toolResult"];
    (result["resultType"] == "success").then_some(())?;
    Some(Cow::Owned(
        serde_json::from_str(result["textResultForLlm"].as_str()?).ok()?,
    ))
}
