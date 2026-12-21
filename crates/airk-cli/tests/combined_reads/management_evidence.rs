// SPDX-License-Identifier: Apache-2.0
//! WB-MGMT-EVIDENCE on a disposable I4 service. The browser adapter posts to the
//! actual bookmarked Project endpoint and the editor uses the framed I2 parser.
use super::super::*;
use airk_core::service::ToolResponseMode;
use bytes::Bytes;
use common::i4_fixture::{I4Fixture, I4Service};
use http_body_util::{BodyExt, Full};
use hyper::client::conn::http1;
use hyper_util::rt::TokioIo;
use sha2::{Digest, Sha256};

pub(crate) fn write_documents_and_citations(root: &Path) -> Result<()> {
    fs::copy(
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../fixtures/workbench-v2/workspace/payments/Payments.xlsx"),
        root.join("api/payments.xlsx"),
    )?;
    fs::write(root.join("api/export.docx"), OFFICE_DOCUMENT)?;
    fs::write(
        root.join("api/relationship.rs"),
        "pub struct EvidenceSession;\nimpl EvidenceSession { pub fn open() -> Self { Self } }\npub fn reviewer() { EvidenceSession::open(); }\n",
    )?;
    fs::write(
        root.join("api/rename-old.md"),
        "# Reconciliation witness\nAn original detailed fixture records eight separate meaningful words for continuity.\n",
    )?;
    for path in ["valid.md", "changed.md", "moved.md", "missing.md"] {
        fs::write(
            root.join("api").join(path),
            format!("# Citation {path}\nThe indexed evidence is here.\n"),
        )?;
    }
    Ok(())
}

pub(crate) fn write_relationship_target(root: &Path) -> Result<()> {
    fs::write(
        root.join("api/relationship.ts"),
        "class Review { run() { ledger.lookup('settlement'); } }\n",
    )?;
    Ok(())
}

const OFFICE_DOCUMENT: &[u8] =
    include_bytes!("../../../../fixtures/split/agent_document/export.docx");
const UNSUPPORTED_PDF: &[u8] =
    include_bytes!("../../../../fixtures/split/agent_document/policy.pdf");

struct Browser {
    port: u16,
    host: String,
    token: String,
}

impl Browser {
    async fn new(control: &Path) -> Result<Self> {
        let listener = http::HttpMcpSession::start(control, http::Scope::none())?;
        let port = listener.endpoint.url.port();
        let token = airk_ipc::http_access::load(control, &listener.endpoint)?;
        Ok(Self {
            port,
            host: format!("127.0.0.1:{port}"),
            token,
        })
    }

    async fn read(
        &mut self,
        project: QueryProjectId,
        selection: &Value,
        tool: &str,
        args: &Value,
    ) -> Result<Value> {
        let stream =
            tokio::net::TcpStream::connect((std::net::Ipv4Addr::LOCALHOST, self.port)).await?;
        let (mut sender, connection) = http1::handshake(TokioIo::new(stream)).await?;
        let request = hyper::Request::post(format!("/admin/api/v1/spaces/{project}/call/search.call"))
            .header("host", &self.host)
            .header("connection", "close")
            .header("origin", format!("http://{}", self.host))
            .header("authorization", format!("Bearer {}", self.token))
            .header("x-airk-request", "1")
            .header("content-type", "application/json")
            .body(Full::new(Bytes::from(serde_json::to_vec(&json!({
                "selection":selection,
                "method":{"tools_call":{"tool":tool,"arguments":args,"selection":"admin","response_mode":"full","usage_client":"unknown"}}
            }))?)))?;
        let response = async move {
            let reply = sender.send_request(request).await?;
            let status = reply.status();
            Ok((status, reply.into_body().collect().await?.to_bytes()))
        };
        let ((status, bytes), ()) = tokio::try_join!(response, connection)?;
        let envelope: Value = serde_json::from_slice(&bytes)?;
        ensure!(
            status.is_success() && envelope["result"]["status"] == "tool_result",
            "{tool} browser refusal {status}: {envelope}"
        );
        Ok(envelope["result"]["result"].clone())
    }
}
struct Comparison<'a> {
    service: &'a I4Service,
    browser: Browser,
    editor: AgentParitySession,
    native: pipe::Window,
    selection: Value,
    project: QueryProjectId,
    indexes: Vec<IndexId>,
    receipts: Vec<Value>,
    cursors: Option<[String; 4]>,
}

impl<'a> Comparison<'a> {
    async fn start(
        service: &'a I4Service,
        project: QueryProjectId,
        indexes: Vec<IndexId>,
    ) -> Result<Self> {
        let control = &service.installation().control;
        let native = pipe::open_window(
            control,
            "management evidence native",
            indexes.clone(),
            vec![project],
        )
        .await?;
        let selection = serde_json::to_value(&native.selection)?;
        let mut editor = AgentParitySession::start_at(control)?;
        let granted = editor.call(json!({"scope_select":{"selection":selection}}))?;
        ensure!(
            granted["status"] == "scope",
            "editor selection refused: {granted}"
        );
        Ok(Self {
            service,
            browser: Browser::new(control).await?,
            editor,
            native,
            selection,
            project,
            indexes,
            receipts: Vec::new(),
            cursors: None,
        })
    }

    async fn observe(&mut self, tool: &str, args: Value) -> Result<Value> {
        self.observe_with_selection_arguments(tool, args, true)
            .await
    }

    async fn observe_with_selection_arguments(
        &mut self,
        tool: &str,
        mut args: Value,
        explicit_subset: bool,
    ) -> Result<Value> {
        pipe::renew(&self.service.installation().control, &self.native).await?;
        let canonical = format!("airk_{tool}");
        let tool = canonical.as_str();
        let mut browser_scope = self.selection.clone();
        if tool != "airk_query_scope" && explicit_subset {
            args["project_ids"] = json!([self.project]);
            if args["index_ids"].is_null() {
                args["index_ids"] = json!(self.indexes);
            }
            args["member_availability"] = json!("report");
            browser_scope["index_ids"] = args["index_ids"].clone();
        }
        let mut cli_args = args.clone();
        let mut editor_args = args.clone();
        let mut browser_args = args.clone();
        if args.get("cursor").is_some() {
            let [native, cli, editor, browser] =
                self.cursors.take().context("no per-owner continuation")?;
            args["cursor"] = json!(native);
            cli_args["cursor"] = json!(cli);
            editor_args["cursor"] = json!(editor);
            browser_args["cursor"] = json!(browser);
        }
        if tool != "airk_query_scope" {
            cli_args["response_mode"] = json!("full");
            editor_args["response_mode"] = json!("full");
        }
        let argv = [
            "tools",
            "call",
            tool,
            "--args",
            &cli_args.to_string(),
            "--output",
            "json",
        ]
        .map(str::to_owned);
        let editor_argv = [
            "tools",
            "call",
            tool,
            "--args",
            &editor_args.to_string(),
            "--output",
            "json",
        ]
        .map(str::to_owned);
        let control = &self.service.installation().control;
        let local = Ctl::new()
            .without_installation()
            .arg("--service-runtime-dir")
            .arg(control)
            .window(self.native.clone())
            .args(&argv)
            .output()?;
        let cli_error = serde_json::from_slice::<Value>(&local.stderr).unwrap_or(Value::Null);
        let cli: Value = serde_json::from_slice(&local.stdout)
            .with_context(|| format!("{tool} CLI: {}", String::from_utf8_lossy(&local.stderr)))?;
        let editor_reply = self
            .editor
            .call(json!({"invoke":{"argv":editor_argv,"deadline_ms":30000}}))?;
        let editor: Value = serde_json::from_str(
            editor_reply["stdout"]
                .as_str()
                .with_context(|| format!("{tool} editor: {editor_reply}"))?,
        )?;
        let browser = self
            .browser
            .read(self.project, &browser_scope, tool, &browser_args)
            .await?;
        let ControlResponse::ToolResult { result: native } =
            self.service.request(ControlMethod::ToolsCall {
                tool: tool.into(),
                selection: self.native.tool_selection(),
                arguments: args.as_object().context("evidence arguments")?.clone(),
                usage_client: airk_core::usage::ClientFamily::Cli,
                response_mode: ToolResponseMode::Full,
                read_attempt: None,
            })?
        else {
            anyhow::bail!("{tool} did not reach the native tool handler");
        };
        self.receipts.push(
            json!({"tool":tool,"arguments":args,"cli_argv":argv,"editor_argv":editor_argv,"browser_arguments":browser_args,"selection":browser_scope,
            "browser":browser,"cli":cli,"cli_error":cli_error,"editor":editor_reply,"service":native}),
        );
        let native = body(&native)?;
        let cli = body(&cli)?;
        let editor = body(&editor)?;
        let browser = body(&browser)?;
        if matches!(
            native["error"]["code"].as_str(),
            Some("scoped_read_unavailable" | "invalid_input")
        ) {
            ensure!(
                !local.status.success()
                    && cli_error["code"] == native["error"]["code"]
                    && editor_reply["error"]["code"] == native["error"]["code"]
                    && cli_error["native"] == native["error"]
                    && editor_reply["error"]["native"] == native["error"],
                "{tool}: CLI or I2 failed to retain the native pre-query refusal\n\
                 arguments: {args}\nCLI exit: {}\nCLI error: {cli_error}\n\
                 editor error: {}\nnative error: {}",
                local.status,
                editor_reply["error"],
                native["error"],
            );
        }
        self.cursors = match [
            cursor(&native),
            cursor(&cli),
            cursor(&editor),
            cursor(&browser),
        ] {
            [Some(a), Some(b), Some(c), Some(d)] => Some([a, b, c, d].map(str::to_owned)),
            [None, None, None, None] => None,
            _ => anyhow::bail!("{tool}: transports differed on native continuation availability"),
        };
        for (name, observed) in [
            ("local CLI", &cli),
            ("editor I2", &editor),
            ("browser I3", &browser),
        ] {
            let expected = owner_neutral(&native)?;
            let observed = owner_neutral(observed)?;
            if let Some(difference) = first_difference(&expected, &observed, "") {
                anyhow::bail!("{tool} {name} differs at {difference}");
            }
        }
        ensure!(
            native["error"]["code"] != "UNKNOWN_TOOL",
            "{tool}: the canonical tool was refused as unknown"
        );
        Ok(native)
    }

    fn retain(&self) -> Result<()> {
        let Some(path) = std::env::var_os("AIRK_EVIDENCE_RECEIPT") else {
            return Ok(());
        };
        let output = fs::OpenOptions::new()
            .create_new(true)
            .write(true)
            .open(path)?;
        serde_json::to_writer_pretty(output, &self.receipts)?;
        Ok(())
    }
}

fn cursor(value: &Value) -> Option<&str> {
    value["cursor"]
        .as_str()
        .or_else(|| value["page"]["cursor"].as_str())
}

fn owner_digest(value: &mut Value, pointer: &str) -> Result<()> {
    if let Some(field) = value.pointer_mut(pointer).filter(|field| !field.is_null()) {
        serde_json::from_value::<Sha256Digest>(field.clone())
            .context("owner digest is malformed")?;
        *field = json!("<read-owner-identity>");
    }
    Ok(())
}

/// Tokens remain whole in receipts and resume on their issuing transport.
/// Compare the typed position and publication after normalizing owner-bound digests.
fn comparable_cursor(value: &mut Value, pointer: &str) -> Result<()> {
    let discovery = value["schema"] == "airk.query-scope/1" && pointer == "/cursor";
    let Some(field) = value.pointer_mut(pointer) else {
        return Ok(());
    };
    let Some(token) = field.as_str() else {
        return Ok(());
    };
    if let Some(body) = token.strip_prefix("airk-d1:") {
        let mut body: Value = serde_json::from_str(body)?;
        owner_digest(&mut body, "/binding")?;
        owner_digest(&mut body, "/checksum")?;
        *field = json!({"kind":"discovery_member","body":body});
    } else if let Some(body) = token.strip_prefix("airk-cq1:") {
        let mut body: Value = serde_json::from_str(body)?;
        for field in ["/scope_identity", "/vector/authority", "/checksum"] {
            owner_digest(&mut body, field)?;
        }
        if let Some(children) = body["children"].as_object_mut() {
            for child in children.values_mut() {
                comparable_cursor(child, "")?;
            }
        }
        *field = json!({"kind":"combined","body":stable(body)?});
    } else if discovery {
        let mut body: Value = serde_json::from_str(token)?;
        owner_digest(&mut body, "/identity")?;
        *field = json!({"kind":"query_scope","body":body});
    }
    Ok(())
}

fn owner_neutral(raw: &Value) -> Result<Value> {
    let mut value = parity_comparison_copy(raw)?;
    comparable_cursor(&mut value, "/cursor")?;
    owner_digest(&mut value, "/requested_scope/selection/scope_identity")?;
    if value["schema"] == "airk.query-scope/1" {
        owner_digest(&mut value, "/scope_identity")?;
        owner_digest(&mut value, "/selection/scope_identity")?;
        if let Some(owner) = value.pointer_mut("/selection/owner") {
            *owner = json!("<read-owner>");
        }
    }
    for pointer in [
        "/selection/identity",
        "/selection/selection/owner",
        "/selection/selection/scope_identity",
        "/publication_vector/authority",
        "/delivery_observation/receipt/scope_identity",
    ] {
        if let Some(field) = value.pointer_mut(pointer) {
            *field = json!("<read-owner-identity>");
        }
    }
    if let Some(members) = value["members"].as_array_mut() {
        for member in members {
            for container in ["/result", "/result/structuredContent"] {
                for field in ["scope_digest", "selection_digest"] {
                    owner_digest(member, &format!("{container}/source_verification/{field}"))?;
                }
                comparable_cursor(member, &format!("{container}/cursor"))?;
                comparable_cursor(member, &format!("{container}/page/cursor"))?;
            }
            for pointer in [
                "/result/structuredContent/scope_observation/fingerprint",
                "/result/structuredContent/scope_observation/selection/owner",
                "/result/structuredContent/scope_observation/selection/scope_identity",
                "/result/scope_observation/fingerprint",
                "/result/scope_observation/selection/owner",
                "/result/scope_observation/selection/scope_identity",
            ] {
                if let Some(field) = member.pointer_mut(pointer) {
                    *field = json!("<read-owner-identity>");
                }
            }
        }
    }
    Ok(value)
}

#[test]
fn management_evidence_reads_the_same_owned_i4_publication() -> Result<()> {
    let parent = std::env::temp_dir().canonicalize()?;
    let mut installation = I4Fixture::prepare(&parent, &std::env::current_exe()?)?;
    let fixture = Fixture::prepare_topology(
        RuntimeTopology {
            dedicated_is_indexed: false,
            count: 4,
            removed_last_parent: None,
            shared: false,
            same_source_aliases: false,
            agent_code: true,
        },
        Some((&installation.airk, &installation.control)),
    )?;
    installation.set_source_git_owner(fixture.owner.path());
    let registration = &fixture.registrations[0];
    let source = Path::new(&registration.root).join("api");
    let rename_hash =
        Sha256Digest::from_bytes(Sha256::digest(fs::read(source.join("rename-old.md"))?).into());
    let collection = airk_store::service::collection::Collection::existing(
        Path::new(&registration.data_root),
        &registration.root,
        &registration.collection,
    )?;
    let store = collection.selected_store()?;
    let scope = store
        .current_scope(&registration.root, &registration.collection)?
        .context("fixture collection scope")?;
    let rename_artifact = store
        .current_read(&scope)?
        .file_metadata(&store, "api/rename-old.md")?
        .context("fixture move source artifact")?
        .state
        .artifact_id;
    fs::rename(source.join("rename-old.md"), source.join("rename-new.md"))?;
    // Settle one whole-index observation before launching the disposable service.
    {
        let binding = fixture.registrations[2].binding;
        let namespace = ServiceRegistry::saved_namespace_before(&fixture.control, None, None)?;
        let mut registry = ServiceRegistry::open(&fixture.control, namespace)?;
        let mut lease = airk_store::service::ProjectLease::acquire(&fixture.control, binding)?;
        registry.admit_worker(&mut lease)?;
        registry.configure_watch(binding, false)?;
        registry.record_watch_roots(&lease, &[])?;
    }
    let service = installation.start()?;
    let exercise = common::block_on(async {
        publish_evidence(&fixture).await?;
        exercise_published_evidence(&fixture, &service, &source, rename_hash, rename_artifact).await
    });
    service.shutdown()?;
    exercise
}

async fn publish_evidence(fixture: &Fixture) -> Result<()> {
    use airk_core::service::JobKind;

    let control = &fixture.control;
    let project = fixture.registrations[0].binding;
    let watch = crate::common::registry::request(
        control,
        ControlMethod::ConfigureWatch {
            project,
            enabled: false,
        },
    )
    .await?;
    ensure!(
        matches!(watch, ControlResponse::Watch { .. }),
        "fixture watcher control refused: {}",
        serde_json::to_string(&watch)?
    );
    let activated = crate::common::registry::request(
        control,
        ControlMethod::Pause {
            project,
            paused: false,
        },
    )
    .await?;
    ensure!(
        matches!(activated, ControlResponse::Registered { project } if !project.paused),
        "fixture index was not resumed"
    );
    publish_job(fixture, 0, JobKind::Index, [68; 16]).await?;
    let paused = crate::common::registry::request(
        control,
        ControlMethod::Pause {
            project,
            paused: true,
        },
    )
    .await?;
    ensure!(
        matches!(paused, ControlResponse::Registered { project } if project.paused),
        "fixture index was not paused for read comparison"
    );
    Ok(())
}

#[test]
fn read_document_preserves_native_cli_and_mcp_results_and_scope() -> Result<()> {
    let owner = source_fixture_owner()?;
    let mut i4 = I4Fixture::prepare(owner.path(), &std::env::current_exe()?)?;
    i4.set_source_git_owner(owner.path());
    let fixture = Fixture::seed_catalog(
        FixtureSeed {
            owner,
            candidate: i4.airk.clone(),
            control: i4.control.clone(),
            evidence_sources: false,
            isolated_i4: None,
        },
        FixtureTopology {
            dedicated_is_indexed: true,
            count: 3,
            removed_last_parent: None,
            shared: false,
            same_source_aliases: false,
            agent_code: false,
            whole_first_project: false,
        },
    )?;
    write_long_documents(&fixture)?;
    let service = i4.start()?;
    let result = common::block_on(compare_document_routes(&fixture, &service));
    let cleanup = service.shutdown();
    result.and(cleanup)
}

/// One line of the long document that index `n` holds. Its text takes several pages.
fn long_line(n: usize, line: usize) -> String {
    format!("Index {n} cites requirement {line} of the settlement plan.\n")
}

/// Both indexes hold `api/shared.md`, with their own text. Only the first holds
/// `api/only.md`.
fn write_long_documents(f: &Fixture) -> Result<()> {
    for (n, registration) in f.registrations[..2].iter().enumerate() {
        let root = Path::new(&registration.root);
        let long: String = (1..=600).map(|line| long_line(n, line)).collect();
        fs::write(root.join("api/shared.md"), &long)?;
        if n == 0 {
            fs::write(root.join("api/only.md"), &long)?;
        }
        let kernel = airk_kernel::Kernel::open_service_collection(
            root,
            Some(registration.data_root.clone().into()),
            &registration.collection,
        )?;
        kernel.configure_vectors(false)?;
        kernel.index()?;
    }
    Ok(())
}

/// A continuation resumes only under the index selector that it was sent with. Every
/// other selector is refused before the reply holds any document text. An agent
/// learns no more of a path that two folders hold, or of a folder outside its
/// selection, than the fixed scope refusal.
async fn continuations_keep_their_index_selector(
    f: &Fixture,
    single: &McpSession,
    multiple: &McpSession,
) -> Result<()> {
    let id = |n: usize| json!(f.indexes[n]);
    let name = |n: usize| json!(f.registrations[n].collection);
    let absent = Value::Null;
    let request = |path: &str, index: &Value, token: Option<&Value>| {
        let mut request = json!({"path": path});
        if !index.is_null() {
            request["index"] = index.clone();
        }
        if let Some(token) = token {
            request["continuation"] = token.clone();
        }
        request
    };
    let text = |reply: &Value| -> String {
        reply["locations"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|row| row["text"].as_str())
            .collect()
    };
    let shared = "api/shared.md";
    let only = "api/only.md";
    let stale = "stale";
    let unnamed = "scoped_read_unavailable";
    // Each row: the scope, the path, the selector that the first page was sent with,
    // the index that answers, and every other selector with its refusal.
    for (session, path, sent, owner, changed) in [
        (
            multiple,
            shared,
            id(0),
            0,
            vec![
                (name(0), stale),
                (absent.clone(), unnamed),
                (id(1), stale),
                (name(1), stale),
            ],
        ),
        (
            multiple,
            shared,
            name(0),
            0,
            vec![
                (id(0), stale),
                (absent.clone(), unnamed),
                (id(1), stale),
                (name(1), stale),
            ],
        ),
        (
            multiple,
            shared,
            id(1),
            1,
            vec![(name(1), stale), (absent.clone(), unnamed), (id(0), stale)],
        ),
        // One member holds this path, so the read needs no selector.
        (
            multiple,
            only,
            absent.clone(),
            0,
            vec![(id(0), stale), (name(0), stale)],
        ),
        (
            multiple,
            only,
            id(0),
            0,
            vec![(absent.clone(), stale), (name(0), stale)],
        ),
        (
            single,
            shared,
            absent.clone(),
            0,
            vec![
                (id(0), stale),
                (name(0), stale),
                (id(1), "scoped_read_unavailable"),
            ],
        ),
    ] {
        let context = format!("{path} sent with {sent}");
        let first = session
            .pipe(f, "airk_read_document", &request(path, &sent, None))
            .await?;
        let first = body(&first)?;
        assert_eq!(first["truncated"], true, "{context}: {first}");
        let token = first["continuation"].clone();
        ensure!(token.is_string(), "{context}: no continuation in {first}");
        for (other, code) in changed {
            let refused = session
                .pipe(
                    f,
                    "airk_read_document",
                    &request(path, &other, Some(&token)),
                )
                .await?;
            assert_eq!(
                refused["structuredContent"]["error"]["code"], code,
                "{context}, resumed with {other}: {refused}"
            );
            assert!(
                !refused.to_string().contains("cites requirement"),
                "{context}, resumed with {other}: {refused}"
            );
        }
        // The refusals used nothing up. The same selector continues where the page ended.
        let second = session
            .pipe(f, "airk_read_document", &request(path, &sent, Some(&token)))
            .await?;
        let (first, second) = (text(&first), text(&body(&second)?));
        assert!(!first.is_empty() && !second.is_empty(), "{context}");
        let whole: String = (1..=600).map(|line| long_line(owner, line)).collect();
        assert!(
            whole.starts_with(&format!("{first}{second}")),
            "{context}: the pages must join"
        );
    }
    Ok(())
}

async fn compare_document_routes(f: &Fixture, service: &I4Service) -> Result<()> {
    let index = f.indexes[0].to_string();
    let path = "api/policy.md";
    let request = json!({"path":path,"phrase":"Original isolated source."});
    let mut mcp = McpSession::start_scope(f, http::Scope::indexes([f.indexes[0]]))?;
    let public = mcp.request(
        2,
        "tools/call",
        json!({"name":"read_document","arguments":request}),
    )?;
    let refusal = json!({"error":{
        "code":"scoped_read_unavailable",
        "message":"Open read refused: scoped_read_unavailable."
    }});
    assert_eq!(
        public["result"],
        json!({
            "content":[{"type":"text","text":refusal.to_string()}],
            "structuredContent":refusal,
            "isError":true
        })
    );
    let native = body(&mcp.pipe(f, "airk_read_document", &request).await?)?;
    let (status, stdout, stderr) = airkctl_full(
        f,
        &[
            "read-document",
            "api/policy.md",
            "--phrase",
            "Original isolated source.",
            "--index",
            &index,
            "--output",
            "json",
        ],
    )
    .await?;
    assert_eq!(status, 0, "{stderr}");
    let cli = body(&serde_json::from_str(&stdout)?)?;
    let expected = stable(native)?;
    assert_eq!(stable(cli)?, expected);
    assert_eq!(expected["schema"], "airk.agent.document/2");
    assert_eq!(expected["path"], "api/policy.md");
    assert!(
        expected["locations"]
            .as_array()
            .is_some_and(|rows| rows.iter().any(|row| row["text"]
                .as_str()
                .is_some_and(|text| text.contains("Original isolated source."))))
    );

    let foreign = mcp
        .pipe(
            f,
            "airk_read_document",
            &json!({"path":"api/policy.md","index":f.indexes[2]}),
        )
        .await?;
    assert_eq!(
        foreign["structuredContent"]["error"]["code"],
        "scoped_read_unavailable"
    );
    let listed = mcp.request(4, "tools/list", json!({}))?;
    let mut names = listed_tools(&listed)?;
    names.sort_unstable();
    assert_eq!(
        names,
        [
            "airk_help",
            "find_code",
            "read_document",
            "read_work",
            "related_code",
            "trail_query"
        ]
    );
    for (i, name) in [
        "gather_context",
        "search_passages",
        "find_definition",
        "find_identifier_occurrences",
        "read_indexed_range",
        "outline_file",
        "list_indexed_files",
        "airk_search",
    ]
    .into_iter()
    .enumerate()
    {
        let reply = mcp.request(
            5 + i as u64,
            "tools/call",
            json!({"name":name, "arguments":{}}),
        )?;
        assert_eq!(
            reply["result"]["structuredContent"]["error"]["code"], "UNKNOWN_TOOL",
            "{reply}"
        );
    }
    let multiple = McpSession::start_scope(f, http::Scope::indexes([f.indexes[0], f.indexes[1]]))?;
    // The earlier reads have started index 0's worker. Observe the matching
    // document on index 1 before testing ambiguity under the five-second read
    // deadline, which otherwise includes cold worker startup.
    let ready = service
        .request_once(ControlMethod::ToolsCall {
            selection: http::Scope::indexes([f.indexes[1]]).open_selection(),
            tool: "airk_file_info".into(),
            arguments: [("path".into(), json!(path))].into_iter().collect(),
            response_mode: ToolResponseMode::Full,
            usage_client: airk_core::usage::ClientFamily::Unknown,
            read_attempt: None,
        })
        .await?;
    let ControlResponse::ToolResult { result } = ready else {
        anyhow::bail!(
            "second document index did not become readable: {}",
            serde_json::to_string(&ready)?
        );
    };
    ensure!(
        body(&result)?["read"]["resolved_path"] == path,
        "second document index did not resolve {path}: {result}"
    );
    let ambiguous = multiple.pipe(f, "airk_read_document", &request).await?;
    assert_eq!(
        ambiguous["structuredContent"]["error"]["code"], "scoped_read_unavailable",
        "{ambiguous}"
    );
    let mut narrowed = request;
    narrowed["index"] = json!(f.indexes[0]);
    let result = body(&multiple.pipe(f, "airk_read_document", &narrowed).await?)?;
    assert_eq!(result["locations"], expected["locations"]);
    assert_eq!(result["revision"], expected["revision"]);
    narrowed["index"] = json!(f.registrations[0].collection);
    let named = body(&multiple.pipe(f, "airk_read_document", &narrowed).await?)?;
    assert_eq!(named["locations"], expected["locations"]);
    assert_eq!(named["revision"], expected["revision"]);
    continuations_keep_their_index_selector(f, &mcp, &multiple).await?;

    let window = f.resolve(&f.session).await?;
    let private = native_read(
        window.as_ref(),
        "airk_read_document",
        &json!({"path":"private/policy.md","index":f.indexes[0]}),
    )
    .await?;
    assert_eq!(
        private["structuredContent"]["error"]["code"], "location_not_found",
        "{private}"
    );
    f.assert_sources_unchanged()?;
    Ok(())
}

#[test]
fn index_reports_unsupported_pdf_and_retains_office_document_locations() -> Result<()> {
    use airk_core::agent_assist::{document::DocumentRequest, tools::AgentToolError};
    use std::time::{Duration, Instant};

    const CASES: &str = include_str!("../../../../fixtures/split/agent_document/contract.json");
    const PAYMENTS: &[u8] =
        include_bytes!("../../../../fixtures/workbench-v2/workspace/payments/Payments.xlsx");
    let source = tempfile::tempdir()?;
    let data = tempfile::tempdir()?;
    for (name, bytes) in [
        ("export.docx", OFFICE_DOCUMENT),
        ("Payments.xlsx", PAYMENTS),
        ("policy.pdf", UNSUPPORTED_PDF),
    ] {
        fs::write(source.path().join(name), bytes)?;
    }
    let kernel = airk_kernel::Kernel::open(source.path(), Some(data.path().into()))?;
    let report = kernel.index()?;
    let cases: Value = serde_json::from_str(CASES)?;
    assert_eq!(report.indexed, 2);
    assert_eq!(serde_json::to_value(&report.skipped)?, cases["index_skips"]);
    let read = |args: &Value| {
        let request: DocumentRequest = serde_json::from_value(args.clone())?;
        kernel.read_document(
            &request,
            airk_core::identity::Sha256Digest::from_bytes([9; 32]),
            request.max_bytes(),
            Instant::now() + Duration::from_secs(5),
        )
    };
    for case in cases["cases"].as_array().context("document cases")? {
        let Some(locations) = case.get("locations") else {
            continue;
        };
        let result = serde_json::to_value(read(&case["request"])?)?;
        assert_eq!(result["schema"], cases["schema"]);
        assert_eq!(result["outcome"], "found");
        assert_eq!(result["locations"], *locations);
        assert!(
            result["revision"]
                .as_str()
                .is_some_and(|token| token.starts_with("airk-r1:"))
        );
    }
    let refusal = cases["refusals"]
        .as_array()
        .context("document refusals")?
        .iter()
        .find(|case| case["request"]["path"] == "policy.pdf")
        .context("PDF refusal")?;
    let error = read(&refusal["request"])
        .err()
        .context("PDF unexpectedly indexed")?;
    let typed = error
        .downcast_ref::<AgentToolError>()
        .context("untyped PDF refusal")?;
    assert_eq!(typed.code.as_str(), refusal["code"]);
    assert_eq!(
        fs::read(source.path().join("export.docx"))?,
        OFFICE_DOCUMENT
    );
    assert_eq!(fs::read(source.path().join("Payments.xlsx"))?, PAYMENTS);
    assert_eq!(fs::read(source.path().join("policy.pdf"))?, UNSUPPORTED_PDF);
    Ok(())
}

pub(super) async fn publish_job(
    fixture: &Fixture,
    index: usize,
    kind: airk_core::service::JobKind,
    nonce: [u8; 16],
) -> Result<()> {
    use airk_core::service::{JobOutcome, RequestKey};

    let control = &fixture.control;
    let project = fixture.registrations[index].binding;
    let ControlResponse::RequestEpoch { namespace, epoch } =
        crate::common::registry::request(control, ControlMethod::RequestEpoch).await?
    else {
        anyhow::bail!("fixture did not issue a native request epoch");
    };
    let ControlResponse::Job { job } = crate::common::registry::request(
        control,
        ControlMethod::Enqueue {
            project,
            caller: Incarnation::from_bytes([67; 16]),
            key: RequestKey {
                namespace,
                epoch,
                nonce: Incarnation::from_bytes(nonce),
            },
            kind,
        },
    )
    .await?
    else {
        anyhow::bail!("fixture {kind:?} job was not admitted");
    };
    let accepted = job.id;
    let deadline = Instant::now() + Duration::from_secs(30);
    loop {
        let response =
            crate::common::registry::request(control, ControlMethod::Job { id: accepted })
                .await
                .with_context(|| {
                    format!("read status of accepted fixture {kind:?} job {accepted}")
                })?;
        let ControlResponse::Job { job } = response else {
            ensure!(
                !response.carries_private_transport_secret(),
                "accepted fixture {kind:?} job {accepted} received a private native response"
            );
            anyhow::bail!(
                "accepted fixture {kind:?} job {accepted} returned {}",
                serde_json::to_string(&response)?
            );
        };
        ensure!(
            job.id == accepted,
            "fixture job status changed the accepted ID"
        );
        if let Some(outcome) = job.outcome {
            ensure!(
                matches!(outcome, JobOutcome::Succeeded { .. }),
                "fixture indexing failed: {outcome:?}"
            );

            return Ok(());
        }
        ensure!(
            Instant::now() < deadline,
            "fixture indexing did not settle: {job:?}"
        );
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
}

async fn exercise_published_evidence(
    fixture: &Fixture,
    service: &I4Service,
    source: &Path,
    rename_hash: Sha256Digest,
    rename_artifact: airk_core::identity::ArtifactId,
) -> Result<()> {
    fs::write(
        source.join("changed.md"),
        "# Citation changed.md\nThe saved file changed.\n",
    )?;
    fs::rename(source.join("moved.md"), source.join("relocated.md"))?;
    fs::remove_file(source.join("missing.md"))?;

    let mut comparison = Comparison::start(
        service,
        fixture.projects[0],
        vec![fixture.indexes[0], fixture.indexes[1], fixture.indexes[3]],
    )
    .await?;
    let mut singleton =
        Comparison::start(service, fixture.projects[0], vec![fixture.indexes[1]]).await?;
    let refused = compare_partial_corpus(fixture, &mut comparison, &mut singleton).await;
    comparison.receipts.append(&mut singleton.receipts);
    pipe::close_window(&service.installation().control, &singleton.native).await?;
    let result = run_roster(&mut comparison, rename_hash, rename_artifact).await;
    let mut full =
        Comparison::start(service, fixture.projects[2], vec![fixture.indexes[2]]).await?;
    let full_result = async {
        let root = SourceRootId::from_identity(Incarnation::from_bytes([52; 16]));
        let mut public_mcp =
            McpSession::start_scope(fixture, http::Scope::indexes(full.indexes.clone()))?;
        for (id, args) in [
            (2, json!({"query":"ledger"})),
            (
                3,
                json!({"query":"ledger","exact_path":"api/relationship.ts","source_root_id":root}),
            ),
        ] {
            let reply = public_mcp.call_mcp(id, "search_passages", args)?;
            ensure!(
                reply["result"]["structuredContent"]["error"]["code"] == "UNKNOWN_TOOL",
                "public MCP admitted passage search: {reply}"
            );
        }
        for filter in [
            json!({"exact_path":"api/relationship.ts"}),
            json!({"source_root_id": root}),
            json!({"source_root_id":root, "exact_path":"api/relationship.ts"}),
        ] {
            let mut args = json!({"query":"ledger","mode":"lexical","limit":1});
            args.as_object_mut()
                .unwrap()
                .extend(filter.as_object().unwrap().clone());
            let result = full.observe("search", args).await?;
            let member = member_body(&result, &result["members"][0])?;
            ensure!(
                member["hits"]
                    .as_array()
                    .is_some_and(|rows| rows.len() == 1
                        && rows[0]["citation"]["path"] == "api/relationship.ts"),
                "node search lost its file or root"
            );
        }
        for filter in [
            json!({"exact_path":"foreign/missing.ts"}),
            json!({"source_root_id":SourceRootId::from_identity(Incarnation::from_bytes([50;16]))}),
        ] {
            let mut args = json!({"query":"ledger","mode":"lexical","limit":1});
            args.as_object_mut()
                .unwrap()
                .extend(filter.as_object().unwrap().clone());
            let refused = full.observe("search", args).await?;
            ensure!(
                refused["error"]["code"] == "scoped_read_unavailable",
                "foreign search node widened: {refused}"
            );
        }
        for selection in [&mut full, &mut comparison] {
            for (key, invalid) in [
                ("exact_path", Value::Null), ("exact_path", json!("")),
                ("exact_path", json!("  \t")), ("exact_path", json!(42)),
                ("exact_path", json!(false)), ("exact_path", json!([])), ("exact_path", json!({})),
                ("source_root_id", Value::Null), ("source_root_id", json!("")),
                ("source_root_id", json!("  \t")), ("source_root_id", json!("src_broken")),
                ("source_root_id", json!(42)), ("source_root_id", json!(false)),
                ("source_root_id", json!([])), ("source_root_id", json!({})),
            ] {
                let mut args = json!({"query":"ledger"});
                args[key] = invalid;
                let refusal = selection.observe("search", args.clone()).await?;
                ensure!(
                    refusal["error"]["code"] == "invalid_input"
                        && refusal["error"]["query_submitted"] == false
                        && refusal.get("members").is_none(),
                    "malformed selector on {} indexes submitted or widened {args}: {refusal}", selection.indexes.len()
                );
            }
            let unknown = selection.observe("search",
                json!({"query":"ledger","exact_path":"api/relationship.ts","unexpected_node":true})).await?;
            ensure!(unknown["error"]["code"] == "invalid_input" && unknown["error"]["query_submitted"] == false);
        }
        let flag_result = Ctl::new()
            .env("AIRK_MCP_RESPONSE_MODE", "full")
            .without_installation()
            .arg("--service-runtime-dir").arg(&service.installation().control)
            .window(full.native.clone())
            .args(["search", "ledger", "--mode", "lexical", "--limit", "1",
                    "--exact-path", "api/relationship.ts", "--source-root-id", &root.to_string(),
                    "--output", "json"])
            .output()?;
        ensure!(flag_result.status.success(), "public search flags: {}", String::from_utf8_lossy(&flag_result.stderr));
        let wire = body(&serde_json::from_slice(&flag_result.stdout)?)?;
        ensure!(wire["members"][0]["index_id"] == json!(full.indexes[0]), "direct CLI omitted the selected index: {wire}");
        let member = member_body(&wire, &wire["members"][0]).context("direct CLI indexed hit")?;
        ensure!(member["hits"].as_array().is_some_and(|rows| rows.len() == 1 && rows[0]["citation"]["path"] == "api/relationship.ts"),
            "direct CLI search flags lost their selected file: {wire}");
        for (flag, value) in [("--exact-path","  "),("--source-root-id","bad-root")] {
            let invalid = Ctl::new()
                .without_installation().arg("--service-runtime-dir").arg(&service.installation().control)
                .window(full.native.clone()).args(["search","ledger",flag,value,"--output","json"]).output()?;
            let error: Value = serde_json::from_slice(&invalid.stderr)?;
            ensure!(!invalid.status.success() && error["code"] == "invalid_input"
                && error["native"]["query_submitted"] == false, "public {flag} accepted malformed input: {error}");
        }
        let incoming = full
            .observe(
                "relationships",
                json!({
                    "symbol":"ledger.lookup", "kind":"call", "direction":"incoming",
                    "path_prefix":"api/relationship.ts", "hops":1, "limit":5,
                }),
            )
            .await?;
        let incoming = member_body(&incoming, &incoming["members"][0])?;
        ensure!(
            incoming["items"]
                .as_array()
                .is_some_and(|items| items.iter().any(|edge| {
                    edge["kind"] == "call"
                        && edge["citation"]["path"] == "api/relationship.ts"
                        && edge["resolution"] == "syntax_candidate"
                })),
            "whole-index incoming graph did not contain the written call candidate"
        );
        for window in [&mut full, &mut comparison] {
            for args in [
                json!({"view":"indexes","project_id":window.project,"include_watch":null}),
                json!({"view":"indexes","project_id":window.project,"include_watch":0}),
                json!({"view":"indexes","project_id":window.project,"include_watch":"true"}),
                json!({"view":"indexes","project_id":window.project,"include_watch":""}),
                json!({"view":"projects","include_watch":false}),
                json!({"view":"projects","include_watch":true}),
            ] {
                let refusal = window.observe("query_scope", args.clone()).await?;
                ensure!(refusal["error"]["code"] == "invalid_input"
                        && refusal["error"]["query_submitted"] == false && refusal.get("items").is_none(),
                    "invalid watch request on {} indexes submitted or returned items for {args}: {refusal}",
                    window.indexes.len());
            }
        }
        // A one-index window keeps its frozen direct discovery route. The editor
        // asks the existing plan owner for one bounded, explicitly scoped source page.
        let index = fixture.indexes[2];
        let step = json!({"id":"sources","tool":"query_scope","args":{
            "view":"sources","project_id":full.project,"index_id":index,"limit":32,"max_bytes":16384
        }});
        let selection = json!({"project_ids":[full.project],"index_ids":[index],"member_availability":"report"});
        let request = json!({"schema":"airk.parse.request/1","mode":"execute","verification":"off",
            "project_ids":[full.project],"index_ids":[index],"member_availability":"report",
            "plan":{"steps":[step], "budgets":{"calls":1,"fanout":1,"seconds":15,"max_bytes":32768},
                "output":{"view":"raw","max_bytes":32768}},"response_mode":"full"});
        let grant = full.editor.call(json!({"scope_select":{"selection":full.selection}}))?;
        ensure!(grant["scope_identity"].is_string(), "editor did not issue a grant");
        let reply = full.editor.call(json!({"invoke":{"argv":["tools","call","airk_parse","--args",request.to_string(),"--output","json"],"deadline_ms":30000}}))?;
        let envelope: Value = serde_json::from_str(reply["stdout"].as_str().context("editor source-plan stdout")?)?;
        let body = &envelope["structuredContent"];
        ensure!(body["schema"] == "airk.workbench.result/1" && body["executed"] == true && body["steps"][0]["status"] == "complete"
            && body["plan"]["query_scope"] == selection, "singleton source plan refused: {body}");
        let result = &body["steps"][0]["result"];
        let page = result.get("structuredContent").unwrap_or(result);
        ensure!(page["schema"] == "airk.query-scope/1" && page["view"] == "sources"
            && page["selection"]["selection"]["owner"] == "window"
            && page["selection"]["selection"]["scope_identity"] == grant["scope_identity"]
            && page["scope_identity"].is_string() && page["scope_identity"] == body["plan"]["scope_identity"]
            && page["items"].as_array().is_some_and(|rows| !rows.is_empty() && rows.iter().all(|row|
                row["project_id"] == json!(full.project) && row["index_id"] == json!(index) && row["source_root_id"].is_string())),
            "singleton source page lost its grant or membership: {page}");
        for (paused, state) in [(false, "not_watching"), (true, "paused")] {
            let changed = service.request(ControlMethod::Pause {
                project: fixture.registrations[2].binding, paused,
            })?;
            ensure!(matches!(changed, ControlResponse::Registered { project } if project.paused == paused),
                "fixture pause did not reach the native registration");
            let reply = full.observe("query_scope",
                json!({"view":"indexes", "project_id":full.project, "include_watch":true})).await?;
            let rows = reply["items"].as_array().context("whole-index page")?;
            ensure!(rows.len() == 1 && rows[0]["index_id"] == json!(fixture.indexes[2])
                && rows[0]["watch_state"] == state, "whole-index watch state differs: {rows:?}");
        }
        for operation in ["status", "diagnostics"] {
            let result = full.observe(operation, json!({})).await?;
            ensure!(
                result["members"][0]["outcome"] == "complete",
                "{operation} whole-index fixture result unavailable"
            );
        }
        Ok(())
    }
    .await;
    comparison.receipts.append(&mut full.receipts);
    let scope_change = async {
        let original_args = json!({"view":"indexes","project_id":comparison.project,"limit":1,"include_watch":true});
        let previous = comparison.observe("query_scope", original_args.clone()).await?;
        let previous_cursor = previous["cursor"].as_str().context("three-index watch continuation")?;
        let mut replacement = comparison.native.selection.clone();
        replacement.index_ids = vec![fixture.indexes[2]];
        replacement.project_ids = vec![fixture.projects[2]];
        let granted = service.request(ControlMethod::WindowScopeGrant {
            window_id: comparison.native.window_id, lease: comparison.native.lease.clone(), selection: replacement,
        })?;
        ensure!(matches!(granted, ControlResponse::WindowScopeGranted { scope_identity, .. }
            if scope_identity != comparison.native.scope_identity), "the real window scope did not change");
        let mut stale = original_args;
        stale["cursor"] = json!(previous_cursor);
        let ControlResponse::ToolResult { result } = service.request(ControlMethod::ToolsCall {
            tool: "airk_query_scope".into(), selection:comparison.native.tool_selection(),
            arguments:stale.as_object().unwrap().clone(), usage_client:airk_core::usage::ClientFamily::Cli,
            response_mode:ToolResponseMode::Full, read_attempt:None,
        })? else { anyhow::bail!("changed-scope read did not reach the native owner"); };
        let refused = body(&result)?;
        ensure!(matches!(refused["error"]["code"].as_str(), Some("combined_scope_expired" | "scoped_read_unavailable"))
            && refused.get("items").is_none(),
            "old Project and cursor produced data after the window changed");
        comparison.receipts.push(json!({"case":"watch-window-replaced","arguments":stale,"native":result}));
        Ok(())
    }.await;
    comparison.retain()?;
    let close_comparison =
        pipe::close_window(&service.installation().control, &comparison.native).await;
    let close_full = pipe::close_window(&service.installation().control, &full.native).await;
    refused
        .and(result)
        .and(full_result)
        .and(scope_change)
        .and(close_comparison)
        .and(close_full)
}

async fn compare_partial_corpus<'service>(
    fixture: &Fixture,
    combined: &mut Comparison<'service>,
    singleton: &mut Comparison<'service>,
) -> Result<()> {
    let projects = [1, 3].map(|index| fixture.registrations[index].binding);
    for (comparison, explicit_subset) in [(combined, true), (singleton, false)] {
        for operation in ["status", "diagnostics"] {
            let result = comparison
                .observe_with_selection_arguments(operation, json!({}), explicit_subset)
                .await?;
            ensure!(
                result["error"]["code"] == "scoped_read_unavailable"
                    && result["error"]["retryable"] == false
                    && result["error"]["query_submitted"] == false
                    && result.get("members").is_none()
                    && result.get("ranking").is_none(),
                "partial-scope {operation} did not return one pre-query refusal: {result}"
            );
        }
        let ControlResponse::Workers { observations, .. } =
            comparison.service.request(ControlMethod::Workers {
                projects: projects.to_vec(),
            })?
        else {
            anyhow::bail!("fixture did not report worker observations")
        };
        ensure!(
            observations.len() == projects.len()
                && observations.iter().all(|row| {
                    row.identity.is_none() && row.waiting.is_none() && !row.restarting
                }),
            "a partial-scope corpus read activated a cold fixture worker: {}",
            serde_json::to_string(&observations)?
        );
    }
    Ok(())
}

async fn run_roster(
    comparison: &mut Comparison<'_>,
    rename_hash: Sha256Digest,
    rename_artifact: airk_core::identity::ArtifactId,
) -> Result<()> {
    let mut failures = Vec::new();
    let mut probe_publication = None;
    for (operation, args) in [
        (
            "search",
            json!({"query":"boundaryneedle","mode":"lexical","path_prefix":"api/","language":"markdown","evidence_kind":"document","limit":2}),
        ),
        (
            "search",
            json!({"query":"boundaryneedle","mode":"lexical","path_prefix":"api/","language":"markdown","limit":2,"index_ids":[comparison.indexes[0]]}),
        ),
        (
            "find_code",
            json!({"query":"wb_probe","kind":"definition","path":"api/probe.rs","limit":32,"detail":true}),
        ),
        (
            "symbols",
            json!({"name":"wb_probe","path_prefix":"api/","limit":5}),
        ),
        (
            "code_facts",
            json!({"name":"wb_probe","name_match":"exact","path_prefix":"api/","limit":4}),
        ),
        (
            "references",
            json!({"name":"wb_probe","path_prefix":"api/","order":"path","limit":1}),
        ),
        (
            "relationships",
            json!({"symbol":"syntax:api/relationship.rs:28:83:impl_item","kind":"contains","direction":"incoming","path_prefix":"api/relationship.rs","hops":1,"limit":5}),
        ),
        (
            "relationships",
            json!({"symbol":"syntax:api/relationship.rs:0:27:struct_item","kind":"contains","direction":"outgoing","path_prefix":"api/relationship.rs","hops":1,"limit":5}),
        ),
        ("outline", json!({"path":"api/probe.rs","limit":10})),
        (
            "document_facts",
            json!({"path_prefix":"api/payments.xlsx","compact":false,"limit":6}),
        ),
        (
            "file_info",
            json!({"path":"api/valid.md","verification":"report"}),
        ),
        (
            "file_info",
            json!({"path":"api/changed.md","verification":"report"}),
        ),
        (
            "file_info",
            json!({"path":"api/moved.md","verification":"report"}),
        ),
        (
            "file_info",
            json!({"path":"api/rename-old.md","verification":"report","known_hash":rename_hash,"artifact_id":rename_artifact,"follow_moves":true}),
        ),
        (
            "file_info",
            json!({"path":"api/missing.md","verification":"report"}),
        ),
        (
            "read_file",
            json!({"path":"api/probe.rs","start_line":1,"end_line":1,"verification":"report"}),
        ),
        ("context", json!({"path":"api/probe.rs","line":1})),
        (
            "read_file",
            json!({"path":"api/export.docx","start_line":1,"end_line":1,"verification":"report"}),
        ),
        (
            "list_files",
            json!({"prefix":"api/","limit":2,"index_ids":[comparison.indexes[0]]}),
        ),
        ("imports", json!({"path_prefix":"api/","limit":5})),
        ("capabilities", json!({})),
        (
            "query_scope",
            json!({"view":"indexes","project_id":comparison.project,"limit":2}),
        ),
        (
            "query_scope",
            json!({"view":"indexes","project_id":comparison.project,"limit":2,"include_watch":true}),
        ),
    ] {
        let mut args = args;
        if matches!(
            operation,
            "file_info" | "read_file" | "context" | "outline" | "imports" | "relationships"
        ) {
            args["index_ids"] = json!([comparison.indexes[0]]);
        }
        if operation == "read_file" && args["path"] == "api/probe.rs" {
            let Some(publication) = probe_publication.as_ref() else {
                failures.push("cited follow-up has no Find Code publication".into());
                continue;
            };
            args["revision"] = json!(publication);
            args["origin_publication"] = json!(publication);
            args["follow_moves"] = json!(false);
            args["max_bytes"] = json!(8192);
        }
        match comparison.observe(operation, args.clone()).await {
            Ok(result) => {
                if operation == "query_scope" {
                    let rows = result["items"].as_array().context("scoped indexes")?;
                    ensure!(rows.len() == 2, "the three-index fixture must paginate");
                    for row in rows {
                        let index = serde_json::from_value(row["index_id"].clone())?;
                        ensure!(
                            comparison.indexes.contains(&index),
                            "foreign index on the page"
                        );
                        if args["include_watch"] == true {
                            ensure!(
                                row["watch_state"] == "unavailable",
                                "partial Project scope must conceal the backing watch state: {row}"
                            );
                        } else {
                            ensure!(
                                row.get("watch_state").is_none(),
                                "unrequested watch disclosure"
                            );
                        }
                    }
                }
                if operation == "find_code" {
                    probe_publication =
                        result["publication_vector"]["members"][0]["publication"]["token"]
                            .as_str()
                            .map(str::to_owned);
                }
                if let Err(error) = verify_observation(operation, &args, &result) {
                    failures.push(format!("{operation} observation: {error:#}"));
                }
                if let Some(cursor) = result["cursor"]
                    .as_str()
                    .or_else(|| result["page"]["cursor"].as_str())
                {
                    let mut next = args;
                    next["cursor"] = json!(cursor);
                    match comparison.observe(operation, next.clone()).await {
                        Ok(last) if operation == "query_scope" => {
                            let rows =
                                last["items"].as_array().context("last scoped index page")?;
                            ensure!(
                                rows.len() == 1 && last["truncated"] == false,
                                "missing final index"
                            );
                            if next["include_watch"] == true {
                                ensure!(
                                    rows[0]["watch_state"] == "unavailable",
                                    "final Project index scope is partial"
                                );
                            } else {
                                ensure!(
                                    rows[0].get("watch_state").is_none(),
                                    "unrequested watch disclosure on final page"
                                );
                            }
                        }
                        Ok(_) => {}
                        Err(error) => failures.push(format!("{operation} continuation: {error:#}")),
                    }
                }
            }
            Err(error) => failures.push(format!("{operation}: {error:#}")),
        }
    }
    ensure!(
        failures.is_empty(),
        "Evidence comparison failures:\n{}",
        failures.join("\n")
    );
    Ok(())
}

fn verify_observation(operation: &str, args: &Value, result: &Value) -> Result<()> {
    let body = &result["members"][0]["result"];
    let body = body.get("structuredContent").unwrap_or(body);
    match (
        operation,
        args["path"].as_str(),
        args["path_prefix"].as_str(),
    ) {
        ("search", _, _) if args["mode"] == "lexical" => {
            ensure!(
                body["execution"]["served_mode"] == "lexical"
                    && body["hits"].as_array().is_some_and(|hits| !hits.is_empty()),
                "lexical fixture did not publish searchable evidence: {body}"
            );
        }
        ("read_file", Some("api/probe.rs"), _) => {
            ensure!(
                result["members"]
                    .as_array()
                    .is_some_and(|members| members.len() == 1)
                    && result["members"][0]["outcome"] == "complete"
                    && body["read"]["status"] == "content"
                    && body["hits"][0]["citation"]["path"] == "api/probe.rs"
                    && body["hits"][0]["text"]
                        .as_str()
                        .is_some_and(|text| text.contains("wb_probe")),
                "cited WindowScope follow-up did not return the exact indexed excerpt: {body}"
            );
        }
        ("relationships", _, _) if args["direction"] == "outgoing" => {
            ensure!(
                body["items"]
                    .as_array()
                    .is_some_and(|items| items.iter().any(|edge| {
                        edge["kind"] == "contains"
                            && edge["citation"]["path"] == "api/relationship.rs"
                    })),
                "requested {} relationship was absent",
                args["direction"]
            );
        }
        ("relationships", _, _) => {
            ensure!(
                result["members"][0]["outcome"] == "complete" && body["items"] == json!([]),
                "a partial source scope exposed an unproved incoming endpoint"
            );
        }
        ("document_facts", _, Some("api/payments.xlsx")) => {
            ensure!(
                body["items"]
                    .as_array()
                    .is_some_and(|items| items.iter().any(|fact| {
                        fact["citation"]["location"]["WorksheetRow"]
                            == json!({"row":18,"sheet":"Payouts"})
                            && fact["document"]["table"]["cells"]
                                .as_array()
                                .is_some_and(|cells| {
                                    cells.iter().any(|cell| cell["address"] == "D18")
                                })
                    })),
                "XLSX fact did not preserve worksheet row and cell coordinates"
            );
        }
        ("file_info", Some("api/rename-old.md"), _) => {
            ensure!(
                body["read"]["basis"] == "unique_compatible_content"
                    && body["read"]["resolved_path"] == "api/rename-new.md",
                "the native resolver did not transfer the indexed artifact"
            );
        }
        ("file_info", Some(path), _) => {
            let expected = match path {
                "api/valid.md" => "matched",
                "api/changed.md" => "mismatch",
                "api/moved.md" | "api/missing.md" => "missing",
                _ => anyhow::bail!("unexpected fixture path {path}"),
            };
            let source = &body["source_verification"]["sources"][0];
            ensure!(
                source["path"] == path && source["state"] == expected,
                "expected {expected} source verification, got {}",
                source["state"]
            );
        }
        _ => {}
    }
    Ok(())
}
