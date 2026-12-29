// SPDX-License-Identifier: Apache-2.0
use super::*;
use airk_core::{
    identity::Incarnation, index_catalog::CatalogRevision, scoped_reads::SelectionOwnerKind,
};
#[tokio::test]
async fn actual_outer_write_checks_live_nonce_even_when_native_generation_did_not_change()
-> Result<()> {
    use tokio::io::AsyncReadExt;
    let service = Incarnation::from_bytes([1; 16]);
    let namespace = Incarnation::from_bytes([2; 16]);
    let gate = NativeCatalogAdmission::new(service, namespace, CatalogRevision::INITIAL, 1)?;
    let selection = SelectionScopeRef {
        owner: SelectionOwnerKind::Admin,
        grant_nonce: Incarnation::from_bytes([3; 16]),
        service_instance: service,
        scope_identity: Sha256Digest::from_bytes([4; 32]),
        catalog_revision: CatalogRevision::INITIAL,
    };
    gate.register_selection(&selection)?;
    let issue = gate.begin_issue(namespace, CatalogRevision::INITIAL)?;
    let context =
        ReadAttemptContext::new(Instant::now() + Duration::from_secs(5), Default::default());
    context.retain_source_delivery_guard(Arc::new(SourceDelivery {
        gate: gate.clone(),
        issue,
        selection: None,
        identity: Sha256Digest::from_bytes([5; 32]),
    }))?;
    context.retain_source_delivery_guard(Arc::new(SourceDelivery {
        gate: gate.clone(),
        issue,
        selection: Some(selection),
        identity: Sha256Digest::from_bytes([6; 32]),
    }))?;
    let (mut reader, mut raw) = tokio::io::duplex(1);
    let writing = tokio::spawn(async move {
        let mut writer = crate::service_runtime::policy_writer::PolicyWriter {
            inner: &mut raw,
            started: &Default::default(),
            context: &context,
        };
        airk_ipc::endpoint::write_message(
            &mut writer,
            &ControlResponse::Failure {
                code: "synthetic-private-admin-body".into(),
            },
            Duration::from_secs(5),
        )
        .await
    });
    let mut prefix = [0u8; 1];
    reader.read_exact(&mut prefix).await?;
    let pending = gate.revoke_selection(&[selection.grant_nonce])?;
    assert!(pending.is_empty());
    gate.check_issue(issue)?; // A mere issue/clock probe would incorrectly pass.
    let mut remainder = Vec::new();
    reader.read_to_end(&mut remainder).await?;
    assert!(writing.await?.is_err());
    assert!(
        1 + remainder.len() < 4,
        "revoked native nonce must close a partial exchange without fallback"
    );
    Ok(())
}

#[tokio::test]
async fn ordinary_search_outer_write_refuses_revocation_without_replacing_result() -> Result<()> {
    use tokio::io::AsyncReadExt;
    for mode in ["nonce", "mutation", "cancellation"] {
        let service = Incarnation::from_bytes([31; 16]);
        let namespace = Incarnation::from_bytes([32; 16]);
        let gate = NativeCatalogAdmission::new(service, namespace, CatalogRevision::INITIAL, 1)?;
        let selection = SelectionScopeRef {
            owner: SelectionOwnerKind::Admin,
            grant_nonce: Incarnation::from_bytes([33; 16]),
            service_instance: service,
            scope_identity: Sha256Digest::from_bytes([34; 32]),
            catalog_revision: CatalogRevision::INITIAL,
        };
        gate.register_selection(&selection)?;
        let issue = gate.begin_issue(namespace, CatalogRevision::INITIAL)?;
        let context =
            ReadAttemptContext::new(Instant::now() + Duration::from_secs(5), Default::default())
                .with_request_id(Incarnation::from_bytes([35; 16]))?;
        let original = airk_host::read_attempt::encode(&context, context.request_id().unwrap())?;
        let context = context.capture_transport_attempt(original)?;
        context.retain_source_delivery_guard(Arc::new(SourceDelivery {
            gate: gate.clone(),
            issue,
            selection: Some(selection),
            identity: Sha256Digest::from_bytes([37; 32]),
        }))?;
        let original_result = ControlResponse::ToolResult {
            result: serde_json::json!({"content":[{"type":"text","text":"complete original source evidence"}],"structuredContent":{"future_original":{"kept":true}}}),
        };
        let cancellation = context.cancellation().clone();
        let original_bytes = serde_json::to_vec(&original_result)?;
        let (mut reader, mut raw) = tokio::io::duplex(1);
        let writing = tokio::spawn(async move {
            let mut writer = crate::service_runtime::policy_writer::PolicyWriter {
                inner: &mut raw,
                started: &Default::default(),
                context: &context,
            };
            airk_ipc::endpoint::write_message(&mut writer, &original_result, Duration::from_secs(5))
                .await
        });
        let mut first = [0u8; 1];
        reader.read_exact(&mut first).await?;
        match mode {
            "nonce" => {
                assert!(gate.revoke_selection(&[selection.grant_nonce])?.is_empty());
                gate.check_issue(issue)?;
            }
            "mutation" => {
                let request = airk_core::catalog_management::CatalogRequest {
                    caller: Incarnation::from_bytes([38; 16]),
                    key: airk_core::service::RequestKey {
                        namespace,
                        epoch: 1,
                        nonce: Incarnation::from_bytes([39; 16]),
                    },
                    expected_catalog_revision: CatalogRevision::INITIAL,
                    operation: airk_core::catalog_management::CatalogOperation::DeleteProject {
                        id: airk_core::index_catalog::QueryProjectId::from_identity(
                            Incarnation::from_bytes([40; 16]),
                        ),
                        expected_definition_revision: CatalogRevision::INITIAL,
                        expected_scope_revision: CatalogRevision::INITIAL,
                        expected_defaults_revision: CatalogRevision::INITIAL,
                    },
                };
                gate.close_request_admission(&request)?;
                assert!(gate.check_issue(issue).is_err());
            }
            _ => cancellation.cancel(),
        }
        let mut remainder = Vec::new();
        reader.read_to_end(&mut remainder).await?;
        assert!(writing.await?.is_err());
        assert!(
            1 + remainder.len() < 4,
            "revoked original nonce must suppress the partial native frame, not emit fallback"
        );
        assert!(
            original_bytes
                .windows(b"complete original source evidence".len())
                .any(|bytes| bytes == b"complete original source evidence")
        );
    }
    Ok(())
}

/// A page or a refusal of the folder tree describes a folder. When the read
/// loses its selection after the folder was resolved, only the fixed refusal
/// reaches the caller.
#[tokio::test]
async fn a_folder_tree_answer_distinguishes_an_ended_issue_from_revoked_access() -> Result<()> {
    let page = serde_json::json!({"status": "location_tree", "reply": {
        "status": {
            "scope": "folder:Private", "members": [],
            "selection": {"include": []}, "coverage": "complete"},
        "rows": [], "total": {"kind": "exact", "count": 0}}});
    let refusal = serde_json::json!({"status": "failure", "code": "location_not_found"});
    let fixed = serde_json::json!({"status": "failure", "code": "scoped_read_unavailable"});
    let interrupted =
        serde_json::json!({"status":"retry", "code":"read_interrupted", "retry_after_ms":100});
    for (answer, closed, lost, expected) in [
        (&page, false, false, &page),
        (&refusal, false, false, &refusal),
        (&page, true, false, &interrupted),
        (&refusal, true, false, &interrupted),
        (&page, false, true, &fixed),
        (&refusal, true, true, &interrupted),
    ] {
        let service = Incarnation::from_bytes([41; 16]);
        let namespace = Incarnation::from_bytes([42; 16]);
        let gate = NativeCatalogAdmission::new(service, namespace, CatalogRevision::INITIAL, 1)?;
        let selection = SelectionScopeRef {
            owner: SelectionOwnerKind::Agent,
            grant_nonce: Incarnation::from_bytes([43; 16]),
            service_instance: service,
            scope_identity: Sha256Digest::from_bytes([44; 32]),
            catalog_revision: CatalogRevision::INITIAL,
        };
        gate.register_selection(&selection)?;
        let issue = gate.begin_issue(namespace, CatalogRevision::INITIAL)?;
        let context =
            ReadAttemptContext::new(Instant::now() + Duration::from_secs(90), Default::default());
        context.retain_source_delivery_guard(Arc::new(SourceDelivery {
            gate: gate.clone(),
            issue,
            selection: Some(selection),
            identity: selection.scope_identity,
        }))?;
        if closed {
            use airk_core::{
                catalog_management::{CatalogOperation, CatalogRequest},
                index_catalog::QueryProjectId,
                service::RequestKey,
            };
            gate.close_request_admission(&CatalogRequest {
                caller: service,
                key: RequestKey {
                    namespace,
                    epoch: 1,
                    nonce: Incarnation::from_bytes([45; 16]),
                },
                expected_catalog_revision: CatalogRevision::INITIAL,
                operation: CatalogOperation::DeleteProject {
                    id: QueryProjectId::from_identity(Incarnation::from_bytes([46; 16])),
                    expected_definition_revision: CatalogRevision::INITIAL,
                    expected_scope_revision: CatalogRevision::INITIAL,
                    expected_defaults_revision: CatalogRevision::INITIAL,
                },
            })?;
        }
        if lost {
            assert!(gate.revoke_selection(&[selection.grant_nonce])?.is_empty());
        }
        let response: ControlResponse = serde_json::from_value(answer.clone())?;
        let (mut writer, mut reader) = tokio::io::duplex(4096);
        crate::service_runtime::policy_writer::write_response(
            &mut writer,
            &context,
            crate::service_runtime::policy_writer::Form::Other,
            &response,
            4096,
        )
        .await?;
        drop(writer);
        let actual: serde_json::Value =
            airk_ipc::endpoint::read_message(&mut reader, Duration::from_secs(5))
                .await?
                .context("missing answer frame")?;
        assert_eq!(&actual, expected);
        if closed && lost {
            context.mark_source_scope_lost();
            assert_eq!(
                context.source_delivery_refusal(),
                Some("scoped_read_unavailable")
            );
        }
    }
    Ok(())
}

/// Accepts at most eight bytes per write and records every accepted byte. At
/// one write it first parks and hands its waker to the test, which changes
/// something and wakes it, or never does.
struct RecordingWriter {
    accepted: Arc<std::sync::Mutex<Vec<u8>>>,
    writes: Arc<std::sync::Mutex<Vec<usize>>>,
    park_at: Option<(usize, tokio::sync::oneshot::Sender<std::task::Waker>)>,
}
impl RecordingWriter {
    fn new(park_at: Option<(usize, tokio::sync::oneshot::Sender<std::task::Waker>)>) -> Self {
        Self {
            accepted: Arc::default(),
            writes: Arc::default(),
            park_at,
        }
    }
}
impl tokio::io::AsyncWrite for RecordingWriter {
    fn poll_write(
        mut self: std::pin::Pin<&mut Self>,
        context: &mut std::task::Context<'_>,
        bytes: &[u8],
    ) -> Poll<std::io::Result<usize>> {
        let write = self.writes.lock().unwrap().len();
        if self.park_at.as_ref().is_some_and(|(at, _)| *at == write) {
            let (_, waker) = self.park_at.take().unwrap();
            let _ = waker.send(context.waker().clone());
            return Poll::Pending;
        }
        let count = bytes.len().min(8);
        self.accepted
            .lock()
            .unwrap()
            .extend_from_slice(&bytes[..count]);
        self.writes.lock().unwrap().push(count);
        Poll::Ready(Ok(count))
    }
    fn poll_flush(
        self: std::pin::Pin<&mut Self>,
        _: &mut std::task::Context<'_>,
    ) -> Poll<std::io::Result<()>> {
        Poll::Ready(Ok(()))
    }
    fn poll_shutdown(
        self: std::pin::Pin<&mut Self>,
        _: &mut std::task::Context<'_>,
    ) -> Poll<std::io::Result<()>> {
        Poll::Ready(Ok(()))
    }
}

/// An owner's delivery of one reply.
struct OwnerDelivery {
    gate: NativeCatalogAdmission,
    owner: SelectionScopeRef,
    namespace: Incarnation,
    context: ReadAttemptContext,
}
fn owner_delivery(context: ReadAttemptContext) -> Result<OwnerDelivery> {
    let service = Incarnation::from_bytes([71; 16]);
    let namespace = Incarnation::from_bytes([72; 16]);
    let gate = NativeCatalogAdmission::new(service, namespace, CatalogRevision::INITIAL, 1)?;
    let owner = SelectionScopeRef {
        owner: SelectionOwnerKind::Admin,
        grant_nonce: Incarnation::from_bytes([73; 16]),
        service_instance: service,
        scope_identity: Sha256Digest::from_bytes([74; 32]),
        catalog_revision: CatalogRevision::INITIAL,
    };
    gate.register_selection(&owner)?;
    let delivery = Arc::new(SourceDelivery {
        issue: gate.begin_issue(namespace, CatalogRevision::INITIAL)?,
        gate: gate.clone(),
        selection: Some(owner),
        identity: owner.scope_identity,
    });
    context.retain_source_delivery_guard(delivery)?;
    Ok(OwnerDelivery {
        gate,
        owner,
        namespace,
        context,
    })
}

fn tree_page() -> ControlResponse {
    ControlResponse::Failure {
        code: "synthetic-private-tree-page-with-enough-bytes-for-several-writes".into(),
    }
}

/// Access is checked at every write. A lost selection, or another catalog
/// change, before the first accepted byte leaves only the fixed refusal. At a
/// later boundary it ends the reply there: the buffer holds exactly the bytes
/// accepted before it, and nothing of the write that was waiting.
#[tokio::test]
async fn lost_access_ends_the_reply_at_the_write_that_was_waiting() -> Result<()> {
    let page = tree_page();
    let mut frame = Vec::new();
    crate::local_ipc::write_message_limited(&mut frame, &page, Duration::from_secs(5), 4096)
        .await?;
    let refused = refusal_frame(&ControlResponse::Failure {
        code: "scoped_read_unavailable".into(),
    })
    .await?;
    let interrupted = refusal_frame(&ControlResponse::Retry(
        airk_core::service::ManagementRetry {
            code: "read_interrupted".into(),
            retry_after_ms: 100.try_into()?,
        },
    ))
    .await?;
    let deadline = || Instant::now() + Duration::from_secs(90);
    // The writes of an undisturbed reply: their sizes set the boundaries.
    let delivery = owner_delivery(ReadAttemptContext::new(deadline(), Default::default()))?;
    let mut writer = RecordingWriter::new(None);
    crate::service_runtime::policy_writer::write_response(
        &mut writer,
        &delivery.context,
        crate::service_runtime::policy_writer::Form::Other,
        &page,
        4096,
    )
    .await?;
    assert_eq!(*writer.accepted.lock().unwrap(), frame);
    let sizes = writer.writes.lock().unwrap().clone();
    assert!(sizes.len() >= 3, "the page needs several writes: {sizes:?}");
    drop(delivery);
    let last = sizes.len() - 1;
    for boundary in [0, last] {
        for event in ["revoke", "catalog"] {
            let OwnerDelivery {
                gate,
                owner,
                namespace,
                context,
            } = owner_delivery(ReadAttemptContext::new(deadline(), Default::default()))?;
            let (parked, waker) = tokio::sync::oneshot::channel();
            let mut writer = RecordingWriter::new(Some((boundary, parked)));
            let accepted = writer.accepted.clone();
            let page = tree_page();
            let writing = tokio::spawn(async move {
                crate::service_runtime::policy_writer::write_response(
                    &mut writer,
                    &context,
                    crate::service_runtime::policy_writer::Form::Other,
                    &page,
                    4096,
                )
                .await
            });
            let waker = waker.await?;
            match event {
                "revoke" => assert!(gate.revoke_selection(&[owner.grant_nonce])?.is_empty()),
                _ => {
                    let request = airk_core::catalog_management::CatalogRequest {
                        caller: Incarnation::from_bytes([75; 16]),
                        key: airk_core::service::RequestKey {
                            namespace,
                            epoch: 1,
                            nonce: Incarnation::from_bytes([76; 16]),
                        },
                        expected_catalog_revision: CatalogRevision::INITIAL,
                        operation: airk_core::catalog_management::CatalogOperation::DeleteProject {
                            id: airk_core::index_catalog::QueryProjectId::from_identity(
                                Incarnation::from_bytes([77; 16]),
                            ),
                            expected_definition_revision: CatalogRevision::INITIAL,
                            expected_scope_revision: CatalogRevision::INITIAL,
                            expected_defaults_revision: CatalogRevision::INITIAL,
                        },
                    };
                    gate.close_request_admission(&request)?;
                }
            }
            waker.wake();
            let written = writing.await?;
            let accepted = accepted.lock().unwrap().clone();
            if boundary == 0 {
                written?;
                let expected = if event == "revoke" {
                    &refused
                } else {
                    &interrupted
                };
                assert_eq!(&accepted, expected, "{event} before the first byte");
            } else {
                assert!(written.is_err(), "{event} at write {boundary}");
                let before: usize = sizes[..boundary].iter().sum();
                assert_eq!(accepted, frame[..before], "{event} at write {boundary}");
            }
        }
    }
    Ok(())
}

/// The bytes of one reply as the transport writes them.
async fn refusal_frame(response: &ControlResponse) -> Result<Vec<u8>> {
    let mut frame = Vec::new();
    crate::local_ipc::write_message_limited(
        &mut frame,
        response,
        Duration::from_secs(5),
        64 * 1024,
    )
    .await?;
    Ok(frame)
}

/// A read with no window whose custody is gone before its reply starts is
/// answered with the fixed refusal alone, in the reply form of its method: an
/// Open or Project tool result, the first chunk of a stored Admin reply, a
/// refusal that was decided from evidence, and an evidence page.
#[tokio::test]
async fn a_reply_that_may_no_longer_start_is_the_fixed_refusal_of_its_form() -> Result<()> {
    use airk_core::evidence_read::EvidenceRefused;
    let private = "private-evidence-row";
    let untyped = ControlResponse::Failure {
        code: "scoped_read_unavailable".into(),
    };
    let typed = |code: EvidenceRefused| ControlResponse::EvidenceReadFailed {
        error: Box::new(code.error()),
    };
    let mut located = EvidenceRefused::LocationNotFound.error();
    located.message = private.into();
    let replies = || {
        [
            (
                ControlResponse::ToolResult {
                    result: serde_json::json!({"structuredContent": {"path": private}}),
                },
                refusal_frame(&untyped),
            ),
            (
                ControlResponse::AdminNativeChunk {
                    chunk: airk_core::native_admin::NativeAdminChunk {
                        http_status: 200,
                        total_bytes: private.len() as u64 * 2,
                        offset: 0,
                        data: private.into(),
                        done: false,
                    },
                },
                refusal_frame(&untyped),
            ),
        ]
    };
    for (reply, refused) in replies() {
        let delivery = owner_delivery(ReadAttemptContext::new(
            Instant::now() + Duration::from_secs(90),
            Default::default(),
        ))?;
        assert!(
            delivery
                .gate
                .revoke_selection(&[delivery.owner.grant_nonce])?
                .is_empty()
        );
        let mut writer = RecordingWriter::new(None);
        crate::service_runtime::policy_writer::write_response(
            &mut writer,
            &delivery.context,
            crate::service_runtime::policy_writer::Form::Other,
            &reply,
            64 * 1024,
        )
        .await?;
        let refused = refused.await?;
        assert_eq!(*writer.accepted.lock().unwrap(), refused);
    }
    // The evidence method keeps its own form, for a lost read and for one
    // whose own deadline passed.
    for (revoked, code) in [
        (true, EvidenceRefused::ScopedReadUnavailable),
        (false, EvidenceRefused::ReadAttemptExpired),
    ] {
        let delivery = owner_delivery(ReadAttemptContext::new(
            Instant::now() + Duration::from_secs(90),
            Default::default(),
        ))?;
        let context = if revoked {
            let nonces = [delivery.owner.grant_nonce];
            assert!(delivery.gate.revoke_selection(&nonces)?.is_empty());
            delivery.context.clone()
        } else {
            delivery.context.narrowed(Instant::now())
        };
        let mut writer = RecordingWriter::new(None);
        crate::service_runtime::policy_writer::write_response(
            &mut writer,
            &context,
            crate::service_runtime::policy_writer::Form::Evidence,
            &ControlResponse::EvidenceReadFailed {
                error: Box::new(located.clone()),
            },
            64 * 1024,
        )
        .await?;
        let refused = refusal_frame(&typed(code)).await?;
        assert_eq!(*writer.accepted.lock().unwrap(), refused);
    }
    Ok(())
}

/// The read's configured deadline ends the reply through the real writer: a
/// reply that the caller stops taking after its first write ends at the
/// deadline with only that write accepted, before the transport's own
/// five-second write limit. Nothing of a reply whose deadline has passed is
/// written.
#[tokio::test]
async fn the_configured_deadline_ends_the_reply_through_the_real_writer() -> Result<()> {
    let page = tree_page();
    let mut frame = Vec::new();
    crate::local_ipc::write_message_limited(&mut frame, &page, Duration::from_secs(5), 4096)
        .await?;
    // As `location_tree::read_context` narrows the caller's deadline.
    let context =
        ReadAttemptContext::new(Instant::now() + Duration::from_secs(90), Default::default())
            .narrowed(Instant::now() + Duration::from_secs(2));
    let delivery = owner_delivery(context)?;
    let (parked, waker) = tokio::sync::oneshot::channel();
    let mut writer = RecordingWriter::new(Some((1, parked)));
    let accepted = writer.accepted.clone();
    let error = crate::service_runtime::policy_writer::write_response(
        &mut writer,
        &delivery.context,
        crate::service_runtime::policy_writer::Form::Other,
        &page,
        4096,
    )
    .await
    .err()
    .context("a stalled reply outlived the read deadline")?;
    assert!(
        // The woken writer checks the deadline itself, before the timeout does.
        format!("{error:#}").contains("original native delivery deadline or cancellation"),
        "{error:#}"
    );
    // The writer parked at its second write and was never woken.
    drop(waker.await?);
    assert_eq!(*accepted.lock().unwrap(), frame[..8]);
    let late = delivery.context.narrowed(Instant::now());
    let mut writer = RecordingWriter::new(None);
    let written = crate::service_runtime::policy_writer::write_response(
        &mut writer,
        &late,
        crate::service_runtime::policy_writer::Form::Other,
        &page,
        4096,
    )
    .await;
    assert!(written.is_err() && writer.accepted.lock().unwrap().is_empty());
    Ok(())
}

/// When a reply never starts before its operation ends, each evidence method
/// sends its typed expiry. The closed IndexStatus channel sends no late bytes.
#[tokio::test]
async fn an_unstarted_evidence_reply_sends_its_typed_expiry() -> Result<()> {
    use crate::service_runtime::policy_writer::{Form, write_response};
    let reply = ControlResponse::ToolResult {
        result: serde_json::json!({"isError": true, "structuredContent": {
            "error": {"code": "invalid_arguments"}}}),
    };
    let agent_expired = refusal_frame(&ControlResponse::ToolResult {
        result: crate::service_runtime::evidence_read::tool_failure(
            &airk_core::evidence_read::EvidenceRefused::ReadAttemptExpired.error(),
        ),
    })
    .await?;
    let evidence_expired = refusal_frame(&ControlResponse::EvidenceReadFailed {
        error: Box::new(airk_core::evidence_read::EvidenceRefused::ReadAttemptExpired.error()),
    })
    .await?;
    let parent =
        ReadAttemptContext::new(Instant::now() + Duration::from_secs(90), Default::default());
    let attempt = airk_host::read_attempt::encode(&parent, Incarnation::from_bytes([71; 16]))?;
    let cases = [
        (
            serde_json::json!({"agent_tool": {"name": "search", "arguments": {"query": "probe"},
            "usage_client": "unknown", "read_attempt": attempt}}),
            Form::AgentTool,
            Some(agent_expired),
        ),
        (
            serde_json::json!({"evidence_read": {"request": {"base": {"kind": "named", "name": "example"},
            "operation": {"op": "search", "input": {"query": "probe"}},
            "usage_client": "unknown", "read_attempt": attempt}}}),
            Form::Evidence,
            Some(evidence_expired),
        ),
        (
            serde_json::json!({"index_status": {"project": "ab".repeat(32),
            "read_attempt": attempt}}),
            Form::Other,
            None,
        ),
    ];
    for (request, form, expected) in cases {
        let method = serde_json::from_value(request.clone())?;
        assert!(Form::of_method(&method) == form, "{request}");
        // The operation ends first, long before the transport's own attempt.
        let context =
            ReadAttemptContext::new(Instant::now() + Duration::from_secs(90), Default::default())
                .narrowed(Instant::now() + Duration::from_millis(300));
        let (parked, waker) = tokio::sync::oneshot::channel();
        let mut writer = RecordingWriter::new(Some((0, parked)));
        let accepted = writer.accepted.clone();
        let written = write_response(
            &mut writer,
            &context,
            Form::of_method(&method),
            &reply,
            64 * 1024,
        )
        .await;
        drop(waker.await?);
        assert_eq!(
            written.is_ok(),
            expected.is_some(),
            "{request}: {written:?}"
        );
        let accepted = accepted.lock().unwrap().clone();
        assert_eq!(accepted, expected.unwrap_or_default());
    }
    Ok(())
}

/// An evidence reply under a window grant that backs its reader: it is
/// transmitted while the grant is live, whatever becomes of the reader alone.
#[tokio::test]
async fn an_evidence_reply_needs_the_grant_that_backs_its_reader() -> Result<()> {
    let reply: airk_core::evidence_read::EvidenceReadReply = serde_json::from_value(
        serde_json::json!({
            "status": {
                "scope": "group:Payouts",
                "members": [],
                "selection": {"include": []},
                "coverage": "partial",
                "coverage_gaps": [{"reason": "member_unavailable",
                    "index_id": "idx_29292929292929292929292929292929"}],
                "index_freshness": "unknown"
            },
            "result": {"op": "search", "output": {"results": [], "total": {"kind": "at_least", "count": 0},
                "verification": []}},
            "context": {"scope": "0d".repeat(32), "publications": []}
        }),
    )?;
    let page = ControlResponse::EvidenceRead {
        reply: Box::new(reply),
    };
    let fixed = serde_json::json!({
        "status": "evidence_read_failed",
        "error": {
            "code": "scoped_read_unavailable",
            "message": "read is outside the installed authority or cannot be safely scoped",
            "retryable": false
        }
    });
    for change in ["none", "grant", "reader"] {
        let service = Incarnation::from_bytes([81; 16]);
        let namespace = Incarnation::from_bytes([82; 16]);
        let gate = NativeCatalogAdmission::new(service, namespace, CatalogRevision::INITIAL, 1)?;
        let window = SelectionScopeRef {
            owner: SelectionOwnerKind::Window,
            grant_nonce: Incarnation::from_bytes([83; 16]),
            service_instance: service,
            scope_identity: Sha256Digest::from_bytes([84; 32]),
            catalog_revision: CatalogRevision::INITIAL,
        };
        gate.register_selection(&window)?;
        let reader = SelectionScopeRef {
            owner: SelectionOwnerKind::Agent,
            grant_nonce: Incarnation::from_bytes([85; 16]),
            ..window
        };
        gate.register_owner_read(&reader, &window)?;
        let context =
            ReadAttemptContext::new(Instant::now() + Duration::from_secs(90), Default::default());
        context.retain_source_delivery_guard(Arc::new(SourceDelivery {
            gate: gate.clone(),
            issue: gate.begin_issue(namespace, CatalogRevision::INITIAL)?,
            selection: Some(window),
            identity: window.scope_identity,
        }))?;
        match change {
            "grant" => {
                gate.revoke_selection(&[window.grant_nonce])?;
            }
            // The reader alone ending does not take the grant's reply.
            "reader" => {
                gate.revoke_selection(&[reader.grant_nonce])?;
            }
            _ => {}
        }
        let (mut writer, mut stream) = tokio::io::duplex(1 << 20);
        crate::service_runtime::policy_writer::write_response(
            &mut writer,
            &context,
            crate::service_runtime::policy_writer::Form::Evidence,
            &page,
            1 << 20,
        )
        .await?;
        drop(writer);
        let actual: serde_json::Value =
            airk_ipc::endpoint::read_message(&mut stream, Duration::from_secs(5))
                .await?
                .context("missing answer frame")?;
        if change == "grant" {
            assert_eq!(actual, fixed, "{change}");
        } else {
            assert_eq!(actual, serde_json::to_value(&page)?, "{change}");
        }
    }
    Ok(())
}

#[test]
fn a_revoked_owner_grant_still_refuses_when_the_evidence_lease_budget_is_full() -> Result<()> {
    let service = Incarnation::from_bytes([11; 16]);
    let namespace = Incarnation::from_bytes([12; 16]);
    let gate = NativeCatalogAdmission::new(service, namespace, CatalogRevision::INITIAL, 1)?;
    let live = SelectionScopeRef {
        owner: SelectionOwnerKind::Window,
        grant_nonce: Incarnation::from_bytes([13; 16]),
        service_instance: service,
        scope_identity: Sha256Digest::from_bytes([14; 32]),
        catalog_revision: CatalogRevision::INITIAL,
    };
    let revoked = SelectionScopeRef {
        grant_nonce: Incarnation::from_bytes([15; 16]),
        ..live
    };
    gate.register_selection(&live)?;
    gate.register_selection(&revoked)?;
    gate.revoke_selection(&[revoked.grant_nonce])?;
    for index in 33..65 {
        let reader = SelectionScopeRef {
            owner: SelectionOwnerKind::Agent,
            grant_nonce: Incarnation::from_bytes([index; 16]),
            ..live
        };
        gate.register_owner_read(&reader, &live)?;
    }
    let extra = SelectionScopeRef {
        owner: SelectionOwnerKind::Agent,
        grant_nonce: Incarnation::from_bytes([65; 16]),
        ..live
    };
    let full = gate.register_owner_read(&extra, &live).unwrap_err();
    assert!(full.is::<airk_catalog_control::catalog_admission::SelectionLeaseFull>());
    let refused = gate.register_owner_read(&extra, &revoked).unwrap_err();
    assert!(refused.is::<airk_core::scoped_reads::ScopeReadRefused>());
    let error = crate::service_runtime::evidence_read::owner_lease_refusal(&refused);
    assert_eq!(
        serde_json::to_value(error)?,
        serde_json::json!({
            "code": "scoped_read_unavailable",
            "message": "read is outside the installed authority or cannot be safely scoped",
            "retryable": false
        })
    );
    Ok(())
}
