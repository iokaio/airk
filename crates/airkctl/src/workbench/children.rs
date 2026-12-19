// SPDX-License-Identifier: Apache-2.0
//! Workbench-only child command projections.
use crate::contract::workbench_agent::WorkbenchAgentOutcome;
#[cfg(all(test, windows))]
use crate::contract::{
    MAX_INVOKE_STDIN_BYTES,
    workbench_agent::{WorkbenchAgentRequest, WorkbenchChildCursor},
};
#[cfg(all(test, windows))]
use std::io::{Read, Write};

pub(super) mod mcp;
pub(super) mod pipe;

pub(super) fn refused(code: &str) -> WorkbenchAgentOutcome {
    WorkbenchAgentOutcome::Refused {
        code: code.into(),
        retryable: false,
    }
}

#[cfg(all(test, windows))]
pub(super) fn command(
    action: super::AgentCommand,
    input: &mut dyn Read,
    output: &mut dyn Write,
) -> Option<u8> {
    let locator = pipe::locator()?;
    let runtime = pipe::runtime().ok()?;
    let request = agent_request(action, input)
        .ok()
        .and_then(|request| mcp::frame(request).ok())?;
    let reply = pipe::invoke(&runtime, &locator, &request).ok()?;
    let refused = matches!(reply.outcome, WorkbenchAgentOutcome::Refused { .. });
    Some(
        if serde_json::to_writer(&mut *output, &reply).is_err() || writeln!(output).is_err() {
            8
        } else {
            u8::from(refused)
        },
    )
}

#[cfg(all(test, windows))]
fn agent_request(
    action: super::AgentCommand,
    input: &mut dyn Read,
) -> anyhow::Result<WorkbenchAgentRequest> {
    use super::AgentCommand;
    let cursor = |raw: Option<String>| -> anyhow::Result<Option<WorkbenchChildCursor>> {
        raw.as_deref()
            .map(serde_json::from_str)
            .transpose()
            .map_err(Into::into)
    };
    Ok(match action {
        AgentCommand::Start {
            adapter,
            child_request_id,
            ..
        } => WorkbenchAgentRequest::Start {
            adapter_id: adapter,
            child_request_id: child_request_id.parse()?,
            prompt: text(input)?,
        },
        AgentCommand::Send {
            child_id,
            message_id,
            ..
        } => WorkbenchAgentRequest::Send {
            child_id: child_id.parse()?,
            message_id: message_id.parse()?,
            message: text(input)?,
        },
        AgentCommand::Read {
            child_id,
            cursor: raw,
        } => WorkbenchAgentRequest::Read {
            child_id: child_id.parse()?,
            cursor: cursor(raw)?,
        },
        AgentCommand::Wait {
            child_id,
            deadline_ms,
            cursor: raw,
        } => WorkbenchAgentRequest::Wait {
            child_id: child_id.parse()?,
            deadline_ms,
            cursor: cursor(raw)?,
        },
        AgentCommand::Stop { child_id } => WorkbenchAgentRequest::Stop {
            child_id: child_id.parse()?,
        },
        AgentCommand::List => WorkbenchAgentRequest::List {},
    })
}

#[cfg(all(test, windows))]
fn text(input: &mut dyn Read) -> anyhow::Result<String> {
    let mut text = String::new();
    input
        .take((MAX_INVOKE_STDIN_BYTES + 1) as u64)
        .read_to_string(&mut text)?;
    anyhow::ensure!(
        text.len() <= MAX_INVOKE_STDIN_BYTES,
        "child input exceeds limit"
    );
    Ok(text)
}
