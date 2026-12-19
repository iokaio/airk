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
    let complete = serde_json::to_value(kernel.status()?)?;
    let typed: airk_core::readiness::SemanticReadiness =
        serde_json::from_value(complete["semantic_readiness"].clone())?;
    assert_eq!(typed.version, 1);
    assert_eq!(typed.state, airk_core::readiness::SemanticState::Disabled);
    let readiness: airk_core::readiness::SemanticReadiness =
        serde_json::from_value(complete["semantic_readiness"].clone())?;
    assert_eq!(
        readiness.state,
        airk_core::readiness::SemanticState::Disabled
    );
    assert_eq!(complete["vectors_enabled"], false);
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
    let output = common::ctl::Ctl::new()
        .arg("--service-runtime-dir")
        .arg(control)
        .args(arguments)
        .output()
        .expect("owned Admin CLI invocation");
    (
        u8::try_from(output.status.code().expect("CLI exit code")).unwrap(),
        String::from_utf8(output.stdout).unwrap(),
        String::from_utf8(output.stderr).unwrap(),
    )
}

#[cfg(all(windows, debug_assertions, feature = "test-i4-fixture"))]
#[test]
fn open_prints_a_clean_bookmark_when_the_desktop_is_unavailable() -> Result<()> {
    use std::os::windows::process::CommandExt;
    let source = tempfile::tempdir()?;
    let data = tempfile::tempdir()?;
    let folder = source.path().join("Orchard Notes");
    std::fs::create_dir(&folder)?;
    let service = common::Service::reviewed(source.path(), data.path(), "open-feedback");
    let ControlResponse::HttpEndpoint {
        endpoint: Some(endpoint),
    } = service.request(ControlMethod::HttpEndpoint)
    else {
        anyhow::bail!("fixture has no local HTTP endpoint");
    };
    let origin = format!("http://127.0.0.1:{}", endpoint.url.port());
    let default = format!("{origin}/admin/spaces/service/manage/overview");
    let folder = folder.to_str().context("fixture folder path is UTF-8")?;
    for (flags, configured) in [
        (&[][..], false),
        (
            &["--page", "index-library", "--for-folder", folder][..],
            true,
        ),
    ] {
        let mut client = std::process::Command::new(service.install_dir().join("airk.exe"));
        let output = client
            .creation_flags(0x08000000)
            .arg("--service-runtime-dir")
            .arg(&service.control)
            .arg("open")
            .args(flags)
            .env("SSH_CONNECTION", "127.0.0.1 0 127.0.0.1 0")
            .output()?;
        assert_eq!(output.status.code(), Some(1));
        assert!(output.stdout.is_empty());
        let stderr = String::from_utf8(output.stderr)?;
        let mut lines = stderr.lines();
        assert_eq!(
            lines.next(),
            Some("airk: Could not open AIRK Management on this desktop.")
        );
        let bookmark = lines.next().context("missing copyable bookmark")?;
        let hint = if configured {
            let mut url_args = vec!["admin", "url"];
            url_args.extend_from_slice(flags);
            let (code, same_bookmark, stderr) = management_cli(&service.control, &url_args);
            assert_eq!(code, 0, "{stderr}");
            assert_eq!(bookmark, same_bookmark.trim_end());
            assert!(bookmark.starts_with(&format!(
                "{origin}/admin/spaces/service/manage/index-library#index-library?root="
            )));
            assert!(bookmark.ends_with(if cfg!(windows) {
                "%5COrchard%20Notes"
            } else {
                "%2FOrchard%20Notes"
            }));
            "Open it in a browser, or run airk admin url with the same options to print it again."
        } else {
            assert_eq!(bookmark, default);
            "Open it in a browser, or run airk admin url to print it again."
        };
        assert_eq!(lines.next(), Some(hint));
        assert_eq!(lines.next(), None);
    }
    service.shutdown_reviewed()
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
        .strip_suffix("/admin/spaces/service/manage/overview")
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

/// A native editor grant and a browser request offer the same ordinary read
/// and both refuse an unknown operation through the actual service.
#[cfg(all(windows, debug_assertions, feature = "test-i4-fixture"))]
#[test]
fn unknown_read_refuses_across_admin_transports() -> Result<()> {
    let airkctl = std::env::var_os("AIRK_TEST_I4_AIRKCTL")
        .context("set AIRK_TEST_I4_AIRKCTL to the locally built companion")?;
    let parent = std::env::temp_dir().canonicalize()?;
    let fixture = common::i4_fixture::I4Fixture::prepare(&parent, Path::new(&airkctl))?;
    let trail = seed_management_trail(&fixture)?;
    let service = fixture.start()?;
    let control = &service.installation().control;
    let (code, url, stderr) = admin_url(control);
    assert_eq!(code, 0, "{stderr}");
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
    let project = trail.selection["project_ids"][0]
        .as_str()
        .context("fixture project")?;
    let path = format!("/admin/api/v1/spaces/{project}/call/search.call");
    let read = |id, tool: &str, arguments: Value| -> Result<[Value; 2]> {
        let method = json!({"tools_call": {"tool": tool, "arguments": arguments,
            "selection": "admin", "response_mode": "full", "usage_client": "unknown"}});
        let input = json!({"selection": trail.selection, "method": method});
        let browser = exchange(
            port,
            http_request(
                "POST",
                &path,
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
        )?;
        let editor = native_admin_call_with(
            &request,
            &session,
            id,
            "search.call",
            method.to_string(),
            deadline()?,
        )?;
        Ok([browser.json(), editor])
    };
    for reply in read(0x52, "airk_query_scope", json!({"view": "projects"}))? {
        assert_eq!(reply["ok"], true, "{reply}");
        assert_eq!(reply["result"]["status"], "tool_result", "{reply}");
    }
    for reply in read(0x53, "unknown_read", json!({}))? {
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
    }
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
        "/admin/spaces/service/manage/overview",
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

    let project_api = |screen: &str| {
        format!(
            "/admin/api/v1/spaces/{}/call/{screen}",
            selection.project_id
        )
    };
    assert_eq!(
        api(&project_api("project.describe"), &authenticated, "{}")?.status,
        200
    );
    let owner_policy = api(&project_api("agents.settings_apply"), &authenticated, "{}")?;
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
        service::{JobKind, JobState},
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

    let post = |target: &str, body: Value, host: &str, origin: &str, site: &str, marker: &str| {
        exchange(
            port,
            http_request(
                "POST",
                target,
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

    let call_at = |space: QueryProjectId,
                   operation: &str,
                   body: Value,
                   authority: &str,
                   from: &str,
                   site: &str,
                   marker: &str| {
        post(
            &format!("/admin/api/v1/spaces/{space}/call/{operation}"),
            body,
            authority,
            from,
            site,
            marker,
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
    let conversation = Incarnation::from_bytes([0x74; 16]);
    let click = Incarnation::from_bytes([0x75; 16]);
    let address =
        json!({"owner_generation":generation, "conversation_id":conversation, "click_id":click});
    let selected = summary_request["selection"].clone();
    let scoped = call("workbench.scope", selected.clone())?;
    assert_eq!(scoped.status, 200, "{}", scoped.json());
    let scope_result = scoped.json();
    let read_scope = scope_result["result"]["selection"]["scope_identity"]
        .as_str()
        .context("admitted browser scope identity")?;
    let draft = json!({
        "selection":selected, "conversation_id":conversation,
        "draft":{"revision":click,"read_scope_id":read_scope,"destination":"local fixture",
            "prompt":"This retired request must not leave Admin.", "history":[],"skill":null,
            "context_enabled":false,"attachment_budget_bytes":null,"evidence":[]},
        "viewed_revision":click, "adapter_id":"codex", "working_directory":source.path(),
        "history":{"kind":"fresh"}, "turn_kind":"read_only", "edit_mode":"read_only"
    });
    let mut permission = address.clone();
    permission["permission_id"] = json!(Incarnation::from_bytes([0x76; 16]));
    permission["choice_id"] = json!("deny");
    let retired = [
        ("workbench.prepare_turn", draft),
        (
            "workbench.admission.claim",
            json!({"conversation_id":conversation,"click_id":click}),
        ),
        ("workbench.turn.read", address.clone()),
        ("workbench.turn.stop", address),
        ("workbench.permission.decide", permission),
    ];
    let check_retired = || -> Result<()> {
        for (operation, request) in &retired {
            let reply = call(operation, request.clone())?;
            let envelope = reply.json();
            assert_eq!(reply.status, 409, "{operation}: {envelope}");
            assert_eq!(envelope["schema"], "airk-admin/1");
            assert_eq!(envelope["ok"], false);
            assert_eq!(envelope["error"]["class"], "refused");
            assert_eq!(envelope["error"]["code"], "workbench_agent_turns_retired");
            assert_eq!(envelope["error"]["retryable"], false);
            assert_eq!(
                envelope["error"]["native"],
                json!({
                    "status":"failure", "code":"workbench_agent_turns_retired"
                })
            );
            assert!(envelope.get("result").is_none());
        }
        let events = post(
            &format!("/admin/api/v1/spaces/{project}/events"),
            json!({"workbench":{"scope":{"kind":"turn","conversation_id":conversation,"click_id":click}}}),
            &host,
            &origin,
            "same-origin",
            "1",
        )?;
        assert_eq!(events.status, 503, "{}", events.json());
        assert_eq!(events.json()["error"]["class"], "unavailable");
        assert_eq!(events.code(), "not_yet_served");
        assert!(
            !events
                .header("content-type")
                .unwrap_or_default()
                .contains("ndjson")
        );
        assert!(events.json().get("result").is_none());
        Ok(())
    };
    let roster = || -> Result<Value> {
        let reply = call(
            "search.call",
            json!({
                "selection":selected,
                "method":{"tools_call":{"tool":"workbench_trail_sessions","arguments":{},
                    "selection":"admin","response_mode":"full","usage_client":"unknown"}}
            }),
        )?;
        assert_eq!(reply.status, 200, "{}", reply.json());
        let roster = reply.json()["result"]["result"]["structuredContent"].clone();
        assert_eq!(roster["schema"], "airk.workbench.trail-sessions/1");
        assert_eq!(roster["index_id"], json!(scope.index_id));
        assert_eq!(roster["sessions"], json!([]));
        assert_eq!(roster["next_after"], Value::Null);
        assert_eq!(roster["scan_limited"], false);
        Ok(roster)
    };
    let before = roster()?;
    check_retired()?;
    let malformed = call("workbench.prepare_turn", json!({}))?;
    assert_eq!(malformed.code(), "admin_malformed_request");
    let foreign = call_at(
        project,
        retired[0].0,
        retired[0].1.clone(),
        &host,
        "http://localhost:1",
        "same-origin",
        "1",
    )?;
    assert_eq!(foreign.code(), "admin_origin_refused");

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
        // The retained helper responds only to Hello and capabilities.
        // A turn frame sent to it would fail this fixture.
        check_retired()?;
        assert_eq!(roster()?, before);
        let after = call("search.call", summary_request.clone())?;
        assert_eq!(after.status, 200, "{}", after.json());
        assert_eq!(
            after
                .json()
                .pointer("/result/result/structuredContent/result"),
            Some(work),
            "the scoped record read changed after retired calls"
        );

        let binding = service.project.binding;
        assert!(matches!(
            service.request(ControlMethod::Pause {
                project: binding,
                paused: true
            }),
            ControlResponse::Registered { .. }
        ));
        let ControlResponse::Job { job } = service.request(ControlMethod::Enqueue {
            project: binding,
            caller: Incarnation::from_bytes([0x77; 16]),
            key: service.key(),
            kind: JobKind::Index,
        }) else {
            anyhow::bail!("fixture cancellation job was not accepted");
        };
        assert_eq!(job.state, JobState::Pending);
        let ControlResponse::Job { job: canceled } =
            service.request(ControlMethod::CancelPending { id: job.id })
        else {
            anyhow::bail!("fixture cancellation was refused");
        };
        assert_eq!(canceled.id, job.id);
        assert_eq!(canceled.state, JobState::Canceled);
        assert!(matches!(
            service.request(ControlMethod::Job { id: job.id }),
            ControlResponse::Job { job: observed }
                if observed.state == JobState::Canceled && observed.id == job.id
        ));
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
