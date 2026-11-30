// SPDX-License-Identifier: Apache-2.0
//! Windows Claude Code's bounded Bash result and its opt-in I1 exchange.
use airk_core::agent_assist::{
    hook::{HookClient, HookEvent, HookReply},
    receipt::{CommandResultExtension, CommandResultInput, parse_command_result},
};
use airk_core::service::{ControlMethod, ControlRequest, ControlResponse, PROTOCOL_VERSION};
use serde_json::Value;
use std::{path::Path, time::Duration};
use tokio::time::Instant;

#[cfg(test)]
mod tests;

const PROBE_BUDGET: Duration = Duration::from_millis(50);
const HOOK_BUDGET: Duration = Duration::from_secs(5);
const MAX_COMMAND_BYTES: usize = 4_096;

pub(super) fn extract(
    client: HookClient,
    input: &Value,
    windows: bool,
) -> Option<CommandResultExtension> {
    if !windows
        || client != HookClient::ClaudeCode
        || input.get("hook_event_name")?.as_str()? != "PostToolUse"
        || input.get("tool_name")?.as_str()? != "Bash"
    {
        return None;
    }
    let tool_id = input.get("tool_use_id")?.as_str()?;
    let args = input.get("tool_input")?;
    if tool_id.is_empty()
        || tool_id.len() > 256
        || tool_id.chars().any(char::is_control)
        || args
            .get("run_in_background")
            .is_some_and(|value| value.as_bool() != Some(false))
        || !plain_cargo_test(args.get("command")?.as_str()?)
    {
        return None;
    }
    let response = input.get("tool_response")?;
    let stdout = response.get("stdout")?.as_str()?;
    let stderr = response.get("stderr")?.as_str()?;
    let _tool_interrupted = response.get("interrupted")?.as_bool()?;
    if response.get("isImage")?.as_bool()? {
        return None;
    }
    // The tool-call ID, session cwd and command string do not attest a process,
    // effective argv or directory. Exit and capture completeness are unverified.
    Some(parse_command_result(CommandResultInput::unattributed(stdout, stderr)).into())
}

fn plain_cargo_test(command: &str) -> bool {
    if command.len() > MAX_COMMAND_BYTES
        || !command
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || b" \t-_.:,".contains(&byte))
    {
        return false;
    }
    let mut words = command.split_ascii_whitespace();
    matches!(words.next(), Some("cargo" | "cargo.exe")) && words.next() == Some("test")
}

pub(super) fn request_hook(control: &Path, event: HookEvent, version: &str) -> Option<HookReply> {
    let reply = if event.command_result.is_some() {
        let deadline = Instant::now() + HOOK_BUDGET;
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .ok()?;
        runtime.block_on(request_with_capability(control, event, version, deadline))
    } else {
        crate::service::request(control, ControlMethod::AgentHook { event }, version).ok()
    };
    match reply? {
        ControlResponse::AgentHook { reply } => Some(reply),
        _ => None,
    }
}

/// The extension and any permitted fallback share the original deadline.
pub(super) async fn request_with_capability(
    control: &Path,
    mut event: HookEvent,
    version: &str,
    deadline: Instant,
) -> Option<ControlResponse> {
    let extension = event.command_result.take()?;
    let probe_deadline = deadline.min(Instant::now() + PROBE_BUDGET);
    let probe = airk_ipc::control::request_once_before(
        control,
        ControlMethod::AgentHookCapabilities {},
        version,
        None,
        probe_deadline,
    )
    .await;

    if let Ok(ControlResponse::AgentHookCapabilities {
        instance,
        command_result: true,
    }) = probe
        && Instant::now() < probe_deadline
    {
        let mut extended = event.clone();
        extended.command_result = Some(extension);
        let request = ControlRequest {
            protocol: PROTOCOL_VERSION,
            expected_instance: Some(instance),
            method: ControlMethod::AgentHook { event: extended },
        };
        if serde_json::to_vec(&request)
            .is_ok_and(|bytes| bytes.len() <= request.method.request_frame_budget())
        {
            let response = airk_ipc::control::request_once_before(
                control,
                request.method,
                version,
                request.expected_instance,
                deadline,
            )
            .await;
            // A disconnected or timed-out send can have been admitted. Replay
            // only the service's exact, typed pre-admission fence refusal.
            match response {
                Ok(ControlResponse::Failure { code }) if code == "service_instance_changed" => {}
                other => return other.ok(),
            }
        }
    }

    airk_ipc::control::request_once_before(
        control,
        ControlMethod::AgentHook { event },
        version,
        None,
        deadline,
    )
    .await
    .ok()
}
