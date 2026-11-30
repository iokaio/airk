// SPDX-License-Identifier: Apache-2.0
//! Windows Claude Code's bounded Bash result and its opt-in I1 exchange.
use airk_core::agent_assist::{
    hook::{HookClient, HookEvent, HookReply},
    receipt::{
        CaptureState, CargoHookCapture, CommandResultExtension, Termination,
        parse_cargo_hook_capture,
    },
};
use airk_core::identity::Incarnation;
use airk_core::service::{ControlMethod, ControlRequest, ControlResponse, PROTOCOL_VERSION};
use serde_json::Value;
use std::{path::Path, time::Duration};
use tokio::time::Instant;

#[cfg(test)]
mod tests;

pub(super) const PROBE_BUDGET: Duration = Duration::from_millis(50);
pub(super) const HOOK_BUDGET: Duration = Duration::from_secs(5);
const MAX_COMMAND_BYTES: usize = 4_096;

pub(super) fn extract(
    client: HookClient,
    input: &Value,
    windows: bool,
) -> Option<CommandResultExtension> {
    if !windows || client != HookClient::ClaudeCode || input.get("tool_name")?.as_str()? != "Bash" {
        return None;
    }
    let session_id = input.get("session_id")?.as_str()?;
    let tool_use_id = input.get("tool_use_id")?.as_str()?;
    let args = input.get("tool_input")?;
    let argv = plain_cargo_test(args.get("command")?.as_str()?)?;
    let background_requested = match args.get("run_in_background") {
        Some(value) => value.as_bool()?,
        None => false,
    };
    let (merged_output, termination, capture) = match input.get("hook_event_name")?.as_str()? {
        "PostToolUse" => bash_result(input.get("tool_response")?)?,
        "PostToolUseFailure" => failure_result(input)?,
        _ => return None,
    };

    // A background launch can report a tool result while the process is live.
    let termination = if background_requested && matches!(termination, Termination::Exit { .. }) {
        Termination::Unknown
    } else {
        termination
    };
    Some(
        parse_cargo_hook_capture(CargoHookCapture {
            argv: &argv,
            session_id,
            tool_use_id,
            termination,
            capture,
            merged_output,
        })
        .into(),
    )
}

fn bash_result(response: &Value) -> Option<(&str, Termination, CaptureState)> {
    let stdout = response.get("stdout")?.as_str()?;
    if !response.get("stderr")?.as_str()?.is_empty() || response.get("isImage")?.as_bool()? {
        return None;
    }
    let termination = if response.get("interrupted")?.as_bool()? {
        Termination::Cancellation
    } else if response.get("timedOutAfterMs").is_some() {
        Termination::Timeout
    } else {
        // No exit field. A backgroundTaskId is also a live invocation.
        Termination::Unknown
    };
    let capture = if response.get("persistedOutputSize").is_some()
        || response.get("persistedOutputPath").is_some()
    {
        CaptureState::Truncated
    } else if stdout.is_empty()
        || response.get("noOutputExpected").and_then(Value::as_bool) == Some(true)
    {
        CaptureState::Missing
    } else {
        CaptureState::Unknown
    };
    Some((stdout, termination, capture))
}

fn failure_result(input: &Value) -> Option<(&str, Termination, CaptureState)> {
    let error = input.get("error")?.as_str()?;
    let (line, body) = error.split_once('\n').unwrap_or((error, ""));
    let exit = line
        .trim_end_matches('\r')
        .strip_prefix("Exit code ")
        .and_then(|text| {
            text.parse::<i32>()
                .ok()
                .filter(|code| *code != 0 && code.to_string() == text)
        });
    let termination = if input.get("is_interrupt")?.as_bool()? {
        Termination::Cancellation
    } else {
        exit.map_or(Termination::Unknown, |code| Termination::Exit { code })
    };
    let capture = if body.is_empty() {
        CaptureState::Missing
    } else {
        CaptureState::Unknown
    };
    Some((body, termination, capture))
}

fn plain_cargo_test(command: &str) -> Option<Vec<&str>> {
    if command.len() > MAX_COMMAND_BYTES
        || !command
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || b" \t-_.:,".contains(&byte))
    {
        return None;
    }
    let argv: Vec<_> = command.split_ascii_whitespace().collect();
    matches!(argv.as_slice(), ["cargo" | "cargo.exe", "test", ..]).then_some(argv)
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
    event: HookEvent,
    version: &str,
    deadline: Instant,
) -> Option<ControlResponse> {
    request_with_probe(control, event, version, deadline, async |probe_deadline| {
        let response = airk_ipc::control::request_once_before(
            control,
            ControlMethod::AgentHookCapabilities {},
            version,
            None,
            probe_deadline,
        )
        .await;
        match response {
            Ok(ControlResponse::AgentHookCapabilities {
                instance,
                command_result: true,
            }) => Some((instance, Instant::now())),
            _ => None,
        }
    })
    .await
}

/// Negotiate the fence using the probe's observed completion time.
async fn request_with_probe(
    control: &Path,
    mut event: HookEvent,
    version: &str,
    deadline: Instant,
    probe: impl AsyncFnOnce(Instant) -> Option<(Incarnation, Instant)>,
) -> Option<ControlResponse> {
    let extension = event.command_result.take()?;
    let probe_deadline = deadline.min(Instant::now() + PROBE_BUDGET);
    if let Some((instance, observed_at)) = probe(probe_deadline).await
        && observed_at < probe_deadline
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
