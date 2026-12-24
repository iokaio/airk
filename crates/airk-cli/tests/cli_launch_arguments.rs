// SPDX-License-Identifier: Apache-2.0
use airk_installer::manual_start::{manual_service_commands, service_data, service_start_error};
use airkctl::{cli, install};
use serde_json::Value;
use std::{io, path::Path, process::Command};

fn invoke_without_an_installation(command: &Command) -> (u8, String, String) {
    let arguments = std::iter::once(command.get_program())
        .chain(command.get_args())
        .map(ToOwned::to_owned)
        .collect();
    let mut stdout = Vec::new();
    let mut stderr = Vec::new();
    let code = install::with_fixture_discovery(
        || install::Discovery::NotFound,
        || {
            cli::run(
                arguments,
                &mut cli::Io {
                    read_attempt: None,
                    stdin: &mut io::empty(),
                    stdout: &mut stdout,
                    stderr: &mut stderr,
                    full_responses: false,
                    window_scope: false,
                },
            )
        },
    );
    (
        code,
        String::from_utf8(stdout).unwrap(),
        String::from_utf8(stderr).unwrap(),
    )
}

fn assert_start_reaches_installation_check(command: &Command) {
    let (code, stdout, stderr) = invoke_without_an_installation(command);
    assert_eq!(code, 3, "{stdout}{stderr}");
    assert!(stderr.is_empty(), "{stderr}");
    let reply: Value = serde_json::from_str(&stdout).unwrap();
    assert_eq!(reply["command"], "service start");
    assert_eq!(reply["error"]["code"], "installation_not_found");
    assert_eq!(
        service_start_error(&stdout, &stderr),
        reply["error"]["message"]
    );
}

#[test]
fn automatic_setup_start_reaches_the_public_service_handler() {
    let command = airk_service::setup_role::automatic_start_command(Command::new("airk"));
    let arguments: Vec<_> = command.get_args().collect();
    assert!(arguments.contains(&std::ffi::OsStr::new("--unless-stopped")));
    assert_start_reaches_installation_check(&command);
}

#[test]
fn manual_start_commands_reach_the_public_service_handlers() {
    let [status, start] = manual_service_commands(Path::new("airk"));
    let (code, stdout, stderr) = invoke_without_an_installation(&status);
    assert_eq!(code, 0, "{stdout}{stderr}");
    assert!(stderr.is_empty(), "{stderr}");
    let data = service_data(&stdout, "service status").unwrap();
    assert_eq!(data["installation"]["state"], "not_found");
    assert_eq!(data["service"]["state"], "unknown");
    assert!(
        !start
            .get_args()
            .any(|argument| argument == "--unless-stopped")
    );
    assert_start_reaches_installation_check(&start);
}
