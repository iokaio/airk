// SPDX-License-Identifier: Apache-2.0
//! Native process election/control uses its own private fixture, never an installed service.
#[path = "common/mod.rs"]
mod common;
#[cfg(windows)]
#[path = "common/setup_storage.rs"]
mod setup_storage;
use anyhow::{Context, Result, ensure};
use common::parity::{CLOCK_FIELDS, Parity};
use common::read_retry;
use read_retry::ReadRetry;
use serde_json::Value;
use std::{
    fs,
    path::Path,
    process::{Child, Command, Stdio},
    time::{Duration, Instant},
};

struct Children(Vec<Child>);

#[test]
fn configured_query_capacity_updates_live_worker_and_keeps_evidence() -> Result<()> {
    use airk_core::service::{ControlMethod as Method, ControlResponse as Response};
    use airk_core::service_resources::ResourceConfiguration;

    let source = tempfile::tempdir()?;
    let data = tempfile::tempdir()?;
    let original = "pub struct Copper;\n";
    fs::write(source.path().join("fixture.rs"), original)?;
    let service = common::Service::reviewed(source.path(), data.path(), "capacity");
    service.index()?;
    let folder = service.folder();
    let operation =
        serde_json::json!({"op":"search","input":{"query":"Copper","kind":"definition","limit":1}});
    let worker = || {
        let observed = service.request(Method::Worker {
            project: service.project.binding,
        });
        let Response::Worker {
            identity: Some(identity),
            ..
        } = observed
        else {
            anyhow::bail!("worker missing: {}", serde_json::to_value(observed)?);
        };
        Ok(identity)
    };
    let first = service
        .evidence(operation.clone(), None, None)?
        .map_err(|error| anyhow::anyhow!("initial evidence refused: {error:?}"))?;
    let first_worker = worker()?;
    let expected = serde_json::to_value(&first.result)?;
    assert_eq!(expected["output"]["results"][0]["path"], "fixture.rs");
    assert_eq!(
        expected["output"]["results"][0]["text"],
        original.trim_end()
    );
    tokio::runtime::Runtime::new()?.block_on(async {
        for concurrency in [4,16,64,4] {
            let configuration = ResourceConfiguration { query_concurrency: concurrency, ..Default::default() };
            let configured = crate::common::registry::request(&service.control, Method::ConfigureResources { configuration }).await?;
            ensure!(matches!(configured, Response::Resources { ref observation, configuration_error:false, .. } if observation.configuration.query_concurrency == concurrency), "capacity update was not acknowledged");
            // The concurrent 64-channel admission and drain run uses the
            // deterministic rendezvous in the EvidenceRead integration fixture.
            let reply = common::native::owner_evidence(&service.control, &folder, operation.clone(), None, None).await?
                .map_err(|error| anyhow::anyhow!("configured worker read refused: {error:?}"))?;
            assert_eq!(reply.context, first.context);
            assert_eq!(serde_json::to_value(reply.result)?, expected);
            let Response::Health { observation } = crate::common::registry::request(&service.control, Method::Health).await? else { anyhow::bail!("health missing") };
            assert_eq!(observation.policy.allocated.concurrent_queries, concurrency + 1);
            let persisted = crate::common::registry::request(&service.control, Method::Resources).await?;
            ensure!(matches!(persisted, Response::Resources { observation, .. } if observation.configuration.query_concurrency == concurrency), "resource observation lost capacity");
        }
        Ok::<_,anyhow::Error>(())
    })?;
    assert_eq!(worker()?, first_worker);
    service.shutdown_reviewed()?;
    assert_eq!(
        fs::read_to_string(source.path().join("fixture.rs"))?,
        original
    );
    Ok(())
}
// Existing evidence fixtures explicitly bind their storage before pre-populating
// it. Production workers bind after activation and never adopt unbound 1.4 data.
fn bind_fixture_data(runtime: &Path, data: &Path) -> Result<()> {
    airk_cli::local_ipc::prepare_root(runtime)?;
    let registry = airk_store::service::registry::ServiceRegistry::open(
        runtime,
        airk_kernel::service_broker::new_instance_id()?,
    )?;
    airk_store::service::data_scope::bind(data, runtime, registry.incarnation()?)?;
    Ok(())
}

#[test]
fn service_owner_retires_pressured_receipts_without_console_polling() -> Result<()> {
    use airk_core::{
        identity::Incarnation,
        service::{ControlMethod, JobKind, RequestKey},
    };
    use airk_store::service::registry::ServiceRegistry;
    let owner = tempfile::tempdir()?;
    let root = common::runtime_control(owner.path(), "runtime")?;
    let source = owner.path().join("source");
    let data = owner.path().join("data");
    fs::create_dir(&source)?;
    fs::create_dir(&data)?;
    fs::write(source.join("untouched.txt"), b"original source")?;
    airk_cli::local_ipc::prepare_root(&root)?;
    let caller = Incarnation::from_bytes([17; 16]);
    let mut registry = ServiceRegistry::open(&root, caller)?;
    let project = airk_kernel::service_projects::registration(&source, &data, "receipts")?;
    registry.register(&project)?;
    registry.pause(project.binding, true)?;
    let (namespace, epoch) = registry.request_epoch()?;
    let key = RequestKey {
        namespace,
        epoch,
        nonce: caller,
    };
    let job = registry.enqueue(project.binding, caller, &key, JobKind::Index)?;
    // All keys join one paused job. No admission occurs after pressure is full;
    // only the service owner's periodic turn can retire the canceled receipt.
    for number in 1..4096u64 {
        let mut nonce = [0u8; 16];
        nonce[..8].copy_from_slice(&number.to_le_bytes());
        let alias = RequestKey {
            nonce: Incarnation::from_bytes(nonce),
            ..key.clone()
        };
        ensure!(
            registry
                .enqueue(project.binding, caller, &alias, JobKind::Index)?
                .id
                == job.id,
            "alias did not join the paused job"
        );
    }
    registry.cancel_pending(job.id)?;
    let mut children = Children(vec![start(&root)?]);
    wait_ready(&root)?;
    let deadline = Instant::now() + Duration::from_secs(10);
    while registry.saved_request_epoch()?.1 == epoch {
        ensure!(
            Instant::now() < deadline,
            "native owner did not maintain idle receipt pressure"
        );
        std::thread::sleep(Duration::from_millis(25));
    }
    let (receipt, expired) = registry.request_receipt(caller, &key)?;
    ensure!(
        receipt.is_none() && expired,
        "retired request could be replayed"
    );
    ensure!(
        registry.get(project.binding)?.paused,
        "receipt maintenance resumed source work"
    );
    ensure!(
        fs::read(source.join("untouched.txt"))? == b"original source",
        "source changed"
    );
    tokio::runtime::Runtime::new()?.block_on(crate::common::registry::request(
        &root,
        ControlMethod::Shutdown,
    ))?;
    ensure!(
        wait_exit(&mut children.0[0])?,
        "service did not drain after receipt maintenance"
    );
    Ok(())
}

#[test]
fn process_logs_survive_shutdown_and_unknown_log_state_does_not_disable_health() -> Result<()> {
    use airk_core::{
        service::{ControlMethod as Method, ControlResponse as Response},
        service_logs::LogKind,
    };
    let owner = tempfile::tempdir()?;
    let root = common::runtime_control(owner.path(), "runtime")?;
    let mut children = Children(vec![start(&root)?]);
    wait_ready(&root)?;
    tokio::runtime::Runtime::new()?.block_on(async {
        let request = |method| crate::common::registry::request(&root, method);
        let Response::Health { observation } = request(Method::Health).await? else {
            anyhow::bail!("health unavailable")
        };
        ensure!(
            observation.logs.available && observation.logs.write_failures == 0,
            "owned diagnostic log unavailable"
        );
        let Response::Logs { page } = request(Method::Logs { limit: 32 }).await? else {
            anyhow::bail!("cached log control unavailable")
        };
        ensure!(
            page.records
                .iter()
                .any(|record| record.kind == LogKind::ServiceStarted),
            "startup record missing"
        );
        request(Method::Shutdown).await?;
        Ok::<_, anyhow::Error>(())
    })?;
    ensure!(
        wait_exit(&mut children.0[0])?,
        "logged service did not drain"
    );
    let cached = airk_cli::service_logs::recent(&root, 32)?;
    let logs = || {
        let mut command = common::ctl::Ctl::new();
        command
            .arg("--service-runtime-dir")
            .arg(&root)
            .args(["service", "logs"]);
        command
    };
    ensure!(
        common::ctl::data(&logs().arg("--json").output()?)? == serde_json::to_value(&cached)?,
        "CLI recent page differs from the complete canonical native page"
    );
    let file = owner.path().join("exported.json");
    let receipt = common::ctl::data(&logs().arg("--export").arg(&file).arg("--json").output()?)?;
    let exported = fs::read(&file)?;
    ensure!(
        receipt["bytes"] == exported.len()
            && serde_json::from_slice::<Value>(&exported)? == serde_json::to_value(&cached)?,
        "CLI retained page differs from the complete canonical native page: {receipt}"
    );
    let readable = logs().output()?;
    ensure!(
        readable.status.success() && readable.stderr.is_empty() && !readable.stdout.is_empty(),
        "down-service readable diagnostics lost logs"
    );
    ensure!(
        cached
            .records
            .last()
            .is_some_and(|record| record.kind == LogKind::ServiceStopped),
        "down-service diagnostics lost final lifecycle boundary"
    );
    let other = common::runtime_control(owner.path(), "other-runtime")?;
    airk_cli::local_ipc::prepare_root(&other)?;
    fs::create_dir(other.join("logs-1.4"))?;
    let unknown = other.join("logs-1.4/unknown.txt");
    fs::write(&unknown, b"Preserve unrelated log fixture.")?;
    children.0.push(start(&other)?);
    wait_ready(&other)?;
    tokio::runtime::Runtime::new()?.block_on(async {
        let Response::Health { observation } =
            crate::common::registry::request(&other, Method::Health).await?
        else {
            anyhow::bail!("health failed with foreign logs")
        };
        ensure!(
            !observation.logs.available && observation.logs.write_failures > 0,
            "foreign logs were adopted or failure hidden"
        );
        crate::common::registry::request(&other, Method::Shutdown).await?;
        Ok::<_, anyhow::Error>(())
    })?;
    ensure!(
        wait_exit(&mut children.0[1])?,
        "unavailable-log service did not drain"
    );
    ensure!(
        fs::read(unknown)? == b"Preserve unrelated log fixture."
            && !other.join("logs-1.4.owner.json").exists(),
        "unknown log state was modified"
    );
    Ok(())
}

#[test]
fn maintenance_preview_survives_restart_and_rejects_changed_settings_before_mutation() -> Result<()>
{
    use airk_core::{
        service::{ControlMethod as Method, ControlResponse as Response, RequestKey},
        service_maintenance::{
            PlanOutcome, PlanPhase, RepairOperation, RepairRequest, RepairSelection,
        },
    };
    let owner = tempfile::tempdir()?;
    let runtime = common::runtime_control(owner.path(), "runtime")?;
    let source = owner.path().join("source");
    let data = owner.path().join("data");
    fs::create_dir(&source)?;
    fs::create_dir(&data)?;
    fs::write(
        source.join("memo.md"),
        "# Slate harbor\nRetained slate harbor fixture.\n",
    )?;
    let project = airk_kernel::service_projects::registration(&source, &data, "maintenance")?;
    bind_fixture_data(&runtime, &data)?;
    let kernel = airk_kernel::Kernel::open_service_collection(&source, Some(data), "maintenance")?;
    kernel.configure_vectors(false)?;
    kernel.index()?;
    let token = kernel
        .status()?
        .publication
        .context("initial publication missing")?
        .token;
    let mut children = Children(vec![start(&runtime)?]);
    wait_ready(&runtime)?;
    let executor = tokio::runtime::Runtime::new()?;
    let id = executor.block_on(async {
        let request = |method| crate::common::registry::request(&runtime, method);
        ensure!(
            matches!(
                request(Method::Register {
                    project: project.clone()
                })
                .await?,
                Response::Registered { .. }
            ),
            "registration failed"
        );
        let Response::RequestEpoch { namespace, epoch } = request(Method::RequestEpoch).await?
        else {
            anyhow::bail!("request epoch unavailable")
        };
        let caller = airk_kernel::service_broker::new_instance_id()?;
        let key = RequestKey {
            namespace,
            epoch,
            nonce: airk_kernel::service_broker::new_instance_id()?,
        };
        let create = Method::PlanCreate {
            caller,
            key,
            request: RepairRequest {
                selection: RepairSelection::All,
                operation: RepairOperation::Verify,
            },
        };
        let until = tokio::time::Instant::now() + Duration::from_secs(60);
        let plan = loop {
            match request(create.clone()).await? {
                Response::Plan { plan } => break plan,
                Response::Failure { code }
                    if code == "registry_response_unknown_retry_with_key" => {}
                other => anyhow::bail!("plan creation failed: {}", serde_json::to_string(&other)?),
            }
            ensure!(
                tokio::time::Instant::now() < until,
                "plan creation did not settle"
            );
        };
        loop {
            let Response::Plan { plan: observed } = request(Method::Plan { id: plan.id }).await?
            else {
                anyhow::bail!("plan unavailable")
            };
            if observed.phase == PlanPhase::Ready {
                break;
            }
            ensure!(
                tokio::time::Instant::now() < until,
                "preview did not become ready"
            );
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
        request(Method::Shutdown).await?;
        Ok::<_, anyhow::Error>(plan.id)
    })?;
    ensure!(wait_exit(&mut children.0[0])?, "service did not drain");
    // The next service must retain the exact original preview, then reject its
    // guard after an independently saved setting changes. No source rebuild runs.
    let mut limits = kernel.scan_limits()?;
    limits.files = 128;
    kernel.configure_scan_limits(limits)?;
    children.0.push(start(&runtime)?);
    wait_ready(&runtime)?;
    executor.block_on(async {
        let publication = || async {
            use airk_store::service::collection::SelectionContention;
            let until = tokio::time::Instant::now() + Duration::from_secs(60);
            // A settled plan receipt can precede the worker's manifest handoff.
            // Replay only the read, using the Store's typed admission delay.
            loop {
                match kernel.refresh_service_snapshot() {
                    Ok(selected) => {
                        return Ok::<_, anyhow::Error>(
                            selected
                                .status()?
                                .publication
                                .context("publication missing")?
                                .token,
                        );
                    }
                    Err(error) if error.is::<SelectionContention>() => {
                        let next = tokio::time::Instant::now()
                            + Duration::from_millis(u64::from(SelectionContention::RETRY_AFTER_MS));
                        if next >= until {
                            return Err(error.context("maintenance publication selection deadline"));
                        }
                        tokio::time::sleep_until(next).await;
                    }
                    Err(error) => return Err(error.context("read maintenance publication")),
                }
            }
        };
        let request = |method| crate::common::registry::request(&runtime, method);
        let Response::Plan { plan } = request(Method::Plan { id }).await? else {
            anyhow::bail!("durable preview lost")
        };
        ensure!(
            plan.phase == PlanPhase::Ready,
            "restart executed an unapproved plan"
        );
        request(Method::PlanExecute {
            id,
            preview: plan.preview_digest.context("preview digest missing")?,
            allow_fallback: false,
        })
        .await?;
        let until = tokio::time::Instant::now() + Duration::from_secs(60);
        loop {
            let Response::Plan { plan } = request(Method::Plan { id }).await? else {
                anyhow::bail!("execution receipt missing")
            };
            if plan.phase == PlanPhase::Finished {
                ensure!(
                    plan.outcome == Some(PlanOutcome::PartialFailure) && plan.counts.stale == 1,
                    "changed settings were not rejected: {plan:?}"
                );
                break;
            }
            ensure!(
                tokio::time::Instant::now() < until,
                "maintenance execution did not settle"
            );
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
        ensure!(
            publication().await? == token,
            "stale repair mutated publication"
        );
        kernel.configure_vectors(false)?;
        for operation in [
            RepairOperation::Verify,
            RepairOperation::Reconcile,
            RepairOperation::Rebuild,
        ] {
            if operation == RepairOperation::Reconcile {
                fs::write(
                    source.join("memo.md"),
                    "# Slate harbor\nUpdated slate harbor fixture.\n",
                )?;
            }
            let Response::RequestEpoch { namespace, epoch } = request(Method::RequestEpoch).await?
            else {
                anyhow::bail!("request epoch unavailable")
            };
            let Response::Plan { plan } = request(Method::PlanCreate {
                caller: airk_kernel::service_broker::new_instance_id()?,
                key: RequestKey {
                    namespace,
                    epoch,
                    nonce: airk_kernel::service_broker::new_instance_id()?,
                },
                request: RepairRequest {
                    selection: RepairSelection::Selected(vec![project.binding]),
                    operation,
                },
            })
            .await?
            else {
                anyhow::bail!("fresh repair plan unavailable")
            };
            let until = tokio::time::Instant::now() + Duration::from_secs(60);
            let preview = loop {
                let Response::Plan { plan: observed } =
                    request(Method::Plan { id: plan.id }).await?
                else {
                    anyhow::bail!("fresh preview unavailable")
                };
                if observed.phase == PlanPhase::Ready {
                    break observed
                        .preview_digest
                        .context("fresh preview digest missing")?;
                }
                ensure!(
                    tokio::time::Instant::now() < until,
                    "fresh preview did not settle"
                );
                tokio::time::sleep(Duration::from_millis(100)).await;
            };
            request(Method::PlanExecute {
                id: plan.id,
                preview,
                allow_fallback: false,
            })
            .await?;
            loop {
                let Response::Plan { plan: observed } =
                    request(Method::Plan { id: plan.id }).await?
                else {
                    anyhow::bail!("fresh repair receipt unavailable")
                };
                if observed.phase == PlanPhase::Finished {
                    ensure!(
                        observed.outcome == Some(PlanOutcome::Succeeded),
                        "approved {operation:?} failed: {observed:?}"
                    );
                    break;
                }
                ensure!(
                    tokio::time::Instant::now() < until,
                    "approved repair did not settle"
                );
                tokio::time::sleep(Duration::from_millis(100)).await;
            }
            let Response::PlanItems { page } = request(Method::PlanItems {
                id: plan.id,
                after: None,
                limit: 32,
            })
            .await?
            else {
                anyhow::bail!("project receipt unavailable")
            };
            ensure!(
                page.items.len() == 1
                    && page.items[0].availability == operation.availability()
                    && page.items[0]
                        .inspection
                        .as_ref()
                        .is_some_and(|observation| observation.snapshot.storage.is_some()),
                "repair preview omitted availability/storage observations"
            );
        }
        let updated = publication().await?;
        ensure!(
            updated.incarnation != token.incarnation,
            "approved rebuild did not replace the incarnation"
        );
        ensure!(
            fs::read_to_string(source.join("memo.md"))?
                == "# Slate harbor\nUpdated slate harbor fixture.\n",
            "maintenance changed source bytes"
        );
        request(Method::Shutdown).await?;
        Ok::<_, anyhow::Error>(())
    })?;
    ensure!(
        wait_exit(&mut children.0[1])?,
        "restarted service did not drain"
    );
    Ok(())
}

#[test]
fn manually_changed_extra_roots_cannot_capture_another_projects_private_data() -> Result<()> {
    use airk_core::service::{
        ControlMethod as Method, ControlResponse as Response, JobKind, JobOutcome, RequestKey,
    };
    let owner = tempfile::tempdir()?;
    let runtime = common::runtime_control(owner.path(), "runtime")?;
    let source = owner.path().join("source");
    let other_source = owner.path().join("other-source");
    let data = owner.path().join("data");
    let other_data = owner.path().join("other-data");
    for directory in [&source, &other_source, &data, &other_data] {
        fs::create_dir(directory)?;
    }
    fs::write(
        source.join("memo.md"),
        "# Amber harbor\nPublic amber harbor fixture.\n",
    )?;
    fs::write(
        other_data.join("private.md"),
        "Confidential fictional radish blueprint.\n",
    )?;
    let project = airk_kernel::service_projects::registration(&source, &data, "public")?;
    let other = airk_kernel::service_projects::registration(&other_source, &other_data, "other")?;
    bind_fixture_data(&runtime, &data)?;
    let kernel =
        airk_kernel::Kernel::open_service_collection(&source, Some(data.clone()), "public")?;
    kernel.configure_vectors(false)?;
    kernel.index()?;
    let token = kernel
        .status()?
        .publication
        .context("initial publication missing")?
        .token;
    // Directly prepare a pending configuration, as if it had been changed outside
    // the native management boundary. It must still be checked before capture.
    kernel.add_root("private", &other_data)?;
    let mut children = Children(vec![start(&runtime)?]);
    wait_ready(&runtime)?;
    tokio::runtime::Runtime::new()?.block_on(async {
        let request = |method| crate::common::registry::request(&runtime, method);
        for registered in [project.clone(), other] {
            ensure!(matches!(request(Method::Register { project: registered }).await?, Response::Registered { .. }), "registration failed");
        }
        let Response::RequestEpoch { namespace, epoch } = request(Method::RequestEpoch).await? else { anyhow::bail!("epoch missing") };
        let Response::Job { job } = request(Method::Enqueue { project: project.binding,
            caller: airk_kernel::service_broker::new_instance_id()?,
            key: RequestKey { namespace, epoch, nonce: airk_kernel::service_broker::new_instance_id()? }, kind: JobKind::Index }).await?
            else { anyhow::bail!("durable job missing") };
        let until = tokio::time::Instant::now() + Duration::from_secs(30);
        loop {
            let Response::Job { job: observed } = request(Method::Job { id: job.id }).await? else { anyhow::bail!("receipt missing") };
            if let Some(outcome) = observed.outcome {
                ensure!(matches!(outcome, JobOutcome::Failed { code } if code == "protected_source_boundary"), "unsafe extra root was not refused before capture");
                break;
            }
            ensure!(tokio::time::Instant::now() < until, "source preflight did not settle");
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        let selected = kernel.refresh_service_snapshot()?;
        ensure!(selected.status()?.publication.context("retained publication missing")?.token == token, "unsafe root changed publication");
        let query = airk_core::SearchQuery { text: "radish blueprint".into(), path_prefix: None, limit: 5, max_bytes: 4096 };
        ensure!(selected.search(&query)?.hits.is_empty(), "private data entered retained evidence");
        ensure!(fs::read_to_string(other_data.join("private.md"))? == "Confidential fictional radish blueprint.\n", "private fixture changed");
        request(Method::Shutdown).await?;
        Ok::<_, anyhow::Error>(())
    })?;
    ensure!(wait_exit(&mut children.0[0])?, "service did not drain");
    Ok(())
}

#[test]
fn unavailable_source_ancestor_keeps_retained_evidence_and_cancelable_typed_recovery() -> Result<()>
{
    use airk_core::service::{
        ControlMethod as Method, ControlResponse as Response, JobKind, JobOutcome, RequestKey,
    };
    let owner = tempfile::tempdir()?;
    let runtime = common::runtime_control(owner.path(), "runtime")?;
    let source_parent = owner.path().join("source-volume");
    fs::create_dir(&source_parent)?;
    let source = source_parent.join("source");
    let data = owner.path().join("data");
    fs::create_dir(&source)?;
    fs::create_dir(&data)?;
    fs::write(
        source.join("memo.md"),
        "# Copper harbor\nRetained copper harbor fixture.\n",
    )?;
    let project = airk_kernel::service_projects::registration(&source, &data, "missing-source")?;
    bind_fixture_data(&runtime, &data)?;
    let kernel =
        airk_kernel::Kernel::open_service_collection(&source, Some(data), "missing-source")?;
    kernel.configure_vectors(false)?;
    kernel.index()?;
    let token = kernel
        .status()?
        .publication
        .context("initial publication missing")?
        .token;
    let mut children = Children(vec![start(&runtime)?]);
    wait_ready(&runtime)?;
    tokio::runtime::Runtime::new()?.block_on(async {
        let request = |method| crate::common::registry::request(&runtime, method);
        ensure!(
            matches!(
                request(Method::Register {
                    project: project.clone()
                })
                .await?,
                Response::Registered { .. }
            ),
            "registration failed"
        );
        let moved = owner.path().join("temporarily offline");
        // Simulate an unavailable volume/ancestor, not a confirmed deleted leaf
        // whose accessible parent authorizes automatic project removal.
        fs::rename(&source_parent, &moved)?;
        // The raw predecessor registration has a worker but no reviewed folder.
        // Its private status reports the same publication the current Store reader pins.
        let retained = || -> Result<()> {
            let selected = kernel.refresh_service_snapshot()?;
            let found = selected.search(&airk_core::SearchQuery {
                text: "copper harbor".into(),path_prefix:None, limit:5,max_bytes:4096,
            })?;
            let [hit] = found.hits.as_slice() else { anyhow::bail!("retained memo was lost: {found:?}") };
            assert_eq!(hit.citation.path, "memo.md");
            assert_eq!(found.publication.context("retained publication")?.token, token);
            Ok(())
        };
        let status = || async {
            let mut connection = airk_cli::project_client::Connection::connect(
                &runtime, project.binding,
            ).await?;
            common::native::body(&connection.call("airk_status".into(), Default::default()).await?)
        };
        retained()?;
        let stable_until = tokio::time::Instant::now() + Duration::from_secs(10);
        loop {
            let sampled = status().await?;
            assert_eq!(sampled["schema"], "airk.index.status/3");
            assert_eq!(sampled["publication"]["token"], token.to_string());
            if sampled["freshness"]["reason"] == "unwatched" { break; }
            ensure!(tokio::time::Instant::now() < stable_until, "worker freshness was not forwarded: {sampled}");
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        let independent = status().await?;
        assert_eq!(independent["freshness"]["reason"], "unwatched");
        assert_eq!(independent["publication"]["token"], token.to_string());
        let Response::RequestEpoch { namespace, epoch } = request(Method::RequestEpoch).await?
        else {
            anyhow::bail!("request epoch missing")
        };
        let Response::Job { job } = request(Method::Enqueue {
            project: project.binding,
            caller: airk_kernel::service_broker::new_instance_id()?,
            key: RequestKey {
                namespace,
                epoch,
                nonce: airk_kernel::service_broker::new_instance_id()?,
            },
            kind: JobKind::Index,
        })
        .await?
        else {
            anyhow::bail!("index request was not durably accepted")
        };
        let until = tokio::time::Instant::now() + Duration::from_secs(30);
        loop {
            let registry = airk_store::service::registry::ServiceRegistry::open_saved(&runtime)?;
            if registry.recovery_observations(project.binding)?.iter().any(|recovery|
                recovery.job == Some(job.id) && recovery.reason == "source_unavailable" && recovery.state == "waiting") {
                // Read after observing recovery: a receipt sampled before the
                // atomic defer transaction may legitimately still say Running.
                let Response::Job { job: observed } = request(Method::Job { id: job.id }).await? else {
                    anyhow::bail!("job receipt missing")
                };
                ensure!(observed.state == airk_core::service::JobState::Pending && observed.outcome.is_none(),
                    "missing source must wait without losing the accepted request");
                let sampled = status().await?;
                assert_eq!(sampled["publication"]["token"], token.to_string());
                retained()?;
                break;
            }
            ensure!(tokio::time::Instant::now() < until, "missing-root job did not enter typed recovery");
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        request(Method::Pause { project: project.binding, paused: true }).await?;
        request(Method::CancelPending { id: job.id }).await?;
        let mut cursor = None;
        let mut found_failure = false;
        loop {
            let Response::Events { page } = request(Method::Events {
                project: Some(project.binding),
                cursor,
                limit: 1,
            })
            .await?
            else {
                anyhow::bail!("durable event page unavailable")
            };
            ensure!(
                page.events.len() <= 1 && serde_json::to_vec(&page)?.len() <= 48 * 1024,
                "event response exceeded requested bounds"
            );
            for event in &page.events {
                ensure!(
                    event.project == project.binding,
                    "foreign event entered project page"
                );
                if event.job == Some(job.id) && event.kind == airk_core::service_events::EventKind::JobCanceled
                {
                    found_failure = true;
                }
            }
            cursor = page.next;
            if cursor.is_none() {
                break;
            }
        }
        ensure!(
            found_failure,
            "canceling recovery lost its content-free durable event"
        );
        ensure!(matches!(request(Method::Events { project: Some(project.binding),cursor:None,limit:0 }).await?,
            Response::Failure { code } if code=="invalid_event_page_limit"),"event page rejection lost its typed reason");
        let Response::Job {job:inspection}=request(Method::Enqueue {
            project:project.binding, caller:airk_kernel::service_broker::new_instance_id()?,
            key:RequestKey {namespace,epoch,nonce:airk_kernel::service_broker::new_instance_id()?},
            kind:JobKind::Inspect,
        }).await? else { anyhow::bail!("read-only inspection was not accepted") };
        let until=tokio::time::Instant::now()+Duration::from_secs(30);
        loop {
            let Response::Job {job:observed}=request(Method::Job{id:inspection.id}).await? else {anyhow::bail!("inspection receipt missing")};
            if let Some(outcome)=observed.outcome {
                ensure!(matches!(outcome,JobOutcome::Succeeded{revision:Some(found)} if found==token),
                    "missing-source inspection did not preserve its exact readable revision");
                break;
            }
            ensure!(tokio::time::Instant::now()<until,"paused-project inspection did not settle");
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        let Response::Inspection {observation:Some(observation),cached:true,..}=request(Method::Inspection{project:project.binding}).await?
            else {anyhow::bail!("cached inspection unavailable")};
        ensure!(observation.snapshot.publication==Some(token)
            && observation.snapshot.source_state==airk_core::service_inspection::SourceState::Unavailable,
            "source availability was confused with retained index availability");
        let Response::Registered {project:paused}=request(Method::Pause{project:project.binding,paused:true}).await?
            else {anyhow::bail!("project state unavailable")};
        ensure!(paused.paused,"inspection resumed paused source work");
        ensure!(!serde_json::to_string(&observation.snapshot)?.contains("memo.md"),"inspection retained source payload");
        ensure!(
            kernel
                .status()?
                .publication
                .context("retained publication missing")?
                .token
                == token,
            "missing-root scan changed retained evidence"
        );
        ensure!(
            fs::read_to_string(moved.join("source/memo.md"))?
                == "# Copper harbor\nRetained copper harbor fixture.\n",
            "source bytes changed"
        );
        request(Method::Shutdown).await?;
        Ok::<_, anyhow::Error>(())
    })?;
    ensure!(wait_exit(&mut children.0[0])?, "service failed to drain");
    Ok(())
}

#[test]
fn service_watcher_owns_nested_changes_pause_and_restart_without_editor_events() -> Result<()> {
    use airk_core::service::{ControlMethod as Method, ControlResponse as Response};
    let owner = tempfile::tempdir()?;
    let source = owner.path().join("source");
    let data = owner.path().join("state");
    fs::create_dir_all(source.join("nested"))?;
    fs::create_dir(&data)?;
    let file = source.join("nested/original.txt");
    fs::write(&file, b"Initial native watcher fixture.\n")?;
    let project = airk_kernel::service_projects::registration(&source, &data, "watch-fixture")?;
    let service = qualified_process_fixture(&source, &data, "watch-fixture")?;
    let selection = service.reviewed_scope();
    let root = service.control.clone();
    let mut children = Children(vec![start_qualified(&service)?]);
    wait_ready(&root)?;
    tokio::runtime::Runtime::new()?.block_on(async {
        let request = |method| crate::common::registry::request(&root, method);
        ensure!(
            matches!(
                request(Method::Register {
                    project: project.clone()
                })
                .await?,
                Response::Registered { .. }
            ),
            "watch registration failed"
        );
        ensure!(
            matches!(
                request(Method::ConfigureWatch {
                    project: project.binding,
                    enabled: true
                })
                .await?,
                Response::Watch { .. }
            ),
            "watch configuration failed"
        );
        let until = tokio::time::Instant::now() + Duration::from_secs(60);
        let baseline = loop {
            if let Response::Watch { observation, .. } = request(Method::Watch {
                project: project.binding,
            })
            .await?
                && observation.backend == airk_core::service_watch::WatchBackend::Native
                && observation.completed_revision > 0
                && observation.completed_revision == observation.requested_revision
            {
                break observation.completed_revision;
            }
            ensure!(
                tokio::time::Instant::now() < until,
                "initial automatic reconciliation/native watch did not become current: {}",
                serde_json::to_string(
                    &request(Method::Console {
                        after: None,
                        revision: None,
                        limit: 1
                    })
                    .await?
                )?
            );
            tokio::time::sleep(Duration::from_millis(100)).await;
        };
        let Response::SourceStatus {
            available: true,
            process_id: Some(_),
            watched_directories: Some(directories),
            ..
        } = request(Method::SourceStatus).await?
        else {
            anyhow::bail!("source process was not independently supervised");
        };
        ensure!(
            (2..=512).contains(&directories),
            "nested directory watch count is invalid"
        );
        request(Method::Pause {
            project: project.binding,
            paused: true,
        })
        .await?;
        let changed = b"Paused saved source contains a copper lighthouse.\n";
        fs::write(&file, changed)?;
        let until = tokio::time::Instant::now() + Duration::from_secs(20);
        let desired = loop {
            if let Response::Watch { observation, .. } = request(Method::Watch {
                project: project.binding,
            })
            .await?
                && observation.requested_revision > baseline
            {
                ensure!(
                    observation.completed_revision == baseline,
                    "paused source work was claimed"
                );
                break observation.requested_revision;
            }
            ensure!(
                tokio::time::Instant::now() < until,
                "nested change was not retained while paused"
            );
            tokio::time::sleep(Duration::from_millis(100)).await;
        };
        request(Method::Pause {
            project: project.binding,
            paused: false,
        })
        .await?;
        let until = tokio::time::Instant::now() + Duration::from_secs(30);
        loop {
            if let Response::Watch { observation, .. } = request(Method::Watch {
                project: project.binding,
            })
            .await?
                && observation.completed_revision >= desired
                && observation.completed_revision == observation.requested_revision
            {
                break;
            }
            ensure!(
                tokio::time::Instant::now() < until,
                "resumed native source work did not settle"
            );
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
        let mut connection = connect_qualified(&root, project.binding, &selection).await?;
        let evidence = connection
            .read_retry(
                "search".into(),
                serde_json::json!({"query":"copper lighthouse","max_bytes":16384})
                    .as_object()
                    .unwrap()
                    .clone(),
            )
            .await?;
        ensure!(
            evidence.to_string().contains("original.txt"),
            "native watch lost direct lexical citations"
        );
        ensure!(
            fs::read(&file)? == changed,
            "native watcher changed source bytes"
        );
        request(Method::Shutdown).await?;
        Ok::<_, anyhow::Error>(())
    })?;
    ensure!(
        wait_exit(&mut children.0[0])?,
        "service watcher did not drain"
    );
    drop(airk_store::service::SourceWatchLease::acquire(&root)?);
    let offline = b"Saved while the service was stopped: lavender signal.\n";
    fs::write(&file, offline)?;
    children.0.push(start_qualified(&service)?);
    wait_ready(&root)?;
    tokio::runtime::Runtime::new()?.block_on(async {
        let until = tokio::time::Instant::now() + Duration::from_secs(60);
        loop {
            let mut connection = connect_qualified(&root, project.binding, &selection).await?;
            let evidence = connection
                .read_retry(
                    "search".into(),
                    serde_json::json!({"query":"lavender signal","max_bytes":16384})
                        .as_object()
                        .unwrap()
                        .clone(),
                )
                .await?;
            if evidence.to_string().contains("original.txt") {
                break;
            }
            ensure!(
                tokio::time::Instant::now() < until,
                "restart did not reconcile changes saved without an editor"
            );
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
        crate::common::registry::request(&root, Method::Shutdown).await?;
        Ok::<_, anyhow::Error>(())
    })?;
    ensure!(
        wait_exit(children.0.last_mut().unwrap())?,
        "restarted watcher did not drain"
    );
    ensure!(fs::read(file)? == offline, "restart changed source bytes");
    finish_qualified_process_fixture(&service)?;
    Ok(())
}
#[test]
fn over_budget_document_stays_bounded_across_service_restart() -> Result<()> {
    use airk_core::service::{ControlMethod as Method, ControlResponse as Response};
    let owner = tempfile::tempdir()?;
    let source = owner.path().join("source");
    let data = owner.path().join("state");
    fs::create_dir_all(&source)?;
    fs::create_dir(&data)?;
    let attributes = (0..1025)
        .map(|index| format!(" a{index}=\"v\""))
        .collect::<String>();
    fs::write(
        source.join("wide.svg"),
        format!("<svg{attributes}><title>wide</title></svg>"),
    )?;
    let notes = source.join("notes.md");
    fs::write(&notes, "# Zircon harbor\nZircon harbor notes.\n")?;
    // Decision 186 spreads the first automatic check after a start across two
    // minutes. This collection's 8.913-second delay fits the existing deadline
    // while each start still takes the real automatic recovery path.
    let collection = "budget-restart";
    let project = airk_kernel::service_projects::registration(&source, &data, collection)?;
    let service = qualified_process_fixture(&source, &data, collection)?;
    let selection = service.reviewed_scope();
    let root = service.control.clone();
    // Settled automatic work must find `term` while the unchanged over-budget file
    // remains, and no job may stall or rely on the watchdog.
    async fn settle(
        root: &Path,
        project: &airk_core::service::ProjectRegistration,
        selection: &common::ReviewedScope,
        term: &str,
    ) -> Result<()> {
        let until = tokio::time::Instant::now() + Duration::from_secs(90);
        loop {
            let watch = crate::common::registry::request(
                root,
                Method::Watch {
                    project: project.binding,
                },
            )
            .await?;
            let settled = matches!(&watch, Response::Watch { observation, .. }
                if observation.completed_revision > 0
                    && observation.completed_revision == observation.requested_revision);
            if settled {
                let mut connection = connect_qualified(root, project.binding, selection).await?;
                let evidence = connection
                    .read_retry(
                        "search".into(),
                        serde_json::json!({"query": term, "max_bytes": 16384})
                            .as_object()
                            .unwrap()
                            .clone(),
                    )
                    .await?;
                if evidence.to_string().contains("notes.md") {
                    break;
                }
            }
            ensure!(
                tokio::time::Instant::now() < until,
                "automatic work did not settle around the over-budget document"
            );
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
        let console = crate::common::registry::request(
            root,
            Method::Console {
                after: None,
                revision: None,
                limit: 64,
            },
        )
        .await?;
        ensure!(
            !serde_json::to_string(&console)?.contains("work_stalled"),
            "over-budget extraction reached the stall watchdog"
        );
        Ok(())
    }
    let mut children = Children(vec![start_qualified(&service)?]);
    wait_ready(&root)?;
    tokio::runtime::Runtime::new()?.block_on(async {
        let request = |method| crate::common::registry::request(&root, method);
        ensure!(
            matches!(
                request(Method::Register {
                    project: project.clone()
                })
                .await?,
                Response::Registered { .. }
            ),
            "budget fixture registration failed"
        );
        ensure!(
            matches!(
                request(Method::ConfigureWatch {
                    project: project.binding,
                    enabled: true
                })
                .await?,
                Response::Watch { .. }
            ),
            "budget fixture watch configuration failed"
        );
        settle(&root, &project, &selection, "zircon harbor").await?;
        request(Method::Shutdown).await?;
        Ok::<_, anyhow::Error>(())
    })?;
    ensure!(wait_exit(&mut children.0[0])?, "service did not drain");
    drop(airk_store::service::SourceWatchLease::acquire(&root)?);
    fs::write(&notes, "# Zircon harbor\nRestarted garnet beacon.\n")?;
    children.0.push(start_qualified(&service)?);
    wait_ready(&root)?;
    tokio::runtime::Runtime::new()?.block_on(async {
        settle(&root, &project, &selection, "garnet beacon").await?;
        crate::common::registry::request(&root, Method::Shutdown).await?;
        Ok::<_, anyhow::Error>(())
    })?;
    ensure!(
        wait_exit(children.0.last_mut().unwrap())?,
        "restarted service did not drain"
    );
    finish_qualified_process_fixture(&service)?;
    Ok(())
}

impl Drop for Children {
    fn drop(&mut self) {
        for child in &mut self.0 {
            let _ = child.kill();
            let _ = child.wait();
        }
    }
}

fn command() -> Command {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        let mut command = Command::new(env!("CARGO_BIN_EXE_airksvc"));
        command.creation_flags(0x08000000);
        command
    }
    #[cfg(not(windows))]
    {
        Command::new(env!("CARGO_BIN_EXE_airksvc"))
    }
}

fn start(root: &Path) -> Result<Child> {
    start_command(root, command())
}

fn start_command(root: &Path, mut process: Command) -> Result<Child> {
    static SEQUENCE: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let sequence = SEQUENCE.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let log = root
        .parent()
        .context("fixture parent missing")?
        .join(format!("service-child-{sequence}.stderr"));
    let log = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(log)?;
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        process.creation_flags(0x08000000);
    }
    common::configure_runtime_child(&mut process, root)?;
    // The private foreground service role (split Phase 4; was `airk serve`).
    Ok(process
        .args(["__airk_role", "service-foreground", "--runtime-dir"])
        .arg(root)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(log)
        .spawn()?)
}

fn require_request_epoch(
    response: airk_core::service::ControlResponse,
    phase: &str,
) -> Result<(airk_core::identity::Incarnation, u64)> {
    match response {
        airk_core::service::ControlResponse::RequestEpoch { namespace, epoch } => {
            Ok((namespace, epoch))
        }
        unexpected => anyhow::bail!(
            "{phase}: unexpected RequestEpoch reply: {}",
            serde_json::to_string(&unexpected)?
        ),
    }
}

/// Observe this test's actual metadata precondition before submitting its one
/// RequestEpoch mutation. Health and checkpoint release do not synchronize an
/// already-entered frozen metadata receive. Only the read-only Projects probe
/// repeats, and only after its known unexecuted checkpoint refusal.
async fn observe_metadata_projects<F, Fut>(
    deadline: tokio::time::Instant,
    phase: &str,
    mut observe: F,
) -> Result<()>
where
    F: FnMut() -> Fut,
    Fut: std::future::Future<Output = Result<airk_core::service::ControlResponse>>,
{
    use airk_core::service::ControlResponse;
    let mut last_reply = Value::Null;
    loop {
        ensure!(
            tokio::time::Instant::now() < deadline,
            "{phase}: metadata Projects readiness deadline; last_reply={last_reply}"
        );
        let reply = tokio::time::timeout_at(deadline, observe())
            .await
            .with_context(|| {
                format!("{phase}: metadata Projects readiness deadline; last_reply={last_reply}")
            })?
            .with_context(|| {
                format!("{phase}: metadata Projects observation failed; last_reply={last_reply}")
            })?;
        match reply {
            ControlResponse::Projects { ref page } => {
                ensure!(
                    page.projects.len() <= 1 && (page.after.is_none() || !page.projects.is_empty()),
                    "{phase}: invalid one-item Projects readiness page: {}",
                    serde_json::to_string(&reply)?
                );
                return Ok(());
            }
            ControlResponse::Failure { ref code } if code == "runtime_upgrade_in_progress" => {
                last_reply = serde_json::to_value(reply)?;
            }
            unexpected => anyhow::bail!(
                "{phase}: unexpected Projects readiness reply: {}",
                serde_json::to_string(&unexpected)?
            ),
        }
        tokio::task::yield_now().await;
    }
}

#[tokio::test(start_paused = true)]
async fn metadata_readiness_observer_repeats_only_known_unexecuted_projects_refusal() -> Result<()>
{
    use airk_core::service::{ControlResponse, ProjectPage};
    let mut calls = 0;
    observe_metadata_projects(
        tokio::time::Instant::now() + Duration::from_secs(5),
        "post-release",
        || {
            calls += 1;
            std::future::ready(Ok(if calls == 1 {
                ControlResponse::Failure {
                    code: "runtime_upgrade_in_progress".into(),
                }
            } else {
                ControlResponse::Projects {
                    page: ProjectPage {
                        revision: 1,
                        projects: Vec::new(),
                        after: None,
                    },
                }
            }))
        },
    )
    .await?;
    assert_eq!(calls, 2);
    for code in [
        "registry_response_unknown_retry_with_key",
        "registry_unavailable",
        "service_instance_changed",
        "registry_busy",
    ] {
        calls = 0;
        let error = observe_metadata_projects(
            tokio::time::Instant::now() + Duration::from_secs(5),
            "post-release",
            || {
                calls += 1;
                std::future::ready(Ok(ControlResponse::Failure { code: code.into() }))
            },
        )
        .await
        .err()
        .context("unclassified reply must stop readiness observation")?;
        assert_eq!(calls, 1);
        assert!(
            error
                .to_string()
                .contains(&format!("{{\"status\":\"failure\",\"code\":\"{code}\"}}")),
            "{error:#}"
        );
        assert!(error.to_string().contains("post-release"));
    }
    calls = 0;
    let error = observe_metadata_projects(
        tokio::time::Instant::now() + Duration::from_secs(5),
        "post-release",
        || {
            calls += 1;
            std::future::ready(Err(anyhow::anyhow!("unknown transport outcome")))
        },
    )
    .await
    .err()
    .context("unknown transport outcome must stop observation")?;
    assert_eq!(calls, 1);
    assert!(format!("{error:#}").contains("unknown transport outcome"));
    assert!(error.to_string().contains("post-release"));
    Ok(())
}

#[tokio::test(start_paused = true)]
async fn metadata_readiness_deadline_and_epoch_failure_keep_complete_phase_observations()
-> Result<()> {
    use airk_core::service::ControlResponse;
    let mut calls = 0;
    let error = observe_metadata_projects(
        tokio::time::Instant::now() + Duration::from_secs(5),
        "post-release",
        || {
            calls += 1;
            let advance = Duration::from_millis(if calls == 1 { 4999 } else { 1 });
            async move {
                tokio::time::advance(advance).await;
                Ok(ControlResponse::Failure {
                    code: "runtime_upgrade_in_progress".into(),
                })
            }
        },
    )
    .await
    .err()
    .context("expired readiness must preserve its pending reply")?;
    assert!(
        calls <= 2,
        "no observation may be submitted after its original deadline"
    );
    assert!(error.to_string().contains("post-release"));
    assert!(
        error.to_string().contains("runtime_upgrade_in_progress"),
        "{error:#}"
    );
    let error = require_request_epoch(
        ControlResponse::Failure {
            code: "runtime_upgrade_in_progress".into(),
        },
        "after Projects readiness",
    )
    .err()
    .context("unexpected epoch reply must be retained")?;
    assert_eq!(
        error.to_string(),
        "after Projects readiness: unexpected RequestEpoch reply: {\"status\":\"failure\",\"code\":\"runtime_upgrade_in_progress\"}"
    );
    Ok(())
}

// Process-lifecycle campaigns still own real child handles, while fresh model
// publication uses the same approved catalog/storage setup as installed users.
fn qualified_process_fixture(
    source: &Path,
    data: &Path,
    label: &str,
) -> Result<std::sync::Arc<common::Service>> {
    let service = common::Service::reviewed(source, data, label);
    service.settle_reviewed_index(Instant::now() + Duration::from_secs(90))?;
    stop_qualified_bootstrap(&service)?;
    Ok(service)
}

/// U105: an open read of the fixture's Index through the service pipe,
/// the path HTTPS MCP also takes. Direct worker
/// connections are not a client entry point under an activated catalog.
async fn connect_qualified(
    root: &Path,
    _project: airk_core::service::ProjectBinding,
    selection: &common::ReviewedScope,
) -> Result<std::sync::Arc<common::pipe::PipeTools>> {
    Ok(common::pipe::PipeTools::open(root, selection.index_id))
}

#[cfg(all(windows, debug_assertions, feature = "test-i4-fixture"))]
fn stop_qualified_bootstrap(service: &common::Service) -> Result<()> {
    service.shutdown_reviewed()
}

#[cfg(not(all(windows, debug_assertions, feature = "test-i4-fixture")))]
fn stop_qualified_bootstrap(service: &common::Service) -> Result<()> {
    let response = service.request_until(
        airk_core::service::ControlMethod::Shutdown,
        Instant::now() + Duration::from_secs(5),
    )?;
    ensure!(
        matches!(response, airk_core::service::ControlResponse::Stopping),
        "qualified bootstrap did not acknowledge shutdown"
    );
    let until = Instant::now() + Duration::from_secs(30);
    loop {
        if let Ok(lease) = airk_store::service::ServiceLease::acquire(&service.control) {
            drop(lease);
            break;
        }
        ensure!(
            Instant::now() < until,
            "qualified bootstrap retained native ownership"
        );
        std::thread::sleep(Duration::from_millis(25));
    }
    Ok(())
}

fn storage_fingerprints(
    root: &Path,
) -> Result<std::collections::BTreeMap<std::path::PathBuf, String>> {
    fn advisory(path: &Path) -> bool {
        let parts = path.iter().map(|value| value.to_str()).collect::<Vec<_>>();
        matches!(
            parts.as_slice(),
            [Some("service-data-1.4.lock" | ".lifecycle-1.4.lock")]
                | [Some(".quota-1.4"), Some("ledger.lock")]
                | [
                    Some("collections-1.4"),
                    Some(_),
                    Some("manifest.lock" | "replacement.lock")
                ]
        ) || matches!(
            parts.as_slice(),
            [
                Some("collections-1.4"),
                Some(".writer-locks" | ".reader-locks" | ".current-gates"),
                ..
            ]
        ) || matches!(
            // A caller holding the service lease OS-locks this advisory file,
            // wherever the fingerprinted root places its control directory.
            parts.as_slice(),
            [.., Some("control"), Some("instance-1.4.lock")]
        )
    }
    fn collect(
        root: &Path,
        path: &Path,
        out: &mut std::collections::BTreeMap<std::path::PathBuf, String>,
    ) -> Result<()> {
        for entry in fs::read_dir(path)? {
            let entry = entry?;
            let kind = entry.file_type()?;
            let relative = entry.path().strip_prefix(root)?.to_owned();
            if kind.is_dir() {
                out.insert(relative, "directory".into());
                collect(root, &entry.path(), out)?;
            } else {
                ensure!(
                    kind.is_file(),
                    "qualified storage contains redirected entry"
                );
                // Native advisory bytes are OS-locked on Windows. Compare their
                // exact inventory/type/length; hash all durable index/owner bytes.
                let fingerprint = if advisory(&relative) {
                    format!("native-advisory:{}", entry.metadata()?.len())
                } else {
                    airk_cli::runtime_pair::digest_file(&entry.path()).with_context(|| {
                        format!(
                            "fingerprint durable qualified storage {}",
                            relative.display()
                        )
                    })?
                };
                out.insert(relative, fingerprint);
            }
        }
        Ok(())
    }
    let mut out = std::collections::BTreeMap::new();
    collect(root, root, &mut out)?;
    Ok(out)
}

fn cold_project_idle(
    service: &common::Service,
    project: airk_core::service::ProjectBinding,
    paused: bool,
    until: Instant,
) -> Result<bool> {
    use airk_core::service::{ControlMethod as Method, ControlResponse as Response, JobState};
    let progress = service.request_until(Method::Progress { project }, until)?;
    let Response::Progress {
        project: seen,
        pending_job,
        queued_jobs,
        queue_truncated,
        project_paused,
        observation,
        ..
    } = &progress
    else {
        anyhow::bail!(
            "cold project progress unavailable: {}",
            serde_json::to_string(&progress)?
        );
    };
    ensure!(*seen==project && pending_job.as_ref().is_none_or(|job|job.project==project)
        && queued_jobs.iter().all(|job|job.project==project)
        && observation.as_ref().is_none_or(|value|value.worker.project==project && value.job.project==project),"cold project progress crossed identity");
    let watch = service.request_until(Method::Watch { project }, until)?;
    let Response::Watch {
        project: seen,
        observation: watch,
    } = watch
    else {
        anyhow::bail!(
            "cold project watch unavailable: {}",
            serde_json::to_string(&watch)?
        );
    };
    ensure!(seen == project, "cold project watch crossed identity");
    watch.validate()?;
    ensure!(
        watch.failure.is_none() && !watch.automatic_retries_exhausted,
        "cold project watch failed: {watch:?}"
    );
    let quiet = pending_job.is_none()
        && queued_jobs.is_empty()
        && *queue_truncated == Some(false)
        && *project_paused == Some(paused)
        && watch.completed_revision == watch.requested_revision
        && observation
            .as_ref()
            .is_none_or(|value| !matches!(value.job.state, JobState::Pending | JobState::Running));
    if !quiet {
        return Ok(false);
    }

    // A job can leave the pending queue before the worker publishes its first
    // progress sample. An interrupted running job needs a recovery worker at
    // startup even when the project is paused.
    use airk_core::service_events::EventKind;
    let mut cursor = None;
    let mut unsettled = std::collections::BTreeSet::new();
    loop {
        let events = service.request_until(
            Method::Events {
                project: Some(project),
                cursor,
                limit: 32,
            },
            until,
        )?;
        let Response::Events { page } = events else {
            anyhow::bail!(
                "cold project job history unavailable: {}",
                serde_json::to_string(&events)?
            );
        };
        ensure!(
            !page.retained_prefix_lost,
            "cold project job history was truncated"
        );
        for event in page.events {
            ensure!(
                event.project == project,
                "cold project job history crossed identity"
            );
            if let Some(job) = event.job {
                match event.kind {
                    EventKind::JobPending | EventKind::JobRunning => {
                        unsettled.insert(job);
                    }
                    EventKind::JobSucceeded | EventKind::JobFailed | EventKind::JobCanceled => {
                        unsettled.remove(&job);
                    }
                    _ => {}
                }
            }
        }
        cursor = page.next;
        if cursor.is_none() {
            return Ok(unsettled.is_empty());
        }
    }
}

fn pause_cold_projects(
    service: &common::Service,
    projects: &[airk_core::service::ProjectRegistration],
    until: Instant,
) -> Result<()> {
    use airk_core::service::{ControlMethod as Method, ControlResponse as Response};
    loop {
        let mut idle = true;
        for project in projects {
            idle &= cold_project_idle(service, project.binding, false, until)?;
        }
        if idle {
            for project in projects {
                let response = service.request_until(
                    Method::Pause {
                        project: project.binding,
                        paused: true,
                    },
                    until,
                )?;
                ensure!(
                    matches!(response,Response::Registered { project:saved } if saved.registration==*project && saved.paused),
                    "cold project pause refused/crossed identity"
                );
            }
            let mut pinned = true;
            for project in projects {
                pinned &= cold_project_idle(service, project.binding, true, until)?;
            }
            if pinned {
                return Ok(());
            }
            // Work accepted between idle and Pause still owns its original job.
            // Resume only these fixture projects so that work can actually drain.
            for project in projects {
                let response = service.request_until(
                    Method::Pause {
                        project: project.binding,
                        paused: false,
                    },
                    until,
                )?;
                ensure!(
                    matches!(response,Response::Registered { project:saved } if saved.registration==*project && !saved.paused),
                    "cold project resume refused/crossed identity"
                );
            }
        }
        ensure!(
            Instant::now() + Duration::from_millis(25) < until,
            "initial native project jobs did not drain before cold metadata test"
        );
        std::thread::sleep(Duration::from_millis(25));
    }
}

fn start_qualified(service: &common::Service) -> Result<Child> {
    let mut command = service.reviewed_program();
    let log = tempfile::NamedTempFile::new_in(
        service
            .control
            .parent()
            .context("qualified control parent missing")?,
    )?;
    let (_, path) = log.keep()?;
    command
        .args(["__airk_role", "service-foreground", "--runtime-dir"])
        .arg(&service.control);
    service.configure_reviewed_foreground(&mut command)?;
    Ok(command
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(fs::OpenOptions::new().append(true).open(path)?)
        .spawn()?)
}

// The I4 owner has already stopped and reaped its bootstrap child. Each
// process test observes its explicit replacement child's exit before cleanup.
#[cfg(all(windows, debug_assertions, feature = "test-i4-fixture"))]
fn finish_qualified_process_fixture(service: &common::Service) -> Result<()> {
    service.shutdown_reviewed()
}

// The managed installer fixture requires a canonical durable Stop receipt.
#[cfg(not(all(windows, debug_assertions, feature = "test-i4-fixture")))]
fn finish_qualified_process_fixture(service: &common::Service) -> Result<()> {
    let mut child = start_qualified(service)?;
    wait_ready(&service.control)?;
    let stopped = service.shutdown_reviewed();
    if stopped.is_err() {
        let _ = child.kill();
        let _ = child.wait();
    }
    stopped?;
    ensure!(
        wait_exit(&mut child)?,
        "qualified cleanup child did not drain"
    );
    Ok(())
}

fn control(root: &Path, action: &str) -> Result<Value> {
    let result = common::ctl::Ctl::new()
        .args(["service", action, "--runtime-dir"])
        .arg(root)
        .output()?;
    ensure!(
        result.status.success(),
        "service control failed: {}",
        String::from_utf8_lossy(&result.stderr)
    );
    Ok(serde_json::from_slice(&result.stdout)?)
}

fn wait_ready(root: &Path) -> Result<Value> {
    // Debug ELF images include large DWARF sections; full identity hashing is part of startup.
    let deadline = Instant::now() + Duration::from_secs(60);
    let client = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()?;
    loop {
        if let Ok(response) = client.block_on(crate::common::registry::request(
            root,
            airk_core::service::ControlMethod::Health,
        )) {
            return Ok(serde_json::to_value(response)?);
        }
        if Instant::now() >= deadline {
            use std::io::Read;
            let mut detail = String::new();
            for entry in fs::read_dir(root.parent().context("fixture parent missing")?)?.take(16) {
                let entry = entry?;
                if entry
                    .file_name()
                    .to_string_lossy()
                    .starts_with("service-child-")
                {
                    fs::File::open(entry.path())?
                        .take(4096)
                        .read_to_string(&mut detail)?;
                }
            }
            anyhow::bail!("native service failed to become ready: {detail}");
        }
        std::thread::sleep(Duration::from_millis(25));
    }
}

fn wait_exit(child: &mut Child) -> Result<bool> {
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        if let Some(status) = child.try_wait()? {
            return Ok(status.success());
        }
        ensure!(Instant::now() < deadline, "native service failed to drain");
        std::thread::sleep(Duration::from_millis(25));
    }
}

/// The user's choice, changed from the one that a new installation has.
fn keep_running(root: &Path, change: Option<(bool, bool)>) -> Result<bool> {
    Ok(keep_running_reply(root, change)?.0)
}

fn keep_running_reply(
    root: &Path,
    change: Option<(bool, bool)>,
) -> Result<(bool, Vec<airk_core::service_lifecycle::ServiceNeed>)> {
    use airk_core::{
        service::{ControlMethod, ControlResponse},
        service_lifecycle::KeepRunningChange,
    };
    let change = change.map(|(from, to)| KeepRunningChange { from, to });
    let reply = tokio::runtime::Runtime::new()?.block_on(crate::common::registry::request(
        root,
        ControlMethod::KeepRunning { change },
    ))?;
    let ControlResponse::KeepRunning {
        keep_running,
        needed_by,
    } = reply
    else {
        anyhow::bail!("keep running was not answered");
    };
    Ok((keep_running, needed_by))
}

/// What the two settings answers of the owner name as needs. They must agree.
fn named_needs(root: &Path) -> Result<Vec<airk_core::service_lifecycle::ServiceNeed>> {
    use airk_core::{
        service::{ControlMethod, ControlResponse},
        startup_settings::StartupRequest,
    };
    let (_, needed_by) = keep_running_reply(root, None)?;
    if !needed_by.is_empty() {
        return Ok(needed_by);
    }
    let reply = tokio::runtime::Runtime::new()?.block_on(crate::common::registry::request(
        root,
        ControlMethod::StartupSettings {
            request: StartupRequest::Status {},
        },
    ))?;
    match reply {
        ControlResponse::StartupSettings { settings } => Ok(settings.needed_by),
        reply => anyhow::bail!("no startup settings: {}", serde_json::to_string(&reply)?),
    }
}

/// Without a watched folder only the setting decides. A health or settings
/// request is no use of the service, and an open connection of an agent is one.
///
/// The limit here is much shorter than the real one, so an event that comes
/// back only every few seconds and restarts the time would not show at the end.
/// The settings answer comes from the same rule: it is read many times while
/// nothing uses the service, and must never name a need.
#[test]
fn the_service_ends_when_idle_only_after_keep_running_is_off() -> Result<()> {
    let owner = tempfile::tempdir()?;
    let root = common::runtime_control(owner.path(), "runtime")?;
    // Only a service with an index library opens its loopback address.
    drop(airk_host::catalog_test_fixture::authority_one(
        &root,
        airk_core::identity::Incarnation::from_bytes([0x61; 16]),
    )?);
    let mut foreground = command();
    common::configure_runtime_child(&mut foreground, &root)?;
    let child = foreground
        .args(["__airk_role", "service-foreground", "--runtime-dir"])
        .arg(&root)
        .args(["--idle-exit-seconds", "3"])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()?;
    let mut children = Children(vec![child]);
    wait_ready(&root)?;
    ensure!(
        keep_running(&root, None)?,
        "keep running is not the default"
    );
    let settled_until = Instant::now() + Duration::from_secs(30);
    while !named_needs(&root)?.is_empty() {
        ensure!(
            Instant::now() < settled_until,
            "the start of the service did not settle"
        );
        std::thread::sleep(Duration::from_millis(100));
    }
    let watched_until = Instant::now() + Duration::from_secs(5);
    let mut looks = 0;
    while Instant::now() < watched_until {
        ensure!(
            children.0[0].try_wait()?.is_none(),
            "the service ended although keep running is on"
        );
        let needed_by = named_needs(&root)?;
        ensure!(needed_by.is_empty(), "look {looks}: {needed_by:?}");
        looks += 1;
    }
    ensure!(looks >= 100, "only {looks} looks at an idle service");
    // The service publishes its address a moment after it answers natively.
    let runtime = tokio::runtime::Runtime::new()?;
    let published_until = Instant::now() + Duration::from_secs(30);
    let endpoint = loop {
        let method = airk_core::service::ControlMethod::AgentEndpoint {};
        match runtime.block_on(crate::common::registry::request(&root, method))? {
            airk_core::service::ControlResponse::AgentEndpoint { endpoint, .. } => break endpoint,
            reply => ensure!(
                Instant::now() < published_until,
                "no endpoint: {}",
                serde_json::to_string(&reply)?
            ),
        }
        std::thread::sleep(Duration::from_millis(100));
    };
    let agent = std::net::TcpStream::connect(("127.0.0.1", endpoint.url.port()))?;
    ensure!(!keep_running(&root, Some((true, false)))?);
    let connected_until = Instant::now() + Duration::from_secs(5);
    while Instant::now() < connected_until {
        ensure!(
            children.0[0].try_wait()?.is_none(),
            "the service ended under an open connection"
        );
        std::thread::sleep(Duration::from_millis(100));
    }
    let (_, needed_by) = keep_running_reply(&root, None)?;
    ensure!(
        needed_by == [airk_core::service_lifecycle::ServiceNeed::Connection],
        "{needed_by:?}"
    );
    drop(agent);
    let until = Instant::now() + Duration::from_secs(10);
    loop {
        let _ = control(&root, "health");
        let _ = named_needs(&root);
        if let Some(status) = children.0[0].try_wait()? {
            ensure!(status.success(), "idle service did not exit cleanly");
            break;
        }
        ensure!(
            Instant::now() < until,
            "health and settings requests prevented idle shutdown"
        );
        std::thread::sleep(Duration::from_millis(100));
    }
    ensure!(
        airk_store::service::ServiceLease::acquire(&root).is_ok(),
        "idle service retained ownership"
    );
    Ok(())
}

#[test]
fn enabled_background_watch_retains_idle_service_until_explicitly_disabled() -> Result<()> {
    use airk_core::service::{
        ControlMethod as Method, ControlResponse as Response, JobKind, JobOutcome, RequestKey,
    };
    let owner = tempfile::tempdir()?;
    let runtime = common::runtime_control(owner.path(), "runtime")?;
    let source = owner.path().join("source");
    let data = owner.path().join("state");
    fs::create_dir(&source)?;
    fs::create_dir(&data)?;
    let project = airk_kernel::service_projects::registration(&source, &data, "idle-watch")?;
    let mut foreground = command();
    common::configure_runtime_child(&mut foreground, &runtime)?;
    let child = foreground
        .args(["__airk_role", "service-foreground", "--runtime-dir"])
        .arg(&runtime)
        .args(["--idle-exit-seconds", "3"])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()?;
    let mut children = Children(vec![child]);
    wait_ready(&runtime)?;
    // With keep running on, the watcher would not be what holds the service.
    ensure!(!keep_running(&runtime, Some((true, false)))?);
    tokio::runtime::Runtime::new()?.block_on(async {
        let request = |method| crate::common::registry::request(&runtime, method);
        ensure!(
            matches!(
                request(Method::Register {
                    project: project.clone()
                })
                .await?,
                Response::Registered { .. }
            ),
            "registration failed"
        );
        // Pause prevents automatic indexing from accidentally keeping the process
        // alive. The watcher alone must retain ownership, even with no new events.
        request(Method::Pause {
            project: project.binding,
            paused: true,
        })
        .await?;
        // Registration alone has no authoritative root observation. Inspect is
        // admitted while paused and lets the native worker publish that metadata
        // without indexing source content or changing the pause preference.
        let Response::RequestEpoch { namespace, epoch } = request(Method::RequestEpoch).await?
        else {
            anyhow::bail!("inspection request epoch unavailable");
        };
        let Response::Job { job: inspection } = request(Method::Enqueue {
            project: project.binding,
            caller: airk_kernel::service_broker::new_instance_id()?,
            key: RequestKey {
                namespace,
                epoch,
                nonce: airk_kernel::service_broker::new_instance_id()?,
            },
            kind: JobKind::Inspect,
        })
        .await?
        else {
            anyhow::bail!("quiet-watcher inspection was not accepted");
        };
        let until = tokio::time::Instant::now() + Duration::from_secs(30);
        loop {
            let Response::Job { job } = request(Method::Job { id: inspection.id }).await? else {
                anyhow::bail!("quiet-watcher inspection receipt unavailable");
            };
            ensure!(
                job.project == project.binding && job.kind == JobKind::Inspect,
                "quiet-watcher inspection receipt changed identity"
            );
            if let Some(outcome) = &job.outcome {
                ensure!(
                    matches!(outcome, JobOutcome::Succeeded { .. }),
                    "quiet-watcher inspection failed: {job:?}"
                );
                break;
            }
            ensure!(
                tokio::time::Instant::now() < until,
                "quiet-watcher inspection did not settle: {job:?}"
            );
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        request(Method::ConfigureWatch {
            project: project.binding,
            enabled: true,
        })
        .await?;
        let until = tokio::time::Instant::now() + Duration::from_secs(20);
        loop {
            let source = request(Method::SourceStatus).await?;
            let worker = request(Method::Worker {
                project: project.binding,
            })
            .await?;
            let resources = request(Method::Resources).await?;
            let console = request(Method::Console {
                after: None,
                revision: None,
                limit: 1,
            })
            .await?;
            // Worker waits retain the last sampled job even after it completes.
            // Only this already-succeeded Inspect may remain as historical wait
            // metadata; the worker and all live jobs/grants must still be gone.
            // An ordinary worker may also attempt the optional helper at startup.
            // Its stopped, jobless global failure is retained history, not active
            // recovery work. Every other recovery observation prevents readiness.
            let ready = matches!(
                &source,
                Response::SourceStatus {
                    available: true,
                    projects: Some(1),
                    pending_events: Some(0),
                    ..
                }
            ) && matches!(&worker, Response::Worker {
                project: found, identity: None, restarting: false, waiting, ..
            } if *found == project.binding
                && waiting.as_ref().is_none_or(|wait| wait.job == inspection.id))
                && matches!(&resources, Response::Resources {
                    observation, configuration_error: false, ..
                } if observation.resident_workers == 0
                    && observation.running_jobs == 0
                    && observation.waiting_projects == 0
                    && observation.extraction_threads_reserved == 0
                    && observation.background_io_reserved_bytes_per_second == 0)
                && matches!(&console, Response::Console { page }
                    if page.after.is_none() && page.projects.len() == 1
                        && page.projects[0].project.registration.binding == project.binding
                        && page.projects[0].project.paused
                        && page.projects[0].pending_job.is_none()
                        && page.projects[0].pending_gate.is_none()
                        && page.projects[0].recovery.iter().all(|recovery|
                            recovery.reason == "helper_unavailable"
                                && recovery.state == "stopped"
                                && recovery.job.is_none())
                        && page.projects[0].failed_observations.is_empty()
                        && page.projects[0].watch.as_ref().is_some_and(|watch|
                            watch.configuration_observed && watch.enabled));
            if ready {
                break;
            }
            ensure!(
                tokio::time::Instant::now() < until,
                "quiet watcher or worker/grant drain did not become ready: {}",
                serde_json::to_string(&(source, worker, resources, console))?
            );
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
        // No clients remain connected, no work is claimed and no health/status
        // polling can explain survival beyond the configured idle grace.
        tokio::time::sleep(Duration::from_secs(5)).await;
        ensure!(
            children.0[0].try_wait()?.is_none(),
            "idle shutdown discarded enabled background monitoring"
        );
        request(Method::ConfigureWatch {
            project: project.binding,
            enabled: false,
        })
        .await?;
        let until = tokio::time::Instant::now() + Duration::from_secs(25);
        loop {
            if let Some(status) = children.0[0].try_wait()? {
                ensure!(status.success(), "disabled watcher did not drain cleanly");
                break;
            }
            ensure!(
                tokio::time::Instant::now() < until,
                "disabled background monitoring prevented idle exit"
            );
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
        Ok::<(), anyhow::Error>(())
    })?;
    ensure!(
        airk_store::service::ServiceLease::acquire(&runtime).is_ok(),
        "idle exit retained service ownership"
    );
    ensure!(
        airk_store::service::SourceWatchLease::acquire(&runtime).is_ok(),
        "idle exit retained watcher ownership"
    );
    Ok(())
}

fn probe_https_mcp(service: &common::Service) -> Result<()> {
    let health_instance = || -> Result<_> {
        let airk_core::service::ControlResponse::Health { observation } =
            common::rpc(&service.control, airk_core::service::ControlMethod::Health)
        else {
            anyhow::bail!("fixture service did not return Health");
        };
        Ok(observation.instance)
    };
    let original_instance = health_instance()?;
    let mut session = common::http::HttpMcpSession::start_configured(
        &service.control,
        &service.reviewed_scope().index_id.to_string(),
    )?;
    let initialized = session.request(1,"initialize", serde_json::json!({"protocolVersion":"2025-11-25","capabilities":{},"clientInfo":{"name":"airk-original-test","version":"1"}}))?;
    ensure!(
        initialized["result"]["serverInfo"]["name"] == "airk",
        "HTTPS initialization failed"
    );
    session.send(serde_json::json!({"jsonrpc":"2.0","method":"notifications/initialized"}))?;
    let listed = session.request(2, "tools/list", serde_json::json!({}))?;
    // What the service lists is what every transport lists.
    ensure!(
        listed["result"]["tools"] == serde_json::json!(airk_core::agent_tools::catalog()),
        "the HTTP catalog changed a schema or an annotation: {listed}"
    );
    let help = session.request(
        4,
        "tools/call",
        serde_json::json!({"name":"airk_help","arguments":{"topic":"map-change"}}),
    )?;
    let body: serde_json::Value = serde_json::from_str(
        help["result"]["content"][0]["text"]
            .as_str()
            .context("help text")?,
    )?;
    assert_ne!(help["result"]["isError"], true, "{help}");
    assert_eq!(help["result"]["structuredContent"], body);
    assert_eq!(body["topic"], "map-change");
    assert!(
        body["content"]
            .as_str()
            .is_some_and(|text| !text.is_empty()),
        "{body}"
    );
    let retired = session.request(
        5,
        "tools/call",
        serde_json::json!({"name":"search_passages","arguments":{"query":"cobalt harbor"}}),
    )?;
    common::http::assert_open_read_refused(&retired)?;
    let query = serde_json::json!({"query":"cobalt harbor"});
    let evidence = session.request(
        3,
        "tools/call",
        serde_json::json!({"name":"search","arguments":query}),
    )?;
    assert_eq!(evidence["id"], 3);
    let found = &evidence["result"]["structuredContent"]["result"]["output"]["results"];
    ensure!(
        found.as_array().is_some_and(|rows| rows.len() == 1) && found[0]["path"] == "original.txt",
        "the configured folder did not answer: {evidence}"
    );

    // Both HTTP sessions share the service, not each other's transport lifetime.
    let mut survivor = common::http::HttpMcpSession::start(&service.control, service.open_scope())?;
    let initialized = survivor.request(
        1,
        "initialize",
        serde_json::json!({
            "protocolVersion": "2025-11-25", "capabilities": {},
            "clientInfo": {"name": "independent-session", "version": "1"}
        }),
    )?;
    ensure!(
        initialized["result"]["serverInfo"]["name"] == "airk",
        "second HTTPS initialization failed"
    );
    survivor.send(serde_json::json!({"jsonrpc":"2.0","method":"notifications/initialized"}))?;
    session.close()?;
    survivor.fresh_tcp()?;
    let catalog = survivor.request(2, "tools/list", serde_json::json!({}))?;
    ensure!(
        catalog["result"]["tools"]
            .as_array()
            .is_some_and(|tools| tools.iter().any(|t| t["name"] == "search")),
        "closing one HTTPS session disturbed the other session"
    );
    let evidence = survivor.request(
        3,
        "tools/call",
        serde_json::json!({"name":"find_code","arguments":query}),
    )?;
    common::http::assert_open_read_refused(&evidence)?;
    survivor.close()?;
    ensure!(
        health_instance()? == original_instance,
        "closing HTTPS sessions restarted the service"
    );
    Ok(())
}

#[test]
fn reviewed_https_discovery_and_evidence_preserve_native_contracts() -> Result<()> {
    let source = tempfile::tempdir()?;
    let data = tempfile::tempdir()?;
    fs::write(
        source.path().join("original.txt"),
        "cobalt harbor original evidence\n",
    )?;
    let service = common::Service::reviewed(source.path(), data.path(), "fixture");
    service.job(airk_core::service::JobKind::Index);
    probe_https_mcp(&service)
}

#[test]
fn actual_https_protocol_negotiation_preserves_legacy_fallback_and_metadata() -> Result<()> {
    let source = tempfile::tempdir()?;
    let data = tempfile::tempdir()?;
    fs::write(
        source.path().join("original.txt"),
        "Protocol negotiation source\n",
    )?;
    let service = common::Service::reviewed(source.path(), data.path(), "http-negotiation");
    for (requested, negotiated) in [
        ("2024-11-05", "2024-11-05"),
        ("2025-11-25", "2025-11-25"),
        ("2026-07-28", "2025-11-25"),
    ] {
        let mut session =
            common::http::HttpMcpSession::start(&service.control, service.open_scope())?;
        let initialized = session.request(1, "initialize", serde_json::json!({"protocolVersion":requested,"capabilities":{},"clientInfo":{"name":"http-negotiation","version":"1"}}))?;
        ensure!(
            initialized["result"]["protocolVersion"] == negotiated,
            "requested {requested} negotiation changed: {initialized}"
        );
        session.send(serde_json::json!({"jsonrpc":"2.0","method":"notifications/initialized"}))?;
        ensure!(
            session
                .request(2, "ping", serde_json::json!({}))?
                .get("result")
                .is_some()
        );
        ensure!(
            session.request(3, "tools/list", serde_json::json!({}))?["result"]["tools"].is_array()
        );
        // Raw probes deliberately keep the negotiated header instead of fixing
        // the body: mismatched per-request metadata must still be rejected.
        let other = if negotiated == "2024-11-05" {
            "2025-11-25"
        } else {
            "2024-11-05"
        };
        let error = session.probe(serde_json::to_vec(&serde_json::json!({"jsonrpc":"2.0","id":4,"method":"ping","params":{"_meta":{"io.modelcontextprotocol/protocolVersion":other}}}))?).expect_err("mismatched HTTP metadata accepted");
        ensure!(
            error
                .downcast_ref::<common::http::HttpRefused>()
                .context("expected HTTP metadata refusal")?
                .status
                == 400
        );
        session.close()?;
    }
    let mut mismatch = common::http::HttpMcpSession::start(&service.control, service.open_scope())?;
    let error = mismatch.probe(serde_json::to_vec(&serde_json::json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2024-11-05","capabilities":{},"clientInfo":{"name":"deliberate-header-mismatch","version":"1"}}}))?).expect_err("mismatched initial header accepted");
    ensure!(
        error
            .downcast_ref::<common::http::HttpRefused>()
            .context("expected initial HTTP refusal")?
            .status
            == 400
    );
    mismatch.close()?;
    let mut inline = common::http::HttpMcpSession::start(&service.control, service.open_scope())?;
    let meta = serde_json::json!({"io.modelcontextprotocol/protocolVersion":"2026-07-28","io.modelcontextprotocol/clientCapabilities":{},"io.modelcontextprotocol/clientInfo":{"name":"http-inline-negotiation","version":"1"}});
    let discovered = inline.request(1, "server/discover", serde_json::json!({"_meta":meta}))?;
    ensure!(
        discovered["result"]["supportedVersions"]
            .as_array()
            .is_some_and(|versions| versions.iter().any(|version| version == "2026-07-28"))
    );
    ensure!(
        inline.request(2, "tools/list", serde_json::json!({"_meta":meta}))?["result"]["tools"]
            .is_array()
    );
    inline.close()?;
    Ok(())
}

#[test]
fn actual_https_body_bound_and_malformed_requests_are_content_free() -> Result<()> {
    let source = tempfile::tempdir()?;
    let data = tempfile::tempdir()?;
    let original = b"Original immutable HTTPS framing source\n";
    fs::write(source.path().join("original.txt"), original)?;
    let service = common::Service::reviewed(source.path(), data.path(), "frame-bound");
    for kind in ["exact", "overflow", "malformed"] {
        let mut session =
            common::http::HttpMcpSession::start(&service.control, service.open_scope())?;
        let initialized = session.request(1,"initialize",serde_json::json!({"protocolVersion":"2025-11-25","capabilities":{},"clientInfo":{"name":"https-bound-fixture","version":"1"}}))?;
        ensure!(initialized["result"]["serverInfo"]["name"] == "airk");
        session.send(serde_json::json!({"jsonrpc":"2.0","method":"notifications/initialized"}))?;
        let mut bytes =
            serde_json::to_vec(&serde_json::json!({"jsonrpc":"2.0","id":2,"method":"ping"}))?;
        match kind {
            "exact" => bytes.resize(airk_core::service::MAX_FRAME_BYTES, b' '),
            "overflow" => bytes.resize(airk_core::service::MAX_FRAME_BYTES + 1, b' '),
            _ => bytes = b"PRIVATE_MALFORMED_BODY".to_vec(),
        }
        if kind == "exact" {
            let reply = session
                .probe(bytes)?
                .context("exact-bound HTTPS reply missing")?;
            ensure!(
                reply["id"] == 2 && reply.get("result").is_some(),
                "exact-bound HTTPS request refused: {reply}"
            );
            let next = session.request(3, "ping", serde_json::json!({}))?;
            ensure!(
                next["id"] == 3 && next.get("result").is_some(),
                "body counter did not reset"
            );
        } else {
            let failure = session
                .probe(bytes)
                .expect_err("invalid HTTPS body accepted");
            let refusal = failure
                .downcast_ref::<common::http::HttpRefused>()
                .context("expected real HTTP refusal")?;
            ensure!(
                refusal.status == if kind == "overflow" { 413 } else { 400 },
                "unexpected HTTP body refusal: {failure}"
            );
            ensure!(
                !refusal.body.to_string().contains("PRIVATE_MALFORMED_BODY"),
                "HTTP parser reflected rejected bytes"
            );
            ensure!(
                serde_json::to_vec(&refusal.body)?.len() <= 256,
                "HTTP rejection lost its bounded diagnostic"
            );
            if kind == "malformed" {
                ensure!(
                    refusal.body
                        == serde_json::json!({
                            "jsonrpc": "2.0",
                            "error": {
                                "code": -32700,
                                "message": "Parse error: expected value at line 1 column 1"
                            }
                        })
                );
            }
        }
        session.close()?;
    }
    ensure!(fs::read(source.path().join("original.txt"))? == original);
    ensure!(fs::read_dir(source.path())?.count() == 1);
    Ok(())
}

fn exercise_disappearing_stalled_and_malformed_clients(root: &Path) -> Result<()> {
    use airk_cli::local_ipc;
    use airk_core::service::{ControlMethod, ControlRequest, ControlResponse};
    use tokio::io::AsyncWriteExt;
    tokio::runtime::Runtime::new()?.block_on(async {
        let address = local_ipc::endpoint(root, "control")?;
        for _ in 0..3 {
            drop(local_ipc::connect(&address).await?);
        }
        let mut malformed = local_ipc::connect(&address).await?;
        malformed.write_all(&u32::MAX.to_be_bytes()).await?;
        drop(malformed);
        let mut incompatible = local_ipc::connect(&address).await?;
        local_ipc::write_message(
            &mut incompatible,
            &ControlRequest {
                protocol: u32::MAX,
                expected_instance: None,
                method: ControlMethod::Health,
            },
            Duration::from_secs(5),
        )
        .await?;
        let response: Option<ControlResponse> =
            local_ipc::read_message(&mut incompatible, Duration::from_secs(5)).await?;
        ensure!(
            matches!(response, Some(ControlResponse::Incompatible { .. })),
            "service accepted incompatible protocol"
        );
        // The literal frames of this version and of the one before it, which no
        // constant of this build can move together.
        for (request, answered) in [
            (r#"{"protocol":3,"method":"health"}"#, None),
            (
                r#"{"protocol":2,"method":"health"}"#,
                Some(serde_json::json!({"status": "incompatible", "protocol": 3})),
            ),
        ] {
            let mut raw = local_ipc::connect(&address).await?;
            raw.write_all(&u32::try_from(request.len())?.to_be_bytes())
                .await?;
            raw.write_all(request.as_bytes()).await?;
            let reply: serde_json::Value =
                local_ipc::read_message(&mut raw, Duration::from_secs(5))
                    .await?
                    .context("no reply to a literal request")?;
            match answered {
                Some(refused) => ensure!(reply == refused, "{request} was answered {reply}"),
                None => ensure!(
                    reply["status"] == "health",
                    "{request} was answered {reply}"
                ),
            }
        }
        let _stalled = local_ipc::connect(&address).await?;
        ensure!(
            control(root, "health")?["status"] == "health",
            "stalled client blocked health"
        );
        Ok(())
    })
}

fn management_survives_restart_and_busy_registry_does_not_block_health(
    root: &Path,
    owner: &Path,
) -> Result<airk_core::service::JobRecord> {
    use airk_core::service::{
        ControlMethod as Method, ControlResponse as Response, JobKind, RequestKey,
    };
    let source = owner.join("source");
    let data = owner.join("state");
    fs::create_dir(&source)?;
    fs::create_dir(&data)?;
    fs::write(source.join("original.txt"), b"source bytes remain original")?;
    let project = airk_kernel::service_projects::registration(&source, &data, "fixture")?;
    let caller = airk_kernel::service_broker::new_instance_id()?;
    tokio::runtime::Runtime::new()?.block_on(async {
        let request = |method| crate::common::registry::request(root, method);
        ensure!(
            matches!(
                request(Method::Register {
                    project: project.clone()
                })
                .await?,
                Response::Registered { .. }
            ),
            "registration failed"
        );
        request(Method::Pause {
            project: project.binding,
            paused: true,
        })
        .await?;
        let second = owner.join("source-two");
        fs::create_dir(&second)?;
        let collision = airk_kernel::service_projects::registration(&second, &data, "fixture")?;
        let collision_binding = collision.binding;
        let response = request(Method::Register { project: collision }).await;
        if matches!(&response, Err(error) if error.is::<crate::common::registry::OutcomeUnknown>())
        {
            let Response::Projects { page } = request(Method::Projects {
                after: None,
                revision: None,
                limit: 8,
            })
            .await?
            else {
                anyhow::bail!("conflicting registration status unavailable");
            };
            ensure!(
                page.after.is_none()
                    && page.projects.iter().any(|row| row.registration == project)
                    && page
                        .projects
                        .iter()
                        .all(|row| row.registration.binding != collision_binding),
                "conflicting registration changed the owned roster"
            );
        } else {
            ensure!(
                matches!(response?, Response::Failure { .. }),
                "conflicting storage accepted"
            );
        }
        let Response::RequestEpoch { namespace, epoch } = request(Method::RequestEpoch).await?
        else {
            anyhow::bail!("missing request epoch")
        };
        let key = RequestKey {
            namespace,
            epoch,
            nonce: caller,
        };
        let Response::Job { job } = request(Method::Enqueue {
            project: project.binding,
            caller,
            key: key.clone(),
            kind: JobKind::Index,
        })
        .await?
        else {
            anyhow::bail!("job was not accepted")
        };
        let Response::Job { job: again } = request(Method::Enqueue {
            project: project.binding,
            caller,
            key,
            kind: JobKind::Index,
        })
        .await?
        else {
            anyhow::bail!("receipt retry failed")
        };
        ensure!(job.id == again.id, "duplicate request repeated work");
        // Lock only the metadata ledger; health must still answer without waiting for SQLite.
        let lock = rusqlite::Connection::open(root.join("service-1.4.sqlite3"))?;
        let mode: String = lock.pragma_query_value(None, "journal_mode", |row| row.get(0))?;
        ensure!(mode == "wal", "resident fixture did not enable WAL");
        lock.execute_batch(
            "BEGIN IMMEDIATE; UPDATE service_meta SET revision=revision+1 WHERE id=1",
        )?;
        // The list must finish while the WAL writer still owns its transaction.
        let blocked = airk_cli::service_runtime::request(
            root,
            Method::Projects {
                after: None,
                revision: None,
                limit: 8,
            },
        );
        let health = async {
            let started = Instant::now();
            ensure!(
                matches!(request(Method::Health).await?, Response::Health { .. }),
                "health failed while registry locked"
            );
            ensure!(
                started.elapsed() < Duration::from_secs(1),
                "health waited behind registry"
            );
            Ok::<_, anyhow::Error>(())
        };
        let (blocked, health) = tokio::join!(biased; blocked, health);
        health?;
        ensure!(
            matches!(blocked?, Response::Projects { .. }),
            "WAL writer prevented a committed project list"
        );
        lock.execute_batch("ROLLBACK")?;
        ensure!(
            fs::read_dir(&data)?.next().is_none(),
            "management opened collection state"
        );
        ensure!(
            fs::read(source.join("original.txt"))? == b"source bytes remain original",
            "source changed"
        );
        Ok(job)
    })
}

#[test]
fn racing_launchers_elect_one_service_and_restart_changes_instance_without_project_access()
-> Result<()> {
    let owner = tempfile::tempdir()?;
    let root = common::runtime_control(owner.path(), "runtime")?;
    let missing = owner.path().join("missing");
    assert!(control(&missing, "health").is_err());
    assert!(!missing.exists(), "health must not initialize a runtime");
    let mut children = Children(Vec::new());
    for _ in 0..3 {
        children.0.push(start(&root)?);
    }
    let first = wait_ready(&root)?;
    assert_eq!(first["status"], "health");
    assert_eq!(first["observation"]["policy"]["projects"], 0);
    assert_eq!(first["observation"]["version"], env!("CARGO_PKG_VERSION"));
    exercise_disappearing_stalled_and_malformed_clients(&root)?;
    let job =
        management_survives_restart_and_busy_registry_does_not_block_health(&root, owner.path())?;
    assert_eq!(control(&root, "shutdown")?["status"], "stopping");
    let mut successes = 0;
    for child in &mut children.0 {
        successes += usize::from(wait_exit(child)?);
    }
    assert_eq!(
        successes, 1,
        "only the elected service should serve and exit normally"
    );
    children.0.push(start(&root)?);
    let second = wait_ready(&root)?;
    assert_ne!(
        first["observation"]["instance"],
        second["observation"]["instance"]
    );
    tokio::runtime::Runtime::new()?.block_on(async {
        let response = crate::common::registry::request(&root,airk_core::service::ControlMethod::Job { id:job.id }).await?;
        ensure!(matches!(response,airk_core::service::ControlResponse::Job { job:found } if found.id==job.id),"restart lost accepted receipt");
        Ok::<_,anyhow::Error>(())
    })?;
    control(&root, "shutdown")?;
    ensure!(
        wait_exit(children.0.last_mut().context("service child missing")?)?,
        "restarted service failed"
    );
    assert!(root.join("instance-1.4.lock").is_file());
    assert!(
        !root.join("collections-1.2").exists() && !root.join("collections-1.4").exists(),
        "health must not open collection state"
    );
    Ok(())
}

#[test]
fn supervised_jobs_and_direct_queries_preserve_grants_and_stop_on_service_loss() -> Result<()> {
    use airk_core::service::{
        ControlMethod as Method, ControlResponse as Response, JobKind, JobState, RequestKey,
    };
    use airk_mcp::remote::RemoteTools;
    let owner = tempfile::tempdir()?;
    let source = owner.path().join("source");
    let data = owner.path().join("state");
    fs::create_dir(&source)?;
    fs::create_dir(&data)?;
    let text = b"Native supervised project retrieval fixture: cobalt harbor.";
    fs::write(
        source.join("original.txt"),
        b"Qualified canonical setup seed.\n",
    )?;
    let service = qualified_process_fixture(&source, &data, "fixture")?;
    let selection = service.reviewed_scope();
    let root = service.control.clone();
    let project = airk_kernel::service_projects::registration(&source, &data, "fixture")?;
    let mut children = Children(vec![start_qualified(&service)?]);
    wait_ready(&root)?;
    // Save new source evidence after the initial publication is owned.
    fs::write(source.join("original.txt"), text)?;
    tokio::runtime::Runtime::new()?.block_on(async {
        let request = |method| crate::common::registry::request(&root, method);
        ensure!(
            matches!(
                request(Method::Register {
                    project: project.clone()
                })
                .await?,
                Response::Registered { .. }
            ),
            "registration failed"
        );
        let Response::RequestEpoch { namespace, epoch } = request(Method::RequestEpoch).await?
        else {
            anyhow::bail!("missing request epoch")
        };
        let caller = airk_kernel::service_broker::new_instance_id()?;
        let key = RequestKey {
            namespace,
            epoch,
            nonce: caller,
        };
        let Response::Job { job } = request(Method::Enqueue {
            project: project.binding,
            caller,
            key,
            kind: JobKind::Index,
        })
        .await?
        else {
            anyhow::bail!("index job not accepted")
        };
        let deadline = Instant::now() + Duration::from_secs(30);
        let indexed_revision = loop {
            let Response::Job { job: observation } = request(Method::Job { id: job.id }).await?
            else {
                anyhow::bail!("job inspection failed")
            };
            if observation.state == JobState::Succeeded {
                let Some(airk_core::service::JobOutcome::Succeeded {
                    revision: Some(revision),
                }) = observation.outcome
                else {
                    anyhow::bail!("index completion lost its revision")
                };
                break revision;
            }
            ensure!(
                observation.state != JobState::Failed,
                "native index job failed: {:?}",
                observation.outcome
            );
            ensure!(Instant::now() < deadline, "native job did not finish");
            tokio::time::sleep(Duration::from_millis(100)).await;
        };
        let deadline = Instant::now() + Duration::from_secs(5);
        loop {
            if let Response::Progress {
                observation: Some(observation),
                ..
            } = request(Method::Progress {
                project: project.binding,
            })
            .await?
                && observation.progress.job == job.id
                && observation.progress.phase == airk_core::service_progress::WorkPhase::Finished
            {
                observation.progress.validate()?;
                ensure!(
                    observation.progress.captured_files == 1
                        && observation.progress.extracted_files == 1
                        && observation.progress.committed_changes >= 1
                        && observation.progress.publications >= 1
                        && observation.progress.total_files == Some(1)
                        && observation.progress.publication == Some(indexed_revision),
                    "native progress did not describe actual durable indexing boundaries: {:?}",
                    observation.progress
                );
                break;
            }
            ensure!(
                Instant::now() < deadline,
                "native progress was not retained"
            );
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        let mut connection = connect_qualified(&root, project.binding, &selection).await?;
        let arguments = serde_json::json!({"query":"cobalt harbor","max_bytes":16384})
            .as_object()
            .context("invalid fixture query")?
            .clone();
        let result = connection
            .read_retry("search".into(), arguments.clone())
            .await?;
        ensure!(
            result.get("isError").and_then(Value::as_bool) != Some(true),
            "direct query returned error: {result}"
        );
        ensure!(
            result.to_string().contains("original.txt")
                && result.to_string().contains("cobalt harbor"),
            "direct response lost original citation"
        );
        ensure!(
            airk_store::service::ProjectLease::acquire(&root, project.binding).is_err(),
            "worker lost its ownership lock"
        );
        let pinned = airk_kernel::Kernel::open_service_collection_for_diagnostics(
            Path::new(&project.root),
            Some(data.clone()),
            "fixture",
        )?
        .refresh_service_snapshot()?;
        let pinned_revision = pinned
            .status()?
            .publication
            .context("old native snapshot missing")?
            .token;
        let Response::Job { job: rebuild } = request(Method::Enqueue {
            project: project.binding,
            caller,
            key: RequestKey {
                namespace,
                epoch,
                nonce: airk_kernel::service_broker::new_instance_id()?,
            },
            kind: JobKind::Rebuild,
        })
        .await?
        else {
            anyhow::bail!("replacement job was not accepted")
        };
        let until = Instant::now() + Duration::from_secs(30);
        loop {
            let Response::Job { job } = request(Method::Job { id: rebuild.id }).await? else {
                anyhow::bail!("replacement job disappeared")
            };
            if job.state == JobState::Succeeded {
                let Some(airk_core::service::JobOutcome::Succeeded {
                    revision: Some(revision),
                }) = job.outcome
                else {
                    anyhow::bail!("replacement lost revision receipt")
                };
                ensure!(
                    revision.incarnation != indexed_revision.incarnation,
                    "replacement reused its old incarnation"
                );
                break;
            }
            ensure!(
                job.state != JobState::Failed && Instant::now() < until,
                "replacement did not complete: {:?}",
                job.outcome
            );
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
        let replaced = connection
            .read_retry("search".into(), arguments.clone())
            .await?;
        ensure!(
            replaced.get("isError").and_then(Value::as_bool) != Some(true)
                && replaced.to_string().contains("original.txt"),
            "existing direct client did not select the replacement incarnation"
        );
        ensure!(
            pinned
                .status()?
                .publication
                .context("pinned publication missing")?
                .token
                == pinned_revision,
            "replacement changed a pinned old request"
        );
        let registry = airk_store::service::registry::ServiceRegistry::open(&root, caller)?;
        ensure!(
            registry
                .maintenance_observation(project.binding)?
                .is_some_and(|observation| observation.pending_incarnations == Some(1)),
            "retirement ignored live old reader"
        );
        drop(pinned);
        let deadline = Instant::now() + Duration::from_secs(20);
        loop {
            if registry
                .maintenance_observation(project.binding)?
                .is_some_and(|observation| {
                    observation.pending_incarnations == Some(0) && !observation.failed
                })
            {
                break;
            }
            ensure!(
                Instant::now() < deadline,
                "automatic owned retirement did not finish after old reader released"
            );
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
        // Agent reads expose neither management nor mutation tools: the call is
        // refused before a result or answered as a tool error.
        match connection
            .call("service_shutdown".into(), Default::default())
            .await
        {
            Ok(result) => ensure!(
                result.get("isError").and_then(Value::as_bool) == Some(true),
                "agent read exposed management: {result}"
            ),
            Err(error) => eprintln!("management tool refused before a result: {error:#}"),
        }
        ensure!(
            matches!(request(Method::Health).await?, Response::Health { .. }),
            "unauthorized tool stopped service"
        );
        children.0[0].kill()?;
        children.0[0].wait()?;
        tokio::time::sleep(Duration::from_millis(300)).await;
        ensure!(
            connection.call("search".into(), arguments).await.is_err(),
            "worker continued admission after service loss"
        );
        drop(connection);
        let deadline = Instant::now() + Duration::from_secs(10);
        loop {
            if let Ok(lease) = airk_store::service::ProjectLease::acquire(&root, project.binding) {
                drop(lease);
                break;
            }
            ensure!(
                Instant::now() < deadline,
                "orphan worker did not drain and release its lock"
            );
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        ensure!(
            fs::read(source.join("original.txt"))? == text,
            "source changed"
        );
        Ok::<_, anyhow::Error>(())
    })?;
    finish_qualified_process_fixture(&service)?;
    Ok(())
}

#[test]
fn foreign_registry_state_is_preserved_and_does_not_disable_native_health() -> Result<()> {
    let owner = tempfile::tempdir()?;
    let root = common::runtime_control(owner.path(), "runtime")?;
    airk_cli::local_ipc::prepare_root(&root)?;
    let path = root.join("service-1.4.sqlite3");
    let original = b"foreign metadata fixture must not be initialized or deleted";
    fs::write(&path, original)?;
    let mut children = Children(vec![start(&root)?]);
    wait_ready(&root)?;
    tokio::runtime::Runtime::new()?.block_on(async {
        use airk_core::service::{ControlMethod,ControlResponse};
        ensure!(matches!(crate::common::registry::request(&root,ControlMethod::RequestEpoch).await?,ControlResponse::Failure{code} if code=="registry_unavailable"),"foreign registry was admitted");
        ensure!(matches!(crate::common::registry::request(&root,ControlMethod::Logs{limit:32}).await?,ControlResponse::Logs{..}),
            "registry failure blocked independent process diagnostics");
        Ok::<_,anyhow::Error>(())
    })?;
    ensure!(
        control(&root, "health")?["status"] == "health",
        "registry failure blocked health"
    );
    control(&root, "shutdown")?;
    ensure!(
        wait_exit(&mut children.0[0])?,
        "failed registry prevented service shutdown"
    );
    ensure!(fs::read(path)? == original, "foreign registry changed");
    Ok(())
}

#[test]
fn restarted_service_defers_allocation_until_predecessor_ownership_releases() -> Result<()> {
    use airk_core::service::{ControlMethod as Method, ControlResponse as Response};
    use airk_store::service::{ProjectLease, registry::ServiceRegistry};
    let owner = tempfile::tempdir()?;
    let root = common::runtime_control(owner.path(), "runtime")?;
    let source = owner.path().join("source");
    let data = owner.path().join("state");
    fs::create_dir(&source)?;
    fs::create_dir(&data)?;
    airk_cli::local_ipc::prepare_root(&root)?;
    let project = airk_kernel::service_projects::registration(&source, &data, "fixture")?;
    let mut registry =
        ServiceRegistry::open(&root, airk_kernel::service_broker::new_instance_id()?)?;
    registry.register(&project)?;
    let mut predecessor = ProjectLease::acquire(&root, project.binding)?;
    registry.admit_worker(&mut predecessor)?;
    drop(registry);
    let mut children = Children(vec![start(&root)?]);
    wait_ready(&root)?;
    tokio::runtime::Runtime::new()?.block_on(async {
        let response=crate::common::registry::request(&root,Method::Connect{project:project.binding}).await?;
        ensure!(matches!(response,Response::Failure{code} if code=="previous_workers_draining"),"replacement ignored predecessor ownership");
        ensure!(matches!(crate::common::registry::request(&root,Method::Health).await?,Response::Health{..}),"predecessor drain blocked health");
        drop(predecessor);
        tokio::time::sleep(Duration::from_millis(500)).await;
        let response=crate::common::registry::request(&root,Method::Connect{project:project.binding}).await?;
        ensure!(matches!(response,Response::Connection{grant,..} if grant.identity.fencing_generation==2),"new worker was not admitted after predecessor exit");
        Ok::<_,anyhow::Error>(())
    })?;
    control(&root, "shutdown")?;
    ensure!(wait_exit(&mut children.0[0])?, "replacement did not drain");
    Ok(())
}

#[test]
fn late_child_with_buffered_initialization_cannot_open_collection_without_activation() -> Result<()>
{
    use airk_cli::{project_protocol, service_ipc};
    use airk_core::service::{JobKind, JobState, RequestKey};
    use airk_store::service::registry::ServiceRegistry;
    let owner = tempfile::tempdir()?;
    let root = common::runtime_control(owner.path(), "runtime")?;
    let source = owner.path().join("source");
    let data = owner.path().join("state");
    fs::create_dir(&source)?;
    fs::create_dir(&data)?;
    fs::write(source.join("original.txt"), b"late child fixture")?;
    airk_cli::local_ipc::prepare_root(&root)?;
    let project = airk_kernel::service_projects::registration(&source, &data, "fixture")?;
    let instance = airk_kernel::service_broker::new_instance_id()?;
    let mut registry = ServiceRegistry::open(&root, instance)?;
    registry.register(&project)?;
    let (namespace, epoch) = registry.request_epoch()?;
    let job = registry.enqueue(
        project.binding,
        instance,
        &RequestKey {
            namespace,
            epoch,
            nonce: instance,
        },
        JobKind::Index,
    )?;
    let mut child = command()
        .args(["__airk_role", "setup-interim", "project-worker"])
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()?;
    let mut input = child.stdin.take().context("private input missing")?;
    let mut children = Children(vec![child]);
    service_ipc::write_frame(
        &mut input,
        &project_protocol::Init {
            engine: airk_core::identity::Sha256Digest::from_bytes([0; 32]),
            runtime: root.clone(),
            project: project.binding,
            service: instance,
            worker: airk_kernel::service_broker::new_instance_id()?,
        },
    )?;
    drop(input);
    ensure!(
        !wait_exit(&mut children.0[0])?,
        "unactivated child completed normally"
    );
    ensure!(
        fs::read_dir(data)?.next().is_none(),
        "unactivated child opened collection storage"
    );
    ensure!(
        registry.job(job.id)?.state == JobState::Pending,
        "unactivated child claimed a job"
    );
    ensure!(
        fs::read(source.join("original.txt"))? == b"late child fixture",
        "source changed"
    );
    Ok(())
}

#[test]
fn private_worker_channel_renews_only_the_live_scoped_generation() -> Result<()> {
    use airk_cli::{
        project_protocol::{self, Command as Control, Reply},
        service_ipc,
    };
    use airk_store::service::registry::ServiceRegistry;
    let owner = tempfile::tempdir()?;
    let root = common::runtime_control(owner.path(), "runtime")?;
    let source = owner.path().join("source");
    let data = owner.path().join("state");
    fs::create_dir(&source)?;
    fs::create_dir(&data)?;
    for n in 0..8 {
        fs::write(
            source.join(format!("fixture-{n}.txt")),
            "cobalt harbor source record\n".repeat(12000),
        )?;
    }
    airk_cli::local_ipc::prepare_root(&root)?;
    let service = airk_kernel::service_broker::new_instance_id()?;
    let project = airk_kernel::service_projects::registration(&source, &data, "fixture")?;
    ServiceRegistry::open(&root, service)?.register(&project)?;
    let mut child = command()
        .args(["__airk_role", "setup-interim", "project-worker"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()?;
    let mut input = child.stdin.take().context("worker input missing")?;
    let mut output = child.stdout.take().context("worker output missing")?;
    let mut children = Children(vec![child]);
    let (sender, receiver) = std::sync::mpsc::sync_channel(4);
    let reader = std::thread::spawn(move || {
        while let Ok(Some(reply)) = service_ipc::read_frame::<_, Reply>(&mut output) {
            if sender.try_send(reply).is_err() {
                break;
            }
        }
    });
    let result = (|| -> Result<()> {
        service_ipc::write_frame(
            &mut input,
            &project_protocol::Init {
                engine: airk_core::identity::Sha256Digest::from_bytes([0; 32]),
                runtime: root.clone(),
                project: project.binding,
                service,
                worker: airk_kernel::service_broker::new_instance_id()?,
            },
        )?;
        let Reply::Ready { identity, .. } = receiver.recv_timeout(Duration::from_secs(10))? else {
            anyhow::bail!("missing worker identity")
        };
        service_ipc::write_frame(
            &mut input,
            &Control::Activate {
                identity,
                allowance: airk_core::service::QueryAllowance {
                    concurrent_queries: 4,
                    response_bytes: 4 * airk_core::service::MAX_FRAME_BYTES,
                },
            },
        )?;
        ensure!(
            matches!(
                receiver.recv_timeout(Duration::from_secs(10))?,
                Reply::Activated
            ),
            "worker activation failed"
        );
        service_ipc::write_frame(&mut input, &Control::Renew { identity })?;
        ensure!(
            matches!(
                receiver.recv_timeout(Duration::from_secs(5))?,
                Reply::Renewed
            ),
            "live worker did not renew"
        );
        let forged = airk_core::service::WorkerIdentity {
            fencing_generation: identity.fencing_generation + 1,
            ..identity
        };
        service_ipc::write_frame(&mut input, &Control::Renew { identity: forged })?;
        ensure!(
            matches!(
                receiver.recv_timeout(Duration::from_secs(5))?,
                Reply::Failed
            ),
            "worker accepted a foreign generation renewal"
        );
        use airk_core::{
            service::{JobKind, JobState, RequestKey},
            service_resources::WorkAllowance,
        };
        let mut registry = ServiceRegistry::open(&root, service)?;
        let (namespace, epoch) = registry.request_epoch()?;
        let job = registry.enqueue(
            project.binding,
            service,
            &RequestKey {
                namespace,
                epoch,
                nonce: airk_kernel::service_broker::new_instance_id()?,
            },
            JobKind::Index,
        )?;
        std::thread::sleep(Duration::from_millis(400));
        ensure!(
            registry.job(job.id)?.state == JobState::Pending,
            "worker claimed an ungranted job"
        );
        let allowance = WorkAllowance {
            id: airk_kernel::service_broker::new_instance_id()?,
            identity,
            job: job.id,
            extraction_threads: 1,
            inference_threads: 1,
            working_memory_bytes: 256 << 20,
            background_io_bytes_per_second: 1 << 20,
            ttl_ms: 300_000,
        };
        let grant = allowance.id;
        service_ipc::write_frame(
            &mut input,
            &Control::RunJob {
                identity,
                allowance,
                watch: None,
            },
        )?;
        ensure!(
            matches!(
                receiver.recv_timeout(Duration::from_secs(5))?,
                Reply::WorkAccepted
            ),
            "worker rejected exact work grant"
        );
        service_ipc::write_frame(
            &mut input,
            &Control::WorkStatus {
                freshness: None,
                identity,
                keep_for_maintenance: false,
                control: Some(project_protocol::WorkControl {
                    grant,
                    paused: true,
                    canceled: false,
                }),
            },
        )?;
        ensure!(
            matches!(
                receiver.recv_timeout(Duration::from_secs(5))?,
                Reply::WorkStatus { .. }
            ),
            "worker lost paused work status"
        );
        let deadline = Instant::now() + Duration::from_secs(10);
        while registry.job(job.id)?.state == JobState::Pending {
            ensure!(
                Instant::now() < deadline,
                "worker did not claim granted job"
            );
            std::thread::sleep(Duration::from_millis(25));
        }
        registry.request_cancellation(job.id)?;
        service_ipc::write_frame(
            &mut input,
            &Control::WorkStatus {
                freshness: None,
                identity,
                keep_for_maintenance: false,
                control: Some(project_protocol::WorkControl {
                    grant,
                    paused: false,
                    canceled: true,
                }),
            },
        )?;
        receiver.recv_timeout(Duration::from_secs(5))?;
        loop {
            let current = registry.job(job.id)?;
            if current.state == JobState::Canceled {
                break;
            }
            ensure!(
                current.state != JobState::Failed && Instant::now() < deadline,
                "running cancellation did not settle at a safe boundary: {:?}",
                current.state
            );
            std::thread::sleep(Duration::from_millis(25));
        }
        ensure!(
            !fs::read_dir(&data)?
                .filter_map(Result::ok)
                .any(|entry| entry
                    .file_name()
                    .to_string_lossy()
                    .starts_with("execution-1.2-")),
            "service used legacy root execution slots"
        );
        Ok(())
    })();
    drop(input);
    if result.is_err() {
        let _ = children.0[0].kill();
    }
    let exited = wait_exit(&mut children.0[0])?;
    reader
        .join()
        .map_err(|_| anyhow::anyhow!("private worker reader failed"))?;
    result?;
    ensure!(exited, "worker did not drain after control loss");
    Ok(())
}

#[test]
fn resource_configuration_failure_is_distinct_from_memory_and_cached_status_stays_available()
-> Result<()> {
    use airk_core::{
        service::{ControlMethod, ControlResponse},
        service_resources::{ResourceConfiguration, ResourcePreset},
    };
    let owner = tempfile::tempdir()?;
    let root = common::runtime_control(owner.path(), "runtime")?;
    airk_cli::local_ipc::prepare_root(&root)?;
    fs::write(root.join("resources-1.4.json"), b"{invalid}")?;
    let mut children = Children(vec![start(&root)?]);
    wait_ready(&root)?;
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()?;
    runtime.block_on(async {
        let ControlResponse::Resources {
            observation,
            configuration_error,
            ..
        } = crate::common::registry::request(&root, ControlMethod::Resources).await?
        else {
            anyhow::bail!("resource cache unavailable")
        };
        ensure!(configuration_error, "invalid configuration was hidden");
        ensure!(
            observation.observed_rss_bytes != Some(u64::MAX),
            "configuration error impersonated memory pressure"
        );
        let configuration = ResourceConfiguration {
            preset: ResourcePreset::Responsive,
            memory_bytes: Some(2 << 30),
            ..Default::default()
        };
        let ControlResponse::Resources {
            configuration_error,
            observation,
            ..
        } = crate::common::registry::request(
            &root,
            ControlMethod::ConfigureResources { configuration },
        )
        .await?
        else {
            anyhow::bail!("valid explicit configuration rejected")
        };
        ensure!(
            !configuration_error && observation.memory_limit_bytes == 2 << 30,
            "configuration did not replace invalid saved state"
        );
        Ok::<_, anyhow::Error>(())
    })?;
    control(&root, "shutdown")?;
    ensure!(wait_exit(&mut children.0[0])?, "service did not stop");
    Ok(())
}

#[cfg(windows)]
#[test]
fn denied_registered_source_keeps_direct_queries_and_fails_new_work_without_data_loss() -> Result<()>
{
    use airk_core::service::{
        ControlMethod as Method, ControlResponse as Response, JobKind, JobOutcome, RequestKey,
    };
    use std::{
        os::windows::{ffi::OsStringExt, process::CommandExt},
        path::PathBuf,
    };
    let mut buffer = vec![0u16; 32768];
    // SAFETY: writable UTF-16 output buffer with its exact capacity.
    let length = unsafe {
        windows_sys::Win32::System::SystemInformation::GetSystemDirectoryW(
            buffer.as_mut_ptr(),
            buffer.len() as u32,
        )
    } as usize;
    ensure!(
        length > 0 && length < buffer.len(),
        "system tool directory unavailable"
    );
    let tool = PathBuf::from(std::ffi::OsString::from_wide(&buffer[..length])).join("icacls.exe");
    struct Restore {
        tool: PathBuf,
        source: PathBuf,
        sid: String,
    }
    impl Drop for Restore {
        fn drop(&mut self) {
            let _ = Command::new(&self.tool)
                .arg(&self.source)
                .args(["/remove:d", &self.sid])
                .creation_flags(0x08000000)
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .status();
        }
    }
    let owner = tempfile::tempdir()?;
    let source = owner.path().join("source");
    let data = owner.path().join("data");
    let runtime = common::runtime_control(owner.path(), "runtime")?;
    fs::create_dir(&source)?;
    fs::create_dir(&data)?;
    let original = "Original copper permission fixture.\n";
    fs::write(source.join("memo.txt"), original)?;
    let project = airk_kernel::service_projects::registration(&source, &data, "denied-source")?;
    bind_fixture_data(&runtime, &data)?;
    let kernel =
        airk_kernel::Kernel::open_service_collection(&source, Some(data), "denied-source")?;
    kernel.configure_vectors(false)?;
    kernel.index()?;
    let token = kernel
        .status()?
        .publication
        .context("initial publication missing")?
        .token;
    let mut children = Children(vec![start(&runtime)?]);
    wait_ready(&runtime)?;
    tokio::runtime::Runtime::new()?.block_on(async {
        let request = |method| crate::common::registry::request(&runtime, method);
        ensure!(
            matches!(
                request(Method::Register {
                    project: project.clone()
                })
                .await?,
                Response::Registered { .. }
            ),
            "registration failed"
        );
        let sid = airk_cli::local_ipc::current_user()?;
        let restore = Restore {
            tool,
            source: source.clone(),
            sid: format!("*{sid}"),
        };
        let output = Command::new(&restore.tool)
            .arg(&source)
            .args(["/deny", &format!("{}:(RD)", restore.sid)])
            .creation_flags(0x08000000)
            .output()?;
        ensure!(output.status.success(), "fixture directory denial failed");
        ensure!(
            fs::read_dir(&source).is_err(),
            "fixture directory listing remains readable"
        );
        let mut connection =
            airk_cli::project_client::Connection::connect(&runtime, project.binding).await?;
        let direct = common::native::body(
            &connection
                .call("airk_status".into(), Default::default())
                .await?,
        )?;
        assert_eq!(direct["schema"], "airk.index.status/3");
        assert_eq!(direct["publication"]["token"], token.to_string());
        let kernel = kernel.refresh_service_snapshot()?;
        let found = kernel.search(&airk_core::SearchQuery {
            text: "copper".into(),
            path_prefix: None,
            limit: 5,
            max_bytes: 4096,
        })?;
        let [hit] = found.hits.as_slice() else {
            anyhow::bail!("denied source lost retained evidence: {found:?}")
        };
        assert_eq!(hit.citation.path, "memo.txt");
        assert_eq!(
            found.publication.context("retained publication")?.token,
            token
        );
        let status = kernel.status()?;
        ensure!(
            status.publication.context("publication lost")?.token == token,
            "denied source changed publication"
        );
        ensure!(
            status
                .source_availability
                .context("availability missing")?
                .reason
                == Some(airk_kernel::service_projects::SourceProblem::PermissionDenied),
            "permission reason missing"
        );
        let Response::RequestEpoch { namespace, epoch } = request(Method::RequestEpoch).await?
        else {
            anyhow::bail!("request epoch missing")
        };
        let Response::Job { job } = request(Method::Enqueue {
            project: project.binding,
            caller: airk_kernel::service_broker::new_instance_id()?,
            key: RequestKey {
                namespace,
                epoch,
                nonce: airk_kernel::service_broker::new_instance_id()?,
            },
            kind: JobKind::Index,
        })
        .await?
        else {
            anyhow::bail!("index request not accepted")
        };
        let until = tokio::time::Instant::now() + Duration::from_secs(30);
        loop {
            let Response::Job { job } = request(Method::Job { id: job.id }).await? else {
                anyhow::bail!("job receipt missing")
            };
            if let Some(outcome) = job.outcome {
                ensure!(
                    matches!(outcome, JobOutcome::Failed { code } if code == "source_unavailable"),
                    "permission failure lost its typed outcome"
                );
                break;
            }
            ensure!(
                tokio::time::Instant::now() < until,
                "denied source job did not finish"
            );
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        drop(connection);
        request(Method::Shutdown).await?;
        ensure!(wait_exit(&mut children.0[0])?, "service did not drain");
        drop(restore);
        ensure!(
            fs::read_to_string(source.join("memo.txt"))? == original,
            "source bytes changed"
        );
        Ok::<_, anyhow::Error>(())
    })?;
    Ok(())
}

#[test]
fn initialized_completed_reviewed_activation_replay_preserves_stopped_service_and_all_state()
-> Result<()> {
    exercise_reviewed_activation_replay(false)
}

#[test]
fn reviewed_activation_stops_its_private_runtime_on_early_return() -> Result<()> {
    let error = exercise_reviewed_activation_replay(true)
        .expect_err("RequestEpoch accepted a stale fixture instance");
    assert!(reviewed_epoch_instance_refused(&error), "{error:#}");
    Ok(())
}

fn reviewed_epoch_instance_refused(error: &anyhow::Error) -> bool {
    error.to_string()
        == concat!(
            "after reviewed candidate Projects readiness: unexpected RequestEpoch reply: ",
            r#"{"status":"failure","code":"service_instance_changed"}"#,
        )
}

fn exercise_reviewed_activation_replay(inject_stale_instance: bool) -> Result<()> {
    use airk_cli::runtime_install::{InstallManifest, Selection, VerificationBasis};
    use airk_core::{
        identity::Incarnation,
        service::{ControlMethod, ControlResponse, ServiceHealth},
    };
    use airk_store::service::{ServiceLease, registry::ServiceRegistry};
    use std::io::Write;
    let mut owner = tempfile::tempdir()?;
    owner.disable_cleanup(true);
    let runtime_owner = owner.path().canonicalize()?.join("runtime-owner");
    airk_cli::local_ipc::prepare_root(&runtime_owner)?;
    let (install, root, _) = common::installed_runtime_fixture(&runtime_owner)?;
    let (prior, _, _) = airk_cli::runtime_install::selected(&install)?;
    let retained_payload = install.join("runtimes").join(&prior.active);
    let candidate_payload = runtime_owner.join("reviewed-update-payload");
    airk_cli::local_ipc::prepare_root(&candidate_payload)?;
    let mut inventory: InstallManifest =
        serde_json::from_slice(&fs::read(retained_payload.join("airk-install.json"))?)?;
    // Both candidates execute the exact current Cargo image. A distinct, honest
    // fixture provenance notice makes this a real separately approved update.
    for name in inventory.files.keys() {
        let relative = Path::new(name);
        ensure!(
            !relative.is_absolute()
                && relative
                    .components()
                    .all(|part| matches!(part, std::path::Component::Normal(_))),
            "fixture inventory escaped its payload"
        );
        let destination = candidate_payload.join(relative);
        fs::create_dir_all(
            destination
                .parent()
                .context("fixture payload parent missing")?,
        )?;
        fs::copy(retained_payload.join(relative), destination)?;
    }
    let provenance = "notices/reviewed-replay-fixture.json";
    ensure!(
        !inventory.files.contains_key(provenance),
        "replay fixture notice already exists"
    );
    fs::write(
        candidate_payload.join(provenance),
        serde_json::to_vec(&serde_json::json!({"schema":1,
            "purpose":"completed reviewed update, exact current Cargo image",
            "approval":"explicit local organization digest","release_qualified":false}))?,
    )?;
    inventory.files.insert(
        provenance.into(),
        airk_cli::runtime_pair::digest_file(&candidate_payload.join(provenance))?,
    );
    fs::write(
        candidate_payload.join("airk-install.json"),
        serde_json::to_vec(&inventory)?,
    )?;
    let candidate =
        airk_cli::runtime_pair::digest_file(&candidate_payload.join("airk-install.json"))?;
    ensure!(
        candidate != prior.active,
        "fixture update did not change its approved inventory"
    );
    airk_cli::runtime_install::stage(
        &candidate_payload,
        &install,
        &candidate,
        VerificationBasis::OrganizationDigest,
    )?;
    let executor = tokio::runtime::Runtime::new()?;
    let receipts = owner.path().join("activation-command-observations");
    airk_cli::local_ipc::prepare_root(&receipts)?;
    // The detached service inherits the private pointer and may keep its
    // parent's standard handles. File-backed output bounds the installer call.
    // Store those observations outside the installation fingerprint.
    let activate = || -> Result<Selection> {
        let output = common::fixture_command_with_receipts(
            &runtime_owner,
            &receipts,
            &[
                "runtime",
                "activate",
                "--install-dir",
                install.to_str().context("fixture install path")?,
                "--runtime-sha256",
                &candidate,
                "--expected-active",
                &prior.active,
            ],
        )?;
        ensure!(
            output.status.success(),
            "reviewed activation failed in {}: {}",
            runtime_owner.display(),
            String::from_utf8_lossy(&output.stderr)
        );
        Ok(serde_json::from_slice(&output.stdout)?)
    };
    let observe_health = || {
        executor.block_on(async {
            match crate::common::registry::request(&root, ControlMethod::Health).await? {
                ControlResponse::Health { observation } => Ok(observation),
                unexpected => anyhow::bail!(
                    "unexpected fixture health reply: {}",
                    serde_json::to_string(&unexpected)?
                ),
            }
        })
    };
    let cargo_service = Path::new(env!("CARGO_BIN_EXE_airksvc"));
    let cargo_service_hash = airk_cli::runtime_pair::digest_file(cargo_service)?;
    let candidate_image = &cargo_service_hash;
    let service_entry =
        common::reviewed::payload_service_name(&retained_payload, inventory.schema)?;
    ensure!(
        inventory.files.get(service_entry) == Some(candidate_image),
        "reviewed candidate inventory does not bind the exact Cargo service image"
    );
    if inventory.schema == airk_core::runtime_metadata::SPLIT_INSTALL_MANIFEST_SCHEMA {
        let cli_entry = airk_cli::install_files::main_name();
        let cli_hash = airk_cli::runtime_pair::digest_file(&retained_payload.join(cli_entry))?;
        ensure!(
            inventory.files.get(cli_entry) == Some(&cli_hash) && &cli_hash != candidate_image,
            "split fixture must inventory different CLI and Cargo service images"
        );
    }
    let observed_pid = std::cell::Cell::new(None);
    let stop_attempted = std::cell::Cell::new(false);
    let stop = |health: &ServiceHealth, namespace: Incarnation, epoch: u64| -> Result<()> {
        stop_attempted.set(true);
        let stop_request = serde_json::json!({
            "caller":airk_kernel::service_broker::new_instance_id()?,
            "key":{"namespace":namespace,"epoch":epoch,"nonce":airk_kernel::service_broker::new_instance_id()?},
            "action":"stop","expected_instance":health.instance,"runtime":health.runtime_sha256.as_ref().context("fixture Stop runtime digest missing")?,"force":false,
        });
        let mut stop = command();
        common::configure_runtime_child(&mut stop, &root)?;
        let mut stop = stop
            .args([
                "__airk_role",
                "setup-interim",
                "runtime",
                "lifecycle",
                "--install-dir",
            ])
            .arg(&install)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()?;
        stop.stdin
            .take()
            .context("fixture lifecycle stdin missing")?
            .write_all(&serde_json::to_vec(&stop_request)?)?;
        let stopped = stop.wait_with_output()?;
        ensure!(
            stopped.status.success(),
            "reviewed fixture Stop failed: {}",
            String::from_utf8_lossy(&stopped.stderr)
        );
        let stop_receipt: Value = serde_json::from_slice(&stopped.stdout)?;
        ensure!(
            stop_receipt["status"] == "lifecycle"
                && stop_receipt["record"]["phase"] == "complete"
                && stop_receipt["record"]["request"]["key"] == stop_request["key"]
                && stop_receipt["record"]["request"]["runtime"] == stop_request["runtime"]
                && stop_receipt["record"]["request"]["expected_instance"]
                    == stop_request["expected_instance"],
            "Stop did not finish for the exact reviewed runtime and instance: {stop_receipt}"
        );
        Ok(())
    };
    let exercise = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| -> Result<()> {
        let selected = activate()?;
        ensure!(selected.active == candidate && selected.previous.as_ref() == Some(&prior.active));
        let observation =
            observe_health().context("after reviewed activation: health transport failed")?;
        ensure!(
            observation.runtime_sha256.as_deref() == Some(candidate.as_str())
                && observation.executable_sha256 == *candidate_image,
            "after reviewed activation: health identifies another runtime: {}",
            serde_json::to_string(&observation)?
        );
        observed_pid.set(Some(observation.process_id));
        let (health, namespace, epoch) = executor.block_on(async {
            let readiness_deadline = tokio::time::Instant::now() + Duration::from_secs(5);
            observe_metadata_projects(
                readiness_deadline,
                "after reviewed activation admission release",
                || {
                    airk_cli::service_runtime::request_for_version_and_instance(
                        &root,
                        ControlMethod::Projects {
                            after: None,
                            revision: None,
                            limit: 1,
                        },
                        env!("CARGO_PKG_VERSION"),
                        observation.instance,
                    )
                },
            )
            .await?;
            let confirmed = match airk_cli::service_runtime::request_for_version_and_instance(
                &root,
                ControlMethod::Health,
                env!("CARGO_PKG_VERSION"),
                observation.instance,
            )
            .await
            .context("after Projects readiness: health transport failed")?
            {
                ControlResponse::Health { observation } => observation,
                unexpected => anyhow::bail!(
                    "after Projects readiness: unexpected health reply: {}",
                    serde_json::to_string(&unexpected)?
                ),
            };
            ensure!(
                confirmed.instance == observation.instance
                    && confirmed.runtime_sha256.as_deref() == Some(candidate.as_str())
                    && confirmed.executable_sha256 == observation.executable_sha256,
                "after Projects readiness: health identity changed: {}",
                serde_json::to_string(&confirmed)?
            );
            // Exercise a refused epoch request after proving the real process started.
            // A WAL reader can pass a held writer, so inject a stale instance at I1.
            let mut expected = *observation.instance.as_bytes();
            if inject_stale_instance {
                expected[0] ^= 1;
            }
            let expected = Incarnation::from_bytes(expected);
            // Use the canonical epoch transport after observing the exact metadata
            // owner ready. Add no retry around an unknown outcome or other refusal.
            let (namespace, epoch) = require_request_epoch(
                airk_cli::service_runtime::request_for_version_and_instance(
                    &root,
                    ControlMethod::RequestEpoch,
                    env!("CARGO_PKG_VERSION"),
                    expected,
                )
                .await
                .context("after Projects readiness: RequestEpoch transport failed")?,
                "after reviewed candidate Projects readiness",
            )?;
            Ok::<_, anyhow::Error>((observation, namespace, epoch))
        })?;
        stop(&health, namespace, epoch)?;
        let until = Instant::now() + Duration::from_secs(30);
        let excluded = loop {
            if let Ok(excluded) = ServiceLease::acquire(&root) {
                break excluded;
            }
            ensure!(
                Instant::now() < until,
                "reviewed candidate retained native ownership after shutdown"
            );
            std::thread::yield_now();
        };
        ensure!(
            ServiceRegistry::open_saved(&root)?.service_explicitly_stopped()?,
            "fixture Stop did not persist the explicit user stop"
        );
        let sentinel =
            b"Completed replay must not interpret or replace this invalid startup marker.";
        fs::write(install.join("bootstrap.json"), sentinel)?;
        let before = storage_fingerprints(&runtime_owner)?;
        let replayed = activate()?;
        ensure!(
            replayed == selected,
            "completed activation returned a different selection"
        );
        ensure!(
            storage_fingerprints(&runtime_owner)? == before,
            "completed replay changed payload, state, namespace, selection, receipt, logs or startup marker"
        );
        ensure!(fs::read(install.join("bootstrap.json"))? == sentinel);
        ensure!(
            ServiceLease::acquire(&root).is_err(),
            "replay released the test's stopped-service exclusion"
        );
        drop(excluded);
        Ok(())
    }));
    let teardown = (|| -> Result<()> {
        let mut stop_failure = None;
        if ServiceLease::acquire(&root).is_err() {
            let health =
                observe_health().context("observe the live private runtime before cleanup")?;
            ensure!(
                health.executable_sha256 == *candidate_image
                    && health
                        .runtime_sha256
                        .as_ref()
                        .is_some_and(|digest| digest == &candidate || digest == &prior.active),
                "teardown refused an unrelated runtime: {}",
                serde_json::to_string(&health)?
            );
            observed_pid.set(Some(health.process_id));

            if !stop_attempted.get() {
                let stopped = (|| {
                    // This fixture owns the saved registry. It can still construct
                    // its exact Stop when the epoch transport under test fails.
                    let registry = ServiceRegistry::open_saved(&root)?;
                    ensure!(
                        registry.recorded_service_instance()? == Some(health.instance),
                        "teardown instance differs from the saved fixture"
                    );
                    let (namespace, epoch) = registry.saved_request_epoch()?;
                    drop(registry);
                    stop(&health, namespace, epoch)
                })();
                stop_failure = stopped.err();
            }

            if ServiceLease::acquire(&root).is_err() {
                // Drain the exact private process if explicit Stop failed or
                // its outcome was unknown. Keep the original Stop failure.
                let response = executor.block_on(crate::common::registry::request_for_instance(
                    &root,
                    ControlMethod::Shutdown,
                    health.instance,
                ))?;
                ensure!(
                    matches!(response, ControlResponse::Stopping),
                    "private runtime refused teardown shutdown: {}",
                    serde_json::to_string(&response)?
                );
            }
        }

        if let Some(pid) = observed_pid.get() {
            ensure!(
                airk_process::detached::wait_for_exit(pid, Duration::from_secs(30))?,
                "private runtime process {pid} remained live at teardown"
            );
        }
        let _excluded = ServiceLease::acquire(&root)
            .context("private runtime still owns the service lease at teardown")?;
        ensure!(
            executor
                .block_on(crate::common::registry::request(
                    &root,
                    ControlMethod::Health
                ))
                .is_err(),
            "private runtime remains reachable at teardown"
        );
        if let Some(error) = stop_failure {
            return Err(error.context("explicit Stop failed during private fixture teardown"));
        }
        Ok(())
    })();

    match exercise {
        Ok(outcome) => {
            teardown.with_context(|| format!("fixture teardown after {outcome:#?}"))?;
            if outcome.is_ok()
                || (inject_stale_instance
                    && outcome
                        .as_ref()
                        .err()
                        .is_some_and(reviewed_epoch_instance_refused))
            {
                owner.disable_cleanup(false);
            }
            outcome
        }
        Err(failure) => {
            if let Err(error) = teardown {
                eprintln!("fixture teardown after panic failed: {error:#}");
            }
            std::panic::resume_unwind(failure)
        }
    }
}

#[test]
fn installed_log_binding_places_the_ring_outside_control_and_missing_ownership_never_falls_back()
-> Result<()> {
    use airk_core::{
        identity::Incarnation,
        service::{ControlMethod as Method, ControlResponse as Response},
        service_logs::LogKind,
    };
    let mut owner = tempfile::tempdir()?;
    owner.disable_cleanup(true);
    let base = owner.path().canonicalize()?;
    let runtime_owner = base.join("runtime-owner");
    airk_cli::local_ipc::prepare_root(&runtime_owner)?;
    let (install, root, executable) = common::installed_runtime_fixture(&runtime_owner)?;
    let layout: Value = serde_json::from_slice(&fs::read(install.join("runtime-layout.json"))?)?;
    let state =
        std::path::PathBuf::from(layout["state"].as_str().context("fixture state missing")?);
    let logs = std::path::PathBuf::from(layout["logs"].as_str().context("fixture logs missing")?);
    let start_installed = || start_command(&root, Command::new(&executable));
    let mut children = Children(vec![start_installed()?]);
    wait_ready(&root)?;
    let executor = tokio::runtime::Runtime::new()?;
    let source = base.join("source");
    let data = base.join("data");
    fs::create_dir(&source)?;
    fs::create_dir(&data)?;
    let project = common::setup_fixture_project(&root, &source, &data, "logs")?;
    executor.block_on(async {
        let until = tokio::time::Instant::now() + Duration::from_secs(10);
        loop {
            let Response::Health { observation } =
                crate::common::registry::request(&root, Method::Health).await?
            else {
                anyhow::bail!("health unavailable")
            };
            if observation.logs.available {
                break;
            }
            ensure!(
                tokio::time::Instant::now() < until,
                "native log binding unavailable"
            );
            tokio::time::sleep(Duration::from_millis(25)).await;
        }
        ensure!(
            matches!(
                crate::common::registry::request(&root, Method::Register { project }).await?,
                Response::Registered { .. }
            ),
            "safe registration failed"
        );
        let Response::RequestEpoch { namespace, epoch } =
            crate::common::registry::request(&root, Method::RequestEpoch).await?
        else {
            anyhow::bail!("fixture request epoch missing")
        };
        let revision = airk_store::service::registry::ServiceRegistry::open_saved(&root)?
            .catalog_state()?.context("fixture catalog missing")?.revision;
        let mut draft = serde_json::json!({"catalog_index_setup_draft":{"selection":{
            "key":{"namespace":namespace,"epoch":epoch,"nonce":airk_kernel::service_broker::new_instance_id()?},
            "expected_catalog_revision":revision,"name":"Rejected log source",
            "primary_root":source,"data_root":base.join("private-data"),"collection":"private",
            "additional_roots":[],"setup_watch":false}}});
        let allowed = crate::common::registry::request(&root, serde_json::from_value(draft.clone())?).await?;
        ensure!(matches!(&allowed, Response::CatalogIndexSetupDraft { .. }), "matched safe source draft was refused: {}", serde_json::to_string(&allowed)?);
        // Change only the source root. Drafts are read-only, so both observations
        // retain the same request identity and catalog revision.
        draft["catalog_index_setup_draft"]["selection"]["primary_root"] = serde_json::json!(logs);
        let private = serde_json::from_value(draft)?;
        let refused = crate::common::registry::request(&root, private).await?;
        ensure!(
            matches!(&refused, Response::Failure { code } if code == "index_setup_paths_overlap"),
            "native log location was admitted as source or refused for an unrelated reason: {}", serde_json::to_string(&refused)?
        );
        crate::common::registry::request(&root, Method::Shutdown).await?;
        Ok::<_, anyhow::Error>(())
    })?;
    ensure!(wait_exit(&mut children.0[0])?, "service did not stop");
    let page = airk_cli::service_logs::recent(&root, 32)?;
    ensure!(
        page.records
            .iter()
            .any(|r| r.kind == LogKind::ServiceStopped),
        "down-service export lost final lifecycle record"
    );
    ensure!(
        logs.join("logs-1.4/current.jsonl").is_file() && !root.join("logs-1.4").exists(),
        "ring used the control directory instead of the pinned native location"
    );
    let original = fs::read(logs.join("logs-1.4/current.jsonl"))?;
    fs::remove_file(state.join("airk-state-1.4.owner.json"))?;
    ensure!(
        airk_cli::service_logs::recent(&root, 32).is_err(),
        "missing binding redirected cached export"
    );
    children.0.push(start_installed()?);
    wait_ready(&root)?;
    executor.block_on(async {
        let until = tokio::time::Instant::now() + Duration::from_secs(10);
        loop {
            let Response::Health { observation } =
                crate::common::registry::request(&root, Method::Health).await?
            else {
                anyhow::bail!("health unavailable after binding loss")
            };
            if observation.logs.write_failures > 0 {
                ensure!(
                    !observation.logs.available
                        && observation.instance != Incarnation::from_bytes([0; 16]),
                    "logging failure disabled health or was hidden"
                );
                break;
            }
            ensure!(
                tokio::time::Instant::now() < until,
                "missing ownership was not observed"
            );
            tokio::time::sleep(Duration::from_millis(25)).await;
        }
        crate::common::registry::request(&root, Method::Shutdown).await?;
        Ok::<_, anyhow::Error>(())
    })?;
    ensure!(
        wait_exit(children.0.last_mut().unwrap())?,
        "service failed to stop after log binding loss"
    );
    ensure!(
        fs::read(logs.join("logs-1.4/current.jsonl"))? == original
            && !root.join("logs-1.4").exists(),
        "unknown ownership created another ring or changed retained logs"
    );
    owner.disable_cleanup(false);
    Ok(())
}

#[test]
fn installed_control_loss_rejects_native_startup_and_restoration_retains_registry_namespace()
-> Result<()> {
    use airk_core::service::{ControlMethod as Method, ControlResponse as Response};
    let mut owner = tempfile::tempdir()?;
    owner.disable_cleanup(true);
    let base = owner.path().canonicalize()?;
    let runtime_owner = base.join("runtime-owner");
    airk_cli::local_ipc::prepare_root(&runtime_owner)?;
    let (install, root, executable) = common::installed_runtime_fixture(&runtime_owner)?;
    let layout: Value = serde_json::from_slice(&fs::read(install.join("runtime-layout.json"))?)?;
    let state =
        std::path::PathBuf::from(layout["state"].as_str().context("fixture state missing")?);
    let start_installed = || start_command(&root, Command::new(&executable));
    let mut children = Children(vec![start_installed()?]);
    wait_ready(&root)?;
    let executor = tokio::runtime::Runtime::new()?;
    let namespace = executor.block_on(async {
        let Response::RequestEpoch { namespace, .. } =
            crate::common::registry::request(&root, Method::RequestEpoch).await?
        else {
            anyhow::bail!("request namespace missing")
        };
        Ok::<_, anyhow::Error>(namespace)
    })?;
    control(&root, "shutdown")?;
    ensure!(wait_exit(&mut children.0[0])?, "first service did not stop");
    let marker = fs::read(state.join("airk-control-1.4.owner.json"))?;
    let namespace_marker = fs::read(state.join("airk-registry-1.4.owner.json"))?;
    let namespace_binding: Value = serde_json::from_slice(&namespace_marker)?;
    ensure!(
        namespace_binding["ready"] == true
            && namespace_binding["namespace"] == namespace.to_string(),
        "service accepted metadata before its independent namespace binding"
    );
    let database = fs::read(root.join("service-1.4.sqlite3"))?;
    let saved = state.join("original-control");
    fs::rename(&root, &saved)?;
    ensure!(
        !airk_cli::service_logs::recent(&root, 32)?
            .records
            .is_empty(),
        "owned external logs unavailable after control loss"
    );
    ensure!(!root.exists(), "cached log export recreated control state");
    children.0.push(start_installed()?);
    ensure!(
        !wait_exit(children.0.last_mut().unwrap())?,
        "missing initialized control was silently recreated"
    );
    ensure!(
        !root.exists(),
        "failed startup created another control directory"
    );
    ensure!(
        fs::read(state.join("airk-control-1.4.owner.json"))? == marker,
        "initialization receipt changed"
    );
    ensure!(
        fs::read(saved.join("service-1.4.sqlite3"))? == database,
        "original registry changed"
    );
    fs::rename(&saved, &root)?;
    children.0.push(start_installed()?);
    wait_ready(&root)?;
    executor.block_on(async {
        let Response::RequestEpoch {
            namespace: actual, ..
        } = crate::common::registry::request(&root, Method::RequestEpoch).await?
        else {
            anyhow::bail!("restored namespace missing")
        };
        ensure!(
            actual == namespace,
            "restoration reset the durable namespace"
        );
        Ok::<_, anyhow::Error>(())
    })?;
    control(&root, "shutdown")?;
    ensure!(
        wait_exit(children.0.last_mut().unwrap())?,
        "restored service did not stop"
    );
    let names = ["service-1.4.sqlite3", "service-1.4.owner.json"];
    let originals = names
        .iter()
        .map(|name| fs::read(root.join(name)))
        .collect::<std::io::Result<Vec<_>>>()?;
    for name in names {
        fs::remove_file(root.join(name))?;
    }
    children.0.push(start_installed()?);
    ensure!(
        !wait_exit(children.0.last_mut().unwrap())?,
        "lost registry and owner silently created another authority"
    );
    ensure!(
        names.iter().all(|name| !root.join(name).exists()),
        "failed admission recreated missing metadata"
    );
    ensure!(
        fs::read(state.join("airk-registry-1.4.owner.json"))? == namespace_marker,
        "independent namespace proof changed after loss"
    );
    for (name, bytes) in names.into_iter().zip(originals) {
        fs::write(root.join(name), bytes)?;
    }
    children.0.push(start_installed()?);
    wait_ready(&root)?;
    executor.block_on(async {
        let Response::RequestEpoch {
            namespace: actual, ..
        } = crate::common::registry::request(&root, Method::RequestEpoch).await?
        else {
            anyhow::bail!("twice-restored namespace missing")
        };
        ensure!(
            actual == namespace,
            "whole-ledger restoration changed authority"
        );
        Ok::<_, anyhow::Error>(())
    })?;
    control(&root, "shutdown")?;
    ensure!(
        wait_exit(children.0.last_mut().unwrap())?,
        "twice-restored service did not stop"
    );
    owner.disable_cleanup(false);
    Ok(())
}

#[test]
fn separate_services_cannot_register_the_same_owned_data_root_or_change_its_evidence() -> Result<()>
{
    use airk_core::service::{ControlMethod as Method, ControlResponse as Response};
    let owner = tempfile::tempdir()?;
    let first = common::runtime_control(owner.path(), "first-runtime")?;
    let second = common::runtime_control(owner.path(), "second-runtime")?;
    let source = owner.path().join("source");
    let data = owner.path().join("data");
    fs::create_dir(&source)?;
    fs::create_dir(&data)?;
    fs::write(
        source.join("memo.md"),
        "# Copper beacon\nOriginal scope fixture.\n",
    )?;
    bind_fixture_data(&first, &data)?;
    let kernel =
        airk_kernel::Kernel::open_service_collection(&source, Some(data.clone()), "scoped")?;
    kernel.configure_vectors(false)?;
    kernel.index()?;
    let token = kernel
        .status()?
        .publication
        .context("initial evidence missing")?
        .token;
    let receipt = fs::read(data.join("service-data-1.4.owner.json"))?;
    let project = airk_kernel::service_projects::registration(&source, &data, "scoped")?;
    let mut children = Children(vec![start(&first)?, start(&second)?]);
    wait_ready(&first)?;
    wait_ready(&second)?;
    tokio::runtime::Runtime::new()?.block_on(async {
        ensure!(
            matches!(
                crate::common::registry::request(
                    &first,
                    Method::Register {
                        project: project.clone()
                    }
                )
                .await?,
                Response::Registered { .. }
            ),
            "original service rejected its owned data"
        );
        let response =
            crate::common::registry::request(&second, Method::Register { project }).await?;
        ensure!(
            matches!(response,Response::Failure {code} if code=="data_root_scope_conflict"),
            "foreign service did not report storage ownership conflict"
        );
        Ok::<_, anyhow::Error>(())
    })?;
    ensure!(
        kernel
            .status()?
            .publication
            .context("retained evidence lost")?
            .token
            == token,
        "foreign registration changed evidence"
    );
    ensure!(
        fs::read(data.join("service-data-1.4.owner.json"))? == receipt,
        "foreign registration changed ownership"
    );
    ensure!(
        fs::read_to_string(source.join("memo.md"))? == "# Copper beacon\nOriginal scope fixture.\n",
        "source changed"
    );
    for runtime in [&first, &second] {
        control(runtime, "shutdown")?;
    }
    for child in &mut children.0 {
        ensure!(wait_exit(child)?, "private fixture service did not stop");
    }
    Ok(())
}

#[test]
fn identity_bound_project_restart_preserves_other_workers_and_unavailable_source_evidence()
-> Result<()> {
    use airk_core::service::{
        ControlMethod as Method, ControlResponse as Response, JobKind, JobState, RequestKey,
    };
    let owner = tempfile::tempdir()?;
    let mut projects = Vec::new();
    for n in 0..2 {
        let source = owner.path().join(format!("source-{n}"));
        let data = owner.path().join(format!("data-{n}"));
        fs::create_dir(&source)?;
        fs::create_dir(&data)?;
        fs::write(
            source.join("memo.txt"),
            b"Copper beacon original restart fixture.\n",
        )?;
        projects.push(airk_kernel::service_projects::registration(
            &source,
            &data,
            &format!("restart-{n}"),
        )?);
    }
    let service = common::Service::reviewed(
        Path::new(&projects[0].root),
        Path::new(&projects[0].data_root),
        &projects[0].collection,
    );
    let second = service.additional_project(
        Path::new(&projects[1].root),
        Path::new(&projects[1].data_root),
        &projects[1].collection,
    )?;
    ensure!(
        second == projects[1],
        "second canonical setup changed project identity"
    );
    let selections = [
        service.reviewed_scope(),
        common::setup_fixture_project_scope(&service.control, &second)?,
    ];
    service.settle_reviewed_index(Instant::now() + Duration::from_secs(90))?;
    let until = Instant::now() + Duration::from_secs(90);
    loop {
        let response = service.request_until(
            Method::Inspection {
                project: second.binding,
            },
            until,
        )?;
        if matches!(response,Response::Inspection { observation:Some(observation),.. }
        if observation.snapshot.index_state==airk_core::service_inspection::IndexState::Ready
            )
        {
            break;
        }
        ensure!(
            Instant::now() + Duration::from_millis(25) < until,
            "second canonical project did not become ready"
        );
        std::thread::sleep(Duration::from_millis(25));
    }
    pause_cold_projects(&service, &projects, until)?;
    stop_qualified_bootstrap(&service)?;
    let runtime = service.control.clone();
    let mut children = Children(vec![start_qualified(&service)?]);
    wait_ready(&runtime)?;
    tokio::runtime::Builder::new_current_thread().enable_all().build()?.block_on(async {
        let request = |method| crate::common::registry::request(&runtime,method);
        // Cover startup inference, query headroom and two concurrent residents
        // under the same fixture budget that admits three native readers.
        const TWO_WORKER_MEMORY_BYTES: u64 = 10 << 30;
        let configured = request(Method::ConfigureResources {
            configuration: airk_core::service_resources::ResourceConfiguration {
                memory_bytes: Some(TWO_WORKER_MEMORY_BYTES),
                extraction_threads: Some(1),
                ..Default::default()
            },
        }).await?;
        ensure!(matches!(&configured, Response::Resources { observation, configuration_error: false, .. }
            if observation.resident_limit >= 2), "two-worker fixture admission unavailable: {}", serde_json::to_string(&configured)?);
        let Response::RequestEpoch { namespace, epoch } = request(Method::RequestEpoch).await? else { anyhow::bail!("epoch missing") };
        for project in &projects {
            request(Method::Register { project: project.clone() }).await?;
            let before=storage_fingerprints(Path::new(&project.data_root))?;
            let observed = request(Method::Worker { project: project.binding }).await?;
            ensure!(matches!(&observed, Response::Worker { identity: None, restarting: false, .. }),
                "observation started a closed project: project={} reply={}",
                project.binding, serde_json::to_string(&observed)?);
            ensure!(storage_fingerprints(Path::new(&project.data_root))?==before, "worker observation changed qualified project data");
        }
        for project in &projects {
            ensure!(matches!(request(Method::Pause { project:project.binding,paused:false }).await?,Response::Registered { project:saved } if saved.registration==*project && !saved.paused),"cold fixture resume refused/crossed project");
            let caller = airk_kernel::service_broker::new_instance_id()?;
            let Response::Job { job } = request(Method::Enqueue { project: project.binding, caller,
                key: RequestKey { namespace, epoch, nonce: caller }, kind: JobKind::Index }).await? else { anyhow::bail!("index not accepted") };
            let deadline = Instant::now()+Duration::from_secs(30);
            loop {
                let Response::Job { job } = request(Method::Job { id: job.id }).await? else { anyhow::bail!("job lost") };
                if job.state == JobState::Succeeded { break; }
                ensure!(job.state != JobState::Failed && Instant::now()<deadline,"source job failed or stalled: {:?}", job.outcome);
                tokio::time::sleep(Duration::from_millis(50)).await;
            }
        }
        // An open read of each Index starts its worker; the service reports
        // the resident worker's identity.
        let mut identities = Vec::new();
        let started = serde_json::json!({"query":"copper beacon"}).as_object().unwrap().clone();
        for (project,selection) in projects.iter().zip(&selections) {
            let mut reader = connect_qualified(&runtime,project.binding,selection).await?;
            let result = reader.read_retry("search".into(),started.clone()).await?;
            ensure!(result.get("isError").and_then(Value::as_bool)!=Some(true),"worker read failed: {result}");
            let response = request(Method::Worker { project: project.binding }).await?;
            let Response::Worker { identity: Some(identity), .. } = response else { anyhow::bail!("worker not resident: {}", serde_json::to_string(&response)?) };
            identities.push(identity);
        }
        let mut unaffected = connect_qualified(&runtime,projects[1].binding,&selections[1]).await?;
        let moved = owner.path().join("offline-source");
        fs::rename(&projects[0].root,&moved)?;
        let old = identities[0];
        let mut foreign = old;
        foreign.worker = airk_kernel::service_broker::new_instance_id()?;
        ensure!(matches!(request(Method::RestartProject { project: old.project, expected: Some(foreign) }).await?, Response::Failure { code } if code=="project_worker_changed"),"foreign identity authorized restart");
        ensure!(matches!(request(Method::RestartProject { project: old.project, expected: Some(old) }).await?, Response::ProjectRestarting { previous: Some(identity), .. } if identity==old),"restart not accepted");
        let deadline = Instant::now()+Duration::from_secs(30);
        let replacement = loop {
            if let Response::Worker { identity: Some(identity), restarting: false, .. } = request(Method::Worker { project: old.project }).await?
                && identity.worker != old.worker { break identity; }
            if Instant::now() >= deadline {
                anyhow::bail!("replacement worker did not become ready: worker={}, resources={}, logs={}",
                    serde_json::to_string(&request(Method::Worker { project: old.project }).await?)?,
                    serde_json::to_string(&request(Method::Resources).await?)?,
                    serde_json::to_string(&request(Method::Logs { limit:32 }).await?)?);
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        };
        ensure!(replacement.service==old.service && replacement.project==old.project && replacement.fencing_generation>old.fencing_generation,"restart lost service/project fencing");
        ensure!(matches!(request(Method::Worker { project: projects[1].binding }).await?, Response::Worker { identity: Some(identity), .. } if identity==identities[1]),"restart changed unrelated worker");
        ensure!(matches!(request(Method::RestartProject { project: old.project, expected: Some(old) }).await?, Response::Failure { code } if code=="project_worker_changed"),"stale restart stopped a replacement");

        let arguments = serde_json::json!({"query":"copper beacon"}).as_object().unwrap().clone();
        let result = unaffected.read_retry("search".into(),arguments.clone()).await?;
        ensure!(result["isError"] == false && result.to_string().contains("memo.txt"),"restart lost an unrelated citation: {result}");
        // The moved folder can no longer be identified. What was reviewed for
        // it (the agent's choice and the group) then waits for a new review, so
        // both refuse although the choice is saved and the worker is ready.
        let scope = &selections[0];
        let path = serde_json::json!({"path":"memo.txt"}).as_object().unwrap().clone();
        for base in [scope.index_id.to_string(), scope.project_id.to_string()] {
            let control = Method::AgentTool {
                name: "read_source".into(),
                arguments: path.clone(),
                scope: Some(base),
                workspace: None,
                usage_client: airk_core::usage::ClientFamily::Unknown,
                read_attempt: crate::common::registry::read_attempt(Instant::now() + Duration::from_secs(5))?,
            };
            let Response::ToolResult { result } = request(control).await? else {
                anyhow::bail!("a moved-source probe was not answered as an agent refusal");
            };
            assert_eq!(result["isError"], true, "{result}");
            assert_eq!(result["structuredContent"], serde_json::json!({"error":{
                "code":"scoped_read_unavailable","retryable":false,
                "message":"Nothing that agents may read is there. Check the path, or ask the user to check the default search location and Available to AI agents in Admin."
            }}), "{result}");
        }
        // The owner still reads the folder's last publication by itself.
        let result = common::native::owner_evidence(&runtime,&scope.index_id.to_string(),
            serde_json::json!({"op":"search","input":{"query":"copper beacon"}}), None, None).await?
            .map_err(|error| anyhow::anyhow!("owner lost the retained citation: {error:?}"))?;
        let body = serde_json::to_value(&result)?;
        assert_eq!((&body["status"]["coverage"],&body["status"]["index_freshness"]),(&serde_json::json!("complete"),&serde_json::json!("unknown")),"{body}");
        let rows = body["result"]["output"]["results"].as_array().context("find rows")?;
        let [row] = rows.as_slice() else { anyhow::bail!("one retained row expected: {body}") };
        assert_eq!((&row["at"]["index_id"],&row["path"]),(&serde_json::json!(scope.index_id),&serde_json::json!("memo.txt")),"{row}");
        // The check of the file stands beside the rows.
        assert_eq!(body["result"]["output"]["verification"],serde_json::json!([{"at":row["at"],"check":"missing"}]),"{body}");
        assert_eq!(row["citation"]["location"],serde_json::json!({"Lines":{"start":1,"end":1}}),"{row}");
        assert_eq!(row["text"],"Copper beacon original restart fixture.","{row}");
        ensure!(fs::read(moved.join("memo.txt"))?==b"Copper beacon original restart fixture.\n","restart changed source bytes");
        drop(unaffected);
        request(Method::Shutdown).await?;
        Ok::<_,anyhow::Error>(())
    })?;
    ensure!(wait_exit(&mut children.0[0])?, "service did not drain");
    finish_qualified_process_fixture(&service)?;
    Ok(())
}

#[test]
fn failed_project_start_circuit_requires_explicit_restart_and_preserves_unknown_data() -> Result<()>
{
    use airk_core::service::{
        ControlMethod as Method, ControlResponse as Response, JobKind, JobState, RequestKey,
    };
    let owner = tempfile::tempdir()?;
    let runtime = common::runtime_control(owner.path(), "runtime")?;
    let source = owner.path().join("source");
    let data = owner.path().join("data");
    fs::create_dir(&source)?;
    fs::create_dir(&data)?;
    fs::write(source.join("memo.txt"), b"Original circuit fixture.")?;
    let namespace_dir = data.join("collections-1.4");
    let foreign = namespace_dir.join("unclaimed.txt");
    let project = airk_kernel::service_projects::registration(&source, &data, "circuit")?;
    let mut children = Children(vec![start(&runtime)?]);
    wait_ready(&runtime)?;
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()?
        .block_on(async {
            let request = |method| crate::common::registry::request(&runtime, method);
            request(Method::Register {
                project: project.clone(),
            })
            .await?;
            fs::create_dir(&namespace_dir)?;
            fs::write(&foreign, b"Preserve unclaimed fixture data.")?;
            let Response::RequestEpoch { namespace, epoch } = request(Method::RequestEpoch).await?
            else {
                anyhow::bail!("epoch missing")
            };
            for _ in 0..3 {
                let caller = airk_kernel::service_broker::new_instance_id()?;
                let Response::Job { job } = request(Method::Enqueue {
                    project: project.binding,
                    caller,
                    key: RequestKey {
                        namespace,
                        epoch,
                        nonce: caller,
                    },
                    kind: JobKind::Index,
                })
                .await?
                else {
                    anyhow::bail!("job not accepted")
                };
                let accepted_job = job.id;
                let deadline = Instant::now() + Duration::from_secs(30);
                loop {
                    let response = request(Method::Job { id: accepted_job })
                        .await
                        .with_context(|| {
                            format!("read status of accepted circuit job {accepted_job}")
                        })?;
                    let Response::Job { job } = response else {
                        ensure!(
                            !response.carries_private_transport_secret(),
                            "accepted circuit job {accepted_job} received a private native response"
                        );
                        anyhow::bail!(
                            "accepted circuit job {accepted_job} returned {}",
                            serde_json::to_string(&response)?
                        );
                    };
                    ensure!(
                        job.id == accepted_job,
                        "circuit status changed the accepted job ID"
                    );
                    if job.state == JobState::Failed {
                        break;
                    }
                    ensure!(
                        Instant::now() < deadline,
                        "failed startup was not settled: {}",
                        serde_json::to_string(
                            &request(Method::Console {
                                after: None,
                                revision: None,
                                limit: 1
                            })
                            .await?
                        )?
                    );
                    tokio::time::sleep(Duration::from_millis(50)).await;
                }
            }
            let deadline = Instant::now() + Duration::from_secs(5);
            loop {
                if matches!(
                    request(Method::Worker {
                        project: project.binding
                    })
                    .await?,
                    Response::Worker {
                        identity: None,
                        automatic_start_blocked: true,
                        ..
                    }
                ) {
                    break;
                }
                ensure!(Instant::now() < deadline, "start circuit did not open");
                tokio::time::sleep(Duration::from_millis(50)).await;
            }
            for _ in 0..2 {
                ensure!(
                    matches!(
                        request(Method::Connect {
                            project: project.binding
                        })
                        .await?,
                        Response::Failure { code } if code == "worker_start_exhausted"
                    ),
                    "brokered Connect lost the exhausted start circuit"
                );
            }
            let direct = airk_frontend::project_client::tools(runtime.clone(), project.binding);
            let reply = direct
                .call("airk_status".into(), Default::default())
                .await?;
            let reported = common::native::body(&reply)?;
            assert_eq!(reported["index_state"], "unavailable", "{reported}");
            assert_eq!(
                reported["index_error"]["code"], "index_worker_unavailable",
                "{reported}"
            );
            assert_eq!(reported["publication"], serde_json::Value::Null);
            assert_eq!(reported["files"], serde_json::Value::Null);
            assert_eq!(reported["chunks"], serde_json::Value::Null);
            ensure!(
                fs::read(&foreign)? == b"Preserve unclaimed fixture data.",
                "failed startup changed unknown data"
            );
            fs::remove_file(&foreign)?; // Remove only the exact file created by this isolated fixture.
            ensure!(
                matches!(
                    request(Method::RestartProject {
                        project: project.binding,
                        expected: None
                    })
                    .await?,
                    Response::ProjectRestarting { .. }
                ),
                "explicit reset rejected"
            );
            let deadline = Instant::now() + Duration::from_secs(30);
            loop {
                if matches!(
                    request(Method::Worker {
                        project: project.binding
                    })
                    .await?,
                    Response::Worker {
                        identity: Some(_),
                        restarting: false,
                        automatic_start_blocked: false,
                        ..
                    }
                ) {
                    break;
                }
                ensure!(
                    Instant::now() < deadline,
                    "explicit restart did not clear start circuit"
                );
                tokio::time::sleep(Duration::from_millis(50)).await;
            }
            ensure!(
                fs::read(source.join("memo.txt"))? == b"Original circuit fixture.",
                "restart changed original source"
            );
            request(Method::Shutdown).await?;
            Ok::<_, anyhow::Error>(())
        })?;
    ensure!(wait_exit(&mut children.0[0])?, "service did not drain");
    Ok(())
}

#[test]
fn metadata_relay_and_stdin_rpc_preserve_closed_projects_and_frame_bounds() -> Result<()> {
    use airk_core::service::{ControlMethod as Method, ControlResponse as Response};
    let owner = tempfile::tempdir()?;
    let runtime = common::runtime_control(owner.path(), "runtime")?;
    let source = owner.path().join("source");
    let data = owner.path().join("data");
    fs::create_dir(&source)?;
    fs::create_dir(&data)?;
    let project = airk_kernel::service_projects::registration(&source, &data, "console")?;
    let mut services = Children(vec![start(&runtime)?]);
    wait_ready(&runtime)?;
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()?
        .block_on(crate::common::registry::request(
            &runtime,
            Method::Register {
                project: project.clone(),
            },
        ))?;
    // The trusted console is retired (split Phase 4); its relay checks run
    // through `airk service rpc`, which applies the same relay filter.
    {
        let call = |method: Method| -> Result<Response> {
            let output = common::ctl::Ctl::new()
                .args(["service", "rpc", "--runtime-dir"])
                .arg(&runtime)
                .arg("--stdin")
                .input(serde_json::to_vec(&method)?)
                .output()?;
            ensure!(
                output.status.success(),
                "relay request failed: {}",
                String::from_utf8_lossy(&output.stderr)
            );
            Ok(serde_json::from_slice(&output.stdout)?)
        };
        ensure!(
            matches!(call(Method::Health)?, Response::Health { .. }),
            "console health unavailable"
        );
        // An evidence connection is refused before relay, as `airk service
        // rpc` refused it: no credential is ever relayed.
        let refused = common::ctl::Ctl::new()
            .args(["service", "rpc", "--runtime-dir"])
            .arg(&runtime)
            .arg("--stdin")
            .input(serde_json::to_vec(&Method::Connect {
                project: project.binding,
            })?)
            .output()?;
        ensure!(
            !refused.status.success()
                && refused.stdout.is_empty()
                && String::from_utf8_lossy(&refused.stderr)
                    .contains("metadata RPC cannot expose evidence credentials"),
            "relay exposed an evidence credential"
        );
        let Response::Console { page } = call(Method::Console {
            after: None,
            revision: None,
            limit: 32,
        })?
        else {
            anyhow::bail!("console page unavailable")
        };
        ensure!(
            page.cached
                && page.projects.len() == 1
                && page.projects[0].inspection.is_none()
                && page.projects[0].progress.is_none(),
            "closed project metadata was invented"
        );
        ensure!(
            matches!(call(Method::Workers {projects:vec![project.binding]})?,Response::Workers {observations,..} if observations.len()==1&&observations[0].identity.is_none()),
            "console started a closed project"
        );
        ensure!(
            matches!(
                call(Method::Workers {
                    projects: vec![project.binding, project.binding]
                })?,
                Response::Failure { .. }
            ),
            "duplicate worker scope accepted"
        );
        ensure!(
            fs::read_dir(&data)?.next().is_none(),
            "console opened project state"
        );
        let mut body = serde_json::to_vec(&Method::Console {
            after: None,
            revision: None,
            limit: 32,
        })?;
        body.resize(airk_core::service::MAX_FRAME_BYTES, b' ');
        let result = common::ctl::Ctl::new()
            .args(["service", "rpc", "--runtime-dir"])
            .arg(&runtime)
            .arg("--stdin")
            .input(body)
            .output()?;
        ensure!(
            result.status.success(),
            "bounded stdin RPC failed: {}",
            String::from_utf8_lossy(&result.stderr)
        );
        ensure!(
            serde_json::from_slice::<Value>(&result.stdout)?["status"] == "console",
            "stdin RPC returned wrong result"
        );
        let oversized = common::ctl::Ctl::new()
            .args(["service", "rpc", "--runtime-dir"])
            .arg(&runtime)
            .arg("--stdin")
            .input(vec![b' '; airk_core::service::MAX_FRAME_BYTES + 1])
            .output()?;
        ensure!(
            oversized.status.code() == Some(1)
                && oversized.stdout.is_empty()
                && oversized.stderr == b"airk: native input exceeds byte budget\n",
            "a stdin request one byte over the frame budget: {oversized:?}"
        );
        let rejected = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()?
            .block_on(crate::common::registry::request_for_instance(
                &runtime,
                Method::Shutdown,
                airk_kernel::service_broker::new_instance_id()?,
            ))?;
        ensure!(
            matches!(rejected,Response::Failure {code} if code=="service_instance_changed"),
            "stale service identity authorized shutdown"
        );
        ensure!(
            matches!(call(Method::Health)?, Response::Health { .. }),
            "rejected stale shutdown stopped the service"
        );
        ensure!(
            matches!(call(Method::Shutdown)?, Response::Stopping),
            "console shutdown not acknowledged"
        );
        ensure!(wait_exit(&mut services.0[0])?, "service did not drain");
        ensure!(
            matches!(call(Method::Health)?,Response::Failure {code} if code=="service_unavailable"),
            "down-service console invented live health"
        );
    }
    ensure!(
        fs::read_dir(&data)?.next().is_none(),
        "console failure opened project state"
    );
    Ok(())
}

/// One `airk` command line run through the in-process fixture adapter: exit
/// code, stdout and stderr.
fn airkctl(arguments: &[&str]) -> (u8, String, String) {
    let (mut stdout, mut stderr) = (Vec::new(), Vec::new());
    let mut io = airkctl::cli::Io {
        read_attempt: None,
        stdin: &mut std::io::empty(),
        stdout: &mut stdout,
        stderr: &mut stderr,
        full_responses: false,
        window_scope: false,
    };
    let line = std::iter::once("airk")
        .chain(arguments.iter().copied())
        .map(std::ffi::OsString::from)
        .collect();
    let code = common::ctl::dispatch(line, &mut io, None);
    (
        code,
        String::from_utf8(stdout).unwrap(),
        String::from_utf8(stderr).unwrap(),
    )
}

/// The Health document without the one field that changes between two reads.
fn health_identity(mut health: Value) -> Value {
    let observation = health["observation"]
        .as_object_mut()
        .expect("health observation");
    assert!(observation.remove("uptime_ms").is_some());
    health
}

/// `airk service health|shutdown` print what `airk service health|shutdown
/// --runtime-dir` printed (split step 3b.1a).
#[test]
fn airkctl_service_health_and_shutdown_print_what_airk_printed() -> Result<()> {
    let owner = tempfile::tempdir()?;
    let root = common::runtime_control(owner.path(), "runtime")?;
    let mut children = Children(vec![start(&root)?]);
    let health = wait_ready(&root)?;
    let dir = root.to_str().context("runtime path")?;
    let mut parity = Parity::new("airkctl_service_health_and_shutdown_print_what_airk_printed");
    parity.substitute_path(owner.path(), "<OWNER>");
    parity.substitute_identifiers(&health, "HEALTH");
    parity.mask_json_fields(CLOCK_FIELDS);
    // Process, account and build-environment facts of the run that answered.
    parity.mask_json_fields(&["process_id", "user", "rustc", "source_files"]);
    // The pre-split `airk service health|shutdown --runtime-dir` (as before
    // split Phase 4.2 moved `control` to airk).
    let old = parity.old("health", || {
        command()
            .args(["service", "health", "--runtime-dir"])
            .arg(&root)
            .output()
            .unwrap()
    });
    ensure!(old.success, "service control failed: {}", old.stderr);
    let mut old = health_identity(serde_json::from_str(&old.stdout)?);
    // The frozen pre-split capture predates the Trim control protocol.
    assert_eq!(
        old["observation"]["protocol"],
        if parity.capturing() { 3 } else { 1 }
    );
    old["observation"]["protocol"] = serde_json::json!(3);
    for line in [
        &["service", "health", "--runtime-dir", dir][..],
        &["--service-runtime-dir", dir, "service", "health"],
    ] {
        let (code, stdout, stderr) = airkctl(line);
        assert_eq!(code, 0, "{stderr}");
        assert_eq!(stdout.lines().count(), 1, "one compact line");
        assert_eq!(
            health_identity(serde_json::from_str(&parity.canonical(&stdout))?),
            old
        );
    }
    let stopping = parity.old("shutdown", || {
        command()
            .args(["service", "shutdown", "--runtime-dir"])
            .arg(&root)
            .output()
            .unwrap()
    });
    ensure!(
        stopping.success,
        "service control failed: {}",
        stopping.stderr
    );
    let stopping: Value = serde_json::from_str(&stopping.stdout)?;
    if !parity.capturing() {
        // The recorded run stopped this service through `airk`; this run
        // stops it through airk, which prints the same document.
        let stopped = control(&root, "shutdown")?.to_string();
        assert_eq!(
            serde_json::from_str::<Value>(&parity.canonical(&stopped))?,
            stopping
        );
    }
    assert_eq!(stopping, serde_json::json!({"status": "stopping"}));
    assert!(wait_exit(&mut children.0[0])?, "service exits cleanly");
    let (code, stdout, stderr) = airkctl(&["service", "health", "--runtime-dir", dir]);
    assert_eq!((code, stdout.as_str()), (3, ""), "{stderr}");
    children.0.push(start(&root)?);
    wait_ready(&root)?;
    let (code, stdout, stderr) = airkctl(&["service", "shutdown", "--runtime-dir", dir]);
    assert_eq!(code, 0, "{stderr}");
    assert_eq!(serde_json::from_str::<Value>(&stdout)?, stopping);
    assert!(wait_exit(&mut children.0[1])?, "service exits cleanly");
    parity.finish();
    Ok(())
}

/// Shuts a detached test service down even when an assertion fails first.
struct ShutdownOnDrop(String);
impl Drop for ShutdownOnDrop {
    fn drop(&mut self) {
        let _ = airkctl(&["service", "shutdown", "--runtime-dir", &self.0]);
    }
}

/// `airk service start` starts the verified `airk` image as the private
/// `service-detached` role through a single-use start request and waits for
/// its health; a second start reports the running service (split step 3b.1d).
#[test]
fn airkctl_service_start_runs_the_private_role_until_healthy() -> Result<()> {
    use airk_core::service::ControlResponse;
    let owner = tempfile::tempdir()?;
    let root = common::runtime_control(owner.path(), "runtime")?;
    let dir = root.to_str().context("runtime path")?.to_owned();
    let airk = Path::new(env!("CARGO_BIN_EXE_airksvc"));
    let version = env!("CARGO_PKG_VERSION");
    let _guard = ShutdownOnDrop(dir.clone());
    let first = with_lifecycle_fixture(&root, || airkctl::start::start(airk, &root, version))?
        .map_err(|line| anyhow::anyhow!("{}: {}", line.code, line.message))?;
    ensure!(first.started, "the first start starts the service");
    let ControlResponse::Health { observation } = &first.health else {
        anyhow::bail!("start did not return Health");
    };
    let instance = observation.instance;
    ensure!(
        fs::read_dir(root.join("start"))?.next().is_none(),
        "the single-use start request was consumed"
    );
    let second = with_lifecycle_fixture(&root, || airkctl::start::start(airk, &root, version))?
        .map_err(|line| anyhow::anyhow!("{}: {}", line.code, line.message))?;
    ensure!(
        !second.started,
        "a second start reports the running service"
    );
    let ControlResponse::Health { observation } = &second.health else {
        anyhow::bail!("second start did not return Health");
    };
    ensure!(observation.instance == instance, "same service instance");
    let (code, _, stderr) = airkctl(&["service", "shutdown", "--runtime-dir", &dir]);
    ensure!(code == 0, "shutdown failed: {stderr}");
    let deadline = Instant::now() + Duration::from_secs(60);
    loop {
        let (code, _, _) = airkctl(&["service", "health", "--runtime-dir", &dir]);
        if code == 3 {
            break;
        }
        ensure!(
            Instant::now() < deadline,
            "the started service did not exit"
        );
        std::thread::sleep(Duration::from_millis(50));
    }
    Ok(())
}

/// The installed product's first start (the admitted `service-detached` role
/// on a fresh control root) runs fresh catalog Genesis: the index library
/// answers and the AIRK Admin loopback endpoint is available. Before 1.8.32 a
/// split install had no catalog, so both failed (`invalid_registry_request`,
/// `admin_listener_unavailable`).
#[test]
fn an_installed_first_start_creates_the_index_catalog_and_serves_admin() -> Result<()> {
    use airk_core::{
        catalog_management::{CatalogKind, CatalogPageRequest, MAX_PAGE_BYTES},
        index_catalog::MAX_SELECTION,
        service::{ControlMethod, ControlResponse},
    };
    let owner = tempfile::tempdir()?;
    let root = common::runtime_control(owner.path(), "runtime")?;
    let dir = root.to_str().context("runtime path")?.to_owned();
    let airk = Path::new(env!("CARGO_BIN_EXE_airksvc"));
    let version = env!("CARGO_PKG_VERSION");
    let _guard = ShutdownOnDrop(dir.clone());
    with_lifecycle_fixture(&root, || airkctl::start::start(airk, &root, version))?
        .map_err(|line| anyhow::anyhow!("{}: {}", line.code, line.message))
        .context("first-start admitted service start")?;
    let catalog = airk_store::service::registry::ServiceRegistry::open_saved(&root)?
        .catalog_state()
        .context("first-start saved catalog observation")?
        .context("the first start created no index catalog")?;
    ensure!(catalog.authority_contract == 1 && catalog.activated);
    let observation = ControlMethod::CatalogPage {
        request: CatalogPageRequest {
            kind: CatalogKind::Indexes,
            index_id: None,
            project_id: None,
            after: None,
            expected_catalog_revision: None,
            limit: MAX_SELECTION,
            max_bytes: MAX_PAGE_BYTES,
        },
    };
    let until = Instant::now() + Duration::from_secs(30);
    let page = loop {
        let response = airkctl::service::request(&root, observation.clone(), version)
            .map_err(|line| anyhow::anyhow!("{}: {}", line.code, line.message))
            .context("first-start empty catalog page")?;
        if !crate::common::registry::unknown(&response) {
            break response;
        }
        ensure!(
            Instant::now() + Duration::from_millis(25) < until,
            "first-start Catalog Page did not settle"
        );
        std::thread::sleep(Duration::from_millis(25));
    };
    let ControlResponse::CatalogPage { page, .. } = page else {
        anyhow::bail!(
            "the index library did not answer: {}",
            serde_json::to_string(&page)?
        );
    };
    ensure!(page.items.is_empty(), "a fresh library has no indexes");
    // The listener binds after Ready; wait for it under a deadline.
    let deadline = Instant::now() + Duration::from_secs(60);
    loop {
        let endpoint = airkctl::service::request(&root, ControlMethod::HttpEndpoint, version)
            .map_err(|line| anyhow::anyhow!("{}: {}", line.code, line.message))
            .context("first-start Admin loopback endpoint")?;
        match endpoint {
            ControlResponse::HttpEndpoint { endpoint: Some(_) } => break,
            ControlResponse::Failure { code } if code == "admin_listener_unavailable" => {
                ensure!(
                    Instant::now() < deadline,
                    "AIRK Admin's listener never started"
                );
                std::thread::sleep(Duration::from_millis(50));
            }
            other => anyhow::bail!(
                "unexpected Admin endpoint reply: {}",
                serde_json::to_string(&other)?
            ),
        }
    }
    // M24: the Browse dialog's starting list and a folder listing.
    for path in [
        None,
        Some(owner.path().to_str().context("owner path")?.to_owned()),
    ] {
        let listed = airkctl::service::request(
            &root,
            ControlMethod::FolderBrowse {
                path: path.clone(),
                show_hidden: false,
                after: None,
            },
            version,
        )
        .map_err(|line| anyhow::anyhow!("{}: {}", line.code, line.message))
        .with_context(|| format!("first-start folder browse path={path:?}"))?;
        let ControlResponse::FolderListing { listing } = listed else {
            anyhow::bail!("no folder listing: {}", serde_json::to_string(&listed)?);
        };
        match path {
            None => ensure!(!listing.entries.is_empty(), "the starting list is empty"),
            Some(_) => ensure!(
                listing.entries.iter().any(|entry| entry.name == "runtime"),
                "the control folder is not listed"
            ),
        }
    }
    let (code, _, stderr) = airkctl(&["service", "shutdown", "--runtime-dir", &dir]);
    ensure!(code == 0, "shutdown failed: {stderr}");
    Ok(())
}

/// M19 stop and restart through `airk`'s lifecycle and start logic on a
/// live service, with the ledger observed directly (split U85, 3b.1e).
#[test]
fn airkctl_lifecycle_stops_restarts_and_settles_the_ledger() -> Result<()> {
    use airk_core::service::ControlResponse;
    use airk_core::service_lifecycle::{LifecycleAction, LifecyclePhase};
    use airk_store::service::registry::ServiceRegistry;
    let owner = tempfile::tempdir()?;
    let root = common::runtime_control(owner.path(), "runtime")?;
    let dir = root.to_str().context("runtime path")?.to_owned();
    let airk = Path::new(env!("CARGO_BIN_EXE_airksvc"));
    let version = env!("CARGO_PKG_VERSION");
    let _guard = ShutdownOnDrop(dir.clone());
    let started = |root: &Path| -> Result<airk_core::identity::Incarnation> {
        let started = with_lifecycle_fixture(root, || airkctl::start::start(airk, root, version))?
            .map_err(|line| anyhow::anyhow!("{}: {}", line.code, line.message))?;
        let ControlResponse::Health { observation } = &started.health else {
            anyhow::bail!("start did not return Health");
        };
        Ok(observation.instance)
    };
    let stopped = |root: &Path, action| {
        with_lifecycle_fixture(root, || airkctl::lifecycle::stop(root, version, action))?
            .map_err(|line| anyhow::anyhow!("{}: {}", line.code, line.message))
    };
    let first = started(&root)?;
    let stop = stopped(&root, LifecycleAction::Stop)?;
    ensure!(stop.instance == first && stop.record.request.expected_instance == first);
    ensure!(stop.record.phase == LifecyclePhase::Draining);
    let saved = ServiceRegistry::open_saved(&root)?;
    ensure!(
        saved.pending_lifecycle()?.is_none(),
        "the drained stop completed"
    );
    ensure!(saved.service_explicitly_stopped()?, "the saved Stop is set");
    drop(saved);
    let second = started(&root)?;
    ensure!(second != first, "a new instance");
    ensure!(
        !ServiceRegistry::open_saved(&root)?.service_explicitly_stopped()?,
        "an explicit start clears the saved Stop"
    );
    let restart = stopped(&root, LifecycleAction::Restart)?;
    ensure!(restart.instance == second);
    let pending = ServiceRegistry::open_saved(&root)?
        .pending_lifecycle()?
        .context("a drained restart awaits its start")?;
    ensure!(pending.phase == LifecyclePhase::Starting && pending.id == restart.record.id);
    let third = started(&root)?;
    ensure!(third != second, "the restart started a new instance");
    let saved = ServiceRegistry::open_saved(&root)?;
    ensure!(
        saved.pending_lifecycle()?.is_none(),
        "the admitted start completed it"
    );
    ensure!(!saved.service_explicitly_stopped()?);
    drop(saved);
    let stop = stopped(&root, LifecycleAction::Stop)?;
    ensure!(
        stop.instance == third,
        "the final instance exited after Stop"
    );
    Ok(())
}

/// Compare the live and stopped log commands with the complete on-disk rows
/// visible at each read. The running writer can append between observations.
#[test]
fn service_logs_print_the_complete_retained_rows() -> Result<()> {
    use airk_core::service_logs::LOG_DIRECTORY;
    use serde_json::json;

    let owner = tempfile::tempdir()?;
    let root = common::runtime_control(owner.path(), "runtime")?;
    let mut children = Children(vec![start(&root)?]);
    let health = wait_ready(&root)?;
    let process_id = children.0[0].id();
    let ring = airkctl::logs::locate(&root, None)?
        .join(LOG_DIRECTORY)
        .join("current.jsonl");
    let dir = root.to_str().context("runtime path")?;
    let logs = |flags: &[&str]| -> Result<Value> {
        let output = common::ctl::Ctl::new()
            .args(["--service-runtime-dir", dir, "service", "logs"])
            .args(flags)
            .arg("--json")
            .output()?;
        common::ctl::data(&output).with_context(|| format!("{flags:?}"))
    };
    let expected = |stored: usize, limit: usize, stopped: bool| -> Result<Value> {
        let retained = fs::read_to_string(&ring)?;
        ensure!(!stopped || stored == retained.len());
        let snapshot = retained.get(..stored).context("retained ring prefix")?;
        ensure!(snapshot.ends_with('\n'), "partial diagnostic row");
        let records = snapshot
            .lines()
            .map(serde_json::from_str::<Value>)
            .collect::<serde_json::Result<Vec<_>>>()?;
        ensure!(records.first().context("startup marker")?["kind"] == "service_started");
        for record in &records {
            ensure!(record["instance"] == health["observation"]["instance"]);
            ensure!(record["process"]["process_id"] == process_id);
        }
        if stopped {
            ensure!(records.last().context("clean marker")?["kind"] == "service_stopped");
            ensure!(
                records
                    .iter()
                    .any(|record| record["kind"] == "shutdown_requested")
            );
        }
        let skip = records.len().saturating_sub(limit);
        Ok(json!({
            "schema": 1,
            "records": &records[skip..],
            "stored_bytes": stored,
            "malformed_records": 0,
            "tail_truncated": records.len() >= limit,
        }))
    };
    let check_page = |page: Value, limit: usize, stopped: bool| -> Result<()> {
        let stored = serde_json::from_value(page["stored_bytes"].clone())?;
        ensure!(
            page == expected(stored, limit, stopped)?,
            "log page differs"
        );
        Ok(())
    };
    let compare = |phase: &str, stopped: bool| -> Result<()> {
        check_page(logs(&[])?, 32, stopped)?;
        check_page(logs(&["--limit", "3"])?, 3, stopped)?;
        let exported = owner.path().join(format!("{phase}-airk.json"));
        let path = exported.to_str().context("capture path")?;
        let receipt = logs(&["--export", path])?;
        let bytes = fs::read(&exported)?;
        ensure!(
            receipt == json!({"path": path, "bytes": bytes.len()}),
            "{phase} capture receipt: {receipt}"
        );
        check_page(serde_json::from_slice(&bytes)?, usize::MAX, stopped)
    };
    compare("running", false)?;
    control(&root, "shutdown")?;
    ensure!(wait_exit(&mut children.0[0])?, "service exits cleanly");
    compare("stopped", true)?;

    // Without `--json` the same rows are lines of text. The ring no longer
    // changes, so its own rows give the expected lines.
    let kinds = |snake: &str| -> String {
        snake
            .split('_')
            .map(|word| {
                let (head, tail) = word.split_at(1);
                format!("{}{tail}", head.to_uppercase())
            })
            .collect()
    };
    let retained = fs::read_to_string(&ring)?
        .lines()
        .map(serde_json::from_str::<Value>)
        .collect::<serde_json::Result<Vec<_>>>()?;
    for limit in [32, 3] {
        let shown = &retained[retained.len().saturating_sub(limit)..];
        let mut expected = String::new();
        for record in shown {
            let kind = record["kind"].as_str().context("record kind")?;
            expected.push_str(&format!(
                "{} {} count={}",
                record["observed_unix_ms"],
                kinds(kind),
                record["count"]
            ));
            for name in ["project", "job", "code", "message"] {
                if let Some(value) = record[name].as_str() {
                    expected.push_str(&format!(" {name}={value}"));
                }
            }
            expected.push('\n');
        }
        if retained.len() >= limit {
            expected.push_str("Older records are not shown.\n");
        }
        let (code, text, stderr) = airkctl(&[
            "--service-runtime-dir",
            dir,
            "service",
            "logs",
            "--limit",
            &limit.to_string(),
        ]);
        ensure!(code == 0 && stderr.is_empty(), "{code} {stderr}");
        ensure!(
            text == expected,
            "{limit} rows: {text}\ninstead of {expected}"
        );
    }
    Ok(())
}

/// `airk service status` reports a running service with its health, saved
/// Stop and pending lifecycle record, and a stopped one as not running (U87,
/// split 3b.1f-3).
#[test]
fn airkctl_service_status_reports_running_and_stopped() -> Result<()> {
    let owner = tempfile::tempdir()?;
    let root = common::runtime_control(owner.path(), "runtime")?;
    let mut children = Children(vec![start(&root)?]);
    let health = wait_ready(&root)?;
    let dir = root.to_str().context("runtime path")?.to_owned();
    let status = || -> Result<Value> {
        let output = common::ctl::Ctl::new()
            .args(["--service-runtime-dir", &dir, "service", "status", "--json"])
            .output()?;
        common::ctl::data(&output)
    };
    let running = status()?;
    ensure!(running["schema"] == "airkctl-service-status/1", "{running}");
    let service = &running["service"];
    ensure!(service["state"] == "running", "{running}");
    ensure!(
        service["health"]["instance"] == health["observation"]["instance"],
        "{running}"
    );
    ensure!(service["explicitly_stopped"] == false, "{running}");
    ensure!(service["pending_lifecycle"].is_null(), "{running}");
    let (code, text, stderr) = airkctl(&["--service-runtime-dir", &dir, "service", "status"]);
    ensure!(code == 0 && stderr.is_empty(), "{stderr}");
    ensure!(text.contains("running"), "{text}");
    control(&root, "shutdown")?;
    ensure!(wait_exit(&mut children.0[0])?, "service exits cleanly");
    let stopped = status()?;
    ensure!(stopped["service"]["state"] == "not_running", "{stopped}");
    Ok(())
}

/// One `airk` command line run in process with `input` on stdin.
fn airkctl_with_input(arguments: &[&str], input: &[u8]) -> (u8, String, String) {
    let (mut stdout, mut stderr) = (Vec::new(), Vec::new());
    let mut stdin = input;
    let mut io = airkctl::cli::Io {
        read_attempt: None,
        stdin: &mut stdin,
        stdout: &mut stdout,
        stderr: &mut stderr,
        full_responses: false,
        window_scope: false,
    };
    let line = std::iter::once("airk")
        .chain(arguments.iter().copied())
        .map(std::ffi::OsString::from)
        .collect();
    let code = common::ctl::dispatch(line, &mut io, None);
    (
        code,
        String::from_utf8(stdout).unwrap(),
        String::from_utf8(stderr).unwrap(),
    )
}

/// The raw job-error ring's records, read from its file, in canonical
/// space (observation time masked; the parity test's substitutions).
fn raw_records(parity: &Parity, dir: &str) -> Result<Vec<Value>> {
    let stdout = String::from_utf8(airk_cli::service_logs::export_raw(Path::new(dir))?)?;
    parity
        .canonical(&stdout)
        .lines()
        .map(|line| Ok(serde_json::from_str(line)?))
        .collect()
}

fn with_lifecycle_fixture<T>(root: &Path, run: impl FnOnce() -> T) -> Result<T> {
    let dispatch =
        || airkctl::install::with_fixture_discovery(|| airkctl::install::Discovery::NotFound, run);
    #[cfg(all(windows, debug_assertions, feature = "test-i4-fixture"))]
    return airkctl::install::with_runtime_fixture(root, dispatch);
    #[cfg(all(windows, not(all(debug_assertions, feature = "test-i4-fixture"))))]
    {
        let _ = (root, dispatch);
        anyhow::bail!("private lifecycle fixture requires a debug test-i4-fixture build");
    }
    #[cfg(not(windows))]
    {
        let _ = root;
        Ok(dispatch())
    }
}

/// `airk service record-error` records what `airk service record-error`
/// recorded, through M14 while the service runs and through the private
/// `record-error` role while it is down (U75, split 3b.2). The `airk` side is
/// recorded (U95): its answers and the raw record it wrote; the ring is read
/// through airk, which holds `airk`'s own records only while capturing.
#[test]
fn airkctl_record_error_matches_airk_running_and_stopped() -> Result<()> {
    use std::io::Write as _;
    let owner = tempfile::tempdir()?;
    let root = common::runtime_control(owner.path(), "runtime")?;
    let mut children = Children(vec![start(&root)?]);
    let health = wait_ready(&root)?;
    let dir = root.to_str().context("runtime path")?.to_owned();
    let mut parity = Parity::new("airkctl_record_error_matches_airk_running_and_stopped");
    parity.substitute_path(owner.path(), "<OWNER>");
    parity.substitute_identifiers(&health, "HEALTH");
    parity.mask_json_fields(CLOCK_FIELDS);
    // Records `airk` adds to the ring per phase: one while capturing, none in
    // replay (it does not run).
    let by_airk = usize::from(parity.capturing());
    let input =
        br#"{"code":"setup_failed","detail":{"chain":"download refused","truncated":false}}"#;
    let old = || -> std::process::Output {
        let mut child = command()
            .args([
                "service",
                "record-error",
                "--runtime-dir",
                &dir,
                "--operation",
                "service_setup",
            ])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        child.stdin.take().unwrap().write_all(input).unwrap();
        child.wait_with_output().unwrap()
    };
    let recorded = parity.old("record-error running", old);
    ensure!(recorded.success, "{}", recorded.stderr);
    ensure!(
        recorded.stdout == "{\"recorded\":true}\n",
        "{}",
        recorded.stdout
    );
    // The record `airk` wrote, as `airk service logs --raw` printed it.
    let expected = parity.old("raw records after airk record-error", || {
        command()
            .args(["service", "logs", "--runtime-dir", &dir, "--raw"])
            .output()
            .unwrap()
    });
    ensure!(expected.success, "{}", expected.stderr);
    let expected = expected
        .stdout
        .lines()
        .map(serde_json::from_str)
        .collect::<Result<Vec<Value>, _>>()?;
    ensure!(expected.len() == 1, "{expected:?}");
    let expected = &expected[0];
    let (code, stdout, stderr) = airkctl_with_input(
        &[
            "service",
            "record-error",
            "--runtime-dir",
            &dir,
            "--operation",
            "service_setup",
        ],
        input,
    );
    ensure!(code == 0, "{stderr}");
    ensure!(parity.canonical(&stdout) == recorded.stdout, "{stdout}");
    let running = raw_records(&parity, &dir)?;
    ensure!(
        running.len() == 1 + by_airk && running.iter().all(|record| record == expected),
        "{running:?}"
    );
    control(&root, "shutdown")?;
    ensure!(wait_exit(&mut children.0[0])?, "service exits cleanly");
    let stopped = parity.old("record-error stopped", old);
    ensure!(
        stopped.success && stopped.stdout == recorded.stdout,
        "{}",
        stopped.stderr
    );
    ensure!(matches!(
        airkctl::record::by_service(&root, "service_setup", input, env!("CARGO_PKG_VERSION")),
        Ok(airkctl::record::Recorded::ServiceDown)
    ));
    with_lifecycle_fixture(&root, || {
        airkctl::record::by_role(
            Path::new(env!("CARGO_BIN_EXE_airksvc")),
            &root,
            "service_setup",
            input,
        )
    })?
    .map_err(|line| anyhow::anyhow!("{}: {}", line.code, line.message))?;
    let all = raw_records(&parity, &dir)?;
    ensure!(all.len() == 2 + 2 * by_airk, "{all:?}");
    ensure!(all.iter().all(|record| record == expected), "{all:?}");
    parity.finish();
    Ok(())
}

/// An automatic start (a command that needs the service) honors a saved
/// explicit Stop; an explicit start clears it (contracts §3.2, step 3c.1).
#[test]
fn an_automatic_start_honors_a_saved_stop() -> Result<()> {
    use airk_core::{
        install_record::StartMode, service::ControlResponse, service_lifecycle::LifecycleAction,
    };
    let owner = tempfile::tempdir()?;
    let root = common::runtime_control(owner.path(), "runtime")?;
    let dir = root.to_str().context("runtime path")?.to_owned();
    let airk = Path::new(env!("CARGO_BIN_EXE_airksvc"));
    let version = env!("CARGO_PKG_VERSION");
    let _guard = ShutdownOnDrop(dir.clone());
    let error =
        |line: airkctl::contract::ErrorLine| anyhow::anyhow!("{}: {}", line.code, line.message);
    with_lifecycle_fixture(&root, || airkctl::start::start(airk, &root, version))?
        .map_err(error)?;
    with_lifecycle_fixture(&root, || {
        airkctl::lifecycle::stop(&root, version, LifecycleAction::Stop)
    })?
    .map_err(error)?;
    // `airk mcp test` learns the reason from a role that only reads.
    let files = || -> Result<Vec<_>> {
        let mut files = std::fs::read_dir(&root)?
            .map(|entry| {
                let entry = entry?;
                let length = entry.metadata()?.len();
                Ok((entry.file_name(), length))
            })
            .collect::<Result<Vec<_>>>()?;
        files.sort();
        Ok(files)
    };
    let saved = || {
        with_lifecycle_fixture(&root, || {
            let now = std::time::Instant::now();
            assert_eq!(
                airkctl::saved_state::explicitly_stopped(airk, &root, now),
                None,
                "a deadline that has come starts no reader"
            );
            let until = now + Duration::from_secs(30);
            airkctl::saved_state::explicitly_stopped(airk, &root, until)
        })
    };
    let before = files()?;
    ensure!(saved()? == Some(true), "the saved Stop is readable");
    ensure!(files()? == before, "reading the saved Stop left a file");
    let refused = with_lifecycle_fixture(&root, || {
        airkctl::start::start_with(airk, &root, version, StartMode::Automatic)
    })?;
    let Err(line) = refused else {
        anyhow::bail!("an automatic start ran despite the saved Stop");
    };
    ensure!(line.code == "service_start_failed", "{}", line.code);
    ensure!(
        line.message.contains("airk service start"),
        "{}",
        line.message
    );
    let (code, _, _) = airkctl(&["service", "health", "--runtime-dir", &dir]);
    ensure!(
        code == 3,
        "no service runs after the refused automatic start"
    );
    let started = with_lifecycle_fixture(&root, || airkctl::start::start(airk, &root, version))?
        .map_err(error)?;
    ensure!(started.started, "an explicit start clears the saved Stop");
    let ControlResponse::Health { observation } = &started.health else {
        anyhow::bail!("start did not return Health");
    };
    let stop = with_lifecycle_fixture(&root, || {
        airkctl::lifecycle::stop(&root, version, LifecycleAction::Stop)
    })?
    .map_err(error)?;
    ensure!(
        stop.instance == observation.instance,
        "the final instance exited after Stop"
    );
    Ok(())
}

#[cfg(windows)]
mod watch_recovery {
    use super::*;
    use airk_core::{
        service::{ControlMethod as Method, ControlResponse as Response, JobKind, ProjectBinding},
        service_events::{EventKind, EventPage},
        service_watch::{WatchBackend, WatchFailure, WatchObservation},
    };
    use std::{path::PathBuf, sync::Arc};

    const DEADLINE: Duration = Duration::from_secs(90);

    struct RunningWatch {
        children: Children,
        service: Arc<common::Service>,
        source: PathBuf,
        data: PathBuf,
        project: ProjectBinding,
    }

    impl RunningWatch {
        fn new(source: &Path, owner: &Path) -> Result<Self> {
            let data = owner.join("data");
            fs::create_dir(&data)?;
            let service = qualified_process_fixture(source, &data, "watch-recovery")?;
            let watch = Self::start(source, data, service)?;
            watch.await_watch("initial native watch and scan", Self::settled)?;
            Ok(watch)
        }

        fn start(source: &Path, data: PathBuf, service: Arc<common::Service>) -> Result<Self> {
            let project = service.project.binding;
            let children = Children(vec![start_qualified(&service)?]);
            wait_ready(&service.control)?;
            let watch = Self {
                children,
                service,
                data,
                source: source.to_owned(),
                project,
            };
            let answer = watch.request(Method::ConfigureWatch {
                project,
                enabled: true,
            })?;
            ensure!(
                matches!(answer, Response::Watch { .. }),
                "watch enable: {}",
                serde_json::to_string(&answer)?
            );
            Ok(watch)
        }

        fn request(&self, method: Method) -> Result<Response> {
            self.service
                .request_until(method, Instant::now() + Duration::from_secs(10))
        }

        fn watch(&self) -> Result<WatchObservation> {
            let answer = self.request(Method::Watch {
                project: self.project,
            })?;
            let Response::Watch {
                project,
                observation,
            } = answer
            else {
                anyhow::bail!(
                    "watch observation unavailable: {}",
                    serde_json::to_string(&answer)?
                );
            };
            assert_eq!(project, self.project);
            Ok(observation)
        }

        fn settled(watch: &WatchObservation) -> bool {
            watch.backend == WatchBackend::Native
                && watch.requested_revision > 0
                && watch.requested_revision == watch.completed_revision
                && !watch.automatic_retries_exhausted
                && watch.failure.is_none()
        }

        fn await_watch(
            &self,
            label: &str,
            ready: impl Fn(&WatchObservation) -> bool,
        ) -> Result<WatchObservation> {
            observe(label, || self.watch(), ready)
        }

        fn dirs(&self) -> Result<u16> {
            let answer = self.request(Method::SourceStatus)?;
            let Response::SourceStatus {
                available: true,
                watched_directories: Some(count),
                ..
            } = answer
            else {
                anyhow::bail!(
                    "source status unavailable: {}",
                    serde_json::to_string(&answer)?
                );
            };
            Ok(count)
        }

        fn events(&self) -> Result<EventPage> {
            let answer = self.request(Method::Events {
                project: Some(self.project),
                cursor: None,
                limit: 32,
            })?;
            let Response::Events { page } = answer else {
                anyhow::bail!(
                    "project events unavailable: {}",
                    serde_json::to_string(&answer)?
                );
            };
            ensure!(
                page.next.is_none() && !page.retained_prefix_lost,
                "incomplete events: {page:?}"
            );
            Ok(page)
        }

        fn reconciles_since(&self, after: u64) -> Result<(u64, usize)> {
            let page = self.events()?;
            let count = page
                .events
                .iter()
                .filter(|event| {
                    event.sequence > after
                        && event.kind == EventKind::JobPending
                        && event.job_kind == Some(JobKind::Reconcile)
                })
                .count();
            Ok((page.snapshot_through, count))
        }

        fn assert_published_line(&self, path: &str, line: &str, expected: &str) -> Result<()> {
            let folder = self.service.folder();
            let reply = self
                .service
                .ask(&["read", path, "--in", &folder, "--lines", line])?;
            assert_eq!(reply["path"], path, "{reply}");
            let text = reply["text"]
                .as_str()
                .context("published line was missing")?;
            assert_eq!(text.lines().collect::<Vec<_>>(), [expected], "{reply}");
            Ok(())
        }

        fn stop(&mut self) -> Result<()> {
            let answer = self.request(Method::Shutdown)?;
            ensure!(
                matches!(answer, Response::Stopping),
                "shutdown: {}",
                serde_json::to_string(&answer)?
            );
            ensure!(
                wait_exit(self.children.0.last_mut().context("owned service child")?)?,
                "service did not drain"
            );
            drop(airk_store::service::SourceWatchLease::acquire(
                &self.service.control,
            )?);
            Ok(())
        }

        fn finish(mut self) -> Result<()> {
            self.stop()?;
            finish_qualified_process_fixture(&self.service)
        }
    }

    fn observe<T: std::fmt::Debug>(
        label: &str,
        mut read: impl FnMut() -> Result<T>,
        ready: impl Fn(&T) -> bool,
    ) -> Result<T> {
        let until = Instant::now() + DEADLINE;
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_time()
            .build()?;
        let mut polls =
            runtime.block_on(async { tokio::time::interval(Duration::from_millis(100)) });
        loop {
            runtime.block_on(polls.tick());
            let seen = read()?;
            if ready(&seen) {
                eprintln!("{label}: {seen:?}");
                return Ok(seen);
            }
            ensure!(Instant::now() < until, "awaiting {label}: {seen:?}");
        }
    }

    fn fixture_source(owner: &Path) -> Result<PathBuf> {
        let source = owner.join("Watch-Source");
        fs::create_dir(&source)?;
        fs::write(source.join("initial.txt"), "initial copper lighthouse\n")?;
        Ok(source)
    }

    #[test]
    fn trim_watch_recreates_a_deleted_root_without_repeating_reconciles() -> Result<()> {
        let owner = tempfile::tempdir()?;
        let source = fixture_source(owner.path())?;
        let watch = RunningWatch::new(&source, owner.path())?;
        let before = watch.events()?.snapshot_through;
        fs::remove_file(source.join("initial.txt"))?;
        fs::remove_dir(&source)?;
        // A sample can report the failure before the traversal that follows it.
        let gone = watch.await_watch("removed root", |sample| {
            sample.failure == Some(WatchFailure::RootUnavailable)
                && sample
                    .traversal
                    .as_ref()
                    .is_some_and(|traversal| traversal.incomplete_roots == [0])
        })?;
        assert_eq!(gone.native_roots, 0);

        // Wait for a second completed traversal of the missing root. The refresh
        // period is ten seconds, and consecutive failure observations must not spin.
        let at = gone
            .traversal_observed_unix_ms
            .context("missing root traversal date")?;
        let next = watch.await_watch("second missing-root traversal", |sample| {
            sample
                .traversal_observed_unix_ms
                .is_some_and(|date| date > at)
        })?;
        let elapsed = next.traversal_observed_unix_ms.unwrap() - at;
        ensure!(
            elapsed >= 8_000,
            "missing-root traversal loop repeated after {elapsed} ms"
        );

        let (while_missing, missing_jobs) = watch.reconciles_since(before)?;
        ensure!(
            missing_jobs <= 3,
            "missing root repeated reconcile jobs: {missing_jobs}"
        );

        fs::create_dir(&source)?;
        fs::write(source.join("restored.txt"), "restored turquoise beacon\n")?;
        watch.await_watch("recreated root reconciled", |sample| {
            RunningWatch::settled(sample) && sample.completed_revision > next.requested_revision
        })?;
        let (_, recovery_jobs) = watch.reconciles_since(while_missing)?;
        ensure!(
            (1..=3).contains(&recovery_jobs),
            "root recovery reconcile jobs: {recovery_jobs}"
        );
        eprintln!("root reconcile jobs: missing={missing_jobs}, recovery={recovery_jobs}");
        // Recreating the source changes its reviewed root identity. Inspect
        // the committed publication without renewing or bypassing the scoped grant.
        {
            let observer =
                airk_kernel::Kernel::open_existing_service_observer(&watch.service.project)?;
            let published = observer.refresh_service_snapshot()?;
            assert_eq!(published.list_files("", 2, 4096)?.paths, ["restored.txt"]);
        }
        watch.finish()
    }

    #[test]
    fn trim_watch_follows_a_git_checkout_that_removes_many_directories() -> Result<()> {
        let owner = tempfile::tempdir()?;
        let source = fixture_source(owner.path())?;
        let git = |args: &[&str]| -> Result<()> {
            let mut command = Command::new("git");
            common::reviewed::git_environment(&mut command, owner.path());
            let output = command
                .current_dir(&source)
                .args([
                    "-c",
                    "user.name=Watch Fixture",
                    "-c",
                    "user.email=fixture@example.invalid",
                    "-c",
                    "commit.gpgsign=false",
                ])
                .args(args)
                .output()?;
            ensure!(
                output.status.success(),
                "git {args:?}: {}",
                String::from_utf8_lossy(&output.stderr)
            );
            Ok(())
        };
        git(&["init", "--initial-branch=small"])?;
        git(&["add", "initial.txt"])?;
        git(&["commit", "-m", "Small tree"])?;
        git(&["switch", "-c", "large"])?;
        for index in 0..32 {
            let dir = source.join(format!("branch-{index}"));
            fs::create_dir(&dir)?;
            fs::write(
                dir.join("tracked.txt"),
                format!("large checkout entry {index}\n"),
            )?;
        }
        git(&["add", "--all"])?;
        git(&["commit", "-m", "Large tree"])?;

        let watch = RunningWatch::new(&source, owner.path())?;
        let before = watch.watch()?;
        let large = observe(
            "large checkout registration",
            || watch.dirs(),
            |count| *count == 33,
        )?;
        assert_eq!(watch.service.published_status()?["files"], 33);
        let before_checkout = watch.events()?.snapshot_through;
        git(&["switch", "small"])?;
        assert!((0..32).all(|index| !source.join(format!("branch-{index}")).exists()));
        let small = observe(
            "small checkout registration",
            || watch.dirs(),
            |count| *count == 1,
        )?;
        assert_eq!(large - small, 32);
        watch.await_watch("small checkout reconciled", |sample| {
            RunningWatch::settled(sample) && sample.completed_revision > before.completed_revision
        })?;
        let (_, jobs) = watch.reconciles_since(before_checkout)?;
        ensure!(
            (1..=3).contains(&jobs),
            "branch switch reconcile jobs: {jobs}"
        );
        assert_eq!(watch.service.published_status()?["files"], 1);
        eprintln!("branch switch reconcile jobs: {jobs}; published file count: 1");
        watch.finish()
    }

    #[test]
    fn trim_watch_drains_during_a_source_write_and_restarts_on_the_saved_change() -> Result<()> {
        use std::io::Write;
        let owner = tempfile::tempdir()?;
        let source = fixture_source(owner.path())?;
        let mut watch = RunningWatch::new(&source, owner.path())?;
        let resume_from = watch.events()?.snapshot_through;

        // Hold the file open with its first write flushed while shutdown is
        // admitted. The second write follows admission on that same handle.
        let mut file = fs::File::create(watch.source.join("during-stop.txt"))?;
        writeln!(file, "the writer is still active")?;
        file.flush()?;
        let answer = watch.request(Method::Shutdown)?;
        ensure!(
            matches!(answer, Response::Stopping),
            "shutdown with writer open: {}",
            serde_json::to_string(&answer)?
        );
        writeln!(file, "final cobalt lantern")?;
        file.sync_all()?;
        drop(file);

        ensure!(
            wait_exit(watch.children.0.last_mut().context("owned service child")?)?,
            "shutdown did not drain"
        );
        drop(airk_store::service::SourceWatchLease::acquire(
            &watch.service.control,
        )?);
        let stopped_revision =
            airk_store::service::registry::ServiceRegistry::open_saved(&watch.service.control)?
                .watch(watch.project)?
                .observation
                .completed_revision;
        watch.children.0.push(start_qualified(&watch.service)?);
        wait_ready(&watch.service.control)?;
        watch.await_watch("post-shutdown reconciliation", |sample| {
            RunningWatch::settled(sample) && sample.completed_revision > stopped_revision
        })?;
        watch.assert_published_line("during-stop.txt", "2:2", "final cobalt lantern")?;
        let (_, accepted) = watch.reconciles_since(resume_from)?;
        ensure!(
            (1..=3).contains(&accepted),
            "shutdown repeated reconciliation requests: {accepted}"
        );
        watch.finish()
    }

    #[test]
    fn trim_watch_accepts_the_real_root_through_a_case_variant_spelling() -> Result<()> {
        let owner = tempfile::tempdir()?;
        let source = fixture_source(owner.path())?;
        let variant = source.with_file_name("wATCH-sOURCE");
        assert_ne!(source, variant);
        assert_eq!(source.canonicalize()?, variant.canonicalize()?);
        let data = owner.path().join("data");
        fs::create_dir(&data)?;
        let service = qualified_process_fixture(&variant, &data, "watch-recovery")?;
        let stored = PathBuf::from(&service.project.root);
        assert_eq!(stored, source.canonicalize()?);

        // The native setup has stored the original on-disk spelling. A
        // case-only rename while that service is stopped leaves a live
        // case-variant root for the watcher to resolve on startup.
        fs::rename(&source, &variant)?;
        let actual = stored.canonicalize()?;
        assert_eq!(actual.file_name(), variant.file_name());
        assert_ne!(stored.file_name(), actual.file_name());
        eprintln!("case-variant source: stored={stored:?}, on disk={actual:?}");
        let watch = RunningWatch::start(&variant, data, service)?;
        let before = watch.await_watch("native watch of the case-variant root", |sample| {
            sample.backend == WatchBackend::Native && sample.requested_revision >= 2
        })?;
        fs::write(variant.join("after.txt"), "distinct green headlamp\n")?;
        let noticed = watch.await_watch("write noticed while the spelling differs", |sample| {
            sample.backend == WatchBackend::Native
                && sample.requested_revision > before.requested_revision
        })?;
        assert_eq!(noticed.completed_revision, before.completed_revision);

        // Source admission requires the exact recorded spelling. Restore it
        // while monitoring is live without writing the file a second time.
        fs::rename(&variant, &source)?;
        assert_eq!(stored.canonicalize()?, stored);
        watch.await_watch(
            "case-variant write reconciled after restoring spelling",
            |sample| {
                RunningWatch::settled(sample)
                    && sample.completed_revision >= noticed.requested_revision
            },
        )?;
        watch.assert_published_line("after.txt", "1:1", "distinct green headlamp")?;
        watch.finish()
    }

    #[test]
    fn trim_watch_retries_a_refresh_after_the_storage_ledger_is_unlocked() -> Result<()> {
        let owner = tempfile::tempdir()?;
        let source = fixture_source(owner.path())?;
        let watch = RunningWatch::new(&source, owner.path())?;
        let before = watch.watch()?.completed_revision;
        let cursor = watch.events()?.snapshot_through;
        let lock = fs::OpenOptions::new()
            .read(true)
            .write(true)
            .open(watch.data.join(".quota-1.4/ledger.lock"))?;
        lock.try_lock()?;
        fs::write(
            source.join("busy.txt"),
            "changed while quota accounting is busy\n",
        )?;

        let recovered = observe(
            "held quota ledger interrupts the first refresh claim",
            || watch.events(),
            |page| {
                page.events.iter().any(|event| {
                    event.sequence > cursor
                        && event.kind == EventKind::JobRunning
                        && event.job_kind == Some(JobKind::Reconcile)
                        && event.attempts == Some(2)
                })
            },
        )?;
        let claims: Vec<_> = recovered
            .events
            .iter()
            .filter(|event| {
                event.sequence > cursor
                    && event.kind == EventKind::JobRunning
                    && event.job_kind == Some(JobKind::Reconcile)
            })
            .collect();
        // An interrupted claim is recovered under the original durable receipt.
        // Releasing the lock only after the second claim proves an actual retry.
        assert_eq!(claims.len(), 2, "{claims:?}");
        let first = claims[0];
        let second = claims[1];
        assert!(first.job.is_some() && first.job == second.job, "{claims:?}");
        assert_eq!(first.attempts, Some(1));
        assert_eq!(second.attempts, Some(2));
        assert!(
            recovered.events.iter().any(|event| {
                event.sequence > first.sequence
                    && event.sequence < second.sequence
                    && event.job == first.job
                    && event.kind == EventKind::JobPending
            }),
            "the first claim did not return to pending"
        );
        assert_eq!(watch.watch()?.completed_revision, before);
        lock.unlock()?;

        watch.await_watch("automatic retry reconciles the saved change", |sample| {
            RunningWatch::settled(sample) && sample.completed_revision > before
        })?;
        let events = watch.events()?;
        ensure!(
            events
                .events
                .iter()
                .any(|event| event.sequence > second.sequence
                    && event.kind == EventKind::JobSucceeded
                    && event.job == second.job
                    && event.attempts == Some(2)),
            "the second claim did not settle its original receipt: {events:?}"
        );
        assert_eq!(watch.service.published_status()?["files"], 2);
        watch.finish()
    }
}

/// Real service + worker process end-to-end proof for Slice A:
/// 1. An automatic integrity check starts and enters SQLite `verify_database`.
/// 2. While held inside SQLite, a folder policy change is drafted and applied;
///    the supervisor wakes the worker, SQLite interrupts the check cleanly,
///    and the change applies and settles.
/// 3. After the change settles, the automatic integrity check becomes due
///    again and runs a new Verify job to completion.
#[test]
fn automatic_check_yields_to_policy_change_and_runs_again_in_real_worker() -> Result<()> {
    use airk_core::{
        catalog_fences::FenceObservation,
        catalog_management::{CatalogItem, CatalogKind, CatalogPageRequest},
        catalog_source_draft::{SourceMutationDraftSelection, SourceMutationSelection},
        identity::{Incarnation, Sha256Digest},
        index_catalog::PathScope,
        service::{ControlMethod, ControlResponse, JobKind, JobOutcome, JobState, RequestKey},
    };
    use airk_store::service::registry::ServiceRegistry;
    use rusqlite::OptionalExtension;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    let source = tempfile::tempdir()?;
    let data = tempfile::tempdir()?;
    let agent_home = tempfile::tempdir()?;
    fs::create_dir_all(source.path().join("api"))?;
    fs::create_dir_all(source.path().join("private"))?;
    let visible = "pub fn visible_symbol() -> u32 { 1 }\n";
    let secret = "pub fn secret_symbol() -> u32 { 2 }\n";
    fs::write(source.path().join("api/visible.rs"), visible)?;
    fs::write(source.path().join("private/secret.rs"), secret)?;

    let runtime = tokio::runtime::Runtime::new()?;
    let listener = runtime.block_on(tokio::net::TcpListener::bind(("127.0.0.1", 0)))?;
    let port = listener.local_addr()?.port().to_string();
    let home = agent_home.path().to_string_lossy().into_owned();
    let service = common::Service::reviewed_with_env(
        source.path(),
        data.path(),
        "yield-e2e",
        &[
            ("AIRK_TEST_VERIFY_RENDEZVOUS_PORT", &port),
            ("HOME", &home),
            ("CODEX_HOME", &home),
            ("CLAUDE_CONFIG_DIR", &home),
            ("COPILOT_HOME", &home),
        ],
    );
    let project = service.project.binding;
    let index_id = service.reviewed_scope().index_id;

    // The first index makes the automatic check due at once. Wait for the job
    // alone: `index` would also wait for a check that has already started, and
    // that check waits for the listener below.
    let job = service.submit(JobKind::Index)?;
    let job = service.wait_outcome_until(job.id, Instant::now() + Duration::from_secs(60));
    ensure!(
        matches!(job.outcome, Some(JobOutcome::Succeeded { .. })),
        "the first index failed: {job:?}"
    );

    runtime.block_on(async {
        // 1. Hold the real worker's automatic check inside SQLite verify_database.
        let (first_verify_conn, _) = tokio::time::timeout(Duration::from_secs(60), async {
            let (mut socket, addr) = listener.accept().await?;
            assert_eq!(socket.read_u8().await?, b'v');
            socket.write_all(b"h").await?;
            Result::<_>::Ok((socket, addr))
        })
        .await
        .context("first automatic Verify job did not reach SQLite verify_database")??;

        let first_verify_id = {
            let deadline = Instant::now() + Duration::from_secs(15);
            loop {
                let sql =
                    rusqlite::Connection::open(service.control.join("service-1.4.sqlite3"))?;
                let found: Option<String> = sql
                    .query_row(
                        "SELECT j.id FROM service_jobs j
                         JOIN service_background_audit a ON a.job = j.id
                         WHERE j.project=?1 AND j.kind='verify' AND j.state='running' AND a.manual=0",
                        [project.to_string()],
                        |row| row.get(0),
                    )
                    .optional()
                    .context("read the running automatic Verify job")?;
                if let Some(id) = found {
                    break id.parse::<Sha256Digest>()?;
                }
                ensure!(
                    Instant::now() < deadline,
                    "running automatic Verify job not observed in registry"
                );
                tokio::time::sleep(Duration::from_millis(20)).await;
            }
        };

        // 2. Preview and apply a folder policy change while the automatic check is held in SQLite.
        let epoch_reply =
            crate::common::registry::request(&service.control, ControlMethod::RequestEpoch).await?;
        let ControlResponse::RequestEpoch { namespace, epoch } = epoch_reply else {
            anyhow::bail!(
                "request epoch refused: {}",
                serde_json::to_string(&epoch_reply)?
            );
        };
        let list_reply = crate::common::registry::request(
            &service.control,
            ControlMethod::CatalogPage {
                request: CatalogPageRequest {
                    kind: CatalogKind::Sources,
                    index_id: Some(index_id),
                    project_id: None,
                    after: None,
                    expected_catalog_revision: None,
                    limit: 8,
                    max_bytes: airk_core::catalog_management::MAX_PAGE_BYTES,
                },
            },
        )
        .await?;
        let ControlResponse::CatalogPage { page, .. } = list_reply else {
            anyhow::bail!(
                "catalog sources list refused: {}",
                serde_json::to_string(&list_reply)?
            );
        };
        let source_root_id = page
            .items
            .iter()
            .find_map(|item| match item {
                CatalogItem::Source(source_item) if source_item.index_id == index_id => {
                    Some(source_item.id)
                }
                _ => None,
            })
            .context("index source root missing")?;
        let selection = SourceMutationDraftSelection {
            key: RequestKey {
                namespace,
                epoch,
                nonce: Incarnation::from_bytes([81; 16]),
            },
            expected_catalog_revision: page.revision,
            index_id,
            change: SourceMutationSelection::TrimPath {
                source_root_id,
                kind: PathScope::Subtree,
                path: "private".into(),
            },
        };
        let draft_reply = crate::common::registry::request(
            &service.control,
            ControlMethod::CatalogSourceMutationDraft { selection },
        )
        .await?;
        let ControlResponse::CatalogSourceMutationDraft { draft, .. } = draft_reply else {
            anyhow::bail!(
                "policy draft refused while automatic check running: {}",
                serde_json::to_string(&draft_reply)?
            );
        };
        draft.validate()?;

        let mut apply_reply = crate::common::registry::request(
            &service.control,
            ControlMethod::CatalogApply {
                request: draft.request.clone(),
                preview_digest: draft.preview_digest,
            },
        )
        .await?;
        let apply_deadline = Instant::now() + Duration::from_secs(60);
        loop {
            match &apply_reply {
                ControlResponse::CatalogApplied { .. }
                | ControlResponse::CatalogReceipt {
                    receipt: Some(_),
                    fence: Some(FenceObservation::Applied(_)),
                } => break,
                ControlResponse::CatalogOutcomeUnknown { .. }
                | ControlResponse::CatalogReceipt {
                    receipt: None,
                    fence: Some(FenceObservation::Pending(_)),
                } => {}
                other => anyhow::bail!(
                    "policy apply refused while automatic check yielded: {}",
                    serde_json::to_string(other)?
                ),
            }
            ensure!(
                Instant::now() < apply_deadline,
                "policy apply did not settle: {}",
                serde_json::to_string(&apply_reply)?
            );
            tokio::time::sleep(Duration::from_millis(25)).await;
            apply_reply = crate::common::registry::request(
                &service.control,
                ControlMethod::CatalogReceipt {
                    caller: draft.request.caller,
                    key: draft.request.key.clone(),
                },
            )
            .await?;
        }
        drop(first_verify_conn);

        // Wait for the Configure job triggered by the policy change to finish.
        let policy_deadline = Instant::now() + Duration::from_secs(60);
        loop {
            let status_reply = crate::common::registry::request(
                &service.control,
                ControlMethod::CatalogPolicyStatus { index_id },
            )
            .await?;
            let ControlResponse::CatalogPolicyStatus {
                snapshot: Some(snapshot),
                ..
            } = status_reply
            else {
                anyhow::bail!(
                    "policy status omitted snapshot: {}",
                    serde_json::to_string(&status_reply)?
                );
            };
            snapshot.validate()?;
            let job_reply = crate::common::registry::request(
                &service.control,
                ControlMethod::Job { id: snapshot.job },
            )
            .await?;
            let ControlResponse::Job { job } = job_reply else {
                anyhow::bail!(
                    "policy job status refused: {}",
                    serde_json::to_string(&job_reply)?
                );
            };
            if let Some(outcome) = job.outcome {
                ensure!(
                    matches!(outcome, JobOutcome::Succeeded { .. }),
                    "policy Configure job failed: {outcome:?}; policy: {snapshot:?}"
                );
                if snapshot.application.is_some()
                    && snapshot
                        .policy
                        .denies
                        .iter()
                        .any(|rule| rule.path == "private")
                {
                    break;
                }
            }
            ensure!(
                Instant::now() < policy_deadline,
                "policy change did not finish Configure: {snapshot:?}"
            );
            tokio::time::sleep(Duration::from_millis(25)).await;
        }

        // The interrupted automatic check settled as Canceled (yielded), never Failed.
        let first_record = ServiceRegistry::open_saved(&service.control)?.job(first_verify_id)?;
        assert_eq!(
            first_record.state,
            JobState::Canceled,
            "yielding automatic check should settle as Canceled: {first_record:?}"
        );

        // 3. After the change settles, the automatic check runs again and succeeds.
        let (second_verify_conn, _) = tokio::time::timeout(Duration::from_secs(60), async {
            let (mut socket, addr) = listener.accept().await?;
            assert_eq!(socket.read_u8().await?, b'v');
            socket.write_all(b"g").await?;
            Result::<_>::Ok((socket, addr))
        })
        .await
        .context("second automatic Verify job did not start after policy change")??;
        drop(second_verify_conn);

        let verify_deadline = Instant::now() + Duration::from_secs(60);
        loop {
            let sql = rusqlite::Connection::open(service.control.join("service-1.4.sqlite3"))?;
            let succeeded: Option<String> = sql
                .query_row(
                    "SELECT id FROM service_jobs
                     WHERE project=?1 AND kind='verify' AND state='succeeded' AND id<>?2
                     ORDER BY seq DESC LIMIT 1",
                    rusqlite::params![project.to_string(), first_verify_id.to_string()],
                    |row| row.get(0),
                )
                .optional()
                .context("read the second automatic Verify job")?;
            if succeeded.is_some() {
                break;
            }
            ensure!(
                Instant::now() < verify_deadline,
                "automatic Verify job did not run again to completion after folder change"
            );
            tokio::time::sleep(Duration::from_millis(25)).await;
        }
        Ok::<_, anyhow::Error>(())
    })?;

    service.shutdown_reviewed()?;
    assert_eq!(
        fs::read_to_string(source.path().join("api/visible.rs"))?,
        visible
    );
    assert_eq!(
        fs::read_to_string(source.path().join("private/secret.rs"))?,
        secret
    );
    Ok(())
}
