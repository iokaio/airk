// SPDX-License-Identifier: Apache-2.0
//! Management parity on an owner-private Windows installation fixture.
#![cfg(all(windows, debug_assertions, feature = "test-i4-fixture"))]

mod common;

use airk_core::{
    identity::{Incarnation, Sha256Digest},
    native_admin::{NativeAdminAssembly, NativeAdminChunk},
    service::{ControlMethod as Method, ControlResponse as Response, ProjectBinding},
    storage_admin::StoragePurgePlan,
};
use airk_store::service::{
    ServiceLease,
    registry::{
        ServiceRegistry,
        catalog::genesis::{
            CatalogGenesis,
            activation::{
                AuthorityV1CandidateObservation, AuthorityV1NativeQualification,
                AuthorityV1ReadinessProducer,
            },
        },
    },
};
use airkctl::contract::{I2_CONTRACT, MAX_RESPONSE_FRAME_BYTES, SESSION_PROTOCOL};
use anyhow::{Context, Result, ensure};
use bytes::Bytes;
use common::i4_fixture::{I4Fixture, I4Service};
use http_body_util::{BodyExt, Full, Limited};
use hyper_util::rt::TokioIo;
use serde_json::{Value, json};
use std::{
    fs::{self, OpenOptions},
    io::{Cursor, Write},
    net::{Ipv4Addr, Shutdown, TcpListener, TcpStream},
    path::Path,
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};

const DEADLINE: Duration = Duration::from_secs(20);

struct Browser {
    port: u16,
    bearer: String,
}

impl Browser {
    fn open(service: &I4Service) -> Result<Self> {
        let Response::HttpEndpoint {
            endpoint: Some(endpoint),
        } = service.request(Method::HttpEndpoint)?
        else {
            anyhow::bail!("disposable Admin endpoint unavailable");
        };
        Ok(Self {
            port: endpoint.url.port(),
            bearer: format!(
                "Bearer {}",
                airk_ipc::http_access::load(&service.installation().control, &endpoint)?
            ),
        })
    }

    fn call(
        &self,
        operation: &str,
        value: &Value,
        retain_reply: bool,
    ) -> Result<(u16, Option<Value>)> {
        self.call_with_bearer(operation, value, retain_reply, &self.bearer)
    }

    fn call_with_bearer(
        &self,
        operation: &str,
        value: &Value,
        retain_reply: bool,
        bearer: &str,
    ) -> Result<(u16, Option<Value>)> {
        self.call_at(
            &format!("/admin/api/v1/call/{operation}"),
            value,
            retain_reply,
            bearer,
        )
    }

    fn call_at(
        &self,
        path: &str,
        value: &Value,
        retain_reply: bool,
        bearer: &str,
    ) -> Result<(u16, Option<Value>)> {
        common::block_on(async {
            tokio::time::timeout(DEADLINE, async {
                let host = format!("127.0.0.1:{}", self.port);
                let stream =
                    tokio::net::TcpStream::connect((Ipv4Addr::LOCALHOST, self.port)).await?;
                let (mut sender, connection) =
                    hyper::client::conn::http1::handshake(TokioIo::new(stream)).await?;
                // The local runtime also owns the connection task when the consumer discards a body.
                tokio::spawn(connection);
                let request = http::Request::post(path)
                    .header("host", &host)
                    .header("origin", format!("http://{host}"))
                    .header("authorization", bearer)
                    .header("x-airk-request", "1")
                    .header("content-type", "application/json")
                    .header("connection", "close")
                    .body(Full::new(Bytes::from(serde_json::to_vec(value)?)))?;
                let reply = sender.send_request(request).await?;
                let status = reply.status().as_u16();
                if !retain_reply {
                    // The headers establish dispatch reached the response boundary. The client drops
                    // the response body without decoding or retaining the mutation's job receipt.
                    return Ok((status, None));
                }
                let bytes = Limited::new(reply.into_body(), 2 * 1024 * 1024)
                    .collect()
                    .await
                    .map_err(|error| anyhow::anyhow!("{error}"))?
                    .to_bytes();
                Ok((status, Some(serde_json::from_slice(&bytes)?)))
            })
            .await
            .context("Admin HTTP deadline")?
        })
    }
}

struct Editor {
    stream: TcpStream,
    worker: Option<JoinHandle<()>>,
    serial: u8,
}

impl Editor {
    fn open(control: &Path) -> Result<Self> {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))?;
        let stream = TcpStream::connect(listener.local_addr()?)?;
        stream.set_read_timeout(Some(DEADLINE))?;
        stream.set_write_timeout(Some(DEADLINE))?;
        let (writer, _) = listener.accept()?;
        let reader = writer.try_clone()?;
        let mut options =
            airkctl::cli::session::Options::new(env!("CARGO_PKG_VERSION"), "0".repeat(64));
        options.control_root = Some(control.to_path_buf());
        options.capabilities = vec!["admin-management/1".into()];
        let worker = thread::spawn(move || {
            airkctl::cli::session::serve_streams(reader, writer, options);
        });
        let mut editor = Self {
            stream,
            worker: Some(worker),
            serial: 0,
        };
        let (_, reply) = editor.request(json!({"hello":{"protocol":SESSION_PROTOCOL,
            "client":{"name":"management-service","version":"1"},"i2_contracts":[I2_CONTRACT]}}))?;
        ensure!(reply["status"] == "hello", "I2 hello refused: {reply}");
        Ok(editor)
    }

    fn request(&mut self, request: Value) -> Result<(Incarnation, Value)> {
        self.serial = self
            .serial
            .checked_add(1)
            .context("fixture exhausted I2 identities")?;
        let id = Incarnation::from_bytes([self.serial; 16]);
        airk_ipc::frame::write_frame(&mut self.stream, &json!({"id":id,"request":request}))?;
        let reply: Value =
            airk_ipc::frame::read_frame_limited(&mut self.stream, MAX_RESPONSE_FRAME_BYTES)?
                .context("framed editor stream closed")?;
        ensure!(reply["id"] == json!(id), "I2 reply identity changed");
        Ok((id, reply["outcome"].clone()))
    }

    fn call(&mut self, operation: &str, body: &Value) -> Result<(u16, Value)> {
        let (target, mut outcome) = self.request(json!({"admin_call":{
            "operation":operation,"body":body,"deadline_ms":15000
        }}))?;
        let mut assembly = NativeAdminAssembly::default();
        loop {
            ensure!(
                outcome["status"] == "admin_chunk",
                "I2 {operation}: {outcome}"
            );
            let chunk: NativeAdminChunk = serde_json::from_value(outcome["chunk"].clone())?;
            if let Some(result) = assembly.push(&chunk)? {
                return Ok((chunk.http_status, result));
            }
            (_, outcome) = self.request(json!({"admin_read":{
                "target":target,"offset":chunk.validate()?
            }}))?;
        }
    }
}

impl Drop for Editor {
    fn drop(&mut self) {
        let _ = self.stream.shutdown(Shutdown::Both);
        if let Some(worker) = self.worker.take() {
            worker.join().expect("editor session panicked");
        }
    }
}

fn cli(control: &Path, args: &[&str], input: &Value) -> Result<(u8, Value, Option<Value>)> {
    let (mut stdout, mut stderr) = (Vec::new(), Vec::new());
    let mut input = Cursor::new(serde_json::to_vec(input)?);
    let mut io = airkctl::cli::Io {
        read_attempt: None,
        stdin: &mut input,
        stdout: &mut stdout,
        stderr: &mut stderr,
        full_responses: false,
        window_scope: false,
    };
    let args: Vec<_> = [
        "airk",
        "--output",
        "json",
        "--service-runtime-dir",
        control.to_str().context("fixture path")?,
    ]
    .into_iter()
    .chain(args.iter().copied())
    .map(std::ffi::OsString::from)
    .collect();
    let code = common::ctl::dispatch(args, &mut io, None);
    let stdout = if stdout.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&stdout)?
    };
    let stderr = if stderr.is_empty() {
        None
    } else {
        Some(serde_json::from_slice(&stderr)?)
    };
    Ok((code, stdout, stderr))
}

/// The `data` of one public command that must succeed.
fn public(control: &Path, args: &[&str]) -> Result<Value> {
    let output = common::ctl::Ctl::new()
        .arg("--service-runtime-dir")
        .arg(control)
        .args(args)
        .arg("--json")
        .output()?;
    common::ctl::data(&output).with_context(|| format!("airk {}", args.join(" ")))
}

fn rpc(control: &Path, method: &Value) -> Result<Value> {
    let (code, result, stderr) = cli(control, &["service", "rpc", "--stdin"], method)?;
    ensure!(
        code == 0 && stderr.is_none(),
        "metadata CLI failed: {result}, {stderr:?}"
    );
    Ok(result)
}

fn command_result(control: &Path, args: &[&str]) -> Result<Value> {
    let (code, result, error) = cli(control, args, &Value::Null)?;
    ensure!(
        code == 0 && error.is_none(),
        "{args:?} failed: {result}, {error:?}"
    );
    Ok(result)
}

fn observe(
    service: &I4Service,
    browser: &Browser,
    editor: &mut Editor,
    operation: &str,
    method: &Value,
) -> Result<Value> {
    let (status, envelope) = browser.call(operation, method, true)?;
    let envelope = envelope.context("missing HTTP result")?;
    let (editor_status, editor_envelope) = editor.call(operation, method)?;
    assert_eq!(
        (status, &envelope),
        (editor_status, &editor_envelope),
        "{operation} {method}"
    );
    assert_eq!(status, 200, "{operation} {method}: {envelope}");
    assert_eq!(envelope["operation"], operation);
    let result = envelope["result"].clone();
    let native = serde_json::to_value(service.request(serde_json::from_value(method.clone())?)?)?;
    let cli = match operation {
        "storage.inventory" => Some(json!({
            "status": "storage_inventory",
            "inventory": public(&service.installation().control, &["doctor"])?["storage"]["inventory"],
        })),
        // The reviewed purge has no command; Admin and the editor keep it.
        "storage.purge_plan" => None,
        _ => Some(rpc(&service.installation().control, method)?),
    };
    assert_eq!(result, native, "I3/I2 vs I1 {operation} {method}");
    if let Some(cli) = cli {
        assert_eq!(result, cli, "I3/I2 vs CLI {operation} {method}");
    }
    Ok(result)
}

fn health(mut value: Value) -> Result<Value> {
    let map = value["observation"]
        .as_object_mut()
        .context("health observation missing")?;
    ensure!(
        map.remove("uptime_ms").is_some_and(|value| value.is_u64()),
        "uptime missing"
    );
    Ok(value)
}

fn ready_health(service: &I4Service, browser: &Browser, editor: &mut Editor) -> Result<()> {
    let (status, envelope) = browser.call("service.health", &json!("health"), true)?;
    let envelope = envelope.context("HTTP service health")?;
    let (editor_status, mut editor_envelope) = editor.call("service.health", &json!("health"))?;
    assert_eq!(status, 200);
    assert_eq!(editor_status, status);
    let result = health(envelope["result"].clone())?;
    editor_envelope["result"] = health(editor_envelope["result"].clone())?;
    let mut normalized = envelope;
    normalized["result"] = result.clone();
    assert_eq!(normalized, editor_envelope);
    assert_eq!(
        result,
        health(rpc(&service.installation().control, &json!("health"))?)?
    );
    assert_eq!(
        result,
        health(serde_json::to_value(service.request(Method::Health)?)?)?
    );
    let status = public(&service.installation().control, &["service", "status"])?;
    assert_eq!(status["service"]["state"], "running");
    assert_eq!(
        result,
        health(json!({"status":"health","observation":status["service"]["health"]}))?
    );
    Ok(())
}

fn job_parity(
    service: &I4Service,
    browser: &Browser,
    editor: &mut Editor,
    binding: ProjectBinding,
) -> Result<()> {
    assert!(matches!(
        service.request(Method::Pause {
            project: binding,
            paused: true
        })?,
        Response::Registered { .. }
    ));
    let (code, prepared, error) = cli(
        &service.installation().control,
        &[
            "service",
            "requests",
            "prepare",
            "--service-project",
            &binding.to_string(),
            "--kind",
            "index",
        ],
        &Value::Null,
    )?;
    assert_eq!((code, error), (0, None));
    let nonce = prepared["prepared"]
        .as_str()
        .context("journal prepare nonce")?;
    // This index remains paused so the original receipt is stable across the four reads.
    let (code, accepted, error) = cli(
        &service.installation().control,
        &["service", "requests", "retry", nonce],
        &Value::Null,
    )?;
    assert_eq!((code, error), (0, None));
    assert_eq!(accepted["job"]["state"], "pending");
    let accepted_id = accepted["job"]["id"]
        .as_str()
        .context("accepted job identity")?;
    let got = observe(
        service,
        browser,
        editor,
        "jobs.get",
        &json!({"job":{"id":accepted_id}}),
    )?;
    assert_eq!(got, accepted);
    assert_eq!(
        public(
            &service.installation().control,
            &["job", "show", accepted_id]
        )?["job"],
        got["job"]
    );

    let (status, result) = editor.call("jobs.cancel", &json!({"cancel":{"id":accepted_id}}))?;
    assert_eq!(status, 200, "{result}");
    assert_eq!(result["result"]["job"]["state"], "canceled");
    assert_eq!(result["result"]["job"]["id"], accepted_id);

    let canceled = observe(
        service,
        browser,
        editor,
        "jobs.get",
        &json!({"job":{"id":accepted_id}}),
    )?;
    assert_eq!(canceled["job"]["state"], "canceled");
    assert_eq!(canceled["job"]["project"], json!(binding));

    let mut cursor = Value::Null;
    let mut pages = 0;
    let mut cancellations = Vec::new();
    loop {
        let response = rpc(
            &service.installation().control,
            &json!({"events":{"project":binding,"cursor":cursor,"limit":1}}),
        )?;
        let events = response["page"]["events"]
            .as_array()
            .context("events list")?;
        assert!(events.len() <= 1);
        for event in events {
            assert_eq!(event["project"], json!(binding));
            if event["kind"] == "job_canceled" {
                cancellations.push(event["job"].clone());
            }
        }
        cursor = response["page"]["next"].clone();
        pages += 1;
        if cursor.is_null() {
            break;
        }
        ensure!(pages < 32, "fixture event cursor did not settle");
    }
    assert!(pages > 1);
    assert_eq!(
        cancellations,
        [json!(accepted_id)],
        "cancellation has one durable event"
    );
    let invalid = json!({"events":{"project":binding,"cursor":null,"limit":0}});
    let refusal = rpc(&service.installation().control, &invalid)?;
    assert_eq!(refusal["status"], "failure", "{refusal}");

    for _ in 0..17 {
        let (code, _, error) = cli(
            &service.installation().control,
            &[
                "service",
                "requests",
                "prepare",
                "--service-project",
                &binding.to_string(),
                "--kind",
                "reconcile",
            ],
            &Value::Null,
        )?;
        assert_eq!((code, error), (0, None));
    }
    let requests = command_result(
        &service.installation().control,
        &["service", "requests", "list", "--full"],
    )?;
    assert!(
        requests["pending"]
            .as_array()
            .is_some_and(|entries| entries.len() >= 17)
    );
    assert_eq!(
        cli(
            &service.installation().control,
            &["service", "requests", "list"],
            &Value::Null
        )?,
        (0, requests["pending"].clone(), None),
    );
    let logs = observe(
        service,
        browser,
        editor,
        "logs.recent",
        &json!({"logs":{"limit":32}}),
    )?;
    assert!(logs["page"]["records"].is_array());
    // The service tail is an owner-authorized operation. A project binding is
    // refused as an unknown input and cannot grant or imply native log scope.
    let attempted_scope = json!({"logs":{"limit":32,"project":binding}});
    let (status, refusal) = editor.call("logs.recent", &attempted_scope)?;
    assert_eq!(
        browser.call("logs.recent", &attempted_scope, true)?,
        (status, Some(refusal.clone()))
    );
    assert_eq!(status, 400);
    assert_eq!(refusal["error"]["code"], "admin_malformed_request");
    assert!(refusal.get("result").is_none());
    let (status, refusal) = browser.call_with_bearer(
        "logs.recent",
        &json!({"logs":{"limit":32}}),
        true,
        "Bearer unauthorized-fixture-client",
    )?;
    assert_eq!(status, 401);
    let refusal = refusal.context("invalid credential returned no refusal")?;
    assert_eq!(refusal["error"]["code"], "admin_bearer_refused");
    assert!(refusal.get("result").is_none());
    assert_eq!(
        public(
            &service.installation().control,
            &["service", "logs", "--limit", "32"]
        )?,
        logs["page"]
    );
    Ok(())
}

fn project_log_parity(
    service: &I4Service,
    project: ProjectBinding,
    other: ProjectBinding,
    scope: common::ReviewedScope,
) -> Result<()> {
    let control = &service.installation().control;
    let listing: Method = serde_json::from_value(json!({"catalog_page":{"request":{
        "kind":"indexes","index_id":null,"project_id":null,"after":null,
        "expected_catalog_revision":null,"limit":32,"max_bytes":49152
    }}}))?;
    let Response::CatalogPage { page, .. } = service.request(listing)? else {
        anyhow::bail!("fixture index listing unavailable");
    };
    let index = page
        .items
        .iter()
        .find_map(|item| match item {
            airk_core::catalog_management::CatalogItem::Index(index)
                if index.backing.binding == project =>
            {
                Some(index.id)
            }
            _ => None,
        })
        .context("selected log index missing")?;
    assert_eq!(index, scope.index_id);
    let read = |project| json!({"scoped_logs":{"request":{"project":project,"limit":2}}});

    let ring = service
        .installation()
        .root
        .join("logs")
        .join(airk_core::service_logs::LOG_DIRECTORY)
        .join("current.jsonl");
    let mut file = OpenOptions::new()
        .append(true)
        .open(&ring)
        .with_context(|| format!("opening the private I4 log ring at {}", ring.display()))?;
    let instance = Incarnation::from_bytes([0x3e; 16]);
    let mut expected_records = Vec::new();
    for (sequence, project_of_record) in
        [Some(project), Some(other), None, Some(project), Some(other)]
            .into_iter()
            .enumerate()
    {
        let record = json!({
            "schema":1,"instance":instance,"observed_unix_ms":sequence+1,"kind":"worker_failed",
            "project":project_of_record,"job":null,"count":1,"code":"fixture_scoped_log"
        });
        writeln!(file, "{record}")?;
        if project_of_record == Some(project) {
            expected_records.push(record);
        }
    }
    file.sync_all()?;
    drop(file);

    let expected_page =
        json!({"schema":1,"project":project,"records":expected_records,"tail_truncated":true});
    let expected_result = json!({"status":"scoped_logs","page":expected_page});
    let method = || serde_json::from_value::<Method>(read(project));
    assert_eq!(
        serde_json::to_value(service.request(method()?)?)?,
        expected_result
    );
    let folder = index.to_string();
    let command = ["service", "logs", "--limit", "2", "--in", folder.as_str()];
    assert_eq!(public(control, &command)?, expected_page);
    // A real registry writer owns the WAL write lock throughout these calls.
    // The pipe and CLI both deliver the previously committed log page.
    let writer = rusqlite::Connection::open(control.join("service-1.4.sqlite3"))?;
    let mode: String = writer.pragma_query_value(None, "journal_mode", |row| row.get(0))?;
    assert_eq!(mode, "wal");
    writer
        .execute_batch("BEGIN IMMEDIATE; UPDATE service_meta SET revision=revision+1 WHERE id=1")?;
    assert_eq!(
        serde_json::to_value(service.request(method()?)?)?,
        expected_result
    );
    assert_eq!(public(control, &command)?, expected_page);

    writer.execute_batch("ROLLBACK")?;
    Ok(())
}

fn write_new(path: &Path, contents: &[u8]) -> Result<()> {
    OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path)?
        .write_all(contents)?;
    Ok(())
}

fn seed_catalog(fixture: &I4Fixture) -> Result<()> {
    struct FreshInstallation;
    impl AuthorityV1ReadinessProducer for FreshInstallation {
        fn required_predecessor_identities(&self) -> Result<Vec<Sha256Digest>> {
            Ok(Vec::new())
        }

        fn qualify(
            &self,
            expected: &AuthorityV1CandidateObservation,
        ) -> Result<AuthorityV1NativeQualification> {
            Ok(AuthorityV1NativeQualification {
                candidate: expected.clone(),
                predecessor_refusals: Vec::new(),
            })
        }
    }

    let control = &fixture.control;
    drop(ServiceRegistry::open(
        control,
        Incarnation::from_bytes([110; 16]),
    )?);
    let mut genesis = CatalogGenesis::begin(
        ServiceLease::acquire(control)?,
        airk_cli::runtime_pair::engine_identity_at(&fixture.airk)?,
        Incarnation::from_bytes([111; 16]),
    )?;
    genesis.initialize()?;
    genesis
        .record_authority_v1_readiness(Incarnation::from_bytes([112; 16]), &FreshInstallation)?;
    genesis.settle_authority_v1()?;
    Ok(())
}

fn purge_parity(service: &I4Service, browser: &Browser, editor: &mut Editor) -> Result<()> {
    let fixture = service.installation();
    let cache = fixture.root.join("cache");
    let path = cache.to_str().context("I4 cache location")?;
    let inventory = observe(
        service,
        browser,
        editor,
        "storage.inventory",
        &json!({"storage_inventory":{}}),
    )?;
    for location in inventory["inventory"]["locations"]
        .as_array()
        .context("I4 inventory locations")?
    {
        let observed = Path::new(location["path"].as_str().context("I4 inventory path")?);
        assert!(observed.starts_with(&fixture.root));
        if location["kind"] == "cache" {
            assert_eq!(observed, cache);
        }
    }
    let plan_input = json!({"storage_purge_plan":{"kind":"cache"}});
    let contents = b"disposable reviewed cache";
    let mut last_admin_nonce = None;
    for surface in ["pipe", "browser", "editor"] {
        let name = format!("parity-{surface}.bin");
        let file = cache.join(&name);
        write_new(&file, contents)?;
        let plan = observe(service, browser, editor, "storage.purge_plan", &plan_input)?;
        let expected_plan = json!({
            "schema":1,"kind":"cache","path":path,
            "files":[{"relative":name,"bytes":contents.len()}],"truncated":false
        });
        let digest = serde_json::from_value::<StoragePurgePlan>(expected_plan.clone())?
            .digest()?
            .to_string();
        assert_eq!(
            plan,
            json!({"status":"storage_purge_plan","plan":expected_plan,"plan_digest":digest})
        );
        let method = json!({"storage_purge":{"kind":"cache","plan_digest":digest}});
        let confirmed = json!({"method":method,"confirm_text":path});
        let native_method: Method = serde_json::from_value(method.clone())?;
        if surface == "pipe" {
            let wrong_path = format!("{path}-wrong");
            let wrong = json!({"method":method,"confirm_text":wrong_path});
            let (status, refusal) = editor.call("storage.purge", &wrong)?;
            assert_eq!(
                browser.call("storage.purge", &wrong, true)?,
                (status, Some(refusal.clone()))
            );
            assert_eq!(status, 400);
            assert_eq!(refusal["error"]["code"], "admin_confirmation_mismatch");
            assert!(refusal.get("result").is_none());
            assert_eq!(fs::read(&file)?, contents);

            // Changing the reviewed file set invalidates the original digest on every transport.
            let extra = cache.join("added-after-review.bin");
            write_new(&extra, b"added after review")?;
            let native = json!({"status":"failure","code":"storage_purge_plan_changed"});
            assert_eq!(
                serde_json::to_value(service.request(native_method.clone())?)?,
                native
            );
            let (status, refusal) = editor.call("storage.purge", &confirmed)?;
            assert_eq!(
                browser.call("storage.purge", &confirmed, true)?,
                (status, Some(refusal.clone()))
            );
            assert_eq!(status, 409);
            assert_eq!(refusal["error"]["native"], native);
            assert_eq!(refusal["error"]["code"], "storage_purge_plan_changed");
            assert_eq!(refusal["error"]["retryable"], false);
            assert!(refusal["error"]["retry_after_ms"].is_null());
            assert_eq!(fs::read(&file)?, contents);
            assert_eq!(fs::read(&extra)?, b"added after review");
            fs::remove_file(extra)?;
        }
        let expected = json!({
            "status":"storage_purged",
            "receipt":{
                "schema":1,"kind":"cache","path":path,"plan_digest":digest,
                "files":[{"relative":name,"deleted":true}],"complete":true
            }
        });
        match surface {
            "pipe" => assert_eq!(
                serde_json::to_value(service.request(native_method)?)?,
                expected
            ),
            "browser" | "editor" => {
                let (status, response) = if surface == "browser" {
                    let (status, response) = browser.call("storage.purge", &confirmed, true)?;
                    (status, response.context("browser purge receipt")?)
                } else {
                    editor.call("storage.purge", &confirmed)?
                };
                assert_eq!(status, 200);
                let nonce: Incarnation =
                    serde_json::from_value(response["request"]["nonce"].clone())?;
                assert_ne!(last_admin_nonce.replace(nonce), Some(nonce));
                assert_eq!(
                    response,
                    json!({
                        "schema":"airk-admin/1","ok":true,"operation":"storage.purge",
                        "request":{"nonce":nonce,"state":"completed"},"result":expected
                    })
                );
            }
            _ => unreachable!(),
        }
        assert!(!file.try_exists()?);
    }
    Ok(())
}

fn recovery_parity(
    service: &I4Service,
    browser: &Browser,
    editor: &mut Editor,
    binding: ProjectBinding,
) -> Result<()> {
    let body = json!({"plan_create":{"request":{"selection":{"selected":[binding]},"operation":"verify"}}});
    let (status, preparation) = editor.call("recovery.plan_create", &body)?;
    assert_eq!(status, 200, "{preparation}");
    let handle = preparation["result"]["preparation"]
        .as_str()
        .context("plan preparation")?;
    let (status, created) = editor.call("recovery.plan_create", &json!({"prepared":handle}))?;
    assert_eq!(status, 200, "{created}");
    let id = created["result"]["plan"]["id"]
        .as_str()
        .context("original plan id")?;
    let request = json!({"plan":{"id":id}});
    let until = Instant::now() + DEADLINE;
    loop {
        let Response::Plan { plan } = service.request(serde_json::from_value(request.clone())?)?
        else {
            anyhow::bail!("original plan disappeared");
        };
        if plan.phase == airk_core::service_maintenance::PlanPhase::Ready {
            break;
        }
        ensure!(
            Instant::now() < until,
            "verification plan stayed in {:?}",
            plan.phase
        );
        thread::yield_now();
    }
    let plan = observe(service, browser, editor, "recovery.plan", &request)?;
    assert_eq!(plan["plan"]["id"], id);
    assert_eq!(plan["plan"]["operation"], "verify");
    // The worker reports its last progress after the plan is ready. The item is
    // compared once that report is in it, because each read shows what is stored.
    let request = json!({"plan_items":{"id":id,"after":null,"limit":1}});
    loop {
        let page =
            serde_json::to_value(service.request(serde_json::from_value(request.clone())?)?)?;
        let progress = &page["page"]["items"][0]["progress"]["progress"];
        if progress["phase"] == "finished" {
            break;
        }
        ensure!(
            Instant::now() < until,
            "the verification never reported its end: {progress}"
        );
        thread::yield_now();
    }
    let items = rpc(&service.installation().control, &request)?;
    assert_eq!(items["page"]["items"][0]["project"], json!(binding));
    Ok(())
}

#[test]
fn isolated_resident_records_control_bind_and_http_start_failures_before_exit() -> Result<()> {
    for (reserve_control, expected) in [
        (true, "service_control_bind"),
        (false, "service_http_start"),
    ] {
        let parent = tempfile::tempdir()?;
        let fixture = I4Fixture::prepare(parent.path(), &std::env::current_exe()?)?;
        seed_catalog(&fixture)?;
        common::block_on(async {
            let _control = if reserve_control {
                let address = airk_ipc::endpoint::endpoint(&fixture.control, "control")?;
                Some(airk_ipc::endpoint::Listener::bind(&address)?)
            } else {
                write_new(
                    &fixture.control.join("http-1"),
                    b"test refuses HTTP directory",
                )?;
                None
            };
            let (job, child) = fixture.spawn()?;
            let status = child.wait_until(Instant::now() + DEADLINE)?;
            job.terminate_and_wait(Duration::from_secs(10))?;
            ensure!(
                job.member_pids()?.is_empty(),
                "fatal fixture retained descendants"
            );
            assert!(!status.success());
            let page = airkctl::logs::recent(&fixture.control, &fixture.root.join("logs"), 32)?;
            let started = page.records.first().context("startup marker absent")?;
            let terminal = page.records.last().context("terminal marker absent")?;
            assert_eq!(
                started.kind,
                airk_core::service_logs::LogKind::ServiceStarted
            );
            assert_eq!(
                terminal.kind,
                airk_core::service_logs::LogKind::ServiceFailed
            );
            assert_eq!(terminal.code.as_deref(), Some(expected));
            assert_eq!(terminal.instance, started.instance);
            assert_eq!(
                terminal.process.context("terminal PID missing")?.process_id,
                child.id()
            );
            Ok(())
        })?;
    }
    Ok(())
}

#[test]
fn forced_resident_exit_is_reported_by_cli_i3_and_admin_and_stop_records_a_clean_exit() -> Result<()>
{
    let parent = tempfile::tempdir()?;
    let fixture = I4Fixture::prepare(parent.path(), &std::env::current_exe()?)?;
    seed_catalog(&fixture)?;
    let mut service = fixture.start()?;
    let control = service.installation().control.clone();
    let Response::Health { observation: prior } = service.request(Method::Health)? else {
        anyhow::bail!("initial health missing");
    };
    assert_eq!(prior.previous_exit, None);
    let exit_code = service.force_exit_and_restart()?;
    assert_ne!(exit_code, 0);
    let browser = Browser::open(&service)?;
    let mut editor = Editor::open(&control)?;
    ready_health(&service, &browser, &mut editor)?;
    let status = public(&control, &["service", "status"])?;
    let page = observe(
        &service,
        &browser,
        &mut editor,
        "logs.recent",
        &json!({"logs":{"limit":32}}),
    )?;
    let records = page["page"]["records"]
        .as_array()
        .context("live log records absent")?;
    let diagnostic = records
        .iter()
        .find(|row| row["kind"] == "previous_instance_ended_without_record")
        .context("forced exit missing from Jobs and logs")?;
    let last = records
        .iter()
        .rev()
        .find(|row| row["instance"] == json!(prior.instance))
        .context("last retained log of previous instance absent")?;
    let expected = json!({
        "instance": prior.instance,
        "process_id": prior.process_id,
        "last_log_unix_ms": last["observed_unix_ms"],
        "exit_status": exit_code,
    });
    assert_eq!(diagnostic["previous_exit"], expected);
    assert_eq!(status["service"]["health"]["previous_exit"], expected);

    let current = status["service"]["health"]["instance"].clone();
    let stopped = public(&control, &["service", "stop"])?;
    assert_eq!(stopped["record"]["request"]["action"], "stop");
    service.wait_for_clean_exit()?;
    let records =
        airkctl::logs::recent(&control, &service.installation().root.join("logs"), 32)?.records;
    let last = records.last().context("clean terminal record missing")?;
    assert_eq!(last.kind, airk_core::service_logs::LogKind::ServiceStopped);
    assert_eq!(json!(last.instance), current);
    assert_eq!(
        last.process.context("clean record PID missing")?.process_id,
        service.process_id()
    );
    service.shutdown()
}

#[test]
fn management_service_keeps_native_reads_and_original_retry_receipt() -> Result<()> {
    let parent = tempfile::tempdir()?;
    let source = parent.path().join("source");
    fs::create_dir(&source)?;
    let original = source.join("original.txt");
    write_new(&original, b"source original")?;
    let fixture = I4Fixture::prepare(parent.path(), &std::env::current_exe()?)?;
    seed_catalog(&fixture)?;
    let control = fixture.control.clone();
    let data = fixture.root.join("data/management-fixture");
    let service = fixture.start()?;
    let retired_install = service.installation().root.clone();
    let result = (|| {
        let project =
            common::setup_fixture_project(&control, &source, &data, "management-service")?;
        let browser = Browser::open(&service)?;
        let mut editor = Editor::open(&control)?;
        ready_health(&service, &browser, &mut editor)?;
        job_parity(&service, &browser, &mut editor, project.binding)?;
        recovery_parity(&service, &browser, &mut editor, project.binding)?;
        purge_parity(&service, &browser, &mut editor)?;
        let other_source = parent.path().join("other-source");
        fs::create_dir(&other_source)?;
        let other = common::setup_fixture_project(
            &control,
            &other_source,
            &service.installation().root.join("data/other-project"),
            "other-project",
        )?;
        let scope = common::setup_fixture_project_scope(&control, &project)?;
        project_log_parity(&service, project.binding, other.binding, scope)?;
        assert_eq!(fs::read(&original)?, b"source original");
        Ok::<_, anyhow::Error>(())
    })();
    // Shutdown verifies the exit of the listener's process and all job
    // members before it releases the private installation.
    service.shutdown()?;
    result?;
    assert!(!retired_install.try_exists()?);
    assert!(!control.try_exists()?);
    let stopped = public(&control, &["service", "status"])?;
    assert_eq!(stopped["service"]["state"], "not_running");
    assert_eq!(
        rpc(&control, &json!("health"))?,
        json!({"status":"failure","code":"service_unavailable"})
    );
    Ok(())
}

#[test]
fn a_damaged_index_rebuilds_through_cli_browser_and_editor_reviews_after_truncation() -> Result<()>
{
    rebuild_damaged_form("truncated")
}

#[test]
fn a_damaged_index_rebuilds_through_cli_browser_and_editor_reviews_after_an_empty_manifest()
-> Result<()> {
    rebuild_damaged_form("empty")
}

#[test]
fn a_damaged_index_rebuilds_through_cli_browser_and_editor_reviews_without_a_manifest() -> Result<()>
{
    rebuild_damaged_form("missing manifest")
}

#[test]
fn a_damaged_index_rebuilds_through_cli_browser_and_editor_reviews_without_the_slot() -> Result<()>
{
    rebuild_damaged_form("missing slot")
}

fn rebuild_damaged_form(form: &str) -> Result<()> {
    let owner = airk_host::test_support::tempdir()?;
    let root = owner.path().join("source");
    let data = owner.path().join("data");
    fs::create_dir(&root)?;
    fs::create_dir(&data)?;
    fs::write(root.join("notes.txt"), "quartz lighthouse\n")?;
    let service = common::Service::reviewed(&root, &data, "selection-rebuild");
    service.index()?;
    let folder = service.folder();
    let collection = Path::new(&service.project.data_root)
        .join("collections-1.4")
        .join(&service.project.collection);
    let active = collection.join("active.json");
    let slots = collection.join("incarnations");

    let damage = |form: &str| -> Result<(Option<Vec<u8>>, usize)> {
        service.with_stopped_owner(|project| {
            let engine = airk_host::runtime_pair::engine_identity()?;
            let namespace = ServiceRegistry::open_saved(&service.control)?.incarnation()?;
            let mut registry = ServiceRegistry::open(&service.control, namespace)?;
            for _ in 0..3 {
                registry.recovery_failed(
                    &project.binding.to_string(),
                    engine,
                    u64::try_from(
                        std::time::SystemTime::now()
                            .duration_since(std::time::UNIX_EPOCH)?
                            .as_millis(),
                    )?,
                )?;
            }
            match form {
                "truncated" => fs::write(&active, b"{\"version\":140,")?,
                "empty" => fs::write(&active, b"")?,
                "missing manifest" => fs::remove_file(&active)?,
                "missing slot" => {
                    let manifest: Value = serde_json::from_slice(&fs::read(&active)?)?;
                    fs::remove_dir_all(
                        slots.join(manifest["active"].as_str().context("active slot")?),
                    )?;
                }
                _ => unreachable!(),
            }
            Ok((fs::read(&active).ok(), fs::read_dir(&slots)?.count()))
        })
    };
    let search = || -> Result<()> {
        let result = service.ask(&["search", "quartz", "--in", &folder])?;
        assert_eq!(result["results"][0]["path"], "notes.txt", "{result}");
        Ok(())
    };

    {
        let before = damage(form)?;
        let text = service
            .cli()
            .args(["index", "rebuild", "--preview", "--in", &folder])
            .output()?;
        assert!(
            text.status.success(),
            "{}: {}",
            form,
            String::from_utf8_lossy(&text.stderr)
        );
        let preview = String::from_utf8(text.stdout)?;
        assert!(
            preview.contains("Disk space for the new index: not known"),
            "{preview}"
        );
        assert!(
            preview.contains("Searches of this folder are unavailable until the rebuild finishes."),
            "{preview}"
        );
        assert_eq!(
            (fs::read(&active).ok(), fs::read_dir(&slots)?.count()),
            before
        );
        let rebuilt = service.run(&["index", "rebuild", "--in", &folder, "--wait"])?;
        assert_eq!(
            rebuilt["items"][0]["phase"], "succeeded",
            "{form}: {rebuilt}"
        );
        assert!(
            rebuilt["items"][0]["result_revision"].is_string(),
            "{rebuilt}"
        );
        search()?;

        let before = damage(form)?;
        let Response::HttpEndpoint {
            endpoint: Some(endpoint),
        } = service.request(Method::HttpEndpoint)
        else {
            anyhow::bail!("fixture Admin endpoint unavailable")
        };
        let browser = Browser {
            port: endpoint.url.port(),
            bearer: format!(
                "Bearer {}",
                airk_ipc::http_access::load(&service.control, &endpoint)?
            ),
        };
        let mut editor = Editor::open(&service.control)?;
        let binding = service.project.binding;
        let (status, prepared) = browser.call(
            "recovery.plan_create",
            &json!({"plan_create":{"request":{"selection":{"selected":[binding]},"operation":"rebuild"}}}),
            true,
        )?;
        let prepared = prepared.context("Admin preparation was missing")?;
        assert_eq!(status, 200, "{prepared}");
        let handle = prepared["result"]["preparation"]
            .as_str()
            .context("Admin plan preparation")?;
        let (status, created) =
            browser.call("recovery.plan_create", &json!({"prepared":handle}), true)?;
        let created = created.context("Admin creation was missing")?;
        assert_eq!(status, 200, "{created}");
        let id = created["result"]["plan"]["id"]
            .as_str()
            .context("Admin plan id")?;
        let get = json!({"plan":{"id":id}});
        let until = Instant::now() + DEADLINE;
        let preview = loop {
            let (status, observed) = editor.call("recovery.plan", &get)?;
            assert_eq!(status, 200, "{observed}");
            if observed["result"]["plan"]["phase"] == "ready" {
                break observed["result"]["plan"]["preview_digest"]
                    .as_str()
                    .context("Admin preview digest")?
                    .to_owned();
            }
            ensure!(
                Instant::now() < until,
                "Admin preview did not finish: {observed}"
            );
            thread::yield_now();
        };
        assert_eq!(
            (fs::read(&active).ok(), fs::read_dir(&slots)?.count()),
            before
        );
        let (status, executed) = browser.call(
            "recovery.plan_execute",
            &json!({"method":{"plan_execute":{"id":id,"preview":preview,"allow_fallback":false}},
                "confirm_text":&id[..12]}),
            true,
        )?;
        assert_eq!(status, 200, "{executed:?}");
        let until = Instant::now() + DEADLINE;
        loop {
            let (status, observed) = browser.call("recovery.plan", &get, true)?;
            let observed = observed.context("Admin [running] plan was missing")?;
            assert_eq!(status, 200, "{observed}");
            if observed["result"]["plan"]["phase"] == "finished" {
                let registry = ServiceRegistry::open_saved(&service.control)?;
                let page = registry.maintenance_plan_page(id.parse()?, None, 1)?;
                assert_eq!(page.plan.counts.succeeded, 1, "{form}: {page:?}");
                assert_eq!(page.plan.counts.failed, 0, "{page:?}");
                assert!(page.items[0].result_revision.is_some(), "{page:?}");
                break;
            }
            ensure!(
                Instant::now() < until,
                "Admin rebuild did not finish: {observed}"
            );
            thread::yield_now();
        }
        search()?;
    }
    if form != "missing slot" {
        return service.shutdown_reviewed();
    }

    // The existing status and search transports speak for the empty
    // selection while the saved rebuild waits for its original source.
    let offline = root.with_file_name("source-offline");
    service.with_stopped_owner(|_| {
        fs::remove_file(&active)?;
        fs::rename(&root, &offline)?;
        Ok(())
    })?;
    let accepted = service.run(&["index", "rebuild", "--in", &folder])?;
    let plan_id: Sha256Digest = accepted["plan"]["id"]
        .as_str()
        .context("offline plan id")?
        .parse()?;
    let until = Instant::now() + DEADLINE;
    let job = loop {
        let registry = ServiceRegistry::open_saved(&service.control)?;
        let page = registry.maintenance_plan_page(plan_id, None, 1)?;
        if let Some(job) = page.items[0].action_job
            && registry.rebuild_status_reason(service.project.binding)?
                == Some(("source_unavailable".into(), true))
        {
            break job;
        }
        ensure!(
            Instant::now() < until,
            "offline rebuild did not report a source wait"
        );
        thread::yield_now();
    };
    let status = service.ask(&["index", "status", "--in", &folder])?;
    let status_text = serde_json::to_string(&status)?;
    assert!(
        status_text.contains("AIRK is waiting for it to return."),
        "{status}"
    );
    let offline_search = service.ask(&["search", "quartz", "--in", &folder])?;
    let response = serde_json::to_string(&offline_search)?;
    assert!(response.contains("not_indexed"), "{offline_search}");

    let Response::HttpEndpoint {
        endpoint: Some(endpoint),
    } = service.request(Method::HttpEndpoint)
    else {
        anyhow::bail!("fixture Admin endpoint unavailable during source wait")
    };
    let browser = Browser {
        port: endpoint.url.port(),
        bearer: format!(
            "Bearer {}",
            airk_ipc::http_access::load(&service.control, &endpoint)?
        ),
    };
    let mut editor = Editor::open(&service.control)?;
    let request = json!({"index_id":folder});
    let (http_status, browser_result) = browser.call("indexes.status", &request, true)?;
    let (editor_status, edited) = editor.call("indexes.status", &request)?;
    assert_eq!((http_status, editor_status), (200, 200));
    for result in [
        browser_result.context("browser wait status missing")?,
        edited,
    ] {
        let text = serde_json::to_string(&result)?;
        assert!(
            text.contains("AIRK is waiting for it to return."),
            "{result}"
        );
        assert!(text.contains("source_unavailable"), "{result}");
    }
    drop(editor);

    service.with_stopped_owner(|_| {
        fs::rename(&offline, &root)?;
        let namespace = ServiceRegistry::open_saved(&service.control)?.incarnation()?;
        let mut registry = ServiceRegistry::open(&service.control, namespace)?;
        registry.check_recovery(
            job,
            true,
            u64::try_from(
                std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)?
                    .as_millis(),
            )?,
        )?;
        Ok(())
    })?;
    let finished = service.wait_outcome_until(job, Instant::now() + DEADLINE);
    assert_eq!(
        finished.state,
        airk_core::service::JobState::Succeeded,
        "{finished:?}"
    );
    search()?;
    service.shutdown_reviewed()?;
    Ok(())
}

#[test]
fn a_live_worker_restarts_once_for_each_damaged_selection_rebuild() -> Result<()> {
    fn files(directory: &Path) -> Result<std::collections::BTreeMap<std::path::PathBuf, Vec<u8>>> {
        let mut result = std::collections::BTreeMap::new();
        for entry in fs::read_dir(directory)? {
            let entry = entry?;
            let path = entry.path();
            if entry.file_type()?.is_dir() {
                result.extend(files(&path)?);
            } else {
                result.insert(path.clone(), fs::read(path)?);
            }
        }
        Ok(result)
    }

    let owner = airk_host::test_support::tempdir()?;
    let source = owner.path().join("source");
    let healthy_source = owner.path().join("healthy");
    let data = owner.path().join("data");
    for directory in [&source, &healthy_source, &data] {
        fs::create_dir(directory)?;
    }
    fs::write(source.join("notes.txt"), "quartz lighthouse\n")?;
    fs::write(healthy_source.join("healthy.txt"), "cedar harbor\n")?;
    let service = common::Service::reviewed(&source, &data, "live-rebuild");
    service.index()?;
    let sibling = service.additional_project(&healthy_source, &data, "healthy-notes")?;
    let sibling_id = ServiceRegistry::open_saved(&service.control)?
        .catalog_index_for_binding(sibling.binding)?
        .context("sibling catalog folder missing")?
        .id
        .to_string();
    // Independent periodic audits can update the sibling even without a
    // rebuild. Suspend them before its first publication and warm its reader.
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH)?;
    let namespace = ServiceRegistry::open_saved(&service.control)?.incarnation()?;
    ServiceRegistry::open(&service.control, namespace)?.suspend_automatic_audit(
        sibling.binding,
        u64::try_from(now.as_millis())?,
        120_000,
    )?;
    service.run(&["index", "refresh", "--in", &sibling_id, "--wait"])?;
    service.run(&["index", "pause", "--in", &sibling_id])?;
    let healthy = service.ask(&["search", "cedar", "--in", &sibling_id])?;
    assert_eq!(healthy["results"][0]["path"], "healthy.txt", "{healthy}");
    let sibling_path = Path::new(&sibling.data_root)
        .join("collections-1.4")
        .join(&sibling.collection);
    let healthy_bytes = files(&sibling_path)?;

    let folder = service.folder();
    let project = service.project.binding;
    let active = Path::new(&service.project.data_root)
        .join("collections-1.4")
        .join(&service.project.collection)
        .join("active.json");
    for missing in [false, true] {
        let result = service.ask(&["search", "quartz", "--in", &folder])?;
        assert_eq!(result["results"][0]["path"], "notes.txt", "{result}");
        let before = ServiceRegistry::open_saved(&service.control)?
            .inspection(project)?
            .context("live inspection missing")?;
        if missing {
            fs::remove_file(&active)?;
        } else {
            fs::write(&active, b"{\"version\":140,")?;
        }
        let rebuilt = thread::scope(|scope| -> Result<Value> {
            let healthy = scope.spawn(|| service.ask(&["search", "cedar", "--in", &sibling_id]));
            let rebuilt = service.run(&["index", "rebuild", "--in", &folder, "--wait"]);
            let healthy = healthy.join().expect("sibling reader panicked")?;
            assert_eq!(healthy["results"][0]["path"], "healthy.txt", "{healthy}");
            rebuilt
        })?;
        assert_eq!(rebuilt["items"][0]["phase"], "succeeded", "{rebuilt}");
        let saved = ServiceRegistry::open_saved(&service.control)?;
        let after = saved
            .inspection(project)?
            .context("rebuilt inspection missing")?;
        assert_eq!(
            after.worker.fencing_generation,
            before.current_fencing_generation + 1
        );
        assert_eq!(
            after.snapshot.settings_digest,
            before.snapshot.settings_digest
        );
        let record = saved.job(
            rebuilt["items"][0]["action_job"]
                .as_str()
                .context("rebuild action job")?
                .parse()?,
        )?;
        assert_eq!(record.attempts, 2, "{record:?}");
        let engine = airk_host::runtime_pair::engine_identity()?;
        assert_eq!(
            saved
                .recovery_budget(&project.to_string(), engine)?
                .failures,
            0
        );
        let current_bytes = files(&sibling_path)?;
        let changed: Vec<_> = current_bytes
            .keys()
            .chain(healthy_bytes.keys())
            .filter(|path| current_bytes.get(*path) != healthy_bytes.get(*path))
            .filter_map(|path| path.strip_prefix(&sibling_path).ok())
            .collect();
        ensure!(
            changed.is_empty(),
            "the healthy sibling changed: {changed:?}"
        );
    }
    service.shutdown_reviewed()
}
