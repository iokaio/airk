// SPDX-License-Identifier: Apache-2.0
use super::*;
use airk_core::{
    identity::Incarnation,
    service::RequestKey,
    service_lifecycle::{LifecycleAction, LifecyclePhase},
};
use airk_store::service::registry::ServiceRegistry;

/// A caller that waits keeps its read; one that closes its connection ends it.
#[tokio::test]
async fn a_closed_connection_cancels_the_read_and_a_waiting_one_does_not() {
    use std::sync::atomic::{AtomicBool, Ordering};

    let cancelled = AtomicBool::new(false);
    let (mut service, caller) = tokio::io::duplex(64);
    let answer = until_closed(
        &mut service,
        || cancelled.store(true, Ordering::SeqCst),
        async {
            tokio::task::yield_now().await;
            "complete"
        },
    )
    .await;
    assert_eq!(answer, "complete");
    assert!(!cancelled.load(Ordering::SeqCst));

    drop(caller);
    let stopped = tokio::sync::Notify::new();
    let answer = tokio::time::timeout(
        Duration::from_secs(5),
        until_closed(&mut service, || stopped.notify_one(), async {
            // The work ends only because it is told to.
            stopped.notified().await;
            "cancelled"
        }),
    )
    .await
    .expect("the closed connection did not end the read");
    assert_eq!(answer, "cancelled");
}

#[tokio::test]
async fn trim_native_hook_frames_refuse_before_service_dispatch() -> Result<()> {
    use airk_core::agent_assist::hook::{HOOK_SCHEMA, HookClient, HookEvent, HookEventKind};
    use airk_core::identity::Sha256Digest;

    let event = HookEvent {
        schema: HOOK_SCHEMA.into(),
        client: HookClient::ClaudeCode,
        session: "hook-refusal-fixture".into(),
        agent: None,
        cwd: "/fixture/source".into(),
        event: HookEventKind::SessionEnd,
        observations: Vec::new(),
        tool_evidence: None,
        failure_link: None,
        command_result: None,
        profile: None,
    };
    let instance = Incarnation::from_bytes([1; 16]);
    for method in [
        ControlMethod::AgentHook {
            event: event.clone(),
        },
        ControlMethod::AgentHookReceipt {
            service_sha256: Sha256Digest::from_bytes([2; 32]),
            event,
        },
        ControlMethod::AgentHookCapabilities {},
        ControlMethod::AgentHookPromptContext {
            cwd: "/fixture/source".into(),
            profile: None,
            budget_ms: 10,
        },
    ] {
        let mut request = ControlRequest {
            method,
            protocol: PROTOCOL_VERSION,
            expected_instance: Some(instance),
        };
        let (mut writer, mut reader) = tokio::io::duplex(1024);
        assert!(refuse_trim_hook(&mut writer, &request, instance).await?);
        let response: ControlResponse =
            local_ipc::read_message(&mut reader, Duration::from_secs(1))
                .await?
                .expect("one refusal frame");
        assert!(
            matches!(response, ControlResponse::Failure { code } if code == "scoped_read_unavailable")
        );
        request.expected_instance = Some(Incarnation::from_bytes([3; 16]));
        assert!(!refuse_trim_hook(&mut writer, &request, instance).await?);
    }
    let (mut writer, _) = tokio::io::duplex(1024);
    let health = ControlRequest {
        method: ControlMethod::Health,
        protocol: PROTOCOL_VERSION,
        expected_instance: Some(instance),
    };
    assert!(!refuse_trim_hook(&mut writer, &health, instance).await?);
    Ok(())
}

async fn accepted_lifecycle_survives_failed_delivery(action: LifecycleAction) -> Result<()> {
    let directory = airk_host::test_support::tempdir()?;
    let root = directory.path().canonicalize()?;
    let instance = Incarnation::from_bytes([0x21; 16]);
    let caller = Incarnation::from_bytes([0x22; 16]);
    let mut registry = ServiceRegistry::open(&root, Incarnation::from_bytes([0x23; 16]))?;
    let (namespace, epoch) = registry.request_epoch()?;
    let key = RequestKey {
        namespace,
        epoch,
        nonce: Incarnation::from_bytes([0x24; 16]),
    };
    drop(registry);
    let runtime = "25".repeat(32);
    let accepted = lifecycle::accept(&root, instance, &runtime, action, caller, key.clone())?;
    assert_eq!(accepted.phase, LifecyclePhase::Draining);
    let shutdown = Notify::new();
    let error = deliver_control_response(&shutdown, true, async {
        anyhow::bail!("injected response writer failure")
    })
    .await
    .expect_err("response failure stays observable");
    assert_eq!(error.to_string(), "injected response writer failure");
    // No timing or sleep: an accepted shutdown must already have a pending
    // notification even though the response writer failed immediately.
    tokio::time::timeout(Duration::ZERO, shutdown.notified())
        .await
        .expect("accepted lifecycle must notify drain despite failed delivery");
    let replay = lifecycle::accept(&root, instance, &runtime, action, caller, key)?;
    assert_eq!(
        serde_json::to_value(replay)?,
        serde_json::to_value(&accepted)?,
        "the original receipt survives delivery loss"
    );
    lifecycle::finish_drain(&root, &accepted)?;
    let settled = ServiceRegistry::open_saved(&root)?
        .lifecycle_by_id(accepted.id)?
        .expect("original durable record");
    assert_eq!(settled.id, accepted.id);
    assert_eq!(settled.request, accepted.request);
    assert_eq!(
        settled.phase,
        match action {
            LifecycleAction::Stop => LifecyclePhase::Complete,
            LifecycleAction::Restart => LifecyclePhase::Starting,
        }
    );
    Ok(())
}

#[tokio::test]
async fn native_delivery_diagnostics_follow_the_final_admin_chunk() -> Result<()> {
    let context = airk_mcp::read_attempt::ReadAttemptContext::for_transport(Default::default());
    let (enqueued, mut observed) = tokio::sync::oneshot::channel();
    context.defer_delivery_diagnostic(move || {
        let _ = enqueued.send(());
    });
    let (mut writer, mut reader) = tokio::io::duplex(1024);
    for (offset, done) in [(0, false), (1, true)] {
        let response = airk_core::service::ControlResponse::AdminNativeChunk {
            chunk: airk_core::native_admin::NativeAdminChunk {
                http_status: 200,
                total_bytes: 2,
                offset,
                data: vec![if done { b'b' } else { b'a' }],
                done,
            },
        };
        super::policy_writer::write_response(
            &mut writer,
            &context,
            None,
            super::policy_writer::Form::Other,
            &response,
            1024,
        )
        .await?;
        if done {
            observed.try_recv()?;
        } else {
            assert_eq!(
                observed.try_recv(),
                Err(tokio::sync::oneshot::error::TryRecvError::Empty)
            );
        }
        let actual: airk_core::service::ControlResponse =
            crate::local_ipc::read_message(&mut reader, std::time::Duration::from_secs(1))
                .await?
                .expect("missing native Admin frame");
        assert!(
            matches!(actual, airk_core::service::ControlResponse::AdminNativeChunk {chunk} if chunk.offset == offset && chunk.done == done)
        );
    }
    Ok(())
}

#[tokio::test]
async fn accepted_stop_notifies_drain_after_response_writer_failure() -> Result<()> {
    accepted_lifecycle_survives_failed_delivery(LifecycleAction::Stop).await
}

#[tokio::test]
async fn accepted_restart_notifies_drain_after_response_writer_failure() -> Result<()> {
    accepted_lifecycle_survives_failed_delivery(LifecycleAction::Restart).await
}

#[tokio::test]
async fn a_non_shutdown_response_failure_does_not_request_shutdown() -> Result<()> {
    let shutdown = Notify::new();
    assert!(
        deliver_control_response(&shutdown, false, async {
            anyhow::bail!("injected response writer failure")
        })
        .await
        .is_err()
    );
    assert!(
        tokio::time::timeout(Duration::ZERO, shutdown.notified())
            .await
            .is_err()
    );
    Ok(())
}

#[tokio::test]
async fn a_successfully_delivered_shutdown_still_notifies() -> Result<()> {
    let shutdown = Notify::new();
    deliver_control_response(&shutdown, true, async { Ok(()) }).await?;
    tokio::time::timeout(Duration::ZERO, shutdown.notified()).await?;
    Ok(())
}

#[tokio::test]
async fn an_accepted_shutdown_is_notified_before_the_writer_is_polled() -> Result<()> {
    let shutdown = Notify::new();
    deliver_control_response(&shutdown, true, async {
        tokio::time::timeout(Duration::ZERO, shutdown.notified())
            .await
            .expect("drain notification must not wait for any response progress");
        Ok(())
    })
    .await
}
