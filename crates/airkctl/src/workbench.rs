// SPDX-License-Identifier: Apache-2.0
//! Temporary Workbench owner process and private provider transports.
use clap::Subcommand;
use std::io::Write;

#[cfg(windows)]
mod acp;
#[cfg(windows)]
mod claims;
#[cfg(windows)]
mod claude;
#[cfg(windows)]
mod host;
#[cfg(windows)]
mod preview;
#[cfg(windows)]
mod protocol;
#[cfg(all(windows, feature = "test-support"))]
mod standalone_canary;

#[derive(Subcommand)]
pub(crate) enum Command {
    /// Serve the private, framed channel for one authenticated Workbench view.
    Open,
    /// List adapter destinations and available edit modes without starting a client.
    Clients,
    /// Control children under the live coordinating agent.
    Agent {
        #[command(subcommand)]
        action: AgentCommand,
    },
    /// Search indexed passages with the native selection read.
    Search {
        /// Query text. Use --args or --args-file to pass the full native argument object.
        #[arg(conflicts_with_all = ["args", "args_file"])]
        query: Option<String>,
        #[command(flatten)]
        input: ReadInput,
    },
    /// Find definitions, uses or text with the combined code read.
    Find {
        /// Query text. Use --args or --args-file to select the native Find controls.
        #[arg(conflicts_with_all = ["args", "args_file"])]
        query: Option<String>,
        #[command(flatten)]
        input: ReadInput,
    },
    /// Follow related code and evidence through the native read.
    Related {
        #[command(flatten)]
        input: ReadInput,
    },
    /// Read and control indexing for the selected scope or project.
    Index {
        #[command(subcommand)]
        action: IndexCommand,
    },
    /// Read a scoped Workbench activity trail.
    Trail {
        #[command(flatten)]
        input: ReadInput,
    },
    /// Reopen a saved Workbench record.
    ReadWork {
        #[command(flatten)]
        input: ReadInput,
    },
    /// Read AIRK Help without starting an agent.
    Help {
        /// Topic name. Use --args or --args-file to ask a question or select a continuation.
        #[arg(conflicts_with_all = ["args", "args_file"])]
        topic: Option<String>,
        #[command(flatten)]
        input: ReadInput,
    },
    /// Observe service and installation status.
    Service {
        #[command(subcommand)]
        action: ServiceCommand,
    },
    /// Inspect or change local record policy.
    Records {
        #[command(subcommand)]
        action: RecordsCommand,
    },
    /// Keep an interactive Workbench composer open in the terminal.
    Chat {
        /// Use a line-based prompt and output without terminal control sequences.
        #[arg(long)]
        plain: bool,
        #[command(flatten)]
        binding: PreviewBinding,
    },
    /// Prepare a local 1B preview without sending or acquiring owner authority.
    Preview {
        #[command(flatten)]
        binding: PreviewBinding,
        /// Read exact UTF-8 prompt bytes from a file on the direct CLI. Omit to read stdin.
        #[arg(long)]
        prompt_file: Option<std::path::PathBuf>,
    },
    /// Send a reviewed preview using a verified live terminal owner.
    Send {
        #[arg(long)]
        preview_file: std::path::PathBuf,
    },
}

#[derive(clap::Args, Default)]
pub(crate) struct ReadInput {
    /// Native JSON argument object, up to 64 KiB.
    #[arg(long, conflicts_with = "args_file")]
    pub args: Option<String>,
    /// Read the native JSON argument object from a regular file.
    #[arg(long)]
    pub args_file: Option<std::path::PathBuf>,
    /// Read a whole index by name or ID (repeatable).
    #[arg(long = "index")]
    pub indexes: Vec<String>,
    /// Read an index set by name or ID (repeatable).
    #[arg(long = "set")]
    pub sets: Vec<String>,
    /// Read the saved scope of this absolute workspace folder.
    #[arg(long)]
    pub workspace: Option<String>,
}

#[derive(Subcommand)]
pub(crate) enum IndexCommand {
    /// Read the selected index's publication, coverage and progress.
    Status {
        #[command(flatten)]
        input: ReadInput,
    },
    /// Pause indexing for this project.
    Pause,
    /// Resume indexing for this project.
    Resume,
    /// Read or configure watch for this project.
    Watch {
        #[arg(value_parser = ["status", "on", "off"])]
        mode: String,
    },
}

#[derive(Subcommand)]
pub(crate) enum ServiceCommand {
    /// Observe service and installation status without starting the service.
    Status,
}

#[derive(Subcommand)]
pub(crate) enum RecordsCommand {
    /// Read record-class policy and retention.
    Settings,
}

#[derive(clap::Args)]
pub(crate) struct PreviewBinding {
    /// Canonical scope identity for the local draft. This does not admit the scope.
    #[arg(long, requires = "destination")]
    pub scope_id: Option<String>,
    /// Proposed route to show in the draft preview. The host verifies the route before Send.
    #[arg(long, requires = "scope_id")]
    pub destination: Option<String>,
}

impl Command {
    pub(crate) fn needs_native_owner(&self) -> bool {
        matches!(
            self,
            Self::Open
                | Self::Clients
                | Self::Agent { .. }
                | Self::Chat { .. }
                | Self::Send { .. }
                | Self::Preview {
                    prompt_file: Some(_),
                    ..
                }
        )
    }
}

#[derive(Subcommand)]
pub(crate) enum AgentCommand {
    Start {
        #[arg(long)]
        adapter: String,
        #[arg(long)]
        child_request_id: String,
        #[arg(long, required = true)]
        packet_stdin: bool,
    },
    Send {
        #[arg(long)]
        child_id: String,
        #[arg(long)]
        message_id: String,
        #[arg(long, required = true)]
        message_stdin: bool,
    },
    Read {
        #[arg(long)]
        child_id: String,
        #[arg(long)]
        cursor: Option<String>,
    },
    Wait {
        #[arg(long)]
        child_id: String,
        #[arg(long)]
        deadline_ms: u64,
        #[arg(long)]
        cursor: Option<String>,
    },
    Stop {
        #[arg(long)]
        child_id: String,
    },
    List,
}

pub(crate) fn agent(_command: AgentCommand, output: &mut dyn Write) -> u8 {
    // The Phase 2 broker supplies the exclusive coordinator peer proof.
    let mut bytes = [0; 16];
    if getrandom::fill(&mut bytes).is_err() {
        return 8;
    }
    let id = airk_core::identity::Incarnation::from_bytes(bytes);
    let reply = serde_json::json!({
        "protocol":1,
        "id":id,
        "outcome":{"status":"refused","code":"workbench_child_authority_refused","retryable":false},
    });
    if serde_json::to_writer(&mut *output, &reply).is_err() || writeln!(output).is_err() {
        return 8;
    }
    1
}

#[cfg(all(test, windows))]
pub(crate) fn run(command: Command, output: &mut dyn Write) -> u8 {
    let Command::Agent { action } = command else {
        unreachable!("coordinator fixture must use an Agent command");
    };
    agent(action, output)
}

pub(crate) fn clients(output: &mut dyn Write) -> u8 {
    use serde_json::json;
    #[cfg(windows)]
    let clients = acp::picker_clients();
    #[cfg(not(windows))]
    let clients: Vec<serde_json::Value> = Vec::new();
    let reply = json!({"schema":"airk.workbench.clients/1","clients":clients});
    if serde_json::to_writer(&mut *output, &reply).is_err() || writeln!(output).is_err() {
        8
    } else {
        0
    }
}

#[cfg(windows)]
pub(crate) fn open() -> u8 {
    host::open()
}

#[cfg(not(windows))]
pub(crate) fn open() -> u8 {
    // No platform capability is advertised before the native owner is qualified.
    5
}
