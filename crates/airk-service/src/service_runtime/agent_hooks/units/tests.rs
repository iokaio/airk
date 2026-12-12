// SPDX-License-Identifier: Apache-2.0
//! Synthetic C6 fixtures with names of their own: an operator setting in MiB converted once to
//! bytes, passed to a child as a command-line flag and enforced in bytes. Expected facts are
//! written from that shape, not from the implementation. The refusal cases follow the C6 reviews.
use super::*;
use airk_core::agent_assist::hook::line_sha256;
use std::time::Duration;

const SETTINGS: &str = "svc/src/settings.rs";
const LIMITS: &str = "worker/src/limits.rs";
const OS: &str = "worker/src/os.rs";
const CHILD_TESTS: &str = "worker/src/tests.rs";
const ENV: &str = "ACME_WORKER_HEAP_MIB";

const SETTINGS_SOURCE: &str = r#"use worker::WorkerLimits;

const MIB: u64 = 1024 * 1024;

fn to_bytes(mib: u64) -> u64 {
    mib * MIB
}

fn number(key: &str, default: u64) -> Result<u64, String> {
    std::env::var(key).map_or(Ok(default), |v| v.parse().map_err(|_| key.to_owned()))
}

pub fn worker_limits_from() -> Result<WorkerLimits, String> {
    Ok(WorkerLimits {
        heap_bytes: to_bytes(number("ACME_WORKER_HEAP_MIB", 512)?),
        cpu_seconds: number("ACME_WORKER_CPU_SECS", 30)?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_overrides() {
        let l = worker_limits_from().unwrap();
        assert_eq!(l.heap_bytes, 256 * 1024 * 1024);
    }
}
"#;

const LIMITS_SOURCE: &str = r#"use std::process::Command;

const MIB: u64 = 1024 * 1024;

pub struct WorkerLimits {
    /// Address-space limit for the worker child.
    pub heap_bytes: u64,
    pub cpu_seconds: u64,
}

impl WorkerLimits {
    pub const DEFAULT: Self = Self {
        heap_bytes: 512 * MIB,
        cpu_seconds: 30,
    };
}

pub struct Worker {
    limits: WorkerLimits,
}

impl Worker {
    pub fn spawn(&self, input: &[u8]) -> Option<Command> {
        if input.len() as u64 >= self.limits.heap_bytes {
            return None;
        }
        let mut cmd = Command::new("worker");
        cmd.arg("--heap-bytes").arg(self.limits.heap_bytes.to_string());
        cmd.arg("--cpu-seconds").arg(self.limits.cpu_seconds.to_string());
        Some(cmd)
    }
}

#[derive(Debug, PartialEq, Eq)]
struct ChildArgs {
    heap_bytes: u64,
}

impl ChildArgs {
    fn parse(args: &[String]) -> Result<Self, String> {
        let mut heap_bytes = None;
        for arg in args {
            let (key, value) = arg.split_once('=').ok_or("bad")?;
            let n: u64 = value.parse().map_err(|_| "bad")?;
            match key {
                "--heap-bytes" => heap_bytes = Some(n),
                _ => return Err("unexpected".into()),
            }
        }
        Ok(Self { heap_bytes: heap_bytes.ok_or("missing")? })
    }
}

pub fn run_child(argv: &[String]) -> i32 {
    let args = ChildArgs::parse(argv).unwrap();
    crate::os::apply_limit(args.heap_bytes);
    0
}
"#;

const OS_SOURCE: &str = "pub(crate) fn apply_limit(heap_bytes: u64) {\n    set_address_limit(heap_bytes, heap_bytes);\n}\n";

const CHILD_TESTS_SOURCE: &str = "use super::*;\n\n#[test]\nfn child_arguments_are_bytes() {\n    let args = vec![\"--heap-bytes=20\".to_owned()];\n    let parsed = ChildArgs::parse(&args).unwrap();\n    assert_eq!(parsed.heap_bytes, 20);\n}\n";

fn put(root: &Path, path: &str, text: &str) {
    let path = root.join(path);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, text).unwrap();
}

fn worktree() -> tempfile::TempDir {
    let root = airk_host::test_support::tempdir().unwrap();
    put(root.path(), SETTINGS, SETTINGS_SOURCE);
    put(root.path(), LIMITS, LIMITS_SOURCE);
    put(root.path(), OS, OS_SOURCE);
    put(root.path(), CHILD_TESTS, CHILD_TESTS_SOURCE);
    root
}

fn line(text: &str, needle: &str) -> u32 {
    text.lines().position(|l| l.contains(needle)).unwrap() as u32 + 1
}

fn observed(path: &str, text: &str, first: u32, last: u32) -> Observation {
    Observation {
        path: path.into(),
        first_line: Some(first),
        last_line: Some(last),
        line_sha256: (first..=last)
            .map(|n| line_sha256(text.lines().nth(n as usize - 1).unwrap()))
            .collect(),
    }
}

/// The agent's read of the spawn function, which writes the flag.
fn spawn_read(text: &str) -> Observation {
    observed(
        LIMITS,
        text,
        line(text, "pub fn spawn"),
        line(text, "Some(cmd)"),
    )
}

fn follow() -> Vec<String> {
    [SETTINGS, OS, CHILD_TESTS].map(str::to_owned).to_vec()
}

fn job(root: &Path, read: Observation, identifiers: &[&str], follow: Vec<String>) -> Job {
    Job {
        root: root.to_owned(),
        read: read.path.clone(),
        observed: vec![read],
        identifiers: identifiers.iter().map(|s| (*s).to_owned()).collect(),
        search: Box::new(move |_, _| Some(follow)),
        wording: Wording {
            full: false,
            prefix: true,
            wiki: false,
            max_bytes: 4096,
        },
        deadline: std::time::Instant::now() + Duration::from_secs(60),
        cancel_in: None,
        between: None,
    }
}

fn run(
    root: &Path,
    read: Observation,
    identifiers: &[&str],
    follow: Vec<String>,
) -> Option<String> {
    resolve(
        job(root, read, identifiers, follow),
        &AtomicBool::new(false),
    )
    .map(|p| p.fact.into_text())
}

fn positive() -> String {
    [
        "Unit path (AIRK, read from the working folder) for `heap_bytes` (bytes):".to_owned(),
        format!(
            "- producer: `{SETTINGS}`:{} sets it from `{ENV}` (MiB) through `to_bytes`.",
            line(SETTINGS_SOURCE, "heap_bytes: to_bytes(")
        ),
        format!("- conversion: `{SETTINGS}`:{} multiplies by `MIB` (1048576).", line(SETTINGS_SOURCE, "mib * MIB")),
        format!(
            "- boundary: command-line argument `--heap-bytes` (bytes), written at `{LIMITS}`:{}, parsed at `{LIMITS}`:{}.",
            line(LIMITS_SOURCE, "cmd.arg(\"--heap-bytes\")"),
            line(LIMITS_SOURCE, "\"--heap-bytes\" =>")
        ),
        // The receiving side's consumer comes first, then the sender's own comparison.
        format!(
            "- consumer: `{LIMITS}`:{} (bytes); `{LIMITS}`:{} (bytes).",
            line(LIMITS_SOURCE, "apply_limit(args.heap_bytes)"),
            line(LIMITS_SOURCE, "input.len() as u64 >=")
        ),
        format!(
            "- known value: `{LIMITS}`:{} = 536870912 bytes; a test pins 20 at `{CHILD_TESTS}`:{}.",
            line(LIMITS_SOURCE, "heap_bytes: 512 * MIB"),
            line(CHILD_TESTS_SOURCE, "assert_eq!(parsed.heap_bytes")
        ),
        format!(
            "- already converted at `{SETTINGS}`:{}; a second conversion would apply it twice.",
            line(SETTINGS_SOURCE, "mib * MIB")
        ),
    ]
    .join("\n")
}

#[test]
fn positive_names_every_side_with_its_unit() {
    let tree = worktree();
    assert_eq!(
        run(tree.path(), spawn_read(LIMITS_SOURCE), &[ENV], follow()).unwrap(),
        positive()
    );
}

#[test]
fn the_seeded_mismatch_is_named_at_the_boundary() {
    let tree = worktree();
    let seeded = LIMITS_SOURCE.replace(
        ".arg(self.limits.heap_bytes.to_string())",
        ".arg((self.limits.heap_bytes / MIB).to_string())",
    );
    assert_ne!(seeded, LIMITS_SOURCE);
    put(tree.path(), LIMITS, &seeded);
    let got = run(tree.path(), spawn_read(&seeded), &[ENV], follow()).unwrap();
    assert!(
        got.contains(&format!(
            "- mismatch: `{LIMITS}`:{} divides `heap_bytes` (bytes) by `MIB` although `--heap-bytes` is in bytes.",
            line(&seeded, "cmd.arg(\"--heap-bytes\")")
        )),
        "{got}"
    );
}

// Item 1: a same-named field of another struct is never joined.
#[test]
fn an_unrelated_struct_with_the_same_field_name_is_not_joined() {
    let tree = worktree();
    let other = "pub struct OtherLimits {\n    pub heap_bytes: u64,\n}\n\npub fn other_from() -> OtherLimits {\n    OtherLimits {\n        heap_bytes: number(\"ACME_OTHER_HEAP_MIB\", 1),\n    }\n}\n";
    put(tree.path(), "other/src/lib.rs", other);
    let mut follow = follow();
    follow.insert(0, "other/src/lib.rs".to_owned());
    assert_eq!(
        run(tree.path(), spawn_read(LIMITS_SOURCE), &[ENV], follow).unwrap(),
        positive()
    );
}

// Item 1: a different receiving flag, a second parser of the flag, or a writer only inside
// `format!` leaves no single connected pair.
#[test]
fn anything_but_one_connected_pair_is_silent() {
    let tree = worktree();
    for changed in [
        LIMITS_SOURCE.replace("\"--heap-bytes\" =>", "\"--heap-kib\" =>"),
        LIMITS_SOURCE.replace(
            "#[derive(Debug, PartialEq, Eq)]\nstruct ChildArgs {",
            "struct OtherArgs {\n    heap_bytes: u64,\n}\n\nimpl OtherArgs {\n    fn parse(key: &str) -> Self {\n        let mut heap_bytes = None;\n        match key {\n            \"--heap-bytes\" => heap_bytes = Some(1),\n            _ => {}\n        }\n        Self { heap_bytes: heap_bytes.unwrap() }\n    }\n}\n\n#[derive(Debug, PartialEq, Eq)]\nstruct ChildArgs {",
        ),
        LIMITS_SOURCE.replace(
            "cmd.arg(\"--heap-bytes\").arg(self.limits.heap_bytes.to_string());",
            "cmd.arg(format!(\"--heap-bytes={}\", self.limits.heap_bytes));",
        ),
    ] {
        assert_ne!(changed, LIMITS_SOURCE);
        put(tree.path(), LIMITS, &changed);
        assert!(run(tree.path(), spawn_read(&changed), &[ENV], follow()).is_none(), "{changed}");
    }
}

// Item 1: a shadowed or nested binding is unresolved: the writer refuses, and a shadowed
// consumer is not listed.
#[test]
fn shadowed_or_nested_bindings_are_unresolved() {
    let tree = worktree();
    let nested = LIMITS_SOURCE.replace(
        "        cmd.arg(\"--heap-bytes\").arg(self.limits.heap_bytes.to_string());\n",
        "        {\n            let limits = &self.limits;\n            cmd.arg(\"--heap-bytes\").arg(limits.heap_bytes.to_string());\n        }\n",
    );
    assert_ne!(nested, LIMITS_SOURCE);
    put(tree.path(), LIMITS, &nested);
    assert!(run(tree.path(), spawn_read(&nested), &[ENV], follow()).is_none());

    let shadowed = LIMITS_SOURCE.replace(
        "pub fn run_child(argv: &[String]) -> i32 {\n    let args = ChildArgs::parse(argv).unwrap();",
        "pub fn run_child(args: &[String]) -> i32 {\n    let args = ChildArgs::parse(args).unwrap();",
    );
    assert_ne!(shadowed, LIMITS_SOURCE);
    put(tree.path(), LIMITS, &shadowed);
    let got = run(tree.path(), spawn_read(&shadowed), &[ENV], follow()).unwrap();
    assert!(
        got.contains(&format!(
            "- consumer: `{LIMITS}`:{} (bytes).",
            line(&shadowed, "input.len() as u64 >=")
        )),
        "{got}"
    );
}

const RETRY: &str = "retry/src/lib.rs";

fn retry_source(header: &str, argument: &str) -> String {
    format!(
        "{header}\npub struct Retry {{\n    pub delay_ms: u64,\n}}\n\nimpl Retry {{\n    pub const DEFAULT: Self = Self {{\n        delay_ms: 250,\n    }};\n}}\n\npub fn configured() -> Retry {{\n    Retry {{\n        delay_ms: number(\"ACME_RETRY_DELAY_MS\", 250),\n    }}\n}}\n\npub fn launch(retry: &Retry, cmd: &mut Command) {{\n    cmd.arg(\"--delay-ms\").arg(retry.delay_ms.to_string());\n}}\n\nstruct ChildRetry {{\n    delay_ms: u64,\n}}\n\nfn parse_child(key: &str, n: u64) -> ChildRetry {{\n    let mut delay_ms = 0;\n    match key {{\n        \"--delay-ms\" => delay_ms = n,\n        _ => {{}}\n    }}\n    ChildRetry {{ delay_ms }}\n}}\n\npub fn wait(key: &str, n: u64) {{\n    let child = parse_child(key, n);\n    std::thread::sleep({argument});\n}}\n"
    )
}

fn retry(root: &Path, source: &str) -> Option<String> {
    put(root, RETRY, source);
    let read = observed(
        RETRY,
        source,
        line(source, "pub fn launch"),
        line(source, "cmd.arg(\"--delay-ms\")"),
    );
    run(root, read, &[], Vec::new())
}

// Item 2: only a standard Duration constructor is judged, after the argument's conversion.
#[test]
fn duration_constructors_need_the_standard_type() {
    let tree = airk_host::test_support::tempdir().unwrap();
    let wrong = retry_source(
        "use std::process::Command;",
        "std::time::Duration::from_secs(child.delay_ms)",
    );
    let got = retry(tree.path(), &wrong).unwrap();
    assert!(
        got.contains(&format!(
            "- mismatch: `{RETRY}`:{} reads `delay_ms` (milliseconds) as seconds.",
            line(&wrong, "Duration::from_secs")
        )),
        "{got}"
    );
    let imported = retry_source(
        "use std::process::Command;\nuse std::time::Duration;",
        "Duration::from_secs(child.delay_ms)",
    );
    assert!(
        retry(tree.path(), &imported)
            .unwrap()
            .contains("reads `delay_ms` (milliseconds) as seconds")
    );
    for quiet in [
        retry_source(
            "use std::process::Command;",
            "std::time::Duration::from_secs(child.delay_ms / 1_000)",
        ),
        retry_source(
            "use std::process::Command;\nuse clock::Duration;",
            "Duration::from_secs(child.delay_ms)",
        ),
        retry_source(
            "use std::process::Command;",
            "Duration::from_secs(child.delay_ms)",
        ),
        retry_source(
            "use std::process::Command;",
            "std::time::Duration::from_secs(child.delay_ms / scale())",
        ),
    ] {
        if let Some(got) = retry(tree.path(), &quiet) {
            assert!(!got.contains("mismatch"), "{got}");
        }
    }
}

// Item 2: an accessor on an unresolved receiver is not a standard Duration conversion.
#[test]
fn duration_accessors_need_a_resolved_standard_field() {
    let tree = airk_host::test_support::tempdir().unwrap();
    let source = retry_source(
        "use std::process::Command;",
        "std::time::Duration::from_millis(child.delay_ms)",
    )
    .replace(
        "delay_ms: number(\"ACME_RETRY_DELAY_MS\", 250),",
        "delay_ms: read_custom(\"ACME_RETRY_DELAY_MS\").clock.as_secs(),",
    )
    .replace(
        "pub struct Retry {",
        "pub struct Unrelated {\n    pub clock: std::time::Duration,\n}\n\npub struct Retry {",
    );
    let got = retry(tree.path(), &source).unwrap();
    assert!(!got.contains("mismatch"), "{got}");
}

// Item 3: the warning needs a helper whose whole return is `parameter * CONSTANT`.
#[test]
fn the_conversion_warning_needs_a_plain_helper_multiplication() {
    for helper in [
        // The public shape: a checked multiply wrapped in post-processing.
        "fn to_bytes(mib: u64) -> u64 {\n    mib.checked_mul(MIB).unwrap_or(u64::MAX)\n}",
        // Converted, then converted back.
        "fn to_bytes(mib: u64) -> u64 {\n    mib * MIB / MIB\n}",
        // Returns the parameter unchanged, with a unit multiplication elsewhere.
        "fn to_bytes(mib: u64) -> u64 {\n    let _sample = 2 * MIB;\n    mib\n}",
    ] {
        let tree = worktree();
        let settings =
            SETTINGS_SOURCE.replace("fn to_bytes(mib: u64) -> u64 {\n    mib * MIB\n}", helper);
        assert_ne!(settings, SETTINGS_SOURCE);
        put(tree.path(), SETTINGS, &settings);
        let got = run(tree.path(), spawn_read(LIMITS_SOURCE), &[ENV], follow()).unwrap();
        assert!(
            !got.contains("already converted") && !got.contains("- conversion:"),
            "{got}"
        );
    }
    let tree = worktree();
    let doubled = SETTINGS_SOURCE.replace(
        "to_bytes(number(\"ACME_WORKER_HEAP_MIB\", 512)?),",
        "to_bytes(number(\"ACME_WORKER_HEAP_MIB\", 512)?) * MIB,",
    );
    put(tree.path(), SETTINGS, &doubled);
    let got = run(tree.path(), spawn_read(LIMITS_SOURCE), &[ENV], follow()).unwrap();
    assert!(
        got.contains(&format!(
            "- mismatch: `{SETTINGS}`:{} converts again after `to_bytes` already converted at `{SETTINGS}`:{}.",
            line(&doubled, "heap_bytes: to_bytes("),
            line(&doubled, "mib * MIB")
        )),
        "{got}"
    );
}

// Item 4: comments, raw strings and macro interiors are not code.
#[test]
fn comments_strings_and_macros_are_not_code() {
    let tree = worktree();
    let inactive = LIMITS_SOURCE.replace(
        "        let mut cmd = Command::new(\"worker\");\n",
        "        /* cmd.arg(\"--heap-bytes\").arg((self.limits.heap_bytes / MIB).to_string()); */\n        let _note = r#\"cmd.arg(\"--heap-bytes\").arg((self.limits.heap_bytes / MIB).to_string())\"#;\n        macro_rules! unused {\n            () => { cmd.arg(\"--heap-bytes\").arg((self.limits.heap_bytes / MIB).to_string()) };\n        }\n        let mut cmd = Command::new(\"worker\");\n",
    );
    assert_ne!(inactive, LIMITS_SOURCE);
    put(tree.path(), LIMITS, &inactive);
    let got = run(tree.path(), spawn_read(&inactive), &[ENV], follow()).unwrap();
    assert!(!got.contains("mismatch"), "{got}");
    assert!(
        got.contains(&format!(
            "written at `{LIMITS}`:{}",
            line(&inactive, "        cmd.arg(\"--heap-bytes\").arg(self")
        )),
        "{got}"
    );
}

// Item 5: test assertions are cited only as values; no pairing, no inconsistency.
#[test]
fn test_assertions_are_values_only() {
    let tree = worktree();
    let rebound = "use super::*;\n\n#[test]\nfn child_arguments_are_bytes() {\n    let args = vec![\"--heap-bytes=20\".to_owned()];\n    let args = vec![\"--heap-bytes=40\".to_owned()];\n    let parsed = ChildArgs::parse(&args).unwrap();\n    assert_eq!(parsed.heap_bytes, 40);\n}\n";
    put(tree.path(), CHILD_TESTS, rebound);
    let got = run(tree.path(), spawn_read(LIMITS_SOURCE), &[ENV], follow()).unwrap();
    assert!(
        got.contains(&format!(
            "a test pins 40 at `{CHILD_TESTS}`:{}",
            line(rebound, "assert_eq!(parsed")
        )),
        "{got}"
    );
    assert!(!got.contains("consistent") && !got.contains("=20"), "{got}");
}

// Item 6: two producers of the setting are silent.
#[test]
fn two_producers_of_the_setting_are_silent() {
    let tree = worktree();
    let two = format!(
        "{SETTINGS_SOURCE}\npub fn forwarding() -> Result<WorkerLimits, String> {{\n    Ok(WorkerLimits {{\n        heap_bytes: number(\"ACME_WORKER_HEAP_MIB\", 512)?,\n        cpu_seconds: 1,\n    }})\n}}\n"
    );
    put(tree.path(), SETTINGS, &two);
    assert!(run(tree.path(), spawn_read(LIMITS_SOURCE), &[ENV], follow()).is_none());
}

// Item 7: a credential-like factor name is never rendered.
#[test]
fn a_credential_like_factor_name_refuses() {
    let tree = worktree();
    let settings = SETTINGS_SOURCE
        .replace(
            "const MIB: u64 = 1024 * 1024;",
            "const TOKEN_BYTES: u64 = 1024 * 1024;",
        )
        .replace("mib * MIB", "mib * TOKEN_BYTES");
    put(tree.path(), SETTINGS, &settings);
    assert!(run(tree.path(), spawn_read(LIMITS_SOURCE), &[ENV], follow()).is_none());

    let tree = worktree();
    let limits = LIMITS_SOURCE
        .replace(
            "const MIB: u64 = 1024 * 1024;",
            "const MIB: u64 = 1024 * 1024;\nconst TOKEN_BYTES: u64 = 1024;",
        )
        .replace(
            ".arg(self.limits.heap_bytes.to_string())",
            ".arg((self.limits.heap_bytes / TOKEN_BYTES).to_string())",
        );
    put(tree.path(), LIMITS, &limits);
    assert!(run(tree.path(), spawn_read(&limits), &[ENV], follow()).is_none());
}

// Item 8: cancellation inside each long scan stops the resolution.
#[test]
fn cancellation_inside_every_stage_stops_the_resolution() {
    let tree = worktree();
    for stage in [
        "select",
        "load",
        "parse",
        "touched",
        "endpoints",
        "producers",
        "consumers",
        "tests",
    ] {
        let mut job = job(tree.path(), spawn_read(LIMITS_SOURCE), &[ENV], follow());
        job.cancel_in = Some(stage);
        let cancel = AtomicBool::new(false);
        assert!(resolve(job, &cancel).is_none(), "{stage}");
        assert!(cancel.load(Ordering::Relaxed), "{stage}");
    }
    let mut late = job(tree.path(), spawn_read(LIMITS_SOURCE), &[ENV], follow());
    late.deadline = std::time::Instant::now();
    assert!(resolve(late, &AtomicBool::new(false)).is_none());
}

// Item 8: the index search runs inside the one admission; a waiter that times out during the
// search cancels it, and the session's gate slot is released.
//
// The waiter's clock is paused: Tokio does not auto-advance it while the blocking resolution
// runs, so the deadline passes only when the test advances the clock after the search has
// signalled that it started. A wall-clock deadline here let a loaded machine time the waiter
// out before the resolution reached the search, which then never ran.
#[tokio::test(start_paused = true)]
async fn a_timeout_during_the_search_releases_the_gate_slot() {
    let tree = worktree();
    let (started, searching) = tokio::sync::oneshot::channel();
    let (done, finished) = tokio::sync::oneshot::channel();
    let mut job = job(tree.path(), spawn_read(LIMITS_SOURCE), &[ENV], follow());
    job.search = Box::new(move |_, cancel: &AtomicBool| {
        started.send(()).unwrap();
        // Bounded only so a broken cancellation fails the test instead of hanging it.
        let until = std::time::Instant::now() + Duration::from_secs(10);
        while !cancel.load(Ordering::Relaxed) && std::time::Instant::now() < until {
            std::thread::yield_now();
        }
        (!cancel.load(Ordering::Relaxed)).then(Vec::new)
    });
    let gate = std::sync::Arc::new(generated::Gate::default());
    let deadline = Instant::now() + Duration::from_millis(150);
    let waiter = tokio::spawn({
        let gate = std::sync::Arc::clone(&gate);
        async move {
            generated::run(&gate, "session".into(), deadline, move |cancel| {
                let prepared = resolve(job, cancel);
                let _ = done.send(prepared.is_none());
            })
            .await
        }
    });
    // A dropped sender means the resolution ended before its search: the scenario did not occur.
    searching
        .await
        .expect("the resolution reached its index search");
    tokio::time::advance(Duration::from_millis(200)).await;
    assert_eq!(waiter.await.unwrap(), generated::Run::Late);
    assert!(
        finished.await.unwrap(),
        "a cancelled search delivers nothing"
    );
    // The slot is held until the blocking worker exits, just after it reports.
    let until = std::time::Instant::now() + Duration::from_secs(10);
    let probe = Instant::now() + Duration::from_secs(10);
    loop {
        match generated::run(&gate, "session".into(), probe, |_| 1).await {
            generated::Run::Done(1) => break,
            generated::Run::Busy if std::time::Instant::now() < until => {
                tokio::task::yield_now().await
            }
            other => panic!("slot not released: {other:?}"),
        }
    }
}

#[test]
fn a_file_changed_after_its_read_is_not_published() {
    let tree = worktree();
    let mut job = job(tree.path(), spawn_read(LIMITS_SOURCE), &[ENV], follow());
    job.between = Some(|root: &Path| {
        std::fs::write(
            root.join(OS),
            format!("{OS_SOURCE}// changed after the read\n"),
        )
        .unwrap();
    });
    assert!(resolve(job, &AtomicBool::new(false)).is_none());
}

#[test]
fn the_aggregate_byte_budget_fails_the_whole_resolution() {
    let tree = worktree();
    let mut follow = vec![SETTINGS.to_owned(), OS.to_owned()];
    assert!(
        run(
            tree.path(),
            spawn_read(LIMITS_SOURCE),
            &[ENV],
            follow.clone()
        )
        .is_some()
    );
    for n in 0..4 {
        let path = format!("bulk/f{n}.rs");
        put(tree.path(), &path, &format!("//{}\n", "x".repeat(130_970)));
        follow.push(path);
    }
    assert!(run(tree.path(), spawn_read(LIMITS_SOURCE), &[ENV], follow).is_none());
}

#[test]
fn reads_stay_within_six_follow_ups_and_the_size_bound() {
    let tree = worktree();
    // An independent count: six follow-ups are read, a seventh is not.
    let mut many: Vec<String> = (0..6).map(|n| format!("bulk/f{n}.rs")).collect();
    for path in &many {
        put(tree.path(), path, "fn x() {}\n");
    }
    many.extend(follow());
    assert!(run(tree.path(), spawn_read(LIMITS_SOURCE), &[ENV], many).is_none());

    let tree = worktree();
    let huge = format!("{LIMITS_SOURCE}//{}\n", "x".repeat(1024 * 1024));
    put(tree.path(), LIMITS, &huge);
    assert!(run(tree.path(), spawn_read(&huge), &[ENV], follow()).is_none());
}

#[test]
fn public_control_without_unit_evidence_delivers_nothing() {
    let tree = worktree();
    let rename = |text: &str| {
        text.replace("heap_bytes", "heap_limit")
            .replace("--heap-bytes", "--heap-limit")
            .replace("ACME_WORKER_HEAP_MIB", "ACME_WORKER_HEAP")
    };
    let limits = rename(LIMITS_SOURCE);
    for (path, text) in [
        (SETTINGS, rename(SETTINGS_SOURCE)),
        (LIMITS, limits.clone()),
        (OS, rename(OS_SOURCE)),
        (CHILD_TESTS, rename(CHILD_TESTS_SOURCE)),
    ] {
        put(tree.path(), path, &text);
    }
    assert!(
        run(
            tree.path(),
            spawn_read(&limits),
            &["ACME_WORKER_HEAP"],
            follow()
        )
        .is_none()
    );
}

#[test]
fn two_unit_fields_without_a_prompt_link_deliver_nothing() {
    let tree = worktree();
    assert!(run(tree.path(), spawn_read(LIMITS_SOURCE), &[], follow()).is_none());
    assert!(
        run(
            tree.path(),
            spawn_read(LIMITS_SOURCE),
            &["ACME_WORKER_QUEUE_MIB"],
            follow()
        )
        .is_none()
    );
}

// A64: the request is a typed task slot. An edit during the prompt's folder lookup, an edit
// after installation and a newer prompt without the request each leave nothing to resolve.
#[test]
fn the_unit_fix_slot_is_fenced_by_edits_and_newer_prompts() {
    use airk_core::agent_assist::{
        hook::HookClient,
        session::{
            Policy, PromptFinish, PromptUpdate, SessionKey, Sessions, TaskBoundary, TaskInstall,
        },
    };
    let key = SessionKey {
        client: HookClient::ClaudeCode,
        session: "units".into(),
        agent: None,
    };
    let policy = Policy::default();
    let install = |sessions: &mut Sessions, now: u64, request: bool, edit_during_lookup: bool| {
        let permit = sessions
            .begin_hook_prompt(&key, "/work", &policy, now)
            .unwrap();
        if edit_during_lookup {
            sessions.task_boundary(&key, TaskBoundary::Edit);
        }
        let tasks = if request {
            vec![TaskInstall {
                root: "/work",
                payload: TaskPayload::UnitFix(vec![ENV.to_owned()]),
            }]
        } else {
            Vec::new()
        };
        sessions.finish_hook_prompt(
            &key,
            permit,
            PromptUpdate {
                policy: &policy,
                now,
                ordinary_enabled: true,
                tasks,
            },
        )
    };
    let mut sessions = Sessions::default();
    assert_eq!(
        install(&mut sessions, 1, true, true),
        PromptFinish::Ordinary
    );
    assert!(
        sessions
            .task_slot(&key, TaskKind::UnitFix, "/work")
            .is_none()
    );
    assert_eq!(install(&mut sessions, 2, true, false), PromptFinish::Tasks);
    let slot = sessions
        .task_slot(&key, TaskKind::UnitFix, "/work")
        .unwrap();
    assert_eq!(slot.payload, &TaskPayload::UnitFix(vec![ENV.to_owned()]));
    assert!(
        sessions
            .task_slot(&key, TaskKind::UnitFix, "/other")
            .is_none()
    );
    sessions.task_boundary(&key, TaskBoundary::Edit);
    assert!(
        sessions
            .task_slot(&key, TaskKind::UnitFix, "/work")
            .is_none()
    );
    assert_eq!(install(&mut sessions, 3, true, false), PromptFinish::Tasks);
    assert_eq!(install(&mut sessions, 4, false, false), PromptFinish::Tasks);
    assert!(
        sessions
            .task_slot(&key, TaskKind::UnitFix, "/work")
            .is_none()
    );
}

#[test]
fn disabled_switch_or_missing_request_admits_nothing() {
    let returned = [spawn_read(LIMITS_SOURCE)];
    let mut settings = AssistSettings::default();
    assert!(!settings.fact_unit_boundaries);
    assert!(!admitted(&settings, true, &returned));
    settings.fact_unit_boundaries = true;
    assert!(admitted(&settings, true, &returned));
    assert!(!admitted(&settings, false, &returned));
    let prose = [observed("docs/limits.md", "# Limits\n", 1, 1)];
    assert!(!admitted(&settings, true, &prose));
}

#[test]
fn unusable_evidence_fails_open() {
    let tree = worktree();
    let stale = observed(LIMITS, &"x\n".repeat(60), 18, 20);
    assert!(run(tree.path(), stale, &[ENV], follow()).is_none());
    // No follow-up files (a failed or empty index search): the producer is missing.
    assert!(run(tree.path(), spawn_read(LIMITS_SOURCE), &[ENV], Vec::new()).is_none());
    let mut failed = job(tree.path(), spawn_read(LIMITS_SOURCE), &[ENV], follow());
    failed.search = Box::new(|_, _| None);
    assert!(resolve(failed, &AtomicBool::new(false)).is_none());
    put(tree.path(), LIMITS, "\u{0}\u{1}not rust");
    assert!(run(tree.path(), spawn_read(LIMITS_SOURCE), &[ENV], follow()).is_none());
}

#[test]
fn credential_values_and_names_never_appear() {
    let canary = "sk-live-CANARY0123456789";
    let tree = worktree();
    let settings = SETTINGS_SOURCE.replace(
        "pub fn worker_limits_from() -> Result<WorkerLimits, String> {\n",
        &format!("pub fn worker_limits_from() -> Result<WorkerLimits, String> {{\n    let token = \"{canary}\";\n"),
    );
    put(tree.path(), SETTINGS, &settings);
    let got = run(tree.path(), spawn_read(LIMITS_SOURCE), &[ENV], follow()).unwrap();
    assert!(!got.contains("CANARY") && !got.contains("sk-"), "{got}");

    let tree = worktree();
    let named = SETTINGS_SOURCE.replace("ACME_WORKER_HEAP_MIB", "ACME_WORKER_TOKEN_HEAP_MIB");
    put(tree.path(), SETTINGS, &named);
    assert!(
        run(
            tree.path(),
            spawn_read(LIMITS_SOURCE),
            &["ACME_WORKER_TOKEN_HEAP_MIB"],
            follow()
        )
        .is_none()
    );
}

#[test]
fn units_require_a_closed_suffix() {
    assert_eq!(unit_of_name("heap_bytes"), Some(Unit::Bytes));
    assert_eq!(unit_of_name("ACME_HEAP_MIB"), Some(Unit::MiB));
    assert_eq!(unit_of_name("--heap-bytes"), Some(Unit::Bytes));
    assert_eq!(unit_of_name("timeout_secs"), Some(Unit::Secs));
    assert_eq!(unit_of_name("bytes"), None);
    assert_eq!(unit_of_name("status"), None);
    assert!(!safe_name("TOKEN_BYTES") && !safe_name("--api-key-bytes") && safe_name("MIB"));
}

#[test]
fn a_comment_cannot_supply_an_otherwise_missing_unit() {
    let source = "struct Limits {\n    /// capacity in bytes\n    value: u64,\n}";
    let cancel = AtomicBool::new(false);
    let clock = Clock::new(
        &cancel,
        std::time::Instant::now() + Duration::from_secs(1),
        None,
    );
    let rust = Rust::parse("src/limits.rs", source, &clock).unwrap();
    assert!(
        candidates(&rust, &BTreeSet::from([2, 3]), &clock)
            .unwrap()
            .is_empty()
    );
}

#[test]
fn search_hits_become_bounded_rust_paths() {
    let reply = json!({"result": {"hits": [
        {"citation": {"path": "a.rs"}},
        {"citation": {"path": "docs/a.md"}},
        {"citation": {"path": "../escape.rs"}},
        {"citation": {"path": "read.rs"}},
        {"citation": {"path": "a.rs"}},
        {"citation": {"path": "b.rs"}}
    ]}});
    let response = airk_core::service::ControlResponse::ToolResult {
        result: json!({"content": [{"type": "text", "text": reply.to_string()}]}),
    };
    let cancel = AtomicBool::new(false);
    let scan = ScanBudget::new(
        StopToken::new(&cancel, None),
        ScanLimits {
            matches: 128,
            bytes: 8192,
        },
    );
    assert_eq!(
        search_paths(&response, "read.rs", &scan).unwrap(),
        ["a.rs", "b.rs"]
    );
    let failed = airk_core::service::ControlResponse::ToolResult {
        result: json!({"isError": true}),
    };
    assert!(search_paths(&failed, "read.rs", &scan).unwrap().is_empty());
}

#[test]
fn module_source_has_no_fixture_literals() {
    let source = include_str!("../units.rs");
    for word in ["memory_bytes", "RLIMIT", "IsolatedPdf", "mebibytes"] {
        assert!(!source.contains(word), "{word}");
    }
}

const SWEEP_SETTINGS: &str = r##"use worker::WorkerLimits;
const MIB: u64 = 1024 * 1024;
fn to_bytes(mib: u64) -> u64 { mib * MIB }
fn number(key: &str, default: u64) -> Result<u64, String> {
    std::env::var(key).map_or(Ok(default), |v| v.parse().map_err(|_| key.to_owned()))
}
pub fn worker_limits_from() -> Result<WorkerLimits, String> {
    Ok(WorkerLimits {
        heap_bytes: to_bytes(number("ACME_WORKER_HEAP_MIB", 512)?),
    })
}
"##;
const SWEEP_WORKER: &str = r##"use std::process::Command;
const MIB: u64 = 1024 * 1024;
pub struct WorkerLimits {
    pub heap_bytes: u64,
}
impl WorkerLimits {
    pub const DEFAULT: Self = Self { heap_bytes: 512 * MIB };
}
pub struct Worker { limits: WorkerLimits }
impl Worker {
    pub fn spawn(&self, input: &[u8]) -> Option<Command> {
        if input.len() as u64 >= self.limits.heap_bytes { return None; }
        let mut cmd = Command::new("worker");
        cmd.arg("--heap-bytes").arg(self.limits.heap_bytes.to_string());
        Some(cmd)
    }
}
struct ChildArgs { heap_bytes: u64 }
impl ChildArgs {
    fn parse(args: &[String]) -> Result<Self, String> {
        let mut heap_bytes = None;
        for arg in args {
            let (key, value) = arg.split_once('=').ok_or("bad")?;
            let n: u64 = value.parse().map_err(|_| "bad")?;
            match key {
                "--heap-bytes" => heap_bytes = Some(n),
                _ => return Err("unexpected".into()),
            }
        }
        Ok(Self { heap_bytes: heap_bytes.ok_or("missing")? })
    }
}
"##;

fn sweep_limits(source: &str, first: u32, last: u32) -> Option<String> {
    let tree = airk_host::test_support::tempdir().unwrap();
    put(tree.path(), SETTINGS, SWEEP_SETTINGS);
    put(tree.path(), LIMITS, source);
    run(
        tree.path(),
        observed(LIMITS, source, first, last),
        &[ENV],
        vec![SETTINGS.to_owned()],
    )
}

#[test]
fn sweep_cfg_dead_writer_is_silent() {
    assert!(
        sweep_limits(SWEEP_WORKER, 11, 16)
            .unwrap()
            .contains("--heap-bytes")
    );
    let writer = "        cmd.arg(\"--heap-bytes\")";
    let inactive = SWEEP_WORKER.replace(writer, &format!("        #[cfg(any())]\n{writer}"));
    assert!(sweep_limits(&inactive, 11, 17).is_none());
    let gate = "        cmd.arg(\"--heap-bytes\").arg(self.limits.heap_bytes.to_string());";
    let gated = SWEEP_WORKER.replace(
        gate,
        &format!("        if cfg!(any()) {{\n{gate}\n        }}"),
    );
    assert!(sweep_limits(&gated, 11, 18).is_none());
    let conditional_file = format!("#![cfg(any())]\n{SWEEP_WORKER}");
    assert!(sweep_limits(&conditional_file, 12, 17).is_none());
}

const SWEEP_TYPED_WORKER: &str = r##"use std::process::Command;
const MIB: u64 = 1024 * 1024;
pub struct WorkerLimits {
    pub heap_bytes: u64,
}
impl WorkerLimits {
    pub const DEFAULT: Self = Self { heap_bytes: 512 * MIB };
}
pub struct OtherLimits {
    pub heap_bytes: u64,
}
pub fn spawn(limits: WorkerLimits, other: OtherLimits, input: &[u8]) -> Option<Command> {
    if input.len() as u64 >= limits.heap_bytes { return None; }
    let mut cmd = Command::new("worker");
    cmd.arg("--heap-bytes").arg(limits.heap_bytes.to_string());
    Some(cmd)
}
struct ChildArgs { heap_bytes: u64 }
impl ChildArgs {
    fn parse(args: &[String]) -> Result<Self, String> {
        let mut heap_bytes = None;
        for arg in args {
            let (key, value) = arg.split_once('=').ok_or("bad")?;
            let n: u64 = value.parse().map_err(|_| "bad")?;
            match key {
                "--heap-bytes" => heap_bytes = Some(n),
                _ => return Err("unexpected".into()),
            }
        }
        Ok(Self { heap_bytes: heap_bytes.ok_or("missing")? })
    }
}
"##;

#[test]
fn sweep_destructure_local_is_silent() {
    let constructor = "    let mut cmd = Command::new";
    let rebound = SWEEP_TYPED_WORKER.replace(
        constructor,
        &format!("    let (limits,) = (other,);\n{constructor}"),
    );
    assert!(sweep_limits(&rebound, 12, 18).is_none());
}

#[test]
fn sweep_duration_aliases_and_shadowing_do_not_supply_standard_units() {
    let tree = airk_host::test_support::tempdir().unwrap();
    for (header, expression) in [
        (
            "use std::time::{Duration as StdDuration};",
            "Duration::from_secs(child.delay_ms)",
        ),
        (
            "use std::time::{Instant as Duration};",
            "Duration::from_secs(child.delay_ms)",
        ),
        (
            "mod r#std {}",
            "std::time::Duration::from_secs(child.delay_ms)",
        ),
        (
            "use other_crate as std;",
            "std::time::Duration::from_secs(child.delay_ms)",
        ),
        (
            "use std::time::Duration;",
            "{ use another_clock::Duration; Duration::from_secs(child.delay_ms) }",
        ),
    ] {
        let source = retry_source(header, expression);
        if let Some(text) = retry(tree.path(), &source) {
            assert!(
                !text.contains("reads `delay_ms` (milliseconds) as seconds"),
                "{text}"
            );
        }
    }
}

#[test]
fn sweep_generic_type_and_raw_local_do_not_supply_a_boundary() {
    let rebound = SWEEP_WORKER
        .replace(
            "pub struct Worker { limits: WorkerLimits }\nimpl Worker {\n    pub fn spawn(&self, input: &[u8]) -> Option<Command> {",
            "pub struct OtherLimits { heap_bytes: u64 }\n    pub fn spawn(limits: WorkerLimits, other: OtherLimits, input: &[u8]) -> Option<Command> {",
        )
        .replace("self.limits", "limits")
        .replace("        let mut cmd", "        let r#limits: OtherLimits = other;\n        let mut cmd")
        .replace("    }\n}\nstruct ChildArgs", "    }\nstruct ChildArgs");
    assert!(sweep_limits(&rebound, 10, 16).is_none());
    let generic = rebound
        .replace("        let r#limits: OtherLimits = other;\n", "")
        .replace("fn spawn(limits:", "fn spawn<WorkerLimits>(limits:");
    assert!(sweep_limits(&generic, 10, 16).is_none());

    let source = format!(
        "{SWEEP_WORKER}\nmod alternate {{ pub struct r#WorkerLimits {{ heap_bytes: u64 }} }}"
    );
    assert!(sweep_limits(&source, 11, 16).is_none());
}

#[test]
fn conditional_test_value_does_not_count_as_a_pin() {
    let tree = worktree();
    let text = run(tree.path(), spawn_read(LIMITS_SOURCE), &[ENV], follow()).unwrap();
    assert_eq!(text, positive());

    let settings = SETTINGS_SOURCE.replace("#[cfg(test)]\nmod tests {", "mod tests {");
    put(tree.path(), SETTINGS, &settings);
    let text = run(tree.path(), spawn_read(LIMITS_SOURCE), &[ENV], follow()).unwrap();
    assert!(
        text.contains(&format!(
            "a test pins 268435456 at `{SETTINGS}`:{}",
            line(&settings, "assert_eq!(l.heap_bytes")
        )),
        "{text}"
    );
    assert!(text.contains("a test pins 20"), "{text}");
}

#[test]
fn an_import_of_an_unrelated_type_cannot_supply_the_producer() {
    let tree = worktree();
    for import in [
        "use another_worker::WorkerLimits;",
        "use another_worker::Limits as WorkerLimits;",
        "use another_worker::*;",
    ] {
        put(
            tree.path(),
            SETTINGS,
            &SETTINGS_SOURCE.replace("use worker::WorkerLimits;", import),
        );
        assert!(
            run(tree.path(), spawn_read(LIMITS_SOURCE), &[ENV], follow()).is_none(),
            "{import}"
        );
    }
}

#[test]
fn qualified_lookalike_field_type_does_not_bind_a_local_declaration() {
    let tree = worktree();
    let source = LIMITS_SOURCE.replace(
        "limits: WorkerLimits",
        "limits: another_worker::WorkerLimits",
    );
    put(tree.path(), LIMITS, &source);
    assert!(run(tree.path(), spawn_read(&source), &[ENV], follow()).is_none());
}

#[test]
fn sweep_qualified_cfg_writer_is_silent() {
    let writer = "        cmd.arg(\"--heap-bytes\")";
    let source = SWEEP_WORKER.replace(
        writer,
        &format!("        #[core::prelude::v1::cfg(any())]\n{writer}"),
    );
    assert!(sweep_limits(&source, 11, 17).is_none());
}

#[test]
fn sweep_second_closure_parameter_shadows_the_writer_receiver() {
    let writer = r##"    cmd.arg("--heap-bytes").arg(limits.heap_bytes.to_string());"##;
    let source = SWEEP_TYPED_WORKER.replace(
        writer,
        r##"    let run = |_: (), limits: OtherLimits| {
        cmd.arg("--heap-bytes").arg(limits.heap_bytes.to_string());
    };
    run((), other);"##,
    );
    let live = source.replace(
        "|_: (), limits: OtherLimits|",
        "|_: (), _other: OtherLimits|",
    );
    assert!(
        sweep_limits(&live, 12, 20)
            .unwrap()
            .contains("--heap-bytes")
    );
    assert!(sweep_limits(&source, 12, 20).is_none());

    let local = live
        .replace("limits: WorkerLimits, other:", "other:")
        .replace(
            "    if input",
            "    let limits = WorkerLimits::DEFAULT;\n    if input",
        );
    assert!(
        sweep_limits(&local, 12, 21)
            .unwrap()
            .contains("--heap-bytes")
    );
}
