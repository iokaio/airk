// SPDX-License-Identifier: Apache-2.0
//! T15: the tools of an agent through a running service, real workers and each
//! real transport: MCP, the JSON route, `airk mcp call` and the protected pipe.
//!
//! The fixture's groups: group 0 holds `api` of folders 0 and 1, group 1 holds
//! `impl` of folder 0, and group 2 holds folder 2 whole. Folder 2 lies inside
//! folder 0. Every expectation is written from the files that a test saves.
use super::{
    super::*,
    evidence_delivery::{Gate, apply, attempt},
    evidence_scenarios::{PAGES, found, location, publish, set_rules},
};
use airk_core::{
    catalog_management::CatalogOperation, group_rules::RuleMode, index_catalog::CatalogRevision,
    location_selection::Location,
};
use http_body_util::{BodyExt, Full};
use hyper_util::rt::TokioIo;

const UNAVAILABLE: &str = "Nothing that agents may read is there. Check the path, or ask the user to check the default search location and Available to AI agents in Admin.";

pub(super) fn unavailable() -> Value {
    json!({"error":{"code":"scoped_read_unavailable","message":UNAVAILABLE,"retryable":false}})
}

/// What one agent call selects outside its arguments.
#[derive(Clone, Default)]
pub(super) struct Chosen {
    pub(super) scope: Option<String>,
    pub(super) workspace: Option<String>,
}

pub(super) fn scope(name: impl ToString) -> Chosen {
    Chosen {
        scope: Some(name.to_string()),
        workspace: None,
    }
}

/// The complete tool result over the protected pipe.
pub(super) async fn piped(
    fixture: &Fixture,
    chosen: &Chosen,
    tool: &str,
    arguments: &Value,
) -> Result<Value> {
    let method = ControlMethod::AgentTool {
        name: tool.into(),
        arguments: serde_json::from_value(arguments.clone())?,
        scope: chosen.scope.clone(),
        workspace: chosen.workspace.clone(),
        usage_client: airk_core::usage::ClientFamily::Cli,
        read_attempt: serde_json::from_value(attempt(
            airk_core::read_attempt::read_budget_for_tool(tool),
        )?)?,
    };
    let started = Instant::now();
    let response = crate::common::registry::request(&fixture.control, method)
        .await
        .with_context(|| {
            format!(
                "{tool} in scope {:?} after {:.2?}",
                chosen.scope,
                started.elapsed()
            )
        })?;
    match response {
        ControlResponse::ToolResult { result } => Ok(result),
        other => anyhow::bail!("{tool}: {}", serde_json::to_value(&other)?),
    }
}

/// The JSON object of a tool result, which its text block repeats. Only the
/// time at which this read looked at a folder may differ between two calls.
pub(super) fn content(result: &Value) -> Result<Value> {
    let mut body = result["structuredContent"].clone();
    let text = result["content"][0]["text"].as_str().context("tool text")?;
    ensure!(serde_json::from_str::<Value>(text)? == body, "{result}");
    ensure!(body.get("context").is_none(), "the context is told: {body}");
    ensure!(body["error"].get("context").is_none(), "{body}");
    assert_eq!(result["isError"] == true, body.get("error").is_some());
    unchecked(&mut body)?;
    Ok(body)
}

/// Leave out when each folder of the status was looked at.
fn unchecked(body: &mut Value) -> Result<()> {
    let folders = body.pointer_mut("/status/folders");
    for folder in folders.and_then(Value::as_array_mut).into_iter().flatten() {
        let looked = folder
            .as_object_mut()
            .and_then(|folder| folder.remove("checked_unix_ms"));
        ensure!(looked.is_some_and(|at| at.is_u64()), "no check time");
    }
    Ok(())
}

pub(super) async fn agent(
    fixture: &Fixture,
    chosen: &Chosen,
    tool: &str,
    arguments: Value,
) -> Result<Value> {
    content(&piped(fixture, chosen, tool, &arguments).await?)
}

/// One call of the JSON route with exactly these extra headers.
pub(super) async fn posted(
    host: &str,
    headers: &[(&str, &str)],
    tool: &str,
    arguments: &Value,
) -> Result<(u16, Value)> {
    let stream = tokio::net::TcpStream::connect(host).await?;
    let (mut sender, connection) =
        hyper::client::conn::http1::handshake(TokioIo::new(stream)).await?;
    let task = tokio::spawn(connection);
    let mut request = hyper::Request::post(format!("/api/v1/tools/{tool}"))
        .header("host", host)
        .header("content-type", "application/json")
        .header("accept", "application/json")
        .header("connection", "close");
    for (name, value) in headers {
        request = request.header(*name, *value);
    }
    let request = request.body(Full::new(bytes::Bytes::from(arguments.to_string())))?;
    let response = sender.send_request(request).await?;
    let status = response.status().as_u16();
    let body = response.into_body().collect().await?.to_bytes();
    task.await??;
    Ok((status, serde_json::from_slice(&body)?))
}

/// Send one ordinary MCP message. The roots reply uses a second connection
/// while the tool call's event stream is still open.
async fn mcp_post(
    host: &str,
    session: Option<&str>,
    message: Value,
) -> Result<hyper::Response<hyper::body::Incoming>> {
    let stream = tokio::net::TcpStream::connect(host).await?;
    let (mut sender, connection) =
        hyper::client::conn::http1::handshake(TokioIo::new(stream)).await?;
    tokio::spawn(connection);
    let mut request = hyper::Request::post("/mcp")
        .header("host", host)
        .header("content-type", "application/json")
        .header("accept", "application/json, text/event-stream")
        .header("connection", "close");
    if let Some(session) = session {
        request = request
            .header("mcp-session-id", session)
            .header("mcp-protocol-version", "2024-11-05");
    }
    let response = sender
        .send_request(request.body(Full::new(bytes::Bytes::from(message.to_string())))?)
        .await?;
    ensure!(
        response.status().is_success(),
        "MCP status {}",
        response.status()
    );
    Ok(response)
}

async fn rooted_search(host: &str, roots: &[&str], arguments: &Value) -> Result<Value> {
    let init = mcp_post(
        host,
        None,
        json!({
            "jsonrpc":"2.0", "id":1, "method":"initialize",
            "params":{"protocolVersion":"2024-11-05","capabilities":{"roots":{"listChanged":true}},
                "clientInfo":{"name":"airk-roots-fixture","version":"1"}},
        }),
    )
    .await?;
    let session = init
        .headers()
        .get("mcp-session-id")
        .context("MCP session")?
        .to_str()?
        .to_owned();
    init.into_body().collect().await?;
    mcp_post(
        host,
        Some(&session),
        json!({"jsonrpc":"2.0","method":"notifications/initialized"}),
    )
    .await?
    .into_body()
    .collect()
    .await?;
    let mut response = mcp_post(
        host,
        Some(&session),
        json!({
            "jsonrpc":"2.0","id":2,"method":"tools/call",
            "params":{"name":"search","arguments":arguments},
        }),
    )
    .await?
    .into_body();
    let mut pending = Vec::new();
    let mut answered = false;
    while let Some(frame) = response.frame().await {
        let Ok(bytes) = frame?.into_data() else {
            continue;
        };
        pending.extend_from_slice(&bytes);
        ensure!(
            pending.len() <= 1_048_576,
            "MCP event exceeds the fixture bound"
        );
        while let Some(end) = pending.iter().position(|byte| *byte == b'\n') {
            let line: Vec<_> = pending.drain(..=end).collect();
            let line = std::str::from_utf8(&line)?.trim_end();
            let Some(data) = line.strip_prefix("data:") else {
                continue;
            };
            let event: Value = serde_json::from_str(data.trim_start())?;
            if event["method"] == "roots/list" {
                ensure!(!answered, "duplicate roots request");
                let roots: Vec<_> = roots.iter().map(|uri| json!({"uri":uri})).collect();
                mcp_post(
                    host,
                    Some(&session),
                    json!({
                        "jsonrpc":"2.0","id":event["id"],"result":{"roots":roots},
                    }),
                )
                .await?
                .into_body()
                .collect()
                .await?;
                answered = true;
            } else if event["id"] == 2 {
                ensure!(answered, "the service answered without checking roots");
                return content(&event["result"]);
            }
        }
    }
    anyhow::bail!("MCP ended without the tool reply")
}

pub(super) async fn host(fixture: &Fixture) -> Result<String> {
    let ControlResponse::HttpEndpoint {
        endpoint: Some(endpoint),
        ..
    } = crate::common::registry::request(&fixture.control, ControlMethod::HttpEndpoint).await?
    else {
        anyhow::bail!("the fixture has no HTTP endpoint")
    };
    Ok(format!("127.0.0.1:{}", endpoint.url.port()))
}

/// `airk mcp call` with its input in a file. A refusal is the CLI's own error
/// envelope with exit status 1.
pub(super) async fn called(
    fixture: &Fixture,
    name: &str,
    tool: &str,
    arguments: &Value,
) -> Result<Value> {
    let input = fixture.owner.path().join("tool-input.json");
    fs::write(&input, arguments.to_string())?;
    let input = input.to_str().context("input path")?;
    let line = [
        "mcp", "call", tool, "--in", name, "--input", input, "--json",
    ];
    let output = public(fixture, &line).await?;
    if output.status.success() {
        return common::ctl::data(&output);
    }
    let (status, error, _) = common::ctl::error(&output)?;
    assert_eq!(status, 1, "{error}");
    Ok(json!({ "error": error }))
}

async fn access(
    fixture: &Fixture,
    request: u8,
    folder: usize,
    enabled: bool,
    exclusions: Vec<Location>,
) -> Result<()> {
    let operation = CatalogOperation::SetAgentAvailability {
        id: fixture.indexes[folder],
        expected_revision: Some(CatalogRevision::INITIAL),
        enabled,
        exclusions,
    };
    apply(fixture, request, operation).await
}

fn shown(reply: &Value) -> Vec<&str> {
    reply["result"]["output"]["results"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|row| row["path"].as_str())
        .collect()
}

/// The same call gives the same reply on every transport, page after page, and
/// the pages join into what the owner's native read says.
#[tokio::test]
async fn every_transport_gives_an_agent_the_same_pages() -> Result<()> {
    let fixture = Fixture::with_runtime_topology(true, 3, None, false, false, true)?;
    let _service = fixture.start().await?;
    let long: String = (1..=900)
        .map(|n| format!("line {n} of the ledger\n"))
        .collect();
    let paragraphs = format!("# Ledger\n\n{}", long.replace('\n', "\n\n"));
    let files = [
        &PAGES[..],
        &[
            ("docs/ledger.txt", &long),
            ("docs/ledger.md", &paragraphs),
            (
                "api/journey.rs",
                "pub fn wb_journey_target() -> i32 { 7 }\npub fn wb_journey_caller() -> i32 { wb_journey_target() }\n",
            ),
        ],
    ]
    .concat();
    publish(&fixture, 2, &files).await?;
    // Until the folder rests, its freshness can change between two calls.
    wait_at_rest(&fixture, 2, "unwatched").await?;
    let name = "Fictional Project 2";
    let host = host(&fixture).await?;
    let mut mcp = McpSession::start_configured(&fixture, name)?;
    let mut id = 10;
    let mut read = async |tool: &str, mut arguments: Value| -> Result<Vec<Value>> {
        let mut pages = Vec::new();
        loop {
            let reply = agent(&fixture, &scope(name), tool, arguments.clone()).await?;
            id += 1;
            let wire = mcp.call_mcp(id, tool, arguments.clone())?;
            assert_eq!(content(&wire["result"])?, reply, "MCP {tool} {arguments}");
            let (status, wire) = posted(&host, &[("x-airk-scope", name)], tool, &arguments).await?;
            assert_eq!(status, 200, "{wire}");
            assert_eq!(content(&wire)?, reply, "JSON {tool} {arguments}");
            let mut wire = called(&fixture, name, tool, &arguments).await?;
            if let Some(error) = reply
                .get("error")
                .filter(|error| error["message"].is_string())
            {
                for field in ["code", "message", "retryable"] {
                    assert_eq!(wire["error"][field], error[field], "CLI {tool} {arguments}");
                }
            } else {
                unchecked(&mut wire)?;
                assert_eq!(wire, reply, "CLI {tool} {arguments}");
            }
            let next = reply["continuation"].clone();
            pages.push(reply);
            if next.is_null() {
                return Ok(pages);
            }
            ensure!(pages.len() < 32, "{tool}: the pages do not end");
            arguments["continuation"] = next;
        }
    };

    let find =
        |limit: u32| json!({"query":"wb_page","kind":"definition","sort":"path","limit":limit});
    let pages = read("search", find(1)).await?;
    let paths: Vec<_> = pages.iter().flat_map(shown).collect();
    assert_eq!(paths, ["api/page_a.rs", "api/page_b.rs", "svc/page_c.rs"]);
    let whole = read("search", find(32)).await?;
    assert_eq!(whole.len(), 1);
    let mut changed = find(32);
    changed["continuation"] = pages[0]["continuation"].clone();
    assert_eq!(
        read("search", changed).await?[0]["error"]["code"],
        "stale_continuation"
    );
    // The owner's read of the same group, in the service's own words.
    let owner = found(
        &fixture,
        json!({"base":{"kind":"named","name":name},"operation":{"op":"search","input":{
            "query":"wb_page","kind":"definition","order":"path","limit":32}}}),
    )
    .await?;
    let mut owner = serde_json::to_value(&owner)?;
    unchecked(&mut owner)?;
    assert_eq!(whole[0]["status"], owner["status"]);
    assert_eq!(whole[0]["result"], owner["result"]);
    let search = &whole[0]["result"]["output"];
    assert!(search["verification"].is_array(), "{search}");
    assert!(
        search["results"]
            .as_array()
            .unwrap()
            .iter()
            .all(|hit| hit.get("verification").is_none()),
        "{search}"
    );

    let target = "wb_journey_target";
    let journey = read(
        "search",
        json!({"query":target,"match":"exact","kind":"definition"}),
    )
    .await?;
    let hit = &journey[0]["result"]["output"]["results"][0];
    assert_eq!(hit["path"], "api/journey.rs");
    ensure!(hit["ref"].is_string(), "{hit}");
    let related = read("related_code", json!({"target":target,"focus":"callers"})).await?;
    assert!(
        related[0]["result"]["output"]["relationships"]
            .as_array()
            .is_some_and(|rows| rows.iter().any(|row| row["support"] == "call")),
        "{related:?}",
    );
    let related_target = related[0]["result"]["output"]["targets"][0]["name"]
        .as_str()
        .context("related target")?;
    assert_eq!(related_target, target);
    let mapped = read("map_change", json!({"target":related_target,"limit":1})).await?;
    assert!(mapped.len() > 1, "{mapped:?}");
    assert_eq!(mapped[0]["result"]["output"]["targets"][0]["name"], target);
    let reference = mapped
        .iter()
        .filter_map(|page| page["result"]["output"]["relationships"].as_array())
        .flatten()
        .filter(|row| row["role"] == "edit_site" && row["support"] == "definition")
        .find_map(|row| row["ref"].as_str())
        .context("change map definition reference")?;
    let opened = read("read_source", json!({"ref":reference})).await?;
    let passage = &opened[0]["result"]["output"];
    assert_eq!(passage["path"], "api/journey.rs");
    assert_eq!(passage["text"], "pub fn wb_journey_target() -> i32 { 7 }");
    assert_eq!(passage["verification"], "matched");

    // Lines say where they end. The reader asks for the rest itself.
    for (lines, end, truncated) in [(None, 200, false), (Some("1:900"), 0, true)] {
        let mut arguments = json!({"path":"docs/ledger.txt"});
        if let Some(lines) = lines {
            arguments["lines"] = json!(lines);
        }
        let reply = read("read_source", arguments).await?;
        let part = &reply[0]["result"]["output"];
        assert_eq!(part["total_lines"], 900);
        assert_eq!(part["truncated"], truncated, "{part}");
        let last = part["lines"]["end"].as_u64().context("last line")?;
        ensure!(last == end || truncated && (201..900).contains(&last));
        let ends = format!("line {last} of the ledger");
        ensure!(
            part["text"]
                .as_str()
                .is_some_and(|text| text.ends_with(&ends))
        );
    }
    // A document goes on page by page.
    let pages = read("read_source", json!({"path":"docs/ledger.md"})).await?;
    ensure!(pages.len() > 1, "one page: {}", pages[0]);
    let text: Vec<String> = pages.iter().map(Value::to_string).collect();
    for page in &text {
        ensure!(page.len() <= 16_384, "a page has {} bytes", page.len());
    }
    for line in [1, 450, 900] {
        let line = format!("line {line} of the ledger");
        let holding = text.iter().filter(|page| page.contains(&line)).count();
        assert_eq!(holding, 1, "{line}");
    }

    let overview = read("project_overview", json!({"focus":"locations"})).await?;
    ensure!(
        overview[0]["result"]["output"]["claims"].is_array(),
        "{}",
        overview[0]
    );
    read("project_overview", json!({"brief":true})).await?;
    read("airk_help", json!({"topic":"skills"})).await?;

    // The refusals are the same too.
    for (tool, arguments, code) in [
        ("search", json!({}), "invalid_arguments"),
        (
            "search",
            json!({"query":"wb_page","limit":0}),
            "invalid_arguments",
        ),
        (
            "read_source",
            json!({"path":"../escape"}),
            "location_malformed",
        ),
        (
            "read_source",
            json!({"path":"api/absent.rs"}),
            "scoped_read_unavailable",
        ),
        (
            "airk_help",
            json!({"tool":"search","index":"x"}),
            "invalid_arguments",
        ),
    ] {
        let refused = read(tool, arguments.clone()).await?;
        assert_eq!(
            refused[0]["error"]["code"], code,
            "{tool} {arguments}: {}",
            refused[0]
        );
    }
    Ok(())
}

/// The folder or group comes from the client's configuration or from the saved
/// default of its folder. Nothing else selects, and every failure is one text.
#[tokio::test]
async fn an_agent_reads_the_configured_scope_or_the_default_of_its_folder() -> Result<()> {
    let fixture = Fixture::with_runtime_topology(true, 3, None, false, false, true)?;
    let _service = fixture.start().await?;
    publish(&fixture, 2, &PAGES).await?;
    let find = json!({"query":"wb_page","kind":"definition"});
    let index = fixture.indexes[2].to_string();
    let group = fixture.projects[2].to_string();
    let folder = fixture.registrations[2].root.clone();
    let named = agent(&fixture, &scope(&index), "search", find.clone()).await?;
    assert_eq!(shown(&named).len(), 3, "{named}");
    for name in [
        "combined2",
        "folder:combined2",
        &group,
        "Fictional Project 2",
    ] {
        let reply = agent(&fixture, &scope(name), "search", find.clone()).await?;
        assert_eq!(reply["result"], named["result"], "{name}");
    }

    let nested = Chosen {
        scope: None,
        workspace: Some(format!("{folder}/svc/deeper")),
    };
    let refused = async |chosen: Chosen| -> Result<()> {
        let reply = agent(&fixture, &chosen, "search", find.clone()).await?;
        assert_eq!(reply, unavailable(), "{:?}", chosen.scope);
        Ok(())
    };
    refused(Chosen::default()).await?;
    refused(nested.clone()).await?;
    let default = ["group", "default", "--workspace", &folder];
    let store = [&default[..], &["--in", &index, "--json"]].concat();
    common::ctl::data(&public(&fixture, &store).await?)?;
    let by_default = agent(&fixture, &nested, "search", find.clone()).await?;
    assert_eq!(by_default["result"], named["result"]);

    // A second root with a withheld default must not change the result.
    let private = &fixture.registrations[1].root;
    let private_index = fixture.indexes[1].to_string();
    common::ctl::data(
        &public(
            &fixture,
            &[
                "group",
                "default",
                "--workspace",
                private,
                "--in",
                &private_index,
                "--json",
            ],
        )
        .await?,
    )?;
    access(&fixture, 1, 1, false, Vec::new()).await?;
    let uri = |path: &str| {
        let path = path
            .trim_start_matches(r"\\?\")
            .replace('\\', "/")
            .replace(' ', "%20");
        format!("file:///{}", path.trim_start_matches('/'))
    };
    let host = host(&fixture).await?;
    let shared_root = uri(&folder);
    let private_root = uri(private);
    let only_shared = rooted_search(&host, &[&shared_root], &find).await?;
    let both = rooted_search(&host, &[&shared_root, &private_root], &find).await?;
    assert_eq!(only_shared["result"], by_default["result"]);
    assert_eq!(both, only_shared);

    // A configured scope that finds nothing never becomes the default.
    for name in [
        "no such folder",
        "",
        "group:combined2",
        "folder:Fictional Project 2",
    ] {
        refused(Chosen {
            scope: Some(name.into()),
            ..nested.clone()
        })
        .await?;
    }
    refused(Chosen {
        scope: None,
        workspace: Some(fixture.registrations[1].root.clone()),
    })
    .await?;
    let clear = [&default[..], &["--clear", "--json"]].concat();
    common::ctl::data(&public(&fixture, &clear).await?)?;
    refused(nested).await?;

    // Without a base, a wrong argument is still named and no folder is.
    let wrong = agent(&fixture, &Chosen::default(), "search", json!({"query":""})).await?;
    assert_eq!(
        wrong["error"],
        json!({"code":"invalid_arguments","retryable":false,
            "message":"argument `query` is missing or not valid. It takes text of 1 to 512 bytes."}),
    );
    Ok(())
}

/// Headers, session names, client names and arguments that claim more than the
/// configured group get no more than the group.
#[tokio::test]
async fn nothing_a_client_says_widens_its_selection() -> Result<()> {
    let fixture = Fixture::with_runtime_topology(true, 3, None, false, false, true)?;
    let _service = fixture.start().await?;
    let host = host(&fixture).await?;
    // Group 1 holds `impl` of folder 0. `wb_probe` is defined in its `api`.
    let group = fixture.projects[1].to_string();
    let probe = json!({"query":"wb_probe"});
    let nothing = agent(&fixture, &scope(&group), "search", probe.clone()).await?;
    assert_eq!(nothing["result"]["output"]["results"], json!([]));
    ensure!(!nothing.to_string().contains("probe.rs"), "{nothing}");

    let index = fixture.indexes[0].to_string();
    for claim in [
        ("authorization", "Bearer 00000000000000000000000000000000"),
        ("cookie", "airk_session=owner"),
        ("mcp-session-id", "owner"),
        ("x-airk-request", "1"),
        ("x-airk-index", index.as_str()),
        ("x-airk-audience", "owner"),
        ("x-airk-response-mode", "full"),
        ("user-agent", "airk-admin"),
    ] {
        let headers = [("x-airk-scope", group.as_str()), claim];
        let (status, reply) = posted(&host, &headers, "search", &probe).await?;
        ensure!(
            !reply.to_string().contains("probe.rs"),
            "{claim:?}: {reply}"
        );
        if status == 200 {
            assert_eq!(content(&reply)?, nothing, "{claim:?}");
        }
    }
    // Two scopes are no choice, and neither is an empty one.
    for headers in [
        vec![
            ("x-airk-scope", group.as_str()),
            ("x-airk-scope", index.as_str()),
        ],
        vec![("x-airk-scope", "")],
    ] {
        let (status, reply) = posted(&host, &headers, "search", &probe).await?;
        ensure!(
            status == 400 || content(&reply)? == unavailable(),
            "{status} {reply}"
        );
        ensure!(!reply.to_string().contains(&index), "{headers:?}: {reply}");
    }

    let mut mcp = http::HttpMcpSession::start_configured(&fixture.control, &group)?;
    mcp.request(
        1,
        "initialize",
        json!({"protocolVersion":"2025-11-25","capabilities":{},
            "clientInfo":{"name":"AIRK Workbench","version":"owner"}}),
    )?;
    mcp.send(json!({"jsonrpc":"2.0","method":"notifications/initialized"}))?;
    let wire = mcp.request(
        2,
        "tools/call",
        json!({"name":"search","arguments":probe,
            "_meta":{"scope":index,"audience":"owner","index_ids":[index]}}),
    )?;
    assert_eq!(content(&wire["result"])?, nothing);

    // An argument that is no argument is refused by its name alone.
    for (name, value) in [
        ("index_ids", json!([index])),
        ("index_set_ids", json!([fixture.projects[0]])),
        ("workspace", json!(fixture.registrations[0].root)),
        ("scope", json!(index)),
        ("audience", json!("owner")),
        ("context", json!({"schema":1})),
        ("base", json!({"kind":"named","name":index})),
    ] {
        let mut asked = probe.clone();
        asked[name] = value;
        let refused = agent(&fixture, &scope(&group), "search", asked).await?;
        assert_eq!(refused["error"]["code"], "invalid_arguments", "{refused}");
        let message = refused["error"]["message"].as_str().context("message")?;
        ensure!(
            message.starts_with(&format!("unknown argument `{name}`.")),
            "{message}"
        );
        ensure!(!refused.to_string().contains(&index), "{refused}");
    }

    // A place outside the group is no place, however it is written.
    for place in [
        "api",
        "combined0:api",
        "combined2:api",
        "combined9:api",
        "API",
        "source2/api",
    ] {
        let mut asked = probe.clone();
        asked["path"] = json!([place]);
        let refused = agent(&fixture, &scope(&group), "search", asked).await?;
        assert_eq!(refused, unavailable(), "{place}");
        let file = json!({"path": format!("{place}/probe.rs")});
        let refused = agent(&fixture, &scope(&group), "read_source", file).await?;
        assert_eq!(refused, unavailable(), "{place}/probe.rs");
    }
    Ok(())
}

/// Register the source root of `folder` a second time, as a folder of its own
/// that nobody made available to agents.
fn register_again(fixture: &Fixture, folder: usize, name: &str) -> Result<()> {
    let base = fixture.owner.path().canonicalize()?;
    let source = PathBuf::from(&fixture.registrations[folder].root);
    let data = base.join(name);
    fs::create_dir(&data)?;
    let namespace = Incarnation::from_bytes([110; 16]);
    airk_store::service::data_scope::bind(&data, &fixture.control, namespace)?;
    let kernel = airk_kernel::Kernel::open_service_collection(&source, Some(data.clone()), name)?;
    kernel.configure_vectors(false)?;
    kernel.index()?;
    let again = airk_kernel::service_projects::registration(&source, &data, name)?;
    let index = IndexId::from_identity(Incarnation::from_bytes([0x71; 16])).to_string();
    let root = SourceRootId::from_identity(Incarnation::from_bytes([0x72; 16])).to_string();
    let binding = again.binding.to_string();
    let mut sql = Connection::open(fixture.control.join("service-1.4.sqlite3"))?;
    let tx = sql.transaction()?;
    tx.execute(
        "INSERT INTO projects(binding,payload,epoch,paused,registered) VALUES(?1,?2,1,1,1)",
        params![binding, serde_json::to_vec(&again)?],
    )?;
    tx.execute(
        "INSERT INTO index_definitions VALUES(?1,?2,?2,?3,?4,'collections-1.4',?5,?5,1,1,0,NULL,0,'complete')",
        params![index, binding, again.root, again.data_root, again.collection],
    )?;
    tx.execute(
        "INSERT INTO index_sources VALUES(?1,?2,?3,1,1)",
        params![root, index, again.root],
    )?;
    tx.commit()?;
    Ok(())
}

const PAYOUTS: [(&str, &str); 2] = [
    ("api/payouts.rs", "pub fn wb_pay() -> i32 { 1 }\n"),
    (
        "api/Cargo.toml",
        "[package]\nname = \"payout-api\"\n\n[dependencies]\nserde = \"1\"\n",
    ),
];
/// `api/vault` is withheld as a subfolder, and folder 1 through its second
/// registration.
const VAULT: [(&str, &str); 2] = [
    ("api/vault/Cargo.toml", "[package]\nname = \"vault-api\"\n"),
    (
        "api/vault/seal.rs",
        "pub fn wb_pay() -> i32 { 2 }\npub fn wb_seal() {}\n",
    ),
];
const EXPORT: [(&str, &str); 2] = [
    ("api/Cargo.toml", "[package]\nname = \"export-api\"\n"),
    (
        "api/seal.rs",
        "pub fn wb_pay() -> i32 { 3 }\npub fn wb_seal() {}\n",
    ),
];
/// Every name of something that is withheld.
const TRACES: [&str; 7] = [
    "vault",
    "wb_seal",
    "seal.rs",
    "combined1",
    "source1",
    "again1",
    "export-api",
];

/// Keep only the kind of each page token and revision.
fn opaque(value: &mut Value) {
    match value {
        Value::String(text) => {
            for kind in ["airk-r1:", "p_", "airk-doc2:"] {
                if text.starts_with(kind) {
                    *text = kind.into();
                }
            }
        }
        Value::Array(items) => items.iter_mut().for_each(opaque),
        Value::Object(fields) => fields.values_mut().for_each(opaque),
        _ => {}
    }
}

/// One service holds a folder that is withheld through its second
/// registration, and a withheld subfolder. The other never had them. An agent
/// gets the same replies, totals, refusals and suggestions from both, except
/// that something is `restricted` and that formats were left out.
#[tokio::test]
async fn withheld_places_leave_no_trace_beside_a_service_without_them() -> Result<()> {
    let started = Instant::now();
    let reached = |stage| {
        common::diagnostic(&format!(
            "agent comparison {stage} at {:.2?}",
            started.elapsed()
        ));
    };
    let withheld = Fixture::with_runtime_topology(true, 4, None, false, false, true)?;
    register_again(&withheld, 1, "again1")?;
    let without = Fixture::with_runtime_topology(true, 4, None, false, false, true)?;
    let ledger: String = std::iter::once("# Ledger\n\n".to_owned())
        .chain((1..=900).map(|line| format!("Entry {line} of the ledger.\n\n")))
        .collect();
    let extra = [
        ("api/vault/ledger.md", ledger.as_str()),
        ("api/vault/other.rs", "pub fn wb_seal() {}\n"),
    ];
    let mut public = vec![
        ("api/common/page_a.rs", PAGES[0].1),
        ("api/common/page_b.rs", PAGES[1].1),
        ("api/common/ledger.md", ledger.as_str()),
        ("api/right/shared.rs", "pub fn right_shared() {}\n"),
    ];
    let modules: Vec<_> = (0..20)
        .map(|n| {
            (
                format!("api/common/module{n:02}/Cargo.toml"),
                format!("[package]\nname = \"public-{n:02}\"\n"),
            )
        })
        .collect();
    public.extend(PAYOUTS);
    public.extend(
        modules
            .iter()
            .map(|(path, text)| (path.as_str(), text.as_str())),
    );
    let private_left = [("api/left/private.rs", "pub fn left_private() {}\n")];
    let other = [
        ("api/status.rs", "pub fn wb_status() {}\n"),
        ("api/left/shared.rs", "pub fn left_shared() {}\n"),
    ];
    let private_right = [("api/right/private.rs", "pub fn right_private() {}\n")];
    // Each service has its own runtime and catalog. Overlap their startup and
    // publication while keeping index and catalog changes in order per service.
    let (_withheld, _without) = tokio::try_join!(
        async {
            let service = withheld.start().await?;
            publish(
                &withheld,
                0,
                &[public.as_slice(), &VAULT, &extra, &private_left].concat(),
            )
            .await?;
            publish(&withheld, 1, &EXPORT).await?;
            publish(&withheld, 3, &[other.as_slice(), &private_right].concat()).await?;
            Result::<_>::Ok(service)
        },
        async {
            let service = without.start().await?;
            publish(&without, 0, &public).await?;
            publish(&without, 3, &other).await?;
            set_rules(
                &without,
                1,
                0,
                &[(0, "api", RuleMode::Subtree), (3, "api", RuleMode::Subtree)],
            )
            .await?;
            Result::<_>::Ok(service)
        },
    )?;
    reached("services published");
    let folder = scope("combined0");
    // Use actual pages issued while the location was visible.
    let search = json!({"query":"wb_seal","kind":"definition","path":["api/vault"],"limit":1});
    let document = json!({"path":"api/vault/ledger.md","max_bytes":16_384});
    let search_token =
        agent(&withheld, &folder, "search", search.clone()).await?["continuation"].clone();
    let document_token =
        agent(&withheld, &folder, "read_source", document.clone()).await?["continuation"].clone();
    ensure!(
        search_token.is_string() && document_token.is_string(),
        "the authorized reads must both page: {search_token}, {document_token}"
    );
    let private_ref = agent(
        &withheld,
        &folder,
        "search",
        json!({"query":"wb_seal","kind":"definition","match":"exact","path":["api/vault"]}),
    )
    .await?["result"]["output"]["results"][0]["ref"]
        .as_str()
        .context("private fixture reference")?
        .to_owned();
    let mut cases = [
        ("search", search.clone()),
        ("map_change", json!({"target":"api/vault/seal.rs","path":["api/vault"]})),
        ("related_code", json!({"target":"api/vault/seal.rs","focus":"callers","path":["api/vault"]})),
        ("search", json!({"query":"wb_seal","repo":["api/vault"],"limit":1})),
        ("search", json!({"query":"wb_page","exclude_path":["api/vault"],"limit":1})),
        ("search", json!({"query":"wb_seal","path":["api/vault"],"match":"exact","type":["code"],"exclude_type":["tests"],"language":["rust"],"ext":[".rs"],"exclude_ext":[".js"],"sort":"path","detail":true,"max_bytes":16_384})),
        ("project_overview", json!({"path":["api/vault"],"focus":"components"})),
        ("project_overview", json!({"at":"api/vault/seal.rs","focus":"components"})),
        ("project_overview", json!({"component":"vault-api","focus":"components"})),
        ("project_overview", json!({"repo":["api/vault"],"focus":"components"})),
        ("project_overview", json!({"exclude_path":["api/vault"],"focus":"components"})),
        ("project_overview", json!({"path":["api/vault"],"focus":"locations","brief":true,"max_bytes":16_384})),
        ("read_source", document.clone()),
        ("read_source", json!({"path":"api/vault/ledger.md","section":"Ledger"})),
        ("read_source", json!({"path":"api/vault/ledger.md","phrase":"Entry 2"})),
        ("read_source", json!({"path":"api/vault/slides.pptx","slide":1})),
        ("read_source", json!({"path":"api/vault/pages.pdf","block":1})),
        ("read_source", json!({"path":"api/vault/layout.docx","table":1})),
        ("read_source", json!({"path":"api/vault/layout.docx","table":1,"row":2})),
        ("read_source", json!({"path":"api/vault/table.xlsx","sheet":"July"})),
        ("read_source", json!({"path":"api/vault/table.xlsx","sheet":"July","row":2})),
        ("read_source", json!({"path":"api/vault/table.xlsx","sheet":"July","range":"A1:B2"})),
        ("read_source", json!({"path":"api/vault/table.xlsx","sheet":"July","column":"Month"})),
        ("read_source", json!({"path":"api/vault/seal.rs","lines":"1:1","detail":true,"max_bytes":16_384})),
    ].map(|(tool, request)| (tool, request, Value::Null));
    for (tool, request, token) in &mut cases {
        *token = match *tool {
            "search" if *request == search => search_token.clone(),
            "read_source" if *request == document => document_token.clone(),
            "read_source" if request["path"] != document["path"] => Value::Null,
            _ => agent(&withheld, &folder, tool, request.clone()).await?["continuation"].clone(),
        };
    }
    access(
        &withheld,
        1,
        0,
        true,
        vec![
            location(&withheld, 0, "api/vault"),
            location(&withheld, 0, "api/left"),
        ],
    )
    .await?;
    access(
        &withheld,
        2,
        3,
        true,
        vec![location(&withheld, 3, "api/right")],
    )
    .await?;

    let group = scope("Fictional Project 0");
    reached("private pages issued and sharing changed");

    // The owner's own read finds the three definitions, so there is something
    // to withhold.
    let owner = json!({"base":{"kind":"named","name":"Fictional Project 0"},
        "operation":{"op":"search","input":{"query":"wb_pay","kind":"definition"}}});
    let owner = serde_json::to_value(found(&withheld, owner).await?)?;
    assert_eq!(shown(&owner).len(), 3, "{owner}");

    let restricted = json!({"reason":"restricted"});
    let mut told = 0;
    for (tool, arguments) in [
        (
            "search",
            json!({"query":"wb_pay","kind":"definition","limit":1}),
        ),
        ("search", json!({"query":"wb_seal"})),
        ("search", json!({"query":"vault"})),
        ("search", json!({"query":"seal.rs","kind":"file"})),
        ("search", json!({"query":"wb_pay","path":["combined1:api"]})),
        ("project_overview", json!({})),
        ("project_overview", json!({"component":"export-api"})),
        ("map_change", json!({"target":"api/vault/seal.rs"})),
        (
            "related_code",
            json!({"target":"api/vault/seal.rs","focus":"callers"}),
        ),
        ("project_overview", json!({"at":"combined1:api"})),
        ("read_source", json!({"path":"api/payouts.rs"})),
        ("read_source", json!({"path":"api/seal.rs"})),
        ("read_source", json!({"path":"combined1:api/seal.rs"})),
        ("read_source", json!({"path":"API/Vault/seal.rs"})),
    ] {
        let label = format!("{tool} {arguments}");
        let (mut here, mut there) = tokio::try_join!(
            agent(&withheld, &group, tool, arguments.clone()),
            agent(&without, &group, tool, arguments.clone()),
        )?;
        let said = here.to_string();
        // Only the words of the call itself may come back.
        let asked = arguments.to_string();
        for trace in TRACES.iter().filter(|trace| !asked.contains(**trace)) {
            ensure!(!said.contains(trace), "{label} tells {trace}: {said}");
        }
        for folder in [1, 2] {
            let id = withheld.indexes[folder].to_string();
            ensure!(!said.contains(&id), "{label} tells folder {folder}: {said}");
        }
        // Where something is withheld, a file of another format may be too, so
        // an agent is always told that some may exist, and never how many. For
        // the same reason the count of requirements is never exact there.
        let formats = [0, 3]
            .map(|index| json!({"index_id":withheld.indexes[index],"reason":"unsupported_format"}));
        let mut hides = false;
        let gaps = here.pointer_mut("/status/coverage_gaps");
        if let Some(gaps) = gaps.and_then(Value::as_array_mut) {
            let before = gaps.len();
            gaps.retain(|gap| *gap != restricted && !formats.contains(gap));
            hides = before > gaps.len();
            told += u32::from(hides);
            if before > 0 && gaps.is_empty() {
                assert_eq!(here["status"]["coverage"], "partial", "{label}");
                here["status"]["coverage"] = json!("complete");
                here["status"]
                    .as_object_mut()
                    .context("status")?
                    .remove("coverage_gaps");
            }
        }
        if here["result"]["op"] == "overview" {
            let sections = here["result"]["output"]["sections"].as_array_mut();
            for section in sections.context("sections")? {
                if hides && section["section"] == "requirements" {
                    assert_eq!(section["total"]["kind"], "at_least", "{label}");
                    section["total"]["kind"] = json!("exact");
                }
            }
        }
        // Tokens are opaque and bound to the service that gave them.
        opaque(&mut here);
        opaque(&mut there);
        assert_eq!(here, there, "{label}");
    }
    ensure!(told > 0, "no reply said that something is withheld");

    reached("group comparisons");
    let single = scope("Fictional Project 1");
    for fixture in [&withheld, &without] {
        set_rules(fixture, 12, 1, &[(0, "api", RuleMode::Subtree)]).await?;
    }
    let page_search = json!({"query":"wb_page","kind":"definition","limit":1,"max_bytes":16_384});
    let page_overview = json!({"focus":"components","max_bytes":16_384});
    let page_read = json!({"path":"api/common/ledger.md","max_bytes":16_384});
    let wrong_search =
        agent(&without, &single, "search", page_search.clone()).await?["continuation"].clone();
    let wrong_read =
        agent(&without, &single, "read_source", page_read.clone()).await?["continuation"].clone();
    ensure!(
        wrong_search.is_string() && wrong_read.is_string(),
        "the public search and document must page"
    );
    // The one-member group checks every selector. Add a matching cursor only
    // when the fixture issued that page. The executor may obtain the starting
    // offset first, but superseded reports a binding refusal only after the
    // place has survived the worker's refusal. The two-member group repeats
    // the paged path and checks both withholding directions below.
    for (chosen, inputs) in [(&single, cases.as_slice()), (&group, &cases[..1])] {
        for (tool, request, matching) in inputs {
            let wrong = if *tool == "read_source" {
                &wrong_read
            } else {
                &wrong_search
            };
            let cursors = [matching, wrong]
                .into_iter()
                .filter(|token| token.is_string() && request.get("lines").is_none());
            for cursor in std::iter::once(None).chain(cursors.map(Some)) {
                let mut arguments = request.clone();
                if let Some(token) = cursor {
                    arguments["continuation"] = token.clone();
                }
                let (here, there) = tokio::try_join!(
                    piped(&withheld, chosen, tool, &arguments),
                    piped(&without, chosen, tool, &arguments),
                )?;
                let label = format!("{tool} {request}, with token: {}", cursor.is_some());
                assert_eq!(here, there, "{label}");
                assert_eq!(content(&here)?, unavailable(), "{label}: {here}");
            }
        }
    }

    reached("selector comparisons");
    // Each service resumes its own first page of the same public request.
    for fixture in [&withheld, &without] {
        set_rules(fixture, 13, 1, &[(0, "api/common", RuleMode::Subtree)]).await?;
    }
    for (tool, arguments) in [
        ("search", page_search),
        ("project_overview", page_overview),
        ("read_source", page_read),
    ] {
        let page_two = async |fixture: &Fixture| -> Result<Value> {
            let first = agent(fixture, &single, tool, arguments.clone()).await?;
            ensure!(
                first["continuation"].is_string(),
                "{tool} did not page: {first}"
            );
            let mut next = arguments.clone();
            next["continuation"] = first["continuation"].clone();
            let mut reply = piped(fixture, &single, tool, &next).await?;
            let mut body = content(&reply)?;
            assert_eq!(reply["isError"], false, "{tool}: {body}");
            assert_ne!(body["result"], first["result"], "{tool} repeated page one");
            let status = body["status"].as_object_mut().context("status")?;
            let coarse_format_gap = json!({
                "index_id":fixture.indexes[0],
                "reason":"unsupported_format",
            });
            if status.get("coverage_gaps") == Some(&json!([coarse_format_gap])) {
                assert_eq!(status["coverage"], "partial");
                status.remove("coverage_gaps");
                status.insert("coverage".into(), json!("complete"));
            }
            opaque(&mut body);
            reply["content"][0]["text"] = json!(body.to_string());
            reply["structuredContent"] = body;
            Ok(reply)
        };
        let (here, there) = tokio::try_join!(page_two(&withheld), page_two(&without))?;
        assert_eq!(here, there, "{tool} page two");
    }

    // Each member can withhold a place that the other member offers.
    for (path, name) in [("api/left", "left_shared"), ("api/right", "right_shared")] {
        let query = json!({"query":name,"kind":"definition","path":[path]});
        let (mut here, mut there) = tokio::try_join!(
            agent(&withheld, &group, "search", query.clone()),
            agent(&without, &group, "search", query),
        )?;
        assert_eq!(shown(&here), [format!("{path}/shared.rs")]);
        let status = here["status"].as_object_mut().context("status")?;
        if let Some(gaps) = status
            .get_mut("coverage_gaps")
            .and_then(Value::as_array_mut)
        {
            gaps.retain(|gap| {
                gap != &json!({"reason":"restricted"}) && gap["reason"] != "unsupported_format"
            });
            if gaps.is_empty() {
                status.remove("coverage_gaps");
                status.insert("coverage".into(), json!("complete"));
            }
        }
        opaque(&mut here);
        opaque(&mut there);
        assert_eq!(here, there, "{path}");
    }

    reached("second pages and both directions");

    let private = json!({"ref":private_ref});
    let (withheld_ref, absent_ref) = tokio::try_join!(
        piped(&withheld, &folder, "read_source", &private),
        piped(&without, &folder, "read_source", &private),
    )?;
    assert_eq!(withheld_ref, absent_ref);
    assert_eq!(content(&absent_ref)?, unavailable());

    let found = agent(
        &without,
        &folder,
        "search",
        json!({"query":"wb_page","kind":"definition","sort":"path","path":["api/common"],"limit":1}),
    )
    .await?;
    let page = &found["result"]["output"]["results"][0];
    assert_eq!(page["path"], "api/common/page_a.rs");
    let removed = page["ref"].as_str().context("reference to remove")?;
    // Leave the private fixture publication in place. Reopening must still
    // refuse after the underlying file disappears.
    fs::remove_file(Path::new(&without.registrations[0].root).join("api/common/page_a.rs"))?;
    let removed_ref = piped(&without, &folder, "read_source", &json!({"ref":removed})).await?;
    assert_eq!(removed_ref, absent_ref);
    // The folder, its second registration and an unknown name are one refusal.
    for name in [
        withheld.indexes[1].to_string(),
        "combined1".into(),
        "again1".into(),
        "nowhere".into(),
    ] {
        let find = json!({"query":"wb_pay"});
        let refused = agent(&withheld, &scope(&name), "search", find).await?;
        assert_eq!(refused, unavailable(), "{name}");
    }
    Ok(())
}

/// The same scope has an answering folder and a worker that cannot start.
#[tokio::test]
async fn a_place_in_a_silent_agent_member_is_unavailable() -> Result<()> {
    let fixture = Fixture::with_runtime_topology(true, 3, None, false, false, true)?;
    let binding = fixture.registrations[2].binding.to_string();
    let engine = airk_cli::runtime_pair::engine_identity_at(&fixture.candidate)?;
    let namespace = ServiceRegistry::open_saved(&fixture.control)?.incarnation()?;
    {
        let mut registry = ServiceRegistry::open(&fixture.control, namespace)?;
        for attempt in 1..=3 {
            registry.recovery_failed(&binding, engine, attempt)?;
        }
    }
    let _service = fixture.start().await?;
    let ledger: String = (1..=900)
        .map(|n| format!("Entry {n} in the public ledger.\n\n"))
        .collect();
    publish(
        &fixture,
        0,
        &[PAGES.as_slice(), &[("api/ledger.md", ledger.as_str())]].concat(),
    )
    .await?;
    set_rules(
        &fixture,
        1,
        2,
        &[(0, "api", RuleMode::Subtree), (2, "", RuleMode::Subtree)],
    )
    .await?;
    access(&fixture, 2, 2, true, vec![location(&fixture, 2, "private")]).await?;

    let alive = scope("combined0");
    let group = scope("Fictional Project 2");
    let search = json!({"query":"wb_page","kind":"definition","limit":1});
    let read = json!({"path":"api/ledger.md","max_bytes":16_384});
    let search_token =
        agent(&fixture, &alive, "search", search.clone()).await?["continuation"].clone();
    let read_token = agent(&fixture, &alive, "read_source", read).await?["continuation"].clone();
    ensure!(
        search_token.is_string() && read_token.is_string(),
        "both controls must issue pages"
    );
    let partial = agent(&fixture, &group, "search", search).await?;
    assert_eq!(partial["status"]["coverage"], "partial");
    let silent = json!({"reason":"member_unavailable","index_id":fixture.indexes[2]});
    assert!(
        partial["status"]["coverage_gaps"]
            .as_array()
            .is_some_and(|gaps| gaps.contains(&silent)),
        "{partial}",
    );
    ensure!(
        !shown(&partial).is_empty(),
        "the answering folder should still contribute"
    );

    let absent = json!({"query":"wb_page","path":["absent"]});
    assert_eq!(
        agent(&fixture, &group, "search", absent).await?,
        unavailable()
    );

    let visible =
        json!({"query":"wb_page","kind":"definition","path":["combined0:api"],"sort":"path"});
    let answer = agent(&fixture, &group, "search", visible).await?;
    assert_eq!(shown(&answer), ["api/page_a.rs", "api/page_b.rs"]);
    let members = answer["status"]["members"].as_array().context("members")?;
    assert_eq!(members.len(), 1, "{answer}");
    assert_eq!(
        members[0]["index_id"],
        json!(fixture.indexes[0]),
        "{answer}"
    );
    assert!(
        !answer["status"]["coverage_gaps"]
            .as_array()
            .is_some_and(|gaps| gaps.contains(&silent)),
        "{answer}",
    );

    for (tool, body) in [
        ("map_change", json!({})),
        ("related_code", json!({"focus":"callers"})),
    ] {
        for continuation in [None, Some(&search_token)] {
            let mut expected = None;
            for target in ["Cargo.toml", "private/policy.rs", "absent/policy.rs"] {
                let mut request = body.clone();
                request["target"] = json!(target);
                if let Some(token) = continuation {
                    request["continuation"] = token.clone();
                }
                let reply = piped(&fixture, &group, tool, &request).await?;
                assert_eq!(content(&reply)?, unavailable(), "{tool} {target}");
                assert_eq!(&reply, expected.get_or_insert_with(|| reply.clone()));
            }
        }
    }

    // These are well-formed references to the fixture's silent member.
    let mut expected = None;
    for path in ["private/policy.rs", "absent/policy.rs"] {
        let citation = airk_core::evidence_reference::EvidenceReference {
            at: location(&fixture, 2, path),
            content_hash: airk_core::identity::Sha256Digest::from_bytes([7; 32]),
            location: airk_core::DocumentLocation::Lines { start: 1, end: 1 },
            cells: None,
        };
        let reference = citation.token().context("fixture citation reference")?;
        let reply = piped(&fixture, &group, "read_source", &json!({"ref":reference})).await?;
        assert_eq!(content(&reply)?, unavailable(), "{path}");
        assert_eq!(&reply, expected.get_or_insert_with(|| reply.clone()));
    }

    let only_silent = scope(fixture.indexes[2]);
    for (tool, mut arguments) in [
        ("search", json!({"query":"wb_probe"})),
        ("project_overview", json!({"focus":"locations"})),
    ] {
        let partial = agent(&fixture, &only_silent, tool, arguments.clone()).await?;
        assert_eq!(
            partial["status"]["coverage"], "partial",
            "{tool}: {partial}"
        );
        assert!(
            partial["status"]["coverage_gaps"]
                .as_array()
                .is_some_and(|gaps| gaps.contains(&silent)),
            "{tool}: {partial}",
        );

        arguments["continuation"] = search_token.clone();
        let result = agent(&fixture, &group, tool, arguments).await?;
        assert_eq!(
            result["error"]["code"], "stale_continuation",
            "{tool}: {result}"
        );
    }

    for (tool, field) in [
        ("search", "path"),
        ("search", "repo"),
        ("search", "exclude_path"),
        ("project_overview", "path"),
        ("project_overview", "repo"),
        ("project_overview", "exclude_path"),
        ("project_overview", "at"),
        ("read_source", "path"),
    ] {
        let token = if tool == "read_source" {
            &read_token
        } else {
            &search_token
        };
        for cursor in [None, Some(token)] {
            let mut expected = None;
            for place in ["combined2:private", "combined2:absent", "combined2:api"] {
                let mut arguments = if tool == "search" {
                    json!({"query":"wb_probe"})
                } else {
                    json!({})
                };
                arguments[field] = if tool == "read_source" {
                    json!(format!("{place}/policy.md"))
                } else if field == "at" {
                    json!(place)
                } else {
                    json!([place])
                };
                if let Some(cursor) = cursor {
                    arguments["continuation"] = cursor.clone();
                }
                let result = piped(&fixture, &group, tool, &arguments)
                    .await
                    .with_context(|| format!("{tool} {field} at {place}"))?;
                assert_eq!(
                    content(&result)?,
                    unavailable(),
                    "{tool} {field} at {place}"
                );
                if let Some(expected) = &expected {
                    assert_eq!(&result, expected, "{tool} {field} at {place}");
                } else {
                    expected = Some(result);
                }
            }
        }
    }
    Ok(())
}

/// A client whose scope is a whole folder is shown all of it. A client whose
/// scope is a group in that folder is shown the group's part of the same
/// publication.
#[tokio::test]
async fn an_overview_of_a_whole_folder_shows_what_its_group_leaves_out() -> Result<()> {
    let fixture = Fixture::with_runtime_topology(true, 3, None, false, false, true)?;
    let _service = fixture.start().await?;
    let ledger = "[package]\nname = \"ledger\"\n";
    let files = [&PAYOUTS[..], &[("impl/ledger/Cargo.toml", ledger)]].concat();
    publish(&fixture, 0, &files).await?;
    let index = fixture.indexes[0];
    let read = |id: u64, name: &str| -> Result<Value> {
        let mut client = McpSession::start_configured(&fixture, name)?;
        let reply = client.call_mcp(id, "project_overview", json!({"focus":"components"}))?;
        content(&reply["result"])
    };
    let whole = read(5, &index.to_string())?;
    let group = read(6, "Fictional Project 1")?;
    let members = |reply: &Value| -> Result<Vec<(Value, Value)>> {
        let members = reply["status"]["members"].as_array().context("members")?;
        Ok(members
            .iter()
            .map(|member| (member["index_id"].clone(), member["revision"].clone()))
            .collect())
    };
    let folder = members(&whole)?;
    ensure!(
        matches!(&folder[..], [(id, revision)] if *id == json!(index) && revision.is_string()),
        "{whole}"
    );
    assert_eq!(members(&group)?, folder);
    let packages = |reply: &Value| -> Result<Vec<(String, String)>> {
        let claims = &reply["result"]["output"]["claims"];
        let mut found: Vec<_> = claims
            .as_array()
            .context("claims")?
            .iter()
            .filter(|claim| claim["statement"]["value"] == "cargo package")
            .filter_map(|claim| {
                let subject = &claim["subject"];
                let path = subject["at"]["path"].as_str()?;
                Some((path.to_owned(), subject["name"].as_str()?.to_owned()))
            })
            .collect();
        found.sort();
        Ok(found)
    };
    let pair = |path: &str, name: &str| (path.to_owned(), name.to_owned());
    assert_eq!(
        packages(&whole)?,
        [pair("api", "payout-api"), pair("impl/ledger", "ledger")]
    );
    assert_eq!(packages(&group)?, [pair("impl/ledger", "ledger")]);
    for outside in ["payout-api", "api/"] {
        ensure!(whole.to_string().contains(outside), "{whole}");
        ensure!(!group.to_string().contains(outside), "{group}");
    }
    Ok(())
}

/// A folder inside another one is withheld through both.
#[tokio::test]
async fn a_withheld_folder_is_withheld_through_the_folder_around_it() -> Result<()> {
    let fixture = Fixture::with_runtime_topology(true, 3, None, false, false, true)?;
    let _service = fixture.start().await?;
    publish(
        &fixture,
        0,
        &[("source2/vault.rs", "pub fn wb_seal() {}\n")],
    )
    .await?;
    let outer = scope(fixture.indexes[0]);
    let find = json!({"query":"wb_seal","kind":"definition"});
    let before = agent(&fixture, &outer, "search", find.clone()).await?;
    assert_eq!(shown(&before), ["source2/vault.rs"], "{before}");
    access(&fixture, 1, 2, false, Vec::new()).await?;
    let after = agent(&fixture, &outer, "search", find).await?;
    assert_eq!(after["result"]["output"]["results"], json!([]));
    ensure!(!after.to_string().contains("vault"), "{after}");
    let path = json!({"path":"source2/vault.rs"});
    let read = agent(&fixture, &outer, "read_source", path).await?;
    assert_eq!(read, unavailable());
    Ok(())
}

/// Equal requests must keep their result, filter notice and page token when a
/// human expression replaces the ordinary fields on the real MCP transport.
#[tokio::test]
async fn a_search_expression_keeps_mcp_pages_and_access() -> Result<()> {
    let fixture = Fixture::with_runtime_topology(true, 3, None, false, false, true)?;
    let _service = fixture.start().await?;
    let files = [
        &PAGES[..],
        &[("tests/page_hidden.rs", "pub fn wb_page() -> i32 { 4 }\n")],
    ]
    .concat();
    publish(&fixture, 2, &files).await?;
    wait_at_rest(&fixture, 2, "unwatched").await?;

    let name = fixture.indexes[2].to_string();
    let mut mcp = McpSession::start_configured(&fixture, &name)?;
    let mut id = 10;
    let mut call = |arguments: &Value| -> Result<Value> {
        id += 1;
        content(&mcp.call_mcp(id, "search", arguments.clone())?["result"])
    };
    let mut fields = json!({
        "query":"wb_page", "kind":"definition", "exclude_type":["tests"], "sort":"path", "limit":1
    });
    let mut expr = json!({
        "expr":"wb_page kind:definition NOT type:tests", "sort":"path", "limit":1
    });
    let first = call(&fields)?;
    let first_expr = call(&expr)?;
    assert_eq!(first, first_expr);
    assert_eq!(shown(&first), ["api/page_a.rs"]);
    let output = &first["result"]["output"];
    assert_eq!(output["total"], json!({"kind":"exact","count":3}));
    assert_eq!(
        output["filtered"],
        json!({"hid_every_match":false,"hidden":["tests"]})
    );
    assert_eq!(
        output["results"][0]["citation"]["location"],
        json!({"Lines":{"start":1,"end":1}})
    );

    let token = first_expr["continuation"]
        .as_str()
        .context("first page token")?;
    fields["continuation"] = json!(token);
    let second = call(&fields)?;
    expr["continuation"] = json!(token);
    assert_eq!(call(&expr)?, second);
    assert_eq!(shown(&second), ["api/page_b.rs"]);
    assert_ne!(first["continuation"], second["continuation"]);

    let bad = json!({"expr":"'private-é' not type:tests"});
    let correction = json!({"error":{
        "code":"invalid_arguments",
        "message":"Bytes [13, 16): Use uppercase NOT to exclude a category or file extension.",
        "retryable":false
    }});
    assert_eq!(call(&bad)?, correction);

    let mut step = 0;
    switch(&fixture, &mut step, false).await?;
    assert_eq!(call(&fields)?, unavailable());
    assert_eq!(call(&expr)?, unavailable());
    assert_eq!(call(&bad)?, correction);
    Ok(())
}

/// Turn folder 2 on or off for agents, which `step` counts.
async fn switch(fixture: &Fixture, step: &mut u8, enabled: bool) -> Result<()> {
    let mut revision = CatalogRevision::INITIAL;
    for _ in 0..*step {
        revision = revision.next()?;
    }
    *step += 1;
    let operation = CatalogOperation::SetAgentAvailability {
        id: fixture.indexes[2],
        expected_revision: Some(revision),
        enabled,
        exclusions: Vec::new(),
    };
    apply(fixture, *step, operation).await
}

/// A save on another folder must end this already-started evidence response.
#[tokio::test]
async fn http_evidence_beside_a_save_cannot_deliver_the_old_result() -> Result<()> {
    use airk_core::catalog_management::{CatalogEntity, CatalogItem, CatalogOperation};

    let fixture = Fixture::with_runtime_topology(true, 3, None, false, false, true)?;
    let gate = Gate::new(&fixture)?;
    let _service = fixture.start_with_env(&[gate.env()?]).await?;
    publish(&fixture, 2, &PAGES).await?;
    let mut mcp =
        http::HttpMcpSession::start_configured(&fixture.control, &fixture.indexes[2].to_string())?;
    mcp.send(json!({
        "jsonrpc":"2.0","id":1,"method":"initialize",
        "params":{"protocolVersion":"2025-11-25","capabilities":{},
            "clientInfo":{"name":"airk-save-trial","version":"1"}}
    }))?;
    assert!(mcp.receive(1)?["result"].is_object());
    mcp.send(json!({"jsonrpc":"2.0","method":"notifications/initialized"}))?;
    let mcp = std::sync::Arc::new(std::sync::Mutex::new(mcp));
    let search = |id| {
        json!({
            "jsonrpc":"2.0","id":id,"method":"tools/call",
            "params":{"name":"search","arguments":{"query":"wb_page","limit":1}}
        })
    };
    let detail = |id| ControlMethod::CatalogDetail {
        entity: CatalogEntity::Index { id },
        expected_catalog_revision: None,
    };
    let (mut cut, mut refused) = (0, 0);
    for step in 0..40u8 {
        let id = i64::from(step) + 2;
        let peer = mcp.clone();
        let request = search(id);
        let response =
            crate::common::registry::request(&fixture.control, detail(fixture.indexes[1])).await?;
        let ControlResponse::CatalogDetail { detail, .. } = response else {
            anyhow::bail!("other folder detail unavailable");
        };
        let Some(CatalogItem::Index(index)) = detail.item else {
            anyhow::bail!("other folder unavailable");
        };
        let result = gate
            .across(
                async move {
                    tokio::task::spawn_blocking(move || -> Result<Option<Value>> {
                        let mut peer = peer.lock().unwrap();
                        peer.fresh_tcp()?;
                        match peer.send(request) {
                            Ok(()) => Ok(Some(peer.receive(id)?)),
                            Err(error) if error.downcast_ref::<http::HttpRefused>().is_some() => {
                                Ok(Some(
                                    error
                                        .downcast_ref::<http::HttpRefused>()
                                        .unwrap()
                                        .body
                                        .clone(),
                                ))
                            }
                            Err(error) => {
                                let text = format!("{error:#}");
                                ensure!(
                                    text.contains("unexpected EOF")
                                        || text.contains("connection closed")
                                        || text.contains("message completed"),
                                    "{text}"
                                );
                                Ok(None)
                            }
                        }
                    })
                    .await?
                },
                apply(
                    &fixture,
                    step + 1,
                    CatalogOperation::RenameIndex {
                        id: index.id,
                        expected_definition_revision: index.definition_revision,
                        name: format!("Changed fixture {step}"),
                    },
                ),
            )
            .await?;
        if let Some(reply) = result {
            assert_eq!(reply["id"], id);
            let code = reply
                .pointer("/error/data/code")
                .or_else(|| reply.pointer("/result/structuredContent/error/code"));
            assert!(
                matches!(
                    code.and_then(Value::as_str),
                    Some("catalog_admission_pending" | "read_interrupted")
                ),
                "{reply}"
            );
            refused += 1;
        } else {
            cut += 1;
        }
    }
    eprintln!("40 HTTP reads overlapping a real rename: {cut} cut, {refused} complete advisories");
    let final_read = async {
        tokio::task::spawn_blocking(move || -> Result<Value> {
            let mut peer = mcp.lock().unwrap();
            peer.fresh_tcp()?;
            peer.send(search(42))?;
            peer.receive(42)
        })
        .await?
    };
    assert_eq!(gate.through(final_read).await?["result"]["isError"], false);
    Ok(())
}

/// Access that ends between the check and the first byte, or between two pages,
/// leaves only the fixed refusal.
#[tokio::test]
async fn lost_access_ends_a_waiting_reply_and_every_later_page() -> Result<()> {
    let fixture = Fixture::with_runtime_topology(true, 3, None, false, false, true)?;
    let gate = Gate::new(&fixture)?;
    let _service = fixture.start_with_env(&[gate.env()?]).await?;
    publish(&fixture, 2, &PAGES).await?;
    let host = host(&fixture).await?;
    let folder = scope(fixture.indexes[2]);
    let name = fixture.indexes[2].to_string();
    let find = json!({"query":"wb_page","kind":"definition","limit":1});
    let mut step = 0;
    for (tool, arguments) in [
        ("search", find.clone()),
        ("read_source", json!({"path":"api/page_a.rs"})),
        ("project_overview", json!({"focus":"locations"})),
    ] {
        let call = || agent(&fixture, &folder, tool, arguments.clone());
        let whole = gate.through(call()).await?;
        ensure!(whole.get("error").is_none(), "{tool}: {whole}");
        let lost = gate
            .across(call(), switch(&fixture, &mut step, false))
            .await?;
        assert_eq!(lost, unavailable(), "{tool}");
        switch(&fixture, &mut step, true).await?;
        // Over HTTP the reply is refused, or the connection ends without it.
        let headers = [("x-airk-scope", name.as_str())];
        let wire = async {
            Ok(match posted(&host, &headers, tool, &arguments).await {
                Ok((_, body)) => body,
                Err(_) => Value::Null,
            })
        };
        let lost = gate
            .across(wire, switch(&fixture, &mut step, false))
            .await?;
        ensure!(
            lost.is_null() || content(&lost)? == unavailable(),
            "{tool}: {lost}"
        );
        switch(&fixture, &mut step, true).await?;
    }

    let first = gate
        .through(agent(&fixture, &folder, "search", find.clone()))
        .await?;
    let mut next = find;
    next["continuation"] = first["continuation"].clone();
    ensure!(next["continuation"].is_string(), "{first}");
    switch(&fixture, &mut step, false).await?;
    let refused = agent(&fixture, &folder, "search", next.clone()).await?;
    assert_eq!(refused, unavailable());
    switch(&fixture, &mut step, true).await?;
    // The token belongs to the access that it was given under.
    let stale = gate
        .through(agent(&fixture, &folder, "search", next))
        .await?;
    assert_eq!(stale["error"]["code"], "stale_continuation", "{stale}");
    Ok(())
}
