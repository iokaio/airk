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
        "result":{"status":"tools_catalog", "document":document}});
    let copy = document.clone();
    let dispatch: NativeDispatch = Arc::new(move |_, check| {
        let document = copy.clone();
        Box::pin(async move {
            check().map_err(anyhow::Error::msg)?;
            Ok(ControlResponse::ToolsCatalog { document })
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
    let records = json!({"key":"workbench.records.activity.capture","value":"full_text"});
    let child_limit = json!({"key":"workbench.childLimit","value":8});
    let accepted = json!({"key":"workbench.childLimitCautionAcceptedFor","value":8});
    let permission = json!({"key":"workbench.permissions.unlisted","value":"automatic"});
    for (request, (changes, code)) in (1..).zip([
        (json!([records]), owner),
        (json!([permission]), owner),
        (json!([child_limit]), unknown),
        (json!([accepted]), unknown),
        (json!([records, child_limit]), unknown),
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
            expiry: None,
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
            expiry: None,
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
            expiry: None,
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
            let context = owner.native_delivery(&credential, request_id)?.context;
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
    let delivery = plane.native_delivery(&session, request_id).unwrap();
    assert!(delivery.expiry.is_none(), "only a Find or Read expires so");
    let context = delivery.context;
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

/// The saved context of a Find or Read is the operation's own from the start,
/// so its grant, its read and every chunk end at one deadline. Another
/// operation keeps the deadline of its call.
#[tokio::test]
async fn a_native_find_saves_the_deadline_of_its_operation() {
    use std::time::{Duration, Instant};
    let plane = plane();
    let session = open(&plane);
    let call = |tool: &str| {
        let method = serde_json::json!({"tools_call": {
            "tool": tool, "arguments": {}, "selection": "admin"}});
        (
            method.to_string(),
            serde_json::json!({"method": method}).to_string(),
        )
    };
    let (find, wrapped) = call("find_code");
    let (read, _) = call("read_document");
    let (search, _) = call("airk_search");
    for (request, (text, limit)) in [
        (find.as_str(), Some(120)),
        (wrapped.as_str(), Some(120)),
        (read.as_str(), Some(5)),
        (search.as_str(), None),
        ("\"health\"", None),
    ]
    .into_iter()
    .enumerate()
    {
        let id = numbered(request as u16);
        let until = now().unwrap() + Duration::from_secs(124).as_nanos() as u64;
        // The plane of this test has no reader, so the call itself refuses.
        let _ = plane
            .native_call(
                session.clone(),
                id,
                "tools.call".into(),
                body(text),
                until,
                observed(Arc::default()),
                Arc::new(|| true),
            )
            .await;
        let requests = plane.native.lock().unwrap();
        let left = requests
            .entries
            .iter()
            .find(|((_, request), _)| *request == id)
            .and_then(|(_, entry)| entry.read_context.as_ref())
            .unwrap()
            .deadline()
            .saturating_duration_since(Instant::now());
        match limit {
            Some(limit) => assert!(left <= Duration::from_secs(limit), "{text}: {left:?}"),
            None => assert!(left > Duration::from_secs(120), "{text}: {left:?}"),
        }
    }
}

/// A Find or Read that outlives its own limit, while its call has time left, is
/// the typed expiry in the Admin form, whole and without anything of its
/// result. That holds while it is prepared and once its reply is ready. A reply
/// that has started stops, and neither keeps a place of the two running calls.
#[tokio::test]
async fn a_native_read_past_its_own_limit_is_the_fixed_expiry_or_stops() {
    use std::time::{Duration, Instant};
    let error = airk_core::evidence_read::EvidenceRefused::ReadAttemptExpired.error();
    assert_eq!(error.code, "read_attempt_expired");
    let is_expiry = |response: ControlResponse| {
        let ControlResponse::AdminNativeChunk { chunk } = response else {
            panic!("no Admin reply");
        };
        chunk.validate().unwrap();
        assert!(chunk.done && chunk.offset == 0 && chunk.http_status == 200);
        let reply: Value = serde_json::from_slice(&chunk.data).unwrap();
        let result = &reply["result"]["result"];
        assert_eq!(reply["operation"], "search.call", "{reply}");
        assert_eq!(result["isError"], true, "{reply}");
        assert_eq!(
            result["structuredContent"],
            json!({"error": error}),
            "{reply}"
        );
        assert!(!reply.to_string().contains("evidence of the read"));
    };
    let plane = plane();
    let session = open(&plane);
    let permit = plane
        .secrets()
        .sessions
        .native_permit(session.cookie(), session.csrf(), 0)
        .unwrap();
    let owner = secrets::digest(session.cookie());
    let context = |left: Duration| {
        airk_mcp::read_attempt::ReadAttemptContext::new(
            Instant::now() + Duration::from_secs(90),
            Default::default(),
        )
        .narrowed(Instant::now() + left)
    };
    let expiry = expiry("search.call").await.unwrap();
    let keep = |id: Incarnation, next: usize, left: Duration| {
        let mut requests = plane.native.lock().unwrap();
        requests.charged.fetch_add(1, Ordering::AcqRel);
        let reservation = Arc::new(Reservation(requests.charged.clone()));
        requests.entries.insert(
            (owner, id),
            Entry {
                read_context: Some(context(left)),
                deadline: deadline(),
                phase: Arc::new(AtomicU8::new(1)),
                body: Some(Reply {
                    status: 200,
                    bytes: b"evidence of the read".repeat(8 * 1024),
                    next,
                }),
                reservation: Some(reservation),
                session: Some(permit.clone()),
                expiry: Some(expiry.clone()),
            },
        );
    };
    let (over, live) = (Duration::ZERO, Duration::from_secs(60));
    // Ready, and not one byte of it was sent.
    keep(id(1), 0, over);
    is_expiry(plane.native_read(session.clone(), id(1), 0));
    keep(id(2), 0, over);
    is_expiry(plane.native.lock().unwrap().chunk(&(owner, id(2)), 0, 0));
    // A started reply goes on while it may, and then stops.
    let started = MAX_CHUNK_BYTES;
    keep(id(3), started, live);
    assert!(matches!(
        plane.native_read(session.clone(), id(3), started as u64),
        ControlResponse::AdminNativeChunk { chunk } if chunk.offset == started as u64
    ));
    keep(id(3), started, over);
    assert_failure(
        plane.native_read(session.clone(), id(3), started as u64),
        "admin_native_outcome_unknown",
    );
    assert_eq!(
        plane.native.lock().unwrap().charged.load(Ordering::Acquire),
        0
    );
    // The writer gets the same reply for a first chunk that waits too long.
    let delivery = plane.native_delivery(&session, id(2)).unwrap();
    assert!(delivery.context.deadline() <= Instant::now());
    is_expiry(ControlResponse::AdminNativeChunk {
        chunk: delivery.expiry.unwrap(),
    });
}

/// The operation's limit ends the preparation itself, not only its reply.
#[tokio::test]
async fn a_native_read_ends_its_preparation_at_its_own_limit() {
    use std::time::{Duration, Instant};
    let mut plane = plane();
    let session = open(&plane);
    // The grant check never answers.
    plane.scope_check = Some(Arc::new(|_, _| Box::pin(std::future::pending())));
    let grant = secrets::Grant {
        selection: serde_json::from_value(json!({
            "namespace": id(7), "expected_catalog_revision": 1,
            "index_ids": [], "project_ids": []
        }))
        .unwrap(),
        scope_identity: airk_core::identity::Sha256Digest::from_bytes([5; 32]),
        catalog_revision: airk_core::index_catalog::CatalogRevision::try_from(1).unwrap(),
        instance: Incarnation::from_bytes([0x41; 16]),
        selection_ref: None,
    };
    plane
        .secrets()
        .sessions
        .set_grant(session.cookie(), grant, 0)
        .unwrap();
    let method = json!({"tools_call": {"tool": "read_document",
        "arguments": {"path": "docs/plan.md"}, "selection": "admin",
        "response_mode": "full", "usage_client": "unknown"}});
    let before = Instant::now();
    let response = plane
        .native_call(
            session,
            id(1),
            "search.call".into(),
            body(&method.to_string()),
            deadline(),
            observed(Arc::default()),
            Arc::new(|| true),
        )
        .await;
    let elapsed = before.elapsed();
    assert!(elapsed >= Duration::from_secs(5), "{elapsed:?}");
    let ControlResponse::AdminNativeChunk { chunk } = response else {
        panic!("no Admin reply");
    };
    let reply: Value = serde_json::from_slice(&chunk.data).unwrap();
    assert_eq!(
        reply["result"]["result"]["structuredContent"]["error"]["code"], "read_attempt_expired",
        "{reply}"
    );
}
