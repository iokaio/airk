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
use std::{
    fs::{self, File, FileTimes},
    path::Path,
    process::{Command, Stdio},
    time::SystemTime,
};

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

impl<'a> Replay<'a> {
    fn new(service: &'a common::Service, cwd: &'a str) -> Result<Self> {
        let ControlResponse::Health { observation } = service.request(ControlMethod::Health) else {
            anyhow::bail!("missing paired service identity");
        };
        Ok(Self {
            service,
            cwd,
            service_digest: observation.executable_sha256.parse()?,
        })
    }

    fn send(&self, session: &str, event: &str, tool: &str, extra: Value) -> Result<Option<String>> {
        let mut input = json!({
            "session_id": session, "cwd": self.cwd, "hook_event_name": event,
            "tool_name": tool, "tool_use_id": format!("tool-{session}-{tool}"),
        });
        input
            .as_object_mut()
            .unwrap()
            .extend(extra.as_object().unwrap().clone());
        let Some(output) =
            airkctl::replay_paired_hook_fixture(&self.service.control, &input, self.service_digest)
        else {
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
                "   Compiling fixture v0.1.0 ({})\n",
                "    Finished `test` profile [unoptimized + debuginfo] target(s) in 0.01s\n",
                "     Running unittests src\\lib.rs (target\\debug\\deps\\{}-8a20b7c369d35d20.exe)\n",
                "\nrunning 1 test\ntest {} ... FAILED\n\nfailures:\n\n",
                "---- {} stdout ----\nassertion failed\n\nfailures:\n    {}\n",
                "\ntest result: FAILED. 0 passed; 1 failed; 0 ignored; 0 measured; 1 filtered out; finished in 0.00s\n",
                "error: test failed, to rerun pass `-p fixture --lib`\n"
            ),
            self.cwd, target, test, test, test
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

    fn execute(
        &self,
        root: &Path,
        target: &Path,
        session: &str,
        id: &str,
        command: &str,
    ) -> Result<(String, Option<String>)> {
        ensure!(
            self.send(
                session,
                "PreToolUse",
                "Bash",
                json!({
                    "tool_use_id": id, "tool_input": {"command": command}
                })
            )?
            .is_none()
        );
        let output = cargo_output(root, target, command)?;
        let fact = self.send(
            session,
            "PostToolUseFailure",
            "Bash",
            json!({
                "tool_use_id": id, "tool_input": {"command": command}, "is_interrupt": false,
                "error": format!("Exit code 101\n{output}"),
            }),
        )?;
        Ok((output, fact))
    }

    fn trace(&self) -> Result<Vec<Value>> {
        fs::read_to_string(self.service.control.join("failure-link-trace.jsonl"))?
            .lines()
            .map(|line| serde_json::from_str(line).context("trace row"))
            .collect()
    }
}

fn cargo_output(root: &Path, target: &Path, command: &str) -> Result<String> {
    use std::os::windows::process::CommandExt;
    let capture = tempfile::NamedTempFile::new()?;
    let output = File::create(capture.path())?;
    let exit = Command::new("cargo")
        .args(command.split_ascii_whitespace().skip(1))
        .current_dir(root)
        .env("CARGO_TARGET_DIR", target)
        .env("CARGO_TERM_COLOR", "never")
        .env("CARGO_NET_OFFLINE", "true")
        .creation_flags(0x08000000)
        // Two handles to the same open file preserve merged write order.
        .stdout(Stdio::from(output.try_clone()?))
        .stderr(Stdio::from(output))
        .status()?;
    ensure!(
        exit.code() == Some(101),
        "Cargo did not report a failing test"
    );
    Ok(fs::read_to_string(capture.path())?)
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
    let replay = Replay::new(&service, cwd)?;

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
    replay.edit("on", "SRC/CALCULATOR.RS", "    1", "    2")?;
    replay.start("on", TEST)?;
    let other_cwd = cwd.replace('\\', "/").to_ascii_uppercase();
    let other_spelling = Replay::new(&service, &other_cwd)?;
    let fact = other_spelling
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

#[test]
fn failure_link_native_replay_proves_a_rebuild_and_rejects_cached_code() -> Result<()> {
    let outer = tempfile::tempdir()?;
    let state = tempfile::tempdir()?;
    let target = tempfile::tempdir()?;
    let dir = &outer.path().join("fixture");
    fs::create_dir(dir)?;
    let target = target.path();
    let path = "src/calculator.rs";
    let source = dir.join(path);
    let test_path = "src/calculator_tests.rs";
    let test = dir.join(test_path);
    let plain = "cargo test --lib calculator_tests::fails -- --exact";
    let qualified = "cargo test -p fixture --lib calculator_tests::fails -- --exact";
    write(
        dir,
        "Cargo.toml",
        "[package]\nname = \"fixture\"\nversion = \"0.1.0\"\nedition = \"2024\"\n",
    )?;
    write(
        dir,
        "src/lib.rs",
        "pub mod calculator;\n#[cfg(test)]\nmod calculator_tests;\n",
    )?;
    write(dir, path, "pub fn calculate_total() -> i32 {\n    1\n}\n")?;
    write(
        dir,
        test_path,
        "#[test]\nfn fails() {\n    panic!(\"original body without a reference\");\n}\n",
    )?;
    let source_time = fs::metadata(&source)?.modified()?;
    let test_time = fs::metadata(&test)?.modified()?;
    assert!(cargo_output(dir, target, plain)?.contains("original body without a reference"));

    write(
        dir,
        test_path,
        "#[test]\nfn fails() {\n    let result = crate::calculator::calculate_total();\n    assert_eq!(result, 1, \"replacement body\");\n}\n",
    )?;
    write(dir, path, &SOURCE.replace("pub(crate)", "pub"))?;
    for (path, original) in [(&test, test_time), (&source, source_time)] {
        File::options()
            .write(true)
            .open(path)?
            .set_times(FileTimes::new().set_modified(original))?;
    }

    let service = common::Service::reviewed(dir, state.path(), "default");
    common::call(dir, state.path(), "default", &["index"])?;
    let canonical = dir.canonicalize()?.to_string_lossy().into_owned();
    let cwd = canonical.strip_prefix(r"\\?\").unwrap_or(&canonical);
    let replay = Replay::new(&service, cwd)?;
    settings(&service, "on")?;

    replay.edit("stale-binary", path, "    1", "    2")?;
    let (stale, fact) = replay.execute(dir, target, "stale-binary", "cached-old", plain)?;
    assert!(
        stale.contains("original body without a reference") && !stale.contains("Compiling fixture")
    );
    assert!(fact.is_none(), "cached binary supplied a fact");

    for (session, command, footer, old, new) in [
        ("rebuilt-unqualified", plain, "rerun pass `--lib`", 2, 3),
        (
            "rebuilt-qualified",
            qualified,
            "rerun pass `-p fixture --lib`",
            3,
            4,
        ),
    ] {
        write(
            dir,
            path,
            &format!("pub fn calculate_total() -> i32 {{\n    {new}\n}}\n"),
        )?;
        File::options()
            .write(true)
            .open(&source)?
            .set_times(FileTimes::new().set_modified(SystemTime::now()))?;
        common::call(dir, state.path(), "default", &["index"])?;
        replay.edit(session, path, &format!("    {old}"), &format!("    {new}"))?;
        let (rebuilt, fact) = replay.execute(dir, target, session, "rebuilt", command)?;
        assert!(rebuilt.contains("replacement body") && rebuilt.contains("Compiling fixture"));
        assert!(rebuilt.contains(footer), "wrong Cargo rerun footer");
        assert_eq!(
            fact.as_deref(),
            Some(
                "The runner reported test calculator_tests::fails failed in target fixture. calculator_tests::fails's definition at `src/calculator_tests.rs`:2 contains a reference to calculate_total, which this session changed at `src/calculator.rs`:2."
            )
        );
        let (cached, fact) = replay.execute(dir, target, session, "cached-current", command)?;
        assert!(cached.contains("replacement body") && !cached.contains("Compiling fixture"));
        assert!(
            fact.is_none(),
            "a cached invocation lacks a rebuilt target witness"
        );
    }
    replay.edit("ancestor-config", path, "    3", "    4")?;
    replay.start("ancestor-config", TEST)?;
    write(outer.path(), ".cargo/config.toml", "[build]\njobs = 1\n")?;
    assert!(replay.failed("ancestor-config", "fixture", TEST)?.is_none());

    let rows = replay.trace()?;
    assert_eq!(
        rows.iter()
            .filter(|row| row["reason"] == "rendered")
            .count(),
        2
    );
    Ok(())
}
