// SPDX-License-Identifier: Apache-2.0
//! Real loopback Admin admission and native owner parity on an isolated service.
mod catalog_management;
mod common;
use airk_core::{
    service::{ControlMethod, ControlResponse, ToolResponseMode, ToolSelection},
    usage::ClientFamily,
};
use anyhow::{Context, Result, ensure};
use serde_json::{Value, json};
use std::{path::Path, time::Duration};
use tokio::io::{AsyncReadExt, AsyncWriteExt};

/// Platforms with a same-user peer observer (review H1); elsewhere the admin
/// API is refused with `admin_peer_refused` (fail closed).
const PEER_PROOF: bool = cfg!(any(windows, target_os = "linux", target_os = "macos"));

struct Reply {
    status: u16,
    headers: Vec<(String, String)>,
    body: Vec<u8>,
}

impl Reply {
    fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(key, _)| key.eq_ignore_ascii_case(name))
            .map(|(_, value)| value.as_str())
    }
    fn json(&self) -> Value {
        serde_json::from_slice(&self.body).unwrap_or(Value::Null)
    }
    fn code(&self) -> String {
        self.json()["error"]["code"]
            .as_str()
            .unwrap_or_default()
            .to_owned()
    }
}

fn settled_answer_publication(status: &Value) -> Result<bool> {
    use airk_core::readiness::{SemanticReadiness, SemanticState};
    let readiness: SemanticReadiness =
        serde_json::from_value(status["semantic_readiness"].clone())?;
    ensure!(readiness.version == 1, "unknown semantic readiness version");
    let enabled = status["vectors_enabled"]
        .as_bool()
        .context("saved vector policy is unknown")?;
    match readiness.state {
        SemanticState::Ready => {
            ensure!(
                enabled && readiness.failure.is_none(),
                "ready semantic state contradicts saved policy"
            );
            Ok(true)
        }
        SemanticState::Disabled => {
            ensure!(
                !enabled && readiness.failure.is_none(),
                "disabled semantic state lacks declared disabled policy"
            );
            Ok(true)
        }
        SemanticState::Pending | SemanticState::Partial => Ok(false),
        SemanticState::Unavailable | SemanticState::Failed => {
            anyhow::bail!("native semantic publication unavailable: {readiness:?}")
        }
    }
}
fn retain_answer_comparison(
    control: &Path,
    request: &Value,
    budget: &airk_core::arbiter::answer_loop::BudgetV3,
    browser: &Value,
    native: &Value,
    normalized: Option<(&Value, &Value)>,
    reason: &str,
) -> Result<std::path::PathBuf> {
    let raw = match airk_host::service_logs::export_raw(control) {
        Ok(bytes) => json!({"bytes":bytes}),
        Err(error) => json!({"export_error":format!("{error:#}")}),
    };
    let directory = Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(Path::parent)
        .context("workspace root missing")?
        .join("artifacts/testing/admin-plane");
    std::fs::create_dir_all(&directory)?;
    let path = directory.join(format!(
        "{}.json",
        airk_kernel::service_broker::new_instance_id()?
    ));
    use std::io::Write;
    let mut file = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&path)?;
    file.write_all(&serde_json::to_vec_pretty(&json!({"label":"finite Admin Answer original diagnostic",
        "original_request":request,"budget":budget,"browser_i3":browser,"native_i3":native,
        "normalized":normalized.map(|(browser,native)|json!({"browser_i3":browser,"native_i3":native})),
        "raw_service_logs":raw,"comparison_failure":reason,"replayed":false}))?)?;
    Ok(path)
}

#[test]
fn answer_publication_wait_requires_native_semantic_epoch_and_declared_policy() -> Result<()> {
    use airk_core::readiness::*;
    let mut readiness = SemanticReadiness {
        version: 1,
        state: SemanticState::Pending,
        default_search_policy: DefaultSearchPolicy::PartialHybrid,
        selected_artifacts: 1,
        completed_artifacts: 0,
        selected_units: Some(1),
        completed_units: 0,
        first_ready_unix_ms: None,
        fully_ready_unix_ms: None,
        selection_digest: None,
        pipeline_digest: None,
        failure: None,
    };
    let status = |readiness: &SemanticReadiness, enabled: bool| json!({"vectors_enabled":enabled,"semantic_readiness":readiness});
    assert!(!settled_answer_publication(&status(&readiness, true))?);
    readiness.state = SemanticState::Ready;
    readiness.completed_artifacts = 1;
    readiness.completed_units = 1;
    assert!(settled_answer_publication(&status(&readiness, true))?);
    assert!(settled_answer_publication(&status(&readiness, false)).is_err());
    readiness.state = SemanticState::Disabled;
    assert!(settled_answer_publication(&status(&readiness, false))?);
    assert!(settled_answer_publication(&status(&readiness, true)).is_err());
    let mut unknown = status(&readiness, false);
    unknown.as_object_mut().unwrap().remove("vectors_enabled");
    assert!(settled_answer_publication(&unknown).is_err());
    readiness.state = SemanticState::Failed;
    assert!(settled_answer_publication(&status(&readiness, true)).is_err());
    readiness.state = SemanticState::Unavailable;
    assert!(settled_answer_publication(&status(&readiness, true)).is_err());
    Ok(())
}

#[test]
fn native_lightweight_status_is_not_a_complete_semantic_readiness_document() -> Result<()> {
    let source = tempfile::tempdir()?;
    let data = tempfile::tempdir()?;
    std::fs::write(
        source.path().join("fixture.md"),
        "# Native status fixture\nOriginal indexed text.\n",
    )?;
    let kernel = airk_kernel::Kernel::open(source.path(), Some(data.path().into()))?;
    kernel.configure_vectors(false)?;
    kernel.index()?;
    let summary = kernel.status_summary()?;
    assert!(summary["semantic_readiness"].get("version").is_none());
    assert!(summary.get("vectors_enabled").is_none());
    assert!(
        serde_json::from_value::<airk_core::readiness::SemanticReadiness>(
            summary["semantic_readiness"].clone()
        )
        .is_err()
    );
    assert!(settled_answer_publication(&summary).is_err());
    let complete = serde_json::to_value(kernel.status()?)?;
    let typed: airk_core::readiness::SemanticReadiness =
        serde_json::from_value(complete["semantic_readiness"].clone())?;
    assert_eq!(typed.version, 1);
    assert_eq!(typed.state, airk_core::readiness::SemanticState::Disabled);
    assert!(settled_answer_publication(&complete)?);
    Ok(())
}

fn dechunk(mut bytes: &[u8]) -> Result<Vec<u8>> {
    let mut out = Vec::new();
    loop {
        let line = bytes
            .windows(2)
            .position(|window| window == b"\r\n")
            .context("chunk size line")?;
        let size = usize::from_str_radix(
            std::str::from_utf8(&bytes[..line])?
                .split(';')
                .next()
                .unwrap_or_default()
                .trim(),
            16,
        )?;
        bytes = &bytes[line + 2..];
        if size == 0 {
            return Ok(out);
        }
        ensure!(bytes.len() >= size + 2, "truncated chunk");
        out.extend_from_slice(&bytes[..size]);
        bytes = &bytes[size + 2..];
    }
}

/// One request on a fresh plain-HTTP loopback connection.
fn exchange(port: u16, request: String) -> Result<Reply> {
    exchange_before(
        port,
        request,
        std::time::Instant::now() + Duration::from_secs(60),
    )
}
fn exchange_before(port: u16, request: String, deadline: std::time::Instant) -> Result<Reply> {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()?;
    let bytes = runtime.block_on(async {
        let exchange = async {
            let mut socket =
                tokio::net::TcpStream::connect((std::net::Ipv4Addr::LOCALHOST, port)).await?;
            socket.write_all(request.as_bytes()).await?;
            let mut bytes = Vec::new();
            (&mut socket).take(8 << 20).read_to_end(&mut bytes).await?;
            Ok::<_, anyhow::Error>(bytes)
        };
        tokio::time::timeout_at(tokio::time::Instant::from_std(deadline), exchange)
            .await
            .context("admin request timed out")?
    })?;
    let split = bytes
        .windows(4)
        .position(|window| window == b"\r\n\r\n")
        .context("response has no header end")?;
    let head = std::str::from_utf8(&bytes[..split])?;
    let mut lines = head.split("\r\n");
    let status = lines
        .next()
        .and_then(|line| line.split(' ').nth(1))
        .and_then(|code| code.parse().ok())
        .context("malformed status line")?;
    let headers: Vec<(String, String)> = lines
        .filter_map(|line| line.split_once(':'))
        .map(|(name, value)| (name.trim().to_owned(), value.trim().to_owned()))
        .collect();
    let mut body = bytes[split + 4..].to_vec();
    if headers.iter().any(|(name, value)| {
        name.eq_ignore_ascii_case("transfer-encoding") && value.eq_ignore_ascii_case("chunked")
    }) {
        body = dechunk(&body)?;
    }
    Ok(Reply {
        status,
        headers,
        body,
    })
}

fn http_request(method: &str, target: &str, headers: &[(&str, &str)], body: &str) -> String {
    let mut text = format!("{method} {target} HTTP/1.1\r\n");
    for (name, value) in headers {
        text.push_str(&format!("{name}: {value}\r\n"));
    }
    if method == "POST" {
        text.push_str(&format!("Content-Length: {}\r\n", body.len()));
    }
    text.push_str("Connection: close\r\n\r\n");
    text.push_str(body);
    text
}

/// `airk admin url`: (exit code, stdout, stderr).
fn admin_url(control: &Path) -> (u8, String, String) {
    management_cli(control, &["admin", "url"])
}

fn management_cli(control: &Path, arguments: &[&str]) -> (u8, String, String) {
    let (mut stdout, mut stderr) = (Vec::new(), Vec::new());
    let mut io = airkctl::cli::Io {
        read_attempt: None,
        stdin: &mut std::io::empty(),
        stdout: &mut stdout,
        stderr: &mut stderr,
        full_responses: false,
        window: None,
    };
    let arguments = ["airk", "--service-runtime-dir", control.to_str().unwrap()]
        .into_iter()
        .chain(arguments.iter().copied())
        .map(std::ffi::OsString::from)
        .collect();
    let code = airkctl::cli::run(arguments, &mut io);
    (
        code,
        String::from_utf8(stdout).unwrap(),
        String::from_utf8(stderr).unwrap(),
    )
}

#[test]
fn management_usage_preserves_reports_and_refusals_over_http_i2_and_cli() -> Result<()> {
    use airk_core::{
        identity::Incarnation,
        native_admin::{NativeAdminAssembly, NativeAdminChunk},
    };
    use airkctl::contract::{I2_CONTRACT, MAX_RESPONSE_FRAME_BYTES, SESSION_PROTOCOL};
    use std::net::{Ipv4Addr, Shutdown, TcpListener, TcpStream};

    let source = tempfile::tempdir()?;
    let data = tempfile::tempdir()?;
    let service = common::Service::reviewed(source.path(), data.path(), "management-parity");
    if !PEER_PROOF {
        return service.shutdown_reviewed();
    }
    let (code, url, stderr) = admin_url(&service.control);
    assert_eq!(code, 0, "{stderr}");
    let port = bookmark_port(&url);
    let host = format!("127.0.0.1:{port}");
    let origin = format!("http://{host}");
    let bearer = admin_bearer(&service)?;
    let http = |operation: &str, body: &Value| {
        exchange(
            port,
            http_request(
                "POST",
                &format!("/admin/api/v1/call/{operation}"),
                &[
                    ("Host", &host),
                    ("Origin", &origin),
                    ("Authorization", &bearer),
                    ("X-AIRK-Request", "1"),
                    ("Content-Type", "application/json"),
                ],
                &body.to_string(),
            ),
        )
    };

    let pipe = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))?;
    let mut stream = TcpStream::connect(pipe.local_addr()?)?;
    stream.set_read_timeout(Some(Duration::from_secs(20)))?;
    stream.set_write_timeout(Some(Duration::from_secs(20)))?;
    let (writer, _) = pipe.accept()?;
    let reader = writer.try_clone()?;
    let mut options =
        airkctl::cli::session::Options::new(env!("CARGO_PKG_VERSION"), "0".repeat(64));
    options.control_root = Some(service.control.clone());
    options.capabilities = vec!["admin-management/1".into()];
    let session =
        std::thread::spawn(move || airkctl::cli::session::serve_streams(reader, writer, options));

    let result = (|| -> Result<()> {
        let mut next = 1;
        let mut request = |body: Value| -> Result<(Incarnation, Value)> {
            let id = Incarnation::from_bytes([next; 16]);
            next += 1;
            airk_ipc::frame::write_frame(&mut stream, &json!({"id":id,"request":body}))?;
            let reply: Value =
                airk_ipc::frame::read_frame_limited(&mut stream, MAX_RESPONSE_FRAME_BYTES)?
                    .context("I2 management session closed before the response")?;
            assert_eq!(reply["id"], json!(id));
            Ok((id, reply["outcome"].clone()))
        };
        let (_, hello) = request(json!({"hello":{"protocol":SESSION_PROTOCOL,
            "client":{"name":"management-parity","version":"1"},"i2_contracts":[I2_CONTRACT]}}))?;
        assert_eq!(hello["status"], "hello");

        let mut observe = |operation: &str, body: Value| -> Result<(u16, Value)> {
            let browser = http(operation, &body)?;
            let (target, mut outcome) = request(json!({"admin_call":{
                "operation":operation,"body":body,"deadline_ms":15000
            }}))?;
            let mut assembly = NativeAdminAssembly::default();
            let result = loop {
                assert_eq!(outcome["status"], "admin_chunk", "{outcome}");
                let chunk: NativeAdminChunk = serde_json::from_value(outcome["chunk"].clone())?;
                assert_eq!(chunk.http_status, browser.status, "{operation}");
                if let Some(result) = assembly.push(&chunk)? {
                    break result;
                }
                (_, outcome) = request(json!({"admin_read":{
                    "target":target,"offset":chunk.validate()?
                }}))?;
            };
            assert_eq!(
                result,
                browser.json(),
                "complete {operation} response for {body}"
            );
            Ok((browser.status, result))
        };

        let binding = service.project.binding.to_string();
        for format in ["json", "csv", "markdown"] {
            let body = json!({"usage_document":{"project":binding,"read":{"report":{"days":30,"format":format}}}});
            let (status, native) = observe("usage.document", body)?;
            assert_eq!(status, 200, "{native}");
            let (code, stdout, stderr) = management_cli(
                &service.control,
                &[
                    "--service-project",
                    &binding,
                    "usage",
                    "report",
                    "--days",
                    "30",
                    "--format",
                    format,
                ],
            );
            assert_eq!((code, stderr.as_str()), (0, ""));
            let document = &native["result"]["document"];
            if format == "json" {
                assert_eq!(*document, serde_json::from_str::<Value>(&stdout)?);
            } else {
                assert_eq!(document.as_str(), Some(stdout.as_str()));
            }
        }

        let input = json!({"usage_document":{"project":binding,"read":{"report":{"days":31,"format":"json"}}}});
        let (status, native) = observe("usage.document", input)?;
        assert!(status >= 400, "{native}");
        assert_eq!(native["error"]["retryable"], false);
        let (code, stdout, stderr) = management_cli(
            &service.control,
            &[
                "--output",
                "json",
                "--service-project",
                &binding,
                "usage",
                "report",
                "--days",
                "31",
                "--format",
                "json",
            ],
        );
        assert_ne!(code, 0, "{stdout}");
        let error: Value = serde_json::from_str(&stderr)?;
        assert_eq!(error["retryable"], native["error"]["retryable"], "{error}");
        assert_eq!(error["native"], native["error"]["native"], "{error}");
        Ok(())
    })();
    let _ = stream.shutdown(Shutdown::Both);
    session.join().expect("management I2 worker panicked");
    service.shutdown_reviewed()?;
    result
}

fn bookmark_port(url: &str) -> u16 {
    url.trim()
        .strip_prefix("http://127.0.0.1:")
        .unwrap()
        .strip_suffix("/admin/spaces/service/manage/index-library")
        .unwrap()
        .parse()
        .unwrap()
}

fn admin_bearer(service: &common::Service) -> Result<String> {
    admin_bearer_from(
        &service.control,
        service.request(ControlMethod::HttpEndpoint),
    )
}

fn admin_bearer_from(control: &Path, response: ControlResponse) -> Result<String> {
    let ControlResponse::HttpEndpoint {
        endpoint: Some(endpoint),
    } = response
    else {
        anyhow::bail!("fixture HTTP endpoint unavailable");
    };
    let token = airk_ipc::http_access::load(control, &endpoint)?;
    Ok(format!("Bearer {token}"))
}

/// Run the actual owner pipe, authenticated I3 HTTP and private editor Admin
/// operations against a foreground service with fixture-only installation discovery.
#[cfg(all(windows, debug_assertions, feature = "test-i4-fixture"))]
#[test]
fn management_agent_settings_preserve_full_reads_and_owner_revision() -> Result<()> {
    let airkctl = std::env::var_os("AIRK_TEST_I4_AIRKCTL")
        .context("set AIRK_TEST_I4_AIRKCTL to the locally built companion")?;
    let parent = std::env::temp_dir().canonicalize()?;
    let fixture = common::i4_fixture::I4Fixture::prepare(&parent, Path::new(&airkctl))?;
    let trail = seed_management_trail(&fixture)?;
    let service = fixture.start()?;
    compare_agent_management_transports(&service.installation().control, &trail, |method| {
        service.request(method)
    })?;
    service.shutdown()
}

#[cfg(all(windows, debug_assertions, feature = "test-i4-fixture"))]
struct ManagementTrail {
    selection: Value,
    index: airk_core::index_catalog::IndexId,
    sessions: [airk_core::workbench_records::WorkbenchId; 2],
}

#[cfg(all(windows, debug_assertions, feature = "test-i4-fixture"))]
fn seed_management_trail(fixture: &common::i4_fixture::I4Fixture) -> Result<ManagementTrail> {
    use airk_core::{
        catalog_setup::SetupSource, identity::Incarnation, index_catalog::QueryProjectId,
        workbench_records::TrailEvent,
    };
    use airk_service::workbench_records::{RecordScope, WriteResult};

    let source = fixture.root.join("trail-source");
    airk_cli::local_ipc::prepare_root(&source)?;
    let registration =
        airk_host::service_registration::prepare(&source, &fixture.root.join("data"), "trail")?;
    let mut registry = airk_host::catalog_test_fixture::authority_one(
        &fixture.control,
        Incarnation::from_bytes([0x62; 16]),
    )?;
    let seed = 0x63;
    airk_host::catalog_test_fixture::reviewed_index(
        &mut registry,
        &registration,
        vec![SetupSource {
            canonical_path: registration.root.clone(),
            aliases: Vec::new(),
            owner: true,
        }],
        seed,
    )?;
    let index = registry
        .catalog_index_for_binding(registration.binding)?
        .context("fixture index unavailable")?
        .id;
    let clock = registry
        .catalog_state()?
        .context("fixture catalog unavailable")?;
    let project = QueryProjectId::from_identity(Incarnation::from_bytes([seed; 16]));
    let selection = json!({
        "namespace": clock.namespace, "expected_catalog_revision": clock.revision,
        "index_ids": [index], "project_ids": [project]
    });
    drop(registry);

    let saved =
        include_str!("../../airk-core/tests/fixtures/workbench_records/trail-event-v1.jsonl");
    let mut event = TrailEvent::decode(
        saved
            .lines()
            .next()
            .context("launch trail fixture")?
            .as_bytes(),
    )?
    .draft();
    event.index_id = index;
    let repo = airk_service::workbench_records::bind(&fixture.control)?;
    let scope = RecordScope::new(index, []);
    let first = event.session_id;
    assert!(matches!(
        repo.append(&scope, event.clone())?,
        WriteResult::Accepted(_)
    ));
    event.id = Incarnation::from_bytes([0x64; 16]).try_into()?;
    event.session_id = Incarnation::from_bytes([0x65; 16]).try_into()?;
    let second = event.session_id;
    assert!(matches!(
        repo.append(&scope, event)?,
        WriteResult::Accepted(_)
    ));
    Ok(ManagementTrail {
        selection,
        index,
        sessions: [first, second],
    })
}

#[cfg(all(windows, debug_assertions, feature = "test-i4-fixture"))]
fn compare_agent_management_transports(
    control: &Path,
    trail: &ManagementTrail,
    request: impl Fn(ControlMethod) -> Result<ControlResponse>,
) -> Result<()> {
    let (code, url, stderr) = admin_url(control);
    assert_eq!(code, 0, "{stderr}");
    let port = bookmark_port(&url);
    let host = format!("127.0.0.1:{port}");
    let origin = format!("http://{host}");
    let bearer = admin_bearer_from(control, request(ControlMethod::HttpEndpoint)?)?;
    let http_call = |path: &str, input: &Value| {
        exchange(
            port,
            http_request(
                "POST",
                path,
                &[
                    ("Host", &host),
                    ("Origin", &origin),
                    ("Authorization", &bearer),
                    ("Sec-Fetch-Site", "same-origin"),
                    ("X-AIRK-Request", "1"),
                    ("Content-Type", "application/json"),
                ],
                &input.to_string(),
            ),
        )
    };
    let http = |operation: &str, input: &Value| {
        http_call(&format!("/admin/api/v1/call/{operation}"), input)
    };
    let deadline = || -> Result<u64> {
        airk_process::monotonic::now_ns()?
            .checked_add(30_000_000_000)
            .context("Admin deadline")
    };
    let ControlResponse::AdminNativeOpened { session, .. } =
        request(ControlMethod::AdminNativeOpen {
            deadline_ns: deadline()?,
        })?
    else {
        anyhow::bail!("private editor Admin slot unavailable");
    };
    let cli = |args: &[&str], input: Vec<u8>| {
        common::ctl::Ctl::new()
            .without_installation()
            .args(["--output", "json", "--service-runtime-dir"])
            .arg(control)
            .args(args)
            .input(input)
            .output()
    };
    let cli_result = |args: &[&str], input: Vec<u8>| -> Result<Value> {
        let output = cli(args, input)?;
        ensure!(
            output.status.success(),
            "{args:?}: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        Ok(serde_json::from_slice(&output.stdout)?)
    };
    let compare_read = |call_id, section: &str| -> Result<Value> {
        let read = ControlMethod::AgentSettings {
            section: section.into(),
        };
        let read_body = json!({"agent_settings": {"section": section}});
        assert_eq!(serde_json::to_value(&read)?, read_body);
        let native = serde_json::to_value(request(read)?)?;
        let http = http("agents.settings", &read_body)?;
        assert_eq!(http.status, 200, "{}", http.json());
        let admin = http.json();
        assert_eq!(admin["result"], native);
        let editor = native_admin_call_with(
            &request,
            &session,
            call_id,
            "agents.settings",
            read_body.to_string(),
            deadline()?,
        )?;
        assert_eq!(editor, admin);
        if section.is_empty() {
            assert_eq!(
                cli_result(&["settings", "show"], Vec::new())?,
                native["document"]
            );
        }
        Ok(native["document"].clone())
    };
    let endpoint = ControlMethod::AgentEndpoint {};
    let endpoint_body = json!({"agent_endpoint": {}});
    assert_eq!(serde_json::to_value(&endpoint)?, endpoint_body);
    let native_endpoint = serde_json::to_value(request(endpoint)?)?;
    let browser_endpoint = http("agents.endpoint", &endpoint_body)?;
    assert_eq!(browser_endpoint.status, 200);
    let browser_endpoint = browser_endpoint.json();
    assert_eq!(browser_endpoint["result"], native_endpoint);
    assert_eq!(
        native_admin_call_with(
            &request,
            &session,
            0xe6,
            "agents.endpoint",
            endpoint_body.to_string(),
            deadline()?,
        )?,
        browser_endpoint
    );
    // The standalone CLI prints the descriptor itself, with the full manual
    // entries beside its fields rather than in the Admin envelope.
    let mut cli_endpoint = native_endpoint["endpoint"].clone();
    cli_endpoint["manual"] = native_endpoint["manual"].clone();
    assert_eq!(
        cli_result(&["agents", "endpoint"], Vec::new())?,
        cli_endpoint
    );

    let help_args = json!({"question": "How do I connect an agent and configure its hooks?",
        "max_bytes": 32768});
    let help_body = json!({"tools_call": {"tool":"help", "arguments":help_args,
        "selection":"unselected", "response_mode":"terse", "usage_client":"unknown"}});
    let compare_help = |call_id| -> Result<Value> {
        let native = serde_json::to_value(request(serde_json::from_value(help_body.clone())?)?)?;
        let response = http("search.call", &help_body)?;
        assert_eq!(response.status, 200, "{}", response.json());
        let admin = response.json();
        assert_eq!(admin["result"], native);
        assert_eq!(
            native_admin_call_with(
                &request,
                &session,
                call_id,
                "search.call",
                help_body.to_string(),
                deadline()?
            )?,
            admin
        );
        let output = common::ctl::Ctl::new()
            .without_installation()
            .args(["--output", "json", "--service-runtime-dir"])
            .arg(control)
            .args(["tools", "call", "help", "--args"])
            .arg(help_args.to_string())
            .output()?;
        ensure!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        assert_eq!(
            serde_json::from_slice::<Value>(&output.stdout)?,
            native["result"]
        );
        Ok(serde_json::from_str(
            native["result"]["content"][0]["text"]
                .as_str()
                .context("Help text result")?,
        )?)
    };
    let help_before = compare_help(0xe7)?;
    assert!(
        help_before["documents"]
            .as_array()
            .context("Help documents")?
            .len()
            > 1
    );
    let before = compare_read(0xe1, "")?;
    assert_eq!(
        compare_read(0xe5, "[profile:qa]")?["section"],
        "[profile:qa]"
    );
    let mutation = json!({"expected_revision": before["revision"], "section": "",
        "changes": [{"key": "hooks.timeoutSeconds.postToolUse", "value": 17},
            {"key": "help.documents", "value": 1}, {"key":"find.defaultLimit", "value": 5}]});
    let apply_body = json!({"agent_settings_apply": {"request": mutation}});
    let raw = http("agents.settings_apply", &apply_body)?;
    assert_eq!(raw.status, 409);
    let refused = raw.json();
    assert_eq!(refused["error"]["code"], "settings_owner_required");
    assert_eq!(
        refused["error"]["native"],
        json!({"status":"failure", "code":"settings_owner_required",
            "hint":"Use the AIRK CLI or VS Code to change these settings."})
    );
    assert_eq!(compare_read(0xe2, "")?, before);

    let bytes = serde_json::to_vec(&mutation)?;
    let applied = cli_result(&["settings", "apply"], bytes.clone())?;
    assert_ne!(applied["digest"], before["digest"]);
    assert_ne!(applied["revision"], before["revision"]);
    let entry = |document: &Value, key: &str| -> Result<Value> {
        document["entries"]
            .as_array()
            .context("settings entries")?
            .iter()
            .find(|entry| entry["key"] == key)
            .cloned()
            .context("requested setting is absent")
    };
    let mut expected = entry(&before, "hooks.timeoutSeconds.postToolUse")?;
    expected["value"] = json!(17);
    expected["stored"] = json!(true);
    assert_eq!(
        entry(&applied, "hooks.timeoutSeconds.postToolUse")?,
        expected
    );
    assert_eq!(compare_read(0xe3, "")?, applied);
    assert_eq!(entry(&applied, "find.defaultLimit")?["value"], 5);
    assert_eq!(entry(&applied, "help.documents")?["value"], 1);
    let help_after = compare_help(0xe8)?;
    assert_eq!(
        help_after["documents"],
        json!([help_before["documents"][0]])
    );

    let path = control.join(airk_core::agent_assist::settings::SETTINGS_FILE);
    let saved = std::fs::read(&path)?;
    let stale = cli(&["settings", "apply"], bytes)?;
    assert!(!stale.status.success());
    assert!(stale.stdout.is_empty());
    let line: airkctl::contract::ErrorLine = serde_json::from_slice(&stale.stderr)?;
    assert_eq!(line.code, "settings_revision_changed");
    assert_eq!(std::fs::read(&path)?, saved);
    assert_eq!(compare_read(0xe4, "")?, applied);

    let project = trail.selection["project_ids"][0]
        .as_str()
        .context("project fixture")?;
    let browser_list = |arguments: &Value| {
        http_call(
            &format!("/admin/api/v1/spaces/{project}/call/search.call"),
            &json!({
                "selection": trail.selection,
                "method": {"tools_call": {"tool":"workbench_trail_sessions", "arguments":arguments,
                    "selection":"admin","response_mode":"full","usage_client":"unknown"}}
            }),
        )
    };
    compare_activity_management_transports(trail, &request, &cli_result, &browser_list)
}

#[cfg(all(windows, debug_assertions, feature = "test-i4-fixture"))]
fn compare_activity_management_transports(
    trail: &ManagementTrail,
    request: &impl Fn(ControlMethod) -> Result<ControlResponse>,
    cli: &impl Fn(&[&str], Vec<u8>) -> Result<Value>,
    browser: &impl Fn(&Value) -> Result<Reply>,
) -> Result<()> {
    use airk_core::workbench_records::{
        trail_management::{TRAIL_SESSIONS_SCHEMA, TrailSessionsQuery},
        transfer::owner::{NativeScope, Request},
    };
    let index = trail.index.to_string();
    let work = |request| ControlMethod::WorkbenchRecordsOwner { request };
    let scope = NativeScope {
        index_id: trail.index,
        roots: Vec::new(),
    };
    let list = |sessions: &[airk_core::workbench_records::WorkbenchId]| -> Result<()> {
        let query = TrailSessionsQuery::default();
        let expected = json!({"schema":TRAIL_SESSIONS_SCHEMA,"index_id":trail.index,
            "sessions":sessions,"next_after":null,"scan_limited":false});
        let ControlResponse::WorkbenchRecords { result } = request(work(Request::TrailSessions {
            scope: scope.clone(),
            query,
        }))?
        else {
            anyhow::bail!("owner roster unavailable");
        };
        assert_eq!(result, expected);
        assert_eq!(
            cli(&["agents", "sessions", "--index", &index], Vec::new())?,
            expected
        );
        let response = browser(&serde_json::to_value(query)?)?;
        assert_eq!(response.status, 200, "{}", response.json());
        let body = response.json();
        let tool = body
            .pointer("/result/result")
            .context("browser roster result")?;
        let text = tool["content"][0]["text"].as_str().context("text mirror")?;
        assert_eq!(serde_json::from_str::<Value>(text)?, expected);
        assert_eq!(
            *tool,
            json!({"structuredContent": expected, "isError":false,
            "content":[{"type":"text","text":text}]})
        );
        Ok(())
    };
    list(&trail.sessions)?;
    let [session_id, other] = trail.sessions;
    let session_arg = session_id.to_string();
    let args = [
        "agents",
        "sessions",
        "--index",
        &index,
        "--clear",
        "--session",
        &session_arg,
    ];
    let preview = cli(&args, Vec::new())?;
    assert_eq!(preview["status"], "previewed");
    assert_eq!(preview["class"], "activity");
    assert_eq!(preview["index_id"], json!(trail.index));
    assert_eq!(preview["plan"]["session_id"], json!(session_id));
    assert_eq!(preview["plan"]["event_count"], 1);
    assert_eq!(preview["plan"]["last_sequence"], 1);
    let review = preview["review"].as_str().context("review identifier")?;
    assert!(matches!(
        request(work(Request::ApplyTrailRemoval { scope: scope.clone(), session_id: other, review: review.parse()? }))?,
        ControlResponse::Failure { code } if code == "workbench_trail_removal_preview_changed"
    ));
    list(&trail.sessions)?;
    let args: Vec<_> = args.into_iter().chain(["--review", review]).collect();
    assert_eq!(
        cli(&args, Vec::new())?,
        json!({"status":"applied","class":"activity",
        "index_id":trail.index,"review":review,"session_id":session_id,"removed":1})
    );
    list(&[other])
}

#[test]
fn authenticated_admin_reads_and_cross_plane_refusals() -> Result<()> {
    let source = tempfile::tempdir()?;
    let data = tempfile::tempdir()?;
    let service = common::Service::reviewed(source.path(), data.path(), "admin-plane");
    let control = service.control.clone();
    // Local trust plan C: no issuer is created; an HTTPS build's TLS files
    // never appear in a fresh installation.
    assert!(!control.join("http-1").join("ca.pem").exists());
    assert!(!control.join("http-1").join("tls-identity.json").exists());

    let (code, stdout, stderr) = admin_url(&control);
    assert_eq!(code, 0, "{stderr}");
    assert!(stderr.is_empty(), "{stderr}");
    let port = bookmark_port(&stdout);
    let host = format!("127.0.0.1:{port}");
    let origin = format!("http://{host}");
    let bearer = admin_bearer(&service)?;
    let authenticated = [("Authorization", bearer.as_str())];
    let api = |target: &str, extra: &[(&str, &str)], body: &str| -> Result<Reply> {
        let mut headers = vec![
            ("Host", host.as_str()),
            ("Origin", origin.as_str()),
            ("Sec-Fetch-Site", "same-origin"),
            ("X-AIRK-Request", "1"),
            ("Content-Type", "application/json"),
        ];
        headers.extend_from_slice(extra);
        exchange(port, http_request("POST", target, &headers, body))
    };

    // Unauthenticated navigation gets the static browser entry instructions.
    let shell = exchange(
        port,
        http_request("GET", "/admin/", &[("Host", host.as_str())], ""),
    )?;
    if !PEER_PROOF {
        assert_eq!(
            (shell.status, shell.code().as_str()),
            (403, "admin_peer_refused")
        );
        return service.shutdown_reviewed();
    }
    assert_eq!(shell.status, 401);
    assert!(String::from_utf8_lossy(&shell.body).contains("airk open"));
    let shell = exchange(
        port,
        http_request(
            "GET",
            "/admin/",
            &[("Host", host.as_str()), authenticated[0]],
            "",
        ),
    )?;
    assert_eq!(shell.status, 308);
    assert_eq!(
        shell.header("location"),
        Some("/admin/spaces/service/manage/index-library")
    );
    assert_eq!(shell.header("cache-control"), Some("no-store"));
    let bearer = exchange(
        port,
        http_request(
            "GET",
            "/admin/",
            &[("Host", host.as_str()), ("Authorization", "Bearer x")],
            "",
        ),
    )?;
    assert_eq!(
        (bearer.status, bearer.code().as_str()),
        (401, "admin_bearer_refused")
    );

    let shell = exchange(
        port,
        http_request(
            "GET",
            "/admin/spaces/service/manage/index-library",
            &[("Host", host.as_str()), authenticated[0]],
            "",
        ),
    )?;
    assert_eq!(shell.status, 200);
    assert!(shell.header("set-cookie").is_none());
    for target in [
        "/admin/api/v1/session",
        "/admin/api/v1/session/logout",
        "/admin/api/v1/workbench/bootstrap",
        "/admin/api/v1/workbench/renew",
    ] {
        let retired = api(target, &[], "{}")?;
        assert_eq!(
            (retired.status, retired.code().as_str()),
            (404, "admin_not_found")
        );
        assert!(retired.header("set-cookie").is_none());
    }
    let health = api(
        "/admin/api/v1/call/service.health",
        &authenticated,
        "\"health\"",
    )?;
    assert_eq!(
        health.status,
        200,
        "{}",
        String::from_utf8_lossy(&health.body)
    );
    let health = health.json();
    assert_eq!(
        (health["ok"].clone(), health["operation"].clone()),
        (json!(true), json!("service.health"))
    );
    assert_eq!(health["result"]["status"], "health");

    // indexes.list answers exactly what the pipe answers at the same registry
    // revision. The service's own registry writers (the source watcher's
    // roots and configuration observations, worker admission) may advance the
    // revision between the two reads (change-log entry 68 part 5), so the
    // pipe reads the page at the revision Admin answered; a moved revision
    // refuses that cursor and both are read again, under a deadline. The
    // pages are compared once, in full.
    let projects = json!({"projects": {"after": null, "revision": null, "limit": 32}}).to_string();
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(60);
    let (listed, pipe) = loop {
        let listed = api("/admin/api/v1/call/indexes.list", &authenticated, &projects)?;
        assert_eq!(
            listed.status,
            200,
            "{}",
            String::from_utf8_lossy(&listed.body)
        );
        let listed = listed.json();
        let revision = listed["result"]["page"]["revision"]
            .as_u64()
            .with_context(|| format!("Admin page revision: {listed}"))?;
        let pipe = service.request(ControlMethod::Projects {
            after: None,
            revision: Some(revision),
            limit: 32,
        });
        if matches!(pipe, airk_core::service::ControlResponse::Projects { .. }) {
            break (listed, pipe);
        }
        anyhow::ensure!(
            std::time::Instant::now() < deadline,
            "the registry revision never held still across two reads: {}",
            serde_json::to_string(&pipe)?
        );
        eprintln!(
            "registry revision {revision} moved before the pipe read: {}",
            serde_json::to_string(&pipe)?
        );
    };
    assert_eq!(listed["result"], serde_json::to_value(pipe)?);

    let with_old_headers = api(
        "/admin/api/v1/call/service.health",
        &[("Cookie", "airk_admin=retired"), ("X-AIRK-CSRF", "retired")],
        "\"health\"",
    )?;
    assert_eq!(
        (with_old_headers.status, with_old_headers.code().as_str()),
        (401, "admin_session_invalid")
    );
    assert!(with_old_headers.header("set-cookie").is_none());
    let unknown = api(
        "/admin/api/v1/call/no.such_operation",
        &authenticated,
        "\"health\"",
    )?;
    assert_eq!(
        (unknown.status, unknown.code().as_str()),
        (404, "admin_operation_unknown")
    );

    // The admin cookie is refused on the bearer plane.
    let mcp = exchange(
        port,
        http_request(
            "POST",
            "/mcp",
            &[
                ("Host", host.as_str()),
                ("Cookie", "airk_admin=retired"),
                ("Content-Type", "application/json"),
            ],
            "{}",
        ),
    )?;
    assert_eq!(mcp.status, 403);
    assert_eq!(mcp.json()["error"]["code"], "cookie_on_bearer_plane");

    // Phase 5b: pause and resume through the canonical handler. The
    // service generates the request nonce; the browser never sends one.
    let binding = service.project.binding.to_string();
    for paused in [true, false] {
        let body = json!({"pause": {"project": binding, "paused": paused}}).to_string();
        let reply = api("/admin/api/v1/call/indexes.pause", &authenticated, &body)?;
        assert_eq!(
            reply.status,
            200,
            "{}",
            String::from_utf8_lossy(&reply.body)
        );
        let envelope = reply.json();
        assert_eq!(envelope["operation"], "indexes.pause");
        assert_eq!(envelope["result"]["status"], "registered");
        assert_eq!(envelope["result"]["project"]["paused"], json!(paused));
        assert_eq!(envelope["request"]["state"], "completed");
        let nonce = envelope["request"]["nonce"]
            .as_str()
            .context("request nonce")?;
        assert!(
            nonce.len() == 32
                && nonce
                    .bytes()
                    .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte)),
            "{nonce}"
        );
    }

    let selection = service.reviewed_scope();
    let ControlResponse::Health { observation } = service.request(ControlMethod::Health) else {
        anyhow::bail!("health unavailable");
    };
    let clock = observation.catalog_clock.context("catalog clock")?;
    let scope = json!({
        "namespace": clock.namespace,
        "expected_catalog_revision": clock.revision,
        "index_ids": [selection.index_id],
        "project_ids": [selection.project_id]
    });
    let grant = json!({"admin_scope_grant": {"selection": scope}}).to_string();
    assert_eq!(
        api(
            "/admin/api/v1/call/search.select_scope",
            &authenticated,
            &grant
        )?
        .status,
        404
    );

    let native_deadline = || -> Result<u64> {
        airk_process::monotonic::now_ns()?
            .checked_add(30_000_000_000)
            .context("Admin original deadline")
    };
    let ControlResponse::AdminNativeOpened {
        session: native_session,
        ..
    } = service.request(ControlMethod::AdminNativeOpen {
        deadline_ns: native_deadline()?,
    })
    else {
        anyhow::bail!("private native Admin slot unavailable")
    };
    let response = native_admin_call(
        &service,
        &native_session,
        0x54,
        "search.select_scope",
        grant,
        native_deadline()?,
    )?;
    assert_eq!(response["result"]["status"], "admin_scope_granted");

    let project_api = |screen: &str| {
        format!(
            "/admin/api/v1/spaces/{}/call/{screen}",
            selection.project_id
        )
    };
    let project_search = project_api("search.call");
    assert_eq!(
        api(&project_api("project.describe"), &authenticated, "{}")?.status,
        200
    );
    let owner_policy = api(&project_api("agents.settings_apply"), &authenticated, "{}")?;
    assert_eq!(
        (owner_policy.status, owner_policy.code().as_str()),
        (409, "settings_owner_required")
    );

    let fixture_text = "# Owned Admin fixture evidence\nThis indexed source retains the original publication and source locations.\n";
    for (indexed, call_identity) in [(false, 0x55u8), (true, 0x56u8)] {
        if indexed {
            // One real I3 mutation creates the prerequisite publication. The
            // previous unindexed refusal is not retried or treated as ready.
            std::fs::write(source.path().join("fixture.md"), fixture_text)?;
            let deadline = std::time::Instant::now() + Duration::from_secs(30);
            let index_api = |target: &str, body: &str| -> Result<Reply> {
                let mut headers = vec![
                    ("Host", host.as_str()),
                    ("Origin", origin.as_str()),
                    ("Sec-Fetch-Site", "same-origin"),
                    ("X-AIRK-Request", "1"),
                    ("Content-Type", "application/json"),
                ];
                headers.extend_from_slice(&authenticated);
                exchange_before(port, http_request("POST", target, &headers, body), deadline)
            };
            let enqueue =
                json!({"enqueue":{"project":service.project.binding,"kind":"index"}}).to_string();
            let accepted = index_api("/admin/api/v1/call/jobs.enqueue", &enqueue)?;
            ensure!(
                accepted.status == 200,
                "I3 Index request refused without replay: {}",
                String::from_utf8_lossy(&accepted.body)
            );
            let accepted = accepted.json();
            ensure!(
                accepted["result"]["status"] == "job",
                "I3 Index was not accepted: {accepted}"
            );
            let id: airk_core::identity::Sha256Digest =
                serde_json::from_value(accepted["result"]["job"]["id"].clone())?;
            let observe = json!({"job":{"id":id}}).to_string();
            loop {
                ensure!(
                    std::time::Instant::now() < deadline,
                    "I3 original Index observation deadline expired; accepted job {id}"
                );
                let observed = index_api("/admin/api/v1/call/jobs.get", &observe)?;
                ensure!(
                    observed.status == 200,
                    "I3 Index observation refused: {}",
                    String::from_utf8_lossy(&observed.body)
                );
                let observed = observed.json();
                let job: airk_core::service::JobRecord =
                    serde_json::from_value(observed["result"]["job"].clone())?;
                ensure!(
                    job.id == id
                        && job.project == service.project.binding
                        && job.kind == airk_core::service::JobKind::Index,
                    "I3 observation changed accepted Index identity: {observed}"
                );
                if job.state == airk_core::service::JobState::Succeeded {
                    ensure!(
                        matches!(
                            job.outcome,
                            Some(airk_core::service::JobOutcome::Succeeded { revision: Some(_) })
                        ),
                        "I3 successful Index lost actual publication: {observed}"
                    );
                    break;
                }
                ensure!(
                    !matches!(
                        job.state,
                        airk_core::service::JobState::Failed
                            | airk_core::service::JobState::Canceled
                    ),
                    "I3 Index failed: {observed}"
                );
                // Each iteration observes the same accepted job through real
                // I3 I/O under the original deadline; no fixed sleep or replay.
            }
            // Text Index success can precede its scheduled semantic publication.
            // Observe the native policy/readiness epoch before either positive
            // Answer; do not normalize away a real generation transition.
            let status_request = serde_json::to_string(&ControlMethod::ToolsCall {
                tool: "airk_diagnostics".into(),
                arguments: Default::default(),
                selection: ToolSelection::Admin,
                response_mode: ToolResponseMode::Full,
                usage_client: ClientFamily::Unknown,
                read_attempt: None,
            })?;
            let mut busy_repeats = 0usize;
            loop {
                ensure!(
                    std::time::Instant::now() < deadline,
                    "original I3 Index/readiness observation deadline expired"
                );
                let scoped = json!({"selection":scope,"method":serde_json::from_str::<Value>(&status_request)?}).to_string();
                let wire_response = index_api(&project_search, &scoped)?;
                let response = wire_response.json();
                let parsed = (|| -> Result<bool> {
                    ensure!(
                        wire_response.status == 200,
                        "I3 readiness observation refused: {}",
                        String::from_utf8_lossy(&wire_response.body)
                    );
                    let returned = &response["result"]["result"];
                    // The typed `publication_busy` / `repeat_same_request`
                    // tells a client to send the same read again; a
                    // publication settling after Index is exactly that, so
                    // it counts as not yet settled, within the original
                    // deadline and a bounded number of repeats. Every other
                    // failed read still fails here.
                    let retry: Option<Value> = returned
                        .pointer("/content/0/text")
                        .and_then(Value::as_str)
                        .and_then(|text| serde_json::from_str(text).ok());
                    if returned["isError"] == true
                        && retry.as_ref().is_some_and(|retry| {
                            retry["code"] == "publication_busy"
                                && retry["retryable"] == true
                                && retry["action"] == "repeat_same_request"
                        })
                    {
                        busy_repeats += 1;
                        ensure!(
                            busy_repeats <= 50,
                            "readiness stayed publication_busy for 50 repeats: {response}"
                        );
                        return Ok(false);
                    }
                    ensure!(
                        returned["isError"] != true,
                        "native readiness read failed: {response}"
                    );
                    let status = match returned.get("structuredContent") {
                        Some(value) => value.clone(),
                        None => serde_json::from_str(
                            returned
                                .pointer("/content/0/text")
                                .and_then(Value::as_str)
                                .context("native readiness JSON missing")?,
                        )?,
                    };
                    settled_answer_publication(&status)
                })();
                let settled = match parsed {
                    Ok(settled) => settled,
                    Err(error) => {
                        let raw = match airk_host::service_logs::export_raw(&service.control) {
                            Ok(bytes) => json!({"bytes":bytes}),
                            Err(error) => json!({"export_error":format!("{error:#}")}),
                        };
                        let directory = Path::new(env!("CARGO_MANIFEST_DIR"))
                            .parent()
                            .and_then(Path::parent)
                            .context("workspace root missing")?
                            .join("artifacts/testing/admin-plane");
                        std::fs::create_dir_all(&directory)?;
                        let path = directory.join(format!(
                            "{}.json",
                            airk_kernel::service_broker::new_instance_id()?
                        ));
                        use std::io::Write;
                        let mut file = std::fs::OpenOptions::new()
                            .write(true)
                            .create_new(true)
                            .open(&path)?;
                        file.write_all(&serde_json::to_vec_pretty(&json!({"label":"original I3 readiness observation failure",
                            "request":serde_json::from_str::<Value>(&status_request)?,"reply":response,
                            "http_status":wire_response.status,"raw_body_bytes":wire_response.body,"raw_service_logs":raw,
                            "error":format!("{error:#}"),"original_index_observation_deadline_ms":30_000,"request_replayed":false}))?)?;
                        return Err(error.context(format!(
                            "original readiness response retained at {}",
                            path.display()
                        )));
                    }
                };
                if settled {
                    ensure!(
                        std::time::Instant::now() < deadline,
                        "semantic readiness was observed after original I3 Index deadline"
                    );
                    break;
                }
            }
        }
        // The same A2 session and grant traverse real TLS and native I1 chunks.
        // Neither finite Answer is retried, including after an unknown outcome.
        let answer = airk_core::arbiter::answer_loop::ContextRequestV3 {
            needs: Vec::new(),
            anchors: Vec::new(),
            deliverable: None,
            known: Vec::new(),
            schema: airk_core::arbiter::answer_loop::REQUEST_SCHEMA_V3.into(),
            question: "owned Admin fixture evidence".into(),
            budget: Default::default(),
            continuation: None,
        };
        answer.validate()?;
        let budget = answer.budget.clone();
        let request = ControlMethod::ToolsCall {
            tool: "airk_answer".into(),
            arguments: serde_json::to_value(answer)?
                .as_object()
                .context("Answer arguments")?
                .clone(),
            selection: ToolSelection::Admin,
            response_mode: ToolResponseMode::Full,
            usage_client: ClientFamily::Unknown,
            read_attempt: None,
        };
        let request = serde_json::to_string(&request)?;
        let original_answer_request: Value = serde_json::from_str(&request)?;
        let browser_input = json!({"selection":scope,"method":original_answer_request}).to_string();
        let browser = api(&project_search, &authenticated, &browser_input)?;
        ensure!(
            browser.status == 200,
            "finite browser Answer refused without replay: {}",
            String::from_utf8_lossy(&browser.body)
        );
        let mut native = native_admin_call(
            &service,
            &native_session,
            call_identity,
            "search.call",
            request,
            native_deadline()?,
        )?;
        let mut browser = browser.json();
        let browser_result = browser
            .pointer("/result/result")
            .context("browser canonical ToolResult")?;
        let native_result = native
            .pointer("/result/result")
            .context("native canonical ToolResult")?;
        if !indexed {
            assert_eq!(
                normalize_unindexed_grant_fingerprint(browser.clone())?,
                normalize_unindexed_grant_fingerprint(native.clone())?,
                "unindexed I3 refusals must match apart from their installed grant fingerprints"
            );
            assert_eq!(browser_result["isError"], true);
            let refused = &browser_result["structuredContent"];
            assert_eq!(refused["error"]["code"], "read_failed");
            assert_eq!(refused["error"]["retryable"], false);
            assert!(
                refused["error"]["message"]
                    .as_str()
                    .is_some_and(|s| s.contains("workspace is not indexed"))
            );
            assert!(
                refused.get("assessment_history").is_none() && refused.get("work").is_none(),
                "unindexed refusal must not fabricate NN/work receipts"
            );
            assert!(
                std::fs::read_dir(source.path())?.next().is_none(),
                "unindexed read mutated the original source"
            );
            continue;
        }
        let original_browser_i3 = browser.clone();
        let original_native_i3 = native.clone();
        let (browser_result, native_result) =
            match common::parity::context::envelopes(browser_result, native_result, &budget) {
                Ok(pair) => pair,
                Err(error) => {
                    let path = retain_answer_comparison(
                        &service.control,
                        &original_answer_request,
                        &budget,
                        &original_browser_i3,
                        &original_native_i3,
                        None,
                        &format!("{error:#}"),
                    )?;
                    return Err(error.context(format!(
                        "original Admin responses and private ring retained at {}",
                        path.display()
                    )));
                }
            };
        browser["result"]["result"] = browser_result;
        native["result"]["result"] = native_result;
        if browser != native {
            let path = retain_answer_comparison(
                &service.control,
                &original_answer_request,
                &budget,
                &original_browser_i3,
                &original_native_i3,
                Some((&browser, &native)),
                "complete I3 envelope/authority/canonical Answer result differs",
            )?;
            anyhow::bail!(
                "complete I3 envelope/authority/canonical Answer result differs; raw and normalized responses retained at {}",
                path.display()
            );
        }
        assert_eq!(
            std::fs::read_to_string(source.path().join("fixture.md"))?,
            fixture_text,
            "canonical reads changed indexed fixture source"
        );
    }

    service.shutdown_reviewed()
}

fn normalize_unindexed_grant_fingerprint(mut envelope: Value) -> Result<Value> {
    // docs/split/selection-authority-spec.md §2.1–2.2. The installed
    // selection authority fingerprint hashes the private grant nonce, so
    // a browser request and a native Admin slot have distinct identities.
    // Preserve every other field and the original formatting of the text mirror.
    let tool = envelope
        .pointer_mut("/result/result")
        .context("canonical ToolResult")?;
    let field = "/scope_observation/fingerprint";
    let fingerprint = tool["structuredContent"]
        .pointer(field)
        .context("scope fingerprint")?;
    let digest: airk_core::identity::Sha256Digest = serde_json::from_value(fingerprint.clone())?;
    let text = tool
        .pointer("/content/0/text")
        .and_then(Value::as_str)
        .context("scope text mirror")?;
    let mirror: Value = serde_json::from_str(text)?;
    ensure!(
        mirror.pointer(field) == Some(fingerprint),
        "scope fingerprint mirror differs"
    );
    let original = format!("\"{digest}\"");
    ensure!(
        text.matches(&original).count() == 1,
        "scope fingerprint is ambiguous in text mirror"
    );
    let normalized = "<installed-grant-fingerprint>";
    let text = text.replacen(&original, &format!("\"{normalized}\""), 1);
    *tool["structuredContent"]
        .pointer_mut(field)
        .context("scope fingerprint")? = json!(normalized);
    *tool
        .pointer_mut("/content/0/text")
        .context("scope text mirror")? = json!(text);
    Ok(envelope)
}
fn native_admin_call(
    service: &common::Service,
    session: &airk_core::native_admin::NativeAdminSessionSecret,
    identity: u8,
    operation: &str,
    body: String,
    deadline_ns: u64,
) -> Result<Value> {
    native_admin_call_with(
        &|method| Ok(service.request(method)),
        session,
        identity,
        operation,
        body,
        deadline_ns,
    )
}

fn native_admin_call_with(
    request: &impl Fn(ControlMethod) -> Result<ControlResponse>,
    session: &airk_core::native_admin::NativeAdminSessionSecret,
    identity: u8,
    operation: &str,
    body: String,
    deadline_ns: u64,
) -> Result<Value> {
    let request_id = airk_core::identity::Incarnation::from_bytes([identity; 16]);
    let mut response = request(ControlMethod::AdminNativeCall {
        session: session.clone(),
        request_id,
        operation: operation.into(),
        body: serde_json::value::RawValue::from_string(body)?,
        deadline_ns,
    })?;
    let mut assembly = airk_core::native_admin::NativeAdminAssembly::default();
    loop {
        let ControlResponse::AdminNativeChunk { chunk } = response else {
            anyhow::bail!(
                "private native Admin call refused: {}",
                serde_json::to_string(&response)?
            );
        };
        let next = chunk.validate()?;
        if let Some(result) = assembly.push(&chunk)? {
            ensure!(assembly.complete(), "private Admin response incomplete");
            return Ok(result);
        }
        response = request(ControlMethod::AdminNativeRead {
            session: session.clone(),
            request_id,
            offset: next,
        })?;
    }
}

#[cfg(windows)]
fn compare_chromium_bookmark(input: Value) -> Result<()> {
    use std::os::windows::process::CommandExt;
    use std::process::{Command, Stdio};

    let script =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../packages/admin/test/nativeBookmark.mjs");
    let mut browser = Command::new("node")
        .creation_flags(0x0800_0000) // CREATE_NO_WINDOW
        .arg(script)
        .stdin(Stdio::piped())
        .spawn()
        .context("start the isolated Chromium bookmark check")?;
    let stdin = browser.stdin.take().context("browser fixture stdin")?;
    let sent = serde_json::to_writer(stdin, &input);
    let status = browser.wait()?;
    sent?;
    ensure!(status.success(), "Chromium bookmark comparison failed");
    Ok(())
}

#[cfg(windows)]
#[test]
fn paired_browser_bookmark_reads_record_and_reaches_registered_helper() -> Result<()> {
    use airk_core::{
        identity::Incarnation,
        index_catalog::QueryProjectId,
        workbench_records::{Authority, RecordBody, RecordDraft, WorkbenchId},
    };
    use airk_service::workbench_records::{RecordScope, WriteResult};

    let source = tempfile::tempdir()?;
    let data = tempfile::tempdir()?;
    let service = common::Service::reviewed(source.path(), data.path(), "wb-browser-pair");
    let scope = service.reviewed_scope();
    let ControlResponse::Health { observation } = service.request(ControlMethod::Health) else {
        anyhow::bail!("health unavailable");
    };
    let clock = observation.catalog_clock.context("catalog clock")?;
    let record: WorkbenchId = "50505050505050505050505050505050".parse()?;
    let private_text = "Decision text retained for the explicit record expansion";
    let store = airk_service::workbench_records::bind(&service.control)?;
    assert!(matches!(
        store.save_record(
            &RecordScope::new(scope.index_id, []),
            RecordDraft {
                id: record,
                index_id: scope.index_id,
                body: RecordBody::Decision {
                    text: private_text.into(),
                    decided_by: "Fixture owner".into(),
                    authority: Authority::Unverified,
                    scope: "Isolated project".into(),
                    corrects: None,
                    references: vec![],
                },
            }
        )?,
        WriteResult::Accepted(_)
    ));
    let (status, url, stderr) = admin_url(&service.control);
    assert_eq!(status, 0, "{stderr}");
    let port = bookmark_port(&url);
    let host = format!("127.0.0.1:{port}");
    let origin = format!("http://{host}");
    let project = scope.project_id;
    let shell = format!("/admin/spaces/{project}/workbench/records");
    let locked = exchange(port, http_request("GET", &shell, &[("Host", &host)], ""))?;
    assert_eq!(locked.status, 401);
    assert!(locked.header("set-cookie").is_none());
    assert!(String::from_utf8_lossy(&locked.body).contains("airk open --path"));

    let entry = airkctl::admin::browser_entry_for_fixture(
        &service.control,
        env!("CARGO_PKG_VERSION"),
        &shell,
    )
    .map_err(|error| anyhow::anyhow!("CLI browser entry refused: {}", error.code))?;
    let entry = entry
        .strip_prefix(&origin)
        .context("CLI launch changed the listener")?;
    let get_entry = || {
        http_request(
            "GET",
            entry,
            &[("Host", &host), ("Sec-Fetch-Site", "none")],
            "",
        )
    };
    let admitted = exchange(port, get_entry())?;
    assert_eq!(admitted.status, 303);
    assert_eq!(admitted.header("location"), Some(shell.as_str()));
    let cookie_value = admitted
        .header("set-cookie")
        .context("CLI launch returned no browser cookie")?;
    for attribute in ["HttpOnly", "SameSite=Strict", "Path=/admin"] {
        assert!(cookie_value.split(';').any(|item| item.trim() == attribute));
    }
    let (cookie, _) = cookie_value
        .split_once(';')
        .context("cookie attributes missing")?;
    let repeated = exchange(port, get_entry())?;
    assert_eq!(repeated.status, 401);
    assert!(repeated.header("set-cookie").is_none());
    for _ in 0..2 {
        let response = exchange(
            port,
            http_request(
                "GET",
                &shell,
                &[
                    ("Host", &host),
                    ("Cookie", cookie),
                    ("Sec-Fetch-Site", "none"),
                ],
                "",
            ),
        )?;
        assert_eq!(response.status, 200);
        assert!(response.header("set-cookie").is_none());
        assert!(String::from_utf8_lossy(&response.body).contains("/admin/assets/app."));
    }

    let call_at = |space: QueryProjectId,
                   operation: &str,
                   body: Value,
                   host: &str,
                   origin: &str,
                   site: &str,
                   marker: &str| {
        let target = format!("/admin/api/v1/spaces/{space}/call/{operation}");
        exchange(
            port,
            http_request(
                "POST",
                &target,
                &[
                    ("Host", host),
                    ("Origin", origin),
                    ("Cookie", cookie),
                    ("Sec-Fetch-Site", site),
                    ("X-AIRK-Request", marker),
                    ("Content-Type", "application/json"),
                ],
                &body.to_string(),
            ),
        )
    };
    let call = |operation: &str, body: Value| {
        call_at(project, operation, body, &host, &origin, "same-origin", "1")
    };
    for (authority, from, site, marker, expected) in [
        (
            "other.invalid",
            origin.as_str(),
            "same-origin",
            "1",
            "admin_host_refused",
        ),
        (
            host.as_str(),
            "http://localhost:1",
            "same-origin",
            "1",
            "admin_origin_refused",
        ),
        (
            host.as_str(),
            origin.as_str(),
            "cross-site",
            "1",
            "admin_origin_refused",
        ),
        (
            host.as_str(),
            origin.as_str(),
            "same-origin",
            "0",
            "admin_malformed_request",
        ),
    ] {
        let refused = call_at(
            project,
            "project.describe",
            json!({}),
            authority,
            from,
            site,
            marker,
        )?;
        assert_eq!(refused.code(), expected);
    }
    let reference = json!({"class":"decision","id":record});
    let summary_request = json!({
        "selection":{"namespace":clock.namespace,"expected_catalog_revision":clock.revision,
                     "index_ids":[scope.index_id],"project_ids":[project]},
        "method":{"tools_call":{"tool":"read_work","arguments":{"ref":reference,"view":"detail"},
                  "selection":"admin","response_mode":"full","usage_client":"unknown"}}
    });
    let summary = call("search.call", summary_request.clone())?;
    assert_eq!(summary.status, 200, "{}", summary.json());
    let value = summary.json();
    let work = value
        .pointer("/result/result/structuredContent/result")
        .context("saved work summary")?;
    assert_eq!(work["status"], "found");
    assert_eq!(work["record"]["title"], "Decision");
    assert!(work["record"]["full_text"].is_null());
    assert!(!String::from_utf8_lossy(&summary.body).contains(private_text));
    let expand_request = json!({"index_id":scope.index_id,"ref":reference});
    let expanded = call("workbench.record.details", expand_request.clone())?;
    assert_eq!(expanded.status, 200, "{}", expanded.json());
    assert_eq!(
        expanded
            .json()
            .pointer("/result/result/record/full_text/body/text"),
        Some(&json!(private_text))
    );

    if std::env::var_os("AIRK_TEST_NATIVE_BOOKMARK_BROWSER").as_deref() == Some("1".as_ref()) {
        let browser_entry = airkctl::admin::browser_entry_for_fixture(
            &service.control,
            env!("CARGO_PKG_VERSION"),
            &shell,
        )
        .map_err(|error| anyhow::anyhow!("Browser launch refused: {}", error.code))?;
        compare_chromium_bookmark(json!({
            "entry": browser_entry,
            "bookmark": format!("{origin}{shell}"),
            "calls": [
                {"operation": "search.call", "request": summary_request, "expected": value},
                {"operation": "workbench.record.details", "request": expand_request, "expected": expanded.json()}
            ],
        }))?;
    }

    let generation = Incarnation::from_bytes([0x71; 16]);
    let control = service.control.clone();
    let folder = source.path().canonicalize()?;
    let (closed, stop_helper) = tokio::sync::oneshot::channel();
    let helper = std::thread::spawn(move || -> Result<()> {
        use airk_core::{
            service::{ControlRequest, PROTOCOL_VERSION},
            workbench_owner::{WorkbenchOwnerRequest, WorkbenchOwnerRequestFrame},
        };
        use airk_ipc::{
            endpoint,
            workbench::{HELPER_FRAME_DEADLINE, HELPER_REQUEST_BYTES, read_helper_frame},
        };
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()?;
        runtime.block_on(async {
            let mut stream = endpoint::connect(&endpoint::endpoint(&control, "control")?).await?;
            endpoint::write_message(&mut stream, &ControlRequest {
                protocol: PROTOCOL_VERSION,
                expected_instance: Some(observation.instance),
                method: ControlMethod::WorkbenchRegisterHelper {
                    project: Some(project), working_directory: folder.to_string_lossy().into_owned(),
                    owner_id: generation,
                },
            }, HELPER_FRAME_DEADLINE).await?;
            let response: ControlResponse = endpoint::read_message(&mut stream, HELPER_FRAME_DEADLINE)
                .await?.context("helper registration response")?;
            ensure!(matches!(response, ControlResponse::WorkbenchHelperRegistered {project: received, port: active }
                if received == project && active == port), "helper registration refused");
            let mut stop_helper = stop_helper;
            loop {
                let frame: WorkbenchOwnerRequestFrame = tokio::select! {
                    _ = &mut stop_helper => break,
                    frame = read_helper_frame(&mut stream, HELPER_REQUEST_BYTES) => frame?.context("helper proof connection closed")?,
                };
                let result = match serde_json::from_str::<WorkbenchOwnerRequest>(frame.request.get())? {
                    WorkbenchOwnerRequest::Hello { .. } => json!({"status":"hello","protocol":1,"owner_id":generation,"lease_ms":0}),
                    WorkbenchOwnerRequest::Capabilities {} => json!({"status":"capabilities","clients":[]}),
                    _ => anyhow::bail!("browser observation tried to start work"),
                };
                endpoint::write_message(&mut stream, &json!({"id":frame.id,"outcome":result}), HELPER_FRAME_DEADLINE).await?;
            }
            Ok(())
        })
    });
    let connected = (|| -> Result<()> {
        let deadline = std::time::Instant::now() + Duration::from_secs(15);
        loop {
            let response = call("workbench.capabilities", json!({}))?;
            if response.status == 200 {
                assert_eq!(
                    response.json()["result"]["owner_generation"],
                    json!(generation)
                );
                break;
            }
            ensure!(
                response.code() == "workbench_helper_unavailable"
                    && std::time::Instant::now() < deadline,
                "helper capability observation failed: {}",
                response.json()
            );
            std::thread::yield_now();
        }
        let foreign = QueryProjectId::from_identity(Incarnation::from_bytes([0x72; 16]));
        let refused = call_at(
            foreign,
            "workbench.capabilities",
            json!({}),
            &host,
            &origin,
            "same-origin",
            "1",
        )?;
        assert_eq!(refused.code(), "workbench_helper_unavailable");
        let crossed_permission = call(
            "workbench.permission.decide",
            json!({
                "owner_generation":Incarnation::from_bytes([0x73; 16]),
                "conversation_id":Incarnation::from_bytes([0x74; 16]),
                "click_id":Incarnation::from_bytes([0x75; 16]),
                "permission_id":Incarnation::from_bytes([0x76; 16]),
                "choice_id":"allow"
            }),
        )?;
        assert_eq!(crossed_permission.code(), "workbench_permission_stale");
        if std::env::var_os("AIRK_TEST_BROWSER_INSPECT").is_some() {
            eprintln!(
                "Browser fixture {origin}{shell} index={} record={record}",
                scope.index_id
            );
            let _ = std::io::stdin().read_line(&mut String::new())?;
        }
        Ok(())
    })();
    let _ = closed.send(());
    let helper_result = helper.join().expect("registered helper fixture panicked");
    let shutdown = service.shutdown_reviewed();
    connected?;
    helper_result?;
    shutdown
}
