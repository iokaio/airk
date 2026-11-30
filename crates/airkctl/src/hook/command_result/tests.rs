// SPDX-License-Identifier: Apache-2.0
use super::*;
use airk_core::agent_assist::hook::{HOOK_SCHEMA, HookReason};
use airk_core::identity::Incarnation;
use airk_ipc::endpoint::{Listener, Stream, endpoint, prepare_root, read_message, write_message};
use serde_json::json;

const VERSION: &str = env!("CARGO_PKG_VERSION");
const TEST_WAIT: Duration = Duration::from_secs(2);

fn bash_result() -> Value {
    json!({
        "session_id": "session-example",
        "cwd": "C:\\work\\widget",
        "hook_event_name": "PostToolUse",
        "tool_name": "Bash",
        "tool_use_id": "toolu_example",
        "tool_input": {"command": "cargo test -p widget --lib tests::build -- --exact"},
        "tool_response": {
            "stdout": "running 1 test\ntest tests::build ... ok\n",
            "stderr": "    Finished test [unoptimized + debuginfo] target(s) in 0.01s\n",
            "interrupted": false,
            "isImage": false
        }
    })
}

fn eligible_event() -> HookEvent {
    let input = bash_result();
    let mut event = super::super::translate_claude(&input).unwrap();
    // Keep the Windows extraction fixture executable on other hosts as well.
    event.command_result = extract(HookClient::ClaudeCode, &input, true);
    event
}

#[test]
fn hook_adapter_bash_capture_is_unknown_without_process_attribution() {
    let mut input = bash_result();
    // Fields with unverified meanings do not become process observations.
    input["tool_response"]["exit_code"] = json!(0);
    input["tool_response"]["truncated"] = json!(false);
    let value = extract(HookClient::ClaudeCode, &input, true).unwrap();
    assert_eq!(
        serde_json::to_value(value).unwrap(),
        json!({"schema":"airk.agent.command-result/1","reason":"invalid_invocation"})
    );
    assert!(eligible_event().observations.is_empty());
    input["tool_response"]["interrupted"] = json!(true);
    assert!(matches!(
        extract(HookClient::ClaudeCode, &input, true),
        Some(CommandResultExtension::Unknown { .. })
    ));
    assert!(extract(HookClient::ClaudeCode, &input, false).is_none());
    assert!(extract(HookClient::Codex, &input, true).is_none());
    assert!(extract(HookClient::Copilot, &input, true).is_none());
}

#[test]
fn hook_adapter_leaves_wrapped_background_and_non_result_events_ordinary() {
    for command in [
        "cd other && cargo test",
        "cargo test | cat",
        "cargo test $(read something)",
        "cargo test > output",
        "cargo test; cargo test",
        "echo cargo test",
        "cargo nextest run",
    ] {
        let mut input = bash_result();
        input["tool_input"]["command"] = json!(command);
        assert!(
            extract(HookClient::ClaudeCode, &input, true).is_none(),
            "{command}"
        );
    }
    let mut input = bash_result();
    for name in ["PreToolUse", "PostToolUseFailure"] {
        input["hook_event_name"] = json!(name);
        assert!(
            extract(HookClient::ClaudeCode, &input, true).is_none(),
            "{name}"
        );
    }
    input["hook_event_name"] = json!("PostToolUse");
    input["tool_input"]["run_in_background"] = json!(true);
    assert!(extract(HookClient::ClaudeCode, &input, true).is_none());
    input["tool_input"]["run_in_background"] = json!(false);
    input["tool_response"]["stdout"] = json!({"text":"not the pinned shape"});
    assert!(extract(HookClient::ClaudeCode, &input, true).is_none());
}

fn test_endpoint() -> anyhow::Result<(tempfile::TempDir, std::path::PathBuf, Listener)> {
    let temporary = tempfile::tempdir()?;
    let root = temporary.path().join("private");
    prepare_root(&root)?;
    let listener = Listener::bind(&endpoint(&root, "control")?)?;
    Ok((temporary, root, listener))
}

async fn receive(listener: &mut Listener) -> anyhow::Result<(Stream, Value)> {
    let mut stream = tokio::time::timeout(TEST_WAIT, listener.accept()).await??;
    let value = read_message(&mut stream, TEST_WAIT)
        .await?
        .ok_or_else(|| anyhow::anyhow!("hook connection closed before request"))?;
    Ok((stream, value))
}

fn ordinary_reply() -> ControlResponse {
    ControlResponse::AgentHook {
        reply: HookReply {
            schema: HOOK_SCHEMA.into(),
            add: None,
            reason: HookReason::Observed,
            settings: None,
        },
    }
}

fn assert_ordinary(request: &Value) {
    assert!(request.get("expected_instance").is_none());
    let hook = &request["method"]["agent_hook"]["event"];
    assert_eq!(hook["schema"], HOOK_SCHEMA);
    assert_eq!(hook["event"]["tool"], "other");
    assert!(hook.get("command_result").is_none());
}

#[tokio::test]
async fn hook_adapter_old_service_disconnect_gets_one_ordinary_request() -> anyhow::Result<()> {
    let (_temporary, root, mut listener) = test_endpoint()?;
    let serve = async {
        let (probe, request) = receive(&mut listener).await?;
        assert_eq!(request["method"], json!({"agent_hook_capabilities":{}}));
        assert!(request.get("expected_instance").is_none());
        drop(probe);
        let (mut stream, request) = receive(&mut listener).await?;
        assert_ordinary(&request);
        write_message(&mut stream, &ordinary_reply(), TEST_WAIT).await?;
        Ok::<_, anyhow::Error>(())
    };
    let call =
        request_with_capability(&root, eligible_event(), VERSION, Instant::now() + TEST_WAIT);
    let (reply, served) = tokio::join!(call, serve);
    served?;
    assert!(matches!(reply, Some(ControlResponse::AgentHook { .. })));
    Ok(())
}

#[tokio::test]
async fn hook_adapter_instance_refusal_retries_but_uncertain_send_does_not() -> anyhow::Result<()> {
    for definite_refusal in [true, false] {
        let (_temporary, root, mut listener) = test_endpoint()?;
        let instance = Incarnation::from_bytes([8; 16]);
        let serve = async {
            let (mut probe, request) = receive(&mut listener).await?;
            assert_eq!(request["method"], json!({"agent_hook_capabilities":{}}));
            write_message(
                &mut probe,
                &ControlResponse::AgentHookCapabilities {
                    instance,
                    command_result: true,
                },
                TEST_WAIT,
            )
            .await?;
            drop(probe);

            let (mut stream, request) = receive(&mut listener).await?;
            assert_eq!(
                request["expected_instance"],
                serde_json::to_value(instance)?
            );
            let extension = &request["method"]["agent_hook"]["event"]["command_result"];
            assert_eq!(extension["reason"], "invalid_invocation");
            // Respawned service refuses before admission; a lost reply does
            // not prove that, so only the former may cause another call.
            if definite_refusal {
                write_message(
                    &mut stream,
                    &ControlResponse::Failure {
                        code: "service_instance_changed".into(),
                    },
                    TEST_WAIT,
                )
                .await?;
            }
            drop(stream);
            if definite_refusal {
                let (mut stream, request) = receive(&mut listener).await?;
                assert_ordinary(&request);
                write_message(&mut stream, &ordinary_reply(), TEST_WAIT).await?;
            } else {
                assert!(
                    tokio::time::timeout(Duration::from_millis(150), listener.accept())
                        .await
                        .is_err(),
                    "an uncertain extended send must not produce a second hook"
                );
            }
            Ok::<_, anyhow::Error>(())
        };
        let call =
            request_with_capability(&root, eligible_event(), VERSION, Instant::now() + TEST_WAIT);
        let (reply, served) = tokio::join!(call, serve);
        served?;
        if definite_refusal {
            assert!(matches!(reply, Some(ControlResponse::AgentHook { .. })));
        } else {
            assert!(reply.is_none());
        }
    }
    Ok(())
}
