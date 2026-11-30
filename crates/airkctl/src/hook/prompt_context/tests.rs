// SPDX-License-Identifier: Apache-2.0

use super::*;
use airk_core::{
    agent_assist::hook::{HOOK_SCHEMA, HookClient, HookReason, PromptDetector},
    identity::Incarnation,
};
use airk_ipc::endpoint::{Listener, Stream, endpoint, prepare_root, read_message, write_message};
use serde_json::{Value, json};
use std::time::Duration;

const WAIT: Duration = Duration::from_secs(2);
const VERSION: &str = env!("CARGO_PKG_VERSION");
const PROMPT: &str = "Review the document for accuracy.";

fn event() -> HookEvent {
    // Captured legacy shape. No use of the implementation under test.
    serde_json::from_value(json!({
        "schema": HOOK_SCHEMA,
        "client": HookClient::ClaudeCode,
        "session": "case",
        "cwd": "C:/work/project",
        "profile": "review",
        "event": {"kind":"user_prompt_submit","names":[],"clues":{}},
    }))
    .unwrap()
}

fn listener() -> anyhow::Result<(tempfile::TempDir, std::path::PathBuf, Listener)> {
    let temp = tempfile::tempdir()?;
    let root = temp.path().join("private");
    prepare_root(&root)?;
    let listener = Listener::bind(&endpoint(&root, "control")?)?;
    Ok((temp, root, listener))
}

async fn receive(listener: &mut Listener) -> anyhow::Result<(Stream, Value)> {
    let mut stream = tokio::time::timeout(WAIT, listener.accept()).await??;
    let value = read_message(&mut stream, WAIT)
        .await?
        .ok_or_else(|| anyhow::anyhow!("missing frame"))?;
    Ok((stream, value))
}

fn reply() -> ControlResponse {
    ControlResponse::AgentHook {
        reply: HookReply::nothing(HookReason::Observed),
    }
}

#[tokio::test]
async fn new_adapter_sends_legacy_prompt_to_an_old_service_or_disabled_case() -> anyhow::Result<()>
{
    for old in [true, false] {
        let (_temporary, root, mut endpoint) = listener()?;
        let serve = async {
            let (mut probe, request) = receive(&mut endpoint).await?;
            let context = &request["method"]["agent_hook_prompt_context"];
            assert_eq!(context["cwd"], "C:/work/project");
            assert_eq!(context["profile"], "review");
            assert!(
                context["budget_ms"]
                    .as_u64()
                    .is_some_and(|ms| (1..=50).contains(&ms))
            );
            assert_eq!(context.as_object().unwrap().len(), 3);
            if !old {
                write_message(
                    &mut probe,
                    &ControlResponse::AgentHookPromptContext {
                        instance: Incarnation::from_bytes([9; 16]),
                        detectors: vec![PromptDetector::Encoding],
                    },
                    WAIT,
                )
                .await?;
            }
            drop(probe);
            let (mut stream, request) = receive(&mut endpoint).await?;
            assert!(request.get("expected_instance").is_none());
            assert_eq!(
                request["method"]["agent_hook"]["event"],
                serde_json::to_value(event())?
            );
            write_message(&mut stream, &reply(), WAIT).await?;
            Ok::<_, anyhow::Error>(())
        };
        let call = request_before(
            &root,
            event(),
            VERSION,
            prepare_prompt(PROMPT),
            Instant::now() + WAIT,
        );
        let (received, served) = tokio::join!(call, serve);
        served?;
        assert!(matches!(received, Some(ControlResponse::AgentHook { .. })));
    }
    Ok(())
}

#[tokio::test]
async fn probe_runtime_failure_sends_the_ordinary_event() -> anyhow::Result<()> {
    let (_temporary, root, mut endpoint) = listener()?;
    let serve = async {
        let (mut stream, request) = receive(&mut endpoint).await?;
        assert!(request.get("expected_instance").is_none());
        assert_eq!(
            request["method"]["agent_hook"]["event"],
            serde_json::to_value(event())?
        );
        write_message(&mut stream, &reply(), WAIT).await?;
        Ok::<_, anyhow::Error>(())
    };
    let call = tokio::task::spawn_blocking(move || {
        let mut attempted = false;
        let reply = request_with_runtime(&root, event(), VERSION, PROMPT, || {
            attempted = true;
            Err(std::io::Error::other("probe runtime unavailable"))
        });
        assert!(attempted);
        reply
    });
    let (received, served) = tokio::join!(call, serve);
    served?;
    assert_eq!(received?.unwrap().reason, HookReason::Observed);
    Ok(())
}

#[tokio::test]
async fn probe_timeout_sends_the_legacy_event_without_waiting_for_the_probe_reply()
-> anyhow::Result<()> {
    let (_temporary, root, mut endpoint) = listener()?;
    let serve = async {
        let (probe, request) = receive(&mut endpoint).await?;
        assert!(request["method"].get("agent_hook_prompt_context").is_some());
        // Keep the probe open so only the caller's budget can trigger fallback.
        let (mut stream, request) = receive(&mut endpoint).await?;
        assert!(request.get("expected_instance").is_none());
        assert_eq!(
            request["method"]["agent_hook"]["event"],
            serde_json::to_value(event())?
        );
        drop(probe);
        write_message(&mut stream, &reply(), WAIT).await?;
        Ok::<_, anyhow::Error>(())
    };
    let call = request_before(
        &root,
        event(),
        VERSION,
        prepare_prompt(PROMPT),
        Instant::now() + WAIT,
    );
    let (received, served) = tokio::join!(call, serve);
    served?;
    assert!(matches!(received, Some(ControlResponse::AgentHook { .. })));
    Ok(())
}

#[tokio::test]
async fn enabled_payload_uses_the_instance_fence_and_legacy_retry_only_on_refusal()
-> anyhow::Result<()> {
    for changed in [false, true] {
        let (_temporary, root, mut endpoint) = listener()?;
        let instance = Incarnation::from_bytes([8; 16]);
        let serve = async {
            let (mut probe, request) = receive(&mut endpoint).await?;
            assert!(request["method"].get("agent_hook_prompt_context").is_some());
            write_message(
                &mut probe,
                &ControlResponse::AgentHookPromptContext {
                    instance,
                    detectors: vec![PromptDetector::FactCheck],
                },
                WAIT,
            )
            .await?;
            let (mut stream, request) = receive(&mut endpoint).await?;
            assert_eq!(
                request["expected_instance"],
                serde_json::to_value(instance)?
            );
            let sent = &request["method"]["agent_hook"]["event"]["event"];
            assert_eq!(
                sent,
                &json!({"kind":"user_prompt_submit","clues":{"intent":"fact_check"}})
            );
            if changed {
                write_message(
                    &mut stream,
                    &ControlResponse::Failure {
                        code: "service_instance_changed".into(),
                    },
                    WAIT,
                )
                .await?;
                let (mut stream, request) = receive(&mut endpoint).await?;
                assert!(request.get("expected_instance").is_none());
                assert_eq!(
                    request["method"]["agent_hook"]["event"],
                    serde_json::to_value(event())?
                );
                write_message(&mut stream, &reply(), WAIT).await?;
            } else {
                write_message(&mut stream, &reply(), WAIT).await?;
            }
            Ok::<_, anyhow::Error>(())
        };
        let call = request_before(
            &root,
            event(),
            VERSION,
            prepare_prompt(PROMPT),
            Instant::now() + WAIT,
        );
        let (received, served) = tokio::join!(call, serve);
        served?;
        assert!(matches!(received, Some(ControlResponse::AgentHook { .. })));
    }
    Ok(())
}

#[tokio::test]
async fn legacy_event_is_still_valid_and_unmatched_prompt_skips_the_probe() -> anyhow::Result<()> {
    let (_temporary, root, mut endpoint) = listener()?;
    let serve = async {
        let (mut stream, request) = receive(&mut endpoint).await?;
        let request: airk_core::service::ControlRequest = serde_json::from_value(request)?;
        let ControlMethod::AgentHook { event } = request.method else {
            panic!("legacy prompt should go directly to the hook handler");
        };
        assert!(request.expected_instance.is_none());
        event.validate()?;
        write_message(&mut stream, &reply(), WAIT).await?;
        Ok::<_, anyhow::Error>(())
    };
    let call = request_before(
        &root,
        event(),
        VERSION,
        prepare_prompt("Read the document."),
        Instant::now() + WAIT,
    );
    let (received, served) = tokio::join!(call, serve);
    served?;
    assert!(matches!(received, Some(ControlResponse::AgentHook { .. })));
    Ok(())
}
