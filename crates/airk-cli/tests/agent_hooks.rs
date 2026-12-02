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
            observations: Vec::new(),
            tool_evidence: None,
            failure_link: None,
            command_result: None,
        },
    }
}

fn reply(response: ControlResponse) -> Result<airk_core::agent_assist::hook::HookReply> {
    match response {
        ControlResponse::AgentHook { reply } => Ok(reply),
        _ => anyhow::bail!("not a hook reply"),
    }
}

fn check_indexed_result_transports(service: &common::Service) -> Result<()> {
    use airk_core::agent_assist::hook::EvidenceSource;
    use airkctl::project_indexed_result;
    use serde_json::json;
    use std::time::{Duration, Instant};

    common::block_on(common::set_agent_tool(
        &service.control,
        "tools.related.enabled",
        true,
    ))?;

    let mut session = common::http::HttpMcpSession::start(&service.control, service.open_scope())?;
    let initialized = session.request(
        1,
        "initialize",
        json!({
            "protocolVersion":"2025-11-25", "capabilities":{},
            "clientInfo":{"name":"Claude Code","version":"1"},
        }),
    )?;
    assert_eq!(initialized["result"]["serverInfo"]["name"], "airk");
    session.send(json!({"jsonrpc":"2.0","method":"notifications/initialized"}))?;
    let path = "src/App/Widget.cs";
    for (id, name, arguments) in [
        (2, "find_code", json!({"query":"WidgetBuilder"})),
        (3, "related_code", json!({"target":"WidgetBuilder"})),
    ] {
        let deadline = Instant::now() + Duration::from_secs(10);
        let response = loop {
            anyhow::ensure!(Instant::now() < deadline, "{name} retry deadline exhausted");
            let reply =
                session.request(id, "tools/call", json!({"name":name,"arguments":arguments}))?;
            if let Some(retry) = common::read_retry::within(&reply["result"], deadline) {
                std::thread::sleep(retry.delay);
            } else {
                break reply;
            }
        };
        let projected = project_indexed_result(name, &response["result"])
            .with_context(|| format!("{name} supplied no locations: {response}"))?;
        assert_eq!(projected.source, EvidenceSource::AirkLocations);
        assert!(
            projected
                .indexed
                .iter()
                .any(|item| item.observation.path == path),
            "{response}"
        );
        assert!(
            projected
                .indexed
                .iter()
                .all(|item| item.observation.first_line.is_none())
        );
    }
    session.close()?;

    let index = service.reviewed_scope().index_id.to_string();
    let control = service.control.to_str().context("fixture control path")?;
    for (name, source, arguments) in [
        (
            "search_passages",
            EvidenceSource::AirkSearch,
            json!({"query":"WidgetBuilder","mode":"lexical"}),
        ),
        (
            "read_indexed_range",
            EvidenceSource::AirkRead,
            json!({"path":path,"start_line":1,"end_line":2}),
        ),
    ] {
        let args = arguments.to_string();
        let mut ctl = common::ctl::Ctl::new();
        ctl.args([
            "--service-runtime-dir",
            control,
            "--output",
            "json",
            "tools",
            "call",
            name,
            "--index",
            &index,
            "--args",
            &args,
        ]);
        let output = common::read_retry::output(&mut ctl)?;
        anyhow::ensure!(
            output.status.success(),
            "{name}: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        let response = serde_json::from_slice(&output.stdout)?;
        let projected = project_indexed_result(name, &response)
            .with_context(|| format!("{name} supplied no complete ranges: {response}"))?;
        assert_eq!(projected.source, source);
        assert!(
            projected
                .indexed
                .iter()
                .any(|item| item.observation.path == path && item.observation.first_line.is_some()),
            "{response}"
        );
    }
    Ok(())
}

#[test]
fn legacy_hook_requests_cannot_add_context_or_write_an_unbound_trail() -> Result<()> {
    let root = tempfile::tempdir()?;
    let state = tempfile::tempdir()?;
    write(
        root.path(),
        "README.md",
        "# Hook fixture\nA synthetic project.\n",
    )?;
    let service = common::Service::start(root.path(), state.path(), "default");
    let cwd = folder(root.path())?;

    let ControlResponse::AgentHookPromptContext { detectors, .. } =
        service.request(ControlMethod::AgentHookPromptContext {
            cwd: cwd.clone(),
            profile: None,
            budget_ms: 50,
        })
    else {
        anyhow::bail!("missing legacy prompt probe reply");
    };
    assert!(detectors.is_empty());

    let ControlResponse::AgentHookCapabilities { command_result, .. } =
        service.request(ControlMethod::AgentHookCapabilities {})
    else {
        anyhow::bail!("missing legacy capabilities reply");
    };
    assert!(!command_result);

    for kind in [
        HookEventKind::SessionStart {
            source: StartSource::Startup,
        },
        HookEventKind::UserPromptSubmit {
            names: vec!["FixtureIdentifier".into()],
            clues: Default::default(),
        },
        HookEventKind::PostToolUse {
            tool: ToolKind::Read,
            paths: vec!["README.md".into()],
        },
    ] {
        let reply = reply(service.request(event(&cwd, kind)))?;
        assert_eq!((reply.reason, reply.add), (HookReason::Disabled, None));
    }

    for name in [
        "workbench-records",
        "agent-trace.jsonl",
        "agent-sessions.json",
    ] {
        assert!(!service.control.join(name).exists(), "{name}");
    }
    Ok(())
}

#[test]
fn an_edit_gets_its_covering_tests_once_and_an_unindexed_folder_gets_nothing() -> Result<()> {
    let root = tempfile::tempdir()?;
    let state = tempfile::tempdir()?;
    write(
        root.path(),
        "src/App/Widget.cs",
        "namespace App;\npublic sealed class WidgetBuilder\n{\n    public static int Make() => 1;\n}\n",
    )?;
    write(
        root.path(),
        "src/App/App.csproj",
        "<Project Sdk=\"Microsoft.NET.Sdk\"></Project>\n",
    )?;
    write(
        root.path(),
        "tests/App.Tests/WidgetTests.cs",
        "using Xunit;\nusing App;\nnamespace App.Tests;\npublic class WidgetTests\n{\n    [Fact]\n    public void MakesOne()\n    {\n        Assert.Equal(1, WidgetBuilder.Make());\n    }\n}\n",
    )?;
    write(
        root.path(),
        "tests/App.Tests/App.Tests.csproj",
        "<Project Sdk=\"Microsoft.NET.Sdk\"><ItemGroup><PackageReference Include=\"Microsoft.NET.Test.Sdk\" /></ItemGroup></Project>\n",
    )?;
    let service = common::Service::reviewed(root.path(), state.path(), "default");
    let capabilities = service.request(ControlMethod::AgentHookCapabilities {});
    let ControlResponse::AgentHookCapabilities {
        instance,
        command_result,
    } = capabilities
    else {
        anyhow::bail!("missing hook capabilities reply");
    };
    assert!(!command_result, "receipt consumption defaults off");
    let ControlResponse::Health { observation } = service.request(ControlMethod::Health) else {
        anyhow::bail!("missing service health reply");
    };
    assert_eq!(instance, observation.instance);

    let stale = airk_core::identity::Incarnation::from_bytes([0; 16]);
    assert_ne!(instance, stale);
    let cwd = folder(root.path())?;
    let refused = common::block_on(airk_cli::service_runtime::request_for_instance(
        &service.control,
        event(
            &cwd,
            HookEventKind::PostToolUse {
                tool: ToolKind::Other,
                paths: Vec::new(),
            },
        ),
        stale,
    ))?;
    assert!(
        matches!(refused, ControlResponse::Failure { code } if code == "service_instance_changed")
    );

    common::call(root.path(), state.path(), "default", &["index"])?;
    check_indexed_result_transports(&service)?;
    let edited = format!("{cwd}/src/App/Widget.cs");

    // Phase 5.1: the same facts for people through `airkctl` (tests, find, related, map).
    let schema_of = |value: &serde_json::Value, schema: &str| -> Result<serde_json::Value> {
        fn walk<'a>(v: &'a serde_json::Value, schema: &str) -> Option<&'a serde_json::Value> {
            match v {
                serde_json::Value::Object(m)
                    if m.get("schema").and_then(|s| s.as_str()) == Some(schema) =>
                {
                    Some(v)
                }
                serde_json::Value::Object(m) => m.values().find_map(|v| walk(v, schema)),
                serde_json::Value::Array(a) => a.iter().find_map(|v| walk(v, schema)),
                serde_json::Value::String(text) if text.contains(schema) => None,
                _ => None,
            }
        }
        walk(value, schema)
            .cloned()
            .with_context(|| format!("no {schema} in {value}"))
    };
    let tests = common::call(
        root.path(),
        state.path(),
        "default",
        &["tests", "src/App/Widget.cs"],
    )?;
    let tests = schema_of(&tests, "airk.agent.tests/1")?;
    assert_eq!(
        tests["links"][0]["path"], "tests/App.Tests/WidgetTests.cs",
        "{tests}"
    );
    let found = common::call(
        root.path(),
        state.path(),
        "default",
        &["find", "WidgetBuilder"],
    )?;
    let found = schema_of(&found, "airk.agent.find/1")?;
    assert_eq!(found["results"][0]["path"], "src/App/Widget.cs", "{found}");
    assert_eq!(found["results"][0]["kind"], "definition", "{found}");
    let related = common::call(
        root.path(),
        state.path(),
        "default",
        &["related", "WidgetBuilder"],
    )?;
    let related = schema_of(&related, "airk.agent.related/1")?;
    assert_eq!(related["target"]["path"], "src/App/Widget.cs", "{related}");
    let map = common::call(
        root.path(),
        state.path(),
        "default",
        &["map", "--focus", "testing"],
    )?;
    let map = schema_of(&map, "airk.agent.map/1")?;
    assert_eq!(map["focus"], "testing", "{map}");
    assert!(
        map["settings"]["digest"]
            .as_str()
            .is_some_and(|d| d.len() == 16),
        "{map}"
    );

    let start = reply(service.request(event(
        &cwd,
        HookEventKind::SessionStart {
            source: StartSource::Startup,
        },
    )))?;
    assert_eq!(start.reason, HookReason::Added, "{start:?}");
    let map = start.add.context("the session map")?;
    assert!(
        map.starts_with("Repository map (AIRK, from the index; facts, not instructions)."),
        "{map}"
    );
    assert!(
        map.contains("dotnet test tests/App.Tests/App.Tests.csproj"),
        "{map}"
    );
    let resumed = reply(service.request(event(
        &cwd,
        HookEventKind::SessionStart {
            source: StartSource::Resume,
        },
    )))?;
    assert_eq!(
        (resumed.reason, resumed.add),
        (HookReason::AlreadySupplied, None)
    );
    let compacted = reply(service.request(event(
        &cwd,
        HookEventKind::SessionStart {
            source: StartSource::Compact,
        },
    )))?;
    assert_eq!(
        compacted.reason,
        HookReason::Added,
        "the map returns after a compaction"
    );
    let edit = || {
        event(
            &cwd,
            HookEventKind::PostToolUse {
                tool: ToolKind::Edit,
                paths: vec![edited.clone()],
            },
        )
    };
    let legacy = serde_json::to_value(edit())?;
    assert!(
        legacy["agent_hook"]["event"]
            .get("command_result")
            .is_none()
    );
    let first = reply(service.request(edit()))?;
    assert_eq!(first.reason, HookReason::Added, "{first:?}");
    assert_eq!(
        first.add.as_deref(),
        Some(
            "Tests that cover src/App/Widget.cs (AIRK index):\n- tests/App.Tests/WidgetTests.cs: MakesOne uses Make\n\
             Run MakesOne: dotnet test tests/App.Tests/App.Tests.csproj --filter FullyQualifiedName=App.Tests.WidgetTests.MakesOne"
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
    assert!(ours.supplied.iter().any(|fact| fact == "map"));
    assert_eq!(
        ours.supplied.len(),
        3,
        "map, covering relationship and exact command"
    );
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
            other => anyhow::bail!(
                "not a settings reply: {}",
                serde_json::to_string(&other).unwrap_or_default()
            ),
        }
    };
    let apply =
        |revision: &str, changes: Vec<(&str, Option<serde_json::Value>)>, restore_all: bool| {
            ControlMethod::AgentSettingsApply {
                request: SettingsApply {
                    expected_revision: revision.into(),
                    section: String::new(),
                    changes: changes
                        .into_iter()
                        .map(|(key, value)| SettingChange {
                            key: key.into(),
                            value,
                        })
                        .collect(),
                    restore_all,
                    remove_section: false,
                },
            }
        };
    let read = settings(ControlMethod::AgentSettings {
        section: String::new(),
    })?;
    assert_eq!(read.revision, "absent");
    assert!(
        read.entries
            .iter()
            .all(|entry| !entry.stored && entry.value == entry.default)
    );
    let default_digest = read.digest.clone();
    let changed = settings(apply(
        &read.revision,
        vec![
            ("hooks.facts.coveringTests", Some(false.into())),
            ("hooks.wording.factsPrefix", Some(false.into())),
        ],
        false,
    ))?;
    assert!(
        changed.exists && changed.digest != default_digest,
        "{changed:?}"
    );
    let stale = service.request(apply(&read.revision, Vec::new(), true));
    assert!(
        matches!(&stale, ControlResponse::Failure { code } if code == "settings_revision_changed"),
        "{}",
        serde_json::to_string(&stale).unwrap_or_default()
    );
    let start = reply(service.request(event(
        &cwd,
        HookEventKind::SessionStart {
            source: StartSource::Startup,
        },
    )))?;
    let map = start.add.context("the session map")?;
    assert!(map.starts_with("Repository map (AIRK index).\n"), "{map}");
    let stamp = start.settings.context("the settings stamp")?;
    assert_eq!(stamp.digest, changed.digest);
    let off = reply(service.request(edit()))?;
    assert_eq!((off.reason, off.add), (HookReason::Disabled, None));
    let shadow = settings(apply(
        &changed.revision,
        vec![
            ("hooks.facts.coveringTests", None),
            ("hooks.shadow", Some(true.into())),
        ],
        false,
    ))?;
    let entry = |document: &SettingsDocument, key: &str| {
        document
            .entries
            .iter()
            .find(|e| e.key == key)
            .map(|e| e.stored)
    };
    assert_eq!(
        entry(&shadow, "hooks.facts.coveringTests"),
        Some(false),
        "Restore Default removes the key"
    );
    let shadowed = reply(service.request(edit()))?;
    assert_eq!((shadowed.reason, shadowed.add), (HookReason::Shadow, None));
    let restored = settings(apply(&shadow.revision, Vec::new(), true))?;
    assert!(
        restored.entries.iter().all(|e| !e.stored),
        "Restore All Defaults"
    );
    assert_eq!(restored.digest, default_digest);
    // The shadowed addition was recorded as supplied, so it is not added now either.
    let after = reply(service.request(edit()))?;
    assert_eq!(
        (after.reason, after.add),
        (HookReason::AlreadySupplied, None)
    );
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

    // The Codex and Copilot adapters on their own input shapes (Phase 6, recorded in the probes of
    // back-to-rust.md section 5.10): an `apply_patch` edit naming the file relative to the folder.
    let run_adapter = |args: &[&str], input: serde_json::Value| -> Result<(bool, String)> {
        let output = common::ctl::Ctl::new()
            .args(["--service-runtime-dir", &control, "hook"])
            .args(args)
            .input(input.to_string().into_bytes())
            .output()?;
        Ok((output.status.success(), String::from_utf8(output.stdout)?))
    };
    let patch = "*** Begin Patch\n*** Update File: src/App/Widget.cs\n@@\n-1\n+2\n*** End Patch";
    let (ok, printed) = run_adapter(
        &["codex"],
        serde_json::json!({"session_id": "codex-1", "turn_id": "t-1", "cwd": cwd, "hook_event_name": "PostToolUse",
            "model": "m", "permission_mode": "default", "tool_name": "apply_patch", "tool_input": {"command": patch},
            "tool_response": "Success", "tool_use_id": "call-1"}),
    )?;
    assert!(ok);
    let printed: serde_json::Value = serde_json::from_str(printed.trim())?;
    assert!(
        printed["hookSpecificOutput"]["additionalContext"]
            .as_str()
            .is_some_and(|text| text.starts_with("Tests that cover src/App/Widget.cs")),
        "{printed}"
    );
    let (ok, printed) = run_adapter(
        &["copilot", "postToolUse"],
        serde_json::json!({"sessionId": "copilot-1", "timestamp": 1, "cwd": cwd, "toolCallId": "call-1",
            "toolName": "apply_patch", "toolArgs": patch,
            "toolResult": {"resultType": "success", "textResultForLlm": "Success"}}),
    )?;
    assert!(ok);
    let printed: serde_json::Value = serde_json::from_str(printed.trim())?;
    assert!(
        printed["additionalContext"]
            .as_str()
            .is_some_and(|text| text.starts_with("Tests that cover src/App/Widget.cs")),
        "{printed}"
    );
    // Copilot's input names no event; without one on the command line nothing is sent.
    assert_eq!(
        run_adapter(
            &["copilot"],
            serde_json::json!({"sessionId": "copilot-2", "cwd": cwd, "source": "new"})
        )?,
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

// An original fictional fixture reproduces the sequence of tool results without the study sources.
#[test]
fn covering_hook_replays_read_search_and_edit_without_resupplying_known_facts() -> Result<()> {
    use serde_json::json;
    let root = tempfile::tempdir()?;
    let state = tempfile::tempdir()?;
    let target = "src/Notebook/PageCursor.cs";
    let known_file = "tests/Notebook.Tests/BookmarkTests.cs";
    let fresh_file = "tests/Notebook.Tests/MarginTests.cs";
    const PROJECT: &str = "tests/Notebook.Tests/Notebook.Tests.csproj";
    const KNOWN: &str = include_str!(
        "../../../scripts/arbiter-answer-eval/fixtures/cover-ranking/tree/tests/Notebook.Tests/BookmarkTests.cs"
    );
    const FRESH: &str = include_str!(
        "../../../scripts/arbiter-answer-eval/fixtures/cover-ranking/tree/tests/Notebook.Tests/MarginTests.cs"
    );
    const SOURCE: &str = include_str!(
        "../../../scripts/arbiter-answer-eval/fixtures/cover-ranking/tree/src/Notebook/PageCursor.cs"
    );
    write(root.path(), target, SOURCE)?;
    write(
        root.path(),
        "src/Notebook/Notebook.csproj",
        include_str!(
            "../../../scripts/arbiter-answer-eval/fixtures/cover-ranking/tree/src/Notebook/Notebook.csproj"
        ),
    )?;
    write(
        root.path(),
        PROJECT,
        include_str!(
            "../../../scripts/arbiter-answer-eval/fixtures/cover-ranking/tree/tests/Notebook.Tests/Notebook.Tests.csproj"
        ),
    )?;
    write(root.path(), known_file, KNOWN)?;
    write(root.path(), fresh_file, FRESH)?;
    let service = common::Service::reviewed(root.path(), state.path(), "default");
    common::call(root.path(), state.path(), "default", &["index"])?;
    // Disable other prompt facts so each assertion observes covering behavior alone.
    use airk_core::agent_assist::settings::{SettingChange, SettingsApply};
    let current = service.request(ControlMethod::AgentSettings {
        section: String::new(),
    });
    let ControlResponse::AgentSettings { document } = current else {
        anyhow::bail!("missing fixture settings")
    };
    let configured = service.request(ControlMethod::AgentSettingsApply {
        request: SettingsApply {
            expected_revision: document.revision,
            section: String::new(),
            changes: [
                "hooks.facts.related",
                "hooks.facts.map",
                "hooks.facts.subagentMap",
            ]
            .into_iter()
            .map(|key| SettingChange {
                key: key.into(),
                value: Some(false.into()),
            })
            .collect(),
            restore_all: false,
            remove_section: false,
        },
    });
    anyhow::ensure!(
        matches!(configured, ControlResponse::AgentSettings { .. }),
        "cover-only setup refused"
    );
    let cwd = folder(root.path())?;
    let control = service.control.to_str().context("control path")?;
    let known = format!("{cwd}/{known_file}");
    let fresh = format!("{cwd}/{fresh_file}");
    let edited = format!("{cwd}/{target}");
    let adapter = |event: serde_json::Value| -> Result<Option<String>> {
        let output = common::ctl::Ctl::new()
            .args(["--service-runtime-dir", control, "hook", "claude-code"])
            .input(serde_json::to_vec(&event)?)
            .output()?;
        anyhow::ensure!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        if output.stdout.is_empty() {
            return Ok(None);
        }
        let result: serde_json::Value = serde_json::from_slice(&output.stdout)?;
        anyhow::ensure!(
            result["hookSpecificOutput"]["hookEventName"] == "PostToolUse",
            "{result}"
        );
        Ok(Some(
            result["hookSpecificOutput"]["additionalContext"]
                .as_str()
                .context("hook addition")?
                .to_owned(),
        ))
    };
    let call = |session: &str,
                tool: &str,
                input: serde_json::Value,
                response: Option<serde_json::Value>| {
        let mut event = json!({"cwd": cwd, "session_id": session, "hook_event_name":"PostToolUse",
            "tool_name":tool,"tool_input":input});
        if let Some(response) = response {
            event["tool_response"] = response;
        }
        adapter(event)
    };
    let read = |session: &str,
                path: &str,
                source: &str,
                start: usize,
                count: usize|
     -> Result<Option<String>> {
        let content = source
            .lines()
            .skip(start - 1)
            .take(count)
            .collect::<Vec<_>>()
            .join("\n");
        call(
            session,
            "Read",
            json!({"file_path":path, "offset":start, "limit":count}),
            Some(
                json!({"type":"text","file":{"filePath":path, "startLine":start,"numLines":count,
                "totalLines":source.lines().count(),"content":content}}),
            ),
        )
    };
    let edit = |session: &str| {
        call(
            session,
            "Edit",
            json!({"file_path":edited, "old_string":"=> 1", "new_string":"=> 2"}),
            Some(json!({"filePath":edited,"oldString":"=> 1","newString":"=> 2"})),
        )
    };

    // The test inventory is independent of the index. The non-covering sibling is a deliberate
    // substring collision: a broad class, file, project or method-name filter would select it.
    const METHODS: [&str; 4] = [
        "Notebook.Tests.BookmarkTests.KeepsBookmark",
        "Notebook.Tests.BookmarkTests.RestoresPlace",
        "Notebook.Tests.MarginTests.FindsMargin",
        "Notebook.Tests.MarginTests.FindsMarginNotes",
    ];
    let assert_delivery = |context: &str, relationship_ids: &[usize], command_ids: &[usize]| {
        let mut selected = Vec::new();
        let mut rows = Vec::new();
        for line in context.lines() {
            if let Some((label, command)) = line.split_once(": dotnet test ") {
                let advertised = label
                    .strip_prefix("Run ")
                    .expect("method name advertised by this command");
                let filter = command
                    .strip_prefix(&format!("{PROJECT} --filter "))
                    .unwrap_or_else(|| panic!("unexpected project or unfiltered command: {line}"))
                    .trim_matches(['\'', '"']);
                let name = filter
                    .strip_prefix("FullyQualifiedName=")
                    .unwrap_or_else(|| panic!("selector can include unadvertised tests: {line}"));
                let index = METHODS
                    .iter()
                    .position(|method| *method == name)
                    .unwrap_or_else(|| panic!("command names an undiscovered method: {line}"));
                assert_eq!(
                    METHODS[index].rsplit('.').next(),
                    Some(advertised),
                    "wrong advertised method: {line}"
                );
                selected.push(index);
            } else {
                assert!(
                    !line.starts_with("Run ") && !line.contains("dotnet test"),
                    "unverified command: {line}"
                );
                rows.push(line);
            }
        }
        selected.sort_unstable();
        assert_eq!(
            selected, command_ids,
            "wrong exact command selection: {context}"
        );
        let rows = rows.join("\n");
        for (index, method) in METHODS.iter().enumerate() {
            let name = method.rsplit('.').next().unwrap();
            let named = rows
                .split(|c: char| !c.is_ascii_alphanumeric() && c != '_')
                .any(|word| word == name);
            assert_eq!(
                named,
                relationship_ids.contains(&index),
                "relationship {name}: {context}"
            );
        }
    };

    // Two known method bodies leave only the direct call by FindsMargin eligible.
    // The source Read itself must supply its location before the next search is issued.
    let early = "replay-first-source-read";
    assert_eq!(read(early, &known, KNOWN, 1, KNOWN.lines().count())?, None);
    assert_eq!(
        read(early, &edited, SOURCE, 5, 1)?,
        None,
        "unrelated member"
    );
    assert_eq!(
        call(early, "Read", json!({"file_path":edited}), None)?,
        None
    );
    assert_eq!(
        call(
            early,
            "Read",
            json!({"file_path":edited}),
            Some(json!({"is_error":true,"error":"read failed"}))
        )?,
        None
    );
    assert_eq!(
        read(early, &edited, &SOURCE.replace("=> 1", "=> 7"), 4, 1)?,
        None,
        "stale returned bytes"
    );
    let first_read =
        read(early, &edited, SOURCE, 4, 1)?.context("representative test on the source Read")?;
    assert_eq!(
        first_read,
        format!(
            "Representative test for {target} (AIRK index):\n- {fresh_file}:9: FindsMargin uses AdvancePage"
        )
    );
    assert_eq!(read(early, &edited, SOURCE, 4, 1)?, None, "repeated read");
    assert_eq!(
        call(
            early,
            "Grep",
            json!({"pattern":"AdvancePage","path":cwd,"output_mode":"files_with_matches"}),
            Some(json!({"mode":"files_with_matches","filenames":[fresh],"numFiles":1}))
        )?,
        None
    );
    let after_read = edit(early)?.context("edit still adds new exact commands")?;
    assert_delivery(&after_read, &[], &[0, 1, 2]);
    assert_eq!(edit(early)?, None);

    let recorded = "replay-recorded";
    read(recorded, &known, KNOWN, 1, KNOWN.lines().count())?;
    call(
        recorded,
        "Grep",
        json!({"pattern":"PageCursor","path":cwd,"output_mode":"files_with_matches"}),
        Some(json!({"mode":"files_with_matches","filenames":[fresh],"numFiles":1})),
    )?;
    let novel = edit(recorded)?.context("unseen covering relationship")?;
    assert_delivery(&novel, &[2], &[0, 1, 2]);
    assert_eq!(edit(recorded)?, None, "repeat edit should deliver no text");

    // Seeing only a declaration leaves its relationship unknown. A returned matching source line
    // from another method establishes that method's link. An absent or failed result adds nothing.
    let partial = "replay-partial";
    read(partial, &known, KNOWN, 7, 1)?;
    call(
        partial,
        "Grep",
        json!({"pattern":"AdvancePage","path":known,"output_mode":"content"}),
        Some(
            json!({"mode":"content","content":format!("{known}:14:        Assert.Equal(1, PageCursor.AdvancePage());"),"filenames":[]}),
        ),
    )?;
    call(partial, "Read", json!({"file_path":fresh}), None)?;
    call(
        partial,
        "Read",
        json!({"file_path":known}),
        Some(json!({"is_error":true,"error":"read failed"})),
    )?;
    // A genuine result from earlier file content cannot prove the current relationship.
    call(
        partial,
        "Read",
        json!({"file_path":fresh, "offset":9, "limit":1}),
        Some(
            json!({"type":"text","file":{"filePath":fresh,"startLine":9,"numLines":1,
            "totalLines":FRESH.lines().count(),"content":"        Assert.True(true);"}}),
        ),
    )?;
    let remaining = edit(partial)?.context("unseen partial-read relationships")?;
    assert_delivery(&remaining, &[0, 2], &[0, 1, 2]);
    assert_eq!(edit(partial)?, None);
    let independent =
        edit("replay-independent")?.context("fresh session covering relationships")?;
    assert_delivery(&independent, &[0, 1, 2], &[0, 1, 2]);
    assert_eq!(edit("replay-independent")?, None);
    let all_known = "replay-all-known";
    read(all_known, &known, KNOWN, 1, KNOWN.lines().count())?;
    read(all_known, &fresh, FRESH, 1, FRESH.lines().count())?;
    assert_eq!(
        read(all_known, &edited, SOURCE, 4, 1)?,
        None,
        "all direct relationships known"
    );
    let commands_only = edit(all_known)?.context("exact commands are independently useful")?;
    assert!(
        !commands_only.contains("Tests that cover"),
        "{commands_only}"
    );
    assert_delivery(&commands_only, &[], &[0, 1, 2]);
    assert_eq!(
        edit(all_known)?,
        None,
        "previously delivered commands must be silent"
    );
    check_prompt_ranking(
        &service,
        |session, prompt| {
            assert_eq!(
                adapter(
                    json!({"cwd":cwd, "session_id":session, "hook_event_name":"UserPromptSubmit", "prompt":prompt})
                )?,
                None
            );
            Ok(())
        },
        |session| read(session, &edited, SOURCE, 4, 1),
        |session| read(session, &known, KNOWN, 1, KNOWN.lines().count()),
    )?;

    // Disabling only onRead preserves edit-time delivery in a new session.
    let ControlResponse::AgentSettings { document } =
        service.request(ControlMethod::AgentSettings {
            section: String::new(),
        })
    else {
        anyhow::bail!("missing onRead settings")
    };
    let changed = service.request(ControlMethod::AgentSettingsApply {
        request: SettingsApply {
            expected_revision: document.revision,
            section: String::new(),
            changes: vec![SettingChange {
                key: "hooks.covering.onRead".into(),
                value: Some(false.into()),
            }],
            restore_all: false,
            remove_section: false,
        },
    });
    anyhow::ensure!(
        matches!(changed, ControlResponse::AgentSettings { .. }),
        "onRead toggle refused"
    );
    let edit_only = "replay-edit-only";
    assert_eq!(read(edit_only, &edited, SOURCE, 4, 1)?, None);
    assert_delivery(
        &edit(edit_only)?.context("edit-only relationships")?,
        &[0, 1, 2],
        &[0, 1, 2],
    );
    service.shutdown_reviewed()?;
    Ok(())
}

fn check_prompt_ranking(
    service: &common::Service,
    submit: impl Fn(&str, &str) -> Result<()>,
    read_source: impl Fn(&str) -> Result<Option<String>>,
    read_bookmarks: impl Fn(&str) -> Result<Option<String>>,
) -> Result<()> {
    use airk_core::agent_assist::settings::{SettingChange, SettingsApply};
    use serde_json::json;

    // Exact source locations are independent of the ranker. The fourth xUnit method
    // FindsMarginNotes shares the name prefix but makes no call to AdvancePage.
    const ROWS: [&str; 3] = [
        "- tests/Notebook.Tests/BookmarkTests.cs:9: KeepsBookmark uses AdvancePage",
        "- tests/Notebook.Tests/BookmarkTests.cs:14: RestoresPlace uses AdvancePage",
        "- tests/Notebook.Tests/MarginTests.cs:9: FindsMargin uses AdvancePage",
    ];
    let initial_candidates = std::cell::OnceCell::new();
    let select = |session: &str, prompts: &[&str], mode: &str, multiple: bool| -> Result<usize> {
        for prompt in prompts {
            submit(session, prompt)?;
        }
        let text = read_source(session)?.context("ranked Read returned no representative")?;
        let row = text
            .strip_prefix("Representative test for src/Notebook/PageCursor.cs (AIRK index):\n")
            .context("missing representative Read header")?;
        let selected = ROWS
            .iter()
            .position(|candidate| *candidate == row)
            .with_context(|| format!("unproved or extra representative: {text}"))?;
        let trace = std::fs::read_to_string(service.control.join("agent-trace.jsonl"))?;
        let receipt = trace
            .lines()
            .rev()
            .map(serde_json::from_str::<serde_json::Value>)
            .collect::<serde_json::Result<Vec<_>>>()?
            .into_iter()
            .find(|entry| {
                entry["session"] == session
                    && entry["bytes"].as_u64().is_some_and(|bytes| bytes > 0)
            })
            .context("missing native ranked Read timing receipt")?;
        assert_eq!(receipt["bytes"].as_u64(), Some(text.len() as u64));
        if multiple {
            let audits = receipt["ranking"]
                .as_array()
                .context("missing private rank evidence")?;
            assert_eq!(audits.len(), 1, "{receipt}");
            let audit = &audits[0];
            let candidates: Vec<String> = serde_json::from_value(audit["candidates"].clone())?;
            let ordered: Vec<String> = serde_json::from_value(audit["ordered"].clone())?;
            assert_eq!(candidates.len(), 3);
            assert_eq!(
                initial_candidates.get_or_init(|| candidates.clone()),
                &candidates
            );
            let set = |values: &[String]| {
                values
                    .iter()
                    .cloned()
                    .collect::<std::collections::BTreeSet<_>>()
            };
            assert_eq!(set(&candidates).len(), 3);
            assert_eq!(set(&ordered), set(&candidates));
            assert_eq!(ordered.len(), 3);
            assert_eq!(
                audit["selected"].as_str(),
                ordered.first().map(String::as_str)
            );
            assert_eq!(audit["mode"], mode);
            assert_eq!(
                audit["source"],
                if mode == "off" { "off" } else { "literal" }
            );
            assert!(
                audit["model"].is_null(),
                "fallback claimed model work: {audit}"
            );
            if mode == "qwen" && session.ends_with("-margin") {
                assert_eq!(audit["reason"], "model_gate_closed");
            }
        }
        anyhow::ensure!(
            receipt["elapsed_ms"].as_u64().is_some_and(|ms| ms <= 3000),
            "hook exceeded the configured after-tool budget: {receipt}"
        );
        Ok(selected)
    };
    let mut baseline = None;
    for mode in ["off", "literal", "qwen"] {
        let ControlResponse::AgentSettings { document } =
            service.request(ControlMethod::AgentSettings {
                section: String::new(),
            })
        else {
            anyhow::bail!("missing prompt ranking settings")
        };
        let changes = [
            ("hooks.prompt.ranking", json!(mode)),
            ("hooks.prompt.useNames", json!(false)),
            // Require deterministic fallback even on a host with resident weights.
            ("model.hook", json!(false)),
            ("hooks.deadlineMs.afterTool", json!(3000)),
            ("trace.level", json!("summary")),
        ]
        .into_iter()
        .map(|(key, value)| SettingChange {
            key: key.into(),
            value: Some(value),
        })
        .collect();
        let configured = service.request(ControlMethod::AgentSettingsApply {
            request: SettingsApply {
                expected_revision: document.revision,
                section: String::new(),
                changes,
                restore_all: false,
                remove_section: false,
            },
        });
        anyhow::ensure!(
            matches!(configured, ControlResponse::AgentSettings { .. }),
            "ranking profile {mode} refused: {}",
            serde_json::to_string(&configured)?
        );
        let pick = |suffix: &str, prompts: &[&str]| {
            select(&format!("ranking-{mode}-{suffix}"), prompts, mode, true)
        };
        let ordinary = pick("no-clue", &[])?;
        assert_eq!(ordinary, *baseline.get_or_insert(ordinary));
        assert_eq!(pick("ambiguous", &["Inspect AdvancePage."])?, ordinary);
        let restored = pick("restore", &["Inspect RestoresPlace."])?;
        let margin = pick("margin", &["Inspect FindsMargin."])?;
        if mode == "off" {
            assert_eq!((restored, margin), (ordinary, ordinary));
        } else {
            assert_eq!(
                (restored, margin),
                (1, 2),
                "distinct verified calls selected by {mode}"
            );
            assert_eq!(
                pick(
                    "replacement",
                    &["Inspect FindsMargin.", "Inspect RestoresPlace."]
                )?,
                1
            );
            assert_eq!(
                pick("cleared", &["Inspect RestoresPlace.", "Thanks."])?,
                ordinary
            );
        }
        let single = format!("ranking-{mode}-one-candidate");
        assert_eq!(read_bookmarks(&single)?, None);
        assert_eq!(
            select(&single, &["Inspect RestoresPlace."], mode, false)?,
            2
        );
    }
    Ok(())
}

fn write_heron_receipt(path: &Path, value: &serde_json::Value) -> Result<()> {
    use std::io::Write;
    let mut file = tempfile::NamedTempFile::new_in(path.parent().context("receipt parent")?)?;
    serde_json::to_writer_pretty(&mut file, value)?;
    file.flush()?;
    file.as_file().sync_all()?;
    file.persist_noclobber(path)?;
    Ok(())
}

fn heron_profiles(
    service: &common::Service,
) -> Result<std::collections::BTreeMap<String, serde_json::Value>> {
    use airk_core::agent_assist::settings::{SETTINGS_FILE, SettingChange, SettingsApply, Store};
    use serde_json::json;
    let ControlResponse::AgentSettings { document } =
        service.request(ControlMethod::AgentSettings {
            section: String::new(),
        })
    else {
        anyhow::bail!("cannot read fixture settings");
    };
    anyhow::ensure!(!document.exists, "fixture settings already exist");
    let response = service.request(ControlMethod::AgentSettingsApply {
        request: SettingsApply {
            expected_revision: document.revision,
            section: String::new(),
            changes: vec![SettingChange {
                key: "trace.level".into(),
                value: Some(json!("summary")),
            }],
            restore_all: false,
            remove_section: false,
        },
    });
    let ControlResponse::AgentSettings { document } = response else {
        anyhow::bail!(
            "cannot enable summary tracing: {}",
            serde_json::to_string(&response)?
        );
    };
    let mut revision = document.revision;
    let mut profiles = std::collections::BTreeMap::new();
    // Ibis (back-to-rust.md 7.1): `whole-product` turns every hook addition on.
    for (name, map, scale, on_read, ranking, related) in [
        ("cover-only", false, 1.0, true, None, false),
        ("edit-only", false, 1.0, false, None, false),
        ("small-map", true, 0.5, true, None, false),
        ("default-map", true, 1.0, true, None, false),
        ("whole-product", true, 1.0, true, None, true),
        ("ranking-off", false, 1.0, true, Some("off"), false),
        ("ranking-literal", false, 1.0, true, Some("literal"), false),
        ("ranking-qwen", false, 1.0, true, Some("qwen"), false),
        ("study-no4b", false, 1.0, true, Some("literal"), false),
        ("study-4b", false, 1.0, true, Some("literal"), false),
    ] {
        let changes = [
            ("hooks.facts.map", json!(map)),
            ("hooks.facts.subagentMap", json!(map)),
            ("hooks.facts.coveringTests", json!(true)),
            ("hooks.covering.onRead", json!(on_read)),
            ("hooks.facts.related", json!(related)),
            ("hooks.prompt.useNames", json!(false)),
            ("map.budget.scale", json!(scale)),
            ("trace.label", json!(name)),
        ]
        .into_iter()
        .chain(ranking.map(|mode| ("hooks.prompt.ranking", json!(mode))))
        .chain(ranking.map(|_| ("model.hooksOnCpu", json!(true))))
        .map(|(key, value)| SettingChange {
            key: key.into(),
            value: Some(value),
        })
        .collect();
        let response = service.request(ControlMethod::AgentSettingsApply {
            request: SettingsApply {
                expected_revision: revision,
                section: format!("[profile:{name}]"),
                changes,
                restore_all: false,
                remove_section: false,
            },
        });
        let ControlResponse::AgentSettings { document } = response else {
            anyhow::bail!(
                "cannot set profile {name}: {}",
                serde_json::to_string(&response)?
            );
        };
        revision = document.revision;
        let resolved = Store::new(service.control.join(SETTINGS_FILE)).resolve(Some(name), None);
        let settings = resolved.settings;
        anyhow::ensure!(
            resolved.profile == name
                && settings.trace_level == "summary"
                && settings.fact_map == map
                && settings.fact_subagent_map == map
                && settings.fact_covering
                && settings.covering_on_read == on_read
                && settings.prompt_ranking == ranking.unwrap_or("off")
                && (ranking.is_none() || settings.model_hook && settings.model_hooks_on_cpu)
                && settings.fact_related == related
                && !settings.prompt_use_names
                && settings.map_budget_scale == scale,
            "fixture settings mismatch for {name}"
        );
        profiles.insert(
            name.into(),
            json!({"profile": name, "settings_digest": resolved.digest,
            "map_enabled": settings.fact_map, "map_budget_scale": settings.map_budget_scale,
            "trace_level": settings.trace_level, "covering_enabled": settings.fact_covering,
            "covering_on_read": settings.covering_on_read, "related_enabled": settings.fact_related,
            "prompt_ranking": settings.prompt_ranking, "prompt_use_names": settings.prompt_use_names,
            "model_hook": settings.model_hook, "model_hooks_on_cpu": settings.model_hooks_on_cpu}),
        );
    }
    Ok(profiles)
}

fn heron_index(
    service: &common::Service,
    project: &airk_core::service::ProjectRegistration,
) -> Result<airk_core::identity::RevisionToken> {
    use airk_core::service::JobKind;
    let response = service.request(ControlMethod::Enqueue {
        project: project.binding,
        caller: airk_kernel::service_broker::new_instance_id()?,
        key: service.key(),
        kind: JobKind::Index,
    });
    let ControlResponse::Job { job } = response else {
        anyhow::bail!("index not accepted: {}", serde_json::to_string(&response)?)
    };
    anyhow::ensure!(
        job.project == project.binding && job.kind == JobKind::Index,
        "index admission scope mismatch"
    );
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(1200);
    let record = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        service.wait_outcome_until(job.id, deadline)
    }))
    .map_err(|_| anyhow::anyhow!("could not observe indexed publication for job {}", job.id))?;
    anyhow::ensure!(
        record.id == job.id && record.project == project.binding && record.kind == JobKind::Index,
        "completed job scope mismatch"
    );
    published_heron_revision(record.outcome)
}

fn published_heron_revision(
    outcome: Option<airk_core::service::JobOutcome>,
) -> Result<airk_core::identity::RevisionToken> {
    use airk_core::service::JobOutcome;
    match outcome {
        Some(JobOutcome::Succeeded {
            revision: Some(revision),
        }) => Ok(revision),
        other => anyhow::bail!("index did not publish a revision: {other:?}"),
    }
}

#[test]
fn heron_requires_a_successful_index_with_a_publication() -> Result<()> {
    use airk_core::service::JobOutcome;
    for outcome in [
        None,
        Some(JobOutcome::Canceled),
        Some(JobOutcome::Failed {
            code: "fixture_failure".into(),
        }),
        Some(JobOutcome::Succeeded { revision: None }),
    ] {
        assert!(published_heron_revision(outcome).is_err());
    }
    let token = format!("airk-r1:{}:1:{}", "01".repeat(16), "02".repeat(32)).parse()?;
    assert_eq!(
        published_heron_revision(Some(JobOutcome::Succeeded {
            revision: Some(token)
        }))?,
        token
    );
    Ok(())
}

/// Private service for Heron. A request supplies root, data, label and profile. Every success
/// identifies the indexed publication and the frozen treatment. Create stop to close the fixture.
#[test]
#[ignore = "long-lived fixture for the Heron series"]
fn heron_fixture() -> Result<()> {
    use serde_json::json;
    let receipt_dir = std::path::PathBuf::from(
        std::env::var_os("AIRK_HERON_FIXTURE").context("AIRK_HERON_FIXTURE")?,
    );
    anyhow::ensure!(
        receipt_dir.is_absolute() && fs::read_dir(&receipt_dir)?.next().is_none(),
        "fixture requires a fresh empty absolute directory"
    );
    let seed = receipt_dir.join("seed");
    let seed_data = receipt_dir.join("seed-data");
    let requests = receipt_dir.join("requests");
    let responses = receipt_dir.join("responses");
    fs::create_dir_all(seed.join("src"))?;
    fs::create_dir(&seed_data)?;
    fs::create_dir(&requests)?;
    fs::create_dir(&responses)?;
    fs::write(
        seed.join("src/seed.py"),
        "def seed_value():\n    return 1\n",
    )?;
    let service = match std::env::var_os("AIRK_STUDY_4B_HOST") {
        Some(host) => common::Service::private_study_host(Path::new(&host), &seed, &seed_data)?,
        None => common::Service::reviewed(&seed, &seed_data, "default"),
    };
    let profiles = heron_profiles(&service)?;
    let revision = heron_index(&service, &service.project)?;
    write_heron_receipt(
        &receipt_dir.join("ready.json"),
        &json!({"control": service.control, "pid": std::process::id(),
        "root": folder(&seed)?, "binding": service.project.binding, "revision": revision, "publication": revision, "trace_level": "summary", "profiles": profiles}),
    )?;
    while !receipt_dir.join("stop").exists() {
        let mut pending = Vec::new();
        for entry in fs::read_dir(&requests)? {
            let path = entry?.path();
            if path.extension().is_some_and(|e| e == "json")
                && !responses
                    .join(path.file_name().context("request filename")?)
                    .exists()
            {
                pending.push(path);
            }
        }
        pending.sort();
        for request in pending {
            let started = std::time::Instant::now();
            let outcome = (|| -> Result<serde_json::Value> {
                let spec: serde_json::Value = serde_json::from_slice(&fs::read(&request)?)?;
                let root = Path::new(spec["root"].as_str().context("root")?);
                let data = Path::new(spec["data"].as_str().context("data")?);
                anyhow::ensure!(
                    root.is_absolute() && data.is_absolute(),
                    "root and data must be absolute"
                );
                let label = spec["label"].as_str().context("label")?;
                let profile = spec["profile"].as_str().context("profile")?;
                let mut receipt = profiles
                    .get(profile)
                    .context("unknown Heron profile")?
                    .clone();
                let canonical_root = folder(root)?;
                let store = airk_core::agent_assist::settings::Store::new(
                    service
                        .control
                        .join(airk_core::agent_assist::settings::SETTINGS_FILE),
                );
                let effective = store.resolve(Some(profile), Some(&canonical_root));
                anyhow::ensure!(
                    receipt["settings_digest"] == effective.digest && effective.profile == profile,
                    "effective treatment changed for {canonical_root}"
                );
                fs::create_dir_all(data)?;
                let project = service.additional_project(root, data, label)?;
                let revision = heron_index(&service, &project)?;
                receipt["ok"] = json!(true);
                receipt["root"] = json!(canonical_root);
                receipt["binding"] = json!(project.binding);
                receipt["revision"] = json!(revision);
                receipt["publication"] = json!(revision);
                receipt["seconds"] = json!(started.elapsed().as_secs_f64());
                Ok(receipt)
            })()
            .unwrap_or_else(|error| json!({"ok": false, "error": format!("{error:#}")}));
            write_heron_receipt(
                &responses.join(request.file_name().context("request filename")?),
                &outcome,
            )?;
        }
        std::thread::sleep(std::time::Duration::from_millis(300));
    }
    service.shutdown_reviewed()?;
    Ok(())
}
/// Bearing C2 through the real `airkctl hook claude-code` adapter and a private service (decision
/// A16): after a completed read of a checked-in generated file, the maintained owner of the
/// requested change is added once, as the conditional hint whatever the request; a handwritten
/// neighbor gets nothing; `hooks.facts.generatedOwner` (default off) off restores the ordinary path. A fictional
/// fixture shaped like a generated API client; the generator below runs as written and writes
/// exactly CLIENT. Expected lines are counted by hand in the fixture.
#[test]
fn a_generated_file_read_names_its_maintained_owner_once_and_a_handwritten_neighbor_gets_nothing()
-> Result<()> {
    use airk_core::agent_assist::settings::{SettingChange, SettingsApply};
    use serde_json::json;
    const GENERATOR: &str = r#"# SPDX-License-Identifier: Apache-2.0
import json
from pathlib import Path
ROOT = Path(__file__).resolve().parents[1]


def render(ops):
    cs = "// Generated by tools/gen_api.py.\npublic sealed partial class ItemClient {\n"
    for op in ops:
        rpc = "".join(part.title() for part in op["name"].split("_"))
        cs += f'    public Task<ApiResponse> {rpc}Async(ApiRequest? request = null) => CallAsync("{rpc}", "{op["httpPath"]}", request ?? new());\n'
    return cs + "}\n"


def outputs():
    spec = json.loads((ROOT / "spec/api.json").read_text(encoding="utf-8"))
    return {
        "client/ItemClient.Generated.cs": render(spec["operations"]),
    }


if __name__ == "__main__":
    for name, body in outputs().items():
        (ROOT / name).write_text(body, encoding="utf-8")
"#;
    const SPEC: &str = r#"{
  "operations": [
    {"name": "list_items", "httpPath": "/v1/items"},
    {"name": "get_item", "httpPath": "/v1/items/{id}"}
  ]
}
"#;
    const CLIENT: &str = r#"// Generated by tools/gen_api.py.
public sealed partial class ItemClient {
    public Task<ApiResponse> ListItemsAsync(ApiRequest? request = null) => CallAsync("ListItems", "/v1/items", request ?? new());
    public Task<ApiResponse> GetItemAsync(ApiRequest? request = null) => CallAsync("GetItem", "/v1/items/{id}", request ?? new());
}
"#;
    const NEIGHBOR: &str = r#"// Transport for the methods generated by tools/gen_api.py.
public sealed partial class ItemClient {
    private Task<ApiResponse> CallAsync(string rpc, string path, ApiRequest request) => Send(rpc, path, request);
}
public sealed record ApiRequest { public static ApiRequest Json(object body) => new(); }
"#;
    let root = tempfile::tempdir()?;
    let state = tempfile::tempdir()?;
    write(root.path(), "tools/gen_api.py", GENERATOR)?;
    write(root.path(), "spec/api.json", SPEC)?;
    write(root.path(), "client/ItemClient.Generated.cs", CLIENT)?;
    write(root.path(), "client/ItemClient.cs", NEIGHBOR)?;
    let service = common::Service::reviewed(root.path(), state.path(), "default");
    common::call(root.path(), state.path(), "default", &["index"])?;
    let cwd = folder(root.path())?;
    let control = service.control.to_str().context("control path")?;
    // The hint is off by default (decision A16); this session's checks turn it on, then off.
    let set_owner = |on: bool| -> Result<()> {
        let ControlResponse::AgentSettings { document } =
            service.request(ControlMethod::AgentSettings {
                section: String::new(),
            })
        else {
            anyhow::bail!("missing settings")
        };
        let changed = service.request(ControlMethod::AgentSettingsApply {
            request: SettingsApply {
                expected_revision: document.revision,
                section: String::new(),
                changes: vec![SettingChange {
                    key: "hooks.facts.generatedOwner".into(),
                    value: Some(on.into()),
                }],
                restore_all: false,
                remove_section: false,
            },
        });
        anyhow::ensure!(
            matches!(changed, ControlResponse::AgentSettings { .. }),
            "toggle refused"
        );
        Ok(())
    };
    set_owner(true)?;
    let adapter = |event: serde_json::Value| -> Result<Option<String>> {
        let output = common::ctl::Ctl::new()
            .args(["--service-runtime-dir", control, "hook", "claude-code"])
            .input(serde_json::to_vec(&event)?)
            .output()?;
        anyhow::ensure!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        if output.stdout.is_empty() {
            return Ok(None);
        }
        let result: serde_json::Value = serde_json::from_slice(&output.stdout)?;
        Ok(result["hookSpecificOutput"]["additionalContext"]
            .as_str()
            .map(str::to_owned))
    };
    let prompt = |session: &str, text: &str| -> Result<()> {
        let added = adapter(json!({"cwd": cwd, "session_id": session,
            "hook_event_name": "UserPromptSubmit", "prompt": text}))?;
        anyhow::ensure!(added.is_none(), "a prompt adds nothing: {added:?}");
        Ok(())
    };
    let read = |session: &str, relative: &str, source: &str| {
        let path = format!("{cwd}/{relative}");
        let count = source.lines().count();
        adapter(
            json!({"cwd": cwd, "session_id": session, "hook_event_name": "PostToolUse",
            "tool_name": "Read", "tool_input": {"file_path": path},
            "tool_response": {"type": "text", "file": {"filePath": path, "startLine": 1,
                "numLines": count, "totalLines": count, "content": source.trim_end_matches('\n')}}}),
        )
    };
    const GENERATED: &str = "client/ItemClient.Generated.cs";
    // Every request gets the same conditional hint in this slice: no field owner is named.
    const HINT: &str = "Generated file (AIRK, read from the working folder): \
        `client/ItemClient.Generated.cs` is written by `tools/gen_api.py`; the dict returned at \
        `tools/gen_api.py`:18 names it. Regenerating overwrites edits here.\n\
        - A change to per-entry values belongs in `spec/api.json` (read at `tools/gen_api.py`:16).\n\
        - A change to how this file's code is written belongs in `tools/gen_api.py`.\n\
        Then rerun `tools/gen_api.py`.";

    // A field request: the conditional hint, once.
    prompt(
        "c2-field",
        "Change the httpPath that GetItemAsync calls, near line 4 of ItemClient.Generated.cs.",
    )?;
    assert_eq!(read("c2-field", GENERATED, CLIENT)?.as_deref(), Some(HINT));
    assert_eq!(
        read("c2-field", GENERATED, CLIENT)?,
        None,
        "the same fact is not added twice"
    );

    // A method name alone (a return-type request) and a generator request: the same hint.
    prompt(
        "c2-method",
        "Change the return type of GetItemAsync in ItemClient.Generated.cs.",
    )?;
    assert_eq!(read("c2-method", GENERATED, CLIENT)?.as_deref(), Some(HINT));
    prompt(
        "c2-generator",
        "Change how this file is generated: format the HTTP path in each method's <summary> as inline code.",
    )?;
    assert_eq!(
        read("c2-generator", GENERATED, CLIENT)?.as_deref(),
        Some(HINT)
    );

    // The handwritten neighbor, despite naming the generator in a comment.
    prompt(
        "c2-neighbor",
        "Change how ApiRequest.Json builds the request body in ItemClient.cs.",
    )?;
    assert_eq!(read("c2-neighbor", "client/ItemClient.cs", NEIGHBOR)?, None);

    // Switched off, the generated file takes the ordinary path, which adds nothing here.
    set_owner(false)?;
    prompt(
        "c2-off",
        "Change the httpPath that GetItemAsync calls, near line 4 of ItemClient.Generated.cs.",
    )?;
    assert_eq!(read("c2-off", GENERATED, CLIENT)?, None);
    Ok(())
}

#[test]
fn command_receipt_hooks_fail_open_and_deliver_once_for_the_observed_invocation() -> Result<()> {
    use airk_core::agent_assist::{
        hook::{PromptDetector, extract_prompt_with_detectors},
        receipt::{
            CaptureState, CommandResult, CommandResultInput, ExecutionDirectory, ResultFormat,
            Runner, TargetIdentity, Termination, ToolVersions, parse_command_result,
        },
        settings::{SettingChange, SettingsApply},
    };
    use airk_core::identity::{Incarnation, Sha256Digest};

    let root = tempfile::tempdir()?;
    let state = tempfile::tempdir()?;
    write(
        root.path(),
        "src/lib.rs",
        "pub fn reopens() -> bool { true }\n",
    )?;
    let service = common::Service::reviewed(root.path(), state.path(), "default");
    common::call(root.path(), state.path(), "default", &["index"])?;
    let cwd = folder(root.path())?;
    let caps = || -> Result<(Incarnation, bool)> {
        let ControlResponse::AgentHookCapabilities {
            instance,
            command_result,
        } = service.request(ControlMethod::AgentHookCapabilities {})
        else {
            anyhow::bail!("missing hook capability reply");
        };
        Ok((instance, command_result))
    };
    let (instance, enabled) = caps()?;
    assert!(!enabled);
    let ControlResponse::Health { observation } = service.request(ControlMethod::Health) else {
        anyhow::bail!("missing service health reply");
    };
    let service_sha256: Sha256Digest = observation.executable_sha256.parse()?;

    let capture = |id: &str, stdout: &str| {
        let versions = ToolVersions {
            cargo: "1.98.0".into(),
            rust: "1.98.0".into(),
            harness: "1.98.0".into(),
        };
        let roster = [TargetIdentity {
            package: "fixture".into(),
            target: "fixture".into(),
            executable: "target/debug/deps/fixture-56494.exe".into(),
        }];
        let parsed = parse_command_result(CommandResultInput {
            runner: Runner::Cargo,
            format: ResultFormat::CargoLibtestText,
            versions: Some(&versions),
            argv: &[
                "cargo",
                "test",
                "-p",
                "fixture",
                "--lib",
                "tests::reopens",
                "--",
                "--exact",
            ],
            host_execution_id: Some(id),
            execution_dir: Some(&ExecutionDirectory::HookCwd),
            termination: Termination::Exit { code: 0 },
            capture: CaptureState::Complete,
            stdout,
            stderr: "    Finished test [unoptimized + debuginfo] target(s) in 0.01s\n     Running unittests src/lib.rs (target/debug/deps/fixture-56494.exe)\n",
            expected_targets: Some(&roster),
            execution_witness: None,
        });
        assert!(matches!(parsed, CommandResult::Observed(_)));
        parsed.into()
    };
    let send = |session: &str, kind, extension, fence| -> Result<_> {
        let ControlMethod::AgentHook { mut event } = event(&cwd, kind) else {
            unreachable!()
        };
        event.session = session.into();
        event.command_result = extension;
        let method = ControlMethod::AgentHook { event };
        reply(if fence {
            common::block_on(airk_cli::service_runtime::request_for_instance(
                &service.control,
                method,
                instance,
            ))?
        } else {
            service.request(method)
        })
    };
    let other = || HookEventKind::PostToolUse {
        tool: ToolKind::Other,
        paths: Vec::new(),
    };
    let prompt = || {
        let (names, clues) = extract_prompt_with_detectors(
            "Did tests::reopens run?",
            &[PromptDetector::TestReceipt],
        );
        assert_eq!(clues.receipt_test(), Some("tests::reopens"));
        HookEventKind::UserPromptSubmit { names, clues }
    };
    const ZERO: &str = "\nrunning 0 tests\n\ntest result: ok. 0 passed; 0 failed; 0 ignored; 0 measured; 1 filtered out; finished in 0.00s\n";
    const GOOD: &str = "\nrunning 1 test\ntest tests::reopens ... ok\n\ntest result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.00s\n";
    let paired = |sha, session: &str, working_dir: &str| {
        let ControlMethod::AgentHook { mut event } = event(working_dir, other()) else {
            unreachable!()
        };
        event.session = session.into();
        event.command_result = Some(capture(session, ZERO));
        ControlMethod::AgentHookReceipt {
            service_sha256: sha,
            event,
        }
    };
    assert!(send("disabled", prompt(), None, false)?.add.is_none());
    assert!(
        send("disabled", other(), Some(capture("disabled", ZERO)), true)?
            .add
            .is_none()
    );
    let disabled = paired(service_sha256, "paired-disabled", &cwd);
    assert_eq!(
        disabled.metadata_relay_refusal(),
        Some("console_method_not_reviewed")
    );
    let disabled = service.request(disabled);
    if cfg!(windows) {
        assert!(reply(disabled)?.add.is_none());
    } else {
        assert!(
            matches!(disabled, ControlResponse::Failure { code } if code == "agent_hook_receipt_unsupported")
        );
    }

    let ControlResponse::AgentSettings { document } =
        service.request(ControlMethod::AgentSettings {
            section: String::new(),
        })
    else {
        anyhow::bail!("missing global hook settings");
    };
    let response = service.request(ControlMethod::AgentSettingsApply {
        request: SettingsApply {
            expected_revision: document.revision,
            section: String::new(),
            changes: vec![
                SettingChange {
                    key: "hooks.facts.commandReceipts".into(),
                    value: Some(true.into()),
                },
                SettingChange {
                    key: "hooks.facts.coveringTests".into(),
                    value: Some(false.into()),
                },
            ],
            restore_all: false,
            remove_section: false,
        },
    });
    assert!(matches!(response, ControlResponse::AgentSettings { .. }));
    assert_eq!(caps()?, (instance, true));
    assert!(send("disabled", prompt(), None, false)?.add.is_none());

    // The older adapter sends neither the extension nor an instance.
    assert_eq!(
        send("zero", prompt(), None, false)?.reason,
        HookReason::Observed
    );
    assert_eq!(
        send("zero", other(), None, false)?.reason,
        HookReason::NothingToAdd
    );
    assert!(
        send("zero", other(), Some(capture("unfenced", ZERO)), false)?
            .add
            .is_none()
    );
    let legacy_reply = send("zero", other(), Some(capture("zero", ZERO)), true)?;
    let receipt = legacy_reply.add.as_ref().context("a fenced zero receipt")?;
    assert!(receipt.contains("0 selected, 0 executed, 0 ignored"));
    assert!(receipt.contains("Execution of tests::reopens is unverified."));
    assert!(
        send("zero", other(), Some(capture("zero", ZERO)), true)?
            .add
            .is_none()
    );
    assert!(send("zero", prompt(), None, false)?.add.is_none());
    assert!(
        send("sibling-session", prompt(), None, false)?
            .add
            .is_none()
    );
    let wrong_image = paired(Sha256Digest::from_bytes([0; 32]), "wrong-image", &cwd);
    assert!(
        matches!(service.request(wrong_image), ControlResponse::Failure { code } if code == "agent_hook_service_image_changed")
    );
    let stale = common::block_on(airk_cli::service_runtime::request_for_instance(
        &service.control,
        paired(service_sha256, "wrong-instance", &cwd),
        Incarnation::from_bytes([0; 16]),
    ))?;
    assert!(
        matches!(stale, ControlResponse::Failure { code } if code == "service_instance_changed")
    );
    if cfg!(windows) {
        assert_eq!(
            reply(service.request(paired(service_sha256, "outside", &folder(state.path())?)))?
                .reason,
            HookReason::NotIndexed,
        );
        send("paired", prompt(), None, false)?;
        let installed = paired(service_sha256, "paired", &cwd);
        assert_eq!(reply(service.request(installed))?, legacy_reply);
        let repeated = paired(service_sha256, "paired", &cwd);
        assert!(reply(service.request(repeated))?.add.is_none());
    }

    // This actor first asks about the invocation after changing the source.
    assert!(
        send("edited", other(), Some(capture("previous", GOOD)), true)?
            .add
            .is_none()
    );
    write(
        root.path(),
        "src/lib.rs",
        "pub fn reopens() -> bool { false }\n",
    )?;
    send(
        "edited",
        HookEventKind::PostToolUse {
            tool: ToolKind::Edit,
            paths: vec!["src/lib.rs".into()],
        },
        None,
        false,
    )?;
    let history = send("edited", prompt(), None, false)?
        .add
        .context("historical receipt")?;
    assert!(history.contains("The summary is historical."));
    assert!(history.contains("Candidate revision unverified."));
    assert!(!history.contains("passed"));
    service.shutdown_reviewed()?;
    Ok(())
}

#[test]
fn a_repeated_dependency_read_reaches_the_later_dispatcher_branch() -> Result<()> {
    use airk_core::agent_assist::{
        hook::{Observation, PromptDetector, extract_prompt_with_detectors, line_sha256},
        settings::{SettingChange, SettingsApply},
    };

    const TARGET: &str = "src/handler.rs";
    const SOURCE: &str =
        "fn handle(response: wire::Response) {\n    wire::Response::body_parts(&response);\n}\n";
    let root = tempfile::tempdir()?;
    let state = tempfile::tempdir()?;
    write(root.path(), TARGET, SOURCE)?;
    write(
        root.path(),
        "Cargo.toml",
        r#"[package]
name = "reader"
version = "0.4.0"

[dependencies]
wire = { package = "edge-client", version = "0.12" }
"#,
    )?;
    write(
        root.path(),
        "Cargo.lock",
        r#"version = 4

[[package]]
name = "reader"
version = "0.4.0"
dependencies = ["edge-client"]

[[package]]
name = "edge-client"
version = "0.12.28"
"#,
    )?;
    let service = common::Service::reviewed(root.path(), state.path(), "default");
    common::call(root.path(), state.path(), "default", &["index"])?;
    let ControlResponse::AgentSettings { document } =
        service.request(ControlMethod::AgentSettings {
            section: String::new(),
        })
    else {
        anyhow::bail!("missing global hook settings");
    };
    let configured = service.request(ControlMethod::AgentSettingsApply {
        request: SettingsApply {
            expected_revision: document.revision,
            section: String::new(),
            changes: [
                ("hooks.facts.dependencyTargets", true),
                ("hooks.facts.coveringTests", false),
                ("hooks.facts.related", false),
            ]
            .into_iter()
            .map(|(key, value)| SettingChange {
                key: key.into(),
                value: Some(value.into()),
            })
            .collect(),
            restore_all: false,
            remove_section: false,
        },
    });
    assert!(matches!(configured, ControlResponse::AgentSettings { .. }));

    let cwd = folder(root.path())?;
    let (names, clues) = extract_prompt_with_detectors(
        "`cargo build -p reader` fails in `handler.rs`: no method named `body_parts` found for `wire::Response`. Fix the compile error.",
        &[PromptDetector::DependencyTarget],
    );
    assert_eq!(
        clues.dependency_fix(),
        Some(("wire", Some("reader"), Some("handler.rs")))
    );
    reply(service.request(event(
        &cwd,
        HookEventKind::UserPromptSubmit { names, clues },
    )))?;

    let path = format!("{cwd}/{TARGET}");
    let read = || -> Result<_> {
        let ControlMethod::AgentHook { mut event } = event(
            &cwd,
            HookEventKind::PostToolUse {
                tool: ToolKind::Read,
                paths: vec![path.clone()],
            },
        ) else {
            unreachable!()
        };
        event.observations.push(Observation {
            path: path.clone(),
            first_line: Some(1),
            last_line: Some(3),
            line_sha256: SOURCE.lines().map(line_sha256).collect(),
        });
        reply(service.request(ControlMethod::AgentHook { event }))
    };
    let first = read()?;
    assert_eq!(first.reason, HookReason::Added, "{first:?}");
    let addition = first.add.context("C4 dependency hint")?;
    assert!(addition.contains("0.12.28"), "{addition}");

    let repeated = read()?;
    // A duplicate C4 hint leaves the dispatcher open to later read handling.
    // The fixture disables related hints, so that branch returns Disabled.
    assert_eq!(repeated.reason, HookReason::Disabled, "{repeated:?}");
    assert!(repeated.add.is_none());
    Ok(())
}
