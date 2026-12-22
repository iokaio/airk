// SPDX-License-Identifier: Apache-2.0
//! Live MCP catalog and shared publication behavior.
mod common;
#[path = "support/current_recovery.rs"]
mod current_recovery;
#[path = "mcp/source_runtime.rs"]
mod source_runtime;

use anyhow::{Context, Result, ensure};
use serde_json::{Value, json};
use std::{fs, time::Duration};

fn connect(service: &common::Service) -> Result<common::http::HttpMcpSession> {
    let mut session =
        common::http::HttpMcpSession::start_configured(&service.control, &service.folder())?;
    let initialized = session.request(
        1,
        "initialize",
        json!({
            "protocolVersion":"2025-11-25","capabilities":{},
            "clientInfo":{"name":"airk-mcp-fixture","version":"1"},
        }),
    )?;
    ensure!(
        initialized["result"]["protocolVersion"].is_string(),
        "{initialized}"
    );
    ensure!(
        initialized["result"]["instructions"]
            .as_str()
            .is_some_and(|text| text.len() <= 512 && text.contains("Every tool only reads.")),
        "{initialized}"
    );
    session.send(json!({"jsonrpc":"2.0","method":"notifications/initialized"}))?;
    Ok(session)
}

fn call(
    session: &mut common::http::HttpMcpSession,
    id: i64,
    name: &str,
    arguments: Value,
) -> Result<Value> {
    let reply = session.request(id, "tools/call", json!({"name":name,"arguments":arguments}))?;
    let result = reply
        .get("result")
        .context("MCP call returned no tool result")?;
    let body = &result["structuredContent"];
    let text: Value = serde_json::from_str(
        result["content"][0]["text"]
            .as_str()
            .context("MCP result text")?,
    )?;
    assert_eq!(
        &text, body,
        "the full structured result must equal the text copy"
    );
    assert_eq!(result["isError"], body.get("error").is_some());
    Ok(body.clone())
}

#[test]
fn mcp_offers_exactly_the_six_agent_tools_and_refuses_retired_names() -> Result<()> {
    let root = tempfile::tempdir()?;
    let data = tempfile::tempdir()?;
    let service = common::Service::reviewed(root.path(), data.path(), "catalog");
    let mut session = connect(&service)?;
    let catalog = session.request(2, "tools/list", json!({}))?;
    let rows = catalog["result"]["tools"].as_array().context("tool list")?;
    let names: Vec<_> = rows
        .iter()
        .map(|row| row["name"].as_str().unwrap())
        .collect();
    let expected = [
        "project_overview",
        "search",
        "read_source",
        "map_change",
        "related_code",
        "airk_help",
    ];
    assert_eq!(names, expected);
    for (id, retired) in [
        "airk_search",
        "airk_related_code",
        "search_passages",
        "read_document",
        "read_work",
        "trail_query",
        "index_status",
        "parse",
        "list_scopes",
    ]
    .into_iter()
    .enumerate()
    {
        let refused = call(&mut session, 10 + id as i64, retired, json!({}))?;
        assert_eq!(
            refused,
            json!({"error":{
                "code":"unknown_tool","message":format!("AIRK has these tools: {}.", expected.join(", ")),
                "retryable":false,
            }})
        );
    }
    session.close()?;
    service.shutdown_reviewed()?;
    Ok(())
}

#[test]
fn concurrent_mcp_agents_share_one_index_and_refresh_after_publication() -> Result<()> {
    let root = tempfile::tempdir()?;
    let data = tempfile::tempdir()?;
    let path = root.path().join("auth.py");
    fs::write(&path, "def authenticate():\n    return 'revisionone'\n")?;
    let service = common::Service::reviewed(root.path(), data.path(), "concurrent");
    service.watch_off()?;
    service.index()?;
    let old = service.published_status()?;
    let mut agents = [connect(&service)?, connect(&service)?];
    let read =
        |agent: &mut common::http::HttpMcpSession, id, query, status: &Value| -> Result<Value> {
            let body = call(agent, id, "search", json!({"query":query}))?;
            let rows = body["result"]["output"]["results"]
                .as_array()
                .context("search results")?;
            assert_eq!(rows.len(), 1, "{body}");
            let row = &rows[0];
            assert_eq!(row["path"], "auth.py");
            assert_eq!(row["revision"], status["publication"]["token"]);
            assert_eq!(row["at"]["index_id"], json!(service.folder()));
            assert!(
                row["text"]
                    .as_str()
                    .is_some_and(|text| text.contains(query))
            );
            Ok(row.clone())
        };
    let collection = airk_store::service::collection::Collection::existing(
        std::path::Path::new(&service.project.data_root),
        &service.project.root,
        &service.project.collection,
    )?;
    let store = collection.selected_store()?;
    let deadline = std::time::Instant::now() + Duration::from_secs(30);
    let writer = loop {
        match store.lock() {
            Ok(lock) => break lock,
            Err(error)
                if matches!(
                    error.downcast_ref::<fs::TryLockError>(),
                    Some(fs::TryLockError::WouldBlock)
                ) && std::time::Instant::now() < deadline =>
            {
                std::thread::yield_now()
            }
            Err(error) => return Err(error).context("acquiring the fixture's real writer lock"),
        }
    };
    let barrier = std::sync::Barrier::new(2);
    let first = std::thread::scope(|scope| -> Result<_> {
        let [one, two] = &mut agents;
        let first = scope.spawn(|| {
            barrier.wait();
            read(one, 10, "revisionone", &old)
        });
        barrier.wait();
        let second = read(two, 10, "revisionone", &old)?;
        let first = first
            .join()
            .map_err(|_| anyhow::anyhow!("first MCP reader panicked"))??;
        assert_eq!(first, second);
        Ok(first)
    })?;
    drop(writer);
    fs::write(&path, "def authenticate():\n    return 'revisiontwo'\n")?;
    service.index()?;
    let current = service.published_status()?;
    assert_ne!(current["publication"]["token"], old["publication"]["token"]);
    for agent in &mut agents {
        let next = read(agent, 11, "revisiontwo", &current)?;
        assert_ne!(next["content_hash"], first["content_hash"]);
        let absent = call(agent, 12, "search", json!({"query":"revisionone"}))?;
        assert_eq!(absent["result"]["output"]["results"], json!([]), "{absent}");
        agent.close()?;
    }
    service.shutdown_reviewed()?;
    Ok(())
}

#[test]
fn only_a_derived_report_loses_its_freshness_time() {
    let reply =
        |state: &str| json!({"freshness":{"describes":"folder","state":state,"checked_unix_ms":7}});
    let without_time = |mut value: Value| {
        common::native::drop_freshness_report_time(value.as_object_mut().unwrap());
        value["freshness"].get("checked_unix_ms").is_none()
    };
    assert!(without_time(reply("unknown")));
    assert!(!without_time(reply("current")));
    assert!(!without_time(json!({"freshness":{"checked_unix_ms":7}})));
}
