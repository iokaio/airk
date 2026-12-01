// SPDX-License-Identifier: Apache-2.0
//! Failure-list observations for bounded console captures. Their rows carry
//! labels, never the Cargo executable or selected-test roster.
use super::*;

mod dotnet;
mod pytest;

const FAILED_EXIT: Termination = Termination::Exit { code: 1 };
const WINDOWS_CONTROL_EXIT: Termination = Termination::Exit {
    code: -1_073_741_510,
};

pub(super) fn runner(argv: &[&str]) -> Option<Runner> {
    match argv {
        ["dotnet" | "dotnet.exe", "test", ..] => Some(Runner::DotnetTest),
        ["pytest" | "pytest.exe", ..]
        | [
            "python" | "python.exe" | "python3" | "python3.exe",
            "-m",
            "pytest",
            ..,
        ] => Some(Runner::Pytest),
        _ => None,
    }
}

fn format(runner: Runner) -> Option<ResultFormat> {
    match runner {
        Runner::DotnetTest => Some(ResultFormat::VstestConsoleText),
        Runner::Pytest => Some(ResultFormat::PytestTerminalText),
        _ => None,
    }
}

fn console_interrupted(termination: Termination) -> bool {
    interrupted(termination) || termination == WINDOWS_CONTROL_EXIT
}

pub(super) fn parse(input: BashHookCapture<'_>) -> CommandResult {
    let Some((runner, format)) =
        runner(input.argv).and_then(|runner| format(runner).map(|format| (runner, format)))
    else {
        return CommandResult::Unknown(UnknownReason::UnsupportedRunnerOrFormat);
    };
    let mut result = hook_observation(&input, runner, format, Selection::Console);
    if console_interrupted(input.termination) {
        result.completion = Completion::Interrupted;
    }
    if matches!(
        input.capture,
        CaptureState::Unknown | CaptureState::Truncated
    ) {
        let output = input.merged_output;
        let partial = input.capture == CaptureState::Truncated || result.capture.overflow.any();
        let lines: Vec<_> = if partial {
            let prefix = &output[..output.floor_char_boundary(MAX_OUTPUT_BYTES)];
            prefix
                .split_inclusive('\n')
                .take(MAX_RECORDS)
                .map_while(|line| line.strip_suffix('\n'))
                .map(|line| line.strip_suffix('\r').unwrap_or(line))
                .take_while(|line| line.len() <= MAX_RECORD_BYTES)
                .collect()
        } else {
            output.lines().collect()
        };
        read_rows(
            &mut result,
            &lines,
            !partial && input.termination == FAILED_EXIT,
        );
    }
    observed_hook_result(result)
}

fn read_rows(result: &mut CommandResultObservation, lines: &[&str], can_report_failures: bool) {
    let (identity, failures) = match result.runner {
        Runner::DotnetTest => {
            let Some((identity, rows)) = dotnet::target(lines) else {
                return;
            };
            let failures = can_report_failures
                .then(|| dotnet::failures(rows, &identity))
                .flatten();
            (Some(identity), failures)
        }
        Runner::Pytest => {
            let Some(project) = pytest::project(lines) else {
                return;
            };
            let failures = can_report_failures
                .then(|| pytest::failures(lines))
                .flatten();
            let identity = project.or_else(|| failures.as_ref().map(|_| "unknown"));
            (identity.map(pytest::identity), failures)
        }
        _ => return,
    };
    let Some(identity) = identity else { return };
    let mut row = TargetRow {
        identity,
        coverage: Coverage::Partial,
        selected: None,
        executed: None,
        ignored: None,
        named: Vec::new(),
    };
    if let Some(names) = failures {
        result.capture.overflow.rows |= names.len() > MAX_NAMED;
        result.capture.overflow.strings |= names.iter().any(|name| name.len() > MAX_TEST_NAME);
        let unique = names.iter().collect::<BTreeSet<_>>();
        if !result.capture.overflow.any()
            && !names.is_empty()
            && unique.len() == names.len()
            && names.iter().all(|name| valid_test_display(name))
        {
            row.named = names
                .into_iter()
                .map(|name| NamedOutcome {
                    name: name.into(),
                    outcome: TestOutcome::Failed,
                })
                .collect();
            row.coverage = Coverage::Complete;
            result.completion = Completion::FinishedTests;
        }
    }
    // A row attests only the reported run, not the project-wide roster.
    result.target_coverage = Coverage::Partial;
    result.targets.push(row);
    if serde_json::to_vec(result).is_ok_and(|bytes| bytes.len() > MAX_OBSERVATION_BYTES) {
        result.capture.overflow.bytes = true;
        result.completion = Completion::Unknown;
        result.targets[0].coverage = Coverage::Partial;
        result.targets[0].named.clear();
    }
}

pub(super) fn valid(result: &CommandResultObservation) -> bool {
    let capture = result.capture;
    if format(result.runner) != Some(result.format)
        || !result.has_unobserved_versions()
        || result.execution_dir != ExecutionDirectory::HookCwd
        || result.selection != Selection::Console
        || result.execution_witness.is_some()
        || !valid_termination(result.termination)
        || capture.state == CaptureState::Complete
        || (capture.state == CaptureState::Truncated && !capture.overflow.bytes)
    {
        return false;
    }
    let incomplete = if console_interrupted(result.termination) {
        Completion::Interrupted
    } else {
        Completion::Unknown
    };
    let [row] = result.targets.as_slice() else {
        return result.targets.is_empty()
            && result.target_coverage == Coverage::Unknown
            && result.completion == incomplete;
    };
    if result.target_coverage != Coverage::Partial
        || row.selected.is_some()
        || row.executed.is_some()
        || row.ignored.is_some()
        || !matches!(
            capture.state,
            CaptureState::Unknown | CaptureState::Truncated
        )
        || !match result.runner {
            Runner::DotnetTest => dotnet::valid_identity(&row.identity),
            Runner::Pytest => pytest::valid_identity(&row.identity),
            _ => false,
        }
    {
        return false;
    }
    match row.coverage {
        Coverage::Complete => {
            let unique = row
                .named
                .iter()
                .map(|case| &case.name)
                .collect::<BTreeSet<_>>();
            result.completion == Completion::FinishedTests
                && result.termination == FAILED_EXIT
                && capture.state == CaptureState::Unknown
                && !capture.overflow.any()
                && (1..=MAX_NAMED).contains(&row.named.len())
                && unique.len() == row.named.len()
                && row.named.iter().all(|case| {
                    case.outcome == TestOutcome::Failed
                        && valid_test_display(&case.name)
                        && (result.runner != Runner::Pytest || pytest::valid_node(&case.name))
                })
        }
        Coverage::Partial => result.completion == incomplete && row.named.is_empty(),
        Coverage::Unknown => false,
    }
}

fn valid_test_display(name: &str) -> bool {
    bounded_text(name, MAX_TEST_NAME) && name.trim() == name
}

fn count(text: &str) -> Option<usize> {
    if text.is_empty() || !text.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    text.parse().ok()
}
