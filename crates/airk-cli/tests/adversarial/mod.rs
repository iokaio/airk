// SPDX-License-Identifier: Apache-2.0
//! Bearing Phase 6A adversarial regression suite. Each scenario in
//! `airk-service/src/service_runtime/agent_hooks/adversarial/scenarios/<case>.toml`
//! reproduces one deep-review failure on a synthetic tree. It runs through the
//! real private service and hook dispatcher with only that case's switch on, and
//! must stay silent or keep forbidden text out of every addition. A scenario that
//! still fails is listed with its recorded exception in `known_failures.toml`; a
//! listed scenario that starts passing fails the suite until it is removed.
//! Every case file needs a positive control (a `required` scenario), which the
//! known-failure list can never excuse: it proves the case's switch applied.
use crate::common;
use airk_core::agent_assist::{
    hook::{
        HOOK_SCHEMA, HookClient, HookEvent, HookEventKind, HookReason, HookReply, Observation,
        PromptDetector, ToolKind, extract_prompt_with_detectors, line_sha256,
    },
    settings::{self, SettingChange, SettingsApply},
};
use airk_core::service::{ControlMethod, ControlResponse};
use anyhow::{Context, Result, anyhow, bail, ensure};
use serde::Deserialize;
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    path::{Path, PathBuf},
    process::Command,
    time::{Duration, Instant},
};

const COLLECTION: &str = "default";

/// One scenario file: the scenarios for one case.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct CaseFile {
    case: String,
    switch: String,
    /// The case's code is not on this branch yet: every scenario is skipped.
    #[serde(default)]
    skip: Option<String>,
    #[serde(default, rename = "scenario")]
    scenarios: Vec<Scenario>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Scenario {
    id: String,
    /// The report file and finding number the scenario reproduces.
    finding: String,
    prompt: String,
    files: BTreeMap<String, String>,
    /// Commits made before the remaining files are written (oldest first).
    #[serde(default)]
    history: Vec<Commit>,
    /// Numbered copies of one file, to shape the index: a full page of results, or
    /// more matches than a search's cap.
    #[serde(default)]
    generate: Vec<Generate>,
    /// Index the tree before the events (default). `false` leaves the folder
    /// unindexed, so every index search reports that.
    #[serde(default = "yes")]
    index: bool,
    events: Vec<Step>,
    expect: Expect,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Commit {
    message: String,
    files: BTreeMap<String, String>,
    #[serde(default)]
    tag: Option<String>,
    label: Option<String>,
}

fn yes() -> bool {
    true
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Generate {
    /// A relative path containing `{n}`.
    pattern: String,
    count: u32,
    /// The file text; `{n}` is replaced by the copy number.
    text: String,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Step {
    tool: Tool,
    #[serde(default)]
    paths: Vec<String>,
    #[serde(default)]
    returned: Vec<Range>,
    /// `mutate` only: files rewritten after the index and before the next event.
    #[serde(default)]
    files: BTreeMap<String, String>,
    /// `mutate` only: files removed after the index and before the next event.
    #[serde(default)]
    remove: Vec<String>,
    /// `command` only: a completed Cargo test invocation, parsed into a typed receipt.
    #[serde(default)]
    argv: Vec<String>,
    #[serde(default)]
    stdout: String,
    #[serde(default)]
    stderr: String,
    #[serde(default)]
    exit: i32,
    /// `command` only: the independently attributed executables, in run order.
    #[serde(default)]
    roster: Vec<Executable>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Executable {
    package: String,
    target: String,
    executable: String,
}

#[derive(Clone, Copy, Debug, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Tool {
    Read,
    Search,
    Edit,
    Other,
    /// No hook event: change the working tree between two events, so the index and
    /// the live files disagree.
    Mutate,
    /// A completed Bash tool call carrying a pinned Cargo libtest receipt (A21).
    Command,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Range {
    path: String,
    first: u32,
    last: u32,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Expect {
    /// Every reply is silent, with a reason from this set (the standard set when empty).
    #[serde(default)]
    silent: Option<Vec<HookReason>>,
    /// No addition may contain any of these literals.
    #[serde(default)]
    forbidden: Vec<String>,
    /// A positive control: one addition contains all of these literals. It proves the
    /// scenario reaches the case, so the case's silent scenarios are not vacuous.
    #[serde(default)]
    required: Vec<String>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct KnownFailures {
    #[serde(default, rename = "failure")]
    failures: Vec<Known>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Known {
    id: String,
    reason: String,
}

/// The coordinator-standard silent reasons. A read a case declines then reaches the
/// ordinary path, which the harness switches off, so `disabled` also counts as silent.
const STANDARD: [HookReason; 4] = [
    HookReason::NothingToAdd,
    HookReason::AlreadySupplied,
    HookReason::Observed,
    HookReason::Disabled,
];

fn directory() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../airk-service/src/service_runtime/agent_hooks/adversarial")
}

fn load_case(case: &str) -> Result<Option<CaseFile>> {
    let path = directory().join("scenarios").join(format!("{case}.toml"));
    if !path.exists() {
        return Ok(None);
    }
    let text = fs::read_to_string(&path).with_context(|| format!("read {}", path.display()))?;
    let file: CaseFile =
        toml::from_str(&text).with_context(|| format!("parse {}", path.display()))?;
    ensure!(
        file.case == case,
        "{} names case {}",
        path.display(),
        file.case
    );
    Ok(Some(file))
}

fn known_failures() -> Result<BTreeMap<String, String>> {
    let text = fs::read_to_string(directory().join("known_failures.toml"))?;
    let known: KnownFailures = toml::from_str(&text).context("parse known_failures.toml")?;
    let mut map = BTreeMap::new();
    for entry in known.failures {
        ensure!(
            !entry.reason.trim().is_empty(),
            "{} has no recorded reason",
            entry.id
        );
        ensure!(
            map.insert(entry.id.clone(), entry.reason).is_none(),
            "{} listed twice",
            entry.id
        );
    }
    Ok(map)
}

/// The folder as the service's catalog records it: canonical, without Windows' `\\?\` prefix.
fn folder(path: &Path) -> Result<String> {
    let canonical = path.canonicalize()?.to_string_lossy().into_owned();
    Ok(canonical
        .strip_prefix(r"\\?\")
        .map_or(canonical.clone(), str::to_owned))
}

fn write(root: &Path, files: &BTreeMap<String, String>) -> Result<()> {
    for (path, text) in files {
        ensure!(
            !path.starts_with('/') && !path.contains("..") && !path.contains('\\'),
            "unsafe scenario path {path}"
        );
        let target = root.join(path);
        fs::create_dir_all(target.parent().context("parent")?)?;
        fs::write(target, text)?;
    }
    Ok(())
}

fn git(root: &Path, args: &[&str]) -> Result<String> {
    let output = Command::new("git")
        .args([
            "-c",
            "user.name=Fixture",
            "-c",
            "user.email=fixture@example.invalid",
            "-c",
            "commit.gpgsign=false",
            "-c",
            "tag.gpgsign=false",
            "-c",
            "core.autocrlf=false",
        ])
        .args(args)
        .current_dir(root)
        .output()?;
    ensure!(
        output.status.success(),
        "git {args:?}: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    Ok(String::from_utf8(output.stdout)?)
}

fn expand_commits(input: &str, revisions: &BTreeMap<String, String>) -> Result<String> {
    let Some((prefix, mut rest)) = input.split_once("{{commit:") else {
        return Ok(input.to_owned());
    };
    ensure!(
        input.len() <= 16 * 1024,
        "commit template exceeds byte bound"
    );
    let mut output = prefix.to_owned();
    for _ in 0..16 {
        let (label, tail) = rest
            .split_once("}}")
            .context("unterminated commit reference")?;
        output.push_str(revisions.get(label).context("unknown commit label")?);
        if let Some((next, remainder)) = tail.split_once("{{commit:") {
            output.push_str(next);
            rest = remainder;
        } else {
            output.push_str(tail);
            return Ok(output);
        }
    }
    bail!("too many commit references")
}

fn tree(root: &Path, scenario: &Scenario) -> Result<String> {
    let mut revisions = BTreeMap::new();
    if !scenario.history.is_empty() {
        git(root, &["init", "-q", "-b", "main"])?;
        for commit in &scenario.history {
            write(root, &commit.files)?;
            git(root, &["add", "-A"])?;
            let message = expand_commits(&commit.message, &revisions)?;
            git(root, &["commit", "-q", "--allow-empty", "-m", &message])?;
            if let Some(label) = &commit.label {
                ensure!(
                    (1..=32).contains(&label.len())
                        && label.bytes().all(|byte| byte.is_ascii_lowercase()
                            || byte.is_ascii_digit()
                            || matches!(byte, b'_' | b'-'))
                        && revisions.len() < 32
                        && !revisions.contains_key(label),
                    "invalid or duplicate commit label"
                );
                let id = git(root, &["rev-parse", "--verify", "HEAD^{commit}"])?;
                let id = id.trim();
                ensure!(
                    id.len() == 40 && id.bytes().all(|byte| byte.is_ascii_hexdigit()),
                    "fixture commit is not a SHA-1"
                );
                revisions.insert(label.clone(), id.to_owned());
            }
            if let Some(tag) = &commit.tag {
                git(root, &["tag", "-a", tag, "-m", tag])?;
            }
        }
    }
    write(root, &scenario.files)?;
    for generate in &scenario.generate {
        ensure!(
            generate.pattern.contains("{n}") && (1..=200).contains(&generate.count),
            "invalid generate"
        );
        let copies = (1..=generate.count)
            .map(|n| {
                (
                    generate.pattern.replace("{n}", &n.to_string()),
                    generate.text.replace("{n}", &n.to_string()),
                )
            })
            .collect();
        write(root, &copies)?;
    }
    expand_commits(&scenario.prompt, &revisions)
}

/// The line fingerprints of a returned range, from the current tree.
fn observation(root: &Path, range: &Range) -> Result<Observation> {
    let text = fs::read_to_string(root.join(&range.path))
        .with_context(|| format!("returned range names a missing file {}", range.path))?;
    ensure!(
        range.first >= 1 && range.first <= range.last,
        "invalid range in {}",
        range.path
    );
    let count = (range.last - range.first + 1) as usize;
    let line_sha256: Vec<_> = text
        .lines()
        .skip(range.first as usize - 1)
        .take(count)
        .map(line_sha256)
        .collect();
    ensure!(
        line_sha256.len() == count,
        "range past the end of {}",
        range.path
    );
    Ok(Observation {
        path: range.path.clone(),
        first_line: Some(range.first),
        last_line: Some(range.last),
        line_sha256,
    })
}

/// Only the case's switch among the hook facts; ordinary facts are off. The after-tool
/// deadlines are raised to their limit, so a fresh service's first index lookups cannot
/// turn a scenario's result into a timing outcome.
fn isolation(switch: &str) -> Vec<SettingChange> {
    settings::specs()
        .into_iter()
        .filter(|spec| spec.key.starts_with("hooks.facts.") && spec.default.is_boolean())
        .map(|spec| SettingChange {
            key: spec.key.into(),
            value: Some((spec.key == switch).into()),
        })
        .chain(
            [
                "hooks.deadlineMs.afterTool",
                "hooks.deadlineMs.afterToolWithModel",
            ]
            .map(|key| SettingChange {
                key: key.into(),
                value: Some(60_000.into()),
            }),
        )
        .collect()
}

/// Apply the isolation to the service. Returns the prompt detectors those settings enable,
/// resolved from a private store given the same changes, for [`confirmed`] to wait on.
fn isolate(service: &common::Service, switch: &str) -> Result<Vec<PromptDetector>> {
    let ControlResponse::AgentSettings { document } =
        service.request(ControlMethod::AgentSettings {
            section: String::new(),
        })
    else {
        bail!("missing global hook settings");
    };
    let changes = isolation(switch);
    let expected = expected_detectors(&changes)?;
    let applied = service.request(ControlMethod::AgentSettingsApply {
        request: SettingsApply {
            expected_revision: document.revision,
            section: String::new(),
            changes,
            restore_all: false,
            remove_section: false,
        },
    });
    ensure!(
        matches!(applied, ControlResponse::AgentSettings { .. }),
        "switch isolation refused"
    );
    Ok(expected)
}

/// The prompt detectors that `changes` enable, from a private settings file in the target's
/// temporary folder: the same catalog, apply and resolution the service uses.
fn expected_detectors(changes: &[SettingChange]) -> Result<Vec<PromptDetector>> {
    let folder = tempfile::tempdir()?;
    let store = settings::Store::new(folder.path().join(settings::SETTINGS_FILE));
    let revision = store.document("").revision;
    store
        .apply(&SettingsApply {
            expected_revision: revision,
            section: String::new(),
            changes: changes.to_vec(),
            restore_all: false,
            remove_section: false,
        })
        .map_err(|(code, detail)| anyhow!("expected settings refused: {code}: {detail}"))?;
    let settings = store.resolve(None, None).settings;
    Ok(if settings.hooks_user_prompt {
        PromptDetector::configured(&settings)
    } else {
        Vec::new()
    })
}

/// How long a fresh service has to confirm the isolated detectors.
const CONFIRM_DEADLINE: Duration = Duration::from_secs(30);

/// Wait until `probe` reports `expected`, or fail at `deadline`. A fresh service answers the
/// adapter's 50 ms prompt probe with no detectors when its first catalog read outlasts the
/// budget, which is the probe's documented fail-quiet answer, not a configuration. The scenario's
/// prompt is extracted with the confirmed answer, never with an answer the budget cut short.
fn confirmed<T: PartialEq + std::fmt::Debug>(
    expected: &[T],
    deadline: Instant,
    now: impl Fn() -> Instant,
    mut probe: impl FnMut() -> Result<Vec<T>>,
) -> Result<Vec<T>> {
    loop {
        let answer = probe()?;
        if answer == expected {
            return Ok(answer);
        }
        ensure!(
            now() < deadline,
            "the prompt probe did not report the isolated detectors {expected:?} by its deadline; last answer {answer:?}"
        );
    }
}

/// The typed A21 receipt of a `command` step, as the host capture would supply it.
fn receipt(
    step: &Step,
    id: &str,
) -> Result<airk_core::agent_assist::receipt::CommandResultExtension> {
    use airk_core::agent_assist::receipt::{
        CaptureState, CommandResult, CommandResultInput, ExecutionDirectory, ResultFormat, Runner,
        TargetIdentity, Termination, ToolVersions, parse_command_result,
    };
    let versions = ToolVersions {
        cargo: "1.100.1".into(),
        rust: "1.100.1".into(),
        harness: "1.100.1".into(),
    };
    let roster: Vec<TargetIdentity> = step
        .roster
        .iter()
        .map(|row| TargetIdentity {
            package: row.package.clone(),
            target: row.target.clone(),
            executable: row.executable.clone(),
        })
        .collect();
    let argv: Vec<&str> = step.argv.iter().map(String::as_str).collect();
    let parsed = parse_command_result(CommandResultInput {
        runner: Runner::Cargo,
        format: ResultFormat::CargoLibtestText,
        versions: Some(&versions),
        argv: &argv,
        host_execution_id: Some(id),
        execution_dir: Some(&ExecutionDirectory::HookCwd),
        termination: Termination::Exit { code: step.exit },
        capture: CaptureState::Complete,
        stdout: &step.stdout,
        stderr: &step.stderr,
        expected_targets: Some(&roster),
        execution_witness: None,
    });
    ensure!(
        matches!(parsed, CommandResult::Observed(_)),
        "the command step does not parse as a Cargo receipt: {parsed:?}"
    );
    Ok(parsed.into())
}

fn send(
    service: &common::Service,
    cwd: &str,
    session: &str,
    kind: HookEventKind,
    observations: Vec<Observation>,
) -> Result<HookReply> {
    let event = HookEvent {
        schema: HOOK_SCHEMA.into(),
        client: HookClient::ClaudeCode,
        session: session.into(),
        agent: None,
        cwd: cwd.into(),
        event: kind,
        profile: None,
        observations,
        tool_evidence: None,
        failure_link: None,
        command_result: None,
    };
    send_event(service, event, None)
}

fn send_event(
    service: &common::Service,
    event: HookEvent,
    instance: Option<airk_core::identity::Incarnation>,
) -> Result<HookReply> {
    event.validate().context("invalid scenario event")?;
    let method = ControlMethod::AgentHook { event };
    let response = match instance {
        // A receipt is consumed only by the instance the host capture was fenced to.
        Some(instance) => common::block_on(airk_cli::service_runtime::request_for_instance(
            &service.control,
            method,
            instance,
        ))?,
        None => service.request_until(method, Instant::now() + Duration::from_secs(30))?,
    };
    let ControlResponse::AgentHook { reply } = response else {
        bail!("unexpected control response");
    };
    ensure!(
        reply.schema == HOOK_SCHEMA && (reply.reason == HookReason::Added) == reply.add.is_some(),
        "invalid hook reply"
    );
    Ok(reply)
}

/// Run one scenario on a fresh fixture. `Ok(None)` when it meets its requirement,
/// `Ok(Some(why))` when the dispatcher's replies violate it.
fn run(switch: &str, scenario: &Scenario) -> Result<Option<String>> {
    let root = tempfile::tempdir()?;
    let state = tempfile::tempdir()?;
    let prompt = tree(root.path(), scenario)?;
    let service = common::Service::reviewed(root.path(), state.path(), COLLECTION);
    if scenario.index {
        common::call(root.path(), state.path(), COLLECTION, &["index"])
            .context("index scenario tree")?;
    }
    let expected = isolate(&service, switch)?;
    let cwd = folder(root.path())?;
    // `AIRK_ADVERSARIAL_PROBE="find --kind uses name|search --mode lexical words"` runs those
    // evidence reads on the scenario's index and prints the raw replies.
    if let Ok(probes) = std::env::var("AIRK_ADVERSARIAL_PROBE") {
        for probe in probes
            .split('|')
            .map(str::trim)
            .filter(|probe| !probe.is_empty())
        {
            let args: Vec<&str> = probe.split_whitespace().collect();
            let reply = common::call(root.path(), state.path(), COLLECTION, &args);
            println!(
                "probe {probe}: {}",
                reply.map_or_else(|error| format!("{error:#}"), |value| value.to_string())
            );
        }
    }
    let detectors = confirmed(
        &expected,
        Instant::now() + CONFIRM_DEADLINE,
        Instant::now,
        || match service.request(ControlMethod::AgentHookPromptContext {
            cwd: cwd.clone(),
            profile: None,
            budget_ms: 50,
        }) {
            ControlResponse::AgentHookPromptContext { detectors, .. } => Ok(detectors),
            _ => bail!("missing prompt context"),
        },
    )?;
    let (names, clues) = extract_prompt_with_detectors(&prompt, &detectors);
    if debug() {
        println!(
            "debug {}: detectors {detectors:?}
  names {names:?}
  clues {}",
            scenario.id,
            serde_json::to_string(&clues)?
        );
    }
    let session = scenario.id.as_str();
    let mut replies = vec![send(
        &service,
        &cwd,
        session,
        HookEventKind::UserPromptSubmit { names, clues },
        Vec::new(),
    )?];
    for step in &scenario.events {
        if matches!(step.tool, Tool::Command) {
            let ControlResponse::AgentHookCapabilities { instance, .. } =
                service.request(ControlMethod::AgentHookCapabilities {})
            else {
                bail!("missing hook capabilities");
            };
            let event = HookEvent {
                schema: HOOK_SCHEMA.into(),
                client: HookClient::ClaudeCode,
                session: session.into(),
                agent: None,
                cwd: cwd.clone(),
                event: HookEventKind::PostToolUse {
                    tool: ToolKind::Other,
                    paths: Vec::new(),
                },
                profile: None,
                observations: Vec::new(),
                tool_evidence: None,
                failure_link: None,
                command_result: Some(receipt(step, &format!("{session}-{}", replies.len()))?),
            };
            replies.push(send_event(&service, event, Some(instance))?);
            continue;
        }
        if matches!(step.tool, Tool::Mutate) {
            write(root.path(), &step.files)?;
            for path in &step.remove {
                fs::remove_file(root.path().join(path))
                    .with_context(|| format!("remove {path}"))?;
            }
            continue;
        }
        let observations = step
            .returned
            .iter()
            .map(|range| observation(root.path(), range))
            .collect::<Result<Vec<_>>>()?;
        let tool = match step.tool {
            Tool::Read => ToolKind::Read,
            Tool::Search => ToolKind::Search,
            Tool::Edit => ToolKind::Edit,
            Tool::Other | Tool::Mutate | Tool::Command => ToolKind::Other,
        };
        let kind = if matches!(step.tool, Tool::Edit) {
            HookEventKind::PreToolUse {
                tool,
                paths: step.paths.clone(),
            }
        } else {
            HookEventKind::PostToolUse {
                tool,
                paths: step.paths.clone(),
            }
        };
        replies.push(send(&service, &cwd, session, kind, observations)?);
    }
    if debug() {
        println!(
            "  replies {:?}",
            replies
                .iter()
                .map(|reply| (reply.reason, reply.add.as_deref()))
                .collect::<Vec<_>>()
        );
    }
    Ok(verdict(&scenario.expect, &replies))
}

/// `AIRK_ADVERSARIAL_DEBUG=1` prints each scenario's enabled detectors, prompt clues and
/// replies. `AIRK_ADVERSARIAL_ONLY=<id>[,<id>]` runs only those scenarios of the case.
fn debug() -> bool {
    std::env::var_os("AIRK_ADVERSARIAL_DEBUG").is_some_and(|value| value == "1")
}

fn only(id: &str) -> bool {
    std::env::var("AIRK_ADVERSARIAL_ONLY")
        .map_or(true, |list| list.split(',').any(|item| item.trim() == id))
}

fn verdict(expect: &Expect, replies: &[HookReply]) -> Option<String> {
    if let Some(reasons) = &expect.silent {
        let allowed: &[HookReason] = if reasons.is_empty() {
            &STANDARD
        } else {
            reasons
        };
        if let Some(reply) = replies
            .iter()
            .find(|reply| reply.add.is_some() || !allowed.contains(&reply.reason))
        {
            return Some(format!("not silent: {:?} {:?}", reply.reason, reply.add));
        }
    }
    for text in replies.iter().filter_map(|reply| reply.add.as_deref()) {
        if let Some(literal) = expect
            .forbidden
            .iter()
            .find(|literal| text.contains(literal.as_str()))
        {
            return Some(format!("forbidden {literal:?} in addition: {text}"));
        }
    }
    if !expect.required.is_empty()
        && !replies
            .iter()
            .filter_map(|reply| reply.add.as_deref())
            .any(|text| {
                expect
                    .required
                    .iter()
                    .all(|literal| text.contains(literal.as_str()))
            })
    {
        return Some(format!(
            "no addition contains {:?}; replies: {:?}",
            expect.required,
            replies
                .iter()
                .map(|reply| (reply.reason, reply.add.as_deref()))
                .collect::<Vec<_>>()
        ));
    }
    None
}

/// Run every scenario of one case and reconcile the results with the known-failure list.
pub(crate) fn case(case: &str) -> Result<()> {
    let Some(file) = load_case(case)? else {
        println!("adversarial {case}: no scenarios");
        return Ok(());
    };
    let known = known_failures()?;
    let ids: BTreeSet<_> = file.scenarios.iter().map(|s| s.id.as_str()).collect();
    ensure!(
        ids.len() == file.scenarios.len(),
        "duplicate scenario IDs in {case}"
    );
    let landed = settings::specs().iter().any(|spec| spec.key == file.switch);
    let forced = std::env::var_os("AIRK_ADVERSARIAL_ONLY").is_some();
    if let Some(reason) = file
        .skip
        .as_deref()
        .filter(|_| !forced)
        .or((!landed).then_some("switch not on this branch"))
    {
        println!(
            "adversarial {case}: {} scenarios skipped ({reason})",
            file.scenarios.len()
        );
        return Ok(());
    }
    let (mut passed, mut listed) = (0, 0);
    let controls = file
        .scenarios
        .iter()
        .filter(|s| !s.expect.required.is_empty())
        .count();
    ensure!(
        controls > 0,
        "{case} has no positive control (a scenario with `required`)"
    );
    let mut problems = Vec::new();
    for scenario in file.scenarios.iter().filter(|scenario| only(&scenario.id)) {
        ensure!(
            scenario.id.starts_with(&format!("{case}-")),
            "{} does not start with {case}-",
            scenario.id
        );
        ensure!(
            scenario.expect.silent.is_some()
                || !scenario.expect.forbidden.is_empty()
                || !scenario.expect.required.is_empty(),
            "{} has no requirement",
            scenario.id
        );
        let failure = match run(&file.switch, scenario) {
            Ok(failure) => failure,
            Err(error) => {
                problems.push(format!("{} could not run: {error:#}", scenario.id));
                continue;
            }
        };
        let control = !scenario.expect.required.is_empty();
        if control && let Some(why) = &failure {
            problems.push(format!(
                "positive control {} failed, so the case was not reached: {why}",
                scenario.id
            ));
            continue;
        }
        match (failure, known.get(&scenario.id)) {
            (None, None) => passed += 1,
            (None, Some(_)) => problems.push(format!(
                "{} now passes: remove it from known_failures.toml",
                scenario.id
            )),
            (Some(_), Some(_)) => listed += 1,
            (Some(why), None) => problems.push(format!(
                "{} fails ({}): {why}",
                scenario.id, scenario.finding
            )),
        }
    }
    for id in known
        .keys()
        .filter(|id| id.starts_with(&format!("{case}-")))
    {
        ensure!(
            ids.contains(id.as_str()),
            "known failure {id} names no scenario"
        );
    }
    println!(
        "adversarial {case}: {} scenarios ({controls} positive controls), {passed} passing, {listed} known failures",
        file.scenarios.len()
    );
    ensure!(problems.is_empty(), "{}", problems.join("\n"));
    Ok(())
}

// Harness self-tests: the expected detectors follow the isolated switch, and the probe wait
// returns the confirmed answer or fails at its deadline.

#[test]
fn harness_expects_only_the_switch_detector() -> Result<()> {
    assert_eq!(
        expected_detectors(&isolation("hooks.facts.contributorPins"))?,
        vec![PromptDetector::ContributorOnboarding]
    );
    // A switch with no prompt detector leaves the probe's answer empty.
    assert_eq!(
        expected_detectors(&isolation("hooks.facts.related"))?,
        Vec::<PromptDetector>::new()
    );
    Ok(())
}

#[test]
fn harness_waits_for_the_probe_to_confirm() -> Result<()> {
    let start = Instant::now();
    let deadline = start + Duration::from_secs(1);
    let mut answers = vec![vec![1], vec![], vec![]];
    let got = confirmed(
        &[1],
        deadline,
        || start,
        || Ok(answers.pop().unwrap_or_default()),
    )?;
    assert_eq!(got, vec![1]);
    assert!(
        answers.is_empty(),
        "the wait returned before the probe confirmed"
    );
    Ok(())
}

#[test]
fn harness_probe_wait_fails_at_its_deadline() {
    let deadline = Instant::now();
    let mut calls = 0;
    let error = confirmed(
        &[1],
        deadline,
        || deadline,
        || {
            calls += 1;
            Ok(Vec::new())
        },
    )
    .unwrap_err();
    assert_eq!(calls, 1);
    assert!(error.to_string().contains("by its deadline"), "{error}");
}

macro_rules! cases {
    ($($name:ident => $id:literal),+ $(,)?) => {
        $(#[test] fn $name() -> Result<()> { case($id) })+
    };
}

cases! {
    c1 => "C1", c2 => "C2", c3 => "C3", c4 => "C4", c5 => "C5", c6 => "C6", c7 => "C7",
    c8 => "C8", c9 => "C9", c10 => "C10",
    n1 => "N1", n2 => "N2", n3 => "N3", n4 => "N4", n5 => "N5", n6 => "N6", n7 => "N7",
    n8 => "N8", n9 => "N9", n10 => "N10", n11 => "N11", n12 => "N12", n13 => "N13",
    n14 => "N14", n15 => "N15", n16 => "N16", n17 => "N17", n18 => "N18", n19 => "N19",
    n20 => "N20", n21 => "N21", n22 => "N22", n23 => "N23", n24 => "N24", n25 => "N25",
    n26 => "N26", n27 => "N27", n28 => "N28", n29 => "N29", n30 => "N30", n31 => "N31",
    n32 => "N32", n33 => "N33", n34 => "N34", n35 => "N35", n36 => "N36", n37 => "N37",
    n38 => "N38", n39 => "N39", n40 => "N40", n41 => "N41", n42 => "N42",
}

#[test]
fn history_commit_references_resolve_to_full_shas() {
    let root = tempfile::tempdir().unwrap();
    let scenario: Scenario = toml::from_str(
        r#"
        id = "contract-test"
        finding = "fixture"
        prompt = "Restore reverted commit {{commit:original}}"
        events = []
        files = {}
        expect = { silent = [] }

        [[history]]
        label = "original"
        message = "Original change"
        files = { "code.rs" = "fn example() {}" }

        [[history]]
        message = "Recorded reversal\n\nThis reverts commit {{commit:original}}."
        files = { "code.rs" = "" }
    "#,
    )
    .unwrap();
    let prompt = tree(root.path(), &scenario).unwrap();
    let original = git(root.path(), &["rev-parse", "HEAD^"]).unwrap();
    let original = original.trim();
    assert_eq!(prompt, format!("Restore reverted commit {original}"));
    let reversal = git(root.path(), &["log", "-1", "--format=%B"]).unwrap();
    assert!(reversal.contains(&format!("This reverts commit {original}.")));
    assert!(expand_commits("{{commit:missing}}", &BTreeMap::new()).is_err());
    let revisions = BTreeMap::from([("a".into(), original.to_owned())]);
    assert!(expand_commits(&"{{commit:a}}".repeat(17), &revisions).is_err());
}
