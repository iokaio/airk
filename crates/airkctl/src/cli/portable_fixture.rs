// SPDX-License-Identifier: Apache-2.0
//! The signed CLI's private Windows portable journey entry.
use super::{
    Cli, Command, ServiceCommand,
    manage::{folder::FolderCommand, index::IndexCommand},
    private,
};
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
    if let Command::Folder {
        command: FolderCommand::Add(add),
    } = &mut cli.command
    {
        add.default_storage(Path::new(&fixture.locations().data));
    }
    Ok(cli)
}

/// Whether the command removes the installation. A command that would leave
/// the private journey is refused.
fn check_command(command: &Command) -> Result<bool> {
    match command {
        Command::Service {
            command: ServiceCommand::Settings { .. },
        } => bail!("portable I4 fixture refuses login startup"),
        Command::Service {
            command: ServiceCommand::Private(command),
        } => match command.as_ref() {
            private::ServiceCommand::SetupReceipt => Ok(false),
            private::ServiceCommand::Uninstall { .. } => Ok(true),
            _ => bail!("portable I4 fixture command would leave the private journey"),
        },
        Command::Service {
            command:
                ServiceCommand::Start { .. }
                | ServiceCommand::Stop { .. }
                | ServiceCommand::Status { .. },
        }
        | Command::Folder {
            command: FolderCommand::Add(_) | FolderCommand::List { .. },
        }
        | Command::Index {
            command: IndexCommand::Status { .. },
        } => Ok(false),
        // A read never writes; `--refresh` submits a job and leaves the journey.
        Command::Search(command) if !command.refresh => Ok(false),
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
    if let Command::Folder {
        command: FolderCommand::Add(add),
    } = &cli.command
    {
        ensure!(
            add.is_unwatched(&source, Path::new(&fixture.locations().data)),
            "portable I4 fixture index setup requires the private source with watching off"
        );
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
            (
                vec!["service", "settings", "--login", "on"],
                "refuses login startup",
            ),
            (
                vec!["service", "rpc", "--stdin"],
                "would leave the private journey",
            ),
            (
                vec!["search", "query", "--refresh"],
                "would leave the private journey",
            ),
            (
                vec!["index", "refresh", "--in", "Sample"],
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
