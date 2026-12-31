// SPDX-License-Identifier: Apache-2.0
use super::*;
use crate::admin_plane::secrets::SESSION_IDLE_MS;
use serde_json::json;

fn plane() -> AdminPlane {
    let counter = Arc::new(AtomicU8::new(0));
    AdminPlane::with_sources(
        Arc::new(|_| Box::pin(async { anyhow::bail!("unexpected default dispatch") })),
        Incarnation::from_bytes([0x41; 16]),
        Arc::new(|| 0),
        Arc::new(move || Some([counter.fetch_add(1, Ordering::SeqCst) + 1; 32])),
    )
}
fn deadline() -> u64 {
    now().unwrap().checked_add(120_000_000_000).unwrap()
}
fn open(plane: &AdminPlane) -> NativeAdminSessionSecret {
    match plane.native_open(deadline()) {
        ControlResponse::AdminNativeOpened {
            session,
            service_instance,
        } => {
            assert_eq!(service_instance, Incarnation::from_bytes([0x41; 16]));
            session
        }
        _ => panic!("native open failed"),
    }
}
fn id(value: u8) -> Incarnation {
    Incarnation::from_bytes([value; 16])
}
fn body(text: &str) -> Box<serde_json::value::RawValue> {
    serde_json::value::RawValue::from_string(text.into()).unwrap()
}
fn observed(count: Arc<AtomicUsize>) -> NativeDispatch {
    Arc::new(move |_, check| {
        let count = count.clone();
        Box::pin(async move {
            check().map_err(anyhow::Error::msg)?;
            count.fetch_add(1, Ordering::SeqCst);
            Ok(ControlResponse::ClientErrorRecorded {})
        })
    })
}
fn assert_failure(response: ControlResponse, expected: &str) {
    assert!(matches!(response, ControlResponse::Failure { code } if code == expected));
}

#[test]
fn native_admin_open_close_shares_sessions_without_ending_other_owners() {
    let plane = plane();
    let first = open(&plane);
    let second = open(&plane);
    assert!(plane.native_valid(&first) && plane.native_valid(&second));
    assert!(matches!(
        plane.native_close(first.clone()),
        ControlResponse::AdminNativeClosed {}
    ));
    assert!(!plane.native_valid(&first));
    assert!(plane.native_valid(&second));
    assert_failure(plane.native_open(0), "admin_native_deadline");
    plane.end();
    assert!(!plane.native_valid(&second));
}

#[tokio::test]
async fn native_admin_cancel_before_delivery_prevents_dispatch_and_duplicate_call() {
    let plane = plane();
    let session = open(&plane);
    let count = Arc::new(AtomicUsize::new(0));
    assert!(matches!(
        plane.native_cancel(session.clone(), id(1)),
        ControlResponse::AdminNativeCancelled {}
    ));
    for _ in 0..2 {
        assert_failure(
            plane
                .native_call(
                    session.clone(),
                    id(1),
                    "service.health".into(),
                    body("\"health\""),
                    deadline(),
                    observed(count.clone()),
                    Arc::new(|| true),
                )
                .await,
            "admin_native_outcome_unknown",
        );
    }
    assert_eq!(count.load(Ordering::SeqCst), 0);
}

#[tokio::test]
async fn native_admin_retains_complete_unicode_response_and_refuses_replay() {
    let plane = plane();
    let session = open(&plane);
    let document = "é日本語🙂\\\"".repeat(50_000);
    let expected = json!({"schema":"airk-admin/1", "ok":true, "operation":"service.health",
        "result":{"status":"tool_result", "result":document}});
    let copy = document.clone();
    let dispatch: NativeDispatch = Arc::new(move |_, check| {
        let document = copy.clone();
        Box::pin(async move {
            check().map_err(anyhow::Error::msg)?;
            Ok(ControlResponse::ToolResult {
                result: document.into(),
            })
        })
    });
    let mut response = plane
        .native_call(
            session.clone(),
            id(2),
            "service.health".into(),
            body("\"health\""),
            deadline(),
            dispatch.clone(),
            Arc::new(|| true),
        )
        .await;
    let mut bytes = Vec::new();
    let mut chunks = 0;
    loop {
        let ControlResponse::AdminNativeChunk { chunk } = response else {
            panic!("missing chunk");
        };
        assert_eq!(chunk.http_status, 200);
        assert_eq!(chunk.offset, bytes.len() as u64);
        chunk.validate().unwrap();
        bytes.extend_from_slice(&chunk.data);
        chunks += 1;
        if chunk.done {
            break;
        }
        response = plane.native_read(session.clone(), id(2), bytes.len() as u64);
    }
    assert!(chunks > 1);
    let actual: Value = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(actual, expected);
    assert_failure(
        plane.native_read(session.clone(), id(2), bytes.len() as u64),
        "admin_native_outcome_unknown",
    );
    assert_failure(
        plane
            .native_call(
                session,
                id(2),
                "service.health".into(),
                body("\"health\""),
                deadline(),
                dispatch,
                Arc::new(|| true),
            )
            .await,
        "admin_native_outcome_unknown",
    );
}

/// Key refusals of the owner's Admin route: a key that does not exist comes
/// first, then a key that this route does not change.
#[tokio::test]
async fn native_admin_settings_refuse_unknown_keys_before_owner_keys() {
    let plane = plane();
    let session = open(&plane);
    let count = Arc::new(AtomicUsize::new(0));
    let owner = "settings_owner_required";
    let unknown = "settings_unknown_key";
    let related = json!({"key":"tools.related.enabled","value":true});
    let records = json!({"key":"workbench.records.activity.capture","value":"full_text"});
    let child_limit = json!({"key":"workbench.childLimit","value":8});
    let accepted = json!({"key":"workbench.childLimitCautionAcceptedFor","value":8});
    let permission = json!({"key":"workbench.permissions.unlisted","value":"automatic"});
    for (request, (changes, code)) in (1..).zip([
        (json!([related]), owner),
        (json!([records]), unknown),
        (json!([permission]), unknown),
        (json!([child_limit]), unknown),
        (json!([accepted]), unknown),
        (json!([related, child_limit]), unknown),
    ]) {
        let input = json!({"agent_settings_apply":{"request":{
            "expected_revision":"absent", "changes":changes,
        }}});
        let reply = plane
            .native_call(
                session.clone(),
                id(request),
                "agents.settings_apply".into(),
                body(&input.to_string()),
                deadline(),
                observed(count.clone()),
                Arc::new(|| true),
            )
            .await;
        let ControlResponse::AdminNativeChunk { chunk } = reply else {
            panic!("missing chunk");
        };
        assert_eq!(chunk.http_status, 409);
        let reply: Value = serde_json::from_slice(&chunk.data).unwrap();
        assert_eq!(reply["error"]["code"], code, "{changes}");
    }
    assert_eq!(count.load(Ordering::SeqCst), 0);
}

#[tokio::test]
async fn native_admin_cancellation_after_dispatch_suppresses_late_reply() {
    let plane = plane();
    let session = open(&plane);
    let entered = Arc::new(tokio::sync::Notify::new());
    let release = Arc::new(tokio::sync::Notify::new());
    let notification = entered.notified();
    let start = entered.clone();
    let finish = release.clone();
    let dispatch: NativeDispatch = Arc::new(move |_, check| {
        let start = start.clone();
        let finish = finish.clone();
        Box::pin(async move {
            check().map_err(anyhow::Error::msg)?;
            start.notify_one();
            finish.notified().await;
            Ok(ControlResponse::ClientErrorRecorded {})
        })
    });
    let call = plane.native_call(
        session.clone(),
        id(3),
        "service.health".into(),
        body("\"health\""),
        deadline(),
        dispatch,
        Arc::new(|| true),
    );
    let cancel_call = async {
        notification.await;
        assert!(matches!(
            plane.native_cancel(session.clone(), id(3)),
            ControlResponse::AdminNativeCancelled {}
        ));
        release.notify_one();
    };
    let (response, ()) = tokio::join!(call, cancel_call);
    assert_failure(response, "admin_native_outcome_unknown");
}

#[tokio::test]
async fn native_admin_body_operation_drain_and_deadline_refusals_have_no_dispatch() {
    let plane = plane();
    let session = open(&plane);
    let count = Arc::new(AtomicUsize::new(0));
    for (index, operation, text) in [
        (4, "unknown.operation", "\"health\""),
        (
            5,
            "service.health",
            "{\"admin_native_open\":{\"deadline_ns\":1}}",
        ),
        (6, "service.health", "\"shutdown\""),
    ] {
        let response = plane
            .native_call(
                session.clone(),
                id(index),
                operation.into(),
                body(text),
                deadline(),
                observed(count.clone()),
                Arc::new(|| true),
            )
            .await;
        let ControlResponse::AdminNativeChunk { chunk } = response else {
            panic!("missing refusal envelope");
        };
        assert!(chunk.http_status >= 400);
    }
    assert_failure(
        plane
            .native_call(
                session.clone(),
                id(7),
                "service.health".into(),
                body("\"health\""),
                0,
                observed(count.clone()),
                Arc::new(|| true),
            )
            .await,
        "admin_native_deadline",
    );
    let response = plane
        .native_call(
            session.clone(),
            id(8),
            "service.health".into(),
            body("\"health\""),
            deadline(),
            observed(count.clone()),
            Arc::new(|| false),
        )
        .await;
    assert!(
        matches!(response, ControlResponse::AdminNativeChunk { chunk } if chunk.http_status == 503)
    );
    let huge = serde_json::to_string(&"日".repeat(MAX_BODY_BYTES / 3 + 1)).unwrap();
    assert_failure(
        plane
            .native_call(
                session,
                id(9),
                "service.health".into(),
                body(&huge),
                deadline(),
                observed(count.clone()),
                Arc::new(|| true),
            )
            .await,
        "admin_native_request_too_large",
    );
    assert_eq!(count.load(Ordering::SeqCst), 0);
}

#[test]
fn native_admin_stream_keeps_full_existing_32_mib_boundary_and_strict_offsets() {
    let mut requests = Requests::default();
    let plane = plane();
    let session = open(&plane);
    let permit = plane
        .secrets()
        .sessions
        .native_permit(session.cookie(), session.csrf(), 0)
        .unwrap();
    let key = ([0x31; 32], id(10));
    let bytes = vec![b'x'; MAX_RESPONSE_BYTES as usize];
    requests.entries.insert(
        key,
        Entry {
            read_context: None,
            deadline: deadline(),
            phase: Arc::new(AtomicU8::new(1)),
            body: Some(Reply {
                status: 200,
                bytes,
                next: 0,
            }),
            reservation: None,
            session: Some(permit),
        },
    );
    assert_failure(requests.chunk(&key, 1, 0), "admin_native_outcome_unknown");
    let mut offset = 0;
    let mut chunks = 0;
    loop {
        let ControlResponse::AdminNativeChunk { chunk } = requests.chunk(&key, offset, 0) else {
            panic!("stream lost");
        };
        offset = chunk.validate().unwrap();
        assert_eq!(chunk.data, vec![b'x'; MAX_CHUNK_BYTES]);
        chunks += 1;
        if chunk.done {
            break;
        }
    }
    assert_eq!((offset, chunks), (33_554_432, 512));
    assert!(requests.entries[&key].reservation.is_none());
}

#[tokio::test]
async fn native_admin_cancel_and_close_keep_capacity_until_real_producers_finish() {
    let plane = plane();
    let session = open(&plane);
    let (entered, mut observed) = tokio::sync::mpsc::channel(2);
    let released = Arc::new(tokio::sync::Notify::new());
    let release = released.clone();
    let dispatch: NativeDispatch = Arc::new(move |_, check| {
        let entered = entered.clone();
        let release = release.clone();
        Box::pin(async move {
            check().map_err(anyhow::Error::msg)?;
            entered.try_send(()).unwrap();
            release.notified().await;
            Ok(ControlResponse::ClientErrorRecorded {})
        })
    });
    let first = plane.native_call(
        session.clone(),
        id(11),
        "service.health".into(),
        body("\"health\""),
        deadline(),
        dispatch.clone(),
        Arc::new(|| true),
    );
    let second = plane.native_call(
        session.clone(),
        id(12),
        "service.health".into(),
        body("\"health\""),
        deadline(),
        dispatch,
        Arc::new(|| true),
    );
    let control = async {
        observed.recv().await.unwrap();
        observed.recv().await.unwrap();
        assert_eq!(
            plane.native.lock().unwrap().charged.load(Ordering::SeqCst),
            2
        );
        let contexts: Vec<_> = plane
            .native
            .lock()
            .unwrap()
            .entries
            .values()
            .map(|entry| entry.read_context.as_ref().unwrap().clone())
            .collect();
        assert_eq!(contexts.len(), 2);
        assert!(
            contexts
                .iter()
                .all(|context| !context.cancellation().is_cancelled())
        );
        assert!(matches!(
            plane.native_cancel(session.clone(), id(11)),
            ControlResponse::AdminNativeCancelled {}
        ));
        assert!(matches!(
            plane.native_close(session.clone()),
            ControlResponse::AdminNativeClosed {}
        ));
        assert!(
            contexts
                .iter()
                .all(|context| context.cancellation().is_cancelled()),
            "cancel/close must reach the same original selected-read contexts"
        );
        let replacement = open(&plane);
        assert_failure(
            plane
                .native_call(
                    replacement,
                    id(13),
                    "service.health".into(),
                    body("\"health\""),
                    deadline(),
                    observed_dispatch(),
                    Arc::new(|| true),
                )
                .await,
            "admin_native_busy",
        );
        assert_eq!(
            plane.native.lock().unwrap().charged.load(Ordering::SeqCst),
            2
        );
        released.notify_waiters();
    };
    let (first, second, ()) = tokio::time::timeout(Duration::from_secs(5), async {
        tokio::join!(first, second, control)
    })
    .await
    .expect("producer/cancellation observations did not complete");
    assert_failure(first, "admin_native_outcome_unknown");
    assert_failure(second, "admin_native_outcome_unknown");
    assert_eq!(
        plane.native.lock().unwrap().charged.load(Ordering::SeqCst),
        0
    );
}

fn observed_dispatch() -> NativeDispatch {
    Arc::new(|_, _| Box::pin(async { anyhow::bail!("capacity refusal dispatched unexpectedly") }))
}

#[tokio::test]
async fn native_admin_expiry_during_dispatch_suppresses_completed_result() {
    let clock = Arc::new(std::sync::atomic::AtomicU64::new(0));
    let clock_source = clock.clone();
    let plane = AdminPlane::with_sources(
        Arc::new(|_| Box::pin(async { anyhow::bail!("unexpected default dispatch") })),
        Incarnation::from_bytes([0x41; 16]),
        Arc::new(move || clock_source.load(Ordering::SeqCst)),
        Arc::new(|| Some([0x23; 32])),
    );
    let session = open(&plane);
    let dispatch: NativeDispatch = Arc::new(move |_, check| {
        let clock = clock.clone();
        Box::pin(async move {
            check().map_err(anyhow::Error::msg)?;
            clock.store(SESSION_IDLE_MS, Ordering::SeqCst);
            assert_eq!(check(), Err("admin_session_invalid"));
            Ok(ControlResponse::ClientErrorRecorded {})
        })
    });
    assert_failure(
        plane
            .native_call(
                session,
                id(14),
                "service.health".into(),
                body("\"health\""),
                deadline(),
                dispatch,
                Arc::new(|| true),
            )
            .await,
        "admin_session_invalid",
    );
    assert_eq!(
        plane.native.lock().unwrap().charged.load(Ordering::SeqCst),
        0
    );
}

/// A window that was idle for the whole limit asks on a session that has
/// ended. Nothing of the call runs, the refusal has no session to be delivered
/// to, and the plane says that the session ended, so the service answers with
/// that and does not only close the connection (feedback issue 33).
#[tokio::test]
async fn native_admin_call_after_the_idle_limit_runs_nothing_and_its_session_has_ended() {
    let clock = Arc::new(std::sync::atomic::AtomicU64::new(0));
    let clock_source = clock.clone();
    let plane = AdminPlane::with_sources(
        Arc::new(|_| Box::pin(async { anyhow::bail!("unexpected default dispatch") })),
        Incarnation::from_bytes([0x41; 16]),
        Arc::new(move || clock_source.load(Ordering::SeqCst)),
        Arc::new(|| Some([0x23; 32])),
    );
    let session = open(&plane);
    let ran = Arc::new(AtomicUsize::new(0));
    let call = |request: u8| {
        plane.native_call(
            session.clone(),
            id(request),
            "service.health".into(),
            body("\"health\""),
            deadline(),
            observed(ran.clone()),
            Arc::new(|| true),
        )
    };

    // A call just inside the limit is served, delivered, and renews the time.
    clock.store(SESSION_IDLE_MS - 1, Ordering::SeqCst);
    let served = call(31).await;
    assert!(
        matches!(&served, ControlResponse::AdminNativeChunk { chunk } if chunk.http_status == 200),
        "{}",
        serde_json::to_string(&served).unwrap()
    );
    assert!(plane.native_delivery(&session, id(31)).is_ok());
    assert!(!plane.native_ended(&session));
    assert_eq!(ran.load(Ordering::SeqCst), 1);

    // One millisecond before the renewed limit the session still lives.
    clock.store(2 * SESSION_IDLE_MS - 2, Ordering::SeqCst);
    assert!(!plane.native_ended(&session));

    // At the limit it has ended. The call is refused before it runs.
    clock.store(2 * SESSION_IDLE_MS - 1, Ordering::SeqCst);
    let refused = call(32).await;
    assert!(
        matches!(&refused, ControlResponse::AdminNativeChunk { chunk } if chunk.http_status == 401),
        "{}",
        serde_json::to_string(&refused).unwrap()
    );
    assert_eq!(ran.load(Ordering::SeqCst), 1);
    assert!(plane.native_delivery(&session, id(32)).is_err());
    assert!(plane.native_ended(&session));
    // The next session of the same client lives, until it is closed.
    let next = open(&plane);
    assert!(!plane.native_ended(&next));
    assert!(matches!(
        plane.native_close(next.clone()),
        ControlResponse::AdminNativeClosed {}
    ));
    assert!(plane.native_ended(&next));
}

#[test]
fn native_admin_chunk_rechecks_expiry_after_session_admission() {
    let plane = plane();
    let session = open(&plane);
    let permit = plane
        .secrets()
        .sessions
        .native_permit(session.cookie(), session.csrf(), 0)
        .unwrap();
    let key = ([0x45; 32], id(15));
    let mut requests = Requests::default();
    requests.entries.insert(
        key,
        Entry {
            read_context: None,
            deadline: deadline(),
            phase: Arc::new(AtomicU8::new(1)),
            body: Some(Reply {
                status: 200,
                bytes: vec![1; MAX_CHUNK_BYTES + 1],
                next: 0,
            }),
            reservation: None,
            session: Some(permit),
        },
    );
    assert!(matches!(
        requests.chunk(&key, 0, 0),
        ControlResponse::AdminNativeChunk { .. }
    ));
    assert_failure(
        requests.chunk(&key, MAX_CHUNK_BYTES as u64, SESSION_IDLE_MS),
        "admin_session_invalid",
    );
    assert!(requests.entries[&key].body.is_none());
}

#[test]
fn native_admin_chunk_rechecks_original_deadline_at_delivery() {
    let plane = plane();
    let session = open(&plane);
    let permit = plane
        .secrets()
        .sessions
        .native_permit(session.cookie(), session.csrf(), 0)
        .unwrap();
    let key = ([0x46; 32], id(16));
    let mut requests = Requests::default();
    requests.entries.insert(
        key,
        Entry {
            read_context: None,
            deadline: 0,
            phase: Arc::new(AtomicU8::new(1)),
            body: Some(Reply {
                status: 200,
                bytes: vec![1],
                next: 0,
            }),
            reservation: None,
            session: Some(permit),
        },
    );
    assert_failure(requests.chunk(&key, 0, 0), "admin_native_outcome_unknown");
    assert!(requests.entries[&key].body.is_none());
    assert_eq!(requests.entries[&key].phase.load(Ordering::Acquire), 3);
}

struct NativePolicyGuard(Arc<std::sync::Mutex<u64>>);
impl airk_mcp::read_attempt::ReadDeliveryGuard for NativePolicyGuard {
    fn bindings_digest(&self) -> airk_core::identity::Sha256Digest {
        airk_core::identity::Sha256Digest::from_bytes([2; 32])
    }
    fn poll(
        &self,
        effect: &mut dyn FnMut() -> Poll<std::io::Result<usize>>,
    ) -> Poll<std::io::Result<usize>> {
        let revision = self.0.lock().unwrap();
        if *revision != 1 {
            return Poll::Ready(Err(std::io::Error::new(
                std::io::ErrorKind::PermissionDenied,
                "native policy revoked",
            )));
        }
        effect()
    }
}
#[tokio::test]
async fn native_original_delivery_custody_survives_final_chunk_and_fences_late_policy_change() {
    let plane = Arc::new(plane());
    let session = open(&plane);
    let request_id = id(44);
    let policy = Arc::new(std::sync::Mutex::new(1u64));
    let guarded = policy.clone();
    let owner = plane.clone();
    let credential = session.clone();
    let dispatch: NativeDispatch = Arc::new(move |_, check| {
        let owner = owner.clone();
        let credential = credential.clone();
        let guarded = guarded.clone();
        Box::pin(async move {
            check().map_err(anyhow::Error::msg)?;
            let context = owner.native_delivery(&credential, request_id)?;
            context.retain_delivery_guard(Arc::new(NativePolicyGuard(guarded)))?;
            Ok(ControlResponse::ClientErrorRecorded {})
        })
    });
    let response = plane
        .native_call(
            session.clone(),
            request_id,
            "service.health".into(),
            body("\"health\""),
            deadline(),
            dispatch,
            Arc::new(|| true),
        )
        .await;
    assert!(matches!(response,ControlResponse::AdminNativeChunk{chunk} if chunk.done));
    let context = plane.native_delivery(&session, request_id).unwrap();
    let writes = AtomicUsize::new(0);
    assert!(matches!(
        context.poll_delivery(&mut || {
            writes.fetch_add(1, Ordering::SeqCst);
            Poll::Ready(Ok(1))
        }),
        Poll::Ready(Ok(1))
    ));
    *policy.lock().unwrap() = 2;
    assert!(matches!(
        context.poll_delivery(&mut || {
            writes.fetch_add(1, Ordering::SeqCst);
            Poll::Ready(Ok(1))
        }),
        Poll::Ready(Err(_))
    ));
    assert_eq!(
        writes.load(Ordering::SeqCst),
        1,
        "last chunk cannot bypass the retained actual IO policy guard"
    );
    assert!(
        plane.native_delivery(&session, id(45)).is_err(),
        "missing custody must not mint a new context"
    );
    plane.native_cancel(session.clone(), request_id);
    assert!(plane.native_delivery(&session, request_id).is_err());
}

fn numbered(value: u16) -> Incarnation {
    let mut bytes = [0x7a; 16];
    bytes[..2].copy_from_slice(&value.to_be_bytes());
    Incarnation::from_bytes(bytes)
}
async fn health(
    plane: &AdminPlane,
    session: &NativeAdminSessionSecret,
    request: Incarnation,
    deadline_ns: u64,
    count: &Arc<AtomicUsize>,
) -> ControlResponse {
    plane
        .native_call(
            session.clone(),
            request,
            "service.health".into(),
            body("\"health\""),
            deadline_ns,
            observed(count.clone()),
            Arc::new(|| true),
        )
        .await
}
fn assert_complete(response: ControlResponse) {
    assert!(
        matches!(response, ControlResponse::AdminNativeChunk { chunk } if chunk.done && chunk.http_status == 200)
    );
}

#[tokio::test]
async fn native_admin_serves_200_finished_reads_inside_one_deadline() {
    let plane = plane();
    let session = open(&plane);
    let count = Arc::new(AtomicUsize::new(0));
    let shared_deadline = deadline();
    for request in 0..200 {
        assert_complete(health(&plane, &session, numbered(request), shared_deadline, &count).await);
    }
    assert_eq!(count.load(Ordering::SeqCst), 200);
    {
        let requests = plane.native.lock().unwrap();
        assert_eq!(requests.entries.len(), 200);
        assert_eq!(requests.charged.load(Ordering::SeqCst), 0);
        assert!(requests.entries.values().all(|entry| {
            entry.body.is_none()
                && entry.reservation.is_none()
                && entry
                    .read_context
                    .as_ref()
                    .is_some_and(|context| context.lifetime_guard().is_none())
        }));
    }
    // A cancel that arrives before its call is remembered here too, and stops that call.
    assert!(matches!(
        plane.native_cancel(session.clone(), numbered(200)),
        ControlResponse::AdminNativeCancelled {}
    ));
    assert_failure(
        health(&plane, &session, numbered(200), shared_deadline, &count).await,
        "admin_native_outcome_unknown",
    );
    assert_eq!(count.load(Ordering::SeqCst), 200);
}

#[tokio::test]
async fn native_admin_refuses_a_delivered_id_again_for_a_read_and_for_a_change() {
    let plane = plane();
    let session = open(&plane);
    let count = Arc::new(AtomicUsize::new(0));
    let cancel_job = format!("{{\"cancel\":{{\"id\":\"{}\"}}}}", "5c".repeat(32));
    for (request, operation, text) in [
        (1, "service.health", "\"health\""),
        (2, "jobs.cancel", cancel_job.as_str()),
    ] {
        let before = count.load(Ordering::SeqCst);
        let call = || {
            plane.native_call(
                session.clone(),
                numbered(request),
                operation.into(),
                body(text),
                deadline(),
                observed(count.clone()),
                Arc::new(|| true),
            )
        };
        assert_complete(call().await);
        // The pipe writer still finds this exact reply's original context.
        assert!(plane.native_delivery(&session, numbered(request)).is_ok());
        assert_failure(call().await, "admin_native_outcome_unknown");
        assert_eq!(count.load(Ordering::SeqCst), before + 1, "{operation}");
    }
}

#[tokio::test]
async fn native_admin_remembers_1024_ids_until_their_deadline_and_refuses_the_next() {
    let plane = plane();
    let session = open(&plane);
    let count = Arc::new(AtomicUsize::new(0));
    let first_deadline = deadline();
    for request in 0..1_024 {
        assert_complete(health(&plane, &session, numbered(request), first_deadline, &count).await);
    }
    assert_failure(
        health(&plane, &session, numbered(1_024), deadline(), &count).await,
        "admin_native_busy",
    );
    assert_failure(
        plane.native_cancel(session.clone(), numbered(1_025)),
        "admin_native_busy",
    );
    // A remembered ID still takes its cancel, and adds no entry.
    assert!(matches!(
        plane.native_cancel(session.clone(), numbered(7)),
        ControlResponse::AdminNativeCancelled {}
    ));
    assert_eq!(count.load(Ordering::SeqCst), 1_024);
    {
        let mut requests = plane.native.lock().unwrap();
        requests.purge(first_deadline - 1);
        assert_eq!(requests.entries.len(), 1_024);
        requests.purge(first_deadline);
        assert_eq!(requests.entries.len(), 0);
    }
    assert_complete(health(&plane, &session, numbered(1_024), deadline(), &count).await);
    assert_eq!(count.load(Ordering::SeqCst), 1_025);
}

#[tokio::test]
async fn native_admin_refuses_a_third_call_while_two_are_running() {
    let plane = plane();
    let session = open(&plane);
    let (entered, mut running) = tokio::sync::mpsc::channel(2);
    let released = Arc::new(tokio::sync::Notify::new());
    let release = released.clone();
    let dispatch: NativeDispatch = Arc::new(move |_, check| {
        let entered = entered.clone();
        let release = release.clone();
        Box::pin(async move {
            check().map_err(anyhow::Error::msg)?;
            let finish = release.notified();
            entered.try_send(()).unwrap();
            finish.await;
            Ok(ControlResponse::ClientErrorRecorded {})
        })
    });
    let held = |request| {
        plane.native_call(
            session.clone(),
            numbered(request),
            "service.health".into(),
            body("\"health\""),
            deadline(),
            dispatch.clone(),
            Arc::new(|| true),
        )
    };
    let count = Arc::new(AtomicUsize::new(0));
    let control = async {
        running.recv().await.unwrap();
        running.recv().await.unwrap();
        assert_failure(
            health(&plane, &session, numbered(3), deadline(), &count).await,
            "admin_native_busy",
        );
        released.notify_waiters();
    };
    let (first, second, ()) = tokio::time::timeout(Duration::from_secs(5), async {
        tokio::join!(held(1), held(2), control)
    })
    .await
    .expect("two running calls were not observed");
    assert_complete(first);
    assert_complete(second);
    assert_eq!(count.load(Ordering::SeqCst), 0);
    // The refused ID was never remembered, so the same call may now run.
    assert_complete(health(&plane, &session, numbered(3), deadline(), &count).await);
    assert_eq!(count.load(Ordering::SeqCst), 1);
}

#[tokio::test]
async fn agent_setup_calls_cannot_be_served_by_the_native_admin_transport() {
    let plane = plane();
    let session = open(&plane);
    let count = Arc::new(AtomicUsize::new(0));
    for (number, operation) in [
        "agents.status",
        "agents.config",
        "agents.test",
        "agents.preview",
        "agents.apply",
        "service.startup",
        "service.startup_set",
    ]
    .into_iter()
    .enumerate()
    {
        let reply = plane
            .native_call(
                session.clone(),
                id(number as u8 + 1),
                operation.to_owned(),
                body("{}"),
                deadline(),
                observed(count.clone()),
                Arc::new(|| true),
            )
            .await;
        let ControlResponse::AdminNativeChunk { chunk } = reply else {
            panic!("expected the refused envelope for {operation}");
        };
        assert!(chunk.done);
        let envelope: Value = serde_json::from_slice(&chunk.data).unwrap();
        assert_eq!(envelope["ok"], false, "{operation}: {envelope}");
        assert_eq!(
            envelope["error"]["code"], "admin_malformed_request",
            "{operation}"
        );
    }
    assert_eq!(count.load(Ordering::SeqCst), 0);
}
