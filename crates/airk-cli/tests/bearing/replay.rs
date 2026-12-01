// SPDX-License-Identifier: Apache-2.0
mod graded;

use super::fixture::{self, Tree};
use super::format::{
    self, Case, CaseBook, EXPECTATION_SCHEMA, Expectation, ExpectationBook, Outcome, ids,
};
use super::heldout::{self, CASES_ENV, EXPECTATIONS_ENV};
use crate::common;
use airk_core::{
    agent_assist::{
        hook::{HOOK_SCHEMA, HookEvent, HookEventKind, HookReason, HookReply, extract_prompt},
        settings,
    },
    service::{ControlMethod, ControlResponse},
};
use anyhow::{Context, Result, ensure};
use std::{
    collections::BTreeMap,
    env,
    io::{self, Read, Write},
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::Arc,
    time::{Duration, Instant},
};

const COLLECTION: &str = "default";
const PRIVATE_REPLAY: &str = "AIRK_BEARING_INTERNAL_PRIVATE_REPLAY";
const MAX_PRIVATE_REQUEST_BYTES: usize = 16 * 1024 * 1024;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Status {
    Pass,
    Open,
    Unavailable,
    Fail,
}

impl Status {
    fn name(self) -> &'static str {
        match self {
            Self::Pass => "pass",
            Self::Open => "open",
            Self::Unavailable => "unavailable",
            Self::Fail => "fail",
        }
    }

    fn private_exit(self) -> i32 {
        match self {
            Self::Pass => 21,
            Self::Open => 22,
            Self::Unavailable => 23,
            Self::Fail => 24,
        }
    }

    fn from_private_exit(code: Option<i32>) -> Self {
        match code {
            Some(21) => Self::Pass,
            Some(22) => Self::Open,
            Some(23) => Self::Unavailable,
            _ => Self::Fail,
        }
    }
}

enum Expectations {
    Public,
    External(BTreeMap<String, Expectation>),
}

impl Expectations {
    fn load(book: &CaseBook, paths: &[PathBuf], checkout: &Path) -> Result<Self> {
        if paths.is_empty() {
            return Ok(Self::Public);
        }
        let mut expectations = BTreeMap::new();
        let keys: BTreeMap<_, _> = book
            .cases
            .iter()
            .flat_map(|case| {
                std::iter::once((case.key(), case))
                    .chain(case.held_out_key.iter().map(move |key| (key.clone(), case)))
            })
            .collect();
        for bytes in heldout::read_batch(paths, checkout, "expectation file") {
            let external: ExpectationBook = serde_json::from_slice(&bytes?)
                .map_err(|_| anyhow::anyhow!("invalid expectation file"))?;
            ensure!(
                external.schema == EXPECTATION_SCHEMA,
                "unsupported expectation schema"
            );
            for (key, expectation) in external.expectations {
                let case = keys
                    .get(&key)
                    .context("invalid external case expectation")?;
                ensure!(
                    expectation.validate(case).is_ok(),
                    "invalid external case expectation"
                );
                ensure!(
                    expectations.insert(case.key(), expectation).is_none(),
                    "duplicate external case expectation"
                );
            }
        }
        Ok(Self::External(expectations))
    }

    fn get<'a>(&'a self, case: &'a Case) -> Option<&'a Expectation> {
        match self {
            Self::Public => case.expectation.as_ref(),
            Self::External(expectations) => expectations.get(&case.key()),
        }
    }
}

fn matches_key(case: &Case, key: &str) -> bool {
    case.held_out_key.as_deref() == Some(key) || case.key() == key
}

fn selected<'a>(
    roster: &BTreeMap<String, Vec<&'a Case>>,
    selector: Option<&str>,
) -> Result<Vec<(String, Vec<&'a Case>)>> {
    let selectors: Vec<_> =
        selector.map_or_else(Vec::new, |text| text.split(',').map(str::trim).collect());
    let matches = |selector: &str, id: &str, case: &Case| {
        selector == id || selector == format!("{id}.{}", case.subset) || matches_key(case, selector)
    };
    let mut selected = Vec::new();
    for id in ids() {
        let cases = &roster[&id];
        let matching = cases
            .iter()
            .filter(|case| {
                selectors.is_empty()
                    || selectors
                        .iter()
                        .any(|selector| matches(selector, &id, case))
            })
            .copied()
            .collect::<Vec<_>>();
        if selectors.is_empty() || selectors.contains(&id.as_str()) || !matching.is_empty() {
            selected.push((id, matching));
        }
    }
    println!(
        "Bearing replay selected {} IDs and {} scenarios",
        selected.len(),
        selected.iter().map(|(_, cases)| cases.len()).sum::<usize>()
    );
    ensure!(!selected.is_empty(), "zero Bearing cases selected");
    ensure!(
        selectors
            .iter()
            .all(|selector| roster.iter().any(|(id, cases)| {
                *selector == id || cases.iter().any(|case| matches(selector, id, case))
            })),
        "unknown Bearing replay selector"
    );
    Ok(selected)
}

pub(crate) fn run() -> Result<()> {
    if env::var_os(PRIVATE_REPLAY).as_deref() == Some(std::ffi::OsStr::new("1")) {
        let result = private_child();
        std::process::exit(result.private_exit());
    }
    run_in(&checkout())
}

fn run_in(checkout: &Path) -> Result<()> {
    let mut book = public_book()?;
    let held_out_paths = heldout::input_paths(CASES_ENV)?;
    heldout::merge(&mut book, &held_out_paths, checkout)?;
    let mut roster: BTreeMap<_, Vec<_>> = ids().map(|id| (id, Vec::new())).collect();
    for case in &book.cases {
        roster
            .get_mut(&case.id)
            .context("unregistered Bearing case")?
            .push(case);
    }
    let selector = env::var_os("AIRK_BEARING_SELECT")
        .map(|value| {
            value
                .into_string()
                .map_err(|_| anyhow::anyhow!("invalid Bearing replay selector"))
        })
        .transpose()?;
    let selected = selected(&roster, selector.as_deref())?;
    let expectation_paths = heldout::input_paths(EXPECTATIONS_ENV)?;
    let expectations = Expectations::load(&book, &expectation_paths, checkout)?;
    let external_grading = matches!(expectations, Expectations::External(_));
    let grading = env::var_os(graded::GRADE_ENV).as_deref() == Some(std::ffi::OsStr::new("1"));
    ensure!(
        !grading || external_grading,
        "graded replay requires external expectations"
    );
    let mut report = grading.then(Vec::new);
    let repository_root = env::var_os("AIRK_BEARING_REPOSITORIES").map(PathBuf::from);
    let mut fixtures = BTreeMap::new();
    let mut failing = 0;
    let mut counts = BTreeMap::<Status, usize>::new();

    for (id, cases) in selected {
        let mut row = if cases.is_empty() {
            Status::Open
        } else {
            Status::Pass
        };
        let mut grade_row = grading.then(|| graded::CaseGrade::new(&id));
        for case in cases {
            let key = case.key();
            let expectation = expectations.get(case);
            let switch = grading
                .then(|| graded::scenario_switch(case, &roster[&id]))
                .flatten();
            let pending = if grading {
                switch.is_none() || (case.open && expectation.is_none())
            } else {
                case.open
                    || case
                        .requires_setting
                        .as_deref()
                        .is_some_and(|key| !supports(key))
            };
            let status = if case.held_out_key.is_some() || external_grading {
                let status = if pending {
                    Status::Open
                } else if let Some(expectation) =
                    expectation.filter(|_| cfg!(feature = "local-inference"))
                {
                    let session = case.held_out_key.as_deref().unwrap_or(&key);
                    private_replay(
                        case,
                        &book.sources[&case.source],
                        expectation,
                        session,
                        switch,
                    )
                } else {
                    Status::Unavailable
                };
                println!("{}", private_report(case, status));
                status
            } else if pending {
                println!("{key} open (resolver pending)");
                Status::Open
            } else if expectation.is_some() && !cfg!(feature = "local-inference") {
                println!("{key} unavailable (reviewed fixture requires embedded inference)");
                Status::Unavailable
            } else if let Some(expectation) = expectation {
                let source = &book.sources[&case.source];
                let open = || Fixture::open(source, repository_root.as_deref());
                if matches!(source, format::Source::ExternalHistory { .. }) {
                    fixture_status(&open(), case, expectation)
                } else {
                    let result = fixtures.entry(case.source.as_str()).or_insert_with(open);
                    fixture_status(result, case, expectation)
                }
            } else {
                println!("{key} unavailable (expectation missing)");
                Status::Unavailable
            };
            if let Some(grade_row) = &mut grade_row {
                grade_row.record(status, &key, case.held_out_key.as_deref());
            }
            row = row.max(status);
        }
        if let (Some(report), Some(grade_row)) = (&mut report, grade_row) {
            report.push(grade_row.finish(row));
        }
        failing += usize::from(row == Status::Fail);
        *counts.entry(row).or_default() += 1;
        println!("{id} {}", row.name());
    }

    for status in [
        Status::Pass,
        Status::Fail,
        Status::Open,
        Status::Unavailable,
    ] {
        println!(
            "{} IDs {}",
            counts.get(&status).copied().unwrap_or_default(),
            status.name()
        );
    }
    if let Some(rows) = report {
        graded::report(&rows)?;
    }
    ensure!(failing == 0, "{failing} Bearing replay IDs failed");
    Ok(())
}

fn checkout() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn public_book() -> Result<CaseBook> {
    let book: CaseBook =
        toml::from_str(include_str!("cases.toml")).context("invalid Bearing case book")?;
    book.validate()?;
    Ok(book)
}

fn private_report(case: &Case, status: Status) -> String {
    let key = case.held_out_key.clone().unwrap_or_else(|| case.key());
    format!("{} {key} {}", case.id, status.name())
}

fn replay_command() -> io::Result<Command> {
    let mut command = Command::new(env::current_exe()?);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(0x08000000); // CREATE_NO_WINDOW
    }
    Ok(command)
}

fn private_replay(
    case: &Case,
    source: &format::Source,
    expectation: &Expectation,
    session: &str,
    switch: Option<&str>,
) -> Status {
    let Ok(input) = serde_json::to_vec(&(case, source, expectation, session, switch)) else {
        return Status::Fail;
    };
    if input.len() > MAX_PRIVATE_REQUEST_BYTES {
        return Status::Fail;
    }
    let Ok(mut command) = replay_command() else {
        return Status::Fail;
    };
    command
        .args([
            "--exact",
            "bearing_replay",
            "--nocapture",
            "--test-threads=1",
        ])
        .env(PRIVATE_REPLAY, "1")
        .env_remove(CASES_ENV)
        .env_remove(EXPECTATIONS_ENV)
        .env_remove("AIRK_BEARING_SELECT");
    supervise_private(command, &input)
}

fn supervise_private(mut command: Command, input: &[u8]) -> Status {
    // Fixture startup and transport helpers can print panic payloads or runtime
    // diagnostics directly. Isolate both streams so they cannot reach the report.
    let Ok(mut child) = command
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
    else {
        return Status::Fail;
    };
    let sent = child
        .stdin
        .take()
        .is_some_and(|mut pipe| pipe.write_all(input).is_ok());
    let code = child.wait().ok().and_then(|status| status.code());
    if sent {
        Status::from_private_exit(code)
    } else {
        Status::Fail
    }
}

fn private_child() -> Status {
    let mut input = Vec::new();
    if io::stdin()
        .take((MAX_PRIVATE_REQUEST_BYTES + 1) as u64)
        .read_to_end(&mut input)
        .is_err()
        || input.len() > MAX_PRIVATE_REQUEST_BYTES
    {
        return Status::Fail;
    }

    let Ok((case, source, expectation, session, switch)) =
        serde_json::from_slice::<(Case, format::Source, Expectation, String, Option<String>)>(
            &input,
        )
    else {
        return Status::Fail;
    };
    let repositories = env::var_os("AIRK_BEARING_REPOSITORIES").map(PathBuf::from);
    match Fixture::open(&source, repositories.as_deref()) {
        Ok(Some(fixture)) => {
            if let Some(key) = &switch
                && graded::configure(&fixture.service, key).is_err()
            {
                return Status::Fail;
            }
            match fixture.run(&case, &expectation, &session, switch.is_some()) {
                Ok(Some(())) => Status::Pass,
                Ok(None) => Status::Unavailable,
                Err(_) => Status::Fail,
            }
        }
        Ok(None) => Status::Unavailable,
        Err(_) => Status::Fail,
    }
}

fn supports(key: &str) -> bool {
    // A14's compiled settings catalog gives pending cases a feature check before
    // provisioning an external fixture or consulting a label.
    settings::specs().iter().any(|entry| entry.key == key)
}

fn fixture_status(
    result: &Result<Option<Fixture>>,
    case: &Case,
    expectation: &Expectation,
) -> Status {
    let key = case.key();
    match result {
        Ok(Some(fixture)) => match fixture.run(case, expectation, &key, false) {
            Ok(Some(())) => {
                println!("{key} pass");
                Status::Pass
            }
            Ok(None) => {
                println!("{key} unavailable (observed input missing)");
                Status::Unavailable
            }
            Err(error) => report_failure(&key, expectation, &error),
        },
        Ok(None) => {
            println!("{key} unavailable (fixture source missing)");
            Status::Unavailable
        }
        Err(error) => report_failure(&key, expectation, error),
    }
}

fn report_failure(key: &str, expectation: &Expectation, error: &anyhow::Error) -> Status {
    let regression = if expectation.previously_passing {
        " (regression)"
    } else {
        ""
    };
    println!("{key} fail{regression} ({error})");
    Status::Fail
}

struct Fixture {
    // Drop the service before its fixture directories.
    service: Arc<common::Service>,
    _root: tempfile::TempDir,
    _state: tempfile::TempDir,
    tree: Tree,
    cwd: String,
}

impl Fixture {
    fn open(source: &format::Source, repositories: Option<&Path>) -> Result<Option<Self>> {
        let root = fixture::directory()?;
        let Some(tree) = Tree::load(source, repositories, root.path())? else {
            return Ok(None);
        };
        let state = fixture::directory()?;
        tree.write(root.path())?;
        let service = std::panic::catch_unwind(|| {
            common::Service::reviewed(root.path(), state.path(), COLLECTION)
        })
        .map_err(|_| anyhow::anyhow!("replay fixture startup failed"))?;
        common::call(root.path(), state.path(), COLLECTION, &["index"])
            .context("index replay fixture")?;
        let cwd = service
            .project
            .root
            .strip_prefix(r"\\?\")
            .unwrap_or(&service.project.root)
            .into();
        Ok(Some(Self {
            service,
            _root: root,
            _state: state,
            tree,
            cwd,
        }))
    }

    fn run(
        &self,
        case: &Case,
        expectation: &Expectation,
        session: &str,
        grading: bool,
    ) -> Result<Option<()>> {
        let mut events = Vec::with_capacity(case.events.len());
        for step in &case.events {
            let Some(observations) = step
                .observations
                .iter()
                .map(|range| self.tree.observation(range))
                .collect::<Option<Vec<_>>>()
            else {
                return Ok(None);
            };
            let event = match &step.event {
                HookEventKind::UserPromptSubmit { names, clues }
                    if names.is_empty() && clues.is_empty() =>
                {
                    if grading {
                        graded::prompt(&self.service, &self.cwd, &case.purpose)?
                    } else {
                        let (names, clues) = extract_prompt(&case.purpose);
                        HookEventKind::UserPromptSubmit { names, clues }
                    }
                }
                event => event.clone(),
            };
            let event = HookEvent {
                schema: HOOK_SCHEMA.into(),
                client: case.client,
                session: session.into(),
                agent: None,
                cwd: self.cwd.clone(),
                event,
                observations,
                tool_evidence: None,
                failure_link: None,
                command_result: None,
                profile: None,
            };
            event
                .validate()
                .with_context(|| format!("invalid event {}", step.name))?;
            events.push(event);
        }

        let mut replies = Vec::with_capacity(events.len());
        for (step, event) in case.events.iter().zip(events) {
            let response = self
                .service
                .request_until(
                    ControlMethod::AgentHook { event },
                    Instant::now() + Duration::from_secs(15),
                )
                .with_context(|| format!("hook transport failed at {}", step.name))?;
            let ControlResponse::AgentHook { reply } = response else {
                anyhow::bail!("unexpected control response at {}", step.name);
            };
            ensure!(
                reply.schema == HOOK_SCHEMA
                    && reply.reason != HookReason::Failed
                    && (reply.reason == HookReason::Added) == reply.add.is_some(),
                "invalid or failed hook reply at {}",
                step.name
            );
            replies.push(reply);
        }

        grade(case, expectation, &replies)?;
        Ok(Some(()))
    }
}

fn grade(case: &Case, expectation: &Expectation, replies: &[HookReply]) -> Result<()> {
    for (name, rule) in &expectation.prerequisite {
        let index = case.event_index(name).context("invalid prerequisite")?;
        // The name may come from a sealed label, so keep it out of diagnostics.
        ensure!(
            meets(rule, &replies[index..=index]),
            "prerequisite did not match"
        );
    }
    let window = case.window()?;
    if meets(&expectation.result, &replies[window.clone()]) {
        return Ok(());
    }
    if !matches!(expectation.result, Outcome::Silent { .. })
        && meets(&expectation.result, &replies[window.end..])
    {
        anyhow::bail!("matching addition arrived at or after the deadline");
    }
    anyhow::bail!("reply did not match within the delivery window")
}

#[test]
fn a_named_missing_expectation_file_fails_the_run() -> Result<()> {
    let book: CaseBook = toml::from_str(include_str!("cases.toml"))?;
    let directory = fixture::directory()?;
    let path = directory.path().join("missing-expectations.json");
    let Err(error) = Expectations::load(&book, &[path], &checkout()) else {
        anyhow::bail!("accepted a missing expectation file");
    };
    assert_eq!(error.to_string(), "could not read the expectation file");
    assert!(matches!(
        Expectations::load(&book, &[], &checkout())?,
        Expectations::Public
    ));
    Ok(())
}

#[test]
fn a_conditional_addition_must_qualify_the_fact_before_the_deadline() -> Result<()> {
    let book: CaseBook = toml::from_str(include_str!("cases.toml"))?;
    let case = book
        .cases
        .iter()
        .find(|case| case.variant == "first-edit")
        .unwrap();
    let expectation = Expectation {
        previously_passing: false,
        prerequisite: BTreeMap::new(),
        result: Outcome::Conditional {
            facts: vec!["source owner".into()],
            qualification: "if the override applies".into(),
            forbidden: Vec::new(),
        },
    };
    let mut replies = vec![HookReply::nothing(HookReason::Observed); case.events.len()];
    let window = case.window()?;
    replies[window.start] = HookReply::added("Use the source owner".into());
    replies[window.end] = HookReply::added("Use the source owner if the override applies".into());
    assert!(grade(case, &expectation, &replies).is_err());
    replies.swap(window.start, window.end);
    grade(case, &expectation, &replies)
}

fn meets(rule: &Outcome, replies: &[HookReply]) -> bool {
    let (facts, qualification, forbidden) = match rule {
        Outcome::Cites { facts, forbidden } => (facts, None, forbidden),
        Outcome::Conditional {
            facts,
            qualification,
            forbidden,
        } => (facts, Some(qualification), forbidden),
        Outcome::Silent { reasons } => {
            return replies
                .iter()
                .all(|reply| reply.add.is_none() && reasons.contains(&reply.reason));
        }
    };
    let additions = || replies.iter().filter_map(|reply| reply.add.as_deref());
    additions().all(|text| forbidden.iter().all(|fact| !text.contains(fact)))
        && additions().any(|text| {
            facts.iter().all(|fact| text.contains(fact))
                && qualification.is_none_or(|condition| text.contains(condition))
        })
}

#[cfg(all(test, not(feature = "local-inference")))]
mod tests;
