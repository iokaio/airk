// SPDX-License-Identifier: Apache-2.0
//! The `airk` command line (split plan §6): argument parsing, the I1 calls
//! and the I2 output and exit classes. `main` runs it over the process streams;
//! tests run the same code in process with captured streams.
//!
//! This build serves `--version`, `version`, `tools list|help|call` and the
//! fifteen evidence reads; every other command answers the typed
//! `not_yet_served` refusal (exit 5) until its handler lands. The service is
//! found through `--service-runtime-dir` until installation discovery (step 3b).
use crate::contract::{
    ErrorLine, ExitClass, I2_CONTRACT, I2_CONTRACTS_SUPPORTED, Installation, InstallationState,
    PRODUCT, VERSION_SCHEMA, VersionDocument,
};
use crate::evidence::EvidenceCommand;
use crate::{install::Recorded, own_digest, service::ServiceControl};
use airk_core::service::{
    ControlMethod, ControlResponse, ProjectBinding, ToolResponseMode, ToolSelection,
    ToolsCatalogDetail,
};
use clap::{CommandFactory, FromArgMatches, Parser, Subcommand};
use serde_json::{Map, Value};
use sha2::{Digest, Sha256};
use std::cell::OnceCell;
use std::ffi::OsString;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::rc::Rc;

mod read_context;
pub use read_context::InvocationReadContext;

const CLI_NAME: &str = "airk";
const VERSION: &str = env!("CARGO_PKG_VERSION");
/// Capabilities of the served operations of this build (contracts §3.5); an
/// unserved operation's capability is absent. `window-scope/1`: W4 and
/// single-index reads under it (selection authority S1b).
const CAPABILITIES: &[&str] = &[
    "session/2",
    "events/1",
    "journal/1",
    "tools/1",
    "agents/1",
    "agents-launch/1",
    "agents-verify/1",
    "agents-entry-remove/1",
    "agents-manual/1",
    "admin-launch/1",
    "window-scope/1",
    "admin-management/1",
];

/// The streams and environment one run uses.
pub struct Io<'a> {
    /// Original session read custody; standalone commands have no earlier parent.
    pub read_attempt: Option<InvocationReadContext>,
    pub stdin: &'a mut dyn std::io::Read,
    pub stdout: &'a mut dyn Write,
    pub stderr: &'a mut dyn Write,
    /// `AIRK_MCP_RESPONSE_MODE=full`, as the pre-split CLI read it.
    pub full_responses: bool,
    /// The `airk session` window whose W4 grant a read with no explicit
    /// selection uses (window_plane.json `scope_select_in_memory_grant`).
    /// `None` outside a session.
    pub window: Option<&'a mut WindowRoute>,
}

/// A session's window-scope read routing: M3 `ToolSelection::Window`, fenced
/// to the session's service instance. The lease never reaches an argument,
/// a flag or an output.
pub struct WindowRoute {
    pub window_id: airk_core::identity::Incarnation,
    pub lease: airk_core::service::WindowLease,
    pub instance: airk_core::identity::Incarnation,
    /// The exact catalog selection present when this route was captured.
    pub selection: Option<airk_core::service::WindowScopeSelection>,
    /// The original W4 identity kept only across an automatic Q4 reselect.
    pub grant_anchor: Option<airk_core::identity::Sha256Digest>,
    /// The routed call's refusal code (`ControlResponse::Failure`), set by
    /// the call so the session can react to `scoped_read_unavailable`.
    pub refused: Option<String>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Output {
    Text,
    Json,
}

/// One run's output mode and streams.
struct Context<'a, 'b> {
    output: Output,
    io: &'a mut Io<'b>,
}

#[derive(Parser)]
#[command(
    name = CLI_NAME,
    version,
    about = "AIRK command-line client: reaches the AIRK service through its local control endpoint",
    disable_help_subcommand = true
)]
struct Cli {
    /// Result and error format: json writes one JSON document or error line.
    #[arg(long, global = true, value_parser = ["json", "text"], default_value = "text")]
    output: String,
    /// The AIRK service's control directory.
    #[arg(long, global = true)]
    service_runtime_dir: Option<PathBuf>,
    /// A registered project binding.
    #[arg(long, global = true)]
    service_project: Option<ProjectBinding>,
    /// Catalog project ID, including its prj_ prefix.
    #[arg(long, global = true)]
    project: Option<airk_core::index_catalog::QueryProjectId>,
    /// The project folder (default: the current folder).
    #[arg(long, global = true, default_value = ".")]
    root: PathBuf,
    /// The project's data folder (default: the installation's data location).
    #[arg(long, global = true)]
    data_dir: Option<PathBuf>,
    #[arg(long, global = true, default_value = "default")]
    collection: String,
    // A hidden fixture option must follow the public options in Help.
    #[cfg(all(windows, debug_assertions, feature = "test-i4-fixture"))]
    #[arg(long, global = true, hide = true)]
    fixture_i4_root: Option<PathBuf>,
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Open AIRK Management Overview or a saved browser screen.
    Open {
        /// Open an exact saved Admin route.
        #[arg(long, conflicts_with = "page")]
        path: Option<String>,
        #[command(flatten)]
        page: AdminPage,
    },
    /// Replace the browser HTTP access token and invalidate browser cookies.
    Rotate,
    /// Review and submit a public bug report, feature request or feedback.
    Feedback,
    /// Run and inspect bounded native QA cases.
    Case {
        #[command(subcommand)]
        action: case::Command,
    },
    /// Open the browser Workbench with --web or prepare a local preview.
    Workbench {
        #[command(flatten)]
        launch: crate::workbench::ConsoleOptions,
        #[command(subcommand)]
        action: Option<crate::workbench::Command>,
    },
    /// Print the version document: airk, its contracts and the installation.
    Version,
    /// The unified tools: list, help and call.
    Tools {
        #[command(subcommand)]
        action: ToolsCommand,
    },
    /// Acknowledge an existing reviewed index mapping and prepare its reserved storage.
    ///
    /// In an authority-1 catalog, --root/--data-dir/--collection must exactly match an existing ready index. New indexes use the reviewed index setup: `airk library setup` (or the admin pages' Index library); init creates no index or grant.
    /// Authority-zero services retain their legacy registration behavior. For a service on an explicit control directory (the `service-foreground` role), use `airk service register --runtime-dir <control>` instead.
    Init,
    /// Serve one editor window's framed session (protocol 2) on stdin/stdout.
    Session {
        /// The window label shown to agents (at most 128 bytes).
        #[arg(long)]
        label: Option<String>,
        /// Exit when the parent process (the editor's extension host) exits.
        #[arg(long)]
        owner_watch: bool,
    },
    // Old client configuration may still invoke this command until cleanup.
    #[command(hide = true)]
    Hook {
        #[arg(value_name = "CLIENT")]
        _client: String,
        #[arg(value_name = "EVENT")]
        _event: Option<String>,
    },
    /// Agent configuration: endpoint, manual, list, connect, repair and remove; agents need no token (U110).
    Agents {
        #[command(subcommand)]
        action: AgentsCommand,
    },
    /// Workspace default scopes agents read when a call names no index or index set (U110).
    Scope {
        #[command(subcommand)]
        action: ScopeCommand,
    },
    /// Open AIRK Admin in the browser or print its local bookmark.
    Admin {
        #[command(subcommand)]
        action: AdminCommand,
    },
    /// Read global and project settings, or apply an owner settings request.
    Settings {
        #[command(subcommand)]
        action: crate::workbench::SettingsCommand,
    },
    /// Read records and manage their retention or disclosure.
    Records {
        #[command(subcommand)]
        action: crate::workbench::RecordsCommand,
    },
    #[command(flatten)]
    General(Box<crate::workbench::GeneralCommand>),
    /// Apply a guarded project configuration draft from --file or --stdin (JSON with an "operation").
    Configure {
        #[arg(long, required_unless_present = "stdin", conflicts_with = "stdin")]
        file: Option<PathBuf>,
        #[arg(long)]
        stdin: bool,
    },
    /// Local usage reporting for the selected project: report, policy, configure (mode), clear, feedback, import, calibrate.
    Usage {
        #[command(subcommand)]
        action: UsageCommand,
    },
    /// Queue indexing, inspect publication status or control indexing.
    #[command(args_conflicts_with_subcommands = true)]
    Index {
        #[arg(long)]
        full: bool,
        #[command(subcommand)]
        action: Option<crate::workbench::IndexCommand>,
    },
    /// Queue an inspection of the project's configuration and index.
    Inspect,
    /// Print the project's live indexing progress: the running job's phase and counts, pending and queued jobs, and pause state.
    Progress,
    /// Read, retry or cancel one job by its ID.
    Jobs {
        #[command(subcommand)]
        action: JobsCommand,
    },
    /// List, show, and set up indexes in the Index library (AIRK Management).
    Library {
        #[command(subcommand)]
        action: library::LibraryCommand,
    },
    /// List the folders in PATH (folders only, links never followed), or the starting list without one (M24: AIRK Admin's Browse dialog).
    Folders {
        /// An absolute folder path; omit it for drives, your home folder and the AIRK data location.
        path: Option<String>,
        /// Include hidden folders.
        #[arg(long)]
        hidden: bool,
        /// Continue after this folder name (the previous page's `continuation`).
        #[arg(long, requires = "path")]
        after: Option<String>,
        /// The service's control directory (default: --service-runtime-dir, else the installation's).
        #[arg(long)]
        runtime_dir: Option<PathBuf>,
    },
    /// List the projects registered with the service (same fields as the MCP `projects` tool).
    Projects {
        /// The service's control directory (default: --service-runtime-dir, else the installation's).
        #[arg(long)]
        runtime_dir: Option<PathBuf>,
    },
    /// Preview, approve or observe setup of an indexed folder.
    Folder {
        #[command(subcommand)]
        action: library::FolderCommand,
    },
    /// Report the selected service and optional index readiness without starting it.
    Doctor {
        /// Inspect publication and coverage for this index by name or ID.
        #[arg(long, value_parser = clap::builder::NonEmptyStringValueParser::new())]
        index: Option<String>,
    },
    /// The AIRK service: start, stop, status, logs, requests and management.
    Service {
        #[command(subcommand)]
        action: ServiceCommand,
    },
    #[command(flatten)]
    Evidence(Box<EvidenceCommand>),
}

#[derive(Subcommand)]
#[command(disable_help_subcommand = true)]
enum AdminCommand {
    /// Print the local AIRK Admin bookmark.
    Url {
        /// The service's control directory (default: --service-runtime-dir, else the installation's).
        #[arg(long)]
        runtime_dir: Option<PathBuf>,
        #[command(flatten)]
        page: AdminPage,
    },
}

/// The Admin screen to open.
#[derive(clap::Args)]
struct AdminPage {
    /// The page to open.
    #[arg(long, value_parser = crate::admin::PAGES)]
    page: Option<String>,
    /// Fill in this folder on Add a folder. Works with --page index-library.
    #[arg(long = "for-folder", value_name = "FOLDER", requires = "page")]
    for_folder: Option<PathBuf>,
    /// Open this index, by its name or ID. Works with --page index-library.
    #[arg(
        long = "show-index",
        value_name = "INDEX",
        requires = "page",
        conflicts_with = "for_folder"
    )]
    show_index: Option<String>,
}

#[derive(Subcommand)]
#[command(disable_help_subcommand = true)]
enum AgentsCommand {
    /// Inspect, install, update, remove or restore AIRK activity skills in a personal agent profile.
    Skills(crate::agents::skills::Command),
    /// Read the local HTTPS endpoint agents use (URL and TLS issuer); no token is needed (U110).
    Endpoint {
        /// The service's control directory (default: --service-runtime-dir, else the installation's).
        #[arg(long)]
        runtime_dir: Option<PathBuf>,
    },
    /// Print exact manual setup text for a selected client and file, without editing it.
    Manual {
        #[arg(long)]
        runtime_dir: Option<PathBuf>,
        #[arg(long, value_enum)]
        client: crate::agents::Client,
        /// Use this user's configuration file instead of the project file.
        #[arg(long)]
        user: bool,
        /// The project folder (default: the current directory).
        #[arg(
            id = "agent-project-folder",
            long = "project-folder",
            value_name = "PROJECT"
        )]
        project: Option<PathBuf>,
        #[arg(long, default_value = "airk")]
        server_key: String,
    },
    /// Classify AIRK's entries in agent configuration files; read-only.
    List {
        /// The service's control directory (default: --service-runtime-dir, else the installation's).
        #[arg(long)]
        runtime_dir: Option<PathBuf>,
        /// A project folder to check (repeatable; default: the current directory).
        #[arg(long = "project-folder")]
        projects: Vec<PathBuf>,
        /// Leave this user's agent configuration files out.
        #[arg(long)]
        no_user: bool,
    },
    /// Write the AIRK entry for Claude Code, Codex or VS Code: the live loopback endpoint URL,
    /// the X-AIRK-Response-Mode header and, with --scope, the X-AIRK-Scope header; no
    /// credential (U110).
    ///
    /// An agent never chooses its scope. Its calls read the configured scope, else the
    /// workspace default of the folder its client has open (`airk scope default`).
    Connect {
        /// The service's control directory (default: --service-runtime-dir, else the installation's).
        #[arg(long)]
        runtime_dir: Option<PathBuf>,
        #[arg(long, value_enum)]
        client: crate::agents::Client,
        /// Write the user-level file instead of the project's.
        #[arg(long)]
        user: bool,
        /// The project folder (default: the current directory).
        #[arg(
            id = "agent-project-folder",
            long = "project-folder",
            value_name = "PROJECT"
        )]
        project: Option<PathBuf>,
        #[arg(long, default_value = "airk")]
        server_key: String,
        /// The index set or index this agent reads, by id or name; written as the entry's
        /// X-AIRK-Scope header. Connecting again with another --scope replaces it.
        #[arg(long = "scope")]
        configured_scope: Option<String>,
        /// Unused since U110 (no credential helper is written).
        #[arg(long = "client-executable")]
        airkctl: Option<PathBuf>,
    },
    /// Rewrite AIRK entries that name another endpoint or still carry legacy credential
    /// fields (Authorization, headersHelper, http_headers_helper, bearer_token_env_var) to the
    /// URL-only form (U110).
    Repair {
        /// The service's control directory (default: --service-runtime-dir, else the installation's).
        #[arg(long)]
        runtime_dir: Option<PathBuf>,
        /// Ignored since U110: agent connections no longer exist.
        #[arg(long)]
        connection_id: Option<airk_core::identity::Incarnation>,
        /// A project folder to check (repeatable; default: the current directory).
        #[arg(long = "project-folder")]
        projects: Vec<PathBuf>,
        /// Leave this user's agent configuration files out.
        #[arg(long)]
        no_user: bool,
        /// Unused since U110 (no credential helper is written).
        #[arg(long = "client-executable")]
        airkctl: Option<PathBuf>,
    },
    /// Inspect or remove predecessor activity recording hooks. Remove-all works without a service.
    Hooks {
        #[arg(long)]
        runtime_dir: Option<PathBuf>,
        #[arg(value_parser = ["install", "repair", "remove", "remove-all", "status"])]
        action: String,
        /// The client: claude (settings.json), codex (hooks.json) or copilot (Copilot's
        /// settings.json, read by its CLI and VS Code).
        #[arg(long, value_parser = ["claude", "codex", "copilot"])]
        client: Option<String>,
        /// Inspect against this airk's path instead of the installed airk's.
        #[arg(long)]
        development: bool,
    },
    /// List retained Workbench trail sessions or preview and apply one Activity removal.
    Sessions {
        #[arg(long)]
        runtime_dir: Option<PathBuf>,
        /// The exact admitted index.
        #[arg(long)]
        index: airk_core::index_catalog::IndexId,
        /// Continue after the last visible session returned by the previous list.
        #[arg(long, conflicts_with = "clear")]
        after: Option<airk_core::workbench_records::WorkbenchId>,
        /// Preview removal of the selected session, or apply a reviewed preview.
        #[arg(long, requires = "session")]
        clear: bool,
        #[arg(long, requires = "clear")]
        session: Option<airk_core::workbench_records::WorkbenchId>,
        /// Apply the exact removal preview issued by this service.
        #[arg(long, requires = "clear")]
        review: Option<airk_core::identity::Incarnation>,
    },
    /// Folders where AIRK's hooks add nothing: list them, add one, or --remove one.
    Silence {
        #[arg(long)]
        runtime_dir: Option<PathBuf>,
        folder: Option<PathBuf>,
        #[arg(long, requires = "folder")]
        remove: bool,
    },
    /// Remove AIRK entries, optionally selecting exact list rows or a connection.
    Remove {
        /// The service's control directory (default: --service-runtime-dir, else the installation's).
        #[arg(long)]
        runtime_dir: Option<PathBuf>,
        #[arg(long)]
        connection_id: Option<airk_core::identity::Incarnation>,
        /// Remove exactly this complete agents-list Entry JSON (repeatable); changed targets refuse.
        #[arg(long = "entry", value_parser = parse_agent_entry, conflicts_with = "connection_id")]
        entries: Vec<crate::agents::config::Entry>,
        /// A project folder to check (repeatable; default: the current directory).
        #[arg(long = "project-folder")]
        projects: Vec<PathBuf>,
        /// Leave this user's agent configuration files out.
        #[arg(long)]
        no_user: bool,
    },
}

#[derive(Subcommand)]
#[command(disable_help_subcommand = true)]
enum JobsCommand {
    /// Print one job's record.
    Get { id: String },
    /// Retry a failed job.
    Retry { id: String },
    /// Cancel a pending or running job.
    Cancel { id: String },
}

#[derive(Subcommand)]
#[command(disable_help_subcommand = true)]
enum UsageCommand {
    /// Summarize recorded usage for the last --days (json, csv or markdown; optional price scenario file).
    Report {
        #[arg(long, default_value_t = 7)]
        days: u16,
        #[arg(long, default_value = "json", value_parser = ["json", "csv", "markdown"])]
        format: String,
        #[arg(long)]
        price_scenario: Option<PathBuf>,
    },
    /// Show the project's usage recording mode and retention.
    Policy,
    /// Delete recorded usage for the project.
    Clear,
    /// Set the recording mode: disabled, aggregates_only or diagnostic_events.
    #[command(name = "configure")]
    Set {
        #[arg(long, value_parser = ["disabled", "aggregates_only", "diagnostic_events"])]
        mode: String,
    },
    /// Record whether one returned request was useful, partly useful or not useful.
    Feedback {
        request_id: String,
        #[arg(long, value_parser = ["useful", "partly_useful", "not_useful", "partly-useful", "not-useful"])]
        usefulness: String,
    },
    /// Import a usage export; --preview shows what would change and --if-sha256 pins the file.
    Import {
        file: PathBuf,
        #[arg(long)]
        preview: bool,
        #[arg(long)]
        if_sha256: Option<airk_core::identity::Sha256Digest>,
    },
    /// Calibrate token estimates against a tokenizer and baseline/returned samples (advanced).
    Calibrate {
        #[arg(long)]
        tokenizer: PathBuf,
        #[arg(long)]
        baseline: PathBuf,
        #[arg(long)]
        returned: PathBuf,
        #[arg(long)]
        generation: u64,
        #[arg(long)]
        content_kind: String,
        #[arg(long)]
        record: bool,
    },
}

#[derive(Subcommand)]
#[command(disable_help_subcommand = true)]
enum RequestsCommand {
    /// Save a configuration request for --service-project from a draft --file, without submitting it.
    PrepareConfiguration {
        #[arg(long)]
        file: PathBuf,
    },
    /// Save a job request for --service-project (--kind index, inspect, reconcile, verify, recover or maintain).
    Prepare {
        #[arg(long, default_value = "index", value_parser = ["index", "inspect", "reconcile", "verify", "recover", "maintain"])]
        kind: String,
    },
    /// List saved client requests and their outcomes.
    List {
        /// Return the complete native journal observation, including capacity.
        #[arg(long)]
        full: bool,
    },
    /// Submit, or resubmit after an unknown outcome, a saved request by its nonce.
    Retry {
        nonce: airk_core::identity::Incarnation,
    },
    /// Discard a saved request record by its nonce.
    Forget {
        nonce: airk_core::identity::Incarnation,
    },
}

#[derive(Subcommand)]
#[command(disable_help_subcommand = true)]
enum ServiceCommand {
    /// Validate the native setup receipt for the current verified installation, without starting it.
    SetupReceipt,
    /// Start the installed service (the install record's verified airk) and wait until it is healthy.
    Start {
        /// The service's control directory (default: --service-runtime-dir, else the installation's).
        #[arg(long)]
        runtime_dir: Option<PathBuf>,
    },
    /// Stop the service and wait until its process exits; a saved Stop keeps automatic starts off.
    Stop {
        /// The service's control directory (default: --service-runtime-dir, else the installation's).
        #[arg(long)]
        runtime_dir: Option<PathBuf>,
    },
    /// Stop the service, wait until its process exits, then start the installed service again.
    Restart {
        /// The service's control directory (default: --service-runtime-dir, else the installation's).
        #[arg(long)]
        runtime_dir: Option<PathBuf>,
    },
    /// Remove this AIRK Service installation through its signed setup step: stop the service,
    /// remove login startup, the certificate trust an older HTTPS build added, and the install pointer and record.
    ///
    /// Windows installer-managed and portable uninstall keep local data by default.
    /// Pass --purge-indexes to delete owned indexes, service state, cache and logs.
    /// Native setup records the outcome in its receipt.
    Uninstall {
        /// Confirm the uninstall without an interactive prompt.
        #[arg(long)]
        yes: bool,
        /// Confirm deletion of owned index data, service state, cache and logs.
        #[arg(long)]
        purge_indexes: bool,
    },
    /// Read the service's diagnostic logs (recent from the running service; all, raw or
    /// stopped-service reads from the local files).
    Logs {
        /// The service's control directory (default: --service-runtime-dir, else the installation's).
        #[arg(long)]
        runtime_dir: Option<PathBuf>,
        /// Recent records to return, 1 to 32 (the native recent-page bound).
        #[arg(long, default_value_t = 32, value_parser = parse_log_limit)]
        limit: usize,
        /// Read only this registered service project from the live service.
        #[arg(long, conflicts_with_all = ["all", "raw", "output_file"])]
        project_binding: Option<ProjectBinding>,
        /// Export retained logs locally (200 MB high-water, FIFO purge to 100 MB).
        #[arg(long, conflicts_with = "limit")]
        all: bool,
        /// Open the separate local raw job-error ring (may contain paths/error values).
        #[arg(long, conflicts_with_all = ["all", "limit", "format"])]
        raw: bool,
        /// Capture raw retained diagnostics into a new local file without buffering stdout (U79).
        #[arg(long)]
        output_file: Option<PathBuf>,
        #[arg(long, default_value = "json", value_parser = ["json", "text"])]
        format: String,
    },
    /// Mark a stuck stop or restart record abandoned (U80); a finished record is printed unchanged.
    AbandonLifecycle {
        /// The service's control directory (default: --service-runtime-dir, else the installation's).
        #[arg(long)]
        runtime_dir: Option<PathBuf>,
        #[arg(long)]
        request_id: airk_core::identity::Sha256Digest,
    },
    /// Report the installation and whether the service is running, with its saved Stop and
    /// any unfinished stop or restart.
    Status {
        /// The service's control directory (default: --service-runtime-dir, else the installation's).
        #[arg(long)]
        runtime_dir: Option<PathBuf>,
    },
    /// Record a bounded client error (JSON on stdin) without needing the service to run.
    RecordError {
        /// The service's control directory (default: --service-runtime-dir, else the installation's).
        #[arg(long)]
        runtime_dir: Option<PathBuf>,
        #[arg(long)]
        operation: String,
    },
    /// Register --root/--data-dir/--collection with the service at --runtime-dir. The data directory must exist.
    Register {
        #[arg(long)]
        runtime_dir: PathBuf,
    },
    /// Print the canonical registration for --root/--data-dir/--collection, including its binding. Read-only.
    PrepareRegistration,
    /// Prepare a guarded configuration request for --service-project; submit it with `airk service requests retry`.
    PrepareConfiguration {
        #[arg(long)]
        runtime_dir: PathBuf,
    },
    /// Create reserved index storage for --service-project (owner-only on Unix).
    PrepareStorage {
        #[arg(long)]
        runtime_dir: PathBuf,
    },
    /// Saved client requests: list, prepare, retry or forget by nonce.
    Requests {
        /// The service's control directory (default: --service-runtime-dir, else the installation's).
        #[arg(long)]
        runtime_dir: Option<PathBuf>,
        #[command(subcommand)]
        action: RequestsCommand,
    },
    /// Send one raw management request (ControlMethod JSON) and print the service's answer.
    ///
    /// The metadata relay's filter applies: evidence credentials and private setup methods are
    /// never relayed. Transport success and the service's own status are reported separately.
    Rpc {
        /// The service's control directory (default: --service-runtime-dir, else the installation's).
        #[arg(long)]
        runtime_dir: Option<PathBuf>,
        #[arg(long, required_unless_present = "stdin", conflicts_with = "stdin")]
        request_file: Option<PathBuf>,
        /// Read bounded management JSON from stdin instead of a request file.
        #[arg(long)]
        stdin: bool,
    },
    /// The service's locations (program, data, state, cache, logs) with sizes (U100).
    Inventory {
        /// The service's control directory (default: --service-runtime-dir, else the installation's).
        #[arg(long)]
        runtime_dir: Option<PathBuf>,
    },
    /// The exact files a purge of the cache or the closed logs would delete now, and its plan digest.
    PurgePlan {
        #[arg(long, value_parser = ["cache", "logs"])]
        kind: String,
        #[arg(long)]
        runtime_dir: Option<PathBuf>,
    },
    /// Delete exactly the plan --plan-digest names; --confirm must be the location's path as `inventory` lists it.
    Purge {
        #[arg(long, value_parser = ["cache", "logs"])]
        kind: String,
        #[arg(long)]
        plan_digest: String,
        #[arg(long)]
        confirm: Option<String>,
        #[arg(long)]
        runtime_dir: Option<PathBuf>,
    },
    /// Login startup on Windows: status, install or uninstall (U101).
    Login {
        #[arg(value_parser = ["status", "install", "uninstall"])]
        action: String,
        #[arg(long)]
        runtime_dir: Option<PathBuf>,
    },
    /// Check that the service for --runtime-dir is running and healthy; exits non-zero otherwise.
    Health {
        /// The service's control directory (default: --service-runtime-dir).
        #[arg(long)]
        runtime_dir: Option<PathBuf>,
    },
    /// Ask the service for --runtime-dir to drain its workers and exit.
    Shutdown {
        /// The service's control directory (default: --service-runtime-dir).
        #[arg(long)]
        runtime_dir: Option<PathBuf>,
    },
}

#[derive(Subcommand)]
#[command(disable_help_subcommand = true)]
enum ScopeCommand {
    /// Resolve the covering index and memberships of --root (default: current directory).
    Resolve,
    /// Apply an exact catalog selection for this invocation, optionally running one scoped read.
    Select {
        /// The service's control directory (default: --service-runtime-dir, else the installation's).
        #[arg(long)]
        runtime_dir: Option<PathBuf>,
        #[command(flatten)]
        request: scope_selection::SelectionArgs,
    },
    /// Set the default scope of each --workspace folder; with no --index and no --set, clear it.
    ///
    /// An agent read that names no index or index set and passes a workspace path (or whose
    /// client offers MCP roots) reads the default of the most specific folder containing it.
    /// Prints {"schema":1,"entries":[...]} with every stored default.
    Default {
        /// The service's control directory (default: --service-runtime-dir, else the installation's).
        #[arg(long)]
        runtime_dir: Option<PathBuf>,
        /// An absolute workspace folder (repeatable).
        #[arg(long = "workspace", required = true)]
        workspaces: Vec<String>,
        /// An index (`idx_...`, exact name or unique case-insensitive name) (repeatable).
        #[arg(long = "index")]
        indexes: Vec<String>,
        /// An index set (`prj_...`, exact name or unique case-insensitive name) (repeatable).
        #[arg(long = "set")]
        sets: Vec<String>,
    },
    /// Print every stored workspace default: {"schema":1,"entries":[...]}.
    Defaults {
        /// The service's control directory (default: --service-runtime-dir, else the installation's).
        #[arg(long)]
        runtime_dir: Option<PathBuf>,
    },
}

#[derive(Subcommand)]
#[command(disable_help_subcommand = true)]
enum ToolsCommand {
    /// List the connection's unified tools; --output json includes complete schemas and annotations.
    ///
    /// Agents on the HTTPS endpoint see read tools that take index_ids, index_set_ids or workspace,
    /// plus list_scopes (U110).
    List,
    /// Show a tool's description, input schema, defaults and argument template.
    Help { tool: String },
    /// Invoke an MCP tool and print its unchanged result envelope as JSON.
    ///
    /// --index and --set read whole indexes and index sets (id, exact name or unique
    /// case-insensitive name) through the open read path an agent uses; --workspace reads the
    /// default scope stored for that folder (U110), and with neither the read is refused
    /// scope_required, exactly as an agent's MCP call. list_scopes always takes that path and lists
    /// indexes, index sets and workspace defaults.
    Call {
        tool: String,
        /// JSON object; omit for {}. Maximum 64 KiB.
        #[arg(long, conflicts_with = "args_file")]
        args: Option<String>,
        /// Read a UTF-8 JSON object from a regular file (maximum 64 KiB).
        #[arg(long)]
        args_file: Option<PathBuf>,
        /// An index to read whole: `idx_…`, exact name or unique case-insensitive name (repeatable, at
        /// most 32).
        #[arg(long = "index")]
        indexes: Vec<String>,
        /// An index set to read as its member indexes: `prj_…`, exact name or unique case-insensitive
        /// name (repeatable).
        #[arg(long = "set")]
        sets: Vec<String>,
        /// An absolute workspace folder: with no --index/--set, its stored default scope applies
        /// (U110), as for an agent's MCP call.
        #[arg(long)]
        workspace: Option<String>,
        #[arg(long, hide = true, conflicts_with_all = ["indexes", "sets", "workspace"])]
        require_window_scope: Option<String>,
        #[arg(long, hide = true, conflicts_with_all = ["indexes", "sets", "workspace", "require_window_scope"])]
        require_window_grant: Option<airk_core::identity::Sha256Digest>,
    },
    /// Open a connection-bound interactive console with help and examples.
    Shell,
}

/// This user's installation as the I4 reader verified it (step 3b.1c), with
/// its channel. The pair is exact when the record names this version and this
/// executable's digest.
fn installation() -> (Installation, Option<String>) {
    installation_of(&crate::install::discover())
}

fn installation_of(discovery: &crate::install::Discovery) -> (Installation, Option<String>) {
    let absent = |state| Installation {
        state,
        airk_version: None,
        pair: None,
        install_id: None,
    };
    match discovery {
        crate::install::Discovery::NotFound => (absent(InstallationState::NotFound), None),
        crate::install::Discovery::Unverified { .. } => {
            (absent(InstallationState::Unverified), None)
        }
        crate::install::Discovery::Verified(verified) => {
            let record = &verified.record;
            let pair = if pair_exact(record) {
                crate::contract::PairState::Exact
            } else {
                crate::contract::PairState::Mismatch
            };
            (
                Installation {
                    state: InstallationState::Complete,
                    airk_version: Some(record.version.clone()),
                    pair: Some(pair),
                    install_id: Some(record.install_id.to_string()),
                },
                Some(record.channel.clone()),
            )
        }
    }
}

/// The pair is exact when the record names this version and this executable.
fn pair_exact(record: &airk_core::install_record::InstallRecord) -> bool {
    client_exact(&record.version, record.executables.airkctl.sha256)
}

fn client_exact(version: &str, client: airk_core::identity::Sha256Digest) -> bool {
    version == VERSION && own_digest().as_deref() == Some(client.to_string().as_str())
}

fn other_client() -> ErrorLine {
    ErrorLine::new(
        ExitClass::IncompatiblePair,
        "pair_mismatch",
        false,
        "This airk is not the installation's airk; use the installed one.",
    )
}

fn version_document() -> VersionDocument {
    let (installation, channel) = installation();
    VersionDocument {
        schema: VERSION_SCHEMA.into(),
        product: PRODUCT.into(),
        version: VERSION.into(),
        channel,
        i2_contract: I2_CONTRACT,
        i2_contracts_supported: I2_CONTRACTS_SUPPORTED.to_vec(),
        i1_protocol: airk_core::service::PROTOCOL_VERSION,
        capabilities: CAPABILITIES.iter().map(|&name| name.into()).collect(),
        executable_sha256: own_digest(),
        installation,
    }
}

fn fail(cx: &mut Context, line: &ErrorLine) -> u8 {
    let _ = match cx.output {
        Output::Json => writeln!(
            cx.io.stderr,
            "{}",
            serde_json::to_string(line).unwrap_or_else(|_| "{}".into())
        ),
        Output::Text => writeln!(cx.io.stderr, "{CLI_NAME}: {}", line.message),
    };
    line.class.code()
}

fn usage(cx: &mut Context, message: &str) -> u8 {
    fail(
        cx,
        &ErrorLine::new(ExitClass::Usage, "usage", false, message),
    )
}

fn not_yet_served(cx: &mut Context) -> u8 {
    fail(
        cx,
        &ErrorLine::new(
            ExitClass::UnsupportedCapability,
            "not_yet_served",
            false,
            "This command is not served by this AIRK Service version.",
        ),
    )
}

/// A write to stdout that failed (a closed pipe) is an internal failure.
fn written(cx: &mut Context, result: std::io::Result<()>) -> u8 {
    match result.and_then(|()| cx.io.stdout.flush()) {
        Ok(()) => 0,
        Err(_) => ExitClass::Internal.code(),
    }
}

fn print_json(cx: &mut Context, value: &Value) -> u8 {
    match serde_json::to_string_pretty(value) {
        Ok(text) => {
            let result = writeln!(cx.io.stdout, "{text}");
            written(cx, result)
        }
        Err(_) => ExitClass::Internal.code(),
    }
}

/// The global options that select a service and a project.
#[derive(Clone)]
struct Selection {
    control: Option<PathBuf>,
    project: Option<ProjectBinding>,
    catalog_project: Option<airk_core::index_catalog::QueryProjectId>,
    /// `--root`, `--data-dir` and `--collection` for a project named by its folder.
    root: PathBuf,
    root_explicit: bool,
    data_dir: Option<PathBuf>,
    collection: String,
    collection_explicit: bool,
    service: CommandService,
}

impl Selection {
    fn explicit_registration(&self) -> bool {
        self.project.is_some() || self.data_dir.is_some() || self.collection_explicit
    }

    /// The M3 selection: a project binding, if one is named.
    fn tool_selection(&self) -> ToolSelection {
        match self.project {
            Some(binding) => ToolSelection::Project { binding },
            None => ToolSelection::Unselected,
        }
    }
}

/// A call or catalog that failed before a result existed: the CLI's
/// `operation_failed` line with the complete native response.
fn operation_failed(cx: &mut Context, message: String) -> u8 {
    let mut line = ErrorLine::new(ExitClass::Refused, "operation_failed", false, &message);
    line.native = serde_json::to_value(ControlResponse::ToolCallFailed { message }).ok();
    fail(cx, &line)
}

/// As [`control`] after the full check, for a command that changes what AIRK
/// records or discloses. Its requests are bound to one instance in the same way.
fn verified_service(cx: &mut Context, selection: &Selection) -> Result<ServiceControl, u8> {
    match Located::verified(selection) {
        Ok(located) => located.admit(cx),
        Err(line) => Err(fail(cx, &line)),
    }
}

/// Resolve an online command's target, then apply the shared automatic policy.
fn control(cx: &mut Context, selection: &Selection) -> Result<ServiceControl, u8> {
    match Located::of(selection) {
        Ok(located) => located.admit(cx),
        Err(line) => Err(fail(cx, &line)),
    }
}

/// The installed service this command already bound, with the record it
/// matched. Every copy of the command's selection shares it, so a second route
/// or a fallback talks to the same instance or refuses. It never picks another.
#[derive(Clone, Default)]
struct CommandService(Rc<OnceCell<(Rc<Recorded>, ServiceControl)>>);

/// The service a one-shot command asks.
enum Located {
    /// `--service-runtime-dir` or `--runtime-dir`: no record describes it.
    Explicit(PathBuf),
    /// The installed service, by its recorded metadata.
    Managed {
        recorded: Rc<Recorded>,
        service: CommandService,
    },
}

impl Located {
    fn of(selection: &Selection) -> Result<Self, ErrorLine> {
        if let Some(control) = &selection.control {
            return Ok(Self::Explicit(control.clone()));
        }
        if let Some(bound) = Self::bound(selection) {
            return Ok(bound);
        }
        match crate::install::recorded() {
            crate::install::RecordedDiscovery::Recorded(found) => {
                Ok(Self::managed(selection, *found))
            }
            _ => Err(control_not_found()),
        }
    }

    /// As [`installed`] reports a missing installation and another client,
    /// but by the recorded metadata.
    fn installed(
        cx: &mut Context,
        selection: &Selection,
        runtime_dir: Option<PathBuf>,
    ) -> Result<Self, u8> {
        if let Some(control) = runtime_dir.or_else(|| selection.control.clone()) {
            return Ok(Self::Explicit(control));
        }
        let located = match Self::bound(selection) {
            Some(bound) => bound,
            None => match crate::install::recorded() {
                crate::install::RecordedDiscovery::Recorded(found) => {
                    Self::managed(selection, *found)
                }
                crate::install::RecordedDiscovery::NotFound => {
                    return Err(no_installation(cx));
                }
                crate::install::RecordedDiscovery::Unverified { code, message } => {
                    return Err(unverified_installation(cx, &code, message));
                }
            },
        };
        if let Self::Managed { recorded, .. } = &located
            && !client_exact(recorded.version(), recorded.client_sha256())
        {
            return Err(fail(cx, &other_client()));
        }
        Ok(located)
    }

    /// As [`Self::of`] after the full check of both images, for a command that
    /// changes what AIRK records.
    fn verified(selection: &Selection) -> Result<Self, ErrorLine> {
        if let Some(control) = &selection.control {
            return Ok(Self::Explicit(control.clone()));
        }
        match crate::install::discover() {
            crate::install::Discovery::Verified(found) => Ok(Self::managed(selection, *found)),
            _ => Err(control_not_found()),
        }
    }

    fn managed(selection: &Selection, recorded: impl Into<Recorded>) -> Self {
        Self::Managed {
            recorded: Rc::new(recorded.into()),
            service: selection.service.clone(),
        }
    }

    fn bound(selection: &Selection) -> Option<Self> {
        let (recorded, _) = selection.service.0.get()?;
        Some(Self::Managed {
            recorded: recorded.clone(),
            service: selection.service.clone(),
        })
    }

    /// The default index data folder. A managed service's own record names it.
    /// For an explicit control folder it is borrowed from the installation,
    /// which takes the full check.
    fn default_data(&self) -> Option<PathBuf> {
        match self {
            Self::Managed { recorded, .. } => Some(recorded.data().to_owned()),
            Self::Explicit(_) => match crate::install::discover() {
                crate::install::Discovery::Verified(found) => {
                    Some(PathBuf::from(&found.record.locations.data))
                }
                _ => None,
            },
        }
    }

    /// The running service. Never starts one.
    fn observe(self) -> Result<ServiceControl, ErrorLine> {
        self.once(|recorded| crate::service::bind(recorded, VERSION))
    }

    /// The running service, started first if it is down (contracts §3.2).
    fn admit(self, cx: &mut Context) -> Result<ServiceControl, u8> {
        if let Self::Explicit(control) = self {
            running(cx, &control)?;
            return Ok(ServiceControl::explicit(control));
        }
        self.once(|recorded| {
            admit_recorded(recorded, |found, mode| {
                let control = Path::new(&found.record.locations.state);
                crate::start::start_with(&found.airk, control, VERSION, mode)
            })
        })
        .map_err(|line| fail(cx, &line))
    }

    /// The command's bound service, or the one `bind` finds now.
    fn once(
        self,
        bind: impl FnOnce(&Recorded) -> Result<ServiceControl, ErrorLine>,
    ) -> Result<ServiceControl, ErrorLine> {
        match self {
            Self::Explicit(control) => Ok(ServiceControl::explicit(control)),
            Self::Managed { recorded, service } => {
                if let Some((_, control)) = service.0.get() {
                    return Ok(control.clone());
                }
                let control = bind(&recorded)?;
                Ok(service.0.get_or_init(|| (recorded, control)).1.clone())
            }
        }
    }
}

/// Only metadata was read so far. Starting the service takes the full check
/// of the same installation first, and the started service must match it.
fn admit_recorded(
    recorded: &Recorded,
    start: impl FnOnce(
        &crate::install::Verified,
        airk_core::install_record::StartMode,
    ) -> Result<crate::start::Started, ErrorLine>,
) -> Result<ServiceControl, ErrorLine> {
    #[cfg(test)]
    if let Some(result) = online_admission::intercept(recorded.control_for_fixture()) {
        return result
            .map(|()| ServiceControl::explicit(recorded.control_for_fixture().to_owned()));
    }
    online_admission::admit(
        || crate::service::bind(recorded, VERSION),
        |mode, line| {
            let found = match crate::install::discover() {
                crate::install::Discovery::Verified(found) => found,
                crate::install::Discovery::NotFound => return Err(line),
                crate::install::Discovery::Unverified { code, message } => {
                    return Err(ErrorLine::new(
                        ExitClass::InstallationUnverified,
                        &code,
                        false,
                        &message,
                    ));
                }
            };
            if !recorded.same_installation(&found) {
                return Err(ErrorLine::new(
                    ExitClass::IncompatiblePair,
                    "pair_mismatch",
                    false,
                    "The AIRK installation changed while this command ran. Run the command again.",
                ));
            }
            if !pair_exact(&found.record) {
                return Err(other_client());
            }
            let started = start(&found, mode)?;
            let ControlResponse::Health { observation } = &started.health else {
                return Err(crate::service::refusal(&started.health));
            };
            recorded
                .bind(observation)
                .map(Into::into)
                .ok_or_else(crate::service::record_mismatch)
        },
    )
}

fn control_not_found() -> ErrorLine {
    ErrorLine::new(
        ExitClass::ServiceMissing,
        "installation_not_found",
        false,
        "No AIRK installation was found; pass --service-runtime-dir <service control directory>.",
    )
}

fn version(cx: &mut Context) -> u8 {
    let document = version_document();
    let result = match cx.output {
        Output::Json => match serde_json::to_string(&document) {
            Ok(text) => writeln!(cx.io.stdout, "{text}"),
            Err(_) => {
                return fail(
                    cx,
                    &ErrorLine::new(ExitClass::Internal, "internal", false, "version document"),
                );
            }
        },
        Output::Text => writeln!(
            cx.io.stdout,
            "airk {VERSION} ({PRODUCT})\nI2 contract {I2_CONTRACT}; I1 protocol {}\ninstallation: {}",
            document.i1_protocol,
            match document.installation.state {
                InstallationState::Complete => "complete",
                InstallationState::Incomplete => "incomplete",
                InstallationState::NotFound => "not found",
                InstallationState::Unverified => "unverified",
            }
        ),
    };
    written(cx, result)
}

fn catalog(cx: &mut Context, selection: &Selection, action: ToolsCommand) -> u8 {
    let detail = match action {
        ToolsCommand::List => ToolsCatalogDetail::List {
            schemas: cx.output == Output::Json,
        },
        ToolsCommand::Help { tool } => ToolsCatalogDetail::Help { tool },
        ToolsCommand::Call { .. } | ToolsCommand::Shell => {
            unreachable!("calls and the console are not catalog reads")
        }
    };
    let control = match control(cx, selection) {
        Ok(control) => control,
        Err(code) => return code,
    };
    let help = match &detail {
        ToolsCatalogDetail::Help { tool } => Some(tool.clone()),
        ToolsCatalogDetail::List { .. } => None,
    };
    let response =
        match crate::service::request(&control, ControlMethod::ToolsCatalog { detail }, VERSION) {
            Ok(response) => response,
            Err(line) => return fail(cx, &line),
        };
    let document = match response {
        ControlResponse::ToolsCatalog { document } => document,
        ControlResponse::Failure { code } if code == "unknown_tool" => {
            let name = help.unwrap_or_default();
            let mut line = crate::service::refusal(&ControlResponse::Failure { code });
            line.message = format!("Unknown MCP tool '{name}'. Use 'airk tools list'.");
            return fail(cx, &line);
        }
        ControlResponse::ToolCallFailed { message } => return operation_failed(cx, message),
        other => return fail(cx, &crate::service::refusal(&other)),
    };
    if cx.output == Output::Json {
        let result = writeln!(cx.io.stdout, "{document}");
        return written(cx, result);
    }
    let text = serde_json::from_str::<Value>(&document)
        .ok()
        .and_then(|value| match &help {
            Some(name) => crate::tools::help_text(&value, name),
            None => crate::tools::list_text(&value),
        });
    match text {
        Some(text) => {
            let result = write!(cx.io.stdout, "{text}");
            written(cx, result)
        }
        None => fail(
            cx,
            &ErrorLine::new(
                ExitClass::Internal,
                "malformed_response",
                false,
                "The AIRK service returned a malformed tool catalog.",
            ),
        ),
    }
}

/// The control root and M3 selection of one call. Without a binding or a
/// session (and for any tool but the in-process help), the project the
/// `--root`/`--data-dir`/`--collection` folder names is resolved through M1
/// (step 3c.1).
fn resolve_call(
    cx: &mut Context,
    selection: &Selection,
    tool: &str,
) -> Result<(ServiceControl, ToolSelection), u8> {
    let explicit = selection.tool_selection();
    if matches!(tool, "airk_help" | "help") {
        return Ok((control(cx, selection)?, explicit));
    }
    if let Some(route) = cx.io.window.as_deref() {
        let routed = ToolSelection::Window {
            window_id: route.window_id,
            lease: route.lease.clone(),
        };
        return Ok((control(cx, selection)?, routed));
    }
    if !matches!(explicit, ToolSelection::Unselected) {
        return Ok((control(cx, selection)?, explicit));
    }
    let (control, registration) = project_for_operation(cx, selection, Some(tool))?;
    Ok((
        control,
        ToolSelection::Project {
            binding: registration.binding,
        },
    ))
}

/// The running service of one command: the flag's, else the recorded one.
fn window_control(cx: &mut Context, selection: &Selection) -> Result<ServiceControl, u8> {
    observed_control(selection).map_err(|error| fail(cx, &error))
}

fn observed_control(selection: &Selection) -> Result<ServiceControl, ErrorLine> {
    Located::of(selection)?.observe()
}

/// The control folder for work that outlives one service instance, leaves the
/// fenced control endpoint or stops the service: the flag's, else the
/// installation's after the full check of both images.
fn verified_control(cx: &mut Context, selection: &Selection) -> Result<PathBuf, u8> {
    verified_control_path(selection).map_err(|error| fail(cx, &error))
}

fn verified_control_path(selection: &Selection) -> Result<PathBuf, ErrorLine> {
    if let Some(control) = &selection.control {
        return Ok(control.clone());
    }
    match crate::install::discover() {
        crate::install::Discovery::Verified(found) => {
            Ok(PathBuf::from(&found.record.locations.state))
        }
        _ => Err(control_not_found()),
    }
}

/// The control root and the registered project a command names: by
/// `--service-project`, else by the `--root`/`--data-dir`/`--collection`
/// folder (M1, step 3c.1). The control root is the flag's, else the
/// installation's; the data root `--data-dir`, else the record's
/// `locations.data` (U39). A service that is down is started automatically
/// (contracts §3.2; a saved explicit Stop is honored).
fn project_for(
    cx: &mut Context,
    selection: &Selection,
) -> Result<(ServiceControl, airk_core::service::ProjectRegistration), u8> {
    project_for_operation(cx, selection, None)
}

fn project_for_operation(
    cx: &mut Context,
    selection: &Selection,
    tool: Option<&str>,
) -> Result<(ServiceControl, airk_core::service::ProjectRegistration), u8> {
    let located = Located::of(selection).map_err(|line| fail(cx, &line))?;
    let target = match selection.project {
        Some(project) => airk_core::service::ResolveTarget::Binding { project },
        None => {
            let data = match selection
                .data_dir
                .clone()
                .or_else(|| located.default_data())
            {
                Some(data) => data,
                None => {
                    return Err(fail(
                        cx,
                        &ErrorLine::new(
                            ExitClass::ServiceMissing,
                            "installation_not_found",
                            false,
                            "No AIRK installation was found; pass --data-dir <project data folder>.",
                        ),
                    ));
                }
            };
            let absolute = |path: &Path| {
                std::path::absolute(path)
                    .ok()
                    .and_then(|path| path.to_str().map(str::to_owned))
            };
            let (Some(root), Some(data_root)) = (absolute(&selection.root), absolute(&data)) else {
                return Err(usage(cx, "--root and --data-dir must be UTF-8 paths"));
            };
            airk_core::service::ResolveTarget::Registration {
                root,
                data_root,
                collection: selection.collection.clone(),
            }
        }
    };
    let control = located.admit(cx)?;
    match crate::service::request(&control, ControlMethod::ResolveProject { target }, VERSION) {
        Ok(ControlResponse::Resolved { registration }) => Ok((control, registration)),
        Ok(ControlResponse::Failure { code }) if code == "project_not_registered" => Err(fail(
            cx,
            &ErrorLine::new(
                ExitClass::Refused,
                &code,
                false,
                missing_registration_message(selection, tool),
            ),
        )),
        Ok(other) => Err(fail(cx, &crate::service::refusal(&other))),
        Err(line) => Err(fail(cx, &line)),
    }
}

fn missing_registration_message(selection: &Selection, tool: Option<&str>) -> &'static str {
    if selection.explicit_registration() {
        "project is not registered with this service; review registration before indexing or connecting"
    } else if tool.is_some_and(needs_read_scope_guidance) {
        READ_SCOPE_GUIDANCE
    } else {
        "This operation requires a service registration. Pass --service-project to select one, or use `airk index status` for catalog index evidence."
    }
}

/// The service at `control` answers `Health`, or the installed service is
/// started automatically (contracts §3.2; pair-exact, a saved explicit Stop
/// is honored). The installation is discovered only when a start is needed.
fn running(cx: &mut Context, control: &Path) -> Result<(), u8> {
    #[cfg(test)]
    if let Some(result) = online_admission::intercept(control) {
        return result.map_err(|line| fail(cx, &line));
    }
    online_admission::admit(
        || match crate::service::request(control, ControlMethod::Health, VERSION) {
            Ok(ControlResponse::Health { .. }) => Ok(()),
            Ok(other) => Err(crate::service::refusal(&other)),
            Err(line) => Err(line),
        },
        |mode, line| {
            let crate::install::Discovery::Verified(found) = crate::install::discover() else {
                return Err(line);
            };
            if !pair_exact(&found.record) {
                return Err(other_client());
            }
            crate::start::start_with(&found.airk, control, VERSION, mode).map(|_| ())
        },
    )
    .map_err(|line| fail(cx, &line))
}

/// `init` (step 3c.4b), as `airk init` ran it: only for the installed
/// service (never `--service-runtime-dir`), with the record's data location
/// by default (U39), the service started automatically, then M4a,
/// `ReserveProject` and M4b; prints the acknowledged project.
fn init(cx: &mut Context, selection: Selection) -> u8 {
    if selection.control.is_some() {
        return fail(
            cx,
            &crate::registration::failed(
                "raw service registration requires explicit service metadata commands",
            ),
        );
    }
    let verified = match installed(cx) {
        Ok(verified) => verified,
        Err(code) => return code,
    };
    let data = selection
        .data_dir
        .clone()
        .unwrap_or_else(|| PathBuf::from(&verified.record.locations.data));
    // The whole sequence goes to the instance that answered first.
    let control = match Located::managed(&selection, *verified).admit(cx) {
        Ok(control) => control,
        Err(code) => return code,
    };
    match crate::registration::init(
        &control,
        VERSION,
        &selection.root,
        &data,
        &selection.collection,
        selection.project,
    ) {
        Ok(crate::registration::Init::Registered(project)) => json_line(cx, &project),
        Ok(crate::registration::Init::NotAcknowledged(response)) => {
            print_init_unacknowledged(cx, &response)
        }
        Err(line) => fail(cx, &line),
    }
}

fn print_init_unacknowledged(cx: &mut Context, response: &ControlResponse) -> u8 {
    let code = print_control_with_check(
        cx,
        response,
        Some("Run airk projects and check for the same source, data directory and collection."),
    );
    if code != 0 {
        return code;
    }
    fail(
        cx,
        &crate::registration::failed("registration was not acknowledged"),
    )
}

/// One compact JSON line, as `airk`'s `print_json` wrote it.
fn json_line(cx: &mut Context, value: &impl serde::Serialize) -> u8 {
    match serde_json::to_string(value) {
        Ok(text) => {
            let result = writeln!(cx.io.stdout, "{text}");
            written(cx, result)
        }
        Err(_) => ExitClass::Internal.code(),
    }
}

/// `service register`, `prepare-registration` and `prepare-storage` (step
/// 3c.4b), printing what `airk service …` printed. `--data-dir` is explicit,
/// as it was; `prepare-registration` now asks the service (M4a), at
/// `--service-runtime-dir` or the installation's.
fn registration_command(cx: &mut Context, selection: Selection, action: ServiceCommand) -> u8 {
    use airk_core::service::RegistrationStorage;
    match action {
        ServiceCommand::Register { runtime_dir } => {
            let Some(data) = selection.data_dir.as_deref() else {
                return fail(
                    cx,
                    &crate::registration::failed(
                        "service registration requires explicit --data-dir",
                    ),
                );
            };
            let project = match crate::registration::plan(
                &runtime_dir,
                VERSION,
                &selection.root,
                data,
                &selection.collection,
                RegistrationStorage::Existing,
            ) {
                Ok(project) => project,
                Err(line) => return fail(cx, &line),
            };
            let check = format!(
                "Run airk projects --runtime-dir <control> with the same control directory and look for project {}.",
                project.binding
            );
            control_reply(
                cx,
                crate::service::request(&runtime_dir, ControlMethod::Register { project }, VERSION),
                Some(&check),
            )
        }
        ServiceCommand::PrepareRegistration => {
            let Some(data) = selection.data_dir.as_deref() else {
                return fail(
                    cx,
                    &crate::registration::failed(
                        "registration preparation requires explicit --data-dir",
                    ),
                );
            };
            let control = match selection.control.clone() {
                Some(control) => control,
                None => match installed(cx) {
                    Ok(verified) => PathBuf::from(&verified.record.locations.state),
                    Err(code) => return code,
                },
            };
            match crate::registration::plan(
                &control,
                VERSION,
                &selection.root,
                data,
                &selection.collection,
                RegistrationStorage::Planned,
            ) {
                Ok(registration) => json_line(cx, &registration),
                Err(line) => fail(cx, &line),
            }
        }
        ServiceCommand::PrepareConfiguration { runtime_dir } => {
            let project = match required_service_project(cx, &selection) {
                Ok(project) => project,
                Err(code) => return code,
            };
            let draft = match read_draft(cx, None) {
                Ok(draft) => draft,
                Err(line) => return fail(cx, &line),
            };
            match crate::journal::configuration(&runtime_dir, VERSION, project, draft) {
                Ok(request) => json_line(cx, &request),
                Err(line) => fail(cx, &line),
            }
        }
        ServiceCommand::PrepareStorage { runtime_dir } => {
            let project = match required_service_project(cx, &selection) {
                Ok(project) => project,
                Err(code) => return code,
            };
            match crate::registration::prepare_storage(&runtime_dir, VERSION, project) {
                Ok(registration) => json_line(cx, &registration),
                Err(line) => fail(cx, &line),
            }
        }
        _ => ExitClass::Internal.code(),
    }
}

/// The compact control response `airk` printed, then its refusal, if any.
fn print_control(cx: &mut Context, response: &ControlResponse) -> u8 {
    print_control_with_check(cx, response, None)
}

fn print_control_with_check(
    cx: &mut Context,
    response: &ControlResponse,
    check: Option<&str>,
) -> u8 {
    let printed = print_compact(cx, response);
    if check.is_some()
        && matches!(response, ControlResponse::Failure { code }
            if code == crate::service::REGISTRY_OUTCOME_UNKNOWN)
    {
        return fail_with_outcome_check(cx, crate::service::refusal(response), check);
    }
    report_control_error(cx, response).unwrap_or(printed)
}

fn fail_with_outcome_check(cx: &mut Context, mut line: ErrorLine, check: Option<&str>) -> u8 {
    if line.class == ExitClass::OutcomeUnknown
        && let Some(check) = check
    {
        let remaining =
            crate::contract::MAX_ERROR_MESSAGE_CHARS.saturating_sub(check.chars().count() + 1);
        if let Some((end, _)) = line.message.char_indices().nth(remaining) {
            line.message.truncate(end);
        }
        line.message.push(' ');
        line.message.push_str(check);
    }
    fail(cx, &line)
}

fn control_reply(
    cx: &mut Context,
    reply: Result<ControlResponse, ErrorLine>,
    check: Option<&str>,
) -> u8 {
    match reply {
        Ok(response) => print_control_with_check(cx, &response, check),
        Err(mut line) => {
            if line.class == ExitClass::Internal {
                line.class = ExitClass::OutcomeUnknown;
                line.code = "service_request_outcome_unknown".into();
            }
            fail_with_outcome_check(cx, line, check)
        }
    }
}

const LIFECYCLE_CHECK: &str = "Run airk service status --runtime-dir <control> with the same control directory to check the running instance and pending lifecycle.";

fn report_control_error(cx: &mut Context, response: &ControlResponse) -> Option<u8> {
    let code = match response {
        ControlResponse::Failure { code } => {
            let mut line = crate::service::refusal(response);
            if code != crate::service::REGISTRY_OUTCOME_UNKNOWN {
                line.message = match crate::journal::refusal_guidance(code) {
                    Some(guidance) => format!("native request refused: {code}; {guidance}"),
                    None => format!("native request refused: {code}"),
                };
            }
            fail(cx, &line)
        }
        ControlResponse::CatalogIndexNameConflict { .. } => {
            fail(cx, &crate::service::refusal(response))
        }
        ControlResponse::CatalogOutcomeUnknown { code, .. }
        | ControlResponse::SourceChangeBusy { code, .. } => {
            let class = if matches!(response, ControlResponse::CatalogOutcomeUnknown { .. }) {
                ExitClass::OutcomeUnknown
            } else {
                ExitClass::Refused
            };
            let mut line = ErrorLine::new(
                class,
                code,
                false,
                &format!("native request refused: {code}"),
            );
            line.native = serde_json::to_value(response).ok();
            fail(cx, &line)
        }
        ControlResponse::Incompatible { .. } => {
            let mut line = crate::service::refusal(response);
            line.message = "native request protocol is incompatible".into();
            fail(cx, &line)
        }
        _ => return None,
    };
    Some(code)
}

/// `pause`, `resume` and `watch on|off` for the selected project (step 3c.2).
fn project_control(
    cx: &mut Context,
    selection: Selection,
    method: impl FnOnce(airk_core::service::ProjectBinding) -> ControlMethod,
) -> u8 {
    let (control, registration) = match project_for(cx, &selection) {
        Ok(found) => found,
        Err(code) => return code,
    };
    index_control_request(cx, &control, method(registration.binding), None)
}

fn index_control_request(
    cx: &mut Context,
    control: &ServiceControl,
    method: ControlMethod,
    instance: Option<airk_core::identity::Incarnation>,
) -> u8 {
    let check = match method {
        ControlMethod::ConfigureWatch { .. } => Some(
            "Run airk index watch status with the same scope to check whether the change applied.",
        ),
        ControlMethod::Pause { .. } => {
            Some("Run airk index status with the same scope to check whether indexing is paused.")
        }
        _ => None,
    };
    control_reply(
        cx,
        crate::service::request_fenced(control, method, VERSION, instance),
        check,
    )
}

/// U103: `jobs get|retry|cancel ID` on the selected service.
fn jobs_command(cx: &mut Context, selection: Selection, action: JobsCommand) -> u8 {
    let raw = match &action {
        JobsCommand::Get { id } | JobsCommand::Retry { id } | JobsCommand::Cancel { id } => id,
    };
    let Ok(id) = raw.parse::<airk_core::identity::Sha256Digest>() else {
        return usage(cx, "a job ID is 64 lowercase hexadecimal characters");
    };
    let control = match control(cx, &selection) {
        Ok(control) => control,
        Err(code) => return code,
    };
    let reply = match action {
        JobsCommand::Get { .. } => {
            return control_reply(
                cx,
                crate::service::request(&control, ControlMethod::Job { id }, VERSION),
                None,
            );
        }
        JobsCommand::Retry { .. } => crate::journal::retry(&control, VERSION, id),
        JobsCommand::Cancel { .. } => {
            crate::service::request(&control, ControlMethod::Cancel { id }, VERSION)
        }
    };
    let check = format!("Run airk jobs get {id} for the same service to check the job state.");
    control_reply(cx, reply, Some(&check))
}

/// A job command (`index`, `inspect`; step 3c.3c), as
/// `airk` ran it: journal the keyed request, name it on stderr, submit it,
/// print the job and forget the record.
fn job(cx: &mut Context, selection: Selection, kind: airk_core::service::JobKind) -> u8 {
    let (control, registration) = match project_for(cx, &selection) {
        Ok(found) => found,
        Err(code) => return code,
    };
    job_at(cx, &control, registration.binding, kind, None)
}

fn job_at(
    cx: &mut Context,
    control: &ServiceControl,
    project: ProjectBinding,
    kind: airk_core::service::JobKind,
    fence: Option<crate::journal::CatalogJobFence>,
) -> u8 {
    let instance = fence.map(|fence| fence.instance);
    let nonce = match crate::journal::prepare_at(control, VERSION, project, kind, fence) {
        Ok(nonce) => nonce,
        Err(line) => return fail(cx, &line),
    };
    let _ = writeln!(
        cx.io.stderr,
        "Saved CLI request {nonce}; use 'airk service requests --runtime-dir <control> list/retry' for uncertain outcomes."
    );
    let response = match crate::journal::submit_at(control, VERSION, nonce, instance) {
        Ok(response) => response,
        Err(line) => return fail(cx, &line),
    };
    let printed = print_compact(cx, &response);
    if let Err(line) = crate::journal::forget_at(control, VERSION, nonce, instance) {
        return fail(cx, &line);
    }
    printed
}

/// At most `limit` bytes of `input`, as `airk`'s `bounded` read them.
fn bounded(input: &mut dyn std::io::Read, limit: u64) -> Result<Vec<u8>, ErrorLine> {
    use std::io::Read;
    let mut bytes = Vec::new();
    Read::take(input, limit + 1)
        .read_to_end(&mut bytes)
        .map_err(|error| crate::registration::failed(&error.to_string()))?;
    if bytes.len() as u64 > limit {
        return Err(crate::registration::failed(
            "native input exceeds byte budget",
        ));
    }
    Ok(bytes)
}

/// A configuration draft from a file or standard input (16 KiB), parsed as
/// `airk` parsed it.
fn read_draft(
    cx: &mut Context,
    file: Option<&Path>,
) -> Result<airk_core::service_configuration::ConfigurationDraft, ErrorLine> {
    let limit = airk_core::service_configuration::MAX_CONFIGURATION_BYTES as u64;
    let bytes = match file {
        Some(file) => {
            let mut file = std::fs::File::open(file)
                .map_err(|error| crate::registration::failed(&error.to_string()))?;
            bounded(&mut file, limit)?
        }
        None => bounded(cx.io.stdin, limit)?,
    };
    serde_json::from_slice(&bytes).map_err(|error| crate::registration::failed(&error.to_string()))
}

fn configuration_inspection_job(
    response: ControlResponse,
) -> Result<airk_core::service::JobRecord, ErrorLine> {
    match response {
        ControlResponse::Job { job } => Ok(job),
        other => Err(crate::service::refusal(&other)),
    }
}

/// Wait on one inspection the service has already accepted. Only repeat its
/// read, and only use the service's delay when the reply is a typed Retry.
fn wait_configuration_inspection(
    control: &ServiceControl,
    id: airk_core::identity::Sha256Digest,
    deadline: std::time::Instant,
) -> Result<airk_core::service::JobOutcome, ErrorLine> {
    use std::time::{Duration, Instant};

    let mut pending_reply = None;
    while Instant::now() < deadline {
        let response = match crate::service::request_fenced_until(
            control,
            ControlMethod::Job { id },
            VERSION,
            None,
            Some(deadline),
        ) {
            Ok(response) => response,
            Err(_) if Instant::now() >= deadline => break,
            Err(line) => return Err(line),
        };
        let delay = match &response {
            ControlResponse::Retry(retry) if retry.code == "registry_busy" => {
                let delay = Duration::from_millis(retry.retry_after_ms.get());
                pending_reply = serde_json::to_value(response).ok();
                delay
            }
            _ => {
                let job = configuration_inspection_job(response)?;
                if let Some(outcome) = job.outcome {
                    return Ok(outcome);
                }
                pending_reply = None;
                Duration::from_millis(50)
            }
        };
        if deadline.saturating_duration_since(Instant::now()) <= delay {
            break;
        }
        std::thread::sleep(delay);
    }

    let mut line = ErrorLine::new(
        ExitClass::OutcomeUnknown,
        "service_request_outcome_unknown",
        false,
        &format!(
            "AIRK accepted inspection job {id}. The requested setting change has not started. Run airk jobs get {id} with the same service runtime directory to check the inspection. When the inspection has finished, run the same command again."
        ),
    );
    line.native = pending_reply;
    Err(line)
}

/// `configure` and the `usage` mutations (step 3c.5b), as `airk configure`
/// ran them: a journaled inspection that must succeed within 90 s, then M9 and
/// the journaled `ConfigureProject`, submitted, printed and forgotten.
fn configure(
    cx: &mut Context,
    control: &ServiceControl,
    project: ProjectBinding,
    draft: airk_core::service_configuration::ConfigurationDraft,
) -> u8 {
    use airk_core::service::{JobKind, JobOutcome};
    let failed = |cx: &mut Context, message: &str| fail(cx, &crate::registration::failed(message));
    let nonce = match crate::journal::prepare(control, VERSION, project, JobKind::Inspect) {
        Ok(nonce) => nonce,
        Err(line) => return fail(cx, &line),
    };
    let job = match crate::journal::submit(control, VERSION, nonce)
        .and_then(configuration_inspection_job)
    {
        Ok(job) => job,
        Err(mut line) => {
            if line.code == crate::service::REGISTRY_OUTCOME_UNKNOWN {
                line.message.push_str(
                    " Wait for the inspection job to succeed before running configure again.",
                );
            }
            return fail(cx, &line);
        }
    };
    if let Err(line) = crate::journal::forget(control, VERSION, nonce) {
        return fail(cx, &line);
    }
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(90);
    match wait_configuration_inspection(control, job.id, deadline) {
        Ok(JobOutcome::Succeeded { .. }) => {}
        Ok(outcome) => return failed(cx, &format!("configuration inspection failed: {outcome:?}")),
        Err(line) => return fail(cx, &line),
    }
    let nonce = match crate::journal::prepare_configuration(control, VERSION, project, draft) {
        Ok(nonce) => nonce,
        Err(line) => return fail(cx, &line),
    };
    let _ = writeln!(
        cx.io.stderr,
        "Saved CLI configuration request {nonce}; retry only with its saved key after uncertain outcomes."
    );
    let response = match crate::journal::submit(control, VERSION, nonce) {
        Ok(response) => response,
        Err(line) => return fail(cx, &line),
    };
    let printed = print_compact(cx, &response);
    if let Err(line) = crate::journal::forget(control, VERSION, nonce) {
        return fail(cx, &line);
    }
    printed
}

/// `configure --file|--stdin` (step 3c.5b).
fn configure_command(cx: &mut Context, selection: Selection, file: Option<PathBuf>) -> u8 {
    let (control, registration) = match project_for(cx, &selection) {
        Ok(found) => found,
        Err(code) => return code,
    };
    match read_draft(cx, file.as_deref()) {
        Ok(draft) => configure(cx, &control, registration.binding, draft),
        Err(line) => fail(cx, &line),
    }
}

/// `usage …` (step 3c.5b: the mutations and `import --preview`; `report`
/// and `policy` are step 3c.5c).
fn usage_command(cx: &mut Context, selection: Selection, action: UsageCommand) -> u8 {
    use airk_core::service::UsageDocumentRead;
    use airk_core::service_configuration::ConfigurationDraft as Draft;
    match action {
        UsageCommand::Report {
            days,
            format,
            price_scenario,
        } => {
            let Ok(format) = serde_json::from_value(serde_json::json!(format)) else {
                return usage(cx, "unknown report format");
            };
            let read = match price_scenario {
                Some(path) => match crate::registration::absolute(&path) {
                    Some(price_scenario_path) => UsageDocumentRead::ReportFile {
                        days,
                        format,
                        price_scenario_path,
                    },
                    None => {
                        return fail(
                            cx,
                            &crate::registration::failed("price scenario path must be UTF-8"),
                        );
                    }
                },
                None => UsageDocumentRead::Report { days, format },
            };
            return usage_document(cx, &selection, read);
        }
        UsageCommand::Policy => {
            return usage_document(cx, &selection, UsageDocumentRead::Policy);
        }
        _ => {}
    }
    let (control, registration) = match project_for(cx, &selection) {
        Ok(found) => found,
        Err(code) => return code,
    };
    fn parse<T: serde::de::DeserializeOwned>(value: &str) -> Result<T, serde_json::Error> {
        serde_json::from_value(serde_json::json!(value))
    }
    let draft = match action {
        UsageCommand::Import {
            file,
            preview: true,
            ..
        } => return import_preview(cx, &file, &registration.collection),
        UsageCommand::Clear => Ok(Draft::ClearUsage),
        UsageCommand::Set { mode } => parse(&mode).map(|mode| Draft::Usage { mode }),
        UsageCommand::Feedback {
            request_id,
            usefulness,
        } => parse(&usefulness.replace('-', "_")).map(|usefulness| Draft::UsageFeedback {
            request_id,
            usefulness,
        }),
        UsageCommand::Import {
            file, if_sha256, ..
        } => Ok(Draft::ImportUsage {
            path: file,
            expected_sha256: if_sha256,
        }),
        UsageCommand::Calibrate {
            tokenizer,
            baseline,
            returned,
            generation,
            content_kind,
            record,
        } => parse(&content_kind).map(|content_kind| Draft::Calibrate {
            tokenizer,
            baseline,
            returned,
            generation,
            content_kind,
            record,
        }),
        UsageCommand::Report { .. } | UsageCommand::Policy => unreachable!("reads return above"),
    };
    match draft {
        Ok(draft) => configure(cx, &control, registration.binding, draft),
        Err(error) => fail(cx, &crate::registration::failed(&error.to_string())),
    }
}

impl AgentsCommand {
    fn runtime_dir(&self) -> Option<PathBuf> {
        match self {
            AgentsCommand::Skills(_) => None,
            AgentsCommand::Endpoint { runtime_dir }
            | AgentsCommand::Manual { runtime_dir, .. }
            | AgentsCommand::List { runtime_dir, .. }
            | AgentsCommand::Connect { runtime_dir, .. }
            | AgentsCommand::Repair { runtime_dir, .. }
            | AgentsCommand::Remove { runtime_dir, .. }
            | AgentsCommand::Hooks { runtime_dir, .. }
            | AgentsCommand::Sessions { runtime_dir, .. }
            | AgentsCommand::Silence { runtime_dir, .. } => runtime_dir.clone(),
        }
    }
}

/// A canonical path without Windows' `\\?\` prefix when it names a plain
/// drive path, so written entries and helpers carry the ordinary spelling.
fn plain(path: PathBuf) -> PathBuf {
    let simplified = path
        .to_str()
        .and_then(|text| text.strip_prefix(r"\\?\"))
        .filter(|rest| {
            rest.as_bytes().get(1) == Some(&b':')
                && rest.as_bytes().first().is_some_and(u8::is_ascii_alphabetic)
        })
        .map(PathBuf::from);
    simplified.unwrap_or(path)
}

/// Absolute project folders: the given ones, else the current directory.
fn project_folders(projects: &[PathBuf]) -> Result<Vec<PathBuf>, ErrorLine> {
    let given = if projects.is_empty() {
        vec![PathBuf::from(".")]
    } else {
        projects.to_vec()
    };
    given
        .iter()
        .map(|folder| {
            folder.canonicalize().map(plain).map_err(|error| {
                crate::registration::failed(&format!("{}: {error}", folder.display()))
            })
        })
        .collect()
}

/// The `airk` that written credential helpers name (U92): this executable.
fn this_airkctl() -> Result<PathBuf, ErrorLine> {
    std::env::current_exe()
        .and_then(|path| path.canonicalize())
        .map(plain)
        .map_err(|error| crate::registration::failed(&error.to_string()))
}

/// `admin open|url` (split Phase 5): A1 over the owner pipe.
fn admin_command(cx: &mut Context, selection: Selection, action: AdminCommand) -> u8 {
    let AdminCommand::Url { runtime_dir, page } = action;
    let screen = page.page.as_deref();
    let project = selection.catalog_project;
    let control = match installed_service(cx, &selection, runtime_dir) {
        Ok(control) => control,
        Err(code) => return code,
    };
    match crate::admin::url(
        &control,
        VERSION,
        project,
        screen,
        page.for_folder.as_deref(),
        page.show_index.as_deref(),
    ) {
        Ok(url) => match cx.output {
            Output::Json => json_line(cx, &serde_json::json!({ "url": url })),
            Output::Text => {
                let result = writeln!(cx.io.stdout, "{url}");
                written(cx, result)
            }
        },
        Err(line) => fail(cx, &line),
    }
}

/// The service and local readers accept recent pages of 1 to 32 records. A
/// value outside that bound is a usage error, not unavailable logs.
fn parse_log_limit(value: &str) -> Result<usize, String> {
    match value.parse::<usize>() {
        Ok(limit) if (1..=32).contains(&limit) => Ok(limit),
        _ => Err(format!(
            "`{value}` is not a recent log page size from 1 to 32"
        )),
    }
}

fn parse_agent_entry(value: &str) -> Result<crate::agents::config::Entry, String> {
    if value.len() > crate::contract::MAX_INVOKE_ARG_BYTES {
        return Err("agent entry exceeds the 32 KiB argument limit".into());
    }
    serde_json::from_str(value).map_err(|error| format!("invalid agent Entry: {error}"))
}

/// `agents …` (split 3e).
fn agent_settings<'a>(
    control: impl Into<crate::service::Target<'a>>,
    method: ControlMethod,
) -> Result<Value, ErrorLine> {
    let response = crate::service::request(control, method, VERSION)?;
    match response {
        ControlResponse::AgentSettings { document } => serde_json::to_value(document)
            .map_err(|error| crate::registration::failed(&error.to_string())),
        other => Err(crate::service::refusal(&other)),
    }
}

fn record_disclosure<'a>(
    control: impl Into<crate::service::Target<'a>>,
    full_text: Option<bool>,
) -> Result<Value, ErrorLine> {
    let response = crate::service::request(
        control,
        ControlMethod::WorkbenchRecordDisclosure { full_text },
        VERSION,
    )?;
    match response {
        ControlResponse::WorkbenchRecordDisclosure { full_text, warning } => {
            Ok(serde_json::json!({"full_text": full_text, "warning": warning}))
        }
        other => Err(crate::service::refusal(&other)),
    }
}

fn agents_command(cx: &mut Context, selection: Selection, action: AgentsCommand) -> u8 {
    use crate::agents::manage;
    if let AgentsCommand::Hooks {
        action,
        client,
        development,
        ..
    } = &action
        && action == "remove-all"
    {
        if client.is_some() || *development {
            return fail(
                cx,
                &ErrorLine::new(
                    ExitClass::Usage,
                    "usage",
                    false,
                    "agents hooks remove-all takes neither --client nor --development",
                ),
            );
        }
        return finish_agent_result(cx, manage::remove_all_hooks());
    }
    if let AgentsCommand::Hooks { action, .. } = &action
        && matches!(action.as_str(), "install" | "repair")
    {
        return fail(cx, &manage::hook_recording_retired());
    }
    let control = match action.runtime_dir().or(selection.control.clone()) {
        Some(control) => control,
        None => match installed(cx) {
            Ok(verified) => PathBuf::from(&verified.record.locations.state),
            Err(code) => return code,
        },
    };
    let helper = match &action {
        AgentsCommand::Connect { airkctl, .. } | AgentsCommand::Repair { airkctl, .. } => {
            airkctl.clone()
        }
        _ => None,
    };
    let inputs =
        |projects: &[PathBuf], user: bool| -> Result<(Vec<PathBuf>, PathBuf, bool), ErrorLine> {
            let airkctl = match &helper {
                Some(path) if path.is_absolute() => plain(path.clone()),
                Some(_) => {
                    return Err(crate::registration::failed(
                        "--client-executable must be absolute",
                    ));
                }
                None => this_airkctl()?,
            };
            Ok((project_folders(projects)?, airkctl, user))
        };
    let result = match &action {
        AgentsCommand::Skills(command) => command
            .run(&control, crate::workbench::skill_executable)
            .map_err(|error| {
                crate::agents::skills::error_line(crate::agents::skills::failure(error))
            }),
        AgentsCommand::Endpoint { .. } => crate::agents::endpoint(&control, VERSION),
        AgentsCommand::Manual {
            client,
            user,
            project,
            server_key,
            ..
        } => match inputs(project.as_slice(), *user) {
            Err(line) => Err(line),
            Ok((projects, airkctl, user)) => manage::manual(
                &manage::Inputs {
                    control: &control,
                    version: VERSION,
                    airkctl: &airkctl,
                    projects,
                    user,
                },
                *client,
                if user {
                    crate::agents::config::Scope::User
                } else {
                    crate::agents::config::Scope::Project
                },
                server_key,
            ),
        },
        AgentsCommand::List {
            projects, no_user, ..
        }
        | AgentsCommand::Repair {
            projects, no_user, ..
        }
        | AgentsCommand::Remove {
            projects, no_user, ..
        } => match inputs(projects, !no_user) {
            Err(line) => Err(line),
            Ok((projects, airkctl, user)) => {
                let inputs = manage::Inputs {
                    control: &control,
                    version: VERSION,
                    airkctl: &airkctl,
                    projects,
                    user,
                };
                match &action {
                    AgentsCommand::Repair { connection_id, .. } => {
                        manage::repair(&inputs, *connection_id)
                    }
                    AgentsCommand::Remove {
                        connection_id,
                        entries,
                        ..
                    } => manage::remove(&inputs, *connection_id, entries),
                    _ => manage::list(&inputs),
                }
            }
        },
        AgentsCommand::Connect {
            client,
            user,
            project,
            server_key,
            configured_scope,
            ..
        } => match inputs(project.as_slice(), *user) {
            Err(line) => Err(line),
            Ok((projects, airkctl, _)) => {
                let inputs = manage::Inputs {
                    control: &control,
                    version: VERSION,
                    airkctl: &airkctl,
                    projects,
                    user: *user,
                };
                let scope = if *user {
                    crate::agents::config::Scope::User
                } else {
                    crate::agents::config::Scope::Project
                };
                manage::connect(
                    &inputs,
                    *client,
                    scope,
                    server_key,
                    configured_scope.as_deref(),
                )
            }
        },
        AgentsCommand::Hooks {
            action: hooks,
            development,
            client,
            ..
        } => match inputs(&[], true) {
            Err(line) => Err(line),
            Ok((projects, airkctl, user)) => manage::hooks(
                &manage::Inputs {
                    control: &control,
                    version: VERSION,
                    airkctl: &airkctl,
                    projects,
                    user,
                },
                hooks,
                *development,
                client.as_deref().map(|client| match client {
                    "codex" => manage::hook_flavor(crate::agents::Client::Codex),
                    "copilot" => manage::hook_flavor(crate::agents::Client::Vscode),
                    _ => manage::hook_flavor(crate::agents::Client::Claude),
                }),
            ),
        },
        AgentsCommand::Sessions {
            index,
            after,
            session,
            review,
            ..
        } => {
            use airk_core::workbench_records::{
                trail_management::TrailSessionsQuery,
                transfer::owner::{NativeScope, Request},
            };
            let scope = NativeScope {
                index_id: *index,
                roots: Vec::new(),
            };
            let request = match (*session, *review) {
                (Some(session_id), Some(review)) => Request::ApplyTrailRemoval {
                    scope,
                    session_id,
                    review,
                },
                (Some(session_id), None) => Request::PreviewTrailRemoval { scope, session_id },
                (None, _) => Request::TrailSessions {
                    scope,
                    query: TrailSessionsQuery { after: *after },
                },
            };
            match crate::service::request(
                &control,
                ControlMethod::WorkbenchRecordsOwner { request },
                VERSION,
            ) {
                Ok(ControlResponse::WorkbenchRecords { result }) => Ok(result),
                Ok(other) => Err(crate::service::refusal(&other)),
                Err(line) => Err(line),
            }
        }
        AgentsCommand::Silence { folder, remove, .. } => {
            silence(&control, folder.as_deref(), *remove)
        }
    };
    match result {
        Ok(value) => finish_agent_result(cx, (value, None)),
        Err(line) => fail(cx, &line),
    }
}

fn finish_agent_result(cx: &mut Context, (report, failure): (Value, Option<ErrorLine>)) -> u8 {
    let code = json_line(cx, &report);
    if cx.output == Output::Text {
        let rows = ["actions", "clients"]
            .into_iter()
            .filter_map(|key| report.get(key).and_then(Value::as_array))
            .flatten();
        let messages = std::iter::once(&report)
            .chain(report.get("hooks"))
            .chain(rows)
            .filter_map(|row| row.pointer("/recovery/message").and_then(Value::as_str));
        for message in messages {
            let _ = writeln!(cx.io.stderr, "{message}");
        }
    }
    if let Some(error) = failure {
        return fail(cx, &error);
    }
    code
}

#[cfg(test)]
mod hook_removal_tests {
    use super::*;
    use crate::agents::config::hooks::HookFlavor;
    use serde_json::json;

    #[test]
    fn remove_all_hooks_cli_keeps_recovery_in_both_output_modes() {
        let path = "C:/private/agent-edits/v1/sample/before";
        let notice = "The recovery copy at C:/private/agent-edits/v1/sample/before holds your earlier settings. When you no longer need the copy, you can delete its folder at C:/private/agent-edits/v1/sample.";
        let report = json!({"action": "remove-all", "clients": [
            {"client": "claude", "changed": true, "recovery": {"path": path, "message": notice}},
            {"client": "codex", "skipped": "Fixture refusal"},
            {"client": "copilot", "changed": false},
        ]});
        let failure = ErrorLine::new(
            ExitClass::Refused,
            "agent_config_edit_refused",
            false,
            "Fixture refusal",
        );
        let mut expected_json = serde_json::to_string(&failure).unwrap();
        expected_json.push('\n');
        let expected_text = format!("{notice}\nairk: Fixture refusal\n");
        for (output, expected_stderr) in
            [(Output::Text, expected_text), (Output::Json, expected_json)]
        {
            let mut stdout = Vec::new();
            let mut stderr = Vec::new();
            let mut io = Io {
                read_attempt: None,
                stdin: &mut std::io::empty(),
                stdout: &mut stdout,
                stderr: &mut stderr,
                full_responses: false,
                window: None,
            };
            let mut cx = Context {
                output,
                io: &mut io,
            };
            assert_eq!(
                finish_agent_result(&mut cx, (report.clone(), Some(failure.clone()))),
                1
            );
            assert_eq!(serde_json::from_slice::<Value>(&stdout).unwrap(), report);
            assert_eq!(String::from_utf8(stderr).unwrap(), expected_stderr);
        }
    }

    #[test]
    fn remove_all_hooks_cli_retains_outcome_unknown_and_reports_every_client() {
        let result = crate::agents::manage::report_hook_removals(|client| match client {
            HookFlavor::Claude => Err(ErrorLine::new(
                ExitClass::Refused,
                "agent_config_edit_refused",
                false,
                "Fixture refusal",
            )),
            HookFlavor::Codex => {
                let mut line = ErrorLine::new(
                    ExitClass::OutcomeUnknown,
                    "agent_config_edit_outcome_unknown",
                    false,
                    "Fixture post-write result was not confirmed",
                );
                line.native = Some(
                    json!({"file":"C:/fixture/codex/hooks.json","retained":"fixture-original"}),
                );
                Err(line)
            }
            HookFlavor::Copilot => Ok(json!({"client":"copilot","changed":true})),
        });
        let mut stdout = Vec::new();
        let mut stderr = Vec::new();
        let mut io = Io {
            read_attempt: None,
            stdin: &mut std::io::empty(),
            stdout: &mut stdout,
            stderr: &mut stderr,
            full_responses: false,
            window: None,
        };
        let mut cx = Context {
            output: Output::Json,
            io: &mut io,
        };
        assert_eq!(finish_agent_result(&mut cx, result), 6);
        let report: Value = serde_json::from_slice(&stdout).unwrap();
        let error: Value = serde_json::from_slice(&stderr).unwrap();
        assert_eq!(report["action"], "remove-all");
        assert_eq!(report["clients"][0]["client"], "claude");
        assert_eq!(report["clients"][0]["error"]["class"], "refused");
        assert_eq!(report["clients"][1]["client"], "codex");
        assert_eq!(report["clients"][1]["error"], error);
        assert_eq!(report["clients"][1]["file"], "C:/fixture/codex/hooks.json");
        assert_eq!(error["class"], "outcome_unknown");
        assert_eq!(error["native"]["file"], "C:/fixture/codex/hooks.json");
        assert_eq!(error["native"]["retained"], "fixture-original");
        assert_eq!(
            report["clients"][2],
            json!({"client":"copilot","changed":true})
        );
    }
}

/// `agents silence`: the per-user list of folders where AIRK's hooks add nothing, kept as an
/// owner-private record in the service's control folder (decision A7). The service reads it on
/// every hook event, so a change applies at once.
fn silence(
    control: &Path,
    folder: Option<&Path>,
    remove: bool,
) -> Result<serde_json::Value, ErrorLine> {
    const FILE: &str = "agent-silent-folders.json";
    const LIMIT: usize = 256 * 1024;
    let failed = |message: String| crate::registration::failed(&message);
    let mut folders: Vec<String> =
        match airk_ipc::private_record::read_private(control, FILE, LIMIT) {
            Ok(Some(bytes)) => serde_json::from_slice::<serde_json::Value>(&bytes)
                .ok()
                .and_then(|value| serde_json::from_value(value["folders"].clone()).ok())
                .unwrap_or_default(),
            Ok(None) => Vec::new(),
            Err(error) => return Err(failed(format!("{error:#}"))),
        };
    if let Some(folder) = folder {
        let absolute = std::path::absolute(folder).map_err(|error| failed(error.to_string()))?;
        let text = plain(absolute).to_string_lossy().replace('\\', "/");
        if remove {
            folders.retain(|existing| !existing.eq_ignore_ascii_case(&text));
        } else if !folders
            .iter()
            .any(|existing| existing.eq_ignore_ascii_case(&text))
        {
            folders.push(text);
        }
        if folders.len() > 1024 {
            return Err(failed("too many silent folders".into()));
        }
        let bytes = serde_json::to_vec(
            &serde_json::json!({"schema": "airk.agent.silent/1", "folders": folders}),
        )
        .map_err(|error| failed(error.to_string()))?;
        airk_ipc::private_record::write_private(control, FILE, &bytes, LIMIT, true)
            .map_err(|error| failed(format!("{error:#}")))?;
    }
    Ok(serde_json::json!({"schema": 1, "silent_folders": folders}))
}

mod scope_selection;

/// Apply a one-shot window grant or manage service-stored workspace defaults.
fn scope_command(cx: &mut Context, selection: Selection, action: ScopeCommand) -> u8 {
    if matches!(action, ScopeCommand::Resolve) {
        return scope_selection::resolve_folder(cx, &selection);
    }
    let runtime_dir = match &action {
        ScopeCommand::Resolve => unreachable!(),
        ScopeCommand::Select { runtime_dir, .. }
        | ScopeCommand::Default { runtime_dir, .. }
        | ScopeCommand::Defaults { runtime_dir } => runtime_dir.clone(),
    };
    let control = match installed_service(cx, &selection, runtime_dir) {
        Ok(control) => control,
        Err(code) => return code,
    };
    let result = match action {
        ScopeCommand::Resolve => unreachable!(),
        ScopeCommand::Select { request, .. } => {
            if selection.project.is_some() || cx.io.window.is_some() {
                return usage(
                    cx,
                    "scope select requires its own selection and cannot run inside a window or project",
                );
            }
            return scope_selection::run(cx, control, request);
        }
        ScopeCommand::Default {
            workspaces,
            indexes,
            sets,
            ..
        } => crate::agents::workspace_default(&control, VERSION, workspaces, &indexes, &sets),
        ScopeCommand::Defaults { .. } => crate::agents::workspace_defaults(&control, VERSION),
    };
    match result {
        Ok(value) => json_line(cx, &value),
        Err(line) => fail(cx, &line),
    }
}

/// `settings <view> [--validate-file]` (step 3c.5c): N1.
fn settings_command(
    cx: &mut Context,
    selection: Selection,
    view: String,
    validate_file: Option<PathBuf>,
) -> u8 {
    use airk_core::service::UsageDocumentRead;
    let Ok(view) = serde_json::from_value(serde_json::json!(view)) else {
        return usage(cx, "unknown settings view");
    };
    let read = match validate_file {
        Some(path) => match crate::registration::absolute(&path) {
            Some(path) => UsageDocumentRead::ValidateSettingsFile { view, path },
            None => {
                return fail(
                    cx,
                    &crate::registration::failed("settings input path must be UTF-8"),
                );
            }
        },
        None => UsageDocumentRead::Settings { view },
    };
    if cx.io.window.is_some() {
        return fail(cx, &scope_selection::catalog_scope_error());
    }
    if selection.catalog_project.is_some() {
        let scope =
            match scope_selection::catalog(cx, &selection, &crate::workbench::ReadScope::default())
            {
                Ok(scope) => scope,
                Err(error) => return fail(cx, &error),
            };
        let [index] = scope.indexes.as_slice() else {
            return fail(cx, &workbench::single_index_required());
        };
        return match crate::service::request_fenced(
            &scope.control,
            ControlMethod::UsageDocument {
                project: index.backing.binding,
                read,
            },
            VERSION,
            Some(scope.instance),
        ) {
            Ok(response) => usage_document_response(cx, response),
            Err(error) => fail(cx, &error),
        };
    }
    usage_document(cx, &selection, read)
}

/// N1 for the project, printed as `airk` printed it: a text report as is,
/// any other document as one JSON line.
fn usage_document(
    cx: &mut Context,
    selection: &Selection,
    read: airk_core::service::UsageDocumentRead,
) -> u8 {
    let (control, project) = match project_for(cx, selection) {
        Ok((control, registration)) => (control, registration.binding),
        Err(code) => return code,
    };
    let method = ControlMethod::UsageDocument { project, read };
    let response = match crate::service::request(&control, method, VERSION) {
        Ok(response) => response,
        Err(line) => return fail(cx, &line),
    };
    usage_document_response(cx, response)
}

/// The exact I2 projection of N1; shared by the live command and semantic cases.
fn usage_document_response(cx: &mut Context, response: ControlResponse) -> u8 {
    match response {
        ControlResponse::UsageDocument { document } => match document.as_str() {
            Some(text) => {
                let result = write!(cx.io.stdout, "{text}");
                written(cx, result)
            }
            None => json_line(cx, &document),
        },
        ref other @ ControlResponse::UsageReadFailed {
            ref message,
            ref native,
        } => {
            // Preserve the historical stdout and the full native failure in the error line.
            if let Some(native) = native {
                let _ = json_line(cx, native);
            }
            let mut error = crate::registration::failed(message);
            error.native = serde_json::to_value(other).ok();
            fail(cx, &error)
        }
        other => fail(cx, &crate::service::refusal(&other)),
    }
}

/// `usage import --preview`: the local, read-only measurement check `airk`
/// ran (64 KiB, Core validation, no service call beyond resolution).
fn import_preview(cx: &mut Context, file: &Path, collection: &str) -> u8 {
    let checked = (|| -> Result<Value, String> {
        let mut input = std::fs::File::open(file).map_err(|error| error.to_string())?;
        let bytes = bounded(&mut input, 65_536).map_err(|line| line.message)?;
        let input_sha256 = format!("{:x}", Sha256::digest(&bytes));
        let measurement: airk_core::usage::SupplementalMeasurement =
            serde_json::from_slice(&bytes).map_err(|error| error.to_string())?;
        measurement
            .validate()
            .map_err(|error| format!("{error:#}"))?;
        if measurement.provenance == airk_core::usage::MeasurementProvenance::LocalTokenizer {
            return Err("local-tokenizer provenance requires usage calibrate".into());
        }
        Ok(
            serde_json::json!({"preview":measurement,"input_sha256":input_sha256,"collection":collection,"recorded":false,"link_validation":"Native execution verifies retained request links and collection scope."}),
        )
    })();
    match checked {
        Ok(value) => json_line(cx, &value),
        Err(message) => fail(cx, &crate::registration::failed(&message)),
    }
}

fn required_service_project(cx: &mut Context, selection: &Selection) -> Result<ProjectBinding, u8> {
    if selection.catalog_project.is_some() {
        return Err(usage(
            cx,
            "This service command takes --service-project for its registration.",
        ));
    }
    selection
        .project
        .ok_or_else(|| usage(cx, "This service command requires --service-project."))
}

/// `service requests …` (step 3c.3c), printing what `airk service requests`
/// printed.
fn requests(
    cx: &mut Context,
    selection: Selection,
    runtime_dir: Option<PathBuf>,
    action: RequestsCommand,
) -> u8 {
    let project = if matches!(
        &action,
        RequestsCommand::PrepareConfiguration { .. } | RequestsCommand::Prepare { .. }
    ) {
        match required_service_project(cx, &selection) {
            Ok(project) => Some(project),
            Err(code) => return code,
        }
    } else {
        None
    };
    let control = match runtime_dir.or_else(|| selection.control.clone()) {
        Some(control) => ServiceControl::explicit(control),
        // Every step of the command goes to the instance that answered first.
        None => {
            let bound = match installed(cx) {
                Ok(verified) => Located::managed(&selection, *verified).observe(),
                Err(code) => return code,
            };
            match bound {
                Ok(control) => control,
                Err(line) => return fail(cx, &line),
            }
        }
    };
    let line = |cx: &mut Context, value: serde_json::Value| {
        let result = writeln!(cx.io.stdout, "{value}");
        written(cx, result)
    };
    match action {
        RequestsCommand::PrepareConfiguration { file } => {
            let project =
                project.expect("preparation registration checked before service discovery");
            let draft = match read_draft(cx, Some(&file)) {
                Ok(draft) => draft,
                Err(line) => return fail(cx, &line),
            };
            match crate::journal::prepare_configuration(&control, VERSION, project, draft) {
                Ok(nonce) => line(
                    cx,
                    serde_json::json!({"prepared": nonce, "submitted": false}),
                ),
                Err(error) => fail(cx, &error),
            }
        }
        RequestsCommand::List { full: true } => {
            match crate::journal::list_with_capacity(&control, VERSION) {
                Ok((pending, capacity)) => {
                    print_compact(cx, &ControlResponse::ClientRequests { pending, capacity })
                }
                Err(error) => fail(cx, &error),
            }
        }
        // The default array preserves the existing entry order and field order.
        RequestsCommand::List { full: false } => match crate::journal::list(&control, VERSION) {
            Ok(pending) => match serde_json::to_string(&pending) {
                Ok(text) => {
                    let result = writeln!(cx.io.stdout, "{text}");
                    written(cx, result)
                }
                Err(_) => ExitClass::Internal.code(),
            },
            Err(error) => fail(cx, &error),
        },
        RequestsCommand::Prepare { kind } => {
            let project =
                project.expect("preparation registration checked before service discovery");
            let Ok(kind) = serde_json::from_value(serde_json::json!(kind)) else {
                return usage(cx, "unknown job kind");
            };
            match crate::journal::prepare(&control, VERSION, project, kind) {
                Ok(nonce) => line(
                    cx,
                    serde_json::json!({"prepared": nonce, "submitted": false}),
                ),
                Err(error) => fail(cx, &error),
            }
        }
        RequestsCommand::Retry { nonce } => {
            match crate::journal::submit(&control, VERSION, nonce) {
                Ok(response) => {
                    let printed = print_compact(cx, &response);
                    match crate::journal::forget(&control, VERSION, nonce) {
                        Ok(_) => printed,
                        Err(error) => fail(cx, &error),
                    }
                }
                Err(error) => fail(cx, &error),
            }
        }
        RequestsCommand::Forget { nonce } => match crate::journal::forget(&control, VERSION, nonce)
        {
            Ok(_) => line(
                cx,
                serde_json::json!({"forgotten": nonce, "native_work_canceled": false}),
            ),
            Err(error) => fail(cx, &error),
        },
    }
}

/// `projects [--runtime-dir]` (step 3c.2): every registered project, as
/// `airk projects` listed them.
fn projects(cx: &mut Context, selection: Selection, runtime_dir: Option<PathBuf>) -> u8 {
    let control = match Located::installed(cx, &selection, runtime_dir)
        .and_then(|located| located.admit(cx))
    {
        Ok(control) => control,
        Err(code) => return code,
    };
    let (mut after, mut revision, mut listed) = (None, None, Vec::new());
    loop {
        let method = ControlMethod::Projects {
            after,
            revision,
            limit: 32,
        };
        let page = match crate::service::request(&control, method, VERSION) {
            Ok(ControlResponse::Projects { page }) => page,
            Ok(other) => return fail(cx, &crate::service::refusal(&other)),
            Err(line) => return fail(cx, &line),
        };
        for project in &page.projects {
            let registration = &project.registration;
            listed.push(serde_json::json!({"project":registration.binding,
                "name":Path::new(&registration.root).file_name().map(|name| name.to_string_lossy().into_owned()),
                "collection":registration.collection,"root":registration.root,"data_root":registration.data_root}));
        }
        match page.after {
            Some(next) => {
                after = Some(next);
                revision = Some(page.revision);
            }
            None => break,
        }
    }
    let document = serde_json::json!({"default_project": selection.project, "projects": listed});
    let result = writeln!(cx.io.stdout, "{document}");
    written(cx, result)
}

#[derive(Clone, Copy)]
enum ReadProjection<'a> {
    Legacy,
    Workbench,
    ScopedHelp(&'a str),
    Citation {
        index: airk_core::index_catalog::IndexId,
        revision: airk_core::identity::RevisionToken,
        hash: airk_core::identity::Sha256Digest,
    },
}

impl ReadProjection<'_> {
    fn fail(self, cx: &mut Context, mut error: ErrorLine) -> u8 {
        if let Self::ScopedHelp(selectors) = self
            && matches!(
                error.code.as_str(),
                airk_core::agent_scope::SCOPE_UNAVAILABLE
                    | "window_scope_not_granted"
                    | "window_unknown"
                    | "window_lease_invalid"
            )
        {
            use crate::contract::MAX_ERROR_MESSAGE_CHARS;
            let prefix = "Help could not admit ";
            let suffix = ". Run `airk help` without selection flags to read the guides.";
            let selectors: String = selectors
                .chars()
                .take(MAX_ERROR_MESSAGE_CHARS - prefix.len() - suffix.len())
                .collect();
            error.message = format!("{prefix}{selectors}{suffix}");
        }
        fail(cx, &error)
    }
}

const READ_SCOPE_GUIDANCE: &str = "Select the evidence scope with --index, --set or --workspace. A service registration alone does not select indexed evidence.";

fn needs_read_scope_guidance(tool: &str) -> bool {
    let operation = airk_core::tool_names::operation(tool);
    matches!(
        operation,
        "query_scope" | "find_code" | "related_code" | "read_work" | "trail_query"
    ) || airk_core::tool_names::allows_implicit_cli_catalog(tool)
}

fn read_scope_refusal() -> ErrorLine {
    ErrorLine::new(
        ExitClass::Refused,
        "scoped_read_unavailable",
        false,
        READ_SCOPE_GUIDANCE,
    )
}

/// One native read route with an output projection selected by its caller.
fn call(
    cx: &mut Context,
    selection: &Selection,
    tool: String,
    arguments: Map<String, Value>,
    projection: ReadProjection<'_>,
) -> u8 {
    if cx.io.window.is_some()
        && (selection.project.is_some() || selection.catalog_project.is_some())
        && !matches!(tool.as_str(), "airk_help" | "help")
    {
        return scope_selection::window_read(
            cx,
            selection,
            tool,
            arguments,
            &crate::workbench::ReadScope::default(),
            projection,
        );
    }
    use airk_core::workbench_records::reads::{READ_WORK_TOOL, TRAIL_QUERY_TOOL};
    if matches!(
        airk_core::tool_names::operation(&tool),
        READ_WORK_TOOL | TRAIL_QUERY_TOOL
    ) && cx.io.window.is_none()
    {
        if selection.catalog_project.is_some() && selection.project.is_none() {
            return workbench::scoped_read(
                cx,
                selection.clone(),
                &tool,
                arguments,
                crate::workbench::ReadScope::default(),
            );
        }
        return fail(cx, &read_scope_refusal());
    }
    if airk_core::tool_names::allows_implicit_cli_catalog(&tool) {
        match scope_selection::implicit_catalog(cx, selection) {
            Ok(Some(scope)) => {
                return scope.read(cx, &tool, arguments, projection);
            }
            Ok(None) => {}
            Err(code) => return code,
        }
    }
    let (control, selection) = match resolve_call(cx, selection, &tool) {
        Ok(resolved) => resolved,
        Err(code) => return code,
    };
    call_resolved(cx, control, selection, tool, arguments, projection)
}

/// `tools call --index/--set/--workspace` (U105): M3 `ToolSelection::Open`,
/// the open read path an agent's MCP calls use. It names no project or
/// session, so it cannot be combined with one.
fn open_call(
    cx: &mut Context,
    selection: &Selection,
    tool: String,
    arguments: Map<String, Value>,
    open: ToolSelection,
    projection: ReadProjection<'_>,
) -> u8 {
    if cx.io.window.is_some() {
        let ToolSelection::Open {
            index_ids,
            index_set_ids,
            workspace,
        } = open
        else {
            return fail(cx, &scope_selection::catalog_scope_error());
        };
        let scope = crate::workbench::ReadScope {
            indexes: index_ids,
            sets: index_set_ids,
            workspace,
        };
        return scope_selection::window_read(cx, selection, tool, arguments, &scope, projection);
    }
    if selection.project.is_some() || selection.catalog_project.is_some() {
        return usage(
            cx,
            "--index, --set and --workspace cannot be combined with a project selection",
        );
    }
    if let Err(error) = open.validate() {
        return usage(cx, &format!("{error:#}"));
    }
    let control = match control(cx, selection) {
        Ok(control) => control,
        Err(code) => return code,
    };
    call_resolved(cx, control, open, tool, arguments, projection)
}

fn read_budget(
    cx: &Context,
) -> Result<Option<airk_core::read_attempt::ReadAttemptBudget>, ErrorLine> {
    cx.io
        .read_attempt
        .as_ref()
        .map(InvocationReadContext::live_budget)
        .transpose()
}

/// Send one resolved M3 call and print its answer.
fn call_resolved(
    cx: &mut Context,
    control: ServiceControl,
    selection: ToolSelection,
    tool: String,
    arguments: Map<String, Value>,
    projection: ReadProjection<'_>,
) -> u8 {
    let expected_instance = cx
        .io
        .window
        .as_deref()
        .filter(|_| matches!(selection, ToolSelection::Window { .. }))
        .map(|route| route.instance);
    call_resolved_at(
        cx,
        control,
        selection,
        tool,
        arguments,
        projection,
        expected_instance,
    )
}

/// The response mode one tool call asks for. Find has only its full reply and
/// refuses another mode, so the console's terse default is not sent for it.
fn response_mode(tool: &str, full: bool) -> ToolResponseMode {
    if full || matches!(tool, "find_code" | "airk_find_code") {
        ToolResponseMode::Full
    } else {
        ToolResponseMode::Terse
    }
}

fn call_resolved_at(
    cx: &mut Context,
    control: ServiceControl,
    selection: ToolSelection,
    tool: String,
    arguments: Map<String, Value>,
    projection: ReadProjection<'_>,
    expected_instance: Option<airk_core::identity::Incarnation>,
) -> u8 {
    let read_attempt = match read_budget(cx) {
        Ok(budget) => budget,
        Err(error) => return fail(cx, &error),
    };
    let local_help = matches!(
        selection,
        ToolSelection::Unselected | ToolSelection::Project { .. } | ToolSelection::Open { .. }
    ) && matches!(tool.as_str(), "airk_help" | "help");
    let range_guidance = read_range_guidance(&tool, &arguments);
    let response_mode = response_mode(
        &tool,
        cx.io.full_responses || !matches!(projection, ReadProjection::Legacy),
    );
    let routed = matches!(selection, ToolSelection::Window { .. });
    let legacy_read =
        matches!(selection, ToolSelection::Project { .. }) && needs_read_scope_guidance(&tool);
    let response = match crate::service::request_fenced(
        &control,
        ControlMethod::ToolsCall {
            tool,
            arguments,
            selection,
            response_mode,
            usage_client: airk_core::usage::ClientFamily::Cli,
            read_attempt,
        },
        VERSION,
        expected_instance,
    ) {
        Ok(response) => response,
        Err(line) => return fail(cx, &line),
    };
    if let (true, ControlResponse::Failure { code }, Some(route)) =
        (routed, &response, cx.io.window.as_deref_mut())
    {
        route.refused = Some(code.clone());
    }
    if legacy_read
        && matches!(&response, ControlResponse::Failure { code } if code == "scoped_read_unavailable")
    {
        return fail(cx, &read_scope_refusal());
    }
    match projection {
        ReadProjection::Legacy if legacy_read => {
            if let ControlResponse::ToolResult { result } = &response
                && result["isError"] == true
            {
                let body = workbench::native_body(result);
                if body["error"]["code"] == "scoped_read_unavailable" {
                    let printed = print_json(cx, result);
                    if printed != ExitClass::Success.code() {
                        return printed;
                    }
                    let mut error = workbench::native_read_failure(&body);
                    error.message = READ_SCOPE_GUIDANCE.into();
                    return fail(cx, &error);
                }
            }
            tool_call_response(cx, response, local_help, range_guidance.as_deref())
        }
        ReadProjection::Legacy => {
            tool_call_response(cx, response, local_help, range_guidance.as_deref())
        }
        ReadProjection::Workbench => {
            workbench::read_response_with_argument_guidance(cx, response, range_guidance.as_deref())
        }
        ReadProjection::ScopedHelp(_) => match response {
            ControlResponse::Failure { .. } => {
                projection.fail(cx, crate::service::refusal(&response))
            }
            _ => workbench::read_response(cx, response),
        },
        ReadProjection::Citation {
            index,
            revision,
            hash,
        } => workbench::citation_response(cx, response, index, revision, hash),
    }
}

fn read_range_guidance(tool: &str, arguments: &Map<String, Value>) -> Option<String> {
    if airk_core::tool_names::operation(tool) != "read_file" {
        return None;
    }
    let start = arguments.get("start_line")?.as_u64()?;
    let end = arguments.get("end_line")?.as_u64()?;
    (start == 0 || end < start).then(|| format!(
        "The indexed line range is invalid. Use start_line of at least 1 and end_line on or after start_line. Received start_line ({start}) and end_line ({end})."
    ))
}

/// The exact I2 result projection, including the original failure streams.
fn tool_call_response(
    cx: &mut Context,
    response: ControlResponse,
    local_help: bool,
    argument_guidance: Option<&str>,
) -> u8 {
    match response {
        ControlResponse::ToolResult { result } => {
            let printed = print_json(cx, &result);
            if result["isError"].as_bool().unwrap_or(false) {
                if argument_guidance.is_some()
                    && let Some(error) = workbench::read_argument_refusal(
                        &workbench::native_body(&result),
                        argument_guidance,
                    )
                {
                    return if printed == ExitClass::Success.code() {
                        fail(cx, &error)
                    } else {
                        printed
                    };
                }
                if let Some(body) = result.get("structuredContent")
                    && (body["error"]["code"] == "tool_disabled"
                        || (matches!(
                            body["error"]["code"].as_str(),
                            Some(airk_core::agent_scope::SCOPE_UNAVAILABLE | "invalid_input")
                        ) && body["error"]["query_submitted"] == false))
                {
                    return fail(cx, &workbench::native_read_failure(body));
                }
                let message = if local_help {
                    "AIRK help request failed"
                } else {
                    "MCP tool failed; see the result above"
                };
                return fail(
                    cx,
                    &ErrorLine::new(ExitClass::Refused, "tool_failed", false, message),
                );
            }
            printed
        }
        ControlResponse::ToolCallFailed { message } => operation_failed(cx, message),
        other => fail(cx, &crate::service::refusal(&other)),
    }
}

fn evidence(cx: &mut Context, selection: Selection, mut command: EvidenceCommand) -> u8 {
    let mut merged = match &mut command {
        EvidenceCommand::Search { input, .. } => Some(("airk_search", std::mem::take(input))),
        EvidenceCommand::Find { input, .. } => Some(("airk_find_code", std::mem::take(input))),
        EvidenceCommand::ReadDocument { input, .. } => {
            Some(("airk_read_document", std::mem::take(input)))
        }
        EvidenceCommand::Related { input, .. } => {
            Some(("airk_related_code", std::mem::take(input)))
        }
        _ => None,
    };
    if let Some((tool, input)) = &mut merged
        && (input.args.is_some() || input.args_file.is_some())
    {
        let arguments =
            match crate::tools::read_arguments(input.args.as_deref(), input.args_file.as_deref()) {
                Ok(arguments) => arguments,
                Err(error) => return usage(cx, &format!("{error:#}")),
            };
        return workbench::scoped_read(
            cx,
            selection,
            tool,
            arguments,
            std::mem::take(&mut input.scope),
        );
    }
    let (tool, arguments) = match crate::evidence::query(command) {
        Ok(query) => query,
        Err(error) => return usage(cx, &format!("{error:#}")),
    };
    let arguments = match serde_json::to_string(&arguments)
        .map_err(anyhow::Error::from)
        .and_then(|text| crate::tools::read_arguments(Some(&text), None))
    {
        Ok(arguments) => arguments,
        Err(error) => return usage(cx, &format!("{error:#}")),
    };
    if let Some((_, input)) = merged {
        workbench::scoped_read(cx, selection, tool, arguments, input.scope)
    } else if selection.catalog_project.is_some() {
        workbench::scoped_read(cx, selection, tool, arguments, Default::default())
    } else {
        call(
            cx,
            &selection,
            tool.into(),
            arguments,
            ReadProjection::Legacy,
        )
    }
}

/// The compact JSON line `airk service health|shutdown` printed.
/// `service rpc` (P0 decision, U6): one raw `ControlMethod`, as `airk service
/// rpc` relayed it: the metadata relay filter, then the service's `Health`
/// and the request fenced to that instance; a `Connection` is never printed.
fn rpc_service(
    cx: &mut Context,
    selection: Selection,
    runtime_dir: Option<PathBuf>,
    request_file: Option<PathBuf>,
    stdin: bool,
) -> u8 {
    let limit = airk_core::service::MAX_FRAME_BYTES as u64;
    let bytes = if stdin {
        bounded(cx.io.stdin, limit)
    } else {
        match request_file.as_deref().map(std::fs::File::open) {
            Some(Ok(mut file)) => bounded(&mut file, limit),
            Some(Err(error)) => Err(crate::registration::failed(&error.to_string())),
            None => Err(crate::registration::failed("request file required")),
        }
    };
    let bytes = match bytes {
        Ok(bytes) => bytes,
        Err(line) => return fail(cx, &line),
    };
    let method: ControlMethod = match serde_json::from_slice(&bytes) {
        Ok(method) => method,
        Err(error) => return fail(cx, &crate::registration::failed(&error.to_string())),
    };
    if matches!(method, ControlMethod::Connect { .. }) {
        return fail(
            cx,
            &crate::registration::failed(
                "metadata RPC cannot expose evidence credentials; use mcp or tools",
            ),
        );
    }
    let failure = |code: &str| ControlResponse::Failure { code: code.into() };
    if let Some(code) = method.metadata_relay_refusal() {
        return print_compact(cx, &failure(code));
    }
    // A raw method can stop the service or register a project, so raw requests
    // keep the full check. `Health` below supplies their instance fence.
    let control = match runtime_dir.or(selection.control) {
        Some(control) => control,
        None => match installed(cx) {
            Ok(verified) => PathBuf::from(&verified.record.locations.state),
            Err(code) => return code,
        },
    };
    let health = match crate::service::request(&control, ControlMethod::Health, VERSION) {
        Ok(ControlResponse::Health { observation }) => observation,
        Ok(ControlResponse::Incompatible { .. }) => {
            return print_compact(cx, &failure("service_protocol_incompatible"));
        }
        Ok(_) | Err(_) => return print_compact(cx, &failure("service_unavailable")),
    };
    if matches!(method, ControlMethod::Health) {
        return print_compact(
            cx,
            &ControlResponse::Health {
                observation: health,
            },
        );
    }
    let response = crate::service::request_fenced(&control, method, VERSION, Some(health.instance))
        .unwrap_or_else(|_| failure("service_request_outcome_unknown"));
    let response = match response {
        ControlResponse::Connection { .. } => failure("console_brokerage_forbidden"),
        response => response,
    };
    print_compact(cx, &response)
}

fn print_compact(cx: &mut Context, response: &ControlResponse) -> u8 {
    match serde_json::to_string(response) {
        Ok(text) => {
            let result = writeln!(cx.io.stdout, "{text}");
            written(cx, result)
        }
        Err(_) => ExitClass::Internal.code(),
    }
}

/// The running service of a command that names its installation's errors:
/// the flag's, else the recorded one. Never starts a service.
fn installed_service(
    cx: &mut Context,
    selection: &Selection,
    runtime_dir: Option<PathBuf>,
) -> Result<ServiceControl, u8> {
    Located::installed(cx, selection, runtime_dir)?
        .observe()
        .map_err(|line| fail(cx, &line))
}

/// `service health` and `service shutdown`, as `airk service health|shutdown
/// --runtime-dir` ran them: `Health` with the pair check (version and
/// protocol; the executable digest joins with the install record, step
/// 3b.1c), then for shutdown a `Shutdown` fenced to the observed instance.
/// `service start`: a verified installation with an exact pair, then the
/// record's `airk` started detached (step 3b.1d), printing the `Health` line.
/// The verified installation with an exact pair, or the exit code that refuses it.
fn installed(cx: &mut Context) -> Result<Box<crate::install::Verified>, u8> {
    let verified = match crate::install::discover() {
        crate::install::Discovery::Verified(verified) => verified,
        crate::install::Discovery::NotFound => return Err(no_installation(cx)),
        crate::install::Discovery::Unverified { code, message } => {
            return Err(unverified_installation(cx, &code, message));
        }
    };
    if !pair_exact(&verified.record) {
        return Err(fail(cx, &other_client()));
    }
    Ok(verified)
}

fn no_installation(cx: &mut Context) -> u8 {
    fail(
        cx,
        &ErrorLine::new(
            ExitClass::ServiceMissing,
            "installation_not_found",
            false,
            "No AIRK installation was found for this user.",
        ),
    )
}

fn unverified_installation(cx: &mut Context, code: &str, message: String) -> u8 {
    // An interrupted replacement leaves files of two versions.
    let pointer = crate::install::pointer_path().ok();
    let message =
        crate::start::with_unfinished_setup(&message, pointer.as_deref(), None).unwrap_or(message);
    fail(
        cx,
        &ErrorLine::new(ExitClass::InstallationUnverified, code, false, &message),
    )
}

fn report_uninstall(cx: &mut Context<'_, '_>, value: &serde_json::Value) -> u8 {
    let receipt = value["receipt"]
        .as_str()
        .expect("uninstall result has receipt path");
    if cfg!(windows) {
        let _ = writeln!(
            cx.io.stderr,
            "AIRK removal continues in the background. Check the result in {receipt}. If the receipt does not appear after removal stops, run the AIRK uninstaller again. For a portable installation, retry the same airk service uninstall command."
        );
    } else {
        let _ = writeln!(
            cx.io.stderr,
            "AIRK removal finished. See {receipt} for the result and any files kept."
        );
    }
    json_line(cx, value)
}

fn start_service(cx: &mut Context, selection: Selection, runtime_dir: Option<PathBuf>) -> u8 {
    let verified = match installed(cx) {
        Ok(verified) => verified,
        Err(code) => return code,
    };
    let control = runtime_dir
        .or(selection.control)
        .unwrap_or_else(|| PathBuf::from(&verified.record.locations.state));
    let folders = crate::start::StartFolders::observe(&verified.record.locations, &control);
    match crate::start::start(&verified.airk, &control, VERSION) {
        Ok(started) => {
            folders.report(started.started, cx.io.stderr);
            print_compact(cx, &started.health)
        }
        Err(line) => fail(cx, &line),
    }
}

/// `service stop` and `service restart` (U85; step 3b.1e-3). Stop prints the
/// accepted lifecycle record once the process exited; restart then starts the
/// installed service and prints its new `Health`.
fn lifecycle_service(
    cx: &mut Context,
    selection: Selection,
    runtime_dir: Option<PathBuf>,
    action: airk_core::service_lifecycle::LifecycleAction,
) -> u8 {
    use airk_core::service_lifecycle::LifecycleAction;
    let explicit = runtime_dir.or(selection.control);
    let verified = if action == LifecycleAction::Restart || explicit.is_none() {
        match installed(cx) {
            Ok(verified) => Some(verified),
            Err(code) => return code,
        }
    } else {
        None
    };
    let control = match (explicit, &verified) {
        (Some(control), _) => control,
        (None, Some(verified)) => PathBuf::from(&verified.record.locations.state),
        (None, None) => unreachable!("an installation was required above"),
    };
    let stopped = match crate::lifecycle::stop(&control, VERSION, action) {
        Ok(stopped) => stopped,
        Err(line) => return fail_with_outcome_check(cx, line, Some(LIFECYCLE_CHECK)),
    };
    let Some(verified) = verified.filter(|_| action == LifecycleAction::Restart) else {
        return print_compact(cx, &stopped.accepted);
    };
    let folders = crate::start::StartFolders::observe(&verified.record.locations, &control);
    match crate::start::start(&verified.airk, &control, VERSION) {
        Ok(started) => {
            folders.report(started.started, cx.io.stderr);
            print_restart_health(cx, &started.health, stopped.instance)
        }
        Err(line) => fail_with_outcome_check(cx, line, Some(LIFECYCLE_CHECK)),
    }
}

fn print_restart_health(
    cx: &mut Context,
    health: &ControlResponse,
    stopped: airk_core::identity::Incarnation,
) -> u8 {
    if matches!(health, ControlResponse::Health { observation } if observation.instance != stopped)
    {
        return print_compact(cx, health);
    }
    fail_with_outcome_check(
        cx,
        ErrorLine::new(
            ExitClass::OutcomeUnknown,
            "lifecycle_predecessor_is_still_active",
            false,
            "The restarted service reports the stopped instance.",
        ),
        Some(LIFECYCLE_CHECK),
    )
}

/// `service logs` (U86/U88/U89; step 3b.1f-2), printing what `airk service
/// logs` printed: recent pages from the running service (`Logs`), otherwise and
/// for `--all`/`--raw` the local files through the shared parser.
fn logs_service(cx: &mut Context, selection: Selection, options: LogOptions) -> u8 {
    // U89: an installation's rings are in its record's `locations.logs`; an
    // explicit control folder that is not the installation's state keeps
    // them beside itself.
    let (control, installation) = match options.runtime_dir.clone().or(selection.control) {
        Some(control) => match crate::install::discover() {
            crate::install::Discovery::Verified(verified) => {
                (control, Some(verified.record.locations))
            }
            _ => (control, None),
        },
        None => match installed(cx) {
            Ok(verified) => (
                PathBuf::from(&verified.record.locations.state),
                Some(verified.record.locations),
            ),
            Err(code) => return code,
        },
    };
    if let Some(project) = options.project_binding {
        if cx.io.window.is_some() || options.format != "json" {
            return usage(
                cx,
                "project diagnostics require the one-shot owner command and JSON format",
            );
        }
        let request = airk_core::service_logs::ScopedLogRequest {
            project,
            limit: options.limit,
        };
        return match crate::service::request(
            &control,
            ControlMethod::ScopedLogs { request },
            VERSION,
        ) {
            Ok(ControlResponse::ScopedLogs { page }) => json_line(cx, &page),
            Ok(response) => fail(cx, &crate::service::refusal(&response)),
            Err(error) => fail(cx, &error),
        };
    }
    let rings = match crate::logs::locate(&control, installation.as_ref()) {
        Ok(rings) => rings,
        Err(error) => {
            return fail(
                cx,
                &ErrorLine::new(
                    ExitClass::Refused,
                    "diagnostic_logs_unavailable",
                    false,
                    &format!("{error:#}"),
                ),
            );
        }
    };
    match read_logs(cx, &control, &rings, options) {
        Ok(code) => code,
        Err(error) => fail(
            cx,
            &ErrorLine::new(
                ExitClass::Refused,
                "diagnostic_logs_unavailable",
                false,
                &format!("{error:#}"),
            ),
        ),
    }
}

/// `service logs` arguments.
struct LogOptions {
    runtime_dir: Option<PathBuf>,
    limit: usize,
    project_binding: Option<ProjectBinding>,
    all: bool,
    raw: bool,
    output_file: Option<PathBuf>,
    format: String,
}

/// A new file written through a temporary sibling and never replacing one.
fn capture(
    path: &Path,
    write: impl FnOnce(&mut std::fs::File) -> anyhow::Result<()>,
) -> anyhow::Result<u64> {
    use anyhow::Context as _;
    let mut file = tempfile::NamedTempFile::new_in(
        path.parent().context("diagnostic output parent missing")?,
    )?;
    write(file.as_file_mut())?;
    file.as_file().sync_all()?;
    let written = file.as_file().metadata()?.len();
    file.persist_noclobber(path)?;
    Ok(written)
}

fn read_logs(
    cx: &mut Context,
    control: &Path,
    rings: &Path,
    options: LogOptions,
) -> anyhow::Result<u8> {
    if options.raw {
        if let Some(path) = &options.output_file {
            let mut captured = 0;
            capture(path, |file| {
                captured = crate::logs::export_raw_to(control, rings, file)?;
                Ok(())
            })?;
            let line = serde_json::json!({"written_bytes": captured}).to_string();
            let result = writeln!(cx.io.stdout, "{line}");
            return Ok(written(cx, result));
        }
        let mut bytes = Vec::new();
        crate::logs::export_raw_to(control, rings, &mut bytes)?;
        let result = cx.io.stdout.write_all(&bytes);
        return Ok(written(cx, result));
    }
    if options.all && options.format != "json" {
        return Ok(usage(cx, "full log export requires JSON format"));
    }
    if options.output_file.is_some() && !(options.all && options.format == "json") {
        return Ok(usage(
            cx,
            "file capture requires --raw or --all --format json",
        ));
    }
    let page = if options.all {
        crate::logs::export(control, rings)?
    } else {
        match crate::service::request(
            control,
            ControlMethod::Logs {
                limit: options.limit,
            },
            VERSION,
        ) {
            Ok(ControlResponse::Logs { page }) => page,
            Err(line) if line.class == ExitClass::ServiceMissing => {
                crate::logs::recent(control, rings, options.limit)?
            }
            Ok(other) => return Ok(fail(cx, &crate::service::refusal(&other))),
            Err(line) => return Ok(fail(cx, &line)),
        }
    };
    if let Some(path) = &options.output_file {
        let captured = capture(path, |file| Ok(serde_json::to_writer(file, &page)?))?;
        let line = serde_json::json!({"written_bytes": captured}).to_string();
        let result = writeln!(cx.io.stdout, "{line}");
        return Ok(written(cx, result));
    }
    let text = if options.format == "text" {
        airk_core::service_logs::render(&page)?
    } else {
        serde_json::to_string(&page)?
    };
    let result = writeln!(cx.io.stdout, "{text}");
    Ok(written(cx, result))
}

/// The service part of the status document for `control`.
fn service_state(control: Option<&Path>) -> Result<crate::contract::ServiceState, ErrorLine> {
    service_state_for(control, None)
}

fn service_state_for(
    control: Option<&Path>,
    portable_image: Option<airk_core::identity::Sha256Digest>,
) -> Result<crate::contract::ServiceState, ErrorLine> {
    use crate::contract::ServiceState;
    let Some(control) = control else {
        return Ok(ServiceState::Unknown);
    };
    let health = if portable_image.is_some() {
        crate::service::request_runtime()?
            .block_on(airk_ipc::control::observe_health(control, VERSION, None))
            .map_err(crate::service::request_error)
    } else {
        crate::service::request(control, ControlMethod::Health, VERSION)
    };
    let instance = match health {
        Ok(ControlResponse::Health { observation }) => {
            if portable_image
                .is_some_and(|digest| digest.to_string() != observation.executable_sha256)
            {
                return Ok(ServiceState::Incompatible {
                    code: crate::portable::SERVICE_CONFLICT.into(),
                });
            }
            let instance = observation.instance;
            (
                instance,
                serde_json::to_value(&observation).unwrap_or_default(),
            )
        }
        Ok(other) => {
            return Ok(ServiceState::Incompatible {
                code: crate::service::refusal(&other).code,
            });
        }
        Err(line) if line.class == ExitClass::ServiceMissing => {
            return Ok(ServiceState::NotRunning);
        }
        Err(line) if line.class == ExitClass::IncompatiblePair => {
            return Ok(ServiceState::Incompatible { code: line.code });
        }
        Err(line) => return Err(line),
    };
    let (instance, health) = instance;
    match crate::service::request_fenced(
        control,
        ControlMethod::LifecycleStatus,
        VERSION,
        Some(instance),
    )? {
        ControlResponse::LifecycleStatus {
            explicitly_stopped,
            pending,
        } => Ok(ServiceState::Running {
            health,
            explicitly_stopped,
            pending_lifecycle: pending.and_then(|record| serde_json::to_value(record).ok()),
        }),
        other => Err(crate::service::refusal(&other)),
    }
}

/// `service status` (U87; step 3b.1f-3): one report, exit 0 unless the
/// service could not be asked.
fn status_service(cx: &mut Context, selection: Selection, runtime_dir: Option<PathBuf>) -> u8 {
    use crate::contract::{STATUS_SCHEMA, ServiceStatus};
    let discovery = crate::install::discover();
    let (installation, _) = installation_of(&discovery);
    let control = runtime_dir.or(selection.control).or(match &discovery {
        crate::install::Discovery::Verified(verified) => {
            Some(PathBuf::from(&verified.record.locations.state))
        }
        _ => None,
    });
    let service = match service_state(control.as_deref()) {
        Ok(service) => service,
        Err(line) => return fail(cx, &line),
    };
    write_service_status(
        cx,
        &ServiceStatus {
            schema: STATUS_SCHEMA.into(),
            installation,
            service,
        },
    )
}

fn doctor(
    cx: &mut Context,
    selection: Selection,
    index: Option<String>,
    portable: Option<&airk_ipc::portable::Package>,
) -> u8 {
    use crate::contract::{STATUS_SCHEMA, ServiceState, ServiceStatus};
    let (installation, control) = if let Some(package) = portable {
        let control = match crate::portable::existing_control(package) {
            Ok(control) => control,
            Err(error) => return fail(cx, &error),
        };
        if cx.output == Output::Text {
            let result = writeln!(
                cx.io.stdout,
                "Portable AIRK {VERSION}: {}\nPortable storage: {}",
                package.program().display(),
                package
                    .control()
                    .parent()
                    .expect("package control has a storage root")
                    .display()
            );
            let code = written(cx, result);
            if code != 0 {
                return code;
            }
        }
        (
            Installation {
                state: InstallationState::NotFound,
                airk_version: Some(VERSION.into()),
                pair: Some(crate::contract::PairState::Exact),
                install_id: None,
            },
            control,
        )
    } else if let Some(explicit) = selection.control.clone() {
        (
            Installation {
                state: InstallationState::Unverified,
                airk_version: None,
                pair: None,
                install_id: None,
            },
            Some(explicit),
        )
    } else {
        let discovery = crate::install::discover();
        let (installation, _) = installation_of(&discovery);
        let control = match discovery {
            crate::install::Discovery::Verified(verified) => {
                if cx.output == Output::Text {
                    let result = crate::install::write_shortcut(&verified, cx.io.stdout);
                    let code = written(cx, result);
                    if code != 0 {
                        return code;
                    }
                }
                Some(PathBuf::from(&verified.record.locations.state))
            }
            _ => None,
        };
        (installation, control)
    };
    let service = if portable.is_some() && control.is_none() {
        ServiceState::NotRunning
    } else {
        match service_state_for(
            control.as_deref(),
            portable.map(airk_ipc::portable::Package::service_digest),
        ) {
            Ok(service) => service,
            Err(line) => return fail(cx, &line),
        }
    };
    let status = ServiceStatus {
        schema: STATUS_SCHEMA.into(),
        installation,
        service,
    };
    if cx.output == Output::Text {
        if let Some(control) = &control {
            let result = writeln!(cx.io.stdout, "Service runtime: {}", control.display());
            let code = written(cx, result);
            if code != ExitClass::Success.code() {
                return code;
            }
        }
        let code = write_service_status(cx, &status);
        if code != ExitClass::Success.code() {
            return code;
        }
    }
    let Some(index) = index else {
        return match cx.output {
            Output::Json => write_service_status(cx, &status),
            Output::Text => {
                let result = writeln!(
                    cx.io.stdout,
                    "Index status unavailable. Select an index with --index."
                );
                written(cx, result)
            }
        };
    };
    let health = match &status.service {
        ServiceState::Running { health, .. } => health,
        ServiceState::Incompatible { code } => {
            return fail(
                cx,
                &ErrorLine::new(
                    ExitClass::IncompatiblePair,
                    code,
                    false,
                    "Index status unavailable for an incompatible service.",
                ),
            );
        }
        ServiceState::Unknown | ServiceState::NotRunning => {
            return fail(
                cx,
                &ErrorLine::new(
                    ExitClass::ServiceMissing,
                    "service_unavailable",
                    false,
                    "Index status unavailable for the selected service.",
                ),
            );
        }
    };
    // The index reads go to the instance the status above describes.
    let observed = health["instance"]
        .as_str()
        .and_then(|instance| instance.parse().ok());
    let Some((control, instance)) = control.zip(observed) else {
        return fail(cx, &scope_selection::catalog_scope_error());
    };
    let scope = crate::evidence::ReadScope {
        indexes: vec![index],
        ..Default::default()
    };
    let control = ServiceControl::observed(control, instance);
    let resolved = match scope_selection::catalog_on(cx, control, &selection, &scope) {
        Ok(resolved) => resolved,
        Err(error) => return fail(cx, &error),
    };
    if let Some(owner_selection) = doctor_owner_status_selection(&selection, &resolved.grant) {
        return call_resolved_at(
            cx,
            resolved.control,
            owner_selection,
            "airk_status".into(),
            Map::new(),
            ReadProjection::Workbench,
            Some(resolved.instance),
        );
    }
    scope_selection::catalog_read(
        cx,
        resolved,
        "airk_status",
        Map::new(),
        ReadProjection::Workbench,
    )
}

fn doctor_owner_status_selection(
    selection: &Selection,
    grant: &airk_core::service::WindowScopeSelection,
) -> Option<ToolSelection> {
    // A Window read requires project membership. An explicit whole-index
    // diagnostic without a project constraint uses the local owner route.
    if selection.explicit_registration()
        || selection.root_explicit
        || selection.catalog_project.is_some()
        || !grant.project_ids.is_empty()
    {
        return None;
    }
    let [index] = grant.index_ids.as_slice() else {
        return None;
    };
    Some(ToolSelection::Open {
        index_ids: vec![index.to_string()],
        index_set_ids: Vec::new(),
        workspace: None,
    })
}

fn write_service_status(cx: &mut Context, status: &crate::contract::ServiceStatus) -> u8 {
    use crate::contract::ServiceState;
    let result = match cx.output {
        Output::Json => match serde_json::to_string(status) {
            Ok(text) => writeln!(cx.io.stdout, "{text}"),
            Err(_) => return ExitClass::Internal.code(),
        },
        Output::Text => {
            let installation = match status.installation.state {
                InstallationState::Complete => "complete",
                InstallationState::Incomplete => "incomplete",
                InstallationState::NotFound => "not found",
                InstallationState::Unverified => "unverified",
            };
            let service = match &status.service {
                ServiceState::Unknown => {
                    "unknown (no control directory; pass --runtime-dir)".to_owned()
                }
                ServiceState::NotRunning => "not running".to_owned(),
                ServiceState::Incompatible { code } => format!("incompatible ({code})"),
                ServiceState::Running {
                    health,
                    explicitly_stopped,
                    pending_lifecycle,
                } => format!(
                    "running (instance {}, version {})\nsaved stop: {}\npending lifecycle: {}",
                    health["instance"].as_str().unwrap_or_default(),
                    health["version"].as_str().unwrap_or_default(),
                    if *explicitly_stopped { "yes" } else { "no" },
                    match pending_lifecycle {
                        Some(record) => format!(
                            "{} {}",
                            record["request"]["action"].as_str().unwrap_or_default(),
                            record["phase"].as_str().unwrap_or_default()
                        ),
                        None => "none".to_owned(),
                    }
                ),
            };
            let previous = match &status.service {
                ServiceState::Running { health, .. } => {
                    serde_json::from_value::<airk_core::service_logs::PreviousServiceExit>(
                        health["previous_exit"].clone(),
                    )
                    .ok()
                }
                _ => None,
            };
            writeln!(
                cx.io.stdout,
                "installation: {installation}\nservice: {service}"
            )
            .and_then(|()| {
                if let Some(previous) = previous {
                    writeln!(cx.io.stdout, "{previous}")?;
                }
                Ok(())
            })
        }
    };
    written(cx, result)
}

/// `service record-error` (M14; U75; step 3b.2), printing `{"recorded":true}`
/// as `airk service record-error` did.
fn record_error_service(
    cx: &mut Context,
    selection: Selection,
    runtime_dir: Option<PathBuf>,
    operation: String,
) -> u8 {
    let input = match crate::record::bounded(&mut cx.io.stdin) {
        Ok(input) => input,
        Err(line) => return fail(cx, &line),
    };
    let explicit = runtime_dir.or(selection.control);
    let mut verified = None;
    let control = match explicit {
        Some(control) => control,
        None => match installed(cx) {
            Ok(installation) => {
                let state = PathBuf::from(&installation.record.locations.state);
                verified = Some(installation);
                state
            }
            Err(code) => return code,
        },
    };
    match crate::record::by_service(&control, &operation, &input, VERSION) {
        Ok(crate::record::Recorded::ByService) => {}
        Ok(crate::record::Recorded::ServiceDown) => {
            let verified = match verified {
                Some(verified) => verified,
                None => match installed(cx) {
                    Ok(verified) => verified,
                    Err(code) => return code,
                },
            };
            if let Err(line) = crate::record::by_role(&verified.airk, &control, &operation, &input)
            {
                return fail(cx, &line);
            }
        }
        Err(line) => return fail(cx, &line),
    }
    let result = writeln!(cx.io.stdout, "{}", serde_json::json!({"recorded": true}));
    written(cx, result)
}

fn service(cx: &mut Context, mut selection: Selection, action: ServiceCommand) -> u8 {
    let (runtime_dir, shutdown) = match action {
        action @ (ServiceCommand::Register { .. }
        | ServiceCommand::PrepareRegistration
        | ServiceCommand::PrepareConfiguration { .. }
        | ServiceCommand::PrepareStorage { .. }) => {
            return registration_command(cx, selection, action);
        }
        ServiceCommand::Requests {
            runtime_dir,
            action,
        } => {
            return requests(cx, selection, runtime_dir, action);
        }
        ServiceCommand::Inventory { runtime_dir } => {
            return storage::inventory(cx, &selection, runtime_dir);
        }
        ServiceCommand::PurgePlan { kind, runtime_dir } => {
            return storage::purge_plan(cx, &selection, runtime_dir, &kind);
        }
        ServiceCommand::Purge {
            kind,
            plan_digest,
            confirm,
            runtime_dir,
        } => {
            return storage::purge(
                cx,
                &selection,
                runtime_dir,
                &kind,
                &plan_digest,
                confirm.as_deref(),
            );
        }
        ServiceCommand::Login {
            action,
            runtime_dir,
        } => {
            return storage::login(cx, &selection, runtime_dir, &action);
        }
        ServiceCommand::RecordError {
            runtime_dir,
            operation,
        } => {
            return record_error_service(cx, selection, runtime_dir, operation);
        }
        ServiceCommand::Rpc {
            runtime_dir,
            request_file,
            stdin,
        } => {
            return rpc_service(cx, selection, runtime_dir, request_file, stdin);
        }
        ServiceCommand::AbandonLifecycle {
            runtime_dir,
            request_id,
        } => {
            let control = match runtime_dir.or(selection.control.clone()) {
                Some(control) => control,
                None => match installed(cx) {
                    Ok(verified) => PathBuf::from(&verified.record.locations.state),
                    Err(code) => return code,
                },
            };
            return match crate::service::request(
                &control,
                ControlMethod::AbandonLifecycle { id: request_id },
                VERSION,
            ) {
                // `airk runtime abandon-lifecycle` printed this shape.
                Ok(ControlResponse::LifecycleAbandoned { record }) => json_line(
                    cx,
                    &serde_json::json!({"status": "lifecycle", "record": record}),
                ),
                Ok(other) => fail(cx, &crate::service::refusal(&other)),
                Err(line) => fail(cx, &line),
            };
        }
        ServiceCommand::Status { runtime_dir } => {
            return status_service(cx, selection, runtime_dir);
        }
        ServiceCommand::SetupReceipt => {
            let installation = match installed(cx) {
                Ok(installation) => installation,
                Err(code) => return code,
            };
            return match crate::setup_receipt::observe(&installation) {
                Ok(observation) => json_line(cx, &observation),
                Err(error) => fail(cx, &error),
            };
        }
        ServiceCommand::Logs {
            runtime_dir,
            limit,
            project_binding,
            all,
            raw,
            output_file,
            format,
        } => {
            return logs_service(
                cx,
                selection,
                LogOptions {
                    runtime_dir,
                    limit,
                    project_binding,
                    all,
                    raw,
                    output_file,
                    format,
                },
            );
        }
        ServiceCommand::Start { runtime_dir } => {
            return start_service(cx, selection, runtime_dir);
        }
        ServiceCommand::Uninstall { yes, purge_indexes } => {
            use airk_core::install_record::{IndexDeletion, Installer};
            if !yes {
                return usage(cx, "service uninstall requires --yes to confirm removal");
            }
            match crate::uninstall::resume_started(purge_indexes) {
                Ok(Some(value)) => return report_uninstall(cx, &value),
                Ok(None) => {}
                Err(line) => return fail(cx, &line),
            }
            let verified = match installed(cx) {
                Ok(verified) => verified,
                Err(code) => return code,
            };
            let deletion = if purge_indexes {
                IndexDeletion::Purge
            } else if verified.record.installed_by.installer == Installer::Portable
                || cfg!(windows) && verified.record.installed_by.installer == Installer::Inno
            {
                IndexDeletion::Keep
            } else {
                return usage(
                    cx,
                    "installer-managed removal requires --yes --purge-indexes",
                );
            };
            return match crate::uninstall::launch(&verified, deletion) {
                Ok(value) => report_uninstall(cx, &value),
                Err(line) => fail(cx, &line),
            };
        }
        ServiceCommand::Stop { runtime_dir } => {
            return lifecycle_service(
                cx,
                selection,
                runtime_dir,
                airk_core::service_lifecycle::LifecycleAction::Stop,
            );
        }
        ServiceCommand::Restart { runtime_dir } => {
            return lifecycle_service(
                cx,
                selection,
                runtime_dir,
                airk_core::service_lifecycle::LifecycleAction::Restart,
            );
        }
        ServiceCommand::Health { runtime_dir } => (runtime_dir, false),
        ServiceCommand::Shutdown { runtime_dir } => (runtime_dir, true),
    };
    if runtime_dir.is_some() {
        selection.control = runtime_dir;
    }
    // A stop keeps the full check; only `health` is an ordinary read.
    let control = if shutdown {
        verified_control(cx, &selection).map(ServiceControl::explicit)
    } else {
        window_control(cx, &selection)
    };
    let control = match control {
        Ok(control) => control,
        Err(code) => return code,
    };
    let health = match crate::service::request(&control, ControlMethod::Health, VERSION) {
        Ok(response @ ControlResponse::Health { .. }) => response,
        Ok(other) => return fail(cx, &crate::service::refusal(&other)),
        Err(line) => return fail(cx, &line),
    };
    let ControlResponse::Health { observation } = &health else {
        unreachable!("matched above")
    };
    if !shutdown {
        return print_compact(cx, &health);
    }
    control_reply(
        cx,
        crate::service::request_fenced(
            &control,
            ControlMethod::Shutdown,
            VERSION,
            Some(observation.instance),
        ),
        Some(LIFECYCLE_CHECK),
    )
}

/// Open only through the selected control endpoint. An unavailable endpoint
/// must fail here without discovery or automatic service admission.
fn open_at(
    cx: &mut Context,
    control: &Path,
    project: Option<airk_core::index_catalog::QueryProjectId>,
    path: Option<String>,
    page: AdminPage,
) -> u8 {
    let opened = if let Some(path) = path {
        if project.is_some() {
            return usage(cx, "--path cannot be combined with --project.");
        }
        crate::admin::endpoint(control, VERSION)
            .and_then(|endpoint| crate::admin::open_path(control, &endpoint, &path))
            .map(|()| None)
    } else {
        crate::admin::open(
            control,
            VERSION,
            project,
            page.page.as_deref(),
            page.for_folder.as_deref(),
            page.show_index.as_deref(),
        )
    };
    match opened {
        Ok(Some(address)) if matches!(cx.output, Output::Text) => {
            let result = writeln!(cx.io.stdout, "Opened:\n{address}");
            written(cx, result)
        }
        Ok(_) => 0,
        Err(error) => fail(cx, &error),
    }
}

fn dispatch(cx: &mut Context, command: Command, selection: Selection) -> u8 {
    match command {
        Command::Open { path, page } => {
            let root = match verified_control(cx, &selection) {
                Ok(root) => root,
                Err(code) => return code,
            };
            open_at(cx, &root, selection.catalog_project, path, page)
        }
        Command::Rotate => {
            let root = match verified_control(cx, &selection) {
                Ok(root) => root,
                Err(code) => return code,
            };
            match crate::admin::rotate(&root, VERSION) {
                Ok(()) => 0,
                Err(error) => fail(cx, &error),
            }
        }
        Command::Feedback => feedback::run(cx),
        Command::Case { action } => case::run(cx, selection, action),
        Command::Workbench { launch, action, .. } => {
            workbench::enter(cx, selection, launch, action)
        }
        Command::Version => version(cx),
        Command::Doctor { index } => doctor(cx, selection, index, None),
        Command::Folder { action } => library::run_folder(cx, selection, action),
        Command::Service { action } => service(cx, selection, action),
        Command::Init => init(cx, selection),
        Command::Session { label, owner_watch } => {
            let mut options = session::Options::new(VERSION, own_digest().unwrap_or_default());
            options.control_root = selection.control.clone();
            options.capabilities = CAPABILITIES.iter().map(|&name| name.into()).collect();
            if let Some(label) = label {
                options.label = label;
            }
            options.owner_watch = owner_watch;
            options.full_responses = cx.io.full_responses;
            session::serve(options)
        }
        Command::Hook { .. } => 0,
        Command::Agents { action } => agents_command(cx, selection, action),
        Command::Scope { action } => scope_command(cx, selection, action),
        Command::Admin { action } => admin_command(cx, selection, action),
        Command::Settings { action } => workbench::settings::run(cx, selection, action),
        Command::Records { action } => workbench::records(cx, selection, action),
        Command::General(action) => workbench::general(cx, selection, *action),
        Command::Configure { file, stdin: _ } => configure_command(cx, selection, file),
        Command::Usage { action } => usage_command(cx, selection, action),
        Command::Index {
            action: Some(action),
            ..
        } => workbench::index(cx, selection, action),
        Command::Index {
            full: true,
            action: None,
        } => usage(
            cx,
            "In AIRK Management, open the index in Indexes and sources. If the index shows Rebuild required, select Review rebuild. Otherwise, run `airk index` for a normal update.",
        ),
        Command::Index {
            full: false,
            action: None,
        } => job(cx, selection, airk_core::service::JobKind::Index),
        Command::Inspect => job(cx, selection, airk_core::service::JobKind::Inspect),
        Command::Progress => {
            project_control(cx, selection, |project| ControlMethod::Progress { project })
        }
        Command::Jobs { action } => jobs_command(cx, selection, action),
        Command::Projects { runtime_dir } => projects(cx, selection, runtime_dir),
        Command::Folders {
            path,
            hidden,
            after,
            runtime_dir,
        } => storage::folders(cx, &selection, runtime_dir, path, hidden, after),
        Command::Library { action } => library::run(cx, selection, action),
        Command::Tools {
            action:
                ToolsCommand::Call {
                    tool,
                    args,
                    args_file,
                    indexes,
                    sets,
                    workspace,
                    require_window_scope,
                    require_window_grant,
                },
        } => match crate::tools::read_arguments(args.as_deref(), args_file.as_deref()) {
            Ok(arguments) if let Some(expected) = require_window_scope.as_deref() => {
                workbench::required_window_read(cx, &selection, tool, arguments, expected)
            }
            Ok(arguments) if let Some(expected) = require_window_grant => {
                workbench::required_window_grant(cx, &selection, tool, arguments, expected)
            }
            // `list_scopes` reads no project: it always takes the open path.
            Ok(arguments)
                if indexes.is_empty()
                    && sets.is_empty()
                    && workspace.is_none()
                    && tool != airk_core::agent_scope::LIST_SCOPES =>
            {
                call(cx, &selection, tool, arguments, ReadProjection::Legacy)
            }
            Ok(arguments) => {
                let open = ToolSelection::Open {
                    index_ids: indexes,
                    index_set_ids: sets,
                    workspace,
                };
                open_call(
                    cx,
                    &selection,
                    tool,
                    arguments,
                    open,
                    ReadProjection::Legacy,
                )
            }
            Err(error) => usage(cx, &format!("{error:#}")),
        },
        Command::Tools {
            action: ToolsCommand::Shell,
        } => shell::run(cx, &selection),
        Command::Tools { action } => catalog(cx, &selection, action),
        Command::Evidence(command) => evidence(cx, selection, *command),
    }
}

/// The output mode, read before parsing so an argument error can honor it.
fn requested_output(arguments: &[OsString]) -> Output {
    let mut iterator = arguments.iter().filter_map(|argument| argument.to_str());
    while let Some(argument) = iterator.next() {
        if argument == "--" {
            break;
        }
        if argument == "--output" {
            if iterator.next() == Some("json") {
                return Output::Json;
            }
        } else if argument == "--output=json" {
            return Output::Json;
        }
    }
    Output::Text
}

/// Run one `airk` command line (the program name first) and return its
/// I2 exit code.
/// Every visible command's long help keyed by its path (`""` is the root):
/// the catalog the service embeds for `airk_help command=…` (contracts C11a).
pub fn help_catalog() -> std::collections::BTreeMap<String, String> {
    fn visit(
        mut command: clap::Command,
        name: String,
        catalog: &mut std::collections::BTreeMap<String, String>,
    ) {
        command = command
            .color(clap::ColorChoice::Never)
            .term_width(100)
            .bin_name(if name.is_empty() {
                CLI_NAME.into()
            } else {
                format!("{CLI_NAME} {name}")
            });
        catalog.insert(name.clone(), command.render_long_help().to_string());
        for child in command
            .get_subcommands()
            .filter(|child| !child.is_hide_set())
        {
            let path = if name.is_empty() {
                child.get_name().into()
            } else {
                format!("{name} {}", child.get_name())
            };
            visit(child.clone(), path, catalog);
        }
    }
    let mut root = Cli::command();
    root.build();
    let mut catalog = std::collections::BTreeMap::new();
    visit(root, String::new(), &mut catalog);
    catalog
}

/// Report a process bootstrap failure without constructing the command parser.
/// The binary uses this when the OS cannot create its command thread.
pub fn startup_failure(arguments: &[OsString], stderr: &mut dyn Write, message: &str) -> u8 {
    let mut io = Io {
        read_attempt: None,
        stdin: &mut std::io::empty(),
        stdout: &mut std::io::sink(),
        stderr,
        full_responses: false,
        window: None,
    };
    let mut cx = Context {
        output: requested_output(arguments.get(1..).unwrap_or_default()),
        io: &mut io,
    };
    fail(
        &mut cx,
        &ErrorLine::new(ExitClass::Internal, "internal", false, message),
    )
}

pub fn run(arguments: Vec<OsString>, io: &mut Io) -> u8 {
    run_command_line(arguments, io, true)
}

fn run_command_line(mut arguments: Vec<OsString>, io: &mut Io, native_owner: bool) -> u8 {
    let portable = arguments
        .get(1)
        .is_some_and(|arg| arg == "--portable-launch");
    if portable {
        arguments.remove(1);
    }
    let output = requested_output(arguments.get(1..).unwrap_or_default());
    let mut cx = Context { output, io };
    if portable && matches!(arguments.get(1..), Some([])) {
        let result = writeln!(cx.io.stdout, "Usage: rk <open|doctor|service stop>");
        return written(&mut cx, result);
    }
    let parsed = Cli::command()
        .try_get_matches_from(&arguments)
        .and_then(|mut matches| {
            let explicit =
                |name| matches.value_source(name) == Some(clap::parser::ValueSource::CommandLine);
            let (root_explicit, collection_explicit) = (explicit("root"), explicit("collection"));
            Cli::from_arg_matches_mut(&mut matches)
                .map(|cli| (cli, root_explicit, collection_explicit))
        });
    let (cli, root_explicit, collection_explicit) = match parsed {
        Ok(parsed) => parsed,
        Err(error) => {
            use clap::error::{ContextKind, ContextValue, ErrorKind};
            return match error.kind() {
                ErrorKind::DisplayHelp | ErrorKind::DisplayVersion => {
                    let result = write!(cx.io.stdout, "{}", error.render());
                    written(&mut cx, result)
                }
                ErrorKind::InvalidSubcommand => not_yet_served(&mut cx),
                ErrorKind::MissingSubcommand
                | ErrorKind::DisplayHelpOnMissingArgumentOrSubcommand => {
                    usage(&mut cx, "a command is required; run `airk version`")
                }
                _ => {
                    let rendered = error.render().to_string();
                    let mut message = rendered
                        .lines()
                        .next()
                        .unwrap_or("invalid arguments")
                        .trim_start_matches("error: ")
                        .to_owned();
                    if let Some(ContextValue::Strings(values)) = error.get(ContextKind::ValidValue)
                        && !values.is_empty()
                    {
                        message.push_str("\nChoose one of: ");
                        message.push_str(&values.join(", "));
                    }
                    usage(&mut cx, &message)
                }
            };
        }
    };
    cx.output = if cli.output == "json" {
        Output::Json
    } else {
        Output::Text
    };
    if portable {
        if !native_owner {
            return not_yet_served(&mut cx);
        }
        if root_explicit || collection_explicit {
            return usage(
                &mut cx,
                "The package launcher selects its own runtime and storage.",
            );
        }
        return run_portable(&mut cx, cli);
    }
    #[cfg(all(windows, debug_assertions, feature = "test-i4-fixture"))]
    let cli = match portable_fixture::admit(cli, native_owner) {
        Ok(cli) => cli,
        Err(error) => {
            return fail(
                &mut cx,
                &ErrorLine::new(
                    ExitClass::Refused,
                    "portable_fixture_refused",
                    false,
                    &format!("{error:#}"),
                ),
            );
        }
    };
    let selection = Selection {
        control: cli.service_runtime_dir,
        project: cli.service_project,
        catalog_project: cli.project,
        root: cli.root,
        root_explicit,
        data_dir: cli.data_dir,
        collection: cli.collection,
        collection_explicit,
        service: CommandService::default(),
    };
    if !native_owner && matches!(&cli.command, Command::Open { .. } | Command::Rotate) {
        return not_yet_served(&mut cx);
    }
    if !native_owner && matches!(&cli.command, Command::Feedback) {
        return feedback::interactive_required(&mut cx);
    }
    let requires_owner = match &cli.command {
        Command::Workbench { action, .. } => action
            .as_ref()
            .is_none_or(crate::workbench::Command::needs_native_owner),
        Command::General(action) => matches!(
            action.as_ref(),
            crate::workbench::GeneralCommand::Project { .. }
        ),
        Command::Case { .. }
        | Command::Agents {
            action: AgentsCommand::Skills(_),
        } => true,
        Command::Settings { action } => matches!(
            action,
            crate::workbench::SettingsCommand::Apply
                | crate::workbench::SettingsCommand::Permission { .. }
                | crate::workbench::SettingsCommand::ChildLimit { .. }
                | crate::workbench::SettingsCommand::Tool { .. }
        ),
        Command::Records { action } => matches!(
            action,
            crate::workbench::RecordsCommand::Owner
                | crate::workbench::RecordsCommand::Settings {
                    action: crate::workbench::RecordSettingsCommand::Set { .. }
                        | crate::workbench::RecordSettingsCommand::Disclosure { .. },
                }
        ),
        _ => false,
    };
    if !native_owner && requires_owner {
        return fail(
            &mut cx,
            &ErrorLine::new(
                ExitClass::Refused,
                "workbench_owner_unverified",
                false,
                "Workbench requires its private native owner channel.",
            ),
        );
    }
    dispatch(&mut cx, cli.command, selection)
}

fn run_portable(cx: &mut Context, cli: Cli) -> u8 {
    #[cfg(all(windows, debug_assertions, feature = "test-i4-fixture"))]
    if cli.fixture_i4_root.is_some() {
        return usage(
            cx,
            "The package launcher does not select a managed fixture.",
        );
    }
    if cli.service_runtime_dir.is_some()
        || cli.service_project.is_some()
        || cli.project.is_some()
        || cli.data_dir.is_some()
        || matches!(
            &cli.command,
            Command::Service {
                action: ServiceCommand::Stop {
                    runtime_dir: Some(_)
                }
            }
        )
    {
        return usage(
            cx,
            "The package launcher selects its own runtime and storage.",
        );
    }
    if !matches!(
        &cli.command,
        Command::Open { .. }
            | Command::Doctor { .. }
            | Command::Service {
                action: ServiceCommand::Stop { .. }
            }
    ) {
        return usage(
            cx,
            "Use the package launcher with open, doctor or service stop.",
        );
    }
    let package = match crate::portable::extracted() {
        Ok(package) => package,
        Err(line) => return fail(cx, &line),
    };
    let selection = Selection {
        control: Some(package.control()),
        catalog_project: None,
        project: None,
        root: cli.root,
        root_explicit: false,
        data_dir: None,
        collection: cli.collection,
        collection_explicit: false,
        service: CommandService::default(),
    };
    match cli.command {
        Command::Open { path, page } => {
            if let Err(line) = crate::start::start_portable(&package, VERSION) {
                return fail(cx, &line);
            }
            open_at(cx, &package.control(), None, path, page)
        }
        Command::Doctor { index } => doctor(cx, selection, index, Some(&package)),
        Command::Service {
            action: ServiceCommand::Stop { .. },
        } => match crate::lifecycle::stop_portable(&package, VERSION) {
            Ok(stopped) => print_compact(cx, &stopped.accepted),
            Err(line) => fail(cx, &line),
        },
        _ => unreachable!("portable command is checked before package verification"),
    }
}

mod case;
pub(crate) mod feedback;
mod library;
mod online_admission;
#[cfg(all(windows, debug_assertions, feature = "test-i4-fixture"))]
mod portable_fixture;
#[cfg(test)]
mod recorded_tests;
pub mod session;
mod shell;
mod storage;
#[cfg(test)]
mod tests;
#[cfg(test)]
mod ui_pilot_cases;
mod workbench;
