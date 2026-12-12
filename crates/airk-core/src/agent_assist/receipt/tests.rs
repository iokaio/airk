// SPDX-License-Identifier: Apache-2.0
//! Handwritten Cargo 1.100.1/libtest pretty captures and independent expectations.
use super::*;
use serde_json::json;

const CARGO_ONE: &str = r"    Finished `test` profile [unoptimized + debuginfo] target(s) in 0.03s
     Running unittests src\lib.rs (target\debug\build\widget/589fabe701234567\out\widget-589fabe701234567.exe)
";
const CARGO_TWO: &str = r"    Finished `test` profile [unoptimized + debuginfo] target(s) in 0.03s
     Running unittests src\lib.rs (target\debug\build\widget/589fabe701234567\out\widget-589fabe701234567.exe)
     Running tests\roundtrip.rs (target\debug\build\widget/ada3510901234567\out\roundtrip-ada3510901234567.exe)
";
const ZERO: &str = "
running 0 tests

test result: ok. 0 passed; 0 failed; 0 ignored; 0 measured; 3 filtered out; finished in 0.00s
";
const TWO_EXECUTABLES: &str = "
running 0 tests

test result: ok. 0 passed; 0 failed; 0 ignored; 0 measured; 3 filtered out; finished in 0.00s

running 1 test
test tests::roundtrip ... ok

test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 1 filtered out; finished in 0.00s
";
const SIMILAR_NAME: &str = "
running 1 test
test tests::roundtrip_extra ... ok

test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 2 filtered out; finished in 0.00s
";
const IGNORED: &str = "
running 1 test
test tests::roundtrip ... ignored, requires a local service

test result: ok. 0 passed; 0 failed; 1 ignored; 0 measured; 2 filtered out; finished in 0.00s
";
const FAILED: &str = "
running 1 test
test tests::roundtrip ... FAILED

failures:

---- tests::roundtrip stdout ----
assertion failed: result.is_ok()

failures:
    tests::roundtrip

test result: FAILED. 0 passed; 1 failed; 0 ignored; 0 measured; 2 filtered out; finished in 0.00s
";
const COMPILE_FAILURE: &str = "   Compiling widget v0.1.0 (C:\\fixture\\widget)
error[E0425]: cannot find value in this scope
error: could not compile `widget` (lib test) due to 1 previous error
";
const EXACT: &[&str] = &[
    "cargo.exe",
    "test",
    "-p",
    "widget",
    "--tests",
    "tests::roundtrip",
    "--",
    "--exact",
];
const BROAD: &[&str] = &["cargo", "test", "-p", "widget", "--lib", "roundtrip"];

struct Fixture {
    versions: ToolVersions,
    roster: [TargetIdentity; 2],
}

impl Fixture {
    fn new() -> Self {
        Self {
            versions: ToolVersions {
                cargo: "1.100.1".into(),
                rust: "1.100.1".into(),
                harness: "1.100.1".into(),
            },
            roster: [
                TargetIdentity {
                    package: "widget".into(),
                    target: "widget".into(),
                    executable: "target/debug/build/widget/589fabe701234567/out/widget-589fabe701234567.exe".into(),
                },
                TargetIdentity {
                    package: "widget".into(),
                    target: "roundtrip".into(),
                    executable: "target/debug/build/widget/ada3510901234567/out/roundtrip-ada3510901234567.exe".into(),
                },
            ],
        }
    }

    fn input<'a>(&'a self, stdout: &'a str, stderr: &'a str) -> CommandResultInput<'a> {
        CommandResultInput {
            runner: Runner::Cargo,
            format: ResultFormat::CargoLibtestText,
            versions: Some(&self.versions),
            argv: EXACT,
            host_execution_id: Some("fixture-tool-call-1"),
            execution_dir: Some(&ExecutionDirectory::HookCwd),
            termination: Termination::Exit { code: 0 },
            capture: CaptureState::Complete,
            stdout,
            stderr,
            expected_targets: Some(&self.roster[..1]),
            execution_witness: None,
        }
    }
}

fn observe(input: CommandResultInput<'_>) -> Box<CommandResultObservation> {
    match parse_command_result(input) {
        CommandResult::Observed(observation) => observation,
        CommandResult::Unknown(reason) => panic!("expected observation, received {reason:?}"),
    }
}

#[test]
fn r1_zero_selected_is_explicit_and_target_scoped() {
    let fixture = Fixture::new();
    let result = observe(fixture.input(ZERO, CARGO_ONE));
    assert_eq!(result.completion, Completion::FinishedTests);
    assert_eq!(result.target_coverage, Coverage::Complete);
    assert_eq!(
        result.targets,
        [TargetRow {
            identity: fixture.roster[0].clone(),
            coverage: Coverage::Complete,
            selected: Some(0),
            executed: Some(0),
            ignored: Some(0),
            named: vec![],
        }]
    );
    let Selection::Known(selection) = result.selection else {
        panic!("unknown selection")
    };
    assert_eq!(
        selection.filter,
        TestFilter::Exact {
            name: "tests::roundtrip".into()
        }
    );
}

#[test]
fn r2_the_second_executable_runs_the_exact_test() {
    let fixture = Fixture::new();
    let mut input = fixture.input(TWO_EXECUTABLES, CARGO_TWO);
    input.expected_targets = Some(&fixture.roster);
    let result = observe(input);
    assert_eq!(result.target_coverage, Coverage::Complete);
    assert_eq!(result.targets[0].executed, Some(0));
    assert_eq!(
        result.targets[1],
        TargetRow {
            identity: fixture.roster[1].clone(),
            coverage: Coverage::Complete,
            selected: Some(1),
            executed: Some(1),
            ignored: Some(0),
            named: vec![NamedOutcome {
                name: "tests::roundtrip".into(),
                outcome: TestOutcome::Passed
            }],
        }
    );
}

#[test]
fn r3_keeps_the_reported_witness_for_a_later_service_scope_check() {
    let fixture = Fixture::new();
    let witness = ExecutionWitness {
        clock: WitnessClock::WindowsPerformanceCounter,
        started_ms: 240,
        completed_ms: 975,
        wall_completed_ms: None,
        build_and_test_observed: true,
        executables: vec![ExecutableSeal {
            target: fixture.roster[0].clone(),
            sha256: Sha256Digest::from_bytes([7; 32]),
        }],
    };
    let mut input = fixture.input(ZERO, CARGO_ONE);
    input.execution_witness = Some(&witness);
    let result = observe(input);
    assert_eq!(result.execution_witness, Some(witness));
    assert_eq!(result.targets[0].executed, Some(0));
}

#[test]
fn r4_repeat_invocations_keep_distinct_ids_for_actor_scoped_lookup() {
    let fixture = Fixture::new();
    let first = observe(fixture.input(ZERO, CARGO_ONE));
    let mut second = fixture.input(ZERO, CARGO_ONE);
    second.host_execution_id = Some("other-actor-tool-call-7");
    let second = observe(second);
    assert_ne!(first.invocation_id, second.invocation_id);
    assert_eq!(first.targets, second.targets);
    assert_eq!(
        observe(fixture.input(ZERO, CARGO_ONE)).invocation_id,
        first.invocation_id
    );
}

#[test]
fn r5_a_substring_match_keeps_the_executed_name() {
    let fixture = Fixture::new();
    let mut input = fixture.input(SIMILAR_NAME, CARGO_ONE);
    input.argv = BROAD;
    let result = observe(input);
    let Selection::Known(selection) = result.selection else {
        panic!("unknown selection")
    };
    assert!(matches!(selection.filter, TestFilter::Substring { .. }));
    assert_eq!(result.targets[0].executed, Some(1));
    assert_eq!(
        result.targets[0].named,
        [NamedOutcome {
            name: "tests::roundtrip_extra".into(),
            outcome: TestOutcome::Passed,
        }]
    );
}

#[test]
fn ignored_is_selected_and_has_no_execution() {
    let fixture = Fixture::new();
    let result = observe(fixture.input(IGNORED, CARGO_ONE));
    assert_eq!(
        (
            result.targets[0].selected,
            result.targets[0].executed,
            result.targets[0].ignored
        ),
        (Some(1), Some(0), Some(1))
    );
    assert_eq!(result.targets[0].named[0].outcome, TestOutcome::Ignored);
}

#[test]
fn truncated_capture_does_not_turn_a_zero_prefix_into_complete_evidence() {
    let fixture = Fixture::new();
    let mut input = fixture.input(ZERO, CARGO_TWO);
    input.capture = CaptureState::Truncated;
    let result = observe(input);
    assert_eq!(result.capture.state, CaptureState::Truncated);
    assert_eq!(result.target_coverage, Coverage::Unknown);
    assert!(result.targets.is_empty());
}

#[test]
fn interrupted_run_keeps_termination_without_promoting_partial_output() {
    let fixture = Fixture::new();
    let mut input = fixture.input("running 1 test\n", CARGO_ONE);
    input.termination = Termination::Cancellation;
    let result = observe(input);
    assert_eq!(result.termination, Termination::Cancellation);
    assert_eq!(result.completion, Completion::Interrupted);
    assert!(result.targets.is_empty());
}

#[test]
fn compile_failure_has_no_selected_or_executed_count() {
    let fixture = Fixture::new();
    let mut input = fixture.input("", COMPILE_FAILURE);
    input.termination = Termination::Exit { code: 101 };
    let result = observe(input);
    assert_eq!(result.completion, Completion::BuildFailed);
    assert_eq!(result.target_coverage, Coverage::Unknown);
    assert!(result.targets.is_empty());
}

#[test]
fn fail_fast_leaves_the_later_executable_unknown() {
    let fixture = Fixture::new();
    let mut input = fixture.input(FAILED, CARGO_ONE);
    input.expected_targets = Some(&fixture.roster);
    input.termination = Termination::Exit { code: 101 };
    let result = observe(input);
    assert_eq!(result.target_coverage, Coverage::Partial);
    assert_eq!(result.targets[0].executed, Some(1));
    assert_eq!(result.targets[0].named[0].outcome, TestOutcome::Failed);
    assert_eq!(result.targets[1].coverage, Coverage::Unknown);
    assert_eq!(result.targets[1].executed, None);
}

#[test]
fn nextest_and_other_runners_are_explicitly_unsupported() {
    let fixture = Fixture::new();
    let mut input = fixture.input(ZERO, CARGO_ONE);
    input.format = serde_json::from_str(r#""libtest-json-plus""#).unwrap();
    assert_eq!(
        parse_command_result(input),
        CommandResult::Unknown(UnknownReason::UnsupportedRunnerOrFormat)
    );
    let mut input = fixture.input(ZERO, CARGO_ONE);
    input.runner = Runner::Unknown;
    assert_eq!(
        parse_command_result(input),
        CommandResult::Unknown(UnknownReason::UnsupportedRunnerOrFormat)
    );
}

#[test]
fn output_record_count_width_and_numeric_overflow_are_visible() {
    let fixture = Fixture::new();
    let bytes = "x".repeat(MAX_OUTPUT_BYTES + 1);
    let records = "\n".repeat(MAX_RECORDS + 1);
    let long = "x".repeat(MAX_RECORD_BYTES + 1);
    let count = "running 4294967296 tests\n";
    assert!(observe(fixture.input(&bytes, "")).capture.overflow.bytes);
    assert!(observe(fixture.input(&records, "")).capture.overflow.rows);
    assert!(observe(fixture.input(&long, "")).capture.overflow.strings);
    assert!(
        observe(fixture.input(count, CARGO_ONE))
            .capture
            .overflow
            .counts
    );
    assert!(
        observe(fixture.input("running 33 tests\n", CARGO_ONE))
            .capture
            .overflow
            .rows
    );
}

#[test]
fn refuses_mismatched_counts_or_an_unattributed_roster() {
    let fixture = Fixture::new();
    let bad_counts = ZERO.replace("0 passed", "1 passed");
    assert_eq!(
        parse_command_result(fixture.input(&bad_counts, CARGO_ONE)),
        CommandResult::Unknown(UnknownReason::InconsistentCounts)
    );
    let mut input = fixture.input(ZERO, CARGO_ONE);
    input.expected_targets = None;
    assert_eq!(
        parse_command_result(input),
        CommandResult::Unknown(UnknownReason::UnattributedTargets)
    );
}

#[test]
fn limits_target_roster_before_interpreting_a_short_prefix() {
    let fixture = Fixture::new();
    let oversized_roster = vec![fixture.roster[0].clone(); MAX_TARGETS + 1];
    let mut input = fixture.input(ZERO, CARGO_ONE);
    input.expected_targets = Some(&oversized_roster);
    let result = observe(input);
    assert!(result.capture.overflow.rows);
    assert!(result.targets.is_empty());
}

#[test]
fn serde_rejects_extra_nested_fields_and_validate_rejects_invalid_counts() {
    let fixture = Fixture::new();
    let result = observe(fixture.input(ZERO, CARGO_ONE));
    let mut wire = serde_json::to_value(&*result).unwrap();
    wire["capture"]["unexpected"] = json!(true);
    assert!(serde_json::from_value::<CommandResultObservation>(wire).is_err());
    let mut wire = serde_json::to_value(&*result).unwrap();
    wire["targets"][0]["executed"] = json!(1);
    let invalid: CommandResultObservation = serde_json::from_value(wire).unwrap();
    assert_eq!(invalid.validate(), Err(UnknownReason::InvalidObservation));
    let mut wire = serde_json::to_value(&*result).unwrap();
    wire["capture"]["state"] = json!("truncated");
    let invalid: CommandResultObservation = serde_json::from_value(wire).unwrap();
    assert_eq!(invalid.validate(), Err(UnknownReason::InvalidObservation));
    assert_eq!(
        serde_json::from_str::<CommandResultObservation>(&serde_json::to_string(&*result).unwrap())
            .unwrap(),
        *result
    );
}

fn hook_wire(extension: Option<&str>, tool: &str) -> String {
    let extension = extension.map_or_else(String::new, |ext| format!(",\"command_result\":{ext}"));
    format!(
        r#"{{"schema":"airk.agent.hook/1","client":"claude-code","session":"s","cwd":"C:/fixture","event":{{"kind":"post_tool_use","tool":"{tool}","paths":[]}}{extension}}}"#
    )
}

#[test]
fn hook_command_result_omission_and_unknown_round_trip() {
    use crate::agent_assist::hook::HookEvent;
    let event: HookEvent = serde_json::from_str(&hook_wire(None, "other")).unwrap();
    assert!(event.command_result.is_none());
    assert!(
        serde_json::to_value(event)
            .unwrap()
            .get("command_result")
            .is_none()
    );

    let extension = r#"{"schema":"airk.agent.command-result/1","reason":"invalid_invocation"}"#;
    let event: HookEvent = serde_json::from_str(&hook_wire(Some(extension), "other")).unwrap();
    event.validate().unwrap();
    assert!(matches!(
        event.command_result,
        Some(CommandResultExtension::Unknown {
            reason: UnknownReason::InvalidInvocation,
            ..
        })
    ));
    let bad_kind: HookEvent = serde_json::from_str(&hook_wire(Some(extension), "read")).unwrap();
    assert!(bad_kind.validate().is_err());

    let request = format!(
        r#"{{"protocol":1,"method":{{"agent_hook":{{"event":{}}}}}}}"#,
        hook_wire(Some(extension), "other")
    );
    let _: crate::service::ControlRequest = serde_json::from_str(&request).unwrap();
}

#[test]
fn hook_command_result_refuses_bad_schema_tags_duplicate_fields_and_byte_overflow() {
    use crate::agent_assist::hook::HookEvent;
    for extension in [
        r#"null"#,
        r#"{"schema":"airk.agent.command-result/2","reason":"invalid_invocation"}"#,
        r#"{"schema":"airk.agent.command-result/1","reason":"something_new"}"#,
        r#"{"schema":"airk.agent.command-result/1","reason":"invalid_invocation","stdout":"raw"}"#,
        r#"{"schema":"airk.agent.command-result/1","reason":"invalid_invocation","reason":"malformed_output"}"#,
    ] {
        assert!(
            serde_json::from_str::<HookEvent>(&hook_wire(Some(extension), "other")).is_err(),
            "{extension}"
        );
    }
    let extension = format!(
        r#"{{"schema":"airk.agent.command-result/1",{}"reason":"invalid_invocation"}}"#,
        " ".repeat(16 * 1024)
    );
    assert!(serde_json::from_str::<HookEvent>(&hook_wire(Some(&extension), "other")).is_err());
}

#[test]
fn hook_command_result_refuses_an_inconsistent_observed_count() {
    use crate::agent_assist::hook::HookEvent;
    let fixture = Fixture::new();
    let observation = observe(fixture.input(ZERO, CARGO_ONE));
    let mut wire = serde_json::to_value(observation).unwrap();
    let good = wire.to_string();
    let event: HookEvent = serde_json::from_str(&hook_wire(Some(&good), "other")).unwrap();
    event.validate().unwrap();
    wire["targets"][0]["executed"] = json!(1);
    assert!(
        serde_json::from_str::<HookEvent>(&hook_wire(Some(&wire.to_string()), "other")).is_err()
    );
}
