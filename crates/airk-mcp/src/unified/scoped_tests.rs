// SPDX-License-Identifier: Apache-2.0
//! Private status observations; failure seams
//! model transport uncertainty without fabricating authorization observations.
use super::*;
use crate::remote::RemoteFuture;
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
            assert_eq!(tool, "airk_status");
            let result = tools.index_status(args, None).await;
            tools.close().await?;
            Ok(serde_json::to_value(result?)?)
        })
    }
}
fn fixture() -> Result<(tempfile::TempDir, Arc<Native>)> {
    fixture_for(SelectionOwnerKind::Window)
}
fn fixture_for(owner: SelectionOwnerKind) -> Result<(tempfile::TempDir, Arc<Native>)> {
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
            schema: 2,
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
            arms: vec![(
                project,
                airk_core::scoped_reads::ReadArm::below(airk_core::location_selection::Location {
                    index_id: index,
                    source_root_id: source,
                    path: String::new(),
                }),
            )],
            exclude: Vec::new(),
            withheld: Vec::new(),
            availability_revision: None,
            scope: airk_core::identity::Sha256Digest::from_bytes([13; 32]),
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
        selected_scope,
        startup: std::sync::Mutex::new(Default::default()),
        probes: std::sync::Mutex::new(Vec::new()),
        dispatch: std::sync::Mutex::new(Default::default()),
    });
    Ok((dir, native))
}

async fn call(native: &Native, args: Value) -> Result<Value> {
    selected_index_status(
        native,
        native.selected_scope.clone(),
        args.as_object().unwrap().clone(),
    )
    .await
}

#[tokio::test]
async fn selected_status_setup_observation_failures_and_native_refusals_stay_distinct() -> Result<()>
{
    let (_dir, native) = fixture()?;
    for (mode, code, submitted) in [
        (1, "scoped_status_prepare_unavailable", json!(false)),
        (5, "scoped_status_prepare_timeout", json!(false)),
        (2, "scoped_status_unavailable", Value::Null),
        (3, "scoped_status_timeout", Value::Null),
    ] {
        native.mode.store(mode, Ordering::SeqCst);
        let reply = call(&native, json!({})).await?;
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
    assert_eq!(call(&native, json!({})).await?, expected);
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
    let (_dir, native) = fixture()?;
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
        let reply = call(&native, json!({})).await?;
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
    Ok(())
}

#[tokio::test(start_paused = true)]
async fn concurrent_status_requests_probe_only_their_own_incarnation() -> Result<()> {
    let (_dir, native) = fixture()?;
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
    let observation_started = tokio::time::Instant::now();
    let (on_first, on_second) = tokio::join!(
        call(&native, json!({"response_mode":"terse"})),
        call(&native, json!({"response_mode":"full"})),
    );
    let (on_first, on_second) = (on_first?, on_second?);
    assert_eq!(
        observation_started.elapsed(),
        std::time::Duration::from_secs(3)
    );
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
    let setup = call(&native, json!({"response_mode":"terse"})).await?;
    assert_eq!(
        body(&setup).unwrap()["error"]["code"],
        "scoped_status_prepare_timeout"
    );
    assert!(native.probes.lock().unwrap().is_empty());
    Ok(())
}

#[tokio::test]
async fn status_after_warm_up_is_the_native_status_and_real_refusals_still_refuse() -> Result<()> {
    let (_dir, native) = fixture()?;
    // A young service whose status answers in time reports its real status.
    let instance = Incarnation::from_bytes([0xa1; 16]);
    *native.dispatch.lock().unwrap() = [("terse".to_owned(), instance)].into();
    *native.startup.lock().unwrap() = [(instance, 1_000)].into();
    let expected = native.call("airk_status".into(), Map::new()).await?;
    assert_ne!(expected["isError"], true, "{expected}");
    *native.retained.lock().unwrap() = Some(expected.clone());
    let actual = call(&native, json!({})).await?;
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
        let reply = call(&native, json!({})).await?;
        assert_eq!(reply["isError"], true, "{mode}: {reply}");
        assert_eq!(body(&reply).unwrap()["error"]["code"], code);
    }
    Ok(())
}
