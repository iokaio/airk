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

#[path = "combined_reads/retention.rs"]
mod retention;

mod combined_reads {
    #[cfg(all(windows, debug_assertions, feature = "test-i4-fixture"))]
    mod console_projects;
    #[cfg(all(windows, debug_assertions, feature = "test-i4-fixture"))]
    pub(super) mod evidence_delivery;
    #[cfg(all(windows, debug_assertions, feature = "test-i4-fixture"))]
    mod evidence_overview;
    #[cfg(all(windows, debug_assertions, feature = "test-i4-fixture"))]
    mod evidence_scenarios;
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
    #[cfg(all(windows, debug_assertions, feature = "test-i4-fixture"))]
    mod workspace_scope;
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
    session_lease: std::sync::Mutex<Option<(SessionScope, pipe::Window)>>,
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

/// Run the search step of each role with the committed fictional inputs.
/// Dispositions, claims, and saved-record reads have separate owners.
#[tokio::test]
async fn workbench_role_fixture_searches_return_their_native_evidence() -> Result<()> {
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
        let mut mcp = McpSession::start_scope(&fixture, http::Scope::indexes(indexes))?;
        let native = body(&mcp.pipe(&fixture, "airk_search", &args).await?)?;
        ensure!(
            native.to_string().contains(expected),
            "{role} search missing {expected}: {native}"
        );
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
async fn native_refusals_and_help_continuations_are_preserved() -> Result<()> {
    let fixture = Fixture::with_indexes(false, 3)?;
    let _service = fixture.start().await?;
    set_agent_tool(&fixture.control, "tools.related.enabled", true).await?;
    let indexes = [fixture.indexes[0], fixture.indexes[2]];
    let mut mcp = McpSession::start_scope(&fixture, http::Scope::indexes(indexes))?;
    for (id, native, public, args, code) in [
        (
            11,
            "airk_search",
            None,
            json!({"query":"boundaryneedle","limit":0}),
            "invalid_native_arguments",
        ),
        (
            12,
            "airk_find_code",
            Some("find_code"),
            json!({"query":"   ","kind":"definition"}),
            "invalid_arguments",
        ),
        (
            13,
            "airk_related_code",
            Some("related_code"),
            json!({"target":"   ","purpose":"trace"}),
            "invalid_native_arguments",
        ),
    ] {
        let refused = mcp.pipe(&fixture, native, &args).await?;
        assert_eq!(refused["isError"], true, "{native}: {refused}");
        let refused =
            body(&refused).with_context(|| format!("{native} refusal envelope: {refused}"))?;
        assert_eq!(refused["error"]["code"], code, "{native}: {refused}");
        assert_eq!(refused["error"]["retryable"], false, "{native}: {refused}");
        assert_ne!(refused["error"]["query_submitted"], true, "{refused}");
        if let Some(public) = public {
            http::assert_open_read_refused(&mcp.call_mcp(id, public, args)?)?;
        }
    }

    // Help on an offered tool takes several pages at the smallest budget. The
    // pages join into the definition that the endpoint offers.
    // The native Help read names no selection: Help needs no folder, and an open
    // selection without one is refused.
    let help = async |args: &Value| {
        read_envelope(
            &fixture,
            airk_core::service::ToolSelection::Unselected,
            "airk_help",
            args,
        )
        .await
    };
    let mut help_mcp = McpSession::start_scope(&fixture, http::Scope::none())?;
    let catalog = help_mcp.request(19, "tools/list", json!({}))?;
    let offered = catalog["result"]["tools"]
        .as_array()
        .and_then(|tools| tools.iter().find(|tool| tool["name"] == "read_work"))
        .context("read_work is not offered")?;
    let (mut start_line, mut pages) = (1, Vec::new());
    loop {
        ensure!(pages.len() < 32, "the Help pages do not end");
        let args = json!({"tool":"read_work","max_bytes":4096,"start_line":start_line});
        let local = help(&args).await?;
        assert_ne!(local["isError"], true, "{local}");
        let local = body(&local)?;
        let remote = help_mcp.call_mcp(20 + pages.len() as u64, "airk_help", args)?;
        assert_ne!(remote["result"]["isError"], true, "{remote}");
        assert_parity("MCP release Help", &body(&remote["result"])?, &local)?;
        assert_eq!(local["start_line"], start_line, "{local}");
        let end = local["end_line"].as_u64().context("Help last line")?;
        ensure!(end >= start_line, "a Help page did not advance: {local}");
        pages.push(local["content"].as_str().context("Help text")?.to_owned());
        if local["truncated"] == false {
            assert!(local["next_line"].is_null(), "{local}");
            assert_eq!(local["total_lines"], end, "{local}");
            break;
        }
        assert_eq!(local["next_line"], end + 1, "{local}");
        start_line = end + 1;
    }
    assert!(pages.len() > 1, "one page held the whole definition");
    assert_eq!(
        &serde_json::from_str::<Value>(&pages.join("\n"))?,
        offered,
        "Help does not describe the offered tool"
    );

    // A tool that does not exist is another answer than a page without lines.
    let args = json!({"tool":"not_a_tool","max_bytes":4096,"start_line":1});
    let local = help(&args).await?;
    let remote = help_mcp.call_mcp(60, "airk_help", args)?;
    for refused in [&local, &remote["result"]] {
        assert_eq!(refused["isError"], true, "{refused}");
        let refused = body(refused)?;
        assert_eq!(refused["error"], json!({"code":"unknown_mcp_tool"}));
        assert!(refused.get("content").is_none(), "{refused}");
    }
    Ok(())
}

#[tokio::test]
async fn agent_code_combined_native_routes_preserve_origins_and_unpublished_members() -> Result<()>
{
    let fixture = Fixture::with_runtime_topology(false, 3, None, false, false, true)?;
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
        let window = pipe::open_window(
            &fixture.control,
            "agent code fixture",
            indexes.clone(),
            vec![fixture.projects[0], fixture.projects[2]],
        )
        .await?;
        let admin = session.admin(
            "search.select_scope",
            json!({"admin_scope_grant":{"selection":scope}}),
        )?;
        ensure!(
            admin["result"]["status"] == "admin_scope_granted",
            "I3 fixture selection refused"
        );
        let mut mcp = McpSession::start_scope(&fixture, http::Scope::indexes(indexes.clone()))?;
        // The folder without a publication stays reported beside both rows.
        let find = json!({"query":"wb_probe","kind":"definition","reply_detail":"rich"});
        let arms = [(0, "api"), (2, "")];
        // The window and Admin read as the owner, who learns why.
        let unavailable = |cause| {
            if include_unpublished {
                vec![(1, cause)]
            } else {
                Vec::new()
            }
        };
        let probe = |folder: usize| {
            let line = if folder == 0 { 1 } else { 2 };
            (folder, "api/probe.rs", line, "definition", Some("wb_probe"))
        };
        let admin_find =
            |session: &mut AgentParitySession, args: &Value| -> Result<Value> {
                let reply = session.admin("search.call", json!({"tools_call":{
                "tool":"find_code","arguments":args,"selection":"admin","response_mode":"full",
                "usage_client":"unknown",
            }}))?;
                ensure!(reply["result"]["status"] == "tool_result", "{reply}");
                Ok(reply["result"]["result"].clone())
            };
        http::assert_open_read_refused(&mcp.call_mcp(9, "find_code", find.clone())?)?;
        let from_window = window_read(&fixture, &window, "find_code", &find).await?;
        let from_admin = body(&admin_find(&mut session, &find)?)?;
        let from_open = body(&mcp.pipe(&fixture, "find_code", &find).await?)?;
        for found in [&from_window, &from_admin] {
            assert_found(
                &fixture,
                found,
                &arms,
                &unavailable(Some("not_indexed")),
                &[probe(0), probe(2)],
            )?;
        }
        // The open read names the folders themselves, each one whole.
        assert_found(
            &fixture,
            &from_open,
            &[(0, ""), (2, "")],
            &unavailable(None),
            &[probe(0), probe(2)],
        )?;
        // Two of these folders hold the path, so it names no file by itself.
        // The owner learns which folders to choose from, and a folder without
        // an index is none of them. An open read learns only that it was refused.
        let mut narrow = find.clone();
        narrow["path"] = json!("api/probe.rs");
        pipe::renew(&fixture.control, &window).await?;
        let candidates = [0, 2]
            .iter()
            .map(|folder: &usize| format!("folder:{}", fixture.indexes[*folder]))
            .collect::<Vec<_>>();
        let named_refusal = json!({"error":{"code":"location_folder_required",
            "message":"more than one folder could hold this path. Name the folder",
            "retryable":false,"details":{"kind":"candidates","names":candidates}}});
        let open_refusal = json!({"error":{"code":"scoped_read_unavailable",
            "message":"read is outside the installed authority or cannot be safely scoped",
            "retryable":false}});
        for (reply, refusal) in [
            (
                read_envelope(&fixture, window.tool_selection(), "find_code", &narrow).await?,
                &named_refusal,
            ),
            (admin_find(&mut session, &narrow)?, &named_refusal),
            (
                mcp.pipe(&fixture, "find_code", &narrow).await?,
                &open_refusal,
            ),
        ] {
            assert_eq!(reply["isError"], true, "{reply}");
            assert_eq!(&reply["structuredContent"], refusal, "{reply}");
        }
        // With its folder named, the same path is one file.
        for folder in [0, 2] {
            let mut named = narrow.clone();
            named["project_ids"] = json!([fixture.projects[folder]]);
            named["index_ids"] = json!([fixture.indexes[folder]]);
            let from_window = window_read(&fixture, &window, "find_code", &named).await?;
            let from_admin = body(&admin_find(&mut session, &named)?)?;
            let from_open = owner_read(
                &fixture,
                open_selection(&[&fixture.indexes[folder].to_string()], &[]),
                "find_code",
                &narrow,
            )
            .await?;
            for found in [&from_window, &from_admin, &from_open] {
                assert_found(
                    &fixture,
                    found,
                    &[(folder, "api/probe.rs")],
                    &[],
                    &[probe(folder)],
                )?;
            }
        }
        for (id, operation, args) in [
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
            let window_body = window_read(&fixture, &window, operation, &full).await?;
            let repeated = window_read(&fixture, &window, operation, &args).await?;
            #[cfg(all(windows, debug_assertions, feature = "test-i4-fixture"))]
            for result in [&window_body, &repeated] {
                let members = result["members"]
                    .as_array()
                    .context("agent members missing")?;
                ensure!(
                    members.iter().all(|member| member["elapsed_ms"] == 0),
                    "agent member clock was not frozen: {members:?}"
                );
            }
            assert_parity(
                "complete window bodies with and without an explicit response mode",
                &window_body,
                &repeated,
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
            http::assert_open_read_refused(&mcp_result)?;
            let open_body = body(&open)?;
            let mut selected = stable(logical_comparison_copy(&window_body)?)?;
            let mut admin = stable(logical_comparison_copy(&body(&admin["result"]["result"])?)?)?;
            // Window and Admin admit the same Project memberships under their
            // own owner-plane identities. Keep every scope/member ID and
            // publication. The authenticated delivery digest was checked by body().
            for value in [&mut selected, &mut admin] {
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
            if let Some(difference) = first_difference(&selected, &admin, "") {
                anyhow::bail!(
                    "window and Admin {operation} full native bodies differ at {difference}"
                );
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
    genesis.initialize()?;
    genesis
        .record_authority_v1_readiness(Incarnation::from_bytes([112; 16]), &FreshInstallation)?;
    genesis.settle_authority_v1()?;
    Ok(())
}

struct RuntimeTopology {
    dedicated_is_indexed: bool,
    count: usize,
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
        Self::with_runtime_layout(dedicated_is_indexed, count, None)
    }

    fn with_runtime_layout(
        dedicated_is_indexed: bool,
        count: usize,
        removed_last_parent: Option<bool>,
    ) -> Result<Self> {
        Self::with_runtime_topology(
            dedicated_is_indexed,
            count,
            removed_last_parent,
            false,
            false,
            false,
        )
    }
    fn with_shared_runtime() -> Result<Self> {
        Self::with_runtime_topology(true, 3, None, true, false, false)
    }
    fn with_runtime_topology(
        dedicated_is_indexed: bool,
        count: usize,
        removed_last_parent: Option<bool>,
        shared: bool,
        same_source_aliases: bool,
        agent_code: bool,
    ) -> Result<Self> {
        Self::prepare_topology(
            RuntimeTopology {
                dedicated_is_indexed,
                count,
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
            None => (binary(), base.join("control")),
        };
        #[cfg(all(windows, debug_assertions, feature = "test-i4-fixture"))]
        let isolated_i4 = if installed.is_none() {
            let client = common::i4_fixture::isolated_client(std::env::var_os(
                "AIRK_ISOLATED_FIXTURE_CLIENT",
            ))?;
            let fixture =
                common::i4_fixture::I4Fixture::prepare_with_service(&base, &candidate, &client)?;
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
        for index in &indexes {
            common::group_fixture::let_agents_read(&tx, *index)?;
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
            common::group_fixture::add_subtree(&tx, projects[project], indexes[index], prefix)?;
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
            session_lease: std::sync::Mutex::new(None),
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
    /// atoms. The fixture's current session keeps one window, so its reads
    /// report one selection observation, as the catalog session's single grant
    /// did.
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

    /// The window the current session reads through: the cached one while
    /// the service still knows it and the session and the Indexes it selects
    /// are unchanged (renewed and granted again at the current revision; a
    /// refused grant keeps the previous one), else a new one.
    async fn session_window(&self) -> Result<pipe::Window> {
        let cached = self.session_lease.lock().unwrap().clone();
        let indexes = self.scope_indexes(&self.session).await?;
        if let Some((scope, mut window)) = cached
            && scope == self.session
            && window.selection.index_ids == indexes
            && pipe::renew_if_known(&self.control, &window).await?
        {
            if let Err(error) = pipe::regrant(&self.control, &mut window).await {
                eprintln!("fixture session window keeps its previous grant: {error:#}");
            }
            *self.session_lease.lock().unwrap() = Some((scope, window.clone()));
            return Ok(window);
        }
        let window = self.window_for(&self.session).await?;
        *self.session_lease.lock().unwrap() = Some((self.session.clone(), window.clone()));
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

    /// One read through the current session's window: the complete envelope,
    /// whether or not it is an error. The window lease is kept for the whole
    /// read.
    async fn session_read(&self, tool: &str, arguments: &Value) -> Result<Value> {
        let window = self.session_window().await?;
        let args = self.session_arguments(&window, arguments);
        pipe::while_owned(
            &self.control,
            &window,
            read_envelope(self, window.tool_selection(), tool, &args),
        )
        .await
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
        let mut reply = raw.clone();
        if raw["schema"] == "airk.agent.find/2" {
            for freshness in reply["status"]["folders"]
                .as_array_mut()
                .context("missing folder freshness")?
            {
                common::native::drop_freshness_time(freshness)?;
            }
        }
        return Ok(reply);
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
    normalize_member_freshness_time(&mut logical)?;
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

fn normalize_member_freshness_time(logical: &mut Value) -> Result<()> {
    for member in logical["members"]
        .as_array_mut()
        .context("missing comparison members")?
    {
        if let Some(freshness) = member.pointer_mut("/result/freshness") {
            common::native::drop_freshness_time(freshness)?;
        }
    }
    Ok(())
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
            common::native::drop_freshness_report_time(fields);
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
        // refuses this operation, which the service keeps: the same open read
        // through the pipe stands in for the MCP reply.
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
        let mut named = |key| -> Result<Vec<String>> {
            fields.remove(key).map_or_else(
                || Ok(Vec::new()),
                |names| serde_json::from_value(names).context("scope names"),
            )
        };
        let (index_ids, index_set_ids) = (named("index_ids")?, named("index_set_ids")?);
        let workspace = fields
            .remove("workspace")
            .map(serde_json::from_value::<String>)
            .transpose()?;
        let selection = if index_ids.is_empty() && index_set_ids.is_empty() && workspace.is_none() {
            self.transport.scope.open_selection()
        } else {
            airk_core::service::ToolSelection::Open {
                index_ids,
                index_set_ids,
                workspace,
            }
        };
        let envelope = common::block_on(async {
            pipe_read_at(&self.control, selection, &native, &arguments).await
        })?
        .map_err(|refused| anyhow::anyhow!("open read of {native} refused: {refused}"))?;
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
async fn native_and_mcp_reads_preserve_shared_index_scope_and_complete_results() -> Result<()> {
    let f = Fixture::new(true)?;
    let _service = f.start().await?;
    at_rest(&f, &[0, 1]).await?;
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

    // U110: tokenless HTTPS MCP names the session's indexes per call (read
    // whole); it takes the open read path, so it compares with the same open
    // read through the pipe.
    let mut mcp = McpSession::start(&f)?;
    let reply = mcp.call(2, "search_passages", arguments.clone())?;
    ensure!(reply.get("error").is_none(), "MCP failed: {reply}");
    let open = mcp.pipe(&f, "search_passages", &arguments).await?;
    assert_parity(
        "complete open result for the MCP-refused search",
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
    http::assert_open_read_refused(&agent.call_mcp(4, "find_code", find.clone())?)?;
    let agent_body = body(&agent.pipe(&f, "find_code", &find).await?)?;
    ensure!(agent_body["schema"] == "airk.agent.find/2", "{agent_body}");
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
    for tool in ["airk_status", "airk_diagnostics"] {
        let native = f.session_read(tool, &args).await?;
        let current = f.session_window().await?;
        assert_ne!(current.window_id, old.window_id);
        let expected = json!({
            "error":{"code":"scoped_read_unavailable","retryable":false,"query_submitted":false,"query_replay_safe":false},
            "requested_scope":{"confirmed":false,"selection":{"scope_identity":current.scope_identity,
                "window_scope_selection":current.selection}}
        });
        assert_eq!(body(&native)?, expected, "{tool}");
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
async fn all_native_read_families_keep_complete_results_through_native_and_mcp() -> Result<()> {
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
    at_rest(&f, &[0, 1, 2]).await?;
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
        let native = f.session_read(tool, &arguments).await?;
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
        let mcp_body = if wire.is_null() {
            Value::Null
        } else {
            body(&wire["result"]).with_context(|| format!("{tool}: MCP result"))?
        };
        // Equivalent error envelopes prove parity but cannot qualify this
        // positive read matrix. Every selected member must actually serve the
        // canonical handler; intentional member failures have separate tests.
        'complete: {
            let Some(members) = native_body["members"].as_array() else {
                let path = save_replies(tool, &json!({"raw_result":native_body}))?;
                failures.push(format!(
                    "{tool}: member results absent; complete reply: {}",
                    path.display()
                ));
                break 'complete;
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
                let path = save_replies(tool, &json!({"raw_result":native_body}))?;
                failures.push(format!(
                    "{tool}: selected member identities differ; complete reply: {}",
                    path.display()
                ));
            }
            for member in members {
                if member["outcome"] != "complete" || member["is_error"] != false {
                    let path =
                        save_replies(tool, &json!({"member":member,"raw_result":native_body}))?;
                    failures.push(format!(
                        "{tool}: positive member {} did not complete: outcome={}, is_error={}; complete reply: {}",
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
        if native["isError"] == true || wire["result"]["isError"] == true {
            let path = save_replies(tool, &json!({"native":native_body,"mcp":mcp_body}))?;
            failures.push(format!(
                "{tool}: native or MCP error receipt; complete replies: {}",
                path.display()
            ));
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
        let native = f.session_read(tool, &arguments).await?;
        let observed = body(&native)?;
        if native["isError"] != true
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
            let path = save_replies(tool, &native)?;
            failures.push(format!(
                "{tool}: partial scope did not preserve whole-index refusal; complete reply: {}",
                path.display()
            ));
        }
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
async fn capabilities_plans_keep_complete_native_and_mcp_results_above_read_frame() -> Result<()> {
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
        let native = f.session_read("airk_parse", &request).await?;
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
        ensure!(
            native["isError"] != true,
            "capabilities plan failed: {native}"
        );
        let parsed = parse_body(&native, OUTPUT_BYTES)
            .with_context(|| format!("native: {count}-member capabilities plan"))?;
        let text: Value = serde_json::from_str(
            native["content"][0]["text"]
                .as_str()
                .context("parse text mirror missing")?,
        )?;
        assert_eq!(
            text, parsed,
            "native: complete text and structured replies differ"
        );
        let bytes = airk_core::index_catalog::encoded_size(&parsed, OUTPUT_BYTES)?;
        ensure!(
            bytes > airk_core::MAX_RESPONSE_BYTES,
            "fixture did not exercise a plan larger than a native read frame"
        );
        assert_eq!(parsed["status"], "complete", "native: {parsed}");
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
            &format!("native: {count}-member capabilities plan"),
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
                &format!("native: complete capability member {position}"),
                &expected_member,
                &actual,
            )?;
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
            let native = f.session_read("airk_query_scope", &arguments).await?;
            ensure!(
                native["isError"] != true,
                "{view}: scoped discovery returned an error; complete reply: {}",
                save_replies(view, &native)?.display()
            );
            let result = body(&native)?;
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
async fn recommendations_keep_native_mcp_parity_and_execute_copied_examples() -> Result<()> {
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
        let native = f.session_read("airk_query_scope", &args).await?;
        ensure!(native["isError"] != true, "advice failed: {native}");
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
        let plan = json!({"schema":"airk.parse.request/1","mode":"execute","verification":"off","plan":{"schema":"airk.parse.plan/1","steps":[{"id":"advice","tool":"query_scope","args":args}]}});
        // The catalog session's Workbench plan runs through its window; MCP's
        // open plan compares with the open pipe.
        mcp.open_parity(
            &f,
            id,
            "parse",
            &plan,
            "recommendations Workbench plan MCP open",
        )
        .await?;
        id += 1;
        let parsed = f.session_read("airk_parse", &plan).await?;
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
            let native = f.session_read("airk_parse", &slash).await?;
            mcp.open_parity(&f, id, "parse", &slash, "recommendations slash MCP open")
                .await?;
            id += 1;
            ensure!(native["isError"] != true, "slash advice failed: {native}");
            let plan = body(&native)?;
            assert_parity(
                "recommendations slash",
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
            // they execute through the catalog session's window.
            let reply = f.session_read(name, &example["arguments"]).await?;
            ensure!(
                reply["isError"] != true,
                "copied example rejected by actual transport: {reply}"
            );
        }
        // Original fixture judgments predate candidate output: this literal
        // matches permitted policy evidence, including in the one-index subset.
        let mut task = result["instructions"]["examples"][1]["arguments"].clone();
        task["query"] = json!("boundaryneedle");
        let reply = f.session_read("airk_search", &task).await?;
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
        let native = f.session_read("airk_query_scope", &args).await?;
        ensure!(
            native["isError"] != true,
            "management advice failed: {native}"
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
        let parsed = f.session_read("airk_parse", &plan).await?;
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

async fn fixture_job(f: &Fixture, index: usize, kind: airk_core::service::JobKind) -> Result<()> {
    let request = |method| crate::common::registry::request(&f.control, method);
    let ControlResponse::RequestEpoch { namespace, epoch } =
        request(ControlMethod::RequestEpoch).await?
    else {
        anyhow::bail!("the fixture service issued no request epoch");
    };
    let nonce = airk_kernel::service_broker::new_instance_id()?;
    let response = request(ControlMethod::Enqueue {
        project: f.registrations[index].binding,
        caller: nonce,
        key: airk_core::service::RequestKey {
            namespace,
            epoch,
            nonce,
        },
        kind,
    })
    .await?;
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
async fn installed_single_index_scope_disclosure_matches_native_mcp_and_plans() -> Result<()> {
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
        let plan = json!({"schema":"airk.parse.request/1",
            "mode":"execute","verification":"off","plan":{"steps":[{"id":"scope","tool":"query_scope","args":args}]}});
        let planned = body(&native_read(backend.as_ref(), "airk_parse", &plan).await?)?;
        assert_parity(
            "installed scope plan",
            &canonical,
            &planned["steps"][0]["result"],
        )?;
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
    .apply(&[airk_store::current::ArtifactChange::Upsert(Box::new(
        airk_store::current::CapturedInput::new(retained),
    ))])?;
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
    // Only the time of the report varies between equivalent reads.
    if raw.get("freshness").is_some() {
        common::native::drop_freshness_time(&mut result["freshness"])?;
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
fn current_observations_preserve_future_fields_and_stable_identities() -> Result<()> {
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

/// A window over two folders lists files from both, while an exact file read
/// asks for its originating folder and a whole-folder status is refused.
#[tokio::test]
async fn window_reads_ask_for_an_originating_folder_and_refuse_a_null_cursor() -> Result<()> {
    let f = Fixture::new(true)?;
    let _service = f.start().await?;
    let window = f.window_for(&f.session).await?;
    let read = async |tool: &str, arguments: Value| -> Result<(bool, Value)> {
        let envelope = read_envelope(&f, window.tool_selection(), tool, &arguments).await?;
        Ok((envelope["isError"] == true, body(&envelope)?))
    };
    let page = json!({"prefix":"","limit":10,"max_bytes":8192});
    let (refused, listing) = read("airk_list_files", page.clone()).await?;
    assert!(
        !refused,
        "the first page can list both admitted folders: {listing}"
    );
    assert_eq!(
        listing["selection"]["index_ids"],
        json!([f.indexes[0], f.indexes[1]])
    );
    // Both groups grant `api` or `impl` of the first folder, and one grants
    // `api` of the second. Nothing else is listed.
    let listed: Vec<_> = listing["members"]
        .as_array()
        .context("listed members")?
        .iter()
        .map(|member| (&member["index_id"], &member["result"]["paths"]))
        .collect();
    assert_eq!(
        listed,
        [
            (
                &json!(f.indexes[0]),
                &json!(["api/policy.md", "impl/policy.md"])
            ),
            (&json!(f.indexes[1]), &json!(["api/policy.md"])),
        ]
    );
    let (refused, found) = read(
        "airk_search",
        json!({"query":"boundaryneedle","mode":"lexical","limit":4,"max_bytes":4096,"verification":"off"}),
    )
    .await?;
    assert!(!refused, "{found}");
    assert_eq!(
        found["ranking"].as_array().map(Vec::len),
        Some(3),
        "{found}"
    );
    // A refusal here never ran the query, and the same call would be refused
    // again.
    let unrun = |code: &str| json!({"code":code,"query_submitted":false,"query_replay_safe":false,"retryable":false});
    let (refused, info) = read("airk_file_info", json!({"path":"api/policy.md"})).await?;
    assert!(refused, "{info}");
    assert_eq!(info["error"], unrun("originating_index_required"));
    assert_eq!(info["requires_input"]["field"], "index_ids", "{info}");
    assert_eq!(
        info["requires_input"]["choices"],
        json!([f.indexes[0], f.indexes[1]])
    );
    // The asked-for folder answers the same request.
    let (refused, info) = read(
        "airk_file_info",
        json!({"path":"api/policy.md","project_ids":[f.projects[0]],"index_ids":[f.indexes[1]]}),
    )
    .await?;
    assert!(!refused, "{info}");
    assert_eq!(
        info["selection"]["index_ids"],
        json!([f.indexes[1]]),
        "{info}"
    );
    let (refused, status) = read("airk_status", json!({})).await?;
    assert!(refused, "{status}");
    assert_eq!(status["error"], unrun("scoped_read_unavailable"));
    let mut null_cursor = page;
    null_cursor["cursor"] = Value::Null;
    let (refused, invalid) = read("airk_list_files", null_cursor).await?;
    assert!(refused, "{invalid}");
    assert_eq!(invalid["error"], unrun("invalid_combined_cursor"));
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
    pipe_read_at(&f.control, selection, tool, arguments).await
}

/// Turn watching off for these folders and wait until their reads say so.
async fn at_rest(f: &Fixture, folders: &[usize]) -> Result<()> {
    for folder in folders {
        let project = f.registrations[*folder].binding;
        let configured = crate::common::registry::request(
            &f.control,
            ControlMethod::ConfigureWatch {
                project,
                enabled: false,
            },
        )
        .await?;
        ensure!(
            matches!(&configured, ControlResponse::Watch { observation, .. } if !observation.enabled),
            "watching did not stop: {}",
            serde_json::to_string(&configured)?
        );
        wait_at_rest(f, *folder, "unwatched").await?;
    }
    Ok(())
}

/// Wait until the worker of a folder whose state no longer changes holds the
/// service's sample of it. A worker that has just started has none, so its
/// first reads say `evidence_unavailable`, and equal reads then differ in their
/// freshness. From here every whole read of the folder gives this one reason.
async fn wait_at_rest(f: &Fixture, folder: usize, reason: &str) -> Result<()> {
    let deadline = Instant::now() + Duration::from_secs(60);
    loop {
        let listed = owner_read(
            f,
            http::Scope::indexes([f.indexes[folder]]).open_selection(),
            "airk_list_files",
            &json!({"prefix":"","limit":1,"max_bytes":4096}),
        )
        .await?;
        let freshness = &listed["freshness"];
        if freshness["describes"] == "folder"
            && freshness["state"] == "unknown"
            && freshness["reason"] == reason
        {
            return Ok(());
        }
        ensure!(
            Instant::now() < deadline,
            "folder {folder} did not come to rest: {freshness}"
        );
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
}

/// `pipe_read` for the complete envelope of a read the service answers.
async fn read_envelope(
    f: &Fixture,
    selection: airk_core::service::ToolSelection,
    tool: &str,
    arguments: &Value,
) -> Result<Value> {
    pipe_read(f, selection, tool, arguments)
        .await?
        .map_err(|refused| anyhow::anyhow!("{tool} refused before a result: {refused}"))
}

/// The body of one successful read over the local pipe. An open selection
/// still reads under the agent's rules there.
async fn owner_read(
    f: &Fixture,
    selection: airk_core::service::ToolSelection,
    tool: &str,
    arguments: &Value,
) -> Result<Value> {
    let envelope = read_envelope(f, selection, tool, arguments).await?;
    ensure!(envelope["isError"] != true, "{tool} failed: {envelope}");
    body(&envelope)
}

/// One row that `find_code` must return, written from the fixture's files:
/// the folder, the path, the line, what matched, and the enclosing definition.
type FoundRow<'a> = (usize, &'a str, usize, &'a str, Option<&'a str>);

/// Check one whole `airk.agent.find/2` answer against the fixture: the
/// locations selected in the folders that answered, the folders that could not
/// answer, and every row in order with its citation. The expected hashes come from the saved files.
/// A folder that could not answer comes with the cause that the reply may
/// name: the owner learns it, an agent does not.
fn assert_found(
    f: &Fixture,
    body: &Value,
    selected: &[(usize, &str)],
    unavailable: &[(usize, Option<&str>)],
    rows: &[FoundRow<'_>],
) -> Result<()> {
    let mut wire = body.clone();
    let schema = wire
        .as_object_mut()
        .context("find answer")?
        .remove("schema");
    assert_eq!(schema, Some(json!("airk.agent.find/2")), "{body}");
    // The typed reply refuses an unknown or a missing field.
    let _: airk_core::evidence_read::EvidenceReadReply =
        serde_json::from_value(wire).with_context(|| format!("find answer: {body}"))?;
    let at = |folder: usize, path: &str| {
        json!({
            "index_id": f.indexes[folder],
            "source_root_id":
                SourceRootId::from_identity(Incarnation::from_bytes([50 + folder as u8; 16])),
            "path": path
        })
    };
    let status = &body["status"];
    assert_eq!(
        status["selection"],
        json!({"include": selected
            .iter()
            .map(|(folder, path)| json!({"at": at(*folder, path), "mode": "subtree"}))
            .collect::<Vec<_>>()}),
        "{body}"
    );
    let mut members = selected.iter().map(|arm| arm.0).collect::<Vec<_>>();
    members.sort_unstable();
    members.dedup();
    let listed = |value: &Value| -> Result<Vec<Value>> {
        Ok(value
            .as_array()
            .context("one entry for each folder")?
            .iter()
            .map(|entry| entry["index_id"].clone())
            .collect())
    };
    let expected = members
        .iter()
        .map(|folder| json!(f.indexes[*folder]))
        .collect::<Vec<_>>();
    assert_eq!(listed(&status["members"])?, expected, "{body}");
    assert_eq!(listed(&status["folders"])?, expected, "{body}");
    if unavailable.is_empty() {
        assert_eq!(status["coverage"], "complete", "{body}");
        assert!(status.get("coverage_gaps").is_none(), "{body}");
    } else {
        assert_eq!(status["coverage"], "partial", "{body}");
        assert_eq!(
            status["coverage_gaps"],
            json!(
                unavailable
                    .iter()
                    .map(|(folder, cause)| {
                        let mut gap = json!({
                            "reason": "member_unavailable", "index_id": f.indexes[*folder]
                        });
                        if let Some(cause) = cause {
                            gap["cause"] = json!(cause);
                        }
                        gap
                    })
                    .collect::<Vec<_>>()
            ),
            "{body}"
        );
    }
    assert_eq!(body["result"]["op"], "search", "{body}");
    let output = &body["result"]["output"];
    let found = output["results"].as_array().context("find rows")?;
    let order = found
        .iter()
        .map(|row| {
            Ok((
                f.indexes
                    .iter()
                    .position(|index| row["at"]["index_id"] == json!(index))
                    .context("a row names an unknown folder")?,
                row["path"].as_str().context("row path")?,
                row["citation"]["location"]["Lines"]["start"]
                    .as_u64()
                    .context("cited line")? as usize,
                row["hit"].as_str().context("row hit")?,
                row["definition"]["name"].as_str(),
            ))
        })
        .collect::<Result<Vec<FoundRow<'_>>>>()?;
    assert_eq!(order, rows, "{body}");
    assert_eq!(
        output["total"],
        json!({
            // A folder that did not answer may hold more.
            "kind": if unavailable.is_empty() { "exact" } else { "at_least" },
            "count": rows.len()
        }),
        "{body}"
    );
    for (row, (folder, path, line, ..)) in found.iter().zip(rows) {
        let source = fs::read(Path::new(&f.registrations[*folder].root).join(path))?;
        let text = std::str::from_utf8(&source)?;
        let hash = Sha256Digest::from_bytes(<sha2::Sha256 as sha2::Digest>::digest(&source).into());
        let member = status["members"]
            .as_array()
            .context("members")?
            .iter()
            .find(|member| member["index_id"] == json!(f.indexes[*folder]))
            .context("a row belongs to no reported folder")?;
        assert_eq!(row["at"], at(*folder, path), "{row}");
        assert_eq!(row["revision"], member["revision"], "{row}");
        assert_eq!(row["content_hash"], json!(hash), "{row}");
        assert_eq!(
            row["text"].as_str(),
            text.lines().nth(line - 1),
            "the row does not show the cited line: {row}"
        );
        assert_eq!(
            row["citation"],
            json!({"at": row["at"], "revision": row["revision"], "content_hash": hash,
                "location": {"Lines": {"start": line, "end": line}}}),
            "{row}"
        );
    }
    Ok(())
}

/// The same answer reached from two bases. The scope digest of the read context
/// covers the base (a named group, or a folder inside its group), so it differs
/// between them; everything else is equal.
fn assert_same_answer_from_two_bases(label: &str, left: &Value, right: &Value) -> Result<()> {
    let mut answers = [left.clone(), right.clone()];
    for answer in &mut answers {
        let scope = answer
            .pointer_mut("/context/scope")
            .context("scope digest")?;
        let _: Sha256Digest = serde_json::from_value(scope.take())?;
    }
    assert_parity(label, &answers[0], &answers[1])
}

/// `owner_read` under `window`, whose lease is renewed first.
async fn window_read(
    f: &Fixture,
    window: &pipe::Window,
    tool: &str,
    arguments: &Value,
) -> Result<Value> {
    pipe::renew(&f.control, window).await?;
    owner_read(f, window.tool_selection(), tool, arguments).await
}

async fn pipe_read_at(
    control: &Path,
    selection: airk_core::service::ToolSelection,
    tool: &str,
    arguments: &Value,
) -> Result<std::result::Result<Value, Value>> {
    let deadline = Instant::now() + Duration::from_secs(60);
    loop {
        let response = crate::common::registry::request_until(
            control,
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

/// T07 B6: `find_code` reads the grant its adapter holds, on the one
/// executor. A legacy `project_ids`/`index_ids` subset narrows that grant
/// before anything resolves; a folder or group outside it, `index_ids`
/// without `project_ids`, and `member_availability: require` are refused,
/// never widened or ignored; a released window reads nothing. Expectations
/// come from the fixture's memberships: group 0 holds folders 0 and 1 (`api`),
/// group 2 holds folder 2 whole, and `wb_probe` is defined in folders 0 and 2.
#[tokio::test]
async fn find_reads_its_held_grant_narrowed_by_an_explicit_subset() -> Result<()> {
    let fixture = Fixture::with_runtime_topology(false, 3, None, false, false, true)?;
    let _service = fixture.start().await?;
    let (folders, groups) = (&fixture.indexes, &fixture.projects);
    let find = |extra: Value| {
        let mut arguments = json!({"query":"wb_probe","kind":"definition"});
        for (key, value) in extra.as_object().into_iter().flatten() {
            arguments[key] = value.clone();
        }
        arguments
    };
    let members = |reply: &Value| -> Result<Vec<Value>> {
        ensure!(reply["isError"] == false, "find refused: {reply}");
        let body = &reply["structuredContent"];
        ensure!(body["schema"] == "airk.agent.find/2", "{body}");
        Ok(body["status"]["members"]
            .as_array()
            .context("status members")?
            .iter()
            .map(|member| member["index_id"].clone())
            .collect())
    };
    let code = |reply: &Value| reply["structuredContent"]["error"]["code"].clone();

    // Window: folders 0 and 2 through groups 0 and 2.
    let window = pipe::open_window(
        &fixture.control,
        "find subset",
        vec![folders[0], folders[2]],
        vec![groups[0], groups[2]],
    )
    .await?;
    let whole = find_via(&fixture, window.tool_selection(), find(json!({})))
        .await?
        .map_err(|e| anyhow::anyhow!("{e}"))?;
    assert_eq!(members(&whole)?, vec![json!(folders[0]), json!(folders[2])]);
    let narrowed = find_via(
        &fixture,
        window.tool_selection(),
        find(json!({"project_ids":[groups[0]],"index_ids":[folders[0]]})),
    )
    .await?
    .map_err(|e| anyhow::anyhow!("{e}"))?;
    assert_eq!(members(&narrowed)?, vec![json!(folders[0])]);
    let group = find_via(
        &fixture,
        window.tool_selection(),
        find(json!({"project_ids":[groups[2]],"member_availability":"report"})),
    )
    .await?
    .map_err(|e| anyhow::anyhow!("{e}"))?;
    assert_eq!(members(&group)?, vec![json!(folders[2])]);
    for refused in [
        // Folder 1 is in group 0 but outside the window's folders.
        json!({"project_ids":[groups[0]],"index_ids":[folders[1]]}),
        // Group 1 is not the window's.
        json!({"project_ids":[groups[1]]}),
        json!({"index_ids":[folders[0]]}),
        json!({"project_ids":[groups[0]],"member_availability":"require"}),
        json!({"project_ids":[groups[0]],"origin_publication":"p"}),
    ] {
        let reply = find_via(&fixture, window.tool_selection(), find(refused.clone()))
            .await?
            .map_err(|e| anyhow::anyhow!("{e}"))?;
        assert_eq!(code(&reply), "invalid_arguments", "{refused}: {reply}");
    }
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
    let released = find_via(&fixture, window.tool_selection(), find(json!({}))).await?;
    let released = match released {
        Ok(reply) => code(&reply),
        Err(refused) => refused["code"].clone(),
    };
    assert_eq!(released, "window_scope_not_granted", "{released}");

    // Open: the agent's group 0 and direct folder 2, narrowed to group 0.
    let open = open_selection(&[&folders[2].to_string()], &[&groups[0].to_string()]);
    let opened = pipe_read(&fixture, open.clone(), "find_code", &find(json!({})))
        .await?
        .map_err(|e| anyhow::anyhow!("{e}"))?;
    assert!(members(&opened)?.contains(&json!(folders[2])), "{opened}");
    let narrowed = pipe_read(
        &fixture,
        open.clone(),
        "find_code",
        &find(json!({"project_ids":[groups[0]]})),
    )
    .await?
    .map_err(|e| anyhow::anyhow!("{e}"))?;
    assert_eq!(members(&narrowed)?, vec![json!(folders[0])]);
    let outside = pipe_read(
        &fixture,
        open,
        "find_code",
        &find(json!({"project_ids":[groups[2]]})),
    )
    .await?
    .map_err(|e| anyhow::anyhow!("{e}"))?;
    assert_eq!(code(&outside), "invalid_arguments", "{outside}");

    // Admin: the session's A2 grant, narrowed the same way.
    let mut session = AgentParitySession::start(&fixture)?;
    let ControlResponse::Health { observation } =
        crate::common::registry::request(&fixture.control, ControlMethod::Health).await?
    else {
        anyhow::bail!("fixture health unavailable")
    };
    let clock = observation.catalog_clock.context("fixture catalog clock")?;
    let scope = json!({"namespace":clock.namespace,"expected_catalog_revision":clock.revision,
        "index_ids":[folders[0],folders[2]],"project_ids":[groups[0],groups[2]]});
    let granted = session.admin(
        "search.select_scope",
        json!({"admin_scope_grant":{"selection":scope}}),
    )?;
    ensure!(
        granted["result"]["status"] == "admin_scope_granted",
        "{granted}"
    );
    for (arguments, expected) in [
        (
            find(json!({"project_ids":[groups[2]]})),
            Some(vec![json!(folders[2])]),
        ),
        (find(json!({"project_ids":[groups[1]]})), None),
    ] {
        let admin = session.admin(
            "search.call",
            json!({"tools_call":{
                "tool":"find_code","arguments":arguments,"selection":"admin",
                "response_mode":"full","usage_client":"unknown",
            }}),
        )?;
        ensure!(admin["result"]["status"] == "tool_result", "{admin}");
        let reply = &admin["result"]["result"];
        match expected {
            Some(expected) => assert_eq!(members(reply)?, expected),
            None => assert_eq!(code(reply), "invalid_arguments", "{reply}"),
        }
    }
    Ok(())
}

/// T07 S4: a discovery and a references continuation bind the live Admin
/// grant that issued them. The same grant resumes both; an otherwise equal
/// grant admitted separately (another Admin session, same selection and
/// revision) gets the combined facade's existing refusal of a cursor from
/// another scope, never the next page. Discovery names no cause; a member tool
/// calls the cursor expired.
#[tokio::test]
async fn admin_continuations_follow_the_same_live_grant_only() -> Result<()> {
    let fixture = Fixture::with_runtime_topology(false, 3, None, false, false, true)?;
    let _service = fixture.start().await?;
    let ControlResponse::Health { observation } =
        crate::common::registry::request(&fixture.control, ControlMethod::Health).await?
    else {
        anyhow::bail!("fixture health unavailable")
    };
    let clock = observation.catalog_clock.context("fixture catalog clock")?;
    let (folders, groups) = (&fixture.indexes, &fixture.projects);
    let scope = json!({"namespace":clock.namespace,"expected_catalog_revision":clock.revision,
        "index_ids":[folders[0],folders[2]],"project_ids":[groups[0],groups[2]]});
    let grant = |session: &mut AgentParitySession| -> Result<()> {
        let granted = session.admin(
            "search.select_scope",
            json!({"admin_scope_grant":{"selection":scope}}),
        )?;
        ensure!(
            granted["result"]["status"] == "admin_scope_granted",
            "{granted}"
        );
        Ok(())
    };
    let call = |session: &mut AgentParitySession, tool: &str, arguments: &Value| -> Result<Value> {
        let admin = session.admin(
            "search.call",
            json!({"tools_call":{
                "tool":tool,"arguments":arguments,"selection":"admin",
                "response_mode":"full","usage_client":"unknown",
            }}),
        )?;
        ensure!(admin["result"]["status"] == "tool_result", "{admin}");
        Ok(admin["result"]["result"].clone())
    };
    let mut first = AgentParitySession::start(&fixture)?;
    grant(&mut first)?;
    let mut second = AgentParitySession::start(&fixture)?;
    grant(&mut second)?;
    for (tool, arguments, refused) in [
        (
            "query_scope",
            json!({"view":"projects","limit":1,"max_bytes":16384}),
            "combined_read_unavailable",
        ),
        (
            "airk_references",
            json!({"name":"wb_trace_leaf","limit_per_index":1,"max_bytes":8192,"verification":"off"}),
            "combined_cursor_expired",
        ),
    ] {
        let page = call(&mut first, tool, &arguments)?;
        ensure!(page["isError"] != true, "{tool}: {page}");
        let mut resumed = arguments.clone();
        resumed["cursor"] = body(&page)?["cursor"]
            .as_str()
            .map(Value::from)
            .with_context(|| format!("{tool}: the first page needs a cursor: {page}"))?;
        let next = call(&mut first, tool, &resumed)?;
        ensure!(next["isError"] != true, "{tool}: same grant: {next}");
        let other = call(&mut second, tool, &resumed)?;
        assert_eq!(other["isError"], true, "{tool}: {other}");
        assert_eq!(
            other["structuredContent"]["error"]["code"], refused,
            "{tool}: {other}"
        );
    }
    Ok(())
}

/// One `find_code` over the pipe under `selection`.
async fn find_via(
    f: &Fixture,
    selection: airk_core::service::ToolSelection,
    arguments: Value,
) -> Result<std::result::Result<Value, Value>> {
    pipe_read(f, selection, "find_code", &arguments).await
}

/// One in-process public `airk` command on the fixture's control root.
async fn public(f: &Fixture, arguments: &[&str]) -> Result<std::process::Output> {
    let mut command = Ctl::new();
    command
        .with_fixture_discovery(f.discovery())
        .arg("--service-runtime-dir")
        .arg(&f.control)
        .args(arguments);
    Ok(tokio::task::spawn_blocking(move || command.output()).await??)
}

/// Preview one reviewed public change and apply exactly that review.
async fn reviewed(f: &Fixture, arguments: &[&str]) -> Result<Value> {
    let preview = [arguments, &["--preview", "--json"]].concat();
    let preview = common::ctl::data(&public(f, &preview).await?)?;
    let request = preview["request_id"]
        .as_str()
        .context("the preview has no request_id")?;
    let apply = [arguments, &["--apply", request, "--json"]].concat();
    common::ctl::data(&public(f, &apply).await?)
}

/// Preview one public removal and apply that review, confirmed by the exact
/// name it removes.
#[cfg(all(windows, debug_assertions, feature = "test-i4-fixture"))]
async fn removed(f: &Fixture, arguments: &[&str], name: &str) -> Result<(Value, Value)> {
    let preview = [arguments, &["--preview", "--json"]].concat();
    let preview = common::ctl::data(&public(f, &preview).await?)?;
    assert_eq!(preview["confirm"], name, "{preview}");
    let request = preview["request_id"]
        .as_str()
        .context("the preview has no request_id")?;
    let confirmed = ["--apply", request, "--confirm", name, "--json"];
    let apply = [arguments, &confirmed].concat();
    let applied = common::ctl::data(&public(f, &apply).await?)?;
    Ok((preview, applied))
}

/// The body of one read by a window that holds `selection` only for it.
#[cfg(all(windows, debug_assertions, feature = "test-i4-fixture"))]
fn window_body(
    control: &Path,
    selection: &airk_core::service::WindowScopeSelection,
    tool: &str,
    arguments: &Value,
) -> Result<Value> {
    common::block_on(async {
        let window = pipe::open_window(
            control,
            "one scoped read",
            selection.index_ids.clone(),
            selection.project_ids.clone(),
        )
        .await?;
        let envelope = pipe_read_at(control, window.tool_selection(), tool, arguments).await;
        pipe::close_window(control, &window).await?;
        let envelope =
            envelope?.map_err(|refused| anyhow::anyhow!("{tool} was refused: {refused}"))?;
        ensure!(envelope["isError"] != true, "{tool} failed: {envelope}");
        body(&envelope)
    })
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

/// U105 (open-agent-access step 5): M3 `ToolSelection::Open` lists the
/// folders and groups the local owner can name, and a group expands to its
/// real memberships. (U110 removed the per-connection defaults and agent
/// choice this test also covered.)
#[tokio::test]
async fn open_reads_list_scopes_and_expand_groups() -> Result<()> {
    let f = Fixture::new(true)?;
    let _service = f.start().await?;
    // The list tool: the local owner may list.
    let listed = pipe_read(&f, open_selection(&[], &[]), "list_scopes", &json!({}))
        .await?
        .map_err(|refused| anyhow::anyhow!("list refused: {refused}"))?;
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

    // One index by exact name.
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

/// Search and Find Code preserve the origins of ranked results in a named set.
#[tokio::test]
async fn two_member_open_set_retains_ranked_scope() -> Result<()> {
    for additional_sets in [false, true] {
        check_two_member_open_set(additional_sets).await?;
    }
    Ok(())
}

async fn check_two_member_open_set(additional_sets: bool) -> Result<()> {
    use airk_core::{
        combined_reads::materialize_ranked_origin,
        scoped_reads::{ScopeObservation, SelectionOwnerKind},
    };

    let fixture = Fixture::with_agent_code(true, true)?;
    let project = fixture.projects[0];
    let index = fixture.indexes[0];
    // Keep the set under test fixed while the first index moves from
    // one set to three. The additional sets use different path scopes.
    {
        let db = Connection::open(fixture.control.join("service-1.4.sqlite3"))?;
        if additional_sets {
            common::group_fixture::add_subtree(&db, fixture.projects[2], index, "private")?;
        } else {
            db.execute(
                "DELETE FROM group_rules WHERE project_id=?1 AND index_id=?2",
                params![fixture.projects[1].to_string(), index.to_string()],
            )?;
        }
    }
    let _service = fixture.start().await?;
    let set = "Fictional Project 0";
    let search = read_envelope(
        &fixture,
        open_selection(&[], &[set]),
        "airk_search",
        &json!({"query":"boundaryneedle","mode":"lexical","verification":"off"}),
    )
    .await?;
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
    let found = read_envelope(
        &fixture,
        open_selection(&[], &[set]),
        "airk_find_code",
        &find,
    )
    .await?;
    let mut mcp = McpSession::start_configured(&fixture, set)?;
    let wire = mcp.call_mcp(2, "find_code", find)?;
    http::assert_open_read_refused(&wire)?;
    // `wb_probe` is defined in the first and the third folder. The set holds
    // `api` of the first two, so exactly one row belongs to it.
    assert_found(
        &fixture,
        &body(&found)?,
        &[(0, "api"), (1, "api")],
        &[],
        &[(0, "api/probe.rs", 1, "definition", Some("wb_probe"))],
    )?;
    for envelope in [&search, &found, &wire["result"]] {
        assert!(
            envelope["_meta"]
                .get("airk.workbench.search-scoring/1")
                .is_none()
        );
    }
    fixture.assert_sources_unchanged()
}

#[tokio::test]
async fn a_refused_group_create_leaves_no_group_and_no_rule() -> Result<()> {
    /// Every stored row of the tables that hold folders, groups and rules.
    fn catalog_rows(control: &Path) -> Result<Vec<(String, Vec<String>)>> {
        let registry = Connection::open_with_flags(
            control.join("service-1.4.sqlite3"),
            rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY,
        )?;
        [
            "index_definitions",
            "index_sources",
            "query_projects",
            "group_rules",
        ]
        .into_iter()
        .map(|table| {
            let mut statement = registry.prepare(&format!("SELECT * FROM {table}"))?;
            let columns = statement.column_count();
            let mut rows = statement
                .query_map([], |row| {
                    (0..columns)
                        .map(|column| {
                            Ok(match row.get_ref(column)? {
                                rusqlite::types::ValueRef::Text(text) => {
                                    String::from_utf8_lossy(text).into_owned()
                                }
                                other => format!("{other:?}"),
                            })
                        })
                        .collect::<rusqlite::Result<Vec<_>>>()
                })?
                .map(|row| Ok(row?.join("|")))
                .collect::<Result<Vec<_>>>()?;
            ensure!(!rows.is_empty(), "{table} is empty");
            rows.sort();
            Ok((table.to_owned(), rows))
        })
        .collect()
    }
    let fixture = Fixture::with_indexes(true, 3)?;
    let first = fixture.indexes[0].to_string();
    let second = fixture.indexes[1].to_string();
    let ready = fixture.indexes[2].to_string();
    // The later index retains its enabled source, but the review of the rules
    // refuses its pending source metadata.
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
    let observe = async || -> Result<_> {
        let clock = pipe::clock(&fixture.control).await?;
        let listed = common::ctl::data(&public(&fixture, &["group", "list", "--json"]).await?)?;
        Ok((clock.revision, listed, catalog_rows(&fixture.control)?))
    };
    let before = observe().await?;
    assert_eq!(before.1["groups"].as_array().map(Vec::len), Some(3));
    let name = "Refused two-member group";
    let create = |member: &str| {
        [
            "group", "create", name, "--member", &first, "--member", member,
        ]
        .map(str::to_owned)
        .to_vec()
    };
    let refused = create(&second);
    let mut refused: Vec<_> = refused.iter().map(String::as_str).collect();
    refused.extend(["--preview", "--json"]);
    let (exit, refusal, data) = common::ctl::error(&public(&fixture, &refused).await?)?;
    assert_eq!(exit, 1, "{refusal}");
    assert_eq!(refusal["code"], "invalid_registry_request", "{refusal}");
    assert_eq!(refusal["retryable"], false, "{refusal}");
    assert_eq!(
        data,
        json!({"status":"failure","code":"invalid_registry_request"})
    );
    assert_eq!(
        observe().await?,
        before,
        "a refused preview changed the catalog"
    );

    // The same command with a ready second folder creates the group, so the
    // pending folder alone caused the refusal.
    let created = create(&ready);
    let created: Vec<_> = created.iter().map(String::as_str).collect();
    reviewed(&fixture, &created).await?;
    let after = observe().await?;
    assert!(after.0 > before.0, "{:?} then {:?}", before.0, after.0);
    let groups = after.1["groups"].as_array().context("groups missing")?;
    assert_eq!(groups.len(), 4, "{}", after.1);
    assert_eq!(
        groups
            .iter()
            .filter(|group| group["group"]["name"] == name)
            .count(),
        1,
        "{}",
        after.1
    );
    let rules = |state: &[(String, Vec<String>)]| {
        state
            .iter()
            .find(|(table, _)| table == "group_rules")
            .map(|(_, rows)| rows.clone())
            .unwrap_or_default()
    };
    let (old, new) = (rules(&before.2), rules(&after.2));
    assert!(
        old.iter().all(|rule| new.contains(rule)),
        "an old rule changed"
    );
    let added: Vec<_> = new.iter().filter(|rule| !old.contains(rule)).collect();
    assert_eq!(added.len(), 2, "{added:?}");
    for member in [&first, &ready] {
        assert_eq!(
            added.iter().filter(|rule| rule.contains(member)).count(),
            1,
            "{added:?}"
        );
    }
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

/// Workspace defaults select native reads. The same input cannot admit an agent read.
#[tokio::test]
async fn agent_reads_use_the_configured_scope_or_a_workspace_default() -> Result<()> {
    let f = Fixture::new(true)?;
    let _service = f.start().await?;
    at_rest(&f, &[0]).await?;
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
    http::assert_open_read_refused(&mcp.call(3, "find_code", arguments.clone())?)?;
    let index = f.indexes[0].to_string();
    let mut configured = McpSession::start_configured(&f, &index)?;
    http::assert_open_read_refused(&configured.call(2, "find_code", arguments.clone())?)?;
    let mut unknown = McpSession::start_configured(&f, "no such scope")?;
    http::assert_open_read_refused(&unknown.call(2, "find_code", arguments.clone())?)?;
    let piped = pipe_read(
        &f,
        open_selection(&[index.as_str()], &[]),
        "find_code",
        &arguments,
    )
    .await?
    .map_err(|refused| anyhow::anyhow!("pipe read refused: {refused}"))?;
    let named_body = body(&piped)?;
    let folder = f.registrations[0].root.clone();
    let stored = common::ctl::data(
        &public(
            &f,
            &[
                "group",
                "default",
                "--workspace",
                &folder,
                "--in",
                &index,
                "--json",
            ],
        )
        .await?,
    )?;
    assert_eq!(stored["schema"], 1, "{stored}");
    assert_eq!(stored["entries"][0]["folder"], json!(folder), "{stored}");
    assert_eq!(
        stored["entries"][0]["index_ids"],
        json!([index]),
        "{stored}"
    );
    let nested = format!("{folder}/nested/deeper");
    let defaulted = mcp.call(5, "find_code", with("workspace", json!(nested)))?;
    http::assert_open_read_refused(&defaulted)?;
    let workspace = airk_core::service::ToolSelection::Open {
        index_ids: Vec::new(),
        index_set_ids: Vec::new(),
        workspace: Some(nested.clone()),
    };
    let workspace_body = owner_read(&f, workspace.clone(), "find_code", &arguments).await?;
    let rows = [
        (0, "api-other/policy.md", 1, "reference", None),
        (0, "api/policy.md", 1, "reference", None),
        (0, "impl/policy.md", 1, "reference", None),
        (0, "private/policy.md", 1, "reference", None),
    ];
    for found in [&workspace_body, &named_body] {
        assert_found(&f, found, &[(0, "")], &[], &rows)?;
    }
    assert_parity(
        "workspace default and named native evidence",
        &workspace_body,
        &named_body,
    )?;
    // Clearing the default: the workspace no longer selects a scope.
    let cleared = common::ctl::data(
        &public(
            &f,
            &[
                "group",
                "default",
                "--workspace",
                &folder,
                "--clear",
                "--json",
            ],
        )
        .await?,
    )?;
    assert_eq!(cleared["entries"], json!([]), "{cleared}");
    let cleared = mcp.call(7, "find_code", with("workspace", json!(nested)))?;
    http::assert_open_read_refused(&cleared)?;
    let refusal = read_envelope(&f, workspace, "find_code", &arguments).await?;
    assert_eq!(
        refusal["structuredContent"]["error"]["code"], "scope_required",
        "{refusal}"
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
    let f = Fixture::with_runtime_topology(true, 3, None, false, true, false)?;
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

#[cfg(all(windows, debug_assertions, feature = "test-i4-fixture"))]
#[test]
fn combined_foreground_requires_an_explicit_private_client() {
    let missing = common::i4_fixture::isolated_client(None).unwrap_err();
    assert!(missing.to_string().contains("AIRK_ISOLATED_FIXTURE_CLIENT"));
    let relative = common::i4_fixture::isolated_client(Some("airk.exe".into())).unwrap_err();
    assert!(relative.to_string().contains("absolute path"));
}

#[tokio::test]
async fn workbench_tools_require_their_own_settings_across_native_and_mcp() -> Result<()> {
    let fixture = Fixture::with_runtime_topology(false, 3, None, false, false, true)?;
    let _service = fixture.start().await?;
    assert!(!fixture.control.join("agent-settings.json").exists());

    let indexes = [fixture.indexes[0], fixture.indexes[2]];
    let index = indexes[0].to_string();
    let window = pipe::open_window(
        &fixture.control,
        "tool settings fixture",
        vec![indexes[0]],
        vec![fixture.projects[0]],
    )
    .await?;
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
    let ControlResponse::ToolsCatalog { document: catalog } = crate::common::registry::request(
        &fixture.control,
        ControlMethod::ToolsCatalog {
            detail: airk_core::service::ToolsCatalogDetail::List { schemas: true },
        },
    )
    .await?
    else {
        anyhow::bail!("tool catalog unavailable");
    };
    for (operation, key, _) in &tools {
        assert!(
            catalog.contains(operation),
            "{operation} missing from {catalog}"
        );
        assert!(catalog.contains(key), "{key} missing from {catalog}");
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
            let native = format!("airk_{operation}");
            pipe::renew(&fixture.control, &window).await?;
            let envelopes = [
                read_envelope(&fixture, open_selection(&[&index], &[]), &native, &args).await?,
                read_envelope(&fixture, window.tool_selection(), operation, &args).await?,
            ];
            if *operation == "related_code" {
                let wire = mcp.call_mcp(mcp_request, operation, args)?;
                mcp_request += 1;
                if available {
                    http::assert_open_read_refused(&wire)?;
                } else {
                    let expected = json!({"error":{
                        "code":"tool_disabled",
                        "message":"related_code requires tools.related.enabled to be enabled in agent settings.",
                        "retryable":false
                    }});
                    let result = &wire["result"];
                    assert_eq!(result["isError"], true, "{wire}");
                    assert_eq!(result["structuredContent"], expected, "{wire}");
                    let text = result["content"][0]["text"]
                        .as_str()
                        .context("MCP disabled reply text")?;
                    assert_eq!(serde_json::from_str::<Value>(text)?, expected);
                }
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
            assert_explicit_session_map_scopes(&fixture, &window).await?;
        }
        if let Some(position) = enabled {
            set_agent_tool(&fixture.control, tools[position].1, false).await?;
        }
    }
    Ok(())
}

/// The map of a named folder reads it whole; the same folder under a window
/// keeps the window's group membership.
async fn assert_explicit_session_map_scopes(
    fixture: &Fixture,
    window: &pipe::Window,
) -> Result<()> {
    let index = fixture.indexes[0];
    let project = fixture.projects[0];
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
    let mut scope_fingerprint = None;
    for (focus, args, budget) in [
        ("full", json!({"response_mode":"full"}), 1000),
        (
            "components",
            json!({"response_mode":"full","focus":"components","max_tokens":100}),
            100,
        ),
    ] {
        let named = owner_read(
            fixture,
            open_selection(&[&index.to_string()], &[]),
            "session_map",
            &args,
        )
        .await?;
        let scoped = window_read(fixture, window, "session_map", &args).await?;
        let observation: airk_core::scoped_reads::ScopeObservation =
            serde_json::from_value(scoped["scope_observation"].clone())?;
        observation.validate()?;
        assert_eq!(observation.selection.scope_identity, window.scope_identity);
        assert_eq!(
            observation.selection.catalog_revision,
            window.catalog_revision
        );
        if let Some(previous) = scope_fingerprint.replace(observation.fingerprint) {
            assert_eq!(previous, observation.fingerprint);
        }
        assert_eq!(scoped["publication"], named["publication"]);
        assert_eq!(
            scoped["scope_observation"]["members"][0]["memberships"][0]["project_id"],
            json!(project)
        );
        assert_eq!(scoped["scope_observation"]["selection"]["owner"], "window");
        assert!(scoped["files"].as_u64().unwrap() < named["files"].as_u64().unwrap());

        assert_eq!(named["schema"], "airk.agent.map/1", "{named}");
        assert_eq!(named["focus"], focus);
        assert_eq!(named["read_scope"]["source"], "named");
        assert_eq!(named["read_scope"]["index_ids"], json!([index]));
        let members = named["scope_observation"]["members"]
            .as_array()
            .context("map scope members missing")?;
        assert_eq!(members.len(), 1);
        assert_eq!(members[0]["index_id"], json!(index));
        assert_eq!(members[0]["source_root_ids"], json!([root_id]));
        let observed: airk_store::current::CurrentToken = serde_json::from_str(
            named["publication"]
                .as_str()
                .context("map publication missing")?,
        )?;
        assert_eq!(observed.incarnation, publication.incarnation);
        assert_eq!(observed.sequence, publication.generation);
        assert_eq!(observed.digest, publication.revision);

        assert_eq!(named["budget_tokens"], budget);
        let text = named["text"].as_str().context("map text missing")?;
        assert_eq!(named["approximate_tokens"], json!(text.len().div_ceil(4)));
        assert!(
            text.len() <= budget * 4 && text.contains("Main components"),
            "{text}"
        );
        let cuts = named["cuts"].as_array().context("map cuts missing")?;
        if focus == "full" {
            assert!(cuts.is_empty() && text.contains("How to test"), "{named}");
        } else {
            assert!(!text.contains("How to test"), "{text}");
            assert!(
                cuts.iter().any(|cut| cut
                    .as_str()
                    .is_some_and(|line| line.starts_with("Main components:"))),
                "{named}"
            );
        }
    }
    Ok(())
}

#[tokio::test]
async fn enabled_explicit_tools_do_not_trigger_hook_reads() -> Result<()> {
    use airk_core::{
        agent_assist::hook::{
            HOOK_SCHEMA, HookClient, HookEvent, HookEventKind, StartSource, ToolKind,
        },
        usage::{RecordingMode, UsageOperation},
    };

    if std::env::var_os("AIRK_USAGE_MODE").as_deref() == Some("disabled".as_ref()) {
        let output = Command::new(std::env::current_exe()?)
            .args([
                "--exact",
                "enabled_explicit_tools_do_not_trigger_hook_reads",
                "--nocapture",
            ])
            .env_remove("AIRK_USAGE_MODE")
            .output()?;
        ensure!(
            output.status.success(),
            "hook usage fixture failed: {:?}\n{}\n{}",
            output.status,
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
        assert!(String::from_utf8_lossy(&output.stdout).contains("1 passed"));
        return Ok(());
    }

    let fixture = Fixture::with_runtime_topology(false, 3, None, false, false, true)?;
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
    let counts = || -> Result<[Option<u64>; 3]> {
        let view = kernel.usage_report(1)?;
        assert_eq!(view.policy.mode, RecordingMode::AggregatesOnly);
        Ok([
            UsageOperation::SessionMap,
            UsageOperation::CoveringTests,
            UsageOperation::RelatedCode,
        ]
        .map(|operation| {
            view.report
                .operations
                .get(&operation)
                .map(|summary| summary.calls)
        }))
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
        assert!(
            matches!(reply, ControlResponse::Failure { code } if code == "scoped_read_unavailable")
        );
    }
    assert_eq!(counts()?, baseline);
    assert!(!fixture.control.join("agent-sessions.json").exists());

    let index = fixture.indexes[0].to_string();
    let map = json!({"response_mode":"full"});
    owner_read(
        &fixture,
        open_selection(&[&index], &[]),
        "session_map",
        &map,
    )
    .await?;
    assert!(
        counts()?[0] > baseline[0],
        "explicit map call was not counted"
    );
    Ok(())
}

#[tokio::test]
async fn reads_and_controls_stay_inside_the_catalog_scope() -> Result<()> {
    let fixture = Fixture::new(true)?;
    let _service = fixture.start().await?;
    let window = pipe::open_window(
        &fixture.control,
        "scope cutover",
        fixture.indexes[..2].to_vec(),
        vec![fixture.projects[0]],
    )
    .await?;
    let group = json!([fixture.projects[0]]);
    let read = async |tool: &str, arguments: Value| {
        pipe_read(&fixture, window.tool_selection(), tool, &arguments).await
    };

    // Group 0 only admits the api subtree. The status read requires the whole
    // folder, while lexical search can use the admitted subset. A folder
    // outside the window is refused.
    for index in [fixture.indexes[0], fixture.indexes[2]] {
        let refused = match read(
            "airk_status",
            json!({"index_ids":[index],"project_ids":group}),
        )
        .await?
        {
            Ok(envelope) => body(&envelope)?["error"].clone(),
            Err(refused) => refused,
        };
        assert_eq!(refused["code"], "scoped_read_unavailable", "{refused}");
    }
    let narrowed = read(
        "airk_search",
        json!({"query":"boundaryneedle","mode":"lexical","verification":"off",
            "index_ids":[fixture.indexes[0]],"project_ids":group}),
    )
    .await?
    .map_err(|refused| anyhow::anyhow!("narrowed search refused: {refused}"))?;
    let narrowed = body(&narrowed)?;
    let members = narrowed["members"].as_array().context("narrowed members")?;
    assert_eq!(members.len(), 1, "{narrowed}");
    assert_eq!(members[0]["index_id"], json!(fixture.indexes[0]));

    // A control never widens a group that covers part of a folder.
    let partial = fixture.projects[0].to_string();
    let refused = public(&fixture, &["index", "resume", "--in", &partial, "--json"]).await?;
    let (code, refusal, _) = common::ctl::error(&refused)?;
    assert_eq!((code, &refusal["code"]), (1, &json!("partial_group")));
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

    let whole = fixture.projects[2].to_string();
    let status = public(&fixture, &["index", "status", "--in", &whole, "--json"]).await?;
    let status = common::ctl::data(&status)?;
    let folders = status["folders"].as_array().context("folder status")?;
    assert_eq!(folders.len(), 1, "{status}");
    assert_eq!(folders[0]["index_id"], json!(fixture.indexes[2]));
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
#[cfg(unix)]
#[test]
fn retained_scoring_seed_is_private_under_unix_umask_022() -> Result<()> {
    use airk_core::agent_assist::settings::{MAX_FILE_BYTES, SETTINGS_FILE};
    use std::os::unix::{fs::PermissionsExt, process::CommandExt};

    const CHILD: &str = "AIRK_TEST_RETAINED_SCORING_UMASK_CHILD";
    if std::env::var_os(CHILD).is_some() {
        let owner = tempfile::tempdir()?;
        let control = owner.path().join("control");
        airk_cli::local_ipc::prepare_root(&control)?;
        airk_ipc::private_record::write_private(
            &control,
            SETTINGS_FILE,
            br#"{"workbench.scoring.search":false}"#,
            MAX_FILE_BYTES,
            true,
        )?;
        let path = control.join(SETTINGS_FILE);
        assert_eq!(fs::metadata(&path)?.permissions().mode() & 0o777, 0o600);
        let bytes =
            airk_ipc::private_record::read_private(&control, SETTINGS_FILE, MAX_FILE_BYTES)?
                .context("missing retained settings")?;
        let settings: Value = serde_json::from_slice(&bytes)?;
        assert_eq!(settings["workbench.scoring.search"], false);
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

#[tokio::test]
async fn workbench_settings_owner_pipe_preserves_admin_boundary() -> Result<()> {
    use airk_core::agent_assist::settings::{SettingChange, SettingsApply};
    let fixture = Fixture::new(true)?;
    let _service = fixture.start().await?;
    let ControlResponse::AgentSettings { document: first } = crate::common::registry::request(
        &fixture.control,
        ControlMethod::AgentSettings {
            section: String::new(),
        },
    )
    .await?
    else {
        anyhow::bail!("agent settings unavailable");
    };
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
    assert_eq!(document.digest, "5b35439b7b287d48");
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
        json!({
            "namespace":clock.namespace,"expected_catalog_revision":clock.revision,
            "index_ids":[index],"project_ids":[project]
        })
    };
    let window = pipe::open_window(
        &fixture.control,
        "whole-root records fixture",
        vec![index],
        vec![fixture.projects[2]],
    )
    .await?;
    let open = open_selection(&[&index_name], &[]);

    let trail = json!({"session":session_id});
    http::assert_open_read_refused(&mcp.call_mcp(3, "trail_query", trail.clone())?)?;
    let owner_trail = window_read(&fixture, &window, "trail_query", &trail).await?;
    assert_eq!(owner_trail["result"]["events"].as_array().unwrap().len(), 3);
    assert_eq!(owner_trail["result"]["gaps"], json!([]));
    assert_eq!(
        owner_trail["result"]["unavailable"],
        json!([{"sequence":4,"turn_id":outside_turn,"reason":"out_of_scope"}])
    );
    assert_eq!(owner_trail["result"]["lead_coverage"], "unavailable");
    assert_eq!(owner_trail["result"]["related_leads"], json!([]));
    assert!(!owner_trail.to_string().contains("synthetic-hidden.md"));
    assert_eq!(
        owner_trail,
        owner_read(&fixture, open.clone(), "trail_query", &trail).await?
    );
    assert_eq!(
        owner_read(
            &fixture,
            open_selection(&["absent-workbench-index"], &[]),
            "trail_query",
            &json!({"session":session_id,"max_bytes":4096})
        )
        .await?["result"]["status"],
        "not_indexed",
    );

    let trace = json!({"ref":{"class":"decision","id":id(3)},"view":"trace","limit":1});
    assert_record_mcp_refused(&mut mcp, 4, &trace)?;
    let owner_first = window_read(&fixture, &window, "read_work", &trace).await?;
    assert_eq!(owner_first["result"]["record"]["title"], "Decision");
    assert_eq!(
        owner_first["result"]["record"]["decision_owner"],
        "Release owner"
    );
    assert_eq!(
        owner_first["result"]["record"]["citations"]
            .as_array()
            .unwrap()
            .len(),
        2
    );
    assert_eq!(
        owner_first["result"]["record"]["full_text"]["body"]["text"],
        "Private synthetic decision 3."
    );
    let default = workbench_policy(&fixture, None).await?;
    assert_eq!(default["full_text"], false);
    assert_eq!(
        default["warning"],
        "Local programs running as you can read saved records when full text is enabled."
    );
    workbench_policy_is_owner_only(&fixture, &window, &mut mcp, &mut session, &index_name).await?;
    assert_eq!(workbench_policy(&fixture, None).await?["full_text"], false);

    let on = workbench_policy(&fixture, Some(true)).await?;
    assert_eq!(on["full_text"], true);
    let stored: Value =
        serde_json::from_slice(&fs::read(fixture.control.join("agent-settings.json"))?)?;
    assert_eq!(stored["workbench.readWork.loopbackFullText"], true);
    assert_record_mcp_refused(&mut mcp, 6, &trace)?;
    let mut resumed = trace.clone();
    resumed["cursor"] = owner_first["result"]["next_cursor"].clone();
    assert!(resumed["cursor"].is_string());
    assert_record_mcp_refused(&mut mcp, 7, &resumed)?;
    let next = window_read(&fixture, &window, "read_work", &resumed).await?;
    assert_eq!(
        next["result"]["references"][0]["reference"]["id"],
        json!(id(2))
    );
    assert!(next["result"]["next_cursor"].is_null());

    let detail = json!({"ref":trace["ref"]});
    assert_record_mcp_refused(&mut mcp, 8, &detail)?;
    let private = window_read(&fixture, &window, "read_work", &detail).await?;
    assert_eq!(
        private,
        owner_read(&fixture, open.clone(), "read_work", &detail).await?
    );
    for (request_id, class, record_id, status) in [
        (20, "decision", id(4), "expired"),
        (21, "selected_evidence", id(6), "not_found"),
        (22, "decision", id(5), "not_found"),
    ] {
        let args = json!({"ref":{"class":class,"id":record_id}});
        assert_record_mcp_refused(&mut mcp, request_id, &args)?;
        let reply = window_read(&fixture, &window, "read_work", &args).await?;
        assert_eq!(reply["result"]["disclosure"], "full_text");
        assert_eq!(reply["result"]["status"], status);
        assert_eq!(reply["result"]["record"], Value::Null);
        assert_eq!(
            reply,
            owner_read(&fixture, open.clone(), "read_work", &args).await?
        );
    }
    let conversation_args = json!({"ref":{"class":"conversation","id":id(5)}});
    let refused = mcp.request(
        23,
        "tools/call",
        json!({"name":"read_work","arguments":conversation_args}),
    )?;
    assert_eq!(refused["result"]["isError"], true);
    assert!(!refused.to_string().contains("Private fixture conversation"));
    pipe::renew(&fixture.control, &window).await?;
    let refused = pipe_read(
        &fixture,
        window.tool_selection(),
        "read_work",
        &conversation_args,
    )
    .await?;
    assert!(
        !refused.is_ok_and(|reply| reply["isError"] != true
            || reply.to_string().contains("Private fixture conversation")),
        "a saved conversation was read"
    );
    http::assert_open_read_refused(&mcp.call_mcp(24, "trail_query", trail.clone())?)?;

    let off = workbench_policy(&fixture, Some(false)).await?;
    assert_eq!(off["full_text"], false);
    assert_record_mcp_refused(&mut mcp, 9, &resumed)?;
    assert_record_mcp_refused(&mut mcp, 10, &detail)?;
    assert_eq!(
        private,
        window_read(&fixture, &window, "read_work", &detail).await?
    );

    let list = json!({"view":"list","project_id":fixture.projects[2]});
    let owner_list = window_read(&fixture, &window, "read_work", &list).await?;
    assert_eq!(
        owner_list,
        owner_read(&fixture, open.clone(), "read_work", &list).await?,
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
    assert_record_mcp_refused(&mut mcp, 26, &list)?;
    workbench_policy(&fixture, Some(true)).await?;
    assert_record_mcp_refused(&mut mcp, 27, &list)?;

    // The session Admin pipe remains a native owner channel, separate from the
    // cookieless browser endpoint and the loopback MCP setting.
    let native_admin_scope = select(index, fixture.projects[2]);
    let grant = session.admin(
        "search.select_scope",
        json!({"admin_scope_grant":{
            "selection": native_admin_scope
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

    let restricted = pipe::open_window(
        &fixture.control,
        "prefix records fixture",
        vec![fixture.indexes[0]],
        vec![fixture.projects[0]],
    )
    .await?;
    let foreign_list = pipe_read(&fixture, restricted.tool_selection(), "read_work", &list).await?;
    ensure!(
        matches!(&foreign_list, Err(refused) if refused["code"] == "scoped_read_unavailable"),
        "foreign group admitted: {foreign_list:?}"
    );
    // This private prefix grant has no retained MCP witness for the session.
    let withheld = window_read(&fixture, &restricted, "trail_query", &trail).await?;
    assert_eq!(withheld["schema"], "airk.workbench.trail-query/1");
    let page = &withheld["result"];
    assert_eq!(page["status"], "no_session");
    assert_eq!(page["session_id"], Value::Null);
    assert_eq!(page["events"], json!([]));
    assert_eq!(page["next_cursor"], Value::Null);
    Ok(())
}

#[tokio::test]
async fn saved_records_reopen_through_native_reads() -> Result<()> {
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

    let window = pipe::open_window(
        &fixture.control,
        "saved records fixture",
        vec![index],
        vec![fixture.projects[2]],
    )
    .await?;
    let index = index.to_string();
    let open = open_selection(&[&index], &[]);
    let mut mcp = McpSession::start_configured(&fixture, &index)?;
    let expected_locator = serde_json::to_value(&locator)?;

    let mut owner_results = Vec::new();
    for (n, class, title, key, text) in [
        (1, "decision", "Decision", "text", decision_text.as_str()),
        (
            2,
            "brief",
            "Brief v2",
            "text",
            "The source policy is unchanged.",
        ),
        (
            3,
            "review_note",
            "Review note",
            "text",
            "Hold sign-off pending validation.",
        ),
        (
            4,
            "selected_evidence",
            "Selected evidence",
            "excerpt",
            "Original isolated source.",
        ),
    ] {
        let request = json!({"ref":{"class":class,"id":id(n)}});
        let shown = owner_read(&fixture, open.clone(), "read_work", &request).await?;
        let record = &shown["result"]["record"];
        assert_eq!(shown["result"]["status"], "found");
        assert_eq!(shown["result"]["disclosure"], "full_text");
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
        assert_eq!(
            window_read(&fixture, &window, "read_work", &request).await?,
            shown
        );
        assert_record_mcp_refused(&mut mcp, 10 + u64::from(n), &request)?;
        owner_results.push((n, request, shown));
    }
    assert_eq!(
        workbench_policy(&fixture, Some(true)).await?["full_text"],
        true
    );
    for (n, request, expected) in owner_results {
        assert_record_mcp_refused(&mut mcp, 20 + u64::from(n), &request)?;
        let owner = window_read(&fixture, &window, "read_work", &request).await?;
        assert_eq!(owner, expected);
    }

    assert_workbench_record_list_parity(&fixture, &window, &mut mcp, &open).await?;

    // The decision is the only matching row, and the fixture saves other classes
    // with greater IDs. An exact-size page can still have storage rows to scan.
    let mut decision_list = json!({
        "view":"list","project_id":fixture.projects[2],"classes":["decision"],"limit":1
    });
    assert_record_mcp_refused(&mut mcp, 42, &decision_list)?;
    let first = window_read(&fixture, &window, "read_work", &decision_list).await?;
    let first = &first["result"];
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
    assert_record_mcp_refused(&mut mcp, 43, &decision_list)?;
    let terminal = window_read(&fixture, &window, "read_work", &decision_list).await?;
    assert_eq!(
        terminal,
        json!({"schema":"airk.workbench.read-work-list/1","result":{
            "project_id":fixture.projects[2],"index_id":index,"disclosure":"full_text",
            "records":[],"next_cursor":null
        }})
    );

    let mut trace = json!({"ref":{"class":"decision","id":id(1)},"view":"trace","limit":1});
    let owner_page = owner_read(&fixture, open.clone(), "read_work", &trace).await?;
    let window_page = window_read(&fixture, &window, "read_work", &trace).await?;
    assert_record_mcp_refused(&mut mcp, 30, &trace)?;
    let first = &owner_page["result"]["references"][0];
    assert_eq!(first["status"], "resolved");
    assert_eq!(first["reference"]["id"], json!(id(4)));
    assert_eq!(first["retained_locator"], expected_locator);
    assert_eq!(
        with_scoped_record_cursor(&owner_page)?,
        with_scoped_record_cursor(&window_page)?
    );

    let owner_cursor = record_cursor(&owner_page)?;
    trace["cursor"] = json!(record_cursor(&window_page)?);
    let next_window = window_read(&fixture, &window, "read_work", &trace).await?;
    trace["cursor"] = json!(owner_cursor);
    let next_owner = owner_read(&fixture, open.clone(), "read_work", &trace).await?;
    assert_record_mcp_refused(&mut mcp, 31, &trace)?;
    let second = &next_owner["result"];
    assert_eq!(second["references"].as_array().unwrap().len(), 1);
    assert_eq!(second["references"][0]["reference"]["id"], json!(id(7)));
    assert_eq!(second["references"][0]["status"], "missing");
    assert!(second["next_cursor"].is_null());
    assert_eq!(next_owner, next_window);

    // A different record cannot use this trace's cursor.
    trace["ref"]["id"] = json!(id(7));
    for (request_id, request, code) in [
        (32, trace, "cursor_expired"),
        (
            33,
            json!({"ref":{"class":"decision","id":id(1)},"max_bytes":4096}),
            "byte_limit",
        ),
    ] {
        assert_record_mcp_refused(&mut mcp, request_id, &request)?;
        let refused = owner_read(&fixture, open.clone(), "read_work", &request).await?;
        assert_eq!(refused["result"]["reason"], code);
        assert_eq!(
            window_read(&fixture, &window, "read_work", &request).await?,
            refused
        );
    }
    Ok(())
}

async fn assert_workbench_record_list_parity(
    fixture: &Fixture,
    window: &pipe::Window,
    mcp: &mut McpSession,
    open: &airk_core::service::ToolSelection,
) -> Result<()> {
    let project = fixture.projects[2];
    let mut request = json!({
        "view":"project_list","project_id":project,"classes":["change_report","activity"],
        "retention":"days_90","limit":1
    });
    let single = |request: &Value| {
        let mut request = request.clone();
        request["view"] = json!("list");
        request
    };
    let owner = owner_read(fixture, open.clone(), "read_work", &request).await?;
    let selected = window_read(fixture, window, "read_work", &request).await?;
    assert_record_mcp_refused(mcp, 40, &single(&request))?;
    assert_eq!(
        with_scoped_record_cursor(&owner)?,
        with_scoped_record_cursor(&selected)?
    );
    assert_eq!(owner["schema"], "airk.workbench.read-work-list/2");
    let first = &owner["result"];
    assert_eq!(first["records"][0]["ref"]["class"], "change_report");
    let report = &first["records"][0]["record"]["full_text"]["body"];
    assert_eq!(report["evidence"][0]["basis"], "observed_result");
    assert_eq!(
        report["evidence"][0]["references"][0]["class"],
        "selected_evidence"
    );

    let owner_cursor = record_cursor(&owner)?;
    request["cursor"] = json!(record_cursor(&selected)?);
    let selected = window_read(fixture, window, "read_work", &request).await?;
    request["cursor"] = json!(owner_cursor);
    let owner = owner_read(fixture, open.clone(), "read_work", &request).await?;
    assert_eq!(owner, selected);
    assert_record_mcp_refused(mcp, 41, &single(&request))?;
    let result = &owner["result"];
    assert_eq!(result.get("next_cursor"), Some(&Value::Null));
    let activity = &result["records"][0];
    assert_eq!(activity["ref"]["class"], "activity");
    assert_eq!(activity["record"]["full_text"]["body"]["state"], "reviewed");
    assert_eq!(
        activity["record"]["full_text"]["body"]["through_sequence"],
        7
    );

    let stale = json!({"view":"project_list","project_id":project,"classes":["brief"],"cursor":owner_cursor});
    let refused = owner_read(fixture, open.clone(), "read_work", &stale).await?;
    assert_eq!(refused["result"], json!({"reason":"cursor_expired"}));

    workbench_policy(fixture, Some(false)).await?;
    let request = json!({"view":"list","project_id":project,"classes":["activity"]});
    assert_record_mcp_refused(mcp, 42, &request)?;
    workbench_policy(fixture, Some(true)).await?;
    Ok(())
}

fn assert_record_mcp_refused(mcp: &mut McpSession, id: u64, request: &Value) -> Result<()> {
    let response = mcp.request(
        id,
        "tools/call",
        json!({"name":"read_work","arguments":request}),
    )?;
    http::assert_open_read_refused(&response)
}

fn record_cursor(packet: &Value) -> Result<String> {
    Ok(packet["result"]["next_cursor"]
        .as_str()
        .context("record continuation")?
        .to_owned())
}

// Cursor tokens authenticate their respective scope and disclosure, so each
// selection resumes its own live token. Compare every other field.
fn with_scoped_record_cursor(packet: &Value) -> Result<Value> {
    record_cursor(packet)?;
    let mut packet = packet.clone();
    packet["result"]["next_cursor"] = json!("<scope-bound cursor>");
    Ok(packet)
}

/// Read or change the loopback disclosure policy through its owner method.
async fn workbench_policy(fixture: &Fixture, full_text: Option<bool>) -> Result<Value> {
    let reply = crate::common::registry::request(
        &fixture.control,
        ControlMethod::WorkbenchRecordDisclosure { full_text },
    )
    .await?;
    ensure!(
        matches!(reply, ControlResponse::WorkbenchRecordDisclosure { .. }),
        "owner policy control refused: {}",
        serde_json::to_string(&reply)?
    );
    Ok(serde_json::to_value(reply)?)
}

async fn workbench_policy_is_owner_only(
    fixture: &Fixture,
    window: &pipe::Window,
    mcp: &mut McpSession,
    session: &mut AgentParitySession,
    index_name: &str,
) -> Result<()> {
    use airk_core::{
        service::{ToolResponseMode, ToolSelection},
        usage::ClientFamily,
    };

    const POLICY: &str = "workbench_record_disclosure";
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
    Ok(())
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

/// W4, native Admin and the bookmarked browser use the same scope grant at the
/// same revision, even when one registered member has no indexed publication.
#[tokio::test]
async fn management_scope_switches_through_browser_window_and_admin() -> Result<()> {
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
        common::group_fixture::add_subtree(&db, f.projects[0], f.indexes[2], "api")?;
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

        let window = pipe::open_window(
            &f.control,
            "management scope fixture",
            indexes.clone(),
            vec![project],
        )
        .await?;
        assert_eq!(json!(window.scope_identity), grant["scope_identity"]);
        assert_eq!(json!(window.catalog_revision), grant["catalog_revision"]);

        let arguments = json!({"index_ids":indexes,"project_ids":[project],
            "limit_per_index":8,"max_bytes":8192,"verification":"off","member_availability":"report"});
        let window_result = window_read(&f, &window, "airk_list_files", &arguments).await?;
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
            "same bookmarked browser and framed native Admin read",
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
            // A continuation belongs to the grant that admitted its first
            // page. Each browser request is admitted by itself, so a second
            // one cannot continue it, although it selects the same folder.
            first_page["tools_call"]["arguments"]["cursor"] = json!(cursor);
            let response = browser
                .send_request(browser_request(&selection, &first_page)?)
                .await?;
            assert_eq!(response.status(), 200);
            let refused: Value =
                serde_json::from_slice(&response.into_body().collect().await?.to_bytes())?;
            assert_eq!(refused["result"]["result"]["isError"], true, "{refused}");
            let refused = body(&refused["result"]["result"])?;
            assert_eq!(
                refused["error"],
                json!({"code":"combined_cursor_expired","query_replay_safe":false,
                    "query_submitted":false,"retryable":false}),
                "{refused}"
            );
            assert!(refused.get("members").is_none(), "{refused}");
            // The native Admin session holds one grant, so its pages continue.
            first_page["tools_call"]["arguments"]
                .as_object_mut()
                .context("page arguments")?
                .remove("cursor");
            let held = i2.admin("search.call", first_page.clone())?;
            let held = body(&held["result"]["result"])?;
            assert_eq!(
                held["members"][0]["result"]["paths"],
                json!(["api/policy.md"]),
                "{held}"
            );
            first_page["tools_call"]["arguments"]["cursor"] = held["cursor"].clone();
            let next = i2.admin("search.call", first_page.clone())?;
            let next = body(&next["result"]["result"])?;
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
        }
    }
    drop(browser);
    connection.await??;

    let folder = f.registrations[0].root.as_str();
    let group = f.projects[0].to_string();
    let arguments = [
        "group",
        "default",
        "--workspace",
        folder,
        "--in",
        &group,
        "--json",
    ];
    let saved = common::ctl::data(&public(&f, &arguments).await?)?;
    assert_eq!(saved["entries"][0]["folder"], json!(folder), "{saved}");
    assert_eq!(saved["entries"][0]["index_ids"], json!([]), "{saved}");
    assert_eq!(
        saved["entries"][0]["index_set_ids"],
        json!([group]),
        "{saved}"
    );
    drop(i2);
    let native =
        crate::common::registry::request(&f.control, ControlMethod::WorkspaceScopeDefaults {})
            .await?;
    assert_eq!(serde_json::to_value(native)?["entries"], saved["entries"]);
    assert_eq!(fs::read_to_string(continued)?, continued_text);
    f.assert_sources_unchanged()
}

#[tokio::test]
async fn management_workspace_defaults_cross_browser_cookie_native_and_cli() -> Result<()> {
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
    // The browser-stored default remains usable by the local owner's reads.
    let mut mcp = McpSession::start_scope(&f, http::Scope::none())?;
    let tool_args = json!({"query":"boundaryneedle","limit":32,"max_bytes":32768,"detail":true});
    let nested = format!("{folder}/nested");
    let mut agent_args = tool_args.clone();
    agent_args["workspace"] = json!(nested);
    http::assert_open_read_refused(&mcp.call(2, "find_code", agent_args)?)?;
    let workspace = airk_core::service::ToolSelection::Open {
        index_ids: Vec::new(),
        index_set_ids: Vec::new(),
        workspace: Some(nested.clone()),
    };
    let owner_body = owner_read(&f, workspace.clone(), "find_code", &tool_args).await?;
    // The default names folders 0 and 2 and the groups that hold them. The
    // first group also holds folder 1, which has no publication: it stays
    // reported and is not silently dropped.
    assert_found(
        &f,
        &owner_body,
        &[(0, ""), (0, "api"), (2, "")],
        &[(1, None)],
        &[
            (0, "api-other/policy.md", 1, "reference", None),
            (2, "api-other/policy.md", 1, "reference", None),
            (0, "api/policy.md", 1, "reference", None),
            (2, "api/policy.md", 1, "reference", None),
            (0, "impl/policy.md", 1, "reference", None),
            (2, "impl/policy.md", 1, "reference", None),
            (0, "private/policy.md", 1, "reference", None),
            (2, "private/policy.md", 1, "reference", None),
        ],
    )?;

    // The public command saves one name and replaces the browser's entry.
    let group = sets[1].to_string();
    let arguments = [
        "group",
        "default",
        "--workspace",
        folder,
        "--in",
        &group,
        "--json",
    ];
    let changed = common::ctl::data(&public(&f, &arguments).await?)?;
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
        changed["entries"].as_array().map(Vec::len),
        Some(1),
        "{changed}"
    );
    assert_eq!(changed["entries"][0]["index_ids"], json!([]), "{changed}");
    assert_eq!(
        changed["entries"][0]["index_set_ids"],
        json!([group]),
        "{changed}"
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
    let native =
        crate::common::registry::request(&f.control, ControlMethod::WorkspaceScopeDefaults {})
            .await?;
    assert_eq!(serde_json::to_value(native)?["entries"], json!([]));
    let no_default = mcp.call(
        3,
        "find_code",
        json!({"query":"boundaryneedle","workspace":nested}),
    )?;
    http::assert_open_read_refused(&no_default)?;
    let refusal = read_envelope(&f, workspace, "find_code", &tool_args).await?;
    assert_eq!(
        refusal["structuredContent"]["error"]["code"], "scope_required",
        "{refusal}"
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
        crate::common::group_fixture::take_whole_roots(
            &db,
            fixture.projects[0],
            &fixture.indexes[..2],
        )?;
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
    async fn recorded_sessions_read_metadata_under_a_window_grant() -> Result<()> {
        use airk_core::workbench_records::{Client, TrailEvent, WitnessKind};
        use airk_service::workbench_records::{RecordScope, WriteResult};

        let fixture = set_scope_fixture(false)?;
        let _service = fixture.start().await?;
        let owner = airk_service::workbench_records::bind(&fixture.control)?;
        let project = fixture.projects[0];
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

            let window = pipe::open_window(
                &fixture.control,
                "recorded session fixture",
                indexes.to_vec(),
                vec![project],
            )
            .await?;
            let mut query =
                json!({"session": session, "recording_index":member, "capture":"outline"});
            for limit in [Some(1), None] {
                if let Some(limit) = limit {
                    query["limit"] = json!(limit);
                } else {
                    query.as_object_mut().unwrap().remove("limit");
                }
                let body = window_read(&fixture, &window, "trail_query", &query).await?;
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
    async fn mcp_set_only_reads_its_exact_members() -> Result<()> {
        let fixture = set_scope_fixture(true)?;
        let _service = fixture.start().await?;
        let mut mcp = McpSession::start_scope(&fixture, http::Scope::sets([fixture.projects[0]]))?;
        let response = mcp.call_mcp(2, "find_code", json!({"query":"boundaryneedle","limit":2}))?;
        http::assert_open_read_refused(&response)?;
        let set = fixture.projects[0].to_string();
        let status = owner_read(
            &fixture,
            open_selection(&[], &[&set]),
            "airk_status",
            &json!({}),
        )
        .await?;
        assert_set_scope_members(&fixture, &status);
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
    async fn a_regranted_window_reads_the_current_catalog_and_a_replaced_scope_does_not()
    -> Result<()> {
        use crate::common::registry::request;
        use airk_core::catalog_management::{CatalogOperation, CatalogRequest};
        use airk_core::service::RequestKey;

        let fixture = set_scope_fixture(false)?;
        let _service = fixture.start().await?;
        let clock = pipe::clock(&fixture.control).await?;
        let mut window = pipe::open_window(
            &fixture.control,
            "regranted window fixture",
            fixture.indexes[..2].to_vec(),
            vec![fixture.projects[0]],
        )
        .await?;
        let first = window_read(&fixture, &window, "airk_status", &json!({})).await?;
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
            operation: CatalogOperation::RenameProject {
                id: fixture.projects[1],
                expected_definition_revision: CatalogRevision::INITIAL,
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
        pipe::regrant(&fixture.control, &mut window).await?;
        for _ in 0..2 {
            let result = window_read(&fixture, &window, "airk_status", &json!({})).await?;
            assert_set_scope_members(&fixture, &result);
            assert_eq!(
                result["selection"]["selection"]["catalog_revision"],
                json!(fresh)
            );
        }

        let mut other = window.clone();
        other.selection.index_ids = vec![fixture.indexes[2]];
        other.selection.project_ids = vec![fixture.projects[2]];
        let granted = crate::common::registry::request_for_instance(
            &fixture.control,
            ControlMethod::WindowScopeGrant {
                window_id: other.window_id,
                lease: other.lease.clone(),
                selection: other.selection.clone(),
            },
            other.service_instance,
        )
        .await?;
        let ControlResponse::WindowScopeGranted { scope_identity, .. } = granted else {
            anyhow::bail!("replacement scope: {}", serde_json::to_string(&granted)?);
        };
        assert_ne!(scope_identity, window.scope_identity);
        let replaced = window_read(&fixture, &window, "airk_status", &json!({})).await?;
        assert_eq!(
            replaced["scope_observation"]["members"][0]["index_id"],
            json!(fixture.indexes[2]),
            "{replaced}"
        );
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
        assert_eq!(page.items.len(), 2);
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
    async fn index_status_reads_a_whole_folder_with_no_group_and_with_several() -> Result<()> {
        use airk_core::scoped_reads::{ScopeObservation, SelectionOwnerKind};
        let fixture = Fixture::new(true)?;
        let index = fixture.indexes[2];
        let index_text = index.to_string();
        {
            let db = Connection::open(fixture.control.join("service-1.4.sqlite3"))?;
            db.execute("DELETE FROM group_rules WHERE index_id=?1", [&index_text])?;
        }
        let _service = fixture.start().await?;
        let mcp = McpSession::start_scope(&fixture, http::Scope::none())?;
        let endpoint = &mcp.transport.endpoint;
        for has_sets in [false, true] {
            if has_sets {
                for name in ["Status set A", "Status set B", "Status set C"] {
                    reviewed(
                        &fixture,
                        &["group", "create", name, "--member", &index_text],
                    )
                    .await?;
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
            let mut owner = owner_read(
                &fixture,
                open_selection(&[&index_text], &[]),
                "airk_status",
                &json!({}),
            )
            .await?;
            assert_eq!(
                owner.as_object_mut().unwrap().remove("read_scope"),
                Some(json!({
                    "source":"named", "index_ids":[index]
                }))
            );
            for payload in [&mut admin, &mut owner] {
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
            assert_parity(
                "whole-index status through the pipe and Admin",
                &owner,
                &admin,
            )?;
        }
        fixture.assert_sources_unchanged()
    }

    /// The owner sees the status of a folder that no agent may read.
    #[tokio::test]
    async fn admin_index_status_reads_a_folder_that_is_not_shared_with_agents() -> Result<()> {
        let fixture = Fixture::new(true)?;
        let index = fixture.indexes[2];
        {
            let db = Connection::open(fixture.control.join("service-1.4.sqlite3"))?;
            let off = "UPDATE agent_availability SET enabled=0 WHERE index_id=?1";
            assert_eq!(db.execute(off, [index.to_string()])?, 1);
        }
        let _service = fixture.start().await?;
        let endpoint = McpSession::start_scope(&fixture, http::Scope::none())?;
        let reply = browser_call(
            &fixture,
            &endpoint.transport.endpoint,
            None,
            "indexes.status",
            json!({"index_id": index}),
        )
        .await?;
        assert_eq!(reply["status"], "tool_result", "{reply}");
        let status = body(&reply["result"])?;
        assert_eq!(status["index_state"], "available", "{status}");
        assert_eq!(status["files"], 4, "{status}");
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
    async fn exhausted_worker_refusal_matches_native_browser_and_mcp() -> Result<()> {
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
        let open = open_selection(&[&index_text], &[]);
        check(
            "open read",
            &read_envelope(&fixture, open, "airk_find_code", &query).await?,
        )?;

        let mut mcp = McpSession::start_scope(&fixture, http::Scope::indexes([index]))?;
        let reply = mcp.call_mcp(2, "find_code", query.clone())?;
        http::assert_open_read_refused(&reply)?;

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
        check("Admin browser", &response["result"])?;
        fixture.assert_sources_unchanged()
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
            crate::common::group_fixture::take_whole_roots(&db, project, &[*first, *second])?;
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
        let window = pipe::open_window(
            &fixture.control,
            "review note fixture",
            vec![*first, *second],
            vec![project],
        )
        .await?;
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
        let open = open_selection(&[], &[&project_text]);
        // A list names the group it was selected through.
        let mut conflicting = serde_json::to_value(&request)?;
        conflicting["project_id"] = json!(fixture.projects[1]);
        let refused = pipe_read(&fixture, open.clone(), READ_WORK_TOOL, &conflicting).await?;
        ensure!(
            matches!(&refused, Err(refused) if refused["code"] == "scoped_read_unavailable"),
            "a list of another group was admitted: {refused:?}"
        );

        let status = owner_read(&fixture, open.clone(), "airk_status", &json!({})).await?;
        let status_members = status["publication_vector"]["members"]
            .as_array()
            .context("Records fixture publication roster")?;
        for (index, published) in [(*first, true), (*second, second_published)] {
            let member = status_members
                .iter()
                .find(|row| row["index_id"] == json!(index))
                .context("Records fixture publication member")?;
            assert_eq!(member["state"] == "published", published, "{member}");
        }

        let mut open_cursor = None;
        let mut window_cursor = None;
        let mut browser_cursor = None;
        for (position, (index, id, note_text)) in
            [first_note?, second_note?].into_iter().enumerate()
        {
            let page = |cursor: Option<String>| {
                serde_json::to_value(ProjectWorkList {
                    cursor,
                    ..request.clone()
                })
            };
            // The same group selects by its name alone on the next page.
            let owner = owner_read(
                &fixture,
                if position == 0 {
                    open.clone()
                } else {
                    open_selection(&[], &["Fictional Project 0"])
                },
                READ_WORK_TOOL,
                &page(open_cursor.take())?,
            )
            .await?;
            let owner_window = window_read(
                &fixture,
                &window,
                READ_WORK_TOOL,
                &page(window_cursor.take())?,
            )
            .await?;
            if position == 0 {
                assert_eq!(
                    with_scoped_record_cursor(&owner)?,
                    with_scoped_record_cursor(&owner_window)?
                );
            } else {
                assert_eq!(owner, owner_window);
            }
            let browser_request = page(browser_cursor.take())?;
            let browser = browser_read(
                &fixture,
                &endpoint,
                project,
                &selection,
                READ_WORK_TOOL,
                &browser_request,
            )
            .await?;
            let owner_page = &owner["result"];
            let browser_page = &browser["result"];
            for (page, disclosure) in [(owner_page, "full_text"), (browser_page, "titles_only")] {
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
            let mut owner_row = owner_page["records"][0].clone();
            assert_eq!(owner_row["record"]["full_text"]["body"]["text"], note_text);
            owner_row["record"]["full_text"] = Value::Null;
            assert_eq!(browser_page["records"][0], owner_row);
            let cursor = |page: &Value| page["next_cursor"].as_str().map(str::to_owned);
            open_cursor = cursor(owner_page);
            window_cursor = cursor(&owner_window["result"]);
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
        assert_record_mcp_refused(&mut mcp, 3, &member_request)?;
        fixture.assert_sources_unchanged()
    }

    #[tokio::test]
    async fn project_record_browsing_preserves_pages_across_native_selections() -> Result<()> {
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
        let window = pipe::open_window(
            &fixture.control,
            "record browsing fixture",
            vec![*first, *second],
            vec![project],
        )
        .await?;
        let mut mcp = McpSession::start_scope(&fixture, http::Scope::indexes([*first]))?;
        let endpoint = mcp.transport.endpoint.clone();
        let project_text = project.to_string();
        let open = open_selection(&[], &[&project_text]);
        let mut input = json!({"view":"project_list","project_id":project,"limit":3});
        let owner = owner_read(&fixture, open.clone(), "read_work", &input).await?;
        let selected = window_read(&fixture, &window, "read_work", &input).await?;
        assert_eq!(
            with_scoped_record_cursor(&owner)?,
            with_scoped_record_cursor(&selected)?
        );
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
        let owner_cursor = record_cursor(&owner)?;
        let window_cursor = record_cursor(&selected)?;
        let browser_cursor = record_cursor(&browser)?;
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
        let next = |cursor: &str| {
            let mut next = input.clone();
            next["cursor"] = json!(cursor);
            next
        };
        let (owner_next, window_next) = (next(&owner_cursor), next(&window_cursor));
        let owner = owner_read(&fixture, open.clone(), "read_work", &owner_next).await?;
        assert_eq!(
            owner,
            window_read(&fixture, &window, "read_work", &window_next).await?
        );
        let fresh = json!({"view":"project_list","project_id":project,"limit":4});
        let fresh = owner_read(&fixture, open.clone(), "read_work", &fresh).await?;
        let fresh_result = &fresh["result"];
        let fresh_rows = fresh_result["records"]
            .as_array()
            .context("fresh owner records")?;
        assert_eq!(fresh_rows.len(), 4);
        assert_eq!(fresh_result["next_cursor"], Value::Null);
        assert_eq!(
            owner,
            json!({"schema":"airk.workbench.read-work-list/2","result":{"project_id":project,
                "disclosure":"full_text","records":&fresh_rows[3..],"next_cursor":null}})
        );
        let row = &owner["result"]["records"][0];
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
        let mut filter_request =
            json!({"view":"project_list","project_id":project,"classes":["brief"],"limit":2});
        let filtered_owner =
            owner_read(&fixture, open.clone(), "read_work", &filter_request).await?;
        let filtered_window = window_read(&fixture, &window, "read_work", &filter_request).await?;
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
        for page in [&filtered_owner, &filtered_window, &filtered_browser] {
            assert_eq!(page["result"]["records"], expected_omissions);
        }
        filter_request["cursor"] = json!(record_cursor(&filtered_owner)?);
        let terminal_owner =
            owner_read(&fixture, open.clone(), "read_work", &filter_request).await?;
        filter_request["cursor"] = json!(record_cursor(&filtered_window)?);
        assert_eq!(
            terminal_owner,
            window_read(&fixture, &window, "read_work", &filter_request).await?
        );
        filter_request["cursor"] = json!(record_cursor(&filtered_browser)?);
        let terminal = |disclosure| {
            json!({
                "schema":"airk.workbench.read-work-list/2","result":{
                    "project_id":project,"disclosure":disclosure,"records":[],"next_cursor":null
                }
            })
        };
        assert_eq!(terminal_owner, terminal("full_text"));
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

        let expired = json!({"schema":"airk.workbench.read-work-list/2","result":{"reason":"cursor_expired"}});
        let other = pipe::open_window(
            &fixture.control,
            "another record browsing fixture",
            vec![*first, *second],
            vec![project],
        )
        .await?;
        assert_eq!(other.scope_identity, window.scope_identity);
        assert_eq!(
            window_read(&fixture, &other, "read_work", &window_next).await?,
            expired
        );
        // An open read cannot take over a window cursor.
        assert_eq!(
            owner_read(&fixture, open.clone(), "read_work", &window_next).await?,
            expired
        );

        let window = other;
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
        issued_request["cursor"] = json!(record_cursor(&issued["structuredContent"])?);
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
        // The same scope at the same catalog revision is a new grant.
        let regranted = crate::common::registry::request_for_instance(
            &fixture.control,
            ControlMethod::WindowScopeGrant {
                window_id: window.window_id,
                lease: window.lease.clone(),
                selection: window.selection.clone(),
            },
            window.service_instance,
        )
        .await?;
        assert!(matches!(
            regranted,
            ControlResponse::WindowScopeGranted { scope_identity, .. }
                if scope_identity == window.scope_identity
        ));
        assert_eq!(
            window_read(&fixture, &window, "read_work", &issued_request).await?,
            expired
        );

        let blocked = browser_read(
            &fixture,
            &endpoint,
            project,
            &selection,
            "read_work",
            &owner_next,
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
            operation: CatalogOperation::RenameProject {
                id: fixture.projects[1],
                expected_definition_revision: CatalogRevision::INITIAL,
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

    #[tokio::test]
    async fn browser_and_open_find_code_keep_the_same_group_membership() -> Result<()> {
        let fixture = Fixture::with_agent_code(true, true)?;
        let _service = fixture.start().await?;
        at_rest(&fixture, &[2]).await?;
        let index = fixture.indexes[2];
        let project = fixture.projects[2];
        let set = project.to_string();
        let clock = pipe::clock(&fixture.control).await?;
        let mut mcp = McpSession::start_configured(&fixture, &set)?;
        let endpoint = mcp.transport.endpoint.clone();
        let arguments = json!({"query":"wb_probe","kind":"definition","response_mode":"full"});
        let owner = read_envelope(
            &fixture,
            open_selection(&[], &[&set]),
            "airk_find_code",
            &arguments,
        )
        .await?;
        http::assert_open_read_refused(&mcp.call_mcp(2, "find_code", arguments.clone())?)?;
        let admin = browser(&fixture, &endpoint, project, "search.call", json!({
            "selection":{"namespace":clock.namespace, "expected_catalog_revision":clock.revision,
                "index_ids":[index],"project_ids":[project]},
            "method":{"tools_call":{"tool":"airk_find_code","arguments":arguments,
                "selection":"admin","response_mode":"full","usage_client":"unknown"}}
        })).await?;
        assert_eq!(admin["status"], "tool_result", "{admin}");
        // Admin selects the folder and its group, the owner names the group.
        // Both reach the one whole folder and the one definition in it.
        let (admin, owner) = (body(&admin["result"])?, body(&owner)?);
        for found in [&admin, &owner] {
            assert_found(
                &fixture,
                found,
                &[(2, "")],
                &[],
                &[(2, "api/probe.rs", 2, "definition", Some("wb_probe"))],
            )?;
        }
        assert_same_answer_from_two_bases("Admin and open Find Code", &admin, &owner)?;
        fixture.assert_sources_unchanged()
    }

    #[tokio::test]
    async fn a_dated_source_read_keeps_its_native_witness() -> Result<()> {
        use sha2::{Digest, Sha256};
        let fixture = Fixture::with_runtime_topology(true, 3, None, false, false, true)?;
        let _service = fixture.start().await?;
        let index_name = fixture.indexes[2].to_string();
        let path = "api/probe.rs";
        let source = Path::new(&fixture.registrations[2].root).join(path);
        let saved = fs::read(&source)?;
        let hash = Sha256Digest::from_bytes(Sha256::digest(&saved).into()).to_string();
        let open = open_selection(&[&index_name], &[]);
        let unwrap = |raw: Value| -> Result<Value> {
            if raw["schema"] == "airk.combined-read/1" {
                member_body(&raw, &raw["members"][0])
            } else {
                Ok(raw)
            }
        };
        let read = async |tool: &str, arguments: Value| -> Result<Value> {
            unwrap(owner_read(&fixture, open.clone(), tool, &arguments).await?)
        };
        let info = read("airk_file_info", json!({"path":path})).await?;
        let revision = info["read"]["publication"]["token"]
            .as_str()
            .context("native source publication")?;
        let dated = |verification: &str, hash: &str| {
            json!({"path":path,"revision":revision,"known_hash":hash,
                "follow_moves":false,"verification":verification})
        };
        let verified = read("airk_file_info", dated("report", &hash)).await?;
        assert_eq!(verified["content_hash"], hash);
        assert_eq!(verified["line_basis"], info["line_basis"]);
        assert_eq!(verified["source"], info["source"]);
        assert_eq!(verified["read"]["publication"], info["read"]["publication"]);
        assert_eq!(
            verified["source_verification"]["sources"][0]["state"],
            "matched"
        );

        let mut lines = dated("report", &hash);
        lines["start_line"] = json!(1);
        lines["end_line"] = json!(1);
        let opened = read("airk_read_file", lines).await?;
        assert_eq!(opened["read"]["resolved_path"], path);
        assert_eq!(opened["hits"][0]["citation"]["start_line"], 1);
        assert_eq!(opened["hits"][0]["citation"]["content_hash"], hash);
        assert_eq!(
            opened["source_verification"]["sources"][0]["state"],
            "matched"
        );

        let refused = async |arguments: Value| -> Result<String> {
            match pipe_read(&fixture, open.clone(), "airk_file_info", &arguments).await? {
                Err(refused) => Ok(refused.to_string()),
                Ok(envelope) => {
                    ensure!(envelope["isError"] == true, "not refused: {envelope}");
                    Ok(envelope.to_string())
                }
            }
        };
        refused(dated("report", &"ff".repeat(32))).await?;

        fs::write(&source, b"// Saved bytes changed after indexing.\n")?;
        let changed = read("airk_file_info", dated("report", &hash)).await?;
        assert_eq!(
            changed["source_verification"]["sources"][0]["state"],
            "mismatch"
        );
        assert_eq!(
            changed["source_verification"]["sources"][0]["expected_hash"],
            hash
        );
        let unmet = refused(dated("require", &hash)).await?;
        assert!(unmet.contains("verification_required_unmet"), "{unmet}");
        Ok(())
    }

    #[cfg(all(windows, debug_assertions, feature = "test-i4-fixture"))]
    #[test]
    fn isolated_i4_recipe_routes_compare_browser_and_window() -> Result<()> {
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
        let window = fixture
            .window_for(&SessionScope {
                project_ids: vec![project],
                index_ids: Some(vec![index]),
            })
            .await?;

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
        let owner = crate::common::registry::request(
            &fixture.control,
            serde_json::from_value(json!({"workbench_records_owner":{"request":{
                "action":"recipe","scope":{"index_id":index,"roots":[]},"request":request
            }}}))?,
        )
        .await?;
        let ControlResponse::WorkbenchRecords { result: owner } = owner else {
            anyhow::bail!("owner save refused: {}", serde_json::to_string(&owner)?);
        };
        ensure!(
            browser_receipt == owner && browser_receipt["status"] == "saved",
            "browser and owner returned different save receipts"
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
        let owner_list = window_read(fixture, &window, "read_work", &project_list).await?;
        assert_eq!(owner_list["result"]["disclosure"], "full_text");
        assert_eq!(owner_list["result"]["records"][0]["ref"], reference);
        assert_eq!(
            owner_list["result"]["records"][0]["record"]["full_text"]["body"],
            json!({"class":"saved_query","recipe":recipe})
        );
        assert_eq!(
            owner_list,
            owner_read(
                fixture,
                open_selection(&[&index.to_string()], &[]),
                "read_work",
                &project_list,
            )
            .await?
        );
        let saved = window_read(
            fixture,
            &window,
            "read_work",
            &json!({"ref":reference,"view":"detail"}),
        )
        .await?;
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
            "browser and window returned different complete saved queries"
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
        // The record keeps its retired exclusion, and running it is refused by
        // name instead of searching more than the saved search did.
        let refused = browser_read(
            fixture,
            &endpoint,
            destination,
            &destination_scope,
            "airk_search",
            args,
        )
        .await?;
        ensure!(
            refused["error"]["code"] == "recipe_filter_unsupported"
                && refused["error"]["retryable"] == false
                && refused.get("hits").is_none(),
            "a saved exclusion was not refused: {refused}"
        );
        let runnable = |inputs: &Value| -> Result<Value> {
            let mut inputs = inputs.clone();
            inputs
                .as_object_mut()
                .context("saved inputs")?
                .remove("exclude_path_prefix")
                .context("saved exclusion")?;
            Ok(inputs)
        };
        let mut destination_read = browser_read(
            fixture,
            &endpoint,
            destination,
            &destination_scope,
            "airk_search",
            &runnable(args)?,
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
            &runnable(&recipe["inputs"])?,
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
            common::native::drop_freshness_report_time(
                response.as_object_mut().context("destination read")?,
            );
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

        eprintln!("native owner, browser and window saved-query comparison completed");
        Ok(())
        }.await;
        if let Err(error) = &saved_query {
            eprintln!("saved query comparison failed: {error:#}");
        }
        use airk_core::scoped_reads::{ScopeObservation, SelectionOwnerKind};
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
            let selected = window_read(fixture, &window, "airk_parse", &request).await?;
            compare_guides(guide, &preview, &selected)?;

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
            let selected = window_read(fixture, &window, "airk_parse", &execute).await?;
            compare_guides(guide, &browser, &selected)?;
            eprintln!("complete {guide} preview and execution compared across browser and window");
            if guide == "airk.core/explain" {
                explained = Some((request, preview, execute, browser));
            }
        }

        let (request, preview, execute, receipt) = explained.context("Explain receipt missing")?;
        let pages = json!([
            {"request":request,"response":preview},
            {"request":execute,"response":receipt}
        ]);
        for format in ["json", "markdown"] {
            let export = json!({"schema":"airk.workbench.export-request/1","kind":"evidence",
                "format":format,"selection":{"mode":"complete"},"pages":pages});
            let web = browser(
                fixture,
                &endpoint,
                project,
                "workbench.result.export",
                export,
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
    async fn retained_exports_keep_their_pages_rows_and_refusals() -> Result<()> {
        let fixture = Fixture::with_runtime_topology(true, 3, None, false, false, true)?;
        let _service = fixture.start().await?;
        let index = fixture.indexes[2];
        let project = fixture.projects[2];
        let clock = pipe::clock(&fixture.control).await?;
        let selection = json!({"namespace":clock.namespace,"expected_catalog_revision":clock.revision,
            "index_ids":[index],"project_ids":[project]});
        let native = McpSession::start_scope(&fixture, http::Scope::indexes([index]))?;
        let endpoint = native.transport.endpoint.clone();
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
            let input = json!({"query":name,"mode":"lexical","limit":4,"verification":"off",
                "project_ids":[project],"index_ids":[index]});
            let request = json!({"selection":selection,"method":{"tools_call":{
                "tool":"airk_search","arguments":input,"selection":"admin",
                "response_mode":"full","usage_client":"unknown"
            }}});
            let response =
                browser(&fixture, &endpoint, project, "search.call", request.clone()).await?;
            assert_eq!(response["status"], "tool_result", "{response}");
            assert_eq!(
                response["result"]["structuredContent"]["schema"], "airk.combined-read/1",
                "{response}"
            );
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
    async fn model_free_full_reads_preserve_native_order_and_scope() -> Result<()> {
        use airk_core::{
            agent_assist::settings::{MAX_FILE_BYTES, SETTINGS_FILE, SettingChange, SettingsApply},
            scoped_reads::{ScopeObservation, SelectionOwnerKind},
        };

        let fixture = Fixture::with_agent_code(true, true)?;
        let retired_key = "workbench.scoring.search";
        airk_ipc::private_record::write_private(
            &fixture.control,
            SETTINGS_FILE,
            br#"{"workbench.scoring.search":false}"#,
            MAX_FILE_BYTES,
            false,
        )?;
        #[cfg(windows)]
        let cache = fixture.launch_root()?.join("cache");
        #[cfg(windows)]
        assert!(cache.read_dir()?.next().is_none());
        let _service = fixture.start().await?;
        at_rest(&fixture, &[2]).await?;
        let index = fixture.indexes[2];
        let project = fixture.projects[2];
        let set = project.to_string();
        let clock = pipe::clock(&fixture.control).await?;
        let selection = json!({"namespace":clock.namespace,
            "expected_catalog_revision":clock.revision,"index_ids":[index],"project_ids":[project]});
        let mut mcp = McpSession::start_configured(&fixture, &set)?;
        let endpoint = mcp.transport.endpoint.clone();
        let settings = crate::common::registry::request(
            &fixture.control,
            ControlMethod::AgentSettings {
                section: String::new(),
            },
        )
        .await?;
        let ControlResponse::AgentSettings { document } = settings else {
            anyhow::bail!("old settings prevented an ordinary settings read");
        };
        assert!(
            document
                .problems
                .iter()
                .any(|p| p.key == retired_key && p.code == "unknown_key")
        );
        let applied = crate::common::registry::request(
            &fixture.control,
            ControlMethod::AgentSettingsApplyOwner {
                request: SettingsApply {
                    expected_revision: document.revision,
                    section: String::new(),
                    changes: vec![SettingChange {
                        key: retired_key.into(),
                        value: Some(json!(true)),
                    }],
                    restore_all: false,
                    remove_section: false,
                },
            },
        )
        .await?;
        assert!(
            matches!(applied, ControlResponse::Failure { ref code } if code == "settings_unknown_key")
        );
        for bookmark in [None, Some(project)] {
            let (status, refusal) = browser_exchange(
                &fixture,
                &endpoint,
                bookmark,
                "workbench.scoring_status",
                json!({}),
            )
            .await?;
            assert_eq!(
                (status.as_u16(), &refusal["error"]["code"]),
                (404, &json!("admin_operation_unknown"))
            );
        }

        for (id, tool, input) in [
            (
                2,
                "find_code",
                json!({"query":"wb_probe","kind":"definition","response_mode":"full"}),
            ),
            (
                3,
                "search",
                json!({"query":"wb_probe","mode":"lexical","verification":"off",
                "index_ids":[index],"project_ids":[project]}),
            ),
        ] {
            let name = format!("airk_{tool}");
            let native = pipe_read(&fixture, open_selection(&[], &[&set]), &name, &input)
                .await?
                .map_err(|refusal| anyhow::anyhow!("native {tool} refused: {refusal}"))?;
            let public_tool = if tool == "search" {
                "search_passages"
            } else {
                "find_code"
            };
            let public = mcp.call_mcp(id, public_tool, input.clone())?["result"].clone();
            let admin = browser(
                &fixture,
                &endpoint,
                project,
                "search.call",
                json!({
                    "selection":selection, "method":{"tools_call":{"tool":name,"arguments":input,
                        "selection":"admin","response_mode":"full","usage_client":"unknown"}}
                }),
            )
            .await?;
            assert_eq!(admin["status"], "tool_result", "{admin}");
            let replies = [
                (&native, SelectionOwnerKind::Agent),
                (&admin["result"], SelectionOwnerKind::Admin),
            ];
            // Trim's loopback owner refuses evidence before admission. Passage
            // search is outside the public catalog and refuses even earlier.
            let (code, message) = if tool == "search" {
                (
                    "UNKNOWN_TOOL",
                    "Use the tools/list catalog. Other AIRK operations are available through airk.",
                )
            } else {
                (
                    "scoped_read_unavailable",
                    "Open read refused: scoped_read_unavailable.",
                )
            };
            let refusal = json!({"error": {"code": code, "message": message}});
            let text = public
                .pointer("/content/0/text")
                .and_then(Value::as_str)
                .context("MCP refusal text")?;
            assert_eq!(serde_json::from_str::<Value>(text)?, refusal);
            assert_eq!(
                public,
                json!({
                    "content": [{"type": "text", "text": text}],
                    "structuredContent": refusal,
                    "isError": true
                })
            );
            let mut expected = None;
            for (envelope, owner) in replies {
                assert_eq!(envelope["isError"], false, "{tool} {owner:?}: {envelope}");
                assert!(
                    envelope["_meta"]
                        .get("airk.workbench.search-scoring/1")
                        .is_none()
                );
                if tool == "find_code" {
                    let found = body(envelope)?;
                    assert_found(
                        &fixture,
                        &found,
                        &[(2, "")],
                        &[],
                        &[(2, "api/probe.rs", 2, "definition", Some("wb_probe"))],
                    )?;
                    if let Some(expected) = &expected {
                        assert_same_answer_from_two_bases(
                            "native and Admin Find Code",
                            &found,
                            expected,
                        )?;
                    } else {
                        expected = Some(found);
                    }
                    continue;
                }
                let mut normalized = current_envelope_copy(envelope, false)?;
                let payload = &mut normalized["structuredContent"];
                assert_eq!(payload["read_scope"], Value::Null, "{tool} {owner:?}");
                let scope_pointer = {
                    assert_eq!(payload["selection"]["index_ids"], json!([index]));
                    assert_eq!(payload["selection"]["project_ids"], json!([project]));
                    assert!(
                        payload["ranking"]
                            .as_array()
                            .is_some_and(|rows| !rows.is_empty())
                    );
                    let origin = airk_core::combined_reads::materialize_ranked_origin(
                        payload,
                        &payload["ranking"][0],
                    )?;
                    assert_eq!(origin.source_relative_path, "api/probe.rs");
                    let delivered = &payload["delivery_observation"]["receipt"]["scope_identity"];
                    assert_eq!(&payload["publication_vector"]["authority"], delivered);
                    let selection =
                        &payload["members"][0]["result"]["scope_observation"]["selection"];
                    assert_eq!(&payload["selection"]["selection"], selection);
                    payload["selection"]["selection"]["owner"] = json!("<delivery-owner>");
                    payload["selection"]["selection"]["scope_identity"] = json!("<delivery-scope>");
                    // These authenticated digests bind each owner grant. All
                    // membership, provenance and publication fields compare.
                    for pointer in [
                        "/selection/identity",
                        "/publication_vector/authority",
                        "/delivery_observation/receipt/scope_identity",
                        "/members/0/result/source_verification/scope_digest",
                        "/members/0/result/source_verification/selection_digest",
                    ] {
                        if let Some(binding) = payload.pointer_mut(pointer) {
                            let _: Sha256Digest = serde_json::from_value(binding.take())?;
                        }
                    }
                    "/members/0/result/scope_observation"
                };
                let observed = payload
                    .pointer_mut(scope_pointer)
                    .context("scope observation")?;
                let scope: ScopeObservation = serde_json::from_value(observed.clone())?;
                scope.validate()?;
                assert_eq!(scope.selection.owner, owner);
                assert_eq!(scope.selection.catalog_revision, clock.revision);
                assert_eq!(scope.members.len(), 1);
                assert_eq!(scope.members[0].index_id, index);
                assert_eq!(scope.members[0].memberships.len(), 1);
                assert_eq!(scope.members[0].memberships[0].project_id, project);
                observed["selection"]["owner"] = json!("<delivery-owner>");
                observed["selection"]["scope_identity"] = json!("<delivery-scope>");
                observed["fingerprint"] = json!("<delivery-fingerprint>");
                normalized["content"][0]["text"] = normalized["structuredContent"].clone();
                if let Some(expected) = &expected {
                    if let Some(difference) = first_difference(&normalized, expected, "") {
                        anyhow::bail!("{tool} {owner:?}: {difference}");
                    }
                } else {
                    expected = Some(normalized);
                }
            }
        }
        // This fresh fixture has no indexing work or recording activity.
        // The documented ordinary reservations account for every charged byte.
        let resources =
            crate::common::registry::request(&fixture.control, ControlMethod::Resources).await?;
        let ControlResponse::Resources { observation, .. } = resources else {
            anyhow::bail!("missing service resource snapshot");
        };
        assert_eq!(observation.running_jobs, 0);
        let watcher_bytes =
            (observation.detected_memory_bytes.unwrap_or(8 << 30) / 64).clamp(128 << 20, 768 << 20);
        let project_bytes = (observation.resident_workers as u64) * (512 << 20);
        assert_eq!(
            observation.memory_reserved_bytes,
            (32 << 20) + watcher_bytes + project_bytes
        );
        #[cfg(windows)]
        assert!(cache.read_dir()?.next().is_none());
        fixture.assert_sources_unchanged()
    }

    #[tokio::test]
    async fn workbench_surface_closure_compares_native_browser_and_mcp() -> Result<()> {
        let fixture = Fixture::with_runtime_topology(true, 3, None, false, false, true)?;
        let _service = fixture.start().await?;
        at_rest(&fixture, &[2]).await?;
        set_agent_tool(&fixture.control, "tools.related.enabled", true).await?;
        let project = fixture.projects[2];
        let index = fixture.indexes[2];
        let index_name = index.to_string();
        let project_id = project.to_string();
        let clock = pipe::clock(&fixture.control).await?;
        let selection = json!({"namespace":clock.namespace,"expected_catalog_revision":clock.revision,
        "index_ids":[index],"project_ids":[project]});
        let window = pipe::open_window(
            &fixture.control,
            "surface closure fixture",
            vec![index],
            vec![project],
        )
        .await?;
        let open = open_selection(&[&index_name], &[]);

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
        let shown =
            common::ctl::data(&public(&fixture, &["group", "show", &project_id, "--json"]).await?)?;
        assert_eq!(shown["group"]["id"], json!(project), "{shown}");
        let missing =
            QueryProjectId::from_identity(Incarnation::from_bytes([0xfa; 16])).to_string();
        common::ctl::error(&public(&fixture, &["group", "show", &missing, "--json"]).await?)?;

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
        let selected = window_read(&fixture, &window, "read_work", &detail).await?;
        let owner_record = owner_read(&fixture, open.clone(), "read_work", &detail).await?;
        assert_eq!(published, selected);
        assert_eq!(selected, owner_record);
        assert_eq!(
            owner_record["result"]["record"]["full_text"]["body"]["text"],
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
        let selected = window_read(&fixture, &window, "trail_query", &trail).await?;
        let owner_trail = owner_read(&fixture, open.clone(), "trail_query", &trail).await?;
        assert_eq!(browser_trail, owner_trail);
        assert_eq!(selected, owner_trail);
        assert_eq!(owner_trail["result"]["events"].as_array().unwrap().len(), 1);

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
            http::assert_open_read_refused(&mcp.call_mcp(id, advertised, input.clone())?)?;
            let refused = mcp.call_mcp(id + 1, native, input.clone())?;
            assert_eq!(
                refused["result"]["structuredContent"]["error"]["code"], "UNKNOWN_TOOL",
                "{native}: {refused}"
            );
            if matches!(advertised, "find_code" | "related_code") {
                use airk_core::scoped_reads::{ScopeObservation, SelectionOwnerKind};

                let mut web =
                    browser_read(&fixture, &endpoint, project, &selection, native, &input).await?;
                let mut selected = window_read(&fixture, &window, native, &input).await?;
                if advertised == "find_code" {
                    for found in [&web, &selected] {
                        assert_found(
                            &fixture,
                            found,
                            &[(2, "")],
                            &[],
                            &[(2, "api/probe.rs", 2, "definition", Some("wb_probe"))],
                        )?;
                    }
                    assert_parity("Find Code in the browser and a window", &web, &selected)?;
                    continue;
                }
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
                assert_parity(&format!("{native} browser and window"), &web, &selected)?;
            }
        }
        let help = json!({"topic":"workbench-feedback"});
        let scoped_help = mcp.call_mcp(50, "airk_help", help.clone())?;
        http::assert_open_read_refused(&scoped_help)?;
        let mut release_help = McpSession::start_scope(&fixture, http::Scope::none())?;
        let guide = workbench_mcp(&mut release_help, 50, "airk_help", &help)?;
        assert_eq!(guide["topic"], "workbench-feedback");
        assert_eq!(
            guide,
            owner_read(
                &fixture,
                airk_core::service::ToolSelection::Unselected {},
                "airk_help",
                &help
            )
            .await?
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
