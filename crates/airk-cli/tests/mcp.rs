// SPDX-License-Identifier: Apache-2.0
//! Real HTTPS MCP lifecycle and canonical collection-scoped tool parity.
mod common;
#[path = "mcp/source_runtime.rs"]
mod source_runtime;
use serde_json::{Value, json};
use std::{
    fs,
    sync::{Arc, Mutex},
    time::Duration,
};

struct Session {
    transport: Mutex<common::http::HttpMcpSession>,
    _service: Arc<common::Service>,
}
/// The complete envelope of one native open read of the fixture's one index:
/// the service path that every HTTPS read without a token takes, so complete
/// MCP results compare with it directly. `Service::tool` reads through the
/// reviewed session and carries that session's own scope observation.
fn open_call(
    root: &std::path::Path,
    data: &std::path::Path,
    collection: &str,
    tool: &str,
    args: &Value,
) -> anyhow::Result<Value> {
    common::http_fixture(root, data, collection).open_tool(tool, args.clone())
}

fn native_payload(envelope: &Value) -> anyhow::Result<Value> {
    anyhow::ensure!(
        envelope["isError"] != true,
        "native read refused: {envelope}"
    );
    let content = envelope["content"]
        .as_array()
        .ok_or_else(|| anyhow::anyhow!("missing native content: {envelope}"))?;
    anyhow::ensure!(
        content.len() == 1 && content[0]["type"] == "text",
        "unexpected native content inventory: {envelope}"
    );
    let body: Value = serde_json::from_str(
        content[0]["text"]
            .as_str()
            .ok_or_else(|| anyhow::anyhow!("missing native JSON: {envelope}"))?,
    )?;
    if let Some(structured) = envelope.get("structuredContent") {
        anyhow::ensure!(
            structured == &body,
            "native text and structured results disagree: {envelope}"
        );
    }
    Ok(body)
}
fn assert_query_scope_metadata_tool(tools: &[Value], name: &str, transport_project: bool) {
    let tool = tools
        .iter()
        .find(|tool| tool["name"] == name)
        .expect("query scope metadata tool");
    let canonical_catalog = if transport_project {
        airk_mcp::unified::tools()
    } else {
        airk_mcp::local::tools()
    };
    let canonical = canonical_catalog
        .iter()
        .find(|tool| tool.name == name)
        .expect("canonical query scope metadata tool");
    let canonical = serde_json::to_value(canonical).unwrap();
    assert_eq!(tool["inputSchema"], canonical["inputSchema"]);
    assert_eq!(tool["annotations"]["readOnlyHint"], true);
    assert_eq!(tool["inputSchema"]["additionalProperties"], false);
    let mut expected_schema = airk_core::combined_reads::query_scope::schema();
    expected_schema["$schema"] = json!("https://json-schema.org/draft/2020-12/schema");
    if transport_project {
        let project = &tool["inputSchema"]["properties"]["project"];
        assert_eq!(project["type"], "string");
        assert_eq!(project["pattern"], "^[0-9a-f]{64}$");
        assert!(
            !tool["inputSchema"]["required"]
                .as_array()
                .is_some_and(|fields| fields.iter().any(|field| field == "project")),
            "the configured transport binding must remain optional"
        );
        expected_schema["properties"]["project"] = project.clone();
    } else {
        assert!(tool["inputSchema"]["properties"].get("project").is_none());
    }
    // The optional configured transport binding is the complete public delta.
    assert_eq!(tool["inputSchema"], expected_schema);
    for field in ["project_ids", "index_ids", "verification", "response_mode"] {
        assert!(
            tool["inputSchema"]["properties"].get(field).is_none(),
            "discovery must not advertise {field}"
        );
    }
}

/// The tokenless local agent session's `tools/list` (user decision of 28
/// November 2026, questions 22 and 29), independently listed.
fn assert_local_mcp_catalog_names(tools: &[Value]) {
    let expected = [
        "airk_help",
        "find_code",
        "read_document",
        "read_work",
        "related_code",
        "trail_query",
    ];
    let mut actual = tools
        .iter()
        .map(|tool| tool["name"].as_str().expect("public tool name"))
        .collect::<Vec<_>>();
    actual.sort_unstable();
    assert_eq!(actual, expected, "complete local agent session catalog");
}

impl Session {
    fn start(root: &std::path::Path, state: &std::path::Path) -> anyhow::Result<Self> {
        // Existing rich-payload parity and publication tests explicitly use Full.
        Self::with_mode(root, state, Some("full"))
    }
    fn with_mode(
        root: &std::path::Path,
        state: &std::path::Path,
        mode: Option<&str>,
    ) -> anyhow::Result<Self> {
        let service = common::http_fixture(root, state, "project-a");
        // U110: tokenless HTTPS; every read names the fixture's one index.
        let transport = common::http::HttpMcpSession::start_with_mode(
            &service.control,
            service.open_scope(),
            mode,
        )?;
        Ok(Self {
            transport: Mutex::new(transport),
            _service: service,
        })
    }
    fn send(&mut self, value: Value) -> anyhow::Result<()> {
        self.transport.get_mut().unwrap().send(value)
    }
    fn receive(&self, id: u64) -> anyhow::Result<Value> {
        self.receive_until(id, std::time::Instant::now() + Duration::from_secs(60))
    }
    fn receive_until(&self, id: u64, deadline: std::time::Instant) -> anyhow::Result<Value> {
        anyhow::ensure!(
            std::time::Instant::now() < deadline,
            "HTTPS observation deadline exhausted"
        );
        self.transport
            .lock()
            .unwrap()
            .receive_until(i64::try_from(id)?, deadline)
    }
    fn call(&mut self, id: u64, name: &str, arguments: Value) -> anyhow::Result<Value> {
        self.call_until(
            id,
            name,
            arguments,
            std::time::Instant::now() + Duration::from_secs(60),
        )
    }
    fn call_until(
        &mut self,
        id: u64,
        name: &str,
        arguments: Value,
        deadline: std::time::Instant,
    ) -> anyhow::Result<Value> {
        let native = if name.starts_with("airk_") {
            name.to_owned()
        } else {
            airk_core::tool_names::native_name_of_public(name)
                .ok_or_else(|| anyhow::anyhow!("no native operation for {name}"))?
        };
        let public = airk_core::tool_names::public_name_of_native(name).unwrap_or(name);
        let name = airk_core::tool_names::mcp_name(public);
        let reply = self.transport.get_mut().unwrap().request_until(
            i64::try_from(id)?,
            "tools/call",
            json!({"name":name,"arguments":arguments}),
            deadline,
        )?;
        if airk_core::tool_names::on_mcp(name) {
            return Ok(reply);
        }
        // MCP offers only the core retrieval tools (27 November 2026). It
        // refuses this operation, which the service keeps: the same native
        // open read stands in for the MCP reply.
        anyhow::ensure!(
            reply["result"]["structuredContent"]["error"]["code"] == "UNKNOWN_TOOL",
            "MCP must refuse {name}: {reply}"
        );
        let envelope = self
            ._service
            .open_tool_until(&native, arguments, deadline)?;
        Ok(json!({"jsonrpc":"2.0","id":id,"result":envelope}))
    }
    fn published_status(&mut self, id: u64, project: &str) -> anyhow::Result<Value> {
        let deadline = std::time::Instant::now() + Duration::from_secs(60);
        loop {
            anyhow::ensure!(
                std::time::Instant::now() < deadline,
                "publication observation deadline exhausted"
            );
            let reply = self.call_until(
                id,
                "airk_diagnostics",
                json!({"response_mode":"full"}),
                deadline,
            )?;
            if let Some(retry) = common::read_retry::within(&reply["result"], deadline) {
                std::thread::sleep(retry.delay);
                continue;
            }
            anyhow::ensure!(
                reply.get("error").is_none() && reply["result"]["isError"] != true,
                "status read rejected"
            );
            let value: Value = serde_json::from_str(
                reply["result"]["content"][0]["text"]
                    .as_str()
                    .ok_or_else(|| anyhow::anyhow!("missing status payload"))?,
            )?;
            if !common::read_retry::publication_pending(&value, "project-a", project)? {
                return Ok(reply);
            }
            std::thread::sleep(
                Duration::from_millis(25)
                    .min(deadline.saturating_duration_since(std::time::Instant::now())),
            );
        }
    }
    fn read_retry(&mut self, id: u64, name: &str, arguments: Value) -> anyhow::Result<Value> {
        let until = std::time::Instant::now() + Duration::from_secs(5);
        loop {
            let reply = self.call_until(id, name, arguments.clone(), until)?;
            let Some(retry) = common::read_retry::within_tool(name, &reply["result"], until) else {
                return Ok(reply);
            };
            std::thread::sleep(retry.delay);
        }
    }
    fn wait_source_idle(&self) -> anyhow::Result<()> {
        self.wait_source_state("idle")
    }
    fn wait_source_state(&self, state: &str) -> anyhow::Result<()> {
        source_runtime::wait(&self._service, state)
    }
}

#[test]
fn saved_source_verification_preserves_complete_results_through_native_and_public_mcp()
-> anyhow::Result<()> {
    fn payload(envelope: &Value) -> anyhow::Result<Value> {
        Ok(serde_json::from_str(
            envelope["content"][0]["text"]
                .as_str()
                .ok_or_else(|| anyhow::anyhow!("missing native JSON: {envelope}"))?,
        )?)
    }
    fn stable(value: &mut Value) {
        match value {
            Value::Object(fields) => {
                // These alone vary by transport observation. Source hashes,
                // scope/selection digests, watermarks and all outcomes remain.
                for key in [
                    "request_id",
                    "observed_unix_ms",
                    "observed_from_unix_ms",
                    "observed_to_unix_ms",
                    "cache_age_ms",
                    "cached",
                    "elapsed_ms",
                ] {
                    fields.remove(key);
                }
                common::native::drop_freshness_report_time(fields);
                fields.values_mut().for_each(stable);
            }
            Value::Array(rows) => rows.iter_mut().for_each(stable),
            _ => {}
        }
    }
    let root = tempfile::tempdir()?;
    let state = tempfile::tempdir()?;
    let source = "# Saved evidence\nQueue records preserve exact source identity.\n";
    fs::write(root.path().join("policy.md"), source)?;
    let service = common::Service::reviewed(root.path(), state.path(), "project-a");
    service.watch_off()?;
    service.index()?;
    let mut session = Session::start(root.path(), state.path())?;
    session.send(json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-11-25","capabilities":{},"clientInfo":{"name":"verification-parity-fixture","version":"1"}}}))?;
    assert!(session.receive(1)?.get("error").is_none());
    session.send(json!({"jsonrpc":"2.0","method":"notifications/initialized"}))?;
    source_runtime::pause_and_wait(&service)?;
    let args = json!({"path":"policy.md","verification":"report","verification_max_sources":25,"verification_max_bytes":16777216,"verification_deadline_ms":2000,"response_mode":"full"});
    let mcp = session.read_retry(3, "file_info", args.clone())?;
    assert_ne!(mcp["result"]["isError"], true, "{mcp}");
    let native = payload(&mcp["result"])?;
    assert_eq!(native["source_verification"]["status"], "verified");
    assert_eq!(
        native["source_verification"]["counts"]["bytes_read"],
        source.len()
    );
    // Compare the entire native envelopes as well as their complete bodies.
    // JSON text is normalized with the same dated-field policy as structured
    // content. Unknown envelope/content fields remain in the equality check.
    fn normalize_envelope(envelope: &mut Value) -> anyhow::Result<()> {
        if let Some(discriminator) = envelope
            .as_object_mut()
            .and_then(|fields| fields.remove("resultType"))
        {
            anyhow::ensure!(
                discriminator == "complete",
                "unexpected native result discriminator"
            );
        }
        if let Some(content) = envelope.get_mut("content").and_then(Value::as_array_mut) {
            for row in content {
                if row["type"] == "text"
                    && let Some(text) = row["text"].as_str()
                    && let Ok(mut body) = serde_json::from_str::<Value>(text)
                {
                    stable(&mut body);
                    row["text"] = serde_json::to_string(&body)?.into();
                }
            }
        }
        stable(envelope);
        Ok(())
    }
    // U110: HTTPS MCP is an open read of the fixture's index; it compares
    // with the native open read.
    let open = open_call(
        root.path(),
        state.path(),
        "project-a",
        "airk_file_info",
        &args,
    )?;
    let mut actual = open.clone();
    let mut expected = mcp["result"].clone();
    normalize_envelope(&mut expected)?;
    normalize_envelope(&mut actual)?;
    assert_eq!(actual, expected, "MCP must retain the complete envelope");
    let (mut actual, mut expected) = (payload(&open)?, native.clone());
    stable(&mut actual);
    stable(&mut expected);
    assert_eq!(actual, expected);
    let default_args = json!({"path":"policy.md","response_mode":"full"});
    let default_mcp = session.read_retry(30, "file_info", default_args.clone())?;
    let mut default_expected = payload(&default_mcp["result"])?;
    assert_eq!(default_expected["source_verification"]["mode"], "report");
    assert_eq!(
        default_expected["source_verification"]["limits"]["max_sources"],
        8
    );
    stable(&mut default_expected);
    let mut default_open = payload(&open_call(
        root.path(),
        state.path(),
        "project-a",
        "airk_file_info",
        &default_args,
    )?)?;
    stable(&mut default_open);
    assert_eq!(default_open, default_expected);
    // Disable watching before the fixture edit, so this checks the returned old
    // evidence rather than racing a background publication of the new bytes.
    fs::write(root.path().join("policy.md"), "changed saved bytes\n")?;
    let mut require = args.clone();
    require["verification"] = json!("require");
    let failed = session.call(4, "file_info", require.clone())?;
    assert_eq!(failed["result"]["isError"], true, "{failed}");
    let expected_failure = payload(&failed["result"])?;
    assert_eq!(
        failed["result"]["structuredContent"], expected_failure,
        "the public transport must expose the complete required-check failure"
    );
    assert_eq!(
        expected_failure["error"]["code"],
        "verification_required_unmet"
    );
    assert_eq!(
        expected_failure["source_verification"]["sources"][0]["state"],
        "mismatch"
    );
    assert_eq!(expected_failure["publication"], native["publication"]);
    assert!(common::read_retry::classify(&failed["result"]).is_none());
    // native read: a required-check plan executes once and is never replayed.
    let required_plan = json!({"schema":"airk.parse.request/1","mode":"execute","verification":"require",
        "plan":{"steps":[{"id":"check","tool":"file_info","args":{"path":"policy.md"}}]},"response_mode":"full"});
    let failed_plan = session.call(31, "parse", required_plan.clone())?;
    assert_eq!(failed_plan["result"]["isError"], true, "{failed_plan}");
    let mut expected_plan = payload(&failed_plan["result"])?;
    assert_eq!(
        expected_plan["source_verification"]["status"],
        "requirements_unmet"
    );
    stable(&mut expected_plan);
    let output = open_call(
        root.path(),
        state.path(),
        "project-a",
        "airk_parse",
        &required_plan,
    )?;
    assert_eq!(output["isError"], true);
    let mut actual_plan = payload(&output)?;
    stable(&mut actual_plan);
    assert_eq!(actual_plan, expected_plan);
    // The native open read and HTTPS MCP return the same complete failure.
    let open_failure = open_call(
        root.path(),
        state.path(),
        "project-a",
        "airk_file_info",
        &require,
    )?;
    assert_eq!(open_failure["isError"], true);
    let mut open_failure = payload(&open_failure)?;
    let mut mcp_failure = expected_failure.clone();
    stable(&mut open_failure);
    stable(&mut mcp_failure);
    assert_eq!(open_failure, mcp_failure);
    // The reviewed session's own scope refuses in the same way.
    let scoped = service.tool("airk_file_info", require)?;
    assert_eq!(scoped["isError"], true);
    let scoped = payload(&scoped)?;
    assert_eq!(scoped["error"]["code"], "verification_required_unmet");
    assert_eq!(scoped["publication"], native["publication"]);
    let off = service.read_tool(
        "airk_file_info",
        json!({"path":"policy.md","verification":"off"}),
    )?;
    assert!(off.get("source_verification").is_none());
    assert_eq!(off["publication"], native["publication"]);
    assert_eq!(off["content_hash"], native["content_hash"]);
    // The native and public MCP paths share the same explicit terse capability
    // projection. Full mode retains the canonical Workbench schemas.
    for (ordinal, mode) in ["terse", "full"].into_iter().enumerate() {
        let args = json!({"adapter":"markdown","response_mode":mode,"include_status":true});
        let wire = session.read_retry(9000 + ordinal as u64, "capabilities", args.clone())?;
        anyhow::ensure!(wire["result"]["isError"] != true, "capabilities: {wire}");
        let mut native = payload(&wire["result"])?;
        let tools = open_call(
            root.path(),
            state.path(),
            "project-a",
            "airk_capabilities",
            &args,
        )?;
        let mut cli = payload(&tools)?;
        if mode == "terse" {
            assert!(native["workbench"].get("operations").is_none());
            assert_eq!(native["workbench"]["operation_schemas"]["included"], false);
            assert!(
                native["workbench"]["operation_names"]
                    .as_array()
                    .is_some_and(|names| !names.is_empty())
            );
        } else {
            assert_eq!(
                native["workbench"],
                airk_kernel::workbench::operation_catalog()
            );
        }
        stable(&mut native);
        stable(&mut cli);
        assert_eq!(
            cli, native,
            "complete {mode} capabilities differ by transport"
        );
    }
    Ok(())
}

#[test]
fn workbench_prepared_plans_execute_through_native_and_public_mcp_without_source_writes()
-> anyhow::Result<()> {
    fn stable(value: &mut Value) {
        match value {
            Value::Object(fields) => {
                for key in [
                    "request_id",
                    "observed_unix_ms",
                    "cache_age_ms",
                    "cached",
                    "elapsed_ms",
                    "observed_from_unix_ms",
                    "observed_to_unix_ms",
                ] {
                    fields.remove(key);
                }
                common::native::drop_freshness_report_time(fields);
                fields.values_mut().for_each(stable);
            }
            Value::Array(rows) => rows.iter_mut().for_each(stable),
            _ => {}
        }
    }
    fn compare_native(mut a: Value, mut b: Value) -> anyhow::Result<()> {
        if a.get("result").is_some() && b.get("result").is_some() {
            compare_native(a["result"].clone(), b["result"].clone())?;
            a.as_object_mut().unwrap().remove("result");
            b.as_object_mut().unwrap().remove("result");
        }
        common::read_retry::normalize_dated_readiness_pair(&mut a, &mut b, 2)?;
        stable(&mut a);
        stable(&mut b);
        assert_eq!(a, b);
        Ok(())
    }
    let root = tempfile::tempdir()?;
    let state = tempfile::tempdir()?;
    let service = common::Service::reviewed(root.path(), state.path(), "project-a");
    let source = "pub struct QueueClient;\n";
    fs::write(root.path().join("client.rs"), source)?;
    let passage = format!("{} ScopeMarker\n", "background ".repeat(700));
    fs::write(root.path().join("passage.txt"), &passage)?;
    service.index()?;
    let prepared = service.read_tool(
        "airk_parse",
        json!({"schema":"airk.parse.request/1","mode":"prepare","text":"/search QueueClient --mode lexical"}),
    )?;
    assert_eq!(prepared["status"], "prepared", "{prepared}");
    assert_eq!(prepared["plan"]["tier"], "command");
    assert_eq!(prepared["executed"], false);
    let mut session = Session::start(root.path(), state.path())?;
    session.send(json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-11-25","capabilities":{},"clientInfo":{"name":"airk-workbench","version":"1"}}}))?;
    assert!(session.receive(1)?.get("error").is_none());
    session.send(json!({"jsonrpc":"2.0","method":"notifications/initialized"}))?;
    let decode = |reply: Value| -> anyhow::Result<Value> {
        anyhow::ensure!(
            reply.get("error").is_none() && reply["result"]["isError"] != true,
            "{reply}"
        );
        Ok(serde_json::from_str(
            reply["result"]["content"][0]["text"].as_str().unwrap(),
        )?)
    };
    // These are single-execution dependent plans, so a writer between their steps
    // correctly produces a partial result rather than authorizing whole-plan replay.
    // Freeze this parity fixture's completed source work through the public control
    // contract; source/update and publication-busy behavior have separate fixtures.
    session.wait_source_idle()?;
    assert!(matches!(
        service.request(airk_core::service::ControlMethod::Pause {
            project: service.project.binding,
            paused: true,
        }),
        airk_core::service::ControlResponse::Registered { project } if project.paused
    ));
    session.wait_source_state("paused")?;
    let request = json!({"schema":"airk.parse.request/1","plan":prepared["plan"]});
    let mcp_prepared = decode(session.read_retry(2, "parse", request.clone())?)?;
    assert_eq!(mcp_prepared["plan"], prepared["plan"]);
    let mut execution = request.clone();
    execution["mode"] = json!("execute");
    let scoped_request = execution.clone();
    // native read: a whole evidence plan executes exactly once, without automatic replay.
    let mcp = decode(session.call(3, "parse", execution)?)?;
    assert_eq!(mcp["status"], "complete", "{mcp}");
    assert_eq!(mcp["executed"], true);
    let scoped = service.read_tool("airk_parse", scoped_request)?;
    assert_eq!(scoped["plan"], mcp["plan"]);
    assert_eq!(scoped["evidence"], mcp["evidence"]);
    assert!(!scoped["evidence"].as_array().unwrap().is_empty());
    // MCP does not offer parse (27 November 2026): read its schema from the
    // complete native catalog.
    let catalog = serde_json::to_value(airk_mcp::unified::tools())?;
    let parse = catalog
        .as_array()
        .unwrap()
        .iter()
        .find(|tool| tool["name"] == "parse")
        .unwrap();
    for (offset, key) in ["plan", "recipe", "budgets", "output"]
        .into_iter()
        .enumerate()
    {
        assert!(
            parse["inputSchema"]["properties"][key]["type"]
                .as_array()
                .unwrap()
                .contains(&json!("object"))
        );
        let mut invalid = json!({"schema":"airk.parse.request/1"});
        invalid[key] = json!("{}");
        // native read: deliberate malformed nested argument; rejection executes exactly once.
        let rejected = session.call(40 + offset as u64, "parse", invalid)?;
        assert!(
            rejected.get("error").is_some() || rejected["result"]["isError"] == true,
            "{rejected}"
        );
    }
    for (offset, (compact, detail)) in [
        (Some(true), None),
        (Some(false), None),
        (None, Some("lean")),
        (None, Some("rich")),
    ]
    .into_iter()
    .enumerate()
    {
        let mut discovery = json!({"name":"QueueClient"});
        if let Some(compact) = compact {
            discovery["compact"] = json!(compact);
        }
        let mut request = json!({"schema":"airk.parse.request/1","mode":"execute","response_mode":"full",
        "plan":{"verification_scope":"steps","steps":[
            {"id":"find","tool":"symbols","args":discovery},
            {"id":"structure","tool":"file_info","args":{},"bind":[{"arg":"path","from":"find","select":"unique_definition_path"}]},
            {"id":"excerpt","tool":"read_file","args":{},"bind":[{"arg":"location","from":"find","select":"hit_locations"}]}
        ]}});
        if let Some(detail) = detail {
            request["reply_detail"] = json!(detail);
        }
        // native read: a dependent evidence plan executes once; never retry the whole plan.
        let mcp = decode(session.call(20 + offset as u64, "parse", request.clone())?)?;
        assert_eq!(mcp["status"], "complete", "{mcp}");
        assert_eq!(mcp["calls"], 4);
        if compact == Some(true) || detail == Some("lean") {
            assert!(mcp["steps"][0]["result"].get("guidance").is_none(), "{mcp}");
        }
        let scoped = service.read_tool("airk_parse", request.clone())?;
        // U110: HTTPS MCP compares with the native open read (one service path).
        // The reviewed session's scope returns the same plan and evidence, and
        // its steps name that other scope.
        let open = native_payload(&open_call(
            root.path(),
            state.path(),
            "project-a",
            "airk_parse",
            &request,
        )?)?;
        for (actual, same_scope) in [(&open, true), (&scoped, false)] {
            assert_eq!(actual["status"], "complete", "{actual}");
            assert_eq!(actual["plan"], mcp["plan"]);
            assert_eq!(actual["evidence"], mcp["evidence"]);
            assert_eq!(actual["completeness"], mcp["completeness"]);
            for field in [
                "schema",
                "collection",
                "publication",
                "requires_input",
                "warnings",
                "truncated",
                "calls",
                "executed",
                "reply_detail",
            ] {
                assert_eq!(
                    actual[field], mcp[field],
                    "lost or changed envelope field {field}"
                );
            }
            assert_eq!(
                actual["steps"].as_array().unwrap().len(),
                mcp["steps"].as_array().unwrap().len()
            );
            for (a, b) in actual["steps"]
                .as_array()
                .unwrap()
                .iter()
                .zip(mcp["steps"].as_array().unwrap())
            {
                assert_eq!(a["status"], b["status"]);
                assert_eq!(a["arguments"], b["arguments"]);
                // Compare complete native read data; only transport/cache observations vary.
                if same_scope {
                    compare_native(a.clone(), b.clone())?;
                }
            }
        }
    }
    for (offset, (detail, full)) in [
        ("lean", false),
        ("rich", false),
        ("lean", true),
        ("rich", true),
    ]
    .into_iter()
    .enumerate()
    {
        let args = json!({"query":"ScopeMarker","mode":"lexical","reply_detail":detail,"full_chunks":full,"limit":10,"max_bytes":8192,"response_mode":"full"});
        let mcp = decode(session.read_retry(60 + offset as u64, "airk_search", args.clone())?)?;
        let returned = mcp["hits"][0]["text"].as_str().unwrap();
        if full {
            assert_eq!(returned, passage);
        } else {
            assert!(returned.len() <= 768);
            assert!(mcp.get("guidance").is_none(), "{}: {mcp}", "truncated");
        }
        let open = native_payload(&open_call(
            root.path(),
            state.path(),
            "project-a",
            "airk_search",
            &args,
        )?)?;
        compare_native(mcp.clone(), open)?;
    }
    assert_eq!(
        fs::read_to_string(root.path().join("passage.txt"))?,
        passage
    );
    for (offset, (tool, args, reason)) in [
        (
            "airk_search",
            json!({"query":"AbsentIdentifier","mode":"lexical","response_mode":"full"}),
            "unknown",
        ),
        (
            "airk_capabilities",
            json!({"adapter":"text","response_mode":"full"}),
            "unsupported",
        ),
    ]
    .into_iter()
    .enumerate()
    {
        let mut mcp = decode(session.read_retry(70 + offset as u64, tool, args.clone())?)?;
        assert!(mcp.get("guidance").is_none(), "{}: {mcp}", reason);
        let mut cli = native_payload(&open_call(
            root.path(),
            state.path(),
            "project-a",
            tool,
            &args,
        )?)?;
        stable(&mut mcp);
        stable(&mut cli);
        assert_eq!(mcp, cli);
    }
    let direct = decode(session.read_retry(4, "index_status", json!({"response_mode":"full"}))?)?;
    assert_eq!(direct["query_concurrency"], 16);
    // native read: only this single refused status read can repeat with its explicit receipt.
    // The evidence plan above still executes once, without whole-plan replay.
    let status_request = json!({"schema":"airk.parse.request/1","mode":"execute","text":"/status","response_mode":"full"});
    let parsed = status_plan_with_retry(|deadline| {
        decode(session.call_until(5, "parse", status_request.clone(), deadline)?)
    })?;
    let nested = &parsed["steps"][0]["result"];
    assert_eq!(parsed["steps"][0]["status"], "complete", "{parsed}");
    // U110 (contracts §2.11): `scope` reports how the outer read's scope was
    // chosen; it belongs to the open read result, not to a plan step's result.
    assert_eq!(direct["read_scope"]["source"], "named", "{direct}");
    for field in direct
        .as_object()
        .unwrap()
        .keys()
        .filter(|field| *field != "read_scope")
    {
        assert!(
            nested.get(field).is_some(),
            "Workbench status lost MCP field {field}: {nested}"
        );
    }
    assert_eq!(nested["query_concurrency"], 16);
    assert_eq!(nested["publication"], direct["publication"]);
    assert_eq!(nested["files"], direct["files"]);
    let scoped_status_body = service.read_tool("airk_status", json!({}))?;
    assert_eq!(scoped_status_body["query_concurrency"], 16);
    // The same single status request gets the remaining observation budget.
    let scoped_status = json!({"schema":"airk.parse.request/1","mode":"execute","text":"/status"});
    let scoped_plan = status_plan_with_retry(|deadline| {
        common::native::body(&service.tool_until("airk_parse", scoped_status.clone(), deadline)?)
    })?;
    assert_eq!(
        scoped_plan["steps"][0]["result"]["query_concurrency"], 16,
        "{scoped_plan}"
    );
    assert_eq!(fs::read_to_string(root.path().join("client.rs"))?, source);
    Ok(())
}

// A fixture may repeat one explicitly retryable status read under its original
// 30-second and 12-attempt bounds. Other plans execute once.
fn status_plan_with_retry(
    mut read: impl FnMut(std::time::Instant) -> anyhow::Result<Value>,
) -> anyhow::Result<Value> {
    let deadline = std::time::Instant::now() + Duration::from_secs(30);
    let mut attempts = 1;
    let mut reply = read(deadline)?;
    loop {
        let single_status = reply["executed"] == true
            && reply["calls"] == 1
            && reply["plan"]["steps"].as_array().is_some_and(|steps| {
                steps.len() == 1
                    && steps[0]["tool"] == "status"
                    && steps[0]["bind"].as_array().is_some_and(Vec::is_empty)
            })
            && reply["steps"]
                .as_array()
                .is_some_and(|steps| steps.len() == 1 && steps[0]["tool"] == "status");
        let retry = if single_status && attempts < 12 {
            let step = &reply["steps"][0];
            match (reply["status"].as_str(), step["status"].as_str()) {
                (Some("complete"), Some("complete")) => {
                    common::read_retry::within_status(&step["result"], deadline)
                }
                (Some("failed"), Some("failed")) => {
                    common::read_retry::within(&step["result"], deadline)
                }
                _ => None,
            }
        } else {
            None
        };
        if let Some(retry) = retry {
            std::thread::sleep(retry.delay);
            if std::time::Instant::now() >= deadline {
                return Ok(reply);
            }
            attempts += 1;
            reply = read(deadline)?;
        } else {
            return Ok(reply);
        }
    }
}

#[test]
fn workbench_prepared_plans_retry_only_single_retryable_status_reads() -> anyhow::Result<()> {
    let receipt = json!({"isError":true,"content":[{"type":"text","text":json!({"status":"retry","retryable":true,"code":"publication_busy","retry_after_ms":1,"action":"repeat_same_request"}).to_string()}]});
    let refused = json!({"executed":true,"status":"failed","calls":1,"plan":{"steps":[{"tool":"status","bind":[]}]},"steps":[{"tool":"status","status":"failed","result":receipt}]});
    let complete = json!({"status":"complete","steps":[{"tool":"status","status":"complete","result":{"query_concurrency":16}}]});
    let waiting = json!({"executed":true,"status":"complete","calls":1,
        "plan":{"steps":[{"tool":"status","bind":[]}]},
        "steps":[{"tool":"status","status":"complete","result":{
            "index_state":"unknown","index_error":{"code":"memory_budget","stage":"setup",
            "retryable":true,"message":"Waiting for memory"}}}]});
    for transient in [&refused, &waiting] {
        let mut calls = 0;
        assert_eq!(
            status_plan_with_retry(|_| {
                calls += 1;
                Ok(if calls == 1 {
                    transient.clone()
                } else {
                    complete.clone()
                })
            })?,
            complete
        );
        assert_eq!(calls, 2);
    }
    let mut cases = vec![];
    let mut value = refused.clone();
    value["calls"] = json!(2);
    cases.push(value);
    let mut value = refused.clone();
    value["steps"]
        .as_array_mut()
        .unwrap()
        .push(json!({"tool":"search","status":"complete"}));
    cases.push(value);
    for result in [
        json!({"isError":true,"content":[{"type":"text","text":"unknown failure"}]}),
        json!({"isError":true,"content":[{"type":"text","text":json!({"error":{"code":"direct_query_admission","reason":"busy","query_submitted":true,"retryable":true,"fresh_brokerage_required":false,"retry_after_ms":1}}).to_string()}]}),
    ] {
        let mut value = refused.clone();
        value["steps"][0]["result"] = result;
        cases.push(value);
    }
    let mut value = waiting.clone();
    value["steps"][0]["result"]["index_error"]["retryable"] = json!(false);
    cases.push(value);
    let mut value = waiting;
    value["plan"]["steps"][0]["bind"] = json!(["prior_result"]);
    cases.push(value);
    for value in cases {
        let mut calls = 0;
        assert_eq!(
            status_plan_with_retry(|_| {
                calls += 1;
                Ok(value.clone())
            })?,
            value
        );
        assert_eq!(calls, 1, "ineligible plan was replayed");
    }
    Ok(())
}

#[test]
fn default_terse_https_supports_full_and_requested_status_without_changing_revision()
-> anyhow::Result<()> {
    let root = tempfile::tempdir()?;
    let state = tempfile::tempdir()?;
    let service = common::Service::reviewed(root.path(), state.path(), "project-a");
    fs::write(
        root.path().join("one.rs"),
        "fn response_fixture() -> bool { true }\n",
    )?;
    service.index()?;
    let mut session = Session::with_mode(root.path(), state.path(), None)?;
    session.send(json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-11-25","capabilities":{},"clientInfo":{"name":"response-mode-fixture","version":"1"}}}))?;
    let initialized = session.receive(1)?;
    let instructions = initialized["result"]["instructions"].as_str().unwrap();
    assert!(instructions.len() <= 512 && instructions.contains("find_code"));
    session.send(json!({"jsonrpc":"2.0","method":"notifications/initialized"}))?;
    // MCP offers no help tool (27 November 2026): `Session::call` asserts the
    // MCP refusal under either negotiated protocol and returns the service's
    // answer, which keeps help with its own structured refusal.
    let invalid_help = json!({"topic":"workbench","detail":"full"});
    let refused = session.call(200, "help", invalid_help.clone())?;
    assert_eq!(refused["result"]["isError"], true);
    let canonical = open_call(
        root.path(),
        state.path(),
        "project-a",
        "airk_help",
        &invalid_help,
    )?;
    assert_eq!(canonical["isError"], true);
    assert_eq!(canonical["resultType"], "complete");
    // 2026-07-28 uses per-request metadata rather than initialize. Asking for
    // it through this legacy handshake negotiates the supported 2025 fallback.
    let mut fallback = Session::with_mode(root.path(), state.path(), None)?;
    fallback.send(json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2026-07-28","capabilities":{},"clientInfo":{"name":"future-initialize-fallback","version":"1"}}}))?;
    let initialized = fallback.receive(1)?;
    assert_eq!(initialized["result"]["protocolVersion"], "2025-11-25");
    fallback.send(json!({"jsonrpc":"2.0","method":"notifications/initialized"}))?;
    let fallback_refused = fallback.call(2, "help", invalid_help)?;
    assert_eq!(fallback_refused["result"]["isError"], true);
    drop(fallback);
    // The loopback gate applies to every requested rendering mode. The native
    // read still compares revisions and locations across those modes.
    let mut values: Vec<Value> = Vec::new();
    for (id, args) in [
        (2, json!({"query":"response_fixture"})),
        (3, json!({"query":"response_fixture"})),
        (
            4,
            json!({"query":"response_fixture","response_mode":"full"}),
        ),
        (5, json!({"query":"response_fixture","include_status":true})),
    ] {
        let response = session.read_retry(id, "find_code", args.clone())?;
        common::http::assert_open_read_refused(&response)?;
        values.push(native_payload(&open_call(
            root.path(),
            state.path(),
            "project-a",
            "airk_find_code",
            &args,
        )?)?);
    }
    let body = |value: &Value| -> Value {
        // The reply may sit inside a scoped envelope; find it by its schema.
        fn find(value: &Value) -> Option<&Value> {
            match value {
                Value::Object(map) if map.get("schema") == Some(&json!("airk.agent.find/2")) => {
                    Some(value)
                }
                Value::Object(map) => map.values().find_map(find),
                Value::Array(items) => items.iter().find_map(find),
                _ => None,
            }
        }
        find(value).cloned().unwrap_or(Value::Null)
    };
    let first = body(&values[0]);
    let found = &first["result"]["output"]["results"][0];
    assert_eq!(found["path"], "one.rs", "{first}");
    assert_eq!(found["hit"], "definition", "{first}");
    for value in &values[1..] {
        let reply = body(value);
        assert_eq!(reply["context"], first["context"], "{value}");
        assert_eq!(reply["result"], first["result"], "{value}");
        assert!(reply.get("freshness").is_none(), "{value}");
    }
    Ok(())
}

#[test]
fn durable_key_reads_match_native_and_mcp_and_reject_filter_combinations() -> anyhow::Result<()> {
    let root = tempfile::tempdir()?;
    let state = tempfile::tempdir()?;
    let service = common::Service::reviewed(root.path(), state.path(), "project-a");
    fs::write(
        root.path().join("original.rs"),
        "pub fn original_evidence() -> u32 { 7 }\n",
    )?;
    fs::write(
        root.path().join("original.md"),
        "# Original evidence\n\nThe original client must retain its local evidence.\n",
    )?;
    // Initial native setup may still update the model policy. Complete that
    // accepted work before capturing this fixture's first configuration CAS.
    service.settle_reviewed_index(std::time::Instant::now() + Duration::from_secs(90))?;
    service.configure(airk_cli::service_configuration::Draft::Detail {
        level: airk_core::extraction::IndexDetail::Detailed,
    });
    service.index()?;
    let code = service.read_tool(
        "airk_code_facts",
        json!({"compact":false,"name":"original_evidence"}),
    )?;
    let symbol_key = code["items"][0]["continuity_key"]["key"]
        .as_str()
        .expect("qualified symbol key");
    let documents = service.read_tool(
        "airk_document_facts",
        json!({"compact":false,"kind":"section"}),
    )?;
    let document_key = documents["items"][0]["continuity_key"]["key"]
        .as_str()
        .expect("qualified document key");
    let mut session = Session::start(root.path(), state.path())?;
    session.send(json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-11-25","capabilities":{},"clientInfo":{"name":"original-key-parity","version":"1"}}}))?;
    session.receive(1)?;
    session.send(json!({"jsonrpc":"2.0","method":"notifications/initialized"}))?;
    session.send(json!({"jsonrpc":"2.0","id":2,"method":"tools/list","params":{}}))?;
    let catalog = session.receive(2)?;
    let tools = catalog["result"]["tools"].as_array().unwrap();
    assert_local_mcp_catalog_names(tools);
    // MCP offers no query_scope (27 November 2026); the owner catalog keeps it.
    assert!(!tools.iter().any(|tool| tool["name"] == "query_scope"));
    session.wait_source_idle()?;
    for (id, tool, field, key) in [
        (3, "airk_code_facts", "symbol_key", symbol_key),
        (4, "airk_document_facts", "document_key", document_key),
    ] {
        let arguments = json!({(field):key,"compact":false,"limit":10});
        // U110: HTTPS MCP and the native open read take one service path.
        let mut expected = native_payload(&open_call(
            root.path(),
            state.path(),
            "project-a",
            tool,
            &arguments,
        )?)?;
        let result = session.read_retry(id, tool, arguments.clone())?;
        assert_ne!(result["result"]["isError"], true, "{result}");
        let mut actual: Value = serde_json::from_str(
            result["result"]["content"][0]["text"]
                .as_str()
                .expect("tool payload"),
        )?;
        common::read_retry::normalize_dated_readiness_pair(&mut expected, &mut actual, 2)?;
        for response in [&mut expected, &mut actual] {
            common::read_retry::evidence_for_comparison(response)?;
        }
        assert_eq!(expected, actual);
        assert!(!actual["items"].as_array().unwrap().is_empty());
        let combined = json!({(field):key,"name":"original"});
        let refusal = json!({"code":"read_failed","message":"a continuity key cannot be combined \
            with name, kind, language, path, matching, count or continuation options",
            "retryable":false});
        assert_eq!(service.refused_tool(tool, combined.clone())?, refusal);
        let invalid = session.call(id + 10, tool, combined)?;
        let reply = &invalid["result"];
        assert_eq!(reply["isError"], true, "{invalid}");
        assert_eq!(reply["structuredContent"]["error"], refusal, "{invalid}");
        assert!(
            reply["structuredContent"].get("items").is_none(),
            "{invalid}"
        );
        let text: Value =
            serde_json::from_str(reply["content"][0]["text"].as_str().expect("refusal text"))?;
        assert_eq!(text, reply["structuredContent"], "{invalid}");
    }
    Ok(())
}

/// Trim gates loopback evidence while both native selections retain Find and Related.
#[test]
fn find_code_and_related_code_are_gated_on_mcp_and_read_alike_natively() -> anyhow::Result<()> {
    let root = tempfile::tempdir()?;
    let state = tempfile::tempdir()?;
    let service = common::Service::reviewed(root.path(), state.path(), "project-a");
    common::block_on(common::set_agent_tool(
        &service.control,
        "tools.related.enabled",
        true,
    ))?;
    fs::write(
        root.path().join("tariff.py"),
        "def apply_tariff(total):\n    return total + total // 10\n\n\ndef checkout(items):\n    return apply_tariff(sum(items))\n",
    )?;
    service.index()?;
    let mut session = Session::start(root.path(), state.path())?;
    session.send(json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-11-25","capabilities":{},"clientInfo":{"name":"agent-tools-parity-test","version":"1"}}}))?;
    let initialized = session.receive(1)?;
    let instructions = initialized["result"]["instructions"]
        .as_str()
        .expect("instructions");
    assert!(
        instructions.starts_with("find_code returns where"),
        "{instructions}"
    );
    session.send(json!({"jsonrpc":"2.0","method":"notifications/initialized"}))?;
    session.wait_source_idle()?;
    let mut id = 2;
    for (public, native, args, schema) in [
        (
            "find_code",
            "airk_find_code",
            json!({"query":"apply_tariff"}),
            "airk.agent.find/2",
        ),
        (
            "related_code",
            "airk_related_code",
            json!({"target":"apply_tariff"}),
            "airk.agent.related/1",
        ),
    ] {
        assert!(airk_core::tool_names::on_mcp(public));
        let public_reply = session.read_retry(id, public, args.clone())?;
        common::http::assert_open_read_refused(&public_reply)?;
        id += 1;
        for body in [
            native_payload(&open_call(
                root.path(),
                state.path(),
                "project-a",
                native,
                &args,
            )?)?,
            service.read_tool(native, args)?,
        ] {
            let text = body.to_string();
            assert!(text.contains(schema), "{public}: {text}");
            assert!(text.contains("tariff.py"), "{public}: {text}");
        }
    }
    let invalid = json!({"query":"apply_tariff","limit":0});
    common::http::assert_open_read_refused(&session.call(id, "find_code", invalid.clone())?)?;
    id += 1;
    // Native admission still returns the underlying argument refusal.
    let envelope = open_call(
        root.path(),
        state.path(),
        "project-a",
        "airk_find_code",
        &invalid,
    )?;
    assert_eq!(envelope["isError"], true, "{envelope}");
    let body: Value = serde_json::from_str(
        envelope["content"][0]["text"]
            .as_str()
            .expect("native argument refusal"),
    )?;
    assert_eq!(
        body["error"],
        json!({
            "code":"invalid_arguments",
            "message":"the operation input or its limits are invalid",
            "retryable":false,
        })
    );
    // An earlier tool is refused on MCP (`call` checks UNKNOWN_TOOL) and the service still answers it.
    let kept = session.call(id, "find_definition", json!({"name":"apply_tariff"}))?;
    assert_ne!(kept["result"]["isError"], true, "{kept}");
    Ok(())
}

#[test]
fn file_info_conditional_validators_agree_across_native_and_mcp() -> anyhow::Result<()> {
    let root = tempfile::tempdir()?;
    let state = tempfile::tempdir()?;
    let service = common::Service::reviewed(root.path(), state.path(), "project-a");
    fs::write(
        root.path().join("aurora.py"),
        "def northern_observation():\n    return 71\n",
    )?;
    service.index()?;
    let mut session = Session::start(root.path(), state.path())?;
    session.send(json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-11-25","capabilities":{},"clientInfo":{"name":"original-parity-test","version":"1"}}}))?;
    let initialized = session.receive(1)?;
    assert!(
        initialized["result"]["instructions"]
            .as_str()
            .expect("instructions")
            .len()
            <= 512
    );
    session.send(json!({"jsonrpc":"2.0","method":"notifications/initialized"}))?;
    let payload = |result: Value| -> anyhow::Result<Value> {
        anyhow::ensure!(
            result["result"]["isError"] != true && result.get("error").is_none(),
            "{result}"
        );
        Ok(serde_json::from_str(
            result["result"]["content"][0]["text"]
                .as_str()
                .expect("tool JSON"),
        )?)
    };
    session.wait_source_idle()?;
    // The validator of the open read's own evidence.
    let info = native_payload(&open_call(
        root.path(),
        state.path(),
        "project-a",
        "airk_file_info",
        &json!({"path":"aurora.py"}),
    )?)?;
    let validator = info["read"]["validator"].as_str().expect("validator");
    let unchanged = payload(session.read_retry(
        3,
        "airk_file_info",
        json!({"path":"aurora.py","if_evidence":validator}),
    )?)?;
    assert_eq!(unchanged["read"]["status"], "not_modified");
    assert_eq!(
        unchanged["read"]["publication"],
        info["read"]["publication"]
    );
    Ok(())
}

#[test]
fn concurrent_mcp_agents_share_one_index_and_refresh_after_publication() -> anyhow::Result<()> {
    let root = tempfile::tempdir()?;
    let state = tempfile::tempdir()?;
    let _service = common::Service::reviewed(root.path(), state.path(), "project-a");
    let old_text = "def authenticate():\n    return 'revisionone'\n";
    let new_text = "def authenticate():\n    return 'revisiontwo'\n";
    fs::write(root.path().join("auth.py"), old_text)?;
    let index = || -> anyhow::Result<Value> {
        // Index admission retains one exact request key across bounded metadata replies.
        _service.job(airk_core::service::JobKind::Index);
        _service.settle_reviewed_index(std::time::Instant::now() + Duration::from_secs(90))?;
        common::published_status(root.path(), state.path(), "project-a")
    };
    index()?;
    source_runtime::pause_and_wait(&_service)?;
    let baseline = common::published_status(root.path(), state.path(), "project-a")?;
    let old_generation = baseline["generation"].as_u64().expect("generation");
    let old_publication = baseline["publication"].clone();
    assert!(old_publication["token"].is_string());
    assert!(baseline["scope_observation"].is_object());
    let mut agents = [
        Session::start(root.path(), state.path())?,
        Session::start(root.path(), state.path())?,
    ];
    for agent in &mut agents {
        agent.send(json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-11-25","capabilities":{},"clientInfo":{"name":"shared-index-test","version":"1"}}}))?;
        anyhow::ensure!(
            agent.receive(1)?.get("error").is_none(),
            "initialization failed"
        );
        agent.send(json!({"jsonrpc":"2.0","method":"notifications/initialized"}))?;
    }
    let evidence = |response: Value| -> anyhow::Result<Value> {
        anyhow::ensure!(
            response.get("error").is_none() && response["result"]["isError"] != true,
            "{response}"
        );
        Ok(serde_json::from_str(
            response["result"]["content"][0]["text"]
                .as_str()
                .expect("text"),
        )?)
    };
    // Queries do not acquire or wait for the collection's exclusive writer lock.
    // Activate the native worker first; startup recovery has its own writer gate.
    // U110: both tokenless sessions name the same index, so they observe one
    // open scope; every later read keeps it across the publication.
    let mut expected_scope = Value::Null;
    for agent in &mut agents {
        let ready = evidence(agent.read_retry(
            90,
            "airk_search",
            json!({"query":"authenticate", "mode":"lexical"}),
        )?)?;
        assert_eq!(ready["hits"][0]["text"], old_text);
        assert_eq!(ready["publication"], old_publication);
        assert!(ready["scope_observation"].is_object(), "{ready}");
        if expected_scope.is_null() {
            expected_scope = ready["scope_observation"].clone();
        }
        assert_eq!(ready["scope_observation"], expected_scope);
    }
    let expected_scope = expected_scope;
    let collection = airk_store::service::collection::Collection::existing(
        std::path::Path::new(&_service.project.data_root),
        &_service.project.root,
        &_service.project.collection,
    )?;
    let store = collection.selected_store()?;
    // Read readiness does not promise that native maintenance has released its
    // short writer turn. Wait only for typed OS contention, then retain the
    // actual lock throughout both concurrent reads on every host platform.
    let writer_deadline = std::time::Instant::now() + Duration::from_secs(30);
    let writer_lock = loop {
        match store.lock() {
            Ok(lock) => break lock,
            Err(error)
                if matches!(
                    error.downcast_ref::<std::fs::TryLockError>(),
                    Some(std::fs::TryLockError::WouldBlock)
                ) && std::time::Instant::now() < writer_deadline =>
            {
                std::thread::sleep(Duration::from_millis(5));
            }
            Err(error) => return Err(error.context("acquiring concurrent-reader fixture lock")),
        }
    };
    let barrier = std::sync::Barrier::new(2);
    std::thread::scope(|scope| -> anyhow::Result<()> {
        let readers: Vec<_> = agents
            .iter_mut()
            .map(|agent| {
                scope.spawn(|| -> anyhow::Result<()> {
                    barrier.wait();
                    let payload = evidence(agent.read_retry(
                        2,
                        "airk_search",
                        json!({"query":"authenticate", "mode":"lexical"}),
                    )?)?;
                    assert_eq!(payload["generation"], old_generation);
                    assert_eq!(payload["publication"], old_publication);
                    assert_eq!(payload["collection"], "project-a");
                    assert_eq!(payload["hits"][0]["text"], old_text);
                    Ok(())
                })
            })
            .collect();
        for reader in readers {
            reader.join().expect("reader panicked")?;
        }
        Ok(())
    })?;
    drop(writer_lock);

    fs::write(root.path().join("auth.py"), new_text)?;
    assert!(
        matches!(_service.request(airk_core::service::ControlMethod::Pause{project:_service.project.binding,paused:false}),airk_core::service::ControlResponse::Registered{project} if !project.paused)
    );
    let observations = Mutex::new(Vec::<Value>::new());
    let barrier = std::sync::Barrier::new(3);
    let published = std::thread::scope(|scope| -> anyhow::Result<Value> {
        let readers: Vec<_> = agents
            .iter_mut()
            .map(|agent| {
                scope.spawn(|| -> anyhow::Result<()> {
                    barrier.wait();
                    let mut last_generation = old_generation;
                    for id in 10..42 {
                        let result = agent.call(
                            id,
                            "airk_search",
                            json!({"query":"authenticate", "mode":"lexical"}),
                        )?;
                        if result["result"]["isError"] == true {
                            assert!(
                                common::read_retry::classify(&result["result"]).is_some(),
                                "{result}"
                            );
                            continue;
                        }
                        let payload = evidence(result)?;
                        let generation = payload["generation"].as_u64().expect("generation");
                        assert!(
                            generation >= last_generation,
                            "one reader regressed publication"
                        );
                        last_generation = generation;
                        assert_eq!(payload["scope_observation"], expected_scope);
                        assert_eq!(payload["publication"]["generation"], generation);
                        assert_eq!(
                            payload["publication"]["incarnation"],
                            old_publication["incarnation"]
                        );
                        assert!(payload["publication"]["token"].is_string());
                        assert_eq!(payload["collection"], "project-a");
                        assert_eq!(payload["hits"][0]["citation"]["path"], "auth.py");
                        assert_eq!(
                            payload["hits"][0]["text"],
                            if generation == old_generation {
                                old_text
                            } else {
                                new_text
                            }
                        );
                        observations.lock().unwrap().push(payload);
                    }
                    Ok(())
                })
            })
            .collect();
        barrier.wait();
        // Submit the update once; later observation failure cannot authorize
        // replaying an already accepted native mutation.
        let published = index()?;
        for reader in readers {
            reader.join().expect("reader panicked")?;
        }
        Ok(published)
    })?;
    // One accepted Index may publish lexical evidence and then semantic
    // enrichment. Validate every exact revision, not an obsolete one-job/one-
    // generation assumption. No model or background work is disabled.
    let final_generation = published["generation"].as_u64().expect("final generation");
    assert!(final_generation > old_generation);
    let mut revisions = std::collections::BTreeMap::new();
    revisions.insert(old_generation, old_publication);
    revisions.insert(final_generation, published["publication"].clone());
    let observations = observations.into_inner().unwrap();
    assert!(
        !observations.is_empty(),
        "fanout returned no completed reads"
    );
    for observed in observations {
        let generation = observed["generation"].as_u64().unwrap();
        assert!(
            generation <= final_generation,
            "read exceeded settled final publication"
        );
        if let Some(previous) = revisions.insert(generation, observed["publication"].clone()) {
            assert_eq!(
                previous, observed["publication"],
                "one generation changed exact publication identity"
            );
        }
    }
    let mut shared_hash = None;
    for agent in &mut agents {
        let payload = evidence(agent.read_retry(
            100,
            "airk_search",
            json!({"query":"authenticate", "mode":"lexical"}),
        )?)?;
        assert_eq!(payload["generation"], published["generation"]);
        assert_eq!(payload["hits"][0]["text"], new_text);
        let hash = payload["hits"][0]["citation"]["content_hash"].clone();
        assert!(hash.as_str().is_some());
        if let Some(expected) = &shared_hash {
            assert_eq!(&hash, expected);
        }
        shared_hash = Some(hash);
    }
    Ok(())
}

#[test]
fn mcp_offers_its_exact_subset_and_native_reads_match_every_other_tool() -> anyhow::Result<()> {
    fn stable(value: &mut Value) {
        match value {
            Value::Object(fields) => {
                for key in [
                    "request_id",
                    "observed_unix_ms",
                    "cache_age_ms",
                    "cached",
                    "observed_from_unix_ms",
                    "observed_to_unix_ms",
                ] {
                    fields.remove(key);
                }
                common::native::drop_freshness_report_time(fields);
                fields.values_mut().for_each(stable);
            }
            Value::Array(rows) => rows.iter_mut().for_each(stable),
            _ => {}
        }
    }
    let root = tempfile::tempdir()?;
    let state = tempfile::tempdir()?;
    let service = common::Service::reviewed(root.path(), state.path(), "project-a");
    fs::write(
        root.path().join("auth.py"),
        "import os\ndef authenticate():\n    return True\n",
    )?;
    fs::write(
        root.path().join("notes.md"),
        "# Authentication\nUse the authenticate function.\n",
    )?;
    fs::write(
        root.path().join("logo.svg"),
        "<svg viewBox=\"0 0 10 10\"><path id=\"logo\"/></svg>",
    )?;
    fs::write(
        root.path().join("requirements.md"),
        "# Architecture\n\n## Requirements\n\nREQ-1: The interface must be accessible in at most 200 ms by 13 October 2026.\n",
    )?;
    // This fixture exercises broad document facts retained by Rich Structure.
    // Initial native setup may still update the model policy. Complete that
    // accepted work before capturing this fixture's first configuration CAS.
    service.settle_reviewed_index(std::time::Instant::now() + Duration::from_secs(90))?;
    service.configure(airk_cli::service_configuration::Draft::Detail {
        level: airk_core::extraction::IndexDetail::Balanced,
    });
    service.index()?;
    let mut session = Session::start(root.path(), state.path())?;
    session.send(json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-11-25","capabilities":{},"clientInfo":{"name":"airk-test","version":"1"}}}))?;
    assert_eq!(session.receive(1)?["result"]["serverInfo"]["name"], "airk");
    session.send(json!({"jsonrpc":"2.0","method":"notifications/initialized"}))?;
    session.send(json!({"jsonrpc":"2.0","id":2,"method":"tools/list"}))?;
    let listed = session.receive(2)?;
    let tools = listed["result"]["tools"].as_array().expect("tools");
    let airk_core::service::ControlResponse::ToolsCatalog { document } =
        service.request(airk_core::service::ControlMethod::ToolsCatalog {
            detail: airk_core::service::ToolsCatalogDetail::List { schemas: true },
        })
    else {
        anyhow::bail!("the owner tool catalog is unavailable");
    };
    let catalog: Value = serde_json::from_str(&document)?;
    let owner_tools = catalog["tools"].as_array().expect("owner tools");
    common::assert_owner_tool_catalog_names(owner_tools);
    assert_query_scope_metadata_tool(owner_tools, "query_scope", true);
    assert_local_mcp_catalog_names(tools);

    // Decision 82 (Core Workbench READ_CONTRACT.md, Cross-index project
    // browsing) keeps the MCP list at /1. The owner catalog also offers
    // project_list with its /2 result through the same native read owner.
    use airk_core::workbench_records::reads::{
        NativeReadWorkRequest, NativeReadWorkResponse, ReadWorkRequest, ReadWorkResponse,
    };
    common::assert_read_work_catalog_schemas::<NativeReadWorkRequest, NativeReadWorkResponse>(
        owner_tools,
    );
    common::assert_read_work_catalog_schemas::<ReadWorkRequest, ReadWorkResponse>(tools);
    let owner_results = &common::catalog_tool(owner_tools, "read_work")["outputSchema"]["$defs"];
    let agent_results = &common::catalog_tool(tools, "read_work")["outputSchema"]["$defs"];
    for results in [owner_results, agent_results] {
        assert_eq!(
            results["WorkListVersion"]["enum"],
            json!(["airk.workbench.read-work-list/1"])
        );
    }
    assert_eq!(
        owner_results["ProjectWorkListVersion"]["enum"],
        json!(["airk.workbench.read-work-list/2"])
    );
    assert!(agent_results.get("ProjectWorkListVersion").is_none());
    assert_eq!(
        common::catalog_tool(owner_tools, "trail_query"),
        common::catalog_tool(tools, "trail_query")
    );
    let names: std::collections::BTreeSet<_> = tools
        .iter()
        .map(|tool| tool["name"].as_str().unwrap())
        .collect();
    // MCP offers no query_scope (27 November 2026); the owner catalog keeps it.
    assert!(!tools.iter().any(|tool| tool["name"] == "query_scope"));
    // MCP lists a subset of the complete owner catalog: exactly the tools it
    // offers (27 November 2026). The service keeps every other operation.
    let owner_names: std::collections::BTreeSet<_> = owner_tools
        .iter()
        .map(|tool| tool["name"].as_str().unwrap())
        .collect();
    for name in &names {
        assert!(
            owner_names.contains(airk_core::tool_names::catalog_name(name)),
            "MCP tool {name} missing from the owner catalog"
        );
        assert!(airk_core::tool_names::on_mcp(name), "MCP lists {name}");
    }
    let drafts = [
        "draft_search",
        "draft_strategy",
        "draft_plan",
        "suggest_view",
    ];
    for tool in tools {
        assert_eq!(
            tool["annotations"]["readOnlyHint"],
            json!(!drafts.contains(&tool["name"].as_str().unwrap()))
        );
    }
    source_runtime::pause_and_wait(&session._service)?;
    for (i, name, args) in [
        (
            3,
            "airk_symbols",
            json!({"name":"authenticate","language":"python"}),
        ),
        (4, "airk_imports", json!({"path_prefix":"auth"})),
        (5, "airk_outline", json!({"path":"auth.py"})),
        (
            6,
            "airk_document_facts",
            json!({"language":"svg","name":"id=logo"}),
        ),
        (7, "airk_file_info", json!({"path":"auth.py"})),
        (8, "airk_context", json!({"path":"auth.py","line":2})),
        (9, "airk_references", json!({"name":"authenticate"})),
        (
            10,
            "airk_search",
            json!({"query":"authenticate", "mode":"lexical"}),
        ),
        (11, "airk_list_files", json!({})),
        (12, "airk_status", json!({})),
        (13, "airk_capabilities", json!({})),
        (
            14,
            "airk_read_file",
            json!({"path":"auth.py","start_line":2,"end_line":3}),
        ),
        (
            15,
            "airk_code_facts",
            json!({"name":"authenticate","kind":"definition","compact":false}),
        ),
        (
            16,
            "airk_relationships",
            json!({"symbol":"file:auth.py","direction":"outgoing","kind":"import"}),
        ),
    ] {
        let result = if name == "airk_status" {
            let project = airk_kernel::service_projects::registration(
                root.path(),
                state.path(),
                "project-a",
            )?;
            session.published_status(i, &project.binding.to_string())?
        } else {
            session.read_retry(i, name, args.clone())?
        };
        assert!(result.get("error").is_none(), "{name}: {result}");
        assert_ne!(result["result"]["isError"], true, "{name}: {result}");
        let payload: Value = serde_json::from_str(
            result["result"]["content"][0]["text"]
                .as_str()
                .expect("JSON payload"),
        )?;
        let mut direct: Value = if name == "airk_status" {
            common::published_status(root.path(), state.path(), "project-a")?
        } else {
            // U110: the native open read, the service path HTTPS MCP takes.
            let envelope = open_call(root.path(), state.path(), "project-a", name, &args)?;
            serde_json::from_str(envelope["content"][0]["text"].as_str().unwrap())?
        };
        if name != "airk_status" {
            // Status includes changing quota/usage observations.
            let mut expected = payload.clone();
            for value in [&mut direct, &mut expected] {
                stable(value);
            }
            assert_eq!(direct, expected, "native/MCP result mismatch for {name}");
        }
        if name != "airk_capabilities" {
            assert_eq!(
                payload
                    .get("collection")
                    .or_else(|| payload["evidence"].get("collection"))
                    .or_else(|| payload["publication"].get("collection"))
                    .or_else(|| payload["current_publication"].get("collection")),
                Some(&json!("project-a"))
            );
        }
        if name == "airk_symbols" {
            assert_eq!(payload["items"][0]["name"], "authenticate");
        }
        if name == "airk_document_facts" {
            assert_eq!(payload["items"][0]["name"], "id=logo");
        }
        if name == "airk_code_facts" {
            assert_eq!(payload["items"][0]["code"]["basis"], "syntax");
            assert!(
                payload["items"][0]["code"]["signature"]
                    .as_str()
                    .expect("signature")
                    .contains("authenticate")
            );
        }
        if name == "airk_relationships" {
            assert_eq!(payload["items"][0]["resolution"], "syntax_candidate");
        }
    }
    let budget = session.call(
        20,
        "airk_search",
        json!({"query":"authenticate","max_bytes":999999}),
    )?;
    assert_eq!(budget["result"]["isError"], true);
    let escape = session.call(
        21,
        "airk_read_file",
        json!({"path":"../outside","start_line":1,"end_line":1}),
    )?;
    assert_eq!(escape["result"]["isError"], true);
    let unknown = session.call(
        22,
        "airk_symbols",
        json!({"name":"authenticate","unsupported":true}),
    )?;
    assert!(unknown.get("error").is_some() || unknown["result"]["isError"] == true);
    let requirements = session.read_retry(
        30,
        "airk_document_facts",
        json!({"kind":"requirement","path_prefix":"requirements","compact":false}),
    )?;
    assert_ne!(requirements["result"]["isError"], true);
    let payload: Value = serde_json::from_str(
        requirements["result"]["content"][0]["text"]
            .as_str()
            .expect("JSON"),
    )?;
    assert_eq!(payload["items"].as_array().expect("facts").len(), 1);
    assert_eq!(payload["items"][0]["document"]["requirement_id"], "REQ-1");
    assert_eq!(
        payload["items"][0]["document"]["quantities"][0]["comparator"],
        "lte"
    );
    assert_eq!(
        payload["items"][0]["document"]["dates"][0]["normalized"],
        "2026-10-13"
    );
    assert_eq!(payload["items"][0]["citation"]["start_line"], 5);
    Ok(())
}

#[test]
fn only_a_derived_report_loses_its_freshness_time() {
    let reply = |state: &str| serde_json::json!({"freshness":{"describes":"folder","state":state,"checked_unix_ms":7}});
    let without_time = |mut value: Value| {
        common::native::drop_freshness_report_time(value.as_object_mut().unwrap());
        value["freshness"].get("checked_unix_ms").is_none()
    };
    assert!(without_time(reply("unknown")));
    assert!(!without_time(reply("current")));
    assert!(!without_time(
        serde_json::json!({"freshness":{"checked_unix_ms":7}})
    ));
}

#[path = "support/current_recovery.rs"]
mod current_recovery;

#[test]
fn held_selection_manifest_preserves_same_read_hint_through_both_native_routes()
-> anyhow::Result<()> {
    fn hint(reply: &Value, expected_scope: &Value) -> anyhow::Result<()> {
        anyhow::ensure!(reply.is_object() && reply["isError"] == true, "{reply}");
        let blocks = reply["content"]
            .as_array()
            .ok_or_else(|| anyhow::anyhow!("{reply}"))?;
        anyhow::ensure!(blocks.len() == 1 && blocks[0]["type"] == "text", "{reply}");
        let value: Value = serde_json::from_str(
            blocks[0]["text"]
                .as_str()
                .ok_or_else(|| anyhow::anyhow!("{reply}"))?,
        )?;
        // U110 annotates successful open reads. A refusal reports its exact
        // selection observation in the retry receipt.
        anyhow::ensure!(
            value
                == json!({"status":"retry","retryable":true,"code":"selection_busy",
            "retry_after_ms":25,"action":"repeat_same_request", "scope_observation":expected_scope}),
            "{reply}"
        );
        Ok(())
    }
    let root = tempfile::tempdir()?;
    let data = tempfile::tempdir()?;
    let original = "QuotaLedgerSentinel original retained source.\n";
    fs::write(root.path().join("one.txt"), original)?;
    let service = common::Service::reviewed(root.path(), data.path(), "project-a");
    // Settle the initial publication before pinning the read and its scope.
    service.settle_reviewed_index(std::time::Instant::now() + Duration::from_secs(90))?;
    service.job(airk_core::service::JobKind::Index);
    assert!(
        matches!(service.request(airk_core::service::ControlMethod::Pause {
        project: service.project.binding, paused: true
    }), airk_core::service::ControlResponse::Registered { project } if project.paused)
    );
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()?;
    // The reviewed fixture's window selection, read through the pipe.
    let direct = common::pipe::PipeTools::window(&service.control, service.window()?);
    let args = json!({"response_mode":"full"});
    let baseline = runtime.block_on(airk_mcp::remote::call_observed(
        direct.as_ref(),
        "airk_diagnostics".into(),
        args.as_object().unwrap().clone(),
    ))?;
    anyhow::ensure!(baseline["isError"] != true, "{baseline}");
    let baseline: Value = serde_json::from_str(baseline["content"][0]["text"].as_str().unwrap())?;
    let expected_scope = baseline["scope_observation"].clone();
    anyhow::ensure!(expected_scope.is_object(), "{baseline}");
    let publication = baseline["publication"]["token"].clone();
    anyhow::ensure!(publication.is_string(), "{baseline}");
    // Diagnostics stays on the native pipe. The open reads select the
    // fixture Index by name, and the scoped reads use its granted window.
    let open_pipe = service.open_tools();
    let read_open = |args: &Value| {
        runtime.block_on(airk_mcp::remote::call_observed(
            open_pipe.as_ref(),
            "airk_diagnostics".into(),
            args.as_object().unwrap().clone(),
        ))
    };
    let warm = native_payload(&read_open(&args)?)?;
    let open_observation = warm["scope_observation"].clone();
    anyhow::ensure!(open_observation.is_object(), "{warm}");
    let open_scope = warm["read_scope"].clone();
    anyhow::ensure!(open_scope["source"] == "named", "{warm}");
    assert_eq!(warm["publication"]["token"], publication);
    // Read selection acquires the published collection manifest's shared
    // lock. Funding ledger contention belongs to the write path.
    let manifest = fs::OpenOptions::new().read(true).write(true).open(
        std::path::Path::new(&service.project.data_root)
            .join("collections-1.4")
            .join("project-a")
            .join("manifest.lock"),
    )?;
    let until = std::time::Instant::now() + Duration::from_secs(5);
    loop {
        match manifest.try_lock() {
            Ok(()) => break,
            Err(fs::TryLockError::WouldBlock) if std::time::Instant::now() < until => {
                std::thread::sleep(Duration::from_millis(5))
            }
            Err(error) => return Err(error.into()),
        }
    }
    for mode in ["terse", "full"] {
        let args = json!({"response_mode":mode});
        // native read: exactly once while holding the real manifest, so a typed
        // complete rejection is observed rather than hidden by fixture retries.
        let native = runtime.block_on(airk_mcp::remote::call_observed(
            direct.as_ref(),
            "airk_diagnostics".into(),
            args.as_object().unwrap().clone(),
        ))?;
        hint(&native, &expected_scope)?;
        // native read: the open read, once, under the held lock.
        let native_open = read_open(&args)?;
        hint(&native_open, &open_observation)?;
    }
    manifest.unlock()?;
    drop(manifest);
    let args = json!({"response_mode":"full"});
    let recovered = runtime.block_on(airk_mcp::remote::call_observed(
        direct.as_ref(),
        "airk_diagnostics".into(),
        args.as_object().unwrap().clone(),
    ))?;
    anyhow::ensure!(recovered["isError"] != true, "{recovered}");
    let recovered: Value = serde_json::from_str(recovered["content"][0]["text"].as_str().unwrap())?;
    assert_eq!(recovered["publication"]["token"], publication);
    assert_eq!(fs::read_to_string(root.path().join("one.txt"))?, original);
    Ok(())
}
