// SPDX-License-Identifier: Apache-2.0
//! Actual native readers and CLI/MCP transports over an isolated authority-1
//! component-format fixture. This is not Genesis or installer qualification.
mod common;
use common::{
    ctl::{Ctl, FixtureDiscovery},
    http, read_retry, set_agent_tool,
};
#[path = "combined_reads/single_member_retry.rs"]
mod single_member_retry;

#[path = "combined_reads/permanent_trim.rs"]
mod permanent_trim;

#[path = "combined_reads/open_read_support.rs"]
mod open_read_support;

#[cfg(feature = "local-inference")]
#[path = "combined_reads/retention.rs"]
mod retention;

mod combined_reads {
    #[cfg(all(windows, debug_assertions, feature = "test-i4-fixture"))]
    mod case_witness;
    #[cfg(all(windows, debug_assertions, feature = "test-i4-fixture"))]
    mod catalog_cli_scope;
    #[cfg(all(windows, debug_assertions, feature = "test-i4-fixture"))]
    mod console_projects;
    pub(crate) mod fixture_changes;
    #[cfg(all(windows, debug_assertions, feature = "test-i4-fixture"))]
    pub(super) mod management_evidence;
    #[cfg(all(windows, debug_assertions, feature = "test-i4-fixture"))]
    mod management_help;
    #[cfg(all(windows, debug_assertions, feature = "test-i4-fixture"))]
    mod management_impact;
    mod management_runtime;
    #[cfg(all(windows, debug_assertions, feature = "test-i4-fixture"))]
    mod project_disposition;
    #[cfg(all(windows, debug_assertions, feature = "test-i4-fixture"))]
    mod record_witnesses;
    #[cfg(all(windows, debug_assertions, feature = "test-i4-fixture"))]
    mod ui_case;
    #[cfg(all(windows, debug_assertions, feature = "test-i4-fixture"))]
    mod ui_parity;
    #[cfg(all(windows, debug_assertions, feature = "test-i4-fixture"))]
    mod ui_review;

    // The confined Windows I4 fixture is a separately integrated dependency.
    #[allow(unexpected_cfgs)]
    #[cfg(all(windows, debug_assertions, feature = "test-i4-fixture"))]
    mod recording;

    #[cfg(all(windows, debug_assertions, feature = "test-i4-fixture"))]
    mod scope_host;
    #[cfg(all(windows, debug_assertions, feature = "test-i4-fixture"))]
    mod trim_t02_windows;
}

use airk_core::{
    identity::{Incarnation, Sha256Digest, framed_digest},
    index_catalog::{CatalogRevision, IndexId, QueryProjectId, SourceRootId},
    service::{ControlMethod, ControlResponse, ProjectRegistration},
};
use airk_store::service::{ProjectLease, registry::ServiceRegistry};
use anyhow::{Context, Result, ensure};
use common::pipe;
use rusqlite::{Connection, params};
use serde_json::{Value, json};
use std::{
    fs,
    path::{Path, PathBuf},
    process::{Command, Stdio},
    time::{Duration, Instant},
};

#[cfg(windows)]
fn fixture_child_command(program: impl AsRef<std::ffi::OsStr>) -> Command {
    let mut command = Command::new(program);
    // The private console guard refuses vendor selectors outside the fixture profile.
    command
        .env_remove("CLAUDE_CONFIG_DIR")
        .env_remove("CODEX_HOME")
        .env_remove("COPILOT_HOME");
    command
}

fn binary() -> PathBuf {
    std::env::var_os("AIRK_CATALOG_CANDIDATE_BINARY")
        .map(PathBuf::from)
        .unwrap_or_else(|| env!("CARGO_BIN_EXE_airksvc").into())
}

fn source_fixture_owner() -> Result<SourceFixtureOwner> {
    #[cfg(windows)]
    use airk_process::directory::OpenedDirectory;

    let temp = std::env::temp_dir();
    let parent = std::env::var_os("AIRK_PRIVATE_CENSUS_BASE")
        .map(PathBuf::from)
        .unwrap_or_else(|| temp.clone());
    ensure!(
        temp.is_absolute() && parent.is_absolute(),
        "fixture scratch needs an absolute temporary parent"
    );
    #[cfg(windows)]
    let _parent = OpenedDirectory::open(&parent)?;
    let temp = temp.canonicalize()?;
    #[cfg(windows)]
    {
        use airk_process::user_folders::{KnownFolder, known_folder};
        let native_temp = known_folder(KnownFolder::LocalAppData)?.join("Temp");
        let checkout = Path::new(env!("CARGO_MANIFEST_DIR"))
            .ancestors()
            .nth(2)
            .context("combined fixture checkout path is missing")?;
        let mut sibling_name = checkout
            .file_name()
            .context("combined fixture checkout name is missing")?
            .to_os_string();
        sibling_name.push("-source-scratch");
        let sibling = checkout.with_file_name(sibling_name);
        let contains_temp = |root: &Path| -> Result<bool> {
            let _pin = OpenedDirectory::open(root)?;
            Ok(temp.starts_with(root.canonicalize()?))
        };
        ensure!(
            [native_temp, sibling]
                .iter()
                .any(|root| contains_temp(root).unwrap_or(false)),
            "fixture temporary area must be in native Windows Temp or the checkout's -source-scratch sibling"
        );
    }
    let parent = parent.canonicalize()?;
    ensure!(
        parent.starts_with(&temp),
        "fixture scratch is outside the approved host temporary directory"
    );
    for ancestor in parent.ancestors() {
        let marker = ancestor.join(".git");
        match fs::symlink_metadata(&marker) {
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => {
                return Err(error).with_context(|| format!("inspect {}", marker.display()));
            }
            Ok(_) => anyhow::bail!(
                "fixture source scratch is inside a checkout at {}",
                ancestor.display()
            ),
        }
    }
    #[cfg(windows)]
    let parent = Path::new(
        parent
            .to_str()
            .and_then(|path| path.strip_prefix(r"\\?\"))
            .context("fixture scratch needs a local Windows drive path")?,
    );
    // Elsewhere the canonical path is used as is.
    #[cfg(not(windows))]
    let parent = parent.as_path();
    let owner = SourceFixtureOwner::new_in(parent)?;
    common::reviewed::git_configuration(owner.path())?;
    Ok(owner)
}

fn fixture_candidate(base: &Path, inference: bool) -> Result<PathBuf> {
    let candidate = binary();
    // A supplied immutable image retains its existing build provenance.
    if std::env::var_os("AIRK_CATALOG_CANDIDATE_BINARY").is_some() || !inference {
        return Ok(candidate);
    }
    #[cfg(feature = "local-inference")]
    {
        // This disposable component fixture seals only the current main image.
        // It is not an installed-payload or deployment qualification fixture.
        let payload = base.join("runtime");
        let main = payload.join(airk_cli::install_files::main_name());
        fs::create_dir_all(main.parent().context("owned main parent missing")?)?;
        fs::copy(&candidate, &main)?;
        let receipt = airk_cli::runtime_pair::RuntimePair {
            schema: 2,
            version: env!("CARGO_PKG_VERSION").into(),
            os: std::env::consts::OS.into(),
            arch: std::env::consts::ARCH.into(),
            airk_sha256: airk_cli::runtime_pair::digest_file(&main)?,
            embed_sha256: String::new(),
            split: None,
        };
        fs::write(
            payload.join("airk-runtime.json"),
            serde_json::to_vec(&receipt)?,
        )?;
        Ok(main)
    }
    #[cfg(not(feature = "local-inference"))]
    {
        let _ = base;
        anyhow::bail!("owned inference fixture requires local-inference feature")
    }
}

struct OwnedProcess {
    #[cfg(unix)]
    child: airk_process::GroupChild,
    #[cfg(not(unix))]
    child: std::process::Child,
    #[cfg(not(unix))]
    job: airk_process::ChildJob,
}
impl OwnedProcess {
    fn start_with_process_limit(mut command: Command, process_limit: u32) -> Result<Self> {
        #[cfg(unix)]
        let _ = process_limit;
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            command.creation_flags(0x08000000);
        }
        #[cfg(unix)]
        {
            Ok(Self {
                child: airk_process::GroupChild::spawn(&mut command)?,
            })
        }
        #[cfg(not(unix))]
        {
            let mut child = command.spawn()?;
            let job = match airk_process::ChildJob::attach_with_process_limit(
                &mut child,
                process_limit,
            ) {
                Ok(job) => job,
                Err(error) => {
                    let _ = child.kill();
                    let _ = child.wait();
                    return Err(error);
                }
            };
            Ok(Self { child, job })
        }
    }
}
impl Drop for OwnedProcess {
    fn drop(&mut self) {
        #[cfg(unix)]
        self.child.drain();
        #[cfg(not(unix))]
        {
            self.job.drain();
            let _ = self.child.wait();
        }
    }
}

/// The membership atoms a fixture session reads: its Projects and, when
/// named, an explicit subset of their Indexes (else every Index those
/// Projects hold). Reads under it go through a window selection (W1/W4) over
/// exactly these atoms, granted at the service's current catalog revision.
#[derive(Clone, Debug, PartialEq, Eq)]
struct SessionScope {
    project_ids: Vec<QueryProjectId>,
    index_ids: Option<Vec<IndexId>>,
}

/// A catalog session always read through its combined owner: its selectors
/// were the session's defaults. A window read of one Index that names no
/// selector is the native singleton, so a session whose window selects one
/// Index names its own Projects (and its explicit Index subset, when it has
/// one) on every read that names neither (the window's explicit-selector
/// combined path).
fn session_defaults(
    scope: &SessionScope,
    window: &pipe::Window,
) -> Option<serde_json::Map<String, Value>> {
    if window.selection.index_ids.len() != 1 {
        return None;
    }
    let mut defaults = serde_json::Map::new();
    defaults.insert("project_ids".into(), json!(scope.project_ids));
    if let Some(indexes) = &scope.index_ids {
        defaults.insert("index_ids".into(), json!(indexes));
    }
    Some(defaults)
}

fn with_session_defaults(
    arguments: &mut serde_json::Map<String, Value>,
    defaults: &serde_json::Map<String, Value>,
) {
    if !arguments.contains_key("project_ids") && !arguments.contains_key("index_ids") {
        for (key, value) in defaults {
            arguments.insert(key.clone(), value.clone());
        }
    }
}

/// One read under an earlier session's window after a restrictive catalog
/// change: the refused envelope, or `None` when the service refused the
/// window read before any result (`scoped_read_unavailable`). Any other
/// transport failure is an error.
async fn old_authority_reply(
    backend: &dyn airk_mcp::remote::RemoteTools,
    tool: &str,
    arguments: &Value,
) -> Result<Option<Value>> {
    match backend
        .call(
            tool.into(),
            arguments
                .as_object()
                .context("object arguments required")?
                .clone(),
        )
        .await
    {
        Ok(reply) => Ok(Some(reply)),
        Err(error) => {
            let text = format!("{error:#}");
            ensure!(
                text.contains(r#""status":"failure","code":"scoped_read_unavailable""#),
                "old window read failed unexpectedly instead of a scoped refusal: {text}"
            );
            Ok(None)
        }
    }
}

/// A copy without the selection-dependent scope observation fields
/// (selection authority spec §2.1, §3.6): each window grant reports its own
/// selection source and scope fingerprint, so a member read through a
/// one-Index window and the same member inside a wider window's combined
/// read differ only there. Every other field stays literal.
fn without_window_scope(mut value: Value) -> Value {
    fn walk(value: &mut Value) {
        match value {
            Value::Object(fields) => {
                if let Some(observation) = fields
                    .get_mut("scope_observation")
                    .and_then(Value::as_object_mut)
                {
                    for key in ["fingerprint", "selection"] {
                        observation.remove(key);
                    }
                }
                fields.values_mut().for_each(walk);
            }
            Value::Array(values) => values.iter_mut().for_each(walk),
            _ => {}
        }
    }
    walk(&mut value);
    value
}

/// Pipe reads of one fixture session (see `session_defaults`).
struct SessionReads {
    inner: std::sync::Arc<pipe::PipeTools>,
    defaults: Option<serde_json::Map<String, Value>>,
}

impl SessionReads {
    fn arguments(
        &self,
        mut arguments: serde_json::Map<String, Value>,
    ) -> serde_json::Map<String, Value> {
        if let Some(defaults) = &self.defaults {
            with_session_defaults(&mut arguments, defaults);
        }
        arguments
    }
}

impl airk_mcp::remote::RemoteTools for SessionReads {
    fn call(
        &self,
        tool: String,
        arguments: serde_json::Map<String, Value>,
    ) -> airk_mcp::remote::RemoteFuture<'_> {
        self.inner.call(tool, self.arguments(arguments))
    }
}

use airk_ipc::test_support::PrivateTempDir as SourceFixtureOwner;

struct Fixture {
    owner: SourceFixtureOwner,
    candidate: PathBuf,
    control: PathBuf,
    #[cfg(all(windows, debug_assertions, feature = "test-i4-fixture"))]
    isolated_i4: Option<common::i4_fixture::I4Fixture>,
    session: SessionScope,
    /// The CLI's session-routed window, reused while it lives and its scope
    /// is unchanged (see `Fixture::session_window`).
    cli_window: std::sync::Mutex<Option<(SessionScope, pipe::Window)>>,
    registrations: Vec<ProjectRegistration>,
    indexes: Vec<IndexId>,
    projects: Vec<QueryProjectId>,
}
struct FixtureSeed {
    owner: SourceFixtureOwner,
    candidate: PathBuf,
    control: PathBuf,
    #[cfg(all(windows, debug_assertions, feature = "test-i4-fixture"))]
    evidence_sources: bool,
    #[cfg(all(windows, debug_assertions, feature = "test-i4-fixture"))]
    isolated_i4: Option<common::i4_fixture::I4Fixture>,
}

struct FixtureTopology {
    dedicated_is_indexed: bool,
    count: usize,
    removed_last_parent: Option<bool>,
    shared: bool,
    same_source_aliases: bool,
    agent_code: bool,
    whole_first_project: bool,
}

struct AgentParitySession {
    greeting: Value,
    stream: std::net::TcpStream,
    thread: Option<std::thread::JoinHandle<u8>>,
    next: u32,
}

impl AgentParitySession {
    fn start(fixture: &Fixture) -> Result<Self> {
        Self::with_full_responses(fixture, false)
    }

    fn with_full_responses(fixture: &Fixture, full_responses: bool) -> Result<Self> {
        Self::spawn_with_discovery(
            &fixture.control,
            full_responses,
            fixture.discovery(),
            airkctl::cli::session::serve_streams,
        )
    }

    #[cfg(all(windows, debug_assertions, feature = "test-i4-fixture"))]
    fn start_at(control: &Path) -> Result<Self> {
        Self::spawn(control, false, airkctl::cli::session::serve_streams)
    }

    #[cfg(all(windows, debug_assertions, feature = "test-i4-fixture"))]
    fn spawn(
        control: &Path,
        full_responses: bool,
        serve: impl FnOnce(
            std::net::TcpStream,
            std::net::TcpStream,
            airkctl::cli::session::Options,
        ) -> u8
        + Send
        + 'static,
    ) -> Result<Self> {
        Self::spawn_with_discovery(
            control,
            full_responses,
            std::sync::Arc::new(|| airkctl::install::Discovery::NotFound),
            serve,
        )
    }

    fn spawn_with_discovery(
        control: &Path,
        full_responses: bool,
        discovery: FixtureDiscovery,
        serve: impl FnOnce(
            std::net::TcpStream,
            std::net::TcpStream,
            airkctl::cli::session::Options,
        ) -> u8
        + Send
        + 'static,
    ) -> Result<Self> {
        use airkctl::contract::{I2_CONTRACT, SESSION_PROTOCOL};
        let listener = std::net::TcpListener::bind((std::net::Ipv4Addr::LOCALHOST, 0))?;
        let stream = std::net::TcpStream::connect(listener.local_addr()?)?;
        stream.set_read_timeout(Some(Duration::from_secs(30)))?;
        stream.set_write_timeout(Some(Duration::from_secs(30)))?;
        let (server, _) = listener.accept()?;
        let reader = server.try_clone()?;
        let mut options =
            airkctl::cli::session::Options::new(env!("CARGO_PKG_VERSION"), "0".repeat(64));
        options.control_root = Some(control.to_path_buf());
        options.full_responses = full_responses;
        options.capabilities = vec!["window-scope/1".into(), "admin-management/1".into()];
        let command_discovery = discovery.clone();
        let options = options.with_fixture_discovery(move || command_discovery());
        let thread = std::thread::spawn(move || {
            airkctl::install::with_fixture_discovery(
                move || discovery(),
                || serve(reader, server, options),
            )
        });
        let mut session = Self {
            greeting: Value::Null,
            stream,
            thread: Some(thread),
            next: 1,
        };
        let hello = session.call(json!({"hello":{"protocol":SESSION_PROTOCOL,
            "client":{"name":"wb-agent-parity","version":"1"},"i2_contracts":[I2_CONTRACT]}}))?;
        ensure!(hello["status"] == "hello", "I2 hello refused: {hello}");
        session.greeting = hello;
        Ok(session)
    }

    fn call(&mut self, request: Value) -> Result<Value> {
        let mut key = [0; 16];
        key[..4].copy_from_slice(&self.next.to_be_bytes());
        let id = Incarnation::from_bytes(key);
        self.next += 1;
        airk_ipc::frame::write_frame(&mut self.stream, &json!({"id":id,"request":request}))?;
        let frame: Value = airk_ipc::frame::read_frame_limited(
            &mut self.stream,
            airkctl::contract::MAX_RESPONSE_FRAME_BYTES,
        )?
        .context("I2 session closed before answering")?;
        ensure!(
            frame["id"] == serde_json::to_value(id)?,
            "I2 response identity differs"
        );
        Ok(frame["outcome"].clone())
    }

    fn admin(&mut self, operation: &str, body: Value) -> Result<Value> {
        let result = self
            .call(json!({"admin_call":{"operation":operation,"body":body,"deadline_ms":15000}}))?;
        ensure!(
            result["status"] == "admin_chunk",
            "I3 call refused: {result}"
        );
        let chunk: airk_core::native_admin::NativeAdminChunk =
            serde_json::from_value(result["chunk"].clone())?;
        chunk.validate()?;
        ensure!(
            chunk.done && chunk.http_status == 200,
            "I3 fixture needs a complete success frame: {}",
            chunk.http_status
        );
        Ok(serde_json::from_slice(&chunk.data)?)
    }
}

impl Drop for AgentParitySession {
    fn drop(&mut self) {
        let _ = self.stream.shutdown(std::net::Shutdown::Both);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

#[tokio::test]
async fn bearer_scoring_status_matches_the_owner_channel_and_cli() -> Result<()> {
    use airk_core::{
        agent_assist::settings::{SettingChange, SettingsApply},
        workbench_scoring::{CONTEXT_KEY, Request, SEARCH_KEY, Status, Verification},
    };
    use bytes::Bytes;
    use http_body_util::{BodyExt, Full};
    use hyper::client::conn::http1;
    use hyper_util::rt::TokioIo;

    let fixture = Fixture::with_agent_code(false, false)?;
    let _service = fixture.start().await?;
    let native = crate::common::registry::request(
        &fixture.control,
        ControlMethod::WorkbenchScoring {
            request: Request::Status,
        },
    )
    .await?;
    let ControlResponse::WorkbenchScoring { scoring } = &native else {
        anyhow::bail!(
            "owner scoring status missing: {}",
            serde_json::to_string(&native)?
        );
    };
    assert!(scoring.search_enabled && scoring.screen_context_enabled);
    assert!(scoring.ordinary_retrieval);
    if cfg!(feature = "local-inference") {
        assert_eq!(scoring.verification, Verification::Verified);
        assert_eq!(
            scoring.availability,
            Some(airk_core::workbench_scoring::Availability::Verified)
        );
    } else {
        assert_eq!(scoring.verification, Verification::Unchecked);
        assert!(scoring.availability.is_none());
    }

    let listener = http::HttpMcpSession::start(&fixture.control, http::Scope::none())?;
    let token = airk_ipc::http_access::load(&fixture.control, &listener.endpoint)?;
    let bearer = format!("Bearer {token}");
    let port = listener.endpoint.url.port();
    let address = (std::net::Ipv4Addr::LOCALHOST, port);
    let host = format!("127.0.0.1:{port}");
    let origin = format!("http://{host}");
    let (mut client, connection) =
        http1::handshake(TokioIo::new(tokio::net::TcpStream::connect(address).await?)).await?;
    let connection = tokio::spawn(connection);
    for (body, expected_status) in [
        ("{}", 200),
        (r#"{"workbench.scoring.search":true}"#, 400),
        (
            r#"{"workbench_scoring":{"request":{"operation":"remove"}}}"#,
            400,
        ),
    ] {
        let request = hyper::Request::post("/admin/api/v1/call/workbench.scoring_status")
            .header("host", &host)
            .header("origin", &origin)
            .header("authorization", &bearer)
            .header("x-airk-request", "1")
            .header("content-type", "application/json")
            .body(Full::new(Bytes::from_static(body.as_bytes())))?;
        let response = client.send_request(request).await?;
        assert_eq!(response.status(), expected_status);
        assert!(!response.headers().contains_key("set-cookie"));
        let value: Value =
            serde_json::from_slice(&response.into_body().collect().await?.to_bytes())?;
        if expected_status == 200 {
            assert_eq!(value["operation"], "workbench.scoring_status");
            assert_eq!(value["result"], serde_json::to_value(&native)?);
        }
    }
    let mut revision = scoring.configuration_revision.clone();
    for key in [SEARCH_KEY, CONTEXT_KEY] {
        let applied = crate::common::registry::request(
            &fixture.control,
            ControlMethod::AgentSettingsApplyOwner {
                request: SettingsApply {
                    expected_revision: revision.clone(),
                    section: String::new(),
                    changes: vec![SettingChange {
                        key: key.into(),
                        value: Some(json!(false)),
                    }],
                    restore_all: false,
                    remove_section: false,
                },
            },
        )
        .await?;
        assert!(matches!(applied, ControlResponse::AgentSettings { .. }));
        let (code, stdout, stderr) = airkctl_full(&fixture, &["scoring", "status"]).await?;
        ensure!(code == 0, "{stderr}");
        let cli: Status = serde_json::from_str(&stdout)?;
        assert!(!cli.search_enabled);
        assert_eq!(cli.screen_context_enabled, key == SEARCH_KEY);
        assert_ne!(cli.configuration_revision, revision);
        revision = cli.configuration_revision.clone();
        assert!(cli.ordinary_retrieval);
        if !cfg!(feature = "local-inference") {
            assert_eq!(cli.verification, Verification::Unchecked);
            assert!(cli.availability.is_none());
        }
        let request = hyper::Request::post("/admin/api/v1/call/workbench.scoring_status")
            .header("host", &host)
            .header("origin", &origin)
            .header("authorization", &bearer)
            .header("x-airk-request", "1")
            .header("content-type", "application/json")
            .body(Full::new(Bytes::from_static(b"{}")))?;
        let response = client.send_request(request).await?;
        assert_eq!(response.status(), 200);
        assert!(!response.headers().contains_key("set-cookie"));
        let value: Value =
            serde_json::from_slice(&response.into_body().collect().await?.to_bytes())?;
        assert_eq!(value["operation"], "workbench.scoring_status");
        assert_eq!(
            value["result"],
            serde_json::to_value(&ControlResponse::WorkbenchScoring { scoring: cli })?
        );
    }
    drop(client);
    connection.await??;
    Ok(())
}

/// Run the search step of each role with the committed fictional inputs.
/// Dispositions, claims, and saved-record reads have separate owners.
#[tokio::test]
async fn workbench_role_fixture_searches_preserve_complete_cli_i2_and_native_results() -> Result<()>
{
    let fixture = Fixture::with_indexes(true, 6)?;
    let role_sources =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/workbench-v2/workspace");
    let roots = [
        ("exporter", &["docs/export.md", "src/csv.rs"][..]),
        ("payments", &["payments-spec.md", "Payments.xlsx"][..]),
        ("importer", &["tests/payout.rs"][..]),
        ("contracts", &["export-contract.docx"][..]),
        (
            "manuscript",
            &["docs/compatibility.md", "src/docx_writer.rs"][..],
        ),
        ("qa-exports", &["runs/qa-17.md", "runs/qa-18.md"][..]),
    ];
    for (registration, (directory, files)) in fixture.registrations.iter().zip(roots) {
        let root = Path::new(&registration.root);
        for name in files {
            let destination = root.join(name);
            fs::create_dir_all(destination.parent().context("fixture source parent")?)?;
            fs::copy(role_sources.join(directory).join(name), destination)?;
        }
        let kernel = airk_kernel::Kernel::open_service_collection(
            root,
            Some(PathBuf::from(&registration.data_root)),
            &registration.collection,
        )?;
        kernel.configure_vectors(false)?;
        kernel.index()?;
    }
    // Keep all six fixture indexes eligible across the changing role scopes,
    // including on the one-resident Balanced class used by hosted macOS.
    let _service = fixture.start_with_resources(&[], roots.len()).await?;
    let mut i2 = AgentParitySession::start(&fixture)?;
    for (id, role, query, expected, members) in [
        (
            2,
            "architect",
            "Manuscript DOCX",
            "export-contract.docx",
            [3, 4],
        ),
        (
            3,
            "developer",
            "settlement date",
            "payments-spec.md",
            [0, 1],
        ),
        (4, "qa", "BLUE HARBOR", "runs/qa-18.md", [3, 5]),
        (
            5,
            "writer",
            "All exports omit scenes marked Cut",
            "docs/compatibility.md",
            [3, 4],
        ),
    ] {
        let args = json!({"query":query,"mode":"lexical","limit":24});
        let indexes = members.map(|index| fixture.indexes[index]);
        let mut argv = vec![
            "search".into(),
            "--args".into(),
            args.to_string(),
            "--output=json".into(),
        ];
        for index in indexes {
            argv.extend(["--index".into(), index.to_string()]);
        }
        let local = Ctl::new()
            .arg("--service-runtime-dir")
            .arg(&fixture.control)
            .args(&argv)
            .output()?;
        ensure!(
            local.status.success(),
            "{role} CLI search failed: {}",
            String::from_utf8_lossy(&local.stderr),
        );
        let wire = String::from_utf8(local.stdout)?;
        assert_eq!(
            wire.lines().count(),
            1,
            "{role}: Search must emit one NDJSON record"
        );
        let local = body(&serde_json::from_str(&wire)?)?;
        ensure!(
            local.to_string().contains(expected),
            "{role} search missing {expected}: {local}"
        );
        let invoke = i2.call(json!({"invoke":{"argv":argv,"deadline_ms":25000}}))?;
        ensure!(
            invoke["exit_code"] == 0,
            "{role} I2 search failed: {invoke}"
        );
        let session = body(&serde_json::from_str(
            invoke["stdout"].as_str().context("I2 stdout missing")?,
        )?)?;
        let mut mcp = McpSession::start_scope(&fixture, http::Scope::indexes(indexes))?;
        let native = body(&mcp.pipe(&fixture, "airk_search", &args).await?)?;
        assert_parity(role, &local, &session)?;
        assert_parity(role, &local, &native)?;
        // Passage Search has a native route and a public MCP refusal.
        let excluded = mcp.call_mcp(id, "search_passages", args)?;
        assert_eq!(
            excluded["result"]["structuredContent"]["error"]["code"], "UNKNOWN_TOOL",
            "{excluded}"
        );
    }
    Ok(())
}

#[tokio::test]
async fn workbench_preview_i2_accepts_only_inline_stdin() -> Result<()> {
    let fixture = Fixture::with_indexes(false, 3)?;
    let mut i2 = AgentParitySession::start(&fixture)?;
    let private = fixture.owner.path().join("private-workbench-prompt.txt");
    let secret = "local preview must not read this file";
    fs::write(&private, secret)?;
    let scope = "12".repeat(32);
    let destination = "claude";
    let invoke = i2.call(json!({"invoke":{
        "argv":["workbench","preview","--prompt-file",private,"--scope-id",scope,
            "--destination",destination,"--output=json"],"deadline_ms":15000
    }}))?;
    assert_eq!(invoke["status"], "invoked", "{invoke}");
    assert_eq!(invoke["exit_code"], 1, "{invoke}");
    assert_eq!(
        invoke["error"]["code"], "workbench_owner_unverified",
        "{invoke}"
    );
    assert_eq!(invoke["stdout"], "", "{invoke}");
    assert!(!invoke.to_string().contains(secret));

    let direct = Ctl::new()
        .args(["workbench", "preview", "--prompt-file"])
        .arg(private)
        .args([
            "--scope-id",
            &scope,
            "--destination",
            destination,
            "--output=json",
        ])
        .output()?;
    assert!(
        direct.status.success(),
        "{}",
        String::from_utf8_lossy(&direct.stderr)
    );
    let direct_preview: Value = serde_json::from_slice(&direct.stdout)?;
    assert_eq!(direct_preview["outcome"]["request"]["prompt"], secret);

    let stdin = "inline prompt chosen by the I2 caller";
    let invoke = i2.call(json!({"invoke":{
        "argv":["workbench","preview","--scope-id",scope,"--destination",destination,"--output=json"],
        "stdin":stdin,"deadline_ms":15000
    }}))?;
    assert_eq!(invoke["exit_code"], 0, "{invoke}");
    assert!(
        invoke["stdout"]
            .as_str()
            .context("preview stdout")?
            .contains(stdin)
    );
    Ok(())
}

#[tokio::test]
async fn workbench_projection_preserves_refusals_and_help_continuations() -> Result<()> {
    let fixture = Fixture::with_indexes(false, 3)?;
    let _service = fixture.start().await?;
    set_agent_tool(&fixture.control, "tools.related.enabled", true).await?;
    let mut i2 = AgentParitySession::start(&fixture)?;
    let indexes = [fixture.indexes[0], fixture.indexes[2]];
    let mut mcp = McpSession::start_scope(&fixture, http::Scope::indexes(indexes))?;
    let [index, second_index] = indexes.map(|index| index.to_string());
    for (id, command, native, public, args) in [
        (
            11,
            "search",
            "airk_search",
            None,
            json!({"query":"boundaryneedle","limit":0}),
        ),
        (
            12,
            "find",
            "airk_find_code",
            Some("find_code"),
            json!({"query":"   ","kind":"definition"}),
        ),
        (
            13,
            "related",
            "airk_related_code",
            Some("related_code"),
            json!({"target":"   ","purpose":"trace"}),
        ),
    ] {
        let args_text = args.to_string();
        let argv = [
            command,
            "--args",
            &args_text,
            "--index",
            &index,
            "--index",
            &second_index,
            "--output=json",
        ];
        let local = Ctl::new()
            .arg("--service-runtime-dir")
            .arg(&fixture.control)
            .args(argv)
            .output()?;
        let invoke = i2.call(json!({"invoke":{"argv":argv,"deadline_ms":15000}}))?;
        let canonical = mcp.pipe(&fixture, native, &args).await?;
        assert_eq!(canonical["isError"], true, "{command}: {canonical}");
        let canonical = body(&canonical)
            .with_context(|| format!("{command} native refusal envelope: {canonical}"))?;
        let native_error = &canonical["error"];
        let code = native_error["code"]
            .as_str()
            .context("native refusal code")?;
        assert_eq!(local.status.code(), Some(1), "{command}: {invoke}");
        assert_eq!(invoke["status"], "invoked", "{invoke}");
        assert_eq!(invoke["exit_code"], 1, "{invoke}");
        assert_eq!(
            invoke["error"]["code"],
            code.to_ascii_lowercase(),
            "{invoke}"
        );
        assert_eq!(&invoke["error"]["native"], native_error, "{invoke}");
        let local_error: Value = serde_json::from_slice(&local.stderr).with_context(|| {
            format!(
                "{command} CLI stderr: {}",
                String::from_utf8_lossy(&local.stderr)
            )
        })?;
        assert_eq!(local_error, invoke["error"]);
        let local_stdout: Value = serde_json::from_slice(&local.stdout).with_context(|| {
            format!(
                "{command} CLI stdout: {}",
                String::from_utf8_lossy(&local.stdout)
            )
        })?;
        let invoke_stdout: Value =
            serde_json::from_str(invoke["stdout"].as_str().context("I2 refusal stdout")?)?;
        assert_parity(command, &body(&local_stdout)?, &canonical)?;
        assert_parity(command, &body(&invoke_stdout)?, &canonical)?;
        if let Some(public) = public {
            let remote = mcp.call_mcp(id, public, args)?;
            let remote_body = body(&remote["result"])
                .with_context(|| format!("{public} MCP refusal envelope: {remote}"))?;
            assert_parity(command, &remote_body, &canonical)?;
        }
    }

    let mut start_line = 1;
    for id in [20, 21] {
        let args = json!({"tool":"airk_code_facts","max_bytes":4096,"start_line":start_line});
        let args_text = args.to_string();
        let argv = [
            "help",
            "--args",
            &args_text,
            "--index",
            &index,
            "--index",
            &second_index,
        ];
        let ctl = || {
            let mut command = Ctl::new();
            command
                .arg("--service-runtime-dir")
                .arg(&fixture.control)
                .args(argv);
            command
        };
        let human = ctl().output()?;
        let json = ctl().arg("--output=json").output()?;
        let json_argv = [argv.as_slice(), &["--output=json"]].concat();
        let invoke = i2.call(json!({"invoke":{"argv":json_argv,"deadline_ms":15000}}))?;
        let remote = mcp.call_mcp(id, "airk_help", args)?;
        assert!(
            human.status.success(),
            "{}",
            String::from_utf8_lossy(&human.stderr)
        );
        assert!(
            json.status.success(),
            "{}",
            String::from_utf8_lossy(&json.stderr)
        );
        assert_eq!(invoke["exit_code"], 0, "{invoke}");
        let wire = String::from_utf8(json.stdout)?;
        assert_eq!(
            wire.lines().count(),
            1,
            "machine output must be one NDJSON record"
        );
        let local = body(&serde_json::from_str(&wire)?).context("Workbench Help result body")?;
        assert_eq!(local["start_line"], start_line);
        assert_parity(
            "human Help",
            &serde_json::from_slice(&human.stdout)?,
            &local,
        )?;
        assert_parity(
            "I2 Help",
            &body(&serde_json::from_str(
                invoke["stdout"].as_str().context("I2 Help stdout")?,
            )?)?,
            &local,
        )?;
        assert_parity(
            "MCP Help",
            &body(&remote["result"]).with_context(|| format!("public Help result: {remote}"))?,
            &local,
        )?;
        if id == 20 {
            assert_eq!(local["truncated"], true);
            start_line = local["next_line"].as_u64().context("Help continuation")?;
            assert!(start_line > 1);
        }
    }
    Ok(())
}

#[tokio::test]
async fn agent_code_combined_native_routes_preserve_origins_and_unpublished_members() -> Result<()>
{
    let fixture = Fixture::with_runtime_topology(false, 3, false, None, false, false, true)?;
    #[cfg(all(windows, debug_assertions, feature = "test-i4-fixture"))]
    let _service = fixture
        .start_with_env(&[(airk_kernel::agent_code_fixture_clock::ENV, "1".into())])
        .await?;
    #[cfg(not(all(windows, debug_assertions, feature = "test-i4-fixture")))]
    let _service = fixture.start().await?;
    set_agent_tool(&fixture.control, "tools.related.enabled", true).await?;
    let ControlResponse::Health { observation } =
        crate::common::registry::request(&fixture.control, ControlMethod::Health).await?
    else {
        anyhow::bail!("fixture health unavailable")
    };
    let clock = observation.catalog_clock.context("fixture catalog clock")?;
    let mut session = AgentParitySession::start(&fixture)?;
    for include_unpublished in [false, true] {
        let indexes = if include_unpublished {
            fixture.indexes.clone()
        } else {
            vec![fixture.indexes[0], fixture.indexes[2]]
        };
        let scope = json!({"namespace":clock.namespace,"expected_catalog_revision":clock.revision,
            "index_ids":indexes,"project_ids":[fixture.projects[0],fixture.projects[2]]});
        let window = session.call(json!({"scope_select":{"selection":scope}}))?;
        ensure!(
            window["status"] == "scope",
            "I2 fixture selection refused: {window}"
        );
        let admin = session.admin(
            "search.select_scope",
            json!({"admin_scope_grant":{"selection":scope}}),
        )?;
        ensure!(
            admin["result"]["status"] == "admin_scope_granted",
            "I3 fixture selection refused"
        );
        let mut mcp = McpSession::start_scope(&fixture, http::Scope::indexes(indexes.clone()))?;
        for (id, operation, args) in [
            (
                9,
                "find_code",
                json!({"query":"wb_probe","kind":"definition","path":"api/probe.rs","reply_detail":"rich"}),
            ),
            (10, "related_code", json!({"target":"wb_probe"})),
            (
                11,
                "related_code",
                json!({"target":"wb_trace_entry","purpose":"change","limit":24,"max_bytes":16384}),
            ),
            (
                12,
                "related_code",
                json!({"target":"wb_trace_entry","purpose":"trace","limit":24,"max_bytes":16384}),
            ),
        ] {
            let mut full = args.clone();
            full["response_mode"] = json!("full");
            let invoked = session.call(json!({"invoke":{
                "argv":["tools","call",operation,"--args",full.to_string()],
                "deadline_ms":15000
            }}))?;
            ensure!(
                invoked["status"] == "invoked" && invoked["exit_code"] == 0,
                "I2 read failed: {invoked}"
            );
            let window: Value =
                serde_json::from_str(invoked["stdout"].as_str().context("I2 stdout missing")?)?;
            let alias = match operation {
                "find_code" => "find",
                "related_code" => "related",
                _ => unreachable!("fixture uses the two agent-code reads"),
            };
            let invoked_alias = session.call(json!({"invoke":{
                "argv":[alias, "--args",args.to_string(),"--output=json"],
                "deadline_ms":15000
            }}))?;
            ensure!(
                invoked_alias["status"] == "invoked" && invoked_alias["exit_code"] == 0,
                "I2 Workbench read failed: {invoked_alias}"
            );
            let window_alias: Value = serde_json::from_str(
                invoked_alias["stdout"]
                    .as_str()
                    .context("I2 Workbench stdout missing")?,
            )?;
            let legacy_body = body(&window)?;
            let alias_body = body(&window_alias)?;
            #[cfg(all(windows, debug_assertions, feature = "test-i4-fixture"))]
            for result in [&legacy_body, &alias_body] {
                let members = result["members"]
                    .as_array()
                    .context("agent members missing")?;
                ensure!(
                    members.iter().all(|member| member["elapsed_ms"] == 0),
                    "agent member clock was not frozen: {members:?}"
                );
            }
            assert_parity(
                "complete Workbench and legacy I2 bodies",
                &legacy_body,
                &alias_body,
            )?;
            let admin = session.admin("search.call", json!({"tools_call":{
                "tool":operation,"arguments":args,"selection":"admin","response_mode":"full","usage_client":"unknown",
            }}))?;
            ensure!(
                admin["result"]["status"] == "tool_result",
                "I3 read failed: {admin}"
            );
            let mcp_result = mcp.call_mcp(id, operation, full.clone())?;
            let open = mcp.pipe(&fixture, operation, &full).await?;
            assert_parity(
                "MCP and pipe open agent-code body",
                &body(&mcp_result["result"])?,
                &body(&open)?,
            )?;
            let mut argv = vec![
                alias.into(),
                "--args".into(),
                args.to_string(),
                "--output=json".into(),
            ];
            for index in &indexes {
                argv.extend(["--index".into(), index.to_string()]);
            }
            let workbench = Ctl::new()
                .arg("--service-runtime-dir")
                .arg(&fixture.control)
                .args(&argv)
                .output()?;
            // Explicit indexes in I2 still use the live window's Project
            // memberships. Standalone CLI and MCP select whole indexes.
            let i2_selected = session.call(json!({"invoke":{"argv":argv,"deadline_ms":15000}}))?;
            assert_eq!(i2_selected["exit_code"], 0, "{i2_selected}");
            let i2_selected: Value =
                serde_json::from_str(i2_selected["stdout"].as_str().context("I2 tool result")?)?;
            assert_parity(
                "complete Workbench I2 bodies with and without explicit index flags",
                &body(&i2_selected)?,
                &body(&window)?,
            )?;
            ensure!(
                workbench.status.success(),
                "Workbench CLI failed: {}",
                String::from_utf8_lossy(&workbench.stderr)
            );
            assert_parity(
                "complete Workbench open CLI and MCP bodies",
                &body(&serde_json::from_slice(&workbench.stdout)?)?,
                &body(&mcp_result["result"])?,
            )?;
            let window_body = body(&window)?;
            let open_body = body(&open)?;
            let mut window = stable(logical_comparison_copy(&window_body)?)?;
            let mut admin = stable(logical_comparison_copy(&body(&admin["result"]["result"])?)?)?;
            // Window and Admin admit the same Project memberships under their
            // own owner-plane identities. Keep every scope/member ID and
            // publication. The authenticated delivery digest was checked by body().
            for value in [&mut window, &mut admin] {
                for member in value["members"].as_array_mut().context("members missing")? {
                    for pointer in [
                        "/result/structuredContent/scope_observation/fingerprint",
                        "/result/structuredContent/scope_observation/selection/owner",
                        "/result/structuredContent/scope_observation/selection/scope_identity",
                    ] {
                        if let Some(field) = member.pointer_mut(pointer) {
                            *field = json!("<owner-plane-identity>");
                        }
                    }
                }
                for pointer in [
                    "/selection/selection/owner",
                    "/selection/selection/scope_identity",
                    "/selection/identity",
                    "/publication_vector/authority",
                    "/delivery_observation/receipt/scope_identity",
                ] {
                    if let Some(field) = value.pointer_mut(pointer) {
                        *field = json!("<owner-plane-identity>");
                    }
                }
            }
            if let Some(difference) = first_difference(&window, &admin, "") {
                anyhow::bail!("I2 and I3 {operation} full native bodies differ at {difference}");
            }
            for result in [&window_body, &open_body] {
                assert_eq!(result["schema"], "airk.combined-read/1");
                assert_eq!(
                    result["partial"], include_unpublished,
                    "unexpected {operation} member dispositions: {}",
                    result["members"],
                );
                assert_eq!(result["agent_evidence"]["operation"], operation);
                let rows = result["ranking"].as_array().context("agent rank missing")?;
                if args["target"] == "wb_trace_entry" {
                    assert_related_fixture_evidence(
                        result,
                        &fixture,
                        args["purpose"]
                            .as_str()
                            .context("fixture purpose missing")?,
                    )?;
                } else {
                    assert_eq!(rows.len(), 2, "{result}");
                    let origins = rows
                        .iter()
                        .map(|rank| {
                            airk_core::combined_reads::materialize_ranked_origin(result, rank)
                        })
                        .collect::<Result<Vec<_>>>()?;
                    for (position, origin) in [0usize, 2].into_iter().zip(origins.iter()) {
                        assert_eq!(origin.index_id, fixture.indexes[position]);
                        assert_eq!(
                            origin.source_root_id,
                            SourceRootId::from_identity(Incarnation::from_bytes(
                                [50 + position as u8; 16]
                            ))
                        );
                        assert_eq!(origin.source_relative_path, "api/probe.rs");
                    }
                    assert_ne!(origins[0].publication.token, origins[1].publication.token);
                }
                assert_eq!(
                    result["agent_evidence"]["continuation"]["state"],
                    if include_unpublished {
                        "unavailable"
                    } else {
                        "complete"
                    },
                );
                if include_unpublished {
                    assert_eq!(
                        result["agent_evidence"]["members"][1]["coverage"],
                        "unavailable"
                    );
                    assert_eq!(
                        result["members"][1]["result"]["error"]["code"],
                        "index_unavailable"
                    );
                }
            }
        }
    }
    Ok(())
}

fn assert_related_fixture_evidence(result: &Value, fixture: &Fixture, purpose: &str) -> Result<()> {
    let ranked = result["ranking"].as_array().context("agent rank missing")?;
    let origins = ranked
        .iter()
        .map(|row| airk_core::combined_reads::materialize_ranked_origin(result, row))
        .collect::<Result<Vec<_>>>()?;
    let members = result["members"]
        .as_array()
        .context("combined members missing")?;
    for position in [0usize, 2] {
        let index = fixture.indexes[position];
        let member = members
            .iter()
            .find(|member| member["index_id"] == json!(index))
            .context("published trace member missing")?;
        let reply = member_body(result, member)?;
        assert_eq!(reply["purpose"], purpose);
        assert_eq!(reply["target"]["name"], "wb_trace_entry");
        assert_eq!(reply["more"], 0, "{reply}");
        assert_eq!(reply["dropped"], 0, "{reply}");
        assert!(reply["limit_reached"].is_null(), "{reply}");
        let locations = reply["locations"]
            .as_array()
            .context("related locations missing")?;
        let member_origins = origins.iter().filter(|origin| origin.index_id == index);
        assert_eq!(member_origins.clone().count(), locations.len());
        for origin in member_origins {
            assert_eq!(
                origin.source_root_id,
                SourceRootId::from_identity(Incarnation::from_bytes([50 + position as u8; 16]))
            );
            assert_eq!(reply["revision"], json!(origin.publication.token));
            assert!(matches!(
                origin.source_relative_path.as_str(),
                "api/trace.rs" | "api/trace_alternate.rs"
            ));
        }
        if purpose == "trace" {
            assert_eq!(locations.len(), 2, "{reply}");
            for (location, (name, line, reason)) in locations.iter().zip([
                (
                    "wb_trace_entry",
                    1,
                    "step 1: wb_trace_entry calls wb_trace_leaf",
                ),
                ("wb_trace_leaf", 2, "step 2: wb_trace_leaf"),
            ]) {
                assert_eq!(location["name"], name);
                assert_eq!(location["role"], "step");
                assert_eq!(location["basis"], "fact");
                assert_eq!(location["path"], "api/trace.rs");
                assert_eq!(location["range"], json!({"start":line,"end":line}));
                assert_eq!(location["why"], reason);
            }
        } else {
            let mut candidates = locations
                .iter()
                .filter(|location| location["basis"] == "candidate")
                .map(|location| {
                    assert_eq!(location["name"], "wb_trace_ambiguous");
                    assert_eq!(location["role"], "callee");
                    location["path"].as_str().context("candidate path missing")
                })
                .collect::<Result<Vec<_>>>()?;
            candidates.sort_unstable();
            assert_eq!(candidates, ["api/trace.rs", "api/trace_alternate.rs"]);
        }
    }
    Ok(())
}

/// Isolated fresh installation: the empty-registry Genesis has no predecessor.
fn settle_genesis(control: &Path, installer: Sha256Digest) -> Result<()> {
    use airk_store::service::{
        ServiceLease,
        registry::catalog::genesis::{
            CatalogGenesis,
            activation::{
                AuthorityV1CandidateObservation, AuthorityV1NativeQualification,
                AuthorityV1ReadinessProducer,
            },
        },
    };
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
    let mut genesis = CatalogGenesis::begin(
        ServiceLease::acquire(control)?,
        installer,
        Incarnation::from_bytes([111; 16]),
    )?;
    genesis.backup()?;
    genesis.migrate()?;
    genesis.promote_authority_v1()?;
    genesis
        .record_authority_v1_readiness(Incarnation::from_bytes([112; 16]), &FreshInstallation)?;
    genesis.settle_authority_v1()?;
    Ok(())
}

struct RuntimeTopology {
    dedicated_is_indexed: bool,
    count: usize,
    helper: bool,
    removed_last_parent: Option<bool>,
    shared: bool,
    same_source_aliases: bool,
    agent_code: bool,
}

impl Fixture {
    fn new(dedicated_is_indexed: bool) -> Result<Self> {
        Self::with_indexes(dedicated_is_indexed, 3)
    }

    fn with_indexes(dedicated_is_indexed: bool, count: usize) -> Result<Self> {
        Self::with_runtime(dedicated_is_indexed, count, false)
    }

    #[cfg(feature = "local-inference")]
    fn with_inference() -> Result<Self> {
        Self::with_runtime(true, 3, true)
    }

    fn with_runtime(dedicated_is_indexed: bool, count: usize, helper: bool) -> Result<Self> {
        Self::with_runtime_layout(dedicated_is_indexed, count, helper, None)
    }
    fn with_runtime_layout(
        dedicated_is_indexed: bool,
        count: usize,
        helper: bool,
        removed_last_parent: Option<bool>,
    ) -> Result<Self> {
        Self::with_runtime_topology(
            dedicated_is_indexed,
            count,
            helper,
            removed_last_parent,
            false,
            false,
            false,
        )
    }
    fn with_shared_runtime() -> Result<Self> {
        Self::with_runtime_topology(true, 3, false, None, true, false, false)
    }
    fn with_runtime_topology(
        dedicated_is_indexed: bool,
        count: usize,
        helper: bool,
        removed_last_parent: Option<bool>,
        shared: bool,
        same_source_aliases: bool,
        agent_code: bool,
    ) -> Result<Self> {
        Self::prepare_topology(
            RuntimeTopology {
                dedicated_is_indexed,
                count,
                helper,
                removed_last_parent,
                shared,
                same_source_aliases,
                agent_code,
            },
            None,
        )
    }

    fn with_agent_code(dedicated_is_indexed: bool, agent_code: bool) -> Result<Self> {
        Self::prepare_topology(
            RuntimeTopology {
                dedicated_is_indexed,
                count: 3,
                helper: false,
                removed_last_parent: None,
                shared: false,
                same_source_aliases: false,
                agent_code,
            },
            None,
        )
    }

    fn prepare_topology(
        topology: RuntimeTopology,
        installed: Option<(&Path, &Path)>,
    ) -> Result<Self> {
        Self::prepare_review_topology(topology, installed, false)
    }

    fn prepare_review_topology(
        topology: RuntimeTopology,
        installed: Option<(&Path, &Path)>,
        real_turn_source: bool,
    ) -> Result<Self> {
        let RuntimeTopology {
            dedicated_is_indexed,
            count,
            helper,
            removed_last_parent,
            shared,
            same_source_aliases,
            agent_code,
        } = topology;
        ensure!(
            (3..=32).contains(&count),
            "fixture index count outside bound"
        );
        let owner = source_fixture_owner()?;
        let base = owner.path().canonicalize()?;
        let (candidate, control) = match installed {
            Some((image, control)) => (image.to_path_buf(), control.to_path_buf()),
            None => (fixture_candidate(&base, helper)?, base.join("control")),
        };
        #[cfg(all(windows, debug_assertions, feature = "test-i4-fixture"))]
        let isolated_i4 = if installed.is_none() {
            let client = common::i4_fixture::isolated_client(std::env::var_os(
                "AIRK_ISOLATED_FIXTURE_CLIENT",
            ))?;
            let fixture =
                common::i4_fixture::I4Fixture::prepare_with_service(&base, &candidate, &client)?;
            if helper {
                let payload = airk_cli::runtime_pair::payload_root(&candidate)?;
                let metadata = fs::read(payload.join("airk-runtime.json"))?;
                ensure!(
                    metadata.len() <= 4096,
                    "fixture runtime metadata exceeds its bound"
                );
                airk_ipc::private_record::write_private(
                    &fixture.root.join("program"),
                    "airk-runtime.json",
                    &metadata,
                    4096,
                    false,
                )?;
            }
            Some(fixture)
        } else {
            None
        };
        #[cfg(all(windows, debug_assertions, feature = "test-i4-fixture"))]
        let (candidate, control) = match &isolated_i4 {
            Some(installation) => (installation.airk.clone(), installation.control.clone()),
            None => (candidate, control),
        };
        airk_cli::local_ipc::prepare_root(&control)?;
        Self::seed_review_catalog(
            FixtureSeed {
                owner,
                candidate,
                control,
                #[cfg(all(windows, debug_assertions, feature = "test-i4-fixture"))]
                evidence_sources: installed.is_some(),
                #[cfg(all(windows, debug_assertions, feature = "test-i4-fixture"))]
                isolated_i4,
            },
            FixtureTopology {
                dedicated_is_indexed,
                count,
                removed_last_parent,
                shared,
                same_source_aliases,
                agent_code,
                whole_first_project: false,
            },
            real_turn_source,
        )
    }

    #[cfg(all(windows, debug_assertions, feature = "test-i4-fixture"))]
    fn seed_catalog(seed: FixtureSeed, topology: FixtureTopology) -> Result<Self> {
        Self::seed_review_catalog(seed, topology, false)
    }

    fn seed_review_catalog(
        seed: FixtureSeed,
        topology: FixtureTopology,
        real_turn_source: bool,
    ) -> Result<Self> {
        let FixtureSeed {
            owner,
            candidate,
            control,
            #[cfg(all(windows, debug_assertions, feature = "test-i4-fixture"))]
            evidence_sources,
            #[cfg(all(windows, debug_assertions, feature = "test-i4-fixture"))]
            isolated_i4,
        } = seed;
        let FixtureTopology {
            dedicated_is_indexed,
            count,
            removed_last_parent,
            shared,
            same_source_aliases,
            agent_code,
            whole_first_project,
        } = topology;
        let base = owner.path().canonicalize()?;
        let namespace = Incarnation::from_bytes([110; 16]);
        drop(ServiceRegistry::open(&control, namespace)?);
        // Empty authority-1 catalog through the real owned Genesis adapter.
        // Projects, indexes and memberships below are physical-format fixtures.
        settle_genesis(
            &control,
            airk_cli::runtime_pair::engine_identity_at(&candidate)?,
        )?;

        let projects = (0..3)
            .map(|n| QueryProjectId::from_identity(Incarnation::from_bytes([20 + n; 16])))
            .collect::<Vec<_>>();
        let indexes = (0..count)
            .map(|n| IndexId::from_identity(Incarnation::from_bytes([40 + n as u8; 16])))
            .collect::<Vec<_>>();
        let sources = (0..count)
            .map(|n| SourceRootId::from_identity(Incarnation::from_bytes([50 + n as u8; 16])))
            .collect::<Vec<_>>();
        let mut registrations = Vec::new();
        for n in 0..count {
            let nested = n + 1 == count && removed_last_parent.is_some();
            let parent = if agent_code && n == 2 {
                base.join("source0")
            } else if nested {
                let parent = base.join("removed-parent");
                fs::create_dir(&parent)?;
                parent
            } else {
                base.clone()
            };
            let source = parent.join(format!("source{n}"));
            let data = if shared {
                base.join("shared-data")
            } else if nested && removed_last_parent == Some(true) {
                parent.join(format!("data{n}"))
            } else {
                base.join(format!("data{n}"))
            };
            fs::create_dir(&source)?;
            if shared {
                fs::create_dir_all(&data)?;
            } else {
                fs::create_dir(&data)?;
            }
            if real_turn_source && n == 2 {
                fs::write(source.join("gate.txt"), "The gate color is amber.\n")?;
                fs::write(
                    source.join("reference.txt"),
                    "This file must stay unchanged.\n",
                )?;
            } else {
                for directory in ["api", "impl", "private", "api-other"] {
                    fs::create_dir(source.join(directory))?;
                    fs::write(
                        source.join(directory).join("policy.md"),
                        format!("# boundaryneedle {n} {directory}\nOriginal isolated source.\n"),
                    )?;
                }
                if agent_code && n != 1 {
                    let text = if n == 0 {
                        "pub fn wb_probe() -> i32 { 10 }\n"
                    } else {
                        "// Nested definition.\npub fn wb_probe() -> i32 { 20 }\n"
                    };
                    fs::write(source.join("api/probe.rs"), text)?;
                    fs::write(
                        source.join("api/trace.rs"),
                        "pub fn wb_trace_entry() -> i32 { wb_trace_ambiguous() + wb_trace_leaf() }\npub fn wb_trace_leaf() -> i32 { 10 }\npub fn wb_trace_ambiguous() -> i32 { 20 }\n",
                    )?;
                    fs::write(
                        source.join("api/trace_alternate.rs"),
                        "pub fn wb_trace_ambiguous() -> i32 { 30 }\n",
                    )?;
                    if n == 0 {
                        for component in [
                            "component_for_api_configuration_and_repository_sources",
                            "component_for_index_publication_and_repository_sources",
                            "component_for_transport_admission_and_repository_sources",
                            "component_for_workbench_navigation_and_repository_sources",
                        ] {
                            let directory = source.join(component);
                            fs::create_dir(&directory)?;
                            fs::write(directory.join("main.rs"), "fn main() {}\n")?;
                        }
                    }
                }
            }
            airk_store::service::data_scope::bind(&data, &control, namespace)?;
            let collection = format!("combined{n}");
            #[cfg(all(windows, debug_assertions, feature = "test-i4-fixture"))]
            if evidence_sources && !(real_turn_source && n == 2) {
                match n {
                    0 => {
                        combined_reads::management_evidence::write_documents_and_citations(&source)?
                    }
                    2 => combined_reads::management_evidence::write_relationship_target(&source)?,
                    _ => {}
                }
            }
            let kernel = airk_kernel::Kernel::open_service_collection(
                &source,
                Some(data.clone()),
                &collection,
            )?;
            kernel.configure_vectors(false)?;
            if n != 1 || dedicated_is_indexed {
                kernel.index()?;
            }
            registrations.push(airk_kernel::service_projects::registration(
                &source,
                &data,
                &collection,
            )?);
        }
        let sql = Connection::open(control.join("service-1.4.sqlite3"))?;
        let tx = sql.unchecked_transaction()?;
        for (n, registration) in registrations.iter().enumerate() {
            tx.execute(
                "INSERT INTO projects(binding,payload,epoch,paused,registered) VALUES(?1,?2,1,1,1)",
                params![
                    registration.binding.to_string(),
                    serde_json::to_vec(registration)?
                ],
            )?;
            tx.execute("INSERT INTO index_definitions VALUES(?1,?2,?2,?3,?4,'collections-1.4',?5,?5,1,1,0,NULL,0,'complete')",params![indexes[n].to_string(),registration.binding.to_string(),registration.root,registration.data_root,registration.collection])?;
            tx.execute(
                "INSERT INTO index_sources VALUES(?1,?2,?3,1,1)",
                params![
                    sources[n].to_string(),
                    indexes[n].to_string(),
                    registration.root
                ],
            )?;
        }
        for (n, project) in projects.iter().enumerate() {
            tx.execute(
                "INSERT INTO query_projects VALUES(?1,?2,1,1,1)",
                params![project.to_string(), format!("Fictional Project {n}")],
            )?;
        }
        let mut memberships = vec![(0, 0, "api"), (1, 0, "impl"), (0, 1, "api"), (2, 2, "")];
        memberships.extend((3..count).map(|index| (0, index, "api")));
        for (project, index, prefix) in memberships {
            let prefix = match (whole_first_project, same_source_aliases, project, index) {
                (true, _, 0, _) => "",
                (_, true, 1, 0) => "api",
                _ => prefix,
            };
            tx.execute(
                "INSERT INTO project_index_memberships VALUES(?1,?2,1)",
                params![projects[project].to_string(), indexes[index].to_string()],
            )?;
            tx.execute(
                "INSERT INTO project_index_scopes VALUES(?1,?2,?3,'subtree',?4)",
                params![
                    projects[project].to_string(),
                    indexes[index].to_string(),
                    sources[index].to_string(),
                    prefix
                ],
            )?;
        }
        tx.commit()?;
        drop(sql);
        let registry = ServiceRegistry::open_saved(&control)?;
        registry.catalog_state()?.context("catalog missing")?;
        let session = SessionScope {
            project_ids: projects[..2].to_vec(),
            index_ids: None,
        };
        Ok(Self {
            owner,
            candidate,
            control,
            #[cfg(all(windows, debug_assertions, feature = "test-i4-fixture"))]
            isolated_i4,
            session,
            cli_window: std::sync::Mutex::new(None),
            registrations,
            indexes,
            projects,
        })
    }

    async fn start(&self) -> Result<OwnedProcess> {
        self.start_with_env(&[]).await
    }

    fn discovery(&self) -> FixtureDiscovery {
        #[cfg(all(windows, debug_assertions, feature = "test-i4-fixture"))]
        if let Some(installation) = &self.isolated_i4 {
            return std::sync::Arc::new(installation.discovery());
        }
        std::sync::Arc::new(|| airkctl::install::Discovery::NotFound)
    }

    #[cfg(windows)]
    fn launch_root(&self) -> Result<&Path> {
        #[cfg(all(debug_assertions, feature = "test-i4-fixture"))]
        {
            self.isolated_i4
                .as_ref()
                .map(|installation| installation.root.as_path())
                .context("combined HTTP service requires an isolated I4 installation")
        }
        #[cfg(not(all(debug_assertions, feature = "test-i4-fixture")))]
        anyhow::bail!("combined HTTP service requires a debug test-i4-fixture build")
    }

    /// `start` with extra environment for the service process only (the
    /// test-support Answer job gate).
    async fn start_with_env(&self, env: &[(&str, String)]) -> Result<OwnedProcess> {
        let readers = if self.registrations.len() == 3 { 3 } else { 0 };
        self.start_with_resources(env, readers).await
    }

    async fn start_with_resources(
        &self,
        env: &[(&str, String)],
        readers: usize,
    ) -> Result<OwnedProcess> {
        #[cfg(windows)]
        let fixture_root = self.launch_root()?;
        let log = self.owner.path().join("service.log");
        let mut command = Command::new(&self.candidate);
        command.env_remove("AIRK_TEST_SPLIT_ACK_FIXTURE");
        for (key, value) in env {
            command.env(key, value);
        }
        common::reviewed::git_environment(&mut command, self.owner.path());
        // The private foreground service role (split Phase 4; was `airk serve`).
        command
            .args(["__airk_role", "service-foreground", "--runtime-dir"])
            .arg(&self.control);
        #[cfg(windows)]
        command.arg("--fixture-i4-root").arg(fixture_root);
        command
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::from(fs::File::create(&log)?));
        // This enclosing fixture job contains the service, source watcher,
        // in-process inference provider and all 32 admitted resident workers. Each native
        // owner retains its own unchanged admission and descendant limits.
        let address = airk_cli::local_ipc::endpoint(&self.control, "control")?;
        let mut changes = combined_reads::fixture_changes::FixtureChanges::watch(&self.control)?;
        #[cfg(unix)]
        changes.include_socket_directory(Path::new(&address))?;
        let mut service = OwnedProcess::start_with_process_limit(command, 32 + 3)?;
        let started = Instant::now();
        let deadline = started + Duration::from_secs(20);
        let mut last_wake = "initial";
        loop {
            let response = crate::common::registry::request_until(
                &self.control,
                None,
                ControlMethod::RequestEpoch,
                deadline.into(),
            )
            .await;
            if matches!(response, Ok(ControlResponse::RequestEpoch { .. })) {
                common::diagnostic(&format!(
                    "combined readiness observed after {} ms on {last_wake}; {}",
                    started.elapsed().as_millis(),
                    common::service_diagnostic_tail(&log)
                ));
                if readers > 0 {
                    // Cover the startup inference reservation, query working
                    // space, and the test's required residents.
                    const FIXTURE_MEMORY_BYTES: u64 = 10 << 30;
                    let response = crate::common::registry::request(
                        &self.control,
                        ControlMethod::ConfigureResources {
                            configuration: airk_core::service_resources::ResourceConfiguration {
                                memory_bytes: Some(FIXTURE_MEMORY_BYTES),
                                ..Default::default()
                            },
                        },
                    )
                    .await?;
                    let ControlResponse::Resources {
                        observation,
                        configuration_error,
                        ..
                    } = response
                    else {
                        anyhow::bail!(
                            "fixture resource configuration refused: {}",
                            serde_json::to_string(&response)?
                        );
                    };
                    ensure!(
                        !configuration_error
                            && observation.configuration.memory_bytes == Some(FIXTURE_MEMORY_BYTES)
                            && observation.resident_limit >= readers,
                        "fixture lacks capacity for {readers} readers: {}",
                        serde_json::to_string(&observation)?
                    );
                    fs::write(
                        self.owner.path().join("resources.json"),
                        serde_json::to_vec(&observation)?,
                    )?;
                }
                // The resource change above restarts the scorer warm-up, so
                // wait for it last.
                common::scorer_settled(&self.control).await?;
                return Ok(service);
            }
            ensure!(
                service.child.try_wait()?.is_none(),
                "service exited: {}",
                common::service_diagnostic_tail(&log)
            );
            let notified = changes.startup_step(deadline).await.with_context(|| {
                let observation = match &response {
                    Ok(reply) => serde_json::to_string(reply).unwrap_or_else(|e| e.to_string()),
                    Err(error) => format!("{error:#}"),
                };
                let native = airk_host::service_logs::recent(&self.control, 16).map(|page| {
                    page.records
                        .into_iter()
                        .map(|record| (record.kind, record.code))
                        .collect::<Vec<_>>()
                });
                format!(
                    "service startup failed after {} ms at {address} after {last_wake}: {observation}; native log={native:?}; stderr={}",
                    started.elapsed().as_millis(),
                    common::service_diagnostic_tail(&log)
                )
            })?;
            last_wake = if notified {
                "filesystem event"
            } else {
                "fallback check"
            };
        }
    }

    /// The Indexes a window over `scope` selects: its explicit subset, else
    /// every Index its Projects hold in the current catalog.
    async fn scope_indexes(&self, scope: &SessionScope) -> Result<Vec<IndexId>> {
        match &scope.index_ids {
            Some(ids) => Ok(ids.clone()),
            None => self.member_indexes(&scope.project_ids).await,
        }
    }

    /// A fresh window over `scope` (W1/W4 at the current catalog revision).
    async fn window_for(&self, scope: &SessionScope) -> Result<pipe::Window> {
        let index_ids = self.scope_indexes(scope).await?;
        pipe::open_window(
            &self.control,
            "combined fixture session",
            index_ids,
            scope.project_ids.clone(),
        )
        .await
    }

    /// The Indexes `projects` hold in the service's current catalog, in
    /// fixture order, read through the canonical catalog pages.
    async fn member_indexes(&self, projects: &[QueryProjectId]) -> Result<Vec<IndexId>> {
        use airk_core::catalog_management::{CatalogItem, CatalogKind, CatalogPageRequest};
        let mut held = std::collections::BTreeSet::new();
        for project in projects {
            let mut after = None;
            loop {
                let request = CatalogPageRequest {
                    kind: CatalogKind::Memberships,
                    index_id: None,
                    project_id: Some(*project),
                    after: after.take(),
                    expected_catalog_revision: None,
                    limit: 32,
                    max_bytes: 48 * 1024,
                };
                request.validate()?;
                let response = crate::common::registry::request(
                    &self.control,
                    ControlMethod::CatalogPage { request },
                )
                .await?;
                let ControlResponse::CatalogPage { page, .. } = response else {
                    anyhow::bail!(
                        "membership page refused: {}",
                        serde_json::to_string(&response)?
                    );
                };
                for item in page.items {
                    let CatalogItem::Membership(membership) = item else {
                        anyhow::bail!("membership page returned another kind");
                    };
                    ensure!(
                        membership.project_id == *project,
                        "membership page crossed its Project"
                    );
                    held.insert(membership.index_id);
                }
                match page.continuation {
                    Some(next) => after = Some(next),
                    None => break,
                }
            }
        }
        let ordered: Vec<IndexId> = self
            .indexes
            .iter()
            .filter(|id| held.contains(id))
            .copied()
            .collect();
        ensure!(
            ordered.len() == held.len(),
            "catalog membership names an Index outside the fixture"
        );
        Ok(ordered)
    }

    /// The in-process reader of `scope`: pipe reads under a window over its
    /// atoms. The fixture's current session shares the CLI's window, so the
    /// native and CLI reads of one session report one selection observation,
    /// as the catalog session's single grant did.
    async fn resolve(
        &self,
        scope: &SessionScope,
    ) -> Result<std::sync::Arc<dyn airk_mcp::remote::RemoteTools>> {
        let window = if *scope == self.session {
            self.session_window().await?
        } else {
            self.window_for(scope).await?
        };
        Ok(std::sync::Arc::new(SessionReads {
            defaults: session_defaults(scope, &window),
            inner: pipe::PipeTools::window(&self.control, window),
        }))
    }

    /// The window the CLI session route reads through: the cached one while
    /// the service still knows it and the session and the Indexes it selects
    /// are unchanged (renewed and granted again at the current revision; a
    /// refused grant keeps the previous one), else a new one.
    async fn session_window(&self) -> Result<pipe::Window> {
        let cached = self.cli_window.lock().unwrap().clone();
        let indexes = self.scope_indexes(&self.session).await?;
        if let Some((scope, mut window)) = cached
            && scope == self.session
            && window.selection.index_ids == indexes
            && pipe::renew_if_known(&self.control, &window).await?
        {
            if let Err(error) = pipe::regrant(&self.control, &mut window).await {
                eprintln!("fixture CLI window keeps its previous grant: {error:#}");
            }
            *self.cli_window.lock().unwrap() = Some((scope, window.clone()));
            return Ok(window);
        }
        let window = self.window_for(&self.session).await?;
        *self.cli_window.lock().unwrap() = Some((self.session.clone(), window.clone()));
        Ok(window)
    }

    fn session_arguments(&self, window: &pipe::Window, arguments: &Value) -> Value {
        let mut arguments = arguments.clone();
        if let (Some(defaults), Some(fields)) = (
            session_defaults(&self.session, window),
            arguments.as_object_mut(),
        ) {
            with_session_defaults(fields, &defaults);
        }
        arguments
    }

    async fn cli(&self, tool: &str, arguments: &Value) -> Result<Value> {
        let window = self.session_window().await?;
        let args = self.session_arguments(&window, arguments);
        self.cli_on_window(window, tool, &args).await
    }

    /// Resolve the current session once per comparison. Both M3 and the CLI
    /// use that exact Window lease and the same arguments, even if a previous
    /// case used a Window that has since expired.
    async fn session_read_pair(&self, tool: &str, arguments: &Value) -> Result<(Value, Value)> {
        let window = self.session_window().await?;
        let args = self.session_arguments(&window, arguments);
        pipe::while_owned(&self.control, &window, async {
            let native = pipe_read(self, window.tool_selection(), tool, &args)
                .await?
                .map_err(|failure| anyhow::anyhow!("{tool} native M3 Window refused: {failure}"))?;
            let cli = self.cli_on_window(window.clone(), tool, &args).await?;
            Ok((native, cli))
        })
        .await
    }

    async fn cli_on_window(
        &self,
        window: pipe::Window,
        tool: &str,
        arguments: &Value,
    ) -> Result<Value> {
        let mut command = Ctl::new();
        command
            .window(window)
            .arg("--service-runtime-dir")
            .arg(&self.control)
            .args(["tools", "call", tool, "--args"])
            .arg(arguments.to_string());
        let output =
            tokio::task::spawn_blocking(move || read_retry::output(&mut command)).await??;
        ensure!(
            output.status.success() || output.status.code() == Some(1),
            "client process failed: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        serde_json::from_slice(&output.stdout).with_context(|| {
            format!(
                "CLI did not return an envelope: {}",
                String::from_utf8_lossy(&output.stderr)
            )
        })
    }

    fn assert_sources_unchanged(&self) -> Result<()> {
        for (n, registration) in self.registrations.iter().enumerate() {
            for directory in ["api", "impl", "private", "api-other"] {
                let path = Path::new(&registration.root)
                    .join(directory)
                    .join("policy.md");
                assert_eq!(
                    fs::read_to_string(path)?,
                    format!("# boundaryneedle {n} {directory}\nOriginal isolated source.\n")
                );
            }
        }
        Ok(())
    }

    async fn cli_search(&self) -> Result<Value> {
        let mut command = Ctl::new();
        command
            .window(self.session_window().await?)
            .arg("--service-runtime-dir")
            .arg(&self.control)
            .args([
                "--output",
                "json",
                "search",
                "boundaryneedle",
                "--mode",
                "lexical",
                "--limit",
                "12",
                "--max-bytes",
                "8192",
                "--verification",
                "off",
            ])
            .env("AIRK_MCP_RESPONSE_MODE", "full");
        let output =
            tokio::task::spawn_blocking(move || read_retry::output(&mut command)).await??;
        ensure!(
            output.status.success(),
            "convenience search failed: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        serde_json::from_slice(&output.stdout).with_context(|| {
            let stdout = String::from_utf8_lossy(&output.stdout);
            let stderr = String::from_utf8_lossy(&output.stderr);
            format!(
                "convenience search omitted its JSON result (stdout {:?}, stderr {:?})",
                stdout.chars().take(256).collect::<String>(),
                stderr.chars().take(256).collect::<String>()
            )
        })
    }

    #[cfg(feature = "local-inference")]
    async fn native_cli(&self, index: usize, arguments: Vec<String>) -> Result<Value> {
        let mut command = Ctl::new();
        command
            .with_fixture_discovery(self.discovery())
            .arg("--service-runtime-dir")
            .arg(&self.control)
            .arg("--service-project")
            .arg(self.registrations[index].binding.to_string())
            .args(arguments)
            .env("AIRK_MCP_RESPONSE_MODE", "full");
        // Mutations run once with the actual staged producer's native identity.
        // Transport uncertainty never creates or replays a request key.
        let output = tokio::task::spawn_blocking(move || {
            read_retry::once_until(&command, Instant::now() + Duration::from_secs(120))
        })
        .await??;
        ensure!(
            output.status.success(),
            "owned native administration failed: {}",
            String::from_utf8_lossy(&output.stderr)
                .chars()
                .take(512)
                .collect::<String>()
        );
        serde_json::from_slice(&output.stdout).context("native administration omitted its receipt")
    }
}

fn body(envelope: &Value) -> Result<Value> {
    body_with_budgets(
        envelope,
        airk_core::MAX_RESPONSE_BYTES,
        3 * airk_core::MAX_RESPONSE_BYTES + 4096,
    )
}

/// Plans own their declared output allocation; ordinary native read bodies
/// continue to use body()'s unchanged 64 KiB contract.
fn parse_body(envelope: &Value, declared_output_bytes: usize) -> Result<Value> {
    ensure!((1024..=524288).contains(&declared_output_bytes));
    let transport_budget = (3 * declared_output_bytes + 4096).min(1024 * 1024 - 2048);
    let value = body_with_budgets(envelope, declared_output_bytes, transport_budget)?;
    ensure!(
        value["plan"]["output"]["max_bytes"] == json!(declared_output_bytes),
        "parse reply changed the declared output allocation"
    );
    Ok(value)
}

/// The parity adapter must use the operation's original allocation. Plans
/// already have a larger native output contract; applying an ordinary read
/// frame here rejects a valid complete native reply before its plan check.
fn tool_body(envelope: &Value, tool: &str, arguments: &Value) -> Result<Value> {
    if !matches!(tool, "parse" | "airk_parse") {
        return body(envelope);
    }
    // Decode through the same native MCP/Core request owners rather than
    // reading an allowance from the response or mirroring its defaults.
    let public: airk_mcp::ParseArgs = serde_json::from_value(arguments.clone())?;
    let request = airk_core::workbench::decode_request(serde_json::to_value(public)?)?;
    let output = request
        .output
        .or_else(|| request.plan.map(|plan| plan.output))
        .unwrap_or_default();
    parse_body(envelope, output.max_bytes)
}

#[test]
fn parity_plan_budget_preserves_native_precedence_and_refuses_ordinary_read_overflow() -> Result<()>
{
    let request = json!({"schema":"airk.parse.request/1","mode":"execute","verification":"off",
        "response_mode":"full", "plan":{"steps":[{"id":"one","tool":"capabilities","args":{}}],
            "output":{"view":"raw","max_bytes":262144}},
        "output":{"view":"raw","max_bytes":131072}});
    let value = json!({"schema":"airk.workbench.result/1","plan":{"output":{"max_bytes":131072}},
        "payload":"x".repeat(125000)});
    let envelope = airk_mcp::unified::success(value.clone());
    let original = envelope.clone();
    // Literal old read framing refuses this complete plan. The native declared
    // 128-KiB canonical allocation and its existing transport wrapper accept it.
    assert!(serde_json::to_vec(&envelope)?.len() > 200704);
    assert!(serde_json::to_vec(&value)?.len() < 131072);
    assert_eq!(tool_body(&envelope, "parse", &request)?, value);
    assert_eq!(tool_body(&envelope, "airk_parse", &request)?, value);
    assert_eq!(envelope, original);
    assert!(tool_body(&envelope, "capabilities", &request).is_err());
    let mut narrower = request.clone();
    narrower["output"]["max_bytes"] = 65536.into();
    let mut narrow_value = value.clone();
    narrow_value["plan"]["output"]["max_bytes"] = 65536.into();
    assert!(
        tool_body(
            &airk_mcp::unified::success(narrow_value),
            "parse",
            &narrower
        )
        .is_err()
    );
    let mut wrong_reply = value.clone();
    wrong_reply["plan"]["output"]["max_bytes"] = 262144.into();
    assert!(tool_body(&airk_mcp::unified::success(wrong_reply), "parse", &request).is_err());
    let default_request =
        json!({"schema":"airk.parse.request/1","mode":"prepare","text":"/capabilities"});
    let mut default_value = value;
    default_value["plan"]["output"]["max_bytes"] = 262144.into();
    assert_eq!(
        tool_body(
            &airk_mcp::unified::success(default_value.clone()),
            "parse",
            &default_request
        )?,
        default_value
    );
    Ok(())
}

fn body_with_budgets(
    envelope: &Value,
    body_budget: usize,
    transport_budget: usize,
) -> Result<Value> {
    // Check the exact received representation before resolving any metadata
    // references. Expanded logical copies have a separate materialization bound.
    let wrapped = envelope.get("structuredContent").is_some()
        || envelope.pointer("/content/0/type").and_then(Value::as_str) == Some("text");
    // Public MCP/CLI replies carry both text and structured copies. Native
    // canonical data retains its owning allocation; their explicit public
    // wrapper is bounded separately by the supplied framing allowance.
    let maximum = if wrapped {
        transport_budget
    } else {
        body_budget
    };
    airk_core::index_catalog::encoded_size(envelope, maximum).with_context(||{
        let bytes=airk_core::index_catalog::encoded_size(envelope,usize::MAX).ok();
        let text_bytes=envelope.pointer("/content/0/text").and_then(Value::as_str).map(str::len);
        format!("received result exceeds {maximum}-byte frame bound: canonical_bytes={bytes:?},content_text_bytes={text_bytes:?},has_structured_content={}; raw reply: {}",
            envelope.get("structuredContent").is_some(),save_replies("raw frame bound",envelope).map(|path|path.display().to_string()).unwrap_or_else(|error|format!("diagnostic unavailable: {error}")))
    })?;
    let value = if let Some(value) = envelope.get("structuredContent") {
        value.clone()
    } else if let Some(text) = envelope["content"][0]["text"].as_str() {
        serde_json::from_str(text)?
    } else {
        envelope.clone()
    };
    airk_core::index_catalog::encoded_size(&value, body_budget)
        .context("unwrapped canonical body exceeds its explicit owning budget")?;
    if value["schema"] == "airk.combined-read/1" || value.get("delivery_observation").is_some() {
        let delivery = value
            .get("delivery_observation")
            .context("native combined delivery proof missing")?;
        ensure!(
            delivery["digest_basis"] == "canonical_body_without_delivery_observation",
            "unexpected delivery digest basis"
        );
        let receipt: airk_core::service::CombinedDeliveryReceipt =
            serde_json::from_value(delivery["receipt"].clone())?;
        ensure!(receipt.schema == 1, "unknown delivery receipt schema");
        let mut digest_body = value.clone();
        let fields = digest_body
            .as_object_mut()
            .context("delivery body must be an object")?;
        fields.remove("delivery_observation");
        // U110 (contracts §2.11): an open read adds `read_scope` (how its scope
        // was chosen) to the delivered result after the native delivery
        // digest is taken. It is outside that proof; every native field
        // stays covered, and `read_scope` itself stays in every comparison.
        if fields
            .get("read_scope")
            .is_some_and(|scope| scope.get("source").is_some_and(Value::is_string))
        {
            fields.remove("read_scope");
        }
        let digest = framed_digest(
            b"airk/combined-delivery-result/1",
            &[&serde_json::to_vec(&digest_body)?],
        );
        ensure!(
            receipt.result_digest == digest,
            "delivery digest does not cover the complete native result"
        );
        if value["schema"] == "airk.combined-read/1" {
            ensure!(
                value["publication_vector"]["authority"] == json!(receipt.scope_identity),
                "delivery proof lost its scoped publication identity"
            );
            let members = value["members"]
                .as_array()
                .context("combined member allocations missing")?;
            ensure!(
                value.get("context").is_none(),
                "retired context allocation in an ordinary read"
            );
            let deadline = members
                .iter()
                .try_fold(0u64, |total, member| -> Result<u64> {
                    let part = member["allocation"]["deadline_ms"]
                        .as_u64()
                        .context("combined deadline allocation missing")?;
                    total
                        .checked_add(part)
                        .context("combined deadline allocation overflow")
                })?;
            ensure!(
                deadline <= 120_000,
                "allocated member deadlines exceeded the 120000 ms request deadline ceiling"
            );
        }
    }
    Ok(value)
}

fn member_body(combined: &Value, member: &Value) -> Result<Value> {
    let index: IndexId = serde_json::from_value(member["index_id"].clone())?;
    let value = airk_core::combined_reads::shared_values::materialize_combined_member_result(
        combined, index,
    )
    .with_context(|| format!("materialize native member {index}"))?;
    body(&value).with_context(|| format!("inspect expanded native member {index}"))
}

fn logical_comparison_copy(raw: &Value) -> Result<Value> {
    if raw["schema"] != "airk.combined-read/1" {
        return Ok(raw.clone());
    }
    // Reauthenticate even when a caller already peeled its transport envelope.
    // Never normalize a receipt or a dictionary before checking the actual wire.
    body(raw)?;
    airk_core::verification::validate_projection(raw)?;
    // body() checked the complete RAW delivery digest first. Core now checks
    // every known dictionary, referenced header, typed primitive slot and origin
    // while restoring every member's exact canonical native data in a copy.
    let mut logical = airk_core::combined_reads::materialize_combined_read(raw)
        .context("strictly reconstruct complete combined logical view")?;
    normalize_member_verification_timing(&mut logical)?;
    normalize_member_allocation_timing(&mut logical)?;
    if let Some(dictionary) = logical.get("shared_values") {
        ensure!(
            dictionary["schema"]
                == airk_core::combined_reads::shared_values::SHARED_CAPABILITY_SCHEMA
                || dictionary["schema"]
                    == airk_core::combined_reads::header_templates::HEADER_SCHEMA,
            "comparison cannot omit an unknown wire dictionary"
        );
        // Only this authenticated encoding dictionary is derived-only. All of
        // its logical fields now exist in restored members. Keep original wire
        // dictionaries/proofs in raw replies and failure artifacts; normalize
        // named request/timing observations only after this exact reconstruction.
        logical
            .as_object_mut()
            .context("logical combined read must be an object")?
            .remove("shared_values");
    }
    Ok(logical)
}

/// Only these per-member receipt fields contain an elapsed allowance, not
/// the admitted request ceiling. Every other field remains literal.
fn normalize_member_verification_timing(logical: &mut Value) -> Result<()> {
    if logical["schema"] != "airk.combined-read/1" {
        return Ok(());
    }
    let members = logical["members"]
        .as_array_mut()
        .context("missing comparison members")?;
    ensure!(
        members.len() <= airk_core::index_catalog::MAX_SELECTION,
        "comparison member bound exceeded"
    );
    for member in members {
        let Some(receipt) = member
            .get("result")
            .and_then(|result| result.get("source_verification"))
        else {
            continue;
        };
        if receipt["schema"] != "airk.saved-source-verification/1" {
            continue;
        }
        let receipt: airk_core::verification::VerificationReceipt =
            serde_json::from_value(receipt.clone())
                .context("malformed comparison verification receipt")?;
        let allocation: airk_core::combined_reads::MemberAllocation =
            serde_json::from_value(member["allocation"].clone())
                .context("verification receipt missing its admitted member allocation")?;
        let index: IndexId = serde_json::from_value(member["index_id"].clone())?;
        ensure!(
            allocation.index_id == index,
            "crossed verification member allocation"
        );
        ensure!(
            allocation.verification_deadline_ms
                <= airk_core::read_attempt::READ_OPERATION_BUDGET.as_millis() as u64
                && receipt.limits.deadline_ms <= allocation.verification_deadline_ms
                && receipt.limits.effective_deadline_ms <= receipt.limits.deadline_ms,
            "verification receipt exceeded its admitted deadline"
        );
        ensure!(
            receipt.limits.max_sources <= allocation.verification_max_sources
                && receipt.limits.max_bytes <= allocation.verification_max_bytes,
            "verification receipt exceeded its admitted source/byte budget"
        );
        let limits = &mut member["result"]["source_verification"]["limits"];
        limits["deadline_ms"] = json!(0);
        limits["effective_deadline_ms"] = json!(0);
    }
    Ok(())
}

/// Ordinary combined reads split the request clock remaining after metadata I/O.
/// Context allocations instead declare the exact original context budget.
fn normalize_member_allocation_timing(logical: &mut Value) -> Result<()> {
    if logical["schema"] != "airk.combined-read/1" || logical.get("context").is_some() {
        return Ok(());
    }
    let members = logical["members"]
        .as_array_mut()
        .context("missing allocation members")?;
    ensure!(
        !members.is_empty() && members.len() <= airk_core::index_catalog::MAX_SELECTION,
        "invalid allocation member count"
    );
    let mut total = 0u64;
    let mut deadlines = Vec::with_capacity(members.len());
    for member in members.iter() {
        let allocation: airk_core::combined_reads::MemberAllocation =
            serde_json::from_value(member["allocation"].clone())?;
        let index: IndexId = serde_json::from_value(member["index_id"].clone())?;
        ensure!(
            allocation.index_id == index,
            "crossed member allocation identity"
        );
        total = total
            .checked_add(allocation.deadline_ms)
            .context("allocation clock overflow")?;
        deadlines.push((
            allocation.limit > 0 && allocation.max_bytes > 0,
            allocation.deadline_ms,
        ));
    }
    ensure!(
        (1..=120_000).contains(&total),
        "remaining member clocks exceed original request deadline or have no admitted clock"
    );
    let count = deadlines.iter().filter(|(eligible, _)| *eligible).count() as u64;
    ensure!(count > 0, "no member has a count and byte allocation");
    let mut rank = 0;
    for (eligible, deadline) in deadlines {
        let expected = if eligible {
            let share = total / count + u64::from(rank < total % count);
            rank += 1;
            share
        } else {
            0
        };
        ensure!(
            deadline == expected,
            "invalid runnable-member clock allocation"
        );
    }
    for member in members {
        member["allocation"]["deadline_ms"] = json!("<remaining-request-clock>");
    }
    Ok(())
}

#[test]
fn current_combined_remaining_clocks_preserve_all_fixed_caps_and_unknown_fields() -> Result<()> {
    let first = IndexId::from_identity(Incarnation::from_bytes([81; 16]));
    let second = IndexId::from_identity(Incarnation::from_bytes([82; 16]));
    let member = |index| {
        json!({"index_id":index,"allocation":{
        "index_id":index,"limit":4,"max_bytes":4096,"deadline_ms":14942,
        "verification_max_sources":8,"verification_max_bytes":8192,"verification_deadline_ms":2000},
        "result":{"future":{"deadline_ms":17},"allocation":{"deadline_ms":19}}})
    };
    let raw = json!({"schema":"airk.combined-read/1","members":[member(first),member(second)]});
    let unchanged = raw.clone();
    let mut expected = raw.clone();
    normalize_member_allocation_timing(&mut expected)?;
    let mut slower = raw.clone();
    for member in slower["members"].as_array_mut().unwrap() {
        member["allocation"]["deadline_ms"] = json!(14938);
    }
    normalize_member_allocation_timing(&mut slower)?;
    assert_eq!(slower, expected);
    assert_eq!(raw, unchanged);
    for (pointer, value) in [
        ("/members/0/allocation/limit", json!(3)),
        ("/members/0/allocation/max_bytes", json!(4095)),
        ("/members/0/allocation/verification_max_sources", json!(7)),
        ("/members/0/allocation/verification_max_bytes", json!(8191)),
        (
            "/members/0/allocation/verification_deadline_ms",
            json!(1999),
        ),
        ("/members/0/result/future/deadline_ms", json!(18)),
        ("/members/0/result/allocation/deadline_ms", json!(20)),
    ] {
        let mut changed = raw.clone();
        *changed.pointer_mut(pointer).unwrap() = value;
        normalize_member_allocation_timing(&mut changed)?;
        assert_ne!(changed, expected, "masked semantic field {pointer}");
    }
    for (a, b) in [
        (json!(0), json!(0)),
        (json!(60001), json!(60000)),
        (json!(14943), json!(14941)),
        (json!(u64::MAX), json!(1)),
        (json!(true), json!(14942)),
    ] {
        let mut invalid = raw.clone();
        invalid["members"][0]["allocation"]["deadline_ms"] = a;
        invalid["members"][1]["allocation"]["deadline_ms"] = b;
        assert!(normalize_member_allocation_timing(&mut invalid).is_err());
    }
    let mut crossed = raw.clone();
    crossed["members"][0]["allocation"]["index_id"] = json!(second);
    assert!(normalize_member_allocation_timing(&mut crossed).is_err());
    let mut context = raw.clone();
    context["context"] = json!({"budget":{"deadline_ms":30000}});
    let exact_context = context.clone();
    normalize_member_allocation_timing(&mut context)?;
    assert_eq!(
        context, exact_context,
        "original context budget was treated as an elapsed clock"
    );
    Ok(())
}

async fn native_read(
    backend: &dyn airk_mcp::remote::RemoteTools,
    tool: &str,
    arguments: &Value,
) -> Result<Value> {
    let deadline = Instant::now() + Duration::from_secs(60);
    loop {
        let reply = airk_mcp::remote::call_observed(
            backend,
            tool.into(),
            arguments
                .as_object()
                .context("object arguments required")?
                .clone(),
        )
        .await?;
        let Some(retry) = read_retry::within(&reply, deadline) else {
            return Ok(reply);
        };
        tokio::time::sleep(retry.delay).await;
    }
}

#[derive(serde::Deserialize, serde::Serialize)]
#[serde(deny_unknown_fields)]
struct ParityCursor {
    schema: u32,
    tool: String,
    arguments: Sha256Digest,
    scope_identity: Sha256Digest,
    vector: airk_core::combined_reads::PublicationVector,
    children: std::collections::BTreeMap<IndexId, Option<String>>,
    checksum: Sha256Digest,
}

fn cursor_checksum(cursor: &ParityCursor) -> Result<Sha256Digest> {
    Ok(framed_digest(
        b"airk/combined-cursor/1",
        &[&serde_json::to_vec(&(
            cursor.schema,
            &cursor.tool,
            cursor.arguments,
            cursor.scope_identity,
            &cursor.vector,
            &cursor.children,
        ))?],
    ))
}

fn stable_cursor(encoded: &str) -> Result<String> {
    ensure!(
        encoded.len() <= 32768,
        "combined cursor exceeded byte bound"
    );
    let mut cursor: ParityCursor = serde_json::from_str(
        encoded
            .strip_prefix("airk-cq1:")
            .context("combined cursor prefix missing")?,
    )?;
    cursor.vector.validate()?;
    ensure!(
        cursor.schema == 1
            && cursor.scope_identity == cursor.vector.authority
            && cursor.children.keys().copied().eq(cursor
                .vector
                .members
                .iter()
                .map(|member| member.index_id))
            && cursor
                .vector
                .members
                .iter()
                .all(|member| member.publication.is_some()),
        "combined cursor shape or authority changed"
    );
    ensure!(
        cursor.checksum == cursor_checksum(&cursor)?,
        "combined cursor checksum is invalid"
    );
    ensure!(
        format!("airk-cq1:{}", serde_json::to_string(&cursor)?) == encoded,
        "combined cursor was not canonical"
    );
    // The checksum includes the original dates. Authenticate the actual wire
    // cursor first, then produce a comparison checksum after removing only
    // observation dates; every scope/publication/filter/position field remains.
    cursor.vector.observed_from_unix_ms = 0;
    cursor.vector.observed_to_unix_ms = 0;
    cursor.checksum = cursor_checksum(&cursor)?;
    Ok(format!("airk-cq1:{}", serde_json::to_string(&cursor)?))
}

/// Only transport identities and already checked dated/elapsed observations
/// differ. Scope, publications, semantic budgets, omissions and retries remain.
fn stable(mut value: Value) -> Result<Value> {
    match &mut value {
        Value::Object(fields) => {
            // Generated instructions embed only their outer observation time.
            // Normalize that documented timing identity, retaining all recipe text.
            if fields.get("schema") == Some(&json!("airk.recommendations/1")) {
                let stamp = fields
                    .get("observed_unix_ms")
                    .map(Value::to_string)
                    .unwrap_or_default();
                if let Some(text) = fields
                    .get_mut("instructions")
                    .and_then(|v| v.get_mut("text"))
                    .and_then(|v| v.as_str())
                    .map(str::to_owned)
                {
                    fields["instructions"]["text"] = json!(
                        text.replace(&format!("at {stamp} Unix ms"), "at <observation> Unix ms")
                    );
                }
            }
            // Every complete digest was checked by body() before comparison.
            // Its input includes request IDs and dated observation intervals;
            // preserve the live authority/service/revision fields themselves.
            if let Some(receipt) = fields
                .get_mut("delivery_observation")
                .and_then(|observation| observation.get_mut("receipt"))
                .and_then(Value::as_object_mut)
            {
                receipt.remove("result_digest");
            }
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
            // Callers already peeled transport envelopes. Evidence text must
            // remain literal, even when the source happens to contain JSON.
            for entry in fields.values_mut() {
                *entry = stable(entry.take())?;
            }
        }
        Value::Array(values) => {
            for entry in values {
                *entry = stable(entry.take())?;
            }
        }
        Value::String(encoded) if encoded.starts_with("airk-cq1:") => {
            *encoded = stable_cursor(encoded)?;
        }
        _ => {}
    }
    Ok(value)
}

fn first_difference(left: &Value, right: &Value, path: &str) -> Option<String> {
    if left == right {
        return None;
    }
    match (left, right) {
        (Value::Object(a), Value::Object(b)) => {
            let keys = a
                .keys()
                .chain(b.keys())
                .collect::<std::collections::BTreeSet<_>>();
            for key in keys {
                let next = format!("{path}/{}", key.replace('~', "~0").replace('/', "~1"));
                match (a.get(key), b.get(key)) {
                    (Some(a), Some(b)) => {
                        if let Some(diff) = first_difference(a, b, &next) {
                            return Some(diff);
                        }
                    }
                    _ => return Some(format!("{next}: field present on only one side")),
                }
            }
        }
        (Value::Array(a), Value::Array(b)) => {
            if a.len() != b.len() {
                return Some(format!("{path}: array lengths {} vs {}", a.len(), b.len()));
            }
            for (n, (a, b)) in a.iter().zip(b).enumerate() {
                if let Some(diff) = first_difference(a, b, &format!("{path}/{n}")) {
                    return Some(diff);
                }
            }
        }
        _ => {}
    }
    Some(format!(
        "{path}: {} vs {}",
        left.to_string().chars().take(160).collect::<String>(),
        right.to_string().chars().take(160).collect::<String>()
    ))
}

fn workbench_step_payload_bytes(result: &Value) -> Result<usize> {
    result["steps"]
        .as_array()
        .context("missing Workbench step receipts")?
        .iter()
        .filter_map(|step| step.get("result").filter(|body| !body.is_null()))
        .try_fold(0, |sum, body| Ok(sum + serde_json::to_vec(body)?.len()))
}

// Workbench owns each step's MCP result envelope. Decode only that explicit
// duplicate, after authenticating every original body; source text stays literal.
fn workbench_comparison_copy(raw: &Value) -> Result<Value> {
    ensure!(raw["schema"] == airk_core::workbench::RESULT_SCHEMA);
    let maximum = usize::try_from(
        raw.pointer("/plan/output/max_bytes")
            .and_then(Value::as_u64)
            .context("Workbench output allocation missing")?,
    )?;
    // Original request precedence/bounds were checked by tool_body(). This
    // second check authenticates the unchanged original receipt before copying.
    parse_body(raw, maximum)?;
    ensure!(
        raw["payload_bytes"] == json!(workbench_step_payload_bytes(raw)?),
        "Workbench payload accounting changed"
    );
    let mut result = raw.clone();
    if let Some(receipt) = result
        .get_mut("delivery_observation")
        .and_then(|observation| observation.get_mut("receipt"))
    {
        receipt["result_digest"] = json!("<authenticated-raw-observation-digest>");
    }
    let steps = raw["steps"].as_array().context("Workbench steps missing")?;
    ensure!(steps.len() <= airk_core::workbench::MAX_STEP_REPORTS);
    for (offset, step) in steps.iter().enumerate() {
        let mut logical = current_observations(step, &["/elapsed_ms"], false)?;
        if let Some(envelope) = step.get("result").filter(|value| !value.is_null()) {
            let tool = step["tool"]
                .as_str()
                .context("Workbench step tool missing")?;
            let native = tool_body(envelope, tool, &step["arguments"])?;
            if native["schema"] == airk_core::workbench::RESULT_SCHEMA {
                // Parse is not an executable plan step. Fail closed if a future
                // nested plan changes that contract rather than ignore its proof.
                anyhow::bail!("unreviewed nested Workbench plan result");
            }
            let status = matches!(tool, "status" | "airk_status");
            logical["result"] = if envelope.get("structuredContent").is_some() {
                current_envelope_copy(envelope, status)?
            } else if envelope.pointer("/content/0/type").and_then(Value::as_str) == Some("text") {
                // Text-only MCP still has one explicit canonical JSON slot.
                // Preserve other blocks and wrapper fields, including evidence.
                let mut copy = envelope.clone();
                copy["content"][0]["text"] = current_body_copy(&native, status)?;
                copy
            } else {
                // A single selected index returns its primitive body directly.
                // Normalize only that native root's typed observations.
                current_body_copy(&native, status)?
            };
        }
        result["steps"][offset] = logical;
    }
    // Only the authenticated timing and identity fields above can change
    // byte lengths. Compare the size of the normalized payload as well.
    result["payload_bytes"] = json!(workbench_step_payload_bytes(&result)?);
    Ok(result)
}

fn parity_comparison_copy(raw: &Value) -> Result<Value> {
    if raw["schema"] == airk_core::workbench::RESULT_SCHEMA {
        workbench_comparison_copy(raw)
    } else {
        stable(logical_comparison_copy(raw)?)
    }
}

// Independent small native-shaped bodies, with real delivery framing. These
// pure regressions do not depend on retained private transport captures.
fn signed_workbench_parity_fixture(mut body: Value) -> Result<Value> {
    if body["schema"] == airk_core::workbench::RESULT_SCHEMA {
        let mut expected_bytes = 0;
        for step in body["steps"].as_array().context("fixture steps")? {
            if !step["result"].is_null() {
                expected_bytes += serde_json::to_string(&step["result"])?.len();
            }
        }
        body["payload_bytes"] = json!(expected_bytes);
    }
    authenticate_workbench_parity_fixture(body)
}

fn authenticate_workbench_parity_fixture(mut body: Value) -> Result<Value> {
    body.as_object_mut()
        .context("fixture body")?
        .remove("delivery_observation");
    let mut covered = body.clone();
    if covered
        .pointer("/read_scope/source")
        .is_some_and(Value::is_string)
    {
        covered.as_object_mut().unwrap().remove("read_scope");
    }
    let digest = framed_digest(
        b"airk/combined-delivery-result/1",
        &[&serde_json::to_vec(&covered)?],
    );
    let scope = body
        .pointer("/publication_vector/authority")
        .or_else(|| body.get("scope_identity"))
        .cloned()
        .unwrap_or_else(|| json!(Sha256Digest::from_bytes([11; 32])));
    body["delivery_observation"] = json!({"digest_basis":"canonical_body_without_delivery_observation",
        "receipt":{"schema":1,"service_instance":Incarnation::from_bytes([12;16]),
        "namespace":Incarnation::from_bytes([13;16]),"catalog_revision":2,
        "scope_identity":scope,"result_digest":digest}});
    Ok(body)
}

fn workbench_parity_fixture(child: Option<Value>) -> Result<Value> {
    let indexes = [
        IndexId::from_identity(Incarnation::from_bytes([81; 16])),
        IndexId::from_identity(Incarnation::from_bytes([82; 16])),
    ];
    let member = |offset: usize| {
        json!({"index_id":indexes[offset],"index_name":format!("fixture{offset}"),
        "is_error":false,"outcome":"complete","elapsed_ms":47+offset,
        "allocation":{"index_id":indexes[offset],"limit":4,"max_bytes":4096,
        "deadline_ms":14977-offset,"verification_max_sources":0,"verification_max_bytes":0,
        "verification_deadline_ms":0},"result":{"request_id":Incarnation::from_bytes([21+offset as u8;16]),
        "content_hash":Sha256Digest::from_bytes([31;32]),"source_path":"fixture.rs",
        "future":{"request_id":"source-identity","elapsed_ms":7},
        "hits":[{"text":"{\"request_id\":\"literal source\",\"elapsed_ms\":19}"}]}})
    };
    let child = child.unwrap_or_else(|| {
        json!({"schema":"airk.combined-read/1",
        "publication_vector":{"authority":Sha256Digest::from_bytes([11;32]),
        "observed_from_unix_ms":10,"observed_to_unix_ms":20,
        "members":indexes.map(|index|json!({"index_id":index,"publication":null}))},
        "members":[member(0),member(1)],"ranking":[],
        "read_scope":{"source":"explicit","index_ids":indexes}})
    });
    let child = signed_workbench_parity_fixture(child)?;
    signed_workbench_parity_fixture(json!({"schema":"airk.workbench.result/1",
        "scope_identity":Sha256Digest::from_bytes([11;32]),
        "plan":{"output":{"max_bytes":262144},"budgets":{"seconds":30}},
        "future":{"request_id":"plan-evidence","elapsed_ms":9},
        "steps":[{"id":"one","tool":"capabilities","arguments":{"max_bytes":8192},
        "elapsed_ms":242,"status":"complete","error":null,
        "result":{"isError":false,"structuredContent":child,
        "content":[{"type":"text","text":child.to_string()},
        {"type":"text","text":"{\"request_id\":\"second evidence block\",\"elapsed_ms\":11}"}]}}]}))
}

#[test]
fn workbench_nested_native_observations_compare_without_mutating_originals() -> Result<()> {
    let original = workbench_parity_fixture(None)?;
    let before = original.clone();
    let mut child = original["steps"][0]["result"]["structuredContent"].clone();
    child["publication_vector"]["observed_from_unix_ms"] = json!(30);
    child["publication_vector"]["observed_to_unix_ms"] = json!(40);
    for (offset, member) in child["members"]
        .as_array_mut()
        .unwrap()
        .iter_mut()
        .enumerate()
    {
        member["allocation"]["deadline_ms"] = json!(14976);
        member["elapsed_ms"] = json!(152 + offset);
        member["result"]["request_id"] = json!(Incarnation::from_bytes([41 + offset as u8; 16]));
    }
    let mut later = workbench_parity_fixture(Some(child))?;
    later["steps"][0]["elapsed_ms"] = json!(248);
    later = signed_workbench_parity_fixture(later)?;
    assert_ne!(original["payload_bytes"], later["payload_bytes"]);
    assert_eq!(
        parity_comparison_copy(&original)?,
        parity_comparison_copy(&later)?
    );
    assert_eq!(
        original, before,
        "comparison changed authenticated original bytes"
    );
    let mut wrong_count = original;
    wrong_count["payload_bytes"] = json!(1);
    let wrong_count = authenticate_workbench_parity_fixture(wrong_count)?;
    assert_eq!(
        parity_comparison_copy(&wrong_count)
            .unwrap_err()
            .to_string(),
        "Workbench payload accounting changed"
    );
    Ok(())
}

#[test]
fn workbench_nested_native_comparison_retains_semantics_and_refuses_drift() -> Result<()> {
    let original = workbench_parity_fixture(None)?;
    let expected = parity_comparison_copy(&original)?;
    let child = original["steps"][0]["result"]["structuredContent"].clone();
    for (pointer, value) in [
        ("/members/0/allocation/max_bytes", json!(4095)),
        ("/members/0/allocation/verification_max_sources", json!(1)),
        (
            "/members/0/result/content_hash",
            json!(Sha256Digest::from_bytes([32; 32])),
        ),
        ("/members/0/result/source_path", json!("other.rs")),
        (
            "/members/0/result/future/request_id",
            json!("different-source-identity"),
        ),
        ("/members/0/result/future/elapsed_ms", json!(8)),
        (
            "/members/0/result/hits/0/text",
            json!("{\"request_id\":\"changed source\",\"elapsed_ms\":19}"),
        ),
        ("/read_scope/source", json!("different-scope-source")),
        (
            "/publication_vector/authority",
            json!(Sha256Digest::from_bytes([14; 32])),
        ),
    ] {
        let mut changed = child.clone();
        *changed.pointer_mut(pointer).unwrap() = value;
        assert_ne!(
            parity_comparison_copy(&workbench_parity_fixture(Some(changed))?)?,
            expected,
            "masked semantic field {pointer}"
        );
    }
    for (pointer, value) in [
        ("/plan/budgets/seconds", json!(29)),
        ("/plan/output/max_bytes", json!(131072)),
        ("/scope_identity", json!(Sha256Digest::from_bytes([16; 32]))),
        ("/future/elapsed_ms", json!(10)),
        ("/steps/0/arguments/max_bytes", json!(8191)),
        ("/future/request_id", json!("different-plan-evidence")),
        (
            "/steps/0/result/content/1/text",
            json!("{\"request_id\":\"different second evidence block\",\"elapsed_ms\":11}"),
        ),
        (
            "/steps/0/result/structuredContent/delivery_observation/receipt/service_instance",
            json!(Incarnation::from_bytes([15; 16])),
        ),
    ] {
        let mut changed = original.clone();
        *changed.pointer_mut(pointer).unwrap() = value;
        if pointer.contains("structuredContent") {
            changed["steps"][0]["result"]["content"][0]["text"] =
                json!(changed["steps"][0]["result"]["structuredContent"].to_string());
        }
        let changed = signed_workbench_parity_fixture(changed)?;
        assert_ne!(
            parity_comparison_copy(&changed)?,
            expected,
            "masked semantic field {pointer}"
        );
    }
    for pointer in [
        "/delivery_observation/receipt/result_digest",
        "/steps/0/result/structuredContent/delivery_observation/receipt/result_digest",
        "/steps/0/result/content/0/text",
    ] {
        let mut invalid = original.clone();
        *invalid.pointer_mut(pointer).unwrap() = json!("invalid-original-proof");
        if pointer != "/delivery_observation/receipt/result_digest" {
            invalid = signed_workbench_parity_fixture(invalid)?;
        }
        assert!(
            parity_comparison_copy(&invalid).is_err(),
            "accepted {pointer}"
        );
    }
    Ok(())
}

#[test]
fn workbench_step_shape_matrix_covers_single_combined_and_mixed_results() -> Result<()> {
    let template = workbench_parity_fixture(None)?;
    let combined = template["steps"][0]["result"]["structuredContent"].clone();
    let primitive = json!({"request_id":Incarnation::from_bytes([61;16]),
        "content_hash":Sha256Digest::from_bytes([62;32]),"scope_identity":Sha256Digest::from_bytes([63;32]),
        "future":{"request_id":"retained-source-ID","elapsed_ms":19},
        "hits":[{"text":"{\"request_id\":\"literal evidence\",\"elapsed_ms\":23}"}]});
    let wrap = |body: &Value, shape| match shape {
        0 => body.clone(),
        1 => json!({"isError":false,"structuredContent":body,
            "content":[{"type":"text","text":body.to_string()},
            {"type":"text","text":"{\"request_id\":\"second source\"}"}],
            "future":{"request_id":"wrapper-evidence"}}),
        2 => json!({"isError":false,
            "content":[{"type":"text","text":body.to_string()},
            {"type":"text","text":"{\"request_id\":\"second source\"}"}],
            "future":{"request_id":"wrapper-evidence"}}),
        _ => unreachable!(),
    };
    let plan = |result: Value| -> Result<Value> {
        let mut plan = template.clone();
        plan["steps"][0]["result"] = result;
        signed_workbench_parity_fixture(plan)
    };
    let mut original_steps = Vec::new();
    let mut later_steps = Vec::new();
    for (kind, original) in [("single", primitive), ("combined", combined)] {
        let mut later = original.clone();
        if kind == "single" {
            later["request_id"] = json!(Incarnation::from_bytes([64; 16]));
        } else {
            later["publication_vector"]["observed_from_unix_ms"] = json!(30);
            later["publication_vector"]["observed_to_unix_ms"] = json!(40);
            for (offset, member) in later["members"]
                .as_array_mut()
                .unwrap()
                .iter_mut()
                .enumerate()
            {
                member["allocation"]["deadline_ms"] = json!(14976);
                member["elapsed_ms"] = json!(51 + offset);
                member["result"]["request_id"] =
                    json!(Incarnation::from_bytes([65 + offset as u8; 16]));
            }
            later = signed_workbench_parity_fixture(later)?;
        }
        for shape in 0..3 {
            let first_plan = plan(wrap(&original, shape))?;
            let second_plan = plan(wrap(&later, shape))?;
            let expected = parity_comparison_copy(&first_plan)?;
            assert_eq!(
                expected,
                parity_comparison_copy(&second_plan)?,
                "{kind} shape {shape}"
            );
            let mut first_step = first_plan["steps"][0].clone();
            let mut later_step = second_plan["steps"][0].clone();
            first_step["id"] = json!(format!("{kind}-{shape}"));
            later_step["id"] = first_step["id"].clone();
            original_steps.push(first_step);
            later_steps.push(later_step);
            let prefix = if kind == "single" {
                ""
            } else {
                "/members/0/result"
            };
            for (suffix, replacement) in [
                ("/content_hash", json!(Sha256Digest::from_bytes([67; 32]))),
                ("/future/request_id", json!("changed-source-ID")),
                ("/future/elapsed_ms", json!(20)),
                (
                    "/hits/0/text",
                    json!("{\"request_id\":\"different literal evidence\",\"elapsed_ms\":23}"),
                ),
            ] {
                let mut changed = original.clone();
                let pointer = format!("{prefix}{suffix}");
                *changed.pointer_mut(&pointer).unwrap() = replacement;
                if kind == "combined" {
                    changed = signed_workbench_parity_fixture(changed)?;
                }
                assert_ne!(
                    expected,
                    parity_comparison_copy(&plan(wrap(&changed, shape))?)?,
                    "masked {kind} shape {shape} field {pointer}"
                );
            }
            let scoped_fields = if kind == "single" {
                vec![("/scope_identity", json!(Sha256Digest::from_bytes([69; 32])))]
            } else {
                vec![
                    (
                        "/publication_vector/authority",
                        json!(Sha256Digest::from_bytes([69; 32])),
                    ),
                    ("/read_scope/source", json!("different-scope-source")),
                    ("/members/0/allocation/max_bytes", json!(4095)),
                ]
            };
            for (pointer, replacement) in scoped_fields {
                let mut changed = original.clone();
                *changed.pointer_mut(pointer).unwrap() = replacement;
                if kind == "combined" {
                    changed = signed_workbench_parity_fixture(changed)?;
                }
                assert_ne!(
                    expected,
                    parity_comparison_copy(&plan(wrap(&changed, shape))?)?,
                    "masked {kind} shape {shape} scope/budget field {pointer}"
                );
            }
            let mut invalid = original.clone();
            invalid
                .pointer_mut(&format!("{prefix}/request_id"))
                .unwrap()
                .clone_from(&json!("not-a-native-transport-identity"));
            if kind == "combined" {
                invalid = signed_workbench_parity_fixture(invalid)?;
            }
            assert!(
                parity_comparison_copy(&plan(wrap(&invalid, shape))?).is_err(),
                "invalid typed request ID {kind} shape {shape}"
            );
            if kind == "combined" {
                let mut invalid = original.clone();
                invalid["delivery_observation"]["receipt"]["result_digest"] =
                    json!(Sha256Digest::from_bytes([68; 32]));
                assert!(
                    parity_comparison_copy(&plan(wrap(&invalid, shape))?).is_err(),
                    "invalid original combined proof shape {shape}"
                );
            }
            if shape == 1 {
                let mut invalid = wrap(&original, shape);
                invalid["content"][0]["text"] = json!("{\"mismatched\":true}");
                assert!(
                    parity_comparison_copy(&plan(invalid)?).is_err(),
                    "text/structured drift {kind}"
                );
            }
            if shape > 0 {
                let mut changed = wrap(&original, shape);
                changed["content"][1]["text"] = json!("{\"request_id\":\"changed second source\"}");
                assert_ne!(
                    expected,
                    parity_comparison_copy(&plan(changed)?)?,
                    "masked second evidence block {kind} shape {shape}"
                );
            }
        }
    }
    assert_eq!(original_steps.len(), 6);
    let mut first = template.clone();
    first["steps"] = json!(original_steps);
    let mut later = template;
    later["steps"] = json!(later_steps);
    let first = signed_workbench_parity_fixture(first)?;
    let later = signed_workbench_parity_fixture(later)?;
    assert_eq!(
        parity_comparison_copy(&first)?,
        parity_comparison_copy(&later)?,
        "mixed plan did not normalize every supported native result representation"
    );
    Ok(())
}

fn parity_difference(label: &str, left: &Value, right: &Value) -> Result<Option<String>> {
    let a = parity_comparison_copy(left)
        .with_context(|| format!("{label}: left logical reconstruction"))?;
    let b = parity_comparison_copy(right)
        .with_context(|| format!("{label}: right logical reconstruction"))?;
    let Some(difference) = first_difference(&a, &b, "") else {
        return Ok(None);
    };
    let path = save_replies(label, &json!({"left":left,"right":right}))?;
    Ok(Some(format!(
        "{label}: {difference}; complete replies: {}",
        path.display()
    )))
}

fn save_replies(label: &str, replies: &Value) -> Result<PathBuf> {
    let output = common::combined_read_output_root()?;
    fs::create_dir_all(&output)?;
    let path = output.join(format!(
        "{}.json",
        airk_kernel::service_broker::new_instance_id()?
    ));
    fs::write(
        &path,
        serde_json::to_vec_pretty(&json!({"label":label,"replies":replies}))?,
    )?;
    Ok(path)
}

fn assert_parity(label: &str, left: &Value, right: &Value) -> Result<()> {
    if let Some(difference) = parity_difference(label, left, right)? {
        anyhow::bail!("{difference}");
    }
    Ok(())
}

struct McpSession {
    transport: http::HttpMcpSession,
    negotiated_protocol: String,
    /// The fixture service's control folder, for the CLI fallback.
    control: std::path::PathBuf,
}
/// The indexes a session scope reaches: its explicit `index_ids`, else every
/// index a selected project has a membership in (the fixture's memberships:
/// project 0 holds index 0, 1 and 3.., project 1 holds index 0, project 2
/// holds index 2), in fixture order.
fn indexes_of(f: &Fixture, selected: &SessionScope) -> Vec<IndexId> {
    if let Some(ids) = &selected.index_ids {
        return ids.clone();
    }
    f.indexes
        .iter()
        .enumerate()
        .filter(|(n, _)| {
            selected.project_ids.iter().any(|project| {
                match f.projects.iter().position(|p| p == project) {
                    Some(0) => *n != 2,
                    Some(1) => *n == 0,
                    Some(2) => *n == 2,
                    _ => false,
                }
            })
        })
        .map(|(_, id)| *id)
        .collect()
}

impl McpSession {
    /// The tokenless local agent session naming, on every read, the indexes
    /// the fixture's session reaches (read whole).
    fn start(f: &Fixture) -> Result<Self> {
        Self::start_selected(f, &f.session)
    }
    fn start_selected(f: &Fixture, selected: &SessionScope) -> Result<Self> {
        Self::start_scope(f, http::Scope::indexes(indexes_of(f, selected)))
    }
    fn start_scope(f: &Fixture, scope: http::Scope) -> Result<Self> {
        Self::start_transport(f, http::HttpMcpSession::start(&f.control, scope)?)
    }
    /// An agent connection configured with `agents connect --scope`: every
    /// request carries `X-AIRK-Scope`, and no read names indexes itself.
    fn start_configured(f: &Fixture, configured_scope: &str) -> Result<Self> {
        Self::start_transport(
            f,
            http::HttpMcpSession::start_configured(&f.control, configured_scope)?,
        )
    }
    fn start_transport(f: &Fixture, transport: http::HttpMcpSession) -> Result<Self> {
        let mut session = Self {
            transport,
            negotiated_protocol: String::new(),
            control: f.control.clone(),
        };
        let initialized = session.request(1, "initialize", json!({"protocolVersion":"2024-11-05","capabilities":{},"clientInfo":{"name":"airk-combined-fixture","version":"1"}}))?;
        ensure!(
            initialized.get("error").is_none(),
            "initialize failed: {initialized}"
        );
        session.negotiated_protocol = initialized["result"]["protocolVersion"]
            .as_str()
            .context("actual negotiated MCP protocol")?
            .to_owned();
        session
            .transport
            .send(json!({"jsonrpc":"2.0","method":"notifications/initialized"}))?;
        Ok(session)
    }
    fn request(&mut self, id: u64, method: &str, params: Value) -> Result<Value> {
        self.transport.request(id.try_into()?, method, params)
    }
    /// The open read of this session's scope through the pipe (M3
    /// `ToolSelection::Open`): the same service path the MCP read takes,
    /// so the two complete results compare directly. A refusal is an error.
    async fn pipe(&self, f: &Fixture, tool: &str, arguments: &Value) -> Result<Value> {
        pipe_read(f, self.transport.scope.open_selection(), tool, arguments)
            .await?
            .map_err(|refused| anyhow::anyhow!("open pipe read of {tool} refused: {refused}"))
    }
    fn call(&mut self, id: u64, name: &str, arguments: Value) -> Result<Value> {
        let reply = self.call_mcp(id, name, arguments.clone())?;
        let public = airk_core::tool_names::public_name_of_native(name).unwrap_or(name);
        if airk_core::tool_names::on_mcp(public) {
            return Ok(reply);
        }
        // MCP offers only the core retrieval tools (27 November 2026). It
        // refuses this operation, which the CLI keeps: the same open read
        // through `tools call` stands in for the MCP reply.
        ensure!(
            reply["result"]["structuredContent"]["error"]["code"] == "UNKNOWN_TOOL",
            "MCP must refuse {name}: {reply}"
        );
        let native = if name.starts_with("airk_") {
            name.to_owned()
        } else {
            airk_core::tool_names::native_name_of_public(name)
                .with_context(|| format!("no native operation for {name}"))?
        };
        let mut arguments = arguments;
        let fields = arguments.as_object_mut().context("object arguments")?;
        let mut scope = Vec::new();
        for (key, flag) in [("index_ids", "--index"), ("index_set_ids", "--set")] {
            if let Some(Value::Array(names)) = fields.remove(key) {
                for name in names {
                    scope.push(flag.to_owned());
                    scope.push(name.as_str().context("scope name")?.to_owned());
                }
            }
        }
        if let Some(Value::String(folder)) = fields.remove("workspace") {
            scope.push("--workspace".into());
            scope.push(folder);
        }
        if scope.is_empty() {
            scope = self.transport.scope.cli_arguments();
        }
        let mut command = common::ctl::Ctl::new();
        command
            .arg("--service-runtime-dir")
            .arg(&self.control)
            .args(["tools", "call", &native])
            .args(scope)
            .args(["--args".to_owned(), arguments.to_string()])
            .env("AIRK_MCP_RESPONSE_MODE", "full")
            .env("AIRK_USAGE_MODE", "disabled");
        let output = if airk_core::tool_names::operation(&native) == "status" {
            read_retry::output(&mut command)?
        } else {
            command.output()?
        };
        ensure!(
            output.status.success() || output.status.code() == Some(1),
            "{}\n{}",
            String::from_utf8_lossy(&output.stderr),
            String::from_utf8_lossy(&output.stdout)
        );
        let envelope: Value = serde_json::from_slice(&output.stdout)?;
        Ok(json!({"jsonrpc":"2.0","id":id,"result":envelope}))
    }
    fn call_mcp(&mut self, mut id: u64, name: &str, arguments: Value) -> Result<Value> {
        let deadline = Instant::now() + Duration::from_secs(60);
        loop {
            let reply =
                self.request(id, "tools/call", json!({"name":name,"arguments":arguments}))?;
            let Some(retry) = read_retry::within_tool(name, &reply["result"], deadline) else {
                return Ok(reply);
            };
            std::thread::sleep(retry.delay);
            id += 100;
        }
    }
    /// U110: one read through tokenless HTTPS MCP and the same open read
    /// through the pipe, with their complete results compared. A session
    /// read's `index_ids` argument becomes the call's named scope (read
    /// whole); `project_ids`/`member_availability` belong to membership
    /// (window) sessions and are not sent. Returns (MCP JSON-RPC reply, pipe result).
    async fn open_parity(
        &mut self,
        f: &Fixture,
        id: u64,
        tool: &str,
        arguments: &Value,
        label: &str,
    ) -> Result<(Value, Value)> {
        let (stripped, scope) = open_read_arguments(arguments, &self.transport.scope)?;
        let mut named = stripped.clone();
        named["index_ids"] = json!(scope.index_ids);
        let wire = self.call(
            id,
            airk_core::tool_names::public_name_of_native(tool).unwrap_or(tool),
            named,
        )?;
        ensure!(wire.get("error").is_none(), "{label}: MCP failed: {wire}");

        let piped = pipe_read(f, scope.open_selection(), tool, &stripped)
            .await?
            .map_err(|refused| anyhow::anyhow!("{label}: open pipe read refused: {refused}"))?;
        ensure!(
            wire["result"]["isError"] == piped["isError"],
            "{label}: MCP and pipe error states differ; MCP reply {}; complete replies: {}",
            wire["result"]
                .to_string()
                .chars()
                .take(2048)
                .collect::<String>(),
            save_replies(label, &json!({"mcp":wire,"pipe":piped}))?.display()
        );
        assert_parity(
            label,
            &tool_body(&piped, tool, &stripped)?,
            &tool_body(&wire["result"], tool, &stripped)?,
        )?;
        Ok((wire, piped))
    }
}

/// U110: the open-read form of combined-session read arguments: the
/// arguments without session selectors, and the named scope (`index_ids`
/// when given, else `default`).
fn open_read_arguments(arguments: &Value, default: &http::Scope) -> Result<(Value, http::Scope)> {
    let mut stripped = arguments.clone();
    let object = stripped
        .as_object_mut()
        .context("object arguments required")?;
    object.remove("project_ids");
    object.remove("member_availability");
    let scope = match object.remove("index_ids") {
        Some(ids) => http::Scope::indexes(
            ids.as_array()
                .context("index_ids must be an array")?
                .iter()
                .map(|id| id.as_str().map(str::to_owned))
                .collect::<Option<Vec<_>>>()
                .context("index_ids must be strings")?,
        ),
        None => default.clone(),
    };
    Ok((stripped, scope))
}

#[tokio::test]
async fn actual_native_cli_and_mcp_preserve_shared_index_scope_and_complete_results() -> Result<()>
{
    let f = Fixture::new(true)?;
    let _service = f.start().await?;
    let backend = f.resolve(&f.session).await?;
    let arguments = json!({"query":"boundaryneedle","mode":"lexical","limit":12,"max_bytes":8192,"verification":"off","response_mode":"full"});
    let native = native_read(backend.as_ref(), "airk_search", &arguments).await?;
    ensure!(
        native["isError"] != true,
        "native combined search failed: {native}"
    );
    let result = body(&native)?;
    let members = result["members"]
        .as_array()
        .context("member results absent")?;
    assert_eq!(
        members.len(),
        2,
        "shared index executed more than once: {result}"
    );
    let ranking = result["ranking"]
        .as_array()
        .context("qualified ranking absent")?;
    assert!(!ranking.is_empty(), "no native evidence: {result}");
    let mut allocated_count = 0;
    let mut allocated_bytes = 0;
    let mut returned_count = 0;
    let mut returned_bytes = 0;
    for member in members {
        allocated_count += member["allocation"]["limit"]
            .as_u64()
            .context("count allocation missing")?;
        allocated_bytes += member["allocation"]["max_bytes"]
            .as_u64()
            .context("byte allocation missing")?;
        let member_result = member_body(&result, member)?;
        for hit in member_result["hits"]
            .as_array()
            .with_context(|| format!("native search hits absent for member {member}"))?
        {
            returned_count += 1;
            returned_bytes += hit["text"]
                .as_str()
                .context("native hit text missing")?
                .len();
        }
    }
    assert_eq!(
        allocated_count, 12,
        "count budget multiplied by selected members"
    );
    assert_eq!(
        allocated_bytes, 8192,
        "text budget multiplied by selected members"
    );
    assert!(returned_count <= 12 && returned_bytes <= 8192);
    for ranked in ranking {
        let origin = serde_json::to_value(airk_core::combined_reads::materialize_ranked_origin(
            &result, ranked,
        )?)?;
        let relative = origin["source_relative_path"]
            .as_str()
            .context("source path missing")?;
        let index = &origin["index_id"];
        let expected = if relative.starts_with("api/") {
            &f.projects[0]
        } else {
            assert!(
                relative.starts_with("impl/"),
                "ungranted sibling/private source escaped: {ranked}"
            );
            &f.projects[1]
        };
        assert_eq!(origin["project_ids"], json!([expected]));
        assert!(index == &json!(f.indexes[0]) || index == &json!(f.indexes[1]));
        let pointer = ranked["result_pointer"]
            .as_str()
            .context("rank pointer absent")?;
        assert!(
            result.pointer(pointer).is_some(),
            "dangling qualified result pointer: {ranked}"
        );
    }
    let mut wrong_origin = result.clone();
    let ranked = &wrong_origin["ranking"][0];
    let vector = wrong_origin["publication_vector"]["members"]
        .as_array()
        .context("origin vector absent")?;
    let origin_member = vector
        .iter()
        .position(|entry| entry["index_id"] == ranked["index_id"])
        .context("origin member missing")?;
    let other_member = (origin_member + 1) % vector.len();
    wrong_origin["ranking"][0]["origin"]["publication_ref"]["member"] = json!(other_member);
    assert!(
        body(&wrong_origin).is_err(),
        "raw delivery digest accepted a changed origin reference"
    );
    assert!(
        airk_core::combined_reads::materialize_ranked_origin(
            &wrong_origin,
            &wrong_origin["ranking"][0]
        )
        .is_err(),
        "logical origin lookup accepted another index's publication"
    );
    if let Some(definitions) = result
        .pointer("/shared_values/values")
        .and_then(Value::as_object)
        && let Some(id) = definitions.keys().next()
    {
        let mut corrupt = result.clone();
        corrupt["shared_values"]["values"][id]["unrecognized_fixture_field"] = json!(true);
        assert!(
            body(&corrupt).is_err(),
            "raw delivery digest accepted a changed header definition"
        );
        assert!(
            logical_comparison_copy(&corrupt).is_err(),
            "logical comparison ignored an invalid template/hash before reconstructing fields"
        );
    }
    // Acquiring this native ownership pin proves the excluded member has no
    // live worker; querying selected members cannot inspect or start it.
    let untouched = ProjectLease::acquire(&f.control, f.registrations[2].binding)?;
    assert_eq!(untouched.identity().0, f.registrations[2].binding);
    drop(untouched);

    let cli = f.cli("airk_search", &arguments).await?;
    assert_parity("full CLI result", &body(&native)?, &body(&cli)?)?;
    assert_parity(
        "convenience CLI result",
        &body(&native)?,
        &body(&f.cli_search().await?)?,
    )?;
    // U110: tokenless HTTPS MCP names the session's indexes per call (read
    // whole); it takes the open read path, so it compares with the same open
    // read through the pipe.
    let mut mcp = McpSession::start(&f)?;
    let reply = mcp.call(2, "search_passages", arguments.clone())?;
    ensure!(reply.get("error").is_none(), "MCP failed: {reply}");
    let open = mcp.pipe(&f, "search_passages", &arguments).await?;
    assert_parity(
        "complete open CLI result for the MCP-refused search",
        &body(&open)?,
        &body(&reply["result"])?,
    )?;
    let catalog = mcp.request(3, "tools/list", json!({}))?;
    let tools = catalog["result"]["tools"]
        .as_array()
        .context("MCP tools missing")?;
    let search = tools
        .iter()
        .find(|tool| tool["name"] == "find_code")
        .context("find_code catalog missing")?;
    let local_catalog = serde_json::to_value(
        airk_mcp::open::agent_catalog()
            .into_iter()
            .find(|tool| tool.name == "find_code")
            .context("agent find_code catalog missing")?,
    )?;
    assert_eq!(
        search["inputSchema"], local_catalog["inputSchema"],
        "input catalog drift through HTTPS"
    );
    let mut agent = McpSession::start_scope(&f, http::Scope::indexes([f.indexes[0]]))?;
    let find = json!({"query":"boundaryneedle"});
    let positive = agent.call_mcp(4, "find_code", find.clone())?;
    ensure!(positive["result"]["isError"] != true, "{positive}");
    let agent_body = body(&positive["result"])?;
    ensure!(agent_body["schema"] == "airk.agent.find/1", "{agent_body}");
    assert_parity(
        "supported MCP find_code vs named pipe read",
        &agent_body,
        &body(&agent.pipe(&f, "find_code", &find).await?)?,
    )?;
    let checked = native_read(
        backend.as_ref(),
        "airk_search",
        &json!({
            "query":"boundaryneedle","mode":"lexical","limit":2,"max_bytes":1024,
            "verification":"require","verification_max_sources":4,
            "verification_max_bytes":4096,"verification_deadline_ms":2000,"response_mode":"full"
        }),
    )
    .await?;
    assert_ne!(
        checked["isError"], true,
        "combined source verification failed: {checked}"
    );
    let checked = body(&checked)?;
    airk_core::verification::validate_projection(&checked)?;
    let mut checked_sources = 0;
    let mut checked_bytes = 0;
    for member in checked["members"]
        .as_array()
        .context("checked members absent")?
    {
        let materialized = member_body(&checked, member)?;
        let receipt = &materialized["source_verification"];
        assert_eq!(
            receipt["requirements_satisfied"], true,
            "member check incomplete: {receipt}"
        );
        checked_sources += receipt["counts"]["checked_sources"]
            .as_u64()
            .context("source count absent")?;
        checked_bytes += receipt["counts"]["bytes_read"]
            .as_u64()
            .context("source byte count absent")?;
        for origin in receipt["origins"]
            .as_array()
            .context("verification origins absent")?
        {
            assert_eq!(
                origin["index_id"], member["index_id"],
                "receipt lost its native member identity"
            );
        }
        for source in receipt["sources"]
            .as_array()
            .context("verification sources absent")?
        {
            assert!(
                source["source_root_id"].as_str().is_some(),
                "source identity absent: {source}"
            );
            assert_eq!(
                source["project_ids"]
                    .as_array()
                    .context("source attribution absent")?
                    .len(),
                1,
                "shared membership over-attribution: {source}"
            );
        }
    }
    assert!(checked_sources > 0 && checked_sources <= 4 && checked_bytes <= 4096);
    backend.close();
    backend.shutdown().await?;
    f.assert_sources_unchanged()?;
    Ok(())
}

#[tokio::test]
async fn combined_subset_refuses_ambiguous_followup_and_routes_one_index() -> Result<()> {
    let f = Fixture::new(true)?;
    let _service = f.start().await?;
    let backend = f.resolve(&f.session).await?;
    // native read: deliberate ambiguity and invalid selectors run exactly once.
    for arguments in [
        json!({"path":"api/policy.md"}),
        json!({"path":"api/policy.md","index_ids":[f.indexes[0],f.indexes[1]]}),
    ] {
        let response = backend
            .call(
                "airk_file_info".into(),
                arguments.as_object().unwrap().clone(),
            )
            .await?;
        assert_eq!(
            response["isError"], true,
            "ambiguous origin was guessed: {response}"
        );
    }
    let narrowed = json!({"query":"boundaryneedle","mode":"lexical","project_ids":[f.projects[0]],"index_ids":[f.indexes[0]],"limit":4,"max_bytes":4096,"verification":"off","response_mode":"full"});
    let response = native_read(backend.as_ref(), "airk_search", &narrowed).await?;
    assert_ne!(
        response["isError"], true,
        "explicit narrow selection failed: {response}"
    );
    let value = body(&response)?;
    assert_eq!(
        value["members"].as_array().context("members absent")?.len(),
        1
    );
    // The one-index window over the same membership atoms is the singleton
    // native read of that member.
    let direct: std::sync::Arc<dyn airk_mcp::remote::RemoteTools> = pipe::PipeTools::window(
        &f.control,
        f.window_for(&SessionScope {
            project_ids: vec![f.projects[0]],
            index_ids: Some(vec![f.indexes[0]]),
        })
        .await?,
    );
    let mut direct_arguments = narrowed.clone();
    direct_arguments
        .as_object_mut()
        .unwrap()
        .remove("project_ids");
    direct_arguments
        .as_object_mut()
        .unwrap()
        .remove("index_ids");
    let direct_result = native_read(direct.as_ref(), "airk_search", &direct_arguments).await?;
    assert_parity(
        "one-index routing",
        &without_window_scope(member_body(&value, &value["members"][0])?),
        &without_window_scope(body(&direct_result)?),
    )?;
    direct.close();
    direct.shutdown().await?;
    let untouched = ProjectLease::acquire(&f.control, f.registrations[1].binding)?;
    drop(untouched);
    backend.close();
    backend.shutdown().await?;
    f.assert_sources_unchanged()?;
    Ok(())
}

#[tokio::test(start_paused = true)]
async fn fixed_window_owner_settles_an_outstanding_renewal_and_surfaces_its_first_refusal()
-> Result<()> {
    for refusal in [false, true] {
        let started = tokio::sync::Notify::new();
        let reply = tokio::sync::Notify::new();
        let (end_work, work_done) = tokio::sync::oneshot::channel();
        let cadence = Duration::from_secs(10);
        let owned = pipe::renew_during(cadence, async { Ok(work_done.await?) }, || async {
            started.notify_one();
            reply.notified().await;
            ensure!(!refusal, "window_unknown");
            Ok(())
        });
        tokio::pin!(owned);
        tokio::select! {
            biased;
            _ = &mut owned => anyhow::bail!("owner settled before its first tick"),
            _ = std::future::ready(()) => {}
        }
        tokio::time::advance(cadence).await;
        tokio::select! {
            biased;
            _ = &mut owned => anyhow::bail!("owner lost outstanding work"),
            _ = started.notified() => {}
        }
        end_work.send(17).unwrap();
        tokio::select! {
            biased;
            _ = &mut owned => anyhow::bail!("owner discarded its outstanding W2"),
            _ = std::future::ready(()) => {}
        }
        reply.notify_one();
        if refusal {
            assert_eq!(owned.await.unwrap_err().to_string(), "window_unknown");
        } else {
            assert_eq!(owned.await?, 17);
        }
    }
    Ok(())
}

#[tokio::test]
async fn partial_corpus_refusals_match_after_the_session_window_is_replaced() -> Result<()> {
    let mut f = Fixture::new(true)?;
    f.session.project_ids = f.projects.clone();
    let _service = f.start().await?;
    let old = f.session_window().await?;
    let mut previous_instance = old.clone();
    previous_instance.service_instance = Incarnation::from_bytes([0; 16]);
    assert_ne!(previous_instance.service_instance, old.service_instance);
    let fixed = pipe::renew(&f.control, &previous_instance)
        .await
        .unwrap_err();
    assert_eq!(
        fixed.to_string(),
        "window was not renewed: service_instance_changed"
    );
    assert!(!pipe::renew_if_known(&f.control, &previous_instance).await?);
    let mut wrong_lease = old.clone();
    wrong_lease.lease = airk_core::service::WindowLease::from_bytes([0; 32]);
    let invalid = pipe::renew_if_known(&f.control, &wrong_lease)
        .await
        .unwrap_err();
    assert!(
        invalid.to_string().contains("window_lease_invalid"),
        "{invalid}"
    );
    pipe::close_window(&f.control, &old).await?;
    let args = json!({"project_ids":f.projects[..2],"index_ids":[f.indexes[0]],"member_availability":"require","response_mode":"full"});
    let closed = pipe_read(&f, old.tool_selection(), "airk_status", &args).await?;
    let refused = json!({"status":"failure","code":"window_unknown"});
    assert_eq!(closed.unwrap_err(), refused);
    let (code, stdout, stderr) = airkctl_routed(
        &f,
        Some(&old),
        &[
            "--output",
            "json",
            "tools",
            "call",
            "airk_status",
            "--args",
            &args.to_string(),
        ],
    )
    .await?;
    assert_ne!(code, 0);
    assert!(stdout.is_empty(), "{stdout}");
    let diagnostic: Value = serde_json::from_str(&stderr)?;
    assert_eq!(diagnostic["code"], "window_unknown");
    assert_eq!(diagnostic["native"], refused);
    for tool in ["airk_status", "airk_diagnostics"] {
        let (native, cli) = f.session_read_pair(tool, &args).await?;
        let current = f.session_window().await?;
        assert_ne!(current.window_id, old.window_id);
        let expected = json!({
            "error":{"code":"scoped_read_unavailable","retryable":false,"query_submitted":false,"query_replay_safe":false},
            "requested_scope":{"confirmed":false,"selection":{"scope_identity":current.scope_identity,
                "window_scope_selection":current.selection}}
        });
        assert_eq!(body(&native)?, expected, "{tool} native");
        assert_eq!(body(&cli)?, expected, "{tool} CLI");
    }

    let missing = f.control.join("missing-renewal-endpoint");
    assert!(pipe::renew_if_known(&missing, &old).await.is_err());
    let mut reasons = Vec::new();
    for entry in fs::read_dir(pipe::renewal_receipt_directory(&old)?)? {
        let raw = fs::read_to_string(entry?.path())?;
        assert!(!raw.contains(old.lease.as_str()) && !raw.contains(wrong_lease.lease.as_str()));
        let report: Value = serde_json::from_str(&raw)?;
        assert_eq!(report["window_id"], json!(old.window_id));
        let reason = &report["reason"];
        let at_open = if reason["code"] == "service_instance_changed" {
            previous_instance.service_instance
        } else {
            old.service_instance
        };
        assert_eq!(report["service_instance_at_open"], json!(at_open));
        assert_eq!(report["catalog_revision"], json!(old.catalog_revision));
        assert!(report["open_ttl_ms"].as_u64().is_some_and(|ms| ms > 0));
        for key in [
            "ms_since_fixture_lease_ack_at_start",
            "request_elapsed_ms",
            "observed_unix_ms",
        ] {
            assert!(report[key].is_u64(), "missing {key}");
        }
        if matches!(
            reason["code"].as_str(),
            Some("window_unknown" | "service_instance_changed")
        ) {
            assert_eq!(
                report["service_instance_after_refusal"],
                json!(old.service_instance)
            );
        }
        if reason["status"] == "transport_error" {
            assert!(reason["detail"].as_str().is_some_and(|s| !s.is_empty()));
            reasons.push("transport_error".to_owned());
        } else {
            assert_eq!(reason["status"], "failure");
            reasons.push(
                reason["code"]
                    .as_str()
                    .context("renewal failure code")?
                    .to_owned(),
            );
        }
    }
    reasons.sort();
    assert_eq!(
        reasons,
        [
            "service_instance_changed",
            "service_instance_changed",
            "transport_error",
            "window_lease_invalid",
            "window_unknown"
        ]
    );
    Ok(())
}

#[tokio::test]
async fn all_native_read_families_keep_complete_results_through_cli_and_mcp() -> Result<()> {
    let mut f = Fixture::new(true)?;
    f.session.project_ids = f.projects.clone();
    let rust = "// SPDX-License-Identifier: Apache-2.0\nuse std::fmt;\npub struct BoundarySession;\npub fn boundaryneedle() -> usize { std::mem::size_of::<BoundarySession>() }\n";
    for registration in f.registrations.iter().take(2) {
        fs::write(Path::new(&registration.root).join("api/types.rs"), rust)?;
        airk_kernel::Kernel::open_service_collection(
            &registration.root,
            Some(registration.data_root.clone().into()),
            &registration.collection,
        )?
        .index()?;
    }
    let _service = f.start().await?;
    let mut mcp = McpSession::start(&f)?;
    let cases = [
        (
            "airk_symbols",
            json!({"name":"BoundarySession","limit":4,"max_bytes":4096}),
            false,
        ),
        (
            "airk_code_facts",
            json!({"name":"BoundarySession","kind":"definition","limit":4,"max_bytes":4096}),
            false,
        ),
        (
            "airk_document_facts",
            json!({"kind":"section","limit":4,"max_bytes":4096}),
            false,
        ),
        (
            "airk_symbols",
            json!({"language":"klingon","limit":4,"max_bytes":4096}),
            false,
        ),
        (
            "airk_code_facts",
            json!({"kind":"bogus_kind","limit":4,"max_bytes":4096}),
            false,
        ),
        (
            "airk_document_facts",
            json!({"kind":"bogus_kind","limit":4,"max_bytes":4096}),
            false,
        ),
        (
            "airk_references",
            json!({"name":"boundaryneedle","limit":4,"max_bytes":4096}),
            false,
        ),
        (
            "airk_list_files",
            json!({"prefix":"api/","limit":4,"max_bytes":4096}),
            false,
        ),
        ("airk_status", json!({}), false),
        ("airk_diagnostics", json!({}), false),
        (
            "airk_capabilities",
            json!({"adapter":"markdown","rich":false}),
            false,
        ),
        ("airk_file_info", json!({"path":"api/types.rs"}), true),
        (
            "airk_read_file",
            json!({"path":"api/types.rs","start_line":1,"end_line":4,"max_bytes":1024}),
            true,
        ),
        (
            "airk_context",
            json!({"path":"api/types.rs","line":3,"before":1,"after":1,"max_bytes":1024}),
            true,
        ),
        (
            "airk_imports",
            json!({"path":"api/types.rs","limit":4,"max_bytes":4096}),
            true,
        ),
        (
            "airk_outline",
            json!({"path":"api/types.rs","limit":4,"max_bytes":4096}),
            true,
        ),
        (
            "airk_relationships",
            json!({"symbol":"file:api/types.rs","direction":"outgoing","limit":4,"max_bytes":4096}),
            true,
        ),
        (
            "airk_relationships",
            json!({"symbol":"file:api/types.rs","direction":"outgoing","limit":1,"max_bytes":4096}),
            true,
        ),
    ];
    let mut observations = Vec::new();
    let mut failures = Vec::new();
    for (offset, (tool, mut arguments, single)) in cases.into_iter().enumerate() {
        arguments["response_mode"] = json!("full");
        if !matches!(
            tool,
            "airk_status" | "airk_diagnostics" | "airk_capabilities"
        ) {
            arguments["verification"] = json!("off");
        }
        let expected_indexes = if matches!(tool, "airk_status" | "airk_diagnostics") {
            arguments["project_ids"] = json!([f.projects[2]]);
            arguments["index_ids"] = json!([f.indexes[2]]);
            vec![f.indexes[2]]
        } else if single {
            arguments["project_ids"] = json!([f.projects[0]]);
            arguments["index_ids"] = json!([f.indexes[0]]);
            vec![f.indexes[0]]
        } else {
            arguments["project_ids"] = json!(f.projects[..2]);
            arguments["index_ids"] = json!(f.indexes[..2]);
            f.indexes[..2].to_vec()
        };
        // Collect every family result before reporting a shared contract or
        // framing failure; no symptom is hidden by abandoning later families.
        let (native, cli) = f.session_read_pair(tool, &arguments).await?;
        // U110: MCP names the same indexes per call and reads them whole on
        // the open path; it compares with the same open read through the pipe.
        let wire = match mcp
            .open_parity(
                &f,
                10 + offset as u64,
                tool,
                &arguments,
                &format!("{tool} MCP open"),
            )
            .await
        {
            Ok((wire, _)) => wire,
            Err(error) => {
                failures.push(format!("{tool}: MCP open read: {error:#}"));
                Value::Null
            }
        };
        let native_body =
            body(&native).with_context(|| format!("{tool}: native observed result"))?;
        let cli_body = body(&cli).with_context(|| format!("{tool}: CLI result"))?;
        let mcp_body = if wire.is_null() {
            Value::Null
        } else {
            body(&wire["result"]).with_context(|| format!("{tool}: MCP result"))?
        };
        // Equivalent error envelopes prove parity but cannot qualify this
        // positive read matrix. Every selected member must actually serve the
        // canonical handler; intentional member failures have separate tests.
        for (route, observed) in [("native", &native_body), ("CLI", &cli_body)] {
            let Some(members) = observed["members"].as_array() else {
                let path = save_replies(tool, &json!({"route":route,"raw_result":observed}))?;
                failures.push(format!(
                    "{tool}: {route} member results absent; complete reply: {}",
                    path.display()
                ));
                continue;
            };
            let actual_ids = members
                .iter()
                .map(|member| member["index_id"].as_str())
                .collect::<Option<std::collections::BTreeSet<_>>>();
            let expected_ids = expected_indexes
                .iter()
                .map(ToString::to_string)
                .collect::<std::collections::BTreeSet<_>>();
            if members.len() != expected_ids.len()
                || actual_ids.as_ref().map(|ids| {
                    ids.iter()
                        .map(|id| (*id).to_string())
                        .collect::<std::collections::BTreeSet<_>>()
                }) != Some(expected_ids)
            {
                let path = save_replies(tool, &json!({"route":route,"raw_result":observed}))?;
                failures.push(format!(
                    "{tool}: {route} selected member identities differ; complete reply: {}",
                    path.display()
                ));
            }
            for member in members {
                if member["outcome"] != "complete" || member["is_error"] != false {
                    let path = save_replies(
                        tool,
                        &json!({"route":route,"member":member,"raw_result":observed}),
                    )?;
                    failures.push(format!(
                        "{tool}: {route} positive member {} did not complete: outcome={}, is_error={}; complete reply: {}",
                        member["index_id"], member["outcome"], member["is_error"], path.display()
                    ));
                }
            }
        }
        if tool == "airk_capabilities" && native["isError"] != true {
            let public_bytes = airk_core::index_catalog::encoded_size(
                &native,
                3 * airk_core::MAX_RESPONSE_BYTES + 4096,
            )?;
            assert!(
                public_bytes > airk_core::MAX_RESPONSE_BYTES,
                "the actual capabilities fixture must exercise its public wrapper above the native canonical limit"
            );
            airk_core::index_catalog::encoded_size(&native_body, airk_core::MAX_RESPONSE_BYTES)?;
            // body() already authenticated the original canonical delivery
            // digest. The larger public wrapper must not trigger truncation or
            // change the complete materialized native capability fields.
            for member in 0..2 {
                let materialized =
                    airk_core::combined_reads::shared_values::materialize_combined_member_result(
                        &native_body,
                        f.indexes[member],
                    )
                    .with_context(|| format!("capabilities: materialize member {member}"))?;
                let direct: std::sync::Arc<dyn airk_mcp::remote::RemoteTools> =
                    pipe::PipeTools::window(
                        &f.control,
                        f.window_for(&SessionScope {
                            project_ids: if member == 0 {
                                f.projects[..2].to_vec()
                            } else {
                                vec![f.projects[0]]
                            },
                            index_ids: Some(vec![f.indexes[member]]),
                        })
                        .await
                        .with_context(|| format!("capabilities: one-index window {member}"))?,
                    );
                let canonical = native_read(
                    direct.as_ref(),
                    tool,
                    &json!({"adapter":"markdown","rich":false,"response_mode":"full"}),
                )
                .await?;
                if let Some(difference) = parity_difference(
                    &format!("materialized capabilities member {member}"),
                    &without_window_scope(materialized),
                    &without_window_scope(body(&canonical).with_context(|| {
                        format!("capabilities member {member}: one-index window observation")
                    })?),
                )? {
                    failures.push(difference);
                }
                direct.close();
                direct.shutdown().await?;
            }
        }
        if native["isError"] == true || cli["isError"] == true || wire["result"]["isError"] == true
        {
            let path = save_replies(
                tool,
                &json!({"native":native_body,"cli":cli_body,"mcp":mcp_body}),
            )?;
            failures.push(format!(
                "{tool}: native/CLI/MCP error receipt; complete replies: {}",
                path.display()
            ));
        }
        if let Some(difference) =
            parity_difference(&format!("{tool} CLI"), &native_body, &cli_body)?
        {
            failures.push(difference);
        }
        if native_body["members"].as_array().map(Vec::len) != Some(expected_indexes.len()) {
            let path = save_replies(tool, &native_body)?;
            failures.push(format!(
                "{tool}: selected member outcomes missing; complete reply: {}",
                path.display()
            ));
        }
        observations.push((tool, native_body));
    }
    // Whole-index observations remain unavailable through partial A/B scopes.
    // Exercise those refusals separately from the full-root positive matrix.
    // (U110: an MCP read names whole indexes, so it has no partial scope.)
    for tool in ["airk_status", "airk_diagnostics"] {
        let arguments = json!({"project_ids":f.projects[..2],"index_ids":[f.indexes[0]],"member_availability":"require","response_mode":"full"});
        let (native, cli) = f.session_read_pair(tool, &arguments).await?;
        for (route, envelope) in [("native", &native), ("CLI", &cli)] {
            let observed = body(envelope)?;
            if envelope["isError"] != true
                || observed["error"]
                    != json!({
                        "code": "scoped_read_unavailable",
                        "query_replay_safe": false,
                        "query_submitted": false,
                        "retryable": false,
                    })
                || observed["requested_scope"]["confirmed"] != false
                || observed.get("members").is_some()
            {
                let path = save_replies(tool, envelope)?;
                failures.push(format!("{tool}: {route} partial scope did not preserve whole-index refusal; complete reply: {}", path.display()));
            }
        }
        assert_parity(
            &format!("{tool} partial CLI"),
            &body(&native)?,
            &body(&cli)?,
        )?;
    }
    for tool in [
        "airk_symbols",
        "airk_code_facts",
        "airk_document_facts",
        "airk_references",
        "airk_list_files",
    ] {
        let result = &observations
            .iter()
            .find(|(name, _)| *name == tool)
            .context("family observation missing")?
            .1;
        if result["ranking"].as_array().is_none_or(Vec::is_empty) {
            let path = save_replies(tool, result)?;
            failures.push(format!(
                "{tool}: original fixture produced no qualified evidence; complete reply: {}",
                path.display()
            ));
        }
    }
    f.assert_sources_unchanged()?;
    for registration in f.registrations.iter().take(2) {
        assert_eq!(
            fs::read_to_string(Path::new(&registration.root).join("api/types.rs"))?,
            rust
        );
    }
    ensure!(
        failures.is_empty(),
        "complete native family results failed:\n{}",
        failures.join("\n")
    );
    Ok(())
}

#[tokio::test]
async fn capabilities_plans_keep_complete_native_cli_and_mcp_results_above_read_frame() -> Result<()>
{
    const OUTPUT_BYTES: usize = 262144;
    let f = Fixture::new(true)?;
    let _service = f.start().await?;
    let mut mcp = McpSession::start(&f)?;
    for count in [1usize, 2] {
        let selection = json!({
            "project_ids":f.projects[..2],
            "index_ids":f.indexes[..count],
            "member_availability":"require"
        });
        let mut arguments = selection.clone();
        arguments["response_mode"] = json!("full");
        eprintln!(
            "actual {count}-member capabilities/parse transport iteration: direct native read"
        );
        let direct = native_read(
            f.resolve(&f.session).await?.as_ref(),
            "airk_capabilities",
            &arguments,
        )
        .await?;
        ensure!(
            direct["isError"] != true,
            "{count}-member direct capabilities failed: {direct}"
        );
        let expected =
            body(&direct).with_context(|| format!("{count}-member direct capability body"))?;
        eprintln!(
            "actual {count}-member direct capabilities with native delivery: {} bytes",
            serde_json::to_vec(&expected)?.len()
        );
        assert_eq!(
            expected["workbench"],
            airk_kernel::workbench::combined::operation_catalog(),
            "the full combined operation schemas must survive composition"
        );
        let request = json!({
            "schema":"airk.parse.request/1", "mode":"execute", "verification":"off",
            "project_ids":selection["project_ids"], "index_ids":selection["index_ids"],
            "member_availability":"require",
            "plan":{"steps":[{"id":"form","tool":"capabilities","args":{}}],
                    "output":{"view":"raw","max_bytes":OUTPUT_BYTES}}
        });
        let (native, cli) = f.session_read_pair("airk_parse", &request).await?;
        // U110: MCP names the same indexes per call (read whole) on the open
        // path. Use the actual MCP alias used by client hosts, retaining its
        // JSON-RPC envelope when checking the existing one-MiB transport bound,
        // and compare its complete plan with the same open read through the pipe.
        let (wire, _) = mcp
            .open_parity(
                &f,
                9000 + count as u64,
                "parse",
                &request,
                &format!("{count}-member capabilities plan MCP open"),
            )
            .await?;
        airk_core::index_catalog::encoded_size(&wire, 1024 * 1024)?;
        let envelope = &wire["result"];
        ensure!(
            envelope["isError"] != true,
            "MCP open capabilities plan failed: {envelope}"
        );
        let parsed = parse_body(envelope, OUTPUT_BYTES)
            .with_context(|| format!("MCP: {count}-member open capabilities plan"))?;
        let text: Value = serde_json::from_str(
            envelope["content"][0]["text"]
                .as_str()
                .context("parse text mirror missing")?,
        )?;
        assert_eq!(
            text, parsed,
            "MCP: complete text and structured replies differ"
        );
        assert_eq!(parsed["status"], "complete", "MCP: {parsed}");
        assert_eq!(parsed["executed"], true);
        assert_eq!(parsed["truncated"], false);
        for (route, envelope) in [("native", &native), ("CLI", &cli)] {
            ensure!(
                envelope["isError"] != true,
                "{route} capabilities plan failed: {envelope}"
            );
            let parsed = parse_body(envelope, OUTPUT_BYTES)
                .with_context(|| format!("{route}: {count}-member capabilities plan"))?;
            let text: Value = serde_json::from_str(
                envelope["content"][0]["text"]
                    .as_str()
                    .context("parse text mirror missing")?,
            )?;
            assert_eq!(
                text, parsed,
                "{route}: complete text and structured replies differ"
            );
            let bytes = airk_core::index_catalog::encoded_size(&parsed, OUTPUT_BYTES)?;
            ensure!(
                bytes > airk_core::MAX_RESPONSE_BYTES,
                "{route}: fixture did not exercise a plan larger than a native read frame"
            );
            assert_eq!(parsed["status"], "complete", "{route}: {parsed}");
            assert_eq!(parsed["schema"], airk_core::workbench::RESULT_SCHEMA);
            assert_eq!(parsed["executed"], true);
            assert_eq!(parsed["truncated"], false);
            assert_eq!(parsed["calls"], 1);
            assert_eq!(parsed["requires_input"], json!([]));
            assert_eq!(parsed["completeness"], json!([]));
            let steps = parsed["steps"].as_array().context("parse steps missing")?;
            assert_eq!(steps.len(), 1);
            assert_eq!(steps[0]["status"], "complete");
            assert_eq!(steps[0]["error"], Value::Null);
            let combined = body(&steps[0]["result"])?;
            assert_parity(
                &format!("{route}: {count}-member capabilities plan"),
                &expected,
                &combined,
            )?;
            assert_eq!(combined["truncated"], false);
            assert_eq!(combined["partial"], false);
            assert_eq!(combined["workbench"], expected["workbench"]);
            let members = combined["members"]
                .as_array()
                .context("capability members missing")?;
            assert_eq!(members.len(), count);
            for (position, member) in members.iter().enumerate() {
                assert_eq!(member["outcome"], "complete");
                assert_eq!(member["is_error"], false);
                let actual = member_body(&combined, member)?;
                let expected_member = member_body(&expected, &expected["members"][position])?;
                assert_parity(
                    &format!("{route}: complete capability member {position}"),
                    &expected_member,
                    &actual,
                )?;
            }
        }
    }
    f.assert_sources_unchanged()?;
    Ok(())
}

#[tokio::test]
async fn actual_query_scope_discovery_keeps_three_views_and_continuations_in_parity() -> Result<()>
{
    let f = Fixture::new(true)?;
    let _service = f.start().await?;
    let mut mcp = McpSession::start(&f)?;
    let mut id = 1000;
    for (view, mut arguments, expected_total) in [
        (
            "projects",
            json!({"view":"projects","limit":1,"max_bytes":16384}),
            2,
        ),
        (
            "indexes",
            json!({"view":"indexes","project_id":f.projects[0],"limit":1,"max_bytes":16384}),
            2,
        ),
        (
            "sources",
            json!({"view":"sources","project_id":f.projects[0],"index_id":f.indexes[0],"limit":1,"max_bytes":16384}),
            1,
        ),
    ] {
        // U110: MCP names whole indexes per call on the open path; each of
        // its pages (its own continuation) compares with the same open read
        // through the pipe.
        let mut open_arguments = arguments.clone();
        for page in 0..4 {
            let (wire, _) = mcp
                .open_parity(
                    &f,
                    id,
                    "query_scope",
                    &open_arguments,
                    &format!("query_scope {view} MCP open page {page}"),
                )
                .await?;
            id += 1;
            match body(&wire["result"])?["cursor"].as_str() {
                Some(cursor) => open_arguments["cursor"] = json!(cursor),
                None => break,
            }
        }
        let mut items = Vec::new();
        let mut cursors = std::collections::BTreeSet::new();
        loop {
            let (native, cli) = f.session_read_pair("airk_query_scope", &arguments).await?;
            ensure!(
                native["isError"] != true && cli["isError"] != true,
                "{view}: scoped discovery returned an error; complete replies: {}",
                save_replies(view, &json!({"native":native,"cli":cli}))?.display()
            );
            let result = body(&native)?;
            assert_parity(&format!("query_scope {view} CLI"), &result, &body(&cli)?)?;
            assert_eq!(result["schema"], "airk.query-scope/1");
            assert_eq!(result["count"], expected_total);
            assert_eq!(result["count_precision"], "exact_selected_scope");
            assert!(
                !result.to_string().contains(&f.projects[2].to_string()),
                "discovery exposed an unselected Project"
            );
            assert!(
                !result.to_string().contains(&f.indexes[2].to_string()),
                "discovery exposed an unselected index"
            );
            let page = result["items"]
                .as_array()
                .context("discovery items absent")?;
            assert_eq!(page.len(), 1, "discovery page limit was not preserved");
            items.extend(page.iter().cloned());
            match result["cursor"].as_str() {
                Some(cursor) => {
                    assert_eq!(result["truncated"], true);
                    ensure!(
                        cursors.insert(cursor.to_owned()) && cursors.len() <= 2,
                        "discovery cursor did not make bounded progress"
                    );
                    arguments["cursor"] = json!(cursor);
                }
                None => {
                    assert_eq!(result["truncated"], false);
                    break;
                }
            }
        }
        assert_eq!(items.len(), expected_total as usize);
        assert_eq!(
            items
                .iter()
                .map(Value::to_string)
                .collect::<std::collections::BTreeSet<_>>()
                .len(),
            items.len(),
            "discovery repeated a previous page item"
        );
    }
    // native read: deliberate out-of-session discovery is dispatched once.
    let denied = f
        .resolve(&f.session)
        .await?
        .call(
            "airk_query_scope".into(),
            json!({"view":"indexes","project_id":f.projects[2]})
                .as_object()
                .unwrap()
                .clone(),
        )
        .await?;
    assert_eq!(
        denied["isError"], true,
        "discovery widened the frozen connection selection"
    );
    for registration in &f.registrations {
        let untouched = ProjectLease::acquire(&f.control, registration.binding)?;
        drop(untouched);
    }
    f.assert_sources_unchanged()?;
    Ok(())
}

#[tokio::test]
async fn recommendations_keep_native_cli_mcp_parity_and_execute_copied_examples() -> Result<()> {
    let f = Fixture::new(true)?;
    let _service = f.start().await?;
    let mut mcp = McpSession::start(&f)?;
    let mut id = 4000;
    let mut subset_observations = Vec::new();
    for selection in [
        None,
        Some(
            json!({"project_ids":f.session.project_ids,"index_ids":[f.indexes[1]],"member_availability":"require"}),
        ),
    ] {
        let mut args =
            json!({"view":"recommendations","situation":"focused_task","max_bytes":65536});
        if let Some(selection) = selection {
            args["selection"] = selection;
        }
        let (native, cli) = f.session_read_pair("airk_query_scope", &args).await?;
        ensure!(
            native["isError"] != true && cli["isError"] != true,
            "advice failed: {native} {cli}"
        );
        // U110: MCP names whole indexes per call on the open path; its advice
        // compares with the same open read through the pipe.
        mcp.open_parity(&f, id, "query_scope", &args, "recommendations MCP open")
            .await?;
        id += 1;
        let result = body(&native)?;
        assert_eq!(result["schema"], "airk.recommendations/1");
        let instructions = result["instructions"]["text"]
            .as_str()
            .context("scope instructions absent")?;
        ensure!(
            instructions.contains("separate native management review"),
            "missing reviewed management guidance: {instructions}"
        );
        ensure!(
            !instructions.contains("pending P9/P10"),
            "obsolete management guidance: {instructions}"
        );
        assert_parity("recommendations CLI", &result, &body(&cli)?)?;
        let plan = json!({"schema":"airk.parse.request/1","mode":"execute","verification":"off","plan":{"schema":"airk.parse.plan/1","steps":[{"id":"advice","tool":"query_scope","args":args}]}});
        // The catalog session's Workbench plan runs through the combined CLI;
        // MCP's open plan compares with the open pipe.
        mcp.open_parity(
            &f,
            id,
            "parse",
            &plan,
            "recommendations Workbench plan MCP open",
        )
        .await?;
        id += 1;
        let parsed = f.cli("airk_parse", &plan).await?;
        ensure!(
            parsed["isError"] != true,
            "Workbench advisory plan failed: {parsed}"
        );
        let parsed_body = body(&parsed)?;
        assert_parity(
            "recommendations Workbench plan",
            &result,
            &body(&parsed_body["steps"][0]["result"])?,
        )?;
        if let Some(choice) = args.get("selection") {
            let slash = json!({"schema":"airk.parse.request/1","mode":"execute","verification":"off","text":format!("/query_scope recommendations --selection '{choice}' --situation focused_task --bytes 65536")});
            let cli = f.cli("airk_parse", &slash).await?;
            mcp.open_parity(&f, id, "parse", &slash, "recommendations slash MCP open")
                .await?;
            id += 1;
            ensure!(cli["isError"] != true, "CLI slash advice failed: {cli}");
            let plan = body(&cli)?;
            assert_parity(
                "recommendations slash CLI",
                &result,
                &body(&plan["steps"][0]["result"])?,
            )?;
        }
        assert_eq!(result["limits"]["evidence_queries"], 0);
        assert_eq!(
            result["instructions"]["examples"][1]["arguments"]["member_availability"],
            result["selected"]["member_availability"]
        );
        assert!(!result.to_string().contains(&f.indexes[2].to_string()));
        // Metadata-only advice must not acquire project worker leases.
        if id == 4002 {
            for registration in &f.registrations {
                drop(ProjectLease::acquire(&f.control, registration.binding)?);
            }
        }
        for example in result["instructions"]["examples"]
            .as_array()
            .context("scope examples absent")?
        {
            let name = example["name"]
                .as_str()
                .context("scope example tool absent")?;
            // U110: the copied examples name the catalog session's selectors;
            // they execute through the catalog session's CLI transport.
            let reply = f.cli(name, &example["arguments"]).await?;
            ensure!(
                reply["isError"] != true,
                "copied example rejected by actual transport: {reply}"
            );
        }
        // Original fixture judgments predate candidate output: this literal
        // matches permitted policy evidence, including in the one-index subset.
        let mut task = result["instructions"]["examples"][1]["arguments"].clone();
        task["query"] = json!("boundaryneedle");
        let reply = f.cli("airk_search", &task).await?;
        ensure!(
            reply["isError"] != true,
            "recommended task scope failed: {reply}"
        );
        let evidence = body(&reply)?;
        assert_eq!(
            evidence["selection"], result["selected"],
            "advisory and retrieval scopes diverged"
        );
        let members = evidence["members"]
            .as_array()
            .context("selected members absent")?;
        let ranking = evidence["ranking"]
            .as_array()
            .context("selected evidence absent")?;
        ensure!(
            !ranking.is_empty(),
            "useful fixture evidence absent from recommended scope: {evidence}"
        );
        assert_eq!(
            members.len(),
            result["selected"]["index_ids"].as_array().unwrap().len()
        );
        subset_observations.push(json!({"selected":result["selected"],"omitted_index_ids":result["omitted_index_ids"],"unique_members_read":members.len(),"returned_evidence_records":ranking.len(),"canonical_response_bytes":serde_json::to_vec(&evidence)?.len(),"mode":"lexical","verification":"off"}));
    }
    save_replies(
        "P8 useful subset observations",
        &json!({"scope":"Original fictional positive lexical fixture; selected and all available scope, not a general recall/latency/physical-I/O claim","cases":subset_observations}),
    )?;
    // Lifecycle/removal advice uses the same complete canonical body in all
    // transports. It offers a separate review and never prepares a mutation.
    for (situation, action) in [
        ("different_lifecycles", "use_query_scope"),
        ("never_index_path", "removal_pending"),
    ] {
        let args = json!({"view":"recommendations","situation":situation,"max_bytes":65536});
        let (native, cli) = f.session_read_pair("airk_query_scope", &args).await?;
        ensure!(
            native["isError"] != true && cli["isError"] != true,
            "management advice failed: {native} {cli}"
        );
        mcp.open_parity(
            &f,
            id,
            "query_scope",
            &args,
            "management recommendations MCP open",
        )
        .await?;
        id += 1;
        let result = body(&native)?;
        assert_eq!(result["cards"][0]["action"], action);
        let tradeoff = result["cards"][0]["tradeoff"]
            .as_str()
            .context("management tradeoff absent")?;
        ensure!(
            if action == "removal_pending" {
                tradeoff.contains("separate native review")
                    && tradeoff.contains("Advice does not prepare or apply")
            } else {
                tradeoff.contains("advice does not set one up")
            },
            "management review boundaries absent: {tradeoff}"
        );
        assert_parity("management recommendations CLI", &result, &body(&cli)?)?;
        let plan = json!({"schema":"airk.parse.request/1","mode":"execute","verification":"off","plan":{"schema":"airk.parse.plan/1","steps":[{"id":"advice","tool":"query_scope","args":args}]}});
        mcp.open_parity(
            &f,
            id,
            "parse",
            &plan,
            "management recommendations Workbench plan MCP open",
        )
        .await?;
        id += 1;
        let parsed = f.cli("airk_parse", &plan).await?;
        ensure!(
            parsed["isError"] != true,
            "management advisory plan failed: {parsed}"
        );
        let parsed_body = body(&parsed)?;
        assert_parity(
            "management recommendations Workbench plan",
            &result,
            &body(&parsed_body["steps"][0]["result"])?,
        )?;
        assert_eq!(result["limits"]["evidence_queries"], 0);
        assert_eq!(result["limits"]["source_scans"], 0);
        assert_eq!(result["limits"]["worker_probes"], 0);
    }
    for args in [
        json!({"view":"recommendations","selection":{"project_ids":[f.projects[2]],"index_ids":[f.indexes[2]]}}),
        json!({"view":"recommendations","max_bytes":1}),
        json!({"view":"recommendations","cursor":"stale"}),
    ] {
        // native read: deliberate invalid/budget calls must be observed once.
        let reply = f
            .resolve(&f.session)
            .await?
            .call("airk_query_scope".into(), args.as_object().unwrap().clone())
            .await?;
        ensure!(
            reply["isError"] == true,
            "invalid advice was accepted: {reply}"
        );
    }
    f.assert_sources_unchanged()?;
    Ok(())
}

#[tokio::test]
async fn report_keeps_successful_members_and_require_preserves_complete_failure() -> Result<()> {
    let f = Fixture::new(false)?;
    let _service = f.start().await?;
    let backend = f.resolve(&f.session).await?;
    let arguments = json!({"query":"boundaryneedle","mode":"lexical","project_ids":f.session.project_ids,"limit":8,"max_bytes":4096,"verification":"off","response_mode":"full","member_availability":"report"});
    let report = native_read(backend.as_ref(), "airk_search", &arguments).await?;
    let report_body = body(&report)?;
    assert_ne!(
        report["isError"], true,
        "report discarded a usable member: {report}"
    );
    assert_eq!(
        report_body["members"]
            .as_array()
            .context("members absent")?
            .len(),
        2
    );
    assert!(
        !report_body["ranking"]
            .as_array()
            .context("ranking absent")?
            .is_empty(),
        "usable evidence absent: {report}"
    );
    let mut required = arguments;
    required["member_availability"] = json!("require");
    let require = native_read(backend.as_ref(), "airk_search", &required).await?;
    assert_eq!(
        require["isError"], true,
        "require hid member failure: {require}"
    );
    let require_body = body(&require)?;
    assert_eq!(
        require_body["members"]
            .as_array()
            .context("require dropped member outcomes")?
            .len(),
        2
    );
    backend.close();
    backend.shutdown().await?;
    f.assert_sources_unchanged()?;
    Ok(())
}

#[tokio::test]
async fn one_two_four_and_thirty_two_member_scopes_share_one_count_budget() -> Result<()> {
    let mut f = Fixture::with_indexes(true, 32)?;
    f.session.project_ids = f.projects.clone();
    let _service = f.start().await?;
    let backend = f.resolve(&f.session).await?;
    // Warm the one actually admitted worker through the same supported route.
    // The larger selections then measure budget/scope correctness, not a claim
    // of successful execution or latency for thirty-two dispatched children.
    for count in [1, 2, 4, 32] {
        let arguments = json!({
            "query":"boundaryneedle","mode":"lexical","project_ids":f.projects,
            "index_ids":f.indexes[..count],"limit":1,"max_bytes":1024,
            "verification":"off","response_mode":"full"
        });
        let response = native_read(backend.as_ref(), "airk_search", &arguments).await?;
        assert_ne!(
            response["isError"], true,
            "bounded {count}-member read failed: {response}"
        );
        let value = body(&response)?;
        let members = value["members"]
            .as_array()
            .context("member outcomes absent")?;
        assert_eq!(
            members.len(),
            count,
            "member omitted from explicit subset: {value}"
        );
        assert_eq!(
            members
                .iter()
                .filter(|member| member["outcome"] == "complete")
                .count(),
            1,
            "count budget was multiplied or readable member failed: {value}"
        );
        assert_eq!(
            members
                .iter()
                .filter(|member| member["outcome"] == "unqueried")
                .count(),
            count - 1,
            "zero count allocation was hidden: {value}"
        );
        assert_eq!(
            members
                .iter()
                .map(|member| member["allocation"]["limit"].as_u64().unwrap_or(u64::MAX))
                .sum::<u64>(),
            1
        );
        assert_eq!(
            members
                .iter()
                .map(|member| member["allocation"]["max_bytes"]
                    .as_u64()
                    .unwrap_or(u64::MAX))
                .sum::<u64>(),
            1024
        );
        assert_eq!(
            value["ranking"].as_array().context("ranking absent")?.len(),
            1
        );
        assert_eq!(
            value["publication_vector"]["members"]
                .as_array()
                .context("publication vector absent")?
                .len(),
            count
        );
        assert!(
            value.get("publication").is_none(),
            "combined read invented a scalar publication"
        );
    }
    for registration in f.registrations.iter().skip(1) {
        let untouched = ProjectLease::acquire(&f.control, registration.binding)?;
        drop(untouched);
    }
    backend.close();
    backend.shutdown().await?;
    f.assert_sources_unchanged()?;
    Ok(())
}

#[cfg(feature = "local-inference")]
async fn wait_fixture_job(f: &Fixture, id: Sha256Digest) -> Result<airk_core::service::JobRecord> {
    let mut changes = combined_reads::fixture_changes::FixtureChanges::watch(&f.control)?;
    let deadline = Instant::now() + airk_host::test_support::scaled_wait(Duration::from_secs(90));
    loop {
        let response = crate::common::registry::request_until(
            &f.control,
            None,
            ControlMethod::Job { id },
            deadline.into(),
        )
        .await?;
        let ControlResponse::Job { job } = response else {
            anyhow::bail!(
                "native fixture job observation refused: {}",
                serde_json::to_string(&response)?
            );
        };
        if job.outcome.is_some() {
            return Ok(job);
        }
        ensure!(
            Instant::now() < deadline,
            "native fixture job remained pending: {job:?}"
        );
        changes.changed(deadline).await.with_context(|| {
            format!("awaiting terminal record for {id}; last native job: {job:?}")
        })?;
    }
}

#[cfg(feature = "local-inference")]
async fn fixture_job(f: &Fixture, index: usize, kind: airk_core::service::JobKind) -> Result<()> {
    let prepared = f
        .native_cli(
            index,
            vec![
                "service".into(),
                "requests".into(),
                "--runtime-dir".into(),
                f.control
                    .to_str()
                    .context("control path must be UTF-8")?
                    .into(),
                "prepare".into(),
                "--kind".into(),
                kind.code().into(),
            ],
        )
        .await?;
    let nonce = prepared["prepared"]
        .as_str()
        .context("native prepared request key missing")?;
    let response = f
        .native_cli(
            index,
            vec![
                "service".into(),
                "requests".into(),
                "--runtime-dir".into(),
                f.control
                    .to_str()
                    .context("control path must be UTF-8")?
                    .into(),
                "retry".into(),
                nonce.into(),
            ],
        )
        .await?;
    let response: ControlResponse = serde_json::from_value(response)?;
    let ControlResponse::Job { job } = response else {
        anyhow::bail!(
            "native fixture job was not acknowledged: {}",
            serde_json::to_string(&response)?
        );
    };
    let job = wait_fixture_job(f, job.id).await?;
    ensure!(
        matches!(
            job.outcome,
            Some(airk_core::service::JobOutcome::Succeeded { .. })
        ),
        "native fixture job failed: {job:?}"
    );
    Ok(())
}

#[cfg(any(
    feature = "local-inference",
    all(windows, debug_assertions, feature = "test-i4-fixture"),
))]
async fn fixture_pause(f: &Fixture, index: usize, paused: bool) -> Result<()> {
    let response = crate::common::registry::request(
        &f.control,
        ControlMethod::Pause {
            project: f.registrations[index].binding,
            paused,
        },
    )
    .await?;
    ensure!(
        matches!(&response,ControlResponse::Registered { project } if project.paused==paused),
        "native fixture pause was not acknowledged: {}",
        serde_json::to_string(&response)?
    );
    Ok(())
}

#[cfg(feature = "local-inference")]
async fn fixture_install_model(f: &Fixture, index: usize, model: &Path) -> Result<()> {
    let draft = f.owner.path().join(format!("install-model-{index}.json"));
    fs::write(
        &draft,
        serde_json::to_vec(&json!({"operation":"install_model","directory":model}))?,
    )?;
    let response = f
        .native_cli(
            index,
            vec![
                "configure".into(),
                "--file".into(),
                draft
                    .to_str()
                    .context("model draft path must be UTF-8")?
                    .into(),
            ],
        )
        .await?;
    let response: ControlResponse = serde_json::from_value(response)?;
    let ControlResponse::Job { job } = response else {
        anyhow::bail!(
            "native model configuration not acknowledged: {}",
            serde_json::to_string(&response)?
        );
    };
    let job = wait_fixture_job(f, job.id).await?;
    ensure!(
        matches!(
            job.outcome,
            Some(airk_core::service::JobOutcome::Succeeded { .. })
        ),
        "native model configuration failed: {job:?}"
    );
    Ok(())
}

#[cfg(feature = "local-inference")]
#[tokio::test]
async fn actual_helper_outage_keeps_fresh_selected_source_publications_under_fanout() -> Result<()>
{
    use airk_core::readiness::DefaultSearchPolicy;
    use airk_core::service::JobKind;
    let f = Fixture::with_inference()?;
    // Configure the saved policy before the native owner starts. Provisioning
    // below still goes through actual service configuration and the in-process provider.
    for registration in f.registrations.iter().take(2) {
        let kernel = airk_kernel::Kernel::open_service_collection(
            &registration.root,
            Some(registration.data_root.clone().into()),
            &registration.collection,
        )?;
        kernel.configure_vectors(true)?;
        kernel.set_default_semantic_search_policy(DefaultSearchPolicy::PartialHybrid)?;
    }
    let model = f.owner.path().join("outage-model");
    fs::create_dir(&model)?;
    fs::write(
        model.join("vocabulary.json"),
        br#"{"boundaryneedle":[1.0,0.0],"freshpublicationmarker":[1.0,0.0]}"#,
    )?;
    fs::write(
        model.join("model.json"),
        serde_json::to_vec(&json!({
            "schema":1,"name":"original-combined-outage-fixture","license":"Apache-2.0","dimensions":2,
            "sha256":airk_cli::runtime_pair::digest_file(&model.join("vocabulary.json"))?
        }))?,
    )?;
    let _service = f.start().await?;
    for index in 0..2 {
        let response = crate::common::registry::request(
            &f.control,
            ControlMethod::ConfigureWatch {
                project: f.registrations[index].binding,
                enabled: false,
            },
        )
        .await?;
        ensure!(
            matches!(response, ControlResponse::Watch { .. }),
            "native fixture watcher disable failed"
        );
        fixture_pause(&f, index, false).await?;
        fixture_install_model(&f, index, &model).await?;
        fixture_job(&f, index, JobKind::Index).await?;
        fixture_job(&f, index, JobKind::Vectors).await?;
        fixture_pause(&f, index, true).await?;
    }
    let backend = f.resolve(&f.session).await?;
    let vector_args = json!({"query":"boundaryneedle","mode":"vector","project_ids":f.session.project_ids,"limit":4,"max_bytes":2048,
        "verification":"off","response_mode":"full","member_availability":"require"});
    let warm = native_read(backend.as_ref(), "airk_search", &vector_args).await?;
    assert_ne!(
        warm["isError"], true,
        "in-process provider never served the selected members: {warm}"
    );
    let warm = body(&warm)?;
    assert!(
        warm["ranking"]
            .as_array()
            .context("warm ranking absent")?
            .len()
            >= 2,
        "native vectors were not published: {warm}"
    );
    for member in warm["members"].as_array().context("warm members absent")? {
        let result = member_body(&warm, member)?;
        assert_eq!(result["execution"]["served_mode"], "vector");
        assert!(
            !result["hits"]
                .as_array()
                .context("warm member hits absent")?
                .is_empty(),
            "one selected member had no native vector evidence before helper stop"
        );
    }
    let helper =
        crate::common::registry::request(&f.control, ControlMethod::EmbeddingStatus).await?;
    let ControlResponse::EmbeddingStatus {
        available: true,
        worker: Some(worker),
        ..
    } = helper
    else {
        anyhow::bail!(
            "in-process provider was unavailable before deliberate stop: {}",
            serde_json::to_string(&helper)?
        );
    };
    let stopped = crate::common::registry::request(
        &f.control,
        ControlMethod::StopEmbedding {
            worker,
            force: true,
        },
    )
    .await?;
    // Stop is submitted exactly once. In-process FFI cannot be killed: an
    // accepted drain can outlive the acknowledgment budget. Observe its owned
    // retirement to completion without replaying an uncertain mutation.
    ensure!(
        matches!(&stopped,ControlResponse::EmbeddingStopped {worker:actual} if *actual==worker)
            || matches!(&stopped,ControlResponse::Failure{code} if code=="embedding_stop_outcome_unknown"),
        "exact provider stop was refused: {}",
        serde_json::to_string(&stopped)?
    );
    let deadline = tokio::time::Instant::now() + Duration::from_secs(30);
    loop {
        let observation = tokio::time::timeout_at(
            deadline,
            crate::common::registry::request(&f.control, ControlMethod::EmbeddingStatus),
        )
        .await??;
        match &observation {
            ControlResponse::EmbeddingStatus {
                available: false,
                worker: None,
                process_id: None,
                ..
            } => break,
            ControlResponse::EmbeddingStatus {
                worker: Some(current),
                ..
            } if *current == worker => {}
            ControlResponse::Failure { code } if code == "embedding_observation_busy" => {}
            _ => anyhow::bail!(
                "provider retirement changed ownership: {}",
                serde_json::to_string(&observation)?
            ),
        }
        ensure!(
            tokio::time::Instant::now() < deadline,
            "exact provider retirement did not settle: {}",
            serde_json::to_string(&observation)?
        );
        tokio::time::sleep_until(
            (tokio::time::Instant::now() + Duration::from_millis(25)).min(deadline),
        )
        .await;
    }
    let default_args = json!({"query":"boundaryneedle","project_ids":f.session.project_ids,"limit":4,"max_bytes":2048,
        "verification":"off","response_mode":"full","member_availability":"require"});
    let before = native_read(backend.as_ref(), "airk_search", &default_args).await?;
    assert_ne!(
        before["isError"], true,
        "saved partial-hybrid outage degraded to a member error: {before}"
    );
    let before = body(&before)?;
    for member in before["members"]
        .as_array()
        .context("outage members absent")?
    {
        let result = member_body(&before, member)?;
        assert_eq!(
            result["execution"],
            json!({"version":1,"requested_mode":"default","served_mode":"lexical",
            "incomplete":true,"incomplete_reason":"helper_unavailable"}),
            "outage receipt lost its native cause"
        );
    }
    let source = Path::new(&f.registrations[0].root).join("api/policy.md");
    let original = fs::read(&source)?;
    let changed = b"# boundaryneedle freshpublicationmarker\nNew captured fixture source under helper outage.\n";
    fs::write(&source, changed)?;
    fixture_pause(&f, 0, false).await?;
    fixture_job(&f, 0, JobKind::Index).await?;
    fixture_pause(&f, 0, true).await?;
    let after = native_read(backend.as_ref(), "airk_search", &default_args).await?;
    assert_ne!(
        after["isError"], true,
        "helper outage hid fresh lexical publication: {after}"
    );
    let after = body(&after)?;
    let before_vector = before["publication_vector"]["members"]
        .as_array()
        .context("before vector absent")?;
    let after_vector = after["publication_vector"]["members"]
        .as_array()
        .context("after vector absent")?;
    assert_ne!(
        before_vector[0]["publication"]["token"], after_vector[0]["publication"]["token"],
        "edited selected index did not publish fresh evidence"
    );
    assert_eq!(
        before_vector[1]["publication"]["token"], after_vector[1]["publication"]["token"],
        "unmodified selected member was republished"
    );
    let mut saw_changed = false;
    for member in after["members"]
        .as_array()
        .context("fresh members absent")?
    {
        let result = member_body(&after, member)?;
        assert_eq!(result["execution"]["requested_mode"], "default");
        assert_eq!(result["execution"]["served_mode"], "lexical");
        assert_eq!(
            result["execution"]["incomplete_reason"],
            "helper_unavailable"
        );
        for hit in result["hits"].as_array().context("fresh hits absent")? {
            if member["index_id"] == json!(f.indexes[0])
                && hit["citation"]["path"] == "api/policy.md"
            {
                assert_eq!(
                    hit["citation"]["content_hash"],
                    airk_cli::runtime_pair::digest_file(&source)?
                );
                assert!(
                    hit["text"]
                        .as_str()
                        .context("fresh text absent")?
                        .contains("freshpublicationmarker")
                );
                saw_changed = true;
            }
        }
    }
    assert!(
        saw_changed,
        "fresh selected source disappeared from the combined ranking: {after}"
    );
    assert_eq!(
        fs::read(&source)?,
        changed,
        "a read changed the intentionally edited fixture source"
    );
    // native read: strict semantic requests execute once after the deliberate
    // helper stop; the typed unavailable result never authorizes query replay.
    let strict = backend
        .call(
            "airk_search".into(),
            vector_args.as_object().unwrap().clone(),
        )
        .await?;
    assert_eq!(
        strict["isError"], true,
        "explicit semantic mode silently degraded: {strict}"
    );
    let strict_body = body(&strict)?;
    for member in strict_body["members"]
        .as_array()
        .context("strict member failures absent")?
    {
        assert_eq!(member["outcome"], "failed");
        assert_eq!(
            member_body(&strict_body, member)?["error"]["code"],
            "helper_unavailable"
        );
    }
    let untouched = ProjectLease::acquire(&f.control, f.registrations[2].binding)?;
    drop(untouched);
    backend.close();
    backend.shutdown().await?;
    drop(_service);
    // Restore only the explicitly modified original fixture after all owners
    // drain. This is fixture cleanup, not an indexed refresh or rollback.
    fs::write(&source, original)?;
    f.assert_sources_unchanged()?;
    Ok(())
}

#[test]
fn comparison_normalizes_only_validated_member_verification_elapsed_windows() -> Result<()> {
    use airk_core::verification::{
        VerificationBudget, VerificationCounts, VerificationLimits, VerificationMode,
        VerificationReceipt,
    };
    let index = IndexId::from_identity(Incarnation::from_bytes([71; 16]));
    let allocation = airk_core::combined_reads::MemberAllocation {
        index_id: index,
        limit: 1,
        max_bytes: 4096,
        deadline_ms: 30_000,
        verification_max_sources: 8,
        verification_max_bytes: 16 << 20,
        verification_deadline_ms: 2000,
    };
    let receipt = VerificationReceipt {
        schema: "airk.saved-source-verification/1".into(),
        method: "sha256-full-saved-source/1".into(),
        mode: VerificationMode::Report,
        status: "verified".into(),
        scope_digest: Sha256Digest::from_bytes([72; 32]),
        selection_digest: Sha256Digest::from_bytes([73; 32]),
        observed_from_unix_ms: 1,
        observed_to_unix_ms: 2,
        publication_fence: "current".into(),
        inventory_complete: true,
        all_references_accounted: true,
        source_rows_omitted: 0,
        requirements_satisfied: Some(true),
        counts: VerificationCounts::default(),
        limits: VerificationLimits::from(VerificationBudget {
            mode: VerificationMode::Report,
            max_sources: 8,
            max_bytes: 16 << 20,
            deadline_ms: 2000,
        }),
        origins: vec![],
        sources: vec![],
        references: vec![],
        qualifications: vec![],
        error: None,
    };
    let raw = json!({"schema":"airk.combined-read/1", "members":[{
    "index_id":index,"allocation":allocation,"result":{
        "source_verification":receipt,
        "citation":{"path":"allowed.rs","sha256":Sha256Digest::from_bytes([74;32])},
        "quota":{"used_bytes":7,"reserved_bytes":11},
        "deadline_ms":17
    }}]});
    let unchanged = raw.clone();
    let mut slower = raw.clone();
    slower["members"][0]["result"]["source_verification"]["limits"]["deadline_ms"] = json!(1999);
    slower["members"][0]["result"]["source_verification"]["limits"]["effective_deadline_ms"] =
        json!(1998);
    let mut expected = raw.clone();
    normalize_member_verification_timing(&mut expected)?;
    normalize_member_verification_timing(&mut slower)?;
    assert_eq!(expected, slower);
    assert_eq!(raw, unchanged, "actual received reply was changed");
    for (pointer, invalid) in [
        (
            "/members/0/result/source_verification/limits/deadline_ms",
            json!(2001),
        ),
        (
            "/members/0/result/source_verification/limits/effective_deadline_ms",
            json!(2001),
        ),
        (
            "/members/0/result/source_verification/limits/max_sources",
            json!(9),
        ),
        (
            "/members/0/result/source_verification/limits/max_bytes",
            json!((16 << 20) + 1),
        ),
        (
            "/members/0/allocation/index_id",
            json!(IndexId::from_identity(Incarnation::from_bytes([75; 16]))),
        ),
        (
            "/members/0/allocation/verification_deadline_ms",
            json!(1999),
        ),
    ] {
        let mut crossed = raw.clone();
        *crossed
            .pointer_mut(pointer)
            .context("negative fixture pointer absent")? = invalid;
        assert!(
            normalize_member_verification_timing(&mut crossed).is_err(),
            "accepted {pointer}"
        );
    }
    // Source identities, outcomes, fixed allowances, quota and unrelated deadline
    // fields are semantic observations; valid timing normalization must retain them.
    for (pointer, changed) in [
        ("/members/0/result/citation/path", json!("crossed.rs")),
        (
            "/members/0/result/citation/sha256",
            json!(Sha256Digest::from_bytes([76; 32])),
        ),
        (
            "/members/0/result/source_verification/status",
            json!("requirements_unmet"),
        ),
        (
            "/members/0/result/source_verification/limits/hit",
            json!(["deadline"]),
        ),
        (
            "/members/0/result/source_verification/limits/max_sources",
            json!(7),
        ),
        (
            "/members/0/result/source_verification/limits/max_bytes",
            json!((16 << 20) - 1),
        ),
        ("/members/0/result/quota/reserved_bytes", json!(12)),
        ("/members/0/result/deadline_ms", json!(18)),
        (
            "/members/0/allocation/verification_deadline_ms",
            json!(2001),
        ),
    ] {
        let mut crossed = raw.clone();
        *crossed
            .pointer_mut(pointer)
            .context("semantic fixture pointer absent")? = changed;
        normalize_member_verification_timing(&mut crossed)?;
        assert_ne!(expected, crossed, "erased {pointer}");
    }
    Ok(())
}

#[path = "combined_reads/profile_families.rs"]
mod profile_families;

#[tokio::test]
async fn installed_single_index_scope_disclosure_matches_native_cli_mcp_and_workbench() -> Result<()>
{
    let f = Fixture::new(true)?;
    let _service = f.start().await?;
    let selected = SessionScope {
        project_ids: vec![f.projects[0]],
        index_ids: Some(vec![f.indexes[0]]),
    };
    let window = f.window_for(&selected).await?;
    let backend = pipe::PipeTools::window(&f.control, window.clone());
    let mut mcp = McpSession::start_scope(&f, http::Scope::indexes([f.indexes[0]]))?;
    for (id, args) in (2200..).zip([
        json!({"view":"projects"}),
        json!({"view":"indexes","project_id":f.projects[0]}),
        json!({"view":"sources","project_id":f.projects[0],"index_id":f.indexes[0]}),
        json!({"view":"recommendations"}),
    ]) {
        let direct = native_read(backend.as_ref(), "airk_query_scope", &args).await?;
        let canonical = body(&direct)?;
        assert_eq!(canonical["mode"], "frozen_single_index");
        assert_eq!(
            canonical["observed_selection"],
            json!({"project_ids":selected.project_ids,"index_ids":[f.indexes[0]]})
        );
        // U110: MCP names the one index per call on the open path (no grant
        // to disclose); it compares with the same open read through the pipe.
        mcp.open_parity(&f, id, "query_scope", &args, "installed scope MCP open")
            .await?;
        for (tool, arguments) in [
            ("airk_query_scope", args.clone()),
            (
                "airk_parse",
                json!({"schema":"airk.parse.request/1",
            "mode":"execute","verification":"off","plan":{"steps":[{"id":"scope","tool":"query_scope","args":args}]}}),
            ),
        ] {
            let mut command = Ctl::new();
            command
                .window(window.clone())
                .arg("--service-runtime-dir")
                .arg(&f.control)
                .args(["tools", "call", tool, "--args"])
                .arg(arguments.to_string());
            let output =
                tokio::task::spawn_blocking(move || read_retry::output(&mut command)).await??;
            ensure!(
                output.status.success(),
                "installed scope CLI refused: {}",
                String::from_utf8_lossy(&output.stderr)
            );
            let envelope: Value = serde_json::from_slice(&output.stdout)?;
            let response = body(&envelope)?;
            let actual = if tool == "airk_parse" {
                response["steps"][0]["result"].clone()
            } else {
                response
            };
            assert_parity("installed scope CLI/Workbench", &canonical, &actual)?;
        }
    }
    f.assert_sources_unchanged()?;
    Ok(())
}

#[tokio::test]
async fn exposed_code_facts_preserve_retained_producer_kind_and_language_labels() -> Result<()> {
    let owner = tempfile::tempdir()?;
    let root = owner.path().join("source");
    fs::create_dir(&root)?;
    let source = "pub struct ProducerRecord;\n";
    fs::write(root.join("producer.rs"), source)?;
    let kernel = airk_kernel::Kernel::open(&root, Some(owner.path().join("data")))?;
    kernel.configure_vectors(false)?;
    kernel.index()?;
    let store = airk_store::FileStore::new(
        kernel
            .data_dir()
            .join("collections-1.2")
            .join(kernel.collection()),
    );
    let scope = store
        .current_scope(kernel.root().to_str().unwrap(), kernel.collection())?
        .context("current fixture scope")?;
    let read = store.current_read(&scope)?;
    let prior = read.artifact("producer.rs")?.context("retained fixture")?;
    let configuration = read
        .collection_state()?
        .context("fixture collection configuration")?
        .configuration;
    let mut payload = store.load_extraction_payload(&prior)?;
    let mut profile = prior
        .retained
        .as_ref()
        .and_then(|retained| retained.profile.as_ref())
        .context("fixture extraction profile")?
        .clone();
    drop(read);
    ensure!(
        !payload.facts.is_empty(),
        "fixture native declaration missing"
    );
    for fact in &mut payload.facts {
        fact.kind = "producer_marker".into();
    }
    profile.language = "producer_language".into();
    let artifact = airk_core::binding::bind_payload(
        &payload,
        &profile,
        airk_core::binding::ArtifactBinding {
            path: &prior.path,
            source_hash: prior.content_hash.parse()?,
            source_bytes: prior.bytes,
        },
    )?;
    let quota = airk_store::quota::Quota::for_store(&store)?;
    let reservation = quota.reserve(kernel.collection(), 4 * 1024 * 1024)?;
    let writer = store.lock()?;
    let retained = store.retain_payload_with_budget_owned(
        &writer,
        &artifact,
        &payload,
        &profile,
        Some(source.as_bytes()),
        Some(&reservation),
    )?;
    airk_kernel::current::CurrentUpdater {
        store: &store,
        quota: &quota,
        scope: &scope,
        writer: &writer,
        reservation: &reservation,
        configuration: Some(&configuration),
    }
    .apply(
        &[airk_store::current::ArtifactChange::Upsert(Box::new(
            airk_store::current::CapturedInput::new(retained),
        ))],
        None,
    )?;
    drop(writer);
    drop(reservation);
    let args = json!({"kind":"producer_marker","language":"producer_language","compact":false,
        "verification":"off","response_mode":"full","limit":10,"max_bytes":16384});
    let mut tools = airk_mcp::local::LocalTools::new(kernel.clone()).await?;
    let reply = tools
        .call("airk_code_facts".into(), args.as_object().unwrap().clone())
        .await?;
    let actual: Value =
        serde_json::from_str(&reply.content[0].as_text().context("MCP JSON body")?.text)?;
    assert_ne!(reply.is_error, Some(true), "{actual}");
    assert!(
        actual["items"]
            .as_array()
            .is_some_and(|rows| !rows.is_empty()),
        "{actual}"
    );
    assert!(
        actual["items"]
            .as_array()
            .unwrap()
            .iter()
            .all(|row| row["kind"] == "producer_marker")
    );
    assert!(actual.get("filter_observations").is_none());
    tools.close().await?;
    assert_eq!(fs::read_to_string(root.join("producer.rs"))?, source);
    Ok(())
}

// Unified CLI/Explorer catalog. Decision 64 adds the exact document reader.
const CURRENT_CATALOG_TOOL_NAMES: [&str; 24] = [
    "capabilities",
    "code_facts",
    "covering_tests",
    "diagnostics",
    "document_facts",
    "file_info",
    "find_code",
    "find_definition",
    "find_identifier_occurrences",
    "help",
    "imports",
    "index_status",
    "list_indexed_files",
    "outline_file",
    "parse",
    "projects",
    "query_scope",
    "read_around",
    "read_document",
    "read_indexed_range",
    "related_code",
    "relationships",
    "search_passages",
    "session_map",
];

fn validate_current_catalog(document: &Value, canonical: &Value) -> Result<()> {
    let tools = document["tools"]
        .as_array()
        .context("current tools missing")?;
    let names: Vec<_> = tools.iter().map(|tool| tool["name"].as_str()).collect();
    ensure!(
        names == CURRENT_CATALOG_TOOL_NAMES.map(Some),
        "current CLI/Explorer catalog differs from the independent roster: {names:?}"
    );
    ensure!(
        document == canonical,
        "complete current catalog differs from native owner"
    );
    Ok(())
}

fn validate_current_catalog_text(text: &str, current: &Value) -> Result<()> {
    ensure!(
        text == airkctl::tools::list_text(current).context("current catalog text")?,
        "complete current catalog text differs"
    );
    Ok(())
}

#[test]
fn current_catalog_rejects_changed_or_unknown_definitions() -> Result<()> {
    let current = json!({"tools": airk_mcp::combined::public_catalog()});
    validate_current_catalog(&current, &current)?;
    for change in [
        "answer_schema",
        "answer_description",
        "answer_annotations",
        "retained_schema",
        "missing",
        "duplicate",
        "unknown",
    ] {
        let mut changed = current.clone();
        match change {
            "answer_schema" => changed["tools"][0]["inputSchema"] = json!({"type":"string"}),
            "answer_description" => changed["tools"][0]["description"] = json!("tampered"),
            "answer_annotations" => {
                changed["tools"][0]["annotations"] = json!({"readOnlyHint":false})
            }
            "retained_schema" => changed["tools"][1]["inputSchema"] = json!({"type":"string"}),
            "missing" => {
                changed["tools"].as_array_mut().unwrap().remove(0);
            }
            "duplicate" => {
                let answer = changed["tools"][0].clone();
                changed["tools"].as_array_mut().unwrap().insert(0, answer);
            }
            _ => changed["tools"][0]["name"] = json!("future_unknown"),
        }
        ensure!(
            validate_current_catalog(&changed, &current).is_err(),
            "{change}"
        );
    }
    let text = airkctl::tools::list_text(&current).context("catalog text")?;
    validate_current_catalog_text(&text, &current)?;
    ensure!(
        validate_current_catalog_text(&format!("{text}unreviewed_future_tool\n"), &current)
            .is_err()
    );
    Ok(())
}

// Exact owned roots only: never recursively search a result for familiar keys.
fn current_observations(value: &Value, timing: &[&str], request: bool) -> Result<Value> {
    use common::parity::strict::{Normalization, normalize};
    let mut rules = Normalization::default();
    for pointer in timing {
        if value.pointer(pointer).is_some() {
            rules.timing.push((*pointer).into());
        }
    }
    if request && let Some(id) = value.get("request_id") {
        let _: Incarnation =
            serde_json::from_value(id.clone()).context("native request observation")?;
        rules.identities.insert(
            "/request_id".into(),
            id.as_str().context("native request ID")?.into(),
        );
    }
    normalize(value, &rules).map_err(anyhow::Error::msg)
}

// Called only after decoding the owning PublicationVector or VerificationReceipt.
// This local typed interval rule does not widen generic strict parity policy.
fn current_interval_copy(raw: &Value) -> Result<Value> {
    let from = raw["observed_from_unix_ms"]
        .as_u64()
        .context("unsigned observation start")?;
    let to = raw["observed_to_unix_ms"]
        .as_u64()
        .context("unsigned observation end")?;
    ensure!(to >= from, "crossed native observation interval");
    let mut result = raw.clone();
    result["observed_from_unix_ms"] = json!("<native-interval-start>");
    result["observed_to_unix_ms"] = json!("<native-interval-end>");
    Ok(result)
}

fn current_member_copy(raw: &Value, status: bool) -> Result<Value> {
    // The caller establishes /members/N/result in airk.combined-read/1, or
    // the actual requested primitive's MCP body. Future/evidence objects are
    // never recursively interpreted as these owned headers.
    let mut result = current_observations(raw, &[], true)?;
    // The compact Status freshness is a state and a verification flag.
    // Preserve that exact shape. Only the dated observation has a clock.
    if let Some(freshness) = raw
        .get("freshness")
        .filter(|freshness| !status || freshness.get("observed_unix_ms").is_some())
    {
        let _: airk_core::changes::FreshnessObservation =
            serde_json::from_value(freshness.clone())?;
        result["freshness"] = current_observations(freshness, &["/observed_unix_ms"], false)?;
    }
    if let Some(receipt) = raw.get("source_verification")
        && receipt["schema"] == "airk.saved-source-verification/1"
    {
        let typed: airk_core::verification::VerificationReceipt =
            serde_json::from_value(receipt.clone())?;
        ensure!(
            typed.observed_to_unix_ms >= typed.observed_from_unix_ms,
            "crossed verification observation interval"
        );
        let mut comparison = current_interval_copy(receipt)?;
        let sources = comparison["sources"]
            .as_array_mut()
            .context("typed verification sources")?;
        for (row, observed) in sources.iter_mut().zip(&typed.sources) {
            ensure!(
                typed.observed_from_unix_ms <= observed.observed_from_unix_ms
                    && observed.observed_to_unix_ms <= typed.observed_to_unix_ms,
                "source verification observation outside the receipt interval"
            );
            *row = current_interval_copy(row)?;
        }
        result["source_verification"] = comparison;
    }
    if status
        && raw.get("observed_unix_ms").is_some()
        && raw.get("cache_age_ms").is_some()
        && raw.get("cached").is_some()
    {
        ensure!(
            raw["cached"].is_boolean()
                && raw["cache_age_ms"].as_u64().is_some_and(|age| age < 5000),
            "invalid native five-second Status cache observation"
        );
        result = current_observations(&result, &["/observed_unix_ms", "/cache_age_ms"], false)?;
        // Only this typed Status observer flag differs between independent
        // completed calls. Nested future.cached remains exact.
        result["cached"] = json!("<status-cache-observation>");
    }
    Ok(result)
}

fn current_body_copy(raw: &Value, status: bool) -> Result<Value> {
    if raw["schema"] != "airk.combined-read/1" {
        return current_member_copy(raw, status);
    }
    body(raw)?;
    airk_core::verification::validate_projection(raw)?;
    let mut logical = airk_core::combined_reads::materialize_combined_read(raw)?;
    normalize_member_verification_timing(&mut logical)?;
    if let Some(dictionary) = logical.get("shared_values") {
        ensure!(
            dictionary["schema"]
                == airk_core::combined_reads::shared_values::SHARED_CAPABILITY_SCHEMA
                || dictionary["schema"]
                    == airk_core::combined_reads::header_templates::HEADER_SCHEMA,
            "unknown comparison encoding dictionary"
        );
        logical.as_object_mut().unwrap().remove("shared_values");
    }
    let vector: airk_core::combined_reads::PublicationVector =
        serde_json::from_value(raw["publication_vector"].clone())?;
    vector.validate()?;
    logical["publication_vector"] = current_interval_copy(&raw["publication_vector"])?;
    // Core's logical codec intentionally detaches the wire receipt. Restore it
    // so unknown delivery fields still compare. Only the already-authenticated
    // digest of the independently dated raw body is an observation derivative.
    logical["delivery_observation"] = raw["delivery_observation"].clone();
    logical["delivery_observation"]["receipt"]["result_digest"] =
        json!("<authenticated-raw-observation-digest>");
    let deadline_ceiling = 120_000;
    for member in logical["members"]
        .as_array_mut()
        .context("current members")?
    {
        let allocation: airk_core::combined_reads::MemberAllocation =
            serde_json::from_value(member["allocation"].clone())?;
        ensure!(
            allocation.deadline_ms <= deadline_ceiling,
            "invalid original member allowance"
        );
        // Fixed count/byte/verification caps stay literal. The shared elapsed
        // request clock is validated and normalized at its exact owner below.
        *member = current_observations(member, &["/elapsed_ms"], false)?;
        member["result"] = current_member_copy(&member["result"], status)?;
    }
    normalize_member_allocation_timing(&mut logical)?;
    Ok(logical)
}

fn current_envelope_copy(raw: &Value, status: bool) -> Result<Value> {
    let mut result = raw.clone();
    if let Some(structured) = raw.get("structuredContent") {
        let normalized = current_body_copy(structured, status)?;
        // Only the explicit MCP duplicate at /content/0/text is decoded.
        // Other text blocks (including JSON-looking evidence) stay literal.
        let text = raw
            .pointer("/content/0/text")
            .and_then(Value::as_str)
            .context("native MCP text duplicate")?;
        let parsed: Value = serde_json::from_str(text)?;
        ensure!(
            parsed == *structured,
            "MCP text and structured native bodies differ"
        );
        result["content"][0]["text"] = normalized.clone();
        result["structuredContent"] = normalized;
    } else if raw["schema"] == "airk.combined-read/1" {
        result = current_body_copy(raw, status)?;
    }
    Ok(result)
}

#[test]
fn current_owned_intervals_preserve_unknown_fields_and_reject_invalid_windows() -> Result<()> {
    let original = json!({"observed_from_unix_ms":10,"observed_to_unix_ms":20,
        "future":{"observed_from_unix_ms":7,"elapsed_ms":9,"request_id":"evidence"}});
    let mut later = original.clone();
    later["observed_from_unix_ms"] = json!(30);
    later["observed_to_unix_ms"] = json!(40);
    assert_eq!(
        current_interval_copy(&original)?,
        current_interval_copy(&later)?
    );
    for pointer in [
        "/future/observed_from_unix_ms",
        "/future/elapsed_ms",
        "/future/request_id",
    ] {
        let mut changed = original.clone();
        *changed.pointer_mut(pointer).unwrap() = json!("different");
        assert_ne!(
            current_interval_copy(&original)?,
            current_interval_copy(&changed)?,
            "{pointer}"
        );
    }
    for (from, to) in [
        (json!(20), json!(19)),
        (json!(true), json!(20)),
        (json!(1), json!(null)),
        (json!(-1), json!(20)),
    ] {
        let mut invalid = original.clone();
        invalid["observed_from_unix_ms"] = from;
        invalid["observed_to_unix_ms"] = to;
        ensure!(current_interval_copy(&invalid).is_err());
    }
    Ok(())
}

#[test]
fn current_cli_observations_preserve_future_fields_and_stable_identities() -> Result<()> {
    let body = json!({"request_id":"11111111111111111111111111111111",
        "future":{"request_id":"opaque evidence ID","cached":false,"elapsed_ms":7},
        "content_hash":"aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
        "model_sha256":"bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb",
        "publication":"original-publication","revision":"original-revision","allocation":{"deadline_ms":17}});
    let envelope = |value: &Value| {
        json!({"isError":false,"content":[{"type":"text","text":value.to_string()},
        {"type":"text","text":"{\"request_id\":\"source text\",\"elapsed_ms\":19}"}],"structuredContent":value})
    };
    let original = current_envelope_copy(&envelope(&body), false)?;
    for pointer in [
        "/future/request_id",
        "/future/cached",
        "/future/elapsed_ms",
        "/content_hash",
        "/model_sha256",
        "/publication",
        "/revision",
        "/allocation/deadline_ms",
    ] {
        let mut changed = body.clone();
        *changed.pointer_mut(pointer).unwrap() = json!("different");
        assert_ne!(
            current_envelope_copy(&envelope(&changed), false)?,
            original,
            "{pointer}"
        );
    }
    let mut later = body.clone();
    later["request_id"] = json!("22222222222222222222222222222222");
    assert_eq!(current_envelope_copy(&envelope(&later), false)?, original);
    let status = json!({"observed_unix_ms":1,"cache_age_ms":0,"cached":false,"future":{"elapsed_ms":3,"cached":false}});
    let mut cached = status.clone();
    cached["observed_unix_ms"] = json!(2);
    cached["cache_age_ms"] = json!(4);
    cached["cached"] = json!(true);
    assert_eq!(
        current_member_copy(&status, true)?,
        current_member_copy(&cached, true)?
    );
    assert_ne!(
        current_member_copy(&status, false)?,
        current_member_copy(&cached, false)?
    );
    cached["future"]["cached"] = json!(true);
    assert_ne!(
        current_member_copy(&status, true)?,
        current_member_copy(&cached, true)?
    );
    let mut invalid = status.clone();
    invalid["cache_age_ms"] = json!(true);
    ensure!(current_member_copy(&invalid, true).is_err());
    Ok(())
}

fn ctl_outcome(
    code: Option<i32>,
    stdout: &[u8],
    stderr: &[u8],
    prefix: &str,
    status: bool,
) -> Result<Value> {
    let text = std::str::from_utf8(stdout)?;
    let stdout = match serde_json::from_str::<Value>(text) {
        Ok(value) => current_envelope_copy(&value, status)?,
        Err(_) => json!(text),
    };
    let stderr = std::str::from_utf8(stderr)?;
    let message = stderr
        .lines()
        .last()
        .unwrap_or_default()
        .strip_prefix(prefix)
        .unwrap_or_default();
    Ok(json!({"exit":code,"stdout":stdout,"message":message}))
}

#[test]
fn scored_and_busy_search_annotations_remain_distinct_in_cli_parity() -> Result<()> {
    use airk_core::workbench_scoring::{SEARCH_SCORING_META, SearchScoring};

    let scope = json!({"owner":"window","catalog_revision":2,"scope_identity":"ab".repeat(32)});
    let verified = json!({
        "state":"scored","availability":"verified","scope":scope,"profile_sha256":"ef".repeat(32),
        "ordinary_count":1,"eligible_count":1,"scored":[{"ordinary_rank":1,"score":0.75}]
    });
    let busy = json!({"state":"ordinary","reason":"busy","scope":scope});
    let outcome = |annotation: &Value| -> Result<Value> {
        let body = json!({"hits":[{"path":"probe.rs"}]});
        let envelope = json!({
            "isError":false,"content":[{"type":"text","text":body.to_string()}],
            "structuredContent":body,"_meta":{(SEARCH_SCORING_META):annotation}
        });
        let decoded = SearchScoring::from_tool_result(&envelope).context("typed annotation")?;
        assert_eq!(serde_json::to_value(decoded)?, *annotation);
        let actual = ctl_outcome(
            Some(0),
            &serde_json::to_vec(&envelope)?,
            &[],
            "airk: ",
            false,
        )?;
        assert_eq!(actual["stdout"]["_meta"][SEARCH_SCORING_META], *annotation);
        Ok(actual)
    };
    assert_eq!(
        first_difference(&outcome(&verified)?, &outcome(&busy)?, "").as_deref(),
        Some(
            "/stdout/_meta/airk.workbench.search-scoring~11/availability: field present on only one side"
        )
    );
    Ok(())
}

async fn search_provider_status(
    control: &std::path::Path,
) -> Result<airk_core::workbench_scoring::Status> {
    let reply = airk_cli::service_runtime::request(
        control,
        ControlMethod::WorkbenchScoring {
            request: airk_core::workbench_scoring::Request::Status,
        },
    )
    .await?;
    match reply {
        ControlResponse::WorkbenchScoring { scoring } => Ok(scoring),
        _ => anyhow::bail!("expected the service scoring status before Search"),
    }
}

/// Complete CURRENT CLI results equal the actual service's canonical handlers,
/// with reads routed through the session's window (the `airk session`
/// route). The nine command and refusal cases of the combined session
/// survive; its three `--project-ids/--index-ids` narrowing rows went with the
/// removed `--combined-session` selector. The old U95 fixture stays
/// historical and is neither replayed, recaptured nor normalized here.
#[tokio::test]
async fn airkctl_combined_reads_match_current_native_handlers() -> Result<()> {
    let f = Fixture::new(true)?;
    let _service = f.start().await?;
    let window = f.window_for(&f.session).await?;
    let control = f.control.to_str().context("control path")?.to_owned();
    let lexical = json!({"query":"boundaryneedle","mode":"lexical","limit":4,"max_bytes":4096,"verification":"off"}).to_string();
    let search = [
        "search",
        "boundaryneedle",
        "--mode",
        "lexical",
        "--limit",
        "12",
        "--max-bytes",
        "8192",
        "--verification",
        "off",
        "--output=json",
    ];
    let lines: Vec<Vec<&str>> = vec![
        vec!["tools", "list"],
        vec!["tools", "list", "--output=json"],
        vec!["tools", "help", "airk_search"],
        vec!["tools", "call", "airk_search", "--args", &lexical],
        vec![
            "tools",
            "call",
            "help",
            "--args",
            r#"{"topic":"workbench-what"}"#,
        ],
        search.to_vec(),
        vec!["files"],
        vec!["index", "status", "--output=json"],
        vec!["info", "api/policy.md"],
    ];
    // Prove the complete CURRENT service catalog before any historical replay.
    let current_catalog = match crate::common::registry::request(
        &f.control,
        ControlMethod::ToolsCatalog {
            detail: airk_core::service::ToolsCatalogDetail::List { schemas: true },
        },
    )
    .await?
    {
        ControlResponse::ToolsCatalog { document } => serde_json::from_str::<Value>(&document)?,
        _ => anyhow::bail!("current catalog request returned a non-catalog control response"),
    };
    let canonical_help = current_catalog["tools"]
        .as_array()
        .unwrap()
        .iter()
        .find(|tool| tool["name"] == "search_passages")
        .context("canonical Search definition")?;
    let mut failures = Vec::new();
    assert_eq!(
        lines.len(),
        9,
        "all remaining command/scope cases must survive"
    );
    for (case, line) in lines.iter().enumerate() {
        let full: Vec<&str> = ["--service-runtime-dir", &control]
            .into_iter()
            .chain(line.iter().copied())
            .collect();
        // Explicit independent input rows: shorthand commands must preserve the
        // same arguments and narrowing, not merely return plausible output.
        let mut native_search = None;
        let expected = if case == 0 {
            json!({"exit":0,"message":"","stdout":airkctl::tools::list_text(&current_catalog)})
        } else if case == 1 {
            json!({"exit":0,"message":"","stdout":current_catalog.clone()})
        } else if case == 2 {
            json!({"exit":0,"message":"","stdout":airkctl::tools::help_text(canonical_help,"airk_search")})
        } else {
            let (tool, arguments) = match case {
                3 => ("airk_search", serde_json::from_str::<Value>(&lexical)?),
                4 => ("help", json!({"topic":"workbench-what"})),
                5 => (
                    "airk_search",
                    json!({"query":"boundaryneedle","mode":"lexical","path_prefix":null,"limit":12,"max_bytes":8192,"verification":"off"}),
                ),
                6 => (
                    "airk_list_files",
                    json!({"prefix":"","limit":10,"max_bytes":8192}),
                ),
                7 => ("airk_status", json!({})),
                8 => (
                    "airk_file_info",
                    json!({"path":"api/policy.md","revision":null,"if_evidence":null,"follow_moves":false,"known_hash":null,"artifact_id":null}),
                ),
                _ => unreachable!("independent nine-case input table"),
            };
            if tool == "airk_search" {
                native_search = Some((
                    tool,
                    arguments.clone(),
                    search_provider_status(&f.control).await?,
                ));
            }
            // airk answers help in process for an unselected call; a
            // session-routed help names no selection.
            let selection = if tool == "help" {
                airk_core::service::ToolSelection::Unselected
            } else {
                window.tool_selection()
            };
            let response = crate::common::registry::request(
                &f.control,
                ControlMethod::ToolsCall {
                    tool: tool.into(),
                    arguments: arguments.as_object().context("native arguments")?.clone(),
                    selection,
                    response_mode: airk_core::service::ToolResponseMode::Full,
                    usage_client: airk_core::usage::ClientFamily::Cli,
                    read_attempt: None,
                },
            )
            .await?;
            match response {
                ControlResponse::ToolResult { result } => {
                    let refused = result["isError"].as_bool().unwrap_or(false);
                    if case == 6 {
                        let listing = body(&result)?;
                        assert!(
                            !refused,
                            "the first page can list both admitted indexes: {listing}"
                        );
                        assert_eq!(
                            listing["selection"]["index_ids"],
                            json!([f.indexes[0], f.indexes[1]])
                        );
                    } else if case == 8 {
                        let info = body(&result)?;
                        assert!(
                            refused,
                            "an exact file read still needs its originating index: {info}"
                        );
                        assert_eq!(info["error"]["code"], "originating_index_required");
                        assert_eq!(
                            info["requires_input"]["choices"],
                            json!([f.indexes[0], f.indexes[1]])
                        );
                    }
                    let mut outcome = ctl_outcome(
                        Some(if refused { 1 } else { 0 }),
                        &serde_json::to_vec(&result)?,
                        &[],
                        "airk: ",
                        case == 7,
                    )?;
                    if case == 7 {
                        let native = body(&result)?;
                        assert_eq!(native["error"]["code"], "scoped_read_unavailable");
                        outcome["error"] = json!({
                            "airkctl_error": 1,
                            "class": "refused",
                            "code": "scoped_read_unavailable",
                            "message": "Workbench read refused. See the native result.",
                            "retryable": false,
                            "native": native["error"],
                        });
                    } else if refused {
                        outcome["message"] = json!(if tool == "help" {
                            "AIRK help request failed"
                        } else {
                            "MCP tool failed; see the result above"
                        });
                    }
                    outcome
                }
                ControlResponse::ToolCallFailed { message } => {
                    json!({"exit":1,"message":message,"stdout":""})
                }
                _ => anyhow::bail!("unexpected canonical control response for {line:?}"),
            }
        };
        let arguments: Vec<std::ffi::OsString> = std::iter::once("airk")
            .chain(full.iter().copied())
            .map(Into::into)
            .collect();
        let cli_provider = if native_search.is_some() {
            Some(search_provider_status(&f.control).await?)
        } else {
            None
        };
        let mut route = window.route();
        let discovery = f.discovery();
        let new = tokio::task::spawn_blocking(move || {
            let (mut stdout, mut stderr) = (Vec::new(), Vec::new());
            let mut io = airkctl::cli::Io {
                read_attempt: None,
                stdin: &mut std::io::empty(),
                stdout: &mut stdout,
                stderr: &mut stderr,
                full_responses: true,
                window: Some(&mut route),
            };
            let code = common::ctl::dispatch(arguments, &mut io, Some(discovery));
            (code, stdout, stderr)
        })
        .await?;
        let mut current = if line.as_slice() == ["tools", "list"]
            || line.as_slice() == ["tools", "list", "--output=json"]
        {
            // Current catalog proof uses raw complete output BEFORE stable(),
            // historical timing masks or the U107/U108 projection can touch it.
            ensure!(
                new.2.is_empty(),
                "current catalog unexpectedly wrote stderr"
            );
            let stdout = if line.len() == 3 {
                serde_json::from_slice::<Value>(&new.1)?
            } else {
                json!(std::str::from_utf8(&new.1)?)
            };
            json!({"exit":new.0,"message":"","stdout":stdout})
        } else {
            ctl_outcome(Some(i32::from(new.0)), &new.1, &new.2, "airk: ", case == 7)?
        };
        if case == 0 {
            validate_current_catalog_text(
                current["stdout"].as_str().context("CLI list text")?,
                &current_catalog,
            )?;
        } else if case == 1 {
            ensure!(
                current["stdout"] == current_catalog,
                "complete current catalog differs from native owner"
            );
        }
        if case == 7 {
            current["error"] = serde_json::from_slice(&new.2)?;
        }
        if current != expected {
            anyhow::bail!(
                "current combined {line:?}: first difference {:?}\nwindow scope {:?}\nnative Search (tool, arguments, provider before call): {native_search:?}\nCLI provider before call: {cli_provider:?}\nnative metadata: {}\nCLI metadata: {}",
                first_difference(&current, &expected, ""),
                window.source(),
                expected["stdout"]["_meta"],
                current["stdout"]["_meta"],
            );
        }
        if case == 3 {
            use airk_core::workbench_scoring::SearchScoring;

            // A full human Search for the seeded marker has hits. Matching
            // envelopes with both annotations stripped would lose that intent.
            for (name, outcome, provider) in [
                ("native", &expected, &native_search.as_ref().unwrap().2),
                ("CLI", &current, cli_provider.as_ref().unwrap()),
            ] {
                assert!(
                    provider.search_enabled,
                    "{name} fixture disabled Search scoring"
                );
                let annotation = SearchScoring::from_tool_result(&outcome["stdout"])
                    .with_context(|| format!("{name} Search lost its scoring annotation"))?;
                let scope = match annotation {
                    SearchScoring::Scored { scope, .. } | SearchScoring::Ordinary { scope, .. } => {
                        scope
                    }
                };
                assert_eq!(
                    scope,
                    window.source(),
                    "{name} scored a different selection"
                );
            }
        }
        if current["exit"] != json!(0) {
            failures.push(format!("{} {}", line.join(" "), current["message"]));
        }
    }
    // Info needs one originating index and corpus Status refuses a partial
    // window. Files supports several members on its first page.
    assert_eq!(failures.len(), 2, "{failures:#?}");
    assert!(
        failures[1].starts_with("info api/policy.md \"MCP tool failed"),
        "{failures:#?}"
    );
    let invalid = pipe_read(
        &f,
        window.tool_selection(),
        "airk_list_files",
        &json!({"cursor":null,"prefix":"","limit":10,"max_bytes":8192}),
    )
    .await?
    .map_err(|refusal| anyhow::anyhow!("unexpected null-cursor response: {refusal}"))?;
    let invalid = body(&invalid)?;
    assert_eq!(invalid["error"]["code"], "invalid_combined_cursor");
    assert_eq!(invalid["error"]["query_submitted"], false);
    f.assert_sources_unchanged()
}

/// One M3 read on the service pipe, retried only as the shared typed retry
/// classifier allows; a refusal is returned as its failure frame.
async fn pipe_read(
    f: &Fixture,
    selection: airk_core::service::ToolSelection,
    tool: &str,
    arguments: &Value,
) -> Result<std::result::Result<Value, Value>> {
    let deadline = Instant::now() + Duration::from_secs(60);
    loop {
        let response = crate::common::registry::request_until(
            &f.control,
            None,
            ControlMethod::ToolsCall {
                tool: tool.into(),
                arguments: arguments
                    .as_object()
                    .context("object arguments required")?
                    .clone(),
                selection: selection.clone(),
                response_mode: airk_core::service::ToolResponseMode::Full,
                usage_client: airk_core::usage::ClientFamily::Unknown,
                read_attempt: None,
            },
            deadline.into(),
        )
        .await?;
        let ControlResponse::ToolResult { result } = response else {
            return Ok(Err(serde_json::to_value(&response)?));
        };
        let Some(retry) = read_retry::within_tool(tool, &result, deadline) else {
            return Ok(Ok(result));
        };
        tokio::time::sleep(retry.delay).await;
    }
}

/// One in-process `airk` run on the fixture's control root with full
/// responses: (exit code, stdout, stderr).
async fn airkctl_full(f: &Fixture, line: &[&str]) -> Result<(u8, String, String)> {
    airkctl_routed(f, None, line).await
}

/// As `airkctl_full`, with reads that name no selection routed through
/// `window` as an `airk session` routes them.
async fn airkctl_routed(
    f: &Fixture,
    window: Option<&pipe::Window>,
    line: &[&str],
) -> Result<(u8, String, String)> {
    let mut route = window.map(pipe::Window::route);
    let control = f.control.to_str().context("control root is not UTF-8")?;
    let arguments: Vec<std::ffi::OsString> = ["airk", "--service-runtime-dir", control]
        .into_iter()
        .chain(line.iter().copied())
        .map(Into::into)
        .collect();
    let discovery = f.discovery();
    let (code, stdout, stderr) = tokio::task::spawn_blocking(move || {
        let (mut stdout, mut stderr) = (Vec::new(), Vec::new());
        let mut io = airkctl::cli::Io {
            read_attempt: None,
            stdin: &mut std::io::empty(),
            stdout: &mut stdout,
            stderr: &mut stderr,
            full_responses: true,
            window: route.as_mut(),
        };
        let code = common::ctl::dispatch(arguments, &mut io, Some(discovery));
        (code, stdout, stderr)
    })
    .await?;
    Ok((code, String::from_utf8(stdout)?, String::from_utf8(stderr)?))
}

fn open_selection(indexes: &[&str], sets: &[&str]) -> airk_core::service::ToolSelection {
    airk_core::service::ToolSelection::Open {
        index_ids: indexes.iter().map(|name| (*name).to_owned()).collect(),
        index_set_ids: sets.iter().map(|name| (*name).to_owned()).collect(),
        workspace: None,
    }
}

/// The refusal code of a pipe read that did not produce a result.
fn refusal_code(refused: &Value) -> String {
    refused["code"].as_str().unwrap_or_default().to_owned()
}

/// U105 (open-agent-access step 5): `airk tools call --index/--set
/// [--connection]` and M3 `ToolSelection::Open` are one service path. The
/// list tool and an open read return the same complete result through both;
/// a set expands to its real memberships. (U110 removed the
/// per-connection defaults and agent choice this test also covered.)
#[tokio::test]
async fn open_reads_keep_cli_and_pipe_results_and_expand_sets() -> Result<()> {
    let f = Fixture::new(true)?;
    let _service = f.start().await?;
    // The list tool: the local owner may list; CLI and pipe answer the same.
    let listed = pipe_read(&f, open_selection(&[], &[]), "list_scopes", &json!({}))
        .await?
        .map_err(|refused| anyhow::anyhow!("list refused: {refused}"))?;
    let (code, stdout, stderr) = airkctl_full(&f, &["tools", "call", "list_scopes"]).await?;
    ensure!(code == 0, "airk list_scopes failed: {stderr}");
    let from_cli: Value = serde_json::from_str(&stdout)?;
    assert_eq!(from_cli, listed, "list_scopes CLI and pipe differ");
    let list = body(&listed)?;
    let indexes = list["indexes"].as_array().context("indexes absent")?;
    let sets = list["index_sets"].as_array().context("index sets absent")?;
    assert_eq!((indexes.len(), sets.len()), (3, 3), "{list}");
    assert_eq!(indexes[0]["id"], json!(f.indexes[0]));
    assert_eq!(indexes[0]["readiness"], "ready", "{list}");
    assert_eq!(
        indexes[0]["paths"],
        json!([f.registrations[0].root]),
        "{list}"
    );
    let set = sets
        .iter()
        .find(|set| set["id"] == json!(f.projects[0]))
        .context("first set absent")?;
    assert_eq!(set["index_ids"], json!([f.indexes[0], f.indexes[1]]));
    let index_name = indexes[0]["name"]
        .as_str()
        .context("index name")?
        .to_owned();
    let set_name = set["name"].as_str().context("set name")?.to_owned();

    // One index by exact name: the same complete read through CLI and pipe.
    let arguments = json!({"query":"boundaryneedle","mode":"lexical","limit":8,"max_bytes":8192,"verification":"off"});
    let piped = pipe_read(
        &f,
        open_selection(&[&index_name], &[]),
        "airk_search",
        &arguments,
    )
    .await?
    .map_err(|refused| anyhow::anyhow!("open read refused: {refused}"))?;
    ensure!(piped["isError"] != true, "open read failed: {piped}");
    let argument_text = arguments.to_string();
    let (code, stdout, stderr) = airkctl_full(
        &f,
        &[
            "tools",
            "call",
            "airk_search",
            "--index",
            &index_name,
            "--args",
            &argument_text,
        ],
    )
    .await?;
    ensure!(code == 0, "airk open read failed: {stderr}");
    let from_cli: Value = serde_json::from_str(&stdout)?;
    let (left, right) = (
        stable(logical_comparison_copy(&body(&from_cli)?)?)?,
        stable(logical_comparison_copy(&body(&piped)?)?)?,
    );
    if let Some(difference) = first_difference(&left, &right, "") {
        anyhow::bail!("open read CLI and pipe differ: {difference}");
    }
    ensure!(!piped.to_string().contains("grant_nonce"), "N3: {piped}");

    // The selected set admits its two membership scopes.
    let expanded = pipe_read(
        &f,
        open_selection(&[], &[&set_name]),
        "airk_search",
        &arguments,
    )
    .await?
    .map_err(|refused| anyhow::anyhow!("set read refused: {refused}"))?;
    ensure!(expanded["isError"] != true, "set read failed: {expanded}");
    let expanded = body(&expanded)?;
    assert_eq!(
        expanded["members"]
            .as_array()
            .context("members absent")?
            .len(),
        2,
        "{expanded}"
    );

    assert_eq!(expanded["selection"]["project_ids"], json!([f.projects[0]]));
    assert!(!expanded.to_string().contains("boundaryneedle 0 private"));
    assert!(!expanded.to_string().contains("boundaryneedle 0 impl"));
    let mixed = pipe_read(
        &f,
        open_selection(&[&index_name], &[&set_name]),
        "airk_search",
        &arguments,
    )
    .await?
    .map_err(|refused| anyhow::anyhow!("mixed scope refused: {refused}"))?;
    let mixed = body(&mixed)?;
    assert_eq!(
        mixed["selection"]["project_ids"],
        json!([f.projects[0]]),
        "{mixed}"
    );
    let first = member_body(&mixed, &mixed["members"][0])?;
    let second = member_body(&mixed, &mixed["members"][1])?;
    assert_eq!(mixed["members"][0]["index_id"], json!(f.indexes[0]));
    assert_eq!(
        first["scope_observation"]["members"][0]["memberships"],
        json!([])
    );
    assert_eq!(
        second["scope_observation"]["members"][0]["memberships"][0]["project_id"],
        json!(f.projects[0])
    );

    // Refusals before any read: an unknown name, a local call naming nothing.
    let refused = pipe_read(
        &f,
        open_selection(&["no such index"], &[]),
        "airk_search",
        &arguments,
    )
    .await?
    .err()
    .context("refusal expected")?;
    assert_eq!(refusal_code(&refused), "scope_name_unknown", "{refused}");
    // U110: a local call naming no scope and no workspace is the tool error
    // `scope_required`, as over MCP.
    let unscoped = pipe_read(&f, open_selection(&[], &[]), "airk_search", &arguments)
        .await?
        .map_err(|refused| anyhow::anyhow!("unscoped read not a tool error: {refused}"))?;
    assert_eq!(
        unscoped["structuredContent"]["error"]["code"], "scope_required",
        "{unscoped}"
    );
    f.assert_sources_unchanged()
}

/// The human Search path and the public MCP find_code path both consume
/// ranked set origins when optional scoring is enabled.
#[tokio::test]
async fn two_member_open_set_retains_ranked_scope_through_cli_and_mcp() -> Result<()> {
    for additional_sets in [false, true] {
        check_two_member_open_set(additional_sets).await?;
    }
    Ok(())
}

async fn check_two_member_open_set(additional_sets: bool) -> Result<()> {
    use airk_core::{
        combined_reads::materialize_ranked_origin,
        scoped_reads::{ScopeObservation, SelectionOwnerKind},
        workbench_scoring::{ReadRefusal, SEARCH_KEY, SearchScoring},
    };

    let fixture = Fixture::with_agent_code(true, true)?;
    let project = fixture.projects[0];
    let index = fixture.indexes[0];
    // Keep the set under test fixed while the first index moves from
    // one set to three. The additional sets use different path scopes.
    {
        let db = Connection::open(fixture.control.join("service-1.4.sqlite3"))?;
        if additional_sets {
            db.execute(
                "INSERT INTO project_index_memberships VALUES(?1,?2,1)",
                params![fixture.projects[2].to_string(), index.to_string()],
            )?;
            db.execute(
                "INSERT INTO project_index_scopes VALUES(?1,?2,?3,'subtree','private')",
                params![
                    fixture.projects[2].to_string(),
                    index.to_string(),
                    SourceRootId::from_identity(Incarnation::from_bytes([50; 16])).to_string()
                ],
            )?;
        } else {
            for table in ["project_index_scopes", "project_index_memberships"] {
                db.execute(
                    &format!("DELETE FROM {table} WHERE project_id=?1 AND index_id=?2"),
                    params![fixture.projects[1].to_string(), index.to_string()],
                )?;
            }
        }
    }
    seed_retained_scoring(&fixture.control, &[SEARCH_KEY], true)?;
    let _service = fixture.start().await?;
    let set = "Fictional Project 0";
    let (code, stdout, stderr) = airkctl_full(
        &fixture,
        &[
            "search",
            "boundaryneedle",
            "--set",
            set,
            "--mode",
            "lexical",
            "--output=json",
            "--verification",
            "off",
        ],
    )
    .await?;
    assert_eq!(code, 0, "{stderr}\n{stdout}");
    let search: Value = serde_json::from_str(&stdout)?;
    let payload = body(&search)?;
    let expected = [
        (
            fixture.indexes[0],
            SourceRootId::from_identity(Incarnation::from_bytes([50; 16])),
        ),
        (
            fixture.indexes[1],
            SourceRootId::from_identity(Incarnation::from_bytes([51; 16])),
        ),
    ];
    assert_eq!(payload["selection"]["project_ids"], json!([project]));
    assert_eq!(
        payload["selection"]["index_ids"],
        json!([expected[0].0, expected[1].0]),
    );
    assert_eq!(
        payload["members"]
            .as_array()
            .context("Search members")?
            .len(),
        2
    );
    assert_eq!(
        payload["ranking"]
            .as_array()
            .context("Search ranking")?
            .len(),
        2
    );
    for (offset, (index, source)) in expected.into_iter().enumerate() {
        let member = &payload["members"][offset];
        assert_eq!(member["outcome"], "complete", "{payload}");
        assert_eq!(member["index_id"], json!(index));
        let member = member_body(&payload, member)?;
        let observed: ScopeObservation =
            serde_json::from_value(member["scope_observation"].clone())?;
        observed.validate()?;
        assert_eq!(observed.selection.owner, SelectionOwnerKind::Agent);
        assert_eq!(observed.members[0].index_id, index);
        assert_eq!(observed.members[0].source_root_ids, [source]);
        assert_eq!(
            serde_json::to_value(&observed.members[0].memberships)?,
            json!([{"project_id":project, "membership_revision":1}]),
        );
        let origin = materialize_ranked_origin(&payload, &payload["ranking"][offset])?;
        assert_eq!(origin.index_id, index);
        assert_eq!(origin.source_root_id, source);
        assert_eq!(origin.project_ids, [project]);
        assert_eq!(origin.source_relative_path, "api/policy.md");
    }

    let find = json!({"query":"wb_probe","kind":"definition","response_mode":"full"});
    let (code, stdout, stderr) = airkctl_full(
        &fixture,
        &[
            "tools",
            "call",
            "airk_find_code",
            "--set",
            set,
            "--args",
            &find.to_string(),
        ],
    )
    .await?;
    assert_eq!(code, 0, "{stderr}\n{stdout}");
    let cli: Value = serde_json::from_str(&stdout)?;
    let mut mcp = McpSession::start_configured(&fixture, set)?;
    let wire = mcp.call_mcp(2, "find_code", find)?;
    let public = &wire["result"];
    ensure!(public["isError"] != true, "MCP find_code failed: {wire}");
    let payload = body(public)?;
    assert_parity("set find_code through CLI and MCP", &body(&cli)?, &payload)?;
    assert_eq!(
        payload["selection"]["index_ids"],
        json!([expected[0].0, expected[1].0])
    );
    assert_eq!(
        payload["ranking"]
            .as_array()
            .context("find_code ranking")?
            .len(),
        1
    );
    let origin = materialize_ranked_origin(&payload, &payload["ranking"][0])?;
    assert_eq!(origin.index_id, expected[0].0);
    assert_eq!(origin.source_root_id, expected[0].1);
    assert_eq!(origin.project_ids, [project]);
    assert_eq!(origin.source_relative_path, "api/probe.rs");
    for envelope in [&search, &cli, public] {
        let scoring = SearchScoring::from_tool_result(envelope);
        match scoring {
            Some(SearchScoring::Scored { .. }) if cfg!(feature = "local-inference") => {}
            Some(SearchScoring::Ordinary {
                reason: ReadRefusal::Unsupported,
                ..
            }) if !cfg!(feature = "local-inference") => {}
            other => anyhow::bail!("unexpected scorer outcome: {other:?}"),
        }
    }
    fixture.assert_sources_unchanged()
}

#[tokio::test]
async fn failed_set_create_removes_new_set_and_applied_membership() -> Result<()> {
    let fixture = Fixture::new(true)?;
    let first = fixture.indexes[0].to_string();
    let second = fixture.indexes[1].to_string();
    // The later index retains its enabled source, but catalog membership
    // review refuses its pending source metadata.
    {
        let db = Connection::open(fixture.control.join("service-1.4.sqlite3"))?;
        assert_eq!(
            db.execute(
                "UPDATE index_definitions SET source_import_state='pending_metadata' WHERE id=?1",
                [&second],
            )?,
            1
        );
    }
    let _service = fixture.start().await?;
    let name = "Refused two-member set";
    let (code, stdout, stderr) = airkctl_full(
        &fixture,
        &[
            "library",
            "set-create",
            "--name",
            name,
            "--index",
            &first,
            "--index",
            &second,
            "--yes",
            "--output=json",
        ],
    )
    .await?;
    assert_ne!(code, 0, "{stdout}\n{stderr}");
    let receipt: Value = serde_json::from_str(&stdout)?;
    assert_eq!(receipt["status"], "catalog_change", "{receipt}");
    let steps = receipt["steps"].as_array().context("apply steps missing")?;
    assert_eq!(steps.len(), 7, "{receipt}");
    let create = &steps[0]["preview"]["operation"];
    let id = create["id"].as_str().context("created set id missing")?;
    assert_eq!(create["operation"], "create_project", "{receipt}");
    assert_eq!(steps[1]["status"], "catalog_applied", "{receipt}");
    assert_eq!(
        steps[2]["preview"]["operation"]["membership"]["index_id"],
        first
    );
    assert_eq!(steps[3]["status"], "catalog_applied", "{receipt}");
    assert_eq!(steps[4]["status"], "failure", "{receipt}");
    assert_eq!(
        steps[5]["preview"]["operation"]["operation"],
        "delete_project"
    );
    assert_eq!(steps[5]["preview"]["operation"]["id"], id);
    assert_eq!(steps[6]["status"], "catalog_applied", "{receipt}");

    let (code, stdout, stderr) = airkctl_full(
        &fixture,
        &[
            "library",
            "list",
            "--kind",
            "projects",
            "--all",
            "--output=json",
        ],
    )
    .await?;
    assert_eq!(code, 0, "{stderr}");
    let catalog: Value = serde_json::from_str(&stdout)?;
    let projects = catalog["pages"][0]["page"]["items"]
        .as_array()
        .context("catalog projects missing")?;
    assert_eq!(projects.len(), 3, "{catalog}");
    assert!(
        projects
            .iter()
            .all(|project| project["value"]["id"] != id && project["value"]["name"] != name),
        "{catalog}"
    );
    let registry = Connection::open_with_flags(
        fixture.control.join("service-1.4.sqlite3"),
        rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY,
    )?;
    let members: i64 = registry.query_row(
        "SELECT COUNT(*) FROM project_index_memberships WHERE project_id=?1",
        [id],
        |row| row.get(0),
    )?;
    assert_eq!(members, 0, "{receipt}");
    Ok(())
}

fn listed_tools(reply: &Value) -> Result<Vec<String>> {
    Ok(reply["result"]["tools"]
        .as_array()
        .context("tools/list result absent")?
        .iter()
        .filter_map(|tool| tool["name"].as_str().map(str::to_owned))
        .collect())
}

/// U110: the HTTPS MCP endpoint takes no credential (the fixture enrolls
/// nothing and sends no token); every session is the built-in local agent
/// session. Reads name their scope (`index_ids`/`index_set_ids`) or a
/// `workspace` whose stored default applies; otherwise `scope_required`.
/// Workspace defaults set through the CLI apply to the next MCP call, and
/// MCP, the pipe and `airk tools call --workspace` return the same result.
#[tokio::test]
async fn agent_reads_use_the_configured_scope_or_a_workspace_default() -> Result<()> {
    let f = Fixture::new(true)?;
    let _service = f.start().await?;
    // An agent never chooses its scope (27 November 2026): MCP lists no
    // list_scopes tool and no scope argument.
    let mut mcp = McpSession::start_scope(&f, http::Scope::none())?;
    let catalog = mcp.request(2, "tools/list", json!({}))?;
    let names = listed_tools(&catalog)?;
    ensure!(
        !names.contains(&"list_scopes".to_owned())
            && !names.contains(&"search_passages".to_owned())
            && names.contains(&"find_code".to_owned()),
        "{catalog}"
    );
    let search = catalog["result"]["tools"]
        .as_array()
        .context("tools")?
        .iter()
        .find(|tool| tool["name"] == "find_code")
        .context("search tool")?;
    let properties = &search["inputSchema"]["properties"];
    for field in [
        "index_ids",
        "index_set_ids",
        "workspace",
        "project",
        "project_ids",
    ] {
        ensure!(
            properties.get(field).is_none(),
            "{field} advertised: {search}"
        );
    }
    let arguments = json!({"query":"boundaryneedle","limit":8});
    let with = |key: &str, value: Value| {
        let mut changed = arguments.clone();
        changed[key] = value;
        changed
    };
    // No configured scope and no workspace: refused, and the message tells
    // the user how to configure one rather than asking the agent to choose.
    let unscoped = mcp.call(3, "find_code", arguments.clone())?;
    assert_eq!(
        unscoped["result"]["structuredContent"]["error"]["code"], "scope_required",
        "{unscoped}"
    );
    let message = unscoped["result"]["structuredContent"]["error"]["message"]
        .as_str()
        .context("refusal message")?;
    ensure!(
        message.contains("agents connect --client <client> --scope")
            && !message.contains("list_scopes"),
        "{message}"
    );
    // A configured scope (X-AIRK-Scope): the same complete read as the pipe.
    let index = f.indexes[0].to_string();
    let mut configured = McpSession::start_configured(&f, &index)?;
    let read = configured.call(2, "find_code", arguments.clone())?;
    ensure!(
        read["result"]["isError"] != true,
        "{read}; native read admission: {:?}",
        airk_host::service_logs::recent(&f.control, 16).map(|page| page
            .records
            .into_iter()
            .map(|record| (record.kind, record.code))
            .collect::<Vec<_>>())
    );
    let configured_body = body(&read["result"])?;
    assert_eq!(
        configured_body["read_scope"]["source"], "configured",
        "{configured_body}"
    );
    assert_eq!(
        configured_body["read_scope"]["name"],
        json!(index),
        "{configured_body}"
    );
    let piped = pipe_read(
        &f,
        open_selection(&[index.as_str()], &[]),
        "find_code",
        &arguments,
    )
    .await?
    .map_err(|refused| anyhow::anyhow!("pipe read refused: {refused}"))?;
    let named_body = body(&piped)?;
    let mut left = configured_body.clone();
    let mut right = named_body.clone();
    for value in [&mut left, &mut right] {
        value.as_object_mut().context("body")?.remove("read_scope");
    }
    assert_eq!(
        stable(logical_comparison_copy(&left)?)?,
        stable(logical_comparison_copy(&right)?)?,
        "a configured scope reads exactly what naming it reads"
    );
    // An unknown configured name is refused, never guessed.
    let mut unknown = McpSession::start_configured(&f, "no such scope")?;
    let refused = unknown.call(2, "find_code", arguments.clone())?;
    assert_eq!(
        refused["result"]["structuredContent"]["error"]["code"], "scope_name_unknown",
        "{refused}"
    );
    // Without a configured scope, the workspace default of the client's open
    // folder applies (the bridge fills `workspace` from MCP roots; passed here).
    let folder = f.registrations[0].root.clone();
    let (code, stdout, stderr) = airkctl_full(
        &f,
        &[
            "scope",
            "default",
            "--workspace",
            &folder,
            "--index",
            &index,
        ],
    )
    .await?;
    ensure!(code == 0, "scope default failed: {stderr}");
    let stored: Value = serde_json::from_str(&stdout)?;
    assert_eq!(stored["schema"], 1, "{stored}");
    assert_eq!(stored["entries"][0]["folder"], json!(folder), "{stored}");
    assert_eq!(
        stored["entries"][0]["index_ids"],
        json!([index]),
        "{stored}"
    );
    let nested = format!("{folder}/nested/deeper");
    let defaulted = mcp.call(5, "find_code", with("workspace", json!(nested)))?;
    ensure!(defaulted["result"]["isError"] != true, "{defaulted}");
    let defaulted_body = body(&defaulted["result"])?;
    assert_eq!(defaulted_body["read_scope"]["source"], "workspace_default");
    assert_eq!(
        defaulted_body["read_scope"]["workspace_folder"],
        json!(folder)
    );
    let mut left = named_body.clone();
    let mut right = defaulted_body.clone();
    for value in [&mut left, &mut right] {
        value.as_object_mut().context("body")?.remove("read_scope");
    }
    assert_eq!(
        stable(logical_comparison_copy(&left)?)?,
        stable(logical_comparison_copy(&right)?)?,
        "a workspace default reads exactly its stored scope"
    );
    // The CLI's --workspace takes the same path.
    let arguments_text = arguments.to_string();
    let (code, stdout, stderr) = airkctl_full(
        &f,
        &[
            "tools",
            "call",
            "find_code",
            "--args",
            &arguments_text,
            "--workspace",
            &nested,
        ],
    )
    .await?;
    ensure!(code == 0, "tools call --workspace failed: {stderr}");
    let from_cli: Value = serde_json::from_str(&stdout)?;
    assert_parity(
        "workspace MCP vs CLI",
        &body(&defaulted["result"])?,
        &body(&from_cli)?,
    )?;
    // Clearing the default: the workspace no longer selects a scope.
    let (code, stdout, stderr) =
        airkctl_full(&f, &["scope", "default", "--workspace", &folder]).await?;
    ensure!(code == 0, "scope default clear failed: {stderr}");
    assert_eq!(
        serde_json::from_str::<Value>(&stdout)?["entries"],
        json!([])
    );
    let cleared = mcp.call(7, "find_code", with("workspace", json!(nested)))?;
    assert_eq!(
        cleared["result"]["structuredContent"]["error"]["code"], "scope_required",
        "{cleared}"
    );
    Ok(())
}

/// U107/U108 (behaviour): `limit_per_index` gives each selected index exactly
/// that many results under the overall cap, for a window selection and an
/// open read alike; it binds the continuation; an oversized request is refused;
/// each read member reports its elapsed time and index name.
#[tokio::test]
async fn per_index_counts_apply_to_window_and_open_reads_and_bind_cursors() -> Result<()> {
    let f = Fixture::new(true)?;
    let _service = f.start().await?;
    let window = f.window_for(&f.session).await?.tool_selection();
    let open = open_selection(&[&f.indexes[0].to_string(), &f.indexes[1].to_string()], &[]);
    // A cursor tool: the scoped members hold more than one file each.
    let arguments = json!({"limit_per_index":1,"max_bytes":8192,"verification":"off"});
    for (label, selection) in [("window", window.clone()), ("open", open.clone())] {
        let read = pipe_read(&f, selection.clone(), "airk_list_files", &arguments)
            .await?
            .map_err(|refused| anyhow::anyhow!("{label} read refused: {refused}"))?;
        ensure!(read["isError"] != true, "{label}: {read}");
        let value = body(&read)?;
        let members = value["members"].as_array().context("members absent")?;
        assert_eq!(members.len(), 2, "{label}: {value}");
        for member in members {
            assert_eq!(member["allocation"]["limit"], 1, "{label}: {member}");
            ensure!(member["elapsed_ms"].is_u64(), "{label}: {member}");
            ensure!(member["index_name"].is_string(), "{label}: {member}");
        }
        // The continuation binds limit_per_index.
        let cursor = value["cursor"]
            .as_str()
            .context("cursor absent")?
            .to_owned();
        let mut resumed = arguments.clone();
        resumed["cursor"] = json!(cursor);
        let next = pipe_read(&f, selection.clone(), "airk_list_files", &resumed)
            .await?
            .map_err(|refused| anyhow::anyhow!("{label} resume refused: {refused}"))?;
        ensure!(next["isError"] != true, "{label}: {next}");
        resumed["limit_per_index"] = json!(2);
        let changed = pipe_read(&f, selection.clone(), "airk_list_files", &resumed)
            .await?
            .map_err(|refused| anyhow::anyhow!("{label} changed refused: {refused}"))?;
        assert_eq!(
            body(&changed)?["error"]["code"],
            "combined_cursor_expired",
            "{label}: {changed}"
        );
        // Two indexes x 60 exceeds the per-call maximum of 100.
        let mut oversized = arguments.clone();
        oversized["limit_per_index"] = json!(60);
        let refused = pipe_read(&f, selection, "airk_list_files", &oversized)
            .await?
            .map_err(|refused| anyhow::anyhow!("{label} oversized refused: {refused}"))?;
        assert_eq!(
            body(&refused)?["error"]["code"],
            "combined_limit_per_index_too_large",
            "{label}: {refused}"
        );
    }
    f.assert_sources_unchanged()
}

/// The valid two-part Answer /3 reply of the Core semantic cases, under the
/// cases' default budget.
#[tokio::test]
async fn one_index_window_and_open_explicit_source_selectors_use_original_authorized_combined_owner()
-> Result<()> {
    let f = Fixture::with_runtime_topology(true, 3, false, None, false, true, false)?;
    let _service = f.start().await?;
    let ControlResponse::Health { observation } =
        crate::common::registry::request(&f.control, ControlMethod::Health).await?
    else {
        anyhow::bail!("health missing");
    };
    let clock = observation.catalog_clock.context("catalog clock")?;
    let ControlResponse::WindowOpened {
        window_id, lease, ..
    } = crate::common::registry::request(
        &f.control,
        ControlMethod::WindowOpen {
            label: "one-index alias source navigation".into(),
            owner_pid: std::process::id(),
        },
    )
    .await?
    else {
        anyhow::bail!("window missing");
    };
    let granted = crate::common::registry::request(
        &f.control,
        ControlMethod::WindowScopeGrant {
            window_id,
            lease: lease.clone(),
            selection: airk_core::service::WindowScopeSelection {
                namespace: clock.namespace,
                expected_catalog_revision: clock.revision,
                index_ids: vec![f.indexes[0]],
                project_ids: f.projects[..2].to_vec(),
            },
        },
    )
    .await?;
    ensure!(
        matches!(granted, ControlResponse::WindowScopeGranted { .. }),
        "grant refused: {}",
        serde_json::to_string(&granted)?
    );
    async fn once(
        f: &Fixture,
        selection: airk_core::service::ToolSelection,
        tool: &str,
        args: Value,
    ) -> Result<Value> {
        let response = crate::common::registry::request(
            &f.control,
            ControlMethod::ToolsCall {
                tool: tool.into(),
                arguments: args.as_object().context("arguments")?.clone(),
                selection,
                response_mode: airk_core::service::ToolResponseMode::Full,
                usage_client: airk_core::usage::ClientFamily::Unknown,
                read_attempt: None,
            },
        )
        .await?;
        let ControlResponse::ToolResult { result } = response else {
            anyhow::bail!("read refused: {}", serde_json::to_string(&response)?);
        };
        Ok(result)
    }
    let window = airk_core::service::ToolSelection::Window { window_id, lease };
    let ordinary=once(&f,window.clone(),"airk_search",json!({"query":"boundaryneedle","mode":"lexical","path_prefix":"api/","verification":"report","response_mode":"full"})).await?;
    ensure!(
        ordinary["isError"] != true,
        "ordinary search refused: {ordinary}"
    );
    let original = body(&ordinary)?;
    assert_ne!(
        original["schema"], "airk.combined-read/1",
        "no-selector one-index route must remain the native singleton"
    );
    let hit = original["hits"][0].clone();
    let proof = &original["source_verification"];
    let source = proof["sources"]
        .as_array()
        .context("source proof")?
        .iter()
        .find(|source| source["path"] == hit["citation"]["path"])
        .context("exact source")?;
    let origin = proof["origins"]
        .as_array()
        .context("origins")?
        .iter()
        .find(|origin| origin["id"] == source["origin_id"])
        .context("exact origin")?;
    assert_eq!(
        origin["project_ids"]
            .as_array()
            .context("project aliases")?
            .len(),
        2
    );
    let arguments = json!({"path":hit["citation"]["path"],"project_ids":origin["project_ids"],"index_ids":[f.indexes[0]],"revision":origin["publication"],"known_hash":hit["citation"]["content_hash"],"response_mode":"full"});
    let index = f.indexes[0].to_string();
    for selection in [window, open_selection(&[&index], &[])] {
        let mut arguments = arguments.clone();
        if matches!(selection, airk_core::service::ToolSelection::Open { .. }) {
            let ordinary_open=once(&f,selection.clone(),"airk_search",json!({"query":"boundaryneedle","mode":"lexical","path_prefix":"api/","verification":"report","response_mode":"full"})).await?;
            let open_body = body(&ordinary_open)?;
            let open_origins = open_body["source_verification"]["origins"]
                .as_array()
                .context("Open origins")?;
            assert_eq!(open_origins.len(), 1);
            assert_eq!(
                open_origins[0]["project_ids"],
                json!([]),
                "explicit Open must not invent Project attribution"
            );
            arguments["project_ids"] = open_origins[0]["project_ids"].clone();
        }
        let reply = once(&f, selection.clone(), "airk_file_info", arguments.clone()).await?;
        ensure!(
            reply["isError"] != true,
            "source narrowing refused: {reply}"
        );
        let combined = body(&reply)?;
        assert_eq!(combined["schema"], "airk.combined-read/1");
        let members = combined["members"].as_array().context("members")?;
        assert_eq!(members.len(), 1);
        assert_eq!(members[0]["index_id"], json!(f.indexes[0]));
        assert_eq!(members[0]["outcome"], "complete");
        let member = body(&members[0]["result"])?;
        let info = member
            .get("content")
            .filter(|value| value.is_object())
            .unwrap_or(&member);
        assert_eq!(info["content_hash"], hit["citation"]["content_hash"]);
        for foreign in [
            json!({"index_ids":[f.indexes[2]]}),
            json!({"project_ids":[f.projects[2]]}),
        ] {
            let mut changed = arguments.clone();
            for (key, value) in foreign.as_object().unwrap() {
                changed[key] = value.clone();
            }
            let rejected = once(&f, selection.clone(), "airk_file_info", changed).await?;
            assert_eq!(
                rejected["isError"], true,
                "foreign narrowing must refuse: {rejected}"
            );
        }
    }
    let legacy = once(
        &f,
        airk_core::service::ToolSelection::Project {
            binding: f.registrations[0].binding,
        },
        "airk_file_info",
        arguments,
    )
    .await?;
    assert_eq!(
        legacy["isError"], true,
        "legacy Project must not gain combined scope authority"
    );
    assert_eq!(
        body(&legacy)?["error"]["code"],
        "QUERY_SCOPE_CONFIGURATION_REQUIRED"
    );
    Ok(())
}

#[tokio::test]
async fn workbench_settings_commands_apply_only_through_the_owner() -> Result<()> {
    use airk_core::agent_assist::settings::SettingsDocument;

    fn document(output: std::process::Output) -> Result<SettingsDocument> {
        ensure!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        Ok(serde_json::from_slice(&output.stdout)?)
    }

    fn value<'a>(document: &'a SettingsDocument, key: &str) -> &'a Value {
        &document
            .entries
            .iter()
            .find(|entry| entry.key == key)
            .unwrap()
            .value
    }

    let fixture = Fixture::new(true)?;
    let _service = fixture.start().await?;
    let call = |argv: &[&str]| {
        Ctl::new()
            .arg("--service-runtime-dir")
            .arg(&fixture.control)
            .args(argv)
            .output()
    };
    let first = document(call(&["settings", "show", "--output=json"])?)?;
    assert_eq!(
        first,
        document(call(&["settings", "show", "--output=json"])?)?
    );
    assert_eq!(value(&first, "workbench.childLimit"), &json!(4));

    let mut session = AgentParitySession::start(&fixture)?;
    let show = session
        .call(json!({"invoke":{"argv":["settings","show","--output=json"],"deadline_ms":15000}}))?;
    assert_eq!(show["exit_code"], 0, "{show}");
    assert_eq!(
        serde_json::from_str::<SettingsDocument>(
            show["stdout"].as_str().context("settings stdout")?
        )?,
        first
    );
    for tail in [
        vec![
            "settings",
            "child-limit",
            "8",
            "--accept-caution-for",
            "8",
            "--expected-revision",
            &first.revision,
        ],
        vec![
            "settings",
            "tool",
            "session-map",
            "on",
            "--expected-revision",
            &first.revision,
        ],
        vec![
            "records",
            "settings",
            "set",
            "brief",
            "--retention",
            "until_removed",
            "--expected-revision",
            &first.revision,
        ],
        vec!["records", "settings", "disclosure"],
        vec!["records", "settings", "disclosure", "--full-text", "true"],
    ] {
        let argv: Vec<_> = ["--output=json"].into_iter().chain(tail).collect();
        let result = session.call(json!({"invoke":{"argv":argv,"deadline_ms":15000}}))?;
        assert_eq!(result["exit_code"], 1, "{result}");
        assert_eq!(
            result["error"]["code"], "workbench_owner_unverified",
            "{result}"
        );
        assert_eq!(result["stdout"], "", "{result}");
    }

    for accepted in [None, Some("7")] {
        let mut argv = vec![
            "settings",
            "child-limit",
            "8",
            "--expected-revision",
            &first.revision,
            "--output=json",
        ];
        if let Some(accepted) = accepted {
            argv.extend(["--accept-caution-for", accepted]);
        }
        let refused = call(&argv)?;
        assert_eq!(refused.status.code(), Some(1));
        let diagnostics = std::str::from_utf8(&refused.stderr)?;
        assert!(diagnostics.contains("model use and cost"), "{diagnostics}");
        let error: Value =
            serde_json::from_str(diagnostics.lines().last().context("caution refusal")?)?;
        assert_eq!(error["code"], "workbench_child_limit_caution_required");
        assert_eq!(
            error["native"]["code"],
            "workbench_child_limit_caution_required"
        );
        assert!(!fixture.control.join("agent-settings.json").exists());
    }

    let accepted = call(&[
        "settings",
        "child-limit",
        "8",
        "--accept-caution-for",
        "8",
        "--expected-revision",
        &first.revision,
        "--output=json",
    ])?;
    assert!(std::str::from_utf8(&accepted.stderr)?.contains("model use and cost"));
    let raised = document(accepted)?;
    assert_eq!(value(&raised, "workbench.childLimit"), &json!(8));
    assert_eq!(
        value(&raised, "workbench.childLimitCautionAcceptedFor"),
        &json!(8)
    );
    let stale = call(&[
        "settings",
        "tool",
        "related",
        "on",
        "--expected-revision",
        &first.revision,
        "--output=json",
    ])?;
    assert_eq!(stale.status.code(), Some(1));
    assert_eq!(
        serde_json::from_slice::<Value>(&stale.stderr)?["code"],
        "settings_revision_changed"
    );
    let mut current = document(call(&[
        "settings",
        "child-limit",
        "4",
        "--expected-revision",
        &raised.revision,
        "--output=json",
    ])?)?;
    assert_eq!(value(&current, "workbench.childLimit"), &json!(4));
    assert_eq!(
        value(&current, "workbench.childLimitCautionAcceptedFor"),
        &json!(0)
    );

    for (name, key) in [
        ("session-map", "tools.map.enabled"),
        ("covering-tests", "tools.coveringTests.enabled"),
        ("related", "tools.related.enabled"),
    ] {
        for (state, expected) in [("on", true), ("off", false)] {
            current = document(call(&[
                "settings",
                "tool",
                name,
                state,
                "--expected-revision",
                &current.revision,
                "--output=json",
            ])?)?;
            assert_eq!(value(&current, key), &json!(expected));
        }
    }
    for (class, key, capture) in [
        ("activity", "activity", Some("full_text")),
        ("conversation", "conversation", Some("full_text")),
        ("brief", "brief", None),
        ("decision", "decision", None),
        ("selected-evidence", "selectedEvidence", None),
        ("change-report", "changeReport", None),
        ("review-note", "reviewNote", None),
    ] {
        let mut argv = vec![
            "records",
            "settings",
            "set",
            class,
            "--expected-revision",
            &current.revision,
            "--retention",
            "until_removed",
            "--output=json",
        ];
        if let Some(capture) = capture {
            argv.extend(["--capture", capture]);
        }
        current = document(call(&argv)?)?;
        assert_eq!(
            value(&current, &format!("workbench.records.{key}.retention")),
            &json!("until_removed")
        );
        if let Some(capture) = capture {
            assert_eq!(
                value(&current, &format!("workbench.records.{key}.capture")),
                &json!(capture)
            );
        }
    }

    const WARNING: &str =
        "Local programs running as you can read saved records when full text is enabled.";
    let original = call(&["records", "settings", "disclosure", "--output=json"])?;
    assert!(original.status.success());
    assert_eq!(
        serde_json::from_slice::<Value>(&original.stdout)?,
        json!({"full_text":false,"warning":WARNING})
    );
    for (arg, expected) in [("true", true), ("false", false)] {
        let change = call(&[
            "records",
            "settings",
            "disclosure",
            "--full-text",
            arg,
            "--output=json",
        ])?;
        assert!(
            change.status.success(),
            "{}",
            String::from_utf8_lossy(&change.stderr)
        );
        let expected_doc = json!({"full_text":expected,"warning":WARNING});
        assert_eq!(
            serde_json::from_slice::<Value>(&change.stdout)?,
            expected_doc
        );
        if expected {
            assert!(std::str::from_utf8(&change.stderr)?.contains(WARNING));
        }
        let native = call(&["records", "settings", "disclosure"])?;
        assert_eq!(
            serde_json::from_slice::<Value>(&native.stdout)?,
            expected_doc
        );
        let read = document(call(&["settings", "show", "--output=json"])?)?;
        assert!(
            !read
                .entries
                .iter()
                .any(|entry| entry.key == "workbench.readWork.loopbackFullText")
        );
    }
    Ok(())
}

#[cfg(all(windows, debug_assertions, feature = "test-i4-fixture"))]
#[test]
fn combined_foreground_requires_an_explicit_private_client() {
    let missing = common::i4_fixture::isolated_client(None).unwrap_err();
    assert!(missing.to_string().contains("AIRK_ISOLATED_FIXTURE_CLIENT"));
    let relative = common::i4_fixture::isolated_client(Some("airk.exe".into())).unwrap_err();
    assert!(relative.to_string().contains("absolute path"));
}

#[tokio::test]
async fn workbench_tools_require_their_own_settings_across_cli_session_and_mcp() -> Result<()> {
    let fixture = Fixture::with_runtime_topology(false, 3, false, None, false, false, true)?;
    let _service = fixture.start().await?;
    assert!(!fixture.control.join("agent-settings.json").exists());

    let indexes = [fixture.indexes[0], fixture.indexes[2]];
    let index = indexes[0].to_string();
    let clock = pipe::clock(&fixture.control).await?;
    let mut session = AgentParitySession::start(&fixture)?;
    let selection = json!({"namespace":clock.namespace,"expected_catalog_revision":clock.revision,
        "index_ids":[indexes[0]],"project_ids":[fixture.projects[0]]});
    let selected = session.call(json!({"scope_select":{"selection":selection}}))?;
    assert_eq!(selected["status"], "scope", "{selected}");
    let mut mcp = McpSession::start_scope(&fixture, http::Scope::indexes(indexes))?;
    let tools = [
        ("session_map", "tools.map.enabled", json!({})),
        (
            "covering_tests",
            "tools.coveringTests.enabled",
            json!({"path":"api/probe.rs","symbol":"wb_probe"}),
        ),
        (
            "related_code",
            "tools.related.enabled",
            json!({"target":"wb_probe"}),
        ),
    ];
    let (status, cli_catalog, stderr) =
        airkctl_full(&fixture, &["tools", "list", "--output=json"]).await?;
    assert_eq!(status, 0, "{stderr}");
    let session_catalog = session.call(json!({"invoke":{
        "argv":["tools","list","--output=json"],"deadline_ms":15000
    }}))?;
    assert_eq!(session_catalog["exit_code"], 0, "{session_catalog}");
    let session_catalog = session_catalog["stdout"]
        .as_str()
        .context("I2 catalog missing")?;
    for catalog in [&*cli_catalog, session_catalog] {
        for (operation, key, _) in &tools {
            assert!(
                catalog.contains(operation),
                "{operation} missing from {catalog}"
            );
            assert!(catalog.contains(key), "{key} missing from {catalog}");
        }
    }

    let mut mcp_request = 22;
    for enabled in [None, Some(0), Some(1), Some(2), None] {
        if let Some(position) = enabled {
            set_agent_tool(&fixture.control, tools[position].1, true).await?;
        }
        let listed = mcp.request(mcp_request, "tools/list", json!({}))?;
        mcp_request += 1;
        let mut public_names = listed_tools(&listed)?;
        public_names.sort_unstable();
        assert_eq!(
            public_names,
            [
                "airk_help",
                "find_code",
                "read_document",
                "read_work",
                "related_code",
                "trail_query"
            ]
        );
        let related = listed["result"]["tools"]
            .as_array()
            .unwrap()
            .iter()
            .find(|tool| tool["name"] == "related_code")
            .context("related_code missing")?;
        assert!(
            related["description"]
                .as_str()
                .unwrap()
                .contains(tools[2].1)
        );
        for (position, (operation, key, args)) in tools.iter().enumerate() {
            let available = Some(position) == enabled;
            let mut args = args.clone();
            args["response_mode"] = json!("full");
            let mut cli_args = args.clone();
            if *operation == "covering_tests" {
                cli_args["assist_rank_permit"] = json!("obsolete");
            }
            let args = args.to_string();
            let cli_args = cli_args.to_string();
            let native = format!("airk_{operation}");
            let (status, stdout, stderr) = airkctl_full(
                &fixture,
                &[
                    "--output", "json", "tools", "call", &native, "--index", &index, "--args",
                    &cli_args,
                ],
            )
            .await?;
            assert_eq!(status == 0, available, "{operation}: {stdout} {stderr}");
            let cli: Value = serde_json::from_str(&stdout)
                .with_context(|| format!("{operation} CLI response: {stdout} {stderr}"))?;
            let invoked = session.call(json!({"invoke":{
                "argv":["--output","json","tools","call",operation,"--args",args],"deadline_ms":15000
            }}))?;
            assert_eq!(invoked["status"], "invoked", "{invoked}");
            assert_eq!(
                invoked["exit_code"] == 0,
                available,
                "{operation}: {invoked}"
            );
            let window: Value = serde_json::from_str(
                invoked["stdout"]
                    .as_str()
                    .context("I2 read response missing")?,
            )?;
            if !available {
                let error: Value = serde_json::from_str(&stderr)?;
                assert_eq!(error["code"], "tool_disabled", "{error}");
                assert_eq!(invoked["error"]["code"], "tool_disabled", "{invoked}");
            }
            let mut envelopes = vec![cli, window];
            if *operation == "related_code" {
                let wire = mcp.call_mcp(mcp_request, operation, serde_json::from_str(&args)?)?;
                mcp_request += 1;
                assert!(wire.get("error").is_none(), "{wire}");
                envelopes.push(wire["result"].clone());
            }
            for envelope in envelopes {
                let result = body(&envelope)?;
                assert_eq!(envelope["isError"] == true, !available, "{result}");
                if available {
                    assert!(result["error"].is_null(), "{result}");
                    assert!(
                        result["schema"].is_string() || result["members"].is_array(),
                        "{result}"
                    );
                } else {
                    assert_eq!(result["error"]["code"], "tool_disabled", "{result}");
                    assert_eq!(result["error"]["retryable"], false, "{result}");
                    assert!(result["error"]["message"].as_str().unwrap().contains(key));
                }
            }
        }
        if enabled == Some(0) {
            assert_explicit_session_map_parity(&fixture, &mut session).await?;
        }
        if let Some(position) = enabled {
            set_agent_tool(&fixture.control, tools[position].1, false).await?;
        }
    }
    Ok(())
}

async fn assert_explicit_session_map_parity(
    fixture: &Fixture,
    session: &mut AgentParitySession,
) -> Result<()> {
    let index = fixture.indexes[0];
    let project = fixture.projects[0];
    let index_arg = index.to_string();
    // Exercise the same two authorities through both transports. A session
    // with a Window grant keeps its Project membership even with --index.
    let mut unscoped = AgentParitySession::start(fixture)?;
    let cli_window = pipe::open_window(
        &fixture.control,
        "explicit map fixture",
        vec![index],
        vec![project],
    )
    .await?;
    let root_id = SourceRootId::from_identity(Incarnation::from_bytes([50; 16]));
    let registration = &fixture.registrations[0];
    let publication = airk_kernel::Kernel::open_service_collection(
        Path::new(&registration.root),
        Some(PathBuf::from(&registration.data_root)),
        &registration.collection,
    )?
    .status()?
    .publication
    .context("map fixture publication missing")?
    .token;
    let mut scope_fingerprints = None;
    for (focus, args, budget) in [
        ("full", json!({"response_mode":"full"}), 1000),
        (
            "components",
            json!({"response_mode":"full","focus":"components","max_tokens":100}),
            100,
        ),
    ] {
        let args = args.to_string();
        let argv = [
            "--output",
            "json",
            "tools",
            "call",
            "session_map",
            "--index",
            &index_arg,
            "--args",
            &args,
        ];
        let (code, stdout, stderr) = airkctl_full(fixture, &argv).await?;
        ensure!(code == 0, "{focus} CLI map: {stderr}");
        let cli = body(&serde_json::from_str(&stdout)?)?;
        let invoke = json!({"invoke":{"argv":argv,"deadline_ms":15000}});
        let named = unscoped.call(invoke.clone())?;
        assert_eq!(named["exit_code"], 0, "{named}");
        let named = body(&serde_json::from_str(
            named["stdout"].as_str().context("named I2 map missing")?,
        )?)?;
        assert_parity(&format!("{focus} named map"), &cli, &named)?;

        let (code, stdout, stderr) = airkctl_routed(fixture, Some(&cli_window), &argv).await?;
        ensure!(code == 0, "{focus} CLI Window map: {stderr}");
        let mut scoped_cli = body(&serde_json::from_str(&stdout)?)?;
        let scoped = session.call(invoke)?;
        assert_eq!(scoped["exit_code"], 0, "{scoped}");
        let mut scoped = body(&serde_json::from_str(
            scoped["stdout"].as_str().context("Window I2 map missing")?,
        )?)?;
        let mut current_fingerprints = Vec::new();
        for body in [&mut scoped_cli, &mut scoped] {
            let observation: airk_core::scoped_reads::ScopeObservation =
                serde_json::from_value(body["scope_observation"].clone())?;
            observation.validate()?;
            assert_eq!(
                observation.selection.scope_identity,
                cli_window.scope_identity
            );
            assert_eq!(
                observation.selection.catalog_revision,
                cli_window.catalog_revision
            );
            current_fingerprints.push(observation.fingerprint);
            // Independent Window leases bind distinct authority fingerprints.
            // Keep the catalog, selection identity, membership and source fields.
            body["scope_observation"]["fingerprint"] = json!("<window-lease>");
        }
        assert_ne!(current_fingerprints[0], current_fingerprints[1]);
        if let Some(previous) = &scope_fingerprints {
            assert_eq!(previous, &current_fingerprints);
        }
        scope_fingerprints = Some(current_fingerprints);
        assert_parity(&format!("{focus} Window map"), &scoped_cli, &scoped)?;
        assert_eq!(scoped["publication"], cli["publication"]);
        assert_eq!(
            scoped["scope_observation"]["members"][0]["memberships"][0]["project_id"],
            json!(project)
        );
        assert_eq!(scoped["scope_observation"]["selection"]["owner"], "window");
        assert!(scoped["files"].as_u64().unwrap() < cli["files"].as_u64().unwrap());

        assert_eq!(cli["schema"], "airk.agent.map/1", "{cli}");
        assert_eq!(cli["focus"], focus);
        assert_eq!(cli["read_scope"]["source"], "named");
        assert_eq!(cli["read_scope"]["index_ids"], json!([index]));
        let members = cli["scope_observation"]["members"]
            .as_array()
            .context("map scope members missing")?;
        assert_eq!(members.len(), 1);
        assert_eq!(members[0]["index_id"], json!(index));
        assert_eq!(members[0]["source_root_ids"], json!([root_id]));
        let observed: airk_store::current::CurrentToken = serde_json::from_str(
            cli["publication"]
                .as_str()
                .context("map publication missing")?,
        )?;
        assert_eq!(observed.incarnation, publication.incarnation);
        assert_eq!(observed.sequence, publication.generation);
        assert_eq!(observed.digest, publication.revision);

        assert_eq!(cli["budget_tokens"], budget);
        let text = cli["text"].as_str().context("map text missing")?;
        assert_eq!(cli["approximate_tokens"], json!(text.len().div_ceil(4)));
        assert!(
            text.len() <= budget * 4 && text.contains("Main components"),
            "{text}"
        );
        let cuts = cli["cuts"].as_array().context("map cuts missing")?;
        if focus == "full" {
            assert!(cuts.is_empty() && text.contains("How to test"), "{cli}");
        } else {
            assert!(!text.contains("How to test"), "{text}");
            assert!(
                cuts.iter().any(|cut| cut
                    .as_str()
                    .is_some_and(|line| line.starts_with("Main components:"))),
                "{cli}"
            );
        }
    }
    Ok(())
}

#[tokio::test]
async fn enabled_explicit_tools_do_not_trigger_hook_reads() -> Result<()> {
    use airk_core::{
        agent_assist::hook::{
            HOOK_SCHEMA, HookClient, HookEvent, HookEventKind, HookReason, StartSource, ToolKind,
        },
        usage::{RecordingMode, UsageOperation},
    };

    let fixture = Fixture::with_runtime_topology(false, 3, false, None, false, false, true)?;
    let _service = fixture.start().await?;
    for key in [
        "tools.map.enabled",
        "tools.coveringTests.enabled",
        "tools.related.enabled",
        "hooks.prefetch",
    ] {
        set_agent_tool(&fixture.control, key, true).await?;
    }
    let project = &fixture.registrations[0];
    let kernel = airk_kernel::Kernel::open_service_collection(
        Path::new(&project.root),
        Some(PathBuf::from(&project.data_root)),
        &project.collection,
    )?;
    let operations = [
        UsageOperation::SessionMap,
        UsageOperation::CoveringTests,
        UsageOperation::RelatedCode,
    ];
    let counts = || -> Result<Vec<Option<u64>>> {
        let view = kernel.usage_report(1)?;
        assert_eq!(view.policy.mode, RecordingMode::AggregatesOnly);
        Ok(operations
            .iter()
            .map(|operation| {
                view.report
                    .operations
                    .get(operation)
                    .map(|summary| summary.calls)
            })
            .collect())
    };
    let baseline = counts()?;
    for event in [
        HookEventKind::SessionStart {
            source: StartSource::Startup,
        },
        HookEventKind::SubagentStart {
            agent_type: Some("Explore".into()),
        },
        HookEventKind::PreToolUse {
            tool: ToolKind::Edit,
            paths: vec!["api/probe.rs".into()],
        },
        HookEventKind::PreToolUse {
            tool: ToolKind::Read,
            paths: vec!["api/probe.rs".into()],
        },
        HookEventKind::PreToolUse {
            tool: ToolKind::Search,
            paths: vec!["api/probe.rs".into()],
        },
        HookEventKind::PostToolUse {
            tool: ToolKind::Read,
            paths: vec!["api/probe.rs".into()],
        },
        HookEventKind::PostToolUse {
            tool: ToolKind::Search,
            paths: vec!["api/probe.rs".into()],
        },
        HookEventKind::PostToolUse {
            tool: ToolKind::Edit,
            paths: vec!["api/probe.rs".into()],
        },
    ] {
        let reply = crate::common::registry::request(
            &fixture.control,
            ControlMethod::AgentHook {
                event: HookEvent {
                    schema: HOOK_SCHEMA.into(),
                    client: HookClient::ClaudeCode,
                    session: "explicit-tool-settings".into(),
                    agent: None,
                    cwd: project.root.clone(),
                    event,
                    profile: None,
                    observations: Vec::new(),
                    tool_evidence: None,
                    failure_link: None,
                    command_result: None,
                },
            },
        )
        .await?;
        let ControlResponse::AgentHook { reply } = reply else {
            anyhow::bail!("legacy hook reply missing")
        };
        assert_eq!((reply.reason, reply.add), (HookReason::Disabled, None));
    }
    assert_eq!(counts()?, baseline);

    let index = fixture.indexes[0].to_string();
    let (code, stdout, stderr) = airkctl_full(
        &fixture,
        &[
            "tools",
            "call",
            "session_map",
            "--index",
            &index,
            "--args",
            r#"{"response_mode":"full"}"#,
        ],
    )
    .await?;
    assert_eq!(code, 0, "{stdout} {stderr}");
    assert!(
        counts()?[0] > baseline[0],
        "explicit map call was not counted"
    );
    Ok(())
}

#[tokio::test]
async fn one_tree_cli_keeps_reads_and_controls_inside_the_catalog_scope() -> Result<()> {
    let fixture = Fixture::new(true)?;
    let _service = fixture.start().await?;
    let project = fixture.projects[0].to_string();
    let index = fixture.indexes[0].to_string();
    let other = fixture.indexes[2].to_string();
    let window = pipe::open_window(
        &fixture.control,
        "CLI scope cutover",
        fixture.indexes[..2].to_vec(),
        vec![fixture.projects[0]],
    )
    .await?;

    // Project 0 only admits the api subtree. The catalog status read requires
    // the whole corpus, while lexical search can use the admitted subset.
    let (code, _, stderr) = airkctl_routed(
        &fixture,
        Some(&window),
        &["--output=json", "index", "status", "--index", &index],
    )
    .await?;
    assert_ne!(code, 0);
    assert_eq!(
        serde_json::from_str::<Value>(&stderr)?["code"],
        "scoped_read_unavailable"
    );

    let (code, narrowed, stderr) = airkctl_routed(
        &fixture,
        Some(&window),
        &[
            "--output=json",
            "search",
            "boundaryneedle",
            "--mode",
            "lexical",
            "--verification",
            "off",
            "--index",
            &index,
        ],
    )
    .await?;
    assert_eq!(code, 0, "{stderr}");
    let narrowed = body(&serde_json::from_str::<Value>(&narrowed)?)?;
    let members = narrowed["members"].as_array().context("narrowed members")?;
    assert_eq!(members.len(), 1, "{narrowed}");
    assert_eq!(members[0]["index_id"], index, "{narrowed}");

    let outside_args = json!({"index_ids":[other]}).to_string();
    for argv in [
        vec!["index", "status", "--index", &other],
        vec!["tools", "call", "airk_status", "--index", &other],
        vec![
            "tools",
            "call",
            "airk_status",
            "--index",
            &index,
            "--args",
            &outside_args,
        ],
        vec!["index", "resume", "--index", &index],
    ] {
        let (code, _, stderr) = airkctl_routed(
            &fixture,
            Some(&window),
            &[&["--output=json"][..], argv.as_slice()].concat(),
        )
        .await?;
        assert_ne!(code, 0, "{argv:?}");
        let refusal: Value = serde_json::from_str(&stderr)?;
        assert_eq!(
            refusal["code"], "scoped_read_unavailable",
            "{argv:?}: {refusal}"
        );
    }
    let (code, _, stderr) = airkctl_full(
        &fixture,
        &["--output=json", "index", "resume", "--project", &project],
    )
    .await?;
    assert_ne!(code, 0);
    let refusal: Value = serde_json::from_str(&stderr)?;
    assert_eq!(
        refusal["code"], "workbench_single_index_required",
        "{refusal}"
    );
    assert!(refusal["message"].as_str().unwrap().contains("--index"));
    let (code, stdout, stderr) = airkctl_full(
        &fixture,
        &["--output=json", "records", "list", "--project", &project],
    )
    .await?;
    assert_eq!(code, 0, "{stderr}");
    let listed = body(&serde_json::from_str(&stdout)?)?;
    assert_eq!(listed["schema"], "airk.workbench.read-work-list/2");
    assert_eq!(listed["result"]["records"], json!([]));
    let response = crate::common::registry::request(
        &fixture.control,
        ControlMethod::Projects {
            after: None,
            revision: None,
            limit: 8,
        },
    )
    .await?;
    let ControlResponse::Projects { page } = response else {
        anyhow::bail!(
            "fixture project observations unavailable: {}",
            serde_json::to_string(&response)?
        );
    };
    assert!(page.after.is_none());
    for registration in &fixture.registrations[..2] {
        assert!(
            page.projects
                .iter()
                .any(|row| row.registration.binding == registration.binding && row.paused)
        );
    }

    let root = Path::new(&fixture.registrations[2].root).join("api");
    let root = root.to_str().context("test scope root")?;
    let project = fixture.projects[2].to_string();
    let (inferred, _, stderr) = airkctl_full(
        &fixture,
        &["--root", root, "--output=json", "index", "status"],
    )
    .await?;
    assert_eq!(inferred, 0, "{stderr}");
    let (explicit, _, stderr) = airkctl_full(
        &fixture,
        &["--project", &project, "--output=json", "index", "status"],
    )
    .await?;
    assert_eq!(explicit, 0, "{stderr}");
    Ok(())
}

#[tokio::test]
async fn workbench_terminal_observes_the_live_window_scope_for_each_member_count() -> Result<()> {
    use airk_core::{
        combined_reads::SelectedScopeObservation,
        scoped_reads::SelectionOwnerKind,
        service::{ToolResponseMode, ToolSelection, WindowScopeSelection},
    };
    let fixture = Fixture::new(true)?;
    let _service = fixture.start().await?;
    let clock = pipe::clock(&fixture.control).await?;
    let opened = crate::common::registry::request(
        &fixture.control,
        ControlMethod::WindowOpen {
            label: "Terminal scope parity".into(),
            owner_pid: std::process::id(),
        },
    )
    .await?;
    let ControlResponse::WindowOpened {
        window_id, lease, ..
    } = opened
    else {
        anyhow::bail!(
            "terminal window did not open: {}",
            serde_json::to_string(&opened)?
        );
    };
    for (project, indexes) in [
        (fixture.projects[2], vec![fixture.indexes[2]]),
        (
            fixture.projects[0],
            vec![fixture.indexes[0], fixture.indexes[1]],
        ),
    ] {
        let selected = crate::common::registry::request(
            &fixture.control,
            ControlMethod::WindowScopeGrant {
                window_id,
                lease: lease.clone(),
                selection: WindowScopeSelection {
                    namespace: clock.namespace,
                    expected_catalog_revision: clock.revision,
                    project_ids: vec![project],
                    index_ids: indexes.clone(),
                },
            },
        )
        .await?;
        let ControlResponse::WindowScopeGranted {
            scope_identity,
            catalog_revision,
            ..
        } = selected
        else {
            anyhow::bail!(
                "terminal selection refused: {}",
                serde_json::to_string(&selected)?
            );
        };
        let selection = ToolSelection::Window {
            window_id,
            lease: lease.clone(),
        };
        let mut scope_args = json!({
            "project_ids": [project],
            "index_ids": indexes,
            "member_availability": "report",
        });
        let read = |tool: &str, arguments: &Value| {
            crate::common::registry::request(
                &fixture.control,
                ControlMethod::ToolsCall {
                    tool: tool.into(),
                    arguments: arguments.as_object().expect("fixture arguments").clone(),
                    selection: selection.clone(),
                    response_mode: ToolResponseMode::Full,
                    usage_client: airk_core::usage::ClientFamily::Cli,
                    read_attempt: None,
                },
            )
        };
        let tool = if project == fixture.projects[0] {
            // Decision 38 refuses whole-corpus Status before a partial read.
            let status = read("airk_status", &scope_args).await?;
            let ControlResponse::ToolResult { result } = status else {
                anyhow::bail!(
                    "partial Status returned {}",
                    serde_json::to_string(&status)?
                );
            };
            assert_eq!(result["isError"], true, "{result}");
            let refusal = body(&result)?;
            assert_eq!(refusal["error"]["code"], "scoped_read_unavailable");
            assert_eq!(refusal["error"]["query_submitted"], false);
            assert_eq!(refusal["requested_scope"]["confirmed"], false);
            scope_args["query"] = json!("boundaryneedle");
            scope_args["mode"] = json!("lexical");
            "airk_search"
        } else {
            "airk_status"
        };
        let mut observations = Vec::new();
        for _ in 0..2 {
            let reply = read(tool, &scope_args).await?;
            let ControlResponse::ToolResult { result } = reply else {
                anyhow::bail!(
                    "terminal scope observation refused: {}",
                    serde_json::to_string(&reply)?
                );
            };
            assert_ne!(result["isError"], true, "{result}");
            let result = body(&result)?;
            // Every selected member can complete a scope-aware Search, even
            // when the same window cannot observe whole-corpus Status.
            assert_eq!(result["partial"], false, "{result}");
            let members = result["members"].as_array().context("selected members")?;
            assert_eq!(members.len(), indexes.len());
            for (member, index) in members.iter().zip(&indexes) {
                assert_eq!(member["index_id"], json!(index));
                assert_eq!(member["outcome"], "complete");
            }
            let observed: SelectedScopeObservation =
                serde_json::from_value(result["selection"].clone())?;
            assert_eq!(observed.selection.owner, SelectionOwnerKind::Window);
            assert_eq!(observed.selection.scope_identity, scope_identity);
            assert_eq!(observed.selection.catalog_revision, catalog_revision);
            assert_eq!(observed.project_ids, [project]);
            assert_eq!(observed.index_ids, indexes);
            observations.push(observed);
        }
        assert_eq!(observations[0], observations[1]);
    }
    assert!(matches!(
        crate::common::registry::request(
            &fixture.control,
            ControlMethod::WindowClose { window_id, lease }
        )
        .await?,
        ControlResponse::WindowClosed {}
    ));
    Ok(())
}
// Represent an owner setting retained from an earlier working installation.
// This fixture has an empty private model cache.
fn seed_retained_scoring(control: &Path, keys: &[&str], enabled: bool) -> Result<()> {
    use airk_core::agent_assist::settings::{
        MAX_FILE_BYTES, SETTINGS_FILE, SettingChange, SettingsApply, Store,
    };
    // Render changes with the Core settings writer in a disposable directory.
    // Only the private-record writer may publish the live control record.
    let staging = tempfile::tempdir()?;
    let directory = staging.path().join("private");
    airk_cli::local_ipc::prepare_root(&directory)?;
    let path = directory.join(SETTINGS_FILE);
    if let Some(existing) =
        airk_ipc::private_record::read_private(control, SETTINGS_FILE, MAX_FILE_BYTES)?
    {
        fs::write(&path, existing)?;
    }
    let store = Store::new(path.clone());
    store
        .apply_owner(&SettingsApply {
            expected_revision: store.document("").revision,
            section: String::new(),
            changes: keys
                .iter()
                .map(|key| SettingChange {
                    key: (*key).into(),
                    value: Some(json!(enabled)),
                })
                .collect(),
            restore_all: false,
            remove_section: false,
        })
        .map_err(|(code, message)| anyhow::anyhow!("{code}: {message}"))?;
    airk_ipc::private_record::write_private(
        control,
        SETTINGS_FILE,
        &fs::read(path)?,
        MAX_FILE_BYTES,
        true,
    )
}

#[cfg(unix)]
#[test]
fn retained_scoring_seed_is_private_under_unix_umask_022() -> Result<()> {
    use airk_core::agent_assist::settings::{MAX_FILE_BYTES, SETTINGS_FILE};
    use airk_core::workbench_scoring::SEARCH_KEY;
    use std::os::unix::{fs::PermissionsExt, process::CommandExt};

    const CHILD: &str = "AIRK_TEST_RETAINED_SCORING_UMASK_CHILD";
    if std::env::var_os(CHILD).is_some() {
        let owner = tempfile::tempdir()?;
        let control = owner.path().join("control");
        airk_cli::local_ipc::prepare_root(&control)?;
        // Search scoring is now on by default. Persist the nondefault value
        // so the fixture exercises publication of an actual retained entry.
        seed_retained_scoring(&control, &[SEARCH_KEY], false)?;
        let path = control.join(SETTINGS_FILE);
        assert_eq!(fs::metadata(&path)?.permissions().mode() & 0o777, 0o600);
        let bytes =
            airk_ipc::private_record::read_private(&control, SETTINGS_FILE, MAX_FILE_BYTES)?
                .context("missing retained settings")?;
        let settings: Value = serde_json::from_slice(&bytes)?;
        assert_eq!(settings[SEARCH_KEY], false);
        return Ok(());
    }
    let mut child = Command::new(std::env::current_exe()?);
    child
        .args([
            "--exact",
            "retained_scoring_seed_is_private_under_unix_umask_022",
            "--nocapture",
        ])
        .env(CHILD, "1");
    // SAFETY: umask is async-signal-safe and changes only the spawned child.
    unsafe {
        child.pre_exec(|| {
            libc::umask(0o022);
            Ok(())
        });
    }
    let output = child.output()?;
    ensure!(
        output.status.success(),
        "private settings seed failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    ensure!(
        String::from_utf8_lossy(&output.stdout).contains("1 passed"),
        "umask child selected no tests"
    );
    Ok(())
}

#[cfg(not(feature = "local-inference"))]
#[tokio::test]
async fn scoring_preserves_ordinary_search_without_local_inference() -> Result<()> {
    use airk_core::workbench_scoring::{
        CONTEXT_KEY, ReadRefusal, Request, SEARCH_KEY, SearchScoring, Status,
    };

    let fixture = Fixture::with_agent_code(true, false)?;
    let predecessor = fixture.control.join("arbiter-v3");
    fs::create_dir(&predecessor)?;
    let settings_path = predecessor.join("configuration.json");
    let predecessor_bytes = b"intentionally invalid predecessor data";
    fs::write(&settings_path, predecessor_bytes)?;
    seed_retained_scoring(&fixture.control, &[SEARCH_KEY, CONTEXT_KEY], true)?;
    let _service = fixture.start().await?;

    let read_status = || async {
        let (code, stdout, stderr) = airkctl_full(&fixture, &["scoring", "status"]).await?;
        ensure!(code == 0, "{stderr}");
        let status: Status = serde_json::from_str(&stdout)?;
        assert!(status.ordinary_retrieval);
        assert!(status.availability.is_none());
        Ok::<_, anyhow::Error>(status)
    };
    let read_search = || async {
        let args = r#"{"query":"boundaryneedle","mode":"lexical","limit":8}"#;
        let index = fixture.indexes[0].to_string();
        let (code, stdout, stderr) = airkctl_full(
            &fixture,
            &["search", "--index", &index, "--args", args, "--output=json"],
        )
        .await?;
        ensure!(code == 0, "{stderr}");
        let envelope: Value = serde_json::from_str(&stdout)?;
        let result = body(&envelope)?;
        assert!(
            result.to_string().contains("Original isolated source"),
            "{result}"
        );
        assert!(result.get("focus").is_none_or(Value::is_null), "{result}");
        Ok::<_, anyhow::Error>((result, SearchScoring::from_tool_result(&envelope)))
    };
    let initial = read_status().await?;
    assert!(initial.search_enabled && initial.screen_context_enabled);
    let (fallback, order) = read_search().await?;
    assert!(
        matches!(
            order,
            Some(SearchScoring::Ordinary {
                reason: ReadRefusal::Unsupported,
                ..
            })
        ),
        "{order:?}"
    );
    set_agent_tool(&fixture.control, SEARCH_KEY, false).await?;
    let observed = read_status().await?;
    assert!(!observed.search_enabled && observed.screen_context_enabled);
    assert_ne!(
        observed.configuration_revision,
        initial.configuration_revision
    );
    let (ordinary, order) = read_search().await?;
    assert!(order.is_none(), "{order:?}");
    assert_parity(
        "ordinary Search without local inference",
        &ordinary,
        &fallback,
    )?;
    let owner_status = crate::common::registry::request(
        &fixture.control,
        ControlMethod::WorkbenchScoring {
            request: Request::Status,
        },
    )
    .await?;
    assert!(
        matches!(owner_status, ControlResponse::WorkbenchScoring { scoring }
        if !scoring.search_enabled && scoring.screen_context_enabled && scoring.ordinary_retrieval)
    );
    assert_eq!(fs::read(settings_path)?, predecessor_bytes);
    fixture.assert_sources_unchanged()
}

#[cfg(not(feature = "local-inference"))]
#[tokio::test]
async fn screen_context_reports_unsupported_and_honors_opt_out_without_local_inference()
-> Result<()> {
    use airk_core::workbench_scoring::{
        CONTEXT_KEY, ContextCandidate, ContextScoring, ReadRefusal, Request,
    };

    let fixture = Fixture::with_agent_code(false, false)?;
    let _service = fixture.start().await?;
    let request = || ControlMethod::WorkbenchScoring {
        request: Request::ScoreScreenContext {
            query: "Which scope is active?".into(),
            ordinary_count: 2,
            candidates: vec![
                ContextCandidate {
                    item_id: airk_core::identity::Incarnation::from_bytes([81; 16]),
                    text: "The selected project owns this scope.".into(),
                },
                ContextCandidate {
                    item_id: airk_core::identity::Incarnation::from_bytes([82; 16]),
                    text: "The vendor chooser lists available agent tools.".into(),
                },
            ],
        },
    };
    let score = || crate::common::registry::request(&fixture.control, request());
    let expected = ReadRefusal::Unsupported;
    assert!(matches!(score().await?,
        ControlResponse::WorkbenchContextScoring { scoring: ContextScoring::Ordinary { reason } }
            if reason == expected
    ));
    set_agent_tool(&fixture.control, CONTEXT_KEY, false).await?;
    assert!(matches!(
        score().await?,
        ControlResponse::WorkbenchContextScoring {
            scoring: ContextScoring::Disabled
        }
    ));
    Ok(())
}

#[tokio::test]
async fn workbench_settings_owner_pipe_preserves_admin_boundary() -> Result<()> {
    use airk_core::agent_assist::settings::{SettingChange, SettingsApply, SettingsDocument};
    let fixture = Fixture::new(true)?;
    let _service = fixture.start().await?;
    let (code, stdout, stderr) = airkctl_full(&fixture, &["settings", "show"]).await?;
    assert_eq!(code, 0, "{stderr}");
    let first: SettingsDocument = serde_json::from_str(&stdout)?;
    let request = SettingsApply {
        expected_revision: first.revision,
        section: String::new(),
        changes: vec![
            SettingChange {
                key: "workbench.childLimit".into(),
                value: Some(json!(8)),
            },
            SettingChange {
                key: "workbench.childLimitCautionAcceptedFor".into(),
                value: Some(json!(8)),
            },
        ],
        restore_all: false,
        remove_section: false,
    };
    let mut session = AgentParitySession::start(&fixture)?;
    let admin_reply = session.call(json!({"admin_call":{
        "operation":"agents.settings_apply",
        "body":ControlMethod::AgentSettingsApply { request: request.clone() },
        "deadline_ms":15000
    }}))?;
    assert_eq!(admin_reply["status"], "admin_chunk", "{admin_reply}");
    let chunk: airk_core::native_admin::NativeAdminChunk =
        serde_json::from_value(admin_reply["chunk"].clone())?;
    chunk.validate()?;
    let reply: Value = serde_json::from_slice(&chunk.data)?;
    assert_eq!(reply["error"]["code"], "settings_owner_required");
    assert!(!fixture.control.join("agent-settings.json").exists());

    let owner_method = ControlMethod::AgentSettingsApplyOwner { request };
    let refused = session.call(json!({"control":{"method":owner_method}}))?;
    assert_eq!(refused["code"], "session_command_refused", "{refused}");
    let response = crate::common::registry::request(&fixture.control, owner_method).await?;
    let ControlResponse::AgentSettings { document } = response else {
        anyhow::bail!("owner apply failed: {}", serde_json::to_string(&response)?);
    };
    // This is the core witness for both scoring defaults on and the (8, 8) child policy.
    assert_eq!(document.digest, "3b0e843fe869ee12");
    let data: Value =
        serde_json::from_slice(&fs::read(fixture.control.join("agent-settings.json"))?)?;
    assert_eq!(data["workbench.childLimit"], 8);
    assert_eq!(data["workbench.childLimitCautionAcceptedFor"], 8);
    Ok(())
}

#[tokio::test]
async fn workbench_reads_observe_loopback_disclosure_and_native_parity() -> Result<()> {
    use airk_core::workbench_records::{
        Authority, Capture, Conversation, ConversationState, ConversationTurn, ExcerptState,
        Observation, RECORD_SCHEMA, RecordBody, RecordClass, RecordDraft, RecordReference,
        RetentionMode, TrailEvent, WorkRecord, WorkbenchId, payload_digest,
    };
    use airk_service::workbench_records::{ClassPolicy, RecordScope, WriteResult, bind};

    const ROWS: &str =
        include_str!("../../airk-core/tests/fixtures/workbench_records/trail-event-v1.jsonl");
    let fixture = Fixture::new(true)?;
    let _service = fixture.start().await?;
    let index = fixture.indexes[2];
    let repo = bind(&fixture.control)?;
    let admitted = RecordScope::new(index, []);
    let session_id = TrailEvent::decode(
        ROWS.lines()
            .next()
            .context("missing trail case")?
            .as_bytes(),
    )?
    .session_id;
    for wire in ROWS.lines().take(3) {
        let mut event = TrailEvent::decode(wire.as_bytes())?.draft();
        event.index_id = index;
        assert!(matches!(
            repo.append(&admitted, event)?,
            WriteResult::Accepted(_)
        ));
    }
    let id = |byte| -> WorkbenchId { Incarnation::from_bytes([byte; 16]).try_into().unwrap() };
    let decision = |n| {
        let references = if n == 3 {
            [1, 2]
                .into_iter()
                .map(|target| RecordReference {
                    class: RecordClass::Decision,
                    id: id(target),
                    locator: None,
                })
                .collect()
        } else {
            Vec::new()
        };
        RecordDraft {
            id: id(n),
            index_id: index,
            body: RecordBody::Decision {
                text: format!("Private synthetic decision {n}."),
                decided_by: "Release owner".into(),
                authority: Authority::Unverified,
                scope: "Workbench fixture".into(),
                corrects: None,
                references,
            },
        }
    };
    for n in [1, 2, 3] {
        assert!(matches!(
            repo.save_record(&admitted, decision(n))?,
            WriteResult::Accepted(_)
        ));
    }

    // Insert a retained row with a past save time without advancing the service clock.
    let expired = WorkRecord::stamp(decision(4), 1, RetentionMode::Days90, None)?;
    let payload = serde_json::to_vec(&expired)?;
    let digest = payload_digest(RECORD_SCHEMA, &payload);
    assert_eq!(
        Connection::open(fixture.control.join("workbench-records/records.sqlite3"))?.execute(
            "INSERT INTO wb_record (index_id,id,class,payload_json,payload_sha256) \
             VALUES (?1,?2,'decision',?3,?4)",
            params![
                index.to_string(),
                id(4).to_string(),
                payload,
                digest.as_bytes().as_slice()
            ],
        )?,
        1
    );

    repo.set_policy(
        RecordClass::Conversation,
        ClassPolicy {
            capture: Some(Capture::FullText),
            ..ClassPolicy::default_for(RecordClass::Conversation)
        },
    )?;
    let mut conversation = Conversation::new(
        id(5),
        "Private fixture conversation".into(),
        ConversationState::Open,
    );
    conversation.turns.push(ConversationTurn {
        turn_id: id(7),
        session_id,
        prompt: Some("Private fixture conversation prompt".into()),
        reply: None,
        sent_packet: None,
    });
    assert!(matches!(
        repo.save_record(
            &admitted,
            RecordDraft {
                id: id(5),
                index_id: index,
                body: RecordBody::Conversation { conversation },
            },
        )?,
        WriteResult::Accepted(_)
    ));

    // These rows were admitted when saved under a different source root.
    let outside_root = SourceRootId::from_identity(Incarnation::from_bytes([0xfe; 16]));
    let outside_scope = RecordScope::new(index, [outside_root]);
    let mut event = TrailEvent::decode(
        ROWS.lines()
            .nth(3)
            .context("missing output case")?
            .as_bytes(),
    )?
    .draft();
    event.index_id = index;
    let Observation::OutputAssertion { output, .. } = &mut event.event else {
        anyhow::bail!("output case changed witness kind")
    };
    output.index_id = index;
    output.source_root_id = outside_root;
    output.source_relative_path = "private/synthetic-hidden.md".into();
    let source = output.clone();
    let outside_turn = event.turn_id;
    assert!(matches!(
        repo.append(&outside_scope, event)?,
        WriteResult::Accepted(_)
    ));
    assert!(matches!(
        repo.save_record(
            &outside_scope,
            RecordDraft {
                id: id(6),
                index_id: index,
                body: RecordBody::SelectedEvidence {
                    source,
                    excerpt: Some("Private detached evidence excerpt".into()),
                    excerpt_state: ExcerptState::EditedExcerpt,
                    witnesses: vec![],
                },
            },
        )?,
        WriteResult::Accepted(_)
    ));

    let index_name = index.to_string();
    let mut mcp = McpSession::start_configured(&fixture, &index_name)?;
    let listed = mcp.request(2, "tools/list", json!({}))?;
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

    let clock = pipe::clock(&fixture.control).await?;
    let mut session = AgentParitySession::start(&fixture)?;
    let select = |index, project| {
        json!({"scope_select":{"selection":{
            "namespace":clock.namespace,"expected_catalog_revision":clock.revision,
            "index_ids":[index],"project_ids":[project]
        }}})
    };
    let window = session.call(select(index, fixture.projects[2]))?;
    ensure!(
        window["status"] == "scope",
        "whole-root I2 grant refused: {window}"
    );

    let trail = json!({"session":session_id});
    let loopback = workbench_mcp(&mut mcp, 3, "trail_query", &trail)?;
    assert_eq!(loopback["result"]["events"].as_array().unwrap().len(), 3);
    assert_eq!(loopback["result"]["gaps"], json!([]));
    assert_eq!(
        loopback["result"]["unavailable"],
        json!([{"sequence":4,"turn_id":outside_turn,"reason":"out_of_scope"}])
    );
    assert_eq!(loopback["result"]["lead_coverage"], "unavailable");
    assert_eq!(loopback["result"]["related_leads"], json!([]));
    assert!(!loopback.to_string().contains("synthetic-hidden.md"));
    assert_eq!(
        loopback,
        workbench_cli(&fixture, Some(&index_name), "trail_query", &trail).await?
    );
    assert_eq!(
        loopback,
        workbench_session(&mut session, "trail_query", &trail)?
    );
    assert_eq!(
        workbench_cli(
            &fixture,
            Some("absent-workbench-index"),
            "trail_query",
            &json!({"session":session_id,"max_bytes":4096})
        )
        .await?["result"]["status"],
        "not_indexed",
    );

    let trace = json!({"ref":{"class":"decision","id":id(3)},"view":"trace","limit":1});
    let public = workbench_mcp(&mut mcp, 4, "read_work", &trace)?;
    assert_eq!(public["result"]["record"]["title"], "Decision");
    assert_eq!(
        public["result"]["record"]["decision_owner"],
        "Release owner"
    );
    assert_eq!(
        public["result"]["record"]["citations"]
            .as_array()
            .unwrap()
            .len(),
        2
    );
    assert!(public["result"]["record"]["full_text"].is_null());
    let default = workbench_policy(&fixture, None).await?;
    assert_eq!(default["full_text"], false);
    assert_eq!(
        default["warning"],
        "Local programs running as you can read saved records when full text is enabled."
    );
    workbench_policy_is_owner_only(&fixture, &mut mcp, &mut session, &index_name).await?;
    assert_eq!(workbench_policy(&fixture, None).await?["full_text"], false);

    let on = workbench_policy(&fixture, Some(true)).await?;
    assert_eq!(on["full_text"], true);
    let stored: Value =
        serde_json::from_slice(&fs::read(fixture.control.join("agent-settings.json"))?)?;
    assert_eq!(stored["workbench.readWork.loopbackFullText"], true);
    let enabled = workbench_mcp(&mut mcp, 6, "read_work", &trace)?;
    assert_eq!(
        enabled["result"]["record"]["full_text"]["body"]["text"],
        "Private synthetic decision 3."
    );
    let mut resumed = trace.clone();
    resumed["cursor"] = enabled["result"]["next_cursor"].clone();
    assert!(resumed["cursor"].is_string());
    let next = workbench_mcp(&mut mcp, 7, "read_work", &resumed)?;
    assert_eq!(
        next["result"]["references"][0]["reference"]["id"],
        json!(id(2))
    );
    assert!(next["result"]["next_cursor"].is_null());

    let detail = json!({"ref":trace["ref"]});
    let private = workbench_mcp(&mut mcp, 8, "read_work", &detail)?;
    assert_eq!(
        private,
        workbench_cli(&fixture, Some(&index_name), "read_work", &detail).await?
    );
    assert_eq!(
        private,
        workbench_session(&mut session, "read_work", &detail)?
    );
    for (request_id, class, record_id, status) in [
        (20, "decision", id(4), "expired"),
        (21, "selected_evidence", id(6), "not_found"),
        (22, "decision", id(5), "not_found"),
    ] {
        let args = json!({"ref":{"class":class,"id":record_id}});
        let reply = workbench_mcp(&mut mcp, request_id, "read_work", &args)?;
        assert_eq!(reply["result"]["disclosure"], "full_text");
        assert_eq!(reply["result"]["status"], status);
        assert_eq!(reply["result"]["record"], Value::Null);
        assert_eq!(reply, workbench_session(&mut session, "read_work", &args)?);
    }
    let conversation_args = json!({"ref":{"class":"conversation","id":id(5)}});
    let refused = mcp.request(
        23,
        "tools/call",
        json!({"name":"read_work","arguments":conversation_args}),
    )?;
    assert_eq!(refused["result"]["isError"], true);
    assert!(!refused.to_string().contains("Private fixture conversation"));
    let refused = session.call(json!({"invoke":{
        "argv":["tools","call","read_work","--args",conversation_args.to_string()],
        "deadline_ms":15000
    }}))?;
    assert_ne!(refused["exit_code"], 0);
    assert!(!refused.to_string().contains("Private fixture conversation"));
    assert_eq!(
        workbench_mcp(&mut mcp, 24, "trail_query", &trail)?,
        loopback
    );

    let off = workbench_policy(&fixture, Some(false)).await?;
    assert_eq!(off["full_text"], false);
    assert_eq!(
        workbench_mcp(&mut mcp, 9, "read_work", &resumed)?["result"],
        json!({"reason":"cursor_expired"})
    );
    let revoked = workbench_mcp(&mut mcp, 10, "read_work", &detail)?;
    assert_eq!(revoked["result"]["disclosure"], "titles_only");
    assert!(revoked["result"]["record"]["full_text"].is_null());
    assert_eq!(
        private,
        workbench_session(&mut session, "read_work", &detail)?
    );

    let list = json!({"view":"list","project_id":fixture.projects[2]});
    let owner_list = workbench_session(&mut session, "read_work", &list)?;
    assert_eq!(
        owner_list,
        workbench_cli(&fixture, Some(&index_name), "read_work", &list).await?,
    );
    assert_eq!(owner_list["schema"], "airk.workbench.read-work-list/1");
    assert_eq!(owner_list["result"]["disclosure"], "full_text");
    let items = owner_list["result"]["records"]
        .as_array()
        .context("record list missing")?;
    assert_eq!(
        items
            .iter()
            .map(|row| row["ref"]["id"].clone())
            .collect::<Vec<_>>(),
        [json!(id(1)), json!(id(2)), json!(id(3))]
    );
    assert!(
        items
            .iter()
            .all(|row| row["record"]["full_text"].is_object())
    );
    assert_eq!(owner_list["result"]["next_cursor"], Value::Null);
    let public_list = workbench_mcp(&mut mcp, 26, "read_work", &list)?;
    assert_eq!(public_list["result"]["disclosure"], "titles_only");
    assert!(
        !public_list
            .to_string()
            .contains("Private synthetic decision")
    );
    workbench_policy(&fixture, Some(true)).await?;
    assert_eq!(owner_list, workbench_mcp(&mut mcp, 27, "read_work", &list)?);

    // The I2 Admin pipe remains a native owner channel, separate from the
    // cookieless browser endpoint and the loopback MCP setting.
    let native_admin_scope = select(index, fixture.projects[2]);
    let grant = session.admin(
        "search.select_scope",
        json!({"admin_scope_grant":{
            "selection": native_admin_scope["scope_select"]["selection"]
        }}),
    )?;
    assert_eq!(grant["result"]["status"], "admin_scope_granted", "{grant}");
    let native_admin_list = session.admin(
        "search.call",
        json!({"tools_call":{
            "tool":"read_work","arguments":list,"selection":"admin",
            "response_mode":"full","usage_client":"unknown"
        }}),
    )?;
    assert_eq!(body(&native_admin_list["result"]["result"])?, owner_list);
    workbench_policy(&fixture, Some(false)).await?;

    let restricted = session.call(select(fixture.indexes[0], fixture.projects[0]))?;
    ensure!(
        restricted["status"] == "scope",
        "prefix fixture grant refused: {restricted}"
    );
    let foreign_list = session.call(
        json!({"invoke":{"argv":["tools","call","read_work","--args",list.to_string()],
        "deadline_ms":15000}}),
    )?;
    ensure!(
        foreign_list.to_string().contains("scoped_read_unavailable"),
        "foreign Project admitted: {foreign_list}"
    );
    // This private prefix grant has no retained MCP witness for the session.
    let withheld = workbench_session(&mut session, "trail_query", &trail)?;
    assert_eq!(withheld["schema"], "airk.workbench.trail-query/1");
    let page = &withheld["result"];
    assert_eq!(page["status"], "no_session");
    assert_eq!(page["session_id"], Value::Null);
    assert_eq!(page["events"], json!([]));
    assert_eq!(page["next_cursor"], Value::Null);
    Ok(())
}

#[tokio::test]
async fn workbench_record_commands_reopen_with_native_disclosure() -> Result<()> {
    use airk_core::workbench_records::{
        ActivityState, Authority, Disposition, ExcerptState, LineRange, RecordBody, RecordClass,
        RecordDraft, RecordReference, ReportStatement, SourceLocator, StatementBasis, WorkbenchId,
    };
    use airk_service::workbench_records::{RecordScope, WriteResult, bind};
    use sha2::{Digest, Sha256};

    let fixture = Fixture::new(true)?;
    let index = fixture.indexes[2];
    let registration = &fixture.registrations[2];
    let root = SourceRootId::from_identity(Incarnation::from_bytes([52; 16]));
    let path = "api/policy.md";
    let kernel = airk_kernel::Kernel::open_service_collection(
        Path::new(&registration.root),
        Some(PathBuf::from(&registration.data_root)),
        &registration.collection,
    )?;
    let locator = SourceLocator {
        index_id: index,
        source_root_id: root,
        publication: kernel
            .recover_service_publication()?
            .context("fixture publication")?,
        source_relative_path: path.into(),
        content_sha256: Some(Sha256Digest::from_bytes(
            Sha256::digest(fs::read(Path::new(&registration.root).join(path))?).into(),
        )),
        lines: Some(LineRange { first: 2, last: 2 }),
    };
    drop(kernel);
    let _service = fixture.start().await?;
    let repo = bind(&fixture.control)?;
    let scope = RecordScope::new(index, [root]);
    let id = |n| -> WorkbenchId { Incarnation::from_bytes([n; 16]).try_into().unwrap() };
    let reference = RecordReference {
        class: RecordClass::SelectedEvidence,
        id: id(4),
        locator: Some(locator.clone()),
    };
    let draft = |n, body| RecordDraft {
        id: id(n),
        index_id: index,
        body,
    };
    let evidence = draft(
        4,
        RecordBody::SelectedEvidence {
            source: locator.clone(),
            excerpt: Some("Original isolated source.".into()),
            excerpt_state: ExcerptState::SourceExcerpt,
            witnesses: vec![],
        },
    );
    let note = draft(
        3,
        RecordBody::ReviewNote {
            text: "Hold sign-off pending validation.".into(),
            author: "Fixture reviewer".into(),
            disposition: Some(Disposition::HoldSignOff),
            references: vec![],
        },
    );
    assert!(matches!(
        repo.save_disposition(&scope, note, vec![evidence])?,
        WriteResult::Accepted(_)
    ));
    let decision_text = format!(
        "First line\nEvidence still governs.\n{}",
        "Fixture decision with explicit evidence. ".repeat(125),
    );
    let stated = |text: &str| ReportStatement {
        text: text.into(),
        basis: StatementBasis::StatedRationale,
        references: vec![],
    };
    for row in [
        draft(
            1,
            RecordBody::Decision {
                text: decision_text.clone(),
                decided_by: "Fixture decision owner".into(),
                authority: Authority::Unverified,
                scope: "Policy wording".into(),
                corrects: None,
                references: vec![
                    reference.clone(),
                    RecordReference {
                        class: RecordClass::Decision,
                        id: id(7),
                        locator: None,
                    },
                ],
            },
        ),
        draft(
            2,
            RecordBody::Brief {
                version: 2,
                purpose: "Summarize the source policy".into(),
                recipient: "Release team".into(),
                text: "The source policy is unchanged.".into(),
                references: vec![reference.clone()],
            },
        ),
        draft(
            5,
            RecordBody::ChangeReport {
                requested: vec![stated("Review the release.")],
                decided_by: vec![stated("The release owner.")],
                rationale: vec![ReportStatement {
                    text: "The change may affect reviewers.".into(),
                    basis: StatementBasis::InferredRisk,
                    references: vec![],
                }],
                changes: vec![stated("Revised the introduction.")],
                evidence: vec![ReportStatement {
                    text: "The source records the approved wording.".into(),
                    basis: StatementBasis::ObservedResult,
                    references: vec![reference.clone()],
                }],
                remaining: vec![ReportStatement {
                    text: "Can the next release reuse it?".into(),
                    basis: StatementBasis::OpenQuestion,
                    references: vec![],
                }],
            },
        ),
        draft(
            6,
            RecordBody::Activity {
                session_id: id(9),
                through_sequence: 7,
                state: ActivityState::Reviewed,
                witnesses: vec![],
            },
        ),
    ] {
        assert!(matches!(
            repo.save_record(&scope, row)?,
            WriteResult::Accepted(_)
        ));
    }

    let clock = pipe::clock(&fixture.control).await?;
    let mut i2 = AgentParitySession::start(&fixture)?;
    let selected = i2.call(json!({"scope_select":{"selection":{
        "namespace":clock.namespace,"expected_catalog_revision":clock.revision,
        "index_ids":[index],"project_ids":[fixture.projects[2]]
    }}}))?;
    assert_eq!(selected["status"], "scope", "{selected}");
    let index = index.to_string();
    let project = registration.binding.to_string();
    let one_shot = |argv: &[&str]| {
        let mut command = Ctl::new();
        command
            .arg("--service-runtime-dir")
            .arg(&fixture.control)
            .args(argv);
        command
    };
    let owner = |argv: &[&str]| {
        let mut argv = argv.to_vec();
        argv.extend(["--index", &index]);
        one_shot(&argv)
    };
    let mut mcp = McpSession::start_configured(&fixture, &index)?;
    let expected_locator = serde_json::to_value(&locator)?;
    let decision = id(1).to_string();
    let no_scope = ["records", "show", "decision", &decision, "--output=json"];
    for args in [
        no_scope.to_vec(),
        [&["--service-project", &project][..], &no_scope[..]].concat(),
    ] {
        let refused = one_shot(&args).output()?;
        assert_eq!(refused.status.code(), Some(1));
        assert!(refused.stdout.is_empty());
        let error: Value = serde_json::from_slice(&refused.stderr)?;
        assert_eq!(error["code"], "workbench_record_scope_required");
    }
    let outside_binding = fixture.registrations[0].binding.to_string();
    let no_project_bypass = [&["--service-project", &outside_binding][..], &no_scope[..]].concat();
    let refused = i2.call(json!({"invoke":{"argv":no_project_bypass,"deadline_ms":15000}}))?;
    assert_eq!(refused["exit_code"], 1, "{refused}");
    assert_eq!(refused["error"]["code"], "scoped_read_unavailable");

    let mut owner_results = Vec::new();
    for (n, class, command, title, key, text) in [
        (
            1,
            "decision",
            "decision",
            "Decision",
            "text",
            decision_text.as_str(),
        ),
        (
            2,
            "brief",
            "brief",
            "Brief v2",
            "text",
            "The source policy is unchanged.",
        ),
        (
            3,
            "review_note",
            "review-note",
            "Review note",
            "text",
            "Hold sign-off pending validation.",
        ),
        (
            4,
            "selected_evidence",
            "selected-evidence",
            "Selected evidence",
            "excerpt",
            "Original isolated source.",
        ),
    ] {
        let request = json!({"ref":{"class":class,"id":id(n)}});
        let reference_id = id(n).to_string();
        let argv = ["records", "show", command, &reference_id, "--output=json"];
        let open = record_cli_read(&owner(&argv))?;
        let record = &open["structuredContent"]["result"]["record"];
        assert_eq!(open["structuredContent"]["result"]["status"], "found");
        assert_eq!(
            open["structuredContent"]["result"]["disclosure"],
            "full_text"
        );
        assert_eq!(record["title"], title);
        assert_eq!(record["full_text"]["body"][key], text);
        if class == "selected_evidence" {
            assert_eq!(record["locator"], expected_locator);
        } else {
            assert_eq!(
                record["citations"][0]["reference"]["locator"],
                expected_locator
            );
        }
        let class_flag = class.replace('_', "-");
        let shown = record_cli_read(&owner(&[
            "records",
            "show",
            &class_flag,
            &reference_id,
            "--output=json",
        ]))?;
        assert_eq!(shown, open);
        let human = owner(&["records", "show", &class_flag, &reference_id]).output()?;
        assert!(
            human.status.success(),
            "{}",
            String::from_utf8_lossy(&human.stderr)
        );
        let human = std::str::from_utf8(&human.stdout)?;
        assert!(human.starts_with(title));
        assert!(
            human.contains(text),
            "{class}: authorized prose was not preserved"
        );
        assert!(human.contains("Status: Found"));
        assert!(human.contains("api/policy.md"));
        let i2_out = record_session_invoke(&mut i2, &argv, 0)?;
        assert_eq!(record_session_envelope(&i2_out)?, open);

        let mut titles = open["structuredContent"].clone();
        titles["result"]["disclosure"] = json!("titles_only");
        titles["result"]["record"]["full_text"] = Value::Null;
        let public = record_mcp_envelope(&mut mcp, 10 + u64::from(n), &request)?;
        assert_eq!(public["structuredContent"], titles);
        owner_results.push((n, request, open));
    }
    assert_eq!(
        workbench_policy(&fixture, Some(true)).await?["full_text"],
        true
    );
    for (n, request, open) in owner_results {
        assert_eq!(
            record_mcp_envelope(&mut mcp, 20 + u64::from(n), &request)?,
            open
        );
    }

    assert_workbench_record_list_parity(&fixture, &mut i2, &mut mcp, &owner).await?;

    // The decision is the only matching row, and the fixture saves other classes
    // with greater IDs. An exact-size page can still have storage rows to scan.
    let mut decision_list = json!({
        "view":"list","project_id":fixture.projects[2],"classes":["decision"],"limit":1
    });
    let first = record_mcp_envelope(&mut mcp, 42, &decision_list)?;
    let first = &first["structuredContent"]["result"];
    assert_eq!(
        first["records"].as_array().context("decision rows")?.len(),
        1
    );
    assert_eq!(
        first["records"][0]["ref"],
        json!({"class":"decision","id":id(1)})
    );
    decision_list["cursor"] = json!(
        first["next_cursor"]
            .as_str()
            .context("decision scan continuation")?
    );
    let terminal = record_mcp_envelope(&mut mcp, 43, &decision_list)?;
    assert_eq!(
        terminal["structuredContent"],
        json!({"schema":"airk.workbench.read-work-list/1","result":{
            "project_id":fixture.projects[2],"index_id":index,"disclosure":"full_text",
            "records":[],"next_cursor":null
        }})
    );

    let human = owner(&["records", "trace", "decision", &decision]).output()?;
    assert!(
        human.status.success(),
        "{}",
        String::from_utf8_lossy(&human.stderr)
    );
    let human = std::str::from_utf8(&human.stdout)?;
    assert!(human.contains("First line\nEvidence still governs.\n"));
    assert!(human.contains(&format!(
        "Reference (resolved): selected_evidence {}",
        id(4)
    )));
    assert!(human.contains(&format!("Reference (missing): decision {}", id(7))));
    assert!(human.contains(&format!("Publication: {}", locator.publication)));
    assert!(human.contains("Source: api/policy.md (lines 2–2)"));

    let argv = [
        "records",
        "trace",
        "decision",
        &decision,
        "--limit",
        "1",
        "--output=json",
    ];
    let mut trace = json!({"ref":{"class":"decision","id":id(1)},"view":"trace","limit":1});
    let cli_page = record_cli_read(&owner(&argv))?;
    let i2_page = record_session_envelope(&record_session_invoke(&mut i2, &argv, 0)?)?;
    let mcp_page = record_mcp_envelope(&mut mcp, 30, &trace)?;
    let first = &cli_page["structuredContent"]["result"]["references"][0];
    assert_eq!(first["status"], "resolved");
    assert_eq!(first["reference"]["id"], json!(id(4)));
    assert_eq!(first["retained_locator"], expected_locator);
    assert_eq!(
        with_scoped_record_cursor(&cli_page)?,
        with_scoped_record_cursor(&i2_page)?
    );
    assert_eq!(
        with_scoped_record_cursor(&cli_page)?,
        with_scoped_record_cursor(&mcp_page)?
    );

    let cursor = |reply: &Value| -> Result<String> {
        Ok(reply["structuredContent"]["result"]["next_cursor"]
            .as_str()
            .context("live cursor")?
            .to_owned())
    };
    let cli_cursor = cursor(&cli_page)?;
    let window_cursor = cursor(&i2_page)?;
    let mcp_cursor = cursor(&mcp_page)?;
    let human_page = owner(&argv[..argv.len() - 1]).output()?;
    assert!(human_page.status.success());
    assert!(
        std::str::from_utf8(&human_page.stdout)?
            .contains(&format!("Continue with --cursor {cli_cursor}"))
    );
    let cli_args = [&argv[..], &["--cursor", cli_cursor.as_str()]].concat();
    let window_args = [&argv[..], &["--cursor", window_cursor.as_str()]].concat();
    trace["cursor"] = json!(mcp_cursor);
    let next_cli = record_cli_read(&owner(&cli_args))?;
    let next_i2 = record_session_envelope(&record_session_invoke(&mut i2, &window_args, 0)?)?;
    let next_mcp = record_mcp_envelope(&mut mcp, 31, &trace)?;
    let second = &next_cli["structuredContent"]["result"];
    assert_eq!(second["references"].as_array().unwrap().len(), 1);
    assert_eq!(second["references"][0]["reference"]["id"], json!(id(7)));
    assert_eq!(second["references"][0]["status"], "missing");
    assert!(second["next_cursor"].is_null());
    assert_eq!(next_cli, next_i2);
    assert_eq!(next_cli, next_mcp);

    // Loopback cursors are not valid on native owner transports.
    let stale_args = [&argv[..], &["--cursor", mcp_cursor.as_str()]].concat();
    trace["cursor"] = json!(cli_cursor);
    let refused_budget = [
        "records",
        "show",
        "decision",
        &decision,
        "--max-bytes",
        "4096",
        "--output=json",
    ];
    for (request_id, argv, request, code) in [
        (32, stale_args.as_slice(), trace, "cursor_expired"),
        (
            33,
            refused_budget.as_slice(),
            json!({"ref":{"class":"decision","id":id(1)},"max_bytes":4096}),
            "byte_limit",
        ),
    ] {
        let expected = record_mcp_envelope(&mut mcp, request_id, &request)?;
        assert_eq!(expected["structuredContent"]["result"]["reason"], code);
        let output = owner(argv).output()?;
        let error: Value = serde_json::from_slice(&output.stderr)?;
        assert_eq!(error["code"], code);
        assert_eq!(error["native"], expected["structuredContent"]["result"]);
        assert_eq!(record_cli_envelope(output, 1)?, expected);
        let i2_out = record_session_invoke(&mut i2, argv, 1)?;
        assert_eq!(i2_out["error"], error);
        assert_eq!(record_session_envelope(&i2_out)?, expected);
    }
    Ok(())
}

async fn assert_workbench_record_list_parity(
    fixture: &Fixture,
    i2: &mut AgentParitySession,
    mcp: &mut McpSession,
    owner: impl Fn(&[&str]) -> Ctl,
) -> Result<()> {
    let project = fixture.projects[2].to_string();
    let argv = [
        "records",
        "list",
        "--project",
        &project,
        "--class",
        "change-report",
        "--class",
        "activity",
        "--retention",
        "days_90",
        "--limit",
        "1",
    ];
    let json_argv = [&argv[..], &["--output=json"]].concat();
    let request = json!({
        "view":"list","project_id":fixture.projects[2],"classes":["change_report","activity"],
        "retention":"days_90","limit":1
    });
    let cli = record_cli_read(&owner(&json_argv))?;
    let window = record_session_envelope(&record_session_invoke(i2, &json_argv, 0)?)?;
    let loopback = record_mcp_envelope(mcp, 40, &request)?;
    assert_eq!(
        with_scoped_record_cursor(&cli)?,
        with_scoped_record_cursor(&window)?
    );
    let first = &cli["structuredContent"]["result"];
    assert_eq!(
        cli["structuredContent"]["schema"],
        "airk.workbench.read-work-list/2"
    );
    assert_eq!(
        loopback["structuredContent"]["schema"],
        "airk.workbench.read-work-list/1"
    );
    assert_eq!(
        first["records"][0]["record"],
        loopback["structuredContent"]["result"]["records"][0]["record"]
    );
    assert_eq!(first["records"][0]["ref"]["class"], "change_report");
    let report = &first["records"][0]["record"]["full_text"]["body"];
    assert_eq!(report["evidence"][0]["basis"], "observed_result");
    assert_eq!(
        report["evidence"][0]["references"][0]["class"],
        "selected_evidence"
    );
    let human = owner(&argv).output()?;
    assert!(
        human.status.success(),
        "{}",
        String::from_utf8_lossy(&human.stderr)
    );
    let human = std::str::from_utf8(&human.stdout)?;
    for heading in [
        "What was requested?",
        "Who decided?",
        "Why this approach?",
        "What was done?",
        "What does the evidence establish?",
        "What remains?",
    ] {
        assert!(human.contains(heading), "{human}");
    }
    assert!(human.contains("Observed result: The source records the approved wording."));
    assert!(human.contains("Inferred risk: The change may affect reviewers."));
    assert!(human.contains("Record link: selected_evidence"));
    assert!(human.contains("Source: api/policy.md (lines 2–2)"));
    assert!(human.contains("Continue with --cursor "));

    let next = |result: &Value| -> Result<String> {
        Ok(result["structuredContent"]["result"]["next_cursor"]
            .as_str()
            .context("live record list continuation")?
            .to_owned())
    };
    let cli_cursor = next(&cli)?;
    let window_cursor = next(&window)?;
    let public_cursor = next(&loopback)?;
    let cli_next = [&json_argv[..], &["--cursor", cli_cursor.as_str()]].concat();
    let window_next = [&json_argv[..], &["--cursor", window_cursor.as_str()]].concat();
    let mut mcp_next = request.clone();
    mcp_next["cursor"] = json!(public_cursor);
    let cli = record_cli_read(&owner(&cli_next))?;
    let window = record_session_envelope(&record_session_invoke(i2, &window_next, 0)?)?;
    assert_eq!(cli, window);
    let legacy_next = record_mcp_envelope(mcp, 41, &mcp_next)?;
    let result = &cli["structuredContent"]["result"];
    assert_eq!(
        result["records"][0]["record"],
        legacy_next["structuredContent"]["result"]["records"][0]["record"]
    );
    assert_eq!(result.get("next_cursor"), Some(&Value::Null));
    assert_eq!(
        legacy_next["structuredContent"]["result"].get("next_cursor"),
        Some(&Value::Null)
    );
    let activity = &result["records"][0];
    assert_eq!(activity["ref"]["class"], "activity");
    assert_eq!(activity["record"]["full_text"]["body"]["state"], "reviewed");
    assert_eq!(
        activity["record"]["full_text"]["body"]["through_sequence"],
        7
    );

    let activity_id = activity["ref"]["id"]
        .as_str()
        .context("saved Activity ID")?;
    let human = owner(&["records", "show", "activity", activity_id]).output()?;
    assert!(
        human.status.success(),
        "{}",
        String::from_utf8_lossy(&human.stderr)
    );
    let human = std::str::from_utf8(&human.stdout)?;
    assert!(human.starts_with("Activity"));
    assert!(human.contains("Activity state: Reviewed"));
    assert!(human.contains("Through sequence: 7"));

    let stale = [&json_argv[..], &["--cursor", public_cursor.as_str()]].concat();
    let refused = owner(&stale).output()?;
    let error: Value = serde_json::from_slice(&refused.stderr)?;
    assert_eq!(error["code"], "cursor_expired");
    let envelope = record_cli_envelope(refused, 1)?;
    assert_eq!(
        envelope["structuredContent"]["result"],
        json!({"reason":"cursor_expired"})
    );

    workbench_policy(fixture, Some(false)).await?;
    let request = json!({"view":"list","project_id":project,"classes":["activity"]});
    let titles = record_mcp_envelope(mcp, 42, &request)?;
    let titles = &titles["structuredContent"]["result"];
    assert_eq!(titles["disclosure"], "titles_only");
    let [item] = titles["records"]
        .as_array()
        .context("titles-only Activity list")?
        .as_slice()
    else {
        anyhow::bail!("expected one Activity title: {titles}")
    };
    assert_eq!(item["record"]["title"], "Activity");
    assert_eq!(item["status"], "found");
    assert_eq!(item["record"]["full_text"], Value::Null);
    workbench_policy(fixture, Some(true)).await?;
    Ok(())
}

fn record_cli_read(command: &Ctl) -> Result<Value> {
    record_cli_envelope(read_retry::one_shot_read(command)?, 0)
}

fn record_cli_envelope(output: std::process::Output, code: i32) -> Result<Value> {
    assert_eq!(
        output.status.code(),
        Some(code),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    record_envelope(serde_json::from_slice(&output.stdout)?)
}

fn record_session_invoke(i2: &mut AgentParitySession, argv: &[&str], code: u8) -> Result<Value> {
    let response = i2.call(json!({"invoke":{"argv":argv,"deadline_ms":15000}}))?;
    assert_eq!(response["status"], "invoked", "{response}");
    assert_eq!(response["exit_code"], code, "{response}");
    Ok(response)
}

fn record_session_envelope(response: &Value) -> Result<Value> {
    record_envelope(serde_json::from_str(
        response["stdout"].as_str().context("I2 record stdout")?,
    )?)
}

fn record_mcp_envelope(mcp: &mut McpSession, id: u64, request: &Value) -> Result<Value> {
    let response = mcp.request(
        id,
        "tools/call",
        json!({"name":"read_work","arguments":request}),
    )?;
    record_envelope(response["result"].clone())
}

fn record_envelope(envelope: Value) -> Result<Value> {
    assert_eq!(envelope["isError"], false, "{envelope}");
    let [text] = envelope["content"]
        .as_array()
        .context("record content")?
        .as_slice()
    else {
        anyhow::bail!("expected one native JSON text copy");
    };
    assert_eq!(text["type"], "text");
    let copy: Value = serde_json::from_str(text["text"].as_str().context("missing text copy")?)?;
    assert_eq!(copy, envelope["structuredContent"]);
    Ok(envelope)
}

// Cursor tokens authenticate their respective scope and disclosure, so each
// transport resumes its own live token. Compare all other envelope data.
fn with_scoped_record_cursor(reply: &Value) -> Result<Value> {
    let mut reply = reply.clone();
    let body = &mut reply["structuredContent"];
    ensure!(
        body["result"]["next_cursor"].is_string(),
        "missing live cursor"
    );
    body["result"]["next_cursor"] = json!("<scope-bound cursor>");
    let text = body.to_string();
    reply["content"][0]["text"] = json!(text);
    Ok(reply)
}

async fn workbench_policy(fixture: &Fixture, full_text: Option<bool>) -> Result<Value> {
    let mut argv = vec!["records", "settings", "disclosure"];
    if let Some(full_text) = full_text {
        argv.extend(["--full-text", if full_text { "true" } else { "false" }]);
    }
    let (code, stdout, stderr) = airkctl_full(fixture, &argv).await?;
    ensure!(code == 0, "owner policy control refused: {stderr}");
    Ok(serde_json::from_str(&stdout)?)
}

async fn workbench_policy_is_owner_only(
    fixture: &Fixture,
    mcp: &mut McpSession,
    session: &mut AgentParitySession,
    index_name: &str,
) -> Result<()> {
    use airk_core::{
        service::{ToolResponseMode, ToolSelection},
        usage::ClientFamily,
    };

    const POLICY: &str = "workbench_record_disclosure";
    let window = pipe::open_window(
        &fixture.control,
        "policy rejection fixture",
        vec![fixture.indexes[2]],
        vec![fixture.projects[2]],
    )
    .await?;
    let call = |tool: &str, arguments: &Value, selection| ControlMethod::ToolsCall {
        tool: tool.into(),
        arguments: arguments.as_object().unwrap().clone(),
        selection,
        response_mode: ToolResponseMode::Full,
        usage_client: ClientFamily::Cli,
        read_attempt: None,
    };
    for (id, arguments) in [(5, json!({})), (25, json!({"full_text":true}))] {
        let refused = mcp.request(
            id,
            "tools/call",
            json!({"name":POLICY,"arguments":arguments}),
        )?;
        assert_eq!(refused["result"]["isError"], true);
        let admin = session.call(json!({"admin_call":{
            "operation":"search.call",
            "body":call(POLICY, &arguments, ToolSelection::Unselected),
            "deadline_ms":15000
        }}))?;
        assert_eq!(admin["status"], "admin_chunk", "{admin}");
        let chunk: airk_core::native_admin::NativeAdminChunk =
            serde_json::from_value(admin["chunk"].clone())?;
        chunk.validate()?;
        assert!(chunk.done);
        assert_eq!(chunk.http_status, 400);
        let reply: Value = serde_json::from_slice(&chunk.data)?;
        assert_eq!(reply["error"]["code"], "admin_malformed_request");
        for selection in [
            ToolSelection::Unselected,
            ToolSelection::Project {
                binding: fixture.registrations[2].binding,
            },
            open_selection(&[index_name], &[]),
            window.tool_selection(),
            ToolSelection::Admin,
        ] {
            let reply = crate::common::registry::request(
                &fixture.control,
                call(POLICY, &arguments, selection.clone()),
            )
            .await?;
            match reply {
                ControlResponse::Failure { .. } | ControlResponse::ToolCallFailed { .. } => {}
                ControlResponse::ToolResult { result } => assert_eq!(result["isError"], true),
                other => anyhow::bail!(
                    "policy reachable through {selection:?}: {}",
                    serde_json::to_string(&other)?
                ),
            }
        }
    }

    for full_text in [None, Some(true)] {
        let method = ControlMethod::WorkbenchRecordDisclosure { full_text };
        let reply = session.call(json!({"control":{"method":method}}))?;
        assert_eq!(reply["code"], "session_command_refused", "{reply}");
    }
    let reply = session.call(json!({"invoke":{
        "argv":["records","settings","disclosure","--full-text","true","--output=json"],
        "deadline_ms":15000
    }}))?;
    assert_eq!(reply["status"], "invoked", "{reply}");
    assert_eq!(reply["exit_code"], 1, "{reply}");
    assert_eq!(reply["stdout"], "", "{reply}");
    assert_eq!(reply["stderr"], "", "{reply}");
    assert_eq!(
        reply["error"],
        json!({
            "airkctl_error": 1,
            "class": "refused",
            "code": "workbench_owner_unverified",
            "retryable": false,
            "message": "Workbench requires its private native owner channel.",
        }),
        "{reply}"
    );

    Ok(())
}

async fn workbench_cli(
    fixture: &Fixture,
    index: Option<&str>,
    tool: &str,
    args: &Value,
) -> Result<Value> {
    let text = args.to_string();
    let mut argv = vec!["tools", "call", tool, "--args", &text];
    if let Some(index) = index {
        argv.extend(["--index", index]);
    }
    let (code, result, stderr) = airkctl_full(fixture, &argv).await?;
    ensure!(code == 0, "CLI refused Workbench read: {stderr}");
    body(&serde_json::from_str(&result)?)
}

fn workbench_session(session: &mut AgentParitySession, tool: &str, args: &Value) -> Result<Value> {
    let result = session.call(
        json!({"invoke":{"argv":["tools","call",tool,"--args",args.to_string()],
        "deadline_ms":15000}}),
    )?;
    ensure!(
        result["status"] == "invoked" && result["exit_code"] == 0,
        "I2 session refused: {result}"
    );
    body(&serde_json::from_str(
        result["stdout"].as_str().context("I2 stdout missing")?,
    )?)
}

/// Compare complete logical bodies across independently issued W4 or A2
/// leases. Member authorization fingerprints include the private grant nonce
/// and the aggregate authority includes those fingerprints. The already
/// authenticated result digest and documented timing fields are handled by
/// the common comparator. Keep the public grant identity, selections,
/// sources, publications, availability, and every evidence field.
fn management_scope_comparison(value: &Value, owner: &str, cross_owner: bool) -> Result<Value> {
    let mut comparable = parity_comparison_copy(value)?;
    let selected = &value["selection"]["selection"];
    assert_eq!(selected["owner"], owner);
    if cross_owner {
        // The selected-scope digest includes the owner kind in its input.
        let _: Sha256Digest = serde_json::from_value(value["selection"]["identity"].clone())?;
        comparable["selection"]["identity"] = Value::Null;
        comparable["selection"]["selection"]["owner"] = Value::Null;
    }
    let fingerprint = value["publication_vector"]["authority"].clone();
    let _: Sha256Digest = serde_json::from_value(fingerprint.clone())?;
    let mut delivery = value["delivery_observation"].clone();
    assert_eq!(delivery["receipt"]["scope_identity"], fingerprint);
    let receipt = delivery["receipt"]
        .as_object_mut()
        .context("native delivery receipt missing")?;
    receipt.remove("result_digest");
    receipt.insert("scope_identity".into(), Value::Null);
    assert!(
        comparable["cursor"].is_null(),
        "compare paging separately under its original lease"
    );
    comparable["publication_vector"]["authority"] = Value::Null;
    comparable["delivery_observation"] = delivery;
    for member in comparable["members"]
        .as_array_mut()
        .context("native members missing")?
    {
        if let Some(observation) = member.pointer_mut("/result/scope_observation") {
            let typed: airk_core::scoped_reads::ScopeObservation =
                serde_json::from_value(observation.clone())?;
            typed.validate()?;
            assert_eq!(&observation["selection"], selected);
            observation["fingerprint"] = Value::Null;
            if cross_owner {
                observation["selection"]["owner"] = Value::Null;
            }
        }
    }
    Ok(comparable)
}

fn assert_management_scope_parity(
    label: &str,
    (left_owner, left): (&str, &Value),
    (right_owner, right): (&str, &Value),
) -> Result<()> {
    let cross_owner = left_owner != right_owner;
    let left_comparison = management_scope_comparison(left, left_owner, cross_owner)
        .with_context(|| format!("{label}: left grant"))?;
    let right_comparison = management_scope_comparison(right, right_owner, cross_owner)
        .with_context(|| format!("{label}: right grant"))?;
    if let Some(difference) = first_difference(&left_comparison, &right_comparison, "") {
        let retained = save_replies(label, &json!({"left":left,"right":right}))?;
        anyhow::bail!(
            "{label}: {difference}; complete replies: {}",
            retained.display()
        );
    }
    Ok(())
}

/// W4, native Admin and bookmarked I3 use the same scope grant at the same
/// revision, even when one registered member has no indexed publication.
#[tokio::test]
async fn management_scope_switches_through_browser_i2_and_cli() -> Result<()> {
    use airk_core::service::WindowScopeSelection;
    use bytes::Bytes;
    use http_body_util::{BodyExt, Full};
    use hyper::client::conn::http1;
    use hyper_util::rt::TokioIo;

    let f = Fixture::new(false)?;
    let first_root = &f.registrations[0];
    let first_source = Path::new(&first_root.root);
    let continued = first_source.join("api/second.md");
    let continued_text = "# Second published file for the scope cursor\n";
    fs::write(&continued, continued_text)?;
    let indexing = airk_kernel::Kernel::open_service_collection(
        first_source,
        Some(first_root.data_root.clone().into()),
        &first_root.collection,
    )?;
    indexing.index()?;
    drop(indexing);
    {
        // Project 0 starts with one published and one unpublished member.
        // Add the other published root without changing either publication.
        let db = Connection::open(f.control.join("service-1.4.sqlite3"))?;
        let index = f.indexes[2].to_string();
        let project = f.projects[0].to_string();
        db.execute(
            "INSERT INTO project_index_memberships VALUES(?1,?2,1)",
            params![project, index],
        )?;
        assert_eq!(
            db.execute(
                "INSERT INTO project_index_scopes SELECT ?1,index_id,id,'subtree','api' FROM index_sources WHERE index_id=?2",
                params![project, index],
            )?,
            1,
        );
    }
    let _service = f.start().await?;
    let clock = pipe::clock(&f.control).await?;
    let mut i2 = AgentParitySession::with_full_responses(&f, true)?;
    let listener = http::HttpMcpSession::start(&f.control, http::Scope::none())?;
    let token = airk_ipc::http_access::load(&f.control, &listener.endpoint)?;
    let port = listener.endpoint.url.port();
    let host = format!("127.0.0.1:{port}");
    let origin = format!("http://{host}");
    let socket = tokio::net::TcpStream::connect((std::net::Ipv4Addr::LOCALHOST, port)).await?;
    let (mut browser, connection) = http1::handshake(TokioIo::new(socket)).await?;
    let connection = tokio::spawn(connection);
    let mut previous = None;
    for (indexes, project) in [
        (vec![f.indexes[0]], f.projects[0]),
        (f.indexes.clone(), f.projects[0]),
        (vec![f.indexes[2]], f.projects[2]),
    ] {
        let selection = WindowScopeSelection {
            namespace: clock.namespace,
            expected_catalog_revision: clock.revision,
            index_ids: indexes.clone(),
            project_ids: vec![project],
        };
        let grant = i2.call(json!({"scope_select":{"selection":selection}}))?;
        assert_eq!(grant["status"], "scope", "{grant}");
        let admin = i2.admin(
            "search.select_scope",
            json!({"admin_scope_grant":{"selection":selection}}),
        )?;
        assert_eq!(
            admin["result"]["catalog_revision"],
            grant["catalog_revision"]
        );
        assert_eq!(admin["result"]["scope_identity"], grant["scope_identity"]);

        let namespace = selection.namespace.to_string();
        let revision = u64::from(selection.expected_catalog_revision).to_string();
        let project_id = project.to_string();
        let index_names: Vec<_> = indexes.iter().map(ToString::to_string).collect();
        let mut cli = vec![
            "--output",
            "json",
            "scope",
            "select",
            "--namespace",
            &namespace,
            "--revision",
            &revision,
            "--set",
            &project_id,
        ];
        for index in &index_names {
            cli.extend(["--index", index]);
        }
        let (code, output, stderr) = airkctl_full(&f, &cli).await?;
        ensure!(code == 0, "CLI grant refused: {stderr}");
        let cli_grant: Value = serde_json::from_str(&output)?;
        assert_eq!(cli_grant["status"], "window_scope_granted");
        assert_eq!(cli_grant["scope_identity"], grant["scope_identity"]);
        assert_eq!(cli_grant["catalog_revision"], grant["catalog_revision"]);

        let arguments = json!({"index_ids":indexes,"project_ids":[project],
            "limit_per_index":8,"max_bytes":8192,"verification":"off","member_availability":"report"});
        let arguments_string = arguments.to_string();
        cli.extend(["--tool", "airk_list_files", "--args", &arguments_string]);
        let (code, output, stderr) = airkctl_full(&f, &cli).await?;
        ensure!(code == 0, "CLI scope read refused: {stderr}");
        let cli_result: Value = serde_json::from_str(&output)?;
        let window_result = workbench_session(&mut i2, "airk_list_files", &arguments)?;
        let cli_body = body(&cli_result)?;
        assert_management_scope_parity(
            "same CLI and framed W4 read",
            ("window", &cli_body),
            ("window", &window_result),
        )?;
        let window_binding = &window_result["selection"]["selection"];
        assert_eq!(window_binding["scope_identity"], grant["scope_identity"]);
        assert_eq!(
            window_binding["catalog_revision"],
            grant["catalog_revision"]
        );

        let method = json!({"tools_call":{"tool":"airk_list_files","arguments":arguments,
            "selection":"admin","response_mode":"full","usage_client":"unknown"}});
        let admin_result = i2.admin("search.call", method.clone())?;
        let target = format!("/admin/api/v1/spaces/{project}/call/search.call");
        let browser_request = |selection: &WindowScopeSelection, method: &Value| {
            hyper::Request::post(&target)
                .header("host", &host)
                .header("origin", &origin)
                .header("authorization", format!("Bearer {token}"))
                .header("sec-fetch-site", "same-origin")
                .header("x-airk-request", "1")
                .header("content-type", "application/json")
                .body(Full::new(Bytes::from(
                    json!({"selection":selection,"method":method}).to_string(),
                )))
        };
        let response = browser
            .send_request(browser_request(&selection, &method)?)
            .await?;
        assert_eq!(response.status(), 200);
        let browser_result: Value =
            serde_json::from_slice(&response.into_body().collect().await?.to_bytes())?;
        let browser_body = body(&browser_result["result"]["result"])?;
        assert_eq!(
            browser_body["selection"]["selection"]["scope_identity"],
            grant["scope_identity"]
        );
        assert_eq!(
            browser_body["selection"]["selection"]["catalog_revision"],
            grant["catalog_revision"]
        );
        assert_management_scope_parity(
            "same bookmarked I3 and framed native Admin read",
            ("admin", &browser_body),
            ("admin", &body(&admin_result["result"]["result"])?),
        )?;
        assert_management_scope_parity(
            "same granted selection through W4 and A2",
            ("window", &window_result),
            ("admin", &browser_body),
        )?;
        assert_eq!(
            browser_body["members"]
                .as_array()
                .context("member observations")?
                .len(),
            indexes.len()
        );
        if indexes.len() > 1 {
            let missing = browser_body["members"]
                .as_array()
                .unwrap()
                .iter()
                .find(|member| member["index_id"] == json!(f.indexes[1]))
                .context("unpublished index was erased")?;
            assert_ne!(missing["outcome"], "complete");
        }
        if let Some(cursor) = previous.take() {
            let mut foreign = method.clone();
            foreign["tools_call"]["arguments"]["cursor"] = cursor;
            let response = browser
                .send_request(browser_request(&selection, &foreign)?)
                .await?;
            let refused: Value =
                serde_json::from_slice(&response.into_body().collect().await?.to_bytes())?;
            assert_eq!(
                refused
                    .pointer("/result/result/structuredContent/error/code")
                    .or_else(|| refused.pointer("/error/code")),
                Some(&json!("combined_cursor_expired")),
                "{refused}",
            );
        }
        if indexes.as_slice() == [f.indexes[0]] {
            let mut first_page = method.clone();
            first_page["tools_call"]["arguments"]["limit_per_index"] = json!(1);
            let response = browser
                .send_request(browser_request(&selection, &first_page)?)
                .await?;
            assert_eq!(response.status(), 200);
            let paged: Value =
                serde_json::from_slice(&response.into_body().collect().await?.to_bytes())?;
            let page_body = body(&paged["result"]["result"])?;
            let cursor = page_body["cursor"]
                .as_str()
                .context("published member did not produce a continuation")?;
            stable_cursor(cursor)?;
            assert_eq!(
                page_body["members"][0]["result"]["paths"],
                json!(["api/policy.md"])
            );
            first_page["tools_call"]["arguments"]["cursor"] = json!(cursor);
            let response = browser
                .send_request(browser_request(&selection, &first_page)?)
                .await?;
            assert_eq!(response.status(), 200);
            let paged: Value =
                serde_json::from_slice(&response.into_body().collect().await?.to_bytes())?;
            let next = body(&paged["result"]["result"])?;
            assert_eq!(
                next["members"][0]["result"]["paths"],
                json!(["api/second.md"]),
                "{next}"
            );
            assert_eq!(next["cursor"], Value::Null);
            previous = Some(json!(cursor));
        }
        if indexes.len() > 1 {
            let mut stale = selection.clone();
            stale.expected_catalog_revision =
                airk_core::index_catalog::CatalogRevision::try_from(u64::from(clock.revision) + 1)?;
            let reply = i2.call(json!({"scope_select":{"selection":stale}}))?;
            assert_eq!(reply["code"], "scoped_read_unavailable", "{reply}");
            let response = browser
                .send_request(browser_request(&stale, &method)?)
                .await?;
            let refused: Value =
                serde_json::from_slice(&response.into_body().collect().await?.to_bytes())?;
            assert_eq!(refused["error"]["code"], reply["code"], "{refused}");
            let stale_revision = u64::from(stale.expected_catalog_revision).to_string();
            let revision_position = cli.iter().position(|arg| *arg == "--revision").unwrap() + 1;
            cli[revision_position] = &stale_revision;
            let (code, output, stderr) = airkctl_full(&f, &cli).await?;
            assert_ne!(code, 0, "CLI granted a stale scope: {output}");
            let refused: Value = serde_json::from_str(&stderr)?;
            assert_eq!(refused["code"], reply["code"], "{refused}");
        }
    }
    drop(browser);
    connection.await??;

    let folder = f.registrations[0].root.as_str();
    let primary = f.indexes[2].to_string();
    let secondary = f.indexes[0].to_string();
    let set = f.projects[2].to_string();
    let other_set = f.projects[0].to_string();
    let (code, output, stderr) = airkctl_full(
        &f,
        &[
            "--output",
            "json",
            "scope",
            "default",
            "--workspace",
            folder,
            "--index",
            &primary,
            "--index",
            &secondary,
            "--set",
            &set,
            "--set",
            &other_set,
        ],
    )
    .await?;
    ensure!(code == 0, "scope default failed: {stderr}");
    let saved: Value = serde_json::from_str(&output)?;
    assert_eq!(
        saved["entries"][0]["index_ids"],
        json!([primary, secondary])
    );
    assert_eq!(
        saved["entries"][0]["index_set_ids"],
        json!([set, other_set])
    );
    drop(i2);
    let mut reopened = AgentParitySession::start(&f)?;
    let response = reopened.call(
        json!({"invoke":{"argv":["--output","json","scope","defaults"],"deadline_ms":15000}}),
    )?;
    assert_eq!(response["exit_code"], 0, "{response}");
    let observed: Value =
        serde_json::from_str(response["stdout"].as_str().context("I2 defaults output")?)?;
    assert_eq!(observed, saved);
    assert_eq!(fs::read_to_string(continued)?, continued_text);
    f.assert_sources_unchanged()
}

#[tokio::test]
async fn management_workspace_defaults_cross_browser_cookie_native_i2_and_cli() -> Result<()> {
    use airk_ipc::http_access::{self, LaunchReply};
    use bytes::Bytes;
    use http_body_util::{BodyExt, Full};
    use hyper::{Request, client::conn::http1, header};
    use hyper_util::rt::TokioIo;

    let f = Fixture::new(false)?;
    // Compare the stored selection across real transports at the same member
    // clock. The outer service deadline still bounds each actual request.
    let _service = f
        .start_with_env(&[(airk_kernel::agent_code_fixture_clock::ENV, "1".into())])
        .await?;
    let listener = http::HttpMcpSession::start(&f.control, http::Scope::none())?;
    let token = http_access::load(&f.control, &listener.endpoint)?;
    let port = listener.endpoint.url.port();
    let host = format!("127.0.0.1:{port}");
    let origin = format!("http://{host}");
    let bookmark = "/admin/spaces/service/manage/agents";
    let open = || async {
        let socket = tokio::net::TcpStream::connect((std::net::Ipv4Addr::LOCALHOST, port)).await?;
        let (mut client, connection) = http1::handshake(TokioIo::new(socket)).await?;
        let driver = tokio::spawn(connection);
        let launch = Request::post(http_access::LAUNCH_PATH)
            .header(header::HOST, &host)
            .header(header::ORIGIN, &origin)
            .header(header::AUTHORIZATION, format!("Bearer {token}"))
            .header("x-airk-request", "1")
            .header(header::CONTENT_TYPE, "application/json")
            .body(Full::new(Bytes::from(
                json!({"target":bookmark}).to_string(),
            )))?;
        let launched = client.send_request(launch).await?;
        assert_eq!(launched.status(), 200);
        let LaunchReply { proof } =
            serde_json::from_slice(&launched.into_body().collect().await?.to_bytes())?;
        let entered = client
            .send_request(
                Request::get(format!("{}?l={proof}", http_access::ENTER_PATH))
                    .header(header::HOST, &host)
                    .header("sec-fetch-site", "none")
                    .body(Full::new(Bytes::new()))?,
            )
            .await?;
        assert_eq!(entered.status(), 303);
        assert_eq!(entered.headers()[header::LOCATION], bookmark);
        let (cookie, _) = entered.headers()[header::SET_COOKIE]
            .to_str()?
            .split_once(';')
            .context("browser session cookie absent")?;
        let cookie = header::HeaderValue::from_str(cookie)?;
        entered.into_body().collect().await?;
        let shell = client
            .send_request(
                Request::get(bookmark)
                    .header(header::HOST, &host)
                    .header(header::COOKIE, &cookie)
                    .header("sec-fetch-site", "same-origin")
                    .body(Full::new(Bytes::new()))?,
            )
            .await?;
        assert_eq!(shell.status(), 200);
        shell.into_body().collect().await?;
        Ok::<_, anyhow::Error>((client, driver, cookie))
    };
    let post =
        |operation: &str, value: &Value, cookie: Option<&header::HeaderValue>, origin: &str| {
            let mut request = Request::post(format!("/admin/api/v1/call/{operation}"))
                .header(header::HOST, &host)
                .header(header::ORIGIN, origin)
                .header("sec-fetch-site", "same-origin")
                .header("x-airk-request", "1")
                .header(header::CONTENT_TYPE, "application/json");
            if let Some(cookie) = cookie {
                request = request.header(header::COOKIE, cookie);
            }
            request.body(Full::new(Bytes::from(value.to_string())))
        };
    let (mut browser, browser_driver, cookie) = open().await?;
    let read = json!({"workspace_scope_defaults":{}});
    let folder = f.registrations[0].root.as_str();
    let indexes = [f.indexes[2], f.indexes[0]];
    let sets = [f.projects[2], f.projects[0]];
    let write = json!({"workspace_scope_default":{
        "folders":[folder], "index_ids":indexes, "index_set_ids":sets
    }});
    for (cookie, origin) in [
        (None, origin.as_str()),
        (Some(&cookie), "http://127.0.0.1:1"),
    ] {
        let refused = browser
            .send_request(post("scope.default", &write, cookie, origin)?)
            .await?;
        assert!(refused.status().is_client_error());
        refused.into_body().collect().await?;
    }
    let empty =
        crate::common::registry::request(&f.control, ControlMethod::WorkspaceScopeDefaults {})
            .await?;
    assert_eq!(
        serde_json::to_value(empty)?,
        json!({"status":"workspace_scope_defaults","entries":[]})
    );

    let saved = browser
        .send_request(post("scope.default", &write, Some(&cookie), &origin)?)
        .await?;
    assert_eq!(saved.status(), 200);
    let saved: Value = serde_json::from_slice(&saved.into_body().collect().await?.to_bytes())?;
    assert_eq!(saved["operation"], "scope.default");
    let result = &saved["result"];
    let entry = &result["entries"][0];
    let applied = entry["applied_unix_ms"]
        .as_u64()
        .context("applied time absent")?;
    assert!(applied > 0);
    assert_eq!(
        result,
        &json!({"status":"workspace_scope_defaults","entries":[{
            "folder":folder, "index_ids":indexes, "index_set_ids":sets, "applied_unix_ms":applied
        }]})
    );

    let mut malformed = write.clone();
    malformed["workspace_scope_default"]["scope"] = json!({"subtree":"api"});
    let refused = browser
        .send_request(post("scope.default", &malformed, Some(&cookie), &origin)?)
        .await?;
    assert_eq!(refused.status(), 400);
    refused.into_body().collect().await?;
    drop(browser);
    browser_driver.await??;

    let (mut reopened, reopened_driver, reopened_cookie) = open().await?;
    let response = reopened
        .send_request(post(
            "scope.defaults",
            &read,
            Some(&reopened_cookie),
            &origin,
        )?)
        .await?;
    assert_eq!(response.status(), 200);
    let response: Value =
        serde_json::from_slice(&response.into_body().collect().await?.to_bytes())?;
    assert_eq!(response["operation"], "scope.defaults");
    let native =
        crate::common::registry::request(&f.control, ControlMethod::WorkspaceScopeDefaults {})
            .await?;
    assert_eq!(&response["result"], result);
    assert_eq!(serde_json::to_value(native)?, *result);
    let cli_result = json!({"schema":1,"entries":result["entries"]});
    let defaults_argv = ["--output", "json", "scope", "defaults"];
    let (code, output, stderr) = airkctl_full(&f, &defaults_argv).await?;
    ensure!(code == 0, "CLI defaults failed: {stderr}");
    assert_eq!(serde_json::from_str::<Value>(&output)?, cli_result);
    let mut editor = AgentParitySession::start(&f)?;
    let response = editor.call(json!({"invoke":{"argv":defaults_argv,"deadline_ms":15000}}))?;
    assert_eq!(response["exit_code"], 0, "{response}");
    assert_eq!(
        serde_json::from_str::<Value>(response["stdout"].as_str().context("I2 defaults output")?)?,
        cli_result
    );

    // A newly connected agent uses the Browser's stored whole-index default,
    // including the unpublished member of set 0 and paths outside its API subtree.
    let mut mcp = McpSession::start_scope(&f, http::Scope::none())?;
    let tool_args = json!({"query":"boundaryneedle","limit":32,"max_bytes":32768,"detail":true});
    let nested = format!("{folder}/nested");
    let mut agent_args = tool_args.clone();
    agent_args["workspace"] = json!(nested);
    let agent_reply = mcp.call(2, "find_code", agent_args)?;
    let agent_read = body(&agent_reply["result"])?;
    // Combined replies bind the original bytes to a delivery receipt and
    // disclose the open selection there. No read_scope decoration is added.
    assert_eq!(agent_read["selection"]["selection"]["owner"], "agent");
    assert!(agent_read["delivery_observation"].is_object());
    let selected = agent_read["selection"]["index_ids"]
        .as_array()
        .context("default selection")?;
    assert_eq!(selected.len(), f.indexes.len());
    assert!(
        f.indexes
            .iter()
            .all(|index| selected.contains(&json!(index)))
    );
    let unpublished = agent_read["members"]
        .as_array()
        .context("default members")?
        .iter()
        .find(|member| member["index_id"] == json!(f.indexes[1]))
        .context("unpublished default member missing")?;
    assert_ne!(unpublished["outcome"], "complete");
    assert!(
        agent_read["members"]
            .to_string()
            .contains("private/policy.md")
    );
    let tool_args_text = tool_args.to_string();
    let (code, output, stderr) = airkctl_full(
        &f,
        &[
            "--output",
            "json",
            "tools",
            "call",
            "find_code",
            "--args",
            &tool_args_text,
            "--workspace",
            &nested,
        ],
    )
    .await?;
    ensure!(code == 0, "CLI workspace default read failed: {stderr}");
    assert_management_scope_parity(
        "same Browser-stored workspace default through MCP and CLI",
        ("agent", &agent_read),
        ("agent", &body(&serde_json::from_str(&output)?)?),
    )?;

    let index_ids = indexes.map(|id| id.to_string());
    let set_ids = sets.map(|id| id.to_string());
    let response = editor.call(json!({"invoke":{"argv":[
        "--output","json","scope","default","--workspace",folder,
        "--index",index_ids[1],"--index",index_ids[0],"--set",set_ids[1],"--set",set_ids[0]
    ],"deadline_ms":15000}}))?;
    assert_eq!(response["exit_code"], 0, "{response}");
    let changed: Value = serde_json::from_str(
        response["stdout"]
            .as_str()
            .context("I2 default write output")?,
    )?;
    let response = reopened
        .send_request(post(
            "scope.defaults",
            &read,
            Some(&reopened_cookie),
            &origin,
        )?)
        .await?;
    assert_eq!(response.status(), 200);
    let response: Value =
        serde_json::from_slice(&response.into_body().collect().await?.to_bytes())?;
    assert_eq!(response["result"]["entries"], changed["entries"]);
    assert_eq!(
        changed["entries"][0]["index_ids"],
        json!([indexes[1], indexes[0]])
    );
    assert_eq!(
        changed["entries"][0]["index_set_ids"],
        json!([sets[1], sets[0]])
    );

    let clear =
        json!({"workspace_scope_default":{"folders":[folder],"index_ids":[],"index_set_ids":[]}});
    let cleared = reopened
        .send_request(post(
            "scope.default",
            &clear,
            Some(&reopened_cookie),
            &origin,
        )?)
        .await?;
    assert_eq!(cleared.status(), 200);
    let cleared: Value = serde_json::from_slice(&cleared.into_body().collect().await?.to_bytes())?;
    assert_eq!(
        cleared["result"],
        json!({"status":"workspace_scope_defaults","entries":[]})
    );
    let (code, output, stderr) = airkctl_full(&f, &defaults_argv).await?;
    ensure!(code == 0, "CLI defaults after clearing failed: {stderr}");
    assert_eq!(
        serde_json::from_str::<Value>(&output)?,
        json!({"schema":1,"entries":[]})
    );
    let no_default = mcp.call(
        3,
        "find_code",
        json!({"query":"boundaryneedle","workspace":nested}),
    )?;
    assert_eq!(
        no_default["result"]["structuredContent"]["error"]["code"],
        "scope_required"
    );
    drop(reopened);
    reopened_driver.await??;
    f.assert_sources_unchanged()
}

/// Kill the real parent while the test keeps the session's stdin open. The
/// scope lease must be released by owner-watch, independently of pipe EOF.
#[cfg(windows)]
#[tokio::test]
#[ignore = "requires the matched AIRK_TEST_SCOPE_CLIENT image and AIRK_TEST_SCOPE_NODE executable"]
async fn management_scope_window_owner_exit_releases_native_window() -> Result<()> {
    use airkctl::contract::{I2_CONTRACT, MAX_RESPONSE_FRAME_BYTES, SESSION_PROTOCOL};
    use std::io::Write;

    let client = std::env::var_os("AIRK_TEST_SCOPE_CLIENT")
        .map(PathBuf::from)
        .context("AIRK_TEST_SCOPE_CLIENT needs the matching built airk.exe")?;
    let node = std::env::var_os("AIRK_TEST_SCOPE_NODE")
        .map(PathBuf::from)
        .context("AIRK_TEST_SCOPE_NODE needs the verified Node executable")?;
    let f = Fixture::new(false)?;
    let _service = f.start().await?;
    let clock = pipe::clock(&f.control).await?;
    let label = "Scope owner exit fixture";
    let mut command = fixture_child_command(node);
    // Keep the session in the fixture job, outside Node's own kill-on-close job.
    command.args([
        "-e",
        "const fs = require('node:fs'); const cp = require('node:child_process'); const start = Buffer.alloc(1); if (fs.readSync(0, start) !== 1 || start[0] !== 33) process.exit(9); const child = cp.spawn(process.argv[1], process.argv.slice(2), { stdio: 'inherit', windowsHide: true, detached: true }); child.on('exit', code => process.exit(code ?? 9));",
        "--",
    ]);
    command
        .arg(client)
        .arg("--service-runtime-dir")
        .arg(&f.control)
        .args(["session", "--owner-watch", "--label", label])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    let mut owner = OwnedProcess::start_with_process_limit(command, 2)?;
    let mut writer = owner.child.stdin.take().context("owner stdin missing")?;
    let mut reader = owner.child.stdout.take().context("owner stdout missing")?;
    let (frames, received) = std::sync::mpsc::sync_channel(8);
    let collector = std::thread::spawn(move || {
        loop {
            let frame = airk_ipc::frame::read_frame_limited::<_, Value>(
                &mut reader,
                MAX_RESPONSE_FRAME_BYTES,
            );
            let ended = !matches!(frame, Ok(Some(_)));
            if frames.send(frame).is_err() || ended {
                break;
            }
        }
    });

    // The launcher cannot spawn the child before the fixture job owns it.
    writer.write_all(b"!")?;
    let exchange =
        |writer: &mut std::process::ChildStdin, id: u8, request: Value| -> Result<Value> {
            let id = Incarnation::from_bytes([id; 16]);
            airk_ipc::frame::write_frame(writer, &json!({"id":id, "request":request}))?;
            let frame = received
                .recv_timeout(Duration::from_secs(20))??
                .context("owner session ended")?;
            assert_eq!(frame["id"], json!(id), "{frame}");
            Ok(frame["outcome"].clone())
        };
    let hello = exchange(
        &mut writer,
        1,
        json!({"hello":{"protocol":SESSION_PROTOCOL,
        "client":{"name":"scope-owner-exit","version":"1"},"i2_contracts":[I2_CONTRACT]}}),
    )?;
    assert_eq!(hello["status"], "hello", "{hello}");
    let selected = exchange(
        &mut writer,
        2,
        json!({"scope_select":{"selection":{
            "namespace":clock.namespace, "expected_catalog_revision":clock.revision,
            "index_ids":[f.indexes[0]], "project_ids":[f.projects[0]]
        }}}),
    )?;
    assert_eq!(selected["status"], "scope", "{selected}");

    let probe = ControlMethod::WindowRenew {
        window_id: serde_json::from_value(hello["window_id"].clone())?,
        lease: airk_core::service::WindowLease::from_bytes([0; 32]),
        connection_class: None,
    };
    assert!(matches!(
        crate::common::registry::request(&f.control, probe.clone()).await?,
        ControlResponse::Failure { code } if code == "window_lease_invalid"
    ));

    owner.child.kill()?;
    owner.child.wait()?;
    assert!(
        received.recv_timeout(Duration::from_secs(20))??.is_none(),
        "late frame was delivered"
    );
    collector
        .join()
        .map_err(|_| anyhow::anyhow!("owner frame reader failed"))?;
    drop(writer);
    assert!(matches!(
        crate::common::registry::request(&f.control, probe).await?,
        ControlResponse::Failure { code } if code == "window_unknown"
    ));
    Ok(())
}

fn workbench_mcp(session: &mut McpSession, id: u64, tool: &str, args: &Value) -> Result<Value> {
    let response = session.request(id, "tools/call", json!({"name":tool,"arguments":args}))?;
    ensure!(
        response["result"]["isError"] == false,
        "MCP refused: {response}"
    );
    let structured = response["result"]["structuredContent"].clone();
    let text: Value = serde_json::from_str(
        response["result"]["content"][0]["text"]
            .as_str()
            .context("MCP text missing")?,
    )?;
    assert_eq!(structured, text);
    Ok(structured)
}

mod surface_closure {
    use super::*;
    use airk_core::workbench_records::{
        Authority, RecordBody, RecordDraft, TrailEvent, WorkbenchId,
    };
    use airk_service::workbench_records::{RecordScope, WriteResult, bind};
    use bytes::Bytes;
    use http_body_util::{BodyExt, Full};
    use hyper::client::conn::http1;
    use hyper_util::rt::TokioIo;

    pub(super) async fn browser(
        fixture: &Fixture,
        endpoint: &airk_core::service_http::EndpointDescriptor,
        project: QueryProjectId,
        operation: &str,
        input: Value,
    ) -> Result<Value> {
        browser_call(fixture, endpoint, Some(project), operation, input).await
    }

    async fn browser_call(
        fixture: &Fixture,
        endpoint: &airk_core::service_http::EndpointDescriptor,
        project: Option<QueryProjectId>,
        operation: &str,
        input: Value,
    ) -> Result<Value> {
        let (status, envelope) =
            browser_exchange(fixture, endpoint, project, operation, input).await?;
        ensure!(
            status == 200 && envelope["ok"] == true && envelope["operation"] == operation,
            "browser {operation} refused: {envelope}"
        );
        Ok(envelope["result"].clone())
    }

    pub(super) async fn browser_exchange(
        fixture: &Fixture,
        endpoint: &airk_core::service_http::EndpointDescriptor,
        project: Option<QueryProjectId>,
        operation: &str,
        input: Value,
    ) -> Result<(hyper::StatusCode, Value)> {
        let token = airk_ipc::http_access::load(&fixture.control, endpoint)?;
        let port = endpoint.url.port();
        let address = (std::net::Ipv4Addr::LOCALHOST, port);
        let host = format!("127.0.0.1:{port}");
        let (mut client, connection) =
            http1::handshake(TokioIo::new(tokio::net::TcpStream::connect(address).await?)).await?;
        let connection = tokio::spawn(connection);
        let path = project.map_or_else(
            || format!("/admin/api/v1/call/{operation}"),
            |project| format!("/admin/api/v1/spaces/{project}/call/{operation}"),
        );
        let request = hyper::Request::post(path)
            .header("host", &host)
            .header("origin", format!("http://{host}"))
            .header("authorization", format!("Bearer {token}"))
            .header("x-airk-request", "1")
            .header("content-type", "application/json")
            .body(Full::new(Bytes::from(input.to_string())))?;
        let response = client.send_request(request).await?;
        let status = response.status();
        let envelope: Value =
            serde_json::from_slice(&response.into_body().collect().await?.to_bytes())?;
        drop(client);
        connection.await??;
        Ok((status, envelope))
    }

    pub(super) async fn browser_read(
        fixture: &Fixture,
        endpoint: &airk_core::service_http::EndpointDescriptor,
        project: QueryProjectId,
        selection: &Value,
        tool: &str,
        arguments: &Value,
    ) -> Result<Value> {
        let result = browser(
            fixture,
            endpoint,
            project,
            "search.call",
            json!({"selection":selection, "method":{"tools_call":{
                "tool":tool,"arguments":arguments,"selection":"admin",
                "response_mode":"full","usage_client":"unknown"
            }}}),
        )
        .await?;
        ensure!(
            result["status"] == "tool_result",
            "browser {tool} refused: {result}"
        );
        body(&result["result"])
    }

    fn set_scope_fixture(agent_code: bool) -> Result<Fixture> {
        let fixture = Fixture::with_agent_code(true, agent_code)?;
        let db = Connection::open(fixture.control.join("service-1.4.sqlite3"))?;
        assert_eq!(
            db.execute(
                "UPDATE project_index_scopes SET path='' WHERE project_id=?1",
                [fixture.projects[0].to_string()],
            )?,
            2
        );
        assert_eq!(
            db.execute(
                "INSERT INTO project_index_memberships VALUES(?1,?2,1)",
                [
                    fixture.projects[0].to_string(),
                    fixture.indexes[2].to_string()
                ],
            )?,
            1
        );
        Ok(fixture)
    }

    fn assert_set_scope_members(fixture: &Fixture, result: &Value) {
        assert_eq!(
            result["selection"]["index_ids"],
            json!(fixture.indexes[..2]),
            "{result}"
        );
        assert_eq!(
            result["selection"]["project_ids"],
            json!([fixture.projects[0]])
        );
        let members = result["members"]
            .as_array()
            .expect("combined scope members");
        assert_eq!(members.len(), 2);
        for (member, index) in members.iter().zip(&fixture.indexes[..2]) {
            assert_eq!(member["index_id"], json!(index));
            assert_eq!(
                member["outcome"], "complete",
                "scope member {index}: {member}"
            );
        }
    }

    #[cfg(any(not(windows), all(debug_assertions, feature = "test-i4-fixture")))]
    #[tokio::test]
    async fn editor_recorded_sessions_read_metadata_and_open_under_the_same_window_grant()
    -> Result<()> {
        use airk_core::workbench_records::{Client, TrailEvent, WitnessKind};
        use airk_service::workbench_records::{RecordScope, WriteResult};

        let fixture = set_scope_fixture(false)?;
        let _service = fixture.start().await?;
        let owner = airk_service::workbench_records::bind(&fixture.control)?;
        let clock = pipe::clock(&fixture.control).await?;
        let project = fixture.projects[0];
        let mut editor = AgentParitySession::start(&fixture)?;
        // The scored V01 and VF trails both retained an outline launch, a
        // client-stream statement, and an exit. Reproduce those orders and
        // timestamp offsets with fictional IDs, paths and starting dates.
        for (member, indexes, client, label, offsets) in [
            (
                fixture.indexes[0],
                &fixture.indexes[..1],
                Client::Codex,
                "codex",
                [0, 7549, 12313],
            ),
            (
                fixture.indexes[1],
                &fixture.indexes[..2],
                Client::ClaudeCode,
                "claude_code",
                [0, 8940, 16982],
            ),
        ] {
            let observed = 1_796_150_000_000;
            let events = include_str!(
                "../../airk-core/tests/fixtures/workbench_records/trail-event-v1.jsonl"
            )
            .lines()
            .take(3)
            .collect::<Vec<_>>();
            let mut session = None;
            let expected_kinds = ["command_launch", "agent_statement", "command_exit"];
            for ((line, offset), kind) in [events[0], events[2], events[1]]
                .into_iter()
                .zip(offsets)
                .zip(expected_kinds)
            {
                let mut event = TrailEvent::decode(line.as_bytes())?.draft();
                event.index_id = member;
                event.witness.client = Some(client);
                event.observed_at_ms = observed + offset;
                if kind == "agent_statement" {
                    event.witness.kind = WitnessKind::ClientStream;
                }
                session = Some(event.session_id);
                assert!(matches!(
                    owner.append(&RecordScope::new(member, []), event)?,
                    WriteResult::Accepted(_)
                ));
            }
            let session = session.context("replayed session")?;

            let selection = json!({"namespace":clock.namespace,"expected_catalog_revision":clock.revision,
                "index_ids":indexes,"project_ids":[project]});
            let grant = editor.call(json!({"scope_select":{"selection":selection}}))?;
            assert_eq!(grant["status"], "scope", "{grant}");
            let mut query =
                json!({"session": session, "recording_index":member, "capture":"outline"});
            for limit in [Some(1), None] {
                if let Some(limit) = limit {
                    query["limit"] = json!(limit);
                } else {
                    query.as_object_mut().unwrap().remove("limit");
                }
                let response = editor.call(json!({"invoke":{
                    "argv":["tools","call","trail_query","--args",query.to_string(),
                        "--require-window-scope",selection.to_string(),"--output","json"],
                    "deadline_ms":30000
                }}))?;
                assert_eq!(response["exit_code"], 0, "{response}");
                let body = body(&serde_json::from_str(
                    response["stdout"].as_str().context("I2 stdout missing")?,
                )?)?;
                assert_eq!(body["result"]["index_id"], json!(member));
                assert_eq!(body["result"]["session_id"], json!(session));
                let rows = body["result"]["events"]
                    .as_array()
                    .context("trail events missing")?;
                let count = if limit.is_some() {
                    1
                } else {
                    expected_kinds.len()
                };
                assert_eq!(rows.len(), count);
                for (row, kind) in rows.iter().zip(expected_kinds) {
                    assert_eq!(row["row"]["event"]["kind"], kind);
                    assert_eq!(row["row"]["witness"]["client"], label);
                }
                assert_eq!(rows[0]["row"]["observed_at_ms"], observed);
            }
        }
        fixture.assert_sources_unchanged()
    }

    #[tokio::test]
    async fn cli_scope_select_accepts_a_set_without_index_arguments() -> Result<()> {
        let fixture = set_scope_fixture(false)?;
        let _service = fixture.start().await?;
        let clock = pipe::clock(&fixture.control).await?;
        let namespace = clock.namespace.to_string();
        let project = fixture.projects[0].to_string();
        let selected_revision = clock.revision.get().to_string();
        let stale_revision = (clock.revision.get() - 1).to_string();
        let command = |revision| {
            [
                "scope",
                "select",
                "--namespace",
                &namespace,
                "--revision",
                revision,
                "--set",
                &project,
                "--tool",
                "airk_status",
                "--output=json",
            ]
        };

        let (code, stdout, stderr) = airkctl_full(&fixture, &command(&stale_revision)).await?;
        assert_eq!(code, 1, "{stdout} {stderr}");
        let refusal: Value = serde_json::from_str(&stderr)?;
        assert_eq!(refusal["code"], "catalog_revision_changed");
        assert_eq!(refusal["retryable"], false);
        assert_eq!(
            refusal["message"],
            "The index library changed. Refresh the library and select the scope again."
        );

        let (code, stdout, stderr) = airkctl_full(&fixture, &command(&selected_revision)).await?;
        assert_eq!(code, 0, "{stdout} {stderr}");
        assert_set_scope_members(&fixture, &body(&serde_json::from_str(&stdout)?)?);
        fixture.assert_sources_unchanged()
    }

    #[tokio::test]
    async fn mcp_set_only_reads_its_exact_members() -> Result<()> {
        let fixture = set_scope_fixture(true)?;
        let _service = fixture.start().await?;
        let mut mcp = McpSession::start_scope(&fixture, http::Scope::sets([fixture.projects[0]]))?;
        let response = mcp.call_mcp(2, "find_code", json!({"query":"boundaryneedle","limit":2}))?;
        assert_set_scope_members(&fixture, &body(&response["result"])?);
        let (code, stdout, stderr) = airkctl_full(
            &fixture,
            &[
                "tools",
                "call",
                "airk_status",
                "--set",
                &fixture.projects[0].to_string(),
                "--output=json",
            ],
        )
        .await?;
        assert_eq!(code, 0, "{stdout} {stderr}");
        assert_set_scope_members(&fixture, &body(&serde_json::from_str(&stdout)?)?);
        fixture.assert_sources_unchanged()
    }

    fn page_request(revision: CatalogRevision, project: QueryProjectId) -> ControlMethod {
        ControlMethod::CatalogPage {
            request: airk_core::catalog_management::CatalogPageRequest {
                kind: airk_core::catalog_management::CatalogKind::Memberships,
                index_id: None,
                project_id: Some(project),
                after: None,
                expected_catalog_revision: Some(revision),
                limit: 16,
                max_bytes: 49152,
            },
        }
    }

    #[tokio::test]
    async fn legacy_window_grant_identity_survives_a_live_q4_reselect() -> Result<()> {
        use crate::common::registry::request;
        use airk_core::catalog_management::{CatalogOperation, CatalogRequest};
        use airk_core::service::RequestKey;

        let fixture = set_scope_fixture(false)?;
        let _service = fixture.start().await?;
        let clock = pipe::clock(&fixture.control).await?;
        let mut editor = AgentParitySession::start(&fixture)?;
        let selection = json!({"namespace":clock.namespace,"expected_catalog_revision":clock.revision,
            "index_ids":fixture.indexes[..2],"project_ids":[fixture.projects[0]]});
        let granted = editor.call(json!({"scope_select":{"selection":selection}}))?;
        ensure!(granted["status"] == "scope", "initial scope: {granted}");
        let identity = granted["scope_identity"]
            .as_str()
            .context("missing initial W4 identity")?;
        let invocation = json!({"invoke":{"argv":["tools","call","airk_status","--require-window-grant",
            identity,"--output","json"],"deadline_ms":15000}});
        let read = |session: &mut AgentParitySession| -> Result<Value> {
            let invoked = session.call(invocation.clone())?;
            ensure!(
                invoked["exit_code"] == 0,
                "original grant identity refused: {invoked}"
            );
            body(&serde_json::from_str(
                invoked["stdout"].as_str().context("missing scope result")?,
            )?)
        };
        let first = read(&mut editor)?;
        assert_set_scope_members(&fixture, &first);
        assert_eq!(
            first["selection"]["selection"]["catalog_revision"],
            json!(clock.revision)
        );

        let ControlResponse::RequestEpoch { namespace, epoch } =
            request(&fixture.control, ControlMethod::RequestEpoch).await?
        else {
            anyhow::bail!("fixture request epoch unavailable");
        };
        let mutation = CatalogRequest {
            caller: Incarnation::from_bytes([101; 16]),
            key: RequestKey {
                namespace,
                epoch,
                nonce: Incarnation::from_bytes([102; 16]),
            },
            expected_catalog_revision: clock.revision,
            operation: CatalogOperation::CreateProject {
                id: QueryProjectId::from_identity(Incarnation::from_bytes([103; 16])),
                name: "Q4 fixture revision".into(),
            },
        };
        let ControlResponse::CatalogPreview { preview_digest, .. } = request(
            &fixture.control,
            ControlMethod::CatalogPreview {
                request: mutation.clone(),
            },
        )
        .await?
        else {
            anyhow::bail!("fixture revision did not preview");
        };
        assert!(matches!(
            request(
                &fixture.control,
                ControlMethod::CatalogApply {
                    request: mutation,
                    preview_digest
                }
            )
            .await?,
            ControlResponse::CatalogApplied { .. }
        ));
        let fresh = pipe::clock(&fixture.control).await?.revision;
        assert!(fresh > clock.revision);
        for _ in 0..2 {
            let result = read(&mut editor)?;
            assert_set_scope_members(&fixture, &result);
            assert_eq!(
                result["selection"]["selection"]["catalog_revision"],
                json!(fresh)
            );
        }

        let other = editor.call(json!({"scope_select":{"selection":{
            "namespace":clock.namespace,"expected_catalog_revision":fresh,
            "index_ids":[fixture.indexes[2]],"project_ids":[fixture.projects[2]],
        }}}))?;
        ensure!(other["status"] == "scope", "replacement scope: {other}");
        assert_ne!(other["scope_identity"], granted["scope_identity"]);
        let refused = editor.call(invocation)?;
        assert_eq!(refused["error"]["code"], "window_scope_not_granted");
        assert_eq!(refused["stdout"], "");
        fixture.assert_sources_unchanged()
    }

    #[tokio::test]
    async fn stale_editor_membership_page_refuses_before_a_browser_can_read_the_fresh_set()
    -> Result<()> {
        let fixture = set_scope_fixture(false)?;
        let project = fixture.projects[0];
        let _service = fixture.start().await?;
        let clock = pipe::clock(&fixture.control).await?;
        let page = |revision| page_request(revision, project);
        let stale = (clock.revision.get() - 1).try_into()?;
        let refusal = crate::common::registry::request(&fixture.control, page(stale)).await?;
        assert_eq!(
            serde_json::to_value(refusal)?,
            json!({
                "status": "failure", "code": "catalog_revision_changed",
            })
        );

        let fresh =
            crate::common::registry::request(&fixture.control, page(clock.revision)).await?;
        let ControlResponse::CatalogPage { page, .. } = fresh else {
            anyhow::bail!("current index-set membership page was refused");
        };
        assert_eq!(page.items.len(), 3);
        let transport = McpSession::start_scope(&fixture, http::Scope::none())?;
        let catalog = browser_call(
            &fixture,
            &transport.transport.endpoint,
            None,
            "catalog.page",
            serde_json::to_value(page_request(clock.revision, project))?,
        )
        .await?;
        assert_eq!(catalog["page"], serde_json::to_value(&page)?);
        assert_eq!(
            catalog["page"]["items"][2]["value"]["index_id"],
            json!(fixture.indexes[2])
        );
        assert_eq!(catalog["page"]["items"][2]["value"]["scope"], json!([]));
        let ids = &fixture.indexes[..2];
        let selection = json!({"namespace":clock.namespace,"expected_catalog_revision":clock.revision,
            "index_ids":ids,"project_ids":[project]});
        let result = browser_read(
            &fixture,
            &transport.transport.endpoint,
            project,
            &selection,
            "airk_status",
            &json!({}),
        )
        .await?;
        if result["error"]["code"] == "combined_status_timeout" {
            match airk_host::service_logs::export_raw(&fixture.control) {
                Ok(raw) => {
                    for line in String::from_utf8_lossy(&raw).lines() {
                        if let Ok(record) = serde_json::from_str::<Value>(line)
                            && record["operation"] == "combined_status_timing"
                        {
                            eprintln!(
                                "{}",
                                record["failure"]["detail"]["chain"]
                                    .as_str()
                                    .unwrap_or(line)
                            );
                        }
                    }
                }
                Err(error) => eprintln!("combined status timing unavailable: {error:#}"),
            }
        }
        assert_set_scope_members(&fixture, &result);
        fixture.assert_sources_unchanged()
    }

    #[tokio::test]
    async fn admin_index_status_reads_whole_index_with_no_set_and_with_several_sets() -> Result<()>
    {
        use airk_core::scoped_reads::{ScopeObservation, SelectionOwnerKind};
        let fixture = Fixture::new(true)?;
        let index = fixture.indexes[2];
        let index_text = index.to_string();
        {
            let db = Connection::open(fixture.control.join("service-1.4.sqlite3"))?;
            for table in ["project_index_scopes", "project_index_memberships"] {
                db.execute(
                    &format!("DELETE FROM {table} WHERE index_id=?1"),
                    [&index_text],
                )?;
            }
        }
        let _service = fixture.start().await?;
        let mcp = McpSession::start_scope(&fixture, http::Scope::none())?;
        let endpoint = &mcp.transport.endpoint;
        for has_sets in [false, true] {
            if has_sets {
                for name in ["Status set A", "Status set B", "Status set C"] {
                    let (code, stdout, stderr) = airkctl_full(
                        &fixture,
                        &[
                            "library",
                            "set-create",
                            "--name",
                            name,
                            "--index",
                            &index_text,
                            "--yes",
                        ],
                    )
                    .await?;
                    assert_eq!(code, 0, "{stdout}\n{stderr}");
                }
            }
            let reply = browser_call(
                &fixture,
                endpoint,
                None,
                "indexes.status",
                json!({"index_id":index}),
            )
            .await?;
            assert_eq!(reply["status"], "tool_result", "{reply}");
            let mut admin = body(&reply["result"])?;
            let (code, stdout, stderr) = airkctl_full(
                &fixture,
                &["index", "status", "--index", &index_text, "--output=json"],
            )
            .await?;
            assert_eq!(code, 0, "{stderr}");
            let mut cli = body(&serde_json::from_str(&stdout)?)?;
            assert_eq!(
                cli.as_object_mut().unwrap().remove("read_scope"),
                Some(json!({
                    "source":"named", "index_ids":[index]
                }))
            );
            for payload in [&mut admin, &mut cli] {
                assert_eq!(payload["files"], 4, "{payload}");
                assert_eq!(payload["index_state"], "available", "{payload}");
                let observation: ScopeObservation =
                    serde_json::from_value(payload["scope_observation"].clone())?;
                observation.validate()?;
                assert_eq!(observation.selection.owner, SelectionOwnerKind::Agent);
                assert_eq!(observation.members.len(), 1);
                assert_eq!(observation.members[0].index_id, index);
                assert!(observation.members[0].memberships.is_empty(), "{payload}");
                assert_eq!(
                    observation.members[0].source_root_ids,
                    [SourceRootId::from_identity(Incarnation::from_bytes(
                        [52; 16]
                    ))]
                );
                // The nonce is private and deliberately different per transport.
                payload["scope_observation"]
                    .as_object_mut()
                    .unwrap()
                    .remove("fingerprint");
            }
            assert_parity("whole-index status through CLI and Admin", &cli, &admin)?;
        }
        fixture.assert_sources_unchanged()
    }

    #[tokio::test]
    async fn admin_status_observes_a_live_index_without_a_first_publication() -> Result<()> {
        let fixture = Fixture::with_agent_code(false, false)?;
        let _service = fixture.start().await?;
        let index = fixture.indexes[1];
        let endpoint = McpSession::start_scope(&fixture, http::Scope::none())?;
        let reply = browser_call(
            &fixture,
            &endpoint.transport.endpoint,
            None,
            "indexes.status",
            json!({"index_id": index}),
        )
        .await?;
        let status = body(&reply["result"])?;
        assert_eq!(reply["status"], "tool_result", "{reply}");
        assert_eq!(reply["result"]["isError"], false, "{reply}");
        assert_eq!(status["index_state"], "unavailable", "{status}");
        assert!(status["publication"].is_null(), "{status}");
        assert_eq!(
            status["scope_observation"]["members"][0]["index_id"],
            json!(index),
            "{status}"
        );
        fixture.assert_sources_unchanged()
    }

    #[tokio::test]
    async fn exhausted_worker_refusal_matches_cli_editor_i3_and_mcp() -> Result<()> {
        let fixture = Fixture::with_agent_code(true, false)?;
        let index = fixture.indexes[2];
        let project = fixture.projects[2];
        let binding = fixture.registrations[2].binding;
        let engine = airk_cli::runtime_pair::engine_identity_at(&fixture.candidate)?;
        {
            // Seed the production durable budget before starting the fixture.
            // Three settled charges exercise admission without waiting for backoff.
            let namespace = ServiceRegistry::open_saved(&fixture.control)?.incarnation()?;
            let mut registry = ServiceRegistry::open(&fixture.control, namespace)?;
            for attempt in 1..=3 {
                let budget = registry.recovery_failed(&binding.to_string(), engine, attempt)?;
                assert_eq!(budget.failures, attempt as u32);
            }
        }
        let _service = fixture.start().await?;
        let expected = json!({
            "code":"worker_start_exhausted",
            "message":"Review the project worker startup log, then use Restart project to retry.",
            "retryable":false,
            "query_submitted":false
        });
        let check = |surface: &str, envelope: &Value| -> Result<()> {
            let result = body(envelope)?;
            let error = result
                .pointer("/members/0/result/error")
                .or_else(|| result.get("error"));
            assert_eq!(error, Some(&expected), "{surface}: {result}");
            Ok(())
        };
        let query = json!({"query":"boundaryneedle","limit":1});
        let index_text = index.to_string();
        let args = query.to_string();
        let argv = [
            "tools",
            "call",
            "airk_find_code",
            "--index",
            &index_text,
            "--args",
            &args,
        ];
        let (_exit, stdout, stderr) = airkctl_full(&fixture, &argv).await?;
        check(
            "CLI",
            &serde_json::from_str(&stdout).with_context(|| format!("CLI: {stderr}"))?,
        )?;

        let mut workbench = AgentParitySession::start(&fixture)?;
        let reply = workbench.call(json!({"invoke":{"argv":argv,"deadline_ms":15000}}))?;
        let stdout = reply["stdout"]
            .as_str()
            .context("Workbench session stdout missing")?;
        check(
            "Workbench session",
            &serde_json::from_str(stdout).with_context(|| format!("Workbench: {reply}"))?,
        )?;

        let mut mcp = McpSession::start_scope(&fixture, http::Scope::indexes([index]))?;
        let reply = mcp.call_mcp(2, "find_code", query.clone())?;
        check("MCP", &reply["result"])?;

        let clock = pipe::clock(&fixture.control).await?;
        let mut scope_arguments = query;
        scope_arguments["index_ids"] = json!([index]);
        scope_arguments["project_ids"] = json!([project]);
        scope_arguments["member_availability"] = json!("report");
        let response = browser(
            &fixture,
            &mcp.transport.endpoint,
            project,
            "search.call",
            json!({
                "selection":{"namespace":clock.namespace,"expected_catalog_revision":clock.revision,
                    "index_ids":[index],"project_ids":[project]},
                "method":{"tools_call":{"tool":"airk_find_code","arguments":scope_arguments,
                    "selection":"admin","response_mode":"full","usage_client":"unknown"}}
            }),
        )
        .await?;
        assert_eq!(response["status"], "tool_result", "{response}");
        check("Admin I3", &response["result"])?;
        fixture.assert_sources_unchanged()
    }

    #[test]
    fn one_shot_read_retries_only_typed_replay_safe_refusals() -> Result<()> {
        #[cfg(unix)]
        use std::os::unix::process::ExitStatusExt;
        #[cfg(windows)]
        use std::os::windows::process::ExitStatusExt;
        use std::{
            cell::Cell,
            ffi::OsStr,
            io,
            process::{ExitStatus, Output},
        };

        struct ScriptedRead {
            refusal: Output,
            attempts: Cell<u32>,
        }

        impl read_retry::Invocation for ScriptedRead {
            fn invocation_args(&self) -> Vec<&OsStr> {
                Vec::new()
            }

            fn run_until(&self, _deadline: Instant) -> io::Result<Output> {
                let attempt = self.attempts.get() + 1;
                self.attempts.set(attempt);
                if attempt == 1 {
                    return Ok(self.refusal.clone());
                }
                Ok(Output {
                    status: ExitStatus::from_raw(0),
                    stdout: b"unchanged success".to_vec(),
                    stderr: Vec::new(),
                })
            }
        }

        let refusal = json!({
            "airkctl_error":1,"class":"refused","code":"combined_status_timeout","retryable":true,
            "retry_after_ms":1,"message":"Workbench read refused. See the native result.",
            "native":{"code":"combined_status_timeout","stage":"observation",
                "query_submitted":null,"query_replay_safe":false,"retryable":true,
                "fresh_brokerage_required":true}
        });
        #[cfg(unix)]
        let refused = ExitStatus::from_raw(1 << 8);
        #[cfg(windows)]
        let refused = ExitStatus::from_raw(1);
        for (pointer, field, retry) in [
            ("", Value::Null, true),
            ("/native/query_submitted", json!(false), true),
            ("/native/query_submitted", json!(true), false),
            ("/native/query_submitted", json!("false"), false),
            ("/native/query_replay_safe", json!("true"), false),
            ("/native/stage", json!("prepare"), false),
            (
                "/native",
                json!({"code":"combined_status_timeout","retryable":true,
                "query_submitted":true,"query_replay_safe":true,"fresh_brokerage_required":false}),
                true,
            ),
            ("/native/fresh_brokerage_required", Value::Null, false),
            ("/native/code", json!("different_code"), false),
            ("/native/retryable", json!(false), false),
            ("/retryable", json!(false), false),
            ("/class", json!("internal"), false),
            ("/airkctl_error", json!(0), false),
            ("/native", Value::Null, false),
        ] {
            let mut line = refusal.clone();
            if !pointer.is_empty() {
                *line
                    .pointer_mut(pointer)
                    .context("scripted refusal field")? = field;
            }
            let mut stderr = b"diagnostic before the final error line\n".to_vec();
            serde_json::to_writer(&mut stderr, &line)?;
            stderr.push(b'\n');
            let first = Output {
                status: refused,
                stdout: Vec::new(),
                stderr,
            };
            let command = ScriptedRead {
                refusal: first.clone(),
                attempts: Cell::new(0),
            };
            let result = read_retry::one_shot_read(&command)?;
            assert_eq!(command.attempts.get(), if retry { 2 } else { 1 }, "{line}");
            if retry {
                assert_eq!(result.stdout, b"unchanged success");
            } else {
                assert_eq!(result.stderr, first.stderr);
            }
        }
        Ok(())
    }

    #[tokio::test]
    async fn scoped_review_notes_page_across_both_ready_members() -> Result<()> {
        scoped_review_notes(true).await
    }

    #[tokio::test]
    async fn scoped_review_notes_do_not_depend_on_member_publication() -> Result<()> {
        scoped_review_notes(false).await
    }

    async fn scoped_review_notes(second_published: bool) -> Result<()> {
        use airk_core::workbench_records::{
            Disposition,
            reads::{
                ProjectWorkList, ProjectWorkListView, READ_WORK_TOOL, WorkList, WorkReadClass,
            },
        };

        let fixture = Fixture::with_agent_code(second_published, false)?;
        let [first, second, _] = fixture.indexes.as_slice() else {
            anyhow::bail!("expected two selected members and a foreign index")
        };
        let project = fixture.projects[0];
        {
            let db = Connection::open(fixture.control.join("service-1.4.sqlite3"))?;
            assert_eq!(
                db.execute(
                    "UPDATE project_index_scopes SET path='' WHERE project_id=?1",
                    [project.to_string()],
                )?,
                2
            );
        }
        let _service = fixture.start().await?;
        let repo = bind(&fixture.control)?;
        let notes = [*first, *second].map(|index| {
            let slot = if index == *first { 0 } else { 1 };
            let root = SourceRootId::from_identity(Incarnation::from_bytes([50 + slot; 16]));
            let id = WorkbenchId::try_from(Incarnation::from_bytes([70 + slot; 16]))?;
            let text = format!("Review note from member {slot}");
            let body = RecordBody::ReviewNote {
                text: text.clone(),
                author: "Fixture reviewer".into(),
                disposition: Some(Disposition::HoldSignOff),
                references: Vec::new(),
            };
            let result = repo.save_record(
                &RecordScope::new(index, [root]),
                RecordDraft {
                    id,
                    index_id: index,
                    body,
                },
            )?;
            assert!(matches!(result, WriteResult::Accepted(_)));
            Ok::<_, anyhow::Error>((index, id, text))
        });
        let [first_note, second_note] = notes;
        let clock = pipe::clock(&fixture.control).await?;
        let selection = json!({"namespace":clock.namespace,"expected_catalog_revision":clock.revision,
            "project_ids":[project],"index_ids":[first,second]});
        let mut window = AgentParitySession::start(&fixture)?;
        let selected = window.call(json!({"scope_select":{"selection":selection}}))?;
        assert_eq!(selected["status"], "scope", "{selected}");
        let mut mcp = McpSession::start_scope(&fixture, http::Scope::indexes([*second]))?;
        let endpoint = mcp.transport.endpoint.clone();
        let request = ProjectWorkList {
            view: ProjectWorkListView::ProjectList,
            project_id: project,
            classes: Some(vec![WorkReadClass::ReviewNote]),
            retention: None,
            limit: Some(1),
            max_bytes: None,
            cursor: None,
        };
        let mut empty_roster = selection.clone();
        empty_roster["index_ids"] = json!([]);
        let (status, refusal) = browser_exchange(
            &fixture,
            &endpoint,
            Some(project),
            "search.call",
            json!({"selection":empty_roster, "method":{"tools_call":{
                "tool":READ_WORK_TOOL,"arguments":request,"selection":"admin",
                "response_mode":"full","usage_client":"unknown"
            }}}),
        )
        .await?;
        assert_eq!(status, 409);
        assert_eq!(
            refusal["error"],
            json!({
                "code":"scoped_read_unavailable","class":"refused","retryable":false,
                "native":{"status":"failure","code":"scoped_read_unavailable"}
            })
        );

        let project_text = project.to_string();
        let run_cli = |args: &[&str]| {
            let mut command = Ctl::new();
            command
                .arg("--service-runtime-dir")
                .arg(&fixture.control)
                .args(args);
            command
        };
        let conflicting_project = fixture.projects[1].to_string();
        let rejected = run_cli(&[
            "records",
            "list",
            "--set",
            &project_text,
            "--project",
            &conflicting_project,
            "--output=json",
        ])
        .output()?;
        assert_eq!(rejected.status.code(), Some(1));
        let refusal: Value = serde_json::from_slice(&rejected.stderr)?;
        assert_eq!(refusal["code"], "scoped_read_unavailable");
        assert_eq!(refusal["retryable"], false);
        assert!(rejected.stdout.is_empty());

        let status = record_cli_read(&run_cli(&[
            "index",
            "status",
            "--set",
            &project_text,
            "--output=json",
        ]))?;
        let status_members = status["structuredContent"]["publication_vector"]["members"]
            .as_array()
            .context("Records fixture publication roster")?;
        for (index, published) in [(*first, true), (*second, second_published)] {
            let member = status_members
                .iter()
                .find(|row| row["index_id"] == json!(index))
                .context("Records fixture publication member")?;
            assert_eq!(member["state"] == "published", published, "{member}");
        }

        let window_args = ["tools", "call", READ_WORK_TOOL, "--args"];
        let mut cli_cursor: Option<String> = None;
        let mut window_cursor = None;
        let mut browser_cursor = None;
        for (position, (index, id, note_text)) in
            [first_note?, second_note?].into_iter().enumerate()
        {
            let mut cli_args = vec!["records", "list", "--set"];
            if let Some(cursor) = cli_cursor.as_deref() {
                // Reopen the same set by its name alone on the next invocation.
                cli_args.extend(["Fictional Project 0", "--cursor", cursor]);
            } else {
                cli_args.extend([&project_text, "--project", &project_text]);
            }
            cli_args.extend(["--class", "review-note", "--limit", "1", "--output=json"]);
            let cli = record_cli_read(&run_cli(&cli_args))?;
            let window_request = serde_json::to_string(&ProjectWorkList {
                cursor: window_cursor.take(),
                ..request.clone()
            })?;
            let owner_window = record_session_envelope(&record_session_invoke(
                &mut window,
                &[
                    &window_args[..],
                    &[window_request.as_str(), "--output=json"],
                ]
                .concat(),
                0,
            )?)?;
            if position == 0 {
                assert_eq!(
                    with_scoped_record_cursor(&cli)?,
                    with_scoped_record_cursor(&owner_window)?
                );
            } else {
                assert_eq!(cli, owner_window);
            }
            let browser_request = serde_json::to_value(ProjectWorkList {
                cursor: browser_cursor.take(),
                ..request.clone()
            })?;
            let browser = browser_read(
                &fixture,
                &endpoint,
                project,
                &selection,
                READ_WORK_TOOL,
                &browser_request,
            )
            .await?;
            let cli_page = &cli["structuredContent"]["result"];
            let browser_page = &browser["result"];
            for (page, disclosure) in [(cli_page, "full_text"), (browser_page, "titles_only")] {
                assert_eq!(page["project_id"], json!(project));
                assert_eq!(page["disclosure"], disclosure);
                let rows = page["records"].as_array().context("Records page")?;
                assert_eq!(rows.len(), 1);
                let row = &rows[0];
                assert_eq!(row["index_id"], json!(index));
                assert_eq!(row["ref"], json!({"class":"review_note","id":id}));
                assert_eq!(row["record"]["title"], "Review note");
                assert_eq!(row["status"], "found");
                assert_eq!(page["next_cursor"].is_string(), position == 0);
            }
            let mut owner_row = cli_page["records"][0].clone();
            assert_eq!(owner_row["record"]["full_text"]["body"]["text"], note_text);
            owner_row["record"]["full_text"] = Value::Null;
            assert_eq!(browser_page["records"][0], owner_row);
            let cursor = |page: &Value| page["next_cursor"].as_str().map(str::to_owned);
            cli_cursor = cursor(cli_page);
            window_cursor = cursor(&owner_window["structuredContent"]["result"]);
            browser_cursor = cursor(browser_page);
        }
        // The loopback transport intentionally exposes only the single-index
        // Records view, even when the caller requests a set or a native view.
        let refused = mcp.request(
            2,
            "tools/call",
            json!({"name":READ_WORK_TOOL,"arguments":request}),
        )?;
        assert_eq!(refused["result"]["isError"], true, "{refused}");
        assert_eq!(
            refused["result"]["structuredContent"]["error"]["code"], "scoped_read_unavailable",
            "{refused}"
        );
        let member_request = serde_json::to_value(WorkList::from(request))?;
        let member = record_mcp_envelope(&mut mcp, 3, &member_request)?;
        let page = &member["structuredContent"]["result"];
        assert_eq!(page["project_id"], json!(project));
        assert_eq!(page["index_id"], json!(second));
        assert_eq!(page["disclosure"], "titles_only");
        let records = page["records"]
            .as_array()
            .context("MCP member Records page")?;
        assert_eq!(records.len(), 1);
        assert_eq!(
            records[0]["ref"],
            json!({
                "class":"review_note",
                "id":WorkbenchId::try_from(Incarnation::from_bytes([71;16]))?,
            })
        );
        assert_eq!(records[0]["record"]["full_text"], Value::Null);
        assert!(!page.to_string().contains("saved_at_ms"), "{page}");
        fixture.assert_sources_unchanged()
    }

    #[tokio::test]
    async fn project_record_browsing_preserves_pages_across_native_transports() -> Result<()> {
        use airk_core::workbench_records::{ExcerptState, LineRange, SourceLocator};

        let fixture = Fixture::with_agent_code(true, false)?;
        let _service = fixture.start().await?;
        let [first, second, unrelated] = fixture.indexes.as_slice() else {
            anyhow::bail!("expected two project indexes and a foreign index")
        };
        let project = fixture.projects[0];
        let repo = bind(&fixture.control)?;
        let id = |n| -> WorkbenchId { Incarnation::from_bytes([n; 16]).try_into().unwrap() };
        let mut located = Vec::new();
        let mut saved_at_ms = Vec::new();
        // The fixture catalog admits api/ on the first two indexes.
        // Reuse one ID across their storage keys to exercise the cursor tie-break.
        for (slot, index, n, path) in [
            (0, *first, 4, "private/policy.md"),
            (0, *first, 7, "api/policy.md"),
            (1, *second, 7, "api/policy.md"),
            (2, *unrelated, 7, "api/policy.md"),
        ] {
            let root = SourceRootId::from_identity(Incarnation::from_bytes([50 + slot; 16]));
            let locator = SourceLocator {
                index_id: index,
                source_root_id: root,
                publication: "airk-r1:55555555555555555555555555555555:1:5555555555555555555555555555555555555555555555555555555555555555".parse()?,
                source_relative_path: path.into(),
                content_sha256: Some(Sha256Digest::from_bytes([slot + 1; 32])),
                lines: Some(LineRange { first: 2, last: 2 }),
            };
            let WriteResult::Accepted(saved) = repo.save_record(
                &RecordScope::new(index, [root]),
                RecordDraft {
                    id: id(n),
                    index_id: index,
                    body: RecordBody::SelectedEvidence {
                        source: locator.clone(),
                        excerpt: Some(format!("Private fixture excerpt from index {slot}")),
                        excerpt_state: ExcerptState::SourceExcerpt,
                        witnesses: Vec::new(),
                    },
                },
            )?
            else {
                anyhow::bail!("fixture evidence was not saved");
            };
            if path.starts_with("api/") && index != *unrelated {
                located.push(locator);
                saved_at_ms.push(saved.saved_at_ms);
            }
        }
        let first_root = located[0].source_root_id;
        assert!(matches!(
            repo.save_record(
                &RecordScope::new(*first, [first_root]),
                RecordDraft {
                    id: id(5),
                    index_id: *first,
                    body: RecordBody::Decision {
                        text: "Withheld decision text".into(),
                        decided_by: "Withheld decision owner".into(),
                        authority: Authority::Unverified,
                        scope: "Withheld decision scope".into(),
                        corrects: None,
                        references: Vec::new(),
                    },
                }
            )?,
            WriteResult::Accepted(_)
        ));

        let clock = pipe::clock(&fixture.control).await?;
        let selection = json!({"namespace":clock.namespace,"expected_catalog_revision":clock.revision,
            "index_ids":[first,second],"project_ids":[project]});
        let mut i2 = AgentParitySession::spawn_with_discovery(
            &fixture.control,
            false,
            fixture.discovery(),
            |reader, writer, mut options| {
                // A user-supplied label must not select the one-shot cursor policy.
                options.label = "CLI scope selection".into();
                airkctl::cli::session::serve_streams(reader, writer, options)
            },
        )?;
        let selected = i2.call(json!({"scope_select":{"selection":selection}}))?;
        assert_eq!(selected["status"], "scope", "{selected}");
        let mut mcp = McpSession::start_scope(&fixture, http::Scope::indexes([*first]))?;
        let endpoint = mcp.transport.endpoint.clone();
        let project_text = project.to_string();
        let base = [
            "records",
            "list",
            "--project",
            &project_text,
            "--output=json",
        ];
        let owner = |argv: &[&str]| {
            let mut command = Ctl::new();
            command
                .arg("--service-runtime-dir")
                .arg(&fixture.control)
                .args(argv);
            command
        };
        let mut input = json!({"view":"project_list","project_id":project,"limit":3});
        let argv = [&base[..], &["--limit", "3"]].concat();
        let cli = record_cli_read(&owner(&argv))?;
        let window = record_session_envelope(&record_session_invoke(&mut i2, &argv, 0)?)?;
        assert_eq!(
            with_scoped_record_cursor(&cli)?,
            with_scoped_record_cursor(&window)?
        );
        #[cfg(all(windows, debug_assertions, feature = "test-i4-fixture"))]
        {
            let console = capture_record_console(
                &fixture,
                project,
                &[*first, *second],
                "/records --limit 3",
                "record-list-console.jsonl",
                Some(1),
            )?;
            assert_eq!(
                with_scoped_record_cursor(&cli)?,
                with_scoped_record_cursor(&console)?
            );
        }
        let browser = browser_read(
            &fixture,
            &endpoint,
            project,
            &selection,
            "read_work",
            &input,
        )
        .await?;
        let expected = |index, slot: usize, full_text| {
            let locator = &located[slot];
            json!({
                "status":"found","index_id":index,"ref":{"class":"selected_evidence","id":id(7)},
                "owner":null,"saved_at_ms":saved_at_ms[slot],"record":{"title":"Selected evidence","decision_owner":null,
                    "locator":locator,"citations":[],"full_text":full_text}
            })
        };
        let denied = json!({"status":"omitted","reason":"outside_scope"});
        let unverifiable = json!({"status":"omitted","reason":"scope_unverifiable"});
        assert_eq!(browser["schema"], "airk.workbench.read-work-list/2");
        assert_eq!(browser["result"]["disclosure"], "titles_only");
        assert_eq!(
            browser["result"]["records"],
            json!([denied, unverifiable, expected(first, 0, Value::Null)])
        );
        let cursor = |packet: &Value| -> Result<String> {
            Ok(packet["result"]["next_cursor"]
                .as_str()
                .context("record continuation")?
                .to_owned())
        };
        let cli_cursor = cursor(&cli["structuredContent"])?;
        let i2_cursor = cursor(&window["structuredContent"])?;
        let browser_cursor = cursor(&browser)?;
        input["cursor"] = json!(browser_cursor);
        assert_eq!(
            browser_read(
                &fixture,
                &endpoint,
                project,
                &selection,
                "read_work",
                &input
            )
            .await?,
            json!({"schema":"airk.workbench.read-work-list/2","result":{"project_id":project,
                "disclosure":"titles_only","records":[expected(second, 1, Value::Null)],
                "next_cursor":null}})
        );
        let cli_next = [&argv[..], &["--cursor", cli_cursor.as_str()]].concat();
        let i2_next = [&argv[..], &["--cursor", i2_cursor.as_str()]].concat();
        let cli = record_cli_read(&owner(&cli_next))?;
        assert_eq!(
            cli,
            record_session_envelope(&record_session_invoke(&mut i2, &i2_next, 0)?)?
        );
        let fresh = record_cli_read(&owner(&[&base[..], &["--limit", "4"]].concat()))?;
        let fresh_result = &fresh["structuredContent"]["result"];
        let fresh_rows = fresh_result["records"]
            .as_array()
            .context("fresh CLI records")?;
        assert_eq!(fresh_rows.len(), 4);
        assert_eq!(fresh_result["next_cursor"], Value::Null);
        assert_eq!(
            cli["structuredContent"],
            json!({"schema":"airk.workbench.read-work-list/2","result":{"project_id":project,
                "disclosure":"full_text","records":&fresh_rows[3..],"next_cursor":null}})
        );
        let row = &cli["structuredContent"]["result"]["records"][0];
        assert_eq!(row["index_id"], json!(second));
        assert_eq!(
            row["saved_at_ms"],
            row["record"]["full_text"]["saved_at_ms"]
        );
        assert_eq!(
            row["record"]["full_text"]["body"]["excerpt"],
            "Private fixture excerpt from index 1"
        );

        // The known omissions fill the two-row page. The remaining saved
        // evidence is excluded by the class filter, so resuming ends empty.
        let filtered_argv = [&base[..], &["--limit", "2", "--class", "brief"]].concat();
        let filtered_cli = record_cli_read(&owner(&filtered_argv))?;
        let filtered_i2 =
            record_session_envelope(&record_session_invoke(&mut i2, &filtered_argv, 0)?)?;
        let mut filter_request =
            json!({"view":"project_list","project_id":project,"classes":["brief"],"limit":2});
        let filtered_browser = browser_read(
            &fixture,
            &endpoint,
            project,
            &selection,
            "read_work",
            &filter_request,
        )
        .await?;
        let expected_omissions = json!([denied, unverifiable]);
        for page in [
            &filtered_cli["structuredContent"],
            &filtered_i2["structuredContent"],
            &filtered_browser,
        ] {
            assert_eq!(page["result"]["records"], expected_omissions);
        }
        let filtered_cli_cursor = cursor(&filtered_cli["structuredContent"])?;
        let filtered_i2_cursor = cursor(&filtered_i2["structuredContent"])?;
        filter_request["cursor"] = json!(cursor(&filtered_browser)?);
        let terminal_cli = record_cli_read(&owner(
            &[&filtered_argv[..], &["--cursor", &filtered_cli_cursor]].concat(),
        ))?;
        let terminal_i2 = record_session_envelope(&record_session_invoke(
            &mut i2,
            &[&filtered_argv[..], &["--cursor", &filtered_i2_cursor]].concat(),
            0,
        )?)?;
        assert_eq!(terminal_cli, terminal_i2);
        let terminal = |disclosure| {
            json!({
                "schema":"airk.workbench.read-work-list/2","result":{
                    "project_id":project,"disclosure":disclosure,"records":[],"next_cursor":null
                }
            })
        };
        assert_eq!(terminal_cli["structuredContent"], terminal("full_text"));
        #[cfg(all(windows, debug_assertions, feature = "test-i4-fixture"))]
        {
            let pages = capture_record_console_pages(
                &fixture,
                project,
                &[*first, *second],
                "/records --limit 2 --class brief",
                "record-list-filtered-console.jsonl",
                Some(0),
                true,
            )?;
            let [first_page, terminal_page] = pages.as_slice() else {
                anyhow::bail!("expected both filtered console Records pages");
            };
            assert_eq!(
                with_scoped_record_cursor(first_page)?,
                with_scoped_record_cursor(&filtered_cli)?
            );
            assert_eq!(terminal_page, &terminal_cli);
        }
        assert_eq!(
            browser_read(
                &fixture,
                &endpoint,
                project,
                &selection,
                "read_work",
                &filter_request
            )
            .await?,
            terminal("titles_only")
        );

        let expired = |reply: Value| -> Result<()> {
            assert_eq!(reply["error"]["code"], "cursor_expired", "{reply}");
            assert_eq!(
                record_session_envelope(&reply)?["structuredContent"],
                json!({"schema":"airk.workbench.read-work-list/2","result":{"reason":"cursor_expired"}})
            );
            Ok(())
        };
        let mut another_i2 = AgentParitySession::start(&fixture)?;
        let other_grant = another_i2.call(json!({"scope_select":{"selection":selection}}))?;
        assert_eq!(other_grant["status"], "scope", "{other_grant}");
        assert_eq!(other_grant["scope_identity"], selected["scope_identity"]);
        expired(record_session_invoke(&mut another_i2, &i2_next, 1)?)?;
        // A one-shot grant cannot be used to downgrade a window cursor.
        let portable_replay = record_cli_envelope(owner(&i2_next).output()?, 1)?;
        assert_eq!(
            portable_replay["structuredContent"]["result"],
            json!({"reason":"cursor_expired"})
        );

        // The same session gets a new W4 nonce after explicitly releasing
        // and reselecting the same scope at the same catalog revision.
        let released = i2.call(json!({"scope_release":{}}))?;
        assert_eq!(released["status"], "scope_released", "{released}");
        let regranted = i2.call(json!({"scope_select":{"selection":selection}}))?;
        assert_eq!(regranted["status"], "scope", "{regranted}");
        assert_eq!(regranted["scope_identity"], selected["scope_identity"]);
        expired(record_session_invoke(&mut i2, &i2_next, 1)?)?;

        let window = pipe::open_window(
            &fixture.control,
            "record cursor revocation fixture",
            vec![*first, *second],
            vec![project],
        )
        .await?;
        let mut issued_request = input.clone();
        issued_request.as_object_mut().unwrap().remove("cursor");
        let issued = pipe_read(
            &fixture,
            window.tool_selection(),
            "read_work",
            &issued_request,
        )
        .await?
        .map_err(|refusal| anyhow::anyhow!("cursor issue refused: {refusal}"))?;
        issued_request["cursor"] = json!(cursor(&issued["structuredContent"])?);
        assert!(matches!(
            crate::common::registry::request_for_instance(
                &fixture.control,
                ControlMethod::WindowScopeRelease {
                    window_id: window.window_id,
                    lease: window.lease.clone(),
                },
                window.service_instance,
            )
            .await?,
            ControlResponse::WindowScopeReleased {}
        ));
        let refused = pipe_read(
            &fixture,
            window.tool_selection(),
            "read_work",
            &issued_request,
        )
        .await?
        .expect_err("a cursor must never recover a revoked grant");
        assert_eq!(
            refused,
            json!({"status":"failure","code":"window_scope_not_granted"})
        );

        let mut owner_cursor = input.clone();
        owner_cursor["cursor"] = json!(cli_cursor);
        let blocked = browser_read(
            &fixture,
            &endpoint,
            project,
            &selection,
            "read_work",
            &owner_cursor,
        )
        .await?;
        assert_eq!(blocked["result"], json!({"reason":"cursor_expired"}));

        let mut narrow = selection.clone();
        narrow["index_ids"] = json!([first]);
        let stale_scope =
            browser_read(&fixture, &endpoint, project, &narrow, "read_work", &input).await?;
        assert_eq!(stale_scope["result"], json!({"reason":"cursor_expired"}));
        let mut changed_filter = input.clone();
        changed_filter["classes"] = json!(["decision"]);
        let stale_filter = browser_read(
            &fixture,
            &endpoint,
            project,
            &selection,
            "read_work",
            &changed_filter,
        )
        .await?;
        assert_eq!(stale_filter["result"], json!({"reason":"cursor_expired"}));
        for (class, retention) in [("decision", "days_90"), ("brief", "until_removed")] {
            let filtered = json!({"view":"project_list","project_id":project,"classes":[class],"retention":retention});
            let filtered = browser_read(
                &fixture,
                &endpoint,
                project,
                &selection,
                "read_work",
                &filtered,
            )
            .await?;
            assert_eq!(filtered["result"]["records"], json!([denied, unverifiable]));
            assert_eq!(filtered["result"]["next_cursor"], Value::Null);
        }
        let refused = mcp.request(
            71,
            "tools/call",
            json!({"name":"read_work","arguments":{
                "view":"project_list","project_id":project
            }}),
        )?;
        assert!(
            refused.get("error").is_some() || refused["result"]["isError"] == true,
            "{refused}"
        );

        use airk_core::catalog_management::{CatalogOperation, CatalogRequest};
        use airk_core::service::RequestKey;
        let ControlResponse::RequestEpoch { namespace, epoch } =
            crate::common::registry::request(&fixture.control, ControlMethod::RequestEpoch).await?
        else {
            anyhow::bail!("fixture request epoch unavailable")
        };
        let mutation = CatalogRequest {
            caller: Incarnation::from_bytes([84; 16]),
            key: RequestKey {
                namespace,
                epoch,
                nonce: Incarnation::from_bytes([85; 16]),
            },
            expected_catalog_revision: clock.revision,
            operation: CatalogOperation::CreateProject {
                id: QueryProjectId::from_identity(Incarnation::from_bytes([86; 16])),
                name: "Independent fixture revision".into(),
            },
        };
        let ControlResponse::CatalogPreview { preview_digest, .. } =
            crate::common::registry::request(
                &fixture.control,
                ControlMethod::CatalogPreview {
                    request: mutation.clone(),
                },
            )
            .await?
        else {
            anyhow::bail!("fixture revision did not preview")
        };
        assert!(matches!(
            crate::common::registry::request(
                &fixture.control,
                ControlMethod::CatalogApply {
                    request: mutation,
                    preview_digest
                }
            )
            .await?,
            ControlResponse::CatalogApplied { .. }
        ));
        let mut revised = selection.clone();
        revised["expected_catalog_revision"] = json!(pipe::clock(&fixture.control).await?.revision);
        assert_ne!(revised, selection);
        let replay =
            browser_read(&fixture, &endpoint, project, &revised, "read_work", &input).await?;
        assert_eq!(replay["result"], json!({"reason":"cursor_expired"}));
        Ok(())
    }

    #[cfg(all(windows, debug_assertions, feature = "test-i4-fixture"))]
    pub(super) fn capture_record_console(
        fixture: &Fixture,
        project: QueryProjectId,
        indexes: &[IndexId],
        command: &str,
        lane_name: &str,
        records_loaded: Option<usize>,
    ) -> Result<Value> {
        capture_record_console_pages(
            fixture,
            project,
            indexes,
            command,
            lane_name,
            records_loaded,
            false,
        )?
        .into_iter()
        .next()
        .context("console Records response missing")
    }

    #[cfg(all(windows, debug_assertions, feature = "test-i4-fixture"))]
    fn capture_record_console_pages(
        fixture: &Fixture,
        project: QueryProjectId,
        indexes: &[IndexId],
        command: &str,
        lane_name: &str,
        records_loaded: Option<usize>,
        continue_records: bool,
    ) -> Result<Vec<Value>> {
        use std::os::windows::process::CommandExt;
        let python =
            std::env::var_os("AIRK_TEST_UI_PYTHON").context("select Python with pywin32")?;
        let installation = fixture
            .isolated_i4
            .as_ref()
            .context("isolated record console fixture")?;
        let lane = installation.root.join(lane_name);
        let mut driver = fixture_child_command(python);
        driver
            .creation_flags(0x0800_0000)
            .args(["-B", "scripts/ui-review/search_parity.py"])
            .current_dir(Path::new(env!("CARGO_MANIFEST_DIR")).join("../.."))
            .arg(&installation.airkctl)
            .arg(&fixture.control)
            .arg(&fixture.registrations[0].root)
            .arg(command)
            .arg(&lane)
            .arg(project.to_string())
            .args(indexes.iter().map(ToString::to_string));
        if let Some(loaded) = records_loaded {
            driver.arg("--records-loaded").arg(loaded.to_string());
        }
        if continue_records {
            driver.arg("--continue-records");
        }
        let run = driver.output()?;
        ensure!(
            run.status.success(),
            "Console Records driver failed: {}",
            String::from_utf8_lossy(&run.stderr)
        );
        let mut pages = Vec::new();
        for line in fs::read_to_string(lane)?.lines() {
            let reply: Value = serde_json::from_str(line)?;
            if reply["structuredContent"]["schema"] == "airk.workbench.read-work-list/2" {
                let page = record_envelope(reply)?;
                ensure!(
                    page["structuredContent"]["result"]["disclosure"] == "full_text",
                    "expected the console's full-text Records reply"
                );
                pages.push(page);
            }
        }
        Ok(pages)
    }

    async fn cli_read(
        fixture: &Fixture,
        command: &[&str],
        index: &str,
        arguments: &Value,
    ) -> Result<Value> {
        let text = arguments.to_string();
        let mut invocation = command.to_vec();
        invocation.extend(["--index", index, "--output=json", "--args", &text]);
        let (code, stdout, stderr) = airkctl_full(fixture, &invocation).await?;
        ensure!(code == 0, "CLI {} refused: {stderr}", command.join(" "));
        body(&serde_json::from_str(&stdout)?)
    }

    #[tokio::test]
    async fn i3_and_open_find_code_keep_the_same_set_membership() -> Result<()> {
        use airk_core::{
            index_catalog::CatalogRevision,
            scoped_reads::{
                ScopeMemberObservation, ScopeMembershipObservation, ScopeObservation,
                SelectionOwnerKind,
            },
            workbench_scoring::{SEARCH_KEY, SEARCH_SCORING_META, SearchScoring},
        };

        let fixture = Fixture::with_agent_code(true, true)?;
        seed_retained_scoring(&fixture.control, &[SEARCH_KEY], true)?;
        let _service = fixture.start().await?;
        let index = fixture.indexes[2];
        let project = fixture.projects[2];
        // The fixture seeds this index's source and membership at revision one.
        let expected_members = [ScopeMemberObservation {
            index_id: index,
            memberships: vec![ScopeMembershipObservation {
                project_id: project,
                membership_revision: CatalogRevision::INITIAL,
            }],
            source_root_ids: vec![SourceRootId::from_identity(Incarnation::from_bytes(
                [52; 16],
            ))],
            source_revision: CatalogRevision::INITIAL,
            policy_epoch: 0,
            policy_digest: None,
        }];
        let set = project.to_string();
        let clock = pipe::clock(&fixture.control).await?;
        let mut mcp = McpSession::start_configured(&fixture, &set)?;
        let endpoint = mcp.transport.endpoint.clone();
        let arguments = json!({"query":"wb_probe","kind":"definition","response_mode":"full"});
        let (code, stdout, stderr) = airkctl_full(
            &fixture,
            &[
                "tools",
                "call",
                "airk_find_code",
                "--set",
                &set,
                "--args",
                &arguments.to_string(),
            ],
        )
        .await?;
        assert_eq!(code, 0, "{stderr}");
        let cli: Value = serde_json::from_str(&stdout)?;
        let public = mcp.call_mcp(2, "find_code", arguments.clone())?["result"].clone();
        let admin = browser(&fixture, &endpoint, project, "search.call", json!({
            "selection":{"namespace":clock.namespace, "expected_catalog_revision":clock.revision,
                "index_ids":[index],"project_ids":[project]},
            "method":{"tools_call":{"tool":"airk_find_code","arguments":arguments,
                "selection":"admin","response_mode":"full","usage_client":"unknown"}}
        })).await?;
        assert_eq!(admin["status"], "tool_result", "{admin}");
        assert_eq!(
            cli["structuredContent"]["read_scope"],
            json!({"source":"named","index_ids":[index]})
        );
        assert_eq!(
            public["structuredContent"]["read_scope"],
            json!({"source":"configured","name":set,"index_ids":[index]})
        );
        let mut expected = None;
        for (envelope, owner) in [
            (&admin["result"], SelectionOwnerKind::Admin),
            (&cli, SelectionOwnerKind::Agent),
            (&public, SelectionOwnerKind::Agent),
        ] {
            let mut normalized = current_envelope_copy(envelope, false)?;
            let body = &mut normalized["structuredContent"];
            assert_eq!(body["outcome"], "found", "{body}");
            assert_eq!(body["results"][0]["path"], "api/probe.rs");
            let scope: ScopeObservation =
                serde_json::from_value(body["scope_observation"].clone())?;
            scope.validate()?;
            assert_eq!(scope.selection.owner, owner);
            assert_eq!(scope.selection.catalog_revision, clock.revision);
            assert_eq!(scope.members, expected_members);
            body["scope_observation"]["selection"]["owner"] = json!("<delivery-owner>");
            body["scope_observation"]["selection"]["scope_identity"] = json!("<delivery-scope>");
            body["scope_observation"]["fingerprint"] = json!("<delivery-fingerprint>");
            body.as_object_mut()
                .context("native body")?
                .remove("read_scope");
            normalized["content"][0]["text"] = normalized["structuredContent"].clone();
            let scoring =
                SearchScoring::from_tool_result(envelope).context("missing scoring observation")?;
            let scoring_scope = match scoring {
                SearchScoring::Ordinary { scope, .. } | SearchScoring::Scored { scope, .. } => {
                    scope
                }
            };
            assert_eq!(scoring_scope, scope.selection);
            normalized["_meta"][SEARCH_SCORING_META]["scope"]["owner"] = json!("<delivery-owner>");
            normalized["_meta"][SEARCH_SCORING_META]["scope"]["scope_identity"] =
                json!("<delivery-scope>");
            if let Some(expected) = &expected {
                assert_eq!(&normalized, expected, "equal-input Find Code bodies differ");
            } else {
                expected = Some(normalized);
            }
        }
        fixture.assert_sources_unchanged()
    }

    #[tokio::test]
    async fn workbench_citation_keeps_the_native_dated_source_witness() -> Result<()> {
        use sha2::{Digest, Sha256};
        let fixture = Fixture::with_runtime_topology(true, 3, false, None, false, false, true)?;
        let _service = fixture.start().await?;
        let index = fixture.indexes[2];
        let index_name = index.to_string();
        let path = "api/probe.rs";
        let source = Path::new(&fixture.registrations[2].root).join(path);
        let saved = fs::read(&source)?;
        let hash = airk_core::identity::Sha256Digest::from_bytes(Sha256::digest(&saved).into())
            .to_string();
        let unwrap = |raw: &Value| -> Result<Value> {
            if raw["schema"] == "airk.combined-read/1" {
                member_body(raw, &raw["members"][0])
            } else {
                Ok(raw.clone())
            }
        };
        let original = workbench_cli(
            &fixture,
            Some(&index_name),
            "airk_file_info",
            &json!({"path":path}),
        )
        .await?;
        let info = unwrap(&original)?;
        let revision = info["read"]["publication"]["token"]
            .as_str()
            .context("native source publication")?;
        let source_binding = [path, "--index", &index_name, "--revision", revision];
        let mut argv = vec!["citation", "verify"];
        argv.extend(source_binding);
        argv.extend(["--known-hash", &hash, "--output=json"]);
        let (code, stdout, stderr) = airkctl_full(&fixture, &argv).await?;
        assert_eq!(code, 0, "{stderr}\n{stdout}");
        let verified = unwrap(&body(&serde_json::from_str(&stdout)?)?)?;
        assert_eq!(verified["content_hash"], hash);
        assert_eq!(verified["line_basis"], info["line_basis"]);
        assert_eq!(verified["source"], info["source"]);
        assert_eq!(verified["read"]["publication"], info["read"]["publication"]);
        assert_eq!(
            verified["source_verification"]["sources"][0]["state"],
            "matched"
        );

        let mut open = vec!["citation", "open"];
        open.extend(source_binding);
        open.extend([
            "--known-hash",
            &hash,
            "--output=json",
            "--start-line",
            "1",
            "--end-line",
            "1",
        ]);
        let (code, stdout, stderr) = airkctl_full(&fixture, &open).await?;
        assert_eq!(code, 0, "{stderr}\n{stdout}");
        let opened = unwrap(&body(&serde_json::from_str(&stdout)?)?)?;
        assert_eq!(opened["read"]["resolved_path"], path);
        assert_eq!(opened["hits"][0]["citation"]["start_line"], 1);
        assert_eq!(opened["hits"][0]["citation"]["content_hash"], hash);
        assert_eq!(
            opened["source_verification"]["sources"][0]["state"],
            "matched"
        );

        let other = "ff".repeat(32);
        let mut incorrectly_bound = vec!["citation", "verify"];
        incorrectly_bound.extend(source_binding);
        incorrectly_bound.extend(["--known-hash", &other, "--output=json"]);
        let (code, _, stderr) = airkctl_full(&fixture, &incorrectly_bound).await?;
        assert_ne!(code, 0);
        assert_eq!(
            serde_json::from_str::<Value>(&stderr)?["code"],
            "read_failed",
            "preserve the native known-hash refusal"
        );

        fs::write(&source, b"// Saved bytes changed after indexing.\n")?;
        let (code, stdout, stderr) = airkctl_full(&fixture, &argv).await?;
        assert_eq!(code, 0, "{stderr}\n{stdout}");
        let changed = unwrap(&body(&serde_json::from_str(&stdout)?)?)?;
        assert_eq!(
            changed["source_verification"]["sources"][0]["state"],
            "mismatch"
        );
        assert_eq!(
            changed["source_verification"]["sources"][0]["expected_hash"],
            hash
        );
        argv.push("--require-match");
        let (code, _, stderr) = airkctl_full(&fixture, &argv).await?;
        assert_ne!(code, 0);
        assert_eq!(
            serde_json::from_str::<Value>(&stderr)?["code"],
            "verification_required_unmet"
        );
        Ok(())
    }

    #[cfg(all(windows, debug_assertions, feature = "test-i4-fixture"))]
    #[test]
    fn isolated_i4_recipe_routes_compare_browser_editor_and_cli() -> Result<()> {
        let owner = source_fixture_owner()?;
        let mut i4 =
            common::i4_fixture::I4Fixture::prepare(owner.path(), &std::env::current_exe()?)?;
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
                agent_code: true,
                whole_first_project: true,
            },
        )?;
        let service = i4.start()?;
        let result = common::block_on(compare_recipe_routes(&fixture));
        let cleanup = service.shutdown();
        result.and(cleanup)
    }

    #[cfg(all(windows, debug_assertions, feature = "test-i4-fixture"))]
    async fn compare_recipe_routes(fixture: &Fixture) -> Result<()> {
        let index = fixture.indexes[2];
        let project = fixture.projects[2];
        let clock = pipe::clock(&fixture.control).await?;
        let selection = json!({"namespace":clock.namespace,"expected_catalog_revision":clock.revision,
            "index_ids":[index],"project_ids":[project]});
        let native = McpSession::start_scope(fixture, http::Scope::indexes([index]))?;
        let endpoint = native.transport.endpoint.clone();
        let mut editor = AgentParitySession::start(fixture)?;
        let request = json!({"schema":"airk.parse.request/1","mode":"prepare",
            "recipe":{"id":"airk.core/explain","parameters":{}}});
        let expected_scope = selection.to_string();
        let refused = editor.call(json!({"invoke":{"argv":["tools","call","airk_parse",
            "--require-window-scope",expected_scope,"--args",request.to_string(),"--output","json"],"deadline_ms":15000}}))?;
        ensure!(
            refused["error"]["code"] == "window_scope_not_granted" && refused["stdout"] == "",
            "unguided read did not refuse its missing WindowScope: {refused}"
        );
        let mut crossed = selection.clone();
        crossed["index_ids"] = json!([fixture.indexes[0]]);
        let refused = browser(fixture, &endpoint, project, "workbench.scope", crossed).await;
        ensure!(
            refused.is_err(),
            "the browser granted an index outside its Project"
        );
        let admin_grant = browser(
            fixture,
            &endpoint,
            project,
            "workbench.scope",
            selection.clone(),
        )
        .await?;
        assert_eq!(admin_grant["index_ids"], json!([index]));
        assert_eq!(admin_grant["project_ids"], json!([project]));
        let granted = editor.call(json!({"scope_select":{"selection":selection}}))?;
        assert_eq!(granted["status"], "scope", "{granted}");
        let mut stale = selection.clone();
        stale["expected_catalog_revision"] = json!(clock.revision.get() + 1);
        let refused = editor.call(json!({"invoke":{"argv":["tools","call","airk_parse",
            "--require-window-scope",stale.to_string(),"--args",request.to_string(),"--output","json"],"deadline_ms":15000}}))?;
        ensure!(
            refused["error"]["code"] == "window_scope_not_granted" && refused["stdout"] == "",
            "native recipe read accepted a different captured WindowScope: {refused}"
        );
        let scoped_editor = |editor: &mut AgentParitySession,
                             tool: &str,
                             args: &Value|
         -> Result<Value> {
            let result = editor.call(json!({"invoke":{"argv":["tools","call",tool,"--require-window-scope",expected_scope,
                "--args",args.to_string(),"--output","json"],"deadline_ms":15000}}))?;
            ensure!(result["exit_code"] == 0, "scoped editor {tool}: {result}");
            body(&serde_json::from_str(
                result["stdout"].as_str().context("scoped editor stdout")?,
            )?)
        };

        fn compare(label: &str, left: &Value, right: &Value) -> Result<()> {
            let left = parity_comparison_copy(left)?;
            let right = parity_comparison_copy(right)?;
            ensure!(
                first_difference(&left, &right, "").is_none(),
                "{label}: {:?}",
                first_difference(&left, &right, "")
            );
            Ok(())
        }

        let saved_query: Result<()> = async {
        let id = "71717171717171717171717171717171";
        let recipe = json!({"title":"Filtered local query","capture":"full_text",
            "inputs":{"query":"wb_probe","path_prefix":"api/","exclude_path_prefix":"api/generated/",
                "mode":"lexical","language":"rust","evidence_kind":"code","limit":7,"max_bytes":8127,"full_chunks":true}});
        let request = json!({"operation":"save_query","id":id,"recipe":recipe});
        let browser_receipt = browser(
            fixture,
            &endpoint,
            project,
            "workbench.record.recipe",
            json!({"selection":selection,"request":request}),
        )
        .await
        .context("save filtered query through Admin")?;
        let raw = common::ctl::Ctl::new()
            .arg("--service-runtime-dir")
            .arg(&fixture.control)
            .args(["records", "owner", "--output", "json"])
            .input(
                json!({"action":"recipe","scope":{"index_id":index,"roots":[]},"request":request})
                    .to_string(),
            )
            .output()?;
        ensure!(
            raw.status.success(),
            "{}",
            String::from_utf8_lossy(&raw.stderr)
        );
        ensure!(
            browser_receipt == serde_json::from_slice::<Value>(&raw.stdout)?
                && browser_receipt["status"] == "saved",
            "browser and CLI returned different save receipts"
        );
        let reference = json!({"class":"saved_query","id":id});
        let list = json!({"view":"list","project_id":project,"classes":["saved_query"]});
        let listed =
            browser_read(fixture, &endpoint, project, &selection, "read_work", &list).await?;
        assert_eq!(listed["result"]["disclosure"], "titles_only");
        assert_eq!(listed["result"]["records"][0]["ref"], reference);
        assert!(listed["result"]["records"][0]["record"]["full_text"].is_null());
        let mut project_list = list.clone();
        project_list["view"] = json!("project_list");
        let owner_list = scoped_editor(&mut editor, "read_work", &project_list)?;
        assert_eq!(owner_list["result"]["disclosure"], "full_text");
        assert_eq!(owner_list["result"]["records"][0]["ref"], reference);
        assert_eq!(
            owner_list["result"]["records"][0]["record"]["full_text"]["body"],
            json!({"class":"saved_query","recipe":recipe})
        );
        let (code, stdout, stderr) = airkctl_full(
            fixture,
            &[
                "records",
                "list",
                "--project",
                &project.to_string(),
                "--index",
                &index.to_string(),
                "--class",
                "saved-query",
                "--output",
                "json",
            ],
        )
        .await?;
        assert_eq!(code, 0, "{stderr}\\n{stdout}");
        assert_eq!(owner_list, body(&serde_json::from_str(&stdout)?)?);
        let saved = scoped_editor(
            &mut editor,
            "read_work",
            &json!({"ref":reference,"view":"detail"}),
        )?;
        let expanded = browser(
            fixture,
            &endpoint,
            project,
            "workbench.record.details",
            json!({"index_id":index,"ref":reference}),
        )
        .await?;
        ensure!(
            saved == expanded,
            "browser and editor returned different complete saved queries"
        );
        ensure!(
            saved["result"]["record"]["full_text"]["body"]
                == json!({"class":"saved_query","recipe":recipe}),
            "saved query lost arguments"
        );

        let review = browser(fixture, &endpoint, project, "workbench.record.recipe",
            json!({"selection":selection,"request":{"operation":"preview_removal","id":id,"class":"saved_query"}})).await?;
        let snapshot = &review["preview"]["snapshot"];
        ensure!(
            snapshot.is_string(),
            "removal preview returned no snapshot: {review}"
        );
        let exported = browser(fixture, &endpoint, project, "workbench.record.recipe",
            json!({"selection":selection,"request":{"operation":"export_record","id":id,"class":"saved_query","expected_snapshot":snapshot}})).await?;
        let bundle = exported["bundle"]
            .as_str()
            .context("recipe bundle missing")?;
        let class_export = browser(fixture, &endpoint, project, "workbench.record.recipe",
            json!({"selection":selection,"request":{"operation":"export_classes","classes":["saved_query"]}})).await?;
        assert_eq!(
            class_export["manifest"]["entries"],
            exported["manifest"]["entries"]
        );
        assert_eq!(class_export["manifest"]["classes"], json!(["saved_query"]));
        assert_eq!(class_export["capture_counts"]["full_text"], 1);
        assert_eq!(class_export["omissions"], json!([]));
        let destination = fixture.projects[0];
        let destination_index = fixture.indexes[1];
        let destination_scope = json!({"namespace":clock.namespace,"expected_catalog_revision":clock.revision,
            "index_ids":[destination_index],"project_ids":[destination]});
        for (code, bad) in [
            (
                "unsupported_bundle_version: airk.workbench.transfer/1 is unsupported; supported format: airk.workbench.transfer/3",
                json!({"schema":"airk.workbench.transfer/1"}).to_string(),
            ),
            ("bundle_limit", " ".repeat(60 * 1024 + 1)),
        ] {
            let refused = browser(fixture, &endpoint, destination, "workbench.record.recipe",
                json!({"selection":destination_scope,"request":{"operation":"preview_bundle","bundle":bad,"classes":["saved_query"]}})).await;
            let Err(refused) = refused else {
                anyhow::bail!("browser accepted invalid transfer; expected {code}");
            };
            ensure!(
                refused
                    .to_string()
                    .contains(&format!("\"code\":\"{code}\"")),
                "expected {code}, got {refused:#}"
            );
        }
        let incoming = browser(fixture, &endpoint, destination, "workbench.record.recipe",
            json!({"selection":destination_scope,"request":{"operation":"preview_bundle","bundle":bundle,"classes":["saved_query"]}})).await?;
        ensure!(
            incoming["plan"]["items"][0]["outcome"] == "imported",
            "bundle preview changed: {incoming}"
        );
        let accepted = browser(fixture, &endpoint, destination, "workbench.record.recipe",
            json!({"selection":destination_scope,"request":{"operation":"apply_bundle","bundle":bundle,"review":incoming["review"]}})).await?;
        ensure!(
            accepted["result"]["items"][0]["outcome"] == "imported",
            "bundle apply changed: {accepted}"
        );
        let duplicate = browser(fixture, &endpoint, destination, "workbench.record.recipe",
            json!({"selection":destination_scope,"request":{"operation":"preview_bundle","bundle":bundle,"classes":["saved_query"]}})).await?;
        assert_eq!(duplicate["plan"]["items"][0]["outcome"], "already_imported");
        let decoded_bundle: Value = serde_json::from_str(bundle)?;
        let args = &decoded_bundle["items"][0]["payload"]["body"]["recipe"]["inputs"];
        ensure!(
            args == &recipe["inputs"],
            "transfer lost exact search arguments"
        );
        let mut destination_read = browser_read(
            fixture,
            &endpoint,
            destination,
            &destination_scope,
            "airk_search",
            args,
        )
        .await?;
        ensure!(
            destination_read["execution"]["served_mode"] == "lexical"
                && destination_read["scope_observation"]["members"][0]["index_id"]
                    == json!(destination_index)
                && destination_read["publication"]["token"].is_string(),
            "imported search did not execute on the destination member: {destination_read}"
        );
        let mut regrouped = browser_read(
            fixture,
            &endpoint,
            destination,
            &destination_scope,
            "airk_search",
            &recipe["inputs"],
        )
        .await?;
        for response in [&mut destination_read, &mut regrouped] {
            use airk_core::scoped_reads::{ScopeObservation, SelectionOwnerKind};
            let observed: ScopeObservation =
                serde_json::from_value(response["scope_observation"].clone())?;
            observed.validate()?;
            assert_eq!(observed.selection.owner, SelectionOwnerKind::Admin);
            assert_eq!(observed.selection.catalog_revision, clock.revision);
            assert_eq!(observed.members.len(), 1);
            assert_eq!(observed.members[0].index_id, destination_index);
            assert_eq!(observed.members[0].memberships[0].project_id, destination);
            let verified: airk_core::verification::VerificationReceipt =
                serde_json::from_value(response["source_verification"].clone())?;
            ensure!(
                verified.selection_digest == airk_kernel::verification::selection_digest(response)?,
                "unbound destination verification"
            );
            // Each HTTP call issues independent delivery authority. Retain
            // the exact membership, roots, revisions and publication.
            response["scope_observation"]["fingerprint"] = json!("<admin-request>");
            response["scope_observation"]["selection"]["scope_identity"] = json!("<admin-request>");
            response["source_verification"]["selection_digest"] =
                json!(airk_kernel::verification::selection_digest(response)?);
        }
        compare(
            "imported and original search arguments",
            &destination_read,
            &regrouped,
        )?;
        let removed = browser(fixture, &endpoint, project, "workbench.record.recipe",
            json!({"selection":selection,"request":{"operation":"remove","id":id,"class":"saved_query","expected_snapshot":snapshot}})).await?;
        ensure!(
            removed["status"] == "removed",
            "source recipe was not removed"
        );

        eprintln!("native owner, browser and framed editor saved-query comparison completed");
        Ok(())
        }.await;
        if let Err(error) = &saved_query {
            eprintln!("saved query comparison failed: {error:#}");
        }
        use airk_core::scoped_reads::{ScopeObservation, SelectionOwnerKind};
        let window = fixture
            .window_for(&SessionScope {
                project_ids: vec![project],
                index_ids: Some(vec![index]),
            })
            .await?;

        let compare_plan = |raw: &Value, owner| -> Result<Value> {
            let admitted_index = |value: &mut Value| -> Result<()> {
                let Some(observation) = value.get_mut("scope_observation") else {
                    return Ok(());
                };
                let scope: ScopeObservation = serde_json::from_value(observation.clone())?;
                scope.validate()?;
                ensure!(
                    scope.selection.owner == owner
                        && scope.selection.catalog_revision == clock.revision
                        && scope.members.len() == 1
                        && scope.members[0].index_id == index
                        && scope.members[0].source_root_ids
                            == [SourceRootId::from_identity(Incarnation::from_bytes(
                                [52; 16]
                            ))]
                        && scope.members[0].memberships.len() == 1
                        && scope.members[0].memberships[0].project_id == project,
                    "guide observation crossed its admitted Project"
                );
                let authority = match owner {
                    SelectionOwnerKind::Admin => admin_grant["selection"]["scope_identity"].clone(),
                    SelectionOwnerKind::Window => json!(window.scope_identity),
                    _ => Value::Null,
                };
                ensure!(
                    observation["selection"]["scope_identity"] == authority,
                    "guide result did not match the live source grant"
                );
                observation["fingerprint"] = json!("<scoped-delivery>");
                observation["selection"]["scope_identity"] = json!("<scoped-delivery>");
                observation["selection"]["owner"] = json!("<scoped-delivery>");
                Ok(())
            };
            let mut body = workbench_comparison_copy(raw)
                .with_context(|| format!("complete native guide receipt for {owner:?}"))?;
            let raw_bytes = workbench_step_payload_bytes(raw)?;
            ensure!(
                raw["payload_bytes"] == json!(raw_bytes)
                    && raw["plan"]["budgets"]["max_bytes"]
                        .as_u64()
                        .is_some_and(|cap| raw_bytes as u64 <= cap),
                "native guide payload accounting changed"
            );
            admitted_index(&mut body)?;
            for step in body["steps"]
                .as_array_mut()
                .context("missing guide step receipts")?
            {
                if let Some(result) = step.get_mut("result") {
                    admitted_index(result)?;
                    if let Some(native) = result.get_mut("structuredContent") {
                        admitted_index(native)?;
                    }
                    if let Some(native) = result
                        .pointer_mut("/content/0/text")
                        .filter(|value| value.is_object())
                    {
                        admitted_index(native)?;
                    }
                }
            }
            // Length changes only with the independently validated native
            // observations above. Compare the normalized length as well.
            body["payload_bytes"] = json!(workbench_step_payload_bytes(&body)?);
            Ok(body)
        };
        let compare_guides = |guide: &str, browser: &Value, owner: &Value| -> Result<()> {
            let browser = compare_plan(browser, SelectionOwnerKind::Admin)?;
            let owner = compare_plan(owner, SelectionOwnerKind::Window)?;
            ensure!(
                browser == owner,
                "{guide}: {:?}",
                first_difference(&browser, &owner, "")
            );
            Ok(())
        };

        let mut explained = None;
        for (guide, parameters) in [
            (
                "airk.core/bug",
                json!({"query":"wb_probe","symbol":"wb_probe"}),
            ),
            (
                "airk.core/api",
                json!({"query":"probe","symbol":"wb_probe"}),
            ),
            ("airk.core/explain", json!({})),
        ] {
            let request = json!({"schema":"airk.parse.request/1","mode":"prepare","verification":"off",
                "recipe":{"id":guide,"parameters":parameters},"path_prefix":"api/"});
            let preview = browser_read(
                fixture,
                &endpoint,
                project,
                &selection,
                "airk_parse",
                &request,
            )
            .await?;
            ensure!(
                preview["status"] == "prepared",
                "{guide} preview: {preview}"
            );
            assert_eq!(preview["executed"], false);
            assert_eq!(preview["steps"], json!([]));
            assert!(preview["plan"]["publication"].is_string());
            assert_eq!(preview["plan"]["path_prefix"], "api/");
            let i2 = scoped_editor(&mut editor, "airk_parse", &request)?;
            compare_guides(guide, &preview, &i2)?;
            let prepare_args = request.to_string();
            let (code, stdout, stderr) = airkctl_routed(
                fixture,
                Some(&window),
                &[
                    "tools",
                    "call",
                    "airk_parse",
                    "--require-window-scope",
                    &expected_scope,
                    "--args",
                    &prepare_args,
                ],
            )
            .await?;
            assert_eq!(code, 0, "{stderr}\\n{stdout}");
            let cli_preview = body(&serde_json::from_str(&stdout)?)?;
            compare_guides(guide, &preview, &cli_preview)?;

            let execute = json!({"schema":"airk.parse.request/1","mode":"execute","plan":preview["plan"],
                "expected_digest":preview["plan"]["digest"]});
            let browser = browser_read(
                fixture,
                &endpoint,
                project,
                &selection,
                "airk_parse",
                &execute,
            )
            .await?;
            assert_eq!(browser["executed"], true, "{browser}");
            assert_eq!(browser["plan"], preview["plan"]);
            assert_eq!(browser["steps"][0]["tool"], "status");
            let i2 = scoped_editor(&mut editor, "airk_parse", &execute)?;
            compare_guides(guide, &browser, &i2)?;

            let text = execute.to_string();
            let (code, stdout, stderr) = airkctl_routed(
                fixture,
                Some(&window),
                &[
                    "tools",
                    "call",
                    "airk_parse",
                    "--require-window-scope",
                    &expected_scope,
                    "--args",
                    &text,
                ],
            )
            .await?;
            assert_eq!(code, 0, "{stderr}\n{stdout}");
            let cli = body(&serde_json::from_str(&stdout)?)?;
            compare_guides(guide, &browser, &cli)?;
            eprintln!(
                "complete {guide} preview and execution compared across browser, editor and CLI"
            );
            if guide == "airk.core/explain" {
                explained = Some((request, preview, execute, browser));
            }
        }

        let (request, preview, execute, receipt) = explained.context("Explain receipt missing")?;
        let pages = json!([
            {"request":request,"response":preview},
            {"request":execute,"response":receipt}
        ]);
        let argv = ["result", "export", "retained", "--output", "json"];
        for format in ["json", "markdown"] {
            let export = json!({"schema":"airk.workbench.export-request/1","kind":"evidence",
                "format":format,"selection":{"mode":"complete"},"pages":pages});
            let web = browser(
                fixture,
                &endpoint,
                project,
                "workbench.result.export",
                export.clone(),
            )
            .await?;
            let document = web["document"].as_str().context("guide export document")?;
            if format == "json" {
                let rendered: Value = serde_json::from_str(document)?;
                for offset in 0..2 {
                    assert_eq!(
                        rendered["pages"][offset]["request"],
                        pages[offset]["request"]
                    );
                    assert_eq!(
                        rendered["pages"][offset]["response"],
                        pages[offset]["response"]
                    );
                }
            }
            let input = export.to_string();
            let cli = common::ctl::Ctl::new()
                .args(argv)
                .input(input.as_bytes())
                .output()?;
            assert!(
                cli.status.success(),
                "{}",
                String::from_utf8_lossy(&cli.stderr)
            );
            assert_eq!(cli.stdout, document.as_bytes());
            let result =
                editor.call(json!({"invoke":{"argv":argv,"stdin":input,"deadline_ms":15000}}))?;
            assert_eq!(result["exit_code"], 0, "{result}");
            assert_eq!(result["stdout"], document);
        }

        let mut inputs = preview["plan"].as_object().context("Explain plan")?.clone();
        for nonportable in [
            "schema",
            "collection",
            "publication",
            "catalog",
            "digest",
            "query_scope",
            "scope_identity",
        ] {
            inputs.remove(nonportable);
        }
        let id = "72727272727272727272727272727272";
        let saved = browser(fixture, &endpoint, project, "workbench.record.recipe",
            json!({"selection":selection,"request":{"operation":"save_read_plan","id":id,
                "recipe":{"title":"Explain source fixture","capture":"full_text","inputs":inputs}}})).await?;
        assert_eq!(saved["status"], "saved", "{saved}");
        let details = browser(
            fixture,
            &endpoint,
            project,
            "workbench.record.details",
            json!({"index_id":index,"ref":{"class":"reusable_read_plan","id":id}}),
        )
        .await?;
        let saved_inputs = &details["result"]["record"]["full_text"]["body"]["recipe"]["inputs"];
        assert_eq!(saved_inputs, &Value::Object(inputs));

        #[cfg(feature = "local-inference")]
        {
            let path = Path::new(&fixture.registrations[2].root).join("api/probe.rs");
            let mut edited = fs::read(&path)?;
            edited.extend_from_slice(b"\n// New indexed publication for reusable guide.\n");
            fs::write(&path, edited)?;
            fixture_pause(fixture, 2, false).await?;
            fixture_job(fixture, 2, airk_core::service::JobKind::Index).await?;
            fixture_pause(fixture, 2, true).await?;
            let latest = pipe::clock(&fixture.control).await?;
            let refreshed = json!({"namespace":latest.namespace,"expected_catalog_revision":latest.revision,
                "index_ids":[index],"project_ids":[project]});
            let old = browser_read(
                fixture,
                &endpoint,
                project,
                &refreshed,
                "airk_parse",
                &execute,
            )
            .await?;
            assert_eq!(old["status"], "publication_changed", "{old}");
            assert_eq!(old["executed"], false);
            let mut plan = saved_inputs
                .as_object()
                .context("saved portable inputs")?
                .clone();
            plan.insert("schema".into(), json!("airk.parse.plan/1"));
            let reprepare = json!({"schema":"airk.parse.request/1","mode":"prepare","plan":plan});
            let prepared = browser_read(
                fixture,
                &endpoint,
                project,
                &refreshed,
                "airk_parse",
                &reprepare,
            )
            .await?;
            assert_eq!(prepared["status"], "prepared", "{prepared}");
            assert_ne!(
                prepared["plan"]["publication"],
                preview["plan"]["publication"]
            );
            assert_eq!(prepared["plan"]["steps"], saved_inputs["steps"]);
            assert_eq!(prepared["plan"]["budgets"], saved_inputs["budgets"]);
            let execute_new = json!({"schema":"airk.parse.request/1","mode":"execute",
                "plan":prepared["plan"],"expected_digest":prepared["plan"]["digest"]});
            let replay = browser_read(
                fixture,
                &endpoint,
                project,
                &refreshed,
                "airk_parse",
                &execute_new,
            )
            .await?;
            assert_eq!(replay["executed"], true, "{replay}");
            assert_eq!(
                replay["plan"]["publication"],
                prepared["plan"]["publication"]
            );
            eprintln!("portable plan re-prepared and executed after fixture publication changed");
        }
        saved_query
    }

    #[tokio::test]
    async fn retained_exports_match_browser_editor_cli_bytes() -> Result<()> {
        let fixture = Fixture::with_runtime_topology(true, 3, false, None, false, false, true)?;
        let _service = fixture.start().await?;
        let index = fixture.indexes[2];
        let project = fixture.projects[2];
        let clock = pipe::clock(&fixture.control).await?;
        let selection = json!({"namespace":clock.namespace,"expected_catalog_revision":clock.revision,
            "index_ids":[index],"project_ids":[project]});
        let native = McpSession::start_scope(&fixture, http::Scope::indexes([index]))?;
        let endpoint = native.transport.endpoint.clone();
        let mut editor = AgentParitySession::start(&fixture)?;
        let namespace = clock.namespace;
        let cursor = json!({"namespace":namespace,"revision":clock.revision,"after":"first"});
        let catalog = |after: &Value, expected: Value, rows: Value, next: Value| {
            json!({
              "request":{"catalog_page":{"request":{"kind":"indexes","index_id":null,"project_id":null,
                "after":after,"expected_catalog_revision":expected}}},
              "response":{"status":"catalog_page","page":{"namespace":namespace,"revision":clock.revision,
                  "items":rows,"continuation":next}}
            })
        };
        let catalog_pages = [
            catalog(
                &Value::Null,
                Value::Null,
                json!([{"kind":"index","value":{"id":"first","name":"Primary"}}]),
                cursor.clone(),
            ),
            catalog(
                &cursor,
                json!(clock.revision),
                json!([{"kind":"index","value":{"id":"second","name":"Secondary"}}]),
                Value::Null,
            ),
        ];
        let mut evidence = Vec::new();
        for name in ["wb_probe", "wb_trace_entry"] {
            let input = json!({"query":name,"kind":"definition","limit":4,
                "project_ids":[project],"index_ids":[index]});
            let request = json!({"selection":selection,"method":{"tools_call":{
                "tool":"find_code","arguments":input,"selection":"admin",
                "response_mode":"full","usage_client":"unknown"
            }}});
            let response =
                browser(&fixture, &endpoint, project, "search.call", request.clone()).await?;
            assert_eq!(response["status"], "tool_result", "{response}");
            evidence.push(json!({"request":request,"response":response}));
        }
        evidence.push(
            json!({"request":{"tool":"find_code","arguments":{"cursor":"retained-cursor"}},
            "response":{"status":"failure","code":"stale_continuation","retryable":false}}),
        );

        let records = bind(&fixture.control)?;
        let id: WorkbenchId = "64646464646464646464646464646464".parse()?;
        assert!(matches!(
            records.save_record(
                &RecordScope::new(index, []),
                RecordDraft {
                    id,
                    index_id: index,
                    body: RecordBody::Decision {
                        text: "Retained export decision".into(),
                        decided_by: "Fixture owner".into(),
                        authority: Authority::Unverified,
                        scope: "Smoke fixture".into(),
                        corrects: None,
                        references: vec![]
                    },
                }
            )?,
            WriteResult::Accepted(_)
        ));
        let input = json!({"index_id":index,"ref":{"class":"decision","id":id}});
        let record = browser(
            &fixture,
            &endpoint,
            project,
            "workbench.record.details",
            input.clone(),
        )
        .await?;
        let record_pages = [json!({"request":input,"response":record})];

        let argv = ["result", "export", "retained", "--output=json"];
        for (kind, pages, filter) in [
            ("catalog", catalog_pages.as_slice(), "primary"),
            ("evidence", evidence.as_slice(), "probe"),
            ("records", record_pages.as_slice(), "decision"),
        ] {
            let mut request = json!({"schema":"airk.workbench.export-request/1","kind":kind,"format":"json",
                "selection":{"mode":"complete"},"pages":pages});
            let export_space = (kind != "catalog").then_some(project);
            let complete = browser_call(
                &fixture,
                &endpoint,
                export_space,
                "workbench.result.export",
                request.clone(),
            )
            .await?;
            let document: Value =
                serde_json::from_str(complete["document"].as_str().context("complete document")?)?;
            let row = document["pages"][0]["rows"][0]["id"]
                .as_str()
                .context("first retained export row")?;
            for how in [
                json!({"mode":"complete"}),
                json!({"mode":"subset","rows":[row],"filter":filter}),
            ] {
                request["selection"] = how;
                for format in ["json", "markdown"] {
                    request["format"] = json!(format);
                    let browser = browser_call(
                        &fixture,
                        &endpoint,
                        export_space,
                        "workbench.result.export",
                        if kind == "catalog" {
                            let mut wrapped = request.clone();
                            for page in wrapped["pages"].as_array_mut().context("catalog pages")? {
                                let result = page["response"].take();
                                page["response"] = json!({"kind":"ok","status":200,"envelope":{
                                    "schema":"airk-admin/1","operation":"catalog.page","ok":true,
                                    "result":result
                                }});
                            }
                            wrapped
                        } else {
                            request.clone()
                        },
                    )
                    .await?;
                    let rendered = browser["document"]
                        .as_str()
                        .context("rendered export document")?;
                    let json = request.to_string();
                    let cli = Ctl::new().args(argv).input(json.as_bytes()).output()?;
                    assert!(
                        cli.status.success(),
                        "{}",
                        String::from_utf8_lossy(&cli.stderr)
                    );
                    let invoked = editor
                        .call(json!({"invoke":{"argv":argv,"stdin":json,"deadline_ms":15000}}))?;
                    assert_eq!(invoked["exit_code"], 0, "{invoked}");
                    assert_eq!(cli.stdout, rendered.as_bytes());
                    assert_eq!(
                        invoked["stdout"]
                            .as_str()
                            .context("editor export stdout")?
                            .as_bytes(),
                        rendered.as_bytes()
                    );
                    if format == "json" {
                        let projection: Value = serde_json::from_str(rendered)?;
                        if kind == "catalog" {
                            assert_eq!(projection["complete"], true);
                            assert!(projection["continuation"].is_null());
                            if request["selection"]["mode"] == "subset" {
                                assert_eq!(projection["loaded_rows"], 2);
                                assert_eq!(projection["omitted_rows"], 1);
                            }
                        } else if kind == "evidence" && request["selection"]["mode"] == "subset" {
                            assert!(
                                projection["pages"][0]["rows"][0]["origin"]["publication"]["token"]
                                    .is_string(),
                                "missing retained publication for the selected evidence row: {}",
                                projection["pages"][0]
                            );
                            assert_eq!(
                                projection["pages"][2]["observations"]["refusal"]["code"],
                                "stale_continuation"
                            );
                        }
                    }
                }
            }
        }
        Ok(())
    }

    #[tokio::test]
    async fn full_find_code_preserves_scoring_and_results_through_cli_i3_and_mcp() -> Result<()> {
        use airk_core::{
            scoped_reads::{ScopeObservation, SelectionOwnerKind},
            workbench_scoring::{ReadRefusal, SEARCH_KEY, SearchScoring},
        };

        let fixture = Fixture::with_agent_code(true, true)?;
        seed_retained_scoring(&fixture.control, &[SEARCH_KEY], true)?;
        let _service = fixture.start().await?;
        let index = fixture.indexes[2];
        let project = fixture.projects[2];
        let project_id = project.to_string();
        let clock = pipe::clock(&fixture.control).await?;
        let mut mcp = McpSession::start_scope(&fixture, http::Scope::none())?;
        let endpoint = mcp.transport.endpoint.clone();
        let input = json!({"query":"wb_probe","kind":"definition","response_mode":"full"});

        let cli = || async {
            let args = input.to_string();
            let (code, stdout, stderr) = airkctl_full(
                &fixture,
                &[
                    "tools",
                    "call",
                    "airk_find_code",
                    "--set",
                    &project_id,
                    "--args",
                    &args,
                ],
            )
            .await?;
            ensure!(code == 0, "{stderr}");
            Ok::<Value, anyhow::Error>(serde_json::from_str(&stdout)?)
        };
        let admin = || async {
            let response = browser(
                &fixture,
                &endpoint,
                project,
                "search.call",
                json!({
                    "selection":{"namespace":clock.namespace,
                        "expected_catalog_revision":clock.revision,"index_ids":[index],
                        "project_ids":[project]},
                    "method":{"tools_call":{"tool":"airk_find_code","arguments":input,
                        "selection":"admin","response_mode":"full","usage_client":"unknown"}}
                }),
            )
            .await?;
            assert_eq!(response["status"], "tool_result", "{response}");
            Ok::<Value, anyhow::Error>(response["result"].clone())
        };
        let mcp_args = json!({"query":"wb_probe","kind":"definition","response_mode":"full",
            "index_set_ids":[project]});
        let settings_digest = || async {
            let response = crate::common::registry::request(
                &fixture.control,
                ControlMethod::AgentSettings {
                    section: String::new(),
                },
            )
            .await?;
            match response {
                ControlResponse::AgentSettings { document } => Ok(document.digest),
                _ => anyhow::bail!("fixture agent settings unavailable"),
            }
        };
        let scored_digest = settings_digest().await?;
        let mut expected_session = AgentParitySession::with_full_responses(&fixture, true)?;
        let grant = expected_session.call(json!({"scope_select":{"selection":{
            "namespace":clock.namespace,"expected_catalog_revision":clock.revision,
            "index_ids":[index],"project_ids":[project]
        }}}))?;
        assert_eq!(grant["status"], "scope", "{grant}");
        let expected = workbench_session(&mut expected_session, "airk_find_code", &input)?;
        let cli_full = cli().await?;
        let admin_full = admin().await?;
        let mcp_full = mcp.call(2, "find_code", mcp_args.clone())?["result"].clone();
        for (envelope, owner) in [
            (&cli_full, SelectionOwnerKind::Agent),
            (&mcp_full, SelectionOwnerKind::Agent),
            (&admin_full, SelectionOwnerKind::Admin),
        ] {
            let payload = body(envelope)?;
            assert_eq!(payload["outcome"], "found");
            assert_eq!(payload["results"][0]["path"], "api/probe.rs");
            assert_eq!(payload["results"][0]["name"], "wb_probe");
            assert_eq!(payload["results"][0]["kind"], "definition");
            let scope: ScopeObservation =
                serde_json::from_value(payload["scope_observation"].clone())?;
            scope.validate()?;
            assert_eq!(scope.selection.owner, owner);
            assert_eq!(scope.selection.catalog_revision, clock.revision);
            assert_eq!(scope.members.len(), 1);
            assert_eq!(scope.members[0].index_id, index);
            if owner == SelectionOwnerKind::Admin {
                assert_eq!(scope.members[0].memberships.len(), 1);
                assert_eq!(scope.members[0].memberships[0].project_id, project);
            } else {
                assert_eq!(
                    payload["read_scope"],
                    json!({"source":"named","index_ids":[index]})
                );
            }
            let scoring = SearchScoring::from_tool_result(envelope);
            let binding = match scoring {
                Some(SearchScoring::Scored { scope, .. }) if cfg!(feature = "local-inference") => {
                    scope
                }
                Some(SearchScoring::Ordinary {
                    reason: ReadRefusal::Unsupported,
                    scope,
                }) if !cfg!(feature = "local-inference") => scope,
                other => anyhow::bail!("unexpected scorer outcome: {other:?}"),
            };
            assert_eq!(binding, scope.selection);
        }
        assert_eq!(
            current_envelope_copy(&cli_full, false)?,
            current_envelope_copy(&mcp_full, false)?
        );
        let mut admin_body = current_body_copy(&body(&admin_full)?, false)?;
        let mut expected_body = current_body_copy(&expected, false)?;
        for (payload, owner) in [(&mut admin_body, "admin"), (&mut expected_body, "window")] {
            let observation = &mut payload["scope_observation"];
            assert_eq!(observation["selection"]["owner"].take(), owner);
            assert_eq!(
                observation["selection"]["scope_identity"],
                grant["scope_identity"]
            );
            let _: Sha256Digest = serde_json::from_value(observation["fingerprint"].take())?;
        }
        assert_eq!(admin_body, expected_body);

        set_agent_tool(&fixture.control, SEARCH_KEY, false).await?;
        let ordinary_digest = settings_digest().await?;
        assert_ne!(scored_digest, ordinary_digest);
        let cli_ordinary = cli().await?;
        let admin_ordinary = admin().await?;
        let mcp_ordinary = mcp.call(3, "find_code", mcp_args)?["result"].clone();
        assert_eq!(
            current_envelope_copy(&cli_ordinary, false)?,
            current_envelope_copy(&mcp_ordinary, false)?
        );
        for (full, ordinary, new_grant) in [
            (&cli_full, &cli_ordinary, false),
            (&mcp_full, &mcp_ordinary, false),
            (&admin_full, &admin_ordinary, true),
        ] {
            assert!(SearchScoring::from_tool_result(ordinary).is_none());
            let mut scored_body = current_body_copy(&body(full)?, false)?;
            let mut ordinary_body = current_body_copy(&body(ordinary)?, false)?;
            // The settings owner supplies each digest before its reads run.
            assert_eq!(scored_body["settings"]["digest"].take(), scored_digest);
            assert_eq!(ordinary_body["settings"]["digest"].take(), ordinary_digest);
            if new_grant {
                // The I3 bookmark grants each HTTP call a new nonce. Its
                // fingerprint includes that nonce; keep the scope selection
                // identity, memberships and all native evidence literal.
                for payload in [&mut scored_body, &mut ordinary_body] {
                    let fingerprint = &mut payload["scope_observation"]["fingerprint"];
                    let _: Sha256Digest = serde_json::from_value(fingerprint.take())?;
                }
            }
            assert_eq!(scored_body, ordinary_body);
        }
        fixture.assert_sources_unchanged()
    }

    #[cfg(not(feature = "local-inference"))]
    #[tokio::test]
    async fn workbench_search_scoring_fallback_keeps_the_browser_project_scope() -> Result<()> {
        use airk_core::{
            scoped_reads::{ScopeObservation, SelectionOwnerKind},
            workbench_scoring::{ReadRefusal, SEARCH_KEY, SearchScoring},
        };

        let fixture = Fixture::with_agent_code(true, true)?;
        seed_retained_scoring(&fixture.control, &[SEARCH_KEY], true)?;
        let _service = fixture.start().await?;
        let project = fixture.projects[2];
        let index = fixture.indexes[2];
        let clock = pipe::clock(&fixture.control).await?;
        let endpoint = McpSession::start_scope(&fixture, http::Scope::indexes([index]))?;
        let read = || async {
            let packet = browser(
                &fixture,
                &endpoint.transport.endpoint,
                project,
                "search.call",
                json!({
                    "selection": {"namespace":clock.namespace, "expected_catalog_revision":clock.revision,
                        "index_ids":[index], "project_ids":[project]},
                    "method":{"tools_call":{"tool":"airk_search", "response_mode":"full", "selection":"admin",
                        "usage_client":"unknown", "arguments":{"query":"wb_probe", "mode":"lexical",
                            "index_ids":[index], "project_ids":[project]}}}
                }),
            )
            .await?;
            assert_eq!(packet["status"], "tool_result", "{packet}");
            let envelope = &packet["result"];
            let ordinary = body(envelope)?;
            assert_eq!(
                ordinary["selection"]["index_ids"],
                json!([index]),
                "{ordinary}"
            );
            assert_eq!(ordinary["selection"]["project_ids"], json!([project]));
            assert!(
                ordinary["ranking"]
                    .as_array()
                    .is_some_and(|rows| !rows.is_empty())
            );
            Ok::<_, anyhow::Error>((ordinary, SearchScoring::from_tool_result(envelope)))
        };
        let (fallback, scoring) = read().await?;
        let Some(SearchScoring::Ordinary {
            reason: ReadRefusal::Unsupported,
            scope,
        }) = scoring
        else {
            panic!("unexpected scoring annotation: {scoring:?}");
        };
        assert_eq!(scope.owner, SelectionOwnerKind::Admin);
        assert_eq!(scope.catalog_revision, clock.revision);
        assert_eq!(
            serde_json::to_value(scope)?,
            fallback["selection"]["selection"]
        );
        set_agent_tool(&fixture.control, SEARCH_KEY, false).await?;
        let (ordinary, scoring) = read().await?;
        assert!(scoring.is_none());
        for packet in [&ordinary, &fallback] {
            let observation: ScopeObservation = serde_json::from_value(
                packet["members"][0]["result"]["scope_observation"].clone(),
            )?;
            observation.validate()?;
            assert_eq!(
                serde_json::to_value(observation.selection)?,
                packet["selection"]["selection"]
            );
            assert_eq!(observation.members.len(), 1);
            assert_eq!(observation.members[0].index_id, index);
            assert!(!observation.members[0].source_root_ids.is_empty());
            assert!(
                observation.members[0]
                    .memberships
                    .iter()
                    .any(|member| member.project_id == project)
            );
            assert_eq!(
                packet["publication_vector"]["authority"],
                packet["delivery_observation"]["receipt"]["scope_identity"]
            );
        }
        // The bookmark admits each request independently. First authenticate
        // both complete native packets. On comparison copies normalize the
        // per-read authority digests and keep roots and evidence literal.
        let mut earlier = parity_comparison_copy(&ordinary)?;
        let mut later = parity_comparison_copy(&fallback)?;
        for packet in [&mut earlier, &mut later] {
            for pointer in [
                "/members/0/result/scope_observation/fingerprint",
                "/members/0/result/source_verification/scope_digest",
                "/members/0/result/source_verification/selection_digest",
                "/publication_vector/authority",
            ] {
                let value = packet
                    .pointer_mut(pointer)
                    .context("fresh bookmark authority digest absent")?;
                let _: Sha256Digest = serde_json::from_value(value.take())?;
            }
        }
        if let Some(difference) = first_difference(&earlier, &later, "") {
            anyhow::bail!("browser Search without local inference: {difference}");
        }
        fixture.assert_sources_unchanged()
    }

    #[tokio::test]
    async fn workbench_surface_closure_compares_cli_editor_browser_and_mcp() -> Result<()> {
        let fixture = Fixture::with_runtime_topology(true, 3, false, None, false, false, true)?;
        let _service = fixture.start().await?;
        set_agent_tool(&fixture.control, "tools.related.enabled", true).await?;
        let project = fixture.projects[2];
        let index = fixture.indexes[2];
        let index_name = index.to_string();
        let project_id = project.to_string();
        let clock = pipe::clock(&fixture.control).await?;
        let selection = json!({"namespace":clock.namespace,"expected_catalog_revision":clock.revision,
        "index_ids":[index],"project_ids":[project]});
        let mut editor = AgentParitySession::start(&fixture)?;
        let scope = editor.call(json!({"scope_select":{"selection":selection}}))?;
        assert_eq!(scope["status"], "scope", "{scope}");

        let mut mcp = McpSession::start_scope(&fixture, http::Scope::indexes([index]))?;
        let endpoint = mcp.transport.endpoint.clone();
        let mut advertised = listed_tools(&mcp.request(2, "tools/list", json!({}))?)?;
        advertised.sort_unstable();
        assert_eq!(
            advertised,
            [
                "airk_help",
                "find_code",
                "read_document",
                "read_work",
                "related_code",
                "trail_query"
            ]
        );

        let browser_project =
            browser(&fixture, &endpoint, project, "project.describe", json!({})).await?;
        assert_eq!(browser_project["project_id"], json!(project));
        assert_eq!(browser_project["members"][0]["index_id"], json!(index));
        for output in ["json", "text"] {
            let (code, stdout, stderr) =
                airkctl_full(&fixture, &["project", &project_id, "--output", output]).await?;
            assert_eq!(code, 0, "{stderr}");
            assert_eq!(serde_json::from_str::<Value>(&stdout)?, browser_project);
        }
        let missing =
            QueryProjectId::from_identity(Incarnation::from_bytes([0xfa; 16])).to_string();
        let (code, stdout, stderr) =
            airkctl_full(&fixture, &["project", &missing, "--output=json"]).await?;
        assert_ne!(code, 0);
        assert!(stdout.is_empty());
        assert_eq!(
            serde_json::from_str::<Value>(&stderr)?["code"],
            "workbench_project_not_found"
        );

        let owner = bind(&fixture.control)?;
        let admitted = RecordScope::new(index, []);
        let record: WorkbenchId = "50505050505050505050505050505050".parse()?;
        assert!(matches!(
            owner.save_record(
                &admitted,
                RecordDraft {
                    id: record,
                    index_id: index,
                    body: RecordBody::Decision {
                        text: "Surface closure synthetic decision".into(),
                        decided_by: "Fixture owner".into(),
                        authority: Authority::Unverified,
                        scope: "Isolated release project".into(),
                        corrects: None,
                        references: vec![],
                    },
                }
            )?,
            WriteResult::Accepted(_)
        ));
        let reference = json!({"class":"decision","id":record});
        let detail = json!({"ref":reference,"view":"detail"});
        let published = browser(
            &fixture,
            &endpoint,
            project,
            "workbench.record.details",
            json!({"index_id":index,"ref":reference}),
        )
        .await?;
        let editor_record = workbench_session(&mut editor, "read_work", &detail)?;
        let cli_record = cli_read(&fixture, &["records", "read"], &index_name, &detail).await?;
        assert_eq!(published, editor_record);
        assert_eq!(editor_record, cli_record);
        assert_eq!(
            cli_record["result"]["record"]["full_text"]["body"]["text"],
            "Surface closure synthetic decision"
        );

        let mut event = TrailEvent::decode(
            include_str!("../../airk-core/tests/fixtures/workbench_records/trail-event-v1.jsonl")
                .lines()
                .next()
                .context("independent trail fixture")?
                .as_bytes(),
        )?
        .draft();
        event.index_id = index;
        let trail = json!({"session":event.session_id});
        assert!(matches!(
            owner.append(&admitted, event)?,
            WriteResult::Accepted(_)
        ));
        let browser_trail = browser_read(
            &fixture,
            &endpoint,
            project,
            &selection,
            "trail_query",
            &trail,
        )
        .await?;
        let editor_trail = workbench_session(&mut editor, "trail_query", &trail)?;
        let cli_trail = cli_read(&fixture, &["trail"], &index_name, &trail).await?;
        assert_eq!(browser_trail, cli_trail);
        assert_eq!(editor_trail, cli_trail);
        assert_eq!(cli_trail["result"]["events"].as_array().unwrap().len(), 1);

        for (id, advertised, native, input) in [
            (
                10,
                "find_code",
                "airk_find_code",
                json!({"query":"wb_probe","kind":"definition"}),
            ),
            (
                20,
                "related_code",
                "airk_related_code",
                json!({"target":"wb_probe"}),
            ),
            (30, "trail_query", "airk_trail_query", trail),
            (40, "read_work", "airk_read_work", detail),
        ] {
            let public = workbench_mcp(&mut mcp, id, advertised, &input)?;
            let refused = mcp.call_mcp(id + 1, native, input.clone())?;
            assert_eq!(
                refused["result"]["structuredContent"]["error"]["code"], "UNKNOWN_TOOL",
                "{native}: {refused}"
            );
            if let Some(command) = match advertised {
                "find_code" => Some("find"),
                "related_code" => Some("related"),
                _ => None,
            } {
                use airk_core::scoped_reads::{ScopeObservation, SelectionOwnerKind};

                let mut web =
                    browser_read(&fixture, &endpoint, project, &selection, native, &input).await?;
                let mut selected = workbench_session(&mut editor, native, &input)?;
                // Admin and Window admit this Project under different owners.
                // Check the typed observations before normalizing their
                // identities. Keep every membership and root in the comparison.
                for (value, kind) in [
                    (&mut web, SelectionOwnerKind::Admin),
                    (&mut selected, SelectionOwnerKind::Window),
                ] {
                    let scope: ScopeObservation =
                        serde_json::from_value(value["scope_observation"].clone())?;
                    scope.validate()?;
                    assert_eq!(scope.selection.owner, kind);
                    assert_eq!(scope.selection.catalog_revision, clock.revision);
                    assert_eq!(scope.members.len(), 1);
                    assert_eq!(scope.members[0].index_id, index);
                    assert_eq!(scope.members[0].memberships[0].project_id, project);
                    value["scope_observation"]["fingerprint"] = json!("<owner-scope>");
                    value["scope_observation"]["selection"]["owner"] = json!("<owner-scope>");
                    value["scope_observation"]["selection"]["scope_identity"] =
                        json!("<owner-scope>");
                }
                assert_parity(&format!("{native} browser/editor"), &web, &selected)?;

                // The named CLI index and the tokenless MCP header both use
                // the open selection. Its scope receipt compares literally.
                let cli = cli_read(&fixture, &[command], &index_name, &input).await?;
                assert_parity(&format!("{native} CLI/MCP"), &cli, &public)?;
            }
            if advertised == "read_work" {
                assert!(public["result"]["record"]["full_text"].is_null());
                assert!(
                    !public
                        .to_string()
                        .contains("Surface closure synthetic decision")
                );
            }
        }
        let help = json!({"topic":"workbench-feedback"});
        let guide = workbench_mcp(&mut mcp, 50, "airk_help", &help)?;
        assert_eq!(guide["topic"], "workbench-feedback");
        assert_eq!(
            guide,
            workbench_cli(&fixture, None, "airk_help", &help).await?
        );
        let unadvertised =
            mcp.request(51, "tools/call", json!({"name":"help","arguments":help}))?;
        assert_eq!(
            unadvertised["result"]["structuredContent"]["error"]["code"],
            "UNKNOWN_TOOL"
        );
        Ok(())
    }
}
