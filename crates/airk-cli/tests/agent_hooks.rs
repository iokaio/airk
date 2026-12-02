// SPDX-License-Identifier: Apache-2.0
//! The hook operation through a real private service and its canonical open read
//! (`docs/arbiter/back-to-rust.md` Phase 2; contract `airk-core/src/agent_assist/CONTRACT.md`
//! decisions A4 to A6). Literal expectations on an original fictional fixture.
use airk_core::agent_assist::hook::{
    HOOK_SCHEMA, HookClient, HookEvent, HookEventKind, HookReason, HookReply, StartSource, ToolKind,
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

fn reply(response: ControlResponse) -> Result<HookReply> {
    match response {
        ControlResponse::AgentHook { reply } => Ok(reply),
        _ => anyhow::bail!("not a hook reply"),
    }
}

#[track_caller]
fn assert_unbound_hook(reply: HookReply) {
    assert_eq!(
        (reply.reason, reply.add.as_deref()),
        (HookReason::Disabled, None),
        "{reply:?}"
    );
}

fn assert_no_hook_state(control: &Path) -> Result<()> {
    for name in [
        "workbench-records",
        "agent-sessions.json",
        "agent-trace.jsonl",
        "agent-trace.1.jsonl",
    ] {
        assert!(!control.join(name).try_exists()?, "unexpected {name}");
    }
    Ok(())
}

fn hook_command(
    control: &Path,
    args: &[&str],
    input: &serde_json::Value,
) -> Result<common::ctl::Ctl> {
    let mut ctl = common::ctl::Ctl::new();
    ctl.arg("--service-runtime-dir")
        .arg(control)
        .arg("hook")
        .args(args)
        .input(serde_json::to_vec(input)?);
    Ok(ctl)
}

#[track_caller]
fn assert_silent_output(output: std::process::Output) {
    assert_eq!(output.status.code(), Some(0), "{output:?}");
    assert!(output.stdout.is_empty(), "{output:?}");
    assert!(output.stderr.is_empty(), "{output:?}");
}

fn assert_silent_hook(control: &Path, args: &[&str], input: serde_json::Value) -> Result<()> {
    assert_silent_output(hook_command(control, args, &input)?.output()?);
    Ok(())
}

fn post_tool(tool: ToolKind, paths: impl IntoIterator<Item = String>) -> HookEventKind {
    HookEventKind::PostToolUse {
        tool,
        paths: paths.into_iter().collect(),
    }
}

fn prompt_marker() -> HookEventKind {
    HookEventKind::UserPromptSubmit {
        names: Vec::new(),
        clues: Default::default(),
    }
}

/// Capture the adapter's typed request, forward it to the native fixture, and
/// return the actual service reply to the adapter.
fn assert_adapted_hook(
    service: &common::Service,
    args: &[&str],
    input: serde_json::Value,
    expected: HookEventKind,
) -> Result<()> {
    use airk_core::service::{ControlRequest, PROTOCOL_VERSION};
    use airk_ipc::endpoint::{Listener, endpoint, read_message, write_message};
    use std::time::Duration;

    let client = HookClient::parse(args[0]).context("fixture hook client")?;
    let session = input["session_id"]
        .as_str()
        .or_else(|| input["sessionId"].as_str())
        .context("fixture hook session")?;
    let cwd = input["cwd"].as_str().context("fixture hook cwd")?;
    let ingress = tempfile::tempdir()?;
    let mut ctl = hook_command(ingress.path(), args, &input)?;
    common::block_on(async {
        let mut listener = Listener::bind(&endpoint(ingress.path(), "control")?)?;
        let adapter = tokio::task::spawn_blocking(move || ctl.output());
        let intake = async {
            let wait = Duration::from_secs(8);
            let mut stream = tokio::time::timeout(wait, listener.accept()).await??;
            let request: ControlRequest = read_message(&mut stream, wait)
                .await?
                .context("adapter sent no hook request")?;
            assert_eq!(
                (request.protocol, request.expected_instance),
                (PROTOCOL_VERSION, None)
            );
            let ControlMethod::AgentHook { event } = &request.method else {
                anyhow::bail!("expected the adapter's unbound hook request");
            };
            assert_eq!(
                (event.client, event.session.as_str(), event.cwd.as_str()),
                (client, session, cwd)
            );
            assert_eq!(event.event, expected);
            event.validate()?;

            let response =
                airk_cli::service_runtime::request(&service.control, request.method).await?;
            write_message(&mut stream, &response, wait).await?;
            assert_unbound_hook(reply(response)?);
            Ok::<_, anyhow::Error>(())
        };
        let (output, intake) = tokio::join!(adapter, intake);
        intake.with_context(|| format!("hook intake for {client:?} session {session}"))?;
        assert_silent_output(output??);
        Ok(())
    })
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
fn session_and_edit_hooks_stay_silent_in_indexed_and_unindexed_folders() -> Result<()> {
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
    let edited = format!("{cwd}/src/App/Widget.cs");

    for source in [
        StartSource::Startup,
        StartSource::Resume,
        StartSource::Compact,
    ] {
        assert_unbound_hook(reply(
            service.request(event(&cwd, HookEventKind::SessionStart { source })),
        )?);
    }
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
    assert_unbound_hook(reply(service.request(edit()))?);
    assert_unbound_hook(reply(service.request(edit()))?);
    let elsewhere = tempfile::tempdir()?;
    let outside = folder(elsewhere.path())?;
    assert_unbound_hook(reply(service.request(event(
        &outside,
        HookEventKind::PostToolUse {
            tool: ToolKind::Edit,
            paths: vec![format!("{outside}/a.cs")],
        },
    )))?);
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
    assert!(sessions.iter().all(|s| s.key.session != "session-1"));

    assert_unbound_hook(reply(
        service.request(event(&cwd, HookEventKind::SessionEnd)),
    )?);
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

    // Apply and restore legacy settings through the service while hooks stay silent.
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
    assert_unbound_hook(reply(service.request(event(
        &cwd,
        HookEventKind::SessionStart {
            source: StartSource::Startup,
        },
    )))?);
    assert_unbound_hook(reply(service.request(edit()))?);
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
    assert_unbound_hook(reply(service.request(edit()))?);
    let restored = settings(apply(&shadow.revision, Vec::new(), true))?;
    assert!(
        restored.entries.iter().all(|e| !e.stored),
        "Restore All Defaults"
    );
    assert_eq!(restored.digest, default_digest);
    assert_unbound_hook(reply(service.request(edit()))?);
    assert_unbound_hook(reply(
        service.request(event(&cwd, HookEventKind::SessionEnd)),
    )?);

    // Exercise explicit indexed tools after checking the fresh settings and restore behavior.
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
    common::block_on(common::set_agent_tool(
        &service.control,
        "tools.coveringTests.enabled",
        true,
    ))?;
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
    check_indexed_result_transports(&service)?;
    let related = common::call(
        root.path(),
        state.path(),
        "default",
        &["related", "WidgetBuilder"],
    )?;
    let related = schema_of(&related, "airk.agent.related/1")?;
    assert_eq!(related["target"]["path"], "src/App/Widget.cs", "{related}");
    common::block_on(common::set_agent_tool(
        &service.control,
        "tools.map.enabled",
        true,
    ))?;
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

    let claude_edit = |cwd: &str, path: &str| {
        serde_json::json!({"session_id": "session-2", "transcript_path": "C:/t.jsonl", "cwd": cwd,
            "hook_event_name": "PostToolUse", "tool_name": "Edit", "tool_use_id": "t-1",
            "tool_input": {"file_path": path, "old_string": "1", "new_string": "2"}, "tool_response": {}})
    };
    let outside_file = format!("{outside}/a.cs");
    for (folder, path) in [(&cwd, &edited), (&outside, &outside_file)] {
        assert_adapted_hook(
            &service,
            &["claude-code"],
            claude_edit(folder, path),
            post_tool(ToolKind::Edit, [path.clone()]),
        )?;
    }
    assert_silent_hook(
        &service.control,
        &["claude-code"],
        serde_json::json!({"not": "an event"}),
    )?;

    // Codex and Copilot carry the same apply_patch edit in their own input shapes.
    let patch = "*** Begin Patch\n*** Update File: src/App/Widget.cs\n@@\n-1\n+2\n*** End Patch";
    let patch_event = || post_tool(ToolKind::Edit, ["src/App/Widget.cs".into()]);
    assert_adapted_hook(
        &service,
        &["codex"],
        serde_json::json!({"session_id": "codex-1", "turn_id": "t-1", "cwd": cwd, "hook_event_name": "PostToolUse",
            "model": "m", "permission_mode": "default", "tool_name": "apply_patch", "tool_input": {"command": patch},
            "tool_response": "Success", "tool_use_id": "call-1"}),
        patch_event(),
    )?;
    assert_adapted_hook(
        &service,
        &["copilot", "postToolUse"],
        serde_json::json!({"sessionId": "copilot-1", "timestamp": 1, "cwd": cwd, "toolCallId": "call-1",
            "toolName": "apply_patch", "toolArgs": patch,
            "toolResult": {"resultType": "success", "textResultForLlm": "Success"}}),
        patch_event(),
    )?;
    // Copilot's input names no event. Exercise the invocation without a command-line event too.
    assert_silent_hook(
        &service.control,
        &["copilot"],
        serde_json::json!({"sessionId": "copilot-2", "cwd": cwd, "source": "new"}),
    )?;

    // Optionally time the silent unindexed hook using a separate adapter executable.
    if let Some(airkctl) = std::env::var_os("AIRK_HOOK_TIMING_AIRKCTL") {
        let control = &service.control;
        let mut times = Vec::new();
        for _ in 0..20 {
            let started = std::time::Instant::now();
            let mut child = std::process::Command::new(&airkctl)
                .arg("--service-runtime-dir")
                .arg(control)
                .args(["hook", "claude-code"])
                .stdin(std::process::Stdio::piped())
                .stdout(std::process::Stdio::piped())
                .stderr(std::process::Stdio::piped())
                .spawn()?;
            use std::io::Write;
            child.stdin.take().context("stdin")?.write_all(
                claude_edit(&outside, &format!("{outside}/a.cs"))
                    .to_string()
                    .as_bytes(),
            )?;
            let output = child.wait_with_output()?;
            times.push(started.elapsed().as_secs_f64() * 1000.0);
            assert_eq!(output.status.code(), Some(0), "{output:?}");
            assert!(
                output.stdout.is_empty() && output.stderr.is_empty(),
                "{output:?}"
            );
        }
        times.sort_by(f64::total_cmp);
        println!(
            "not-indexed hook answer through airkctl: median {:.1} ms, slowest {:.1} ms",
            times[10], times[19]
        );
    }

    service.shutdown_reviewed()?;
    // With the service stopped, the same adapter still exits silently.
    assert_silent_hook(
        &service.control,
        &["claude-code"],
        claude_edit(&cwd, &edited),
    )?;
    Ok(())
}

// An original fictional fixture reproduces the sequence of tool results without the study sources.
#[test]
fn covering_fixture_read_search_edit_and_prompt_hooks_stay_silent() -> Result<()> {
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
    // Replay the historical covering-only configuration.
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
    let known = format!("{cwd}/{known_file}");
    let fresh = format!("{cwd}/{fresh_file}");
    let edited = format!("{cwd}/{target}");
    let adapter =
        |event, expected| assert_adapted_hook(&service, &["claude-code"], event, expected);
    let call = |session: &str,
                (tool, kind): (&str, ToolKind),
                input: serde_json::Value,
                response: Option<serde_json::Value>| {
        let field = if kind == ToolKind::Search {
            "path"
        } else {
            "file_path"
        };
        let expected = post_tool(kind, input[field].as_str().map(str::to_owned));
        let mut event = json!({"cwd": cwd, "session_id": session, "hook_event_name":"PostToolUse",
            "tool_name":tool,"tool_input":input});
        if let Some(response) = response {
            event["tool_response"] = response;
        }
        adapter(event, expected)
    };
    let read = |session: &str,
                path: &str,
                source: &str,
                start: usize,
                count: usize|
     -> Result<()> {
        let content = source
            .lines()
            .skip(start - 1)
            .take(count)
            .collect::<Vec<_>>()
            .join("\n");
        call(
            session,
            ("Read", ToolKind::Read),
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
            ("Edit", ToolKind::Edit),
            json!({"file_path":edited, "old_string":"=> 1", "new_string":"=> 2"}),
            Some(json!({"filePath":edited,"oldString":"=> 1","newString":"=> 2"})),
        )
    };

    let early = "replay-first-source-read";
    read(early, &known, KNOWN, 1, KNOWN.lines().count())?;
    read(early, &edited, SOURCE, 5, 1)?;
    call(
        early,
        ("Read", ToolKind::Read),
        json!({"file_path":edited}),
        None,
    )?;
    call(
        early,
        ("Read", ToolKind::Read),
        json!({"file_path":edited}),
        Some(json!({"is_error":true,"error":"read failed"})),
    )?;
    read(early, &edited, &SOURCE.replace("=> 1", "=> 7"), 4, 1)?;
    read(early, &edited, SOURCE, 4, 1)?;
    read(early, &edited, SOURCE, 4, 1)?;
    call(
        early,
        ("Grep", ToolKind::Search),
        json!({"pattern":"AdvancePage","path":cwd,"output_mode":"files_with_matches"}),
        Some(json!({"mode":"files_with_matches","filenames":[fresh],"numFiles":1})),
    )?;
    edit(early)?;
    edit(early)?;

    let recorded = "replay-recorded";
    read(recorded, &known, KNOWN, 1, KNOWN.lines().count())?;
    call(
        recorded,
        ("Grep", ToolKind::Search),
        json!({"pattern":"PageCursor","path":cwd,"output_mode":"files_with_matches"}),
        Some(json!({"mode":"files_with_matches","filenames":[fresh],"numFiles":1})),
    )?;
    edit(recorded)?;
    edit(recorded)?;

    // Replay partial reads, content searches and absent or failed results.
    let partial = "replay-partial";
    read(partial, &known, KNOWN, 7, 1)?;
    call(
        partial,
        ("Grep", ToolKind::Search),
        json!({"pattern":"AdvancePage","path":known,"output_mode":"content"}),
        Some(
            json!({"mode":"content","content":format!("{known}:14:        Assert.Equal(1, PageCursor.AdvancePage());"),"filenames":[]}),
        ),
    )?;
    call(
        partial,
        ("Read", ToolKind::Read),
        json!({"file_path":fresh}),
        None,
    )?;
    call(
        partial,
        ("Read", ToolKind::Read),
        json!({"file_path":known}),
        Some(json!({"is_error":true,"error":"read failed"})),
    )?;
    // A genuine result from earlier file content cannot prove the current relationship.
    call(
        partial,
        ("Read", ToolKind::Read),
        json!({"file_path":fresh, "offset":9, "limit":1}),
        Some(
            json!({"type":"text","file":{"filePath":fresh,"startLine":9,"numLines":1,
            "totalLines":FRESH.lines().count(),"content":"        Assert.True(true);"}}),
        ),
    )?;
    edit(partial)?;
    edit(partial)?;
    edit("replay-independent")?;
    edit("replay-independent")?;
    let all_known = "replay-all-known";
    read(all_known, &known, KNOWN, 1, KNOWN.lines().count())?;
    read(all_known, &fresh, FRESH, 1, FRESH.lines().count())?;
    read(all_known, &edited, SOURCE, 4, 1)?;
    edit(all_known)?;
    edit(all_known)?;
    replay_prompt_profiles(
        &service,
        |session, prompt| {
            adapter(
                json!({
                    "cwd":cwd, "session_id":session, "hook_event_name":"UserPromptSubmit", "prompt":prompt
                }),
                prompt_marker(),
            )
        },
        |session| read(session, &edited, SOURCE, 4, 1),
        |session| read(session, &known, KNOWN, 1, KNOWN.lines().count()),
    )?;

    // Replay a read and edit with the old onRead setting turned off.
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
    read(edit_only, &edited, SOURCE, 4, 1)?;
    edit(edit_only)?;
    service.shutdown_reviewed()?;
    Ok(())
}

fn replay_prompt_profiles(
    service: &common::Service,
    submit: impl Fn(&str, &str) -> Result<()>,
    read_source: impl Fn(&str) -> Result<()>,
    read_bookmarks: impl Fn(&str) -> Result<()>,
) -> Result<()> {
    use airk_core::agent_assist::settings::{SettingChange, SettingsApply};
    use serde_json::json;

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
        let replay = |suffix, prompts: &[&str]| {
            let session = format!("ranking-{mode}-{suffix}");
            for prompt in prompts {
                submit(&session, prompt)?;
            }
            read_source(&session)
        };
        replay("no-clue", &[])?;
        replay("ambiguous", &["Inspect AdvancePage."])?;
        replay("restore", &["Inspect RestoresPlace."])?;
        replay("margin", &["Inspect FindsMargin."])?;
        if mode != "off" {
            replay(
                "replacement",
                &["Inspect FindsMargin.", "Inspect RestoresPlace."],
            )?;
            replay("cleared", &["Inspect RestoresPlace.", "Thanks."])?;
        }
        let single = format!("ranking-{mode}-one-candidate");
        read_bookmarks(&single)?;
        submit(&single, "Inspect RestoresPlace.")?;
        read_source(&single)?;
    }
    assert!(!service.control.join("agent-trace.jsonl").exists());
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
fn generated_and_handwritten_file_hooks_stay_silent() -> Result<()> {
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
    // Replay both states of the old generated-owner setting.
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
    let adapter =
        |event, expected| assert_adapted_hook(&service, &["claude-code"], event, expected);
    let prompt = |session: &str, text: &str| {
        adapter(
            json!({"cwd": cwd, "session_id": session,
                "hook_event_name": "UserPromptSubmit", "prompt": text}),
            prompt_marker(),
        )
    };
    let read = |session: &str, relative: &str, source: &str| {
        let path = format!("{cwd}/{relative}");
        let count = source.lines().count();
        adapter(
            json!({"cwd": cwd, "session_id": session, "hook_event_name": "PostToolUse",
            "tool_name": "Read", "tool_input": {"file_path": path},
            "tool_response": {"type": "text", "file": {"filePath": path, "startLine": 1,
                "numLines": count, "totalLines": count, "content": source.trim_end_matches('\n')}}}),
            post_tool(ToolKind::Read, [path]),
        )
    };
    const GENERATED: &str = "client/ItemClient.Generated.cs";
    // Repeated reads after field, method or generator requests all use the same fixture.
    prompt(
        "c2-field",
        "Change the httpPath that GetItemAsync calls, near line 4 of ItemClient.Generated.cs.",
    )?;
    read("c2-field", GENERATED, CLIENT)?;
    read("c2-field", GENERATED, CLIENT)?;
    prompt(
        "c2-method",
        "Change the return type of GetItemAsync in ItemClient.Generated.cs.",
    )?;
    read("c2-method", GENERATED, CLIENT)?;
    prompt(
        "c2-generator",
        "Change how this file is generated: format the HTTP path in each method's <summary> as inline code.",
    )?;
    read("c2-generator", GENERATED, CLIENT)?;

    // The handwritten neighbor, despite naming the generator in a comment.
    prompt(
        "c2-neighbor",
        "Change how ApiRequest.Json builds the request body in ItemClient.cs.",
    )?;
    read("c2-neighbor", "client/ItemClient.cs", NEIGHBOR)?;

    // Replay the field request with the old setting switched off.
    set_owner(false)?;
    prompt(
        "c2-off",
        "Change the httpPath that GetItemAsync calls, near line 4 of ItemClient.Generated.cs.",
    )?;
    read("c2-off", GENERATED, CLIENT)?;
    Ok(())
}

#[test]
fn command_receipt_hooks_stay_silent_and_keep_native_admission_fences() -> Result<()> {
    use airk_core::agent_assist::{
        hook::{PromptDetector, extract_prompt_with_detectors},
        receipt::{
            CaptureState, CommandResult, CommandResultExtension, CommandResultInput, Completion,
            Coverage, ExecutionDirectory, NamedOutcome, ResultFormat, Runner, Selection,
            TargetIdentity, TargetRow, Termination, TestFilter, TestOutcome, ToolVersions,
            parse_command_result,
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

    let capture = |id: &str, stdout: &str, count, named| {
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
        let CommandResult::Observed(observation) = parsed else {
            panic!("expected typed receipt for {id}: {parsed:?}");
        };
        assert_eq!(observation.completion, Completion::FinishedTests);
        assert_eq!(observation.target_coverage, Coverage::Complete);
        assert_eq!(
            observation.targets,
            [TargetRow {
                identity: roster[0].clone(),
                coverage: Coverage::Complete,
                selected: Some(count),
                executed: Some(count),
                ignored: Some(0),
                named,
            }]
        );
        let Selection::Known(selection) = &observation.selection else {
            panic!("expected exact selection for {id}: {observation:?}");
        };
        assert_eq!(
            selection.filter,
            TestFilter::Exact {
                name: "tests::reopens".into()
            }
        );
        CommandResultExtension::Observed(observation)
    };
    let send = |session: &str, kind, extension, fence| -> Result<()> {
        let ControlMethod::AgentHook { mut event } = event(&cwd, kind) else {
            unreachable!()
        };
        event.session = session.into();
        event.command_result = extension;
        event.validate()?;
        let method = ControlMethod::AgentHook { event };
        let response = if fence {
            common::block_on(airk_cli::service_runtime::request_for_instance(
                &service.control,
                method,
                instance,
            ))?
        } else {
            service.request(method)
        };
        assert_unbound_hook(reply(response)?);
        Ok(())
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
    let zero = |id: &str| capture(id, ZERO, 0, Vec::new());
    let paired = |sha, session: &str, working_dir: &str| {
        let ControlMethod::AgentHook { mut event } = event(working_dir, other()) else {
            unreachable!()
        };
        event.session = session.into();
        event.command_result = Some(zero(session));
        event.validate().expect("valid fixture receipt event");
        ControlMethod::AgentHookReceipt {
            service_sha256: sha,
            event,
        }
    };
    send("disabled", prompt(), None, false)?;
    send("disabled", other(), Some(zero("disabled")), true)?;
    let disabled = paired(service_sha256, "paired-disabled", &cwd);
    assert_eq!(
        disabled.metadata_relay_refusal(),
        Some("console_method_not_reviewed")
    );
    let disabled = service.request(disabled);
    if cfg!(windows) {
        assert_unbound_hook(reply(disabled)?);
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
    assert_eq!(caps()?, (instance, false));
    send("disabled", prompt(), None, false)?;

    // Replay old adapters without an extension or instance and newer fenced observations.
    send("zero", prompt(), None, false)?;
    send("zero", other(), None, false)?;
    send("zero", other(), Some(zero("unfenced")), false)?;
    send("zero", other(), Some(zero("zero")), true)?;
    send("zero", other(), Some(zero("zero")), true)?;
    send("zero", prompt(), None, false)?;
    send("sibling-session", prompt(), None, false)?;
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
        assert_unbound_hook(reply(service.request(paired(
            service_sha256,
            "outside",
            &folder(state.path())?,
        )))?);
        send("paired", prompt(), None, false)?;
        assert_unbound_hook(reply(service.request(paired(
            service_sha256,
            "paired",
            &cwd,
        )))?);
        assert_unbound_hook(reply(service.request(paired(
            service_sha256,
            "paired",
            &cwd,
        )))?);
    }

    let assert_no_receipts = || -> Result<()> {
        assert_no_hook_state(&service.control)?;
        let ControlResponse::AgentSessions { sessions, cleared } =
            service.request(ControlMethod::AgentSessions {
                clear: false,
                client: None,
                session: None,
            })
        else {
            anyhow::bail!("missing legacy sessions response");
        };
        assert!(sessions.is_empty(), "unexpected legacy hook sessions");
        assert_eq!(cleared, 0);
        Ok(())
    };
    assert_no_receipts()?;

    // Keep the sequence in which a prompt asks about a command observed before a source edit.
    let before_edit = capture(
        "previous",
        GOOD,
        1,
        vec![NamedOutcome {
            name: "tests::reopens".into(),
            outcome: TestOutcome::Passed,
        }],
    );
    send("edited", other(), Some(before_edit), true)?;
    assert_no_receipts()?;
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
    send("edited", prompt(), None, false)?;

    let bash = serde_json::json!({
        "cwd": cwd, "session_id": "receipt-adapter", "hook_event_name": "PostToolUse",
        "tool_name": "Bash", "tool_use_id": "receipt-call",
        "tool_input": {"command": "cargo test -p fixture --lib tests::reopens -- --exact"},
        "tool_response": {"stdout": ZERO, "stderr": "", "isImage": false, "interrupted": false}
    });
    let adapter =
        |event, expected| assert_adapted_hook(&service, &["claude-code"], event, expected);
    adapter(bash.clone(), other())?;
    adapter(bash, other())?;
    adapter(
        serde_json::json!({
            "cwd": cwd, "session_id": "receipt-adapter", "hook_event_name": "UserPromptSubmit",
            "prompt": "Did tests::reopens run?"
        }),
        prompt_marker(),
    )?;
    assert_no_receipts()?;
    service.shutdown_reviewed()?;
    Ok(())
}

#[test]
fn dependency_prompt_and_repeated_reads_stay_silent() -> Result<()> {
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
    let prompt = "`cargo build -p reader` fails in `handler.rs`: no method named `body_parts` found for `wire::Response`. Fix the compile error.";
    let (names, clues) = extract_prompt_with_detectors(prompt, &[PromptDetector::DependencyTarget]);
    assert_eq!(
        clues.dependency_fix(),
        Some(("wire", Some("reader"), Some("handler.rs")))
    );
    assert_unbound_hook(reply(service.request(event(
        &cwd,
        HookEventKind::UserPromptSubmit { names, clues },
    )))?);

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
    assert_unbound_hook(read()?);
    assert_unbound_hook(read()?);

    let adapter =
        |event, expected| assert_adapted_hook(&service, &["claude-code"], event, expected);
    adapter(
        serde_json::json!({
            "cwd": cwd, "session_id": "dependency-adapter", "hook_event_name": "UserPromptSubmit",
            "prompt": prompt
        }),
        prompt_marker(),
    )?;
    let read = serde_json::json!({
        "cwd": cwd, "session_id": "dependency-adapter", "hook_event_name": "PostToolUse",
        "tool_name": "Read", "tool_input": {"file_path": path},
        "tool_response": {"type": "text", "file": {"filePath": path, "startLine": 1,
            "numLines": 3, "totalLines": 3, "content": SOURCE.trim_end_matches('\n')}}
    });
    let read_event = post_tool(ToolKind::Read, [path]);
    adapter(read.clone(), read_event.clone())?;
    adapter(read, read_event)?;
    Ok(())
}
