// SPDX-License-Identifier: Apache-2.0
use super::*;
use airk_core::agent_assist::{
    hook::{HOOK_SCHEMA, HookEventKind, HookReason, ToolKind},
    receipt::{CommandResultObservation, Completion, Coverage, IgnoreMode, Selection, TestOutcome},
};
use airk_ipc::endpoint::{Listener, Stream, endpoint, prepare_root, read_message, write_message};
use serde_json::json;

mod console;

const VERSION: &str = env!("CARGO_PKG_VERSION");
const TEST_WAIT: Duration = Duration::from_secs(2);

const FINISHED: &str =
    "    Finished \x60test\x60 profile [unoptimized + debuginfo] target(s) in 0.01s\n";
const RUNNING: &str = "     Running unittests src\\lib.rs (D:/fixture-output\\debug\\deps\\sample-8a20b7c369d35d20.exe)\n";
const PASS: &str = "\nrunning 1 test\ntest tests::opens ... ok\n\ntest result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 4 filtered out; finished in 0.00s\n";
const ZERO: &str = "\nrunning 0 tests\n\ntest result: ok. 0 passed; 0 failed; 0 ignored; 0 measured; 5 filtered out; finished in 0.00s\n";
const FAILED: &str = "\nrunning 1 test\ntest tests::rejects_empty ... FAILED\n\nfailures:\n\n---- tests::rejects_empty stdout ----\n\nthread 'tests::rejects_empty' (4321) panicked at src\\lib.rs:11:9:\nassertion failed: result.is_ok()\n\nfailures:\n    tests::rejects_empty\n\ntest result: FAILED. 0 passed; 1 failed; 0 ignored; 0 measured; 4 filtered out; finished in 0.00s\n\nerror: test failed, to rerun pass \x60--lib\x60";

fn envelope(event: &str, command: &str) -> Value {
    json!({
        "session_id": "synthetic-session",
        "cwd": "C:\\fictional\\sample",
        "hook_event_name": event,
        "tool_name": "Bash",
        "tool_use_id": "toolu_synthetic",
        "duration_ms": 98,
        "tool_input": {"command": command},
    })
}

fn bash_result(command: &str, output: &str) -> Value {
    let mut input = envelope("PostToolUse", command);
    input["tool_response"] = json!({
        "stdout": output,
        "stderr": "",
        "interrupted": false,
        "isImage": false,
        "noOutputExpected": false,
    });
    input
}

fn failure_result() -> Value {
    let mut input = envelope("PostToolUseFailure", "cargo test rejects");
    input["is_interrupt"] = json!(false);
    input["error"] = json!(format!("Exit code 101\n{FINISHED}{RUNNING}{FAILED}"));
    input
}

fn observation(input: &Value) -> Box<CommandResultObservation> {
    let observed = extract(HookClient::ClaudeCode, input, true).expect("recognized Bash shape");
    let CommandResultExtension::Observed(observation) = observed else {
        panic!("expected a typed result, got {observed:?}");
    };
    observation.validate().unwrap();
    observation
}

fn eligible_event() -> HookEvent {
    let input = bash_result("cargo test opens", &format!("{FINISHED}{RUNNING}{PASS}"));
    let mut event = super::super::translate_claude(&input).unwrap();
    event.command_result = extract(HookClient::ClaudeCode, &input, true);
    event
}

fn standalone_cargo_fixture_root() -> tempfile::TempDir {
    // TMP can point into a checkout. Use the platform's temporary area if
    // the requested scratch location is already inside a Cargo context.
    #[cfg(windows)]
    let fallback = {
        use airk_process::user_folders::{KnownFolder, known_folder};
        known_folder(KnownFolder::LocalAppData)
            .ok()
            .map(|path| path.join("Temp"))
    };
    #[cfg(not(windows))]
    let fallback = Some(Path::new("/tmp").to_path_buf());

    std::iter::once(env::temp_dir())
        .chain(fallback)
        .filter_map(|base| base.canonicalize().ok())
        .filter(|base| {
            base.ancestors().all(|ancestor| {
                ["Cargo.toml", ".cargo/config", ".cargo/config.toml"]
                    .iter()
                    .all(|name| {
                        fs::symlink_metadata(ancestor.join(name))
                            .is_err_and(|error| error.kind() == io::ErrorKind::NotFound)
                    })
            })
        })
        .find_map(|base| {
            tempfile::Builder::new()
                .prefix("airk-cargo-link-")
                .tempdir_in(base)
                .ok()
        })
        .expect("writable temporary directory without inherited Cargo configuration or workspace")
}

#[test]
fn failure_link_declines_cargo_configuration_and_parent_workspaces() {
    let root = standalone_cargo_fixture_root();
    eprintln!("Cargo context fixture: {}", root.path().display());
    let home = root.path().join("cargo-home");
    let parent = root.path().join("outer");
    let fixture = parent.join("fixture");
    fs::create_dir_all(&fixture).unwrap();
    fs::create_dir(&home).unwrap();
    let ancestor_cargo = parent.join(".cargo");
    fs::create_dir(&ancestor_cargo).unwrap();
    assert!(cargo_config_absent(&fixture, &home));
    for (path, contents) in [
        (ancestor_cargo.join("config.toml"), "[build]\n"),
        (home.join("config"), "[build]\n"),
        (parent.join("Cargo.toml"), "[workspace]\nmembers = []\n"),
        (
            root.path().join("Cargo.toml"),
            "[workspace]\nmembers = []\n",
        ),
    ] {
        fs::write(&path, contents).unwrap();
        assert!(!cargo_config_absent(&fixture, &home), "accepted {path:?}");
        fs::remove_file(path).unwrap();
        assert!(cargo_config_absent(&fixture, &home));
    }
}

#[test]
fn command_result_merged_success_has_no_observed_exit_or_pass() {
    let mut input = bash_result("cargo test opens", &format!("{FINISHED}{RUNNING}{PASS}"));
    // These are not observed Bash fields and cannot authenticate an exit.
    input["tool_response"]["exit_code"] = json!(0);
    input["tool_response"]["truncated"] = json!(false);
    let result = observation(&input);
    assert_eq!(result.termination, Termination::Unknown);
    assert_eq!(result.capture.state, CaptureState::Unknown);
    assert_eq!(result.versions.cargo, "unknown");
    assert!(result.targets.is_empty());
    assert!(result.execution_witness.is_none());
    assert_eq!(result.invocation_id, observation(&input).invocation_id);
    input["session_id"] = json!("different-synthetic-session");
    assert_ne!(result.invocation_id, observation(&input).invocation_id);
    assert!(eligible_event().observations.is_empty());
    assert!(extract(HookClient::ClaudeCode, &input, false).is_none());
    assert!(extract(HookClient::Codex, &input, true).is_none());
    assert!(extract(HookClient::Copilot, &input, true).is_none());
}

#[test]
fn command_result_r2_failure_reconciles_one_named_failed_test() {
    let input = failure_result();
    let result = observation(&input);
    assert_eq!(result.termination, Termination::Exit { code: 101 });
    assert_eq!(result.completion, Completion::FinishedTests);
    assert_eq!(result.target_coverage, Coverage::Partial);
    assert_eq!(result.capture.state, CaptureState::Unknown);
    let [row] = result.targets.as_slice() else {
        panic!("expected one observed executable")
    };
    assert_eq!(
        (row.selected, row.executed, row.ignored),
        (Some(1), Some(1), Some(0))
    );
    assert_eq!(row.identity.package, "unknown");
    assert_eq!(row.identity.target, "sample");
    assert!(
        row.identity
            .executable
            .ends_with("/sample-8a20b7c369d35d20.exe")
    );
    assert_eq!(row.named[0].name, "tests::rejects_empty");
    assert_eq!(row.named[0].outcome, TestOutcome::Failed);

    let mut false_pass = result.clone();
    false_pass.targets[0].named[0].outcome = TestOutcome::Passed;
    assert!(false_pass.validate().is_err());
    let mut false_roster = result.clone();
    false_roster.target_coverage = Coverage::Complete;
    assert!(false_roster.validate().is_err());

    let wire = serde_json::to_string(&CommandResultExtension::Observed(result)).unwrap();
    assert!(
        !wire.contains("fixture-output")
            && !wire.contains("assertion failed")
            && !wire.contains("synthetic-session")
    );

    if cfg!(windows) {
        let event = super::super::translate_claude(&input).unwrap();
        assert!(matches!(
            event.event,
            HookEventKind::PostToolUse {
                tool: ToolKind::Other,
                ..
            }
        ));
        assert!(event.observations.is_empty());
        let wire = serde_json::to_string(&event).unwrap();
        assert!(!wire.contains("PostToolUseFailure"));
        let event: HookEvent = serde_json::from_str(&wire).unwrap();
        event.validate().unwrap();
    }
    let encoded =
        super::super::render_claude(&input, &HookReply::added("synthetic receipt".into())).unwrap();
    let output: Value = serde_json::from_str(&encoded).unwrap();
    assert_eq!(
        output["hookSpecificOutput"]["hookEventName"],
        "PostToolUseFailure"
    );
}

#[test]
fn command_result_zero_match_and_include_ignored_success_remain_unverified() {
    let zero = observation(&bash_result(
        "cargo test nothing_matches",
        &format!("{FINISHED}{RUNNING}{ZERO}"),
    ));
    assert_eq!(zero.termination, Termination::Unknown);
    assert_eq!(zero.target_coverage, Coverage::Unknown);
    assert!(zero.targets.is_empty());

    let ignored = observation(&bash_result(
        "cargo test opens -- --include-ignored",
        &format!("{FINISHED}{RUNNING}{PASS}"),
    ));
    let Selection::Known(selection) = &ignored.selection else {
        panic!("known selector")
    };
    assert_eq!(selection.ignore_mode, IgnoreMode::IncludeIgnored);
    assert!(ignored.targets.is_empty());
    assert_eq!(ignored.termination, Termination::Unknown);
}

#[test]
fn command_result_host_truncation_is_explicit_without_reading_the_file() {
    let prefix = format!("{FINISHED}{RUNNING}\nrunning 1 test\n");
    let output = format!("{prefix}{}", "x".repeat(30_000 - prefix.len()));
    for key in ["persistedOutputSize", "persistedOutputPath"] {
        let mut input = bash_result("cargo test noisy -- --nocapture", &output);
        input["tool_response"][key] = if key == "persistedOutputSize" {
            json!(116_369)
        } else {
            json!("C:\\fictional\\never-open-this.txt")
        };
        let result = observation(&input);
        assert_eq!(result.capture.state, CaptureState::Truncated, "{key}");
        assert!(result.capture.overflow.bytes);
        assert!(result.targets.is_empty());
        assert_ne!(result.completion, Completion::FinishedTests);
    }
}

#[test]
fn command_result_timeout_background_and_interrupt_never_prove_a_pass() {
    let mut input = bash_result(
        "cargo test slow",
        &format!("{FINISHED}{RUNNING}\nrunning 1 test"),
    );
    input["tool_response"]["timedOutAfterMs"] = json!(20_000);
    input["tool_response"]["backgroundTaskId"] = json!("synthetic-background");
    let timed = observation(&input);
    assert_eq!(timed.termination, Termination::Timeout);
    assert_eq!(timed.completion, Completion::Interrupted);
    assert!(timed.targets.is_empty());
    input["tool_response"]
        .as_object_mut()
        .unwrap()
        .remove("timedOutAfterMs");
    let background = observation(&input);
    assert_eq!(background.termination, Termination::Unknown);
    assert_eq!(background.completion, Completion::Unknown);
    assert!(background.targets.is_empty());
    input["tool_response"]["interrupted"] = json!(true);
    assert_eq!(observation(&input).termination, Termination::Cancellation);

    let mut failure = failure_result();
    failure["is_interrupt"] = json!(true);
    let interrupted = observation(&failure);
    assert_eq!(interrupted.termination, Termination::Cancellation);
    assert!(interrupted.targets.is_empty());
}

#[test]
fn command_result_rejects_wrappers_ambiguous_failures_and_unrelated_hooks() {
    for command in [
        "cd other && cargo test",
        "cargo test | cat",
        "cargo test $(read something)",
        "cargo test > output",
        "cargo test; cargo test",
        "echo cargo test",
        "cargo nextest run",
    ] {
        let mut input = failure_result();
        input["tool_input"]["command"] = json!(command);
        assert!(
            extract(HookClient::ClaudeCode, &input, true).is_none(),
            "{command}"
        );
    }
    for prefix in [
        "Exit code 0",
        "message Exit code 101",
        "Exit code 101 more",
        "Exit code 99999999999",
    ] {
        let mut input = failure_result();
        input["error"] = json!(format!("{prefix}\n{FINISHED}{RUNNING}{FAILED}"));
        let result = observation(&input);
        assert_eq!(result.termination, Termination::Unknown, "{prefix}");
        assert!(result.targets.is_empty());
    }
    let mut input = failure_result();
    input["error"] = json!(format!(
        "Exit code 101\n{FINISHED}{RUNNING}{FAILED}\n{RUNNING}{PASS}"
    ));
    assert!(observation(&input).targets.is_empty());
    input["tool_input"]["run_in_background"] = json!(true);
    assert_eq!(observation(&input).termination, Termination::Unknown);
    for (event, tool) in [("PostToolUseFailure", "Edit"), ("PreToolUse", "Bash")] {
        input["hook_event_name"] = json!(event);
        input["tool_name"] = json!(tool);
        assert!(extract(HookClient::ClaudeCode, &input, true).is_none());
        assert!(super::super::translate_claude(&input).is_none() || event == "PreToolUse");
    }
}

fn test_endpoint() -> anyhow::Result<(tempfile::TempDir, std::path::PathBuf, Listener)> {
    let temporary = tempfile::tempdir()?;
    let root = temporary.path().join("private");
    prepare_root(&root)?;
    let listener = Listener::bind(&endpoint(&root, "control")?)?;
    Ok((temporary, root, listener))
}

async fn receive(listener: &mut Listener) -> anyhow::Result<(Stream, Value)> {
    let mut stream = tokio::time::timeout(TEST_WAIT, listener.accept()).await??;
    let value = read_message(&mut stream, TEST_WAIT)
        .await?
        .ok_or_else(|| anyhow::anyhow!("hook connection closed before request"))?;
    Ok((stream, value))
}

fn ordinary_reply() -> ControlResponse {
    ControlResponse::AgentHook {
        reply: HookReply {
            schema: HOOK_SCHEMA.into(),
            add: None,
            reason: HookReason::Observed,
            settings: None,
        },
    }
}

fn assert_ordinary(request: &Value) {
    assert!(request.get("expected_instance").is_none());
    let hook = &request["method"]["agent_hook"]["event"];
    assert_eq!(hook["schema"], HOOK_SCHEMA);
    assert_eq!(hook["event"]["tool"], "other");
    assert!(hook.get("command_result").is_none());
}

#[tokio::test]
async fn hook_adapter_without_verified_pair_sends_one_ordinary_request() -> anyhow::Result<()> {
    let (_temporary, root, mut listener) = test_endpoint()?;
    let serve = async {
        let (mut stream, request) = receive(&mut listener).await?;
        assert_ordinary(&request);
        write_message(&mut stream, &ordinary_reply(), TEST_WAIT).await?;
        Ok::<_, anyhow::Error>(())
    };
    let call =
        tokio::task::spawn_blocking(move || request_hook(&root, eligible_event(), VERSION, None));
    let (reply, served) = tokio::join!(call, serve);
    served?;
    assert!(reply?.is_some());
    Ok(())
}

#[tokio::test]
async fn delayed_service_receives_the_original_receipt_on_the_first_request() -> anyhow::Result<()>
{
    let (_temporary, root, mut listener) = test_endpoint()?;
    let mut event = eligible_event();
    event.command_result = extract(HookClient::ClaudeCode, &failure_result(), true);
    let service = Sha256Digest::from_bytes([8; 32]);
    let expected = serde_json::to_value(&event)?;
    let serve = async {
        let (mut stream, request) = receive(&mut listener).await?;
        assert!(request.get("expected_instance").is_none());
        assert_eq!(
            request["method"],
            json!({"agent_hook_receipt": {
                "service_sha256": service, "event": expected,
            }})
        );
        tokio::time::sleep(Duration::from_millis(150)).await;
        write_message(&mut stream, &ordinary_reply(), TEST_WAIT).await?;
        Ok::<_, anyhow::Error>(())
    };
    let call = request_receipt(&root, event, VERSION, service, Instant::now() + TEST_WAIT);
    let (reply, served) = tokio::join!(call, serve);
    served?;
    assert!(matches!(reply, Some(ControlResponse::AgentHook { .. })));
    Ok(())
}

#[tokio::test]
async fn hook_adapter_never_resends_a_receipt_event_after_failure() -> anyhow::Result<()> {
    for refusal in [
        None,
        Some("agent_hook_service_image_changed"),
        Some("service_instance_changed"),
    ] {
        let (_temporary, root, mut listener) = test_endpoint()?;
        let service = Sha256Digest::from_bytes([8; 32]);
        let (finished, completion) = tokio::sync::oneshot::channel();
        let serve = async {
            let (mut stream, request) = receive(&mut listener).await?;
            let extension = &request["method"]["agent_hook_receipt"]["event"]["command_result"];
            assert_eq!(extension["termination"], json!({"kind":"unknown"}));
            if let Some(code) = refusal {
                write_message(
                    &mut stream,
                    &ControlResponse::Failure { code: code.into() },
                    TEST_WAIT,
                )
                .await?;
            }
            drop(stream);
            tokio::select! {
                biased;
                second = listener.accept() => {
                    second?;
                    anyhow::bail!("a failed receipt exchange must not produce a second hook");
                }
                done = completion => done?,
            }
            Ok::<_, anyhow::Error>(())
        };
        let call = async {
            let reply = request_receipt(
                &root,
                eligible_event(),
                VERSION,
                service,
                Instant::now() + TEST_WAIT,
            )
            .await;
            let _ = finished.send(());
            reply
        };
        let (reply, served) = tokio::join!(call, serve);
        served?;
        match refusal {
            Some(expected) => assert!(
                matches!(reply, Some(ControlResponse::Failure { code }) if code == expected)
            ),
            None => assert!(reply.is_none()),
        }
    }
    Ok(())
}
