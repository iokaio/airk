// SPDX-License-Identifier: Apache-2.0
use super::*;
use airk_core::agent_assist::receipt::{
    CommandResult, CommandResultInput, ResultFormat, Runner, Termination, ToolVersions,
    UnknownReason, parse_command_result,
};

const NAME: &str = "tests::reopens";
const ARGV: &[&str] = &[
    "cargo", "test", "-p", "fixture", "--tests", NAME, "--", "--exact",
];
const BROAD: &[&str] = &["cargo", "test", "-p", "fixture", "--lib", "reopens"];
const ZERO: &str = "\nrunning 0 tests\n\ntest result: ok. 0 passed; 0 failed; 0 ignored; 0 measured; 2 filtered out; finished in 0.00s\n";
const GOOD: &str = "\nrunning 1 test\ntest tests::reopens ... ok\n\ntest result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 1 filtered out; finished in 0.00s\n";
const SIMILAR: &str = "\nrunning 1 test\ntest tests::reopens_later ... ok\n\ntest result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 1 filtered out; finished in 0.00s\n";
const IGNORED: &str = "\nrunning 1 test\ntest tests::reopens ... ignored\n\ntest result: ok. 0 passed; 0 failed; 1 ignored; 0 measured; 1 filtered out; finished in 0.00s\n";
const ONE: &str = "    Finished `test` profile [unoptimized + debuginfo] target(s) in 0.01s\n     Running unittests src/lib.rs (target/debug/build/fixture/56494abcd1234a20/out/fixture-56494abcd1234a20.exe)\n";
const TWO: &str = "    Finished `test` profile [unoptimized + debuginfo] target(s) in 0.01s\n     Running unittests src/lib.rs (target/debug/build/fixture/56494abcd1234a20/out/fixture-56494abcd1234a20.exe)\n     Running tests/socket.rs (target/debug/build/fixture/52914abcd1234a20/out/socket-52914abcd1234a20.exe)\n";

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
                    package: "fixture".into(),
                    target: "fixture".into(),
                    executable: "target/debug/build/fixture/56494abcd1234a20/out/fixture-56494abcd1234a20.exe".into(),
                },
                TargetIdentity {
                    package: "fixture".into(),
                    target: "socket".into(),
                    executable: "target/debug/build/fixture/52914abcd1234a20/out/socket-52914abcd1234a20.exe".into(),
                },
            ],
        }
    }

    fn input<'a>(&'a self, id: &'a str, stdout: &'a str) -> CommandResultInput<'a> {
        CommandResultInput {
            runner: Runner::Cargo,
            format: ResultFormat::CargoLibtestText,
            versions: Some(&self.versions),
            argv: ARGV,
            host_execution_id: Some(id),
            execution_dir: Some(&ExecutionDirectory::HookCwd),
            termination: Termination::Exit { code: 0 },
            capture: CaptureState::Complete,
            stdout,
            stderr: ONE,
            expected_targets: Some(&self.roster[..1]),
            execution_witness: None,
        }
    }
}

fn result(input: CommandResultInput<'_>) -> Box<CommandResultObservation> {
    let extension = parse_command_result(input).into();
    observed(&extension)
        .expect("fixture should be a supported observation")
        .clone()
        .into()
}

fn with_scan<T>(run: impl FnOnce(&ScanBudget<'_>) -> T) -> T {
    use super::super::budget::StopToken;
    let cancelled = std::sync::atomic::AtomicBool::new(false);
    let scan = ScanBudget::new(StopToken::new(&cancelled, None), SCAN_LIMITS);
    run(&scan)
}

fn summary(result: &CommandResultObservation, name: &str, edited: bool) -> String {
    with_scan(|scan| render(result, name, edited, 4096, scan).unwrap().preview())
}

fn actor() -> SessionKey {
    SessionKey {
        client: HookClient::ClaudeCode,
        session: "fixture-session".into(),
        agent: None,
    }
}

fn scope() -> Scope {
    Scope {
        index: "fixture-index".into(),
        root: if cfg!(windows) || cfg!(target_os = "macos") {
            "c:/fixture".into()
        } else {
            "C:/fixture".into()
        },
        identity: ObjectIdentity::Unix {
            device: 1,
            inode: 2,
        },
    }
}

fn receipt(
    actor: &SessionKey,
    scope: &Scope,
    invocation: Box<CommandResultObservation>,
) -> Receipt {
    Receipt {
        actor: actor.clone(),
        generation: 1,
        scope: scope.clone(),
        directory: scope.root.clone().into(),
        directory_identity: scope.identity,
        invocation,
    }
}

#[test]
fn receipt_r1_zero_r2_second_executable_and_r5_near_match() {
    let f = Fixture::new();
    let zero = summary(&result(f.input("zero", ZERO)), NAME, false);
    assert!(zero.contains("0 selected, 0 executed, 0 ignored"));
    assert!(zero.contains("Execution of tests::reopens is unverified."));
    assert!(zero.contains("Candidate revision unverified."));
    assert!(!zero.contains("passed"));

    let combined = format!("{ZERO}{GOOD}");
    let mut input = f.input("second-executable", &combined);
    input.stderr = TWO;
    input.expected_targets = Some(&f.roster);
    let second = summary(&result(input), NAME, false);
    assert!(second.contains("Across 2 executables: 1 selected, 1 executed, 0 ignored."));
    assert!(
        second.contains(
            "fixture/socket (target/debug/build/fixture/52914abcd1234a20/out/socket-52914abcd1234a20.exe): tests::reopens executed"
        )
    );
    assert!(!second.contains("Execution of tests::reopens is unverified."));

    let mut input = f.input("near-match", SIMILAR);
    input.argv = BROAD;
    let observation = result(input);
    assert!(relates_to(&observation, NAME));
    let near = summary(&observation, NAME, false);
    assert!(near.contains("1 selected, 1 executed"));
    assert!(near.contains("Execution of tests::reopens is unverified."));
    assert!(!near.contains("passed"));
}

#[test]
fn receipt_r3_edit_and_r4_sibling_actor_keep_candidate_unverified() {
    let (actor, scope, clock) = (actor(), scope(), Instant::now());
    let foreign = SessionKey {
        agent: Some("child".into()),
        ..actor.clone()
    };
    let other_root = Scope {
        identity: ObjectIdentity::Unix {
            device: 1,
            inode: 3,
        },
        ..scope.clone()
    };
    let completed = result(Fixture::new().input("previous-worktree", GOOD));
    let mut cache = Cache::default();
    cache.insert(receipt(&actor, &scope, completed), clock, 0);
    assert!(cache.select(&foreign, &scope, NAME, None).is_none());
    assert!(cache.select(&actor, &other_root, NAME, None).is_none());
    let (before, _) = cache.select(&actor, &scope, NAME, None).unwrap();
    cache.note_event(
        &foreign,
        &HookEventKind::PostToolUse {
            tool: ToolKind::Edit,
            paths: vec!["src/lib.rs".into()],
        },
        "C:/fixture",
    );
    assert!(cache.pending(&before, clock).is_none());
    let (historical, observation) = cache.select(&actor, &scope, NAME, None).unwrap();
    let text = summary(&observation, NAME, historical.edited);
    assert!(text.contains("The summary is historical."));
    assert!(text.contains("fixture/fixture: tests::reopens executed."));
    assert!(!text.contains("56494abcd1234a20"));
    assert!(text.contains("Candidate revision unverified."));
    assert!(!text.contains("passed"));
}

#[test]
fn receipt_keeps_ignored_and_incomplete_results_out_of_pass_claims() {
    let f = Fixture::new();
    let ignored = summary(&result(f.input("ignored", IGNORED)), NAME, false);
    assert!(ignored.contains("1 selected, 0 executed, 1 ignored"));
    assert!(ignored.contains("fixture/fixture: tests::reopens ignored. Execution is unverified"));
    assert!(!ignored.contains("56494abcd1234a20"));
    let large = " ".repeat(64 * 1024 + 1);
    for (stdout, capture, termination, cause) in [
        (
            GOOD,
            CaptureState::Truncated,
            Termination::Exit { code: 0 },
            "truncated capture",
        ),
        (
            GOOD,
            CaptureState::Complete,
            Termination::Cancellation,
            "interrupted",
        ),
        (
            large.as_str(),
            CaptureState::Complete,
            Termination::Exit { code: 0 },
            "observation limit exceeded",
        ),
    ] {
        let mut input = f.input(cause, stdout);
        input.capture = capture;
        input.termination = termination;
        let text = summary(&result(input), NAME, false);
        assert!(text.contains(&format!("Incomplete receipt ({cause}).")));
        assert!(!text.contains("0 executed") && !text.contains("passed"));
    }
}

#[test]
fn receipt_reports_the_named_hook_failure_with_an_incomplete_roster() {
    use airk_core::agent_assist::receipt::{CargoHookCapture, parse_cargo_hook_capture};

    let output = concat!(
        "    Finished \x60test\x60 profile [unoptimized + debuginfo] target(s) in 0.01s\n",
        "     Running unittests src\\lib.rs (D:/fake-output\\debug\\build\\fixture/56494abcd1234a20\\out\\fixture-56494abcd1234a20.exe)\n",
        "\nrunning 1 test\ntest tests::reopens ... FAILED\n",
        "\ntest result: FAILED. 0 passed; 1 failed; 0 ignored; 0 measured; 1 filtered out; finished in 0.00s\n",
        "\nerror: test failed, to rerun pass \x60--lib\x60",
    );
    let extension = parse_cargo_hook_capture(CargoHookCapture {
        argv: &["cargo", "test", "reopens"],
        session_id: "synthetic-hook-session",
        tool_use_id: "synthetic-tool-call",
        termination: Termination::Exit { code: 101 },
        capture: CaptureState::Unknown,
        merged_output: output,
    })
    .into();
    let result = observed(&extension).unwrap();
    let text = summary(result, NAME, false);
    assert!(text.contains("Incomplete receipt (incomplete executable roster)."));
    assert!(text.contains("fixture: tests::reopens failed in this invocation."));
    assert!(text.contains("Candidate revision unverified."));
    assert!(
        !text.contains("passed") && !text.contains("fake-output") && !text.contains("reported/")
    );
}

#[test]
fn receipt_scope_refuses_a_redirected_root_or_an_outside_execution_directory() {
    let temporary = airk_host::test_support::tempdir().unwrap();
    let root = temporary.path().join("root");
    let outside = temporary.path().join("outside");
    std::fs::create_dir(&root).unwrap();
    std::fs::create_dir(&outside).unwrap();
    let root = std::fs::canonicalize(root).unwrap();
    let outside = std::fs::canonicalize(outside).unwrap();
    let index = "fixture";
    assert!(resolve_scope(index.into(), &root, &root, None).is_some());
    assert!(resolve_scope(index.into(), &root, &outside, None).is_none());
    // Construct the lexical alias directly. On Windows, pushing components
    // into a verbatim PathBuf would normalize the parent step first.
    let outside = locate::normalize(outside.to_str().unwrap(), false);
    let alias = format!("{outside}/../root");
    assert!(resolve_scope(index.into(), Path::new(&alias), &root, None).is_none());
}

#[test]
fn receipt_source_has_no_evaluation_repository_literals() {
    let source = include_str!("../receipts.rs");
    for forbidden in ["munarium", "MUNARIUM", "askthefiles", "ServiceWire"] {
        assert!(
            !source.contains(forbidden),
            "fixture literal in receipt owner: {forbidden}"
        );
    }
}

#[test]
fn receipt_refuses_malformed_unsupported_and_unattributed_extensions() {
    let f = Fixture::new();
    let mut input = f.input("nextest", GOOD);
    input.format = ResultFormat::LibtestJsonPlus;
    assert!(observed(&parse_command_result(input).into()).is_none());
    let mut inconsistent = result(f.input("bad-count", GOOD));
    inconsistent.targets[0].executed = Some(129);
    assert!(observed(&CommandResultExtension::Observed(inconsistent)).is_none());
    assert!(observed(&CommandResult::Unknown(UnknownReason::InvalidInvocation).into()).is_none());
}

#[test]
fn receipt_delivers_once_and_repeated_invocations_do_not_refresh_or_erase_ambiguity() {
    let (actor, scope, start) = (actor(), scope(), Instant::now());
    let f = Fixture::new();
    let first = result(f.input("first", GOOD));
    let second = result(f.input("second", ZERO));
    let first_id = first.invocation_id;
    let second_id = second.invocation_id;
    let mut cache = Cache::default();
    cache.insert(receipt(&actor, &scope, first.clone()), start, 0);
    let (pending, _) = cache.select(&actor, &scope, NAME, None).unwrap();
    cache.insert(receipt(&actor, &scope, second), start, 0);
    assert!(cache.pending(&pending, start).is_none());
    assert!(cache.select(&actor, &scope, NAME, None).is_none());
    let (token, _) = cache.select(&actor, &scope, NAME, Some(first_id)).unwrap();
    *cache.pending(&token, start).unwrap() = true;
    let almost_expired = start + TTL - Duration::from_secs(1);
    cache.insert(receipt(&actor, &scope, first), almost_expired, 0);
    assert_eq!(cache.entries.len(), 2);
    assert!(cache.select(&actor, &scope, NAME, Some(first_id)).is_none());
    assert!(
        cache
            .select(&actor, &scope, NAME, Some(second_id))
            .is_some()
    );
    cache.prune(start + TTL);
    assert!(cache.entries.is_empty());
}

#[test]
fn receipt_conflict_actor_limits_and_lifetime_clearing() {
    let (actor, scope, start) = (actor(), scope(), Instant::now());
    let f = Fixture::new();
    let mut cache = Cache::default();
    let first = result(f.input("conflict", GOOD));
    let id = first.invocation_id;
    cache.insert(receipt(&actor, &scope, first), start, 0);
    cache.insert(
        receipt(&actor, &scope, result(f.input("conflict", ZERO))),
        start,
        0,
    );
    assert!(cache.select(&actor, &scope, NAME, Some(id)).is_none());
    for number in 0..MAX_ACTOR {
        let run = format!("run-{number}");
        cache.insert(
            receipt(&actor, &scope, result(f.input(&run, GOOD))),
            start,
            0,
        );
    }
    assert_eq!(cache.entries.len(), 16);
    assert!(
        !cache
            .entries
            .iter()
            .any(|row| row.receipt.invocation.invocation_id == id)
    );
    let child = SessionKey {
        agent: Some("child".into()),
        ..actor.clone()
    };
    cache.insert(
        receipt(&child, &scope, result(f.input("child", GOOD))),
        start,
        0,
    );
    cache.note_event(&actor, &HookEventKind::SessionEnd, "C:/fixture");
    assert!(cache.entries.is_empty());
}

#[test]
fn receipt_guards_adapter_labels_and_refuses_truncated_rendering() {
    let fixture = Fixture::new();
    let original = result(fixture.input("labels", GOOD));
    let credential = "ghp_ABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789abcd";
    let hex = "eaf16373c98ed3165f80cda5ea680c612d40d642";
    with_scan(|scan| {
        assert!(
            render(
                &original,
                &format!("tests::{credential}"),
                false,
                4096,
                scan
            )
            .is_none()
        );
        assert!(render(&original, NAME, false, 48, scan).is_none());
        for variant in 0..5 {
            let mut observation = original.clone();
            let identity = &mut observation.targets[0].identity;
            match variant {
                0 => identity.package = credential.into(),
                1 => identity.target = credential.into(),
                2 => identity.executable = format!("target/debug/deps/{hex}.exe"),
                3 => {
                    identity.executable =
                        "target/debug/build/fixture/0000000000000000/out/fixture-56494abcd1234a20.exe"
                            .into();
                }
                _ => {
                    identity.executable = format!(
                        "target/{hex}/debug/build/fixture/56494abcd1234a20/out/fixture-56494abcd1234a20.exe"
                    );
                }
            }
            assert!(render(&observation, NAME, false, 4096, scan).is_none());
        }
    });
}

#[test]
fn receipt_reopens_the_cached_execution_directory_before_admission() {
    let temp = airk_host::test_support::tempdir().unwrap();
    let root = temp.path().canonicalize().unwrap();
    let command = root.join("command");
    let replacement = root.join("replacement");
    std::fs::create_dir(&command).unwrap();
    std::fs::create_dir(&replacement).unwrap();
    with_scan(|scan| {
        let evidence = Evidence::open(&root, scan.token(), READ_LIMITS).unwrap();
        let recorded = evidence.directory_identity(Path::new("command")).unwrap();
        assert_eq!(evidence.root(), root);
        assert!(
            evidence
                .verify_invocation_root(&root, &command, &recorded)
                .is_some()
        );
        assert!(
            evidence
                .verify_invocation_root(&root, &replacement, &recorded)
                .is_none()
        );
        assert!(
            evidence
                .verify_invocation_root(&replacement, &command, &recorded)
                .is_none()
        );
        std::fs::rename(&command, root.join("old-command")).unwrap();
        std::fs::rename(&replacement, &command).unwrap();
        assert!(
            evidence
                .verify_invocation_root(&root, &command, &recorded)
                .is_none()
        );
    });
}

#[test]
fn receipt_keeps_its_hook_future_off_the_shared_stack_frame() {
    fn inline_bytes<F: std::future::Future>(
        _: impl FnOnce(&'static Context<'static>, &'static Located) -> F,
    ) -> usize {
        std::mem::size_of::<F>()
    }
    assert_eq!(
        inline_bytes(|cx, folder| after_event(cx, folder, None, Instant::now())),
        std::mem::size_of::<usize>()
    );
}

#[test]
fn repro_receipt_lookup_requires_a_current_named_execution_and_never_consumes_it() {
    let fixture = Fixture::new();
    let actor = actor();
    let scope = scope();
    let now = Instant::now();
    let mut cache = Cache::default();
    let mut input = fixture.input("repro-cargo", GOOD);
    input.argv = &[
        "cargo", "test", "-p", "fixture", "--lib", NAME, "--", "--exact",
    ];
    cache.insert(receipt(&actor, &scope, result(input)), now, 0);
    let mut test = ReproTest {
        package: "fixture".into(),
        target: "fixture".into(),
        name: NAME.into(),
        directory: String::new(),
        lib: true,
    };
    assert_eq!(
        cache
            .repro_outcome(&actor, 1, &scope, &test, now)
            .map(|entry| entry.outcome),
        Some(TestOutcome::Passed)
    );
    assert!(!cache.entries[0].delivered);
    cache.entries[0].delivered = true;
    assert_eq!(
        cache
            .repro_outcome(&actor, 1, &scope, &test, now)
            .map(|entry| entry.outcome),
        Some(TestOutcome::Passed)
    );
    let mut sibling = actor.clone();
    sibling.agent = Some("child".into());
    assert_eq!(cache.repro_outcome(&sibling, 1, &scope, &test, now), None);
    assert_eq!(cache.repro_outcome(&actor, 2, &scope, &test, now), None);
    assert_eq!(
        cache.repro_outcome(&actor, 1, &scope, &test, now + TTL),
        None
    );
    test.name += "_later";
    assert_eq!(cache.repro_outcome(&actor, 1, &scope, &test, now), None);
    test.name = NAME.into();
    test.lib = false;
    assert_eq!(cache.repro_outcome(&actor, 1, &scope, &test, now), None);
    test.lib = true;
    cache.entries[0].edited = true;
    assert_eq!(cache.repro_outcome(&actor, 1, &scope, &test, now), None);
}

#[test]
fn repro_receipt_accepts_only_an_attributed_failure_in_the_pinned_live_shape() {
    use airk_core::agent_assist::receipt::{CargoHookCapture, parse_cargo_hook_capture};

    let output = concat!(
        "    Finished \x60test\x60 profile [unoptimized + debuginfo] target(s) in 0.01s\n",
        "     Running unittests src\\lib.rs (D:/fake-output\\debug\\build\\fixture/56494abcd1234a20\\out\\fixture-56494abcd1234a20.exe)\n",
        "\nrunning 1 test\ntest tests::reopens ... FAILED\n",
        "\ntest result: FAILED. 0 passed; 1 failed; 0 ignored; 0 measured; 1 filtered out; finished in 0.00s\n",
        "\nerror: test failed, to rerun pass \x60--lib\x60",
    );
    let extension = parse_cargo_hook_capture(CargoHookCapture {
        argv: &[
            "cargo", "test", "-p", "fixture", "--lib", NAME, "--", "--exact",
        ],
        session_id: "synthetic-hook-session",
        tool_use_id: "synthetic-tool-call",
        termination: Termination::Exit { code: 101 },
        capture: CaptureState::Unknown,
        merged_output: output,
    })
    .into();
    let actor = actor();
    let scope = scope();
    let now = Instant::now();
    let mut cache = Cache::default();
    let invocation = observed(&extension).unwrap().clone().into();
    cache.insert(receipt(&actor, &scope, invocation), now, 0);
    let mut test = ReproTest {
        package: "fixture".into(),
        target: "fixture".into(),
        name: NAME.into(),
        directory: String::new(),
        lib: true,
    };
    assert_eq!(
        cache
            .repro_outcome(&actor, 1, &scope, &test, now)
            .map(|entry| entry.outcome),
        Some(TestOutcome::Failed)
    );
    test.directory = "another-package".into();
    assert_eq!(cache.repro_outcome(&actor, 1, &scope, &test, now), None);
}

#[test]
fn repro_receipt_distinguishes_ignored_selection_and_replaced_invocations() {
    let fixture = Fixture::new();
    let actor = actor();
    let scope = scope();
    let now = Instant::now();
    let mut cache = Cache::default();
    let test = ReproTest {
        package: "fixture".into(),
        target: "fixture".into(),
        name: NAME.into(),
        directory: String::new(),
        lib: true,
    };
    let input = |id, output| CommandResultInput {
        argv: &[
            "cargo", "test", "-p", "fixture", "--lib", NAME, "--", "--exact",
        ],
        ..fixture.input(id, output)
    };
    cache.insert(
        receipt(&actor, &scope, result(input("old-invocation", GOOD))),
        now,
        0,
    );
    let old = cache.repro_outcome(&actor, 1, &scope, &test, now).unwrap();
    cache.entries.clear();
    cache.insert(
        receipt(&actor, &scope, result(input("replacement", GOOD))),
        now,
        0,
    );
    let replacement = cache.repro_outcome(&actor, 1, &scope, &test, now).unwrap();
    assert_eq!(old.outcome, replacement.outcome);
    assert_ne!(old, replacement);

    cache.entries.clear();
    cache.insert(
        receipt(&actor, &scope, result(input("ignored", IGNORED))),
        now,
        0,
    );
    assert_eq!(
        cache
            .repro_outcome(&actor, 1, &scope, &test, now)
            .map(|entry| entry.outcome),
        Some(TestOutcome::Ignored)
    );
}
