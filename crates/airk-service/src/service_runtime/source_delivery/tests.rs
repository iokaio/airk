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
        publication: OnceLock::new(),
    }))?;
    context.retain_source_delivery_guard(Arc::new(SourceDelivery {
        gate: gate.clone(),
        issue,
        selection: Some(selection),
        identity: Sha256Digest::from_bytes([6; 32]),
        publication: OnceLock::new(),
    }))?;
    let (mut reader, mut raw) = tokio::io::duplex(1);
    let writing = tokio::spawn(async move {
        let mut writer = crate::service_runtime::policy_writer::PolicyWriter {
            inner: &mut raw,
            window: None,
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
            publication: OnceLock::new(),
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
                window: None,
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

#[tokio::test]
async fn held_window_discloses_source_policy_refusal_before_the_first_byte() -> Result<()> {
    use crate::service_runtime::window_plane::tests::{admit, granted_window};
    use std::sync::atomic::{AtomicU64, Ordering};
    let clock = Arc::new(AtomicU64::new(0));
    let (plane, window) = granted_window(&clock);
    let context =
        ReadAttemptContext::new(Instant::now() + Duration::from_secs(90), Default::default());
    let read = admit(&plane, &window, 90_000, context.cancellation()).await;
    let selection = read.grant.selection_ref;
    let namespace = read.grant.selection.namespace;
    let gate = NativeCatalogAdmission::new(
        selection.service_instance,
        namespace,
        selection.catalog_revision,
        1,
    )?;
    gate.register_selection(&selection)?;
    let issue = gate.begin_issue(namespace, selection.catalog_revision)?;
    context.retain_source_delivery_guard(Arc::new(SourceDelivery {
        gate: gate.clone(),
        issue,
        selection: Some(selection),
        identity: selection.scope_identity,
        publication: OnceLock::new(),
    }))?;
    clock.store(40_000, Ordering::SeqCst);
    read.confirm_delivery().unwrap();
    let request = airk_core::catalog_management::CatalogRequest {
        caller: Incarnation::from_bytes([38; 16]),
        key: airk_core::service::RequestKey {
            namespace,
            epoch: 1,
            nonce: Incarnation::from_bytes([39; 16]),
        },
        expected_catalog_revision: selection.catalog_revision,
        operation: airk_core::catalog_management::CatalogOperation::DeleteProject {
            id: read.grant.selection.project_ids[0],
            expected_definition_revision: CatalogRevision::INITIAL,
            expected_scope_revision: CatalogRevision::INITIAL,
            expected_defaults_revision: CatalogRevision::INITIAL,
        },
    };
    gate.close_request_admission(&request)?;
    let (mut writer, mut reader) = tokio::io::duplex(1024);
    let evidence = ControlResponse::ToolResult {
        result: serde_json::json!({"secret_source":"original"}),
    };
    crate::service_runtime::policy_writer::write_response(
        &mut writer,
        &context,
        Some(&read),
        &evidence,
        1024,
    )
    .await?;
    drop(writer);
    let actual: ControlResponse =
        airk_ipc::endpoint::read_message(&mut reader, Duration::from_secs(5))
            .await?
            .context("missing refusal frame")?;
    assert!(matches!(actual, ControlResponse::Failure {code} if code == "scoped_read_unavailable"));
    Ok(())
}

/// A page or a refusal of the folder tree describes a folder. When the read
/// loses its selection after the folder was resolved, only the fixed refusal
/// reaches the caller.
#[tokio::test]
async fn a_folder_tree_answer_becomes_the_fixed_refusal_when_access_is_lost() -> Result<()> {
    let page = serde_json::json!({"status": "location_tree", "reply": {
        "status": {
            "scope": "folder:Private", "members": [],
            "selection": {"include": []}, "coverage": "complete"},
        "rows": [], "total": {"kind": "exact", "count": 0}}});
    let refusal = serde_json::json!({"status": "failure", "code": "location_not_found"});
    let fixed = serde_json::json!({"status": "failure", "code": "scoped_read_unavailable"});
    for (answer, lost, expected) in [
        (&page, false, &page),
        (&refusal, false, &refusal),
        (&page, true, &fixed),
        (&refusal, true, &fixed),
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
            publication: OnceLock::new(),
        }))?;
        if lost {
            assert!(gate.revoke_selection(&[selection.grant_nonce])?.is_empty());
        }
        let response: ControlResponse = serde_json::from_value(answer.clone())?;
        let (mut writer, mut reader) = tokio::io::duplex(4096);
        crate::service_runtime::policy_writer::write_response(
            &mut writer,
            &context,
            None,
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
    }
    Ok(())
}

/// A real tree page, as the worker builds it, reaches the caller only from
/// the publication it was read from and while the owner's custody is live. A
/// publication that moved before its custody refuses the pin, so the page is
/// never transmitted; a lost selection before the write leaves the fixed
/// refusal.
#[tokio::test]
async fn a_folder_tree_page_is_refused_when_its_publication_or_access_changes_before_the_write()
-> Result<()> {
    use airk_core::{
        index_catalog::{IndexId, SourceRootId},
        location_selection::Location,
        location_tree::{LocationTreeMember, TreeBuilder, TreeRoot},
        read_scope::EffectiveArm,
    };
    use std::collections::BTreeMap;
    let index = IndexId::from_identity(Incarnation::from_bytes([51; 16]));
    let root = SourceRootId::from_identity(Incarnation::from_bytes([52; 16]));
    let member = LocationTreeMember {
        index_id: index,
        roots: vec![TreeRoot {
            source_root_id: root,
            aliases: vec![],
        }],
        include: vec![EffectiveArm {
            at: Location {
                index_id: index,
                source_root_id: root,
                path: String::new(),
            },
            repository: None,
        }],
        exclude: vec![],
        parent: None,
        depth: 2,
        repositories_only: false,
        limit: 100,
        max_bytes: 262_144,
        scope: Sha256Digest::from_bytes([53; 32]),
        request: Sha256Digest::from_bytes([54; 32]),
        continuation: None,
    };
    let read: RevisionToken = "airk-r1:44444444444444444444444444444444:7:5555555555555555555555555555555555555555555555555555555555555555".parse()?;
    let newer = RevisionToken {
        generation: 8,
        ..read
    };
    let unexamined = BTreeMap::new();
    let mut tree = TreeBuilder::new(&member, &unexamined)?;
    for path in ["README.md", "docs/guide.md"] {
        tree.push(path)?;
    }
    let reply = member.reply("Private", tree.finish(read, true)?)?;
    let page = ControlResponse::LocationTree {
        reply: Box::new(reply),
    };
    let fixed = serde_json::json!({"status": "failure", "code": "scoped_read_unavailable"});
    for change in ["none", "publication", "access"] {
        let service = Incarnation::from_bytes([55; 16]);
        let namespace = Incarnation::from_bytes([56; 16]);
        let gate = NativeCatalogAdmission::new(service, namespace, CatalogRevision::INITIAL, 1)?;
        let owner = SelectionScopeRef {
            owner: SelectionOwnerKind::Admin,
            grant_nonce: Incarnation::from_bytes([57; 16]),
            service_instance: service,
            scope_identity: Sha256Digest::from_bytes([58; 32]),
            catalog_revision: CatalogRevision::INITIAL,
        };
        gate.register_selection(&owner)?;
        let issue = gate.begin_issue(namespace, CatalogRevision::INITIAL)?;
        let context =
            ReadAttemptContext::new(Instant::now() + Duration::from_secs(90), Default::default());
        let delivery = Arc::new(SourceDelivery {
            gate: gate.clone(),
            issue,
            selection: Some(owner),
            identity: owner.scope_identity,
            publication: OnceLock::new(),
        });
        context.retain_source_delivery_guard(delivery.clone())?;
        let published = TestIndex::at(read);
        if change == "publication" {
            assert!(published.publish(newer));
        }
        let pinned = delivery.pin(PublicationPin {
            revision: read,
            custody: published.hold(),
            deadline: Instant::now() + Duration::from_secs(90),
        });
        if change == "publication" {
            assert!(
                pinned.is_err(),
                "a page of an earlier publication was pinned"
            );
            continue;
        }
        pinned?;
        if change == "access" {
            assert!(gate.revoke_selection(&[owner.grant_nonce])?.is_empty());
        }
        let (mut writer, mut reader) = tokio::io::duplex(1 << 20);
        crate::service_runtime::policy_writer::write_response(
            &mut writer,
            &context,
            None,
            &page,
            1 << 20,
        )
        .await?;
        drop(writer);
        let actual: serde_json::Value =
            airk_ipc::endpoint::read_message(&mut reader, Duration::from_secs(5))
                .await?
                .context("missing answer frame")?;
        if change == "none" {
            assert_eq!(actual, serde_json::to_value(&page)?);
        } else {
            assert_eq!(actual, fixed, "{change}");
        }
    }
    Ok(())
}

/// A folder's index as its writer and its custody see it: a writer publishes
/// only while no custody is held, as the store's collection writer lock
/// ensures (`collection::tests::a_held_publication_excludes_writers_and_replacement_but_not_readers`).
#[derive(Clone)]
struct TestIndex(Arc<std::sync::Mutex<(Option<RevisionToken>, usize)>>);
impl TestIndex {
    fn at(token: RevisionToken) -> Self {
        Self(Arc::new(std::sync::Mutex::new((Some(token), 0))))
    }
    fn hold(&self) -> Box<dyn PublicationCustody> {
        self.0.lock().unwrap().1 += 1;
        Box::new(TestCustody(self.clone()))
    }
    /// Whether the writer published `token`.
    fn publish(&self, token: RevisionToken) -> bool {
        let mut index = self.0.lock().unwrap();
        if index.1 > 0 {
            return false;
        }
        index.0 = Some(token);
        true
    }
}
struct TestCustody(TestIndex);
impl PublicationCustody for TestCustody {
    fn publication(&self) -> Option<RevisionToken> {
        self.0.0.lock().unwrap().0
    }
}
impl Drop for TestCustody {
    fn drop(&mut self) {
        self.0.0.lock().unwrap().1 -= 1;
    }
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

/// An owner's delivery of one tree page pinned to `read` in `index`.
struct OwnerDelivery {
    gate: NativeCatalogAdmission,
    owner: SelectionScopeRef,
    namespace: Incarnation,
    context: ReadAttemptContext,
}
fn owner_delivery(
    index: &TestIndex,
    read: RevisionToken,
    context: ReadAttemptContext,
) -> Result<OwnerDelivery> {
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
    let delivery = SourceDelivery {
        issue: gate.begin_issue(namespace, CatalogRevision::INITIAL)?,
        gate: gate.clone(),
        selection: Some(owner),
        identity: owner.scope_identity,
        publication: OnceLock::new(),
    };
    delivery.pin(PublicationPin {
        revision: read,
        custody: index.hold(),
        deadline: context.deadline(),
    })?;
    context.retain_source_delivery_guard(Arc::new(delivery))?;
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

/// The custody of the page's publication covers every write. A writer that
/// tries to publish at the first or at the final write boundary is refused
/// and the whole page arrives. A lost selection, or another catalog change,
/// at a boundary ends the reply there: the buffer holds exactly the bytes
/// accepted before it, and nothing of the write that was waiting.
#[tokio::test]
async fn custody_covers_every_write_and_a_loss_ends_the_reply_at_its_boundary() -> Result<()> {
    let read: RevisionToken = "airk-r1:44444444444444444444444444444444:7:5555555555555555555555555555555555555555555555555555555555555555".parse()?;
    let newer = RevisionToken {
        generation: 8,
        ..read
    };
    let page = tree_page();
    let mut frame = Vec::new();
    crate::local_ipc::write_message_limited(&mut frame, &page, Duration::from_secs(5), 4096)
        .await?;
    let deadline = || Instant::now() + Duration::from_secs(90);
    // The writes of an undisturbed reply: their sizes set the boundaries.
    let index = TestIndex::at(read);
    let delivery = owner_delivery(
        &index,
        read,
        ReadAttemptContext::new(deadline(), Default::default()),
    )?;
    let mut writer = RecordingWriter::new(None);
    crate::service_runtime::policy_writer::write_response(
        &mut writer,
        &delivery.context,
        None,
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
        for event in ["publish", "revoke", "catalog"] {
            let index = TestIndex::at(read);
            let OwnerDelivery {
                gate,
                owner,
                namespace,
                context,
            } = owner_delivery(
                &index,
                read,
                ReadAttemptContext::new(deadline(), Default::default()),
            )?;
            let (parked, waker) = tokio::sync::oneshot::channel();
            let mut writer = RecordingWriter::new(Some((boundary, parked)));
            let accepted = writer.accepted.clone();
            let page = tree_page();
            let writing = tokio::spawn(async move {
                crate::service_runtime::policy_writer::write_response(
                    &mut writer,
                    &context,
                    None,
                    &page,
                    4096,
                )
                .await
            });
            let waker = waker.await?;
            match event {
                "publish" => assert!(!index.publish(newer), "published under custody"),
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
            if event == "publish" {
                written?;
                assert_eq!(accepted, frame, "{event} at write {boundary}");
                // The writer publishes once the reply and its custody are gone.
                assert!(index.publish(newer));
            } else {
                assert!(written.is_err(), "{event} at write {boundary}");
                let before: usize = sizes[..boundary].iter().sum();
                assert_eq!(accepted, frame[..before], "{event} at write {boundary}");
            }
        }
    }
    Ok(())
}

/// The read's configured deadline ends the reply through the real writer: a
/// reply that the caller stops taking after its first write ends at the
/// deadline with only that write accepted, before the transport's own
/// five-second write limit. A page whose deadline has passed is never pinned.
#[tokio::test]
async fn the_configured_deadline_ends_the_reply_through_the_real_writer() -> Result<()> {
    let read: RevisionToken = "airk-r1:44444444444444444444444444444444:7:5555555555555555555555555555555555555555555555555555555555555555".parse()?;
    let page = tree_page();
    let mut frame = Vec::new();
    crate::local_ipc::write_message_limited(&mut frame, &page, Duration::from_secs(5), 4096)
        .await?;
    // As `location_tree::read_context` narrows the caller's deadline.
    let context =
        ReadAttemptContext::new(Instant::now() + Duration::from_secs(90), Default::default())
            .narrowed(Instant::now() + Duration::from_secs(2));
    let index = TestIndex::at(read);
    let delivery = owner_delivery(&index, read, context)?;
    let (parked, waker) = tokio::sync::oneshot::channel();
    let mut writer = RecordingWriter::new(Some((1, parked)));
    let accepted = writer.accepted.clone();
    let error = crate::service_runtime::policy_writer::write_response(
        &mut writer,
        &delivery.context,
        None,
        &page,
        4096,
    )
    .await
    .err()
    .context("a stalled reply outlived the read deadline")?;
    assert!(
        format!("{error:#}").contains("original native delivery deadline exhausted"),
        "{error:#}"
    );
    // The writer parked at its second write and was never woken.
    drop(waker.await?);
    assert_eq!(*accepted.lock().unwrap(), frame[..8]);
    drop(delivery);
    // A page whose read deadline has passed is never pinned, so nothing of
    // it can be transmitted.
    let passed =
        ReadAttemptContext::new(Instant::now() + Duration::from_secs(90), Default::default())
            .narrowed(Instant::now());
    assert!(owner_delivery(&TestIndex::at(read), read, passed).is_err());
    Ok(())
}
