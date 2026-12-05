// SPDX-License-Identifier: Apache-2.0
use super::*;
use airk_core::{
    identity::{Incarnation, Sha256Digest},
    index_catalog::*,
};
use rmcp::ServiceExt;
use serde_json::{Value, json};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

struct Selected {
    selected_scope: ScopedScope,
    calls: AtomicUsize,
    failed: AtomicBool,
}
impl RemoteTools for Selected {
    fn scoped_scope(&self) -> Option<ScopedScope> {
        Some(self.selected_scope.clone())
    }
    fn call(&self, _: String, _: serde_json::Map<String, Value>) -> RemoteFuture<'_> {
        Box::pin(async move {
            self.calls.fetch_add(1, Ordering::SeqCst);
            if self.failed.load(Ordering::SeqCst) {
                anyhow::bail!("private/transport/path");
            }
            Ok(scoped_scope_setup_failure(
                &self.scoped_scope().unwrap(),
                "grant_revoked",
                false,
                Some(json!({"failure":{"code":"grant_revoked","retry":{"complete":true}}})),
            ))
        })
    }
}
#[tokio::test]
async fn actual_remote_bridge_selection_help_preserves_full_native_refusal_and_transport_uncertainty()
-> anyhow::Result<()> {
    let selected = Arc::new(Selected {
        selected_scope: ScopedScope::Selection {
            window_scope_selection: airk_core::service::WindowScopeSelection {
                namespace: Incarnation::from_bytes([2; 16]),
                expected_catalog_revision: CatalogRevision::INITIAL,
                index_ids: vec![IndexId::from_identity(Incarnation::from_bytes([4; 16]))],
                project_ids: vec![QueryProjectId::from_identity(Incarnation::from_bytes(
                    [5; 16],
                ))],
            },
            scope_identity: Sha256Digest::from_bytes([0x5c; 32]),
        },
        calls: AtomicUsize::new(0),
        failed: AtomicBool::new(false),
    });
    let bridge = ReadSessionFactory::default().session(
        selected.clone(),
        ReadSessionPreferences {
            response_mode: crate::response::ResponseMode::Full,
            client: airk_core::usage::ClientFamily::Unknown,
        },
    );
    let (client_transport, server_transport) = tokio::io::duplex(64 * 1024);
    let (mut client, mut server) = tokio::try_join!(
        async { Ok::<_, anyhow::Error>(().serve(client_transport).await?) },
        async { Ok::<_, anyhow::Error>(bridge.serve(server_transport).await?) }
    )?;
    let reply = client
        .call_tool(CallToolRequestParams::new("airk_help"))
        .await?;
    // Question 29 (28 November 2026): MCP offers help as airk_help; the bridge does not refuse it.
    let text = serde_json::to_string(&reply.structured_content).unwrap_or_default()
        + &reply
            .content
            .iter()
            .filter_map(|c| c.as_text().map(|t| t.text.clone()))
            .collect::<String>();
    assert!(!text.contains("UNKNOWN_TOOL"), "{text}");
    selected.failed.store(true, Ordering::SeqCst);
    let reply = call_observed(selected.as_ref(), "airk_status".into(), Default::default()).await?;
    assert_eq!(reply["isError"], true);
    let body = &reply["structuredContent"];
    assert_eq!(body["error"]["query_submitted"], Value::Null);
    assert_eq!(body["error"]["query_replay_safe"], false);
    assert_eq!(body["error"]["code"], "scoped_observation_unavailable");
    assert_eq!(
        body["requested_scope"]["selection"]["scope_identity"],
        "5c".repeat(32)
    );
    assert!(!body.to_string().contains("private/transport"));
    client.close().await?;
    server.close().await?;
    Ok(())
}

struct BoundaryFailure {
    mode: AtomicUsize,
    calls: AtomicUsize,
}
impl RemoteTools for BoundaryFailure {
    fn call(&self, _: String, _: serde_json::Map<String, Value>) -> RemoteFuture<'_> {
        Box::pin(async move {
            self.calls.fetch_add(1, Ordering::SeqCst);
            match self.mode.load(Ordering::SeqCst) {
                0 => Err(anyhow::anyhow!("native publication admission")
                    .context(airk_kernel::CurrentGateContention::Applying)),
                1 => anyhow::bail!("private/transport/path must not leak"),
                _ => Ok(json!("invalid MCP result")),
            }
        })
    }
}

#[tokio::test]
async fn actual_remote_and_cli_boundaries_preserve_typed_retry_and_unknown_dispatch_without_replay()
-> anyhow::Result<()> {
    let backend = Arc::new(BoundaryFailure {
        mode: AtomicUsize::new(0),
        calls: AtomicUsize::new(0),
    });
    let bridge = ReadSessionFactory::default().session(
        backend.clone(),
        ReadSessionPreferences {
            response_mode: crate::response::ResponseMode::Full,
            client: airk_core::usage::ClientFamily::Unknown,
        },
    );
    let (client_transport, server_transport) = tokio::io::duplex(64 * 1024);
    let (mut client, mut server) = tokio::try_join!(
        async { Ok::<_, anyhow::Error>(().serve(client_transport).await?) },
        async { Ok::<_, anyhow::Error>(bridge.serve(server_transport).await?) }
    )?;
    for retired in [
        "airk_find_code",
        "airk_read_document",
        "airk_read_work",
        "airk_related_code",
        "airk_trail_query",
        "help",
    ] {
        let refusal = client
            .call_tool(CallToolRequestParams::new(retired))
            .await?;
        assert_eq!(refusal.is_error, Some(true), "{retired}");
        assert_eq!(
            refusal.structured_content.unwrap()["error"]["code"],
            "UNKNOWN_TOOL",
            "{retired}"
        );
    }
    assert_eq!(backend.calls.load(Ordering::SeqCst), 0);
    for mode in 0..3 {
        backend.mode.store(mode, Ordering::SeqCst);
        let before = backend.calls.load(Ordering::SeqCst);
        let mcp = client
            .call_tool(CallToolRequestParams::new("find_code"))
            .await?;
        let cli = call_observed(
            backend.as_ref(),
            "airk_find_code".into(),
            Default::default(),
        )
        .await?;
        // The SDK's default client negotiates 2025-11-25. Only its complete
        // protocol discriminator differs from a direct constructor result.
        let mut expected = rmcp::model::ServerResult::CallToolResult(serde_json::from_value(cli)?);
        expected.strip_result_type_for_legacy_peer();
        assert_eq!(serde_json::to_value(&mcp)?, serde_json::to_value(expected)?);
        assert_eq!(
            backend.calls.load(Ordering::SeqCst),
            before + 2,
            "each explicit caller dispatches once"
        );
        assert_eq!(mcp.is_error, Some(true));
        let body: Value = serde_json::from_str(&mcp.content[0].as_text().unwrap().text)?;
        if mode == 0 {
            assert_eq!(body["code"], "publication_busy");
            assert_eq!(body["action"], "repeat_same_request");
            assert_eq!(body["retryable"], true);
        } else {
            assert_eq!(
                body["error"]["code"],
                if mode == 1 {
                    "direct_observation_unavailable"
                } else {
                    "direct_response_invalid"
                }
            );
            assert_eq!(body["error"]["query_submitted"], Value::Null);
            assert_eq!(body["error"]["retryable"], false);
            assert_eq!(body["error"]["query_replay_safe"], false);
            assert_eq!(body["error"]["fresh_brokerage_required"], true);
            assert!(!body.to_string().contains("private/transport/path"));
        }
    }
    client.close().await?;
    server.close().await?;
    Ok(())
}
