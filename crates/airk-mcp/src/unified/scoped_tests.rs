// SPDX-License-Identifier: Apache-2.0
//! Real native handlers through the selected Unified adapter; failure seams
//! model transport uncertainty without fabricating authorization observations.
use super::*;
use airk_core::{
    identity::{Incarnation, Sha256Digest},
    index_catalog::*,
    scoped_reads::{SelectionOwnerKind, SourceDescriptor},
};
use airk_kernel::Kernel;
use std::sync::atomic::{AtomicU8, AtomicUsize, Ordering};

struct Native {
    kernel: Kernel,
    mode: AtomicU8,
    calls: AtomicUsize,
    retained: std::sync::Mutex<Option<Value>>,
    contexts: std::sync::Mutex<Vec<crate::read_attempt::ReadAttemptContext>>,
    selected_scope: crate::remote::ScopedScope,
    /// Each incarnation's reported uptime; an absent one is not observed.
    startup: std::sync::Mutex<std::collections::BTreeMap<Incarnation, u64>>,
    /// Every incarnation the warm-up probe asked about, in order.
    probes: std::sync::Mutex<Vec<Incarnation>>,
    /// The connection incarnation a status call is dispatched on, by its
    /// `response_mode` argument; `None` dispatches on no connection.
    dispatch: std::sync::Mutex<std::collections::BTreeMap<String, Incarnation>>,
}
impl RemoteTools for Native {
    fn service_startup(&self, instance: Incarnation) -> crate::remote::StartupFuture<'_> {
        self.probes.lock().unwrap().push(instance);
        let startup = self.startup.lock().unwrap().get(&instance).copied();
        Box::pin(
            async move { startup.map(|uptime_ms| crate::remote::ServiceStartup { uptime_ms }) },
        )
    }
    fn call_with_read_context(
        &self,
        tool: String,
        args: Map<String, Value>,
        _: usize,
        context: crate::read_attempt::ReadAttemptContext,
    ) -> RemoteFuture<'_> {
        self.contexts.lock().unwrap().push(context);
        self.call(tool, args)
    }
    fn scoped_scope(&self) -> Option<crate::remote::ScopedScope> {
        Some(self.selected_scope.clone())
    }
    // Deliberately keep default local_help=true: a selected transport must still
    // reach the native handler rather than the bridge's static help shortcut.
    fn prepare(&self) -> crate::remote::ReadyFuture<'_> {
        Box::pin(async move {
            match self.mode.load(Ordering::SeqCst) {
                1 => anyhow::bail!("private/path/must-not-leak"),
                5 => Err(crate::remote::PreparationExpired.into()),
                _ => Ok(()),
            }
        })
    }
    fn call(&self, tool: String, args: Map<String, Value>) -> RemoteFuture<'_> {
        Box::pin(async move {
            self.calls.fetch_add(1, Ordering::SeqCst);
            let mode = args
                .get("response_mode")
                .and_then(Value::as_str)
                .unwrap_or("terse")
                .to_owned();
            let dispatched = self.dispatch.lock().unwrap().get(&mode).copied();
            if let Some(instance) = dispatched {
                crate::remote::StatusDispatch::record(instance);
            }
            match self.mode.load(Ordering::SeqCst) {
                2 => anyhow::bail!("private/path/must-not-leak"),
                3 => std::future::pending::<()>().await,
                4 => {
                    return Ok(crate::remote::scoped_scope_setup_failure(
                        &self.scoped_scope().unwrap(),
                        "grant_revoked",
                        false,
                        Some(json!({"failure":{"code":"grant_revoked","extra":{"complete":true}}})),
                    ));
                }
                6 => {
                    return Err(self.kernel.observe_scoped_error(
                        anyhow::anyhow!("native publication admission")
                            .context(airk_kernel::CurrentGateContention::Applying),
                    ));
                }
                _ => {}
            }
            if let Some(reply) = self.retained.lock().unwrap().clone() {
                return Ok(reply);
            }
            let mut tools = crate::local::LocalTools::new(self.kernel.clone()).await?;
            let result = tools.call(tool, args).await;
            tools.close().await?;
            Ok(serde_json::to_value(result?)?)
        })
    }
}
#[derive(Default)]
struct Ui(AtomicUsize);
impl ExplorerTools for Ui {
    fn call(
        &self,
        _: Option<String>,
        _: String,
        _: Map<String, Value>,
        _: airk_core::usage::ClientFamily,
    ) -> RemoteFuture<'_> {
        Box::pin(async move {
            self.0.fetch_add(1, Ordering::SeqCst);
            Ok(success(json!({"static_ui_help":true})))
        })
    }
}
fn fixture() -> Result<(tempfile::TempDir, Unified, Arc<Native>, Arc<Ui>)> {
    fixture_for(SelectionOwnerKind::Window)
}
fn fixture_for(
    owner: SelectionOwnerKind,
) -> Result<(tempfile::TempDir, Unified, Arc<Native>, Arc<Ui>)> {
    let dir = tempfile::tempdir()?;
    let root = dir.path().join("source");
    std::fs::create_dir(&root)?;
    std::fs::write(
        root.join("a.rs"),
        "pub struct Fixture;
",
    )?;
    let kernel = Kernel::open(&root, Some(dir.path().join("data")))?;
    kernel.configure_vectors(false)?;
    kernel.index()?;
    let project = QueryProjectId::from_identity(Incarnation::from_bytes([1; 16]));
    let index = IndexId::from_identity(Incarnation::from_bytes([2; 16]));
    let source = SourceRootId::from_identity(Incarnation::from_bytes([3; 16]));
    let backing = airk_core::service::ProjectRegistration::new(
        kernel.root().to_str().unwrap().into(),
        kernel.data_dir().to_str().unwrap().into(),
        kernel.collection().into(),
    )?
    .binding;
    let scope_identity = Sha256Digest::from_bytes([0x5c; 32]);
    let read_kernel =
        kernel.with_selection_reads(airk_kernel::scoped_reads::SelectionReadAuthority {
            schema: 1,
            backing,
            index_id: index,
            project_ids: vec![project],
            selection: airk_core::scoped_reads::SelectionScopeRef {
                owner,
                grant_nonce: Incarnation::from_bytes([0x91; 16]),
                service_instance: Incarnation::from_bytes([0xe1; 16]),
                scope_identity,
                catalog_revision: CatalogRevision::INITIAL,
            },
            atoms: vec![(
                project,
                ScopeAtom {
                    source_root_id: source,
                    kind: PathScope::Subtree,
                    path: String::new(),
                },
            )],
            sources: vec![SourceDescriptor {
                source_root_id: source,
                original_root: kernel.root().to_str().unwrap().into(),
            }],
            membership_revisions: vec![(project, CatalogRevision::INITIAL)],
            source_revision: CatalogRevision::INITIAL,
            policy_epoch: 0,
            policy_digest: None,
        })?;
    let selected_scope = crate::remote::ScopedScope::Selection {
        window_scope_selection: airk_core::service::WindowScopeSelection {
            namespace: Incarnation::from_bytes([7; 16]),
            expected_catalog_revision: CatalogRevision::INITIAL,
            index_ids: vec![index],
            project_ids: vec![project],
        },
        scope_identity,
    };
    let native = Arc::new(Native {
        kernel: read_kernel,
        mode: AtomicU8::new(0),
        calls: AtomicUsize::new(0),
        retained: std::sync::Mutex::new(None),
        contexts: std::sync::Mutex::new(Vec::new()),
        selected_scope,
        startup: std::sync::Mutex::new(Default::default()),
        probes: std::sync::Mutex::new(Vec::new()),
        dispatch: std::sync::Mutex::new(Default::default()),
    });
    let ui = Arc::new(Ui::default());
    let unified = Unified::new(
        vec![Project {
            binding: backing.to_string(),
            name: "fixture".into(),
            collection: kernel.collection().into(),
            backend: native.clone(),
        }],
        Some(backing.to_string()),
        Some(ui.clone()),
    )?;
    Ok((dir, unified, native, ui))
}
async fn call(unified: &Unified, name: &str, args: Value) -> Result<Value> {
    unified
        .call(name.into(), args.as_object().unwrap().clone())
        .await
}

#[tokio::test]
async fn selection_native_window_and_admin_routes_keep_complete_handler_results() -> Result<()> {
    use airk_core::scoped_reads::SelectionOwnerKind;
    for owner in [SelectionOwnerKind::Window, SelectionOwnerKind::Admin] {
        let (_dir, unified, native, ui) = fixture_for(owner)?;
        for (name, native_name, args) in [
            (
                "help",
                "airk_help",
                json!({"tool":"airk_search","response_mode":"full"}),
            ),
            (
                "airk_help",
                "airk_help",
                json!({"tool":"airk_search","response_mode":"full"}),
            ),
            (
                "index_status",
                "airk_status",
                json!({"response_mode":"full"}),
            ),
            (
                "airk_status",
                "airk_status",
                json!({"response_mode":"full"}),
            ),
            (
                "diagnostics",
                "airk_diagnostics",
                json!({"response_mode":"full"}),
            ),
            (
                "airk_diagnostics",
                "airk_diagnostics",
                json!({"response_mode":"full"}),
            ),
            (
                "parse",
                "airk_parse",
                json!({"schema":"airk.parse.request/1","mode":"execute","verification":"off","plan":{"steps":[{"id":"scope","tool":"status","args":{}}]}}),
            ),
            (
                "airk_parse",
                "airk_parse",
                json!({"schema":"airk.parse.request/1","mode":"execute","verification":"off","plan":{"steps":[{"id":"scope","tool":"status","args":{}}]}}),
            ),
        ] {
            let expected = native
                .call(native_name.into(), args.as_object().unwrap().clone())
                .await?;
            assert_ne!(expected["isError"], true, "{name}: {expected}");
            // Preserve one actual native observation, including its clocks and
            // publication, rather than normalizing two independently run reads.
            *native.retained.lock().unwrap() = Some(expected.clone());
            let actual = call(&unified, name, args).await?;
            *native.retained.lock().unwrap() = None;
            assert_eq!(actual, expected, "{owner:?} {name}");
            let detail = body(&actual).unwrap();
            assert!(detail.get("explorer").is_none());
            let text = actual.to_string();
            assert!(!text.contains(&"91".repeat(16)) && !text.contains(&"e1".repeat(16)));
        }
        assert_eq!(ui.0.load(Ordering::SeqCst), 0);
    }
    Ok(())
}

#[tokio::test]
async fn selection_native_window_and_admin_failures_keep_selector_and_submission_uncertainty()
-> Result<()> {
    use airk_core::scoped_reads::SelectionOwnerKind;
    for owner in [SelectionOwnerKind::Window, SelectionOwnerKind::Admin] {
        let (_dir, unified, native, ui) = fixture_for(owner)?;
        for (mode, code, submitted) in [
            (1, "scoped_status_prepare_unavailable", json!(false)),
            (5, "scoped_status_prepare_timeout", json!(false)),
            (2, "scoped_status_unavailable", Value::Null),
            (3, "scoped_status_timeout", Value::Null),
        ] {
            native.mode.store(mode, Ordering::SeqCst);
            let actual = call(&unified, "index_status", json!({})).await?;
            let detail = body(&actual).unwrap();
            assert_eq!(actual["isError"], true);
            assert_eq!(detail["error"]["code"], code);
            assert_eq!(detail["error"]["query_submitted"], submitted);
            assert_eq!(
                detail["requested_scope"]["selection"]["scope_identity"],
                "5c".repeat(32)
            );
            assert!(
                detail["requested_scope"]["selection"]
                    .get("window_scope_selection")
                    .is_some()
            );
            assert!(
                detail["requested_scope"]["selection"]
                    .get("grant_id")
                    .is_none()
            );
            assert!(!detail.to_string().contains("private/path"));
        }
        for name in ["help", "airk_help", "diagnostics", "parse"] {
            native.mode.store(2, Ordering::SeqCst);
            let before = native.calls.load(Ordering::SeqCst);
            let args = if name.ends_with("help") {
                json!({"tool":"search_passages"})
            } else {
                json!({})
            };
            let actual = call(&unified, name, args).await?;
            let detail = body(&actual).unwrap();
            assert_eq!(
                detail["error"]["code"], "scoped_observation_unavailable",
                "{name}"
            );
            assert_eq!(detail["error"]["query_submitted"], Value::Null);
            assert_eq!(detail["error"]["query_replay_safe"], false);
            assert_eq!(native.calls.load(Ordering::SeqCst), before + 1);
        }
        native.mode.store(6, Ordering::SeqCst);
        let error = native
            .call("airk_status".into(), Map::new())
            .await
            .unwrap_err();
        let expected = serde_json::to_value(crate::response::typed_error_result(&error).unwrap())?;
        assert_eq!(call(&unified, "index_status", json!({})).await?, expected);
        assert_eq!(ui.0.load(Ordering::SeqCst), 0);
    }
    Ok(())
}
#[tokio::test]
async fn selected_native_help_and_status_keep_actual_handler_scope_without_ui_enrichment()
-> Result<()> {
    let (_dir, unified, native, ui) = fixture()?;
    for (name, args) in [
        (
            "help",
            json!({"tool":"search_passages","response_mode":"full"}),
        ),
        (
            "airk_help",
            json!({"tool":"search_passages","response_mode":"full"}),
        ),
        ("index_status", json!({"response_mode":"full"})),
        ("diagnostics", json!({"response_mode":"full"})),
    ] {
        let native_name = match name {
            "help" => "airk_help",
            "index_status" => "airk_status",
            "diagnostics" => "airk_diagnostics",
            name => name,
        };
        let expected = native
            .call(native_name.into(), args.as_object().unwrap().clone())
            .await?;
        // Carry this actual handler observation through the adapter unchanged,
        // including timing/resource fields, instead of comparing two clocks.
        *native.retained.lock().unwrap() = Some(expected.clone());
        let actual = call(&unified, name, args).await?;
        *native.retained.lock().unwrap() = None;
        assert_eq!(actual, expected, "{name}");
        let value = body(&actual).unwrap();
        assert!(value.get("scope_observation").is_some(), "{name}");
        assert!(value.get("explorer").is_none());
    }
    assert_eq!(ui.0.load(Ordering::SeqCst), 0);
    let before = native.calls.load(Ordering::SeqCst);
    call(&unified, "help", json!({"query":"static guidance"})).await?;
    call(&unified, "help", json!({"topic_id":"static.topic"})).await?;
    assert_eq!(native.calls.load(Ordering::SeqCst), before);
    assert_eq!(ui.0.load(Ordering::SeqCst), 2);
    Ok(())
}
#[tokio::test]
async fn selected_public_help_and_native_alias_preserve_typed_scope_receipts_without_replay()
-> Result<()> {
    let (_dir, unified, native, ui) = fixture()?;
    native.mode.store(6, Ordering::SeqCst);
    let arguments = json!({"tool":"search_passages","response_mode":"full"});
    let error = native
        .call("airk_help".into(), arguments.as_object().unwrap().clone())
        .await
        .unwrap_err();
    let expected = serde_json::to_value(crate::response::typed_error_result(&error).unwrap())?;
    for name in ["help", "airk_help"] {
        let before = native.calls.load(Ordering::SeqCst);
        let actual = call(&unified, name, arguments.clone()).await?;
        assert_eq!(actual, expected, "{name}");
        assert_eq!(
            native.calls.load(Ordering::SeqCst),
            before + 1,
            "no implicit retry"
        );
        let body = body(&actual).unwrap();
        assert_eq!(body["code"], "publication_busy");
        assert_eq!(body["action"], "repeat_same_request");
        assert_eq!(
            body["scope_observation"]["selection"]["scope_identity"],
            "5c".repeat(32)
        );
    }
    native.mode.store(2, Ordering::SeqCst);
    for name in ["help", "airk_help"] {
        let before = native.calls.load(Ordering::SeqCst);
        let actual = call(&unified, name, arguments.clone()).await?;
        let body = body(&actual).unwrap();
        assert_eq!(body["error"]["code"], "scoped_observation_unavailable");
        assert_eq!(body["error"]["query_submitted"], Value::Null);
        assert_eq!(body["error"]["query_replay_safe"], false);
        assert!(!body.to_string().contains("private/path"));
        assert_eq!(native.calls.load(Ordering::SeqCst), before + 1);
    }
    assert_eq!(ui.0.load(Ordering::SeqCst), 0);
    Ok(())
}

#[tokio::test]
async fn selected_public_help_tool_aliases_return_complete_successful_native_schema() -> Result<()>
{
    let (_dir, unified, native, ui) = fixture()?;
    let canonical = native
        .call(
            "airk_help".into(),
            json!({"tool":"airk_search","max_bytes":32768,"response_mode":"full"})
                .as_object()
                .unwrap()
                .clone(),
        )
        .await?;
    assert_ne!(canonical["isError"], true, "{canonical}");
    let value = body(&canonical).unwrap();
    assert!(value.get("scope_observation").is_some());
    assert_eq!(value["tool"], "airk_search");
    assert_eq!(value["truncated"], false);
    let schema: Value = serde_json::from_str(value["content"].as_str().unwrap())?;
    assert_eq!(
        schema,
        serde_json::to_value(
            crate::local::tools()
                .into_iter()
                .find(|t| t.name == "airk_search")
                .unwrap()
        )?
    );
    // These calls reach real scoped LocalTools separately: retaining a previous
    // error would miss unsupported aliases and cannot satisfy these assertions.
    for name in ["help", "airk_help"] {
        for tool in ["search_passages", "airk_search"] {
            let actual = call(
                &unified,
                name,
                json!({"tool":tool,"max_bytes":32768,"response_mode":"full"}),
            )
            .await?;
            assert_ne!(actual["isError"], true, "{actual}");
            assert_eq!(actual, canonical);
        }
    }
    assert_eq!(ui.0.load(Ordering::SeqCst), 0);
    Ok(())
}
#[tokio::test]
async fn selected_status_setup_observation_failures_and_native_refusals_stay_distinct() -> Result<()>
{
    let (_dir, unified, native, ui) = fixture()?;
    for (mode, code, submitted) in [
        (1, "scoped_status_prepare_unavailable", json!(false)),
        (5, "scoped_status_prepare_timeout", json!(false)),
        (2, "scoped_status_unavailable", Value::Null),
        (3, "scoped_status_timeout", Value::Null),
    ] {
        native.mode.store(mode, Ordering::SeqCst);
        let reply = call(&unified, "index_status", json!({})).await?;
        assert_eq!(reply["isError"], true);
        let value = body(&reply).unwrap();
        assert_eq!(value["error"]["code"], code);
        assert_eq!(value["error"]["query_submitted"], submitted);
        if submitted == false {
            assert_eq!(value["error"]["retry_after_ms"], 100);
            assert_eq!(value["error"]["fresh_brokerage_required"], true);
        } else {
            assert_eq!(value["error"]["query_replay_safe"], false);
        }
        assert_eq!(value["requested_scope"]["confirmed"], false);
        assert_eq!(
            value["requested_scope"]["selection"],
            match &native.selected_scope {
                crate::remote::ScopedScope::Selection {
                    window_scope_selection,
                    scope_identity,
                } => json!({
                    "window_scope_selection": window_scope_selection,
                    "scope_identity": scope_identity,
                }),
            }
        );
        for field in ["scope_observation", "publication", "files", "index_state"] {
            assert!(value.get(field).is_none());
        }
        assert!(!value.to_string().contains("private/path"));
    }
    native.mode.store(4, Ordering::SeqCst);
    let expected = native.call("airk_status".into(), Map::new()).await?;
    assert_eq!(call(&unified, "index_status", json!({})).await?, expected);
    assert_eq!(ui.0.load(Ordering::SeqCst), 0);
    Ok(())
}

#[tokio::test]
async fn selected_unified_query_scope_reaches_native_installed_authority() -> Result<()> {
    let (_dir, unified, native, ui) = fixture()?;
    let observed = serde_json::to_value(native.kernel.scope_observation())?;
    let result = call(&unified, "query_scope", json!({"view":"projects"})).await?;
    assert_ne!(result["isError"], true, "{result}");
    let body: Value = serde_json::from_str(result["content"][0]["text"].as_str().unwrap())?;
    assert!(body.get("grant").is_none());
    assert_eq!(body["scope_observation"], observed);
    assert_eq!(body["mode"], "frozen_single_index");
    assert_eq!(native.calls.load(Ordering::SeqCst), 1);
    assert_eq!(ui.0.load(Ordering::SeqCst), 0);
    Ok(())
}

#[tokio::test]
async fn installed_scope_requires_unambiguous_transport_project_and_strips_it_before_native_validation()
-> Result<()> {
    let (_dir, _prior, native, ui) = fixture()?;
    let binding = airk_core::service::ProjectRegistration::new(
        native.kernel.root().to_str().unwrap().into(),
        native.kernel.data_dir().to_str().unwrap().into(),
        native.kernel.collection().into(),
    )?
    .binding
    .to_string();
    let unified = Unified::new(
        vec![
            Project {
                binding: binding.clone(),
                name: "first".into(),
                collection: native.kernel.collection().into(),
                backend: native.clone(),
            },
            Project {
                binding: "ef".repeat(32),
                name: "second".into(),
                collection: native.kernel.collection().into(),
                backend: native.clone(),
            },
        ],
        None,
        Some(ui),
    )?;
    let ambiguous = call(&unified, "query_scope", json!({"view":"projects"})).await?;
    assert_eq!(ambiguous["isError"], true);
    assert_eq!(native.calls.load(Ordering::SeqCst), 0);
    let selected = call(
        &unified,
        "query_scope",
        json!({"project":binding,"view":"projects"}),
    )
    .await?;
    assert_ne!(selected["isError"], true, "{selected}");
    let body: Value = serde_json::from_str(selected["content"][0]["text"].as_str().unwrap())?;
    assert_eq!(body["mode"], "frozen_single_index");
    assert_eq!(native.calls.load(Ordering::SeqCst), 1);
    let invalid = call(
        &unified,
        "query_scope",
        json!({"project":"aa".repeat(32),"view":"projects"}),
    )
    .await?;
    assert_eq!(invalid["isError"], true);
    assert_eq!(native.calls.load(Ordering::SeqCst), 1);
    Ok(())
}

#[tokio::test]
async fn selected_public_routes_preserve_original_attempt_and_lifetime() -> Result<()> {
    use crate::read_attempt::ReadAttemptContext;
    use std::time::{Duration, Instant};
    let (_dir, unified, native, ui) = fixture()?;
    for (name, args) in [
        ("help", json!({"tool":"search_passages"})),
        ("airk_help", json!({"tool":"search_passages"})),
        ("index_status", json!({})),
        ("airk_status", json!({})),
        ("diagnostics", json!({})),
        ("airk_diagnostics", json!({})),
        (
            "search_passages",
            json!({"query":"Fixture","mode":"lexical"}),
        ),
        ("airk_search", json!({"query":"Fixture","mode":"lexical"})),
        ("query_scope", json!({"view":"projects"})),
        ("airk_query_scope", json!({"view":"projects"})),
    ] {
        let cancellation = tokio_util::sync::CancellationToken::new();
        let context = ReadAttemptContext::new(
            Instant::now() + Duration::from_secs(5),
            cancellation.clone(),
        )
        .with_native_retry_deadline(Instant::now() + Duration::from_secs(1))
        .with_lifetime_guard(Arc::new(17_u32));
        let guard = context.lifetime_guard().unwrap();
        let before = native.contexts.lock().unwrap().len();
        unified
            .call_with_read_context(
                name.into(),
                args.as_object().unwrap().clone(),
                8,
                context.clone(),
            )
            .await?;
        let contexts = native.contexts.lock().unwrap();
        assert_eq!(contexts.len(), before + 1, "{name}");
        let observed = contexts.last().unwrap();
        assert_eq!(observed.deadline(), context.deadline(), "{name}");
        assert_eq!(
            observed.native_retry_deadline(),
            context.native_retry_deadline(),
            "{name}"
        );
        assert!(
            Arc::ptr_eq(&guard, &observed.lifetime_guard().unwrap()),
            "{name}"
        );
        observed.mark_selection_refused();
        assert!(
            context.selection_admission_refused(),
            "attempt identity lost for {name}"
        );
        cancellation.cancel();
        assert!(observed.cancellation().is_cancelled());
    }
    assert_eq!(ui.0.load(Ordering::SeqCst), 0);
    let before = native.calls.load(Ordering::SeqCst);
    for name in ["search_passages", "help", "get_template", "query_scope"] {
        let expired = ReadAttemptContext::new(
            Instant::now() - Duration::from_millis(1),
            Default::default(),
        );
        assert!(
            unified
                .call_with_read_context(name.into(), Map::new(), 8, expired)
                .await
                .is_err()
        );
    }
    assert_eq!(native.calls.load(Ordering::SeqCst), before);
    assert_eq!(ui.0.load(Ordering::SeqCst), 0);
    Ok(())
}
#[tokio::test]
async fn combined_public_routes_keep_exact_selector_capacity_and_attempt() -> Result<()> {
    struct Combined {
        selection: crate::remote::CombinedScope,
        observed: std::sync::Mutex<Option<(usize, crate::read_attempt::ReadAttemptContext)>>,
    }
    impl RemoteTools for Combined {
        fn combined_scope(&self) -> Option<crate::remote::CombinedScope> {
            Some(self.selection.clone())
        }
        fn call(&self, _: String, _: Map<String, Value>) -> RemoteFuture<'_> {
            panic!("context discarded")
        }
        fn call_with_read_context(
            &self,
            _: String,
            _: Map<String, Value>,
            limit: usize,
            context: crate::read_attempt::ReadAttemptContext,
        ) -> RemoteFuture<'_> {
            *self.observed.lock().unwrap() = Some((limit, context));
            Box::pin(async { Ok(success(json!({"complete":true}))) })
        }
    }
    let selection = crate::remote::CombinedScope {
        project_ids: vec![QueryProjectId::from_identity(Incarnation::from_bytes(
            [1; 16],
        ))],
        index_ids: Some(vec![IndexId::from_identity(Incarnation::from_bytes(
            [2; 16],
        ))]),
        requested: json!({"scope_identity":"5c".repeat(32)}),
    };
    let backend = Arc::new(Combined {
        selection: selection.clone(),
        observed: Default::default(),
    });
    let unified = Unified::combined(backend.clone(), None)?;
    assert_eq!(
        unified.combined_scope().map(|scope| scope.requested),
        Some(selection.requested.clone())
    );
    for name in [
        "search_passages",
        "airk_search",
        "help",
        "airk_help",
        "query_scope",
    ] {
        let context = crate::read_attempt::ReadAttemptContext::new(
            std::time::Instant::now() + std::time::Duration::from_secs(1),
            Default::default(),
        )
        .with_lifetime_guard(Arc::new(19_u32));
        unified
            .call_with_read_context(name.into(), Map::new(), 32, context.clone())
            .await?;
        let observed = backend.observed.lock().unwrap();
        let (limit, seen) = observed.as_ref().unwrap();
        assert_eq!(*limit, 32);
        assert_eq!(seen.deadline(), context.deadline());
        assert!(Arc::ptr_eq(
            &seen.lifetime_guard().unwrap(),
            &context.lifetime_guard().unwrap()
        ));
        seen.mark_selection_refused();
        assert!(context.selection_admission_refused());
    }
    Ok(())
}

#[tokio::test]
async fn explorer_routing_obeys_original_deadline_and_cancellation() -> Result<()> {
    struct PendingUi;
    impl ExplorerTools for PendingUi {
        fn call(
            &self,
            _: Option<String>,
            _: String,
            _: Map<String, Value>,
            _: airk_core::usage::ClientFamily,
        ) -> RemoteFuture<'_> {
            Box::pin(std::future::pending())
        }
    }
    let (_dir, mut unified, _, _) = fixture()?;
    unified.explorer = Some(Arc::new(PendingUi));
    for cancel in [false, true] {
        let token = tokio_util::sync::CancellationToken::new();
        let context = crate::read_attempt::ReadAttemptContext::new(
            std::time::Instant::now() + std::time::Duration::from_millis(40),
            token.clone(),
        );
        let read = unified.call_with_read_context("list_templates".into(), Map::new(), 8, context);
        let canceler = async {
            if cancel {
                tokio::time::sleep(std::time::Duration::from_millis(5)).await;
                token.cancel();
            }
        };
        let (reply, ()) = tokio::time::timeout(std::time::Duration::from_secs(1), async {
            tokio::join!(read, canceler)
        })
        .await?;
        assert_eq!(body(&reply?).unwrap()["error"]["code"], "UI_UNAVAILABLE");
    }
    Ok(())
}

fn requested_selection(native: &Native) -> Value {
    match &native.selected_scope {
        crate::remote::ScopedScope::Selection {
            window_scope_selection,
            scope_identity,
        } => json!({
            "window_scope_selection": window_scope_selection,
            "scope_identity": scope_identity,
        }),
    }
}

/// Shared cases from fixtures/wire/service_starting_status.py, whose
/// expectations are written from the rule, not from this builder.
#[tokio::test]
async fn status_deadlines_during_service_warm_up_report_starting_and_never_an_index() -> Result<()>
{
    let shared: Value = serde_json::from_str(include_str!(
        "../../../../fixtures/wire/service_starting_status.json"
    ))?;
    assert_eq!(
        shared["startup_window_ms"],
        service_starting::STARTUP_WINDOW_MS
    );
    let (_dir, unified, native, ui) = fixture()?;
    let instance = Incarnation::from_bytes([0xa1; 16]);
    for case in shared["cases"].as_array().unwrap() {
        let name = case["name"].as_str().unwrap();
        native.probes.lock().unwrap().clear();
        *native.startup.lock().unwrap() = case["uptime_ms"]
            .as_u64()
            .map(|uptime| [(instance, uptime)].into())
            .unwrap_or_default();
        // Setup expires before any connection; an observation read is
        // dispatched on `instance` and then held past its deadline.
        let setup = case["stage"] == "setup";
        native
            .mode
            .store(if setup { 5 } else { 3 }, Ordering::SeqCst);
        *native.dispatch.lock().unwrap() = if setup {
            Default::default()
        } else {
            [("terse".to_owned(), instance)].into()
        };
        let reply = call(&unified, "index_status", json!({})).await?;
        let mut value = body(&reply).unwrap();
        let expected = &case["expected"];
        let probes = native.probes.lock().unwrap().clone();
        assert_eq!(
            probes,
            if setup { vec![] } else { vec![instance] },
            "{name}"
        );
        if expected["outcome"] == "starting" {
            assert_ne!(reply["isError"], true, "{name}: {reply}");
            assert_eq!(value["version"], env!("CARGO_PKG_VERSION"), "{name}");
            assert_eq!(
                value["requested_scope"],
                json!({"confirmed":false,"selection":requested_selection(&native)}),
                "{name}"
            );
            for field in ["version", "requested_scope"] {
                value.as_object_mut().unwrap().remove(field);
            }
            // Exact: nothing else, in particular no scope or index observation.
            assert_eq!(value, expected["body"], "{name}");
        } else {
            assert_eq!(reply["isError"], true, "{name}: {reply}");
            assert_eq!(value["error"]["code"], expected["code"], "{name}");
            assert!(value.get("index_error").is_none(), "{name}");
        }
    }
    assert_eq!(ui.0.load(Ordering::SeqCst), 0);
    Ok(())
}

#[tokio::test]
async fn concurrent_status_requests_probe_only_their_own_incarnation() -> Result<()> {
    let (_dir, unified, native, _ui) = fixture()?;
    let (first, second) = (
        Incarnation::from_bytes([0xa1; 16]),
        Incarnation::from_bytes([0xb2; 16]),
    );
    // Both requests are held past the deadline on different incarnations.
    // Only the first incarnation reports a young uptime.
    native.mode.store(3, Ordering::SeqCst);
    *native.dispatch.lock().unwrap() =
        [("terse".to_owned(), first), ("full".to_owned(), second)].into();
    *native.startup.lock().unwrap() = [(first, 5_000)].into();
    let (on_first, on_second) = tokio::join!(
        call(&unified, "index_status", json!({"response_mode":"terse"})),
        call(&unified, "index_status", json!({"response_mode":"full"})),
    );
    let (on_first, on_second) = (on_first?, on_second?);
    assert_ne!(on_first["isError"], true, "{on_first}");
    assert_eq!(
        body(&on_first).unwrap()["index_error"]["warm_up"]["uptime_ms"],
        5_000
    );
    // The second request never borrows the first one's young incarnation.
    assert_eq!(on_second["isError"], true, "{on_second}");
    assert_eq!(
        body(&on_second).unwrap()["error"]["code"],
        "scoped_status_timeout"
    );
    let mut probes = native.probes.lock().unwrap().clone();
    probes.sort();
    assert_eq!(probes, vec![first, second]);
    // A later setup timeout on the same backend sends no probe at all.
    native.probes.lock().unwrap().clear();
    native.mode.store(5, Ordering::SeqCst);
    let setup = call(&unified, "index_status", json!({"response_mode":"terse"})).await?;
    assert_eq!(
        body(&setup).unwrap()["error"]["code"],
        "scoped_status_prepare_timeout"
    );
    assert!(native.probes.lock().unwrap().is_empty());
    Ok(())
}

#[tokio::test]
async fn status_after_warm_up_is_the_native_status_and_real_refusals_still_refuse() -> Result<()> {
    let (_dir, unified, native, _ui) = fixture()?;
    // A young service whose status answers in time reports its real status.
    let instance = Incarnation::from_bytes([0xa1; 16]);
    *native.dispatch.lock().unwrap() = [("terse".to_owned(), instance)].into();
    *native.startup.lock().unwrap() = [(instance, 1_000)].into();
    let expected = native.call("airk_status".into(), Map::new()).await?;
    assert_ne!(expected["isError"], true, "{expected}");
    *native.retained.lock().unwrap() = Some(expected.clone());
    let actual = call(&unified, "index_status", json!({})).await?;
    *native.retained.lock().unwrap() = None;
    assert_eq!(actual, expected);
    assert_eq!(body(&actual).unwrap()["index_state"], "available");
    // Refusals that are not deadlines keep their codes inside the window.
    for (mode, code) in [
        (1, "scoped_status_prepare_unavailable"),
        (2, "scoped_status_unavailable"),
        (4, "grant_revoked"),
    ] {
        native.mode.store(mode, Ordering::SeqCst);
        let reply = call(&unified, "index_status", json!({})).await?;
        assert_eq!(reply["isError"], true, "{mode}: {reply}");
        assert_eq!(body(&reply).unwrap()["error"]["code"], code);
    }
    Ok(())
}
