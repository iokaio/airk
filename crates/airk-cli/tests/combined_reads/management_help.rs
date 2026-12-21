// SPDX-License-Identifier: Apache-2.0
//! Project-free Help parity on a disposable I4 service and real client transports.

use super::super::*;
use anyhow::bail;
use bytes::Bytes;
use common::i4_fixture::{I4Fixture, I4Service};
use http_body_util::{BodyExt, Full};
use hyper::client::conn::http1;
use hyper_util::rt::TokioIo;
use std::os::windows::process::CommandExt;

const TOOL: &str = "airk_help";
const HELP_ROUTE: &str = "/admin/spaces/service/manage/help";
const NO_PROJECT_GUIDE: &str = "workbench-open-help";
const UNKNOWN_INDEX: &str = "idx_01010101010101010101010101010101";

fn assert_scoped_read_unavailable(reply: &Value) -> Result<()> {
    let expected = json!({"error": {
        "code": "scoped_read_unavailable",
        "message": "Open read refused: scoped_read_unavailable."
    }});
    let refusal = &reply["result"];
    let text = refusal["content"][0]["text"]
        .as_str()
        .context("refusal text")?;
    assert_eq!(serde_json::from_str::<Value>(text)?, expected);
    assert_eq!(
        *refusal,
        json!({
            "content": [{"type": "text", "text": text}],
            "structuredContent": expected,
            "isError": true
        })
    );
    Ok(())
}

#[tokio::test]
async fn loopback_help_refuses_explicit_scope_and_ignores_connection_defaults() -> Result<()> {
    let fixture = Fixture::with_agent_code(true, false)?;
    let _service = fixture.start().await?;
    let mut mcp = McpSession::start_configured(&fixture, "missing-configured-help-scope")?;
    let call = |mcp: &mut McpSession, id, name, arguments| {
        mcp.request(id, "tools/call", json!({"name":name,"arguments":arguments}))
    };

    let evidence = call(&mut mcp, 2, "find_code", json!({"query":"boundaryneedle"}))?;
    assert_scoped_read_unavailable(&evidence)?;
    let guide_args = json!({"topic":NO_PROJECT_GUIDE});
    let unselected = call(&mut mcp, 3, TOOL, guide_args.clone())?;
    assert_ne!(unselected["result"]["isError"], true, "{unselected}");
    let expected = contents(&unselected["result"])?;
    assert_eq!(expected["topic"], NO_PROJECT_GUIDE);
    assert!(expected.get("read_scope").is_none(), "{expected}");

    let index = fixture.indexes[0].to_string();
    let folder = &fixture.registrations[0].root;
    let default = [
        "group",
        "default",
        "--workspace",
        folder,
        "--in",
        &index,
        "--json",
    ];
    common::ctl::data(&public(&fixture, &default).await?)?;
    let installation = fixture
        .isolated_i4
        .as_ref()
        .context("private I4 installation")?;
    let unselected_folder = installation.root.join("tmp");

    for (offset, (field, admitted, unknown)) in [
        ("index_ids", json!([index]), json!([UNKNOWN_INDEX])),
        (
            "index_set_ids",
            json!([fixture.projects[0]]),
            json!(["missing-help-index-set"]),
        ),
        ("workspace", json!(folder), json!(unselected_folder)),
    ]
    .into_iter()
    .enumerate()
    {
        let id = 4 + 2 * offset as u64;
        let mut scoped = guide_args.clone();
        scoped[field] = admitted;
        let refused = call(&mut mcp, id, TOOL, scoped.clone())?;
        assert_scoped_read_unavailable(&refused).with_context(|| format!("explicit {field}"))?;

        scoped[field] = unknown;
        let refused = call(&mut mcp, id + 1, TOOL, scoped)?;
        assert_scoped_read_unavailable(&refused).with_context(|| format!("unknown {field}"))?;
    }
    let after_default = call(&mut mcp, 10, TOOL, guide_args)?;
    assert_ne!(after_default["result"]["isError"], true, "{after_default}");
    assert_eq!(contents(&after_default["result"])?, expected);
    Ok(())
}

/// The bundled Help document of `airk help`, read from `cwd` without a
/// service.
fn guide_cli(client: &Path, cwd: &Path, topic: &[&str]) -> Result<Value> {
    let mut command = fixture_child_command(client);
    command
        .creation_flags(0x0800_0000)
        .current_dir(cwd)
        .arg("help")
        .args(topic)
        .arg("--json");
    let output = command.output()?;
    // A child process has no `Ctl` that compares the command name.
    common::ctl::answers(&command.get_args().collect::<Vec<_>>(), &output)?;
    common::ctl::data(&output).with_context(|| format!("airk help in {}", cwd.display()))
}

fn assert_project_free_cli_help(client: &Path, cwd: &Path) -> Result<()> {
    let guide = guide_cli(client, cwd, &[])?;
    assert_eq!(guide["topic"], "overview");
    assert!(guide.get("read_scope").is_none(), "{guide}");
    let listed = guide_cli(client, cwd, &["--all"])?;
    let topics = listed["topics"].as_array().context("missing topic list")?;
    assert!(topics.iter().any(|entry| entry["id"] == NO_PROJECT_GUIDE));

    let guide = guide_cli(client, cwd, &[NO_PROJECT_GUIDE])?;
    assert_eq!(guide["topic"], NO_PROJECT_GUIDE);
    assert!(guide.get("read_scope").is_none(), "{guide}");
    let text = guide["content"].as_str().context("missing guide text")?;
    for expected in [
        "### Find a guide before setup",
        "The cited guide opens while no workspace is selected.",
    ] {
        assert!(text.lines().any(|line| line == expected), "{expected}");
    }
    Ok(())
}

#[tokio::test]
async fn top_level_help_stays_project_free_inside_an_indexed_folder() -> Result<()> {
    let fixture = Fixture::with_agent_code(true, false)?;
    let _service = fixture.start().await?;
    let installation = fixture
        .isolated_i4
        .as_ref()
        .context("private I4 installation")?;
    let root = Path::new(&fixture.registrations[0].root).join("api");
    assert_project_free_cli_help(&installation.airkctl, &root)
}

async fn exchange(
    host: &str,
    method: &str,
    path: &str,
    credential: (&str, &str),
    body: String,
) -> Result<(hyper::StatusCode, hyper::HeaderMap, Bytes)> {
    let stream = tokio::net::TcpStream::connect(host).await?;
    let (mut sender, connection) = http1::handshake(TokioIo::new(stream)).await?;
    let task = tokio::spawn(connection);
    let request = hyper::Request::builder()
        .method(method)
        .uri(path)
        .header("host", host)
        .header("origin", format!("http://{host}"))
        .header(credential.0, credential.1)
        .header("x-airk-request", "1")
        .header("sec-fetch-site", "same-origin")
        .header("content-type", "application/json")
        .body(Full::new(Bytes::from(body)))?;
    let (parts, body) = sender.send_request(request).await?.into_parts();
    let bytes = body.collect().await?.to_bytes();
    drop(sender);
    task.await??;
    Ok((parts.status, parts.headers, bytes))
}

async fn browser_entry(host: &str, bearer: &str) -> Result<String> {
    let (status, _, payload) = exchange(
        host,
        "POST",
        airk_ipc::http_access::LAUNCH_PATH,
        ("authorization", bearer),
        json!({"target":HELP_ROUTE}).to_string(),
    )
    .await?;
    ensure!(status == 200, "Help entry request refused: {status}");
    let payload: airk_ipc::http_access::LaunchReply = serde_json::from_slice(&payload)?;
    Ok(format!(
        "{}?l={}",
        airk_ipc::http_access::ENTER_PATH,
        payload.proof
    ))
}

async fn check_browser_page(host: &str, bearer: &str, node: &std::ffi::OsStr) -> Result<()> {
    let entry = browser_entry(host, bearer).await?;
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let result = Command::new(node)
        .creation_flags(0x0800_0000)
        .current_dir(&root)
        .args([
            "--test",
            "--test-reporter=tap",
            "--test-name-pattern",
            "live project-free Workbench Help",
            "packages/ui/test/help.dom.test.mjs",
        ])
        .env("AIRK_HELP_TEST_ENTER_URL", format!("http://{host}{entry}"))
        .output()?;
    let output = String::from_utf8(result.stdout)?;
    println!("{output}");
    ensure!(
        result.status.success()
            && output.contains("# fail 0")
            && output.contains("# pass 1")
            && output.contains("# skipped 0"),
        "real browser Help failed: {}",
        String::from_utf8_lossy(&result.stderr)
    );
    Ok(())
}

async fn browser_cookie(host: &str, bearer: &str) -> Result<String> {
    let path = browser_entry(host, bearer).await?;
    let (status, headers, _) =
        exchange(host, "GET", &path, ("accept", "text/html"), String::new()).await?;
    ensure!(
        status.is_redirection() && headers["location"] == HELP_ROUTE,
        "Help bookmark refused: {status}"
    );
    let cookie = headers
        .get("set-cookie")
        .context("Help entry has no browser cookie")?
        .to_str()?
        .split(';')
        .next()
        .context("Empty browser cookie")?
        .to_owned();
    let (status, _, payload) =
        exchange(host, "GET", HELP_ROUTE, ("cookie", &cookie), String::new()).await?;
    ensure!(
        status == 200 && std::str::from_utf8(&payload)?.contains("/admin/assets/"),
        "Help shell unavailable"
    );
    Ok(cookie)
}

fn contents(envelope: &Value) -> Result<Value> {
    let text = envelope
        .pointer("/content/0/text")
        .and_then(Value::as_str)
        .context("Help answer missing text")?;
    let body: Value = serde_json::from_str(text)?;
    if let Some(structured) = envelope.get("structuredContent") {
        ensure!(
            *structured == body,
            "Help structured and text bodies differ"
        );
    }
    Ok(body)
}

async fn compare(
    service: &I4Service,
    host: &str,
    cookie: &str,
    mcp: (&mut http::HttpMcpSession, &str),
    id: i64,
    args: &Value,
) -> Result<Value> {
    let native = service.request(serde_json::from_value(json!({"tools_call":{
        "tool": TOOL, "arguments": args, "selection": "unselected",
        "response_mode": "terse", "usage_client": "unknown"
    }}))?)?;
    let ControlResponse::ToolResult { result: expected } = native else {
        bail!("Native Help refused: {}", serde_json::to_string(&native)?)
    };
    let (status, _, payload) = exchange(
        host,
        "POST",
        "/admin/api/v1/call/search.call",
        ("cookie", cookie),
        json!({"tools_call":{"tool":TOOL,"arguments":args,"selection":"unselected",
                             "response_mode":"terse","usage_client":"unknown"}})
        .to_string(),
    )
    .await?;
    let browser: Value = serde_json::from_slice(&payload)?;
    ensure!(
        status == 200 && browser["ok"] == true && browser["operation"] == "search.call",
        "Browser Help: {browser}"
    );
    assert_eq!(
        browser["result"]["result"], expected,
        "Browser Help result for {args}"
    );

    let (mcp, protocol) = mcp;
    let public = mcp.request(id, "tools/call", json!({"name":TOOL,"arguments":args}))?;
    let public = public
        .get("result")
        .context("MCP Help result unavailable")?;
    ensure!(
        public.get("structuredContent").is_some(),
        "MCP Help response lost its structured body"
    );
    let expected_body = contents(&expected)?;
    assert_eq!(
        contents(public)?,
        expected_body,
        "MCP Help result for {args}"
    );
    // Public MCP emits a structured copy in addition to the same exact content.
    // Keep it in the receipt and check it before comparing the remaining keys.
    let (mut owner_envelope, mut public_envelope) =
        common::parity::context::negotiated_mcp_pair(&expected, public, protocol)?;
    public_envelope
        .as_object_mut()
        .context("MCP envelope")?
        .remove("structuredContent");
    owner_envelope
        .as_object_mut()
        .context("owner envelope")?
        .remove("structuredContent");
    assert_eq!(
        public_envelope, owner_envelope,
        "complete Help envelopes for {args}"
    );
    println!(
        "{}",
        json!({"arguments":args,"native":expected,"i3":browser,"mcp":public,"mcp_protocol":protocol})
    );
    Ok(expected_body)
}

fn assert_project_free_command_catalog(reply: &Value) -> Result<()> {
    let contents = reply["content"].as_str().context("command list")?;
    let total = contents.lines().count() as u64;
    assert_bounded_help_page(reply, 1, total, total, None)?;
    let mut lines = contents.lines();
    ensure!(
        lines.next().is_some_and(|line| !line.is_empty()),
        "missing command catalog introduction"
    );
    assert_eq!(lines.next(), Some(""));
    let commands: Vec<_> = lines.collect();
    assert!(commands.windows(2).all(|pair| pair[0] < pair[1]));
    for expected in [
        "airk",
        "airk doctor",
        "airk folder add",
        "airk group default",
        "airk help",
        "airk index refresh",
        "airk open",
        "airk read",
        "airk search",
        "airk service",
        "airk service start",
        "airk service status",
        "airk service stop",
    ] {
        assert!(commands.contains(&expected), "missing command {expected}");
    }
    for retired in [
        "airk folder approve",
        "airk library",
        "airk model-catalog",
        "airk scope",
        "airk service setup",
        "airk tools",
    ] {
        assert!(
            !commands
                .iter()
                .any(|path| *path == retired || path.starts_with(&format!("{retired} "))),
            "retired command {retired} is listed"
        );
    }
    Ok(())
}

fn assert_bounded_help_page(
    reply: &Value,
    start: u64,
    end: u64,
    total: u64,
    next: Option<u64>,
) -> Result<()> {
    let expected = json!({
        "start_line": start,
        "end_line": end,
        "total_lines": total,
        "next_line": next,
        "truncated": next.is_some(),
    });
    for field in [
        "start_line",
        "end_line",
        "total_lines",
        "next_line",
        "truncated",
    ] {
        assert_eq!(
            reply.get(field),
            expected.get(field),
            "Help page field {field}"
        );
    }
    ensure!(
        serde_json::to_vec(reply)?.len() <= 4096,
        "Help page exceeded its wire budget"
    );
    Ok(())
}

#[test]
fn management_help_matches_the_project_free_i4_service() -> Result<()> {
    let companion = std::env::var_os("AIRK_TEST_I4_AIRKCTL")
        .context("select the checked companion airk image")?;
    let fixture = I4Fixture::prepare(&std::env::temp_dir().canonicalize()?, Path::new(&companion))?;
    drop(ServiceRegistry::open(
        &fixture.control,
        Incarnation::from_bytes([110; 16]),
    )?);
    settle_genesis(
        &fixture.control,
        airk_cli::runtime_pair::digest_file(&fixture.airk)?.parse()?,
    )?;
    let service = fixture.start()?;
    let reads = common::block_on(async {
        let installation = service.installation();
        assert_project_free_cli_help(&installation.airkctl, &installation.root)?;
        let ControlResponse::HttpEndpoint {
            endpoint: Some(endpoint),
            ..
        } = service.request(ControlMethod::HttpEndpoint)?
        else {
            bail!("Empty I4 fixture HTTP endpoint unavailable")
        };
        let host = format!("127.0.0.1:{}", endpoint.url.port());
        let bearer = format!(
            "Bearer {}",
            airk_ipc::http_access::load(&installation.control, &endpoint)?
        );
        let cookie = browser_cookie(&host, &bearer).await?;
        let browser_page = if let Some(node) = std::env::var_os("AIRK_TEST_HELP_BROWSER_NODE") {
            check_browser_page(&host, &bearer, &node).await
        } else {
            Ok(())
        };
        let mut mcp = http::HttpMcpSession::start_with_mode(
            &installation.control,
            http::Scope::none(),
            Some("terse"),
        )?;
        let hello = mcp.request(
            1,
            "initialize",
            json!({"protocolVersion":"2025-06-18","capabilities":{},
            "clientInfo":{"name":"wb-help-fixture","version":"1"}}),
        )?;
        ensure!(
            hello.get("result").is_some(),
            "MCP initialize refused: {hello}"
        );
        let protocol = hello
            .pointer("/result/protocolVersion")
            .and_then(Value::as_str)
            .context("MCP protocol missing")?;
        mcp.send(json!({"jsonrpc":"2.0","method":"notifications/initialized"}))?;
        let discovery = mcp.request(2, "tools/list", json!({}))?;
        let offered = discovery
            .pointer("/result/tools")
            .and_then(Value::as_array)
            .context("MCP tool discovery missing")?;
        let names: std::collections::BTreeSet<_> = offered
            .iter()
            .filter_map(|tool| tool["name"].as_str())
            .collect();
        assert_eq!(
            names,
            [
                "find_code",
                "related_code",
                "airk_help",
                "trail_query",
                "read_work",
                "read_document"
            ]
            .into_iter()
            .collect()
        );
        let fixture: Value = serde_json::from_str(include_str!(
            "../../../../fixtures/split/workbench_help/no-project.json"
        ))?;
        let mut cases = vec![
            json!({"question":fixture["question"]}),
            json!({"topic":fixture["topic"]}),
            json!({}),
        ];
        for topic in [
            "overview",
            "topics",
            "cli",
            "commands",
            "mcp",
            "tools",
            "glossary",
            "what-is-airk",
            "about-ioka",
            "about-inspiration",
            "old-tools-gone",
            "install-airk",
            "install-silent",
            "verify-install",
            "upgrade-airk",
            "uninstall-airk",
            "portable-setup",
            "service-what",
            "service-check",
            "service-start-stop",
            "service-login",
            "service-logs",
            "index-folder",
            "index-progress",
            "index-what-indexed",
            "index-documents",
            "index-detail",
            "index-watching",
            "index-pause",
            "index-rebuild",
            "index-exclude",
            "index-sets",
            "index-remove",
            "search-modes",
            "scope-which-index",
            "scope-default",
            "scope-required",
            "what-agents-get",
            "three-agent-tools",
            "connect-agent",
            "connect-writes",
            "connect-manual",
            "connect-repair",
            "connect-remove",
            "agent-endpoint",
            "reply-live",
            "reply-limits",
            "reply-outcomes",
            "help-airk-help",
            "help-cli",
            "cli-overview",
            "cli-read-commands",
            "privacy-local",
            "privacy-written",
            "privacy-sources",
            "ts-not-indexed",
            "ts-stale",
            "ts-service-down",
            "ts-agent-no-tools",
            "support-help",
            "index-health",
            "request-recovery",
            "map-cli",
            "tests-cli",
            "tests-no-link",
            "tests-catalog",
            "find-code-what",
            "find-code-args",
            "find-cli",
            "related-code-what",
            "related-code-args",
            "related-cli",
            "settings-where",
            "settings-admin",
            "settings-restore",
            "settings-profiles",
            "settings-repository",
            "settings-trace",
            "settings-tools",
            "settings-by-hand",
            "workbench-record-settings",
        ] {
            cases.push(json!({"topic":topic}));
        }
        cases.extend([
            json!({"command":"service status"}),
            json!({"command":"airk folder add"}),
            json!({"tool":"find_code","max_bytes":32768}),
            json!({"tool":"related_code","max_bytes":32768}),
            json!({"tool":"airk_help","max_bytes":32768}),
            json!({"tool":"trail_query","max_bytes":32768}),
            json!({"tool":"read_work","max_bytes":32768}),
            json!({"question":"how do I curate the next turn?"}),
            json!({"question":"how do I find covering tests?"}),
            json!({"question":"project overview"}),
            json!({"question":"retention settings"}),
            json!({"question":"wbhelpcanarynovalidtoken"}),
            json!({"topic":"wb-help-no-such-guide"}),
            json!({"topic":"overview","question":"conflict"}),
            json!({"topic":"overview","start_line":999}),
            json!({"topic":"commands","max_bytes":4096}),
            json!({"command":"airk","max_bytes":4096}),
        ]);
        let mut expected_guide = None;
        let mut request_id = 10;
        for (offset, args) in cases.iter().enumerate() {
            let body = compare(
                &service,
                &host,
                &cookie,
                (&mut mcp, protocol),
                request_id,
                args,
            )
            .await?;
            request_id += 1;
            if let Some(name) = args["tool"].as_str() {
                let advertised = offered
                    .iter()
                    .find(|tool| tool["name"] == name)
                    .context("requested public tool not advertised")?;
                let total_lines = serde_json::to_string_pretty(advertised)?.lines().count() as u64;
                let mut reply = body;
                let mut start_line = 1;
                let mut pages = Vec::new();
                loop {
                    assert_eq!(reply["start_line"], start_line);
                    assert_eq!(reply["total_lines"], total_lines);
                    let end_line = reply["end_line"].as_u64().context("last tool Help line")?;
                    ensure!(
                        (start_line..=total_lines).contains(&end_line),
                        "tool Help did not advance for {name}"
                    );
                    pages.push(
                        reply["content"]
                            .as_str()
                            .context("exact tool definition fragment")?
                            .to_owned(),
                    );
                    let Some(next_line) = reply["next_line"].as_u64() else {
                        assert_eq!(reply["truncated"], false);
                        assert_eq!(end_line, total_lines);
                        break;
                    };
                    assert_eq!(reply["truncated"], true);
                    assert_eq!(next_line, end_line + 1);
                    ensure!(
                        next_line <= total_lines,
                        "tool Help exceeded its advertised size"
                    );
                    reply = compare(
                        &service,
                        &host,
                        &cookie,
                        (&mut mcp, protocol),
                        request_id,
                        &json!({"tool":name,"max_bytes":args["max_bytes"],"start_line":next_line}),
                    )
                    .await?;
                    request_id += 1;
                    start_line = next_line;
                }
                let definition: Value = serde_json::from_str(&pages.join("\n"))?;
                assert_eq!(
                    &definition, advertised,
                    "Help definition drifted from MCP discovery for {name}"
                );
                continue;
            }
            if offset == 0 {
                let ranked = body["documents"]
                    .as_array()
                    .context("ranked Help documents missing")?;
                expected_guide = ranked
                    .iter()
                    .take(3)
                    .find(|row| row["id"] == fixture["topic"])
                    .cloned();
                ensure!(
                    expected_guide.is_some(),
                    "frozen guide did not rank in the first three"
                );
            } else if offset == 1 {
                assert_eq!(
                    body["content"],
                    expected_guide.as_ref().context("ranked fixture")?["text"]
                );
                let text = body["content"].as_str().context("exact cited Help text")?;
                ensure!(
                    text.contains(&format!(
                        "### {}",
                        fixture["heading"].as_str().context("fixture heading")?
                    )) && text.contains(
                        fixture["success"]
                            .as_str()
                            .context("fixture success text")?
                    ),
                    "guide citation did not resolve"
                );
            }
            if args["topic"] == "commands" && args["max_bytes"] == 4096 {
                assert_project_free_command_catalog(&body)?;
            } else if args["topic"] == "portable-setup" {
                let guide = body["content"].as_str().context("portable Help")?;
                assert!(guide.contains(r".\rk.cmd open") && guide.contains("./rk open"));
                assert!(guide.contains("Approve source folders separately"));
                assert!(!guide.contains("airk service setup"));
            } else if args["command"] == "airk" {
                let output = fixture_child_command(&installation.airkctl)
                    .creation_flags(0x0800_0000)
                    .current_dir(&installation.root)
                    .args(["--help"])
                    .output()?;
                ensure!(output.status.success(), "native root CLI Help: {output:?}");
                let cli_help = String::from_utf8(output.stdout)?.replacen(
                    "Usage: airk.exe ",
                    "Usage: airk ",
                    1,
                );
                // The embedded Help uses a fixed width. Compare all words in order
                // and check each page's bounds against its displayed lines.
                let total = body["total_lines"].as_u64().context("root Help length")?;
                let mut page = body;
                let mut start = 1;
                let mut words = Vec::new();
                loop {
                    let text = page["content"].as_str().context("root Help page")?;
                    ensure!(!text.is_empty(), "a root CLI Help page was empty");
                    words.extend(text.split_whitespace().map(str::to_owned));
                    let end = start + text.split('\n').count() as u64 - 1;
                    let next = (end < total).then_some(end + 1);
                    assert_bounded_help_page(&page, start, end, total, next)?;
                    let Some(next) = next else { break };
                    page = compare(
                        &service,
                        &host,
                        &cookie,
                        (&mut mcp, protocol),
                        request_id,
                        &json!({"command":"airk","max_bytes":4096,"start_line":next}),
                    )
                    .await?;
                    request_id += 1;
                    start = next;
                }
                assert!(
                    words.iter().eq(cli_help.split_whitespace()),
                    "paged Help differs from native airk --help"
                );
            }
        }
        let indexes = service.request(ControlMethod::Projects {
            after: None,
            revision: None,
            limit: 32,
        })?;
        let ControlResponse::Projects { page } = indexes else {
            bail!("fixture project listing unavailable")
        };
        ensure!(
            page.projects.is_empty() && page.after.is_none(),
            "fixture contains project registrations"
        );
        browser_page
    });
    let shutdown = service.shutdown();
    reads.and(shutdown)
}
