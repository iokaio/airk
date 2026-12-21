// SPDX-License-Identifier: Apache-2.0
use super::*;
use airk_core::{
    identity::Incarnation,
    read_attempt::{ReadAttemptBudget, ReadClock},
};

fn attempt() -> ReadAttemptBudget {
    ReadAttemptBudget {
        schema: 1,
        request_id: Incarnation::from_bytes([1; 16]),
        clock: ReadClock::UnixMonotonic,
        expires_monotonic_ns: 30_000_000_000,
        remaining_ns: 30_000_000_000,
        native_retry_expires_monotonic_ns: None,
    }
}
fn request() -> ControlRequest {
    ControlRequest {
        protocol: PROTOCOL_VERSION,
        expected_instance: None,
        method: ControlMethod::Resources,
    }
}

#[tokio::test(start_paused = true)]
async fn ordinary_health_delivers_a_response_after_the_old_five_second_budget() -> Result<()> {
    let (mut client, mut peer) = tokio::io::duplex(4096);
    let request = ControlRequest {
        method: ControlMethod::Health,
        ..request()
    };
    let task = tokio::spawn(async move {
        exchange_once(
            &mut client,
            &request,
            request.method.request_frame_budget(),
            request.method.response_frame_budget(),
            response_budget(&request.method),
            None,
        )
        .await
    });
    let received: ControlRequest = local_ipc::read_message(&mut peer, Duration::from_secs(1))
        .await?
        .unwrap();
    assert!(matches!(received.method, ControlMethod::Health));
    tokio::time::advance(Duration::from_secs(6)).await;
    // A slow peer replies only after the old frame deadline has elapsed.
    tokio::task::yield_now().await;
    let sent = local_ipc::write_message(
        &mut peer,
        &ControlResponse::Failure {
            code: "slow_reply".into(),
        },
        Duration::from_secs(1),
    )
    .await;
    assert!(matches!(
        task.await??,
        ControlResponse::Failure { code } if code == "slow_reply"
    ));
    sent
}

#[tokio::test(start_paused = true)]
async fn read_framed_response_can_arrive_after_five_seconds_inside_original_deadline() -> Result<()>
{
    let (mut client, mut peer) = tokio::io::duplex(4096);
    let deadline = tokio::time::Instant::now() + Duration::from_secs(10);
    let task = tokio::spawn(async move {
        exchange_once(
            &mut client,
            &request(),
            65536,
            65536,
            Duration::from_secs(5),
            Some(deadline),
        )
        .await
    });
    let received: ControlRequest = local_ipc::read_message(&mut peer, Duration::from_secs(1))
        .await?
        .unwrap();
    assert!(matches!(received.method, ControlMethod::Resources));
    // Advance only after the peer actually received the one complete request.
    tokio::time::advance(Duration::from_secs(6)).await;
    local_ipc::write_message(
        &mut peer,
        &ControlResponse::Failure {
            code: "observed_once".into(),
        },
        Duration::from_secs(1),
    )
    .await?;
    assert!(matches!(task.await??,ControlResponse::Failure {code} if code=="observed_once"));
    let duplicate: Option<ControlRequest> =
        local_ipc::read_message(&mut peer, Duration::from_secs(1)).await?;
    assert!(duplicate.is_none());
    Ok(())
}

#[tokio::test(start_paused = true)]
async fn read_framed_response_stops_at_original_deadline_without_replay() -> Result<()> {
    let (mut client, mut peer) = tokio::io::duplex(4096);
    let deadline = tokio::time::Instant::now() + Duration::from_secs(7);
    let task = tokio::spawn(async move {
        exchange_once(
            &mut client,
            &request(),
            65536,
            65536,
            Duration::from_secs(5),
            Some(deadline),
        )
        .await
    });
    let received: Option<ControlRequest> =
        local_ipc::read_message(&mut peer, Duration::from_secs(1)).await?;
    assert!(received.is_some());
    tokio::time::advance(Duration::from_secs(8)).await;
    let error = match task.await? {
        Err(error) => error,
        Ok(_) => anyhow::bail!("response succeeded after the original deadline"),
    };
    assert!(format!("{error:#}").contains("deadline"));
    let duplicate: Option<ControlRequest> =
        local_ipc::read_message(&mut peer, Duration::from_secs(1)).await?;
    assert!(duplicate.is_none());
    Ok(())
}

#[tokio::test(start_paused = true)]
async fn read_expired_after_held_connect_refuses_before_writing_any_request() -> Result<()> {
    let (mut client, mut peer) = tokio::io::duplex(4096);
    let deadline = tokio::time::Instant::now() + Duration::from_secs(5);
    tokio::time::advance(Duration::from_secs(6)).await;
    assert!(
        exchange_once(
            &mut client,
            &request(),
            65536,
            65536,
            Duration::from_secs(5),
            Some(deadline)
        )
        .await
        .is_err()
    );
    drop(client);
    let received: Option<ControlRequest> =
        local_ipc::read_message(&mut peer, Duration::from_secs(1)).await?;
    assert!(received.is_none());
    Ok(())
}

#[test]
fn tools_call_remaining_keeps_long_queries_and_never_refreshes_short_parents() -> Result<()> {
    for seconds in [2u64, 90] {
        let mut original = attempt();
        original.expires_monotonic_ns = seconds * 1_000_000_000;
        original.remaining_ns = original.expires_monotonic_ns;
        assert_eq!(
            read_remaining(
                "airk_search",
                original,
                ReadClock::UnixMonotonic,
                1_000_000_000
            )?,
            Duration::from_secs(seconds - 1)
        );
        assert!(
            read_remaining(
                "airk_search",
                original,
                ReadClock::UnixMonotonic,
                seconds * 1_000_000_000
            )
            .is_err()
        );
    }
    Ok(())
}

#[test]
fn reads_enforce_the_general_transport_ceiling() -> Result<()> {
    let mut limit = attempt();
    limit.expires_monotonic_ns = 125_000_000_000;
    limit.remaining_ns = 125_000_000_000;
    assert_eq!(
        read_remaining("airk_search", limit, ReadClock::UnixMonotonic, 0)?,
        Duration::from_secs(125)
    );
    limit.expires_monotonic_ns += 1;
    limit.remaining_ns += 1;
    assert!(read_remaining("airk_search", limit, ReadClock::UnixMonotonic, 0).is_err());
    Ok(())
}

#[tokio::test(start_paused = true)]
async fn tools_call_frame_retains_original_parent_until_response_and_sends_once() -> Result<()> {
    let (mut client, mut peer) = tokio::io::duplex(4096);
    let mut original = attempt();
    original.expires_monotonic_ns = 2_000_000_000;
    original.remaining_ns = 2_000_000_000;
    let expected = original;
    let request = ControlRequest {
        protocol: PROTOCOL_VERSION,
        expected_instance: None,
        method: ControlMethod::ToolsCall {
            tool: "airk_find_code".into(),
            arguments: serde_json::Map::new(),
            selection: airk_core::service::ToolSelection::Unselected,
            response_mode: airk_core::service::ToolResponseMode::Full,
            usage_client: airk_core::usage::ClientFamily::Cli,
            read_attempt: Some(original),
        },
    };
    let deadline = tokio::time::Instant::now() + Duration::from_secs(2);
    let task = tokio::spawn(async move {
        exchange_once(
            &mut client,
            &request,
            65536,
            65536,
            Duration::from_secs(135),
            Some(deadline),
        )
        .await
    });
    let received: ControlRequest = local_ipc::read_message(&mut peer, Duration::from_secs(1))
        .await?
        .unwrap();
    let ControlMethod::ToolsCall {
        read_attempt: Some(observed),
        ..
    } = received.method
    else {
        anyhow::bail!("missing original parent")
    };
    assert_eq!(observed.request_id, expected.request_id);
    assert_eq!(observed.expires_monotonic_ns, expected.expires_monotonic_ns);
    assert_eq!(observed.remaining_ns, expected.remaining_ns);
    tokio::time::advance(Duration::from_secs(3)).await;
    assert!(task.await?.is_err());
    let duplicate: Option<ControlRequest> =
        local_ipc::read_message(&mut peer, Duration::from_secs(1)).await?;
    assert!(duplicate.is_none());
    Ok(())
}

#[test]
fn removed_model_operations_are_rejected_at_control_decode() -> Result<()> {
    let control = serde_json::from_value::<ControlMethod>(serde_json::json!("resources"))?;
    assert!(matches!(control, ControlMethod::Resources));
    for name in [
        "arbiter",
        "arbiter_import_device",
        "arbiter_application",
        "arbiter_focus_rank",
        "arbiter_resident_focus_rank",
        "arbiter_focus_batch",
        "arbiter_next_read",
        "arbiter_context_action",
    ] {
        let frame = serde_json::json!({(name): {}});
        let Err(error) = serde_json::from_value::<ControlMethod>(frame) else {
            anyhow::bail!("removed operation still deserializes: {name}");
        };
        assert!(
            error
                .to_string()
                .contains(&format!("unknown variant `{name}`")),
            "{error}"
        );
    }
    Ok(())
}

#[test]
fn retired_embedding_controls_are_unknown_control_methods() {
    for (name, method) in [
        ("embedding_status", serde_json::json!("embedding_status")),
        ("start_embedding", serde_json::json!("start_embedding")),
        (
            "stop_embedding",
            serde_json::json!({"stop_embedding":{
                "worker":"11111111111111111111111111111111", "force":false
            }}),
        ),
    ] {
        let frame = serde_json::json!({
            "protocol": PROTOCOL_VERSION,
            "method": method,
        });
        let Err(error) = serde_json::from_value::<ControlRequest>(frame) else {
            panic!("retired {name} request decoded");
        };
        assert_eq!(error.classify(), serde_json::error::Category::Data);
        let message = error.to_string();
        assert!(
            message.starts_with("unknown variant ") && message.contains(name),
            "{message}"
        );
    }
}

/// The frames of the agent host and of hook capture, as AIRK 1.9 sent them.
#[test]
fn retired_agent_methods_are_unknown_control_methods() {
    let event = serde_json::json!({
        "schema": "airk.agent.hook/1", "client": "claude_code", "session": "fixture",
        "cwd": "/fixture/source", "event": "session_end",
    });
    for (name, input) in [
        ("agent_hook", serde_json::json!({"event": event})),
        (
            "agent_hook_receipt",
            serde_json::json!({"service_sha256": "2".repeat(64), "event": event}),
        ),
        ("agent_hook_capabilities", serde_json::json!({})),
        (
            "agent_hook_prompt_context",
            serde_json::json!({"cwd": "/fixture/source", "budget_ms": 10}),
        ),
        ("agent_sessions", serde_json::json!({"clear": false})),
        (
            "workbench_permission_apply",
            serde_json::json!({"update": {}}),
        ),
        (
            "workbench_record_disclosure",
            serde_json::json!({"full_text": true}),
        ),
    ] {
        let frame = serde_json::json!({
            "protocol": PROTOCOL_VERSION,
            "method": {(name): input},
        });
        let Err(error) = serde_json::from_value::<ControlRequest>(frame) else {
            panic!("retired {name} request decoded");
        };
        assert_eq!(error.classify(), serde_json::error::Category::Data);
        assert!(
            error
                .to_string()
                .starts_with(&format!("unknown variant `{name}`")),
            "{error}"
        );
    }
}

#[test]
fn retired_workbench_scoring_is_an_unknown_control_method() {
    for request in [
        serde_json::json!({"operation":"status"}),
        serde_json::json!({"operation":"score_screen_context","query":"fixture",
            "ordinary_count":0,"candidates":[]}),
    ] {
        let frame = serde_json::json!({
            "protocol": PROTOCOL_VERSION,
            "method":{"workbench_scoring":{"request":request}},
        });
        let Err(error) = serde_json::from_value::<ControlRequest>(frame) else {
            panic!("retired scoring request decoded");
        };
        assert_eq!(error.classify(), serde_json::error::Category::Data);
        assert!(
            error
                .to_string()
                .contains("unknown variant `workbench_scoring`"),
            "{error}"
        );
    }
}

#[tokio::test(start_paused = true)]
async fn a_closed_service_response_preserves_the_disconnect_class() -> Result<()> {
    let (mut client, mut peer) = tokio::io::duplex(4096);
    let read = tokio::spawn(async move {
        exchange_once(
            &mut client,
            &request(),
            65536,
            65536,
            Duration::from_secs(5),
            None,
        )
        .await
    });
    let received: Option<ControlRequest> =
        local_ipc::read_message(&mut peer, Duration::from_secs(1)).await?;
    assert!(matches!(received.unwrap().method, ControlMethod::Resources));
    drop(peer);
    let Err(error) = read.await? else {
        anyhow::bail!("a closed peer returned a control response");
    };
    assert_eq!(
        error.downcast_ref::<std::io::Error>().unwrap().kind(),
        std::io::ErrorKind::UnexpectedEof
    );
    Ok(())
}

#[tokio::test(start_paused = true)]
async fn health_response_limits_and_the_original_caller_deadline_are_both_enforced() -> Result<()> {
    for (allowance, caller, elapsed, delivered) in [
        (STARTUP_HEALTH_RESPONSE, 90, 45, true),
        (STARTUP_HEALTH_RESPONSE, 90, 61, false),
        (STARTUP_HEALTH_RESPONSE, 20, 21, false),
        (response_budget(&ControlMethod::Health), 90, 31, false),
    ] {
        let (mut client, mut peer) = tokio::io::duplex(4096);
        let deadline = tokio::time::Instant::now() + Duration::from_secs(caller);
        let task = tokio::spawn(async move {
            let request = ControlRequest {
                method: ControlMethod::Health,
                ..request()
            };
            exchange_once(
                &mut client,
                &request,
                request.method.request_frame_budget(),
                request.method.response_frame_budget(),
                allowance,
                Some(deadline),
            )
            .await
        });
        let received: ControlRequest = local_ipc::read_message(&mut peer, Duration::from_secs(1))
            .await?
            .unwrap();
        assert!(matches!(received.method, ControlMethod::Health));
        tokio::time::advance(Duration::from_secs(elapsed)).await;
        tokio::task::yield_now().await;
        if delivered {
            local_ipc::write_message(
                &mut peer,
                &ControlResponse::Failure {
                    code: "slow_reply".into(),
                },
                Duration::from_secs(1),
            )
            .await?;
            assert!(
                matches!(task.await??, ControlResponse::Failure { code } if code == "slow_reply")
            );
        } else {
            let Err(error) = task.await? else {
                anyhow::bail!("Health read exceeded its response allowance");
            };
            assert!(
                error
                    .downcast_ref::<local_ipc::FrameReadTimeout>()
                    .is_some()
            );
        }
        let duplicate: Option<ControlRequest> =
            local_ipc::read_message(&mut peer, Duration::from_secs(1)).await?;
        assert!(duplicate.is_none());
    }
    assert_eq!(
        response_budget(&ControlMethod::Health),
        Duration::from_secs(30)
    );
    assert_eq!(STARTUP_HEALTH_RESPONSE, Duration::from_secs(60));
    assert_eq!(
        response_budget(&ControlMethod::Shutdown),
        Duration::from_secs(5)
    );
    Ok(())
}

/// The folder tree keeps the caller's own deadline inside the read allowance.
#[test]
fn a_location_tree_is_bounded_by_the_read_attempt_it_carries() -> Result<()> {
    let now = airk_process::monotonic::now_ns()?;
    let remaining = 30_000_000_000;
    let mut attempt = attempt();
    attempt.clock = host_read_clock();
    attempt.expires_monotonic_ns = now + remaining;
    attempt.remaining_ns = remaining;
    let mut request = serde_json::json!({"location_tree": {"request": {
        "base": {"kind": "named", "name": "folder:Docs"}, "read_attempt": attempt}}});
    let method: ControlMethod = serde_json::from_value(request.clone())?;
    let sampled = tokio::time::Instant::now();
    let deadline = request_deadline(&method)?;
    assert!(deadline <= sampled + Duration::from_nanos(remaining));
    assert!(response_budget(&method) > Duration::from_nanos(remaining));

    // An attempt that has ended sends nothing.
    attempt.expires_monotonic_ns = now;
    request["location_tree"]["request"]["read_attempt"] = serde_json::to_value(attempt)?;
    let method: ControlMethod = serde_json::from_value(request)?;
    assert!(request_deadline(&method).is_err());
    Ok(())
}
