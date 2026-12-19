// SPDX-License-Identifier: Apache-2.0
//! Exact removal through the actual CLI; explicit control roots need no installed pointer.
use airk_ipc::test_support::PrivateTempDir;
use anyhow::{Context, Result};
use serde_json::{Value, json};
use std::fs;
use std::{
    path::{Path, PathBuf},
    process::Command,
    time::Duration,
};

/// Existing-file edits exercise actual native retention eligibility. These
/// newly created fixture paths never adopt or change a user's configuration.
struct Editable {
    _temp: PrivateTempDir,
    path: PathBuf,
}

impl Editable {
    fn private() -> Self {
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

    fn new() -> Self {
        let fixture = Self::private();
        fixture.git(&["init", "--quiet", "--template="]);
        let excludes = fixture.path.join("empty-excludes");
        std::fs::write(&excludes, b"").unwrap();
        fixture.git(&["config", "core.excludesFile", excludes.to_str().unwrap()]);
        std::fs::write(fixture.path.join(".gitignore"), b".airk/\n").unwrap();
        std::fs::write(fixture.path.join("package.json"), br#"{"name":"airk-exact-entry-fixture","version":"0.0.0","packageManager":"npm@11.12.1","files":["payload"],"main":"payload/main.js"}"#).unwrap();
        std::fs::create_dir(fixture.path.join("payload")).unwrap();
        std::fs::write(fixture.path.join("payload/main.js"), b"fixture\n").unwrap();
        fixture
    }

    fn path(&self) -> &Path {
        &self.path
    }

    fn git(&self, arguments: &[&str]) {
        use airk_process::bounded_command::{Invocation, execute_with_timeout};
        let git = std::env::split_paths(&std::env::var_os("PATH").expect("fixture Git PATH"))
            .map(|directory| directory.join(if cfg!(windows) { "git.exe" } else { "git" }))
            .find(|path| path.is_absolute() && path.is_file())
            .expect("retained-edit integration fixtures require Git")
            .canonicalize()
            .unwrap();
        let mut args = vec![
            "--no-optional-locks",
            "-c",
            "core.fsmonitor=false",
            "-C",
            self.path.to_str().unwrap(),
        ];
        args.extend_from_slice(arguments);
        let output =
            execute_with_timeout(&Invocation::new(git, &args), Duration::from_secs(5)).unwrap();
        assert!(
            output.success,
            "isolated fixture Git setup failed: {}",
            output.text
        );
    }
}

fn command(project: &Path, action: &str, selectors: &[Value]) -> std::process::Output {
    let mut command = Command::new(env!("CARGO_BIN_EXE_airk"));
    command
        .args(["--output", "json", "agents", action, "--runtime-dir"])
        .arg(project.join("missing-control"))
        .arg("--project-folder")
        .arg(project)
        .arg("--no-user")
        .env_remove("AIRK_ERROR_FORMAT")
        // Opt-in process diagnostics write airk-process: lines to stderr. These
        // fixtures assert the native reply alone, so they never inherit them.
        .env_remove("AIRK_PROCESS_DIAGNOSTICS");
    for selector in selectors {
        command.arg("--entry").arg(selector.to_string());
    }
    command.output().expect("actual airk process")
}

fn listed(project: &Path) -> Vec<Value> {
    let output = command(project, "list", &[]);
    assert!(output.status.success(), "list: {output:?}");
    let report: Value = serde_json::from_slice(&output.stdout).expect("native list report");
    report["entries"]
        .as_array()
        .expect("complete entries")
        .clone()
}

fn selected(entries: &[Value], key: &str) -> Value {
    let matches: Vec<_> = entries
        .iter()
        .filter(|entry| entry["serverKey"] == key)
        .collect();
    assert_eq!(matches.len(), 1, "exact native entry {key}");
    matches[0].clone()
}

#[test]
fn exact_entry_cli_removes_only_selected_rows_across_agent_files() {
    if !airk_ipc::test_support::enter_isolated_git_test() {
        return;
    }
    let project = Editable::new();
    let files = [
        (
            ".mcp.json",
            "{\n  \"mcpServers\": {\n    \"airk-retired-claude\": {\"command\":\"airk\"},\n    \"airk-keep\": { \"command\" : \"airk\", \"args\" : [\"keep\"] }\n  },\n  \"policy\": true\n}\n",
        ),
        (
            ".vscode/mcp.json",
            "{\n  \"servers\": {\n    \"airk-retired-copilot\": {\"command\":\"airk\"},\n    \"airk-keep\": { \"command\" : \"airk\", \"args\" : [\"keep\"] }\n  },\n  \"policy\": true\n}\n",
        ),
        (
            ".codex/config.toml",
            "# retained policy\napproval_policy = \"on-request\"\n\n[mcp_servers.airk-retired-codex]\ncommand = \"airk\"\n\n[mcp_servers.airk-keep]\ncommand  =  \"airk\"\nargs = [\"keep\"]\n",
        ),
    ];
    for (name, source) in &files {
        let file = project.path().join(name);
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(file, source).unwrap();
    }
    let entries = listed(project.path());
    assert_eq!(entries.len(), 6);
    let selectors = [
        "airk-retired-claude",
        "airk-retired-copilot",
        "airk-retired-codex",
    ]
    .map(|key| selected(&entries, key));
    let output = command(project.path(), "remove", &selectors);
    assert!(output.status.success(), "selected removal: {output:?}");
    let result: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(result["actions"].as_array().unwrap().len(), 3);
    for action in result["actions"].as_array().unwrap() {
        assert_eq!(action["changed"], true);
        assert!(action["error"].is_null());
    }
    for (name, before) in &files {
        let after = std::fs::read_to_string(project.path().join(name)).unwrap();
        let retained = if name.ends_with("toml") {
            "[mcp_servers.airk-keep]\ncommand  =  \"airk\"\nargs = [\"keep\"]\n"
        } else {
            "\"airk-keep\": { \"command\" : \"airk\", \"args\" : [\"keep\"] }"
        };
        assert!(before.contains(retained));
        assert!(
            after.contains(retained),
            "unselected bytes in {name}: {after}"
        );
        assert!(
            !after.contains("airk-retired-"),
            "selected row in {name}: {after}"
        );
        assert!(after.contains("policy"));
    }
    assert!(!project.path().join("missing-control").exists());
}

#[test]
fn exact_entry_cli_prevalidates_the_whole_batch_before_writing() {
    if !airk_ipc::test_support::enter_isolated_git_test() {
        return;
    }
    let project = Editable::new();
    let file = project.path().join(".mcp.json");
    let original =
        "{\"mcpServers\":{\"airk-a\":{\"command\":\"airk\"},\"airk-b\":{\"command\":\"airk\"}}}\n";
    std::fs::write(&file, original).unwrap();
    let entries = listed(project.path());
    let first = selected(&entries, "airk-a");
    let second = selected(&entries, "airk-b");
    let mut missing = second.clone();
    missing["serverKey"] = "airk-absent".into();
    let mut outside = second.clone();
    outside["file"] = project
        .path()
        .join("not-enumerated.json")
        .to_string_lossy()
        .into_owned()
        .into();
    let mut changed = second.clone();
    changed["command"] = "another-airk".into();
    for (name, targets) in [
        ("duplicate", vec![first.clone(), first.clone()]),
        ("missing", vec![first.clone(), missing]),
        ("out of scope", vec![first.clone(), outside]),
        ("changed", vec![first.clone(), changed]),
    ] {
        let output = command(project.path(), "remove", &targets);
        assert!(!output.status.success(), "{name}: {output:?}");
        assert_eq!(std::fs::read_to_string(&file).unwrap(), original, "{name}");
    }
}

#[test]
fn exact_entry_cli_preserves_a_shared_copilot_credential_input_until_last_reference() {
    if !airk_ipc::test_support::enter_isolated_git_test() {
        return;
    }
    let project = Editable::new();
    let file = project.path().join(".vscode/mcp.json");
    std::fs::create_dir_all(file.parent().unwrap()).unwrap();
    let source = r#"{
  "servers": {
    "airk-remove": {"type":"http","url":"https://127.0.0.1:62133/mcp","headers":{"Authorization":"Bearer ${input:airkToken_11111111111111111111111111111111}"}},
    "airk-retain": {"type":"http","url":"https://127.0.0.1:62133/mcp","headers":{"Authorization":"Bearer ${input:airkToken_11111111111111111111111111111111}"}}
  },
  "inputs": [{"id":"airkToken_11111111111111111111111111111111","type":"command","command":"airk.httpCredential","args":{"connection_id":"11111111111111111111111111111111"}}]
}
"#;
    std::fs::write(&file, source).unwrap();
    let entries = listed(project.path());
    assert_eq!(entries.len(), 2);
    let output = command(
        project.path(),
        "remove",
        &[selected(&entries, "airk-remove")],
    );
    assert!(output.status.success(), "first removal: {output:?}");
    let after = std::fs::read_to_string(&file).unwrap();
    assert!(after.contains("airk-retain"));
    assert!(after.contains("\"command\":\"airk.httpCredential\""));
    let entries = listed(project.path());
    let output = command(
        project.path(),
        "remove",
        &[selected(&entries, "airk-retain")],
    );
    assert!(output.status.success(), "last removal: {output:?}");
    assert!(
        !std::fs::read_to_string(&file)
            .unwrap()
            .contains("airkToken_")
    );
}

#[test]
fn exact_entry_cli_keeps_partial_action_receipts_and_refused_source() {
    if !airk_ipc::test_support::enter_isolated_git_test() {
        return;
    }
    let project = Editable::new();
    let claude = project.path().join(".mcp.json");
    let original = r#"{"mcpServers":{"airk-first":{"command":"airk"}}}"#;
    std::fs::write(&claude, original).unwrap();
    let copilot = project.path().join(".vscode/mcp.json");
    std::fs::create_dir_all(copilot.parent().unwrap()).unwrap();
    let conflicting = r#"{"servers":{"airk-second":{"type":"http","url":"https://127.0.0.1:62133/mcp","headers":{"Authorization":"Bearer ${input:airkToken_11111111111111111111111111111111}"}}},"inputs":[{"id":"airkToken_11111111111111111111111111111111","type":"promptString"}]}"#;
    std::fs::write(&copilot, conflicting).unwrap();
    let entries = listed(project.path());
    let first = selected(&entries, "airk-first");
    let second = selected(&entries, "airk-second");
    let output = command(project.path(), "remove", &[first.clone(), second.clone()]);
    assert!(
        output.status.success(),
        "existing partial-result transport: {output:?}"
    );
    let mut result: Value = serde_json::from_slice(&output.stdout).unwrap();
    let recovery = result["actions"][0]
        .as_object_mut()
        .unwrap()
        .remove("recovery")
        .expect("the changed file has a recovery copy");
    let copy = Path::new(recovery["path"].as_str().unwrap());
    assert!(copy.is_absolute());
    assert!(copy.starts_with(project.path().join(".airk/agent-edits/v1")));
    assert_eq!(fs::read_to_string(copy).unwrap(), original);
    let actions = result["actions"].as_array().unwrap();
    assert_eq!(actions.len(), 2);
    assert_eq!(
        result,
        json!({"schema": 1, "actions": [
        {"file": first["file"], "serverKey": "airk-first", "connectionId": null, "changed": true, "error": null},
        {"file": second["file"], "serverKey": "airk-second", "connectionId": "11111111111111111111111111111111", "changed": null,
            "error": "Conflicting AIRK credential input; existing configuration preserved."}
    ], "blockers": []})
    );
    assert_eq!(actions[0]["serverKey"], "airk-first");
    assert_eq!(actions[0]["changed"], true);
    assert!(actions[0]["error"].is_null());
    assert_eq!(actions[1]["serverKey"], "airk-second");
    assert!(actions[1]["changed"].is_null());
    assert!(
        actions[1]["error"]
            .as_str()
            .unwrap()
            .contains("Conflicting AIRK credential input")
    );
    assert!(
        !std::fs::read_to_string(claude)
            .unwrap()
            .contains("airk-first")
    );
    assert_eq!(std::fs::read_to_string(copilot).unwrap(), conflicting);
}

/// A valid selector is not authority to retain an arbitrary complete file.
/// Shared parents and private targets without proven Git/npm exclusions refuse.
#[test]
fn exact_entry_cli_refuses_shared_or_unreviewed_whole_file_retention() {
    if !airk_ipc::test_support::enter_isolated_git_test() {
        return;
    }
    #[cfg(windows)]
    let shared_refusals = [
        "Automatic config editing was refused; apply the edit manually: parent grants foreign mutation",
        "Automatic config editing was refused; apply the edit manually: private object grants foreign access",
    ];
    #[cfg(unix)]
    let shared_refusals = [
        "Automatic config editing was refused; apply the edit manually: parent permits foreign mutation",
    ];
    for private in [false, true] {
        let temporary = tempfile::tempdir().unwrap();
        let canonical = if cfg!(unix) {
            temporary.path().canonicalize().unwrap()
        } else {
            temporary.path().to_path_buf()
        };
        let project = if private {
            let directory = canonical.join("private-without-git-or-package");
            airk_ipc::endpoint::prepare_root(&directory).unwrap();
            directory
        } else {
            canonical
        };
        std::fs::write(project.join("Cargo.toml"), "[package]\n").unwrap();
        let file = project.join(".mcp.json");
        let original = b"{\"mcpServers\":{\"airk-refused\":{\"command\":\"airk\"}},\"unrelatedSecret\":\"fictional-private-field\"}\n";
        std::fs::write(&file, original).unwrap();
        let selector = selected(&listed(&project), "airk-refused");
        let output = command(&project, "remove", std::slice::from_ref(&selector));
        assert!(
            output.status.success(),
            "partial-result transport: {output:?}"
        );
        assert!(output.stderr.is_empty(), "{output:?}");
        let result: Value = serde_json::from_slice(&output.stdout).unwrap();
        let error = result["actions"][0]["error"]
            .as_str()
            .expect("retention refusal detail");
        let packaging_refusal = error.contains("Package marker ") && error.contains("Cargo.toml");
        // A shared parent can refuse before checking the package marker.
        assert!(
            packaging_refusal || !private && shared_refusals.contains(&error),
            "unexpected native refusal for {project:?}: {result}"
        );
        assert_eq!(
            result,
            json!({"schema":1,"actions":[{
            "file":selector["file"],"serverKey":"airk-refused","connectionId":null,
            "changed":null,"error":error,"reason":"recovery_copy_unavailable"
        }],"blockers":[]})
        );
        assert_eq!(std::fs::read(&file).unwrap(), original);
        assert!(!project.join(".airk").exists());
        assert!(!project.join("missing-control").exists());
    }
}

fn hook_action(
    homes: [&Path; 3],
    control: &Path,
    client: Option<&str>,
    action: &str,
) -> Result<Value> {
    let mut ctl = Command::new(env!("CARGO_BIN_EXE_airk"));
    // D8 rejects inherited Git controls. The child exercises the local fixture policy.
    for (key, _) in std::env::vars_os() {
        if key.to_string_lossy().starts_with("GIT_") {
            ctl.env_remove(key);
        }
    }
    ctl.env_remove("AIRK_ERROR_FORMAT")
        .env_remove("AIRK_PROCESS_DIAGNOSTICS")
        .env("CLAUDE_CONFIG_DIR", homes[0])
        .env("CODEX_HOME", homes[1])
        .env("COPILOT_HOME", homes[2])
        .args([
            "--output",
            "json",
            "agents",
            "hooks",
            "--development",
            "--runtime-dir",
        ])
        .arg(control)
        .arg(action);
    if let Some(client) = client {
        ctl.args(["--client", client]);
    }
    let output = ctl.output()?;
    anyhow::ensure!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    serde_json::from_slice(&output.stdout)
        .with_context(|| format!("invalid {client:?} hook {action} response: {output:?}"))
}

#[test]
fn hook_install_and_repair_leave_every_profile_unchanged() -> Result<()> {
    let profiles = [
        Editable::private(),
        Editable::private(),
        Editable::private(),
    ];
    let homes = profiles.each_ref().map(Editable::path);
    let control = Editable::private();
    for (index, client, name) in [
        (0, "claude", "settings.json"),
        (1, "codex", "hooks.json"),
        (2, "copilot", "settings.json"),
    ] {
        let file = homes[index].join(name);
        let original = b"{\"hooks\":{},\"other\":true}\n";
        fs::write(&file, original)?;
        for action in ["install", "repair"] {
            let error = hook_action(homes, control.path(), Some(client), action).unwrap_err();
            let refusal: Value = serde_json::from_str(&error.to_string())?;
            assert_eq!(refusal["code"], "operation_failed");
            assert!(
                refusal["message"]
                    .as_str()
                    .unwrap()
                    .contains("have been retired")
            );
            assert_eq!(fs::read(&file)?, original);
            assert!(!homes[index].join(".airk").exists());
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
    let control = Editable::private();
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

    let control = Editable::private();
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
