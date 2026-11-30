// SPDX-License-Identifier: Apache-2.0
//! A21 invocation-only Cargo receipts. The adapter owns parsing raw output.
use super::{Context, admit_receipt_after_read, case_insensitive, generated};
use airk_core::{
    agent_assist::{
        hook::{HookClient, HookEventKind, HookReply, StartSource, ToolKind},
        locate::{self, Located},
        receipt::{
            CaptureState, CargoTargetSelector, CommandResultExtension, CommandResultObservation, Completion, Coverage,
            ExecutionDirectory, Selection, TargetRow, TestOutcome,
        },
        session::SessionKey,
    },
    identity::Sha256Digest,
};
use airk_process::directory::{ObjectIdentity, OpenedDirectory};
use std::{
    collections::VecDeque,
    fmt::Write as _,
    path::{Path, PathBuf},
    time::Duration,
};
use tokio::time::Instant;

const TTL: Duration = Duration::from_secs(30 * 60);
const MAX_ACTOR: usize = 16;
const MAX_ALL: usize = 256;

#[derive(Clone, PartialEq, Eq)]
pub(super) struct Scope {
    index: String,
    root: String,
    identity: ObjectIdentity,
}

/// A Cargo test accounted for by a matched source declaration and manifest.
#[derive(Clone)]
pub(super) struct ReproTest {
    pub(super) package: String,
    pub(super) target: String,
    pub(super) name: String,
    pub(super) directory: String,
    pub(super) lib: bool,
}

struct Receipt {
    actor: SessionKey,
    generation: u64,
    scope: Scope,
    directory: PathBuf,
    invocation: Box<CommandResultObservation>,
}

#[derive(Default)]
pub(super) struct Cache {
    entries: VecDeque<Entry>,
    serial: u64,
    edits: u64,
}

struct Entry {
    receipt: Receipt,
    added: Instant,
    serial: u64,
    edited: bool,
    delivered: bool,
    conflict: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct ReproObservation {
    serial: u64,
    pub(super) outcome: TestOutcome,
}

pub(super) struct DeliveryToken {
    serial: u64,
    edited: bool,
    follow_up_name: Option<String>,
}

impl Cache {
    fn prune(&mut self, now: Instant) {
        self.entries
            .retain(|entry| now.saturating_duration_since(entry.added) < TTL);
    }

    pub(super) fn clear(&mut self, which: Option<(HookClient, &str)>) {
        self.entries.retain(|entry| {
            which.is_some_and(|(client, session)| {
                entry.receipt.actor.client != client || entry.receipt.actor.session != session
            })
        });
    }

    pub(super) fn clear_actor(&mut self, key: &SessionKey, include_children: bool) {
        self.entries.retain(|entry| {
            let actor = &entry.receipt.actor;
            actor.client != key.client
                || actor.session != key.session
                || (actor.agent != key.agent && !(include_children && key.agent.is_none()))
        });
    }

    pub(super) fn note_event(&mut self, key: &SessionKey, event: &HookEventKind, cwd: &str) {
        match event {
            HookEventKind::SessionEnd
            | HookEventKind::SessionStart {
                source: StartSource::Clear,
            } => {
                self.clear_actor(key, true);
            }
            HookEventKind::PreToolUse {
                tool: ToolKind::Edit,
                paths,
            }
            | HookEventKind::PostToolUse {
                tool: ToolKind::Edit,
                paths,
            } => {
                self.edits = self.edits.wrapping_add(1);
                let normalize = |path| locate::normalize(path, case_insensitive());
                let cwd = normalize(cwd);
                for entry in &mut self.entries {
                    let root = &entry.receipt.scope.root;
                    if inside(root, &cwd) || paths.iter().any(|path| inside(root, &normalize(path)))
                    {
                        entry.edited = true;
                    }
                }
            }
            _ => {}
        }
    }

    fn retain_scope(&mut self, actor: &SessionKey, generation: u64, scope: &Scope) {
        self.entries.retain(|entry| {
            let receipt = &entry.receipt;
            &receipt.actor != actor || (receipt.generation == generation && &receipt.scope == scope)
        });
    }

    fn insert(&mut self, receipt: Receipt, now: Instant, edits_at_start: u64) {
        self.prune(now);
        if let Some(entry) = self.entries.iter_mut().find(|entry| {
            let previous = &entry.receipt;
            previous.actor == receipt.actor
                && previous.generation == receipt.generation
                && previous.scope == receipt.scope
                && previous.invocation.invocation_id == receipt.invocation.invocation_id
        }) {
            if entry.receipt.invocation != receipt.invocation
                || entry.receipt.directory != receipt.directory
            {
                entry.conflict = true;
            }
            return;
        }
        let Some(serial) = self.serial.checked_add(1) else {
            return;
        };
        self.serial = serial;
        let mut matching = self
            .entries
            .iter()
            .enumerate()
            .filter(|(_, entry)| entry.receipt.actor == receipt.actor);
        if let Some((first, _)) = matching.next()
            && matching.count() >= MAX_ACTOR - 1
        {
            self.entries.remove(first);
        }
        if self.entries.len() == MAX_ALL {
            self.entries.pop_front();
        }
        self.entries.push_back(Entry {
            receipt,
            added: now,
            serial,
            edited: edits_at_start != self.edits,
            delivered: false,
            conflict: false,
        });
    }

    fn has_actor(&self, actor: &SessionKey, generation: u64, now: Instant) -> bool {
        self.entries.iter().any(|entry| {
            &entry.receipt.actor == actor
                && entry.receipt.generation == generation
                && now.saturating_duration_since(entry.added) < TTL
        })
    }

    fn select(
        &self,
        actor: &SessionKey,
        scope: &Scope,
        name: &str,
        current: Option<Sha256Digest>,
    ) -> Option<(DeliveryToken, Box<CommandResultObservation>)> {
        // Count even delivered or conflicting matches when checking ambiguity.
        let mut candidates = self.entries.iter().filter(|entry| {
            let receipt = &entry.receipt;
            &receipt.actor == actor
                && &receipt.scope == scope
                && current.is_none_or(|id| id == receipt.invocation.invocation_id)
                && relates_to(&receipt.invocation, name)
        });
        let entry = candidates.next()?;
        if candidates.next().is_some() || entry.delivered || entry.conflict {
            return None;
        }
        Some((
            DeliveryToken {
                serial: entry.serial,
                edited: entry.edited,
                follow_up_name: current.is_none().then(|| name.to_owned()),
            },
            entry.receipt.invocation.clone(),
        ))
    }

    /// An unambiguous named execution attributed by A21 to this actor and worktree.
    /// This read has no effect on A21 delivery, including already supplied receipts.
    pub(super) fn repro_outcome(
        &self,
        key: &SessionKey,
        generation: u64,
        scope: &Scope,
        test: &ReproTest,
        now: Instant,
    ) -> Option<ReproObservation> {
        let expected = if test.directory.is_empty() {
            scope.root.clone()
        } else {
            locate::normalize(&format!("{}/{}", scope.root.trim_end_matches('/'), test.directory), case_insensitive())
        };
        let mut candidates = self.entries.iter().filter(|entry| {
            let receipt = &entry.receipt;
            &receipt.actor == key
                && receipt.generation == generation
                && &receipt.scope == scope
                && receipt.directory.to_str().is_some_and(|path| locate::normalize(path, case_insensitive()) == expected)
                && now.saturating_duration_since(entry.added) < TTL
        }).flat_map(|entry| {
            let result = &entry.receipt.invocation;
            result.targets.iter().filter_map(move |row| {
                repro_row(result, row, test).map(|outcome| (entry, outcome))
            })
        });
        let (entry, outcome) = candidates.next()?;
        (candidates.next().is_none() && !entry.conflict && !entry.edited).then_some(ReproObservation {
            serial: entry.serial,
            outcome,
        })
    }

    pub(super) fn pending(&mut self, token: &DeliveryToken, now: Instant) -> Option<&mut bool> {
        self.prune(now);
        let position = self.entries.iter().position(|entry| {
            entry.serial == token.serial
                && entry.edited == token.edited
                && !entry.conflict
                && !entry.delivered
        })?;
        let selected = &self.entries[position].receipt;
        if token.follow_up_name.as_ref().is_some_and(|name| {
            self.entries.iter().any(|entry| {
                let other = &entry.receipt;
                entry.serial != token.serial
                    && other.actor == selected.actor
                    && other.scope == selected.scope
                    && relates_to(&other.invocation, name)
            })
        }) {
            return None;
        }
        Some(&mut self.entries[position].delivered)
    }
}

fn inside(root: &str, path: &str) -> bool {
    path == root
        || path
            .strip_prefix(root)
            .is_some_and(|suffix| root.ends_with('/') || suffix.starts_with('/'))
}

fn resolve_scope(
    index: String,
    root: &Path,
    cwd: &Path,
    directory: Option<&ExecutionDirectory>,
) -> Option<(Scope, PathBuf)> {
    let declared_root = locate::normalize(root.to_str()?, case_insensitive());
    let root = std::fs::canonicalize(root).ok()?;
    if locate::normalize(root.to_str()?, case_insensitive()) != declared_root {
        return None;
    }
    let opened = OpenedDirectory::open(&root).ok()?;
    let cwd = std::fs::canonicalize(cwd).ok()?;
    if !cwd.starts_with(&root) {
        return None;
    }
    let directory = match directory {
        None | Some(ExecutionDirectory::HookCwd) => cwd,
        Some(ExecutionDirectory::Relative { path }) => {
            std::fs::canonicalize(cwd.join(path)).ok()?
        }
    };
    if !directory.starts_with(&root) || !directory.is_dir() {
        return None;
    }
    Some((
        Scope {
            index,
            root: declared_root,
            identity: opened.identity().ok()?,
        },
        directory,
    ))
}

pub(super) fn repro_scope(index: &str, root: &Path, cwd: &Path) -> Option<Scope> {
    resolve_scope(index.to_owned(), root, cwd, None).map(|(scope, _)| scope)
}

fn observed(extension: &CommandResultExtension) -> Option<&CommandResultObservation> {
    let CommandResultExtension::Observed(result) = extension else {
        return None;
    };
    (result.is_supported_cargo_libtest()
        && matches!(result.selection, Selection::Known(_))
        && result.validate().is_ok())
    .then_some(result)
}

fn exact_in(row: &TargetRow, name: &str) -> Option<TestOutcome> {
    row.named
        .iter()
        .find(|test| test.name == name)
        .map(|test| test.outcome)
}

fn relates_to(result: &CommandResultObservation, name: &str) -> bool {
    let Selection::Known(selection) = &result.selection else {
        return false;
    };
    selection.filter.selects_named_request(name)
        || result
            .targets
            .iter()
            .any(|row| exact_in(row, name).is_some())
}

fn incomplete_cause(result: &CommandResultObservation) -> Option<&'static str> {
    if result.completion == Completion::Interrupted {
        return Some("interrupted");
    }
    if result.capture.state == CaptureState::Truncated {
        return Some("truncated capture");
    }
    let overflow = result.capture.overflow;
    if overflow.bytes || overflow.counts || overflow.rows || overflow.strings {
        return Some("observation limit exceeded");
    }
    match result.completion {
        Completion::BuildFailed => Some("build failed"),
        Completion::BuildOnly => Some("build only"),
        Completion::DiscoveryOnly => Some("discovery only"),
        Completion::Unknown => Some("completion unverified"),
        Completion::Interrupted => Some("interrupted"),
        Completion::FinishedTests if result.target_coverage != Coverage::Complete => {
            Some("incomplete executable roster")
        }
        Completion::FinishedTests => None,
    }
}

fn repro_row(result: &CommandResultObservation, row: &TargetRow, test: &ReproTest) -> Option<TestOutcome> {
    let Selection::Known(selection) = &result.selection else { return None };
    let target_matches = match selection.targets.as_slice() {
        [CargoTargetSelector::Lib] => test.lib,
        [CargoTargetSelector::Test { name }] => !test.lib && *name == test.target,
        _ => false,
    };
    if !target_matches || row.identity.target != test.target || row.coverage != Coverage::Complete {
        return None;
    }
    let outcome = exact_in(row, &test.name)?;
    let attributed = row.identity.package == test.package && incomplete_cause(result).is_none();
    // The live adapter cannot pin the whole executable roster. A21's checked
    // failed lib suite can still attest one exact failure with an explicit package.
    let overflow = result.capture.overflow;
    let hook_failure = test.lib
        && row.identity.package == "unknown"
        && selection.packages.as_slice() == [test.package.as_str()]
        && row.identity.executable.starts_with("reported/")
        && result.completion == Completion::FinishedTests
        && result.target_coverage == Coverage::Partial
        && result.capture.state == CaptureState::Unknown
        && !overflow.bytes
        && !overflow.counts
        && !overflow.rows
        && !overflow.strings
        && outcome == TestOutcome::Failed;
    (attributed || hook_failure)
        .then_some(outcome)
}

fn render(result: &CommandResultObservation, name: &str, edited: bool) -> String {
    let mut text = format!(
        "Cargo test receipt (AIRK, observed invocation): {name}\nCandidate revision unverified."
    );
    if edited {
        text.push_str(" An edit was observed after this receipt. The summary is historical.");
    }
    if let Some(cause) = incomplete_cause(result) {
        let _ = write!(text, "\nIncomplete receipt ({cause}).");
        // A reconciled failed row can identify that test even with an
        // incomplete roster. No incomplete receipt can report a pass or zero.
        if result.completion == Completion::FinishedTests
            && result.target_coverage == Coverage::Partial
            && let Some(row) = result.targets.iter().find(|row| {
                row.coverage == Coverage::Complete
                    && exact_in(row, name) == Some(TestOutcome::Failed)
            })
        {
            let _ = write!(
                text,
                "\n{} ({}): {name} failed in this invocation.",
                row.identity.target, row.identity.executable
            );
        } else {
            let _ = write!(text, " Execution of {name} is unverified.");
        }
        return text;
    }
    let Some((selected, executed, ignored)) =
        result
            .targets
            .iter()
            .try_fold((0u64, 0u64, 0u64), |totals, row| {
                Some((
                    totals.0 + u64::from(row.selected?),
                    totals.1 + u64::from(row.executed?),
                    totals.2 + u64::from(row.ignored?),
                ))
            })
    else {
        text.push_str("\nIncomplete receipt (missing counts).");
        return text;
    };
    let _ = write!(
        text,
        "\nAcross {} executables: {selected} selected, {executed} executed, {ignored} ignored.",
        result.targets.len()
    );
    let mut named = false;
    for row in &result.targets {
        let disposition = match exact_in(row, name) {
            Some(TestOutcome::Passed) if !edited => "executed (passed in this invocation)",
            Some(TestOutcome::Passed) => "executed",
            Some(TestOutcome::Failed) => "executed (failed in this invocation)",
            Some(TestOutcome::Ignored) => "ignored. Execution is unverified",
            None => continue,
        };
        named = true;
        let _ = write!(
            text,
            "\n{}/{} ({}): {name} {disposition}.",
            row.identity.package, row.identity.target, row.identity.executable
        );
    }
    if !named {
        let _ = write!(text, "\nExecution of {name} is unverified.");
    }
    text
}

/// One typed result or a follow-up prompt, within the existing after-tool budget.
pub(super) async fn after_event(
    cx: &Context<'_>,
    folder: &Located,
    extension: Option<&CommandResultExtension>,
    deadline: Instant,
) -> Option<HookReply> {
    let ticket = cx.ticket.as_ref()?;
    if !cx.s.fact_command_receipts || cx.key.client != HookClient::ClaudeCode {
        return None;
    }
    let observation = match extension {
        Some(extension) => Some(observed(extension)?),
        None => None,
    };
    let (gate, edits_at_start) = {
        let hooks = cx.state.agent_hooks.lock().ok()?;
        if hooks.sessions.ticket(cx.key).as_ref() != Some(ticket)
            || (observation.is_none()
                && (hooks.sessions.receipt_test(cx.key).is_none()
                    || !hooks
                        .receipts
                        .has_actor(cx.key, ticket.generation, Instant::now())))
        {
            return None;
        }
        (hooks.receipt_scope.clone(), hooks.receipts.edits)
    };
    if Instant::now() >= deadline {
        return None;
    }
    let cwd = PathBuf::from(&ticket.cwd);
    let scope_root = PathBuf::from(&folder.root);
    let index = folder.index.clone();
    let directory = observation.map(|result| result.execution_dir.clone());
    let scope = generated::run(&gate, format!("{:?}", cx.key), deadline, move |_| {
        resolve_scope(index, &scope_root, &cwd, directory.as_ref())
    })
    .await;
    let (scope, directory) = match scope {
        generated::Run::Done(Some(scope)) => scope,
        generated::Run::Done(None) => {
            if let Ok(mut hooks) = cx.state.agent_hooks.lock()
                && hooks.sessions.ticket(cx.key).as_ref() == Some(ticket)
            {
                hooks.receipts.clear_actor(cx.key, false);
                hooks.sessions.clear_receipt_intent(cx.key, false);
            }
            return None;
        }
        _ => return None,
    };
    let (name, token, observation) = {
        let mut hooks = cx.state.agent_hooks.lock().ok()?;
        let now = Instant::now();
        if now >= deadline || hooks.sessions.ticket(cx.key).as_ref() != Some(ticket) {
            return None;
        }
        hooks.receipts.prune(now);
        hooks
            .receipts
            .retain_scope(cx.key, ticket.generation, &scope);
        if let Some(result) = observation {
            hooks.receipts.insert(
                Receipt {
                    actor: cx.key.clone(),
                    generation: ticket.generation,
                    scope: scope.clone(),
                    directory,
                    invocation: Box::new(result.clone()),
                },
                now,
                edits_at_start,
            );
        }
        let name = hooks.sessions.receipt_test(cx.key)?.to_owned();
        let current = observation.map(|result| result.invocation_id);
        let (token, result) = hooks.receipts.select(cx.key, &scope, &name, current)?;
        (name, token, result)
    };

    let text = render(&observation, &name, token.edited);
    Some(admit_receipt_after_read(
        cx,
        &token,
        text,
        deadline,
        |sessions| sessions.receipt_test(cx.key) == Some(name.as_str()),
    ))
}

#[cfg(test)]
mod tests;
