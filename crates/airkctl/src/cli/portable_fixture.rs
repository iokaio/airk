// SPDX-License-Identifier: Apache-2.0
//! The signed CLI's private Windows portable journey entry.
use super::{Cli, Command, EvidenceCommand, ServiceCommand, library::LibraryCommand};
use airk_ipc::portable_fixture::Fixture;
use anyhow::{Result, bail, ensure};
use std::path::Path;

pub(super) fn admit(mut cli: Cli, native_owner: bool) -> Result<Cli> {
    let Some(root) = cli.fixture_i4_root.take() else {
        return Ok(cli);
    };
    ensure!(
        native_owner,
        "portable I4 fixture requires the actual CLI process"
    );
    let removal = check_command(&cli.command)?;
    let fixture = airk_ipc::portable_fixture::select(&root, |fixture| {
        check_paths(&cli, fixture)?;
        fixture.require_client(&std::env::current_exe()?, removal, &fixture.program())?;
        Ok(())
    })?;
    // Every control-bearing command uses the private endpoint, even if the
    // current directory or a client environment variable names another one.
    cli.service_runtime_dir = Some(fixture.control());
    cli.root = fixture.source();
    Ok(cli)
}

fn check_command(command: &Command) -> Result<bool> {
    match command {
        Command::Service {
            action: ServiceCommand::Login { .. },
        } => {
            bail!("portable I4 fixture refuses login startup");
        }
        Command::Service {
            action:
                ServiceCommand::Setup { .. }
                | ServiceCommand::SetupReceipt
                | ServiceCommand::Start { .. }
                | ServiceCommand::Stop { .. }
                | ServiceCommand::Status { .. },
        }
        | Command::Library {
            action: LibraryCommand::Setup { .. },
        }
        | Command::Index { action: None, .. } => Ok(false),
        Command::Evidence(command) if matches!(command.as_ref(), EvidenceCommand::Search { input, .. } if input.args_file.is_none()) => {
            Ok(false)
        }
        Command::Service {
            action: ServiceCommand::Uninstall { .. },
        } => Ok(true),
        _ => bail!("portable I4 fixture command would leave the private journey"),
    }
}

fn check_paths(cli: &Cli, fixture: &Fixture) -> Result<()> {
    let control = fixture.control();
    let source = fixture.source();
    ensure!(
        cli.service_runtime_dir
            .as_ref()
            .is_none_or(|path| *path == control)
            && (cli.root == Path::new(".") || cli.root == source)
            && cli.data_dir.is_none(),
        "portable I4 fixture refuses a foreign control, source or data root"
    );
    match &cli.command {
        Command::Service {
            action:
                ServiceCommand::Setup {
                    program,
                    resume,
                    data,
                    state,
                    cache,
                    logs,
                    ..
                },
        } => {
            let locations = fixture.locations();
            ensure!(
                program
                    .as_ref()
                    .is_none_or(|path| *path == fixture.program())
                    && data
                        .as_ref()
                        .is_none_or(|path| path == Path::new(&locations.data))
                    && state
                        .as_ref()
                        .is_none_or(|path| path == Path::new(&locations.state))
                    && cache
                        .as_ref()
                        .is_none_or(|path| path == Path::new(&locations.cache))
                    && logs
                        .as_ref()
                        .is_none_or(|path| path == Path::new(&locations.logs)),
                "portable I4 fixture refuses an out-of-scope setup path"
            );
            if let Some(operation) = resume {
                fixture.pin_operation(operation)?;
            }
        }
        Command::Service {
            action:
                ServiceCommand::Start { runtime_dir }
                | ServiceCommand::Stop { runtime_dir }
                | ServiceCommand::Status { runtime_dir },
        } => {
            ensure!(
                runtime_dir.as_ref().is_none_or(|path| *path == control),
                "portable I4 fixture refuses a different service control directory"
            );
        }
        Command::Library {
            action:
                LibraryCommand::Setup {
                    additional,
                    watch,
                    runtime_dir,
                    ..
                },
        } => {
            ensure!(
                additional.is_empty()
                    && watch == "off"
                    && runtime_dir.as_ref().is_none_or(|path| *path == control),
                "portable I4 fixture index setup requires the private source with watching off"
            );
        }
        _ => {}
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use clap::Parser;

    #[test]
    fn portable_fixture_cli_refuses_login_and_raw_registration_before_lookup() {
        let root = "C:/nonexistent-portable-i4";
        for (input, expected) in [
            (vec!["service", "login", "install"], "refuses login startup"),
            (
                vec!["service", "rpc", "--stdin"],
                "would leave the private journey",
            ),
        ] {
            let arguments = ["airk", "--fixture-i4-root", root].into_iter().chain(input);
            let cli = Cli::try_parse_from(arguments).unwrap();
            let failure = admit(cli, true)
                .err()
                .expect("fixture accepted a disallowed command");
            assert!(failure.to_string().contains(expected), "{failure:#}");
        }
    }
}
