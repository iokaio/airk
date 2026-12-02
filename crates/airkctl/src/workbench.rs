// SPDX-License-Identifier: Apache-2.0
//! Temporary Workbench owner process and private provider transports.
use clap::Subcommand;
use std::io::Write;

#[cfg(windows)]
mod claims;
#[cfg(windows)]
mod claude;
#[cfg(windows)]
mod host;
#[cfg(windows)]
mod protocol;
#[cfg(all(windows, feature = "test-support"))]
mod standalone_canary;

#[derive(Subcommand)]
pub(crate) enum Command {
    /// Serve the private, framed channel for one authenticated Workbench view.
    Open,
    /// Control children under the live coordinating agent.
    Agent {
        #[command(subcommand)]
        action: AgentCommand,
    },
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

pub(crate) fn run(command: Command, output: &mut dyn Write) -> u8 {
    match command {
        Command::Open => open(),
        Command::Agent { action: _ } => {
            // The Phase 2 broker supplies the exclusive coordinator peer
            // proof. Until then no CLI request can acquire child authority.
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
    }
}

#[cfg(windows)]
fn open() -> u8 {
    host::open()
}

#[cfg(not(windows))]
fn open() -> u8 {
    // No platform capability is advertised before the native owner is qualified.
    5
}
