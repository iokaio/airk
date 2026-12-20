// SPDX-License-Identifier: Apache-2.0
//! Original selection custody across HTTP buffering and framed I2 replies.
use super::*;
use crate::admin_plane::{AdminPlane, ConnectionPeer, SelectionAuthority};
use airk_core::{
    agent_scope::CatalogListing,
    group_rules::GroupMember,
    index_catalog::{IndexDefinition, IndexId, SourceImportState},
    scoped_reads::SelectionScopeRef,
    service::{ControlResponse, ProjectRegistration},
    service_logs::{LogKind, LogRecord, ScopedLogPage},
};
use airk_endpoint::admin_contract::PeerProof;
use airk_mcp::read_attempt::{ReadSourceDeliveryGuard, ReadSourceGuardKind};
use serde_json::{Value, json};

struct LogSelectionGuard {
    gate: NativeCatalogAdmission,
    issue: IssueTicket,
    selection: SelectionScopeRef,
}

impl ReadSourceDeliveryGuard for LogSelectionGuard {
    fn kind(&self) -> ReadSourceGuardKind {
        ReadSourceGuardKind::Selection
    }

    fn identity(&self) -> Sha256Digest {
        self.selection.scope_identity
    }

    fn check(&self) -> std::io::Result<()> {
        self.gate
            .check_issue(self.issue)
            .map_err(std::io::Error::other)
    }

    fn poll(
        &self,
        effect: &mut dyn FnMut() -> Poll<std::io::Result<usize>>,
    ) -> Poll<std::io::Result<usize>> {
        self.gate
            .with_live_selection(self.issue, &self.selection, effect)
            .unwrap_or_else(|_| {
                Poll::Ready(Err(std::io::Error::from(
                    std::io::ErrorKind::PermissionDenied,
                )))
            })
    }
}

#[tokio::test]
async fn scoped_log_writers_refuse_an_original_page_after_selection_revocation()
-> anyhow::Result<()> {
    let f = fixture(57431)?;
    let gate = f.gateway.0.native_gate.clone();
    let instance = f.endpoint.service_instance;
    let namespace = f.endpoint.namespace;
    let revision = CatalogRevision::INITIAL;
    let project = QueryProjectId::from_identity(Incarnation::from_bytes([5; 16]));
    let index = IndexId::from_identity(Incarnation::from_bytes([6; 16]));
    let scope_identity = Sha256Digest::from_bytes([8; 32]);
    let backing = ProjectRegistration::new(
        "private-root".into(),
        "private-data".into(),
        "default".into(),
    )?;
    let binding = backing.binding;
    let catalog = CatalogListing {
        namespace,
        revision: Some(revision),
        indexes: vec![IndexDefinition {
            id: index,
            name: "Original index".into(),
            backing,
            definition_revision: revision,
            source_revision: revision,
            policy: None,
            tombstone: false,
            source_import: SourceImportState::Complete,
            description: None,
        }],
        memberships: vec![GroupMember {
            project_id: project,
            index_id: index,
            revision,
            rules: vec![],
        }],
        sources: vec![],
        projects: vec![],
    };
    let original_read = json!({"scoped_logs":{"request":{"project":binding,"limit":1}}});
    let original_issue = gate.capture_current_issue(namespace, revision)?;
    let admitted = Arc::new(Mutex::new(Vec::new()));
    let registered = admitted.clone();
    let register_gate = gate.clone();
    let revoke_gate = gate.clone();
    let reader_gate = gate.clone();
    let admin = Arc::new(
        AdminPlane::new(
            Arc::new(|_| Box::pin(async { anyhow::bail!("unexpected dispatch") })),
            instance,
        )
        .with_scope_check(Arc::new(move |_, _| {
            Box::pin(async move { Ok((scope_identity, revision)) })
        }))
        .with_selection_authority(SelectionAuthority {
            register: Arc::new(move |selection| {
                register_gate.register_selection(selection).unwrap();
                registered.lock().unwrap().push(*selection);
                true
            }),
            revoke: Arc::new(move |nonces| {
                assert!(revoke_gate.revoke_selection(&nonces).unwrap().is_empty())
            }),
        })
        .with_scoped_log_reader(
            Arc::new(move |request, _, selection, context| {
                assert_eq!(request.project, binding);
                let issue = reader_gate
                    .capture_current_issue(namespace, revision)
                    .unwrap();
                context
                    .retain_source_delivery_guard(Arc::new(LogSelectionGuard {
                        gate: reader_gate.clone(),
                        issue,
                        selection,
                    }))
                    .unwrap();
                Box::pin(async move {
                    ControlResponse::ScopedLogs {
                        page: ScopedLogPage {
                            schema: 1,
                            project: request.project,
                            tail_truncated: false,
                            records: vec![LogRecord {
                                schema: 1,
                                instance,
                                observed_unix_ms: 1,
                                kind: LogKind::WorkerFailed,
                                project: Some(request.project),
                                job: None,
                                count: 1,
                                code: Some("private_fixture_log".into()),
                                process: None,
                                message: None,
                                previous_exit: None,
                            }],
                        },
                    }
                })
            }),
            Arc::new(move || {
                let catalog = catalog.clone();
                Box::pin(async move { Ok(catalog) })
            }),
        ),
    );
    f.gateway.set_admin(admin.clone());

    let mut request = request(
        &f,
        &format!("/admin/api/v1/spaces/{project}/call/logs.project_recent"),
    );
    request.headers_mut().insert(
        http::header::ORIGIN,
        format!("http://{}", f.gateway.0.authority).parse()?,
    );
    request.headers_mut().insert("x-airk-request", "1".parse()?);
    request.headers_mut().insert(
        http::header::AUTHORIZATION,
        format!("Bearer {}", crate::admin_plane::TEST_SECRET).parse()?,
    );
    request
        .extensions_mut()
        .insert(ConnectionPeer::proven(PeerProof::SameUser));
    *request.body_mut() = Full::new(Bytes::from(original_read.to_string()));
    let delivery = ConnectionFence::new(gate.clone());
    let response = f
        .gateway
        .handle_on_connection(request, CancellationToken::new(), delivery.clone())
        .await;
    assert_eq!(response.status(), 200);
    let buffered = response.into_body().collect().await?.to_bytes();
    assert!(std::str::from_utf8(&buffered)?.contains("private_fixture_log"));
    let browser_selection = admitted.lock().unwrap()[0];
    gate.with_live_selection(original_issue, &browser_selection, || ())?;
    assert!(matches!(
        delivery.poll(|| Poll::Ready(Ok(0usize))),
        Poll::Ready(Ok(0))
    ));
    assert!(
        gate.revoke_selection(&[browser_selection.grant_nonce])?
            .is_empty()
    );
    gate.check_issue(original_issue)?;
    assert!(
        matches!(delivery.poll::<usize>(|| panic!("revoked HTTP page reached socket write")),
        Poll::Ready(Err(error)) if error.kind() == std::io::ErrorKind::PermissionDenied)
    );

    let deadline = airk_process::monotonic::now_ns()? + 5_000_000_000;
    let ControlResponse::AdminNativeOpened { session, .. } = admin.native_open(deadline) else {
        anyhow::bail!("native Admin open failed");
    };
    let call = |id, operation: &str, body: Value| {
        admin.native_call(
            session.clone(),
            Incarnation::from_bytes([id; 16]),
            operation.into(),
            serde_json::value::to_raw_value(&body).unwrap(),
            deadline,
            Arc::new(|_, _| Box::pin(async { anyhow::bail!("unexpected native dispatch") })),
            Arc::new(|| true),
        )
    };
    let grant = |project, index| {
        json!({"admin_scope_grant":{"selection":{
            "namespace":namespace,"expected_catalog_revision":revision,
            "index_ids":[index],"project_ids":[project]
        }}})
    };
    assert!(
        matches!(call(1, "search.select_scope", grant(project, index)).await,
        ControlResponse::AdminNativeChunk { chunk } if chunk.http_status == 200 && chunk.done)
    );
    let ControlResponse::AdminNativeChunk { chunk } =
        call(2, "logs.project_recent", original_read).await
    else {
        anyhow::bail!("no buffered native log page");
    };
    assert!(chunk.done && chunk.http_status == 200);
    assert!(std::str::from_utf8(&chunk.data)?.contains("private_fixture_log"));
    let custody = admin
        .native_delivery_context(&session, Incarnation::from_bytes([2; 16]))?
        .unwrap();
    let editor_selection = admitted.lock().unwrap()[1];
    gate.with_live_selection(original_issue, &editor_selection, || ())?;
    assert!(matches!(
        custody.poll_delivery(&mut || custody.poll_source_delivery(&mut || Poll::Ready(Ok(0)))),
        Poll::Ready(Ok(0))
    ));
    let new_project = QueryProjectId::from_identity(Incarnation::from_bytes([9; 16]));
    let new_index = IndexId::from_identity(Incarnation::from_bytes([10; 16]));
    assert!(
        matches!(call(3, "search.select_scope", grant(new_project, new_index)).await,
        ControlResponse::AdminNativeChunk { chunk } if chunk.http_status == 200 && chunk.done)
    );
    gate.check_issue(original_issue)?;
    assert!(
        matches!(custody.poll_delivery(&mut || custody.poll_source_delivery(
            &mut || panic!("revoked I2 page reached owner-pipe write"))),
        Poll::Ready(Err(error)) if error.kind() == std::io::ErrorKind::PermissionDenied)
    );
    f.gateway.close().await;
    Ok(())
}
