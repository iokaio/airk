// SPDX-License-Identifier: Apache-2.0
//! The `airk` command line: argument parsing, the I1 calls and the I2 output
//! and exit classes. `main` runs it over the process streams; tests run the
//! same code in process with captured streams.
//!
//! Public commands write `airk.cli/1` with `--json`: the five everyday reads
//! and `batch` ([`reads`]), and the management commands ([`manage`]). A
//! command they replaced exits 2 with `command_removed` before parsing. The
//! private interfaces ([`private`], `session`, `hook`, the private agent
//! processes and hook removal) keep their own bare documents and stay out of
//! Help.
use crate::contract::{
    ErrorLine, ExitClass, I2_CONTRACT, I2_CONTRACTS_SUPPORTED, Installation, InstallationState,
    PRODUCT, VERSION_SCHEMA, VersionDocument,
    reply::{CliError, CliFailure, Format},
};
use crate::{install::Recorded, own_digest, service::ServiceControl};
use airk_core::service::{ControlMethod, ControlResponse, ProjectBinding};
use clap::{CommandFactory, FromArgMatches, Parser, Subcommand};
use manage::{JsonOutput, doctor::DoctorCommand, open::OpenCommand, service::ServiceCommand};
use serde_json::Value;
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
    /// Whether this run serves an `airk session` window that holds a scope.
    /// A read there names its scope instead of taking the working directory's.
    pub window_scope: bool,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Output {
    Text,
    Json,
}

/// One run's output mode and streams.
struct Context<'a, 'b> {
    output: Output,
    /// This process is the user's own command, not one an editor session relays.
    native_owner: bool,
    io: &'a mut Io<'b>,
}

#[derive(Parser)]
#[command(
    name = CLI_NAME,
    version,
    about = "AIRK: search, read and manage your indexed folders",
    after_help = "Start with: airk folder add <path> --name <name>, then airk search <query>.\nMore: airk help <command>, airk help --all",
    disable_help_subcommand = true
)]
struct Cli {
    /// Output of the private commands: one bare JSON document, or text.
    #[arg(long, global = true, hide = true, value_parser = ["json", "text"], default_value = "text")]
    output: String,
    /// An explicit service control directory, for tests, containers and portable copies.
    #[arg(long, global = true, hide = true)]
    service_runtime_dir: Option<PathBuf>,
    /// The registered project binding of a private service command.
    #[arg(long, global = true, hide = true)]
    service_project: Option<ProjectBinding>,
    /// The project folder of a private service command.
    #[arg(long, global = true, hide = true, default_value = ".")]
    root: PathBuf,
    /// The project's data folder of a private service command.
    #[arg(long, global = true, hide = true)]
    data_dir: Option<PathBuf>,
    #[arg(long, global = true, hide = true, default_value = "default")]
    collection: String,
    #[cfg(all(windows, debug_assertions, feature = "test-i4-fixture"))]
    #[arg(long, global = true, hide = true)]
    fixture_i4_root: Option<PathBuf>,
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Search code and documents; results carry original locators, revisions and citations.
    Search(Box<reads::SearchCommand>),
    /// Read a bounded original passage of an indexed document, or reopen a citation.
    Read(Box<reads::ReadCommand>),
    /// Map what a change to a target touches: edit sites, requirements, tests and consumers.
    Map(Box<reads::MapCommand>),
    /// Summarize a project: stack, components, dependencies, tests, guidance, requirements and gaps, with citations.
    Overview(Box<reads::OverviewCommand>),
    /// Recheck a citation's scope, revision and saved source bytes.
    Verify(Box<reads::VerifyCommand>),
    /// Run read requests from newline-delimited JSON under one scope and deadline.
    #[command(after_long_help = reads::BATCH_LIMITS)]
    Batch(Box<reads::BatchCommand>),
    /// Add, list and change the folders AIRK indexes.
    Folder {
        #[command(subcommand)]
        command: manage::folder::FolderCommand,
    },
    /// Define named scopes over folders, directories and repositories.
    Group {
        #[command(subcommand)]
        command: manage::group::GroupCommand,
    },
    /// Check, refresh, rebuild, pause and watch indexes.
    Index {
        #[command(subcommand)]
        command: manage::index::IndexCommand,
    },
    /// List, show, wait for and cancel indexing jobs.
    Job {
        #[command(subcommand)]
        command: manage::job::JobCommand,
    },
    /// Start, stop and inspect the AIRK service.
    Service {
        #[command(subcommand)]
        command: ServiceCommand,
    },
    /// Open AIRK in the browser.
    Open(OpenCommand),
    /// Check the installation, the service, storage and indexes. Changes nothing.
    Doctor(DoctorCommand),
    /// Connect other programs to AIRK and see what they may read.
    Mcp {
        #[command(subcommand)]
        command: manage::mcp::McpCommand,
    },
    /// List the AIRK skills for coding agents.
    Skills {
        #[command(subcommand)]
        command: manage::mcp::SkillsCommand,
    },
    /// Show Help for a command or topic. Needs no service.
    Help(manage::help::HelpCommand),
    /// Print a completion script for your shell.
    Completion(manage::completion::CompletionCommand),
    /// Show the version of airk, its contracts and the installation.
    Version {
        #[command(flatten)]
        output: JsonOutput,
    },
    /// Serve one editor window's framed session (protocol 2) on stdin/stdout.
    #[command(hide = true)]
    Session {
        /// The window label shown to agents (at most 128 bytes).
        #[arg(long)]
        label: Option<String>,
        /// Exit when the parent process (the editor's extension host) exits.
        #[arg(long)]
        owner_watch: bool,
    },
    /// The editor's use of shared access, until T16 replaces it.
    #[command(hide = true)]
    Editor {
        #[command(subcommand)]
        command: editor::EditorCommand,
    },
    /// Old client configuration may still run this. It does nothing.
    #[command(hide = true)]
    Hook {
        #[arg(value_name = "CLIENT")]
        _client: String,
        #[arg(value_name = "EVENT")]
        _event: Option<String>,
    },
    /// Uninstall removes predecessor recording hooks with this.
    #[command(hide = true)]
    Agents {
        #[command(subcommand)]
        command: AgentsCommand,
    },
    /// Processes that AIRK starts itself.
    #[command(hide = true)]
    Workbench {
        #[command(subcommand)]
        command: crate::workbench::Command,
    },
}

#[derive(Subcommand)]
#[command(disable_help_subcommand = true)]
enum AgentsCommand {
    Hooks {
        #[command(subcommand)]
        command: HooksCommand,
    },
}

#[derive(Subcommand)]
#[command(disable_help_subcommand = true)]
enum HooksCommand {
    /// Remove predecessor activity recording hooks. Works without a service.
    RemoveAll,
}

impl Command {
    /// A private command keeps the global options and bare output that its
    /// one consumer uses.
    fn is_private(&self) -> bool {
        matches!(
            self,
            Self::Session { .. }
                | Self::Hook { .. }
                | Self::Agents { .. }
                | Self::Workbench { .. }
                | Self::Service {
                    command: ServiceCommand::Private(_)
                }
        )
    }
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

/// What selects a service and, for a private service command, a registration.
#[derive(Clone)]
struct Selection {
    control: Option<PathBuf>,
    project: Option<ProjectBinding>,
    /// `--root`, `--data-dir` and `--collection` of a private registration.
    root: PathBuf,
    data_dir: Option<PathBuf>,
    collection: String,
    service: CommandService,
    /// The command line after the program name, for a next-page example.
    arguments: Rc<[OsString]>,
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

    /// As [`Self::of`], naming what is wrong with the installation, and only
    /// for the installation's own client.
    fn installed(selection: &Selection) -> Result<Self, ErrorLine> {
        if let Some(control) = &selection.control {
            return Ok(Self::Explicit(control.clone()));
        }
        let located = match Self::bound(selection) {
            Some(bound) => bound,
            None => match crate::install::recorded() {
                crate::install::RecordedDiscovery::Recorded(found) => {
                    Self::managed(selection, *found)
                }
                crate::install::RecordedDiscovery::NotFound => return Err(no_installation()),
                crate::install::RecordedDiscovery::Unverified { code, message } => {
                    return Err(unverified_installation(&code, message));
                }
            },
        };
        if let Self::Managed { recorded, .. } = &located
            && !client_exact(recorded.version(), recorded.client_sha256())
        {
            return Err(other_client());
        }
        Ok(located)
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

    /// The running service. Never starts one.
    fn observe(self) -> Result<ServiceControl, ErrorLine> {
        self.once(|recorded| crate::service::bind(recorded, VERSION))
    }

    /// The running service, started first if it is down (contracts §3.2).
    fn admitted(self) -> Result<ServiceControl, ErrorLine> {
        if let Self::Explicit(control) = self {
            running(&control)?;
            return Ok(ServiceControl::explicit(control));
        }
        self.once(|recorded| {
            admit_recorded(recorded, |found, mode| {
                let control = Path::new(&found.record.locations.state);
                crate::start::start_with(&found.airk, control, VERSION, mode)
            })
        })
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
    no_installation()
}

fn no_installation() -> ErrorLine {
    ErrorLine::new(
        ExitClass::ServiceMissing,
        "installation_not_found",
        false,
        "No AIRK installation was found for this user.",
    )
}

fn unverified_installation(code: &str, message: String) -> ErrorLine {
    // An interrupted replacement leaves files of two versions.
    let pointer = crate::install::pointer_path().ok();
    let message =
        crate::start::with_unfinished_setup(&message, pointer.as_deref(), None).unwrap_or(message);
    ErrorLine::new(ExitClass::InstallationUnverified, code, false, &message)
}

/// The verified installation whose client is this executable.
fn installed_exact() -> Result<Box<crate::install::Verified>, ErrorLine> {
    let verified = match crate::install::discover() {
        crate::install::Discovery::Verified(verified) => verified,
        crate::install::Discovery::NotFound => return Err(no_installation()),
        crate::install::Discovery::Unverified { code, message } => {
            return Err(unverified_installation(&code, message));
        }
    };
    if !pair_exact(&verified.record) {
        return Err(other_client());
    }
    Ok(verified)
}

/// The installed service and its default index storage, both from one full
/// check of the installation.
fn installed_data(selection: &Selection) -> Result<(ServiceControl, String), CliFailure> {
    let verified = installed_exact()?;
    let data = verified.record.locations.data.clone();
    Ok((Located::managed(selection, *verified).admitted()?, data))
}

/// The service at `control` answers `Health`, or the installed service is
/// started automatically (contracts §3.2; pair-exact, a saved explicit Stop
/// is honored). The installation is discovered only when a start is needed.
fn running(control: &Path) -> Result<(), ErrorLine> {
    #[cfg(test)]
    if let Some(result) = online_admission::intercept(control) {
        return result;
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
}

fn version(cx: &mut Context, output: JsonOutput) -> u8 {
    let document = version_document();
    let text = format!(
        "airk {VERSION} ({PRODUCT})\nI2 contract {I2_CONTRACT}; I1 protocol {}\nInstallation: {}",
        document.i1_protocol,
        match document.installation.state {
            InstallationState::Complete => "complete",
            InstallationState::Incomplete => "incomplete",
            InstallationState::NotFound => "not found",
            InstallationState::Unverified => "unverified",
        }
    );
    let outcome = manage::value(&document).and_then(|document| manage::Answer::new(document, text));
    manage::finish(cx, "version", output, outcome)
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

/// The compact JSON line of one raw service reply.
fn print_compact(cx: &mut Context, response: &ControlResponse) -> u8 {
    match serde_json::to_string(response) {
        Ok(text) => {
            let result = writeln!(cx.io.stdout, "{text}");
            written(cx, result)
        }
        Err(_) => ExitClass::Internal.code(),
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
                window_scope: false,
            };
            let mut cx = Context {
                output,
                native_owner: true,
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
            window_scope: false,
        };
        let mut cx = Context {
            output: Output::Json,
            native_owner: true,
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

/// The service part of the status document for `control`.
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

fn dispatch(cx: &mut Context, command: Command, selection: Selection) -> u8 {
    match command {
        Command::Search(command) => {
            let format = command.output.format();
            reads::run_read(cx, &selection, "search", command.check(), format)
        }
        Command::Read(command) => {
            let format = command.output.format();
            reads::run_read(cx, &selection, "read", command.check(), format)
        }
        Command::Map(command) => {
            let format = command.output.format();
            reads::run_read(cx, &selection, "map", command.check(), format)
        }
        Command::Overview(command) => {
            let format = command.output.format();
            reads::run_read(cx, &selection, "overview", command.check(), format)
        }
        Command::Verify(command) => {
            let format = command.output.format();
            reads::run_read(cx, &selection, "verify", command.check(), format)
        }
        Command::Batch(command) => reads::run_batch(cx, &selection, *command),
        Command::Folder { command } => manage::folder::run(cx, &selection, command),
        Command::Group { command } => manage::group::run(cx, &selection, command),
        Command::Index { command } => manage::index::run(cx, &selection, command),
        Command::Job { command } => manage::job::run(cx, &selection, command),
        Command::Service { command } => manage::service::run(cx, selection, command),
        Command::Open(command) => manage::open::run(cx, &selection, &command),
        Command::Doctor(command) => manage::doctor::run(cx, &selection, command, None),
        Command::Mcp { command } => manage::mcp::run(cx, &selection, command),
        Command::Skills { command } => manage::mcp::run_skills(cx, &selection, command),
        Command::Help(command) => manage::help::run(cx, &selection, &command),
        Command::Completion(command) => manage::completion::run(cx, &command),
        Command::Version { output } => version(cx, output),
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
        Command::Editor { command } => editor::run(cx, &selection, command),
        Command::Hook { .. } => 0,
        Command::Agents {
            command:
                AgentsCommand::Hooks {
                    command: HooksCommand::RemoveAll,
                },
        } => finish_agent_result(cx, crate::agents::manage::remove_all_hooks()),
        Command::Workbench { command } => workbench::enter(cx, &command),
    }
}

/// Whether the command line asks for an `airk.cli/1` document, read before
/// parsing so an argument error can honor it: `--json`, or the `batch`
/// command, whose output is always JSON lines.
fn requested_envelope(arguments: &[OsString]) -> bool {
    crate::contract::retired::command_word(arguments) == Some("batch")
        || arguments
            .iter()
            .take_while(|argument| *argument != "--")
            .any(|argument| argument == "--json")
}

/// The command path an argument error reports in its envelope, as the parser
/// names it: `folder add` for a bad `airk folder add` line.
fn envelope_command(arguments: &[OsString]) -> String {
    let words = crate::contract::retired::words(arguments);
    let mut command = Cli::command();
    let mut path = String::new();
    for word in words {
        let Some(next) = command.find_subcommand(word) else {
            break;
        };
        if !path.is_empty() {
            path.push(' ');
        }
        path.push_str(next.get_name());
        command = next.clone();
    }
    if path.is_empty() {
        CLI_NAME.to_owned()
    } else {
        path
    }
}

/// Global options given on the command line rather than by default.
struct GlobalOptions {
    root: bool,
    collection: bool,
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
        window_scope: false,
    };
    let mut cx = Context {
        output: requested_output(arguments.get(1..).unwrap_or_default()),
        native_owner: true,
        io: &mut io,
    };
    fail(
        &mut cx,
        &ErrorLine::new(ExitClass::Internal, "internal", false, message),
    )
}

/// A parser error in words: the option and the reason, with the choices it
/// has. The refused text itself is left out, because it can be a path or a
/// query that starts with a dash.
fn parser_message(error: &clap::Error) -> String {
    use clap::error::{ContextKind, ContextValue, ErrorKind};
    let named = |kind| match error.get(kind) {
        Some(ContextValue::String(value)) => Some(value.clone()),
        Some(ContextValue::Strings(values)) => values.first().cloned(),
        _ => None,
    };
    let option = || named(ContextKind::InvalidArg).unwrap_or_else(|| "An argument".into());
    // The parser only suggests names that this program has.
    let suggestion =
        |kind| named(kind).map_or_else(String::new, |name| format!(" Did you mean {name}?"));
    match error.kind() {
        ErrorKind::InvalidSubcommand => format!(
            "There is no such airk command.{} Run airk help for the commands.",
            suggestion(ContextKind::SuggestedSubcommand)
        ),
        ErrorKind::MissingSubcommand | ErrorKind::DisplayHelpOnMissingArgumentOrSubcommand => {
            "A command is required. Run airk help for the commands.".into()
        }
        ErrorKind::MissingRequiredArgument => {
            let Some(ContextValue::Strings(missing)) = error.get(ContextKind::InvalidArg) else {
                return "This command needs another argument.".into();
            };
            format!("This command needs {}.", missing.join(" and "))
        }
        ErrorKind::UnknownArgument => format!(
            "This command does not take one of the given arguments.{} Put -- before text that starts with a dash.",
            suggestion(ContextKind::SuggestedArg)
        ),
        ErrorKind::InvalidValue => {
            let mut message = format!("The value of {} is missing or not valid.", option());
            if let Some(ContextValue::Strings(values)) = error.get(ContextKind::ValidValue)
                && !values.is_empty()
            {
                message.push_str("\nChoose one of: ");
                message.push_str(&values.join(", "));
            }
            message
        }
        ErrorKind::ValueValidation => {
            let value = named(ContextKind::InvalidValue).unwrap_or_default();
            let reason = std::error::Error::source(error).map(ToString::to_string);
            let reason = reason.map(|reason| match reason.strip_prefix(&value) {
                Some(rest) if !value.is_empty() => format!("it{rest}"),
                _ => reason,
            });
            match reason.filter(|reason| value.is_empty() || !reason.contains(&value)) {
                Some(reason) => format!("The value of {} is not valid: {reason}.", option()),
                None => format!("The value of {} is not valid.", option()),
            }
        }
        // These name options only.
        ErrorKind::ArgumentConflict
        | ErrorKind::NoEquals
        | ErrorKind::TooFewValues
        | ErrorKind::WrongNumberOfValues => error
            .render()
            .to_string()
            .lines()
            .next()
            .unwrap_or_default()
            .trim_start_matches("error: ")
            .to_owned(),
        ErrorKind::TooManyValues => format!("{} takes no further value.", option()),
        _ => "The arguments of this command are not valid.".into(),
    }
}

/// Run one `airk` command line (the program name first) and return its
/// I2 exit code.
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
    let given = arguments.get(1..).unwrap_or_default();
    let output = requested_output(given);
    let format = if requested_envelope(given) {
        Format::Json
    } else {
        Format::Text
    };
    let mut cx = Context {
        output,
        native_owner,
        io,
    };
    if portable && given.is_empty() {
        let result = writeln!(cx.io.stdout, "Usage: rk <open|doctor|service stop>");
        return written(&mut cx, result);
    }
    if given.is_empty() {
        let result = write!(cx.io.stdout, "{}", Cli::command().render_help());
        return written(&mut cx, result);
    }
    if let Some((name, failure)) = crate::contract::retired::removed(given, &Cli::command()) {
        // A script that still asks for the earlier JSON reads the refusal too.
        let format = if output == Output::Json {
            Format::Json
        } else {
            format
        };
        return reads::fail(&mut cx, &name, format, &failure);
    }
    let parsed = Cli::command()
        .try_get_matches_from(&arguments)
        .and_then(|mut matches| {
            let explicit =
                |name| matches.value_source(name) == Some(clap::parser::ValueSource::CommandLine);
            let options = GlobalOptions {
                root: explicit("root"),
                collection: explicit("collection"),
            };
            Cli::from_arg_matches_mut(&mut matches).map(|cli| (cli, options))
        });
    let (cli, options) = match parsed {
        Ok(parsed) => parsed,
        Err(error) => {
            use clap::error::ErrorKind;
            if matches!(
                error.kind(),
                ErrorKind::DisplayHelp | ErrorKind::DisplayVersion
            ) {
                let result = write!(cx.io.stdout, "{}", error.render());
                return written(&mut cx, result);
            }
            let message = parser_message(&error);
            // A private command's consumer reads `airkctl_error:1`.
            if output == Output::Json && format == Format::Text {
                return usage(&mut cx, &message);
            }
            let failure = CliFailure::usage("usage", &message);
            return reads::fail(&mut cx, &envelope_command(given), format, &failure);
        }
    };
    if portable {
        if !native_owner {
            return not_yet_served(&mut cx);
        }
        return run_portable(&mut cx, cli, &options);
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
        root: cli.root,
        data_dir: cli.data_dir,
        collection: cli.collection,
        service: CommandService::default(),
        arguments: given.into(),
    };
    // A command that an editor session relays has no desktop and no console.
    if !native_owner && needs_owner(&cli.command) {
        if cli.command.is_private() {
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
        let failure = CliFailure::new(
            ExitClass::Refused,
            CliError::new(
                "native_owner_required",
                false,
                "Run this command in a terminal. An editor session cannot relay it.",
            ),
        );
        return reads::fail(&mut cx, &envelope_command(given), format, &failure);
    }
    dispatch(&mut cx, cli.command, selection)
}

/// Commands that open the desktop, change files outside AIRK or are a private
/// process of their own.
fn needs_owner(command: &Command) -> bool {
    match command {
        Command::Open(_) => true,
        Command::Help(command) => command.web,
        Command::Editor { command } => command.needs_owner(),
        Command::Workbench { .. } => true,
        _ => false,
    }
}

/// The verified package's own launcher: `open`, `doctor` and `service stop`
/// on the package's storage.
fn run_portable(cx: &mut Context, cli: Cli, options: &GlobalOptions) -> u8 {
    #[cfg(all(windows, debug_assertions, feature = "test-i4-fixture"))]
    if cli.fixture_i4_root.is_some() {
        return usage(
            cx,
            "The package launcher does not select a managed fixture.",
        );
    }
    if cli.service_runtime_dir.is_some()
        || cli.service_project.is_some()
        || cli.data_dir.is_some()
        || options.root
        || options.collection
    {
        return usage(
            cx,
            "The package launcher selects its own runtime and storage.",
        );
    }
    if let Command::Service {
        command: ServiceCommand::Repair { output, .. },
    } = &cli.command
    {
        return manage::finish(
            cx,
            "service repair",
            *output,
            manage::service::portable_repair(),
        );
    }
    if !matches!(
        &cli.command,
        Command::Open(_)
            | Command::Doctor(_)
            | Command::Service {
                command: ServiceCommand::Stop { .. }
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
    match cli.command {
        Command::Open(command) => {
            let outcome = manage::open::portable(&package.control(), &command, || {
                crate::start::start_portable(&package, VERSION).map(drop)
            });
            manage::finish(cx, "open", command.output, outcome)
        }
        Command::Doctor(command) => {
            let selection = Selection {
                control: Some(package.control()),
                project: None,
                root: cli.root,
                data_dir: None,
                collection: cli.collection,
                service: CommandService::default(),
                arguments: Rc::default(),
            };
            manage::doctor::run(cx, &selection, command, Some(&package))
        }
        Command::Service {
            command: ServiceCommand::Stop { output },
        } => {
            let outcome = crate::lifecycle::stop_portable(&package, VERSION)
                .map_err(CliFailure::from)
                .and_then(|stopped| manage::service::stopped_answer(&stopped.accepted));
            manage::finish(cx, "service stop", output, outcome)
        }
        _ => unreachable!("portable command is checked before package verification"),
    }
}

mod editor;
mod manage;
mod online_admission;
#[cfg(all(windows, debug_assertions, feature = "test-i4-fixture"))]
mod portable_fixture;
mod printed;
mod private;
mod reads;
#[cfg(all(test, windows))]
mod recorded_tests;
pub mod session;
#[cfg(test)]
mod tests;
mod workbench;
