// SPDX-License-Identifier: Apache-2.0
use airk_core::agent_assist::hook::{
    HookClient, HookEventKind, HookReason, MAX_EVENT_PATHS, MAX_OBSERVED_LINES, ToolKind,
};
use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

pub(super) const CASE_SCHEMA: &str = "airk.bearing.replay-cases/1";
pub(super) const EXPECTATION_SCHEMA: &str = "airk.bearing.replay-expectations/1";

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct CaseBook {
    pub schema: String,
    pub sources: BTreeMap<String, Source>,
    pub cases: Vec<Case>,
}

#[derive(Deserialize, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub(super) enum Source {
    Synthetic {
        fixture: Synthetic,
    },
    External {
        repository: Repository,
        commit: String,
        files: Vec<String>,
        /// Public composed inputs written beside the pinned blobs, keyed by fixture path.
        #[serde(default)]
        composed: BTreeMap<String, String>,
    },
    ExternalHistory {
        repository: Repository,
        commit: String,
        files: Vec<String>,
        history: History,
    },
}

const MAX_COMPOSED_FILES: usize = 8;
const MAX_COMPOSED_BYTES: usize = 64 * 1024;
const MAX_HISTORY_COMMITS: usize = 1_024;
const MAX_HISTORY_OBJECTS: usize = 16_384;
const MAX_HISTORY_BYTES: usize = 256 * 1024 * 1024;

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct History {
    pub depth: usize,
    #[serde(default)]
    pub refs: BTreeMap<String, String>,
    #[serde(default)]
    pub tags: BTreeMap<String, String>,
    #[serde(default = "history_objects")]
    pub max_objects: usize,
    #[serde(default = "history_bytes")]
    pub max_bytes: usize,
}

fn history_objects() -> usize {
    MAX_HISTORY_OBJECTS
}

fn history_bytes() -> usize {
    MAX_HISTORY_BYTES
}

impl History {
    pub fn validate(&self) -> Result<()> {
        ensure!(
            (1..=MAX_HISTORY_COMMITS).contains(&self.depth)
                && (1..=MAX_HISTORY_OBJECTS).contains(&self.max_objects)
                && (1..=MAX_HISTORY_BYTES).contains(&self.max_bytes),
            "history limits must be positive and within the runner caps"
        );
        ensure!(
            (1..=16).contains(&(self.refs.len() + self.tags.len())),
            "history must declare 1–16 branch or tag pins"
        );
        for (namespace, pins) in [("heads", &self.refs), ("tags", &self.tags)] {
            let mut names = BTreeSet::new();
            for (name, commit) in pins {
                ensure!(
                    name.len() <= 128
                        && fixture_path(name)
                        && !name.contains("..")
                        && name.split('/').all(|part| {
                            !part.starts_with(['.', '-'])
                                && !part.to_ascii_lowercase().ends_with(".lock")
                        }),
                    "invalid history ref refs/{namespace}/{name}"
                );
                ensure!(
                    names.insert(name.to_ascii_lowercase()) && sha1(commit),
                    "expected a distinct history ref with a full SHA-1 pin: refs/{namespace}/{name}"
                );
            }
        }
        Ok(())
    }
}

pub(super) fn sha1(id: &str) -> bool {
    id.len() == 40 && object_id(id)
}

fn object_id(id: &str) -> bool {
    id.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum Synthetic {
    CoverRanking,
}

#[derive(Clone, Copy, Deserialize, Serialize)]
pub(super) enum Repository {
    #[serde(rename = "munarium")]
    Munarium,
    #[serde(rename = "askthefiles")]
    AskTheFiles,
    ServiceWire,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Case {
    #[serde(skip)]
    pub held_out_key: Option<String>,
    pub id: String,
    pub subset: String,
    pub variant: String,
    pub role: Role,
    pub purpose: String,
    pub source: String,
    pub client: HookClient,
    pub events: Vec<Step>,
    pub grade_from: String,
    pub deadline: String,
    pub grading_rule: String,
    #[serde(default)]
    pub open: bool,
    pub requires_setting: Option<String>,
    pub expectation: Option<Expectation>,
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum Role {
    Positive,
    MisleadingControl,
    SilenceControl,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Step {
    pub name: String,
    pub event: HookEventKind,
    #[serde(default)]
    pub observations: Vec<ObservedRange>,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct ObservedRange {
    pub path: String,
    pub first_line: u32,
    pub last_line: u32,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct ExpectationBook {
    pub schema: String,
    pub expectations: BTreeMap<String, Expectation>,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Expectation {
    #[serde(default)]
    pub previously_passing: bool,
    #[serde(default)]
    pub prerequisite: BTreeMap<String, Outcome>,
    pub result: Outcome,
}

#[derive(Deserialize, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub(super) enum Outcome {
    Cites {
        facts: Vec<String>,
        #[serde(default)]
        forbidden: Vec<String>,
    },
    Conditional {
        facts: Vec<String>,
        qualification: String,
        #[serde(default)]
        forbidden: Vec<String>,
    },
    Silent {
        reasons: Vec<HookReason>,
    },
}

pub(super) fn ids() -> impl Iterator<Item = String> {
    (1..=10)
        .map(|i| format!("C{i}"))
        .chain((1..=42).map(|i| format!("N{i}")))
}

fn identifier(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 64
        && value.bytes().all(|byte| {
            byte.is_ascii_lowercase() || byte.is_ascii_digit() || matches!(byte, b'-' | b'_')
        })
}

pub(super) fn fixture_path(path: &str) -> bool {
    path.len() <= 512
        && path.split('/').all(|part| {
            let stem = part
                .split('.')
                .next()
                .unwrap_or_default()
                .to_ascii_uppercase();
            !part.is_empty()
                && !part.ends_with('.')
                && !part.eq_ignore_ascii_case(".git")
                && !matches!(stem.as_str(), "CON" | "PRN" | "AUX" | "NUL")
                && !(stem.len() == 4
                    && (stem.starts_with("COM") || stem.starts_with("LPT"))
                    && stem.as_bytes()[3].is_ascii_digit())
                && part
                    .bytes()
                    .all(|byte| byte.is_ascii_alphanumeric() || b"._-".contains(&byte))
        })
}

impl CaseBook {
    pub fn validate(&self) -> Result<()> {
        ensure!(self.schema == CASE_SCHEMA, "unsupported case schema");
        for source in self.sources.values() {
            let files = match source {
                Source::Synthetic { .. } => continue,
                Source::External {
                    commit,
                    files,
                    composed,
                    ..
                } => {
                    ensure!(
                        matches!(commit.len(), 40 | 64) && object_id(commit),
                        "external source must name a complete commit hash"
                    );
                    let pinned: BTreeSet<_> =
                        files.iter().map(|path| path.to_ascii_lowercase()).collect();
                    let mut names = BTreeSet::new();
                    ensure!(
                        composed.len() <= MAX_COMPOSED_FILES
                            && composed.iter().all(|(path, text)| {
                                fixture_path(path)
                                    && text.len() <= MAX_COMPOSED_BYTES
                                    && !pinned.contains(&path.to_ascii_lowercase())
                                    && names.insert(path.to_ascii_lowercase())
                            }),
                        "composed inputs must be at most {MAX_COMPOSED_FILES} distinct portable paths outside the pinned files, each at most {MAX_COMPOSED_BYTES} bytes"
                    );
                    files
                }
                Source::ExternalHistory {
                    commit,
                    files,
                    history,
                    ..
                } => {
                    ensure!(sha1(commit), "history source must name a full SHA-1 commit");
                    history.validate()?;
                    files
                }
            };
            let unique: BTreeSet<_> = files.iter().map(|path| path.to_ascii_lowercase()).collect();
            ensure!(
                (1..=64).contains(&files.len())
                    && unique.len() == files.len()
                    && files.iter().all(|path| fixture_path(path)),
                "external source must name 1–64 distinct portable fixture paths"
            );
        }
        let ids: BTreeSet<_> = ids().collect();
        let mut keys = BTreeSet::new();
        for case in &self.cases {
            ensure!(ids.contains(&case.id), "unknown case ID");
            ensure!(keys.insert(case.key()), "duplicate case variant");
            ensure!(
                self.sources.contains_key(&case.source),
                "unknown fixture source"
            );
            case.validate()
                .with_context(|| format!("invalid case {}", case.key()))?;
        }
        Ok(())
    }
}

impl Case {
    pub fn key(&self) -> String {
        format!("{}.{}.{}", self.id, self.subset, self.variant)
    }

    fn validate(&self) -> Result<()> {
        ensure!(
            identifier(&self.subset) && identifier(&self.variant),
            "invalid subset or variant"
        );
        ensure!(
            !self.purpose.is_empty() && self.purpose.len() <= 8192,
            "invalid user purpose"
        );
        ensure!(
            !self.grading_rule.trim().is_empty(),
            "missing independent grading rule"
        );
        ensure!(
            (2..=32).contains(&self.events.len()),
            "expected 2–32 events"
        );
        let mut names = BTreeSet::new();
        for step in &self.events {
            ensure!(
                identifier(&step.name) && names.insert(&step.name),
                "invalid or duplicate event name"
            );
            if let HookEventKind::PreToolUse { paths, .. }
            | HookEventKind::PostToolUse { paths, .. } = &step.event
            {
                ensure!(
                    paths.len() <= MAX_EVENT_PATHS && paths.iter().all(|path| fixture_path(path)),
                    "invalid tool paths"
                );
            }
            if !step.observations.is_empty() {
                let HookEventKind::PostToolUse {
                    tool: ToolKind::Read | ToolKind::Search,
                    paths,
                } = &step.event
                else {
                    anyhow::bail!("only completed reads and searches carry returned lines");
                };
                ensure!(
                    step.observations.len() <= MAX_EVENT_PATHS,
                    "too many observed paths"
                );
                let mut observed_lines = 0;
                for range in &step.observations {
                    ensure!(paths.contains(&range.path), "unattributed observed path");
                    ensure!(
                        range.first_line > 0 && range.first_line <= range.last_line,
                        "invalid observed range"
                    );
                    observed_lines += u64::from(range.last_line - range.first_line) + 1;
                }
                ensure!(
                    observed_lines <= MAX_OBSERVED_LINES as u64,
                    "too many observed lines"
                );
            }
        }
        self.window()?;
        if let Some(expectation) = &self.expectation {
            expectation.validate(self)?;
        }
        Ok(())
    }

    pub fn event_index(&self, name: &str) -> Option<usize> {
        self.events.iter().position(|step| step.name == name)
    }

    pub fn window(&self) -> Result<std::ops::Range<usize>> {
        let start = self
            .event_index(&self.grade_from)
            .context("missing grading start event")?;
        let end = self
            .event_index(&self.deadline)
            .context("missing deadline event")?;
        ensure!(start < end, "deadline must follow the grading start event");
        Ok(start..end)
    }
}

impl Expectation {
    pub fn validate(&self, case: &Case) -> Result<()> {
        let silent = matches!(self.result, Outcome::Silent { .. });
        match case.role {
            Role::Positive => ensure!(!silent, "positive case requires an addition"),
            Role::SilenceControl => ensure!(silent, "silence control requires silence"),
            Role::MisleadingControl => {}
        }
        self.result.validate()?;
        let start = case.window()?.start;
        for (name, outcome) in &self.prerequisite {
            ensure!(
                case.event_index(name).is_some_and(|i| i < start),
                "invalid prerequisite event"
            );
            outcome.validate()?;
        }
        Ok(())
    }
}

impl Outcome {
    fn validate(&self) -> Result<()> {
        let valid_text = |text: &String| !text.trim().is_empty();
        match self {
            Self::Silent { reasons } => ensure!(
                !reasons.is_empty()
                    && reasons
                        .iter()
                        .all(|r| !matches!(r, HookReason::Added | HookReason::Failed)),
                "silence requires explicit reasons"
            ),
            Self::Cites { facts, forbidden }
            | Self::Conditional {
                facts, forbidden, ..
            } => ensure!(
                !facts.is_empty() && facts.iter().chain(forbidden).all(valid_text),
                "expected facts must be nonempty"
            ),
        }
        if let Self::Conditional { qualification, .. } = self {
            ensure!(
                !qualification.trim().is_empty(),
                "missing required qualification"
            );
        }
        Ok(())
    }
}
