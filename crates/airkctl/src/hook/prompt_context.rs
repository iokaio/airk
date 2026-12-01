// SPDX-License-Identifier: Apache-2.0
//! Negotiate a switch-aware prompt without sending prompt text in the probe.

use super::command_result::{HOOK_BUDGET, request_hook};
use airk_core::{
    agent_assist::hook::{HookEvent, HookEventKind, HookReply, PreparedPrompt, prepare_prompt},
    service::{ControlMethod, ControlResponse},
};
use std::{path::Path, time::Duration};
use tokio::time::Instant;

const PROBE_BUDGET: Duration = Duration::from_millis(50);

pub(super) fn request(
    control: &Path,
    event: HookEvent,
    version: &str,
    prompt: &str,
) -> Option<HookReply> {
    request_with_runtime(control, event, version, prompt, || {
        tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
    })
}

fn request_with_runtime(
    control: &Path,
    event: HookEvent,
    version: &str,
    prompt: &str,
    build_runtime: impl FnOnce() -> std::io::Result<tokio::runtime::Runtime>,
) -> Option<HookReply> {
    let deadline = Instant::now() + HOOK_BUDGET;
    let prepared = prepare_prompt(prompt);
    if !prepared.has_candidates() {
        return request_hook(control, event, version, None);
    }
    let Ok(runtime) = build_runtime() else {
        return request_hook(control, event, version, None);
    };
    match runtime.block_on(request_before(control, event, version, prepared, deadline))? {
        ControlResponse::AgentHook { reply } => Some(reply),
        _ => None,
    }
}

async fn request_before(
    control: &Path,
    event: HookEvent,
    version: &str,
    prepared: PreparedPrompt,
    deadline: Instant,
) -> Option<ControlResponse> {
    let probe_deadline = deadline.min(Instant::now() + PROBE_BUDGET);
    let budget_ms = u8::try_from(
        probe_deadline
            .saturating_duration_since(Instant::now())
            .as_millis(),
    )
    .ok()?;
    if prepared.has_candidates() && budget_ms > 0 {
        let probe = airk_ipc::control::request_once_before(
            control,
            ControlMethod::AgentHookPromptContext {
                cwd: event.cwd.clone(),
                profile: event.profile.clone(),
                budget_ms,
            },
            version,
            None,
            probe_deadline,
        )
        .await;
        if let Ok(ControlResponse::AgentHookPromptContext {
            instance,
            detectors,
        }) = probe
            && Instant::now() < probe_deadline
            && !detectors.is_empty()
        {
            let mut extended = event.clone();
            let (names, mut clues) = prepared.select(&detectors);
            if let HookEventKind::UserPromptSubmit { clues: base, .. } = &event.event {
                clues.situation.clone_from(&base.situation);
            }
            extended.event = HookEventKind::UserPromptSubmit { names, clues };
            if extended.event != event.event && extended.validate().is_ok() {
                let response = airk_ipc::control::request_once_before(
                    control,
                    ControlMethod::AgentHook { event: extended },
                    version,
                    Some(instance),
                    deadline,
                )
                .await;
                // Only a typed refusal proves the enriched send never entered admission.
                match response {
                    Ok(ControlResponse::Failure { code }) if code == "service_instance_changed" => {
                    }
                    other => return other.ok(),
                }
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

#[cfg(test)]
mod tests;
