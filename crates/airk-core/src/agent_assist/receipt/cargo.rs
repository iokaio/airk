// SPDX-License-Identifier: Apache-2.0
//! Cargo 1.100.1 with libtest's uncolored pretty output.
use super::*;

const MAX_ARGS: usize = 128;
const MAX_ARG_BYTES: usize = 512;

pub(super) enum ParseError {
    Unknown(UnknownReason),
    Overflow(Overflow),
}

impl From<UnknownReason> for ParseError {
    fn from(reason: UnknownReason) -> Self {
        Self::Unknown(reason)
    }
}

pub(super) fn direct_test_command(argv: &[&str]) -> bool {
    matches!(argv, [program, "test", ..]
        if matches!(program.rsplit(['/', '\\']).next(), Some("cargo" | "cargo.exe")))
        && argv.len() <= MAX_ARGS
        && argv.iter().all(|arg| bounded_text(arg, MAX_ARG_BYTES))
}

pub(super) fn selection(argv: &[&str]) -> Option<CargoSelection> {
    let mut selection = CargoSelection {
        action: CargoAction::Test,
        packages: Vec::new(),
        targets: Vec::new(),
        target_triple: None,
        profile: "test".into(),
        features: Vec::new(),
        default_features: true,
        all_features: false,
        filter: TestFilter::All,
        ignore_mode: IgnoreMode::Default,
    };
    let mut profile_seen = false;
    let mut filter = None;
    let mut exact = false;
    let mut harness = false;
    let mut args = argv[2..].iter().copied();
    while let Some(arg) = args.next() {
        if harness {
            match arg {
                "--exact" if !exact => exact = true,
                "--ignored" if selection.ignore_mode == IgnoreMode::Default => {
                    selection.ignore_mode = IgnoreMode::OnlyIgnored;
                }
                "--include-ignored" if selection.ignore_mode == IgnoreMode::Default => {
                    selection.ignore_mode = IgnoreMode::IncludeIgnored;
                }
                "--list" if selection.action == CargoAction::Test => {
                    selection.action = CargoAction::DiscoveryOnly;
                }
                "--format=pretty" | "--color=never" => {}
                "--format" if args.next()? == "pretty" => {}
                "--color" if args.next()? == "never" => {}
                _ if filter.is_none() && !arg.starts_with('-') => filter = Some(arg),
                _ => return None,
            }
            continue;
        }
        let (flag, attached) = arg
            .split_once('=')
            .map_or((arg, None), |(key, value)| (key, Some(value)));
        let mut value = || attached.or_else(|| args.next());
        match flag {
            "--" if attached.is_none() => harness = true,
            "-p" | "--package" => selection.packages.push(value()?.into()),
            "--test" => selection.targets.push(CargoTargetSelector::Test {
                name: value()?.into(),
            }),
            "--bin" => selection.targets.push(CargoTargetSelector::Bin {
                name: value()?.into(),
            }),
            "--lib" if attached.is_none() => selection.targets.push(CargoTargetSelector::Lib),
            "--tests" if attached.is_none() => selection.targets.push(CargoTargetSelector::Tests),
            "--target" if selection.target_triple.is_none() => {
                selection.target_triple = Some(value()?.into())
            }
            "--profile" if !profile_seen => {
                selection.profile = value()?.into();
                profile_seen = true;
            }
            "--release" if attached.is_none() && !profile_seen => {
                selection.profile = "release".into();
                profile_seen = true;
            }
            "--features" => {
                selection.features.extend(
                    value()?
                        .split([',', ' '])
                        .filter(|name| !name.is_empty())
                        .map(str::to_owned),
                );
            }
            "--all-features" if attached.is_none() => selection.all_features = true,
            "--no-default-features" if attached.is_none() => selection.default_features = false,
            "--no-run" if attached.is_none() && selection.action == CargoAction::Test => {
                selection.action = CargoAction::BuildOnly;
            }
            "--color" if value()? == "never" => {}
            "--locked" | "--offline" | "--frozen" | "--no-fail-fast" if attached.is_none() => {}
            _ if filter.is_none() && !arg.starts_with('-') => filter = Some(arg),
            _ => return None,
        }
    }
    selection.filter = match (filter, exact) {
        (None, false) => TestFilter::All,
        (Some(name), true) if test_name(name) => TestFilter::Exact { name: name.into() },
        (Some(fragment), false) if bounded_text(fragment, MAX_TEST_NAME) => TestFilter::Substring {
            digest: TestFilter::substring_digest(fragment),
        },
        _ => return None,
    };
    selection.packages.sort_unstable();
    selection.packages.dedup();
    selection.features.sort_unstable();
    selection.features.dedup();
    selection.valid().then_some(selection)
}

pub(super) fn parse(
    input: &CommandResultInput<'_>,
    exit: i32,
    observation: &mut CommandResultObservation,
) -> Result<(), ParseError> {
    let Selection::Known(selection) = &observation.selection else {
        return Ok(());
    };
    if exit == 0 {
        match selection.action {
            CargoAction::BuildOnly => {
                observation.completion = Completion::BuildOnly;
                return Ok(());
            }
            CargoAction::DiscoveryOnly => {
                observation.completion = Completion::DiscoveryOnly;
                return Ok(());
            }
            CargoAction::Test => {}
        }
    }

    let mut runs = Vec::new();
    let mut build_failure = false;
    for line in records(input.stderr) {
        if let Some(label) = line.strip_prefix("Running ") {
            if runs.len() == MAX_TARGETS {
                return Err(ParseError::Overflow(Overflow {
                    rows: true,
                    ..Overflow::default()
                }));
            }
            let executable = match label.rsplit_once(" (") {
                Some((_, executable)) => executable
                    .strip_suffix(')')
                    .ok_or(UnknownReason::MalformedOutput)?,
                None => label,
            };
            let executable = executable.replace('\\', "/");
            if !relative_path(&executable, MAX_TEST_NAME) {
                return Err(UnknownReason::UnattributedTargets.into());
            }
            runs.push(executable);
        } else if line.starts_with("Doc-tests ") {
            return Err(UnknownReason::UnattributedTargets.into());
        } else if line.starts_with("error: could not compile ") {
            build_failure = true;
        }
    }
    if build_failure && exit != 0 && runs.is_empty() && records(input.stdout).next().is_none() {
        observation.completion = Completion::BuildFailed;
        return Ok(());
    }
    if selection.action != CargoAction::Test || build_failure {
        return Err(UnknownReason::MalformedOutput.into());
    }

    let expected = input
        .expected_targets
        .ok_or(UnknownReason::UnattributedTargets)?;
    if expected.len() > MAX_TARGETS {
        return Err(ParseError::Overflow(Overflow {
            rows: true,
            ..Overflow::default()
        }));
    }
    let unique: BTreeSet<_> = expected.iter().map(|target| &target.executable).collect();
    if expected.is_empty()
        || unique.len() != expected.len()
        || expected.iter().any(|target| !target.valid())
        || runs.is_empty()
        || runs.len() > expected.len()
        || runs
            .iter()
            .zip(expected)
            .any(|(run, target)| *run != target.executable)
        || (exit == 0 && runs.len() != expected.len())
    {
        return Err(UnknownReason::UnattributedTargets.into());
    }

    let mut stdout = records(input.stdout);
    let mut named_remaining = MAX_NAMED;
    let mut saw_failure = false;
    let mut rows = Vec::with_capacity(expected.len());
    for target in &expected[..runs.len()] {
        let (row, failed) = parse_suite(target, &mut stdout, &mut named_remaining)?;
        if let TestFilter::Exact { name } = &selection.filter
            && row.named.iter().any(|case| case.name != *name)
        {
            return Err(UnknownReason::InconsistentCounts.into());
        }
        rows.push(row);
        saw_failure |= failed;
    }
    if stdout.next().is_some() || (exit == 0) == saw_failure {
        return Err(UnknownReason::InconsistentCounts.into());
    }

    observation.target_coverage = if rows.len() == expected.len() {
        Coverage::Complete
    } else {
        Coverage::Partial
    };
    rows.extend(
        expected[runs.len()..]
            .iter()
            .cloned()
            .map(|identity| TargetRow {
                identity,
                coverage: Coverage::Unknown,
                selected: None,
                executed: None,
                ignored: None,
                named: Vec::new(),
            }),
    );
    observation.targets = rows;
    observation.completion = Completion::FinishedTests;
    Ok(())
}

/// Read the one failed unit-test suite framed by the pinned merged Cargo
/// result and the rebuild marker, if the prelude identifies one build unit.
/// This does not establish what other executables were planned.
pub(super) fn hook_failed_suite(
    output: &str,
    selection: &CargoSelection,
) -> Result<(TargetRow, Option<CargoLibRebuild>), ParseError> {
    let invalid = || ParseError::Unknown(UnknownReason::MalformedOutput);
    let mut lines = records(output);
    let profile = format!("Finished \x60{}\x60 profile [", selection.profile);
    let (finished, rebuild) = hook_build_prelude(&mut lines, selection).ok_or_else(invalid)?;
    if !finished.starts_with(&profile) || !finished.contains("] target(s) in ") {
        return Err(invalid());
    }
    let (source, executable) = lines
        .next()
        .and_then(|line| line.strip_prefix("Running unittests "))
        .and_then(|line| line.rsplit_once(" ("))
        .ok_or_else(invalid)?;
    if source.replace('\\', "/") != "src/lib.rs" {
        return Err(invalid());
    }
    let executable = executable
        .strip_suffix(')')
        .ok_or_else(invalid)?
        .replace('\\', "/");
    let (directory, filename) = executable.rsplit_once('/').ok_or_else(invalid)?;
    // The tool can report a target directory outside the checkout. Retain a
    // path-free label and never resolve or open that reported executable.
    let (target, hash) = hook_crate_parts(filename).ok_or_else(invalid)?;
    let build_unit = build_unit_package(directory, hash).is_some();
    if !(directory.ends_with("/deps") || build_unit) || !bounded_text(&executable, MAX_RECORD_BYTES)
    {
        return Err(invalid());
    }
    let digest = framed_digest(b"airk.cargo.hook-executable/1", &[executable.as_bytes()]);
    let identity = TargetIdentity {
        package: "unknown".into(),
        target: target.to_owned(),
        executable: format!("reported/{digest}/{filename}"),
    };
    if !identity.valid() {
        return Err(invalid());
    }
    let mut remaining = 1;
    let (row, failed) = parse_suite(&identity, &mut lines, &mut remaining)?;
    if !failed
        || matches!(&selection.filter, TestFilter::Exact { name } if row.named[0].name != *name)
        || !lines
            .next()
            .is_some_and(|footer| hook_lib_footer(footer, selection))
        || lines.next().is_some()
    {
        return Err(invalid());
    }
    Ok((row, rebuild))
}

fn hook_lib_footer(line: &str, selection: &CargoSelection) -> bool {
    let rerun = line
        .strip_prefix("error: test failed, to rerun pass `")
        .and_then(|line| line.strip_suffix('`'));
    if rerun == Some("--lib") {
        return true;
    }
    matches!(selection.packages.as_slice(), [package]
        if rerun.and_then(|value| value.strip_prefix("-p "))
            .and_then(|value| value.strip_suffix(" --lib")) == Some(package.as_str()))
}

fn hook_build_prelude<'a>(
    lines: &mut impl Iterator<Item = &'a str>,
    selection: &CargoSelection,
) -> Option<(&'a str, Option<CargoLibRebuild>)> {
    let mut compilation_count = 0;
    let mut rebuild = None;
    for line in lines {
        if line == "Blocking waiting for file lock on build directory" {
            continue;
        }
        let Some((package, directory)) = hook_compiling(line) else {
            return Some((line, rebuild.filter(|_| compilation_count == 1)));
        };
        compilation_count += 1;
        if compilation_count == 1
            && selection.targets.as_slice() == [CargoTargetSelector::Lib]
            && (selection.packages.is_empty() || selection.packages.as_slice() == [package])
            && let Some(directory) = directory
        {
            let normalized = super::super::locate::normalize(directory, false);
            if matches!(normalized.as_bytes(), [drive, b':', b'/', ..] if drive.is_ascii_alphabetic())
            {
                rebuild = Some(CargoLibRebuild {
                    package: package.to_owned(),
                    directory_sha256: build_directory_digest(directory),
                });
            }
        }
    }
    None
}

fn hook_compiling(line: &str) -> Option<(&str, Option<&str>)> {
    let (package, descriptor) = line.strip_prefix("Compiling ")?.split_once(' ')?;
    let (version, directory) = match descriptor.split_once(' ') {
        Some((version, path)) => (version, Some(path.strip_prefix('(')?.strip_suffix(')')?)),
        None => (descriptor, None),
    };
    let version = version.strip_prefix('v')?;
    (code_token(package, MAX_NAME)
        && version.as_bytes().first().is_some_and(u8::is_ascii_digit)
        && version
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || b".-+".contains(&byte)))
    .then_some((package, directory))
}

fn hook_crate_parts(filename: &str) -> Option<(&str, &str)> {
    let (name, hash) = filename.strip_suffix(".exe")?.rsplit_once('-')?;
    (code_token(name, MAX_NAME)
        && hash.len() == 16
        && hash
            .bytes()
            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte)))
    .then_some((name, hash))
}

fn build_unit_package<'a>(directory: &'a str, hash: &str) -> Option<&'a str> {
    match directory.rsplitn(5, '/').collect::<Vec<_>>().as_slice() {
        ["out", unit, package, "build", _] if *unit == hash && code_token(package, MAX_NAME) => {
            Some(*package)
        }
        _ => None,
    }
}

pub(super) fn is_cargo_build_unit_executable(identity: &TargetIdentity) -> bool {
    let Some((directory, filename)) = identity.executable.rsplit_once('/') else {
        return false;
    };
    hook_crate_parts(filename).is_some_and(|(target, hash)| {
        target == identity.target
            && build_unit_package(directory, hash) == Some(identity.package.as_str())
    })
}

pub(super) fn is_hook_executable(target: &TargetIdentity) -> bool {
    let Some((digest, filename)) = target
        .executable
        .strip_prefix("reported/")
        .and_then(|path| path.split_once('/'))
    else {
        return false;
    };
    digest.parse::<Sha256Digest>().is_ok()
        && hook_crate_parts(filename).is_some_and(|(name, _)| name == target.target)
}

fn records(output: &str) -> impl Iterator<Item = &str> {
    output
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
}

fn parse_suite<'a>(
    target: &TargetIdentity,
    lines: &mut impl Iterator<Item = &'a str>,
    remaining: &mut usize,
) -> Result<(TargetRow, bool), ParseError> {
    let start = lines.next().ok_or(UnknownReason::MalformedOutput)?;
    let (selected, noun) = start
        .strip_prefix("running ")
        .and_then(|line| line.split_once(' '))
        .ok_or(UnknownReason::MalformedOutput)?;
    let selected = count(selected)?;
    if noun != if selected == 1 { "test" } else { "tests" } {
        return Err(UnknownReason::MalformedOutput.into());
    }
    if selected as u64 > *remaining as u64 {
        return Err(ParseError::Overflow(Overflow {
            rows: true,
            ..Overflow::default()
        }));
    }
    let mut named = Vec::new();
    let mut distinct = BTreeSet::new();
    for _ in 0..selected {
        let (name, status) = lines
            .next()
            .and_then(|line| line.strip_prefix("test "))
            .and_then(|case| case.split_once(" ... "))
            .ok_or(UnknownReason::MalformedOutput)?;
        if name.len() > MAX_TEST_NAME {
            return Err(ParseError::Overflow(Overflow {
                strings: true,
                ..Overflow::default()
            }));
        }
        if !test_name(name) || !distinct.insert(name) {
            return Err(UnknownReason::MalformedOutput.into());
        }
        let outcome = match status {
            "ok" => TestOutcome::Passed,
            "FAILED" => TestOutcome::Failed,
            "ignored" => TestOutcome::Ignored,
            _ if status.starts_with("ignored, ") => TestOutcome::Ignored,
            _ => return Err(UnknownReason::MalformedOutput.into()),
        };
        named.push(NamedOutcome {
            name: name.into(),
            outcome,
        });
    }

    let failed = named
        .iter()
        .filter(|case| case.outcome == TestOutcome::Failed)
        .count() as u32;
    let ignored = named
        .iter()
        .filter(|case| case.outcome == TestOutcome::Ignored)
        .count() as u32;
    let executed = selected - ignored;
    let mut summary = lines.next().ok_or(UnknownReason::MalformedOutput)?;
    if failed > 0 && summary == "failures:" {
        // Diagnostic text supplies no test evidence. The terminal summary
        // still has to reconcile with the already completed named rows.
        summary = lines
            .find(|line| line.starts_with("test result: "))
            .ok_or(UnknownReason::MalformedOutput)?;
    }
    let fields = summary
        .strip_prefix(if failed > 0 {
            "test result: FAILED. "
        } else {
            "test result: ok. "
        })
        .ok_or(UnknownReason::MalformedOutput)?;
    let mut fields = fields.split("; ");
    for (label, expected) in [
        (" passed", executed - failed),
        (" failed", failed),
        (" ignored", ignored),
        (" measured", 0),
    ] {
        let value = fields
            .next()
            .and_then(|field| field.strip_suffix(label))
            .ok_or(UnknownReason::MalformedOutput)?;
        if count(value)? != expected {
            return Err(UnknownReason::InconsistentCounts.into());
        }
    }
    let filtered = fields
        .next()
        .and_then(|field| field.strip_suffix(" filtered out"))
        .ok_or(UnknownReason::MalformedOutput)?;
    count(filtered)?;
    if let Some(elapsed) = fields.next() {
        let seconds = elapsed
            .strip_prefix("finished in ")
            .and_then(|field| field.strip_suffix('s'));
        if !seconds.is_some_and(|value| {
            value
                .split_once('.')
                .is_some_and(|(whole, frac)| digits(whole) && digits(frac))
        }) || fields.next().is_some()
        {
            return Err(UnknownReason::MalformedOutput.into());
        }
    }
    *remaining -= named.len();
    Ok((
        TargetRow {
            identity: target.clone(),
            coverage: Coverage::Complete,
            selected: Some(selected),
            executed: Some(executed),
            ignored: Some(ignored),
            named,
        },
        failed > 0,
    ))
}

fn digits(text: &str) -> bool {
    !text.is_empty() && text.bytes().all(|byte| byte.is_ascii_digit())
}

fn count(text: &str) -> Result<u32, ParseError> {
    if !digits(text) {
        return Err(UnknownReason::MalformedOutput.into());
    }
    text.parse().map_err(|_| {
        ParseError::Overflow(Overflow {
            counts: true,
            ..Overflow::default()
        })
    })
}

#[cfg(test)]
mod hook_capture_tests {
    use super::*;

    const FAILED_SUITE: &str = "    Finished `test` profile [unoptimized + debuginfo] target(s) in 0.03s\n\
         Running unittests src\\lib.rs (target\\debug\\deps\\fixture-0123456789abcdef.exe)\n\
         running 1 test\n\
         test tests::opens ... FAILED\n\
         failures:\n\
         test result: FAILED. 0 passed; 1 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.00s\n\
         error: test failed, to rerun pass `--lib`\n";

    fn capture(output: &str) -> CommandResultObservation {
        capture_args(
            output,
            &["cargo", "test", "--lib", "tests::opens", "--", "--exact"],
        )
    }

    fn capture_args(output: &str, argv: &[&str]) -> CommandResultObservation {
        let result = parse_cargo_hook_capture(CargoHookCapture {
            argv,
            session_id: "fixture-session",
            tool_use_id: "fixture-tool",
            termination: Termination::Exit { code: 101 },
            capture: CaptureState::Unknown,
            merged_output: output,
        });
        let CommandResult::Observed(receipt) = result else {
            panic!("expected a typed exit observation");
        };
        *receipt
    }

    #[test]
    fn hook_failure_keeps_the_same_receipt_after_a_build_wait_and_compilation() {
        let baseline = capture(FAILED_SUITE);
        assert_eq!(baseline.completion, Completion::FinishedTests);
        assert!(baseline.cargo_lib_rebuild.is_none());
        for (prelude, witnessed) in [
            (
                "    Blocking waiting for file lock on build directory\r\n",
                false,
            ),
            ("   Compiling fixture v0.1.0 (C:\\fixture path)\n", true),
            (
                "    Blocking waiting for file lock on build directory\n   Compiling dependency v0.2.0\n   Compiling fixture v0.1.0-alpha.1 (C:\\fixture path)\n",
                false,
            ),
            (
                "   Compiling fixture v0.1.0 (C:\\fixture path)\n   Compiling fixture v0.1.0 (C:\\fixture path)\n",
                false,
            ),
            ("   Compiling fixture v0.1.0\n", false),
        ] {
            let mut observed = capture(&format!("{prelude}{FAILED_SUITE}"));
            let build = observed.cargo_lib_rebuild.take();
            assert_eq!(observed, baseline);
            if witnessed {
                assert_eq!(
                    build,
                    Some(CargoLibRebuild {
                        package: "fixture".into(),
                        directory_sha256: build_directory_digest("c:/fixture path"),
                    })
                );
            } else {
                assert!(build.is_none());
            }
        }
    }

    #[test]
    fn hook_failure_requires_the_selected_package_in_a_qualified_footer() {
        let argv = [
            "cargo",
            "test",
            "-p",
            "fixture",
            "--lib",
            "tests::opens",
            "--",
            "--exact",
        ];
        let qualified = FAILED_SUITE.replace("pass `--lib`", "pass `-p fixture --lib`");
        let compiled = format!("   Compiling fixture v0.1.0 (C:\\fixture path)\n{qualified}");
        let observation = capture_args(&compiled, &argv);
        assert_eq!(observation.completion, Completion::FinishedTests);
        assert!(observation.cargo_lib_rebuild.is_some());
        let wrong_build = compiled.replace("Compiling fixture", "Compiling other");
        let observation = capture_args(&wrong_build, &argv);
        assert_eq!(observation.completion, Completion::FinishedTests);
        assert!(observation.cargo_lib_rebuild.is_none());
        assert_eq!(capture(&qualified).completion, Completion::Unknown);
        let other = qualified.replace("pass `-p fixture", "pass `-p other");
        assert_eq!(capture_args(&other, &argv).completion, Completion::Unknown);
    }

    #[test]
    fn hook_failure_accepts_the_captured_cargo_1_100_build_unit() {
        let capture = include_str!("fixtures/windows-1.100.1.txt").replace("\r\n", "\n");
        let (_, merged) = capture.split_once("--- merged ---\n").unwrap();
        let (output, _) = merged.split_once("\n[zero]").unwrap();
        let argv = &[
            "cargo",
            "test",
            "--offline",
            "--color",
            "never",
            "--lib",
            "tests::fail_fast",
            "--",
            "--exact",
        ];
        let observed = capture_args(output, argv);
        assert_eq!(observed.completion, Completion::FinishedTests);
        assert_eq!(observed.target_coverage, Coverage::Partial);
        assert_eq!(observed.targets[0].identity.target, "airk_receipt_capture");
        assert_eq!(observed.targets[0].named[0].name, "tests::fail_fast");
        assert_eq!(observed.targets[0].named[0].outcome, TestOutcome::Failed);

        let (before, running) = output.split_once("Running unittests ").unwrap();
        let (first, rest) = running.split_once("\n").unwrap();
        let (source_and_dir, filename) = first.rsplit_once("out\\").unwrap();
        let (_, hash) = filename.rsplit_once('-').unwrap();
        let hash = hash.strip_suffix(".exe)").unwrap();
        let wrong_unit = source_and_dir.replace(hash, "0000000000000000");
        let malformed = format!("{before}Running unittests {wrong_unit}out\\{filename}\n{rest}");
        assert_eq!(
            capture_args(&malformed, argv).completion,
            Completion::Unknown
        );
    }

    #[test]
    fn hook_failure_does_not_skip_unrecognized_output_or_late_build_status() {
        for output in [
            format!("unrecognized progress\n{FAILED_SUITE}"),
            format!("Compiling unrelated text\n{FAILED_SUITE}"),
            FAILED_SUITE.replacen(
                "Running unittests",
                "Compiling fixture v0.1.0\nRunning unittests",
                1,
            ),
        ] {
            let receipt = capture(&output);
            assert_eq!(receipt.completion, Completion::Unknown);
            assert!(receipt.targets.is_empty());
        }
    }
}
