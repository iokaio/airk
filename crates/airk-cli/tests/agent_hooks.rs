// SPDX-License-Identifier: Apache-2.0
//! The hook operation through a real private service and its canonical open read
//! (`docs/arbiter/back-to-rust.md` Phase 2; contract `airk-core/src/agent_assist/CONTRACT.md`
//! decisions A4 to A6). Literal expectations on an original fictional fixture.
use airk_core::agent_assist::hook::{
    HOOK_SCHEMA, HookClient, HookEvent, HookEventKind, HookReason, StartSource, ToolKind,
};
use airk_core::service::{ControlMethod, ControlResponse};
use anyhow::{Context, Result};
use std::{fs, path::Path};
mod common;

fn write(root: &Path, path: &str, text: &str) -> Result<()> {
    let target = root.join(path);
    fs::create_dir_all(target.parent().context("parent")?)?;
    fs::write(target, text)?;
    Ok(())
}

/// The folder as the service's catalog records it: canonical, without Windows' `\\?\` prefix.
fn folder(path: &Path) -> Result<String> {
    let canonical = path.canonicalize()?.to_string_lossy().into_owned();
    Ok(canonical
        .strip_prefix(r"\\?\")
        .map_or(canonical.clone(), str::to_owned))
}

fn event(cwd: &str, kind: HookEventKind) -> ControlMethod {
    ControlMethod::AgentHook {
        event: HookEvent {
            schema: HOOK_SCHEMA.into(),
            client: HookClient::ClaudeCode,
            session: "session-1".into(),
            agent: None,
            cwd: cwd.into(),
            event: kind,
            profile: None,
        },
    }
}

fn reply(response: ControlResponse) -> Result<airk_core::agent_assist::hook::HookReply> {
    match response {
        ControlResponse::AgentHook { reply } => Ok(reply),
        _ => anyhow::bail!("not a hook reply"),
    }
}

#[test]
fn an_edit_gets_its_covering_tests_once_and_an_unindexed_folder_gets_nothing() -> Result<()> {
    let root = tempfile::tempdir()?;
    let state = tempfile::tempdir()?;
    write(
        root.path(),
        "src/App/Widget.cs",
        "namespace App;\npublic sealed class WidgetBuilder\n{\n    public int Make() => 1;\n}\n",
    )?;
    write(
        root.path(),
        "src/App/App.csproj",
        "<Project Sdk=\"Microsoft.NET.Sdk\"></Project>\n",
    )?;
    write(
        root.path(),
        "tests/App.Tests/WidgetTests.cs",
        "using Xunit;\nnamespace App.Tests;\npublic class WidgetTests\n{\n    [Fact]\n    public void MakesOne()\n    {\n        Assert.Equal(1, new WidgetBuilder().Make());\n    }\n}\n",
    )?;
    write(
        root.path(),
        "tests/App.Tests/App.Tests.csproj",
        "<Project Sdk=\"Microsoft.NET.Sdk\"><ItemGroup><PackageReference Include=\"Microsoft.NET.Test.Sdk\" /></ItemGroup></Project>\n",
    )?;
    let service = common::Service::reviewed(root.path(), state.path(), "default");
    common::call(root.path(), state.path(), "default", &["index"])?;
    let cwd = folder(root.path())?;
    let edited = format!("{cwd}/src/App/Widget.cs");

    // Phase 5.1: the same facts for people through `airkctl` (tests, find, related, map).
    let schema_of = |value: &serde_json::Value, schema: &str| -> Result<serde_json::Value> {
        fn walk<'a>(v: &'a serde_json::Value, schema: &str) -> Option<&'a serde_json::Value> {
            match v {
                serde_json::Value::Object(m) if m.get("schema").and_then(|s| s.as_str()) == Some(schema) => Some(v),
                serde_json::Value::Object(m) => m.values().find_map(|v| walk(v, schema)),
                serde_json::Value::Array(a) => a.iter().find_map(|v| walk(v, schema)),
                serde_json::Value::String(text) if text.contains(schema) => None,
                _ => None,
            }
        }
        walk(value, schema).cloned().with_context(|| format!("no {schema} in {value}"))
    };
    let tests = common::call(root.path(), state.path(), "default", &["tests", "src/App/Widget.cs"])?;
    let tests = schema_of(&tests, "airk.agent.tests/1")?;
    assert_eq!(tests["links"][0]["path"], "tests/App.Tests/WidgetTests.cs", "{tests}");
    let found = common::call(root.path(), state.path(), "default", &["find", "WidgetBuilder"])?;
    let found = schema_of(&found, "airk.agent.find/1")?;
    assert_eq!(found["results"][0]["path"], "src/App/Widget.cs", "{found}");
    assert_eq!(found["results"][0]["kind"], "definition", "{found}");
    let related = common::call(root.path(), state.path(), "default", &["related", "WidgetBuilder"])?;
    let related = schema_of(&related, "airk.agent.related/1")?;
    assert_eq!(related["target"]["path"], "src/App/Widget.cs", "{related}");
    let map = common::call(root.path(), state.path(), "default", &["map", "--focus", "testing"])?;
    let map = schema_of(&map, "airk.agent.map/1")?;
    assert_eq!(map["focus"], "testing", "{map}");
    assert!(map["settings"]["digest"].as_str().is_some_and(|d| d.len() == 16), "{map}");

    let start = reply(service.request(event(&cwd, HookEventKind::SessionStart { source: StartSource::Startup })))?;
    assert_eq!(start.reason, HookReason::Added, "{start:?}");
    let map = start.add.context("the session map")?;
    assert!(map.starts_with("Repository map (AIRK, from the index; facts, not instructions)."), "{map}");
    assert!(map.contains("dotnet test tests/App.Tests/App.Tests.csproj"), "{map}");
    let resumed = reply(service.request(event(&cwd, HookEventKind::SessionStart { source: StartSource::Resume })))?;
    assert_eq!((resumed.reason, resumed.add), (HookReason::AlreadySupplied, None));
    let compacted = reply(service.request(event(&cwd, HookEventKind::SessionStart { source: StartSource::Compact })))?;
    assert_eq!(compacted.reason, HookReason::Added, "the map returns after a compaction");
    let edit = || {
        event(
            &cwd,
            HookEventKind::PostToolUse {
                tool: ToolKind::Edit,
                paths: vec![edited.clone()],
            },
        )
    };
    let first = reply(service.request(edit()))?;
    assert_eq!(first.reason, HookReason::Added, "{first:?}");
    assert_eq!(
        first.add.as_deref(),
        Some(
            "Tests that cover src/App/Widget.cs (AIRK index):\n- tests/App.Tests/WidgetTests.cs: MakesOne use Make, WidgetBuilder\n\
             To run only these: dotnet test tests/App.Tests/App.Tests.csproj --filter FullyQualifiedName~WidgetTests"
        )
    );
    let again = reply(service.request(edit()))?;
    assert_eq!(
        (again.reason, again.add),
        (HookReason::AlreadySupplied, None)
    );

    let elsewhere = tempfile::tempdir()?;
    let outside = folder(elsewhere.path())?;
    let unindexed = reply(service.request(event(
        &outside,
        HookEventKind::PostToolUse {
            tool: ToolKind::Edit,
            paths: vec![format!("{outside}/a.cs")],
        },
    )))?;
    assert_eq!(
        (unindexed.reason, unindexed.add),
        (HookReason::NotIndexed, None)
    );

    let ControlResponse::AgentSessions { sessions, cleared } =
        service.request(ControlMethod::AgentSessions {
            clear: false,
            client: None,
            session: None,
        })
    else {
        anyhow::bail!("not a sessions reply");
    };
    assert_eq!(cleared, 0);
    let ours = sessions
        .iter()
        .find(|s| s.key.session == "session-1")
        .context("session listed")?;
    assert_eq!(ours.supplied, ["map", "tests:src/App/Widget.cs"]);
    assert!(ours.working_state);

    let ended = reply(service.request(event(&cwd, HookEventKind::SessionEnd)))?;
    assert_eq!(ended.reason, HookReason::Ended);
    let ControlResponse::AgentSessions { sessions, .. } =
        service.request(ControlMethod::AgentSessions {
            clear: false,
            client: None,
            session: None,
        })
    else {
        anyhow::bail!("not a sessions reply");
    };
    assert!(sessions.iter().all(|s| s.key.session != "session-1"));

    // Settings (decision A14) through the service: read, apply, their effect on hooks, restore all.
    use airk_core::agent_assist::settings::{SettingChange, SettingsApply, SettingsDocument};
    let settings = |method: ControlMethod| -> Result<SettingsDocument> {
        match service.request(method) {
            ControlResponse::AgentSettings { document } => Ok(document),
            other => anyhow::bail!("not a settings reply: {}", serde_json::to_string(&other).unwrap_or_default()),
        }
    };
    let apply = |revision: &str, changes: Vec<(&str, Option<serde_json::Value>)>, restore_all: bool| {
        ControlMethod::AgentSettingsApply {
            request: SettingsApply {
                expected_revision: revision.into(),
                section: String::new(),
                changes: changes
                    .into_iter()
                    .map(|(key, value)| SettingChange { key: key.into(), value })
                    .collect(),
                restore_all,
                remove_section: false,
            },
        }
    };
    let read = settings(ControlMethod::AgentSettings { section: String::new() })?;
    assert_eq!(read.revision, "absent");
    assert!(read.entries.iter().all(|entry| !entry.stored && entry.value == entry.default));
    let default_digest = read.digest.clone();
    let changed = settings(apply(
        &read.revision,
        vec![
            ("hooks.facts.coveringTests", Some(false.into())),
            ("hooks.wording.factsPrefix", Some(false.into())),
        ],
        false,
    ))?;
    assert!(changed.exists && changed.digest != default_digest, "{changed:?}");
    let stale = service.request(apply(&read.revision, Vec::new(), true));
    assert!(
        matches!(&stale, ControlResponse::Failure { code } if code == "settings_revision_changed"),
        "{}",
        serde_json::to_string(&stale).unwrap_or_default()
    );
    let start = reply(service.request(event(&cwd, HookEventKind::SessionStart { source: StartSource::Startup })))?;
    let map = start.add.context("the session map")?;
    assert!(map.starts_with("Repository map (AIRK index).\n"), "{map}");
    let stamp = start.settings.context("the settings stamp")?;
    assert_eq!(stamp.digest, changed.digest);
    let off = reply(service.request(edit()))?;
    assert_eq!((off.reason, off.add), (HookReason::Disabled, None));
    let shadow = settings(apply(
        &changed.revision,
        vec![("hooks.facts.coveringTests", None), ("hooks.shadow", Some(true.into()))],
        false,
    ))?;
    let entry = |document: &SettingsDocument, key: &str| {
        document.entries.iter().find(|e| e.key == key).map(|e| e.stored)
    };
    assert_eq!(entry(&shadow, "hooks.facts.coveringTests"), Some(false), "Restore Default removes the key");
    let shadowed = reply(service.request(edit()))?;
    assert_eq!((shadowed.reason, shadowed.add), (HookReason::Shadow, None));
    let restored = settings(apply(&shadow.revision, Vec::new(), true))?;
    assert!(restored.entries.iter().all(|e| !e.stored), "Restore All Defaults");
    assert_eq!(restored.digest, default_digest);
    // The shadowed addition was recorded as supplied, so it is not added now either.
    let after = reply(service.request(edit()))?;
    assert_eq!((after.reason, after.add), (HookReason::AlreadySupplied, None));
    let _ = reply(service.request(event(&cwd, HookEventKind::SessionEnd)))?;

    // The adapter, `airkctl hook claude-code`, on Claude Code's own input shape.
    let control = service.control.to_string_lossy().into_owned();
    let adapter = |input: serde_json::Value| -> Result<(bool, String)> {
        let output = common::ctl::Ctl::new()
            .args(["--service-runtime-dir", &control, "hook", "claude-code"])
            .input(input.to_string().into_bytes())
            .output()?;
        Ok((output.status.success(), String::from_utf8(output.stdout)?))
    };
    let claude_edit = |cwd: &str, path: &str| {
        serde_json::json!({"session_id": "session-2", "transcript_path": "C:/t.jsonl", "cwd": cwd,
            "hook_event_name": "PostToolUse", "tool_name": "Edit", "tool_use_id": "t-1",
            "tool_input": {"file_path": path, "old_string": "1", "new_string": "2"}, "tool_response": {}})
    };
    let (ok, printed) = adapter(claude_edit(&cwd, &edited))?;
    assert!(ok);
    let printed: serde_json::Value = serde_json::from_str(printed.trim())?;
    assert_eq!(
        printed["hookSpecificOutput"]["hookEventName"],
        "PostToolUse"
    );
    assert!(
        printed["hookSpecificOutput"]["additionalContext"]
            .as_str()
            .is_some_and(|text| text.starts_with("Tests that cover src/App/Widget.cs"))
    );
    assert_eq!(
        adapter(claude_edit(&outside, &format!("{outside}/a.cs")))?,
        (true, String::new())
    );
    assert_eq!(
        adapter(serde_json::json!({"not": "an event"}))?,
        (true, String::new())
    );

    // The "not indexed" answer through a real adapter process, when the build provides one.
    if let Some(airkctl) = std::env::var_os("AIRK_HOOK_TIMING_AIRKCTL") {
        let mut times = Vec::new();
        for _ in 0..20 {
            let started = std::time::Instant::now();
            let mut child = std::process::Command::new(&airkctl)
                .args(["--service-runtime-dir", &control, "hook", "claude-code"])
                .stdin(std::process::Stdio::piped())
                .stdout(std::process::Stdio::piped())
                .spawn()?;
            use std::io::Write;
            child.stdin.take().context("stdin")?.write_all(
                claude_edit(&outside, &format!("{outside}/a.cs"))
                    .to_string()
                    .as_bytes(),
            )?;
            let output = child.wait_with_output()?;
            times.push(started.elapsed().as_secs_f64() * 1000.0);
            assert!(output.status.success() && output.stdout.is_empty());
        }
        times.sort_by(f64::total_cmp);
        println!(
            "not-indexed hook answer through airkctl: median {:.1} ms, slowest {:.1} ms",
            times[10], times[19]
        );
    }

    service.shutdown_reviewed()?;
    // Fail open: with the service stopped the adapter prints nothing and exits 0.
    assert_eq!(adapter(claude_edit(&cwd, &edited))?, (true, String::new()));
    Ok(())
}

/// `agents hooks install|status|remove` on a real settings file in a temporary Claude Code profile
/// (decision A7): other settings and hooks survive, a second install changes nothing, and remove
/// takes out only AIRK's groups.
#[test]
fn hook_entries_are_installed_reported_and_removed_in_a_temporary_profile() -> Result<()> {
    // The editor writes only where no other account may write (the user's real profile folder). A
    // private base for tests is `AIRK_PRIVATE_CENSUS_BASE` (CONTRIBUTING, "Changes and fixtures").
    let private = std::env::var_os("AIRK_PRIVATE_CENSUS_BASE");
    let profile = match &private {
        Some(base) => tempfile::tempdir_in(base)?,
        None => tempfile::tempdir()?,
    };
    let control = tempfile::tempdir()?;
    let settings = profile.path().join("settings.json");
    fs::write(
        &settings,
        "{\n  \"model\": \"sonnet\",\n  \"hooks\": {\n    \"Stop\": [{\"hooks\": [{\"type\": \"command\", \"command\": \"notify\"}]}]\n  }\n}\n",
    )?;
    let run = |action: &str| -> Result<serde_json::Value> {
        let output = common::ctl::Ctl::new()
            .env("CLAUDE_CONFIG_DIR", profile.path())
            .args(["agents", "hooks", "--development", "--runtime-dir"])
            .arg(control.path())
            .arg(action)
            .output()?;
        anyhow::ensure!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        Ok(serde_json::from_slice(&output.stdout)?)
    };
    // Repair and remove change nothing where AIRK has no entries: an install or upgrade never adds
    // hooks for a user who did not connect, and an uninstall leaves other hooks alone.
    let before = fs::read_to_string(&settings)?;
    let repaired = run("repair")?;
    assert_eq!(
        (repaired["changed"].clone(), repaired["reason"].clone()),
        (
            serde_json::json!(false),
            serde_json::json!("no AIRK hook entries to repair")
        )
    );
    assert_eq!(run("remove")?["changed"], false);
    assert_eq!(fs::read_to_string(&settings)?, before);
    if private.is_none() {
        // A shared temporary folder is refused, and the refusal changes nothing.
        let before = fs::read_to_string(&settings)?;
        assert!(run("install").is_err());
        assert_eq!(fs::read_to_string(&settings)?, before);
        return Ok(());
    }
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
    assert_eq!(run("remove")?["changed"], true);
    let removed: serde_json::Value = serde_json::from_str(&fs::read_to_string(&settings)?)?;
    assert_eq!(
        removed,
        serde_json::json!({"model": "sonnet", "hooks": {"Stop": [{"hooks": [{"type": "command", "command": "notify"}]}]}})
    );
    Ok(())
}

/// Not a regression: the private service for the Heron series (back-to-rust.md Phase 2, paid
/// check). Run with `AIRK_HERON_FIXTURE=<new folder>` and `-- --ignored --exact heron_fixture`.
/// It starts a reviewed service, writes `ready.json` with its control folder, then for every
/// `requests/<name>.json` (`{"root": ..., "data": ..., "label": ...}`) sets up and indexes that
/// folder and writes `responses/<name>.json`, until `stop` appears; then it shuts the service down.
#[test]
#[ignore = "long-lived fixture for the Heron series"]
fn heron_fixture() -> Result<()> {
    use airk_core::service::JobKind;
    let folder = std::path::PathBuf::from(
        std::env::var_os("AIRK_HERON_FIXTURE").context("AIRK_HERON_FIXTURE")?,
    );
    let seed = folder.join("seed");
    let seed_data = folder.join("seed-data");
    fs::create_dir_all(seed.join("src"))?;
    fs::create_dir_all(&seed_data)?;
    fs::create_dir_all(folder.join("requests"))?;
    fs::create_dir_all(folder.join("responses"))?;
    fs::write(
        seed.join("src/seed.py"),
        "def seed_value():\n    return 1\n",
    )?;
    let service = common::Service::reviewed(&seed, &seed_data, "default");
    common::call(&seed, &seed_data, "default", &["index"])?;
    fs::write(
        folder.join("ready.json"),
        serde_json::to_vec_pretty(
            &serde_json::json!({"control": service.control, "pid": std::process::id()}),
        )?,
    )?;
    while !folder.join("stop").exists() {
        let mut pending: Vec<_> = fs::read_dir(folder.join("requests"))?
            .filter_map(|entry| entry.ok().map(|entry| entry.path()))
            .filter(|path| path.extension().is_some_and(|e| e == "json"))
            .filter(|path| {
                !folder
                    .join("responses")
                    .join(path.file_name().unwrap())
                    .exists()
            })
            .collect();
        pending.sort();
        for request in pending {
            let started = std::time::Instant::now();
            let outcome = (|| -> Result<serde_json::Value> {
                let spec: serde_json::Value = serde_json::from_slice(&fs::read(&request)?)?;
                let root = Path::new(spec["root"].as_str().context("root")?);
                let data = Path::new(spec["data"].as_str().context("data")?);
                let label = spec["label"].as_str().context("label")?;
                fs::create_dir_all(data)?;
                let project = service.additional_project(root, data, label)?;
                let ControlResponse::Job { job } = service.request(ControlMethod::Enqueue {
                    project: project.binding,
                    caller: airk_kernel::service_broker::new_instance_id()?,
                    key: service.key(),
                    kind: JobKind::Index,
                }) else {
                    anyhow::bail!("index not accepted");
                };
                // The helper waits 90 s at a time and panics at its deadline; a larger folder takes
                // longer, so wait again, up to 20 minutes.
                let record = (0..13)
                    .find_map(|_| {
                        std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| service.wait_outcome(job.id)))
                            .ok()
                            .filter(|record| record.outcome.is_some())
                    })
                    .context("index job did not finish within 20 minutes")?;
                Ok(serde_json::json!({"ok": true, "binding": project.binding.to_string(),
                    "outcome": format!("{:?}", record.outcome), "seconds": started.elapsed().as_secs_f64()}))
            })()
            .unwrap_or_else(|error| serde_json::json!({"ok": false, "error": format!("{error:#}")}));
            fs::write(
                folder.join("responses").join(request.file_name().unwrap()),
                serde_json::to_vec_pretty(&outcome)?,
            )?;
        }
        std::thread::sleep(std::time::Duration::from_millis(300));
    }
    service.shutdown_reviewed()?;
    Ok(())
}
