// SPDX-License-Identifier: Apache-2.0
//! Opt-in real-pair execution gate. Never uses a user's installed service.
use super::*;
use airk_core::{
    identity::Incarnation,
    service::RequestKey,
    service_lifecycle::{LifecycleAction, LifecycleRequest},
};
use std::sync::atomic::{AtomicBool, Ordering};

pub(super) struct NativeFixture {
    _owner: tempfile::TempDir,
    cleanup_confirmed: AtomicBool,
    pub(super) root: PathBuf,
    pub(super) control: PathBuf,
    pub(super) identity: String,
}
impl NativeFixture {
    pub(super) async fn new() -> Result<Self> {
        let source = PathBuf::from(
            std::env::var_os("AIRK_F03_RUNTIME")
                .context("AIRK_F03_RUNTIME must name a freshly built approved sealed pair")?,
        )
        .canonicalize()?;
        let approved = std::env::var("AIRK_F03_APPROVED_SHA256")
            .context("AIRK_F03_APPROVED_SHA256 must come from the reviewed fresh build")?;
        digest(&approved)?;
        ensure!(
            runtime_pair::digest_file(&source.join("airk-install.json"))? == approved,
            "fresh approved pair identity mismatch"
        );
        let mut owner = match std::env::var_os("AIRK_PRIVATE_CENSUS_BASE") {
            Some(base) => tempfile::Builder::new()
                .prefix("airk-native-install-")
                .tempdir_in(base)?,
            None => airk_host::test_support::tempdir()?,
        };
        // Failed or interrupted native ownership must retain the full fixture.
        owner.disable_cleanup(true);
        let root = owner.path().canonicalize()?.join("install");
        local_ipc::prepare_root(&root)?;
        layout::initialize(
            &root,
            Some(&owner.path().canonicalize()?.join("state")),
            RuntimeChannel::Stable,
        )?;
        stage(
            &source,
            &root,
            &approved,
            VerificationBasis::OrganizationDigest,
        )?;
        let control = layout::control(&root)?;
        let fixture = Self {
            _owner: owner,
            cleanup_confirmed: AtomicBool::new(false),
            root,
            control,
            identity: approved,
        };
        // Keep ownership available for cleanup even if activation fails.
        if let Err(error) = activate(&fixture.root, &fixture.identity).await {
            return Err(match fixture.cleanup().await {
                Ok(()) => error,
                Err(cleanup) => {
                    error.context(format!("owned fixture cleanup also failed: {cleanup:#}"))
                }
            });
        }
        Ok(fixture)
    }
    async fn health(&self) -> Result<ServiceHealth> {
        let ControlResponse::Health { observation } = control_client::request_for_version(
            &self.control,
            ControlMethod::Health,
            env!("CARGO_PKG_VERSION"),
        )
        .await?
        else {
            bail!("native fixture returned another health response")
        };
        Ok(*observation)
    }
    fn begin(&self, action: LifecycleAction, instance: Incarnation) -> Result<()> {
        let mut ledger = airk_store::service::registry::ServiceRegistry::open(
            &self.control,
            airk_kernel::service_broker::new_instance_id()?,
        )?;
        let (namespace, epoch) = ledger.saved_request_epoch()?;
        ledger.begin_lifecycle(&LifecycleRequest {
            caller: airk_kernel::service_broker::new_instance_id()?,
            key: RequestKey {
                namespace,
                epoch,
                nonce: airk_kernel::service_broker::new_instance_id()?,
            },
            action,
            expected_instance: instance,
            runtime: self.identity.parse()?,
            manager: false,
        })?;
        Ok(())
    }
    pub(super) async fn cleanup(&self) -> Result<()> {
        self.cleanup_confirmed.store(false, Ordering::Relaxed);
        // Version/namespace are the freshly owned fixture's, never installed defaults.
        let _ = control_client::request_for_version(
            &self.control,
            ControlMethod::Shutdown,
            env!("CARGO_PKG_VERSION"),
        )
        .await;
        wait_quiescent(&self.root).await.with_context(|| {
            format!(
                "owned native fixture preserved: {}",
                self._owner.path().display()
            )
        })?;
        self.cleanup_confirmed.store(true, Ordering::Relaxed);
        Ok(())
    }
}

impl Drop for NativeFixture {
    fn drop(&mut self) {
        // Some cases deliberately stop and restart this same fixture. Recheck
        // all owner leases at final drop rather than trusting an earlier stop.
        if self.cleanup_confirmed.load(Ordering::Relaxed)
            && let Ok(exclusion) = quiescent(&self.root)
        {
            self._owner.disable_cleanup(false);
            drop(exclusion);
        }
    }
}

#[tokio::test]
#[ignore = "requires a freshly built sealed pair and explicit approved digest; run serially"]
async fn native_checkpointed_owner_drains_without_reopening_admission() -> Result<()> {
    let fixture = NativeFixture::new().await?;
    let result = async {
        let (_, main, approval) = selected(&fixture.root)?;
        let executable = runtime_pair::digest_file(&main)?;
        let original = health(&fixture.root, &approval, &executable).await?;
        let operation = airk_kernel::service_broker::new_instance_id()?;
        let checkpoint = activation::prepare_native_checkpoint(
            &fixture.control,
            operation,
            &approval.version,
            &original,
            executable.parse()?,
        )
        .await?;
        ensure!(
            checkpoint.state == airk_core::service_checkpoint::CheckpointState::Ready
                && checkpoint.service_instance == original.instance,
            "exact original owner did not complete its native checkpoint"
        );
        let paused = health_identity(&fixture.root, &approval, &executable).await?;
        ensure!(
            paused.instance == original.instance && !paused.policy.accepting,
            "checkpoint did not retain the same nonaccepting owner"
        );
        ensure!(
            health(&fixture.root, &approval, &executable).await.is_err(),
            "checkpointed owner was incorrectly reported ready for client work"
        );
        let foreign_executable = "0".repeat(64);
        ensure!(
            health_identity(&fixture.root, &approval, &foreign_executable)
                .await
                .is_err(),
            "lifecycle identity observation accepted another executable"
        );
        let mut foreign_payload = approval.clone();
        foreign_payload.manifest_sha256 = "0".repeat(64);
        ensure!(
            health_identity(&fixture.root, &foreign_payload, &executable)
                .await
                .is_err(),
            "lifecycle identity observation accepted another approved payload"
        );
        drain(&fixture.root, &main, &approval).await?;
        let exclusion = quiescent(&fixture.root)?;
        ensure!(
            fixture.health().await.is_err(),
            "checkpointed native owner remained reachable after drain"
        );
        drop(exclusion);
        Ok(())
    }
    .await;
    let cleanup = fixture.cleanup().await;
    match (result, cleanup) {
        (Err(primary), Err(cleanup)) => Err(primary.context(format!(
            "native fixture cleanup also failed; {} preserved: {cleanup:#}",
            fixture._owner.path().display()
        ))),
        (Err(primary), Ok(())) => Err(primary),
        (Ok(()), cleanup) => cleanup,
    }
}

#[tokio::test]
#[ignore = "requires a freshly built sealed pair and explicit approved digest; run serially"]
async fn native_pending_same_selection_restart_uses_public_connection_and_preserves_incarnation()
-> Result<()> {
    let fixture = NativeFixture::new().await?;
    let result = async {
        let first = fixture.health().await?;
        fixture.begin(LifecycleAction::Restart, first.instance)?;
        ensure!(
            lifecycle::inspect(&fixture.root)?["pending"].is_object(),
            "pending record was not created"
        );
        let control = installed_control(&fixture.root).await?;
        ensure!(
            control == fixture.control,
            "connection changed saved control"
        );
        let second = fixture.health().await?;
        ensure!(
            second.instance != first.instance,
            "pending restart effects did not actually run"
        );
        ensure!(
            second.runtime_sha256.as_deref() == Some(fixture.identity.as_str()),
            "runtime changed"
        );
        ensure!(
            selection_record(&fixture.root)?.active == fixture.identity,
            "selection changed"
        );
        ensure!(
            lifecycle::inspect(&fixture.root)?["pending"].is_null(),
            "restart did not settle"
        );
        installed_control(&fixture.root).await?;
        ensure!(
            fixture.health().await?.instance == second.instance,
            "healthy reconnect restarted again"
        );
        Ok(())
    }
    .await;
    let cleanup = fixture.cleanup().await;
    result.and(cleanup)
}

#[tokio::test]
#[ignore = "requires a freshly built sealed pair and explicit approved digest; run serially"]
async fn native_pending_effects_requalify_ancillary_bytes_after_proof_discard() -> Result<()> {
    for activation in [false, true] {
        let fixture = NativeFixture::new().await?;
        let result = async {
            let first = fixture.health().await?;
            if activation {
                // A real, valid Probe checkpoint already committed to the same selection.
                // Prior=None is valid for interrupted first activation; replay must settle it.
                replace_json(
                    &fixture.root,
                    "activation.json",
                    &serde_json::json!({
                        "schema":1,"install":fixture.root.canonicalize()?,"control":fixture.control,
                        "candidate":fixture.identity,"prior":null,"manager":false,"phase":"probe"
                    }),
                )?;
                ensure!(
                    activation::pending(&fixture.root)?.is_some(),
                    "activation checkpoint invalid"
                );
            } else {
                fixture.begin(LifecycleAction::Restart, first.instance)?;
            }
            let preflight = selected_preflight(&fixture.root)?;
            let lock = install_lock(&fixture.root)?;
            let authority = InstallerAuthority {
                root: &fixture.root,
                _lock: &lock,
            };
            ensure!(
                matches!(
                    prepare_connection(&authority, &preflight)?,
                    PreparedConnection::SettlementRequired
                ),
                "pending work retained an execution proof"
            );
            let license = fixture
                .root
                .join("runtimes")
                .join(&fixture.identity)
                .join("LICENSE");
            let original = fs::read(&license)?;
            let mut boundary_reached = false;
            let operation = ensure_running_locked_after_settlement(&authority, || {
                ensure!(
                    lifecycle::inspect(&fixture.root)?["pending"].is_null(),
                    "lifecycle effects remain pending"
                );
                ensure!(
                    activation::pending(&fixture.root)?.is_none(),
                    "activation effects remain pending"
                );
                ensure!(
                    selection_record(&fixture.root)?.active == fixture.identity,
                    "same-selection fixture changed"
                );
                boundary_reached = true;
                fs::write(
                    &license,
                    b"Original native fixture damage AFTER real settlement effects",
                )?;
                Ok(())
            })
            .await;
            // Restore before propagating assertions so owned service cleanup retains approved bytes.
            fs::write(&license, &original)?;
            ensure!(
                boundary_reached,
                "failed before post-effects verification boundary"
            );
            let error = operation
                .err()
                .context("post-effects damage escaped replacement verification")?;
            ensure!(
                format!("{error:#}").contains("LICENSE"),
                "unexpected post-effects failure: {error:#}"
            );
            let current = fixture.health().await?;
            if !activation {
                ensure!(
                    current.instance != first.instance,
                    "restart did not run before injected damage"
                );
            }
            ensure!(
                current.runtime_sha256.as_deref() == Some(fixture.identity.as_str()),
                "settlement changed runtime"
            );
            // Authority is no longer borrowed here; release its actual held lock
            // before a new public operation acquires that lock again.
            drop(lock);
            // Restored bytes now permit the actual public operation, preserving the settled instance.
            installed_control(&fixture.root).await?;
            ensure!(
                fixture.health().await?.instance == current.instance,
                "recovery restarted settled service"
            );
            Ok(())
        }
        .await;
        let cleanup = fixture.cleanup().await;
        result.and(cleanup)?;
    }
    Ok(())
}

#[tokio::test]
#[ignore = "requires a freshly built sealed pair and explicit approved digest; run serially"]
async fn native_direct_ensure_settles_stop_with_missing_ancillary_bytes() -> Result<()> {
    let fixture = NativeFixture::new().await?;
    let result = async {
        let first = fixture.health().await?;
        fixture.begin(LifecycleAction::Stop, first.instance)?;
        let license = fixture
            .root
            .join("runtimes")
            .join(&fixture.identity)
            .join("LICENSE");
        let original = fs::read(&license)?;
        fs::remove_file(&license)?;
        let operation = ensure_running(&fixture.root).await;
        fs::write(&license, &original)?;
        let error = operation
            .err()
            .context("direct ensure restarted an explicitly stopped service")?;
        ensure!(
            format!("{error:#}").contains("service_explicitly_stopped"),
            "STOP incorrectly needed ancillary data: {error:#}"
        );
        let state = lifecycle::inspect(&fixture.root)?;
        ensure!(
            state["pending"].is_null() && state["explicitly_stopped"] == true,
            "missing ancillary bytes prevented durable STOP settlement"
        );
        wait_quiescent(&fixture.root).await?;
        ensure!(
            fixture.health().await.is_err(),
            "direct STOP left a live service"
        );
        ensure!(
            selection_record(&fixture.root)?.active == fixture.identity,
            "STOP changed saved selection"
        );
        Ok(())
    }
    .await;
    let cleanup = fixture.cleanup().await;
    result.and(cleanup)
}

#[tokio::test]
#[ignore = "requires fresh sealed AIRK_F03_RUNTIME and explicit approval; run serially"]
async fn actual_copied_first_install_qualifies_genesis_before_first_service() -> Result<()> {
    use airk_store::service::registry::{ServiceRegistry, catalog::genesis};
    let source = PathBuf::from(
        std::env::var_os("AIRK_F03_RUNTIME").context("fresh sealed runtime required")?,
    )
    .canonicalize()?;
    let approved =
        std::env::var("AIRK_F03_APPROVED_SHA256").context("explicit runtime approval required")?;
    ensure!(
        runtime_pair::digest_file(&source.join("airk-install.json"))? == approved,
        "approved runtime differs"
    );
    for separate_state in [false, true] {
        let directory = airk_host::test_support::tempdir()?;
        let base = directory.path().canonicalize()?;
        let root = base.join("install");
        let state = base.join("state");
        let requested = separate_state.then_some(state.as_path());
        staging::stage_with_layout(
            &source,
            &root,
            &approved,
            VerificationBasis::OrganizationDigest,
            requested,
            RuntimeChannel::Stable,
        )?;
        let control = layout::control(&root)?;
        assert!(!root.join("selected.json").exists());
        assert!(!control.join("service-1.4.sqlite3").exists());
        let result = async {
            activate(&root, &approved).await?;
            let receipt =
                genesis::pending(&control)?.context("copied installer skipped Genesis")?;
            assert_eq!(receipt.stage, genesis::GenesisStage::Settled);
            let qualification = receipt
                .authority_v1
                .context("actual native qualification absent")?;
            assert!(qualification.readiness.required_predecessors.is_empty());
            let registry = ServiceRegistry::open_saved(&control)?;
            let catalog = registry
                .catalog_state()?
                .context("copied catalog missing")?;
            assert!(catalog.activated);
            assert_eq!(catalog.authority_contract, 1);
            let health = ensure_running(&root).await?;
            assert_eq!(registry.recorded_service_instance()?, Some(health.instance));
            assert_eq!(selection_record(&root)?.active, approved);
            assert!(!root.join("activation.json").exists());
            activate(&root, &approved).await?;
            assert_eq!(
                ensure_running(&root).await?.instance,
                health.instance,
                "completed replay restarted service"
            );
            Ok::<_, anyhow::Error>(())
        }
        .await;
        let _ = control_client::request_for_version(
            &control,
            ControlMethod::Shutdown,
            env!("CARGO_PKG_VERSION"),
        )
        .await;
        let cleanup = wait_quiescent(&root).await;
        result.and(cleanup)?;
    }
    Ok(())
}

#[tokio::test]
#[ignore = "requires a freshly built sealed pair and explicit approved digest; run serially"]
async fn native_lifecycle_waits_for_installer_then_completes_one_exact_stop() -> Result<()> {
    let fixture = NativeFixture::new().await?;
    let result = async {
        let first = fixture.health().await?;
        let ledger = airk_store::service::registry::ServiceRegistry::open_saved(&fixture.control)?;
        let (namespace, epoch) = ledger.saved_request_epoch()?;
        drop(ledger);
        let request = serde_json::json!({
            "caller":airk_kernel::service_broker::new_instance_id()?,
            "key":{"namespace":namespace,"epoch":epoch,"nonce":airk_kernel::service_broker::new_instance_id()?},
            "action":"stop","expected_instance":first.instance,"runtime":fixture.identity,"force":false
        });
        let before = lifecycle::inspect(&fixture.root)?;
        let count = || -> Result<i64> {
            let database = rusqlite::Connection::open_with_flags(
                fixture.control.join("service-1.4.sqlite3"),
                rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY,
            )?;
            Ok(database.query_row("SELECT COUNT(*) FROM service_lifecycle", [], |row| row.get(0))?)
        };
        let rows_before = count()?;
        let held = install_lock(&fixture.root)?;
        let input = serde_json::from_value::<lifecycle::Input>(request.clone())?;
        let mut stopping = Box::pin(lifecycle::run(&fixture.root, input));
        std::future::poll_fn(|cx| {
            assert!(std::future::Future::poll(stopping.as_mut(), cx).is_pending(),
                "lifecycle must wait for the real held installer lock");
            std::task::Poll::Ready(())
        }).await;
        ensure!(lifecycle::inspect(&fixture.root)? == before && count()? == rows_before,
            "waiting accepted or mutated lifecycle work before admission");
        ensure!(fixture.health().await?.instance == first.instance, "waiting changed the live instance");
        drop(held);
        let record = tokio::time::timeout(Duration::from_secs(90), stopping).await??;
        let observed = serde_json::to_value(&record)?;
        ensure!(observed["phase"] == "complete", "Stop did not complete: {observed}");
        let mut expected = request.clone();
        expected.as_object_mut().context("request object")?.remove("force");
        expected["manager"] = serde_json::Value::Bool(false);
        ensure!(observed["request"] == expected, "completed another lifecycle request: {observed}");
        ensure!(count()? == rows_before + 1, "one invocation created multiple lifecycle records");
        let after = lifecycle::inspect(&fixture.root)?;
        ensure!(after["pending"].is_null() && after["explicitly_stopped"] == true,
            "Stop did not settle its durable lifecycle state");
        wait_quiescent(&fixture.root).await?;
        ensure!(fixture.health().await.is_err(), "completed Stop left the service live");
        Ok(())
    }.await;
    let cleanup = fixture.cleanup().await;
    result.and(cleanup)
}
