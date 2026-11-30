// SPDX-License-Identifier: Apache-2.0
use super::fixture::{self, Tree};
use super::format::{
    self, Case, CaseBook, EXPECTATION_SCHEMA, Expectation, ExpectationBook, Outcome, ids,
};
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
    fs::{File, metadata},
    io::Read,
    path::{Path, PathBuf},
    sync::Arc,
    time::{Duration, Instant},
};

const COLLECTION: &str = "default";
const MAX_EXPECTATION_BYTES: u64 = 1024 * 1024;

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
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
}

enum Expectations {
    Public,
    External(ExpectationBook),
}

impl Expectations {
    fn load(book: &CaseBook, path: Option<&Path>) -> Result<Self> {
        let Some(path) = path else {
            return Ok(Self::Public);
        };
        let path = path
            .canonicalize()
            .map_err(|_| anyhow::anyhow!("could not read the expectation file"))?;
        let checkout = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../..")
            .canonicalize()?;
        ensure!(
            !path.starts_with(checkout),
            "expectation file must be outside the checkout"
        );
        let info =
            metadata(&path).map_err(|_| anyhow::anyhow!("could not read the expectation file"))?;
        ensure!(info.is_file(), "expectations must be a regular file");
        let file =
            File::open(path).map_err(|_| anyhow::anyhow!("could not read the expectation file"))?;
        ensure!(
            file.metadata().is_ok_and(|metadata| metadata.is_file()),
            "expectations must be a regular file"
        );
        let mut bytes = Vec::new();
        file.take(MAX_EXPECTATION_BYTES + 1)
            .read_to_end(&mut bytes)
            .map_err(|_| anyhow::anyhow!("could not read the expectation file"))?;
        ensure!(
            bytes.len() as u64 <= MAX_EXPECTATION_BYTES,
            "expectation file exceeds the size limit"
        );
        let external: ExpectationBook = serde_json::from_slice(&bytes)
            .map_err(|_| anyhow::anyhow!("invalid expectation file"))?;
        ensure!(
            external.schema == EXPECTATION_SCHEMA,
            "unsupported expectation schema"
        );
        for (key, expectation) in &external.expectations {
            let case = book.cases.iter().find(|case| case.key() == *key);
            ensure!(
                case.is_some_and(|case| expectation.validate(case).is_ok()),
                "invalid external case expectation"
            );
        }
        Ok(Self::External(external))
    }

    fn get<'a>(&'a self, case: &'a Case) -> Option<&'a Expectation> {
        match self {
            Self::Public => case.expectation.as_ref(),
            Self::External(book) => book.expectations.get(&case.key()),
        }
    }
}

fn selected<'a>(
    roster: &BTreeMap<String, Vec<&'a Case>>,
    selector: Option<&str>,
) -> Result<Vec<(String, Vec<&'a Case>)>> {
    let selectors: Vec<_> =
        selector.map_or_else(Vec::new, |text| text.split(',').map(str::trim).collect());
    let matches = |selector: &str, id: &str, case: &Case| {
        selector == id || selector == format!("{id}.{}", case.subset) || selector == case.key()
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
    let book: CaseBook =
        toml::from_str(include_str!("cases.toml")).context("invalid Bearing case book")?;
    book.validate()?;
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
    let expectation_path = env::var_os("AIRK_BEARING_EXPECTATIONS").map(PathBuf::from);
    let expectations = Expectations::load(&book, expectation_path.as_deref())?;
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
        for case in cases {
            let key = case.key();
            let expectation = expectations.get(case);
            let status = if case.open
                || case
                    .requires_setting
                    .as_deref()
                    .is_some_and(|key| !supports(key))
            {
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
            row = row.max(status);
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
    ensure!(failing == 0, "{failing} Bearing replay IDs failed");
    Ok(())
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
        Ok(Some(fixture)) => match fixture.run(case, expectation) {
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

    fn run(&self, case: &Case, expectation: &Expectation) -> Result<Option<()>> {
        let key = case.key();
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
                    let (names, clues) = extract_prompt(&case.purpose);
                    HookEventKind::UserPromptSubmit { names, clues }
                }
                event => event.clone(),
            };
            let event = HookEvent {
                schema: HOOK_SCHEMA.into(),
                client: case.client,
                session: key.clone(),
                agent: None,
                cwd: self.cwd.clone(),
                event,
                observations,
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
    let directory = tempfile::tempdir()?;
    let path = directory.path().join("missing-expectations.json");
    let Err(error) = Expectations::load(&book, Some(&path)) else {
        anyhow::bail!("accepted a missing expectation file");
    };
    assert_eq!(error.to_string(), "could not read the expectation file");
    assert!(matches!(
        Expectations::load(&book, None)?,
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
