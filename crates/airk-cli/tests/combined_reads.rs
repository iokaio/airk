// SPDX-License-Identifier: Apache-2.0
//! Actual native readers and CLI/MCP transports over an isolated authority-1
//! component-format fixture. This is not Genesis or installer qualification.
mod common;
use common::{
    ctl::{Ctl, FixtureDiscovery},
    http, read_retry, set_agent_tool,
};
#[path = "combined_reads/permanent_trim.rs"]
mod permanent_trim;

#[path = "combined_reads/retention.rs"]
mod retention;

mod combined_reads {
    #[cfg(all(windows, debug_assertions, feature = "test-i4-fixture"))]
    mod agent_tools;
    #[cfg(all(windows, debug_assertions, feature = "test-i4-fixture"))]
    mod agent_usage;
    #[cfg(all(windows, debug_assertions, feature = "test-i4-fixture"))]
    mod console_projects;
    #[cfg(all(windows, debug_assertions, feature = "test-i4-fixture"))]
    pub(super) mod evidence_delivery;
    #[cfg(all(windows, debug_assertions, feature = "test-i4-fixture"))]
    mod evidence_map;
    #[cfg(all(windows, debug_assertions, feature = "test-i4-fixture"))]
    mod evidence_overview;
    #[cfg(all(windows, debug_assertions, feature = "test-i4-fixture"))]
    mod evidence_scenarios;
    pub(crate) mod fixture_changes;
    #[cfg(all(windows, debug_assertions, feature = "test-i4-fixture"))]
    mod folder_retirement;
    #[cfg(all(windows, debug_assertions, feature = "test-i4-fixture"))]
    mod freshness;
    #[cfg(all(windows, debug_assertions, feature = "test-i4-fixture"))]
    pub(super) mod management_evidence;
    #[cfg(all(windows, debug_assertions, feature = "test-i4-fixture"))]
    mod management_help;
    mod management_runtime;
    #[cfg(all(windows, debug_assertions, feature = "test-i4-fixture"))]
    mod renamed_exclusion;
    #[cfg(all(windows, debug_assertions, feature = "test-i4-fixture"))]
    mod ui_review;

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
        let discovery = fixture.discovery();
        use airkctl::contract::{I2_CONTRACT, SESSION_PROTOCOL};
        let listener = std::net::TcpListener::bind((std::net::Ipv4Addr::LOCALHOST, 0))?;
        let stream = std::net::TcpStream::connect(listener.local_addr()?)?;
        stream.set_read_timeout(Some(Duration::from_secs(30)))?;
        stream.set_write_timeout(Some(Duration::from_secs(30)))?;
        let (server, _) = listener.accept()?;
        let reader = server.try_clone()?;
        let mut options =
            airkctl::cli::session::Options::new(env!("CARGO_PKG_VERSION"), "0".repeat(64));
        options.control_root = Some(fixture.control.clone());
        options.full_responses = full_responses;
        options.capabilities = vec!["window-scope/1".into(), "admin-management/1".into()];
        let command_discovery = discovery.clone();
        let options = options.with_fixture_discovery(move || command_discovery());
        let thread = std::thread::spawn(move || {
            airkctl::install::with_fixture_discovery(
                move || discovery(),
                || airkctl::cli::session::serve_streams(reader, server, options),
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
        let args = json!({"query":query,"limit":24});
        let mut found = false;
        for folder in members {
            let index = fixture.indexes[folder].to_string();
            let mut mcp = McpSession::start_configured(&fixture, &index)?;
            let value = body(&mcp.call_mcp(id, "search", args.clone())?["result"])?;
            assert_eq!(value["status"]["members"][0]["index_id"], index, "{value}");
            found |= value["result"]["output"]["results"]
                .as_array()
                .context("search results")?
                .iter()
                .any(|row| row["path"] == expected);
            let excluded = mcp.call_mcp(id + 100, "search_passages", args.clone())?;
            http::assert_open_read_refused(&excluded)?;
        }
        ensure!(found, "{role} search missing {expected}");
    }
    Ok(())
}

#[tokio::test]
async fn native_refusals_and_help_continuations_are_preserved() -> Result<()> {
    let fixture = Fixture::with_indexes(false, 3)?;
    let _service = fixture.start().await?;
    set_agent_tool(&fixture.control, "tools.related.enabled", true).await?;
    let index = fixture.indexes[0].to_string();
    let mut mcp = McpSession::start_configured(&fixture, &index)?;
    let request = json!({"base":{"kind":"named","name":index},
        "operation":{"op":"search","input":{"query":"boundaryneedle"}},
        "limits":{"max_bytes":1},
        "usage_client":"unknown",
        "read_attempt":crate::common::registry::read_attempt(Instant::now() + Duration::from_secs(60))?});
    let response = crate::common::registry::request(
        &fixture.control,
        ControlMethod::EvidenceRead {
            request: Box::new(serde_json::from_value(request)?),
        },
    )
    .await?;
    let ControlResponse::EvidenceReadFailed { error: refusal } = response else {
        anyhow::bail!(
            "invalid owner read returned: {}",
            serde_json::to_value(&response)?
        );
    };
    assert_eq!(refusal.code, "invalid_arguments");
    for (id, tool, arguments) in [
        (11, "search", json!({"query":"boundaryneedle","limit":0})),
        (12, "search", json!({"query":"   ","kind":"definition"})),
        (
            13,
            "related_code",
            json!({"target":"   ","focus":"callers"}),
        ),
    ] {
        let reply = mcp.call_mcp(id, tool, arguments)?;
        assert_eq!(reply["result"]["isError"], true, "{reply}");
        assert_eq!(
            body(&reply["result"])?["error"]["code"],
            "invalid_arguments",
            "{reply}"
        );
        assert_eq!(
            body(&reply["result"])?["error"]["retryable"],
            false,
            "{reply}"
        );
    }

    // Help is available without a folder. Its page and the endpoint definition
    // use the same advertised schema, including when the reader resumes.
    let help = async |args: &Value| {
        read_envelope(&fixture, open_selection(&[], &[]), "airk_help", args).await
    };
    let mut help_mcp = McpSession::start_scope(&fixture, http::Scope::none())?;
    let catalog = help_mcp.request(19, "tools/list", json!({}))?;
    let offered = catalog["result"]["tools"]
        .as_array()
        .and_then(|tools| tools.iter().find(|tool| tool["name"] == "search"))
        .context("search is not offered")?;
    let mut texts = Vec::new();
    let mut request = 20;
    let mut saw_continuation = false;
    for first_line in [1, 3] {
        let mut start_line = first_line;
        let mut total_lines = None;
        let mut pages = Vec::new();
        loop {
            ensure!(
                pages.len() < 16,
                "too many Help pages from line {first_line}"
            );
            let args = json!({"tool":"search","max_bytes":4096,"start_line":start_line});
            let local = help(&args).await?;
            assert_ne!(local["isError"], true, "{local}");
            let local = body(&local)?;
            let remote = help_mcp.call_mcp(request, "airk_help", args)?;
            request += 1;
            assert_ne!(remote["result"]["isError"], true, "{remote}");
            assert_parity("MCP release Help", &body(&remote["result"])?, &local)?;
            assert_eq!(local["start_line"], start_line, "{local}");

            let total = local["total_lines"].as_u64().context("Help total lines")?;
            assert_eq!(total, *total_lines.get_or_insert(total), "{local}");
            let end_line = local["end_line"].as_u64().context("Help end line")?;
            assert!((start_line..=total).contains(&end_line), "{local}");
            let content = local["content"].as_str().context("Help text")?;
            assert_eq!(
                content.split('\n').count() as u64,
                end_line - start_line + 1
            );
            pages.push(content.to_owned());

            let next_line = local.get("next_line").context("Help next line")?;
            assert_eq!(local["truncated"], !next_line.is_null(), "{local}");
            if next_line.is_null() {
                assert_eq!(end_line, total, "{local}");
                break;
            }
            assert!(end_line < total, "{local}");
            start_line = next_line.as_u64().context("Help continuation line")?;
            assert_eq!(start_line, end_line + 1, "{local}");
        }
        saw_continuation |= pages.len() > 1;
        texts.push(pages.join("\n"));
    }
    assert!(saw_continuation, "search Help never needed a second page");
    assert_eq!(
        &serde_json::from_str::<Value>(&texts[0])?,
        offered,
        "Help does not describe the offered tool"
    );
    let remaining: Vec<_> = texts[0].lines().skip(2).collect();
    assert_eq!(texts[1], remaining.join("\n"));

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
    for include_unpublished in [false, true] {
        let fixture = Fixture::with_runtime_topology(false, 3, None, false, false, true)?;
        let group = fixture.projects[0].to_string();
        {
            let db = Connection::open(fixture.control.join("service-1.4.sqlite3"))?;
            common::group_fixture::add_subtree(&db, fixture.projects[0], fixture.indexes[2], "")?;
            if !include_unpublished {
                db.execute(
                    "DELETE FROM group_rules WHERE project_id=?1 AND index_id=?2",
                    params![group, fixture.indexes[1].to_string()],
                )?;
            }
        }
        let _service = fixture.start().await?;
        at_rest(&fixture, &[0, 2]).await?;
        let arguments = json!({"query":"wb_probe","kind":"definition"});
        let owner = common::native::owner_evidence(
            &fixture.control,
            &group,
            json!({"op":"search","input":arguments}),
            None,
            None,
        )
        .await?
        .map_err(|error| anyhow::anyhow!("group search refused: {error:?}"))?;
        let mut mcp = McpSession::start_configured(&fixture, &group)?;
        let network = mcp.call_mcp(2, "search", arguments.clone())?;
        let agent = agent_parity_body(&network["result"])?;
        assert_eq!(
            agent,
            agent_parity_body(&mcp.pipe(&fixture, "search", &arguments).await?)?
        );
        assert_eq!(agent["result"], serde_json::to_value(&owner.result)?);
        let rows = agent["result"]["output"]["results"]
            .as_array()
            .context("definitions")?;
        assert_eq!(rows.len(), 2);
        for (folder, line) in [(0, 1), (2, 2)] {
            let at = place(&fixture, folder, "api/probe.rs");
            let row = rows
                .iter()
                .find(|row| row["at"] == at)
                .context("definition lost its origin")?;
            assert_eq!(row["citation"]["at"], at);
            assert_eq!(
                row["citation"]["location"],
                json!({"Lines":{"start":line,"end":line}})
            );
        }
        let owner_status = serde_json::to_value(&owner.status)?;
        let coverage = if include_unpublished {
            "partial"
        } else {
            "complete"
        };
        assert_eq!(agent["status"]["coverage"], coverage);
        assert_eq!(owner_status["coverage"], coverage);
        if include_unpublished {
            assert_eq!(
                agent["status"]["coverage_gaps"],
                json!([{"index_id":fixture.indexes[1],"reason":"member_unavailable"}])
            );
            assert_eq!(
                owner_status["coverage_gaps"],
                json!([{"index_id":fixture.indexes[1],"reason":"member_unavailable","cause":"not_indexed"}])
            );
        }
        let ambiguous = common::native::owner_evidence(
            &fixture.control,
            &group,
            json!({"op":"read","input":{"path":"api/probe.rs","lines":{"start":1,"end":1}}}),
            None,
            None,
        )
        .await?
        .err()
        .context("the owner read guessed a folder")?;
        assert_eq!(ambiguous.code, "location_folder_required");
        assert_eq!(
            serde_json::to_value(ambiguous.details)?,
            json!({"kind":"candidates","names":[
                format!("folder:{}",fixture.indexes[0]),format!("folder:{}",fixture.indexes[2])
            ]})
        );
        for (id, folder) in [(4, 0), (5, 2)] {
            let picked = fixture.indexes[folder].to_string();
            let open = json!({"path":format!("{picked}:api/probe.rs"),"lines":"1:1"});
            let answer = agent_parity_body(&mcp.call_mcp(id, "read_source", open)?["result"])?;
            assert_eq!(
                answer["result"]["output"]["at"],
                place(&fixture, folder, "api/probe.rs")
            );
        }
        fixture.assert_sources_unchanged()?;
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
        Self::prepare_topology_with_child(topology, installed, None)
    }

    fn prepare_topology_with_child(
        topology: RuntimeTopology,
        installed: Option<(&Path, &Path)>,
        nested_agent_source: Option<&str>,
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
        Self::seed_catalog_with_child(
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
            nested_agent_source,
        )
    }

    #[cfg(all(windows, debug_assertions, feature = "test-i4-fixture"))]
    fn seed_catalog(seed: FixtureSeed, topology: FixtureTopology) -> Result<Self> {
        Self::seed_catalog_with_child(seed, topology, None)
    }

    fn seed_catalog_with_child(
        seed: FixtureSeed,
        topology: FixtureTopology,
        nested_agent_source: Option<&str>,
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
            let source = match (n, nested_agent_source) {
                (2, Some(relative)) => {
                    let source = parent.join(relative);
                    fs::create_dir_all(source.parent().context("nested source parent")?)?;
                    source
                }
                _ => parent.join(format!("source{n}")),
            };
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
            airk_store::service::data_scope::bind(&data, &control, namespace)?;
            let collection = format!("combined{n}");
            #[cfg(all(windows, debug_assertions, feature = "test-i4-fixture"))]
            if evidence_sources {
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
        let (service, resources) = self.start_observing_resources(env, readers).await?;
        if let Some(observation) = resources {
            ensure!(
                observation.resident_limit >= readers,
                "fixture lacks capacity for {readers} readers: {}",
                serde_json::to_string(&observation)?
            );
        }
        Ok(service)
    }

    async fn start_observing_resources(
        &self,
        env: &[(&str, String)],
        readers: usize,
    ) -> Result<(
        OwnedProcess,
        Option<airk_core::service_resources::ResourceSnapshot>,
    )> {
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
                let resources = if readers > 0 {
                    // Cover the startup inference reservation, query working
                    // space, and the test's required residents.
                    let fixture_memory_bytes = (if readers > 16 { 20_u64 } else { 10_u64 }) << 30;
                    let response = crate::common::registry::request(
                        &self.control,
                        ControlMethod::ConfigureResources {
                            configuration: airk_core::service_resources::ResourceConfiguration {
                                memory_bytes: Some(fixture_memory_bytes),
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
                            && observation.configuration.memory_bytes == Some(fixture_memory_bytes),
                        "fixture resource configuration was not applied: {}",
                        serde_json::to_string(&observation)?
                    );
                    fs::write(
                        self.owner.path().join("resources.json"),
                        serde_json::to_vec(&observation)?,
                    )?;
                    Some(*observation)
                } else {
                    None
                };
                return Ok((service, resources));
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

fn logical_comparison_copy(raw: &Value) -> Result<Value> {
    if raw["schema"] != "airk.combined-read/1" {
        let mut reply = raw.clone();
        if raw["schema"] == "airk.agent.find/2"
            || raw["schema"] == airk_core::change_map::RELATED_SCHEMA
        {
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

fn parity_comparison_copy(raw: &Value) -> Result<Value> {
    stable(logical_comparison_copy(raw)?)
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
        Self::start_transport(http::HttpMcpSession::start(&f.control, scope)?)
    }
    /// An agent connection configured with `agents connect --scope`: every
    /// request carries `X-AIRK-Scope`, and no read names indexes itself.
    fn start_configured(f: &Fixture, configured_scope: &str) -> Result<Self> {
        Self::start_transport(http::HttpMcpSession::start_configured(
            &f.control,
            configured_scope,
        )?)
    }
    fn start_transport(transport: http::HttpMcpSession) -> Result<Self> {
        Self::start_as(transport, "airk-combined-fixture")
    }

    /// `client` is what the program calls itself.
    fn start_as(transport: http::HttpMcpSession, client: &str) -> Result<Self> {
        let mut session = Self {
            transport,
            negotiated_protocol: String::new(),
        };
        let initialized = session.request(1, "initialize", json!({"protocolVersion":"2024-11-05","capabilities":{},"clientInfo":{"name":client,"version":"1"}}))?;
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
    /// Submit the same agent input over the protected pipe under the configured scope.
    async fn pipe(&self, f: &Fixture, tool: &str, arguments: &Value) -> Result<Value> {
        let selected: Vec<_> = self.transport.configured_scope().into_iter().collect();
        read_envelope(f, open_selection(&selected, &[]), tool, arguments).await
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
}

#[tokio::test]
async fn native_and_mcp_reads_preserve_shared_index_scope_and_complete_results() -> Result<()> {
    use airk_core::evidence_read::EvidenceReadReply;
    use sha2::{Digest, Sha256};

    let f = Fixture::new(true)?;
    // Folder 0 is shared by two groups. The test group includes api and impl
    // as distinct rules of folder 0 and api alone from folder 1.
    let db = Connection::open(f.control.join("service-1.4.sqlite3"))?;
    common::group_fixture::add_subtree(&db, f.projects[0], f.indexes[0], "impl")?;
    drop(db);
    let _service = f.start().await?;
    at_rest(&f, &[0, 1]).await?;
    let arguments = json!({"query":"boundaryneedle","limit":12,"max_bytes":16384});
    let group = f.projects[0].to_string();
    let operation = json!({"op":"search","input":{"query":"boundaryneedle","limit":12}});
    let native = common::native::owner_evidence(&f.control, &group, operation.clone(), None, None)
        .await?
        .map_err(|error| anyhow::anyhow!("scoped search failed: {error:?}"))?;
    let result = serde_json::to_value(&native)?;
    let mut mcp = McpSession::start_scope(&f, http::Scope::sets([f.projects[0]]))?;
    let wire = mcp.call_mcp(2, "search", arguments.clone())?;
    let agent = agent_parity_body(&wire["result"])?;
    assert_eq!(
        agent_parity_body(&mcp.pipe(&f, "search", &arguments).await?)?,
        agent
    );
    let selected = [(0, "api"), (0, "impl"), (1, "api")];
    assert_eq!(
        agent["status"]["selection"],
        json!({"include":selected.iter()
        .map(|(folder, path)| json!({"at":place(&f, *folder, path),"mode":"subtree"}))
        .collect::<Vec<_>>()})
    );
    assert_eq!(agent["status"]["coverage"], "complete");
    assert_eq!(agent["result"], result["result"]);
    assert_eq!(agent["status"]["selection"], result["status"]["selection"]);
    assert_eq!(agent["status"]["members"], result["status"]["members"]);
    assert_eq!(
        native
            .context
            .publications
            .iter()
            .map(|member| member.index_id)
            .collect::<Vec<_>>(),
        f.indexes[..2]
    );
    assert!(serde_json::to_vec(&wire["result"])?.len() <= 16384);
    assert_eq!(native.continuation, None);

    let rows = result["result"]["output"]["results"]
        .as_array()
        .context("search results")?;
    assert_eq!(rows.len(), selected.len());
    let sources = &result["result"]["output"]["verification"];
    assert_eq!(
        sources.as_array().context("verified sources")?.len(),
        selected.len()
    );
    for (folder, prefix) in selected {
        let path = format!("{prefix}/policy.md");
        let expected_at = place(&f, folder, &path);
        let expected_source =
            format!("# boundaryneedle {folder} {prefix}\nOriginal isolated source.\n");
        let row = rows
            .iter()
            .find(|row| row["at"] == expected_at)
            .context("selected evidence absent")?;
        assert_eq!(row["path"], path);
        assert_eq!(
            row["content_hash"],
            Sha256Digest::from_bytes(Sha256::digest(expected_source.as_bytes()).into()).to_string()
        );
        assert_eq!(row["revision"], row["citation"]["revision"]);
        assert!(
            sources
                .as_array()
                .unwrap()
                .contains(&json!({"at":expected_at,"check":"matched"}))
        );
    }

    let mut forged = result.clone();
    forged["result"]["output"]["results"][0]["ref"] =
        result["result"]["output"]["results"][2]["ref"].clone();
    assert!(serde_json::from_value::<EvidenceReadReply>(forged).is_err());
    let untouched = ProjectLease::acquire(&f.control, f.registrations[2].binding)?;
    assert_eq!(untouched.identity().0, f.registrations[2].binding);
    drop(untouched);
    f.assert_sources_unchanged()
}
#[tokio::test]
async fn combined_subset_refuses_ambiguous_followup_and_routes_one_index() -> Result<()> {
    let f = Fixture::new(true)?;
    let _service = f.start().await?;
    let group = f.projects[0].to_string();
    let control = &f.control;
    let call = |base: String, operation| async move {
        common::native::owner_evidence(control, &base, operation, None, None).await
    };
    let ambiguous = call(
        group.clone(),
        json!({"op":"read","input":{
            "path":"api/policy.md","lines":{"start":1,"end":2}
        }}),
    )
    .await?
    .err()
    .context("the group guessed the originating folder")?;
    assert_eq!(ambiguous.code, "location_folder_required", "{ambiguous:?}");
    assert!(!ambiguous.retryable);
    let folder = f.indexes[0].to_string();
    let narrowed = call(
        group,
        json!({"op":"read","input":{
            "folder":folder,"path":"api/policy.md","lines":{"start":1,"end":2}
        }}),
    )
    .await?
    .map_err(|error| anyhow::anyhow!("explicit folder refused: {error:?}"))?;
    let direct = call(
        folder,
        json!({"op":"read","input":{
            "path":"api/policy.md","lines":{"start":1,"end":2}
        }}),
    )
    .await?
    .map_err(|error| anyhow::anyhow!("direct folder refused: {error:?}"))?;
    let rows = serde_json::to_value(&narrowed.result)?;
    assert_eq!(rows, serde_json::to_value(&direct.result)?);
    assert_eq!(rows["output"]["at"], place(&f, 0, "api/policy.md"));
    assert_eq!(
        rows["output"]["text"],
        "# boundaryneedle 0 api\nOriginal isolated source."
    );
    assert_eq!(rows["output"]["verification"], "matched");
    assert_eq!(narrowed.context.publications, direct.context.publications);
    let untouched = ProjectLease::acquire(&f.control, f.registrations[2].binding)?;
    drop(untouched);
    f.assert_sources_unchanged()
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
    let closed = crate::common::registry::request_for_instance(
        &f.control,
        ControlMethod::WindowRenew {
            connection_class: None,
            window_id: old.window_id,
            lease: old.lease.clone(),
        },
        old.service_instance,
    )
    .await?;
    assert_eq!(
        serde_json::to_value(&closed)?,
        json!({"status":"failure","code":"window_unknown"})
    );
    let current = f.session_window().await?;
    assert_ne!(current.window_id, old.window_id);
    assert_eq!(current.selection, old.selection);
    assert_eq!(current.scope_identity, old.scope_identity);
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
async fn partial_evidence_keeps_successful_members_and_refuses_the_retired_require_argument()
-> Result<()> {
    let f = Fixture::new(false)?;
    let _service = f.start().await?;
    let set = "Fictional Project 0";
    let reply = common::native::owner_evidence(
        &f.control,
        set,
        json!({"op":"search","input":{"query":"boundaryneedle","limit":8}}),
        None,
        None,
    )
    .await?
    .map_err(|error| anyhow::anyhow!("{error:?}"))?;
    let body = serde_json::to_value(&reply)?;
    assert_eq!(body["status"]["coverage"], "partial", "{body}");
    assert_eq!(
        body["status"]["members"]
            .as_array()
            .context("members")?
            .len(),
        1
    );
    assert_eq!(
        body["status"]["members"][0]["index_id"],
        json!(f.indexes[0])
    );
    assert_eq!(
        body["status"]["coverage_gaps"],
        json!([
            {"index_id": f.indexes[1], "reason":"member_unavailable", "cause":"not_indexed"}
        ])
    );
    assert_eq!(reply.context.publications.len(), 2);
    let missing = reply
        .context
        .publications
        .iter()
        .find(|member| member.index_id == f.indexes[1])
        .context("unpublished member lost from the binding")?;
    assert_eq!(missing.revision, None);
    let paths = body["result"]["output"]["results"]
        .as_array()
        .context("usable evidence")?;
    assert!(
        paths
            .iter()
            .any(|row| row["at"] == place(&f, 0, "api/policy.md")),
        "{body}"
    );
    let mut mcp = McpSession::start_configured(&f, set)?;
    let refused = mcp.call_mcp(
        2,
        "search",
        json!({"query":"boundaryneedle","member_availability":"require"}),
    )?;
    http::assert_agent_argument_refused(&refused, "member_availability")?;
    f.assert_sources_unchanged()?;
    Ok(())
}

#[tokio::test]
async fn a_group_search_completes_with_fewer_resident_places_than_folders() -> Result<()> {
    use airk_core::evidence_read::EvidenceResult;
    use std::collections::BTreeSet;

    let fixture = Fixture::new(true)?;
    {
        let db = Connection::open(fixture.control.join("service-1.4.sqlite3"))?;
        common::group_fixture::add_subtree(&db, fixture.projects[0], fixture.indexes[2], "api")?;
        for index in &fixture.indexes[1..] {
            common::group_fixture::add_subtree(&db, fixture.projects[1], *index, "api")?;
        }
    }
    let _service = fixture.start_with_resources(&[], 0).await?;
    set_resident_places(&fixture, 2).await?;

    let groups = fixture.projects[..2]
        .iter()
        .map(ToString::to_string)
        .collect::<Vec<_>>();
    let search = |group: usize| {
        common::native::owner_evidence(
            &fixture.control,
            &groups[group],
            json!({"op":"search","input":{"query":"boundaryneedle","limit":16}}),
            None,
            None,
        )
    };
    let check = |group, reply: airk_core::evidence_read::EvidenceReadReply| -> Result<()> {
        let expected = fixture.indexes.iter().copied().collect::<BTreeSet<_>>();
        assert_eq!(
            reply
                .context
                .publications
                .iter()
                .map(|member| member.index_id)
                .collect::<BTreeSet<_>>(),
            expected
        );
        assert!(reply.status.coverage_gaps.is_empty(), "{:?}", reply.status);
        let EvidenceResult::Search(search) = reply.result else {
            anyhow::bail!("group search returned another operation");
        };
        assert_eq!(search.results.len(), 3);
        assert_eq!(
            search
                .results
                .iter()
                .map(|hit| hit.at.index_id)
                .collect::<BTreeSet<_>>(),
            expected
        );
        for hit in search.results {
            let expected = if group == 1 && hit.at.index_id == fixture.indexes[0] {
                "impl/policy.md"
            } else {
                "api/policy.md"
            };
            assert_eq!(hit.path, expected);
        }
        Ok(())
    };

    // Enough successive visits to trip the restart circuit if clean idle exits
    // were recorded as failures. The final pair shares the same two places.
    for _ in 0..4 {
        check(
            0,
            search(0)
                .await?
                .map_err(|error| anyhow::anyhow!("three-folder search refused: {error:?}"))?,
        )?;
    }
    let (left, right) = tokio::join!(search(0), search(1));
    for (group, answer) in [left, right].into_iter().enumerate() {
        check(
            group,
            answer?.map_err(|error| {
                anyhow::anyhow!("concurrent three-folder search refused: {error:?}")
            })?,
        )?;
    }
    let resources = resident_observation(&fixture).await?;
    assert!(resources.resident_workers <= 2);
    fixture.assert_sources_unchanged()
}

async fn resident_observation(
    fixture: &Fixture,
) -> Result<airk_core::service_resources::ResourceSnapshot> {
    let response = common::registry::request(&fixture.control, ControlMethod::Resources).await?;
    if let ControlResponse::Resources { observation, .. } = response {
        return Ok(*observation);
    }
    anyhow::bail!(
        "fixture resource observation refused: {}",
        serde_json::to_value(response)?
    )
}

async fn set_resident_places(fixture: &Fixture, places: usize) -> Result<()> {
    use airk_core::service_resources::ResourceConfiguration;

    // Contract's service reservation and independent one-slot charge.
    let detected = resident_observation(fixture).await?.detected_memory_bytes;
    let service = (32 << 20) + (detected.unwrap_or(8 << 30) / 64).clamp(128 << 20, 768 << 20);
    let memory = service + ((places as u64 * 512 + 768 + 128) << 20);
    let response = common::registry::request(
        &fixture.control,
        ControlMethod::ConfigureResources {
            configuration: ResourceConfiguration {
                memory_bytes: Some(memory),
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
            serde_json::to_value(response)?
        );
    };
    assert!(!configuration_error);
    assert_eq!(observation.resident_limit, places);
    assert_eq!(observation.resident_workers, 0);
    Ok(())
}

async fn read_folder_status(fixture: &Fixture, folder: usize) -> Result<Value> {
    let response = common::registry::request(
        &fixture.control,
        ControlMethod::IndexStatus {
            project: fixture.registrations[folder].binding,
            read_attempt: common::registry::read_attempt(Instant::now() + Duration::from_secs(10))?,
        },
    )
    .await?;
    let ControlResponse::ToolResult { result } = response else {
        anyhow::bail!("status refused: {}", serde_json::to_value(response)?);
    };
    Ok(result)
}

async fn worker_identity(
    fixture: &Fixture,
    folder: usize,
) -> Result<Option<airk_core::service::WorkerIdentity>> {
    let response = common::registry::request(
        &fixture.control,
        ControlMethod::Worker {
            project: fixture.registrations[folder].binding,
        },
    )
    .await?;
    let ControlResponse::Worker { identity, .. } = response else {
        anyhow::bail!(
            "worker observation refused: {}",
            serde_json::to_value(response)?
        );
    };
    Ok(identity)
}

#[tokio::test]
async fn resident_pressure_reuses_idle_workers_until_demand_then_selects_lru() -> Result<()> {
    let fixture = Fixture::new(true)?;
    let _service = fixture.start_with_resources(&[], 0).await?;
    set_resident_places(&fixture, 2).await?;
    let mut first = [0, 1];
    first.sort_by_key(|&folder| std::cmp::Reverse(fixture.registrations[folder].binding));
    let [older, newer] = first;
    for folder in [older, newer] {
        common::native::body(&read_folder_status(&fixture, folder).await?)?;
    }
    let old = worker_identity(&fixture, older)
        .await?
        .context("older resident")?;
    let new = worker_identity(&fixture, newer)
        .await?
        .context("newer resident")?;
    common::native::body(&read_folder_status(&fixture, newer).await?)?;
    assert_eq!(worker_identity(&fixture, older).await?, Some(old));
    assert_eq!(worker_identity(&fixture, newer).await?, Some(new));

    common::native::body(&read_folder_status(&fixture, 2).await?)?;
    assert_eq!(worker_identity(&fixture, older).await?, None);
    assert_eq!(worker_identity(&fixture, newer).await?, Some(new));
    assert!(resident_observation(&fixture).await?.resident_workers <= 2);
    common::native::body(&read_folder_status(&fixture, older).await?)?;
    let replacement = worker_identity(&fixture, older)
        .await?
        .context("replacement owner")?;
    assert_ne!(replacement, old);
    assert!(replacement.fencing_generation > old.fencing_generation);
    Ok(())
}

#[tokio::test]
async fn resident_pressure_refuses_when_both_places_have_pending_work() -> Result<()> {
    use airk_core::service::{JobKind, JobState};

    let fixture = Fixture::new(true)?;
    let _service = fixture.start_with_resources(&[], 0).await?;
    set_resident_places(&fixture, 2).await?;
    for folder in [0, 1] {
        common::native::body(&read_folder_status(&fixture, folder).await?)?;
        let job = enqueue_fixture_job(&fixture, folder, JobKind::Index).await?;
        assert_eq!(job.state, JobState::Pending);
    }
    let before = [
        worker_identity(&fixture, 0).await?,
        worker_identity(&fixture, 1).await?,
    ];
    assert!(before.iter().all(Option::is_some));
    let folder = fixture.indexes[2].to_string();
    let mut mcp = McpSession::start_configured(&fixture, &folder)?;
    let agent = tokio::task::spawn_blocking(move || {
        mcp.call_mcp(2, "search", json!({"query":"boundaryneedle"}))
    });
    let status_args = ["index", "status", "--in", &folder, "--json"];
    let search_args = ["search", "boundaryneedle", "--in", &folder, "--json"];
    let (status, cli_status, cli_search, agent) = tokio::join!(
        read_folder_status(&fixture, 2),
        public(&fixture, &status_args),
        public(&fixture, &search_args),
        agent,
    );
    let status = status?;
    assert_eq!(status["isError"], true, "{status}");
    assert_eq!(
        status["structuredContent"]["error"]["resident_limit"], 2,
        "{status}"
    );
    let (_, cli_status, _) = common::ctl::error(&cli_status?)?;
    let (_, cli_search, _) = common::ctl::error(&cli_search?)?;
    let agent = agent_parity_body(&agent??["result"])?;
    for error in [
        &status["structuredContent"]["error"],
        &cli_status,
        &cli_search,
        &agent["error"],
    ] {
        assert_eq!(error["code"], "scoped_connection_unavailable", "{error}");
        assert_eq!(error["retry_after_ms"], 2000, "{error}");
        assert!(
            error["message"]
                .as_str()
                .is_some_and(|text| text.contains("another project is in use")),
            "{error}"
        );
    }
    for (folder, before) in before.into_iter().enumerate() {
        assert_eq!(worker_identity(&fixture, folder).await?, before);
    }
    assert_eq!(worker_identity(&fixture, 2).await?, None);
    Ok(())
}

#[tokio::test]
async fn resident_pressure_reads_another_group_during_indexing() -> Result<()> {
    use airk_core::service::{JobKind, JobOutcome, JobState};

    let fixture = Fixture::with_indexes(true, 4)?;
    {
        let db = Connection::open(fixture.control.join("service-1.4.sqlite3"))?;
        for folder in [1, 3] {
            common::group_fixture::add_subtree(
                &db,
                fixture.projects[2],
                fixture.indexes[folder],
                "api",
            )?;
        }
    }
    let source = Path::new(&fixture.registrations[0].root).join("new-notes");
    fs::create_dir(&source)?;
    let text = "A generated description for a folder undergoing a real indexing job.\n".repeat(48);
    for id in 0..2048 {
        fs::write(
            source.join(format!("note-{id:04}.md")),
            format!("# Sample {id}\n{text}"),
        )?;
    }
    let _service = fixture.start_with_resources(&[], 0).await?;
    set_resident_places(&fixture, 2).await?;
    common::native::body(&read_folder_status(&fixture, 0).await?)?;
    let original = worker_identity(&fixture, 0)
        .await?
        .context("owner before indexing")?;
    let mut changes = combined_reads::fixture_changes::FixtureChanges::watch(&fixture.control)?;
    fixture_pause(&fixture, 0, false).await?;
    let job = enqueue_fixture_job(&fixture, 0, JobKind::Index).await?;
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        let reply =
            common::registry::request(&fixture.control, ControlMethod::Job { id: job.id }).await?;
        let ControlResponse::Job { job: found } = reply else {
            anyhow::bail!("fixture did not observe the index job");
        };
        if found.state == JobState::Running {
            break;
        }
        assert_eq!(found.state, JobState::Pending, "{found:?}");
        changes
            .changed(deadline)
            .await
            .context("index job never started")?;
    }
    let reply = common::native::owner_evidence(
        &fixture.control,
        &fixture.projects[2].to_string(),
        json!({"op":"search","input":{"query":"boundaryneedle","limit":16}}),
        None,
        None,
    )
    .await?
    .map_err(|error| {
        anyhow::anyhow!("group read refused while another folder was indexing: {error:?}")
    })?;
    assert!(reply.status.coverage_gaps.is_empty(), "{:?}", reply.status);
    assert_eq!(reply.context.publications.len(), 3);
    assert_eq!(worker_identity(&fixture, 0).await?, Some(original));
    let settled = wait_fixture_job(&fixture, job.id).await?;
    assert!(
        matches!(settled.outcome, Some(JobOutcome::Succeeded { .. })),
        "{settled:?}"
    );
    fixture.assert_sources_unchanged()
}

#[tokio::test]
async fn resident_pressure_ten_folders_complete_status_on_eight_places() -> Result<()> {
    let fixture = Fixture::with_indexes(true, 10)?;
    {
        let db = Connection::open(fixture.control.join("service-1.4.sqlite3"))?;
        common::group_fixture::add_subtree(&db, fixture.projects[0], fixture.indexes[2], "api")?;
        common::group_fixture::take_whole_roots(&db, fixture.projects[0], &fixture.indexes)?;
    }
    let _service = fixture.start_with_resources(&[], 0).await?;
    set_resident_places(&fixture, 8).await?;

    // Single-folder reads use the same 3-second status path as the CLI and
    // Admin. Read all ten once from cold and again while workers are resident.
    for round in ["cold", "resident"] {
        let mut times = Vec::new();
        for folder in 0..fixture.registrations.len() {
            let start = Instant::now();
            let result = read_folder_status(&fixture, folder).await?;
            let status = common::native::body(&result)?;
            let elapsed = start.elapsed();
            assert_eq!(status["index_state"], "available", "{status}");
            assert_eq!(status["files"], 4, "{status}");
            assert!(
                elapsed < Duration::from_secs(3),
                "{round} status took {elapsed:?}"
            );
            times.push(elapsed.as_millis());
        }
        eprintln!("{round} folder status in ms: {times:?}");
        assert!(resident_observation(&fixture).await?.resident_workers <= 8);
    }
    let started = Instant::now();
    let output = public(
        &fixture,
        &[
            "index",
            "status",
            "--in",
            &fixture.projects[0].to_string(),
            "--json",
        ],
    )
    .await?;
    let data = common::ctl::data(&output)?;
    assert_eq!(
        data["folders"].as_array().context("CLI status rows")?.len(),
        10,
        "{data}"
    );
    eprintln!("CLI group status of ten folders: {:?}", started.elapsed());
    let diagnosis = public(
        &fixture,
        &["doctor", "--in", &fixture.projects[0].to_string(), "--json"],
    )
    .await?;
    let diagnosis = common::ctl::data(&diagnosis)?;
    assert_eq!(
        diagnosis["folders"]
            .as_array()
            .context("doctor status rows")?
            .len(),
        10,
        "{diagnosis}"
    );

    let mut workbench = AgentParitySession::start(&fixture)?;
    let answer = workbench.call(json!({"control":{"method":{"evidence_read":{"request":{
        "base":{"kind":"named","name":fixture.projects[0].to_string()},
        "operation":{"op":"overview","input":{}}
    }}}}}))?;
    let reply = &answer["response"]["reply"];
    assert_eq!(answer["status"], "control", "{answer}");
    assert_eq!(reply["status"]["coverage"], "complete", "{answer}");
    assert_eq!(
        reply["context"]["publications"]
            .as_array()
            .context("Workbench member publications")?
            .len(),
        10,
        "{answer}"
    );

    let mut mcp = McpSession::start_configured(&fixture, &fixture.projects[0].to_string())?;
    for (id, tool, arguments) in [
        (2, "search", json!({"query":"boundaryneedle","limit":16})),
        (3, "project_overview", json!({})),
    ] {
        let reply = mcp.call_mcp(id, tool, arguments)?;
        let body = agent_parity_body(&reply["result"])?;
        assert_eq!(body["status"]["coverage"], "complete", "{tool}: {body}");
        assert_eq!(
            body["status"]["members"]
                .as_array()
                .with_context(|| format!("{tool} has no members: {body}"))?
                .iter()
                .map(|member| member["index_id"].clone())
                .collect::<Vec<_>>(),
            fixture
                .indexes
                .iter()
                .map(|index| json!(index))
                .collect::<Vec<_>>(),
            "{tool}: {body}"
        );
    }

    let admin = async |index_id| {
        let (status, envelope) = surface_closure::service_exchange(
            &fixture,
            &mcp.transport.endpoint,
            "indexes.status",
            json!({"index_id": index_id}),
        )
        .await?;
        assert_eq!(status, 200, "{envelope}");
        let answer = common::native::body(&envelope["result"]["result"])?;
        assert_eq!(answer["index_state"], "available", "{answer}");
        Ok::<_, anyhow::Error>(())
    };
    let (pairs, remainder) = fixture.indexes.as_chunks::<2>();
    assert!(remainder.is_empty());
    for &[left, right] in pairs {
        tokio::try_join!(admin(left), admin(right))?;
    }
    fixture.assert_sources_unchanged()
}

#[tokio::test]
async fn one_two_four_and_thirty_two_member_scopes_share_one_count_budget() -> Result<()> {
    let f = Fixture::with_indexes(true, 32)?;
    {
        let db = Connection::open(f.control.join("service-1.4.sqlite3"))?;
        common::group_fixture::add_subtree(&db, f.projects[0], f.indexes[2], "api")?;
    }
    let (_service, resources) = f.start_observing_resources(&[], 32).await?;
    let resources = resources.context("configured resource observation")?;
    // service_resources/CONTRACT.md, Reservations and Resident limit and caps.
    // Derive the override budget independently of the reported limit and slots.
    const MIB: u64 = 1 << 20;
    const OVERRIDE: u64 = 20 << 30;
    let detected = resources.detected_memory_bytes;
    let memory_limit = OVERRIDE.min(detected.filter(|bytes| *bytes > 0).unwrap_or(u64::MAX));
    let service = 32 * MIB + (detected.unwrap_or(8 << 30) / 64).clamp(128 * MIB, 768 * MIB);
    let resident_limit =
        (memory_limit.saturating_sub(service + 768 * MIB) / (512 * MIB)).clamp(2, 32) as usize;
    assert_eq!(resources.configuration.memory_bytes, Some(OVERRIDE));
    assert_eq!(resources.memory_limit_bytes, memory_limit, "{detected:?}");
    assert_eq!(resources.resident_limit, resident_limit, "{detected:?}");
    let counts = [1, 2, 4, 32]
        .into_iter()
        .map(|count| count.min(resident_limit))
        .collect::<std::collections::BTreeSet<_>>();
    eprintln!("fixture resident limit {resident_limit}; exercising scope sizes {counts:?}");
    for count in counts {
        let includes = f.indexes[..count]
            .iter()
            .map(|index| json!({"at":{"folder":index,"path":"api"},"mode":"subtree"}))
            .collect::<Vec<_>>();
        let request = json!({
            "base":{"kind":"named","name":f.projects[0]},
            "locations":{"include":includes},
            "operation":{"op":"search","input":{"query":"boundaryneedle","limit":1,"order":"path"}},
            "limits":{"max_bytes":65536},
            "usage_client":"cli",
            "read_attempt":crate::common::registry::read_attempt(Instant::now()+Duration::from_secs(60))?,
        });
        let response = crate::common::registry::request(
            &f.control,
            ControlMethod::EvidenceRead {
                request: Box::new(serde_json::from_value(request)?),
            },
        )
        .await?;
        let ControlResponse::EvidenceRead { reply } = response else {
            anyhow::bail!(
                "bounded {count}-member read failed: {}",
                serde_json::to_value(response)?
            );
        };
        let expected = f.indexes[..count]
            .iter()
            .copied()
            .collect::<std::collections::BTreeSet<_>>();
        assert_eq!(
            reply
                .context
                .publications
                .iter()
                .map(|member| member.index_id)
                .collect::<std::collections::BTreeSet<_>>(),
            expected
        );
        let wire = serde_json::to_value(&reply)?;
        assert!(serde_json::to_vec(&reply)?.len() <= 65536);
        let completed = wire["status"]["members"]
            .as_array()
            .context("member status")?;
        let omitted = wire["status"]["coverage_gaps"]
            .as_array()
            .map_or(0, |gaps| {
                assert!(
                    gaps.iter().all(|gap| gap["reason"] == "member_unavailable"),
                    "{gaps:?}"
                );
                gaps.len()
            });
        assert_eq!(completed.len() + omitted, count, "{wire}");
        assert!(
            wire.get("publication").is_none(),
            "group read reported a scalar publication"
        );
        let airk_core::evidence_read::EvidenceResult::Search(search) = reply.result else {
            anyhow::bail!("the search returned another operation");
        };
        assert_eq!(
            search.results.len(),
            1,
            "result budget was multiplied for {count} folders"
        );
        assert!(expected.contains(&search.results[0].at.index_id));
        assert_eq!(search.results[0].path, "api/policy.md");
        if count > 1 {
            assert!(
                reply.continuation.is_some(),
                "other members disappeared from the search"
            );
        }
    }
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

async fn enqueue_fixture_job(
    f: &Fixture,
    index: usize,
    kind: airk_core::service::JobKind,
) -> Result<airk_core::service::JobRecord> {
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
    Ok(job)
}

async fn fixture_job(f: &Fixture, index: usize, kind: airk_core::service::JobKind) -> Result<()> {
    let job = enqueue_fixture_job(f, index, kind).await?;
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
    let facts = kernel.code_facts_page(
        &airk_kernel::FactQuery {
            path_exact: false,
            path_prefix: String::new(),
            name: None,
            kind: Some("producer_marker".into()),
            language: Some("producer_language".into()),
            exact_name: true,
            limit: 10,
            max_bytes: 16384,
            document_only: false,
        },
        &airk_core::discovery::DiscoveryOptions {
            minimal: false,
            cursor: None,
            compact: false,
        },
    )?;
    let actual = serde_json::to_value(&facts)?;
    assert!(!facts.facts.is_empty(), "{actual}");
    assert!(
        facts
            .facts
            .iter()
            .all(|row| { row.kind == "producer_marker" && row.language == "producer_language" }),
        "{actual}"
    );
    assert!(actual.get("filter_observations").is_none());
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

/// Wait until the worker of a settled folder has the expected freshness.
/// The activation sample may be unavailable. Once the worker has the settled
/// sample, equivalent whole-folder reads give the same reason.
async fn wait_at_rest(f: &Fixture, folder: usize, reason: &str) -> Result<()> {
    let deadline = Instant::now() + Duration::from_secs(60);
    loop {
        let response = crate::common::registry::request(
            &f.control,
            ControlMethod::IndexStatus {
                project: f.registrations[folder].binding,
                read_attempt: crate::common::registry::read_attempt(deadline)?,
            },
        )
        .await?;
        let ControlResponse::ToolResult { result } = response else {
            anyhow::bail!(
                "owner index status refused: {}",
                serde_json::to_value(&response)?
            );
        };
        let listed = common::native::body(&result)?;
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

/// `path` of one fixture folder, whose one source root holds its files.
fn place(f: &Fixture, folder: usize, path: &str) -> Value {
    json!({
        "index_id": f.indexes[folder],
        "source_root_id":
            SourceRootId::from_identity(Incarnation::from_bytes([50 + folder as u8; 16])),
        "path": path
    })
}

async fn pipe_read_at(
    control: &Path,
    selection: airk_core::service::ToolSelection,
    tool: &str,
    arguments: &Value,
) -> Result<std::result::Result<Value, Value>> {
    let deadline = Instant::now() + airk_core::read_attempt::read_budget_for_tool(tool);
    read_agent_at(control, selection, tool, arguments, deadline).await
}

async fn read_agent_at(
    control: &Path,
    selection: airk_core::service::ToolSelection,
    tool: &str,
    arguments: &Value,
    deadline: Instant,
) -> Result<std::result::Result<Value, Value>> {
    use airk_core::service::ToolSelection;
    let ToolSelection::Open {
        index_ids,
        index_set_ids,
        workspace,
    } = selection
    else {
        anyhow::bail!("Owner reads use EvidenceRead or IndexStatus");
    };
    let mut selections = index_ids.into_iter().chain(index_set_ids);
    let scope = selections.next();
    ensure!(
        selections.next().is_none(),
        "An agent request takes one folder or group"
    );
    let method = ControlMethod::AgentTool {
        name: tool.into(),
        arguments: serde_json::from_value(arguments.clone())?,
        scope,
        workspace,
        usage_client: airk_core::usage::ClientFamily::Unknown,
        read_attempt: crate::common::registry::read_attempt(deadline)?,
    };
    let response = crate::common::registry::request(control, method).await?;
    match response {
        ControlResponse::ToolResult { result } => Ok(Ok(result)),
        other => Ok(Err(serde_json::to_value(other)?)),
    }
}

#[tokio::test]
async fn configured_group_search_narrows_paths_and_refuses_retired_selectors() -> Result<()> {
    let fixture = Fixture::with_runtime_topology(false, 3, None, false, false, true)?;
    let _service = fixture.start().await?;
    let group = fixture.projects[0].to_string();
    let mut mcp = McpSession::start_configured(&fixture, &group)?;
    let arguments = json!({"query":"wb_probe","kind":"definition","path":["combined0:api"]});
    let result = agent_parity_body(&mcp.call_mcp(2, "search", arguments.clone())?["result"])?;
    assert_eq!(result["status"]["coverage"], "complete");
    assert_eq!(
        result["status"]["selection"],
        json!({"include":[{"at":place(&fixture,0,"api"),"mode":"subtree"}]})
    );
    let rows = result["result"]["output"]["results"]
        .as_array()
        .context("definition results")?;
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0]["at"], place(&fixture, 0, "api/probe.rs"));
    let denied = mcp.call_mcp(
        3,
        "search",
        json!({"query":"wb_probe","kind":"definition","path":["combined2:api"]}),
    )?;
    assert_eq!(
        body(&denied["result"])?["error"]["code"],
        "scoped_read_unavailable"
    );
    for (i, (field, value)) in [
        ("project_ids", json!([fixture.projects[0]])),
        ("index_ids", json!([fixture.indexes[0]])),
        ("member_availability", json!("require")),
        ("origin_publication", json!("p")),
    ]
    .into_iter()
    .enumerate()
    {
        let mut refused = arguments.clone();
        refused[field] = value;
        http::assert_agent_argument_refused(
            &mcp.call_mcp(4 + i as u64, "search", refused)?,
            field,
        )?;
    }
    let window = pipe::open_window(
        &fixture.control,
        "scope release",
        vec![fixture.indexes[0], fixture.indexes[2]],
        vec![fixture.projects[0], fixture.projects[2]],
    )
    .await?;
    assert!(matches!(
        crate::common::registry::request_for_instance(
            &fixture.control,
            ControlMethod::WindowScopeRelease {
                window_id: window.window_id,
                lease: window.lease.clone()
            },
            window.service_instance
        )
        .await?,
        ControlResponse::WindowScopeReleased {}
    ));
    pipe::close_window(&fixture.control, &window).await?;
    assert!(!pipe::renew_if_known(&fixture.control, &window).await?);
    Ok(())
}
#[tokio::test]
async fn cli_search_expression_matches_flags_and_crosses_the_same_continuations() -> Result<()> {
    use airk_core::{
        evidence_read::{EvidenceOperation, SEARCH_VERSIONS},
        read_continuation::{issue, request_digest},
        read_scope::EvidenceBase,
    };

    let fixture = Fixture::new(true)?;
    let registration = &fixture.registrations[2];
    let root = Path::new(&registration.root);
    let tests = root.join("tests");
    fs::create_dir(&tests)?;
    let test_path = tests.join("hidden.rs");
    let test_source =
        b"#[test]\nfn test_boundary() { assert_eq!(\"boundaryneedle\", \"boundaryneedle\"); }\n";
    fs::write(&test_path, test_source)?;
    let kernel = airk_kernel::Kernel::open_service_collection(
        root,
        Some(PathBuf::from(&registration.data_root)),
        &registration.collection,
    )?;
    kernel.configure_vectors(false)?;
    kernel.index()?;
    drop(kernel);
    let _service = fixture.start().await?;

    let expression = [
        "search",
        "--expr",
        "'boundaryneedle' kind:text NOT type:tests",
    ];
    let flags = [
        "search",
        "boundaryneedle",
        "--kind",
        "text",
        "--match",
        "phrase",
        "--exclude-type",
        "tests",
    ];
    let scope = [
        "--in",
        "folder:combined2",
        "--sort",
        "path",
        "--limit",
        "1",
        "--detail",
        "--json",
    ];
    async fn read(fixture: &Fixture, args: Vec<&str>) -> Result<Value> {
        let mut data = common::ctl::data(&public(fixture, &args).await?)?;
        // A non-current observation in the CLI's folders list can carry
        // this call's clock. Keep reconciliation dates, publications,
        // evidence and tokens exact.
        let folders = data["folders"]
            .as_array_mut()
            .context("search freshness folders")?;
        assert_eq!(folders.len(), 1);
        common::native::drop_freshness_time(&mut folders[0])?;
        Ok(data)
    }

    let expression_first = read(&fixture, [&expression[..], &scope].concat()).await?;
    let flags_first = read(&fixture, [&flags[..], &scope].concat()).await?;
    assert_eq!(expression_first, flags_first);
    let expression_token = expression_first["continuation"]
        .as_str()
        .context("expression page one token")?;
    let flag_token = flags_first["continuation"]
        .as_str()
        .context("flags page one token")?;
    // Pin both bindings to the known typed request and the live publication
    // context rather than comparing two tokens with no independent control.
    let typed = json!({
        "op":"search",
        "input":{
            "query":"boundaryneedle","match":"phrase","kind":"text",
            "filters":{"exclude_categories":["tests"]},"order":"path","limit":1,"detail":true
        }
    });
    let native = common::native::owner_evidence(
        &fixture.control,
        "folder:combined2",
        typed.clone(),
        None,
        None,
    )
    .await?
    .map_err(|error| anyhow::anyhow!("typed control search refused: {error:?}"))?;
    let typed: EvidenceOperation = serde_json::from_value(typed)?;
    let limits = typed.settle(Default::default())?;
    let digest = request_digest(
        &EvidenceBase::Named {
            name: "folder:combined2".into(),
        },
        &Default::default(),
        &typed,
        &limits,
    )?;
    let token = issue(&digest, &native.context.state(SEARCH_VERSIONS)?, 1)?;
    assert_eq!(native.continuation.as_deref(), Some(token.as_str()));
    assert_eq!(expression_token, token);
    assert_eq!(flag_token, token);
    let expression_second = read(
        &fixture,
        [&expression[..], &scope, &["--continue", flag_token]].concat(),
    )
    .await?;
    let flags_second = read(
        &fixture,
        [&flags[..], &scope, &["--continue", expression_token]].concat(),
    )
    .await?;
    assert_eq!(expression_second, flags_second);

    for (page, path) in [
        (&expression_first, "api/policy.md"),
        (&expression_second, "api-other/policy.md"),
    ] {
        assert_eq!(page["total"], json!({"kind":"exact","count":4}));
        assert_eq!(
            page["filtered"],
            json!({"hid_every_match":false,"hidden":["tests"]})
        );
        let hits = page["results"].as_array().context("search hits")?;
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0]["path"], path);
        assert!(hits[0]["citation"].is_object());
        assert!(
            hits[0]["ref"]
                .as_str()
                .is_some_and(|reference| !reference.is_empty())
        );
    }
    #[cfg(all(windows, debug_assertions, feature = "test-i4-fixture"))]
    combined_reads::evidence_delivery::search_expression_transports(
        &fixture,
        [&expression_first, &expression_second],
    )
    .await?;
    assert_eq!(fs::read(&test_path)?, test_source);
    fixture.assert_sources_unchanged()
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

fn open_selection(indexes: &[&str], sets: &[&str]) -> airk_core::service::ToolSelection {
    airk_core::service::ToolSelection::Open {
        index_ids: indexes.iter().map(|name| (*name).to_owned()).collect(),
        index_set_ids: sets.iter().map(|name| (*name).to_owned()).collect(),
        workspace: None,
    }
}

/// The refusal code of a pipe read that did not produce a result.
#[cfg(all(windows, debug_assertions, feature = "test-i4-fixture"))]
fn refusal_code(refused: &Value) -> String {
    refused["code"].as_str().unwrap_or_default().to_owned()
}

#[tokio::test]
async fn open_reads_list_scopes_and_expand_groups() -> Result<()> {
    let f = Fixture::new(true)?;
    let _service = f.start().await?;
    let owners = common::ctl::data(&public(&f, &["folder", "list", "--json"]).await?)?;
    let folders = owners["folders"].as_array().context("owner folders")?;
    assert_eq!(folders.len(), 3);
    for (member, index) in folders.iter().zip(&f.indexes) {
        assert_eq!(member["index"]["id"], json!(index), "{member}");
    }
    let owners = common::ctl::data(&public(&f, &["group", "list", "--json"]).await?)?;
    assert_eq!(
        owners["groups"].as_array().context("owner groups")?.len(),
        3
    );
    let group =
        common::ctl::data(&public(&f, &["group", "show", "Fictional Project 0", "--json"]).await?)?;
    assert_eq!(group["group"]["id"], json!(f.projects[0]));
    let arguments = json!({"query":"boundaryneedle","limit":8,"max_bytes":16384});
    let folder = owner_read(
        &f,
        open_selection(&["combined0"], &[]),
        "search",
        &arguments,
    )
    .await?;
    let paths = |reply: &Value| -> Result<Vec<Value>> {
        Ok(reply["result"]["output"]["results"]
            .as_array()
            .context("group search results")?
            .iter()
            .map(|row| row["at"].clone())
            .collect())
    };
    assert_eq!(paths(&folder)?.len(), 4);
    assert!(!folder.to_string().contains("grant_nonce"));
    let expanded = owner_read(
        &f,
        open_selection(&[], &["Fictional Project 0"]),
        "search",
        &arguments,
    )
    .await?;
    assert_eq!(
        paths(&expanded)?,
        [place(&f, 0, "api/policy.md"), place(&f, 1, "api/policy.md")]
    );
    assert_eq!(expanded["status"]["coverage"], "complete");
    for (selection, code) in [
        (
            open_selection(&["no such index"], &[]),
            "scoped_read_unavailable",
        ),
        (open_selection(&[], &[]), "scoped_read_unavailable"),
    ] {
        let refused = read_envelope(&f, selection, "search", &arguments).await?;
        assert_eq!(refused["isError"], true, "{refused}");
        assert_eq!(body(&refused)?["error"]["code"], code, "{refused}");
    }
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
    let fixture = Fixture::with_agent_code(true, true)?;
    let index = fixture.indexes[0];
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
    let mut mcp = McpSession::start_configured(&fixture, set)?;
    for (id, arguments, expected) in [
        (
            2,
            json!({"query":"boundaryneedle"}),
            vec![
                place(&fixture, 0, "api/policy.md"),
                place(&fixture, 1, "api/policy.md"),
            ],
        ),
        (
            3,
            json!({"query":"wb_probe","kind":"definition"}),
            vec![place(&fixture, 0, "api/probe.rs")],
        ),
    ] {
        let network = mcp.call_mcp(id, "search", arguments.clone())?;
        let piped = mcp.pipe(&fixture, "search", &arguments).await?;
        let answer = agent_parity_body(&network["result"])?;
        assert_eq!(agent_parity_body(&piped)?, answer);
        assert_eq!(answer["status"]["coverage"], "complete");
        assert_eq!(
            answer["status"]["selection"],
            json!({"include":[
                {"at":place(&fixture,0,"api"),"mode":"subtree"},
                {"at":place(&fixture,1,"api"),"mode":"subtree"},
            ]})
        );
        let rows = answer["result"]["output"]["results"]
            .as_array()
            .context("ranked results")?;
        assert_eq!(
            rows.iter().map(|row| row["at"].clone()).collect::<Vec<_>>(),
            expected
        );
        for row in rows {
            assert_eq!(row["at"], row["citation"]["at"]);
            assert_eq!(row["revision"], row["citation"]["revision"]);
            assert!(
                row["ref"]
                    .as_str()
                    .is_some_and(|reference| reference.starts_with("ref_"))
            );
        }
        assert!(
            network["result"]["_meta"]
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

#[cfg(all(windows, debug_assertions, feature = "test-i4-fixture"))]
#[test]
fn combined_foreground_requires_an_explicit_private_client() {
    let missing = common::i4_fixture::isolated_client(None).unwrap_err();
    assert!(missing.to_string().contains("AIRK_ISOLATED_FIXTURE_CLIENT"));
    let relative = common::i4_fixture::isolated_client(Some("airk.exe".into())).unwrap_err();
    assert!(relative.to_string().contains("absolute path"));
}

#[tokio::test]
async fn workbench_settings_do_not_change_the_agent_catalog_or_relationship_read() -> Result<()> {
    let fixture = Fixture::with_runtime_topology(false, 3, None, false, false, true)?;
    let _service = fixture.start().await?;
    assert!(!fixture.control.join("agent-settings.json").exists());
    at_rest(&fixture, &[0]).await?;
    let mut mcp = McpSession::start_scope(&fixture, http::Scope::indexes([fixture.indexes[0]]))?;
    let arguments = json!({"target":"wb_trace_leaf","focus":"callers"});
    let mut first = None;
    for (i, enabled) in [
        None,
        Some("tools.coveringTests.enabled"),
        Some("tools.related.enabled"),
        None,
    ]
    .into_iter()
    .enumerate()
    {
        if let Some(key) = enabled {
            set_agent_tool(&fixture.control, key, true).await?;
        }
        let id = 22 + i as u64 * 3;
        let mut public_names = listed_tools(&mcp.request(id, "tools/list", json!({}))?)?;
        public_names.sort_unstable();
        assert_eq!(public_names, http::AGENT_TOOLS);
        let answer =
            agent_parity_body(&mcp.call_mcp(id + 1, "related_code", arguments.clone())?["result"])?;
        assert_eq!(
            answer,
            agent_parity_body(&mcp.pipe(&fixture, "related_code", &arguments).await?)?
        );
        assert_eq!(answer["status"]["coverage"], "complete");
        assert_eq!(
            answer["status"]["members"][0]["index_id"],
            json!(fixture.indexes[0])
        );
        let content = answer["result"].to_string();
        assert!(
            content.contains("wb_trace_entry") && content.contains("api/trace.rs"),
            "{answer}"
        );
        if let Some(previous) = &first {
            assert_eq!(previous, &answer);
        } else {
            first = Some(answer);
        }
        http::assert_open_read_refused(&mcp.call_mcp(
            id + 2,
            "covering_tests",
            json!({"path":"api/probe.rs","symbol":"wb_probe"}),
        )?)?;
        if let Some(key) = enabled {
            set_agent_tool(&fixture.control, key, false).await?;
        }
    }
    Ok(())
}
#[tokio::test]
async fn reads_and_controls_stay_inside_the_catalog_scope() -> Result<()> {
    let fixture = Fixture::new(true)?;
    let _service = fixture.start().await?;
    let control = &fixture.control;
    let read = |folder, path: &str| {
        let base = json!({"kind":"named","name":fixture.projects[0]});
        let request = json!({"base":base,"operation":{"op":"search","input":{"query":"boundaryneedle"}},
            "locations":{"include":[{"mode":"subtree","at":{"folder":fixture.indexes[folder],"path":path}}]},
            "usage_client":"unknown"});
        async move {
            let mut request = request;
            request["read_attempt"] = json!(crate::common::registry::read_attempt(
                Instant::now() + Duration::from_secs(60)
            )?);
            crate::common::registry::request(
                control,
                ControlMethod::EvidenceRead {
                    request: Box::new(serde_json::from_value(request)?),
                },
            )
            .await
        }
    };
    for (folder, path, expected) in [
        (0, "impl", "location_not_found"),
        (2, "api", "scope_name_unknown"),
    ] {
        let ControlResponse::EvidenceReadFailed { error } = read(folder, path).await? else {
            anyhow::bail!("a path outside the group was read");
        };
        assert_eq!(error.code, expected, "{error:?}");
        assert!(!error.retryable);
    }
    let ControlResponse::EvidenceRead { reply: narrowed } = read(0, "api").await? else {
        anyhow::bail!("the allowed member refused its api subtree");
    };
    assert_eq!(
        narrowed
            .context
            .publications
            .iter()
            .map(|member| member.index_id)
            .collect::<Vec<_>>(),
        [fixture.indexes[0]]
    );
    let result = serde_json::to_value(narrowed.result)?;
    let rows = result["output"]["results"]
        .as_array()
        .context("narrowed rows")?;
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0]["at"], place(&fixture, 0, "api/policy.md"));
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
        changes: vec![SettingChange {
            key: "tools.coveringTests.enabled".into(),
            value: Some(json!(true)),
        }],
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
    assert_eq!(document.digest, "f6b4762d20f2aec6");
    let data: Value =
        serde_json::from_slice(&fs::read(fixture.control.join("agent-settings.json"))?)?;
    assert_eq!(data["tools.coveringTests.enabled"], true);
    Ok(())
}

#[tokio::test]
async fn management_scope_switches_through_session_and_window() -> Result<()> {
    use airk_core::service::WindowScopeSelection;

    let f = Fixture::new(false)?;
    let first_root = &f.registrations[0];
    let first_source = Path::new(&first_root.root);
    let continued = first_source.join("api/second.md");
    let continued_text = "# boundaryneedle second published file for the scope cursor\n";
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
        let window = pipe::open_window(
            &f.control,
            "management scope fixture",
            indexes.clone(),
            vec![project],
        )
        .await?;
        assert_eq!(json!(window.scope_identity), grant["scope_identity"]);
        assert_eq!(json!(window.catalog_revision), grant["catalog_revision"]);

        // Session/window scope is reported by the surviving typed grant.
        assert_eq!(window.selection.index_ids, indexes);
        assert_eq!(window.selection.project_ids, [project]);
        let read = |limit, continuation| {
            let request = json!({
                "base":{"kind":"named","name":project},
                "locations":{"include":indexes.iter().map(|id|
                    json!({"mode":"subtree","at":{"folder":id,"path":"api"}})).collect::<Vec<_>>()},
                "operation":{"op":"search","input":{"query":"boundaryneedle","order":"path","limit":limit}},
                "usage_client":"unknown","continuation":continuation,
            });
            let control = &f.control;
            async move {
                let mut request = request;
                request["read_attempt"] = json!(crate::common::registry::read_attempt(
                    Instant::now() + Duration::from_secs(60)
                )?);
                crate::common::registry::request(
                    control,
                    ControlMethod::EvidenceRead {
                        request: Box::new(serde_json::from_value(request)?),
                    },
                )
                .await
            }
        };
        if let Some(cursor) = previous.take() {
            let ControlResponse::EvidenceReadFailed { error } = read(1, Some(cursor)).await? else {
                anyhow::bail!("a continuation crossed the selected members");
            };
            assert_eq!(error.code, "continuation_mismatch", "{error:?}");
            assert!(!error.retryable);
        }
        let ControlResponse::EvidenceRead { reply } = read(8, None).await? else {
            anyhow::bail!("selected group evidence refused");
        };
        assert_eq!(
            reply
                .context
                .publications
                .iter()
                .map(|member| member.index_id)
                .collect::<Vec<_>>(),
            indexes
        );
        if indexes.len() > 1 {
            let missing = reply
                .context
                .publications
                .iter()
                .find(|member| member.index_id == f.indexes[1])
                .context("unpublished index was erased")?;
            assert!(missing.revision.is_none());
            let status = serde_json::to_value(&reply.status)?;
            assert_eq!(status["coverage"], "partial");
            assert_eq!(status["coverage_gaps"][0]["index_id"], json!(f.indexes[1]));
        }
        if indexes.as_slice() == [f.indexes[0]] {
            let ControlResponse::EvidenceRead { reply: page } = read(1, None).await? else {
                anyhow::bail!("first page refused");
            };
            let cursor = page
                .continuation
                .context("published folder did not produce a continuation")?;
            let first = serde_json::to_value(page.result)?;
            assert_eq!(
                first["output"]["results"][0]["at"],
                place(&f, 0, "api/policy.md")
            );
            let ControlResponse::EvidenceRead { reply: next } =
                read(1, Some(cursor.clone())).await?
            else {
                anyhow::bail!("second page refused");
            };
            let second = serde_json::to_value(next.result)?;
            assert_eq!(
                second["output"]["results"][0]["at"],
                place(&f, 0, "api/second.md")
            );
            assert_eq!(next.continuation, None);
            assert_eq!(next.context, page.context);
            previous = Some(cursor);
        }
        if indexes.len() > 1 {
            let mut stale = selection.clone();
            stale.expected_catalog_revision =
                airk_core::index_catalog::CatalogRevision::try_from(u64::from(clock.revision) + 1)?;
            let reply = i2.call(json!({"scope_select":{"selection":stale}}))?;
            assert_eq!(reply["code"], "scoped_read_unavailable", "{reply}");
        }
    }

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

async fn open_admin_browser(
    control: &Path,
    endpoint: &airk_core::service_http::EndpointDescriptor,
    bookmark: &str,
) -> Result<(
    hyper::client::conn::http1::SendRequest<http_body_util::Full<bytes::Bytes>>,
    tokio::task::JoinHandle<Result<(), hyper::Error>>,
    hyper::header::HeaderValue,
)> {
    use airk_ipc::http_access::{self, LaunchReply};
    use bytes::Bytes;
    use http_body_util::{BodyExt, Full};
    use hyper::{Request, client::conn::http1, header};
    use hyper_util::rt::TokioIo;

    let token = http_access::load(control, endpoint)?;
    let port = endpoint.url.port();
    let host = format!("127.0.0.1:{port}");
    let origin = format!("http://{host}");
    let socket = tokio::net::TcpSocket::new_v4()?;
    let loopback = std::net::Ipv4Addr::LOCALHOST;
    // Reserve the test client's source port on the same interface before connecting.
    socket.bind((loopback, 0).into())?;
    let socket = socket
        .connect((loopback, port).into())
        .await
        .context("connect the workspace-defaults browser fixture")?;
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
    Ok((client, driver, cookie))
}

#[tokio::test]
async fn management_workspace_defaults_cross_browser_cookie_native_and_cli() -> Result<()> {
    use bytes::Bytes;
    use http_body_util::{BodyExt, Full};
    use hyper::{Request, header};

    let f = Fixture::new(false)?;
    let _service = f.start().await?;
    let listener = http::HttpMcpSession::start(&f.control, http::Scope::none())?;
    let host = format!("127.0.0.1:{}", listener.endpoint.url.port());
    let origin = format!("http://{host}");
    let open = || open_admin_browser(&f.control, &listener.endpoint, "/admin/manage/agents");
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
    let tool_args = json!({"query":"boundaryneedle","limit":32,"max_bytes":32768});
    let nested = format!("{folder}/nested");
    let mut agent_args = tool_args.clone();
    agent_args["workspace"] = json!(nested);
    http::assert_agent_argument_refused(&mcp.call_mcp(2, "search", agent_args)?, "workspace")?;
    let workspace = airk_core::service::ToolSelection::Open {
        index_ids: Vec::new(),
        index_set_ids: Vec::new(),
        workspace: Some(nested.clone()),
    };
    let answer = owner_read(&f, workspace.clone(), "search", &tool_args).await?;
    assert_eq!(answer["status"]["coverage"], "partial");
    assert_eq!(
        answer["status"]["coverage_gaps"],
        json!([{"index_id":f.indexes[1],"reason":"member_unavailable"}])
    );
    let rows = answer["result"]["output"]["results"]
        .as_array()
        .context("retained rows")?;
    let actual: std::collections::BTreeSet<_> =
        rows.iter().map(|row| row["at"].to_string()).collect();
    let mut expected = std::collections::BTreeSet::new();
    for index in [0, 2] {
        for path in [
            "api-other/policy.md",
            "api/policy.md",
            "impl/policy.md",
            "private/policy.md",
        ] {
            expected.insert(place(&f, index, path).to_string());
        }
    }
    assert_eq!(actual, expected);
    assert_eq!(rows.len(), expected.len());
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
    let no_default = mcp.call_mcp(3, "search", tool_args.clone())?;
    assert_eq!(
        body(&no_default["result"])?["error"]["code"],
        "scoped_read_unavailable"
    );
    let refusal = read_envelope(&f, workspace, "search", &tool_args).await?;
    assert_eq!(
        refusal["structuredContent"]["error"]["code"], "scoped_read_unavailable",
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

/// Compare public agent replies after authenticating both copies. The clock
/// can differ between independent observations of the same folder.
fn agent_parity_body(envelope: &Value) -> Result<Value> {
    let text = envelope["content"][0]["text"]
        .as_str()
        .context("tool text")?;
    let mut body: Value = serde_json::from_str(text)?;
    assert_eq!(
        body, envelope["structuredContent"],
        "agent text and structured reply differ"
    );
    assert_eq!(body.get("error").is_some(), envelope["isError"] == true);
    assert!(
        body.get("context").is_none() && body["error"].get("context").is_none(),
        "{body}"
    );
    if let Some(folders) = body
        .pointer_mut("/status/folders")
        .and_then(Value::as_array_mut)
    {
        for folder in folders {
            let checked = folder
                .as_object_mut()
                .and_then(|fields| fields.remove("checked_unix_ms"));
            ensure!(
                checked.is_some_and(|time| time.is_u64()),
                "folder check time missing"
            );
        }
    }
    Ok(body)
}

mod surface_closure {
    use super::*;
    use bytes::Bytes;
    use http_body_util::{BodyExt, Full};
    use hyper::client::conn::http1;
    use hyper_util::rt::TokioIo;

    /// One operation of the service that needs no folder, over the loopback listener.
    async fn service_call(
        fixture: &Fixture,
        endpoint: &airk_core::service_http::EndpointDescriptor,
        operation: &str,
        input: Value,
    ) -> Result<Value> {
        let (status, envelope) = service_exchange(fixture, endpoint, operation, input).await?;
        ensure!(
            status == 200 && envelope["ok"] == true && envelope["operation"] == operation,
            "{operation} refused: {envelope}"
        );
        Ok(envelope["result"].clone())
    }

    pub(super) async fn service_exchange(
        fixture: &Fixture,
        endpoint: &airk_core::service_http::EndpointDescriptor,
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
        let request = hyper::Request::post(format!("/admin/api/v1/call/{operation}"))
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

    #[tokio::test]
    async fn mcp_set_only_reads_its_exact_members() -> Result<()> {
        let fixture = set_scope_fixture(true)?;
        let _service = fixture.start().await?;
        let mut mcp = McpSession::start_scope(&fixture, http::Scope::sets([fixture.projects[0]]))?;
        let answer = agent_parity_body(
            &mcp.call_mcp(
                2,
                "search",
                json!({"query":"wb_probe","kind":"definition","limit":2}),
            )?["result"],
        )?;
        assert_eq!(answer["status"]["coverage"], "complete");
        assert_eq!(
            answer["status"]["selection"],
            json!({"include":[
                {"at":place(&fixture,0,""),"mode":"subtree"},
                {"at":place(&fixture,1,""),"mode":"subtree"},
            ]})
        );
        let members = answer["status"]["members"]
            .as_array()
            .context("agent members")?;
        assert_eq!(
            members
                .iter()
                .map(|member| member["index_id"].clone())
                .collect::<Vec<_>>(),
            [json!(fixture.indexes[0]), json!(fixture.indexes[1])]
        );
        let rows = answer["result"]["output"]["results"]
            .as_array()
            .context("definitions")?;
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0]["at"], place(&fixture, 0, "api/probe.rs"));
        fixture.assert_sources_unchanged()
    }
    pub(super) fn page_request(
        revision: CatalogRevision,
        project: QueryProjectId,
    ) -> ControlMethod {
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
        assert_eq!(window.selection.index_ids, fixture.indexes[..2]);
        assert_eq!(window.selection.project_ids, [fixture.projects[0]]);
        assert_eq!(window.catalog_revision, clock.revision);
        let previous = window.clone();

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
        assert_eq!(window.catalog_revision, fresh);
        assert_eq!(window.window_id, previous.window_id);
        assert_eq!(window.selection.index_ids, previous.selection.index_ids);
        assert_eq!(window.selection.project_ids, previous.selection.project_ids);
        let stale = crate::common::registry::request_for_instance(
            &fixture.control,
            ControlMethod::WindowScopeGrant {
                window_id: previous.window_id,
                lease: previous.lease.clone(),
                selection: previous.selection.clone(),
            },
            previous.service_instance,
        )
        .await?;
        assert_eq!(
            serde_json::to_value(stale)?,
            json!({"status":"failure","code":"scoped_read_unavailable"})
        );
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
        pipe::renew(&fixture.control, &window).await?;
        pipe::close_window(&fixture.control, &window).await?;
        assert!(!pipe::renew_if_known(&fixture.control, &window).await?);
        fixture.assert_sources_unchanged()
    }

    #[tokio::test]
    async fn stale_editor_membership_page_refuses_before_admin_can_read_the_fresh_set() -> Result<()>
    {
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
        let catalog = service_call(
            &fixture,
            &transport.transport.endpoint,
            "catalog.page",
            serde_json::to_value(page_request(clock.revision, project))?,
        )
        .await?;
        assert_eq!(catalog["page"], serde_json::to_value(&page)?);
        let evidence = common::native::owner_evidence(
            &fixture.control,
            &project.to_string(),
            json!({"op":"search","input":{"query":"boundaryneedle"}}),
            None,
            None,
        )
        .await?
        .map_err(|error| anyhow::anyhow!("fresh group evidence refused: {error:?}"))?;
        assert_eq!(
            evidence
                .context
                .publications
                .iter()
                .map(|member| member.index_id)
                .collect::<Vec<_>>(),
            fixture.indexes[..2]
        );
        let status = serde_json::to_value(&evidence.status)?;
        assert_eq!(status["coverage"], "complete");
        assert_eq!(
            status["selection"],
            json!({"include":[
                {"at":place(&fixture,0,""),"mode":"subtree"},
                {"at":place(&fixture,1,""),"mode":"subtree"},
            ]})
        );
        fixture.assert_sources_unchanged()
    }

    #[tokio::test]
    async fn missing_exclusions_reports_a_renamed_folder_on_owner_surfaces() -> Result<()> {
        let fixture = Fixture::new(true)?;
        let service = fixture.start().await?;
        let index = fixture.indexes[2];
        let id = index.to_string();
        let root = Path::new(&fixture.registrations[2].root);
        let draft =
            permanent_trim::policy_draft(&fixture, 81, permanent_trim::trim_selector()).await?;
        permanent_trim::apply_policy(&fixture, &draft).await?;
        let saved = permanent_trim::wait_policy(&fixture).await?;
        let mcp = McpSession::start_scope(&fixture, http::Scope::none())?;
        let endpoint = &mcp.transport.endpoint;
        let ordinary_policy = json!({"catalog_policy_status":{"index_id":index}});
        let before_policy = service_call(
            &fixture,
            endpoint,
            "catalog.policy_status",
            ordinary_policy.clone(),
        )
        .await?;
        let ordinary_status = || {
            service_call(
                &fixture,
                endpoint,
                "indexes.status",
                json!({"index_id":index}),
            )
        };
        // The policy receipt is durable before the worker's last job sample clears.
        // Compare the rename against ordinary status after that exact job leaves.
        let applying_job = json!(saved.job);
        let present = tokio::time::timeout(Duration::from_secs(60), async {
            let mut polls = tokio::time::interval(Duration::from_millis(100));
            loop {
                polls.tick().await;
                let reply = ordinary_status().await?;
                let status = body(&reply["result"])?;
                let Some(job) = status["freshness"].get("job") else {
                    return Ok::<_, anyhow::Error>(reply);
                };
                ensure!(
                    job["job_id"] == applying_job,
                    "unexpected job before the rename: {job}"
                );
            }
        })
        .await
        .context("the completed exclusion job stayed in ordinary index status")??;

        fs::rename(root.join("private"), root.join("renamed"))?;
        let expected = json!({"total":1,"truncated":false,"paths":[place(&fixture,2,"private")]});
        let clock = pipe::clock(&fixture.control).await?;
        let before = ordinary_status().await?;
        let admin = service_call(
            &fixture, endpoint, "catalog.missing_exclusions",
            json!({"catalog_missing_exclusions":{"request":{
                "index_id":index, "namespace":clock.namespace, "expected_catalog_revision":clock.revision
            }}}),
        ).await?;
        assert_eq!(admin["missing_exclusions"], expected);
        assert_eq!(admin["policy_digest"], json!(saved.policy.identity()?));
        let status = ordinary_status().await?;
        let stale_revision = clock.revision.get() - 1;
        let stale = service_call(
            &fixture, endpoint, "catalog.missing_exclusions",
            json!({"catalog_missing_exclusions":{"request":{
                "index_id":index, "namespace":clock.namespace, "expected_catalog_revision":stale_revision
            }}}),
        ).await?;
        assert!(stale.get("missing_exclusions").is_none());
        let args = ["index", "status", "--in", &id, "--json"];
        let cli = common::ctl::data(&public(&fixture, &args).await?)?;
        assert_eq!(cli["folders"][0]["missing_exclusions"], expected);
        assert!(
            cli["folders"][0]["index_status"]
                .get("missing_exclusions")
                .is_none()
        );
        assert!(body(&status["result"])?.get("missing_exclusions").is_none());
        let exclusions =
            service_call(&fixture, endpoint, "catalog.policy_status", ordinary_policy).await?;
        assert_eq!(
            serde_json::to_vec(&exclusions)?,
            serde_json::to_vec(&before_policy)?
        );
        let normal_status = |reply: &Value| -> Result<Value> {
            let mut body = body(&reply["result"])?;
            if let Some(scope) = body["scope_observation"].as_object_mut() {
                scope.remove("fingerprint");
            }
            body.as_object_mut()
                .context("status object")?
                .remove("observed_unix_ms");
            body["freshness"]
                .as_object_mut()
                .context("freshness object")?
                .remove("checked_unix_ms");
            Ok(body)
        };
        let at_rename = |mut status: Value| -> Result<Value> {
            // A real rename can itself schedule reconciliation at any time after
            // it. Compare the rest of ordinary status.
            status
                .as_object_mut()
                .context("status object")?
                .remove("health");
            status["freshness"]
                .as_object_mut()
                .context("freshness object")?
                .remove("reason");
            Ok(status)
        };
        let absent = at_rename(normal_status(&status)?)?;
        assert_eq!(
            serde_json::to_vec(&at_rename(normal_status(&before)?)?)?,
            serde_json::to_vec(&absent)?
        );
        assert_parity(
            "ordinary index status after an excluded path goes away",
            &at_rename(normal_status(&present)?)?,
            &absent,
        )?;
        assert!(exclusions.get("missing_exclusions").is_none());
        assert_eq!(exclusions["snapshot"]["policy"], json!(saved.policy));
        let text = public(&fixture, &["index", "status", "--in", &id]).await?;
        assert!(text.status.success());
        assert!(String::from_utf8(text.stdout)?.contains(
            "1 excluded path is no longer there. If it was renamed or moved, its files may now be indexed."
        ));

        // The warning did not alter source eligibility. Use the saved policy
        // to refresh the private index and then restore the old name.
        drop(mcp);
        drop(service);
        let registration = &fixture.registrations[2];
        let kernel = airk_kernel::Kernel::open_service_collection(
            &registration.root,
            Some(registration.data_root.clone().into()),
            &registration.collection,
        )?;
        kernel.index()?;
        assert!(
            kernel
                .list_files("renamed/", 16, 8192)?
                .paths
                .iter()
                .any(|path| path == "renamed/policy.md")
        );
        drop(kernel);

        fs::rename(root.join("renamed"), root.join("private"))?;
        let _service = fixture.start().await?;
        let restored = common::ctl::data(&public(&fixture, &args).await?)?;
        assert!(restored["folders"][0].get("missing_exclusions").is_none());
        fixture.assert_sources_unchanged()
    }

    #[tokio::test]
    async fn missing_exclusions_reports_a_renamed_group_exclusion_on_owner_surfaces() -> Result<()>
    {
        let fixture = Fixture::new(true)?;
        let service = fixture.start().await?;
        let id = fixture.indexes[2].to_string();
        let root = Path::new(&fixture.registrations[2].root);
        let exclude = format!("{id}:private");
        let name = "Reading group";
        reviewed(
            &fixture,
            &[
                "group",
                "create",
                name,
                "--member",
                &id,
                "--exclude-path",
                &exclude,
            ],
        )
        .await?;
        let mcp = McpSession::start_scope(&fixture, http::Scope::none())?;
        let args = ["group", "show", name, "--json"];
        let before = common::ctl::data(&public(&fixture, &args).await?)?;
        let project: QueryProjectId = serde_json::from_value(before["group"]["id"].clone())?;
        let revision = pipe::clock(&fixture.control).await?.revision;
        let input = serde_json::to_value(page_request(revision, project))?;
        let before_page = service_call(
            &fixture,
            &mcp.transport.endpoint,
            "catalog.page",
            input.clone(),
        )
        .await?;

        fs::rename(root.join("private"), root.join("renamed"))?;
        let cli = common::ctl::data(&public(&fixture, &args).await?)?;
        let admin = service_call(&fixture, &mcp.transport.endpoint, "catalog.page", input).await?;
        let expected = json!({"total":1,"truncated":false,"paths":[place(&fixture,2,"private")]});
        assert_eq!(cli["missing_exclusions"], expected);
        assert_eq!(admin["page"]["missing_exclusions"], expected);
        let mut after = admin["page"].clone();
        after
            .as_object_mut()
            .context("group page object")?
            .remove("missing_exclusions");
        assert_eq!(
            serde_json::to_vec(&after)?,
            serde_json::to_vec(&before_page["page"])?
        );
        let text = public(&fixture, &["group", "show", name]).await?;
        assert!(text.status.success());
        assert!(String::from_utf8(text.stdout)?.contains(
            "1 excluded path is no longer there. If it was renamed or moved, its files may now appear in searches of this group."
        ));
        assert!(
            cli["members"][0]["rules"]
                .as_array()
                .context("group rules")?
                .iter()
                .any(|rule| {
                    rule["mode"] == "exclude" && rule["at"] == place(&fixture, 2, "private")
                })
        );

        let mut group_without_note = cli;
        group_without_note
            .as_object_mut()
            .context("group output")?
            .remove("missing_exclusions");
        assert_eq!(group_without_note, before);
        let mut agent = McpSession::start_configured(&fixture, &project.to_string())?;
        for (id, tool, input) in [
            (2, "search", json!({"query":"boundaryneedle"})),
            (3, "project_overview", json!({})),
            (4, "map_change", json!({"target":"api/policy.md"})),
            (
                5,
                "read_source",
                json!({"path":"api/policy.md","lines":"1:2"}),
            ),
        ] {
            let reply = agent.call_mcp(id, tool, input)?;
            assert!(reply.get("error").is_none(), "{reply}");
            let answer = agent_parity_body(&reply["result"])?;
            assert!(answer.get("error").is_none(), "{tool}: {answer}");
            assert!(
                !answer.to_string().contains("missing_exclusions"),
                "{tool}: {answer}"
            );
        }
        let status = agent.call_mcp(6, "airk_status", json!({}))?;
        assert!(
            !status.to_string().contains("missing_exclusions"),
            "{status}"
        );
        let reply = agent.call_mcp(7, "catalog.missing_exclusions", json!({}))?;
        assert!(
            reply.get("error").is_some() || reply["result"]["isError"] == true,
            "{reply}"
        );
        drop(agent);
        drop(mcp);
        drop(service);

        let registration = &fixture.registrations[2];
        let kernel = airk_kernel::Kernel::open_service_collection(
            &registration.root,
            Some(registration.data_root.clone().into()),
            &registration.collection,
        )?;
        kernel.index()?;
        assert!(
            kernel
                .list_files("renamed/", 16, 8192)?
                .paths
                .iter()
                .any(|path| path == "renamed/policy.md")
        );
        drop(kernel);

        fs::rename(root.join("renamed"), root.join("private"))?;
        let _service = fixture.start().await?;
        assert!(
            common::ctl::data(&public(&fixture, &args).await?)?
                .get("missing_exclusions")
                .is_none()
        );
        fixture.assert_sources_unchanged()
    }

    #[tokio::test]
    async fn cli_index_status_matches_admin_for_a_whole_folder() -> Result<()> {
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
            let reply = service_call(
                &fixture,
                endpoint,
                "indexes.status",
                json!({"index_id":index}),
            )
            .await?;
            assert_eq!(reply["status"], "tool_result", "{reply}");
            let mut admin = body(&reply["result"])?;
            let output = public(
                &fixture,
                &["index", "status", "--in", &index_text, "--json"],
            )
            .await?;
            let document = common::ctl::data(&output)?;
            let [folder] = document["folders"]
                .as_array()
                .context("CLI status folders")?
                .as_slice()
            else {
                anyhow::bail!("CLI returned more than the selected folder: {document}");
            };
            assert_eq!(folder["index_id"], json!(index));
            let mut owner = folder["index_status"].clone();
            for payload in [&mut admin, &mut owner] {
                assert_eq!(payload["schema"], "airk.index.status/3", "{payload}");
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
                "whole-index status through the CLI and Admin",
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
        let reply = service_call(
            &fixture,
            &endpoint.transport.endpoint,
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
        let reply = service_call(
            &fixture,
            &endpoint.transport.endpoint,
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
    async fn exhausted_worker_refusal_matches_native_window_and_mcp() -> Result<()> {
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
        let folder = index.to_string();
        let owner = common::native::owner_evidence(
            &fixture.control,
            &project.to_string(),
            json!({"op":"search","input":{"query":"boundaryneedle","limit":1}}),
            None,
            None,
        )
        .await?
        .err()
        .context("exhausted worker answered its owner")?;
        assert_eq!(owner.code, "worker_start_exhausted", "{owner:?}");
        assert!(!owner.retryable);

        let mut mcp = McpSession::start_configured(&fixture, &folder)?;
        let query = json!({"query":"boundaryneedle","limit":1});
        let reply = mcp.call_mcp(2, "search", query.clone())?;
        let answer = agent_parity_body(&reply["result"])?;
        assert_eq!(
            answer,
            agent_parity_body(&mcp.pipe(&fixture, "search", &query).await?)?
        );
        assert_eq!(answer["status"]["coverage"], "partial", "{answer}");
        assert_eq!(
            answer["status"]["coverage_gaps"],
            json!([{"index_id":index,"reason":"member_unavailable"}])
        );
        assert_eq!(answer["result"]["output"]["results"], json!([]), "{answer}");
        fixture.assert_sources_unchanged()
    }

    #[tokio::test]
    async fn owner_and_agent_search_keep_the_same_group_membership() -> Result<()> {
        let fixture = Fixture::with_agent_code(true, true)?;
        let _service = fixture.start().await?;
        at_rest(&fixture, &[2]).await?;
        let group = fixture.projects[2].to_string();
        let arguments = json!({"query":"wb_probe","kind":"definition"});
        let owner = common::native::owner_evidence(
            &fixture.control,
            &group,
            json!({"op":"search","input":arguments}),
            None,
            None,
        )
        .await?
        .map_err(|error| anyhow::anyhow!("group read refused: {error:?}"))?;
        let mut mcp = McpSession::start_configured(&fixture, &group)?;
        let reply = mcp.call_mcp(2, "search", arguments.clone())?;
        let agent = agent_parity_body(&reply["result"])?;
        assert_eq!(
            agent,
            agent_parity_body(&mcp.pipe(&fixture, "search", &arguments).await?)?
        );
        assert_eq!(agent["status"]["coverage"], "complete");
        assert_eq!(
            agent["status"]["selection"],
            json!({"include":[
                {"at":place(&fixture,2,""),"mode":"subtree"}
            ]})
        );
        assert_eq!(agent["result"], serde_json::to_value(&owner.result)?);
        let rows = agent["result"]["output"]["results"]
            .as_array()
            .context("definition results")?;
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0]["at"], place(&fixture, 2, "api/probe.rs"));
        assert_eq!(
            rows[0]["citation"]["location"],
            json!({"Lines":{"start":2,"end":2}})
        );
        fixture.assert_sources_unchanged()
    }
    #[tokio::test]
    async fn a_dated_source_read_keeps_its_native_witness() -> Result<()> {
        use sha2::{Digest, Sha256};
        let fixture = Fixture::with_runtime_topology(true, 3, None, false, false, true)?;
        let _service = fixture.start().await?;
        at_rest(&fixture, &[2]).await?;
        let folder = fixture.indexes[2].to_string();
        let path = "api/probe.rs";
        let source = Path::new(&fixture.registrations[2].root).join(path);
        let saved = fs::read(&source)?;
        let hash = Sha256Digest::from_bytes(Sha256::digest(&saved).into()).to_string();
        let read = |operation, context| {
            common::native::owner_evidence(&fixture.control, &folder, operation, context, None)
        };
        let baseline = read(
            json!({"op":"read","input":{"path":path,
            "lines":{"start":1,"end":1}}}),
            None,
        )
        .await?
        .map_err(|error| anyhow::anyhow!("indexed line refused: {error:?}"))?;
        let opened = serde_json::to_value(&baseline.result)?;
        let line = &opened["output"];
        assert_eq!(line["text"], "// Nested definition.");
        assert_eq!(line["at"], place(&fixture, 2, path));
        assert_eq!(
            line["citation"]["location"],
            json!({"Lines":{"start":1,"end":1}})
        );
        assert_eq!(line["citation"]["content_hash"], hash);
        assert_eq!(line["verification"], "matched");
        let reference = line["ref"].as_str().context("indexed reference")?;
        let follow = json!({"op":"read","input":{"ref":reference}});
        let mut wrong = baseline.context.clone();
        wrong.publications[0]
            .revision
            .as_mut()
            .context("published folder")?
            .revision = Sha256Digest::from_bytes([0xff; 32]);
        let refused = read(follow.clone(), Some(&wrong))
            .await?
            .err()
            .context("the wrong publication was read")?;
        assert_eq!(refused.code, "read_context_changed", "{refused:?}");
        assert!(!refused.retryable);

        fs::write(&source, b"// Saved bytes changed after indexing.\n")?;
        let after = read(follow, Some(&baseline.context))
            .await?
            .map_err(|error| anyhow::anyhow!("the retained line refused: {error:?}"))?;
        assert_eq!(after.context, baseline.context);
        let later = serde_json::to_value(&after.result)?;
        assert_eq!(later["output"]["verification"], "mismatch");
        let mut expected = opened;
        expected["output"]["verification"] = json!("mismatch");
        assert_eq!(later, expected);
        assert_eq!(
            fs::read(source)?,
            b"// Saved bytes changed after indexing.\n"
        );
        Ok(())
    }
    #[tokio::test]
    async fn model_free_full_reads_preserve_native_order_and_scope() -> Result<()> {
        use airk_core::agent_assist::settings::{
            MAX_FILE_BYTES, SETTINGS_FILE, SettingChange, SettingsApply,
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
        let set = fixture.projects[2].to_string();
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
        let (status, refusal) =
            service_exchange(&fixture, &endpoint, "workbench.scoring_status", json!({})).await?;
        assert_eq!(
            (status.as_u16(), &refusal["error"]["code"]),
            (404, &json!("admin_operation_unknown"))
        );

        for (id, kind) in [(2, json!("definition")), (3, Value::Null)] {
            let mut input = json!({"query":"wb_probe","sort":"path"});
            let mut native_input = json!({"query":"wb_probe","order":"path"});
            if !kind.is_null() {
                input["kind"] = kind.clone();
                native_input["kind"] = kind;
            }
            let owner = common::native::owner_evidence(
                &fixture.control,
                &set,
                json!({"op":"search","input":native_input}),
                None,
                None,
            )
            .await?
            .map_err(|error| anyhow::anyhow!("native evidence refused: {error:?}"))?;
            let network = mcp.call_mcp(id, "search", input.clone())?;
            assert!(
                network["result"]["_meta"]
                    .get("airk.workbench.search-scoring/1")
                    .is_none()
            );
            let answer = agent_parity_body(&network["result"])?;
            assert_eq!(
                agent_parity_body(&mcp.pipe(&fixture, "search", &input).await?)?,
                answer
            );
            assert_eq!(answer["result"], serde_json::to_value(&owner.result)?);
            assert_eq!(answer["status"]["coverage"], "complete");
            assert_eq!(
                answer["status"]["selection"],
                json!({"include":[
                    {"at":place(&fixture,2,""),"mode":"subtree"},
                ]})
            );
            let rows = answer["result"]["output"]["results"]
                .as_array()
                .context("same ranked results")?;
            let [row] = rows.as_slice() else {
                anyhow::bail!("search evidence broadened: {rows:?}")
            };
            assert_eq!(row["at"], place(&fixture, 2, "api/probe.rs"));
            assert_eq!(
                row["citation"]["location"],
                json!({"Lines":{"start":2,"end":2}})
            );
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
    async fn agent_catalog_and_owner_reads_preserve_evidence() -> Result<()> {
        let fixture = Fixture::with_runtime_topology(true, 3, None, false, false, true)?;
        let _service = fixture.start().await?;
        at_rest(&fixture, &[2]).await?;
        set_agent_tool(&fixture.control, "tools.related.enabled", true).await?;
        let project = fixture.projects[2];
        let index = fixture.indexes[2];
        let project_id = project.to_string();
        let mut mcp = McpSession::start_scope(&fixture, http::Scope::indexes([index]))?;
        let mut advertised = listed_tools(&mcp.request(2, "tools/list", json!({}))?)?;
        advertised.sort_unstable();
        assert_eq!(advertised, http::AGENT_TOOLS);

        let shown =
            common::ctl::data(&public(&fixture, &["group", "show", &project_id, "--json"]).await?)?;
        assert_eq!(shown["group"]["id"], json!(project), "{shown}");
        let missing =
            QueryProjectId::from_identity(Incarnation::from_bytes([0xfa; 16])).to_string();
        common::ctl::error(&public(&fixture, &["group", "show", &missing, "--json"]).await?)?;

        let arguments = json!({"query":"wb_probe","kind":"definition"});
        let search = mcp.call_mcp(10, "search", arguments.clone())?;
        let answer = agent_parity_body(&search["result"])?;
        let owner = common::native::owner_evidence(
            &fixture.control,
            &index.to_string(),
            json!({"op":"search","input":arguments}),
            None,
            None,
        )
        .await?
        .map_err(|error| anyhow::anyhow!("owner read refused: {error:?}"))?;
        assert_eq!(answer["result"], serde_json::to_value(&owner.result)?);
        assert_eq!(
            answer["result"]["output"]["results"][0]["at"],
            place(&fixture, 2, "api/probe.rs")
        );
        assert_eq!(
            answer["result"]["output"]["results"][0]["citation"]["location"],
            json!({"Lines":{"start":2,"end":2}})
        );
        for (id, name) in [
            (11, "find_code"),
            (12, "airk_find_code"),
            (13, "airk_related_code"),
        ] {
            http::assert_open_read_refused(&mcp.call_mcp(id, name, json!({}))?)?;
        }
        let help = json!({"topic":"searching"});
        let scoped_help = mcp.call_mcp(50, "airk_help", help.clone())?;
        assert_eq!(body(&scoped_help["result"])?["topic"], "searching");
        let mut release_help = McpSession::start_scope(&fixture, http::Scope::none())?;
        assert_eq!(
            body(&release_help.call_mcp(50, "airk_help", help.clone())?["result"])?,
            body(&scoped_help["result"])?
        );
        let unadvertised =
            mcp.request(51, "tools/call", json!({"name":"help","arguments":help}))?;
        http::assert_open_read_refused(&unadvertised)?;
        Ok(())
    }
}
