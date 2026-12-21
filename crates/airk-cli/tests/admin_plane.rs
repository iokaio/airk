// SPDX-License-Identifier: Apache-2.0
//! Real loopback Admin admission and native owner parity on an isolated service.
mod catalog_management;
mod common;
use airk_core::service::{ControlMethod, ControlResponse};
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

#[test]
fn native_full_and_summary_status_have_lexical_shape() -> Result<()> {
    let source = tempfile::tempdir()?;
    let data = tempfile::tempdir()?;
    std::fs::write(
        source.path().join("fixture.md"),
        "# Native status fixture\nOriginal indexed text.\n",
    )?;
    let kernel = airk_kernel::Kernel::open(source.path(), Some(data.path().into()))?;
    kernel.index()?;
    let summary = kernel.status_summary()?;
    let complete = serde_json::to_value(kernel.status()?)?;
    for status in [summary, complete] {
        assert_eq!(status["schema"], "airk.index.status/3");
        assert_eq!(status["freshness"]["state"], "unknown");
        assert_eq!(status["freshness"]["reason"], "unwatched");
        assert_eq!(status["files"], 1);
        assert_eq!(status["discovery_readiness"]["state"], "ready");
        assert!(status.get("semantic_readiness").is_none());
        assert!(status.get("vectors_enabled").is_none());
    }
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

/// The clean address that `airk open --url` prints, without a sign-in proof.
fn admin_url(control: &Path) -> Result<String> {
    open_address(control, &[])
}

fn open_address(control: &Path, page: &[&str]) -> Result<String> {
    let output = common::ctl::Ctl::new()
        .arg("--service-runtime-dir")
        .arg(control)
        .arg("open")
        .args(page)
        .args(["--url", "--json"])
        .output()?;
    let data = common::ctl::data(&output)?;
    let url = data["url"].as_str().context("open printed no address")?;
    ensure!(
        data["target"]
            .as_str()
            .is_some_and(|target| url.ends_with(target)),
        "the address and its target differ: {data}"
    );
    Ok(url.to_owned())
}

#[cfg(all(windows, debug_assertions, feature = "test-i4-fixture"))]
#[test]
fn open_prints_a_clean_bookmark_when_the_desktop_is_unavailable() -> Result<()> {
    use std::os::windows::process::CommandExt;
    let source = tempfile::tempdir()?;
    let data = tempfile::tempdir()?;
    let service = common::Service::reviewed(source.path(), data.path(), "open-feedback");
    let ControlResponse::HttpEndpoint {
        endpoint: Some(endpoint),
    } = service.request(ControlMethod::HttpEndpoint)
    else {
        anyhow::bail!("fixture has no local HTTP endpoint");
    };
    let origin = format!("http://127.0.0.1:{}", endpoint.url.port());
    for (page, target) in [
        (&[][..], "/admin"),
        (&["diagnostics"][..], "/admin/manage/diagnostics"),
    ] {
        let mut client = std::process::Command::new(service.install_dir().join("airk.exe"));
        let output = client
            .creation_flags(0x08000000)
            .arg("--service-runtime-dir")
            .arg(&service.control)
            .arg("open")
            .args(page)
            .env("SSH_CONNECTION", "127.0.0.1 0 127.0.0.1 0")
            .output()?;
        assert_eq!(output.status.code(), Some(1));
        assert!(output.stdout.is_empty());
        let stderr = String::from_utf8(output.stderr)?;
        assert!(stderr.starts_with("airk: "), "{stderr}");
        let bookmark = open_address(&service.control, page)?;
        assert_eq!(bookmark, format!("{origin}{target}"));
        // The refusal gives the same copyable address, whole and once.
        let printed: Vec<_> = stderr
            .split_whitespace()
            .filter(|word| word.starts_with("http"))
            .collect();
        assert_eq!(printed, [bookmark.as_str()], "{stderr}");
    }
    service.shutdown_reviewed()
}

#[test]
fn management_usage_keeps_reports_and_refusals_in_the_editor_and_out_of_the_browser() -> Result<()>
{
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
    // The first Index job writes the recording database after it has finished.
    // At rest the report no longer changes, and a report must not change it.
    service.settle_reviewed_index(std::time::Instant::now() + Duration::from_secs(90))?;
    let recorded = || -> Result<Value> {
        let report = service.usage_document(airk_core::service::UsageDocumentRead::Report {
            days: 30,
            format: serde_json::from_value(json!("json"))?,
        })?;
        let health = &report["health"];
        ensure!(health["database_bytes"].is_u64(), "{report}");
        Ok(health.clone())
    };
    let at_rest = recorded()?;
    assert_eq!(recorded()?, at_rest, "a usage report changed the recording");
    let url = admin_url(&service.control)?;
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
    let discovery = service.fixture_discovery();
    let command_discovery = discovery.clone();
    let options = options.with_fixture_discovery(move || command_discovery());
    let session = std::thread::spawn(move || {
        airkctl::install::with_fixture_discovery(
            move || discovery(),
            || airkctl::cli::session::serve_streams(reader, writer, options),
        )
    });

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
            assert_eq!(recorded()?, at_rest, "before {operation} for {body}");
            let browser = http(operation, &body)?;
            assert_eq!(browser.status, 404, "{}", browser.json());
            assert_eq!(browser.code(), "admin_operation_unknown");
            let (target, mut outcome) = request(json!({"admin_call":{
                "operation":operation,"body":body,"deadline_ms":15000
            }}))?;
            let mut assembly = NativeAdminAssembly::default();
            let mut status = None;
            let result = loop {
                assert_eq!(outcome["status"], "admin_chunk", "{outcome}");
                let chunk: NativeAdminChunk = serde_json::from_value(outcome["chunk"].clone())?;
                assert_eq!(*status.get_or_insert(chunk.http_status), chunk.http_status);
                if let Some(result) = assembly.push(&chunk)? {
                    break result;
                }
                (_, outcome) = request(json!({"admin_read":{
                    "target":target,"offset":chunk.validate()?
                }}))?;
            };
            assert_eq!(recorded()?, at_rest, "after the editor's {operation}");
            Ok((status.context("editor status")?, result))
        };

        let binding = service.project.binding.to_string();
        for format in ["json", "csv", "markdown"] {
            let body = json!({"usage_document":{"project":binding,"read":{"report":{"days":30,"format":format}}}});
            let (status, native) = observe("usage.document", body)?;
            assert_eq!(status, 200, "{native}");
            let document = &native["result"]["document"];
            assert_eq!(document.is_object(), format == "json", "{native}");
            let owner = service.usage_document(airk_core::service::UsageDocumentRead::Report {
                days: 30,
                format: serde_json::from_value(json!(format))?,
            })?;
            assert_eq!(*document, owner, "the {format} report of the owner's pipe");
        }

        let input = json!({"usage_document":{"project":binding,"read":{"report":{"days":31,"format":"json"}}}});
        let (status, native) = observe("usage.document", input)?;
        assert!(status >= 400, "{native}");
        assert_eq!(native["error"]["retryable"], false);
        assert!(native["error"]["native"].is_object(), "{native}");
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
        .strip_suffix("/admin")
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
    let airkctl =
        common::i4_fixture::isolated_client(std::env::var_os("AIRK_ISOLATED_FIXTURE_CLIENT"))?;
    let parent = std::env::temp_dir().canonicalize()?;
    let fixture = common::i4_fixture::I4Fixture::prepare(&parent, &airkctl)?;
    let trail = seed_management_trail(&fixture)?;
    let service = fixture.start()?;
    compare_agent_management_transports(&service.installation().control, &trail, |method| {
        service.request(method)
    })?;
    service.shutdown()
}

/// The private editor session reads with its grant and refuses an unknown
/// tool. The browser has no route for either call.
#[cfg(all(windows, debug_assertions, feature = "test-i4-fixture"))]
#[test]
fn unknown_read_refuses_in_the_editor_session() -> Result<()> {
    let airkctl = std::env::var_os("AIRK_TEST_I4_AIRKCTL")
        .context("set AIRK_TEST_I4_AIRKCTL to the locally built companion")?;
    let parent = std::env::temp_dir().canonicalize()?;
    let fixture = common::i4_fixture::I4Fixture::prepare(&parent, Path::new(&airkctl))?;
    let trail = seed_management_trail(&fixture)?;
    let service = fixture.start()?;
    let control = &service.installation().control;
    let url = admin_url(control)?;
    let port = bookmark_port(&url);
    let host = format!("127.0.0.1:{port}");
    let origin = format!("http://{host}");
    let bearer = admin_bearer_from(control, service.request(ControlMethod::HttpEndpoint)?)?;
    let request = |method| service.request(method);
    let deadline = || -> Result<u64> {
        airk_process::monotonic::now_ns()?
            .checked_add(30_000_000_000)
            .context("Admin original deadline")
    };
    let ControlResponse::AdminNativeOpened { session, .. } =
        request(ControlMethod::AdminNativeOpen {
            deadline_ns: deadline()?,
        })?
    else {
        anyhow::bail!("private editor Admin slot unavailable");
    };
    let grant = native_admin_call_with(
        &request,
        &session,
        0x51,
        "search.select_scope",
        json!({"admin_scope_grant": {"selection": trail.selection}}).to_string(),
        deadline()?,
    )?;
    assert_eq!(grant["result"]["status"], "admin_scope_granted", "{grant}");
    let call = |id, tool: &str, arguments: Value| -> Result<Value> {
        let method = json!({"tools_call": {"tool": tool, "arguments": arguments,
            "selection": "admin", "response_mode": "full", "usage_client": "unknown"}});
        let browser = exchange(
            port,
            http_request(
                "POST",
                "/admin/api/v1/call/search.call",
                &[
                    ("Host", &host),
                    ("Origin", &origin),
                    ("Authorization", &bearer),
                    ("Sec-Fetch-Site", "same-origin"),
                    ("X-AIRK-Request", "1"),
                    ("Content-Type", "application/json"),
                ],
                &method.to_string(),
            ),
        )?;
        assert_eq!(browser.status, 404, "{}", browser.json());
        assert_eq!(browser.code(), "admin_operation_unknown");
        native_admin_call_with(
            &request,
            &session,
            id,
            "search.call",
            method.to_string(),
            deadline()?,
        )
    };
    let reply = call(0x52, "airk_query_scope", json!({"view": "projects"}))?;
    assert_eq!(reply["ok"], true, "{reply}");
    assert_eq!(reply["result"]["status"], "tool_result", "{reply}");
    let reply = call(0x53, "unknown_read", json!({}))?;
    assert_eq!(reply["result"]["status"], "tool_result", "{reply}");
    let refusal = &reply["result"]["result"];
    assert_eq!(refusal["isError"], true, "{refusal}");
    assert_eq!(
        refusal["structuredContent"]["error"]["code"], "UNKNOWN_TOOL",
        "{refusal}"
    );
    let text = refusal["content"][0]["text"]
        .as_str()
        .context("tool refusal text")?;
    assert_eq!(
        serde_json::from_str::<Value>(text)?,
        refusal["structuredContent"]
    );
    assert!(
        std::fs::read_dir(service.installation().root.join("trail-source"))?
            .next()
            .is_none()
    );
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
    let url = admin_url(control)?;
    let port = bookmark_port(&url);
    let host = format!("127.0.0.1:{port}");
    let origin = format!("http://{host}");
    let bearer = admin_bearer_from(control, request(ControlMethod::HttpEndpoint)?)?;
    let http = |operation: &str, input: &Value| {
        exchange(
            port,
            http_request(
                "POST",
                &format!("/admin/api/v1/call/{operation}"),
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
    // The editor's private command prints the descriptor itself, with the full manual
    // entries beside its fields rather than in the Admin envelope.
    let mut cli_endpoint = native_endpoint["endpoint"].clone();
    cli_endpoint["manual"] = native_endpoint["manual"].clone();
    let printed = common::ctl::Ctl::new()
        .without_installation()
        .arg("--service-runtime-dir")
        .arg(control)
        .args(["editor", "agents", "endpoint", "--json"])
        .output()?;
    assert_eq!(common::ctl::data(&printed)?, cli_endpoint);

    let help_args = json!({"question": "How do I connect an agent and configure its hooks?",
        "max_bytes": 32768});
    let help_body = json!({"tools_call": {"tool":"help", "arguments":help_args,
        "selection":"unselected", "response_mode":"terse", "usage_client":"unknown"}});
    let compare_help = |call_id| -> Result<Value> {
        let native = serde_json::to_value(request(serde_json::from_value(help_body.clone())?)?)?;
        let editor = native_admin_call_with(
            &request,
            &session,
            call_id,
            "search.call",
            help_body.to_string(),
            deadline()?,
        )?;
        assert_eq!(editor["result"], native, "{editor}");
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
        "changes": [{"key": "covering.maxRead", "value": 17},
            {"key": "help.documents", "value": 1}, {"key":"find.definitionFiles", "value": 5}]});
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

    let apply: ControlMethod = serde_json::from_value(apply_body)?;
    let changed = serde_json::to_value(request(apply.clone())?)?;
    let applied = changed["document"].clone();
    ensure!(applied.is_object(), "settings were not applied: {changed}");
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
    let mut expected = entry(&before, "covering.maxRead")?;
    expected["value"] = json!(17);
    expected["stored"] = json!(true);
    assert_eq!(entry(&applied, "covering.maxRead")?, expected);
    assert_eq!(compare_read(0xe3, "")?, applied);
    assert_eq!(entry(&applied, "find.definitionFiles")?["value"], 5);
    assert_eq!(entry(&applied, "help.documents")?["value"], 1);
    let help_after = compare_help(0xe8)?;
    assert_eq!(
        help_after["documents"],
        json!([help_before["documents"][0]])
    );

    let path = control.join(airk_core::agent_assist::settings::SETTINGS_FILE);
    let saved = std::fs::read(&path)?;
    let stale = request(apply)?;
    assert!(
        matches!(&stale, ControlResponse::Failure { code } if code == "settings_revision_changed"),
        "{}",
        serde_json::to_string(&stale)?
    );
    assert_eq!(std::fs::read(&path)?, saved);
    assert_eq!(compare_read(0xe4, "")?, applied);

    let grant = native_admin_call_with(
        &request,
        &session,
        0xd0,
        "search.select_scope",
        json!({"admin_scope_grant": {"selection": trail.selection}}).to_string(),
        deadline()?,
    )?;
    assert_eq!(grant["result"]["status"], "admin_scope_granted", "{grant}");
    let next = std::cell::Cell::new(0xd1);
    let editor_list = |arguments: &Value| {
        native_admin_call_with(
            &request,
            &session,
            next.replace(next.get() + 1),
            "search.call",
            json!({"tools_call": {"tool":"workbench_trail_sessions", "arguments":arguments,
                "selection":"admin","response_mode":"full","usage_client":"unknown"}})
            .to_string(),
            deadline()?,
        )
    };
    compare_activity_management_transports(trail, &request, &editor_list)
}

#[cfg(all(windows, debug_assertions, feature = "test-i4-fixture"))]
fn compare_activity_management_transports(
    trail: &ManagementTrail,
    request: &impl Fn(ControlMethod) -> Result<ControlResponse>,
    editor: &impl Fn(&Value) -> Result<Value>,
) -> Result<()> {
    use airk_core::workbench_records::{
        trail_management::{TRAIL_SESSIONS_SCHEMA, TrailSessionsQuery},
        transfer::owner::{NativeScope, Request},
    };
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
        let body = editor(&serde_json::to_value(query)?)?;
        let tool = body
            .pointer("/result/result")
            .with_context(|| format!("editor roster result: {body}"))?;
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
    let owner = |body| -> Result<Value> {
        match request(work(body))? {
            ControlResponse::WorkbenchRecords { result } => Ok(result),
            other => anyhow::bail!("owner refused: {}", serde_json::to_string(&other)?),
        }
    };
    let preview = owner(Request::PreviewTrailRemoval {
        scope: scope.clone(),
        session_id,
    })?;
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
    assert_eq!(
        owner(Request::ApplyTrailRemoval {
            scope: scope.clone(),
            session_id,
            review: review.parse()?,
        })?,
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

    let stdout = admin_url(&control)?;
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
    assert_eq!(shell.status, 200);
    assert!(shell.header("set-cookie").is_none());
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

    // An address of an earlier release leads to Admin, without its own words.
    let moved = exchange(
        port,
        http_request(
            "GET",
            "/admin/spaces/service/manage/index-library?q=private",
            &[("Host", host.as_str()), authenticated[0]],
            "",
        ),
    )?;
    assert_eq!(
        (moved.status, moved.header("location")),
        (303, Some("/admin/"))
    );
    assert!(moved.header("set-cookie").is_none());
    for target in [
        "/admin/api/v1/session",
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
    let refused = api("/admin/api/v1/session/logout", &authenticated, "")?;
    assert_eq!(refused.status, 401);
    assert!(refused.header("set-cookie").is_none());
    let entry = airkctl::admin::browser_entry_for_fixture(
        &control,
        env!("CARGO_PKG_VERSION"),
        "/admin/manage/folders",
    )
    .map_err(|error| anyhow::anyhow!("CLI browser entry refused: {}", error.code))?;
    let entry = entry
        .strip_prefix(&origin)
        .context("CLI launch changed the listener")?;
    let issued = exchange(port, http_request("GET", entry, &[("Host", &host)], ""))?;
    assert_eq!(issued.status, 303);
    let (cookie, _) = issued
        .header("set-cookie")
        .context("missing cookie")?
        .split_once(';')
        .context("missing cookie attributes")?;
    let logout = api("/admin/api/v1/session/logout", &[("Cookie", cookie)], "")?;
    assert_eq!(logout.status, 204);
    assert_eq!(
        logout.header("set-cookie"),
        Some("airk_local=; HttpOnly; SameSite=Strict; Path=/admin; Max-Age=0")
    );
    assert!(logout.body.is_empty());
    let browser = exchange(
        port,
        http_request("GET", "/admin", &[("Host", host.as_str())], ""),
    )?;
    assert_eq!(browser.status, 401);
    assert!(String::from_utf8_lossy(&browser.body).contains("airk open"));
    // Cookie expiry does not revoke the native Bearer credential.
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

    let retired = api(
        &format!(
            "/admin/api/v1/spaces/{}/call/project.describe",
            selection.project_id
        ),
        &authenticated,
        "{}",
    )?;
    assert_eq!(retired.status, 404, "{}", retired.json());
    let owner_policy = api(
        "/admin/api/v1/call/agents.settings_apply",
        &authenticated,
        "{}",
    )?;
    assert_eq!(
        (owner_policy.status, owner_policy.code().as_str()),
        (409, "settings_owner_required")
    );

    service.shutdown_reviewed()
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
