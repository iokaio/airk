// SPDX-License-Identifier: Apache-2.0
//! The counts of agent calls (Decision 191) in a running service: every agent
//! transport counts, the owner's own reads do not, and the counts survive a
//! stop and end with the stored index.
//!
//! Group 0 holds a part of folders 0 and 1, and group 2 holds folder 2 whole.
use super::{
    super::{
        permanent_trim::{apply_policy, policy_draft, purge_retained_index},
        *,
    },
    agent_tools::{called, host, piped, posted, scope},
    evidence_scenarios::{PAGES, found, publish},
};
use airk_core::{catalog_source_draft::SourceMutationSelection, native_admin::NativeAdminAssembly};
use std::collections::BTreeMap;

const BOTH: &str = "Fictional Project 0";
const ONE: &str = "Fictional Project 2";

/// The page's read over the editor's private Admin session.
async fn usage(fixture: &Fixture) -> Result<Value> {
    let ask = |method| crate::common::registry::request(&fixture.control, method);
    let deadline_ns = airk_process::monotonic::now_ns()? + 60_000_000_000;
    let ControlResponse::AdminNativeOpened { session, .. } =
        ask(ControlMethod::AdminNativeOpen { deadline_ns }).await?
    else {
        anyhow::bail!("no native Admin session");
    };
    let request_id = Incarnation::from_bytes([0x91; 16]);
    let mut response = ask(ControlMethod::AdminNativeCall {
        session: session.clone(),
        request_id,
        operation: "usage.read".into(),
        body: serde_json::value::RawValue::from_string("{}".into())?,
        deadline_ns,
    })
    .await?;
    let mut assembly = NativeAdminAssembly::default();
    let reply: Value = loop {
        let ControlResponse::AdminNativeChunk { chunk } = response else {
            anyhow::bail!("refused: {}", serde_json::to_string(&response)?);
        };
        let offset = chunk.validate()?;
        if let Some(reply) = assembly.push(&chunk)? {
            break reply;
        }
        response = ask(ControlMethod::AdminNativeRead {
            session: session.clone(),
            request_id,
            offset,
        })
        .await?;
    };
    ask(ControlMethod::AdminNativeClose { session }).await?;
    ensure!(reply["ok"] == true, "{reply}");
    let usage = reply["result"].clone();
    // Nothing that a call said, asked or got back has a place in it.
    let text = usage.to_string();
    for word in ["wb_page", "absent", "api/", "Fictional"] {
        ensure!(!text.contains(word), "{word}: {text}");
    }
    Ok(usage)
}

/// Read the same result through Usage's signed-in browser route and shell.
async fn browser_usage(fixture: &Fixture) -> Result<Value> {
    use bytes::Bytes;
    use http_body_util::{BodyExt, Full};
    use hyper::{Request, header};

    let ControlResponse::HttpEndpoint {
        endpoint: Some(endpoint),
        ..
    } = crate::common::registry::request(&fixture.control, ControlMethod::HttpEndpoint).await?
    else {
        anyhow::bail!("no browser listener for Usage");
    };
    let host = format!("127.0.0.1:{}", endpoint.url.port());
    let (mut browser, driver, cookie) =
        open_admin_browser(&fixture.control, &endpoint, "/admin/manage/usage").await?;
    let answer = browser
        .send_request(
            Request::post("/admin/api/v1/call/usage.read")
                .header(header::HOST, &host)
                .header(header::ORIGIN, format!("http://{host}"))
                .header(header::COOKIE, cookie)
                .header("sec-fetch-site", "same-origin")
                .header("x-airk-request", "1")
                .header(header::CONTENT_TYPE, "application/json")
                .body(Full::new(Bytes::from_static(b"{}")))?,
        )
        .await?;
    let status = answer.status();
    let reply: Value = serde_json::from_slice(&answer.into_body().collect().await?.to_bytes())?;
    drop(browser);
    driver.abort();
    assert_eq!(status, 200, "{reply}");
    assert_eq!(reply["operation"], "usage.read");
    assert_eq!(reply["ok"], true);
    Ok(reply["result"].clone())
}

type Rows = BTreeMap<(String, String, Option<usize>), (u64, u64)>;

/// `(agent, tool, folder)` with its calls and failed calls in the last 7 days.
fn rows(fixture: &Fixture, usage: &Value) -> Result<Rows> {
    let mut rows = Rows::new();
    let word = |value: &Value| value.as_str().unwrap_or_default().to_owned();
    for row in usage["periods"][0]["rows"].as_array().context("rows")? {
        let folder = match row["of"]["index_id"].as_str() {
            None => None,
            Some(id) => fixture.indexes.iter().position(|own| own.to_string() == id),
        };
        ensure!(folder.is_some() == (row["of"]["kind"] == "folder"), "{row}");
        let count = |name: &str| row[name].as_u64().context("a count");
        rows.insert(
            (word(&row["agent"]), word(&row["tool"]), folder),
            (count("calls")?, count("failed")?),
        );
    }
    Ok(rows)
}

fn row(agent: &str, tool: &str, folder: Option<usize>) -> (String, String, Option<usize>) {
    (agent.into(), tool.into(), folder)
}

#[tokio::test]
async fn agent_calls_are_counted_for_the_owner_until_the_index_is_purged() -> Result<()> {
    let fixture = Fixture::with_runtime_topology(true, 3, None, false, false, true)?;
    let service = fixture.start().await?;
    publish(&fixture, 2, &PAGES).await?;
    publish(&fixture, 1, &[("api/only_one.rs", "pub fn wb_one() {}\n")]).await?;
    let first = usage(&fixture).await?;
    assert_eq!(rows(&fixture, &first)?, Rows::new(), "{first}");
    assert_eq!(first["incomplete"], Value::Null);
    assert_eq!(
        first["tools"],
        json!([
            "project_overview",
            "search",
            "read_source",
            "map_change",
            "related_code",
            "airk_help"
        ])
    );
    assert_eq!(browser_usage(&fixture).await?, first);

    let query = json!({"query":"wb_page"});
    // The pipe and the command line are one agent, a program with a known name
    // another, and the plain JSON route has none.
    let reply = piped(&fixture, &scope(BOTH), "search", &query).await?;
    assert_eq!(reply["isError"], false, "{reply}");
    // Both folders of the group are asked for the file, and one has it.
    let only = json!({"path":"api/only_one.rs"});
    let reply = piped(&fixture, &scope(BOTH), "read_source", &only).await?;
    assert_eq!(reply["isError"], false, "{reply}");
    called(&fixture, ONE, "search", &query).await?;
    let transport = || http::HttpMcpSession::start_configured(&fixture.control, ONE);
    let mut codex = McpSession::start_as(&fixture, transport()?, "codex-mcp-client")?;
    let mut test = McpSession::start_as(&fixture, transport()?, "airk-connection-test")?;
    codex.call_mcp(10, "search", query.clone())?;
    codex.call_mcp(11, "airk_help", json!({}))?;
    test.call_mcp(10, "project_overview", json!({"brief":true}))?;
    let host = host(&fixture).await?;
    posted(&host, &[("x-airk-scope", ONE)], "search", &query).await?;
    // Refused after the arguments were accepted: counted and failed.
    let absent = json!({"path":"api/absent.rs"});
    let refused = piped(&fixture, &scope(ONE), "read_source", &absent).await?;
    assert_eq!(refused["isError"], true);
    let nowhere = piped(&fixture, &scope("No such group"), "search", &query).await?;
    assert_eq!(nowhere["isError"], true);

    // None of these is a counted call of an agent: no valid arguments, no tool
    // of an agent, and the owner's own reads.
    for (tool, arguments) in [
        ("search", json!({"query":"wb_page","limit":0})),
        ("search", json!({"question":"wb_page"})),
        ("airk_help", json!({"index":"x"})),
        ("usage.read", json!({})),
        ("usage_read", json!({})),
        ("agent_usage", json!({})),
    ] {
        let refused = piped(&fixture, &scope(ONE), tool, &arguments).await?;
        assert_eq!(refused["isError"], true, "{tool} {arguments}: {refused}");
        let command = called(&fixture, ONE, tool, &arguments).await?;
        assert!(command["error"]["code"].is_string(), "{tool}: {command}");
        let (_, wire) = posted(&host, &[("x-airk-scope", ONE)], tool, &arguments).await?;
        assert!(wire.get("periods").is_none(), "{tool}: {wire}");
        let wire = codex.request(30, "tools/call", json!({"name":tool,"arguments":arguments}))?;
        assert!(!wire.to_string().contains("periods"), "{tool}: {wire}");
    }
    for name in ["usage_read", "agent_usage", "usage"] {
        for method in [json!(name), json!({name:{}})] {
            assert!(serde_json::from_value::<ControlMethod>(method).is_err());
        }
    }
    found(
        &fixture,
        json!({"base":{"kind":"named","name":ONE},"operation":{"op":"search","input":{
            "query":"wb_page"}}}),
    )
    .await?;
    let folder = fixture.indexes[2].to_string();
    let line = ["search", "wb_page", "--in", folder.as_str(), "--json"];
    ensure!(public(&fixture, &line).await?.status.success());

    let expected: Rows = [
        // Two folders and one call.
        (row("cli", "search", Some(0)), (1, 0)),
        (row("cli", "search", Some(1)), (1, 0)),
        (row("cli", "search", Some(2)), (1, 0)),
        (row("cli", "search", None), (3, 1)),
        (row("cli", "read_source", Some(1)), (1, 0)),
        (row("cli", "read_source", Some(2)), (1, 1)),
        (row("cli", "read_source", None), (2, 1)),
        (row("codex", "search", Some(2)), (1, 0)),
        (row("codex", "search", None), (1, 0)),
        (row("codex", "airk_help", None), (1, 0)),
        (row("connection_test", "project_overview", Some(2)), (1, 0)),
        (row("connection_test", "project_overview", None), (1, 0)),
        (row("unknown", "search", Some(2)), (1, 0)),
        (row("unknown", "search", None), (1, 0)),
    ]
    .into();
    let counted = usage(&fixture).await?;
    assert_eq!(rows(&fixture, &counted)?, expected, "{counted}");
    assert_eq!(counted["periods"][0]["rows"], counted["periods"][1]["rows"]);
    assert_eq!(browser_usage(&fixture).await?, counted);

    // A call that no save has seen is saved when the service stops.
    piped(&fixture, &scope(ONE), "search", &query).await?;
    drop((codex, test));
    let stopping =
        crate::common::registry::request(&fixture.control, ControlMethod::Shutdown).await?;
    ensure!(matches!(stopping, ControlResponse::Stopping));
    wait_for_the_end(service).await?;
    let _service = fixture.start().await?;
    let mut expected = expected;
    expected.insert(row("cli", "search", Some(2)), (2, 0));
    expected.insert(row("cli", "search", None), (4, 1));
    let again = usage(&fixture).await?;
    assert_eq!(rows(&fixture, &again)?, expected, "{again}");
    assert_eq!(again["incomplete"], Value::Null);

    // The removal keeps the index and its counts. The purge ends both, and the
    // totals of the agents stay.
    let removal = policy_draft(&fixture, 0x21, SourceMutationSelection::RetireIndex).await?;
    apply_policy(&fixture, &removal).await?;
    let removed = usage(&fixture).await?;
    assert_eq!(rows(&fixture, &removed)?, expected, "{removed}");
    for row in removed["periods"][0]["rows"].as_array().context("rows")? {
        if row["of"]["kind"] == "folder" {
            assert_eq!(
                row["of"]["removed"],
                row["of"]["index_id"] == folder.as_str()
            );
        }
    }
    purge_retained_index(&fixture, 0x22).await?;
    expected.retain(|(_, _, folder), _| *folder != Some(2));
    // The purge has already written: the file itself has no row of the folder.
    let stored = fs::read(fixture.control.join("agent-usage-1.sqlite3"))?;
    let named = |bytes: &[u8]| {
        bytes
            .windows(folder.len())
            .any(|part| part == folder.as_bytes())
    };
    assert!(!named(&stored), "the purged folder is still in the file");
    let purged = usage(&fixture).await?;
    assert_eq!(rows(&fixture, &purged)?, expected, "{purged}");
    assert_eq!(browser_usage(&fixture).await?, purged);
    Ok(())
}

/// The service ends by itself after its reply. Dropping the owner before that
/// would be a crash.
async fn wait_for_the_end(mut service: OwnedProcess) -> Result<()> {
    let deadline = Instant::now() + Duration::from_secs(90);
    while service.child.try_wait()?.is_none() {
        ensure!(Instant::now() < deadline, "the service did not stop");
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
    Ok(())
}
