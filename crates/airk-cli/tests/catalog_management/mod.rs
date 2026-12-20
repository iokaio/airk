// SPDX-License-Identifier: Apache-2.0
//! Management reads through the authenticated browser route, framed editor session and operator CLI.
mod actions;
mod journey;
mod snapshot;
mod stale_reviews;
use super::{
    admin_bearer, admin_url, bookmark_port, common, exchange, exchange_before, http_request,
};
use airk_core::{
    identity::Incarnation,
    native_admin::{NativeAdminAssembly, NativeAdminChunk},
};
use airkctl::contract::{I2_CONTRACT, MAX_RESPONSE_FRAME_BYTES, SESSION_PROTOCOL};
use anyhow::{Context, Result, ensure};
use serde_json::{Value, json};
use std::{
    net::{Ipv4Addr, Shutdown, TcpListener, TcpStream},
    path::Path,
    time::{Duration, Instant},
};

struct Editor {
    stream: TcpStream,
    next: u64,
    worker: Option<std::thread::JoinHandle<u8>>,
    native_failure: std::sync::Arc<std::sync::Mutex<Option<(Incarnation, String)>>>,
}

fn registry_unknown(envelope: &Value) -> bool {
    envelope["error"]["code"] == common::registry::UNKNOWN
}

fn catalog_observation(
    operation: &str,
    mut observe: impl FnMut() -> Result<(u16, Value)>,
) -> Result<(u16, Value)> {
    let repeatable = matches!(
        operation,
        "catalog.page"
            | "catalog.detail"
            | "catalog.preview"
            | "catalog.receipt"
            | "catalog.index_setup_draft"
            | "catalog.index_setup_receipt"
            | "catalog.source_draft"
            | "catalog.source_observation"
            | "indexes.progress"
            | "indexes.status"
    );
    let until = std::time::Instant::now() + Duration::from_secs(30);
    loop {
        let reply = observe()?;
        let (status, envelope) = &reply;
        let error = &envelope["error"];
        let delay = if repeatable && error["code"] == "registry_busy" {
            ensure!(
                *status == 409
                    && error["class"] == "refused"
                    && error["retryable"] == true
                    && error["retry_after_ms"] == 100
                    && error["native"]
                        == json!({"status":"retry","code":"registry_busy","retry_after_ms":100}),
                "catalog observation lost its typed registry retry guidance: {envelope}"
            );
            Duration::from_millis(100)
        } else if operation == "catalog.receipt" && registry_unknown(envelope) {
            // A receipt can disclose uncertainty about the original mutation.
            Duration::from_millis(25)
        } else {
            return Ok(reply);
        };
        if std::time::Instant::now() + delay >= until {
            return Ok(reply);
        }
        std::thread::sleep(delay);
    }
}

impl Editor {
    fn open(control: &Path, discovery: common::ctl::FixtureDiscovery) -> Result<Self> {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))?;
        let stream = TcpStream::connect(listener.local_addr()?)?;
        stream.set_read_timeout(Some(Duration::from_secs(30)))?;
        stream.set_write_timeout(Some(Duration::from_secs(30)))?;
        let (writer, _) = listener.accept()?;
        let reader = writer.try_clone()?;
        let mut options =
            airkctl::cli::session::Options::new(env!("CARGO_PKG_VERSION"), "0".repeat(64));
        options.control_root = Some(control.to_owned());
        options.capabilities = vec!["admin-management/1".into()];
        let command_discovery = discovery.clone();
        let native_failure = std::sync::Arc::new(std::sync::Mutex::new(None));
        let observed = native_failure.clone();
        let options = options
            .with_fixture_discovery(move || command_discovery())
            .with_fixture_admin_failure(move |request, detail| {
                *observed.lock().unwrap() = Some((request, detail));
            });
        let worker = std::thread::spawn(move || {
            airkctl::install::with_fixture_discovery(
                move || discovery(),
                || airkctl::cli::session::serve_streams(reader, writer, options),
            )
        });
        let mut editor = Self {
            stream,
            next: 1,
            worker: Some(worker),
            native_failure,
        };
        let (_, hello) = editor.frame(json!({"hello":{"protocol":SESSION_PROTOCOL,
            "client":{"name":"catalog-management","version":"1"},"i2_contracts":[I2_CONTRACT]}}))?;
        ensure!(hello["status"] == "hello", "editor hello: {hello}");
        Ok(editor)
    }

    fn frame(&mut self, request: Value) -> Result<(Incarnation, Value)> {
        let id = Incarnation::from_bytes(u128::from(self.next).to_be_bytes());
        self.next += 1;
        airk_ipc::frame::write_frame(&mut self.stream, &json!({"id":id,"request":request}))?;
        let reply: Value =
            airk_ipc::frame::read_frame_limited(&mut self.stream, MAX_RESPONSE_FRAME_BYTES)?
                .context("editor session ended before reply")?;
        ensure!(reply["id"] == json!(id), "crossed response");
        Ok((id, reply["outcome"].clone()))
    }

    fn call(&mut self, op: &str, input: &Value) -> Result<(u16, Value)> {
        catalog_observation(op, || self.call_once(op, input))
    }

    fn call_once(&mut self, op: &str, input: &Value) -> Result<(u16, Value)> {
        self.call_once_before(op, input, Instant::now() + Duration::from_secs(20))
    }

    fn call_once_before(
        &mut self,
        op: &str,
        input: &Value,
        until: Instant,
    ) -> Result<(u16, Value)> {
        let started = Instant::now();
        let deadline_ms = until
            .saturating_duration_since(started)
            .as_millis()
            .min(20_000);
        ensure!(deadline_ms > 0, "editor deadline expired before {op}");
        let deadline_ms = u64::try_from(deadline_ms)?;
        let (target, mut response) = self
            .frame(json!({"admin_call":{"operation":op,"body":input,"deadline_ms":deadline_ms}}))?;
        let mut assembly = NativeAdminAssembly::default();
        let mut offset = 0;
        loop {
            if response["status"] != "admin_chunk" {
                let detail = self
                    .native_failure
                    .lock()
                    .unwrap()
                    .take()
                    .filter(|(request, _)| *request == target);
                anyhow::bail!(
                    "editor response to {op} for {input} at offset {offset} after {:?}: {response}; I1 diagnostic: {detail:?}",
                    started.elapsed()
                );
            }
            let chunk: NativeAdminChunk = serde_json::from_value(response["chunk"].clone())?;
            offset = chunk.validate()?;
            if let Some(envelope) = assembly.push(&chunk)? {
                return Ok((chunk.http_status, envelope));
            }
            (_, response) = self.frame(json!({"admin_read":{"target":target,"offset":offset}}))?;
        }
    }
}
impl Drop for Editor {
    fn drop(&mut self) {
        let _ = self.stream.shutdown(Shutdown::Both);
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}

/// One rule for the whole first source root of the first index. `page` sends a
/// `catalog.page` request and returns its envelope.
fn whole_index_rules(mut page: impl FnMut(&Value) -> Result<Value>) -> Result<Value> {
    let mut first = |kind: &str, index: &Value| -> Result<Value> {
        let reply = page(
            &json!({"catalog_page":{"request":{"kind":kind,"index_id":index,"project_id":null,
                "after":null,"expected_catalog_revision":null,"limit":32,"max_bytes":49152}}}),
        )?;
        let id = reply["result"]["page"]["items"][0]["value"]["id"].clone();
        ensure!(id.is_string(), "fixture {kind}: {reply}");
        Ok(id)
    };
    let index = first("indexes", &Value::Null)?;
    let source = first("sources", &index)?;
    Ok(json!([{"at":{"index_id":index,"source_root_id":source,"path":""},"mode":"subtree"}]))
}

fn cli(
    control: &Path,
    discovery: common::ctl::FixtureDiscovery,
    argv: &[&str],
    input: &Value,
) -> Result<(u8, Vec<Value>)> {
    let mut command = common::ctl::Ctl::new();
    command
        .with_fixture_discovery(discovery.clone())
        .args(["--output", "json", "--service-runtime-dir"])
        .arg(control)
        .args(argv)
        .input(serde_json::to_vec(input)?);
    let read = argv.starts_with(&["library", "show"])
        || matches!(argv, ["--service-project", _, "index", "watch", "status"])
        || (argv == ["service", "rpc", "--stdin"]
            && serde_json::from_value(input.clone())
                .is_ok_and(|method| common::registry::observation(&method)));
    let until = std::time::Instant::now() + Duration::from_secs(30);
    let (code, records) = loop {
        let output = common::read_retry::once_until(&command, until)?;
        let code = u8::try_from(output.status.code().context("CLI exit code")?)?;
        let records: Vec<Value> = if output.stdout.is_empty() {
            Vec::new()
        } else {
            vec![serde_json::from_slice(&output.stdout)?]
        };
        let unknown = common::registry_reply_unknown(&output).is_some()
            || records
                .iter()
                .any(|row| row["status"] == "failure" && row["code"] == common::registry::UNKNOWN);
        if read && unknown && std::time::Instant::now() + Duration::from_millis(25) < until {
            std::thread::sleep(Duration::from_millis(25));
            continue;
        }
        if code == 0 {
            ensure!(
                output.stderr.is_empty(),
                "CLI stderr: {}",
                String::from_utf8_lossy(&output.stderr)
            );
        } else if unknown && let ["--service-project", binding, "index", "watch", "off"] = argv {
            let mut status = common::ctl::Ctl::new();
            status
                .with_fixture_discovery(discovery)
                .args(["--output", "json", "--service-runtime-dir"])
                .arg(control)
                .args(["--service-project", binding, "index", "watch", "status"]);
            loop {
                let observed = common::read_retry::once_until(&status, until)?;
                if common::registry_reply_unknown(&observed).is_some() {
                    continue;
                }
                ensure!(
                    observed.status.success(),
                    "watch status: {}",
                    String::from_utf8_lossy(&observed.stderr)
                );
                let observed: Value = serde_json::from_slice(&observed.stdout)?;
                ensure!(
                    observed["status"] == "watch"
                        && observed["project"] == *binding
                        && observed["observation"]["enabled"] == false,
                    "scoped watch status did not settle: {observed}"
                );
                return Ok((0, vec![observed]));
            }
        }
        break (code, records);
    };
    Ok((code, records))
}

struct Catalog<'a> {
    service: &'a common::Service,
    port: u16,
    bearer: String,
    editor: Editor,
}

impl Catalog<'_> {
    fn cli(&self, argv: &[&str], input: &Value) -> Result<(u8, Vec<Value>)> {
        cli(
            &self.service.control,
            self.service.fixture_discovery(),
            argv,
            input,
        )
    }

    fn browser(&self, operation: &str, body: &Value) -> Result<(u16, Value)> {
        catalog_observation(operation, || self.browser_once(operation, body))
    }

    fn browser_once(&self, operation: &str, body: &Value) -> Result<(u16, Value)> {
        self.browser_once_before(operation, body, Instant::now() + Duration::from_secs(60))
    }

    fn browser_once_before(
        &self,
        operation: &str,
        body: &Value,
        until: Instant,
    ) -> Result<(u16, Value)> {
        let host = format!("127.0.0.1:{}", self.port);
        let reply = exchange_before(
            self.port,
            http_request(
                "POST",
                &format!("/admin/api/v1/call/{operation}"),
                &[
                    ("Host", &host),
                    ("Origin", &format!("http://{host}")),
                    ("Sec-Fetch-Site", "same-origin"),
                    ("Authorization", &self.bearer),
                    ("X-AIRK-Request", "1"),
                    ("Content-Type", "application/json"),
                ],
                &body.to_string(),
            ),
            until,
        )?;
        Ok((reply.status, serde_json::from_slice(&reply.body)?))
    }

    fn both(&mut self, operation: &str, body: &Value) -> Result<(u16, Value)> {
        let started = std::time::Instant::now();
        let browser = self.browser(operation, body)?;
        let browser_ms = started.elapsed().as_millis();
        let editor = self.editor.call(operation, body);
        if editor.as_ref().map_or(true, |editor| editor != &browser) {
            let editor_evidence = match &editor {
                Ok(editor) => json!(editor),
                Err(error) => json!({"error":format!("{error:#}")}),
            };
            let capture = serde_json::to_vec(&json!({
                "operation":operation, "request":body, "http":browser, "http_ms":browser_ms,
                "editor":editor_evidence,
            }))?;
            common::http::retain_http_failure(
                &self.service.control,
                Incarnation::from_bytes([14; 16]),
                0,
                operation,
                &capture,
            )?;
        }
        let editor = editor.with_context(|| {
            format!("HTTP response to {operation} in {browser_ms} ms for {body}: {browser:?}")
        })?;
        ensure!(
            browser == editor,
            "complete {operation} responses differ for {body}: {browser:?} {editor:?}"
        );
        Ok(browser)
    }

    fn create_set_and_recover(&mut self) -> Result<()> {
        let (_, start) = self.both("catalog.page", &json!({"catalog_page":{"request":{"kind":"projects",
            "index_id":null,"project_id":null,"after":null,"expected_catalog_revision":null,"limit":32,"max_bytes":49152}}}))?;
        let id = "prj_12341234123412341234123412341234";
        let revision = start["result"]["page"]["revision"].clone();
        let rules = whole_index_rules(|input| Ok(self.both("catalog.page", input)?.1))?;
        let request = json!({"expected_catalog_revision":revision,
            "operation":{"operation":"create_group","id":id,"name":"Catalog parity set","rules":rules}});
        let (status, preview) = self.browser(
            "catalog.preview",
            &json!({"catalog_preview":{"request":request}}),
        )?;
        ensure!(
            status == 200 && preview["review"].is_string(),
            "create set review: {preview}"
        );
        let (status, applied) = self.browser("catalog.apply", &json!({"review":preview["review"],
            "method":{"catalog_apply":{"request":request,"preview_digest":preview["result"]["preview_digest"]}}}))?;
        use common::catalog_receipts::{Review, poll, replies};
        let review = Review::catalog(
            &preview["result"]["preview"],
            &request,
            &preview["result"]["preview_digest"],
        );
        let unknown = review.recover(&applied)?;
        ensure!(
            (status == 200 && applied["result"]["status"] == "catalog_applied") || unknown,
            "set apply: {applied}"
        );
        let until = Instant::now() + Duration::from_secs(30);
        let body = json!({"review":preview["review"],"method":{"catalog_receipt":{}}});
        let receipt = poll(
            review,
            &applied,
            replies(until, || {
                self.browser_once_before("catalog.receipt", &body, until)
            }),
        )?
        .context("set apply was not prepared")?;
        ensure!(
            unknown || applied["result"]["receipt"] == receipt["result"]["receipt"],
            "original receipt changed: {applied} / {receipt}"
        );
        let (status, detail) = self.both(
            "catalog.detail",
            &json!({"catalog_detail":{
            "entity":{"kind":"project","id":id},"expected_catalog_revision":null}}),
        )?;
        let (code, rows) = self.cli(&["library", "show", "--set", id], &Value::Null)?;
        ensure!(
            status == 200 && code == 0 && rows == [detail["result"].clone()],
            "set detail: {detail} {rows:?}"
        );
        ensure!(detail["result"]["detail"]["item"]["value"]["name"] == "Catalog parity set");
        Ok(())
    }

    fn catalog_pages(&mut self) -> Result<()> {
        let mut input = json!({"catalog_page":{"request":{"kind":"indexes","index_id":null,"project_id":null,
            "after":null,"expected_catalog_revision":null,"limit":1,"max_bytes":49152}}});
        let mut pages = Vec::new();
        for _ in 0..2 {
            let (status, envelope) = self.both("catalog.page", &input)?;
            ensure!(status == 200, "catalog.page: {envelope}");
            let result = &envelope["result"];
            ensure!(
                result["page"]["items"].as_array().map(Vec::len) == Some(1),
                "expected one index: {result}"
            );
            let (code, rpc) = self.cli(&["service", "rpc", "--stdin"], &input)?;
            ensure!(
                code == 0 && rpc == [result.clone()],
                "service rpc page differs: {rpc:?}"
            );
            let mut argv = vec!["library", "list", "--kind", "indexes", "--limit", "1"];
            let cursor = input["catalog_page"]["request"]["after"].to_string();
            if cursor != "null" {
                argv.extend(["--after", &cursor]);
            }
            let (code, rows) = self.cli(&argv, &Value::Null)?;
            ensure!(
                code == 0 && rows == [result.clone()],
                "named library page differs: {rows:?}"
            );
            pages.push(result.clone());
            input["catalog_page"]["request"]["after"] = result["page"]["continuation"].clone();
            input["catalog_page"]["request"]["expected_catalog_revision"] =
                result["page"]["revision"].clone();
        }
        ensure!(
            !pages[0]["page"]["continuation"].is_null()
                && pages[1]["page"]["continuation"].is_null()
        );
        let (code, all) = self.cli(&["library", "list", "--limit", "1", "--all"], &Value::Null)?;
        ensure!(
            code == 0 && all == [json!({"status": "catalog_list", "pages": &pages})],
            "all pages differ: {all:?}"
        );
        let revision = pages[0]["page"]["revision"]
            .as_u64()
            .context("catalog revision")?;
        input["catalog_page"]["request"]["expected_catalog_revision"] = json!(revision - 1);
        let (status, refused) = self.both("catalog.page", &input)?;
        ensure!(
            status >= 400 && refused["ok"] == false,
            "stale catalog accepted: {refused}"
        );
        let (code, rows) = self.cli(
            &[
                "library",
                "list",
                "--limit",
                "1",
                "--revision",
                &(revision - 1).to_string(),
            ],
            &Value::Null,
        )?;
        ensure!(
            code != 0 && refused["error"]["native"] == rows[0],
            "stale refusal differs: {refused} {rows:?}"
        );
        Ok(())
    }
}

#[test]
fn authenticated_admin_reads_new_index_status_without_reopening_the_session() -> Result<()> {
    use airk_core::{catalog_management::CatalogEntity, index_catalog::IndexId};

    let source = tempfile::tempdir()?;
    let data = tempfile::tempdir()?;
    let new = tempfile::tempdir()?;
    let new_root = new.path().join("source");
    let new_data = new.path().join("data");
    std::fs::create_dir(&new_root)?;
    std::fs::write(
        new_root.join("new.md"),
        "Evidence for the newly created index.\n",
    )?;
    let service = common::Service::reviewed(source.path(), data.path(), "status-existing");
    let result = (|| -> Result<()> {
        let (code, url, stderr) = admin_url(&service.control);
        ensure!(code == 0, "Admin URL: {stderr}");
        let port = bookmark_port(&url);
        let host = format!("127.0.0.1:{port}");
        let origin = format!("http://{host}");
        let entry = airkctl::admin::browser_entry_for_fixture(
            &service.control,
            env!("CARGO_PKG_VERSION"),
            "/admin/spaces/service/manage/index-library",
        )
        .map_err(|error| anyhow::anyhow!("Admin launch refused: {}", error.code))?;
        let path = entry
            .strip_prefix(&origin)
            .context("Admin listener changed")?;
        let admitted = exchange(
            port,
            http_request(
                "GET",
                path,
                &[("Host", &host), ("Sec-Fetch-Site", "none")],
                "",
            ),
        )?;
        ensure!(admitted.status == 303, "Admin sign-in: {}", admitted.json());
        let cookie = admitted
            .header("set-cookie")
            .and_then(|header| header.split_once(';'))
            .context("Admin sign-in did not issue a cookie")?
            .0;
        let browser_until =
            |operation: &str, body: &Value, until: Instant| -> Result<(u16, Value)> {
                catalog_observation(operation, || {
                    let reply = exchange_before(
                        port,
                        http_request(
                            "POST",
                            &format!("/admin/api/v1/call/{operation}"),
                            &[
                                ("Host", &host),
                                ("Origin", &origin),
                                ("Cookie", cookie),
                                ("Sec-Fetch-Site", "same-origin"),
                                ("X-AIRK-Request", "1"),
                                ("Content-Type", "application/json"),
                            ],
                            &body.to_string(),
                        ),
                        until,
                    )?;
                    Ok((reply.status, serde_json::from_slice(&reply.body)?))
                })
            };
        let browser = |operation: &str, body: Value| {
            browser_until(operation, &body, Instant::now() + Duration::from_secs(60))
        };
        let (status, before) = browser(
            "catalog.page",
            json!({"catalog_page":{"request":{
                "kind":"indexes","index_id":null,"project_id":null,"after":null,
                "expected_catalog_revision":null,"limit":32,"max_bytes":49152
            }}}),
        )?;
        ensure!(status == 200, "catalog before setup: {before}");
        let (status, review) = browser(
            "catalog.index_setup_draft",
            json!({"catalog_index_setup_draft":{
                "selection":{"expected_catalog_revision":before["result"]["page"]["revision"],
                    "name":"New status fixture","primary_root":new_root,"data_root":new_data,
                    "collection":"status-new","additional_roots":[],"setup_watch":true}
            }}),
        )?;
        ensure!(
            status == 200 && review["review"].is_string(),
            "setup review: {review}"
        );
        use common::catalog_receipts::{Review, poll, replies};
        let until = Instant::now() + Duration::from_secs(60);
        let (status, created) = browser_until(
            "catalog.index_setup_apply",
            &json!({
                "review":review["review"],"method":{"catalog_index_setup_apply":{"draft":review["result"]["draft"]}}
            }),
            until,
        )?;
        let setup = Review::setup(&review["result"]);
        let settled;
        let receipt = if setup.recover(&created)? {
            let body =
                json!({"review":review["review"],"method":{"catalog_index_setup_receipt":{}}});
            settled = poll(
                setup,
                &created,
                replies(until, || {
                    browser_until("catalog.index_setup_receipt", &body, until)
                }),
            )?
            .context("index setup was not prepared")?;
            &settled["result"]["receipt"]
        } else {
            ensure!(
                status == 200 && created["result"]["receipt"]["stage"] == "ready",
                "setup: {created}"
            );
            &created["result"]["receipt"]
        };
        let index: IndexId = serde_json::from_value(receipt["index_id"].clone())?;

        use notify::{Event, EventKind, RecursiveMode, Watcher};
        let (changed, changes) = std::sync::mpsc::sync_channel(1);
        let mut watcher = notify::recommended_watcher(move |event: notify::Result<Event>| {
            if !event
                .as_ref()
                .is_ok_and(|event| matches!(event.kind, EventKind::Access(_)))
            {
                let _ = changed.try_send(event.map(|_| ()));
            }
        })?;
        watcher.watch(&service.control, RecursiveMode::Recursive)?;
        watcher.watch(&new_data, RecursiveMode::Recursive)?;
        let status_body = json!({"index_id":index});
        let until = Instant::now() + Duration::from_secs(30);
        let first = loop {
            let (status, packet) = browser_until("indexes.status", &status_body, until)?;
            ensure!(status == 200, "status after setup: {packet}");
            let tool = &packet["result"]["result"];
            let body = &tool["structuredContent"];
            if body["index_error"]["code"] != "memory_budget" {
                break packet;
            }
            ensure!(
                packet["result"]["status"] == "tool_result"
                    && tool["isError"] == false
                    && body["health"] == "unknown"
                    && body["index_state"] == "unknown"
                    && body["index_error"]["stage"] == "setup"
                    && body["index_error"]["retryable"] == true
                    && body["index_error"]["message"] == "Waiting for memory"
                    && body["requested_scope"]["confirmed"] == false
                    && body["requested_scope"]["selection"]["window_scope_selection"]["index_ids"]
                        == json!([index])
                    && body.get("scope_observation").is_none()
                    && ["files", "chunks", "publication"]
                        .iter()
                        .all(|field| body.get(field) == Some(&Value::Null)),
                "memory admission did not return an unobserved status: {packet}"
            );
            changes.recv_timeout(until.saturating_duration_since(Instant::now()))
                .with_context(|| format!("worker did not reach readiness before the original status deadline: {packet}"))??;
        };
        let first = scope_status(&first, index)?;
        let binding = &receipt["request"]["registration"]["binding"];
        let mut editor = Editor::open(&service.control, service.fixture_discovery())?;
        let entity = serde_json::to_value(CatalogEntity::Index { id: index })?;
        let (status, detail) = editor.call(
            "catalog.detail",
            &json!({"catalog_detail":{
                "entity":entity,"expected_catalog_revision":null
            }}),
        )?;
        ensure!(
            status == 200
                && detail["result"]["detail"]["item"]["value"]["id"] == json!(index)
                && detail["result"]["detail"]["item"]["value"]["tombstone"] == false,
            "Management detail after setup: {detail}"
        );
        let progress_request = json!({"progress":{"project":binding}});
        for (status, progress) in [
            browser("indexes.progress", progress_request.clone())?,
            editor.call("indexes.progress", &progress_request)?,
        ] {
            ensure!(
                status == 200
                    && progress["result"]["project"] == *binding
                    && progress["result"].get("vector_counts").is_none(),
                "Management progress for non-vector work: {progress}"
            );
        }

        let (code, cli) = cli(
            &service.control,
            service.fixture_discovery(),
            &["index", "status", "--index", &index.to_string()],
            &Value::Null,
        )?;
        ensure!(code == 0 && cli.len() == 1, "CLI status: {cli:?}");
        let cli = cli[0].get("structuredContent").unwrap_or(&cli[0]);
        let selection = &cli["scope_observation"]["members"];
        assert_eq!(
            selection, &first["scope_observation"]["members"],
            "whole-index scope differs"
        );
        assert!(
            cli["index_state"].is_string() && cli.get("vector_counts").is_none(),
            "CLI did not return legacy readiness for non-vector work: {cli}"
        );

        // Status is retained on management and CLI. MCP advertises evidence tools.
        let mut mcp = common::http::HttpMcpSession::start(
            &service.control,
            common::http::Scope::indexes([index]),
        )?;
        let initialized = mcp.request(
            1,
            "initialize",
            json!({"protocolVersion":"2024-11-05","capabilities":{},
            "clientInfo":{"name":"admin-status-fixture","version":"1"}}),
        )?;
        ensure!(
            initialized["result"]["protocolVersion"].is_string(),
            "MCP initialize: {initialized}"
        );
        mcp.send(json!({"jsonrpc":"2.0","method":"notifications/initialized"}))?;
        let unsupported = mcp.request(
            2,
            "tools/call",
            json!({"name":"index_status","arguments":{}}),
        )?;
        assert_eq!(
            unsupported["result"]["structuredContent"]["error"]["code"], "UNKNOWN_TOOL",
            "{unsupported}"
        );
        Ok(())
    })();
    service.shutdown_reviewed()?;
    result
}

fn scope_status(packet: &Value, index: airk_core::index_catalog::IndexId) -> Result<&Value> {
    let tool = &packet["result"]["result"];
    let body = &tool["structuredContent"];
    ensure!(
        packet["result"]["status"] == "tool_result"
            && tool["isError"] == false
            && matches!(
                body["index_state"].as_str(),
                Some("available" | "unavailable")
            )
            && body["scope_observation"]["members"][0]["index_id"] == json!(index),
        "new index did not return a native readiness observation: {packet}"
    );
    Ok(body)
}

#[test]
fn catalog_pages_and_project_settings_match_http_framed_editor_and_cli() -> Result<()> {
    let source = tempfile::tempdir()?;
    let data = tempfile::tempdir()?;
    let extra = tempfile::tempdir()?;
    let new_root = tempfile::tempdir()?;
    let browser_setup = tempfile::tempdir()?;
    std::fs::create_dir(browser_setup.path().join("source"))?;
    std::fs::create_dir(browser_setup.path().join("data"))?;
    std::fs::create_dir(browser_setup.path().join("additional"))?;
    let browse_root = tempfile::tempdir()?;
    let new_data = tempfile::tempdir()?;
    let second_source = tempfile::tempdir()?;
    let second_data = tempfile::tempdir()?;
    std::fs::write(
        source.path().join("operator.md"),
        "Catalog fixture evidence.\n",
    )?;
    std::fs::write(
        source.path().join("remainder.md"),
        "Evidence retained by the original index.\n",
    )?;
    let service = common::Service::reviewed(source.path(), data.path(), "catalog-primary");
    let result = (|| -> Result<()> {
        let secondary = service.additional_project(
            second_source.path(),
            second_data.path(),
            "catalog-secondary",
        )?;
        let (code, url, err) = admin_url(&service.control);
        ensure!(code == 0 && err.is_empty(), "fixture Admin URL: {err}");
        let mut catalog = Catalog {
            service: &service,
            port: bookmark_port(&url),
            bearer: admin_bearer(&service)?,
            editor: Editor::open(&service.control, service.fixture_discovery())?,
        };
        catalog.catalog_pages()?;
        catalog.create_set_and_recover()?;
        service.settle_reviewed_index(
            source.path(),
            data.path(),
            std::time::Instant::now() + Duration::from_secs(120),
        )?;
        if let Some(cli) = std::env::var_os("AIRK_TEST_CATALOG_UI_CLI") {
            journey::run(
                &catalog,
                &service,
                Path::new(&cli),
                journey::View::Management(browser_setup.path()),
            )?;
        }
        let binding = service.project.binding.to_string();
        snapshot::retained(
            &mut catalog,
            &service,
            snapshot::Read::Health,
            json!("health"),
        )?;
        snapshot::retained(
            &mut catalog,
            &service,
            snapshot::Read::Workers,
            json!({"workers":{"projects":[binding,secondary.binding]}}),
        )?;
        for project in [service.project.binding, secondary.binding] {
            snapshot::retained(
                &mut catalog,
                &service,
                snapshot::Read::Progress,
                json!({"progress":{"project":project}}),
            )?;
        }
        for view in [
            "extraction_policy",
            "roots",
            "scan_limits",
            "quota_policy",
            "quota_status",
        ] {
            let input =
                json!({"usage_document":{"project":binding,"read":{"settings":{"view":view}}}});
            if view == "quota_status" {
                snapshot::retained(&mut catalog, &service, snapshot::Read::Quota, input)?;
                continue;
            }
            let (status, envelope) = catalog.both("usage.document", &input)?;
            ensure!(status == 200, "settings {view}: {envelope}");
            let (code, named) = catalog.cli(
                &["--service-project", &binding, "settings", "project", view],
                &Value::Null,
            )?;
            ensure!(
                code == 0 && named == [envelope["result"]["document"].clone()],
                "settings CLI differs for {view}: {named:?} {envelope}"
            );
        }
        std::fs::write(extra.path().join("additional.md"), "Independent source.\n")?;
        catalog.before_setup(browse_root.path())?;
        catalog.source_changes(&service, extra.path())?;
        catalog.index_setup(new_root.path(), new_data.path())?;
        Ok(())
    })();
    service.shutdown_reviewed()?;
    result
}

#[test]
#[ignore = "requires the sealed management-parity export bundle and independent headless client"]
fn catalog_exports_after_reload_and_source_movement() -> Result<()> {
    let cli =
        std::env::var_os("AIRK_TEST_CATALOG_UI_CLI").context("isolated operator CLI required")?;
    let source = tempfile::tempdir()?;
    let data = tempfile::tempdir()?;
    let extra = tempfile::tempdir()?;
    std::fs::write(
        source.path().join("original.md"),
        "Two-page catalog export fixture.\n",
    )?;
    std::fs::write(extra.path().join("extra.md"), "Source movement.\n")?;
    let service = common::Service::reviewed(source.path(), data.path(), "catalog-export");
    let result = (|| -> Result<()> {
        let (code, indexes) = self::cli(
            &service.control,
            service.fixture_discovery(),
            &["library", "list"],
            &Value::Null,
        )?;
        ensure!(code == 0, "fixture index list: {indexes:?}");
        let index = indexes[0]["page"]["items"][0]["value"]["id"]
            .as_str()
            .context("fixture index")?;
        for n in 0..33 {
            let name = format!("Export {} {n:02}", if n % 5 == 0 { "keep" } else { "set" });
            let (code, rows) = self::cli(
                &service.control,
                service.fixture_discovery(),
                &[
                    "library",
                    "set-create",
                    "--name",
                    &name,
                    "--index",
                    index,
                    "--yes",
                ],
                &Value::Null,
            )?;
            ensure!(
                code == 0
                    && rows.len() == 1
                    && rows[0]["status"] == "catalog_change"
                    && rows[0]["steps"][1]["status"] == "catalog_applied",
                "fixture set creation failed at {n}"
            );
        }
        let (code, url, err) = admin_url(&service.control);
        ensure!(code == 0 && err.is_empty(), "fixture Admin URL: {err}");
        let mut catalog = Catalog {
            service: &service,
            port: bookmark_port(&url),
            bearer: admin_bearer(&service)?,
            editor: Editor::open(&service.control, service.fixture_discovery())?,
        };
        service.settle_reviewed_index(
            source.path(),
            data.path(),
            std::time::Instant::now() + Duration::from_secs(120),
        )?;
        let revision = catalog
            .revision()?
            .as_u64()
            .context("catalog revision before movement")?;
        journey::run(
            &catalog,
            &service,
            Path::new(&cli),
            journey::View::Exports(revision),
        )?;
        catalog.source_changes(&service, extra.path())?;
        let moved = catalog
            .revision()?
            .as_u64()
            .context("catalog revision after movement")?;
        ensure!(
            moved > revision,
            "fixture source movement left catalog revision unchanged"
        );
        journey::run(
            &catalog,
            &service,
            Path::new(&cli),
            journey::View::Exports(moved),
        )
    })();
    service.shutdown_reviewed()?;
    result
}

#[cfg(test)]
mod receipt_tests {
    use crate::common::catalog_receipts::{Review, poll};
    use serde_json::Value;
    use serde_json::json;

    #[tokio::test(start_paused = true)]
    async fn native_catalog_recovery_checks_the_caller_key_and_digest() -> anyhow::Result<()> {
        use crate::common::registry::settle;
        use airk_core::{
            catalog_management::{
                CatalogOperation, CatalogReceipt, CatalogRequest, catalog_operation_id,
            },
            identity::{Incarnation, Sha256Digest},
            index_catalog::{CatalogRevision, QueryProjectId},
            service::{ControlMethod, ControlResponse, RequestKey},
        };
        use std::{future::ready, time::Duration};

        let caller = Incarnation::from_bytes([1; 16]);
        let key = RequestKey {
            namespace: Incarnation::from_bytes([2; 16]),
            epoch: 1,
            nonce: Incarnation::from_bytes([3; 16]),
        };
        let request = CatalogRequest {
            caller,
            key: key.clone(),
            expected_catalog_revision: CatalogRevision::INITIAL,
            operation: CatalogOperation::RenameProject {
                id: QueryProjectId::from_identity(Incarnation::from_bytes([4; 16])),
                expected_definition_revision: CatalogRevision::INITIAL,
                name: "Fixture".into(),
            },
        };
        let digest = request.identity()?;
        let method = ControlMethod::CatalogApply {
            request,
            preview_digest: Sha256Digest::from_bytes([5; 32]),
        };
        let receipt = CatalogReceipt {
            schema: 1,
            operation_id: catalog_operation_id(caller, &key)?,
            caller,
            key: key.clone(),
            request_digest: digest,
            catalog_revision: CatalogRevision::INITIAL.next()?,
            authority_fence_required: false,
        };
        let crossed_caller = Incarnation::from_bytes([6; 16]);
        let crossed_key = RequestKey {
            nonce: crossed_caller,
            ..key.clone()
        };
        let crossed_digest = Sha256Digest::from_bytes([7; 32]);
        for (incoming_caller, incoming_key, incoming_digest, expected_calls) in [
            (caller, key.clone(), digest, 2),
            (crossed_caller, key.clone(), digest, 1),
            (caller, crossed_key, digest, 1),
            (caller, key.clone(), crossed_digest, 1),
        ] {
            let mut calls = 0;
            let settled = settle(
                method.clone(),
                tokio::time::Instant::now() + Duration::from_secs(1),
                |sent| {
                    calls += 1;
                    if calls == 1 {
                        assert!(matches!(sent, ControlMethod::CatalogApply { .. }));
                        ready(Ok(ControlResponse::CatalogOutcomeUnknown {
                            code: "catalog_apply_outcome_unknown".into(),
                            caller: incoming_caller,
                            key: incoming_key.clone(),
                            request_digest: incoming_digest,
                            observation: None,
                        }))
                    } else {
                        assert!(matches!(sent, ControlMethod::CatalogReceipt { caller: c, key: k } if c == caller && k == key));
                        ready(Ok(ControlResponse::CatalogReceipt {
                            receipt: Some(receipt.clone()),
                            fence: None,
                        }))
                    }
                },
            ).await;
            assert_eq!(calls, expected_calls);
            if expected_calls == 2 {
                assert!(
                    matches!(settled?, ControlResponse::CatalogApplied { receipt: saved, .. } if saved == receipt)
                );
            } else {
                let Err(error) = settled else {
                    anyhow::bail!("settled an unknown reply belonging to another request");
                };
                let error = format!("{error:#}");
                assert!(
                    error.contains("crossed unknown fixture catalog outcome"),
                    "{error}"
                );
            }
        }
        Ok(())
    }

    #[test]
    fn projected_catalog_receipt_settles_only_its_original_review() -> anyhow::Result<()> {
        let preview = json!({"request_digest":"reviewed-digest","next_revision":2,"authority_fence_required":true});
        let request = json!({"expected_catalog_revision":1,"operation":{"operation":"begin_index_source_change"}});
        let preview_digest = json!("reviewed-preview");
        let review = Review::catalog(&preview, &request, &preview_digest);
        let unknown = json!({"ok":false,"error":{"code":"catalog_apply_outcome_unknown",
            "native":{"status":"catalog_outcome_unknown","code":"catalog_apply_outcome_unknown",
                "request_digest":"reviewed-digest"}}});
        let metadata = json!({"operation_id":"our-operation","authority_fence_required":true,
            "catalog_revision":2,"request_digest":"reviewed-digest"});
        let applied = json!({"ok":true,"result":{"status":"catalog_receipt","receipt":metadata,
            "fence":{"state":"applied","value":{"metadata":metadata,"request":request,"preview_digest":preview_digest}}}});
        let pending = json!({"ok":true,"result":{"status":"catalog_receipt","receipt":null,
            "fence":{"state":"pending","value":{"request":request,"preview_digest":preview_digest}}}});
        let absent =
            json!({"ok":true,"result":{"status":"catalog_receipt","receipt":null,"fence":null}});
        let unprepared = json!({"ok":true,"result":{"status":"catalog_receipt_unprepared",
            "request":request,"request_digest":"reviewed-digest","catalog_clock":{"revision":1}}});
        let failed =
            json!({"ok":false,"error":{"code":"registry_busy","message":"transient read failure"}});
        let check = |replies: Vec<Value>| {
            poll(
                review,
                &unknown,
                replies
                    .into_iter()
                    .map(|v| Ok((if v["ok"] == true { 200 } else { 503 }, v))),
            )
        };
        assert_eq!(check(vec![applied.clone()])?, Some(applied.clone()));
        assert_eq!(
            check(vec![pending.clone(), failed.clone(), applied.clone()])?,
            Some(applied.clone())
        );
        assert_eq!(check(vec![unprepared.clone()])?, None);

        let mut crossed = applied.clone();
        crossed["result"]["receipt"]["request_digest"] = json!("another-request");
        let error = check(vec![crossed]).unwrap_err().to_string();
        assert!(error.contains("crossed") && error.contains("another-request"));

        let mut crossed = unknown.clone();
        crossed["error"]["native"]["request_digest"] = json!("another-request");
        assert!(
            review
                .recover(&crossed)
                .unwrap_err()
                .to_string()
                .contains("another-request")
        );

        let error = check(vec![pending, absent.clone(), failed.clone()])
            .unwrap_err()
            .to_string();
        assert!(error.contains(&unknown.to_string()) && error.contains(&failed.to_string()));
        assert!(
            check(vec![absent]).is_err(),
            "bare absence proved no effects"
        );
        let error = poll(review, &unknown, [Err(anyhow::anyhow!("transport closed"))])
            .unwrap_err()
            .to_string();
        assert!(error.contains(&unknown.to_string()) && error.contains("transport closed"));
        Ok(())
    }
}
