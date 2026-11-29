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
    for (name, map, scale) in [
        ("cover-only", false, 1.0),
        ("small-map", true, 0.5),
        ("default-map", true, 1.0),
    ] {
        let changes = [
            ("hooks.facts.map", json!(map)),
            ("hooks.facts.subagentMap", json!(map)),
            ("hooks.facts.coveringTests", json!(true)),
            ("hooks.facts.related", json!(false)),
            ("hooks.prompt.useNames", json!(false)),
            ("map.budget.scale", json!(scale)),
            ("trace.label", json!(name)),
        ]
        .into_iter()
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
                && !settings.fact_related
                && !settings.prompt_use_names
                && settings.map_budget_scale == scale,
            "fixture settings mismatch for {name}"
        );
        profiles.insert(
            name.into(),
            json!({"profile": name, "settings_digest": resolved.digest,
            "map_enabled": settings.fact_map, "map_budget_scale": settings.map_budget_scale,
            "trace_level": settings.trace_level, "covering_enabled": settings.fact_covering, "related_enabled": settings.fact_related}),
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
    let service = common::Service::reviewed(&seed, &seed_data, "default");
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
