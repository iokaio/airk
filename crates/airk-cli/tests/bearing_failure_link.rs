// SPDX-License-Identifier: Apache-2.0
//! Replay A73 through the Windows Claude Code adapter and the private service.

#![cfg(windows)]

use airk_core::{
    agent_assist::settings::{SettingChange, SettingsApply},
    identity::Sha256Digest,
    service::{ControlMethod, ControlResponse},
};
use anyhow::{Context, Result, ensure};
use serde_json::{Value, json};
use std::{fs, path::Path};

mod common;

const TEST: &str = "calculator_tests::fails";
const SOURCE: &str = "pub(crate) fn calculate_total() -> i32 {\n    2\n}\n";

fn write(root: &Path, path: &str, text: &str) -> Result<()> {
    let full = root.join(path);
    fs::create_dir_all(full.parent().context("fixture parent")?)?;
    fs::write(full, text)?;
    Ok(())
}

fn settings(service: &common::Service, mode: &str) -> Result<()> {
    let ControlResponse::AgentSettings { document } =
        service.request(ControlMethod::AgentSettings {
            section: String::new(),
        })
    else {
        anyhow::bail!("missing hook settings");
    };
    let response = service.request(ControlMethod::AgentSettingsApply {
        request: SettingsApply {
            expected_revision: document.revision,
            section: String::new(),
            changes: [
                ("hooks.facts.failureLink", json!(mode)),
                ("hooks.facts.coveringTests", json!(false)),
            ]
            .into_iter()
            .map(|(key, value)| SettingChange {
                key: key.into(),
                value: Some(value),
            })
            .collect(),
            restore_all: false,
            remove_section: false,
        },
    });
    ensure!(
        matches!(response, ControlResponse::AgentSettings { .. }),
        "settings apply failed"
    );
    Ok(())
}

struct Replay<'a> {
    service: &'a common::Service,
    cwd: &'a str,
    service_digest: Sha256Digest,
}

impl Replay<'_> {
    fn send(&self, session: &str, event: &str, tool: &str, extra: Value) -> Result<Option<String>> {
        let mut input = json!({
            "session_id": session, "cwd": self.cwd, "hook_event_name": event,
            "tool_name": tool, "tool_use_id": format!("tool-{session}-{tool}"),
        });
        input
            .as_object_mut()
            .unwrap()
            .extend(extra.as_object().unwrap().clone());
        let Some(output) = airkctl::replay_paired_hook_fixture(&self.service.control, &input, self.service_digest) else {
            return Ok(None);
        };
        let output: Value = serde_json::from_str(&output)?;
        Ok(output["hookSpecificOutput"]["additionalContext"]
            .as_str()
            .map(str::to_owned))
    }

    fn edit(&self, session: &str, path: &str, old: &str, new: &str) -> Result<()> {
        let event = json!({
            "tool_input": {"file_path": path},
            "tool_response": {
                "filePath": path, "structuredPatch": [
                    {"oldStart": 2, "oldLines": 1, "newStart": 2, "newLines": 1,
                     "lines": [format!("-{old}"), format!("+{new}")]}
                ]
            }
        });
        ensure!(self.send(session, "PostToolUse", "Edit", event)?.is_none());
        Ok(())
    }

    fn start(&self, session: &str, test: &str) -> Result<()> {
        ensure!(self.send(session, "PreToolUse", "Bash", json!({
            "tool_input": {"command": format!("cargo test -p fixture --lib {test} -- --exact")}
        }))?.is_none());
        Ok(())
    }

    fn failed(&self, session: &str, target: &str, test: &str) -> Result<Option<String>> {
        let stream = format!(
            concat!(
                "Exit code 101\n",
                "    Finished `test` profile [unoptimized + debuginfo] target(s) in 0.01s\n",
                "     Running unittests src\\lib.rs (target\\debug\\deps\\{}-8a20b7c369d35d20.exe)\n",
                "\nrunning 1 test\ntest {} ... FAILED\n\nfailures:\n\n",
                "---- {} stdout ----\nassertion failed\n\nfailures:\n    {}\n",
                "\ntest result: FAILED. 0 passed; 1 failed; 0 ignored; 0 measured; 1 filtered out; finished in 0.00s\n",
                "error: test failed, to rerun pass `--lib`\n"
            ),
            target, test, test, test
        );
        self.send(
            session,
            "PostToolUseFailure",
            "Bash",
            json!({
                "tool_input": {"command": format!("cargo test -p fixture --lib {test} -- --exact")},
                "is_interrupt": false, "error": stream,
            }),
        )
    }

    fn trace(&self) -> Result<Vec<Value>> {
        fs::read_to_string(self.service.control.join("failure-link-trace.jsonl"))?
            .lines()
            .map(|line| serde_json::from_str(line).context("trace row"))
            .collect()
    }
}

#[test]
fn failure_link_native_replay() -> Result<()> {
    let root = tempfile::tempdir()?;
    let state = tempfile::tempdir()?;
    write(
        root.path(),
        "Cargo.toml",
        "[package]\nname = \"fixture\"\nversion = \"0.1.0\"\nedition = \"2024\"\n",
    )?;
    write(
        root.path(),
        "src/lib.rs",
        "mod calculator;\nmod overloaded;\n#[cfg(test)]\nmod calculator_tests;\n#[cfg(test)]\nmod overloaded_tests;\n",
    )?;
    write(root.path(), "src/calculator.rs", SOURCE)?;
    write(
        root.path(),
        "src/calculator_tests.rs",
        "#[test]\nfn fails() {\n    let result = crate::calculator::calculate_total();\n    assert_eq!(result, 1);\n}\n",
    )?;
    write(
        root.path(),
        "src/overloaded.rs",
        "pub(crate) struct A;\nimpl A { pub(crate) fn calculate_total() -> i32 { 2 } }\npub(crate) struct B;\nimpl B { pub(crate) fn calculate_total() -> i32 { 3 } }\n",
    )?;
    write(
        root.path(),
        "src/overloaded_tests.rs",
        "#[test]\nfn fails() {\n    let result = crate::overloaded::A::calculate_total();\n    assert_eq!(result, 1);\n}\n",
    )?;
    let service = common::Service::reviewed(root.path(), state.path(), "default");
    common::call(root.path(), state.path(), "default", &["index"])?;
    let canonical = root.path().canonicalize()?.to_string_lossy().into_owned();
    let cwd = canonical.strip_prefix(r"\\?\").unwrap_or(&canonical);
    let replay = Replay {
        service: &service,
        cwd,
        service_digest: match service.request(ControlMethod::Health) {
            ControlResponse::Health { observation } => observation.executable_sha256.parse()?,
            _ => anyhow::bail!("missing paired service identity"),
        },
    };

    settings(&service, "shadow")?;
    let path = "src/calculator.rs";
    replay.edit("shadow", path, "    1", "    2")?;
    replay.start("shadow", TEST)?;
    assert!(replay.failed("shadow", "fixture", TEST)?.is_none());

    replay.edit("wrong-target", path, "    1", "    2")?;
    replay.start("wrong-target", TEST)?;
    assert!(replay.failed("wrong-target", "other", TEST)?.is_none());

    replay.edit("wrong-target-pass", path, "    1", "    2")?;
    replay.start("wrong-target-pass", TEST)?;
    let pass = format!(
        "    Finished `test` profile [unoptimized + debuginfo] target(s) in 0.01s\n     Running unittests src\\lib.rs (target\\debug\\deps\\other-8a20b7c369d35d20.exe)\n\nrunning 1 test\ntest {TEST} ... ok\n\ntest result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.00s"
    );
    assert!(replay.send("wrong-target-pass", "PostToolUse", "Bash", json!({
        "tool_input": {"command": format!("cargo test -p fixture --lib {TEST} -- --exact")},
        "tool_response": {"stdout": pass, "stderr": "", "interrupted": false, "isImage": false, "noOutputExpected": false},
    }))?.is_none());

    let overloaded = "overloaded_tests::fails";
    replay.edit(
        "overloaded",
        "src/overloaded.rs",
        "impl A { pub(crate) fn calculate_total() -> i32 { 1 } }",
        "impl A { pub(crate) fn calculate_total() -> i32 { 2 } }",
    )?;
    replay.start("overloaded", overloaded)?;
    assert!(
        replay
            .failed("overloaded", "fixture", overloaded)?
            .is_none()
    );

    replay.edit("stale-index", path, "    1", "    2")?;
    replay.start("stale-index", TEST)?;
    write(root.path(), path, &SOURCE.replace("    2", "    9"))?;
    assert!(replay.failed("stale-index", "fixture", TEST)?.is_none());
    write(root.path(), path, SOURCE)?;
    common::call(root.path(), state.path(), "default", &["index"])?;

    let rows = replay.trace()?;
    assert_eq!(rows.len(), 15);
    let computed: Vec<_> = rows
        .iter()
        .filter(|row| row["reason"] == "rendered")
        .collect();
    assert_eq!(computed.len(), 1, "{rows:#?}");
    assert_eq!(computed[0]["proof"]["test"], TEST);
    assert_eq!(computed[0]["proof"]["reference_line"], 3);
    assert_eq!(computed[0]["proof"]["edit_first"], 2);
    assert!(
        rows.iter()
            .all(|row| row.get("text").is_none() && row.get("command").is_none())
    );

    settings(&service, "on")?;
    replay.edit("on", path, "    1", "    2")?;
    replay.start("on", TEST)?;
    let fact = replay
        .failed("on", "fixture", TEST)?
        .context("missing visible fact")?;
    assert!(fact.starts_with("The runner reported test calculator_tests::fails failed in target fixture. calculator_tests::fails's definition at "), "{fact}");
    assert!(
        fact.contains("contains a reference to calculate_total, which this session changed at "),
        "{fact}"
    );
    assert!(fact.ends_with('.'));

    replay.start("on", TEST)?;
    assert!(replay.failed("on", "fixture", TEST)?.is_none());
    assert_eq!(replay.trace()?.last().unwrap()["reason"], "duplicate");

    settings(&service, "off")?;
    replay.edit("off", path, "    1", "    2")?;
    replay.start("off", TEST)?;
    assert!(replay.failed("off", "fixture", TEST)?.is_none());
    assert_eq!(
        replay
            .trace()?
            .iter()
            .filter(|row| row["reason"] == "rendered")
            .count(),
        2
    );
    Ok(())
}
