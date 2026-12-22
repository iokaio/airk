// SPDX-License-Identifier: Apache-2.0
//! The owner's agent settings over the real private service, and the indexed tools they govern.
use airk_core::agent_assist::settings::{SettingChange, SettingsApply, SettingsDocument};
use airk_core::service::{ControlMethod, ControlResponse};
use anyhow::{Context, Result};
use serde_json::json;
use std::{fs, path::Path};
mod common;

fn write(root: &Path, path: &str, text: &str) -> Result<()> {
    let target = root.join(path);
    fs::create_dir_all(target.parent().context("parent")?)?;
    fs::write(target, text)?;
    Ok(())
}

/// An MCP client that names no index gets a refusal, however the tools are set.
fn check_unscoped_mcp_calls(service: &common::Service) -> Result<()> {
    common::block_on(common::set_agent_tool(
        &service.control,
        "tools.related.enabled",
        true,
    ))?;

    let mut session =
        common::http::HttpMcpSession::start(&service.control, common::http::Scope::none())?;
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
    let find = session.request(
        2,
        "tools/call",
        json!({"name":"find_code","arguments":{"query":"WidgetBuilder"}}),
    )?;
    common::http::assert_open_read_refused(&find)?;
    let related = session.request(
        3,
        "tools/call",
        json!({"name":"related_code","arguments":{"target":"WidgetBuilder","focus":"callers"}}),
    )?;
    assert_eq!(
        common::http::agent_error(&related)?,
        &json!({"code":"scoped_read_unavailable",
            "message":"Nothing that agents may read is there. Check the path, or ask the user to check the default search location and Available to AI agents in Admin.",
            "retryable":false}),
        "{related}"
    );
    session.close()?;
    Ok(())
}

#[test]
fn settings_apply_restore_and_open_the_indexed_tools() -> Result<()> {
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
    service.index()?;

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
            ("covering.maxRead", Some(12.into())),
            ("find.definitionFiles", Some(8.into())),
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
    let cleared = settings(apply(
        &changed.revision,
        vec![
            ("covering.maxRead", None),
            ("covering.maxExamined", Some(20.into())),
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
        entry(&cleared, "covering.maxRead"),
        Some(false),
        "Restore Default removes the key"
    );
    let restored = settings(apply(&cleared.revision, Vec::new(), true))?;
    assert!(
        restored.entries.iter().all(|e| !e.stored),
        "Restore All Defaults"
    );
    assert_eq!(restored.digest, default_digest);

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
    let tests = service.read_tool("airk_covering_tests", json!({"path":"src/App/Widget.cs"}))?;
    let tests = schema_of(&tests, "airk.agent.tests/1")?;
    assert_eq!(
        tests["links"][0]["path"], "tests/App.Tests/WidgetTests.cs",
        "{tests}"
    );
    assert!(
        tests["settings"]["digest"]
            .as_str()
            .is_some_and(|d| d.len() == 16),
        "{tests}"
    );
    let found = service.read_tool("airk_find_code", json!({"query":"WidgetBuilder"}))?;
    let found = schema_of(&found, "airk.agent.find/2")?;
    let first = &found["result"]["output"]["results"][0];
    assert_eq!(first["path"], "src/App/Widget.cs", "{found}");
    assert_eq!(first["hit"], "definition", "{found}");
    check_unscoped_mcp_calls(&service)?;
    let related = service.read_tool("airk_related_code", json!({"target":"WidgetBuilder"}))?;
    let related = schema_of(&related, "airk.agent.related/2")?;
    let target = &related["result"]["output"]["targets"][0];
    assert_eq!(target["at"]["path"], "src/App/Widget.cs", "{related}");

    // Nothing in this run may leave the records an older AIRK kept about an agent.
    for name in [
        "workbench-records",
        "agent-sessions.json",
        "agent-trace.jsonl",
    ] {
        assert!(
            !service.control.join(name).try_exists()?,
            "unexpected {name}"
        );
    }
    service.shutdown_reviewed()?;
    Ok(())
}
