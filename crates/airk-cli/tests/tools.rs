// SPDX-License-Identifier: Apache-2.0
use serde_json::{Value, json};
mod common;
use airk_core::service::ToolsCatalogDetail;
use common::parity::{CLOCK_FIELDS, Parity};
use std::{
    fs,
    path::Path,
    process::{Command, Output},
};

fn assert_closed_arguments(schema: &Value, properties: &[&str], required: &[&str]) {
    assert_eq!(schema["type"], "object");
    assert_eq!(schema["additionalProperties"], false);
    let mut actual: Vec<_> = schema["properties"]
        .as_object()
        .expect("argument properties")
        .keys()
        .map(String::as_str)
        .collect();
    actual.sort_unstable();
    assert_eq!(actual, properties);
    let mut actual: Vec<_> = schema
        .get("required")
        .into_iter()
        .flat_map(|required| required.as_array().expect("required argument array"))
        .map(|field| field.as_str().expect("required argument name"))
        .collect();
    actual.sort_unstable();
    assert_eq!(actual, required);
}

fn argument_definition<'a>(root: &'a Value, schema: &'a Value) -> &'a Value {
    schema.get("$ref").map_or(schema, |reference| {
        let reference = reference.as_str().expect("argument schema reference");
        root.pointer(reference.strip_prefix('#').expect("local schema reference"))
            .expect("referenced argument definition")
    })
}

fn assert_native_addition_arguments(tools: &[Value]) {
    let schema =
        |name: &str| &tools.iter().find(|tool| tool["name"] == name).unwrap()["inputSchema"];
    let document = schema("read_document");
    assert_closed_arguments(
        document,
        &[
            "block",
            "continuation",
            "detail",
            "header",
            "index",
            "path",
            "phrase",
            "project",
            "range",
            "row",
            "section",
            "sheet",
            "slide",
            "table",
        ],
        &["path"],
    );
    assert_eq!(
        document["properties"]["project"]["pattern"],
        "^[0-9a-f]{64}$"
    );

    use airk_core::workbench_records::reads::{NativeReadWorkRequest, NativeReadWorkResponse};
    common::assert_read_work_catalog_schemas::<NativeReadWorkRequest, NativeReadWorkResponse>(
        tools,
    );
    let work = schema("read_work");
    let variants = work["anyOf"]
        .as_array()
        .expect("owner project list and legacy variants");
    assert_eq!(variants.len(), 2);
    let project_list = argument_definition(work, &variants[0]);
    let legacy = argument_definition(work, &variants[1])["anyOf"]
        .as_array()
        .expect("single-index list and record variants");
    assert_eq!(legacy.len(), 2);
    let list = argument_definition(work, &legacy[0]);
    for (variant, view) in [(project_list, "project_list"), (list, "list")] {
        assert_closed_arguments(
            variant,
            &[
                "classes",
                "cursor",
                "limit",
                "max_bytes",
                "project_id",
                "retention",
                "view",
            ],
            &["project_id", "view"],
        );
        assert_eq!(
            argument_definition(work, &variant["properties"]["view"])["enum"],
            json!([view])
        );
    }
    let record = argument_definition(work, &legacy[1]);
    assert_closed_arguments(
        record,
        &["cursor", "limit", "max_bytes", "ref", "view"],
        &["ref"],
    );
    assert_closed_arguments(
        argument_definition(work, &record["properties"]["ref"]),
        &["class", "id"],
        &["class", "id"],
    );

    let trail = schema("trail_query");
    assert_closed_arguments(
        trail,
        &[
            "capture",
            "cursor",
            "kinds",
            "limit",
            "max_bytes",
            "path",
            "recording_index",
            "session",
            "since",
            "since_seq",
            "until",
        ],
        &[],
    );
    let path = trail["properties"]["path"]["anyOf"]
        .as_array()
        .expect("optional trail path");
    assert_eq!(path.len(), 2);
    let reference = path
        .iter()
        .find(|item| item.get("$ref").is_some())
        .expect("trail path reference");
    assert_closed_arguments(
        argument_definition(trail, reference),
        &["source_relative_path", "source_root_id"],
        &["source_relative_path", "source_root_id"],
    );
}

/// The native catalog document of a service that holds no folder.
fn catalog(service: &common::BareService, detail: ToolsCatalogDetail) -> anyhow::Result<Value> {
    let response = current_native(
        &service.control,
        airk_core::service::ControlMethod::ToolsCatalog { detail },
    )?;
    let airk_core::service::ControlResponse::ToolsCatalog { document } = response else {
        anyhow::bail!("catalog refused: {}", serde_json::to_string(&response)?);
    };
    Ok(serde_json::from_str(&document)?)
}

/// The complete native Help envelope of a service that holds no folder.
fn bare_help_reply(service: &common::BareService, arguments: Value) -> anyhow::Result<Value> {
    let (response, _) = current_tool(
        &service.control,
        airk_core::service::ToolSelection::Unselected,
        "airk_help",
        arguments,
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
fn the_tool_catalog_answers_without_a_folder_and_exposes_live_schemas() {
    let service = common::BareService::start();
    let list = catalog(&service, ToolsCatalogDetail::List { schemas: true }).unwrap();
    let tools = list["tools"].as_array().unwrap();
    common::assert_owner_tool_catalog_names(tools);
    assert_native_addition_arguments(tools);
    assert!(tools.iter().any(|tool| tool["name"] == "help"));
    let query_scope = tools
        .iter()
        .find(|tool| tool["name"] == "query_scope")
        .expect("query scope metadata tool");
    assert_eq!(query_scope["annotations"]["readOnlyHint"], true);
    let mut discovery_properties =
        airk_core::combined_reads::query_scope::schema()["properties"].clone();
    // Public routing permits only the already configured project binding;
    // it is consumed by Unified before native grant-bound discovery.
    discovery_properties["project"] = query_scope["inputSchema"]["properties"]["project"].clone();
    assert_eq!(discovery_properties["project"]["pattern"], "^[0-9a-f]{64}$");
    assert_eq!(
        query_scope["inputSchema"]["properties"],
        discovery_properties
    );
    assert_eq!(query_scope["inputSchema"]["additionalProperties"], false);
    for field in ["project_ids", "index_ids", "verification", "response_mode"] {
        assert!(
            query_scope["inputSchema"]["properties"]
                .get(field)
                .is_none(),
            "discovery must not advertise {field}"
        );
    }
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
    let status = tools
        .iter()
        .find(|tool| tool["name"] == "index_status")
        .unwrap();
    let description = status["description"].as_str().unwrap();
    assert!(description.contains("index publication") && description.contains("query_concurrency"));
    for tool in tools {
        let tool_name = tool["name"].as_str().unwrap().to_owned();
        let help = catalog(&service, ToolsCatalogDetail::Help { tool: tool_name }).unwrap();
        assert_eq!(&help, tool);
    }
    let search = tools
        .iter()
        .find(|t| t["name"] == "search_passages")
        .unwrap();
    let limit = &search["inputSchema"]["properties"]["limit"];
    assert_eq!(limit["type"], "integer");
    assert_eq!(
        (limit["minimum"].as_u64(), limit["maximum"].as_u64()),
        (Some(1), Some(100))
    );
    assert!(limit.get("default").is_none());
    assert!(
        limit["description"]
            .as_str()
            .unwrap()
            .contains("Maximum number of results. The default is ten.")
    );
    assert!(
        catalog(
            &service,
            ToolsCatalogDetail::Help {
                tool: "not_a_tool".into()
            }
        )
        .is_err()
    );
}

#[test]
fn tool_calls_preserve_evidence_scope_and_argument_errors() {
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
    let status = common::native::body(
        &service
            .tool_until("airk_diagnostics", json!({}), deadline)
            .unwrap(),
    )
    .unwrap();
    common::read_retry::publication_pending(
        &status,
        "tools-test",
        &service.project.binding.to_string(),
    )
    .unwrap();
    // A reviewed index grant intentionally cannot disclose project-wide jobs,
    // process inventory, or watcher state. Observe those using the fixture's
    // native administrative authority, never widen its evidence grant.
    assert_eq!(
        status["runtime"],
        json!({"schema":1,"error":"native_runtime_context_unavailable"})
    );
    assert_eq!(
        status["work"],
        json!({"error":"native_work_context_unavailable"})
    );
    assert!(status["scope_observation"]["fingerprint"].is_string());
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
    let found = service
        .read_tool(
            "airk_search",
            json!({"query":"Authenticate","mode":"lexical","limit":1}),
        )
        .unwrap();
    assert_eq!(found["collection"], "tools-test");
    assert_eq!(found["hits"][0]["citation"]["path"], "README.md");
    let read = json!({"path":"README.md","start_line":1,"end_line":2,"revision":found["publication"]["token"]});
    let read = service.read_tool("airk_read_file", read).unwrap();
    assert_eq!(read["publication"], found["publication"]);
    assert_eq!(
        read["hits"][0]["citation"]["content_hash"],
        found["hits"][0]["citation"]["content_hash"]
    );
    for (tool, arguments, refusal) in [
        (
            "not_a_tool",
            json!({}),
            json!({"code":"UNKNOWN_TOOL","message":"Use the unified tools/list catalog."}),
        ),
        (
            "airk_search",
            json!({"query":"Authenticate","collection":"other"}),
            json!({"text":"failed to deserialize parameters: unknown field `collection`"}),
        ),
        (
            "airk_search",
            json!({"query":"Authenticate","mode":"vector"}),
            json!({"code":"invalid_native_arguments","query_replay_safe":false,
                "query_submitted":false,"retryable":false}),
        ),
        (
            "airk_search",
            json!({"query":42}),
            json!({"text":"failed to deserialize parameters: invalid type: integer `42`, expected a string"}),
        ),
        (
            "airk_read_file",
            json!({"path":"../secret","start_line":1,"end_line":1}),
            json!({"code":"read_failed","message":"invalid indexed source path","retryable":false}),
        ),
    ] {
        assert_eq!(
            service.refused_tool(tool, arguments.clone()).unwrap(),
            refusal,
            "{tool}: {arguments}"
        );
    }
}

#[test]
fn native_help_reports_the_detail_selector_field_without_a_folder() {
    let service = common::BareService::start();
    let args = json!({"topic":"searching","detail":"full"});
    let result = bare_help_reply(&service, args.clone()).unwrap();
    assert_eq!(result["isError"], true);
    assert_eq!(
        result,
        serde_json::to_value(airk_mcp::help::call(args)).unwrap()
    );
    let value: Value =
        serde_json::from_str(result["content"][0]["text"].as_str().unwrap()).unwrap();
    assert_eq!(value["error"]["code"], "invalid_help_arguments");
    assert_eq!(value["error"]["field"], "detail");
    assert!(
        value["error"]["message"]
            .as_str()
            .unwrap()
            .contains("omit detail")
    );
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

fn current_unix_ms() -> anyhow::Result<u64> {
    Ok(u64::try_from(
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)?
            .as_millis(),
    )?)
}

// The final Diagnostics observation in the ordinary settlement helper can
// create a due automatic audit. Observe that distinct native scheduler too.
#[cfg(windows)]
fn current_quiescent(service: &common::Service, until: std::time::Instant) -> anyhow::Result<()> {
    use airk_core::service::{ControlMethod, ControlResponse, JobKind, JobOutcome, JobState};
    service.settle_reviewed_index(until)?;
    let mut observed_audits = std::collections::BTreeSet::new();
    let mut last_idle = None;
    loop {
        anyhow::ensure!(
            std::time::Instant::now() < until,
            "original parity quiescence deadline exhausted"
        );
        let progress = service.metadata(
            ControlMethod::Progress {
                project: service.project.binding,
            },
            until,
        );
        let ControlResponse::Progress {
            observation,
            pending_job,
            queued_jobs,
            queue_truncated,
            ..
        } = progress
        else {
            anyhow::bail!("native quiescence progress unavailable");
        };
        for job in observation
            .as_ref()
            .map(|value| &value.job)
            .into_iter()
            .chain(pending_job.iter())
            .chain(queued_jobs.iter())
        {
            anyhow::ensure!(
                job.project == service.project.binding,
                "quiescence crossed native project"
            );
            if job.kind == JobKind::Verify {
                observed_audits.insert(job.id);
            }
        }
        let idle = pending_job.is_none()
            && queued_jobs.is_empty()
            && queue_truncated == Some(false)
            && observation
                .as_ref()
                .is_none_or(|value| match value.job.state {
                    JobState::Pending | JobState::Running => false,
                    // The registry can settle the job before the worker's final
                    // counters arrive. Parity needs the finished sample as well.
                    JobState::Succeeded => {
                        value.progress.phase == airk_core::service_progress::WorkPhase::Finished
                    }
                    _ => true,
                });
        let registry = airk_store::service::registry::ServiceRegistry::open_saved_before(
            &service.control,
            Some(until),
        )?;
        let due = registry.due_automatic_audits(current_unix_ms()?, 32)?;
        anyhow::ensure!(due.len() < 32, "quiescence audit census truncated");
        let audit_due = due
            .iter()
            .any(|(project, _)| *project == service.project.binding);
        let visible = serde_json::to_value(&observation)?;
        let saved = serde_json::to_value(registry.progress_observation(service.project.binding)?)?;
        drop(registry);
        if !idle
            || audit_due
            || service.background_pending_until(service.project.binding, until)?
            || visible != saved
        {
            last_idle = None;
        } else if last_idle.as_ref() == Some(&visible) {
            // The same terminal sample survived two native queue and durable
            // checks. A job can finish between the checks in one iteration.
            for id in &observed_audits {
                let ControlResponse::Job { job } =
                    service.metadata(ControlMethod::Job { id: *id }, until)
                else {
                    anyhow::bail!("observed audit job disappeared");
                };
                anyhow::ensure!(
                    job.project == service.project.binding
                        && job.kind == JobKind::Verify
                        && job.state == JobState::Succeeded
                        && matches!(job.outcome, Some(JobOutcome::Succeeded { .. })),
                    "actual automatic audit did not complete successfully: {job:?}"
                );
            }
            return Ok(());
        } else {
            last_idle = Some(visible);
        }
        // Every iteration observes actual native state under the same deadline.
        std::thread::yield_now();
    }
}

fn current_tool(
    control: &Path,
    selection: airk_core::service::ToolSelection,
    tool: &str,
    arguments: Value,
) -> anyhow::Result<(airk_core::service::ControlResponse, u64)> {
    let started = current_unix_ms()?;
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(60);
    let method = airk_core::service::ControlMethod::ToolsCall {
        read_attempt: None,
        tool: tool.into(),
        arguments: arguments.as_object().unwrap().clone(),
        selection,
        response_mode: airk_core::service::ToolResponseMode::Full,
        usage_client: airk_core::usage::ClientFamily::Cli,
    };
    loop {
        let response = current_native_until(control, method.clone(), deadline)?;
        if let airk_core::service::ControlResponse::ToolResult { result } = &response
            && let Some(retry) = common::read_retry::within_status_tool(tool, result, deadline)
        {
            std::thread::sleep(retry.delay);
        } else {
            return Ok((response, started));
        }
    }
}

/// Measures admitted Window reads against an already running service. The
/// private manifest pins the published scope and the exact Search arguments.
#[cfg(windows)]
#[test]
#[ignore = "requires a pinned private input and an admitted Windows service"]
fn window_search_external_latency_observer() -> anyhow::Result<()> {
    use airk_core::{
        catalog_management::{CatalogEntity, CatalogItem},
        identity::RevisionToken,
        index_catalog::{IndexId, QueryProjectId},
        scoped_reads::ScopeObservation,
        service::{ControlMethod, ControlResponse, ToolResponseMode},
    };
    use anyhow::{Context, anyhow, ensure};
    use serde::Deserialize;
    use sha2::{Digest, Sha256};
    use std::{collections::BTreeSet, io::Read, path::PathBuf, time::Instant};

    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Input {
        schema: String,
        control: PathBuf,
        repetitions: usize,
        repositories: Vec<Repository>,
    }

    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Repository {
        repo: String,
        index_id: IndexId,
        project_id: QueryProjectId,
        worktree: PathBuf,
        publication_token: RevisionToken,
        requests: Vec<Request>,
    }

    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Request {
        id: String,
        arguments_json: String,
    }

    let path = PathBuf::from(
        std::env::var_os("AIRK_WINDOW_SEARCH_OBSERVER_INPUT")
            .context("missing Window Search observer input")?,
    );
    let expected = std::env::var("AIRK_WINDOW_SEARCH_OBSERVER_INPUT_SHA256")?;
    ensure!(
        path.is_absolute() && path.is_file(),
        "invalid observer input path"
    );
    const MAX_INPUT_BYTES: u64 = 512 * 1024;
    let mut bytes = Vec::new();
    fs::File::open(path)?
        .take(MAX_INPUT_BYTES + 1)
        .read_to_end(&mut bytes)?;
    ensure!(
        bytes.len() as u64 <= MAX_INPUT_BYTES,
        "observer input exceeds cap"
    );
    let input_sha256 = format!("{:x}", Sha256::digest(&bytes));
    ensure!(input_sha256 == expected, "observer input digest differs");
    let input: Input = serde_json::from_slice(&bytes).context("invalid observer input")?;
    ensure!(
        input.schema == "airk.private.window-search-observer-input/1"
            && input.control.is_absolute()
            && input.control.is_dir()
            && (1..=16).contains(&input.repetitions)
            && (1..=2).contains(&input.repositories.len()),
        "invalid observer input scope or repetition count"
    );

    let mut repos = BTreeSet::new();
    let mut indexes = BTreeSet::new();
    for repo in &input.repositories {
        ensure!(
            matches!(repo.repo.as_str(), "bookbuilder" | "munarium")
                && repos.insert(&repo.repo)
                && indexes.insert(repo.index_id)
                && repo.worktree.is_absolute()
                && repo.worktree.is_dir()
                && (1..=32).contains(&repo.requests.len()),
            "invalid observer repository"
        );
        let mut ids = BTreeSet::new();
        for request in &repo.requests {
            ensure!(
                !request.id.is_empty()
                    && request.id.len() <= 64
                    && request
                        .id
                        .bytes()
                        .all(|byte| byte.is_ascii_alphanumeric() || b"_-".contains(&byte))
                    && ids.insert(&request.id)
                    && request.arguments_json.len() <= 16 * 1024,
                "invalid observer request identity or size"
            );
        }
    }

    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()?;
    let rows = runtime.block_on(async {
        let mut rows = Vec::new();
        for repo in &input.repositories {
            let mut requests = Vec::new();
            for request in &repo.requests {
                let arguments: serde_json::Map<String, Value> =
                    serde_json::from_str(&request.arguments_json)
                        .map_err(|_| anyhow!("invalid observer arguments for {}", request.id))?;
                let _: airk_mcp::SearchArgs =
                    serde_json::from_value(Value::Object(arguments.clone()))
                        .map_err(|_| anyhow!("unrecognized Search arguments for {}", request.id))?;
                let args_sha256 =
                    format!("{:x}", Sha256::digest(request.arguments_json.as_bytes()));
                requests.push((&request.id, arguments, args_sha256));
            }

            let window = common::pipe::open_window(
                &input.control,
                "window-search-latency-observer",
                vec![repo.index_id],
                vec![repo.project_id],
            )
            .await?;
            let observed = async {
                let response = common::registry::request_until(
                    &input.control,
                    None,
                    ControlMethod::CatalogDetail {
                        entity: CatalogEntity::Index { id: repo.index_id },
                        expected_catalog_revision: Some(window.catalog_revision),
                    },
                    (Instant::now() + std::time::Duration::from_secs(30)).into(),
                )
                .await?;
                let ControlResponse::CatalogDetail { detail, .. } = response else {
                    anyhow::bail!("observer catalog detail unavailable");
                };
                let Some(CatalogItem::Index(index)) = detail.item else {
                    anyhow::bail!("observer catalog index unavailable");
                };
                ensure!(
                    detail.namespace == window.selection.namespace
                        && detail.revision == window.catalog_revision
                        && index.id == repo.index_id
                        && !index.tombstone
                        && fs::canonicalize(&index.backing.root)?
                            == fs::canonicalize(&repo.worktree)?,
                    "observer catalog worktree or scope differs"
                );

                for repetition in 0..input.repetitions {
                    common::pipe::renew(&input.control, &window).await?;
                    for offset in 0..requests.len() {
                        let position = if repetition % 2 == 0 {
                            offset
                        } else {
                            requests.len() - 1 - offset
                        };
                        let (id, arguments, args_sha256) = &requests[position];
                        let method = ControlMethod::ToolsCall {
                            read_attempt: None,
                            tool: "airk_search".into(),
                            arguments: arguments.clone(),
                            selection: window.tool_selection(),
                            response_mode: ToolResponseMode::Terse,
                            usage_client: airk_core::usage::ClientFamily::Cli,
                        };
                        let started = Instant::now();
                        let response =
                            airk_cli::service_runtime::request(&input.control, method).await;
                        let elapsed_ns = u64::try_from(started.elapsed().as_nanos())?;
                        let result = match response? {
                            ControlResponse::ToolResult { result } => result,
                            ControlResponse::Failure { code } => {
                                anyhow::bail!(
                                    "native Search refused for {}/{id}: {code}",
                                    repo.repo
                                );
                            }
                            other => anyhow::bail!(
                                "unexpected native Search response for {}/{id}: {:?}",
                                repo.repo,
                                std::mem::discriminant(&other)
                            ),
                        };
                        ensure!(
                            result["isError"] != true,
                            "native Search failed for {}/{id}",
                            repo.repo
                        );
                        let body: Value = serde_json::from_str(
                            result["content"][0]["text"]
                                .as_str()
                                .context("observer Search reply body missing")?,
                        )?;
                        let scope: ScopeObservation =
                            serde_json::from_value(body["scope_observation"].clone())?;
                        scope.validate()?;
                        let [member] = scope.members.as_slice() else {
                            anyhow::bail!("observer Search did not project a singleton scope");
                        };
                        let token: RevisionToken =
                            serde_json::from_value(body["publication"]["token"].clone())?;
                        ensure!(
                            scope.selection == window.source()
                                && member.index_id == repo.index_id
                                && matches!(member.memberships.as_slice(), [membership]
                                    if membership.project_id == repo.project_id)
                                && token == repo.publication_token,
                            "observer Search scope or publication differs"
                        );
                        let hits = body["hits"]
                            .as_array()
                            .context("observer Search hits missing")?;
                        let truncated = body["truncated"]
                            .as_bool()
                            .context("observer Search truncation missing")?;
                        let response_sha256 =
                            format!("{:x}", Sha256::digest(serde_json::to_vec(&result)?));
                        let hits_sha256 =
                            format!("{:x}", Sha256::digest(serde_json::to_vec(hits)?));
                        rows.push(json!({
                            "repo": repo.repo,
                            "id": id,
                            "repetition": repetition + 1,
                            "arguments_sha256": args_sha256,
                            "elapsed_ns": elapsed_ns,
                            "response_sha256": response_sha256,
                            "scope_observation": scope,
                            "publication_token": token,
                            "execution": body["execution"],
                            "hit_count": hits.len(),
                            "hits_sha256": hits_sha256,
                            "truncated": truncated,
                        }));
                    }
                }
                Ok::<_, anyhow::Error>(())
            }
            .await;
            let closed = common::pipe::close_window(&input.control, &window).await;
            closed.context("failed to close observer Window")?;
            observed?;
        }
        Ok::<_, anyhow::Error>(rows)
    })?;
    println!(
        "AIRK_WINDOW_SEARCH_OBSERVER_RECEIPT {}",
        json!({
            "schema": "airk.private.window-search-observer-receipt/1",
            "input_sha256": input_sha256,
            "response_mode": "terse",
            "rows": rows,
        })
    );
    Ok(())
}

#[cfg(windows)]
enum WindowRepairCase {
    FirstRequest,
    Paused,
    Concurrent,
    Timing,
}

#[cfg(windows)]
#[test]
fn first_window_search_returns_verified_fts_repair() -> anyhow::Result<()> {
    window_repair_case(WindowRepairCase::FirstRequest)
}

#[cfg(windows)]
#[test]
fn window_search_defers_paused_verify_and_recovers_after_resume() -> anyhow::Result<()> {
    window_repair_case(WindowRepairCase::Paused)
}

#[cfg(windows)]
#[test]
fn concurrent_window_searches_coalesce_one_fts_repair() -> anyhow::Result<()> {
    window_repair_case(WindowRepairCase::Concurrent)
}

#[cfg(windows)]
#[test]
#[ignore = "fixed synthetic 4/40 repair-triggering stress workload; run in an owned Windows fixture"]
fn window_search_synthetic_repair_latency_stress() -> anyhow::Result<()> {
    window_repair_case(WindowRepairCase::Timing)
}

#[cfg(windows)]
fn window_repair_case(case: WindowRepairCase) -> anyhow::Result<()> {
    use airk_core::{
        DocumentLocation, SearchResponse,
        scoped_reads::ScopeObservation,
        service::{ControlMethod, ControlResponse, JobKind, JobOutcome, JobState},
        service_events::{EventCursor, EventKind},
    };
    use airk_store::{
        current::CurrentToken,
        index::DATABASE_FILE,
        service::{collection::Collection, registry::ServiceRegistry},
    };
    use anyhow::{Context, ensure};
    use rusqlite::{Connection, OpenFlags};
    use sha2::{Digest, Sha256};
    use std::time::{Duration, Instant};

    const COLLECTION: &str = "window-fts-repair";
    const TARGET: &str = "target.txt";
    const CONTROL: &str = "control.txt";
    const TARGET_TEXT: &str = "repairneedle café 界";
    const CONTROL_TEXT: &str = "controlneedle façade";
    let root = tempfile::tempdir()?;
    let state = tempfile::tempdir()?;
    fs::write(root.path().join(TARGET), TARGET_TEXT)?;
    fs::write(root.path().join(CONTROL), CONTROL_TEXT)?;
    let service = common::Service::reviewed(root.path(), state.path(), COLLECTION);
    let quiesce = || current_quiescent(&service, Instant::now() + Duration::from_secs(90));
    quiesce()?;
    let window = service.window()?;
    let catalog = service.reviewed_scope();
    assert_eq!(window.selection.index_ids, [catalog.index_id]);
    let project = service.project.binding;
    let store = Collection::existing(
        Path::new(&service.project.data_root),
        &service.project.root,
        &service.project.collection,
    )?
    .selected_store()?;
    let database = store.directory().join(DATABASE_FILE);

    let worker = || -> anyhow::Result<_> {
        let ControlResponse::Inspection {
            observation: Some(observation),
            ..
        } = service.metadata(
            ControlMethod::Inspection { project },
            Instant::now() + Duration::from_secs(90),
        )
        else {
            anyhow::bail!("native worker inspection missing");
        };
        assert_eq!(observation.worker.project, project);
        assert_eq!(observation.worker.service, window.service_instance);
        assert_eq!(
            observation.worker.fencing_generation,
            observation.current_fencing_generation
        );
        Ok(observation.worker)
    };
    let owner = worker()?;

    let fts_count = |connection: &Connection, path: &str| -> anyhow::Result<i64> {
        Ok(connection.query_row(
            "SELECT count(*) FROM fts WHERE rowid IN (
                SELECT c.id FROM chunks c JOIN files f ON c.file_id=f.id WHERE f.path=?1
            )",
            [path],
            |row| row.get(0),
        )?)
    };
    let inject = || -> anyhow::Result<()> {
        let connection = Connection::open_with_flags(&database, OpenFlags::SQLITE_OPEN_READ_WRITE)?;
        assert_eq!(fts_count(&connection, TARGET)?, 1);
        assert_eq!(fts_count(&connection, CONTROL)?, 1);
        assert_eq!(
            connection.execute(
                "DELETE FROM fts WHERE rowid IN (
                    SELECT c.id FROM chunks c JOIN files f ON c.file_id=f.id WHERE f.path=?1
                )",
                [TARGET],
            )?,
            1
        );
        assert_eq!(fts_count(&connection, TARGET)?, 0);
        assert_eq!(fts_count(&connection, CONTROL)?, 1);
        Ok(())
    };

    let cursor_before = || -> anyhow::Result<EventCursor> {
        let deadline = Instant::now() + Duration::from_secs(90);
        let registry = ServiceRegistry::open_saved_before(&service.control, Some(deadline))?;
        assert!(
            !registry
                .due_automatic_audits(current_unix_ms()?, 32)?
                .iter()
                .any(|(due, _)| *due == project)
        );
        let mut cursor = None;
        loop {
            ensure!(Instant::now() < deadline, "Verify baseline event deadline");
            let page = registry.events(Some(project), cursor.as_ref(), 32)?;
            if let Some(next) = page.next {
                cursor = Some(next);
            } else {
                return Ok(page.tail);
            }
        }
    };
    let wait_for_verify = |mut cursor: EventCursor,
                           old: CurrentToken|
     -> anyhow::Result<(CurrentToken, airk_core::service::JobRecord)> {
        let deadline = Instant::now() + Duration::from_secs(90);
        let mut pending = None;
        loop {
            ensure!(Instant::now() < deadline, "native Verify event deadline");
            let registry = ServiceRegistry::open_saved_before(&service.control, Some(deadline))?;
            let page = registry.events(Some(project), Some(&cursor), 32)?;
            for event in &page.events {
                if event.job_kind != Some(JobKind::Verify) {
                    continue;
                }
                let id = event.job.context("Verify event job ID missing")?;
                match event.kind {
                    EventKind::JobPending => assert!(pending.replace(id).is_none()),
                    EventKind::JobFailed | EventKind::JobCanceled => {
                        anyhow::bail!("automatic Verify failed: {event:?}");
                    }
                    EventKind::JobSucceeded => {
                        assert_eq!(pending, Some(id));
                        assert_eq!(event.fencing_generation, Some(owner.fencing_generation));
                        let job = registry.job(id)?;
                        assert_eq!(job.state, JobState::Succeeded);
                        let successor = store.plain_read()?.token();
                        assert_eq!(successor.incarnation, old.incarnation);
                        assert_eq!(successor.sequence, old.sequence + 1);
                        let Some(JobOutcome::Succeeded {
                            revision: Some(revision),
                        }) = &job.outcome
                        else {
                            anyhow::bail!("Verify completion did not retain a revision");
                        };
                        assert_eq!(revision.incarnation, successor.incarnation);
                        assert_eq!(revision.generation, successor.sequence);
                        assert_eq!(revision.revision, successor.digest);
                        let connection = Connection::open_with_flags(
                            &database,
                            OpenFlags::SQLITE_OPEN_READ_ONLY,
                        )?;
                        assert_eq!(fts_count(&connection, TARGET)?, 1);
                        assert_eq!(fts_count(&connection, CONTROL)?, 1);
                        return Ok((successor, job));
                    }
                    _ => {}
                }
            }
            cursor = page.next.unwrap_or(page.tail);
            std::thread::yield_now();
        }
    };

    let search = |literal: &str,
                  path: &str|
     -> anyhow::Result<(SearchResponse, ScopeObservation)> {
        let started = Instant::now();
        let (response, _) = current_tool(
            &service.control,
            window.tool_selection(),
            "airk_search",
            json!({
                "query": literal, "mode": "lexical", "path_prefix": path,
                "limit": 2, "max_bytes": 4096, "full_chunks": true, "verification": "require",
            }),
        )?;
        assert!(started.elapsed() <= airk_core::read_attempt::MAX_READ_BUDGET);
        let ControlResponse::ToolResult { result } = response else {
            anyhow::bail!(
                "external Window Search refused: {}",
                serde_json::to_string(&response)?
            );
        };
        assert_ne!(result["isError"], true, "{result}");
        let body: Value = serde_json::from_str(
            result["content"][0]["text"]
                .as_str()
                .context("full native Search body missing")?,
        )?;
        let scope: ScopeObservation = serde_json::from_value(body["scope_observation"].clone())?;
        assert_eq!(scope.selection, window.source());
        let [member] = scope.members.as_slice() else {
            anyhow::bail!("Window Search did not retain exactly one index");
        };
        assert_eq!(member.index_id, catalog.index_id);
        assert!(
            member
                .memberships
                .iter()
                .any(|membership| membership.project_id == catalog.project_id)
        );
        Ok((serde_json::from_value(body)?, scope))
    };
    let assert_revision = |reply: &SearchResponse, token: CurrentToken| {
        let publication = reply
            .publication
            .as_ref()
            .expect("Search publication missing");
        assert_eq!(
            (
                publication.incarnation,
                publication.generation,
                publication.revision
            ),
            (token.incarnation, token.sequence, token.digest)
        );
        assert!(!reply.truncated);
    };
    let assert_hit = |reply: &SearchResponse, path: &str, text: &str| {
        let [hit] = reply.hits.as_slice() else {
            panic!("expected exactly one cited Search hit for {path}");
        };
        assert!(!hit.truncated);
        assert_eq!(hit.text, text);
        assert_eq!(hit.citation.path, path);
        assert_eq!(
            hit.citation.content_hash,
            format!("{:x}", Sha256::digest(text.as_bytes()))
        );
        assert_eq!(
            hit.citation.location,
            DocumentLocation::Lines { start: 1, end: 1 }
        );
        assert_eq!((hit.citation.start_line, hit.citation.end_line), (1, 1));
    };

    let first_cursor = cursor_before()?;
    let initial = store.plain_read()?.token();
    inject()?;
    let (deferred, scope) = search("repairneedle", TARGET)?;
    assert_revision(&deferred, initial);
    assert!(deferred.hits.is_empty());
    let (warm, _) = wait_for_verify(first_cursor, initial)?;
    let (sample, sample_scope) = search("repairneedle", TARGET)?;
    assert_eq!(sample_scope, scope);
    assert_revision(&sample, warm);
    assert_hit(&sample, TARGET, TARGET_TEXT);

    quiesce()?;
    assert_eq!(worker()?, owner);
    let mut latency_gate = None;
    let physical = match case {
        WindowRepairCase::FirstRequest => {
            let final_cursor = cursor_before()?;
            inject()?;
            let pinned = store.plain_read()?;
            assert_eq!(pinned.token(), warm);
            // This is the only request between fault injection and the verified reply.
            let started = Instant::now();
            let (first_reply, actual_scope) = search("repairneedle", TARGET)?;
            let response_elapsed = started.elapsed();
            let physical = store.plain_read()?.token();
            assert_eq!(pinned.token(), warm);
            drop(pinned);
            let verify = wait_for_verify(final_cursor, warm);
            eprintln!(
                "first FTS Search returned in {response_elapsed:?}: {first_reply:?}; warm={warm:?}; physical={physical:?}; second Verify={verify:#?}"
            );
            assert_eq!(actual_scope, scope);
            assert_eq!(physical.sequence, warm.sequence + 1);
            assert_revision(&first_reply, physical);
            assert_hit(&first_reply, TARGET, TARGET_TEXT);
            assert_eq!(verify?.0, physical);
            physical
        }
        WindowRepairCase::Paused | WindowRepairCase::Concurrent => {
            let pause = |paused: bool| -> anyhow::Result<()> {
                let response =
                    current_native(&service.control, ControlMethod::Pause { project, paused })?;
                ensure!(
                    matches!(response, ControlResponse::Registered { project: saved }
                        if saved.registration == service.project && saved.paused == paused),
                    "native pause acknowledgement did not match the requested project state"
                );
                Ok(())
            };
            let verify_jobs_since = |mut cursor: EventCursor| -> anyhow::Result<_> {
                let until = Instant::now() + Duration::from_secs(90);
                let registry = ServiceRegistry::open_saved_before(&service.control, Some(until))?;
                let mut jobs = std::collections::BTreeSet::new();
                loop {
                    ensure!(Instant::now() < until, "Verify job census deadline");
                    let page = registry.events(Some(project), Some(&cursor), 32)?;
                    for event in page.events {
                        if event.job_kind == Some(JobKind::Verify) {
                            jobs.insert(event.job.context("Verify event job ID missing")?);
                        }
                    }
                    match page.next {
                        Some(next) => cursor = next,
                        None => return Ok(jobs),
                    }
                }
            };
            let final_cursor = cursor_before()?;
            pause(true)?;
            inject()?;
            let pinned = store.plain_read()?;
            assert_eq!(pinned.token(), warm);
            let requests = if matches!(case, WindowRepairCase::Concurrent) {
                let barrier = std::sync::Barrier::new(3);
                let run = || {
                    barrier.wait();
                    let started = Instant::now();
                    let result = search("repairneedle", TARGET);
                    (started, Instant::now(), result)
                };
                std::thread::scope(|threads| -> anyhow::Result<_> {
                    let left = threads.spawn(run);
                    let right = threads.spawn(run);
                    barrier.wait();
                    let left = left
                        .join()
                        .map_err(|_| anyhow::anyhow!("first Window call panicked"))?;
                    let right = right
                        .join()
                        .map_err(|_| anyhow::anyhow!("second Window call panicked"))?;
                    assert!(
                        left.0 < right.1 && right.0 < left.1,
                        "Window call intervals did not overlap"
                    );
                    Ok(vec![left.2?, right.2?])
                })?
            } else {
                vec![search("repairneedle", TARGET)?]
            };
            for (fallback, actual_scope) in requests {
                assert_eq!(actual_scope, scope);
                assert_revision(&fallback, warm);
                assert!(fallback.hits.is_empty());
            }
            assert_eq!(store.plain_read()?.token(), warm);
            assert!(verify_jobs_since(final_cursor.clone())?.is_empty());
            let damaged = Connection::open_with_flags(&database, OpenFlags::SQLITE_OPEN_READ_ONLY)?;
            assert_eq!(fts_count(&damaged, TARGET)?, 0);
            assert_eq!(fts_count(&damaged, CONTROL)?, 1);
            drop(damaged);
            pause(false)?;
            let (repaired, _) = wait_for_verify(final_cursor.clone(), warm)?;
            assert_eq!(pinned.token(), warm);
            drop(pinned);
            quiesce()?;
            assert_eq!(verify_jobs_since(final_cursor)?.len(), 1);
            let (recovered, actual_scope) = search("repairneedle", TARGET)?;
            assert_eq!(actual_scope, scope);
            assert_revision(&recovered, repaired);
            assert_hit(&recovered, TARGET, TARGET_TEXT);
            repaired
        }
        WindowRepairCase::Timing => {
            const COUNT: usize = 40;
            const FAULT_SLOTS: [usize; 4] = [5, 16, 25, 36];
            let mut publication = warm;
            let mut matched_healthy = Vec::with_capacity(COUNT);
            let mut ordinary = Vec::with_capacity(COUNT - FAULT_SLOTS.len());
            let mut repair_triggering = Vec::with_capacity(FAULT_SLOTS.len());
            let mut mixed = Vec::with_capacity(COUNT);
            let mut triggering_fixed = 0;
            let mut deferred = 0;
            let measured = || {
                let now = Instant::now();
                let result = search("repairneedle", TARGET);
                (now.elapsed().as_nanos(), result)
            };
            let baseline = || -> anyhow::Result<_> {
                let token = store.plain_read()?.token();
                Ok((token, measured()))
            };
            let mut stress = |fault: bool| -> anyhow::Result<(u128, bool)> {
                if !fault {
                    let (elapsed, result) = measured();
                    let (reply, actual_scope) = result?;
                    assert_eq!(actual_scope, scope);
                    assert_revision(&reply, publication);
                    assert_hit(&reply, TARGET, TARGET_TEXT);
                    return Ok((elapsed, false));
                }
                let cursor = cursor_before()?;
                inject()?;
                let (elapsed, result) = measured();
                let (reply, actual_scope) = result?;
                assert_eq!(actual_scope, scope);
                let old = publication;
                publication = wait_for_verify(cursor, old)?.0;
                let repaired_on_call = !reply.hits.is_empty();
                if repaired_on_call {
                    assert_revision(&reply, publication);
                    assert_hit(&reply, TARGET, TARGET_TEXT);
                } else {
                    assert_revision(&reply, old);
                }
                Ok((elapsed, repaired_on_call))
            };
            // Alternate request order. Finish each automatic repair outside the timed call.
            for slot in 0..COUNT {
                let fault = FAULT_SLOTS.contains(&slot);
                let (baseline, observed) = if slot % 2 == 0 {
                    (baseline()?, stress(fault)?)
                } else {
                    let observed = stress(fault)?;
                    (baseline()?, observed)
                };
                let (baseline_token, (baseline_time, baseline_reply)) = baseline;
                let (reply, actual_scope) = baseline_reply?;
                assert_eq!(actual_scope, scope);
                assert_revision(&reply, baseline_token);
                assert_hit(&reply, TARGET, TARGET_TEXT);
                matched_healthy.push(baseline_time);
                mixed.push(observed.0);
                if fault {
                    repair_triggering.push(observed.0);
                    triggering_fixed += usize::from(observed.1);
                    deferred += usize::from(!observed.1);
                } else {
                    ordinary.push(observed.0);
                }
            }
            assert_eq!(matched_healthy.len(), COUNT);
            assert_eq!(mixed.len(), COUNT);
            assert_eq!(ordinary.len(), COUNT - FAULT_SLOTS.len());
            assert_eq!(repair_triggering.len(), FAULT_SLOTS.len());
            let p95 = |samples: &[u128]| {
                let mut sorted = samples.to_vec();
                sorted.sort_unstable();
                sorted[(95 * sorted.len()).div_ceil(100) - 1]
            };
            let healthy_p95 = p95(&matched_healthy);
            let mixed_p95 = p95(&mixed);
            let passed = mixed_p95 * 10 <= healthy_p95 * 11;
            println!(
                "{}",
                json!({
                    "scope": "synthetic two-file Windows Window Search stress; no repository qualification",
                    "pair_count": COUNT, "fault_slots_zero_based": FAULT_SLOTS,
                    "healthy_count": matched_healthy.len(), "ordinary_count": ordinary.len(),
                    "repair_trigger_count": repair_triggering.len(), "on_call_repaired": triggering_fixed,
                    "deferred_recovered": deferred, "healthy_p95_ns": healthy_p95,
                    "ordinary_p95_ns": p95(&ordinary), "repair_trigger_p95_ns": p95(&repair_triggering),
                    "mixed_p95_ns": mixed_p95, "p95_threshold_numerator": 11,
                    "p95_threshold_denominator": 10, "passed": passed,
                    "matched_healthy_ns": matched_healthy, "mixed_ns": mixed,
                })
            );
            latency_gate = Some(passed);
            publication
        }
    };

    let (positive, _) = search("controlneedle", CONTROL)?;
    assert_revision(&positive, physical);
    assert_hit(&positive, CONTROL, CONTROL_TEXT);
    let (negative, _) = search("unmatchedneedle", TARGET)?;
    assert_revision(&negative, physical);
    assert!(negative.hits.is_empty());
    assert_eq!(fs::read(root.path().join(TARGET))?, TARGET_TEXT.as_bytes());
    assert_eq!(
        fs::read(root.path().join(CONTROL))?,
        CONTROL_TEXT.as_bytes()
    );
    assert_eq!(worker()?, owner);
    service.shutdown_reviewed()?;
    ensure!(
        latency_gate != Some(false),
        "synthetic mixed p95 exceeded 1.10× matched healthy p95"
    );
    Ok(())
}

/// A registration resolves by its exact folder, storage and collection (M1);
/// another folder is not registered.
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
            ControlMethod as Method, ControlResponse as Response, JobKind, RequestKey,
            ToolsCatalogDetail, WindowLease,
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
    let tools = Method::ToolsCatalog {
        detail: ToolsCatalogDetail::List { schemas: true },
    };
    let catalog = serde_json::to_value(Response::ToolsCatalog {
        document: r#"{"tools":[]}"#.into(),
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
        (tools.clone(), Some((tools, catalog.clone())), Ok(catalog)),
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
    fs::write(source.path().join("notes.md"), "# Notes\n")?;
    let service = common::Service::reviewed(source.path(), data.path(), "ctl-connect");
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

        // AIRK answers the way the client asks. This base has no
        // `project_overview` and `read_source` yet; the package that adds them
        // to `/mcp` changes this to a complete test.
        let test = service
            .cli()
            .args(["mcp", "test", "codex", "--json"])
            .output()?;
        let reply: Value = serde_json::from_slice(&test.stdout)?;
        let stages = &reply["data"]["stages"];
        assert_eq!(stages[0]["code"], "service_running", "{reply}");
        assert_eq!(stages[1]["code"], "endpoint_tools_missing", "{reply}");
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
#[cfg(any(not(windows), all(debug_assertions, feature = "test-i4-fixture")))]
#[test]
fn airkctl_agents_connect_list_repair_remove_on_a_live_service() -> anyhow::Result<()> {
    use airk_core::agent_manual::{ManualClient, ManualScope};
    use anyhow::Context as _;
    use std::{collections::BTreeSet, path::PathBuf};
    // Ctl runs in-process. Isolate every user-level destination in a child and
    // verify retired hooks do not write to the isolated client homes.
    const CHILD: &str = "AIRK_TEST_PROJECT_CONNECT_HOME";
    const HOOK_HOME: &str = "relative-hook-home";
    let hook_homes = ["CLAUDE_CONFIG_DIR", "CODEX_HOME", "COPILOT_HOME"];
    let Some(private) = std::env::var_os(CHILD) else {
        let profile = tempfile::tempdir()?;
        let private = profile.path().canonicalize()?;
        let mut child = std::process::Command::new(std::env::current_exe()?);
        child
            .args([
                "--exact",
                "airkctl_agents_connect_list_repair_remove_on_a_live_service",
                "--nocapture",
            ])
            .env(CHILD, &private)
            .current_dir(&private);
        for key in [
            "HOME",
            "USERPROFILE",
            "APPDATA",
            "LOCALAPPDATA",
            "XDG_CONFIG_HOME",
        ] {
            child.env(key, &private);
        }
        for key in hook_homes {
            child.env(key, HOOK_HOME);
        }
        // The reviewed config editor refuses any inherited Git override.
        // Fixture Git has only its private repository configuration.
        for (key, _) in std::env::vars_os() {
            if key.to_string_lossy().starts_with("GIT_") {
                child.env_remove(key);
            }
        }
        let result = child.output()?;
        anyhow::ensure!(
            result.status.success(),
            "{}\n{}",
            String::from_utf8_lossy(&result.stdout),
            String::from_utf8_lossy(&result.stderr)
        );
        anyhow::ensure!(String::from_utf8_lossy(&result.stdout).contains("1 passed; 0 failed"));
        return Ok(());
    };
    anyhow::ensure!(
        std::env::current_dir()?.canonicalize()? == Path::new(&private).canonicalize()?
    );
    for key in hook_homes {
        anyhow::ensure!(std::env::var(key).as_deref() == Ok(HOOK_HOME));
    }
    #[cfg(windows)]
    let service = {
        let companion = std::env::var_os("AIRK_TEST_I4_AIRKCTL").ok_or_else(|| {
            anyhow::anyhow!("set AIRK_TEST_I4_AIRKCTL to the locally built companion")
        })?;
        let parent = std::env::temp_dir().canonicalize()?;
        let fixture = common::i4_fixture::I4Fixture::prepare(&parent, Path::new(&companion))?;
        drop(airk_host::catalog_test_fixture::authority_one(
            &fixture.control,
            airk_core::identity::Incarnation::from_bytes([0x61; 16]),
        )?);
        fixture.start()?
    };
    #[cfg(windows)]
    let control = &service.installation().control;
    #[cfg(not(windows))]
    let (source, data) = (tempfile::tempdir()?, tempfile::tempdir()?);
    #[cfg(not(windows))]
    let service = common::Service::reviewed(source.path(), data.path(), "ctl-agentcfg");
    #[cfg(not(windows))]
    let control = &service.control;
    let inputs = tempfile::tempdir()?;
    let project = inputs.path().canonicalize()?.join("private");
    airk_cli::local_ipc::prepare_root(&project)?;
    let project = std::path::PathBuf::from(
        project
            .to_str()
            .unwrap()
            .strip_prefix(r"\\?\")
            .unwrap_or(project.to_str().unwrap()),
    );
    for directory in [".codex", ".vscode"] {
        airk_cli::local_ipc::prepare_root(&project.join(directory))?;
    }
    let originals = [
        (
            ManualClient::Claude,
            "claude",
            "claude",
            ".mcp.json",
            "{\n  \"mcpServers\": {\n    \"other\": {\"command\": \"node\", \"args\": [\"x\"]}\n  }\n}\n",
        ),
        (
            ManualClient::Codex,
            "codex",
            "codex",
            ".codex/config.toml",
            "# Preserve the other server.\n[mcp_servers.other]\ncommand = \"node\"\nargs = [\"x\"]\n",
        ),
        (
            ManualClient::Vscode,
            "vscode",
            "copilot",
            ".vscode/mcp.json",
            "{\n  \"servers\": {\n    \"other\": {\"command\": \"node\", \"args\": [\"x\"]}\n  }\n}\n",
        ),
    ];
    // Native targets join each path component; preserve the host's spelling
    // in the complete manual DTO as well as the actual file operations.
    let config_file = |relative: &str| {
        Path::new(relative)
            .components()
            .fold(project.clone(), |path, part| path.join(part.as_os_str()))
    };
    for (_, _, _, relative, original) in originals {
        fs::write(config_file(relative), original)?;
    }
    let ctl = |arguments: &[&str]| -> std::io::Result<Output> {
        common::ctl::Ctl::new()
            .arg("--service-runtime-dir")
            .arg(control)
            .args(["editor", "agents"])
            .args(arguments)
            .arg("--json")
            .output()
    };
    let endpoint = common::ctl::data(&ctl(&["endpoint"])?)?;
    let url = endpoint["url"].as_str().unwrap();
    let folder = project.to_str().unwrap();

    // Each edited file has one row, and no row names a kept copy.
    let edited = |actions: &[Value], files: BTreeSet<PathBuf>| -> anyhow::Result<()> {
        let mut seen = BTreeSet::new();
        for action in actions {
            assert!(action.get("recovery").is_none(), "{action}");
            let file = action["file"].as_str().context("missing edited file")?;
            assert!(seen.insert(Path::new(file).canonicalize()?), "{action}");
        }
        assert_eq!(seen, files);
        assert!(!project.join(".airk").exists());
        Ok(())
    };

    let mut connected_files = Vec::new();
    for (client, name, report_name, relative, original) in originals {
        let file = config_file(relative);
        let manual = airk_core::agent_manual::entry(
            client,
            ManualScope::Project,
            file.to_str().unwrap().into(),
            "airk",
            url.parse()?,
        )?;
        let requested = common::ctl::data(&ctl(&[
            "manual",
            "--client",
            name,
            "--project-folder",
            folder,
        ])?)?;
        assert_eq!(requested, serde_json::to_value(&manual)?);
        assert_eq!(
            fs::read_to_string(&file)?,
            original,
            "manual must be read-only"
        );
        let connected = common::ctl::data(&ctl(&[
            "connect",
            "--client",
            name,
            "--project-folder",
            folder,
        ])?)?;

        assert_eq!(
            connected,
            json!({"schema":1,"client":report_name,"scope":"project", "file":file,
            "serverKey":"airk","url":url,"configuredScope":null,"changed":true,"manual":manual,
            "hooks":{"skipped":"AIRK activity recording hooks have been retired."}})
        );
        assert!(!Path::new(HOOK_HOME).exists());
        let text = fs::read_to_string(&file)?;
        assert!(text.contains("other") && text.contains(url), "{text}");
        for retired in [
            "Authorization",
            "headersHelper",
            "http_headers_helper",
            "bearer_token_env_var",
            "agents credential",
            "airk1.",
        ] {
            assert!(
                !text.contains(retired),
                "unexpected credential marker {retired}: {text}"
            );
        }
        let unchanged = common::ctl::data(&ctl(&[
            "connect",
            "--client",
            name,
            "--project-folder",
            folder,
        ])?)?;
        let mut expected = connected;
        expected["changed"] = json!(false);
        assert_eq!(unchanged, expected);
        assert_eq!(fs::read_to_string(&file)?, text);
        connected_files.push((client, file, text));
    }
    let list = || -> anyhow::Result<Value> {
        common::ctl::data(&ctl(&["list", "--project-folder", folder, "--no-user"])?)
    };
    let listed = list()?;
    assert_eq!(listed["findings"], json!([]), "{listed}");
    assert_eq!(listed["blockers"], json!([]), "{listed}");
    let entries = listed["entries"].as_array().unwrap();
    assert_eq!(entries.len(), 3, "{listed}");
    for entry in entries {
        assert!(entry.get("connectionId").is_none(), "{entry}");
        assert_eq!(entry["url"], url);
        // The wire name of the URL transport is unchanged; the URL is http
        // (local trust plan C) and no trust observation exists any more.
        assert_eq!(entry["transport"], "https");
        assert!(url.starts_with("http://127.0.0.1:"), "{url}");
        assert_eq!(entry["scope"], "project");
        assert_eq!(entry["status"], json!("ok"), "{entry}");
    }
    // Every retired source form refuses and preserves all complete files.
    let id = "0123456789abcdef0123456789abcdef";
    for retired in [
        vec!["--connection-id", id],
        vec!["--selection-file", "missing-selection.json"],
        vec![
            "--connection-id",
            id,
            "--selection-file",
            "missing-selection.json",
        ],
    ] {
        let mut arguments = vec!["connect", "--client", "claude", "--project-folder", folder];
        arguments.extend(retired);
        let output = ctl(&arguments)?;
        // The retired selectors are no longer arguments: a usage error.
        let (exit, refusal, _) = common::ctl::error(&output)?;
        assert_eq!(exit, 2, "{refusal}");
        assert_eq!(refusal["retryable"], false, "{refusal}");
        for (_, file, bytes) in &connected_files {
            assert_eq!(fs::read_to_string(file)?, *bytes);
        }
    }
    // Stale endpoint and credential fields are recognized; repair preserves
    // every other field and removes the retired authority rather than re-enrolling.
    let mut stale_inputs = BTreeSet::new();
    for (client, file, text) in &connected_files {
        let stale = if *client == ManualClient::Codex {
            text.replace(url, "https://127.0.0.1:1/mcp").replace(
                "[mcp_servers.airk]\n",
                "[mcp_servers.airk]\nbearer_token_env_var = \"RETIRED_TOKEN\"\n",
            )
        } else {
            let mut value: Value = serde_json::from_str(text)?;
            let container = if *client == ManualClient::Claude {
                "mcpServers"
            } else {
                "servers"
            };
            value[container]["airk"]["url"] = json!("https://127.0.0.1:1/mcp");
            value[container]["airk"]["headers"]["Authorization"] =
                json!("Bearer retired-placeholder");
            value[container]["airk"]["headersHelper"] = json!(
                "retired airk agents credential --connection-id <connection-id> --format header-json"
            );
            serde_json::to_string_pretty(&value)?
        };
        fs::write(file, &stale)?;
        stale_inputs.insert(file.canonicalize()?);
    }
    let stale = list()?;
    let findings = stale["findings"].as_array().unwrap();
    assert_eq!(findings.len(), 3, "{stale}");
    assert!(
        findings
            .iter()
            .all(|finding| finding["problem"] == "https_unknown_connection"
                && finding["detail"].as_str().unwrap().contains("U110")),
        "{stale}"
    );
    let repaired = common::ctl::data(&ctl(&["repair", "--project-folder", folder, "--no-user"])?)?;
    assert_eq!(repaired["schema"], 1);
    assert_eq!(repaired["blockers"], json!([]));
    let actions = repaired["actions"].as_array().unwrap();
    assert_eq!(actions.len(), 3, "{repaired}");
    for action in actions {
        assert_eq!(action["changed"], true, "{action}");
        assert_eq!(action["error"], Value::Null, "{action}");
        assert_eq!(action["url"], url);
        assert_eq!(action["problem"], "https_unknown_connection");
    }
    edited(actions, stale_inputs)?;
    for (client, file, text) in &connected_files {
        let repaired = fs::read_to_string(file)?;
        if *client == ManualClient::Codex {
            assert_eq!(
                toml::from_str::<toml::Value>(&repaired)?,
                toml::from_str::<toml::Value>(text)?
            );
            assert!(repaired.contains("# Preserve the other server."));
        } else {
            // The credential goes. The table that held it stays, now empty.
            let mut expected: Value = serde_json::from_str(text)?;
            let container = if *client == ManualClient::Claude {
                "mcpServers"
            } else {
                "servers"
            };
            expected[container]["airk"]["headers"] = json!({});
            assert_eq!(serde_json::from_str::<Value>(&repaired)?, expected);
        }
    }
    assert_eq!(list()?["findings"], json!([]));
    // Local trust plan C: an entry an HTTPS build wrote (the same port, the
    // https:// URL, no credential) is AIRK's, an endpoint mismatch, and repair
    // rewrites it to the live http:// endpoint.
    let legacy = url.replacen("http://", "https://", 1);
    let mut legacy_inputs = BTreeSet::new();
    for (_, file, text) in &connected_files {
        let legacy = text.replace(url, &legacy);
        fs::write(file, &legacy)?;
        legacy_inputs.insert(file.canonicalize()?);
    }
    let old = list()?;
    let findings = old["findings"].as_array().unwrap();
    assert_eq!(findings.len(), 3, "{old}");
    assert!(
        findings
            .iter()
            .all(|finding| finding["problem"] == "https_endpoint_mismatch"
                && finding["url"] == legacy.as_str()),
        "{old}"
    );
    let repaired = common::ctl::data(&ctl(&["repair", "--project-folder", folder, "--no-user"])?)?;
    let actions = repaired["actions"].as_array().unwrap();
    assert_eq!(actions.len(), 3, "{repaired}");
    for action in actions {
        assert_eq!(action["changed"], true, "{action}");
        assert_eq!(action["url"], url);
        assert_eq!(action["problem"], "https_endpoint_mismatch");
    }
    edited(actions, legacy_inputs)?;
    for (_, file, text) in &connected_files {
        assert_eq!(fs::read_to_string(file)?, *text);
    }
    assert_eq!(list()?["findings"], json!([]));
    let no_op = common::ctl::data(&ctl(&["repair", "--project-folder", folder, "--no-user"])?)?;
    assert_eq!(no_op, json!({"schema":1,"actions":[],"blockers":[]}));
    let remove_inputs = connected_files
        .iter()
        .map(|(_, file, _)| file.canonicalize())
        .collect::<std::io::Result<_>>()?;
    let removed = common::ctl::data(&ctl(&["remove", "--project-folder", folder, "--no-user"])?)?;
    let actions = removed["actions"].as_array().unwrap();
    assert_eq!(actions.len(), 3, "{removed}");
    edited(actions, remove_inputs)?;
    assert!(
        actions
            .iter()
            .all(|action| action["changed"] == true && action["error"].is_null()),
        "{removed}"
    );
    assert_eq!(removed["blockers"], json!([]));
    assert_eq!(list()?["entries"], json!([]));
    for (client, _, _, relative, original) in originals {
        let final_text = fs::read_to_string(config_file(relative))?;
        if client == ManualClient::Codex {
            assert_eq!(
                toml::from_str::<toml::Value>(&final_text)?,
                toml::from_str::<toml::Value>(original)?
            );
            assert!(final_text.contains("# Preserve the other server."));
        } else {
            assert_eq!(
                serde_json::from_str::<Value>(&final_text)?,
                serde_json::from_str::<Value>(original)?
            );
        }
    }
    // AIRK never replaces a read-only file. Use a stale live-format AIRK entry so
    // repair also attempts the edit.
    let unsafe_project = inputs.path().join("read-only");
    airk_ipc::endpoint::prepare_root(&unsafe_project)?;
    let unsafe_file = unsafe_project.join(".mcp.json");
    let original = serde_json::to_vec(&json!({"mcpServers": {
        "airk": {"type": "http", "url": legacy},
        "other": {"command": "node"}
    }}))?;
    fs::write(&unsafe_file, &original)?;
    let writable = fs::metadata(&unsafe_file)?.permissions();
    let mut read_only = writable.clone();
    read_only.set_readonly(true);
    fs::set_permissions(&unsafe_file, read_only)?;
    let unsafe_folder = unsafe_project.to_str().unwrap();
    let manual = common::ctl::data(&ctl(&[
        "manual",
        "--client",
        "claude",
        "--project-folder",
        unsafe_folder,
    ])?)?;
    let refused = ctl(&[
        "connect",
        "--client",
        "claude",
        "--project-folder",
        unsafe_folder,
    ])?;
    let (_, refused, native) = common::ctl::error(&refused)?;
    assert_eq!(refused["code"], "agent_config_edit_refused");
    let typed: airk_core::agent_manual::AgentConfigRefusal =
        serde_json::from_value(native.clone())?;
    assert_eq!(native["reason"], "automatic_policy");
    assert_eq!(serde_json::to_value(typed.manual)?, manual);
    assert_eq!(typed.file, manual["file"].as_str().unwrap());
    assert_eq!(fs::read(&unsafe_file)?, original);
    assert!(!unsafe_project.join(".airk").exists());

    for action in ["repair", "remove"] {
        let result = common::ctl::data(&ctl(&[
            action,
            "--project-folder",
            unsafe_folder,
            "--no-user",
        ])?)?;
        let actions = result["actions"].as_array().expect("agent action rows");
        assert_eq!(actions.len(), 1, "{result}");
        assert_eq!(actions[0]["file"], manual["file"]);
        assert_eq!(actions[0]["serverKey"], "airk");
        assert_eq!(actions[0]["changed"], Value::Null);
        assert_eq!(actions[0]["reason"], Value::Null);
        assert!(actions[0]["error"].is_string(), "{result}");
        assert_eq!(result["blockers"], json!([]));
        assert_eq!(fs::read(&unsafe_file)?, original);
        assert!(!unsafe_project.join(".airk").exists());
    }
    fs::set_permissions(&unsafe_file, writable)?;

    #[cfg(windows)]
    {
        check_isolated_predecessor_hook_cleanup(&service, &project)?;
        service.shutdown()?;
    }
    #[cfg(not(windows))]
    service.shutdown_reviewed()?;
    Ok(())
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
