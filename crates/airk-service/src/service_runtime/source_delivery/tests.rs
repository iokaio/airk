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
