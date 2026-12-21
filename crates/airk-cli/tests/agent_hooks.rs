// SPDX-License-Identifier: Apache-2.0
//! Trim hook refusal and protected explicit reads through a real private service.
use airk_core::agent_assist::hook::{
    HOOK_SCHEMA, HookClient, HookEvent, HookEventKind, StartSource, ToolKind,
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

#[track_caller]
fn assert_hook_refused(response: ControlResponse) {
    assert!(
        matches!(&response, ControlResponse::Failure { code } if code == "scoped_read_unavailable"),
        "{}",
        serde_json::to_string(&response).unwrap_or_default()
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

fn check_indexed_result_transports(service: &common::Service) -> Result<()> {
    use airk_core::agent_assist::hook::EvidenceSource;
    use airkctl::project_indexed_result;
    use serde_json::json;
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
        let reply =
            session.request(id, "tools/call", json!({"name":name,"arguments":arguments}))?;
        common::http::assert_open_read_refused(&reply)?;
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

    assert_hook_refused(service.request(ControlMethod::AgentHookPromptContext {
        cwd: cwd.clone(),
        profile: None,
        budget_ms: 50,
    }));
    assert_hook_refused(service.request(ControlMethod::AgentHookCapabilities {}));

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
        assert_hook_refused(service.request(event(&cwd, kind)));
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
    assert_hook_refused(service.request(ControlMethod::AgentHookCapabilities {}));
    let ControlResponse::Health { observation } = service.request(ControlMethod::Health) else {
        anyhow::bail!("missing service health reply");
    };
    let instance = observation.instance;

    let stale = airk_core::identity::Incarnation::from_bytes([0; 16]);
    assert_ne!(instance, stale);
    let cwd = folder(root.path())?;
    let refused = common::block_on(crate::common::registry::request_for_instance(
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
        assert_hook_refused(service.request(event(&cwd, HookEventKind::SessionStart { source })));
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
    assert_hook_refused(service.request(edit()));
    assert_hook_refused(service.request(edit()));
    let elsewhere = tempfile::tempdir()?;
    let outside = folder(elsewhere.path())?;
    assert_hook_refused(service.request(event(
        &outside,
        HookEventKind::PostToolUse {
            tool: ToolKind::Edit,
            paths: vec![format!("{outside}/a.cs")],
        },
    )));
    let retired = service.request(ControlMethod::AgentSessions {
        clear: false,
        client: None,
        session: None,
    });
    assert!(matches!(retired, ControlResponse::Failure { code }
        if code == "workbench_trail_scope_required"));

    assert_hook_refused(service.request(event(&cwd, HookEventKind::SessionEnd)));
    let retired = service.request(ControlMethod::AgentSessions {
        clear: true,
        client: None,
        session: None,
    });
    assert!(matches!(retired, ControlResponse::Failure { code }
        if code == "workbench_trail_scope_required"));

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
    assert_hook_refused(service.request(event(
        &cwd,
        HookEventKind::SessionStart {
            source: StartSource::Startup,
        },
    )));
    assert_hook_refused(service.request(edit()));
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
    assert_hook_refused(service.request(edit()));
    let restored = settings(apply(&shadow.revision, Vec::new(), true))?;
    assert!(
        restored.entries.iter().all(|e| !e.stored),
        "Restore All Defaults"
    );
    assert_eq!(restored.digest, default_digest);
    assert_hook_refused(service.request(edit()));
    assert_hook_refused(service.request(event(&cwd, HookEventKind::SessionEnd)));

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
    let found = schema_of(&found, "airk.agent.find/2")?;
    let first = &found["result"]["output"]["results"][0];
    assert_eq!(first["path"], "src/App/Widget.cs", "{found}");
    assert_eq!(first["hit"], "definition", "{found}");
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

    assert_no_hook_state(&service.control)?;
    service.shutdown_reviewed()?;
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
    assert_hook_refused(service.request(ControlMethod::AgentHookCapabilities {}));
    let ControlResponse::Health { observation } = service.request(ControlMethod::Health) else {
        anyhow::bail!("missing service health reply");
    };
    let instance = observation.instance;
    let service_sha256: Sha256Digest = observation.executable_sha256.parse()?;

    let capture = |id: &str, stdout: &str, count, named| {
        let versions = ToolVersions {
            cargo: "1.100.1".into(),
            rust: "1.100.1".into(),
            harness: "1.100.1".into(),
        };
        let roster = [TargetIdentity {
            package: "fixture".into(),
            target: "fixture".into(),
            executable:
                "target/debug/build/fixture/56494abcd1234a20/out/fixture-56494abcd1234a20.exe"
                    .into(),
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
            stderr: "    Finished `test` profile [unoptimized + debuginfo] target(s) in 0.01s\n     Running unittests src/lib.rs (target/debug/build/fixture/56494abcd1234a20/out/fixture-56494abcd1234a20.exe)\n",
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
            common::block_on(crate::common::registry::request_for_instance(
                &service.control,
                method,
                instance,
            ))?
        } else {
            service.request(method)
        };
        assert_hook_refused(response);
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
    assert_hook_refused(service.request(disabled));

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
    assert_hook_refused(service.request(ControlMethod::AgentHookCapabilities {}));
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
    assert_hook_refused(service.request(wrong_image));
    let stale = common::block_on(crate::common::registry::request_for_instance(
        &service.control,
        paired(service_sha256, "wrong-instance", &cwd),
        Incarnation::from_bytes([0; 16]),
    ))?;
    assert!(
        matches!(stale, ControlResponse::Failure { code } if code == "service_instance_changed")
    );
    if cfg!(windows) {
        assert_hook_refused(service.request(paired(
            service_sha256,
            "outside",
            &folder(state.path())?,
        )));
        send("paired", prompt(), None, false)?;
        assert_hook_refused(service.request(paired(service_sha256, "paired", &cwd)));
        assert_hook_refused(service.request(paired(service_sha256, "paired", &cwd)));
    }

    let assert_no_receipts = || -> Result<()> {
        assert_no_hook_state(&service.control)?;
        let retired = service.request(ControlMethod::AgentSessions {
            clear: false,
            client: None,
            session: None,
        });
        assert!(matches!(retired, ControlResponse::Failure { code }
            if code == "workbench_trail_scope_required"));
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
    assert_hook_refused(service.request(event(
        &cwd,
        HookEventKind::UserPromptSubmit { names, clues },
    )));

    let path = format!("{cwd}/{TARGET}");
    let read = || {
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
        service.request(ControlMethod::AgentHook { event })
    };
    assert_hook_refused(read());
    assert_hook_refused(read());

    assert_no_hook_state(&service.control)?;
    service.shutdown_reviewed()?;
    Ok(())
}
