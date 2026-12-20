// SPDX-License-Identifier: Apache-2.0
//! Live review and agent facts through the I4-owned service and real I1–I3 boundaries.
use super::super::*;
use airk_core::{
    agent_assist::settings::{SettingChange, SettingsApply},
    scoped_reads::{ScopeObservation, SelectionOwnerKind},
    service::ToolResponseMode,
    service_http::EndpointDescriptor,
};
use bytes::Bytes;
use common::i4_fixture::{I4Fixture, I4Service};
use http_body_util::{BodyExt, Full};
use hyper::client::conn::http1;
use hyper_util::rt::TokioIo;

const PATTERN: &str = "workbench.review.testPathPattern";

#[test]
fn management_impact_compares_live_i4_transports() -> Result<()> {
    let parent = std::env::temp_dir().canonicalize()?;
    let companion =
        std::env::var_os("AIRK_TEST_I4_AIRKCTL").context("I4 CLI image was not provisioned")?;
    let mut installation = I4Fixture::prepare(&parent, Path::new(&companion))?;
    let fixture = Fixture::prepare_topology(
        RuntimeTopology {
            dedicated_is_indexed: false,
            count: 3,
            removed_last_parent: None,
            shared: false,
            same_source_aliases: false,
            agent_code: true,
        },
        Some((&installation.airk, &installation.control)),
    )?;
    installation.set_source_git_owner(fixture.owner.path());
    let registered = &fixture.registrations[2];
    let root = Path::new(&registered.root);
    fs::write(
        root.join("api/probe_spec.ts"),
        "export function shouldCoverProbe() {}\n",
    )?;
    fs::write(
        root.join("Cargo.toml"),
        "[package]\nname = \"impact_fixture\"\nversion = \"0.1.0\"\nedition = \"2024\"\n[lib]\npath = \"api/probe.rs\"\n",
    )?;
    fs::create_dir(root.join("tests"))?;
    fs::write(
        root.join("tests/impact_probe.rs"),
        concat!(
            "#[test]\nfn covers_probe() {\n",
            "    std::fs::write(concat!(env!(\"CARGO_MANIFEST_DIR\"), \"/test-executed\"), b\"started\").unwrap();\n",
            "    assert_eq!(impact_fixture::wb_probe(), 20);\n}\n",
        ),
    )?;
    for n in 0..16 {
        fs::write(
            root.join(format!("api/paged_{n:02}.md")),
            "# Paging witness\n",
        )?;
    }
    let kernel = airk_kernel::Kernel::open_service_collection(
        root,
        Some(PathBuf::from(&registered.data_root)),
        &registered.collection,
    )?;
    kernel.index()?;
    drop(kernel);
    let service = installation.start()?;
    let mut receipts = Vec::new();
    let result = common::block_on(exercise(&fixture, &service, &mut receipts));
    if let Some(path) = std::env::var_os("AIRK_IMPACT_RECEIPT") {
        let target = fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(path)?;
        serde_json::to_writer_pretty(target, &receipts)?;
    }
    let shutdown = service.shutdown();
    result.and(shutdown)
}

struct Transports<'a> {
    control: &'a Path,
    project: QueryProjectId,
    window: pipe::Window,
    editor: AgentParitySession,
    endpoint: &'a EndpointDescriptor,
}

impl<'a> Transports<'a> {
    async fn new(
        fixture: &'a Fixture,
        endpoint: &'a EndpointDescriptor,
        project: QueryProjectId,
        indexes: Vec<IndexId>,
    ) -> Result<Self> {
        let control = &fixture.control;
        let window = pipe::open_window(control, "Impact fixture", indexes, vec![project]).await?;
        let mut editor = AgentParitySession::start(fixture)?;
        let selected = editor.call(json!({"scope_select":{"selection":window.selection}}))?;
        ensure!(
            selected["status"] == "scope",
            "I2 Impact scope refused: {selected}"
        );
        Ok(Self {
            control,
            project,
            window,
            editor,
            endpoint,
        })
    }

    async fn request(&self, operation: &str, input: &Value) -> Result<Value> {
        let token = airk_ipc::http_access::load(self.control, self.endpoint)?;
        let port = self.endpoint.url.port();
        let host = format!("127.0.0.1:{port}");
        let peer = tokio::net::TcpStream::connect((std::net::Ipv4Addr::LOCALHOST, port)).await?;
        let (mut client, connection) = http1::handshake(TokioIo::new(peer)).await?;
        let connection = tokio::spawn(connection);
        let reply = client
            .send_request(
                hyper::Request::post(format!(
                    "/admin/api/v1/spaces/{}/call/{operation}",
                    self.project
                ))
                .header("host", &host)
                .header("origin", format!("http://{host}"))
                .header("authorization", format!("Bearer {token}"))
                .header("x-airk-request", "1")
                .header("content-type", "application/json")
                .body(Full::new(Bytes::from(input.to_string())))?,
            )
            .await?;
        let status = reply.status();
        let envelope: Value =
            serde_json::from_slice(&reply.into_body().collect().await?.to_bytes())?;
        drop(client);
        connection.await??;
        ensure!(
            status.is_success() && envelope["ok"] == true && envelope["operation"] == operation,
            "I3 {operation} refused: {envelope}"
        );
        Ok(envelope["result"].clone())
    }

    async fn observe(
        &mut self,
        tool: &str,
        args: Value,
        disabled: bool,
        receipts: &mut Vec<Value>,
    ) -> Result<Value> {
        let packed = args.to_string();
        let argv = ["--output", "json", "tools", "call", tool, "--args", &packed];
        let cli = Ctl::new()
            .without_installation()
            .arg("--service-runtime-dir")
            .arg(self.control)
            .window(self.window.clone())
            .env("AIRK_MCP_RESPONSE_MODE", "full")
            .args(argv)
            .output()?;
        let cli_body: Value = serde_json::from_slice(&cli.stdout)
            .with_context(|| format!("{tool} CLI: {}", String::from_utf8_lossy(&cli.stderr)))?;
        let editor = self
            .editor
            .call(json!({"invoke":{"argv":argv,"deadline_ms":30000}}))?;
        let editor_body = serde_json::from_str(
            editor["stdout"]
                .as_str()
                .with_context(|| format!("{tool} I2: {editor}"))?,
        )?;
        let input = json!({"selection":self.window.selection,"method":{"tools_call":{
            "tool":tool,"arguments":args,"selection":"admin","response_mode":"full","usage_client":"unknown"
        }}});
        let browser = self.request("search.call", &input).await?;
        let native = crate::common::registry::request(
            self.control,
            ControlMethod::ToolsCall {
                tool: tool.to_owned(),
                arguments: args.as_object().context("Impact arguments")?.clone(),
                selection: self.window.tool_selection(),
                response_mode: ToolResponseMode::Full,
                usage_client: airk_core::usage::ClientFamily::Unknown,
                read_attempt: None,
            },
        )
        .await?;
        let ControlResponse::ToolResult { result: native } = native else {
            anyhow::bail!(
                "{tool} I1 did not return a native envelope: {}",
                serde_json::to_string(&native)?
            );
        };
        receipts.push(
            json!({"operation":tool,"arguments":args,"cli_argv":argv,"cli":cli_body,
            "editor":editor,"browser_request":input,"browser":browser,"native":native}),
        );
        ensure!(
            browser["status"] == "tool_result",
            "{tool} I3 denied: {browser}"
        );
        assert_eq!(cli.status.success(), !disabled, "{tool}: {cli_body}");
        assert_eq!(editor["exit_code"] == 0, !disabled, "{tool}: {editor}");
        if disabled {
            let error: Value = serde_json::from_slice(&cli.stderr)?;
            assert_eq!(error["code"], "tool_disabled", "{error}");
            assert_eq!(editor["error"]["code"], "tool_disabled", "{editor}");
        }
        let expected = comparison(&native, SelectionOwnerKind::Window)?;
        for (name, value, owner) in [
            ("CLI", cli_body, SelectionOwnerKind::Window),
            ("I2", editor_body, SelectionOwnerKind::Window),
            ("I3", browser["result"].clone(), SelectionOwnerKind::Admin),
        ] {
            let actual = comparison(&value, owner)?;
            if let Some(difference) = first_difference(
                &expected["structuredContent"],
                &actual["structuredContent"],
                "/structuredContent",
            )
            .or_else(|| first_difference(&expected, &actual, ""))
            {
                anyhow::bail!("{tool} {name} differs at {difference}");
            }
        }
        Ok(native)
    }
}

fn impact_body(value: &Value) -> Result<Value> {
    if value["structuredContent"]["schema"] == "airk.workbench.review/1" {
        // A review page retains multiple complete native reads. Its 3 MiB
        // body limit is independent of the ordinary single-read allocation.
        body_with_budgets(
            value,
            3 * 1024 * 1024,
            airkctl::contract::MAX_RESPONSE_FRAME_BYTES,
        )
    } else {
        body(value)
    }
}

fn comparison(value: &Value, owner: SelectionOwnerKind) -> Result<Value> {
    fn scope(value: &mut Value, owner: SelectionOwnerKind) -> Result<()> {
        if let Some(observed) = value.get_mut("scope_observation") {
            let evidence: ScopeObservation = serde_json::from_value(observed.clone())?;
            evidence.validate()?;
            assert_eq!(evidence.selection.owner, owner);
            observed["fingerprint"] = json!("<scope fingerprint>");
            observed["selection"]["owner"] = json!("<selection owner>");
            observed["selection"]["scope_identity"] = json!("<scope identity>");
        }
        Ok(())
    }
    let mut view = value.clone();
    let mut logical = impact_body(value)?;
    if logical["schema"] == airk_core::combined_reads::COMBINED_READ_SCHEMA {
        let delivery = logical["delivery_observation"].clone();
        logical = logical_comparison_copy(&logical)?;
        logical["delivery_observation"] = delivery;
        for member in logical["members"]
            .as_array_mut()
            .context("combined Impact members")?
        {
            member["result"] = comparison(&member["result"], owner)?;
        }
        assert_eq!(logical["selection"]["selection"]["owner"], json!(owner));
        for pointer in [
            "/selection/selection/owner",
            "/selection/selection/scope_identity",
            "/selection/identity",
            "/publication_vector/authority",
            "/delivery_observation/receipt/scope_identity",
        ] {
            if let Some(field) = logical.pointer_mut(pointer) {
                *field = json!("<owner-plane identity>");
            }
        }
        logical = stable(logical)?;
    }
    if let Some(files) = logical.get_mut("files").and_then(Value::as_array_mut)
        && value["structuredContent"]["schema"] == "airk.workbench.review/1"
    {
        for file in files {
            for read in file["reads"]
                .as_array_mut()
                .context("review native receipts")?
            {
                read["response"] = comparison(&read["response"], owner)?;
            }
        }
    }
    airk_core::verification::validate_projection(&logical)?;
    let scoped = logical.get("scope_observation").is_some();
    if logical["source_verification"]["schema"] == "airk.saved-source-verification/1" {
        let proof = &logical["source_verification"];
        let receipt: airk_core::verification::VerificationReceipt =
            serde_json::from_value(proof.clone())?;
        let mut before_receipt = logical.clone();
        before_receipt
            .as_object_mut()
            .context("verified native body")?
            .remove("source_verification");
        let budget = airk_core::verification::receipt_budget_for_reply(&before_receipt)?;
        assert_eq!(receipt.limits.receipt_bytes_budget, budget);
        airk_core::index_catalog::encoded_size(proof, budget)?;
    }
    scope(&mut logical, owner)?;
    if let Some(id) = logical.get("request_id") {
        let _: Incarnation = serde_json::from_value(id.clone())?;
        logical
            .as_object_mut()
            .context("native body")?
            .remove("request_id");
    }
    if let Some(freshness) = logical.get_mut("freshness").and_then(Value::as_object_mut) {
        freshness.remove("observed_unix_ms");
    }
    if let Some(verification) = logical
        .get_mut("source_verification")
        .filter(|value| value["schema"] == "airk.saved-source-verification/1")
        .and_then(Value::as_object_mut)
    {
        if scoped {
            // Verification digests include the lease-specific scoped fingerprint.
            // Scope membership, publication, source refs and source bytes stay literal.
            verification.remove("scope_digest");
            verification.remove("selection_digest");
            verification
                .get_mut("limits")
                .and_then(Value::as_object_mut)
                .context("verification limits")?
                .remove("receipt_bytes_budget");
        }
        verification.remove("observed_from_unix_ms");
        verification.remove("observed_to_unix_ms");
        if let Some(sources) = verification
            .get_mut("sources")
            .and_then(Value::as_array_mut)
        {
            for source in sources {
                let captured = source
                    .as_object_mut()
                    .context("native verification source")?;
                captured.remove("observed_from_unix_ms");
                captured.remove("observed_to_unix_ms");
            }
        }
    }
    if value.get("structuredContent").is_some() {
        view["structuredContent"] = logical.clone();
    }
    if let Some(text) = value.pointer("/content/0/text").and_then(Value::as_str) {
        let mirrored: Value = serde_json::from_str(text)?;
        ensure!(
            mirrored == impact_body(value)?,
            "native text and structured content differ"
        );
        // Compare logical fields after checking the unmodified text mirror.
        view["content"][0]["text"] = logical;
    }
    Ok(view)
}

async fn settings(control: &Path, key: &str, value: Value, refusal: Option<&str>) -> Result<()> {
    let ControlResponse::AgentSettings { document } = crate::common::registry::request(
        control,
        ControlMethod::AgentSettings {
            section: String::new(),
        },
    )
    .await?
    else {
        anyhow::bail!("Impact settings unavailable");
    };
    let revision = document.revision;
    let response = crate::common::registry::request(
        control,
        ControlMethod::AgentSettingsApplyOwner {
            request: SettingsApply {
                expected_revision: revision.clone(),
                section: String::new(),
                changes: vec![SettingChange {
                    key: key.to_owned(),
                    value: Some(value),
                }],
                restore_all: false,
                remove_section: false,
            },
        },
    )
    .await?;
    if let Some(code) = refusal {
        let raw = serde_json::to_value(&response)?;
        assert_eq!(raw["code"], code, "{raw}");
        let ControlResponse::AgentSettings { document } = crate::common::registry::request(
            control,
            ControlMethod::AgentSettings {
                section: String::new(),
            },
        )
        .await?
        else {
            anyhow::bail!("Impact revised settings unavailable");
        };
        assert_eq!(document.revision, revision);
    } else {
        ensure!(
            matches!(response, ControlResponse::AgentSettings { .. }),
            "Impact owner settings refused: {}",
            serde_json::to_string(&response)?
        );
    }
    Ok(())
}

async fn exercise(fixture: &Fixture, service: &I4Service, receipts: &mut Vec<Value>) -> Result<()> {
    assert_eq!(fixture.control, service.installation().control);
    let http = http::HttpMcpSession::start(&fixture.control, http::Scope::none())?;
    let mut read = Transports::new(
        fixture,
        &http.endpoint,
        fixture.projects[2],
        vec![fixture.indexes[2]],
    )
    .await?;
    for (tool, key, args) in [
        (
            "session_map",
            "tools.map.enabled",
            json!({"focus":"components","response_mode":"full"}),
        ),
        (
            "covering_tests",
            "tools.coveringTests.enabled",
            json!({"path":"api/probe.rs","symbol":"wb_probe","response_mode":"full"}),
        ),
        (
            "related_code",
            "tools.related.enabled",
            json!({"target":"wb_probe","purpose":"trace","detail":true,"response_mode":"full"}),
        ),
    ] {
        let off = read.observe(tool, args.clone(), true, receipts).await?;
        assert_eq!(body(&off)?["error"]["code"], "tool_disabled");
        set_agent_tool(&fixture.control, key, true).await?;
        let on = read.observe(tool, args, false, receipts).await?;
        assert_eq!(on["isError"], false, "{on}");
        if tool == "covering_tests" {
            let covering = body(&on)?;
            assert!(
                covering["commands"]
                    .as_array()
                    .is_some_and(|commands| commands.iter().any(|command| {
                        command["command"]
                            .as_str()
                            .is_some_and(|command| command.contains("cargo test"))
                    })),
                "{covering}"
            );
        }
    }
    settings(&fixture.control, "map.budget.under500", json!(123), None).await?;
    settings(&fixture.control, "map.parts.repository", json!(false), None).await?;
    let map = read
        .observe(
            "session_map",
            json!({"focus":"full","response_mode":"full"}),
            false,
            receipts,
        )
        .await?;
    let map = body(&map)?;
    verify_screen_context(fixture, &read, &map, receipts).await?;
    assert_eq!(map["budget_tokens"], 123);
    assert!(
        map["approximate_tokens"]
            .as_u64()
            .is_some_and(|tokens| tokens <= 123)
    );
    assert!(
        !map["text"]
            .as_str()
            .context("session map text")?
            .contains("What it is")
    );

    let mut public = McpSession::start_scope(fixture, http::Scope::indexes([fixture.indexes[2]]))?;
    let catalog = public.request(71, "tools/list", json!({}))?;
    let tools = listed_tools(&catalog)?;
    assert!(tools.iter().any(|tool| tool == "related_code"));
    assert!(!tools.iter().any(|tool| matches!(
        tool.as_str(),
        "session_map" | "covering_tests" | "review_changes"
    )));
    let related_args =
        json!({"target":"wb_probe","purpose":"trace","detail":true,"response_mode":"full"});
    let public_result = public.call_mcp(72, "related_code", related_args.clone())?;
    http::assert_open_read_refused(&public_result)?;
    let cli = Ctl::new()
        .without_installation()
        .arg("--service-runtime-dir")
        .arg(&fixture.control)
        .args([
            "--output",
            "json",
            "tools",
            "call",
            "related_code",
            "--index",
            &fixture.indexes[2].to_string(),
            "--args",
            &related_args.to_string(),
        ])
        .output()?;
    assert!(
        cli.status.success(),
        "open CLI related: {}",
        String::from_utf8_lossy(&cli.stderr)
    );
    let cli: Value = serde_json::from_slice(&cli.stdout)?;
    let pipe = public.pipe(fixture, "related_code", &related_args).await?;
    assert_parity(
        "Impact Related open pipe and native CLI",
        &body(&pipe)?,
        &body(&cli)?,
    )?;
    receipts.push(json!({"open_related_arguments":related_args,"public":public_result,"open_cli":cli,"public_catalog":catalog}));

    settings(&fixture.control, PATTERN, json!(r"_spec\.ts$"), None).await?;
    settings(
        &fixture.control,
        PATTERN,
        json!("["),
        Some("settings_invalid_value"),
    )
    .await?;

    let manual = json!({"format":"paths","text":"api/probe.rs\napi/probe_spec.ts"});
    let diff = json!({"format":"diff","text":concat!(
        "diff --git a/api/probe.rs b/api/probe.rs\n--- a/api/probe.rs\n+++ b/api/probe.rs\n@@ -1 +1 @@\n-old\n+new\n",
        "diff --git a/api/probe_spec.ts b/api/probe_spec.ts\n--- a/api/probe_spec.ts\n+++ b/api/probe_spec.ts\n@@ -1 +1 @@\n-old\n+new\n",
    )});
    let editor = json!({"format":"editor_git","files":[
        {"path":"api/probe.rs","change":"modified","staged":true,"unstaged":true,"dirty":true},
        {"path":"api/probe_spec.ts","change":"modified","unstaged":true},
    ]});
    let open_args = json!({"view":"changes","input":manual});
    let open_cli = Ctl::new()
        .without_installation()
        .arg("--service-runtime-dir")
        .arg(&fixture.control)
        .args([
            "--output",
            "json",
            "tools",
            "call",
            "review_changes",
            "--index",
            &fixture.indexes[2].to_string(),
            "--args",
            &open_args.to_string(),
        ])
        .output()?;
    assert!(
        open_cli.status.success(),
        "named CLI review: {}",
        String::from_utf8_lossy(&open_cli.stderr)
    );
    let open_cli: Value = serde_json::from_slice(&open_cli.stdout)?;
    let open_native = pipe_read(
        fixture,
        http::Scope::indexes([fixture.indexes[2]]).open_selection(),
        "review_changes",
        &open_args,
    )
    .await?
    .map_err(|refusal| anyhow::anyhow!("named native review refused: {refusal}"))?;
    let cli_comparison = comparison(&open_cli, SelectionOwnerKind::Agent)?;
    let native_comparison = comparison(&open_native, SelectionOwnerKind::Agent)?;
    if let Some(difference) = first_difference(&cli_comparison, &native_comparison, "") {
        anyhow::bail!("named CLI/native review differs at {difference}");
    }
    receipts.push(
        json!({"open_review_request":open_args,"open_cli":open_cli,"open_native":open_native}),
    );
    let tests = read
        .observe(
            "review_changes",
            json!({"view":"tests","input":manual}),
            false,
            receipts,
        )
        .await?;
    let tests = impact_body(&tests)?;
    assert_eq!(tests["files"][0]["reads"].as_array().unwrap().len(), 2);
    assert_eq!(tests["files"][1]["test_candidate"], true);
    assert_eq!(tests["tests_executed"], 0);
    let mut retained = Vec::new();
    for (view, input) in [("impact", manual), ("impact", diff), ("impact", editor)] {
        let args = json!({"view":view,"input":input});
        let result = read
            .observe("review_changes", args.clone(), false, receipts)
            .await?;
        let report = impact_body(&result)?;
        assert_eq!(report["test_path_pattern"], r"_spec\.ts$");
        assert_eq!(report["tests_executed"], 0);
        assert_eq!(report["candidate_basis"], "static_candidates");
        assert_eq!(report["files"][0]["path"], "api/probe.rs");
        assert_eq!(report["files"][0]["test_candidate"], false);
        assert_eq!(report["files"][1]["path"], "api/probe_spec.ts");
        assert_eq!(report["files"][1]["test_candidate"], true);
        assert_eq!(report["files"][0]["reads"].as_array().unwrap().len(), 3);
        let editor = input["format"] == "editor_git";
        assert_eq!(report["files"][0]["change"]["dirty"], editor);
        assert_eq!(report["files"][0]["change"]["staged"], editor);
        assert_eq!(report["files"][0]["change"]["unstaged"], editor);
        retained.push(json!({"request":args,"response":result}));
    }
    let paths = (0..16)
        .map(|n| format!("api/paged_{n:02}.md"))
        .chain(["api/probe.rs".to_owned(), "api/probe_spec.ts".to_owned()])
        .collect::<Vec<_>>()
        .join("\n");
    for offset in [0, 16] {
        let result = read
            .observe(
                "review_changes",
                json!({"view":"changes","input":{"format":"paths","text":paths},"offset":offset}),
                false,
                receipts,
            )
            .await?;
        let report = impact_body(&result)?;
        assert_eq!(report["total"], 18);
        assert_eq!(report["truncated"], offset == 0);
        assert_eq!(
            report["files"].as_array().unwrap().len(),
            if offset == 0 { 16 } else { 2 }
        );
    }
    for selection in [
        json!({"mode":"complete"}),
        json!({"mode":"subset","filter":"","rows":["1:/files/1"]}),
    ] {
        for format in ["json", "markdown"] {
            let input = json!({"schema":"airk.workbench.export-request/1","kind":"evidence","format":format,
                "selection":selection, "pages":retained});
            let web = read.request("workbench.result.export", &input).await?;
            let cli = Ctl::new()
                .without_installation()
                .args(["result", "export", "retained", "--output", "json"])
                .input(input.to_string().into_bytes())
                .output()?;
            assert!(
                cli.status.success(),
                "export refused: {}",
                String::from_utf8_lossy(&cli.stderr)
            );
            assert_eq!(
                web["document"]
                    .as_str()
                    .context("I3 export bytes")?
                    .as_bytes(),
                cli.stdout
            );
            receipts.push(json!({"export_request":input,"document":web["document"]}));
        }
    }
    let owner = airk_service::workbench_records::bind(&fixture.control)?;
    let mut event = airk_core::workbench_records::TrailEvent::decode(
        include_str!("../../../airk-core/tests/fixtures/workbench_records/trail-event-v1.jsonl")
            .lines()
            .next()
            .context("independent trail fixture")?
            .as_bytes(),
    )?
    .draft();
    event.index_id = fixture.indexes[2];
    let selection = airk_service::workbench_records::RecordScope::new(event.index_id, []);
    let session = event.session_id;
    assert!(matches!(
        owner.append(&selection, event)?,
        airk_service::workbench_records::WriteResult::Accepted(_)
    ));
    let trail = read
        .observe("trail_query", json!({"session":session}), false, receipts)
        .await?;
    assert_eq!(
        body(&trail)?["result"]["events"].as_array().unwrap().len(),
        1
    );
    let root = Path::new(&fixture.registrations[2].root);
    assert!(!root.join("test-executed").try_exists()?);
    pipe::close_window(&fixture.control, &read.window).await?;
    let mut partial = Transports::new(
        fixture,
        &http.endpoint,
        fixture.projects[0],
        vec![fixture.indexes[0], fixture.indexes[1]],
    )
    .await?;
    let available = serde_json::to_value(fixture.indexes[0])?;
    let missing = serde_json::to_value(fixture.indexes[1])?;
    let mut public = McpSession::start_scope(
        fixture,
        http::Scope::indexes([fixture.indexes[0], fixture.indexes[1]]),
    )?;
    for (id, purpose) in [(73, "change"), (74, "trace")] {
        let request = json!({
            "target":"wb_probe","purpose":purpose,"detail":true,"response_mode":"full",
            "project_ids":[fixture.projects[0]],"index_ids":[fixture.indexes[0],fixture.indexes[1]],
            "member_availability":"report"
        });
        let packet = partial
            .observe("related_code", request, false, receipts)
            .await?;
        let observed = body(&packet)?;
        let members = observed["members"]
            .as_array()
            .context("related coverage across a missing index")?;
        assert_eq!(members.len(), 2, "{observed}");
        assert!(
            members
                .iter()
                .any(|row| row["index_id"] == available && row["outcome"] == "complete"),
            "{observed}"
        );
        assert!(
            members
                .iter()
                .any(|row| row["index_id"] == missing && row["outcome"] != "complete"),
            "{observed}"
        );

        let args =
            json!({"target":"wb_probe","purpose":purpose,"detail":true,"response_mode":"full"});
        let open_cli = Ctl::new()
            .without_installation()
            .arg("--service-runtime-dir")
            .arg(&fixture.control)
            .args([
                "--output",
                "json",
                "tools",
                "call",
                "related_code",
                "--index",
                &fixture.indexes[0].to_string(),
                "--index",
                &fixture.indexes[1].to_string(),
                "--args",
                &args.to_string(),
            ])
            .output()?;
        assert!(
            open_cli.status.success(),
            "open Combined CLI Related: {}",
            String::from_utf8_lossy(&open_cli.stderr)
        );
        let open_cli: Value = serde_json::from_slice(&open_cli.stdout)?;
        let open_mcp = public.call_mcp(id, "related_code", args.clone())?;
        http::assert_open_read_refused(&open_mcp)?;
        let open_pipe = public.pipe(fixture, "related_code", &args).await?;
        assert_parity(
            "Impact Related across two indexes through native pipe and CLI",
            &body(&open_pipe)?,
            &body(&open_cli)?,
        )?;
        receipts.push(json!({"open_related_arguments":args,"public":open_mcp,"open_cli":open_cli}));
    }
    pipe::close_window(&fixture.control, &partial.window).await?;
    Ok(())
}

async fn verify_screen_context(
    fixture: &Fixture,
    read: &Transports<'_>,
    map: &Value,
    receipts: &mut Vec<Value>,
) -> Result<()> {
    use airk_core::workbench_packet::{
        EvidenceDraft, ScreenOperation, TurnDraft, TurnOutcome, freeze_turn,
    };

    let browser = read
        .request(
            "workbench.scope",
            &serde_json::to_value(&read.window.selection)?,
        )
        .await?;
    let browser_scope: Sha256Digest =
        serde_json::from_value(browser["selection"]["scope_identity"].clone())?;
    let browser_map = receipts.last().context("live map comparison receipt")?;
    assert_eq!(
        browser_map.pointer(
            "/browser/result/structuredContent/scope_observation/selection/scope_identity"
        ),
        Some(&json!(browser_scope))
    );
    let editor_scope = read.window.scope_identity;
    assert_eq!(browser_scope, editor_scope);
    let item_id = Incarnation::from_bytes([41; 16]);
    let text = serde_json::to_string_pretty(map)?;
    let mut draft = TurnDraft {
        revision: Incarnation::from_bytes([42; 16]),
        read_scope_id: browser_scope,
        destination: "I4 preparation only".into(),
        prompt: "Inspect the session map.".into(),
        history: vec![],
        skill: None,
        context_enabled: true,
        attachment_budget_bytes: None,
        evidence: vec![EvidenceDraft::screen(
            item_id,
            ScreenOperation::SessionMap,
            browser_scope,
            text.clone(),
        )?],
    };
    let packet_id = Incarnation::from_bytes([43; 16]);
    let TurnOutcome::Ready { request, receipt } =
        freeze_turn(&draft, draft.revision, packet_id).outcome
    else {
        anyhow::bail!("live Browser screen scope did not prepare");
    };
    request.validate_with_origins(|_| false)?;
    assert_eq!(receipt.included_item_ids, [item_id]);
    let attachment: Value = serde_json::from_slice(request.attachment_bytes())?;
    assert_eq!(
        attachment["items"][0]["origin"]["screen_context"]["read_scope_id"],
        json!(browser_scope)
    );
    let different = pipe::open_window(
        read.control,
        "Superseding screen context scope",
        vec![fixture.indexes[0]],
        vec![fixture.projects[0]],
    )
    .await?;
    draft.read_scope_id = different.scope_identity;
    assert_ne!(draft.read_scope_id, browser_scope);
    assert!(matches!(
        freeze_turn(&draft, draft.revision, packet_id).outcome,
        TurnOutcome::Blocked { .. }
    ));
    pipe::close_window(read.control, &different).await?;
    draft.read_scope_id = editor_scope;
    draft.evidence = vec![EvidenceDraft::screen(
        item_id,
        ScreenOperation::SessionMap,
        editor_scope,
        text,
    )?];
    let TurnOutcome::Ready { request, receipt } =
        freeze_turn(&draft, draft.revision, packet_id).outcome
    else {
        anyhow::bail!("live Window screen scope did not prepare");
    };
    request.validate_with_origins(|_| false)?;
    assert_eq!(receipt.included_item_ids, [item_id]);
    let preview = Ctl::new()
        .without_installation()
        .args(["workbench", "preview", "--draft", "--output", "json"])
        .input(serde_json::to_vec(&draft)?)
        .output()?;
    ensure!(
        preview.status.success(),
        "console draft refused: {}",
        String::from_utf8_lossy(&preview.stderr)
    );
    let console: Value = serde_json::from_slice(&preview.stdout)?;
    assert_eq!(
        console["outcome"]["request"]["attachment_utf8"]
            .as_str()
            .context("console attachment")?
            .as_bytes(),
        request.attachment_bytes()
    );
    assert_eq!(
        console["outcome"]["receipt"]["packet_sha256"],
        json!(receipt.packet_sha256)
    );
    receipts.push(
        json!({"screen_context_browser_scope":browser,"screen_context_window_receipt":receipt,
        "console_preview":console,"rebound_browser_item":"refused"}),
    );
    Ok(())
}
