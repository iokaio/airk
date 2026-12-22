// SPDX-License-Identifier: Apache-2.0
//! Predecessor hook commands leave private profiles and control roots alone.
use airk_ipc::test_support::PrivateTempDir;
use anyhow::{Context, Result};
use serde_json::{Value, json};
use std::fs;
use std::{
    path::{Path, PathBuf},
    process::Command,
    time::Duration,
};

/// One private project folder, never a user's own configuration.
struct Editable {
    _temp: PrivateTempDir,
    path: PathBuf,
}

impl Editable {
    fn new() -> Self {
        let temp = PrivateTempDir::new().unwrap();
        let path = temp.path().canonicalize().unwrap();
        let path = PathBuf::from(
            path.to_str()
                .unwrap()
                .strip_prefix(r"\\?\")
                .unwrap_or(path.to_str().unwrap()),
        );
        Self { _temp: temp, path }
    }

    fn path(&self) -> &Path {
        &self.path
    }
}

#[test]
fn retired_hook_commands_leave_every_profile_unchanged() -> Result<()> {
    let profiles = [Editable::new(), Editable::new(), Editable::new()];
    let files = [
        profiles[0].path().join("settings.json"),
        profiles[1].path().join("hooks.json"),
        profiles[2].path().join("settings.json"),
    ];
    let original = b"{\"hooks\":{},\"other\":true}\n";
    for file in &files {
        fs::write(file, original)?;
    }
    for action in ["install", "repair", "remove", "status"] {
        let output = Command::new(env!("CARGO_BIN_EXE_airk"))
            .env("CLAUDE_CONFIG_DIR", profiles[0].path())
            .env("CODEX_HOME", profiles[1].path())
            .env("COPILOT_HOME", profiles[2].path())
            .env_remove("AIRK_PROCESS_DIAGNOSTICS")
            .args(["--output", "json", "agents", "hooks", action])
            .output()?;
        assert_eq!(output.status.code(), Some(2), "{output:?}");
        let reply: Value = serde_json::from_slice(&output.stdout)?;
        assert_eq!(reply["error"]["code"], "command_removed");
        for (file, profile) in files.iter().zip(&profiles) {
            assert_eq!(fs::read(file)?, original);
            assert!(!profile.path().join(".airk").exists());
        }
    }
    Ok(())
}

/// Run the installed command's argument shape, with only the control root redirected.
fn run_hook(
    control: &Path,
    client: &str,
    event: &str,
    input: &Value,
) -> Result<std::process::Output> {
    use std::{io::Write, process::Stdio};

    let mut command = Command::new(env!("CARGO_BIN_EXE_airk"));
    command
        .arg("--service-runtime-dir")
        .arg(control)
        .args(["hook", client]);
    if client == "copilot" {
        command.arg(event);
    }
    let mut child = command
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()?;
    let write = child
        .stdin
        .take()
        .context("hook stdin")?
        .write_all(input.to_string().as_bytes());
    if let Err(error) = write
        && error.kind() != std::io::ErrorKind::BrokenPipe
    {
        return Err(error.into());
    }
    Ok(child.wait_with_output()?)
}

fn hook_payload(client: &str, event: &str) -> Value {
    if client == "copilot" {
        json!({
            "sessionId": "fixture-session", "cwd": "C:/fixture", "source": "new",
            "toolName": "view", "toolArgs": {"path": "src/lib.rs"},
            "prompt": "Fix the timeout in src/net/SocketFactory.cs using sk_live_HookCanary",
        })
    } else {
        json!({
            "session_id": "fixture-session", "cwd": "C:/fixture", "source": "startup",
            "hook_event_name": event, "tool_name": "Bash", "tool_use_id": "fixture-tool",
            "tool_input": {"command": "cargo test example"}, "is_interrupt": false,
            "error": "Exit code 101",
            "prompt": "Fix the timeout in src/net/SocketFactory.cs using sk_live_HookCanary",
        })
    }
}

fn assert_silent(output: std::process::Output) {
    assert_eq!(output.status.code(), Some(0), "{output:?}");
    assert!(output.stdout.is_empty(), "{output:?}");
    assert!(output.stderr.is_empty(), "{output:?}");
}

#[test]
fn registered_hook_commands_are_silent_when_the_service_is_down() -> Result<()> {
    let control = Editable::new();
    let codex = [
        "SessionStart",
        "SubagentStart",
        "UserPromptSubmit",
        "PreToolUse",
        "PostToolUse",
        "PreCompact",
        "SessionEnd",
    ];
    let claude = [
        "SessionStart",
        "SubagentStart",
        "UserPromptSubmit",
        "PreToolUse",
        "PostToolUse",
        "PostToolUseFailure",
        "PreCompact",
        "SessionEnd",
    ];
    for (client, events) in [
        ("claude-code", &claude[..]),
        ("codex", &codex[..]),
        (
            "copilot",
            &[
                "sessionStart",
                "subagentStart",
                "userPromptSubmitted",
                "postToolUse",
                "preCompact",
                "sessionEnd",
            ][..],
        ),
    ] {
        for event in events {
            assert_silent(run_hook(
                control.path(),
                client,
                event,
                &hook_payload(client, event),
            )?);
        }
    }
    Ok(())
}

#[tokio::test]
async fn retired_hook_callbacks_do_not_contact_a_reachable_control_listener() -> Result<()> {
    use airk_ipc::endpoint::{Listener, endpoint};

    let control = Editable::new();
    let mut listener = Listener::bind(&endpoint(control.path(), "control")?)?;
    for (client, event) in [
        ("claude-code", "UserPromptSubmit"),
        ("codex", "UserPromptSubmit"),
        ("copilot", "userPromptSubmitted"),
    ] {
        let root = control.path().to_owned();
        let callback = tokio::task::spawn_blocking(move || {
            run_hook(&root, client, event, &hook_payload(client, event))
        });
        tokio::time::timeout(Duration::from_secs(8), async {
            tokio::select! {
                biased;
                incoming = listener.accept() => anyhow::bail!("retired hook reached the control listener: {}", incoming.is_ok()),
                output = callback => {
                    assert_silent(output??);
                    Ok::<_, anyhow::Error>(())
                }
            }
        }).await??;
    }
    Ok(())
}
