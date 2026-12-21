// SPDX-License-Identifier: Apache-2.0
use super::*;
use crate::cli::{Cli, Command};
use clap::Parser;

fn parsed(arguments: &[&str]) -> Option<EditorCommand> {
    match Cli::try_parse_from(["airk", "editor", "agents"].iter().chain(arguments)) {
        Ok(cli) => match cli.command {
            Command::Editor { command } => Some(command),
            _ => panic!("an editor command"),
        },
        Err(_) => None,
    }
}

const ENTRY: &str = r#"{"agent":"claude","scope":"project","file":"/fixture/.mcp.json","containerPath":["mcpServers"],"serverKey":"airk","transport":"stdio","status":"stdio_retired"}"#;

/// `remove --entry` takes one complete list row of at most 32 KiB, and never
/// together with a connection ID.
#[test]
fn an_entry_is_one_complete_bounded_row() {
    let at_limit = format!("{ENTRY}{}", " ".repeat(32 * 1024 - ENTRY.len()));
    assert!(parse_agent_entry(&at_limit).is_ok());
    assert!(parse_agent_entry(&(at_limit + " ")).is_err());
    assert!(parsed(&["remove", "--entry", ENTRY]).is_some());
    for refused in [
        &["remove", "--entry", "{}"][..],
        &["remove", "--entry"],
        &[
            "remove",
            "--entry",
            ENTRY,
            "--connection-id",
            "11111111111111111111111111111111",
        ],
    ] {
        assert!(parsed(refused).is_none(), "{refused:?}");
    }
}

/// The complete family. Everything else that the extension once called is
/// gone, so it is refused here too.
#[test]
fn only_agent_files_and_skills_are_served() {
    for kept in [
        &["list"][..],
        &["endpoint"],
        &["repair"],
        &["remove"],
        &["manual", "--client", "codex"],
        &["connect", "--client", "claude", "--scope", "Docs", "--user"],
        &["skills", "list"],
    ] {
        assert!(parsed(kept).is_some(), "{kept:?}");
    }
    for removed in [
        &["sessions"][..],
        &["hooks", "status"],
        &["approve"],
        &["set-scope"],
    ] {
        assert!(parsed(removed).is_none(), "{removed:?}");
    }
    for family in [
        "tools",
        "open",
        "library",
        "scope",
        "workbench",
        "settings",
        "records",
    ] {
        assert!(
            Cli::try_parse_from(["airk", "editor", family]).is_err(),
            "{family}"
        );
    }
}

#[test]
fn manual_setup_covers_every_client_and_file() {
    for client in ["claude", "codex", "vscode"] {
        for user in [&[][..], &["--user"]] {
            let line = [
                &["manual", "--client", client, "--project-folder", "/work"],
                user,
            ]
            .concat();
            assert!(parsed(&line).is_some(), "{line:?}");
        }
    }
    assert!(parsed(&["manual", "--client", "unknown"]).is_none());
    // Reviewed grants and their selection file are gone.
    assert!(
        parsed(&[
            "connect",
            "--client",
            "claude",
            "--selection-file",
            "x.json"
        ])
        .is_none()
    );
}

/// Personal skills need a process that the editor started itself.
#[test]
fn only_skills_need_the_owner() {
    assert!(parsed(&["skills", "list"]).unwrap().needs_owner());
    for other in [&["list"][..], &["endpoint"], &["repair"], &["remove"]] {
        assert!(!parsed(other).unwrap().needs_owner(), "{other:?}");
    }
}
