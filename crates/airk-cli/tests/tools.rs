// SPDX-License-Identifier: Apache-2.0
use serde_json::{Value, json};
mod common;
use common::parity::{CLOCK_FIELDS, Parity};
use std::{
    fs,
    path::Path,
    process::{Command, Output},
};

/// The complete native Help envelope of a service that holds no folder.
fn bare_help_reply(service: &common::BareService, arguments: Value) -> anyhow::Result<Value> {
    let response = current_native(
        &service.control,
        airk_core::service::ControlMethod::AgentTool {
            name: "airk_help".into(),
            arguments: serde_json::from_value(arguments)?,
            scope: None,
            workspace: None,
            usage_client: airk_core::usage::ClientFamily::Unknown,
            read_attempt: common::registry::read_attempt(
                std::time::Instant::now() + airk_core::read_attempt::MAX_READ_BUDGET,
            )?,
        },
    )?;
    let airk_core::service::ControlResponse::ToolResult { result } = response else {
        anyhow::bail!("help refused: {}", serde_json::to_string(&response)?);
    };
    Ok(result)
}

fn bare_help(service: &common::BareService, arguments: Value) -> anyhow::Result<Value> {
    common::native::body(&bare_help_reply(service, arguments)?)
}

#[test]
fn help_answers_without_a_folder() {
    let service = common::BareService::start();
    let help = bare_help(&service, json!({})).unwrap();
    let topics: Vec<_> = help["topics"]
        .as_array()
        .unwrap()
        .iter()
        .map(|topic| topic["id"].as_str().unwrap())
        .collect();
    assert_eq!(
        topics,
        ["overview", "topics", "cli", "commands", "tools", "glossary"]
    );
    let documents = help["documents"].as_array().unwrap();
    assert!(documents.len() >= 25);
    for id in ["searching", "agents", "index-exclude", "mcp"] {
        assert!(documents.iter().any(|document| document == id), "{id}");
    }
    let help = bare_help(&service, json!({"command":"airk mcp connect"})).unwrap();
    assert!(
        help["content"]
            .as_str()
            .unwrap()
            .contains("--in <FOLDER-OR-GROUP>")
    );
}

#[test]
fn native_health_progress_and_watch_keep_the_project_identity() {
    let root = tempfile::tempdir().unwrap();
    let state = tempfile::tempdir().unwrap();
    fs::write(
        root.path().join("README.md"),
        "# Fixture\nAuthenticate the local account.\n",
    )
    .unwrap();
    let service = common::Service::reviewed(root.path(), state.path(), "tools-test");
    service.index().unwrap();
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(60);
    // An accepted Index job can finish before its setup/source continuations.
    // Settle the owned native work before asserting running-worker diagnostics.
    service.settle_reviewed_index(deadline).unwrap();
    use airk_core::service::{ControlMethod, ControlResponse};
    let health = match service
        .request_until(ControlMethod::Health, deadline)
        .unwrap()
    {
        ControlResponse::Health { observation } => observation,
        _ => panic!("native health unavailable"),
    };
    let worker = match service
        .request_until(
            ControlMethod::Worker {
                project: service.project.binding,
            },
            deadline,
        )
        .unwrap()
    {
        ControlResponse::Worker {
            project,
            identity: Some(identity),
            ..
        } => {
            assert_eq!(project, service.project.binding);
            identity
        }
        _ => panic!("native worker identity unavailable"),
    };
    assert_eq!(worker.project, service.project.binding);
    assert_eq!(worker.service, health.instance);
    assert_eq!(health.version, env!("CARGO_PKG_VERSION"));
    // The current single executable is the actual service image. Do not invent
    // a scoped worker/front-end process report that the native API withholds.
    use sha2::{Digest, Sha256};
    let expected_image = format!(
        "{:x}",
        Sha256::digest(fs::read(env!("CARGO_BIN_EXE_airksvc")).unwrap())
    );
    assert_eq!(
        serde_json::to_value(&health).unwrap()["executable_sha256"],
        expected_image
    );
    let version =
        common::read_retry::once_until(&*common::ctl::Ctl::new().arg("--version"), deadline)
            .unwrap();
    assert!(version.status.success());
    assert!(
        String::from_utf8(version.stdout)
            .unwrap()
            .contains(env!("CARGO_PKG_VERSION"))
    );
    match service
        .request_until(
            ControlMethod::Progress {
                project: worker.project,
            },
            deadline,
        )
        .unwrap()
    {
        ControlResponse::Progress {
            project,
            pending_job,
            queued_jobs,
            observation,
            ..
        } => {
            assert_eq!(project, worker.project);
            assert!(pending_job.is_none_or(|job| job.project == worker.project));
            assert!(queued_jobs.iter().all(|job| job.project == worker.project));
            assert!(
                observation.is_none_or(|sample| sample.worker.project == worker.project
                    && sample.job.project == worker.project)
            );
        }
        _ => panic!("native work observation unavailable"),
    }
    match service
        .request_until(
            ControlMethod::Watch {
                project: worker.project,
            },
            deadline,
        )
        .unwrap()
    {
        ControlResponse::Watch {
            project,
            observation,
        } => {
            assert_eq!(project, worker.project);
            observation.validate().unwrap();
            assert!(serde_json::to_value(observation).unwrap()["enabled"].is_boolean());
        }
        _ => panic!("native watch observation unavailable"),
    }
}

#[test]
fn native_agent_help_refuses_an_unsupported_detail_selector_without_a_folder() {
    let service = common::BareService::start();
    let ok = bare_help_reply(&service, json!({"topic":"getting-started"})).unwrap();
    assert_eq!(ok["isError"], false, "{ok}");
    assert_eq!(ok["structuredContent"]["topic"], "getting-started");

    let result =
        bare_help_reply(&service, json!({"topic":"getting-started","detail":"full"})).unwrap();
    let expected = json!({
        "schema":1,"version":env!("CARGO_PKG_VERSION"),
        "error":{"code":"invalid_help_arguments"},
        "guidance":"Call airk_help with no arguments for the topic catalog; airk help --all lists every command."
    });
    let value: Value =
        serde_json::from_str(result["content"][0]["text"].as_str().unwrap()).unwrap();
    assert_eq!(result["isError"], true);
    assert_eq!(value, expected);
    assert_eq!(result["structuredContent"], expected);
}

fn current_native(
    control: &Path,
    method: airk_core::service::ControlMethod,
) -> anyhow::Result<airk_core::service::ControlResponse> {
    current_native_until(
        control,
        method,
        std::time::Instant::now() + std::time::Duration::from_secs(60),
    )
}

fn current_native_until(
    control: &Path,
    method: airk_core::service::ControlMethod,
    deadline: std::time::Instant,
) -> anyhow::Result<airk_core::service::ControlResponse> {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()?
        .block_on(common::registry::request_until(
            control,
            None,
            method,
            deadline.into(),
        ))
}

#[test]
fn a_registration_resolves_only_for_its_exact_folder() -> anyhow::Result<()> {
    use airk_core::service::{ControlMethod, ControlResponse, ResolveTarget};
    let root = tempfile::tempdir()?;
    let state = tempfile::tempdir()?;
    let service = common::Service::reviewed(root.path(), state.path(), "ctl-resolve");
    let target = ResolveTarget::Registration {
        root: service.project.root.clone(),
        data_root: service.project.data_root.clone(),
        collection: "ctl-resolve".into(),
    };
    let ControlResponse::Resolved { registration } =
        current_native(&service.control, ControlMethod::ResolveProject { target })?
    else {
        panic!("canonical folder resolution failed");
    };
    assert_eq!(
        serde_json::to_value(&registration)?,
        serde_json::to_value(&service.project)?
    );
    let elsewhere = tempfile::tempdir()?;
    let missing = elsewhere.path().to_str().unwrap();
    let expected = current_native(
        &service.control,
        ControlMethod::ResolveProject {
            target: ResolveTarget::Registration {
                root: missing.into(),
                data_root: registration.data_root.clone(),
                collection: "ctl-resolve".into(),
            },
        },
    )?;
    assert_eq!(
        serde_json::to_value(expected)?,
        json!({"status":"failure","code":"project_not_registered"}),
        "native registration lookup must preserve its current M1 refusal"
    );
    Ok(())
}

#[tokio::test(start_paused = true)]
async fn busy_registry_observations_honor_the_original_deadline() -> anyhow::Result<()> {
    use airk_core::{
        identity::{Incarnation, Sha256Digest},
        service::{ControlMethod as Method, ControlResponse as Response, ManagementRetry},
    };
    use common::registry;
    use std::{num::NonZeroU64, time::Duration};
    use tokio::time::Instant;

    let start = Instant::now();
    let namespace = Incarnation::from_bytes([0x33; 16]);
    let pause = Method::Pause {
        project: Sha256Digest::from_bytes([0x65; 32]),
        paused: true,
    };
    for (request, budget, expected_calls, settles) in [
        (Method::RequestEpoch, Duration::from_millis(101), 2, true),
        (Method::RequestEpoch, Duration::from_millis(100), 1, false),
        (pause, Duration::from_millis(101), 1, false),
    ] {
        let began = Instant::now();
        let expected = serde_json::to_value(&request)?;
        let mut calls = 0;
        let reply = registry::settle(request, began + budget, |actual| {
            assert_eq!(serde_json::to_value(actual).unwrap(), expected);
            calls += 1;
            assert_eq!(
                Instant::now().duration_since(began),
                Duration::from_millis(if calls == 1 { 0 } else { 100 })
            );
            std::future::ready(Ok(if calls == 1 {
                Response::Retry(ManagementRetry {
                    code: "registry_busy".into(),
                    retry_after_ms: NonZeroU64::new(100).unwrap(),
                })
            } else {
                Response::RequestEpoch {
                    namespace,
                    epoch: 7,
                }
            }))
        })
        .await?;
        assert_eq!(calls, expected_calls);
        if settles {
            assert!(matches!(reply, Response::RequestEpoch { epoch: 7, .. }));
        } else {
            assert!(matches!(reply, Response::Retry(ref retry) if retry.code == "registry_busy"));
        }
    }
    assert_eq!(
        Instant::now().duration_since(start),
        Duration::from_millis(100)
    );
    Ok(())
}

/// Hold the first scoped catalog observation beyond its reply deadline. The
/// fixture must obtain a fresh observation of the same index and revision.
#[tokio::test(start_paused = true)]
async fn delayed_fixture_catalog_detail_observes_the_retained_registration() -> anyhow::Result<()> {
    use airk_core::{
        catalog_management::{CatalogDetail, CatalogEntity, CatalogItem},
        identity::Incarnation,
        index_catalog::{CatalogRevision, IndexDefinition, IndexId, SourceImportState},
        service::{ControlMethod as Method, ControlResponse as Response, ProjectRegistration},
    };
    use common::registry;
    use tokio::time::{Instant, timeout};

    let namespace = Incarnation::from_bytes([0x57; 16]);
    let id = IndexId::from_identity(Incarnation::from_bytes([0x58; 16]));
    let revision = CatalogRevision::try_from(9)?;
    let registration = ProjectRegistration::new(
        "/fixture/source".into(),
        "/fixture/data".into(),
        "catalog-delay".into(),
    )?;
    let detail = CatalogDetail {
        namespace,
        revision,
        item: Some(CatalogItem::Index(IndexDefinition {
            id,
            name: "Fixture index".into(),
            backing: registration.clone(),
            definition_revision: revision,
            source_revision: revision,
            policy: None,
            tombstone: false,
            source_import: SourceImportState::Complete,
            description: None,
            index_data: None,
        })),
    };
    let request = Method::CatalogDetail {
        entity: CatalogEntity::Index { id },
        expected_catalog_revision: Some(revision),
    };
    let wire = serde_json::to_value(&request)?;
    let calls = std::cell::Cell::new(0);
    let saw_unknown = std::cell::Cell::new(false);
    let response = registry::settle(
        request,
        Instant::now() + std::time::Duration::from_secs(10),
        |method| async {
            assert_eq!(serde_json::to_value(method)?, wire);
            calls.set(calls.get() + 1);
            let (reply, received) = tokio::sync::oneshot::channel();
            let observed = Response::CatalogDetail {
                detail: detail.clone(),
                capabilities: airk_store::service::registry::catalog::capabilities(),
            };
            if calls.get() == 1 {
                let result = timeout(std::time::Duration::from_secs(3), received).await;
                assert!(result.is_err());
                assert!(
                    reply.send(observed).is_err(),
                    "the expired request received its late reply"
                );
                let unknown = Response::Failure {
                    code: registry::UNKNOWN.into(),
                };
                saw_unknown.set(registry::unknown(&unknown));
                Ok(unknown)
            } else {
                assert!(reply.send(observed).is_ok());
                Ok(received.await?)
            }
        },
    )
    .await?;
    assert!(saw_unknown.get());
    assert_eq!(calls.get(), 2);
    let Response::CatalogDetail {
        detail: settled, ..
    } = response
    else {
        anyhow::bail!("the delayed catalog detail did not settle");
    };
    assert_eq!(settled, detail);
    assert!(
        matches!(settled.item, Some(CatalogItem::Index(index)) if index.backing == registration)
    );
    Ok(())
}

#[tokio::test(start_paused = true)]
async fn delayed_registry_replies_follow_operation_contracts() -> anyhow::Result<()> {
    use airk_core::{
        agent_assist::settings::{SettingChange, SettingsApply},
        identity::{Incarnation, Sha256Digest},
        native_reads::NativeRead,
        service::{
            ControlMethod as Method, ControlResponse as Response, JobKind, RequestKey, WindowLease,
        },
        usage::ClientFamily,
    };
    use common::registry;
    use std::{collections::VecDeque, future::pending, time::Duration};
    use tokio::time::{Instant, timeout};

    let nonce = Incarnation::from_bytes([0x61; 16]);
    let caller = Incarnation::from_bytes([0x62; 16]);
    let project = Sha256Digest::from_bytes([0x65; 32]);
    let key = RequestKey {
        namespace: Incarnation::from_bytes([0x63; 16]),
        epoch: 7,
        nonce,
    };
    let prepare = Method::ClientRequestPrepare {
        caller,
        key: key.clone(),
        request: Box::new(Method::Enqueue {
            project,
            caller,
            key,
            kind: JobKind::Inspect,
        }),
    };
    let read = Method::NativeRead {
        project,
        request: NativeRead::PrepareInputFile {
            path: "/fixture/private.rs".into(),
            max_source_bytes: 4096,
        },
        usage_client: ClientFamily::Unknown,
    };
    let close = Method::WindowClose {
        window_id: nonce,
        lease: WindowLease::from_bytes([0x64; 32]),
    };
    let release = Method::WindowScopeRelease {
        window_id: nonce,
        lease: WindowLease::from_bytes([0x64; 32]),
    };
    let refusal = Response::NativeRead {
        result: json!({"error": {"code": "source_policy_unavailable"}}),
    };
    let prepared = Response::ClientRequestPrepared {
        nonce,
        project,
        kind: JobKind::Inspect,
        duplicate: true,
    };
    let tool = Method::AgentTool {
        name: "airk_help".into(),
        arguments: Default::default(),
        scope: None,
        workspace: None,
        usage_client: airk_core::usage::ClientFamily::Cli,
        read_attempt: airk_core::read_attempt::ReadAttemptBudget {
            schema: 1,
            request_id: nonce,
            clock: airk_core::read_attempt::ReadClock::UnixMonotonic,
            expires_monotonic_ns: 2,
            remaining_ns: 1,
            native_retry_expires_monotonic_ns: None,
        },
    };
    let answer = serde_json::to_value(Response::ToolResult {
        result: json!({"content": []}),
    })?;
    let section = "[profile:fixture]";
    let settings_request = SettingsApply {
        expected_revision: "1111111111111111".into(),
        section: section.into(),
        changes: vec![SettingChange {
            key: "covering.maxRead".into(),
            value: Some(json!(40)),
        }],
        restore_all: false,
        remove_section: false,
    };
    let settings_read = Method::AgentSettings {
        section: section.into(),
    };
    // The owner removes explicit defaults from the selected section, so this
    // view correctly exposes the inherited setting even after the change.
    let settings = json!({
        "status": "agent_settings",
        "document": {
            "schema": "airk.agent.settings/1",
            "path": "/fixture/agent-settings.json",
            "exists": true,
            "revision": "2222222222222222",
            "section": section,
            "digest": "3333333333333333",
            "entries": [{
                "key": "covering.maxRead", "group": "Covering tests",
                "description": "Candidate test files read.", "kind": "integer",
                "default": 40, "value": 12, "stored": false, "global_only": false
            }],
            "sections": [{"name": section, "kind": "profile", "values": {}}],
            "problems": []
        }
    });

    for (method, recovery, result) in [
        (
            read.clone(),
            Some((read, serde_json::to_value(&refusal)?)),
            Ok(serde_json::to_value(&refusal)?),
        ),
        (
            prepare.clone(),
            Some((prepare, serde_json::to_value(&prepared)?)),
            Ok(serde_json::to_value(&prepared)?),
        ),
        (tool.clone(), Some((tool, answer.clone())), Ok(answer)),
        (
            Method::AgentSettingsApply {
                request: settings_request.clone(),
            },
            Some((settings_read.clone(), settings.clone())),
            Ok(settings.clone()),
        ),
        (
            Method::AgentSettingsApplyOwner {
                request: settings_request,
            },
            Some((settings_read, settings.clone())),
            Ok(settings),
        ),
        (
            close,
            Some((
                Method::WindowRenew {
                    window_id: nonce,
                    lease: WindowLease::from_bytes([0; 32]),
                    connection_class: None,
                },
                json!({"status":"failure","code":"window_unknown"}),
            )),
            Ok(json!({"status":"window_closed"})),
        ),
        (
            release.clone(),
            Some((
                release,
                serde_json::to_value(Response::WindowScopeReleased {})?,
            )),
            Ok(serde_json::to_value(Response::WindowScopeReleased {})?),
        ),
        (
            Method::ClientRequestForget { nonce },
            None,
            Err("fixture registry outcome unknown"),
        ),
        (
            Method::Connect { project },
            None,
            Err("fixture registry outcome unknown"),
        ),
        (
            Method::AdminNativeOpen { deadline_ns: 500 },
            None,
            Err("fixture registry outcome unknown"),
        ),
    ] {
        let mut exchanges = VecDeque::from([(method.clone(), None)]);
        exchanges.extend(recovery.map(|(method, response)| (method, Some(response))));
        let reply = registry::settle(method, Instant::now() + Duration::from_secs(10), |method| {
            let (expected, reply) = exchanges.pop_front().expect("unexpected registry send");
            async move {
                assert_eq!(
                    serde_json::to_value(method)?,
                    serde_json::to_value(expected)?
                );
                if let Some(reply) = reply {
                    Ok(serde_json::from_value(reply)?)
                } else {
                    assert!(
                        timeout(Duration::from_secs(3), pending::<()>())
                            .await
                            .is_err()
                    );
                    Ok(Response::Failure {
                        code: registry::UNKNOWN.into(),
                    })
                }
            }
        })
        .await;
        assert!(exchanges.is_empty(), "fixture skipped the recovery request");
        match result {
            Ok(expected) => assert_eq!(serde_json::to_value(reply?)?, expected),
            Err(expected) => {
                let error = reply.err().expect("lost reply was treated as data");
                assert!(error.is::<registry::OutcomeUnknown>(), "{error:#}");
                assert!(error.to_string().starts_with(expected), "{error:#}");
                assert!(error.to_string().contains(registry::UNKNOWN), "{error:#}");
            }
        }
    }
    Ok(())
}

/// M5-M8 on a live service follow the journal rules of contracts §2.4
/// (split step 3c.3b): duplicate, conflict, expiry, key mismatch and capacity
/// for M5; listing; key-idempotent submission; forgetting.
#[test]
fn the_request_journal_follows_its_contract_rules() -> anyhow::Result<()> {
    use airk_core::{
        identity::Incarnation,
        service::{ControlMethod as Method, ControlResponse as Response, JobKind, RequestKey},
    };
    let root = tempfile::tempdir()?;
    let state = tempfile::tempdir()?;
    let service = common::Service::reviewed(root.path(), state.path(), "ctl-journal");
    service
        .settle_reviewed_index(std::time::Instant::now() + std::time::Duration::from_secs(90))?;
    let project = service.project.binding;
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()?;
    let request = |method| {
        runtime
            .block_on(common::registry::request(&service.control, method))
            .unwrap()
    };
    let Response::RequestEpoch { namespace, epoch } = request(Method::RequestEpoch) else {
        panic!("no request epoch");
    };
    let id = |byte: u8| Incarnation::from_bytes([byte; 16]);
    let key = |nonce: Incarnation, epoch: u64| RequestKey {
        namespace,
        epoch,
        nonce,
    };
    let prepare =
        |caller: Incarnation, key: RequestKey, kind: JobKind| Method::ClientRequestPrepare {
            caller,
            key: key.clone(),
            request: Box::new(Method::Enqueue {
                project,
                caller,
                key,
                kind,
            }),
        };
    let code = |response: Response| match response {
        Response::Failure { code } => code,
        other => panic!(
            "expected a refusal: {}",
            serde_json::to_string(&other).unwrap()
        ),
    };
    let (caller, nonce) = (id(0x0c), id(0x0b));
    let prepare_fresh = |nonce, kind| -> anyhow::Result<()> {
        let uncertain = std::cell::Cell::new(false);
        let response = runtime.block_on(common::registry::settle(
            prepare(caller, key(nonce, epoch), kind),
            tokio::time::Instant::now() + std::time::Duration::from_secs(60),
            |method| async {
                let response = airk_cli::service_runtime::request(&service.control, method).await?;
                uncertain.set(uncertain.get() || common::registry::unknown(&response));
                Ok(response)
            },
        ))?;
        let Response::ClientRequestPrepared {
            nonce: actual_nonce,
            project: actual_project,
            kind: actual_kind,
            duplicate,
        } = response
        else {
            anyhow::bail!(
                "fresh journal request refused: {}",
                serde_json::to_string(&response)?
            );
        };
        assert_eq!(
            (actual_nonce, actual_project, actual_kind),
            (nonce, project, kind)
        );
        // Only a lost reply can turn the first prepare of this key into a
        // duplicate. The explicit duplicate test below still requires it.
        assert!(
            !duplicate || uncertain.get(),
            "fresh nonce was already present: {nonce}"
        );
        Ok(())
    };
    prepare_fresh(nonce, JobKind::Index)?;
    let again = request(prepare(caller, key(nonce, epoch), JobKind::Index));
    assert!(
        matches!(again, Response::ClientRequestPrepared { duplicate: true, nonce: n, .. } if n == nonce)
    );
    assert_eq!(
        code(request(prepare(
            caller,
            key(nonce, epoch),
            JobKind::Inspect
        ))),
        "client_request_key_conflict"
    );
    assert_eq!(
        code(request(prepare(
            caller,
            key(id(0x1b), epoch + 1000),
            JobKind::Index
        ))),
        "client_request_key_expired"
    );
    let mismatched = Method::ClientRequestPrepare {
        caller: id(0x0d),
        key: key(id(0x2b), epoch),
        request: Box::new(Method::Enqueue {
            project,
            caller,
            key: key(id(0x2b), epoch),
            kind: JobKind::Index,
        }),
    };
    assert_eq!(code(request(mismatched)), "client_request_key_mismatch");
    let Response::ClientRequests { pending, capacity } = request(Method::ClientRequestList {})
    else {
        panic!("no journal list");
    };
    assert_eq!(capacity, 64);
    assert_eq!(pending.len(), 1);
    assert_eq!((pending[0].nonce, pending[0].kind), (nonce, JobKind::Index));
    let Response::Job { job } = request(Method::ClientRequestSubmit { nonce }) else {
        panic!("submission refused");
    };
    let Response::Job { job: replayed } = request(Method::ClientRequestSubmit { nonce }) else {
        panic!("resubmission refused");
    };
    assert_eq!((job.id, job.kind), (replayed.id, JobKind::Index));
    for filler in 1..64u8 {
        prepare_fresh(id(0x40 + filler), JobKind::Inspect)?;
    }
    assert_eq!(
        code(request(prepare(
            caller,
            key(id(0x3f), epoch),
            JobKind::Inspect
        ))),
        "client_request_journal_full"
    );
    assert!(matches!(
        request(Method::ClientRequestForget { nonce }),
        Response::ClientRequestForgotten { existed: true, .. }
    ));
    assert!(matches!(
        request(Method::ClientRequestForget { nonce }),
        Response::ClientRequestForgotten { existed: false, .. }
    ));
    Ok(())
}

/// The private `service requests …` commands run the journal as the recorded
/// pre-split command did: the same bare documents and the same listing.
#[test]
fn airkctl_jobs_and_requests_match_airk() -> anyhow::Result<()> {
    let root = tempfile::tempdir()?;
    let state = tempfile::tempdir()?;
    let service = common::Service::reviewed(root.path(), state.path(), "ctl-jobs");
    service
        .settle_reviewed_index(std::time::Instant::now() + std::time::Duration::from_secs(90))?;
    let control = service.control.to_str().unwrap().to_owned();
    let binding = service.project.binding.to_string();
    let ctl = |arguments: &[&str]| -> (u8, String, String) {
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
        let code = common::ctl::dispatch(line, &mut io, Some(service.fixture_discovery()));
        (
            code,
            String::from_utf8(stdout).unwrap(),
            String::from_utf8(stderr).unwrap(),
        )
    };
    let mut parity = Parity::new("airkctl_jobs_and_requests_match_airk");
    parity.substitute_path(root.path(), "<ROOT>");
    parity.substitute_path(state.path(), "<STATE>");
    parity.service(&service);
    parity.mask_json_fields(CLOCK_FIELDS);
    // A saved request's caller and key carry this run's journal namespace and
    // epoch (the recorded run also spent epochs on its own `airk` jobs).
    parity.mask_json_fields(&["caller", "namespace", "epoch"]);
    let (code, prepared, stderr) = ctl(&[
        "service",
        "requests",
        "--runtime-dir",
        &control,
        "prepare",
        "--service-project",
        &binding,
        "--kind",
        "inspect",
    ]);
    assert_eq!(code, 0, "{stderr}");
    let prepared: Value = serde_json::from_str(&prepared)?;
    assert_eq!(prepared["submitted"], false);
    let saved = prepared["prepared"].as_str().unwrap().to_owned();
    parity.substitute(&saved, "<PREPARED>");
    let old_list = parity.old("requests list", || {
        command_in(
            &control,
            &["service", "requests", "--runtime-dir", &control, "list"],
        )
    });
    assert!(old_list.success, "{}", old_list.stderr);
    let old_list = old_list.stdout;
    let (code, new_list, _) = ctl(&["service", "requests", "--runtime-dir", &control, "list"]);
    assert_eq!(
        (code, parity.canonical(&new_list).as_str()),
        (0, old_list.as_str())
    );
    assert!(new_list.contains(&saved), "{new_list}");
    let (code, retried, stderr) = ctl(&[
        "--output",
        "json",
        "service",
        "requests",
        "--runtime-dir",
        &control,
        "retry",
        &saved,
    ]);
    assert_eq!(code, 0, "{stderr}");
    let retried = serde_json::from_str::<Value>(&retried)?["job"].clone();
    assert_eq!(retried["project"], binding);
    assert_eq!(retried["kind"], "inspect");
    let (code, forgotten, _) = ctl(&[
        "service",
        "requests",
        "--runtime-dir",
        &control,
        "forget",
        &saved,
    ]);
    assert_eq!(code, 0);
    assert_eq!(
        serde_json::from_str::<Value>(&forgotten)?,
        json!({"forgotten": saved, "native_work_canceled": false})
    );
    let (_, emptied, _) = ctl(&["service", "requests", "--runtime-dir", &control, "list"]);
    assert_eq!(emptied.trim(), "[]");
    parity.finish();
    Ok(())
}

/// `airk` with only these arguments.
fn command_in(_control: &str, arguments: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_airksvc"))
        .args(arguments)
        .output()
        .unwrap()
}

/// The last stderr line without its program prefix (`Error: ` for `airk`,
/// `airk: ` for the current client): the message both print for a refusal.
fn refusal_message(stderr: &[u8], prefix: &str) -> String {
    let text = String::from_utf8_lossy(stderr);
    let line = text.lines().last().unwrap_or_default();
    line.strip_prefix(prefix).unwrap_or(line).to_owned()
}

/// The private `service register`, `service prepare-registration` and `service
/// prepare-storage` print what the recorded pre-split command printed, through
/// M4a/M4b and the existing `Register`.
#[test]
fn airkctl_registration_matches_airk() -> anyhow::Result<()> {
    let source = tempfile::tempdir()?;
    let data = tempfile::tempdir()?;
    fs::write(
        source.path().join("original.md"),
        b"# Registration parity\n",
    )?;
    let service = common::Service::reviewed(source.path(), data.path(), "ctl-init");
    let control = service.control.to_str().unwrap().to_owned();
    let version = env!("CARGO_PKG_VERSION");
    let ctl = |arguments: &[&str]| -> (u8, String, Vec<u8>) {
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
        let code = common::ctl::dispatch(line, &mut io, Some(service.fixture_discovery()));
        (code, String::from_utf8(stdout).unwrap(), stderr)
    };
    let old = |arguments: &[&str]| {
        Command::new(env!("CARGO_BIN_EXE_airksvc"))
            .args(arguments)
            .output()
            .unwrap()
    };
    let fresh = tempfile::tempdir()?;
    let fresh_parent = tempfile::tempdir()?;
    let other = tempfile::tempdir()?;
    let other_data = tempfile::tempdir()?;
    let mut parity = Parity::new("airkctl_registration_matches_airk");
    parity.substitute_path(source.path(), "<SOURCE>");
    parity.substitute_path(data.path(), "<DATA>");
    parity.substitute_path(fresh.path(), "<FRESH>");
    parity.substitute_path(fresh_parent.path(), "<FRESH_PARENT>");
    parity.substitute_path(other.path(), "<OTHER>");
    parity.substitute_path(other_data.path(), "<OTHER_DATA>");
    parity.service(&service);
    parity.mask_json_fields(CLOCK_FIELDS);
    // The retained transcript was captured on Windows. Unix canonical paths
    // have no verbatim prefix, escaping or backslash separators.
    let registration_stdout = |stdout: String| {
        if cfg!(windows) {
            stdout
        } else {
            stdout
                .replace("<SOURCE_CANONICAL:json>", "<SOURCE>")
                .replace("<DATA_CANONICAL:json>", "<DATA>")
                .replace("<FRESH_CANONICAL:json>", "<FRESH>")
                .replace(
                    r"<FRESH_PARENT_CANONICAL:json>\\planned",
                    "<FRESH_PARENT>/planned",
                )
        }
    };

    // prepare-registration: offline in `airk`, M4a in `airk`.
    let planned = fresh_parent.path().join("planned");
    let inner = fresh.path().join("inner");
    for (case, data_dir, collection) in [
        ("planned", Some(planned.to_str().unwrap()), "ctl-plan"),
        ("inner", Some(inner.to_str().unwrap()), "ctl-plan"),
        ("default", None, "ctl-plan"),
    ] {
        let mut arguments = vec!["--root", fresh.path().to_str().unwrap()];
        if let Some(data_dir) = data_dir {
            arguments.extend(["--data-dir", data_dir]);
        }
        arguments.extend([
            "--collection",
            collection,
            "service",
            "prepare-registration",
        ]);
        let before = parity.old(&format!("prepare-registration {case}"), || old(&arguments));
        let (code, stdout, stderr) = ctl(&[
            &["--service-runtime-dir", control.as_str()][..],
            &arguments[..],
        ]
        .concat());
        assert_eq!(
            (code == 0, parity.canonical(&stdout)),
            (before.success, registration_stdout(before.stdout)),
            "{arguments:?}"
        );
        if code != 0 {
            assert_eq!(
                refusal_message(
                    parity
                        .canonical(&String::from_utf8_lossy(&stderr))
                        .as_bytes(),
                    "airk: "
                ),
                // The two registration commands now share one message.
                refusal_message(before.stderr.as_bytes(), "Error: ").replace(
                    "registration preparation requires",
                    "service registration requires"
                ),
                "{arguments:?}"
            );
        }
    }
    assert!(!planned.exists());

    // register: storage must exist; the service's answer is printed alike.
    let register = [
        "--root",
        other.path().to_str().unwrap(),
        "--data-dir",
        other_data.path().to_str().unwrap(),
        "--collection",
        "ctl-register",
        "service",
        "register",
        "--runtime-dir",
        &control,
    ];
    let before = parity.old("register", || old(&register));
    let (code, stdout, stderr) = ctl(&register);
    assert_eq!(
        (code == 0, parity.canonical(&stdout)),
        (before.success, registration_stdout(before.stdout)),
        "{}",
        String::from_utf8_lossy(&stderr)
    );

    // prepare-storage: the registry's registration, or the same refusal.
    let unknown = airkctl::registration::plan(
        &service.control,
        version,
        fresh.path(),
        &planned,
        "ctl-plan",
        airk_core::service::RegistrationStorage::Planned,
    )
    .map_err(|line| anyhow::anyhow!(line.message))?;
    parity.substitute(unknown.binding, "<PLANNED_BINDING>");
    for (case, binding) in [
        ("reviewed", service.project.binding),
        ("planned", unknown.binding),
    ] {
        let binding = binding.to_string();
        let arguments = [
            "service",
            "prepare-storage",
            "--runtime-dir",
            &control,
            "--project",
            &binding,
        ];
        let before = parity.old(&format!("prepare-storage {case}"), || old(&arguments));
        let mut current_arguments = arguments;
        current_arguments[4] = "--service-project";
        let (code, stdout, stderr) = ctl(&current_arguments);
        assert_eq!(
            (code == 0, parity.canonical(&stdout)),
            (before.success, registration_stdout(before.stdout)),
            "{binding}"
        );
        if code != 0 {
            assert_eq!(
                refusal_message(
                    parity
                        .canonical(&String::from_utf8_lossy(&stderr))
                        .as_bytes(),
                    "airk: "
                ),
                refusal_message(before.stderr.as_bytes(), "Error: "),
                "{binding}"
            );
        }
    }
    assert!(!planned.exists());
    service.shutdown_reviewed()?;
    parity.finish();
    Ok(())
}

/// Private configuration preparation: a read-only request document, a refused
/// malformed draft, and a saved request that is listed and forgotten.
#[test]
fn private_configuration_requests_prepare_list_and_forget() -> anyhow::Result<()> {
    let root = tempfile::tempdir()?;
    let state = tempfile::tempdir()?;
    let service = common::Service::reviewed(root.path(), state.path(), "ctl-config");
    // Configuration requires the project's first inspection: wait for the
    // fixture's initial Index work (observed, deadline-bounded) before the
    // first prepare-configuration.
    service
        .settle_reviewed_index(std::time::Instant::now() + std::time::Duration::from_secs(90))?;
    let control = service.control.to_str().unwrap().to_owned();
    let binding = service.project.binding.to_string();
    let ctl = |arguments: &[&str], stdin: &str| -> (u8, String, String) {
        let (mut stdout, mut stderr) = (Vec::new(), Vec::new());
        let mut input = stdin.as_bytes();
        let mut io = airkctl::cli::Io {
            read_attempt: None,
            stdin: &mut input,
            stdout: &mut stdout,
            stderr: &mut stderr,
            full_responses: true,
            window_scope: false,
        };
        let line = std::iter::once("airk")
            .chain([
                "--service-runtime-dir",
                &control,
                "--service-project",
                &binding,
            ])
            .chain(arguments.iter().copied())
            .map(std::ffi::OsString::from)
            .collect();
        let code = common::ctl::dispatch(line, &mut io, Some(service.fixture_discovery()));
        (
            code,
            String::from_utf8(stdout).unwrap(),
            String::from_utf8(stderr).unwrap(),
        )
    };
    // A prepared request is a read: the same request for the same state.
    let draft = r#"{"operation":"reset_scan_limits"}"#;
    let prepare = [
        "service",
        "prepare-configuration",
        "--runtime-dir",
        &control,
        "--service-project",
        &binding,
    ];
    let mut documents = Vec::new();
    for _ in 0..2 {
        let (code, prepared, stderr) = ctl(&prepare, draft);
        assert_eq!(code, 0, "{stderr}");
        documents.push(serde_json::from_str::<Value>(&prepared)?);
    }
    assert_eq!(
        documents[0]["configuration"],
        json!({"operation": "reset_scan_limits"})
    );
    assert_eq!(documents[0], documents[1]);

    // A malformed draft is refused on stderr and names the known operations.
    let (code, stdout, stderr) = ctl(&prepare, r#"{"operation":"bogus"}"#);
    assert_ne!(code, 0);
    assert_eq!(stdout, "");
    assert!(
        stderr.contains("unknown variant `bogus`") && stderr.contains("`reset_scan_limits`"),
        "{stderr}"
    );
    let draft_file = state.path().join("draft.json");
    fs::write(&draft_file, draft)?;
    let draft_file = draft_file.to_str().unwrap().to_owned();

    // A saved configuration request: prepared, listed, forgotten.
    let saved = [
        "service",
        "requests",
        "--runtime-dir",
        &control,
        "prepare-configuration",
        "--service-project",
        &binding,
        "--file",
        &draft_file,
    ];
    let (code, prepared, stderr) = ctl(&saved, "");
    assert_eq!(code, 0, "{stderr}");
    let prepared: Value = serde_json::from_str(&prepared)?;
    assert_eq!(prepared["submitted"], false);
    let nonce = prepared["prepared"].as_str().unwrap().to_owned();
    let listed = || -> anyhow::Result<Vec<Value>> {
        let (code, listed, stderr) = ctl(
            &["service", "requests", "--runtime-dir", &control, "list"],
            "",
        );
        anyhow::ensure!(code == 0 && stderr.is_empty(), "{code} {stderr}");
        Ok(serde_json::from_str(&listed)?)
    };
    let pending = listed()?;
    assert_eq!(
        pending,
        [json!({"nonce":nonce,"project":binding,"kind":"configure"})]
    );
    let (code, forgotten, stderr) = ctl(
        &[
            "service",
            "requests",
            "--runtime-dir",
            &control,
            "forget",
            &nonce,
        ],
        "",
    );
    assert_eq!(code, 0, "{stderr}");
    assert_eq!(
        serde_json::from_str::<Value>(&forgotten)?,
        json!({"forgotten":nonce,"native_work_canceled":false})
    );
    assert_eq!(listed()?, Vec::<Value>::new());
    Ok(())
}

/// Modern endpoint output carries the entire checked native descriptor and
/// all three canonical manual entries, outside the persisted descriptor.
#[test]
fn the_public_endpoint_is_the_complete_native_descriptor() -> anyhow::Result<()> {
    use airk_core::service::{ControlMethod, ControlResponse};
    let source = tempfile::tempdir()?;
    let data = tempfile::tempdir()?;
    let service = common::Service::reviewed(source.path(), data.path(), "ctl-agents");
    let ControlResponse::AgentEndpoint { endpoint, manual } =
        service.request(ControlMethod::AgentEndpoint {})
    else {
        anyhow::bail!("missing current native agent endpoint");
    };
    endpoint.validate()?;
    assert_eq!(
        manual,
        airk_core::agent_manual::project_entries(endpoint.url)
    );
    let mut expected = serde_json::to_value(endpoint)?;
    expected["manual"] = serde_json::to_value(manual)?;
    assert_eq!(service.ask(&["mcp", "status"])?["endpoint"], expected);
    Ok(())
}

/// Connect, another default, the test and disconnect say where a client starts.
/// What agents may read stays byte for byte the same.
#[test]
fn connecting_a_client_never_changes_what_agents_may_read() -> anyhow::Result<()> {
    // The commands run in this process, so a child gets private client folders.
    const CHILD: &str = "AIRK_TEST_CONNECT_HOME";
    let Some(private) = std::env::var_os(CHILD) else {
        let profile = tempfile::tempdir()?;
        let private = profile.path().canonicalize()?;
        let mut child = Command::new(std::env::current_exe()?);
        child
            .args([
                "--exact",
                "connecting_a_client_never_changes_what_agents_may_read",
                "--nocapture",
            ])
            .env(CHILD, &private);
        for key in [
            "HOME",
            "USERPROFILE",
            "APPDATA",
            "LOCALAPPDATA",
            "XDG_CONFIG_HOME",
            "CLAUDE_CONFIG_DIR",
            "CODEX_HOME",
            "COPILOT_HOME",
        ] {
            child.env(key, &private);
        }
        let result = child.output()?;
        let text = String::from_utf8_lossy(&result.stdout);
        anyhow::ensure!(
            result.status.success() && text.contains("1 passed; 0 failed"),
            "{text}\n{}",
            String::from_utf8_lossy(&result.stderr)
        );
        return Ok(());
    };
    let config = Path::new(&private).join("config.toml");
    anyhow::ensure!(std::env::var_os("CODEX_HOME").as_deref() == Some(private.as_os_str()));
    let original = "# Mine.\n[mcp_servers.other]\ncommand = \"node\"\n";
    fs::write(&config, original)?;

    let (source, data) = (tempfile::tempdir()?, tempfile::tempdir()?);
    fs::write(
        source.path().join("Cargo.toml"),
        "[package]\nname = \"connection-fixture\"\nversion = \"0.1.0\"\n",
    )?;
    let service = common::Service::reviewed(source.path(), data.path(), "ctl-connect");
    service.index()?;
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(60);
    service.settle_reviewed_index(deadline)?;
    let availability = || -> anyhow::Result<Vec<String>> {
        let registry = rusqlite::Connection::open_with_flags(
            service.control.join("service-1.4.sqlite3"),
            rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY,
        )?;
        let mut rows = Vec::new();
        for table in [
            "agent_availability",
            "agent_availability_roots",
            "agent_availability_exclusions",
            "agent_availability_retired",
            "agent_availability_fence",
        ] {
            let mut query = registry.prepare(&format!("SELECT * FROM {table} ORDER BY 1, 2"))?;
            let columns = query.column_count();
            let mut found = query.query([])?;
            while let Some(row) = found.next()? {
                let row = (0..columns)
                    .map(|column| row.get::<_, rusqlite::types::Value>(column))
                    .collect::<Result<Vec<_>, _>>()?;
                rows.push(format!("{table} {row:?}"));
            }
        }
        Ok(rows)
    };
    let reviewed = |arguments: &[&str]| -> anyhow::Result<Value> {
        let shown = service.run(&[arguments, &["--preview"]].concat())?;
        let request = shown["request_id"].as_str().expect("a request ID");
        let done = service.run(&[arguments, &["--apply", request]].concat())?;
        assert_eq!(done["changed"], true, "{done}");
        Ok(shown)
    };
    let before = availability()?;
    anyhow::ensure!(
        before.len() >= 2,
        "agents may read the fixture folder: {before:?}"
    );

    let scope = service.reviewed_scope();
    for default in [scope.index_id.to_string(), scope.project_id.to_string()] {
        let shown = reviewed(&["mcp", "connect", "codex", "--in", &default])?;
        assert_eq!(shown["default"]["id"], default.as_str());
        assert!(fs::read_to_string(&config)?.contains(&default));
        assert_eq!(availability()?, before);

        // The overview cites the manifest, which the connection test opens over MCP.
        let test = service
            .cli()
            .args(["mcp", "test", "codex", "--json"])
            .output()?;
        let reply: Value = serde_json::from_slice(&test.stdout)?;
        let stages = &reply["data"]["stages"];
        assert_eq!(stages[0]["code"], "service_running", "{reply}");
        assert_eq!(stages[1]["code"], "endpoint_matched", "{reply}");
        assert!(test.status.success(), "{reply}");
        assert_eq!(reply["data"]["verified"], true, "{reply}");
        let states = stages.as_array().expect("the five test stages");
        assert_eq!(states.len(), 5, "{reply}");
        assert!(
            states.iter().all(|stage| stage["state"] == "passed"),
            "{reply}"
        );
        assert_eq!(reply["data"]["location"]["folders"], 1, "{reply}");
        assert_eq!(reply["data"]["tools"], 6, "{reply}");
        assert_eq!(reply["data"]["citation"]["path"], "Cargo.toml", "{reply}");
        assert_eq!(reply["data"]["configured_scope"], default.as_str());
        assert_eq!(availability()?, before);
    }
    reviewed(&["mcp", "disconnect", "codex"])?;
    // The blank line before AIRK's table stays: it may be the user's own.
    assert_eq!(fs::read_to_string(&config)?, format!("{original}\n"));
    assert_eq!(availability()?, before);
    Ok(())
}

/// Current URL-only configuration on the real service, including all three
/// native manual entries, repair, removal and refused legacy sources.
#[cfg(all(windows, debug_assertions, feature = "test-i4-fixture"))]
#[test]
fn an_isolated_installation_removes_only_its_predecessor_hooks() -> anyhow::Result<()> {
    let companion =
        common::i4_fixture::isolated_client(std::env::var_os("AIRK_ISOLATED_FIXTURE_CLIENT"))?;
    let parent = std::env::temp_dir().canonicalize()?;
    let project = tempfile::tempdir_in(&parent)?;
    let fixture = common::i4_fixture::I4Fixture::prepare(&parent, &companion)?;
    drop(airk_host::catalog_test_fixture::authority_one(
        &fixture.control,
        airk_core::identity::Incarnation::from_bytes([0x61; 16]),
    )?);
    let service = fixture.start()?;
    let result = check_isolated_predecessor_hook_cleanup(&service, project.path());
    service.shutdown()?;
    result
}

/// The bare document of a private command that must succeed.
#[cfg(all(windows, debug_assertions, feature = "test-i4-fixture"))]
fn bare_document(output: Output) -> anyhow::Result<Value> {
    anyhow::ensure!(
        output.status.success() && output.stderr.is_empty(),
        "private command failed: {output:?}"
    );
    Ok(serde_json::from_slice(&output.stdout)?)
}

#[cfg(all(windows, debug_assertions, feature = "test-i4-fixture"))]
fn check_isolated_predecessor_hook_cleanup(
    service: &common::i4_fixture::I4Service,
    project: &Path,
) -> anyhow::Result<()> {
    use std::os::windows::process::CommandExt;

    let installation = service.installation();
    let control = &installation.control;
    // The attested console client accepts only its own disposable profile.
    let vendor_home = installation.root.join("tmp").canonicalize()?;
    let config = vendor_home.join("settings.json");
    let expected = json!({
        "keep": "isolated-profile",
        "hooks": {"SessionStart": [
            {"hooks": [{"type":"command", "command": "custom-notification"}]}
        ]}
    });
    let mut predecessor = expected.clone();
    predecessor["hooks"]["SessionStart"].as_array_mut().unwrap().push(json!({
        "hooks": [{"type":"command", "command":"\"C:/retired/AIRK/bin/airk.exe\" hook claude-code"}]
    }));
    let original = serde_json::to_vec_pretty(&predecessor)?;
    fs::write(&config, &original)?;
    // The uninstaller's private command. The fixture client accepts only its own
    // disposable profile as a selected home, and only locations inside one
    // private user folder. That folder holds no configuration of the other two.
    let user_folder = installation.root.canonicalize()?;
    let remove_all = || {
        std::process::Command::new(&installation.airkctl)
            .creation_flags(0x08000000)
            .env("HOME", &user_folder)
            .env("USERPROFILE", &user_folder)
            .env_remove("APPDATA")
            .env_remove("XDG_CONFIG_HOME")
            .env("CLAUDE_CONFIG_DIR", &vendor_home)
            .env_remove("CODEX_HOME")
            .env_remove("COPILOT_HOME")
            .args(["agents", "hooks", "remove-all", "--output", "json"])
            .output()
    };
    let output = common::ctl::Ctl::new()
        .without_installation()
        .arg("--service-runtime-dir")
        .arg(control)
        .args(["hook", "claude-code"])
        .input(serde_json::to_vec(&json!({
            "session_id": "unbound-vendor-hook",
            "cwd": project,
            "hook_event_name": "SessionStart"
        }))?)
        .output()?;
    assert!(output.status.success() && output.stdout.is_empty() && output.stderr.is_empty());
    assert!(!control.join("agent-sessions.json").try_exists()?);
    assert!(!control.join("workbench-records").try_exists()?);

    let removed = bare_document(remove_all()?)?;
    assert_eq!(removed["action"], "remove-all", "{removed}");
    let clients = removed["clients"].as_array().unwrap();
    assert_eq!(clients.len(), 3, "{removed}");
    for client in clients {
        let expected = if client["client"] == "claude" {
            json!({"schema": 1, "client": "claude", "file": config, "action": "remove", "changed": true})
        } else {
            let mut expected = client.clone();
            expected["changed"] = json!(false);
            assert!(expected.get("error").is_none(), "{expected}");
            expected
        };
        assert_eq!(*client, expected);
    }
    // A second run finds nothing left to remove.
    let again = bare_document(remove_all()?)?;
    assert!(
        again["clients"]
            .as_array()
            .unwrap()
            .iter()
            .all(|client| client["changed"] == false),
        "{again}"
    );
    assert_eq!(
        serde_json::from_slice::<Value>(&fs::read(&config)?)?,
        expected
    );
    Ok(())
}

/// `airk session` on a real service (split step 3f.3): `hello` opens a
/// window (W1), an `invoke` prints what the one-shot
/// command printed, and end of input closes the window (W3). No frame carries
/// the lease.
#[test]
fn airkctl_session_opens_and_closes_its_window_on_a_live_service() -> anyhow::Result<()> {
    use std::{
        io::{Cursor, Read},
        sync::mpsc,
        time::{Duration, Instant},
    };
    struct Input {
        pending: Cursor<Vec<u8>>,
        incoming: mpsc::Receiver<Vec<u8>>,
    }
    impl Read for Input {
        fn read(&mut self, bytes: &mut [u8]) -> std::io::Result<usize> {
            if bytes.is_empty() {
                return Ok(0);
            }
            loop {
                let count = self.pending.read(bytes)?;
                if count != 0 {
                    return Ok(count);
                }
                match self.incoming.recv() {
                    Ok(next) => self.pending = Cursor::new(next),
                    Err(_) => return Ok(0),
                }
            }
        }
    }
    struct Output(mpsc::Sender<Vec<u8>>);
    impl std::io::Write for Output {
        fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
            self.0
                .send(bytes.to_vec())
                .map_err(|_| std::io::ErrorKind::BrokenPipe)?;
            Ok(bytes.len())
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }
    let frame = |value: Value| {
        let body = serde_json::to_vec(&value).unwrap();
        let mut bytes = (body.len() as u32).to_be_bytes().to_vec();
        bytes.extend(body);
        bytes
    };
    let root = tempfile::tempdir()?;
    let state = tempfile::tempdir()?;
    let service = common::Service::reviewed(root.path(), state.path(), "ctl-session");
    let airk_core::service::ControlResponse::Health { observation } =
        service.request(airk_core::service::ControlMethod::Health)
    else {
        anyhow::bail!("missing service health");
    };
    let (send, incoming) = mpsc::channel();
    let (outgoing, receive) = mpsc::channel();
    let mut options =
        airkctl::cli::session::Options::new(env!("CARGO_PKG_VERSION"), "0".repeat(64));
    options.control_root = Some(service.control.clone());
    options.label = "live window".into();
    let actor = std::thread::spawn(move || {
        airkctl::cli::session::serve_streams(
            Input {
                pending: Cursor::new(Vec::new()),
                incoming,
            },
            Output(outgoing),
            options,
        )
    });
    send.send(frame(json!({"id": "01".repeat(16), "request": {"hello": {
        "protocol": 2, "client": {"name": "airk-vscode", "version": "1.9.0"}, "i2_contracts": [1]}}})))?;
    send.send(frame(json!({"id": "02".repeat(16), "request": {"invoke": {
        "argv": ["folder", "list", "--json"], "deadline_ms": 30000}}})))?;
    let deadline = Instant::now() + Duration::from_secs(30);
    let mut bytes = Vec::new();
    let mut parsed = 0;
    let mut frames: Vec<Value> = Vec::new();
    while !frames.iter().any(|frame| frame["id"] == "02".repeat(16)) {
        bytes.extend(receive.recv_timeout(deadline.saturating_duration_since(Instant::now()))?);
        while bytes.len() >= parsed + 4 {
            let length = u32::from_be_bytes(bytes[parsed..parsed + 4].try_into()?) as usize;
            if bytes.len() < parsed + 4 + length {
                break;
            }
            frames.push(serde_json::from_slice(
                &bytes[parsed + 4..parsed + 4 + length],
            )?);
            parsed += 4 + length;
        }
    }
    let reply = |id: &str| {
        frames
            .iter()
            .find(|frame| frame["id"] == id)
            .cloned()
            .unwrap_or_else(|| panic!("no reply {id}: {frames:?}"))
    };
    let hello = reply(&"01".repeat(16));
    assert_eq!(hello["outcome"]["status"], "hello", "{hello}");
    assert_eq!(
        hello["outcome"]["service_instance"],
        observation.instance.to_string()
    );
    assert!(hello["outcome"]["window_id"].is_string(), "{hello}");
    let renew = airk_core::service::ControlMethod::WindowRenew {
        window_id: serde_json::from_value(hello["outcome"]["window_id"].clone())?,
        lease: airk_core::service::WindowLease::from_bytes([0; 32]),
        connection_class: None,
    };
    assert!(
        matches!(service.request(renew.clone()), airk_core::service::ControlResponse::Failure { code } if code == "window_lease_invalid")
    );
    let invoked = reply(&"02".repeat(16));
    let one_shot = common::ctl::Ctl::new()
        .arg("--service-runtime-dir")
        .arg(&service.control)
        .args(["folder", "list", "--json"])
        .output()?;
    common::ctl::data(&one_shot)?;
    assert_eq!(invoked["outcome"]["status"], "invoked", "{invoked}");
    assert_eq!(invoked["outcome"]["exit_code"], 0, "{invoked}");
    assert_eq!(
        invoked["outcome"]["stdout"],
        String::from_utf8(one_shot.stdout)?
    );
    assert_eq!(
        invoked["outcome"]["stderr"],
        String::from_utf8(one_shot.stderr)?
    );
    // EOF is cancellation by contract; deliver it only after the response is observed.
    drop(send);
    assert_eq!(actor.join().expect("session actor panicked"), 0);
    bytes.extend(receive.try_iter().flatten());
    assert!(!String::from_utf8_lossy(&bytes).contains("lease"));
    assert!(
        matches!(service.request(renew), airk_core::service::ControlResponse::Failure { code } if code == "window_unknown")
    );
    Ok(())
}

#[test]
fn native_help_resolves_a_frozen_guide_without_a_folder() {
    let fixture: Value = serde_json::from_str(include_str!(
        "../../../fixtures/split/workbench_help/no-project.json"
    ))
    .unwrap();
    let service = common::BareService::start();
    let read = |args: Value| bare_help(&service, args).unwrap();
    let ranked = read(json!({"question": fixture["question"]}));
    let selected = ranked["documents"]
        .as_array()
        .unwrap()
        .iter()
        .take(3)
        .find(|row| row["id"] == fixture["topic"])
        .expect("frozen no-project guide in top three");
    let guide = read(json!({"topic": selected["id"]}));
    assert_eq!(guide["version"], ranked["version"]);
    assert_eq!(guide["topic"], fixture["topic"]);
    let body = guide["content"].as_str().unwrap();
    assert_eq!(body, selected["text"].as_str().unwrap());
    assert!(
        body.lines()
            .any(|line| line == format!("### {}", fixture["heading"].as_str().unwrap()))
    );
    assert!(
        body.lines()
            .any(|line| Some(line) == fixture["success"].as_str())
    );
}
