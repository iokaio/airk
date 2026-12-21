// SPDX-License-Identifier: Apache-2.0
//! Original selection custody across a framed reply of the protected entry.
use super::*;
use crate::admin_plane::{AdminPlane, SelectionAuthority};
use airk_core::{
    index_catalog::IndexId,
    scoped_reads::SelectionScopeRef,
    service::{ControlResponse, ProjectRegistration},
    service_logs::{LogKind, LogRecord, ScopedLogPage},
};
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
async fn a_scoped_log_page_is_refused_at_the_write_after_selection_revocation() -> anyhow::Result<()>
{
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
        .with_scoped_log_reader(Arc::new(move |request, _, selection, context| {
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
        })),
    );
    f.gateway.set_admin(admin.clone());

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
        .native_delivery(&session, Incarnation::from_bytes([2; 16]))?
        .context;
    let editor_selection = admitted.lock().unwrap()[0];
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
