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
fn hook_install_refuses_profiles_in_worktrees_with_unsupported_packaging() -> Result<()> {
    if !airk_ipc::test_support::enter_isolated_git_test() {
        return Ok(());
    }
    let profiles = [Editable::new(), Editable::new(), Editable::new()];
    let homes = profiles.each_ref().map(Editable::path);
    let control = tempfile::tempdir()?;
    for (idx, client, name) in [
        (0, "claude", "settings.json"),
        (1, "codex", "hooks.json"),
        (2, "copilot", "settings.json"),
    ] {
        let file = homes[idx].join(name);
        fs::write(&file, "{}")?;
        fs::write(homes[idx].join("Cargo.toml"), "[package]\n")?;
        let error = hook_action(homes, control.path(), Some(client), "install").unwrap_err();
        let refusal: Value = serde_json::from_str(&error.to_string())
            .with_context(|| format!("invalid {client} hook install refusal: {error:#}"))?;
        assert_eq!(refusal["code"], "agent_config_edit_refused", "{refusal}");
        let message = refusal["message"].as_str().unwrap();
        assert!(
            message.contains("Package marker ") && message.contains("Cargo.toml"),
            "{message}"
        );
        assert_eq!(fs::read_to_string(&file)?, "{}");
        assert!(!homes[idx].join(".airk").exists());
    }
    Ok(())
}

/// `agents hooks install|status|remove` on real files in temporary Claude Code, Codex and Copilot
/// profiles (decision A7): other settings and hooks survive, a second install changes nothing, and
/// remove takes out only AIRK's entries. Every run points all three clients' folders at temporary
/// ones, so the user's own configuration is never read or written.
#[test]
fn hook_entries_are_installed_reported_and_removed_in_a_temporary_profile() -> Result<()> {
    if !airk_ipc::test_support::enter_isolated_git_test() {
        return Ok(());
    }
    let (profile, codex_home, copilot_home) = (Editable::new(), Editable::new(), Editable::new());
    let control = tempfile::tempdir()?;
    let settings = profile.path().join("settings.json");
    fs::write(
        &settings,
        "{\n  \"model\": \"sonnet\",\n  \"hooks\": {\n    \"Stop\": [{\"hooks\": [{\"type\": \"command\", \"command\": \"notify\"}]}]\n  }\n}\n",
    )?;
    let copilot_settings = copilot_home.path().join("settings.json");
    fs::write(&copilot_settings, "{\n  \"model\": \"auto\"\n}\n")?;
    let run_for = |client: Option<&str>, action: &str| {
        hook_action(
            [profile.path(), codex_home.path(), copilot_home.path()],
            control.path(),
            client,
            action,
        )
    };
    let run = |action: &str| run_for(Some("claude"), action);
    let files = || -> Result<Vec<Option<String>>> {
        [
            settings.clone(),
            codex_home.path().join("hooks.json"),
            copilot_settings.clone(),
        ]
        .iter()
        .map(|file| match fs::read_to_string(file) {
            Ok(text) => Ok(Some(text)),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(error) => Err(error.into()),
        })
        .collect()
    };
    // Repair and remove change nothing where AIRK has no entries: an install or upgrade never adds
    // hooks for a user who did not connect, and an uninstall leaves other hooks alone. Without
    // --client (what the installer runs) every client is listed.
    let before = files()?;
    let repaired = run("repair")?;
    assert_eq!(
        (repaired["changed"].clone(), repaired["reason"].clone()),
        (
            serde_json::json!(false),
            serde_json::json!("no AIRK hook entries to repair")
        )
    );
    let all = run_for(None, "repair")?;
    let clients: Vec<_> = all["clients"]
        .as_array()
        .context("clients")?
        .iter()
        .map(|row| (row["client"].clone(), row["changed"].clone()))
        .collect();
    assert_eq!(
        clients,
        ["claude", "codex", "copilot"]
            .map(|client| (serde_json::json!(client), serde_json::json!(false)))
    );
    assert_eq!(run("remove")?["changed"], false);
    assert_eq!(
        run_for(None, "remove")?["clients"].as_array().map(Vec::len),
        Some(3)
    );
    assert_eq!(files()?, before);
    assert_eq!(run("install")?["changed"], true);
    let installed: serde_json::Value = serde_json::from_str(&fs::read_to_string(&settings)?)?;
    assert_eq!(installed["model"], "sonnet");
    assert_eq!(
        installed["hooks"]["Stop"][0]["hooks"][0]["command"],
        "notify"
    );
    assert!(
        installed["hooks"]["PostToolUse"][0]["hooks"][0]["command"]
            .as_str()
            .is_some_and(
                |command| command.ends_with(" hook claude-code") && !command.contains('\\')
            )
    );
    assert_eq!(run("install")?["changed"], false);
    let status = run("status")?;
    assert!(
        status["events"]
            .as_array()
            .context("events")?
            .iter()
            .all(|e| e["installed"] == true && e["current"] == true)
    );
    // Codex: a new hooks.json with both shell commands and no context limit.
    let codex = run_for(Some("codex"), "install")?;
    assert_eq!(codex["changed"], true);
    assert!(
        codex["trust"]
            .as_str()
            .is_some_and(|note| note.contains("/hooks"))
    );
    let codex_file: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(codex_home.path().join("hooks.json"))?)?;
    let start = &codex_file["hooks"]["SessionStart"][0]["hooks"][0];
    assert!(
        start["command"]
            .as_str()
            .is_some_and(|c| c.ends_with(" hook codex"))
    );
    assert!(
        start["commandWindows"]
            .as_str()
            .is_some_and(|c| c.starts_with("& \"") && c.ends_with(" hook codex"))
    );
    assert!(start.get("additionalContextLimit").is_none());
    assert_eq!(run_for(Some("codex"), "install")?["changed"], false);
    // Copilot: its settings.json keeps the user's settings and gains one entry per event.
    assert_eq!(run_for(Some("copilot"), "install")?["changed"], true);
    let copilot: serde_json::Value = serde_json::from_str(&fs::read_to_string(&copilot_settings)?)?;
    assert_eq!(copilot["model"], "auto");
    assert!(
        copilot["hooks"]["postToolUse"][0]["powershell"]
            .as_str()
            .is_some_and(|c| c.ends_with(" hook copilot postToolUse"))
    );
    assert!(copilot["hooks"].get("preToolUse").is_none());
    // Repair without --client finds every client's entries current; remove takes all of them out.
    let repaired = run_for(None, "repair")?;
    assert!(
        repaired["clients"]
            .as_array()
            .context("clients")?
            .iter()
            .all(|row| row["changed"] == false)
    );
    let removed = run_for(None, "remove")?;
    assert!(
        removed["clients"]
            .as_array()
            .context("clients")?
            .iter()
            .all(|row| row["changed"] == true)
    );
    let removed: serde_json::Value = serde_json::from_str(&fs::read_to_string(&settings)?)?;
    assert_eq!(
        removed,
        serde_json::json!({"model": "sonnet", "hooks": {"Stop": [{"hooks": [{"type": "command", "command": "notify"}]}]}})
    );
    let copilot: serde_json::Value = serde_json::from_str(&fs::read_to_string(&copilot_settings)?)?;
    assert_eq!(copilot, serde_json::json!({"model": "auto"}));
    let codex_file: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(codex_home.path().join("hooks.json"))?)?;
    assert_eq!(codex_file, serde_json::json!({}));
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
    child
        .stdin
        .take()
        .context("hook stdin")?
        .write_all(input.to_string().as_bytes())?;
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
async fn registered_hook_commands_ignore_legacy_context_and_version_mismatch() -> Result<()> {
    use airk_core::{
        agent_assist::hook::HookReply,
        identity::Incarnation,
        service::{BrokerStatus, ControlResponse, PROTOCOL_VERSION, QueryAllowance, ServiceHealth},
        service_logs::LogTelemetry,
    };
    use airk_ipc::endpoint::{Listener, current_user, endpoint, read_message, write_message};

    let wait = Duration::from_secs(8);
    let control = Editable::private();
    let mut listener = Listener::bind(&endpoint(control.path(), "control")?)?;
    let session = Incarnation::from_bytes([4; 16]);
    for (client, event) in [
        ("claude-code", "UserPromptSubmit"),
        ("codex", "UserPromptSubmit"),
        ("copilot", "userPromptSubmitted"),
    ] {
        for reply in [
            ControlResponse::AgentHook {
                reply: HookReply::added("legacy context canary".into()),
            },
            ControlResponse::Incompatible {
                protocol: PROTOCOL_VERSION + 1,
            },
            ControlResponse::Health {
                observation: Box::new(ServiceHealth {
                    catalog_clock: None,
                    storage_formats: None,
                    build: None,
                    build_error: None,
                    previous_exit: None,
                    logs: LogTelemetry {
                        available: false,
                        dropped_records: 0,
                        write_failures: 0,
                    },
                    version: "mismatched-hook-fixture-version".into(),
                    protocol: PROTOCOL_VERSION,
                    instance: session,
                    process_id: std::process::id(),
                    executable_sha256: "1".repeat(64),
                    runtime_sha256: None,
                    user: current_user()?,
                    uptime_ms: 0,
                    policy: BrokerStatus {
                        service: session,
                        accepting: true,
                        projects: 0,
                        draining_projects: 0,
                        pending_connections: 0,
                        allocated: QueryAllowance {
                            concurrent_queries: 0,
                            response_bytes: 0,
                        },
                        active_queries: 0,
                        reserved_response_bytes: 0,
                    },
                }),
            },
        ] {
            let root = control.path().to_owned();
            let child = tokio::task::spawn_blocking(move || {
                run_hook(&root, client, event, &hook_payload(client, event))
            });
            let serve = async {
                let mut stream = tokio::time::timeout(wait, listener.accept()).await??;
                let request: Value = read_message(&mut stream, wait)
                    .await?
                    .context("hook request")?;
                let hook = &request["method"]["agent_hook"]["event"];
                assert_eq!(hook["session"], "fixture-session");
                assert_eq!(hook["event"], json!({"kind": "user_prompt_submit"}));
                assert!(!request.to_string().contains("HookCanary"));
                write_message(&mut stream, &reply, wait).await?;
                Ok::<_, anyhow::Error>(())
            };
            let (output, served) = tokio::join!(child, serve);
            served?;
            assert_silent(output??);
        }
    }
    Ok(())
}
