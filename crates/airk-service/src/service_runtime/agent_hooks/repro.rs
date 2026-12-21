// SPDX-License-Identifier: Apache-2.0
//! Bearing N23. Bind a verified test recipe and its attributable session receipt.

mod environment;
mod source;

use super::{
    Context, HookReason, HookReply, Wording,
    admission::admit_repro_after_read,
    budget::{FALLBACK_RESERVE, Resolution, ScanBudget, ScanLimits},
    evidence::{Evidence, ReadLimits},
    generated, open_call, open_reads, receipts,
    render::{
        CitationStyle, FactText, LineAnchor, TokenKind, VerifiedFact, render_citation, render_token,
    },
    revision_history::resolution_deadline,
    search::{SearchCompleteness, classify},
    text::{OperandKind, StatementKind, TextFormat, statement_lines},
};
use airk_core::{
    agent_assist::{
        hook::Observation,
        receipt::TestOutcome,
        session::{SessionKey, Sessions, TaskId, TaskKind, TaskPayload, Ticket},
        tools::{FindKind, Outcome},
        valid_history_path,
    },
    identity::framed_digest,
    service::ControlResponse,
};
use environment::{Command, Project};
use source::Test;
use std::{
    collections::BTreeSet,
    path::{Path, PathBuf},
};
use tokio::time::Instant;

const WORKFLOWS: &str = ".github/workflows";
const MAX_SOURCE: usize = 128 * 1024;
const MAX_RESULTS: usize = 16;
const MAX_REPLY_BYTES: usize = 64 * 1024;
const MAX_WORKFLOWS: usize = 3;
const MAX_COMMANDS: usize = 6;
const FILE_LIMITS: ReadLimits = ReadLimits {
    files: 6,
    file_bytes: MAX_SOURCE as u64,
    total_bytes: 512 * 1024,
};
const SCAN_LIMITS: ScanLimits = ScanLimits {
    matches: 6 * MAX_SOURCE,
    bytes: 512 * 1024,
};

#[derive(Clone, Copy)]
enum Search {
    Test,
    Workflow,
}

impl Search {
    fn accepts(self, path: &str) -> bool {
        match self {
            Self::Test => {
                valid_history_path(path) && (path.ends_with(".cs") || path.ends_with(".rs"))
            }
            Self::Workflow => path
                .strip_prefix(WORKFLOWS)
                .and_then(|name| name.strip_prefix('/'))
                .is_some_and(|name| {
                    valid_history_path(name)
                        && !name.contains('/')
                        && (name.ends_with(".yml") || name.ends_with(".yaml"))
                }),
        }
    }

    /// This search's Find arguments. A workflow is looked for below its one
    /// directory, spelled as a location: no trailing slash.
    fn arguments(self, query: &str) -> serde_json::Map<String, serde_json::Value> {
        let mut arguments = super::search::find_arguments(query, FindKind::Text, MAX_RESULTS);
        if matches!(self, Self::Workflow) {
            arguments.insert("path".into(), WORKFLOWS.into());
        }
        arguments
    }
}

/// Every form of Find request that the hooks send, from their own builders.
#[cfg(test)]
pub(super) fn search_arguments_for_tests()
-> [(&'static str, serde_json::Map<String, serde_json::Value>); 4] {
    use super::search::find_arguments;
    [
        ("definition", find_arguments("pay", FindKind::Definition, 1)),
        ("uses", find_arguments("pay", FindKind::Uses, 16)),
        ("text", Search::Test.arguments("pay")),
        ("workflow", Search::Workflow.arguments("cargo test")),
    ]
}

fn candidates(
    reply: &ControlResponse,
    search: Search,
    query: &str,
    budget: &ScanBudget<'_>,
) -> Option<Vec<String>> {
    let ControlResponse::ToolResult { result } = reply else {
        return None;
    };
    let raw = result["content"]
        .as_array()?
        .first()?
        .get("text")?
        .as_str()?;
    if raw.len() > MAX_REPLY_BYTES {
        return None;
    }
    budget.charge_bytes(raw.len()).ok()?;
    nominated(&super::search::find_reply(reply, query)?, search, budget)
}

/// The distinct accepted files of one complete, indexed search.
fn nominated(
    reply: &super::search::FindReply,
    search: Search,
    budget: &ScanBudget<'_>,
) -> Option<Vec<String>> {
    let indexed = match reply.outcome {
        Outcome::Found => !reply.results.is_empty(),
        Outcome::NothingFound => reply.results.is_empty(),
        Outcome::NotIndexed => false,
    };
    if !indexed {
        return None;
    }
    let SearchCompleteness::Complete(page) = classify(reply, MAX_RESULTS) else {
        return None;
    };
    let cap = match search {
        Search::Test => 1,
        Search::Workflow => MAX_WORKFLOWS,
    };
    let mut paths = BTreeSet::new();
    for item in budget.iter(&page.reply().results) {
        let path = &item.ok()?.path;
        if search.accepts(path) && !paths.contains(path) {
            if paths.len() == cap {
                return None;
            }
            paths.insert(path.clone());
        }
    }
    budget.iter(paths).collect::<Result<Vec<_>, _>>().ok()
}

fn issue_after(tail: &str) -> Option<&str> {
    let count = tail.bytes().take(10).take_while(u8::is_ascii_digit).count();
    ((1..=9).contains(&count)
        && tail
            .as_bytes()
            .get(count)
            .is_none_or(|byte| !byte.is_ascii_alphanumeric()))
    .then(|| &tail[..count])
}

fn document_selector(
    text: &str,
    seen: &BTreeSet<u32>,
    selector: &str,
    scan: &ScanBudget<'_>,
) -> Option<String> {
    let requested = source::issue_number(selector);
    let statements = statement_lines(text.as_bytes(), TextFormat::MarkdownProse, scan).ok()?;
    let mut matching = false;
    let mut issue = None;
    for item in scan.iter(statements) {
        let row = item.ok()?;
        let number = u32::try_from(row.line).ok()?;
        let Some(visible) = row.contiguous_text().filter(|_| seen.contains(&number)) else {
            continue;
        };
        let mut selected = false;
        let mut on_line = BTreeSet::new();
        for part in scan.iter(&row.parts) {
            let part = part.ok()?;
            let body = visible.get(part.view.clone())?;
            match part.kind {
                StatementKind::Operand(OperandKind::InlineCode) => selected |= body == selector,
                StatementKind::Live => {
                    for hash in scan.iter(body.match_indices('#')) {
                        let (at, _) = hash.ok()?;
                        if let Some(found) = issue_after(&body[at + 1..]) {
                            if on_line.len() >= 8 && !on_line.contains(found) {
                                return None;
                            }
                            on_line.insert(found);
                        }
                    }
                }
                _ => {}
            }
        }
        if requested.map_or(selected, |id| on_line.contains(id)) {
            matching = true;
            for found in scan.iter(on_line) {
                let found = found.ok()?;
                let id = found.to_owned();
                if issue.replace(id.clone()).is_some_and(|old| old != id) {
                    return None;
                }
            }
        }
    }
    matching.then(|| issue.map_or_else(|| selector.to_owned(), |id| format!("Issue{id}")))
}

fn request<'a>(
    enabled: bool,
    sessions: &'a Sessions,
    key: &SessionKey,
    root: &str,
    ticket: &Ticket,
) -> Option<(TaskId, &'a str)> {
    if !enabled || sessions.ticket(key).as_ref() != Some(ticket) {
        return None;
    }
    let slot = sessions.task_slot(key, TaskKind::Reproduction, root)?;
    let TaskPayload::Reproduction(selector) = slot.payload else {
        return None;
    };
    Some((slot.id, selector))
}

struct CandidatePaths {
    test: Option<String>,
    workflows: Vec<String>,
}

struct Recipe {
    path: String,
    test: Test,
    project: Project,
    commands: Vec<(String, Command)>,
}

impl Recipe {
    fn render(
        &self,
        outcome: Option<TestOutcome>,
        wording: Wording,
        scan: &ScanBudget<'_>,
    ) -> Option<FactText> {
        let mut text = FactText::new(wording.max_bytes);
        let style = if wording.wiki {
            CitationStyle::Wiki
        } else {
            CitationStyle::Code
        };
        let at = |path: &str, line: u32| {
            render_citation(
                path,
                Some(LineAnchor {
                    first: line.into(),
                    through: None,
                    outside: true,
                }),
                style,
            )
        };
        text.literal("Reproduction recipe for ")?;
        text.push(&render_token(TokenKind::Identifier, &self.test.name)?)?;
        text.literal(" at ")?;
        text.push(&at(&self.path, self.test.line)?)?;
        for input in scan.iter(&self.test.inputs) {
            let input = input.ok()?;
            text.literal("\nInput ")?;
            if let Some(name) = input.label.strip_prefix("new ") {
                text.literal("new ")?;
                text.push(&render_token(TokenKind::Identifier, name)?)?;
            } else if input.label == "string literal" {
                text.literal("string literal")?;
            } else if input.label == "integer literal" {
                text.literal("integer literal")?;
            } else {
                let kind = if input.label.starts_with(|ch: char| ch.is_ascii_digit()) {
                    TokenKind::Value
                } else {
                    TokenKind::Identifier
                };
                text.push(&render_token(kind, &input.label)?)?;
            }
            text.literal(" at ")?;
            text.push(&at(&self.path, input.line)?)?;
        }
        for line in scan.iter(&self.test.assertions) {
            text.literal("\nAssertion at ")?;
            text.push(&at(&self.path, *line.ok()?)?)?;
        }
        for guard in scan.iter(&self.test.guards) {
            let guard = guard.ok()?;
            text.literal("\nGuard ")?;
            if let Some((key, value)) = guard.label.split_once('=') {
                text.push(&render_token(TokenKind::Identifier, key)?)?;
                text.literal("=")?;
                text.push(&render_token(TokenKind::Value, value)?)?;
            } else {
                text.push(&render_token(TokenKind::Identifier, &guard.label)?)?;
            }
            text.literal(" at ")?;
            text.push(&at(&self.path, guard.line)?)?;
        }
        for framework in scan.iter(&self.project.frameworks) {
            let framework = framework.ok()?;
            text.literal("\nFramework ")?;
            text.push(&render_token(TokenKind::Value, &framework.name)?)?;
            text.literal(" (")?;
            text.literal(framework.os.label())?;
            text.literal(") at ")?;
            text.push(&at(&self.project.path, framework.line)?)?;
        }
        if let Some(target) = &self.project.cargo {
            text.literal("\nCargo package ")?;
            text.push(&render_token(TokenKind::Value, &target.package)?)?;
            text.literal(" in ")?;
            text.push(&render_citation(&self.project.path, None, style)?)?;
            text.literal(", target ")?;
            text.push(&render_token(TokenKind::Value, &target.target)?)?;
            text.literal(".")?;
        }
        for item in scan.iter(&self.commands) {
            let (workflow, command) = item.ok()?;
            text.literal("\nCI command at ")?;
            text.push(&at(workflow, command.line)?)?;
            text.literal(".")?;
            if let Some((framework, line)) = &command.framework {
                text.literal(" Framework ")?;
                text.push(&render_token(TokenKind::Value, framework)?)?;
                text.literal(" at ")?;
                text.push(&at(workflow, *line)?)?;
                text.literal(".")?;
            }
            for runner in scan.iter(&command.runners) {
                let (name, line) = runner.ok()?;
                text.literal(" Runner ")?;
                text.push(&render_token(TokenKind::Value, name)?)?;
                text.literal(" at ")?;
                text.push(&at(workflow, *line)?)?;
                text.literal(".")?;
            }
        }
        text.literal(match outcome {
            Some(TestOutcome::Passed) => "\nObserved in this session (receipt). The named test passed. Candidate revision unverified.",
            Some(TestOutcome::Failed) => "\nObserved in this session (receipt). The named test failed. Candidate revision unverified.",
            Some(TestOutcome::Ignored) => "\nObserved in this session (receipt). Cargo selected and ignored the named test. Candidate revision unverified.",
            None => "\nRecorded recipe. No attributable execution in this session.",
        })?;
        Some(text)
    }
}

#[derive(Default)]
pub(super) struct Delivery {
    evidence: Option<(receipts::Scope, receipts::ReproTest)>,
    observed: Option<receipts::ReproObservation>,
}

impl Delivery {
    fn outcome(
        &self,
        cache: &receipts::Cache,
        key: &SessionKey,
        ticket: &Ticket,
    ) -> Option<receipts::ReproObservation> {
        let (scope, test) = self.evidence.as_ref()?;
        cache.repro_outcome(key, ticket.generation, scope, test, Instant::now())
    }

    pub(super) fn current(
        &self,
        cache: &receipts::Cache,
        key: &SessionKey,
        ticket: &Ticket,
    ) -> bool {
        self.outcome(cache, key, ticket) == self.observed
    }
}

fn load(evidence: &mut Evidence<'_>, path: &str, scan: &ScanBudget<'_>) -> Option<String> {
    if !valid_history_path(path) && !Search::Workflow.accepts(path) {
        return None;
    }
    let text = evidence.load(path).ok()??;
    scan.charge_bytes(text.len()).ok()?;
    Some(text)
}

fn prepare(
    root: &Path,
    anchor: &Observation,
    selector: &str,
    paths: &CandidatePaths,
    scan: &ScanBudget<'_>,
    wording: Wording,
    receipt: impl FnOnce(Option<&receipts::ReproTest>) -> Option<Delivery>,
) -> Option<(VerifiedFact, Delivery)> {
    let mut evidence = Evidence::open(root, scan.token(), FILE_LIMITS).ok()?;
    let text = load(&mut evidence, &anchor.path, scan)?;
    let seen = generated::observed_lines_bounded(&text, std::slice::from_ref(anchor), scan)?;
    let (path, source, selector, seen) = if anchor.path.ends_with(".md") {
        let selector = document_selector(&text, &seen, selector, scan)?;
        let only = paths.test.as_ref()?;
        if !Search::Test.accepts(only) {
            return None;
        }
        let source = load(&mut evidence, only, scan)?;
        (only.clone(), source, selector, None)
    } else {
        (anchor.path.clone(), text, selector.to_owned(), Some(seen))
    };
    let rust = path.ends_with(".rs");
    let test = source::locate(&source, &selector, rust, seen.as_ref(), scan)?;
    let project = environment::project(&mut evidence, &path, &test.name, rust, scan)?;
    if paths.workflows.len() > MAX_WORKFLOWS {
        return None;
    }
    let mut commands = Vec::new();
    for workflow in scan.iter(&paths.workflows) {
        let workflow = workflow.ok()?;
        if !Search::Workflow.accepts(workflow) {
            return None;
        }
        let text = load(&mut evidence, workflow, scan)?;
        for command in scan.iter(environment::workflow(&text, &project, scan)?) {
            if commands.len() == MAX_COMMANDS {
                return None;
            }
            commands.push((workflow.clone(), command.ok()?));
        }
    }
    let delivery = receipt(project.cargo.as_ref())?;
    let recipe = Recipe {
        path,
        test,
        project,
        commands,
    };
    let text = recipe.render(
        delivery.observed.map(|observed| observed.outcome),
        wording,
        scan,
    )?;
    Some((text.finish(evidence.verify_cited(root)?)?, delivery))
}

fn workflow_query(path: &str) -> Option<String> {
    if path.ends_with(".rs") {
        return Some("cargo test".to_owned());
    }
    let (parent, _) = path.rsplit_once('/')?;
    let folder = parent.rsplit('/').next()?;
    source::safe_token(folder, 64).then(|| format!("{folder}.csproj"))
}

async fn search(
    cx: &Context<'_>,
    work: &mut Resolution,
    index: &str,
    query: &str,
    mode: Search,
) -> Option<Vec<String>> {
    let call = open_call(index, super::search::TOOL, mode.arguments(query));
    let reply = work
        .search(Box::pin(open_reads::response(cx.state, call)))
        .await
        .ok()?;
    candidates(&reply, mode, query, &work.foreground_budget(SCAN_LIMITS))
}

pub(super) async fn after_read(
    cx: &Context<'_>,
    index: &str,
    root: &str,
    returned: &[Observation],
    deadline: Instant,
) -> Option<anyhow::Result<HookReply>> {
    let ticket = cx.ticket.as_ref()?;
    let ((slot, selector), gate) = {
        let hooks = cx.state.agent_hooks.lock().ok()?;
        let (slot, selector) =
            request(cx.s.fact_repro_steps, &hooks.sessions, cx.key, root, ticket)?;
        ((slot, selector.to_owned()), hooks.generated.clone())
    };
    let anchor = returned
        .iter()
        .filter(|o| {
            o.valid()
                && o.first_line.is_some()
                && valid_history_path(&o.path)
                && (o.path.ends_with(".md") || Search::Test.accepts(&o.path))
        })
        .min_by_key(|o| o.path.ends_with(".md"))?
        .clone();
    let cutoff = resolution_deadline(Instant::now(), deadline)?;
    let mut work = Resolution::begin(
        &gate,
        format!("{:?}", cx.key),
        cutoff + FALLBACK_RESERVE,
        FALLBACK_RESERVE,
    )
    .ok()?;
    let test = if anchor.path.ends_with(".md") {
        let matches = search(cx, &mut work, index, &selector, Search::Test).await?;
        let [only] = matches.try_into().ok()?;
        Some(only)
    } else {
        None
    };
    let query = workflow_query(test.as_deref().unwrap_or(&anchor.path))?;
    // A read below a directory that does not exist is refused, and a folder
    // without workflows still has its recipe.
    let workflows = if Path::new(root).join(WORKFLOWS).is_dir() {
        search(cx, &mut work, index, &query, Search::Workflow).await?
    } else {
        Vec::new()
    };
    let paths = CandidatePaths { test, workflows };
    let requested = selector.clone();
    let state = cx.state.clone();
    let actor = cx.key.clone();
    let source_ticket = ticket.clone();
    let root_path = PathBuf::from(root);
    let index_name = index.to_owned();
    let wording = cx.wording;
    let receipts_enabled = cx.s.fact_command_receipts;
    let (fact, delivery) = work
        .blocking(SCAN_LIMITS, move |scan| {
            prepare(
                &root_path,
                &anchor,
                &requested,
                &paths,
                scan,
                wording,
                |test| {
                    let mut delivery = Delivery::default();
                    if receipts_enabled
                        && let Some(test) = test
                        && let Some(scope) = receipts::repro_scope(
                            &index_name,
                            &root_path,
                            Path::new(&source_ticket.cwd),
                        )
                    {
                        delivery.evidence = Some((scope, test.clone()));
                        let hooks = state.agent_hooks.lock().ok()?;
                        delivery.observed =
                            delivery.outcome(&hooks.receipts, &actor, &source_ticket);
                    }
                    Some(delivery)
                },
            )
        })
        .await
        .ok()??;
    let id = format!(
        "n23:{}",
        framed_digest(
            b"airk.bearing.n23/2",
            &[
                index.as_bytes(),
                fact.root().as_os_str().as_encoded_bytes(),
                fact.text().as_bytes()
            ],
        )
    );
    let reply = admit_repro_after_read(cx, &id, fact, &delivery, cutoff, |sessions| {
        sessions.task_slot(cx.key, TaskKind::Reproduction, root).is_some_and(|current| {
            current.id == slot && matches!(current.payload, TaskPayload::Reproduction(current) if current == &selector)
        })
    });
    Some(Ok(if reply.reason == HookReason::Late {
        HookReply::nothing(HookReason::NothingToAdd)
    } else {
        reply
    }))
}

#[cfg(test)]
mod tests;
