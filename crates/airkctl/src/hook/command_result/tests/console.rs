// SPDX-License-Identifier: Apache-2.0
use super::*;
use airk_core::agent_assist::receipt::{ResultFormat, Runner, TargetRow};
use airk_core::service::ControlRequest;

struct Fixture {
    command: &'static str,
    exit: &'static str,
    stdout: &'static str,
    stderr: &'static str,
}

macro_rules! fixture {
    ($path:literal) => {
        Fixture {
            command: include_str!(concat!(
                "../../../../tests/fixtures/",
                $path,
                "/command.txt"
            )),
            exit: include_str!(concat!(
                "../../../../tests/fixtures/",
                $path,
                "/exit_code.txt"
            )),
            stdout: include_str!(concat!("../../../../tests/fixtures/", $path, "/stdout.bin")),
            stderr: include_str!(concat!("../../../../tests/fixtures/", $path, "/stderr.bin")),
        }
    };
}

const XUNIT_FAIL: Fixture = fixture!("dotnet-test/captures/xunit/fail");
const PYTEST_FAIL: Fixture = fixture!("pytest/captures/fail");

impl Fixture {
    fn envelope(&self) -> Value {
        // These fixtures were captured as separate streams. Place the
        // diagnostics before stdout to retain the runner's final stdout row.
        let output = format!("{}{}", self.stderr, self.stdout);
        let command = self.command.trim_end();
        let status = self.exit.lines().next().unwrap();
        if let Some(timeout) = command.strip_prefix("timeout ") {
            assert_eq!(status, "124");
            let (seconds, direct) = timeout.split_once(' ').unwrap();
            let mut input = bash_result(direct, &output);
            input["tool_response"]["timedOutAfterMs"] =
                json!(seconds.parse::<u64>().unwrap() * 1000);
            return input;
        }
        if status == "0" {
            return bash_result(command, &output);
        }
        let mut input = envelope("PostToolUseFailure", command);
        input["is_interrupt"] = json!(false);
        input["error"] = json!(format!("Exit code {status}\n{output}"));
        input
    }
}

fn row<'a>(result: &'a CommandResultObservation, target: &str) -> &'a TargetRow {
    assert_eq!(result.selection, Selection::Console);
    assert!(result.execution_witness.is_none());
    assert_eq!(result.target_coverage, Coverage::Partial);
    let [row] = result.targets.as_slice() else {
        panic!("expected one reported target: {result:?}")
    };
    assert_eq!(row.identity.target, target);
    assert_eq!(
        (row.selected, row.executed, row.ignored),
        (None, None, None)
    );
    row
}

fn failed(result: &CommandResultObservation, target: &str, names: &[&str]) {
    let row = row(result, target);
    assert_eq!(result.completion, Completion::FinishedTests);
    assert_eq!(result.termination, Termination::Exit { code: 1 });
    assert_eq!(row.coverage, Coverage::Complete);
    let mut actual = row
        .named
        .iter()
        .map(|test| {
            assert_eq!(test.outcome, TestOutcome::Failed);
            test.name.as_str()
        })
        .collect::<Vec<_>>();
    actual.sort_unstable();
    assert_eq!(actual, names);
}

fn incomplete(
    result: &CommandResultObservation,
    target: &str,
    termination: Termination,
    completion: Completion,
) {
    let row = row(result, target);
    assert_eq!(result.termination, termination);
    assert_eq!(result.completion, completion);
    assert_eq!(row.coverage, Coverage::Partial);
    assert!(row.named.is_empty());
}

fn check_cut_and_stopped(cases: [Fixture; 5], target: &str, runner: Runner, format: ResultFormat) {
    for ((case, termination, completion), fixture) in [
        ("filtered pass", Termination::Unknown, Completion::Unknown),
        (
            "huge output",
            Termination::Exit { code: 1 },
            Completion::Unknown,
        ),
        ("killed", Termination::Exit { code: 1 }, Completion::Unknown),
        (
            "Ctrl+Break",
            Termination::Exit {
                code: -1_073_741_510,
            },
            Completion::Interrupted,
        ),
        ("timeout", Termination::Timeout, Completion::Interrupted),
    ]
    .into_iter()
    .zip(cases)
    {
        let result = observation(&fixture.envelope());
        assert_eq!(result.runner, runner, "{case}");
        assert_eq!(result.format, format, "{case}");
        assert_eq!(
            result.capture.overflow.bytes,
            case == "huge output",
            "{case}"
        );
        incomplete(&result, target, termination, completion);
    }
}

#[test]
fn command_result_dotnet_xunit_captures() {
    let result = observation(&XUNIT_FAIL.envelope());
    assert_eq!(result.runner, Runner::DotnetTest);
    assert_eq!(result.format, ResultFormat::VstestConsoleText);
    failed(
        &result,
        "FixtureTests",
        &[
            "FixtureTests.BasicTests.Sum_Fails",
            "FixtureTests.BasicTests.Text_Fails",
        ],
    );
    assert_eq!(
        result.targets[0].identity.executable,
        "reported/FixtureTests.dll"
    );
    check_cut_and_stopped(
        [
            fixture!("dotnet-test/captures/xunit/filter-partial"),
            fixture!("dotnet-test/captures/xunit/huge-output"),
            fixture!("dotnet-test/captures/xunit/killed-midrun"),
            fixture!("dotnet-test/captures/xunit/ctrl-break"),
            fixture!("dotnet-test/captures/xunit/timeout"),
        ],
        "FixtureTests",
        Runner::DotnetTest,
        ResultFormat::VstestConsoleText,
    );
}

#[test]
fn command_result_dotnet_nunit_captures() {
    let result = observation(&fixture!("dotnet-test/captures/nunit/fail").envelope());
    assert_eq!(result.runner, Runner::DotnetTest);
    failed(&result, "FixtureTests", &["Sum_Fails", "Text_Fails"]);
    check_cut_and_stopped(
        [
            fixture!("dotnet-test/captures/nunit/filter-partial"),
            fixture!("dotnet-test/captures/nunit/huge-output"),
            fixture!("dotnet-test/captures/nunit/killed-midrun"),
            fixture!("dotnet-test/captures/nunit/ctrl-break"),
            fixture!("dotnet-test/captures/nunit/timeout"),
        ],
        "FixtureTests",
        Runner::DotnetTest,
        ResultFormat::VstestConsoleText,
    );
}

#[test]
fn command_result_pytest_captures() {
    let names = [
        "test_receipt.py::test_fails[has - separator]",
        "test_receipt.py::test_fails[plain]",
    ];
    let result = observation(&PYTEST_FAIL.envelope());
    assert_eq!(result.runner, Runner::Pytest);
    assert_eq!(result.format, ResultFormat::PytestTerminalText);
    failed(&result, "pytest-receipt-project", &names);
    let quiet = observation(&fixture!("pytest/captures/fail-quiet").envelope());
    failed(&quiet, "unknown", &names);
    check_cut_and_stopped(
        [
            fixture!("pytest/captures/filter-partial"),
            fixture!("pytest/captures/huge-output"),
            fixture!("pytest/captures/killed-midrun"),
            fixture!("pytest/captures/ctrl-break"),
            fixture!("pytest/captures/timeout"),
        ],
        "pytest-receipt-project",
        Runner::Pytest,
        ResultFormat::PytestTerminalText,
    );
}

#[test]
fn command_result_pytest_refuses_an_ambiguous_parameter_boundary() {
    let fixture = fixture!("pytest/captures/review-ambiguous-id");
    let ambiguous = "test_ids.py::test_case[item] - variant]";
    let unambiguous = "test_ids.py::test_case[item] variant]";
    assert!(
        fixture
            .stdout
            .contains("PASSED test_ids.py::test_case[item]")
    );
    assert!(fixture.stdout.contains(&format!("FAILED {ambiguous}")));

    let mut input = fixture.envelope();
    let result = observation(&input);
    assert_eq!(result.termination, Termination::Exit { code: 1 });
    assert_eq!(result.completion, Completion::Unknown);
    assert_eq!(result.target_coverage, Coverage::Unknown);
    assert!(result.targets.is_empty());

    // A literal bracket alone leaves the full ID intact when the split is unique.
    let stdout = fixture.stdout.replace(ambiguous, unambiguous);
    input["error"] = json!(format!("Exit code 1\n{stdout}"));
    failed(&observation(&input), "unknown", &[unambiguous]);
}

#[test]
fn command_result_pytest_cut_after_early_exit_statistics_remains_incomplete() {
    let fixture = fixture!("pytest/captures/review-early-exit");
    let (prefix, diagnostic) = fixture.stdout.trim_end().rsplit_once('\n').unwrap();
    assert!(prefix.contains("collected 3 items"));
    assert!(prefix.lines().last().unwrap().contains("1 failed in "));
    assert!(diagnostic.contains("Exit: stop the fixture"));

    let mut input = fixture.envelope();
    for result in [observation(&input), {
        input["error"] = json!(format!("Exit code 1\n{prefix}\n"));
        observation(&input)
    }] {
        assert_eq!(result.capture.state, CaptureState::Unknown);
        incomplete(
            &result,
            "pytest-review-project",
            Termination::Exit { code: 1 },
            Completion::Unknown,
        );
    }

    // A matching item count still needs evidence that the test loop finished.
    let matching_count = prefix.replace("collected 3 items", "collected 1 item");
    input["error"] = json!(format!("Exit code 1\n{matching_count}\n"));
    incomplete(
        &observation(&input),
        "pytest-review-project",
        Termination::Exit { code: 1 },
        Completion::Unknown,
    );

    // Quiet output loses the collection count, so it needs completed progress.
    let (_, after_progress) = prefix.split_once("test_early.py F").unwrap();
    input["tool_input"]["command"] = json!(format!("{} -q", fixture.command.trim_end()));
    input["error"] = json!(format!("Exit code 1\nF{after_progress}\n"));
    let quiet = observation(&input);
    assert_eq!(quiet.completion, Completion::Unknown);
    assert!(quiet.targets.is_empty());
}

#[test]
fn command_result_console_requires_exit_and_a_reconciled_summary() {
    for (fixture, conflicting, target) in [
        (&XUNIT_FAIL, "Failed!  - Failed:     2", "FixtureTests"),
        (&PYTEST_FAIL, "2 failed, 1 passed", "pytest-receipt-project"),
    ] {
        let mut success = bash_result(fixture.command.trim_end(), fixture.stdout);
        success["tool_response"]["exit_code"] = json!(1);
        incomplete(
            &observation(&success),
            target,
            Termination::Unknown,
            Completion::Unknown,
        );
        success["tool_response"]["interrupted"] = json!(true);
        incomplete(
            &observation(&success),
            target,
            Termination::Cancellation,
            Completion::Interrupted,
        );
        success["tool_response"]["persistedOutputPath"] = json!("C:\\fixture\\never-open.txt");
        let cut = observation(&success);
        assert_eq!(cut.capture.state, CaptureState::Truncated);
        assert!(cut.capture.overflow.bytes);
        incomplete(
            &cut,
            target,
            Termination::Cancellation,
            Completion::Interrupted,
        );

        let mut failure = fixture.envelope();
        failure["error"] = json!(format!(
            "Exit code 1\n{}",
            fixture.stdout.replace(conflicting, "4 failed")
        ));
        incomplete(
            &observation(&failure),
            target,
            Termination::Exit { code: 1 },
            Completion::Unknown,
        );
        let (body, _) = fixture.stdout.trim_end().rsplit_once('\n').unwrap();
        failure["error"] = json!(format!("Exit code 1\n{body}\n"));
        incomplete(
            &observation(&failure),
            target,
            Termination::Exit { code: 1 },
            Completion::Unknown,
        );
        failure["tool_input"]["run_in_background"] = json!(true);
        incomplete(
            &observation(&failure),
            target,
            Termination::Unknown,
            Completion::Unknown,
        );
    }
}

#[test]
fn command_result_console_rejects_shell_operations_and_unqualified_reporters() {
    for command in [
        "cd tests && dotnet test",
        "dotnet test | tee output",
        "dotnet test --filter \"$FILTER\"",
        "dotnet test --logger 'console;verbosity=normal",
        "pytest >out",
        "pytest test_*.py",
        "pytest -k \"$(echo test)\"",
        "python -m pytest; pytest",
        "timeout 15 dotnet test",
        "pytest ~/tests",
    ] {
        assert!(
            extract(
                HookClient::ClaudeCode,
                &bash_result(command, "sample"),
                true
            )
            .is_none(),
            "{command}"
        );
    }
    for command in [
        "dotnet test --filter=\"Name~One|Name~Two\" --logger 'console;verbosity=normal'",
        "dotnet test --filter FullyQualifiedName~BasicTests",
        "python -m pytest -k 'either or neither'",
        "pytest tests/file.py::case",
    ] {
        assert!(
            extract(
                HookClient::ClaudeCode,
                &bash_result(command, "sample"),
                true
            )
            .is_some(),
            "{command}"
        );
    }
    let mixed = XUNIT_FAIL
        .stdout
        .replace(" - FixtureTests.dll (", " - Other.dll (");
    let mut input = XUNIT_FAIL.envelope();
    input["error"] = json!(format!("Exit code 1\n{mixed}"));
    incomplete(
        &observation(&input),
        "FixtureTests",
        Termination::Exit { code: 1 },
        Completion::Unknown,
    );
    input["error"] = json!(format!(
        "Exit code 1\n{}\n{}",
        XUNIT_FAIL.stdout, XUNIT_FAIL.stdout
    ));
    assert!(observation(&input).targets.is_empty());
}

#[test]
fn command_result_console_wire_refuses_unproved_claims() {
    let mut result = observation(&XUNIT_FAIL.envelope());
    let wire = serde_json::to_value(&result).unwrap();
    result.cargo_lib_rebuild = Some(airk_core::agent_assist::receipt::CargoLibRebuild {
        package: "fixture".into(),
        directory_sha256: Sha256Digest::from_bytes([6; 32]),
    });
    assert!(result.validate().is_err());

    for (path, value) in [
        ("/termination", json!({"kind":"unknown"})),
        ("/capture/state", json!("truncated")),
        ("/targets/0/named/0/outcome", json!("passed")),
        ("/targets/0/executed", json!(2)),
        (
            "/targets/0/identity/executable",
            json!("C:/FixtureTests.dll"),
        ),
        ("/targets/0/coverage", json!("partial")),
        ("/target_coverage", json!("complete")),
        ("/runner", json!("cargo")),
    ] {
        let mut changed = wire.clone();
        *changed.pointer_mut(path).unwrap() = value;
        let changed: CommandResultObservation = serde_json::from_value(changed).unwrap();
        assert!(changed.validate().is_err(), "{path}");
    }
}

#[tokio::test]
async fn hook_adapter_console_receipts_use_the_first_installed_request() -> anyhow::Result<()> {
    for fixture in [XUNIT_FAIL, PYTEST_FAIL] {
        let input = fixture.envelope();
        let expected = extract(HookClient::ClaudeCode, &input, true).unwrap();
        let event = if cfg!(windows) {
            crate::hook::translate_claude(&input).unwrap()
        } else {
            let mut event = eligible_event();
            event.command_result = Some(expected.clone());
            event
        };
        assert_eq!(event.command_result.as_ref(), Some(&expected));
        for verified_service in [Some(Sha256Digest::from_bytes([8; 32])), None] {
            let (_temporary, root, mut listener) = test_endpoint()?;
            let expected_event = serde_json::to_value(&event)?;
            let serve = async {
                let (mut stream, request) = receive(&mut listener).await?;
                if let Some(service_sha256) = verified_service {
                    let request: ControlRequest = serde_json::from_value(request)?;
                    assert!(request.expected_instance.is_none());
                    let ControlMethod::AgentHookReceipt {
                        service_sha256: actual,
                        event,
                    } = request.method
                    else {
                        panic!("expected installed receipt on the first request")
                    };
                    assert_eq!(actual, service_sha256);
                    event.validate()?;
                    assert_eq!(serde_json::to_value(event)?, expected_event);
                } else {
                    assert_ordinary(&request);
                }
                write_message(&mut stream, &ordinary_reply(), TEST_WAIT).await?;
                Ok::<_, anyhow::Error>(())
            };
            let event = event.clone();
            let call = tokio::task::spawn_blocking(move || {
                request_hook(&root, event, VERSION, verified_service)
            });
            let (reply, served) = tokio::join!(call, serve);
            served?;
            assert!(reply?.is_some());
        }
    }
    Ok(())
}
