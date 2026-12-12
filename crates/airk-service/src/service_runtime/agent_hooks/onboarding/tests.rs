// SPDX-License-Identifier: Apache-2.0
use super::super::budget::StopToken;
use super::*;
use airk_core::agent_assist::{
    hook::{HookClient, line_sha256},
    session::{Policy, PromptFinish, PromptUpdate, TaskBoundary, TaskInstall},
};
use std::{fs, sync::atomic::AtomicBool, time::Duration};

const GUIDE: &str = "# Contributing\n\n| Component | Before pushing |\n|---|---|\n| \x60server/\x60 | \x60.\\gates.ps1\x60 or \x60.\\test.ps1\x60, then \x60cd server\x60 and \x60cargo test --locked\x60 |\n| \x60clients/python\x60 | \x60pytest\x60 |\n| Everything | \x60py check_license.py\x60 from the repository root |\n";
const SERVER_WORKFLOW: &str = "\
name: Server tests
defaults:
  run:
    working-directory: server
jobs:
  server:
    steps:
      - uses: dtolnay/rust-toolchain@stable
        with:
          toolchain: stable
      - uses: actions/setup-python@v6
        with:
          python-version: '3.13'
      - run: cargo test --locked
        working-directory: server/core
      - run: python3 tools/gates.py smoke
";
const ROOT_WORKFLOW: &str = "\
jobs:
  hygiene:
    steps:
      - run: python3 check_license.py
";
const PATH: &str = "CONTRIBUTING.md";
const WORKFLOW: &str = ".github/workflows/server-ci.yml";

fn put(root: &Path, path: &str, body: &str) {
    let path = root.join(path);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, body).unwrap();
}

fn observation(path: &str, text: &str, first: u32, last: u32) -> Observation {
    Observation {
        path: path.into(),
        first_line: Some(first),
        last_line: Some(last),
        line_sha256: text
            .lines()
            .skip(first as usize - 1)
            .take((last - first + 1) as usize)
            .map(line_sha256)
            .collect(),
    }
}

fn resolve(
    root: &Path,
    read: Observation,
    component: Option<&str>,
    limit: usize,
) -> Option<String> {
    let cancel = AtomicBool::new(false);
    let scan = ScanBudget::new(
        StopToken::new(&cancel, Some(Instant::now() + Duration::from_secs(10))),
        SCAN_LIMITS,
    );
    prepare(root, &[read], component, &scan, limit).map(VerifiedFact::into_text)
}

fn tree() -> tempfile::TempDir {
    let repo = airk_host::test_support::tempdir().unwrap();
    let root = repo.path();
    put(root, PATH, GUIDE);
    put(
        root,
        "server/rust-toolchain.toml",
        "[toolchain]\nchannel = '1.96.0'\ncomponents = ['clippy', 'rustfmt']\n",
    );
    put(
        root,
        "server/gates.ps1",
        "# Local gate\n\n#Requires -Version 7\n",
    );
    put(
        root,
        "server/test.ps1",
        "# Local test ladder\n\n#Requires -Version 7\n",
    );
    put(root, WORKFLOW, SERVER_WORKFLOW);
    put(root, ".github/workflows/repo-hygiene.yml", ROOT_WORKFLOW);
    put(
        root,
        ".github/workflows/python-ci.yml",
        "jobs:\n  client:\n    steps:\n      - uses: actions/setup-python@v6\n        with:\n          python-version: 3.11\n      - run: pytest\n",
    );
    repo
}

#[test]
fn onboarding_server_gate_cites_pins_and_compares_ci_commands_and_directories() {
    let repo = tree();
    let result = resolve(
        repo.path(),
        observation(PATH, GUIDE, 3, 7),
        Some("server"),
        1600,
    )
    .expect("the maintained guide, pins and relevant CI are all present");
    for expected in [
        "Rust components \x60clippy, rustfmt\x60 at \x60server/rust-toolchain.toml\x60:3",
        "CI setup Rust \x60stable\x60 at \x60.github/workflows/server-ci.yml\x60:10",
        "CI setup Python \x603.13\x60 at \x60.github/workflows/server-ci.yml\x60:13",
        "CI working directory \x60server\x60 at \x60.github/workflows/server-ci.yml\x60:4",
        "Doc names \x60./gates.ps1\x60 at \x60CONTRIBUTING.md\x60:5",
        "CI runs \x60cargo test --locked\x60 from \x60server/core\x60 at \x60.github/workflows/server-ci.yml\x60:14; the doc runs it from \x60server\x60.",
        "CI runs \x60python3 check_license.py\x60 from \x60.\x60 at \x60.github/workflows/repo-hygiene.yml\x60:4.",
        "No line of the doc names PowerShell \x60>=7\x60, which \x60server/gates.ps1\x60:3 requires.",
        "No line of the doc names PowerShell \x60>=7\x60, which \x60server/test.ps1\x60:3 requires.",
        "No line of the doc names Rust \x601.96.0\x60, which \x60server/rust-toolchain.toml\x60:2 requires.",
    ] {
        assert!(
            result.contains(expected),
            "missing {expected:?} in {result}"
        );
    }
    assert!(!result.contains("pytest"));
    assert!(!result.contains("3.11"));
    assert!(!result.to_ascii_lowercase().contains("unnecessary"));
}

#[test]
fn onboarding_describes_a_pin_named_on_two_lines_as_a_same_line_gap() {
    let repo = tree();
    let expected = "No line of the doc names Rust \x601.96.0\x60";
    for (mention, gap) in [
        ("Install the Rust toolchain:\n\x601.96.0\x60", true),
        ("Install the Rust toolchain \x601.96.0\x60", false),
    ] {
        let guide = format!("{GUIDE}\n{mention}\n");
        put(repo.path(), PATH, &guide);
        let result = resolve(
            repo.path(),
            observation(PATH, &guide, 3, 7),
            Some("server"),
            1600,
        )
        .expect("the maintained guide and toolchain pin are present");
        assert_eq!(result.contains(expected), gap, "{result}");
        assert!(result.contains("Rust \x601.96.0\x60"));
    }
}

#[test]
fn onboarding_literal_manifests_and_setup_fields_keep_exact_locations() {
    let repo = airk_host::test_support::tempdir().unwrap();
    let root = repo.path();
    let guide =
        "# Project\n\n## Development\n\nFrom the repository root, run \x60cargo test\x60.\n";
    put(root, "README.md", guide);
    put(root, "rust-toolchain", "# comment\nstable\n");
    put(
        root,
        "global.json",
        "{\n  \"sdk\": {\n    \"version\": \"9.0.102\",\n    \"rollForward\": \"latestPatch\"\n  }\n}",
    );
    put(root, ".nvmrc", "22.0.1\n");
    put(
        root,
        "package.json",
        "{\n  \"engines\": {\n    \"node\": \">=22\",\n    \"pnpm\": \"9.x\"\n  }\n}",
    );
    put(root, ".python-version", "3.12.3\n");
    put(
        root,
        "pyproject.toml",
        "[project]\nrequires-python = '>=3.11,<3.14'\n",
    );
    put(
        root,
        "Directory.Build.props",
        "<Project>\n<PropertyGroup>\n<TargetFramework>net9.0</TargetFramework>\n</PropertyGroup>\n</Project>",
    );
    put(
        root,
        ".github/workflows/ci.yml",
        "jobs:\n  test:\n    steps:\n      - uses: actions/setup-node@v4\n        with:\n          node-version: 22.0.1\n      - run: cargo test\n",
    );
    let result = resolve(root, observation("README.md", guide, 3, 5), None, 4096).unwrap();
    for pin in [
        "Rust \x60stable\x60, which \x60rust-toolchain\x60:2 requires",
        ".NET SDK \x609.0.102\x60, which \x60global.json\x60:3 requires",
        ".NET SDK rollForward \x60latestPatch\x60 at \x60global.json\x60:4",
        "Node \x6022.0.1\x60, which \x60.nvmrc\x60:1 requires",
        "Node \x60>=22\x60, which \x60package.json\x60:3 requires",
        "pnpm \x609.x\x60, which \x60package.json\x60:4 requires",
        "Python \x603.12.3\x60, which \x60.python-version\x60:1 requires",
        "Python \x60>=3.11,<3.14\x60, which \x60pyproject.toml\x60:2 requires",
        ".NET TargetFramework \x60net9.0\x60 at \x60Directory.Build.props\x60:3",
        "CI setup Node \x6022.0.1\x60 at \x60.github/workflows/ci.yml\x60:6",
    ] {
        assert!(result.contains(pin), "missing {pin:?} in {result}");
    }
}

#[test]
fn onboarding_component_row_does_not_assign_bare_commands_a_directory() {
    let repo = tree();
    let guide = GUIDE.replace("\x60cd server\x60 and ", "");
    put(repo.path(), PATH, &guide);
    let result = resolve(
        repo.path(),
        observation(PATH, &guide, 3, 7),
        Some("server"),
        1600,
    )
    .unwrap();
    assert!(result.contains("CI runs \x60cargo test --locked\x60 from \x60server/core\x60"));
    assert!(!result.contains("the doc runs it from"));
}

#[test]
fn onboarding_warm_cache_and_unrelated_read_deliver_nothing() {
    let repo = tree();
    let readme = "# Server\n\n## Product features\n\nA warmed cache can run \x60cargo test\x60.\n";
    put(repo.path(), "server/README.md", readme);
    assert!(
        resolve(
            repo.path(),
            observation("server/README.md", readme, 3, 5),
            Some("server"),
            1600
        )
        .is_none()
    );
    assert!(
        resolve(
            repo.path(),
            observation(PATH, GUIDE, 6, 6),
            Some("server"),
            1600
        )
        .is_none()
    );
}

#[test]
fn onboarding_disabled_stale_root_and_first_edit_decline_admission() {
    let mut sessions = Sessions::default();
    let key = SessionKey {
        client: HookClient::ClaudeCode,
        session: "onboarding-test".into(),
        agent: None,
    };
    let policy = Policy::default();
    sessions.observe(&policy, &key, "/work", 100);
    let permit = sessions
        .begin_hook_prompt(&key, "/work", &policy, 100)
        .unwrap();
    let ticket = sessions.ticket(&key).unwrap();
    assert!(requested(true, &sessions, &key, "/work", &ticket).is_none());
    assert_eq!(
        sessions.finish_hook_prompt(
            &key,
            permit,
            PromptUpdate {
                policy: &policy,
                now: 100,
                ordinary_enabled: true,
                tasks: vec![TaskInstall {
                    root: "/work",
                    payload: TaskPayload::ContributorOnboarding(Some("server".into())),
                }],
            },
        ),
        PromptFinish::Tasks
    );
    assert!(requested(true, &sessions, &key, "/work", &ticket).is_none());
    let ticket = sessions.ticket(&key).unwrap();
    assert_eq!(
        requested(true, &sessions, &key, "/work", &ticket).map(|(_, component)| component),
        Some(Some("server".into()))
    );
    assert!(requested(false, &sessions, &key, "/work", &ticket).is_none());
    assert!(requested(true, &sessions, &key, "/other", &ticket).is_none());
    sessions.task_boundary(&key, TaskBoundary::Edit);
    assert!(requested(true, &sessions, &key, "/work", &ticket).is_none());
    sessions.new_turn(&key);
    assert!(requested(true, &sessions, &key, "/work", &ticket).is_none());
}

#[test]
fn onboarding_stale_observation_missing_script_and_exhausted_budget_fall_open() {
    let repo = tree();
    let root = repo.path();
    let read = observation(PATH, GUIDE, 3, 7);
    let mut truncated = read.clone();
    truncated.last_line = Some(8);
    assert!(resolve(root, truncated, Some("server"), 4096).is_none());
    assert!(resolve(root, read.clone(), Some("server"), 100).is_none());
    put(
        root,
        PATH,
        &GUIDE.replace("cargo test --locked", "cargo test"),
    );
    assert!(resolve(root, read.clone(), Some("server"), 1600).is_none());
    put(root, PATH, GUIDE);
    fs::remove_file(root.join("server/gates.ps1")).unwrap();
    assert!(resolve(root, read, Some("server"), 1600).is_none());
}

#[test]
fn onboarding_bounds_workflow_discovery_and_reads_a_maximum_of_four_files() {
    let repo = tree();
    let root = repo.path();
    for i in 0..4 {
        let path = format!(".github/workflows/server-{i}.yml");
        put(
            root,
            &path,
            &format!(
                "jobs:\n  test:\n    steps:\n      - run: cargo test case{i}\n        working-directory: server\n"
            ),
        );
    }
    let read = observation(PATH, GUIDE, 3, 7);
    let result = resolve(root, read.clone(), Some("server"), 4096).unwrap();
    assert!(result.contains("cargo test case0"));
    assert!(!result.contains("server-ci.yml"));
    assert!(!result.contains("repo-hygiene.yml"));
    for i in 0..64 {
        put(root, &format!(".github/workflows/extra-{i}.yml"), "");
    }
    assert!(resolve(root, read, Some("server"), 4096).is_none());
}

#[test]
fn onboarding_excludes_credentials_prose_and_shell_data() {
    let repo = tree();
    let root = repo.path();
    let canary = "sk_live_SAMPLE12345678900";
    let guide = format!("{GUIDE}\n\x60cargo test {canary}\x60\nCanary prose {canary}.\n");
    put(root, PATH, &guide);
    let noisy = format!(
        "{SERVER_WORKFLOW}      - run: cargo test {canary}\n      - run: |\n          cat <<EOF\n          cargo test fake\n          working-directory: bogus\n          EOF\n      - run: |\n          cd ../not-server\n          cargo test forgedcwd\n"
    );
    put(root, WORKFLOW, &noisy);
    let result = resolve(root, observation(PATH, &guide, 3, 10), Some("server"), 4096).unwrap();
    assert!(!result.contains(canary), "credential canary was rendered");
    assert!(!result.contains("bogus"), "{result}");
    assert!(!result.contains("cargo test fake"), "{result}");
    assert!(!result.contains("forgedcwd"), "{result}");
}

#[test]
fn onboarding_refuses_prose_as_a_version_and_ignores_statically_disabled_steps() {
    let repo = tree();
    let root = repo.path();
    let guide = "# Development\n\nRun \x60cargo test\x60 from the repository root.\n";
    put(root, "README.md", guide);
    put(root, ".nvmrc", "Also read the setup memo 22.0.1\n");
    put(
        root,
        ".github/workflows/ci.yml",
        "jobs:\n  test:\n    steps:\n      - if: ${{ false }}\n        run: cargo test stale\n      - run: cargo test\n",
    );
    let read = observation("README.md", guide, 1, 3);
    assert!(resolve(root, read.clone(), None, 4096).is_none());
    put(root, ".nvmrc", "22.0.1\n");
    let text = resolve(root, read, None, 4096).unwrap();
    assert!(text.contains("CI runs \x60cargo test\x60"));
    assert!(!text.contains("cargo test stale"));
}
