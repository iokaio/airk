// SPDX-License-Identifier: Apache-2.0
//! A21 invocation-only Cargo receipts. The adapter owns parsing raw output.
use super::{
    Context, State,
    admission::admit_receipt_after_read,
    budget::{FALLBACK_RESERVE, Resolution, ScanBudget, ScanLimits},
    case_insensitive,
    evidence::{Evidence, ReadLimits, valid_relative_path},
    render::{FactText, TokenKind, VerifiedInvocationFact, render_token},
};
use airk_core::{
    agent_assist::{
        hook::{HookClient, HookEventKind, HookReply, StartSource, ToolKind},
        locate::{self, Located},
        receipt::{
            CaptureState, CargoTargetSelector, CommandResultExtension, CommandResultObservation,
            Completion, Coverage, ExecutionDirectory, Selection, TargetIdentity, TargetRow,
            Termination, TestOutcome,
        },
        session::{SessionKey, Sessions, TaskId, TaskKind, TaskPayload, Ticket},
    },
    identity::Sha256Digest,
};
use airk_process::directory::{ObjectIdentity, OpenedDirectory};
use std::{
    collections::VecDeque,
    path::{Path, PathBuf},
    sync::Arc,
    time::Duration,
};
use tokio::time::Instant;

const TTL: Duration = Duration::from_secs(30 * 60);
const MAX_ACTOR: usize = 16;
const MAX_ALL: usize = 256;
const READ_LIMITS: ReadLimits = ReadLimits {
    files: 0,
    file_bytes: 0,
    total_bytes: 0,
};
const SCAN_LIMITS: ScanLimits = ScanLimits {
    matches: MAX_ALL + 64,
    bytes: 64 * 1024,
};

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
    directory_identity: ObjectIdentity,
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
    directory: PathBuf,
    directory_identity: ObjectIdentity,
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
                || entry.receipt.directory_identity != receipt.directory_identity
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
                directory: entry.receipt.directory.clone(),
                directory_identity: entry.receipt.directory_identity,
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
            locate::normalize(
                &format!("{}/{}", scope.root.trim_end_matches('/'), test.directory),
                case_insensitive(),
            )
        };
        let mut candidates =
            self.entries
                .iter()
                .filter(|entry| {
                    let receipt = &entry.receipt;
                    &receipt.actor == key
                        && receipt.generation == generation
                        && &receipt.scope == scope
                        && receipt.directory.to_str().is_some_and(|path| {
                            locate::normalize(path, case_insensitive()) == expected
                        })
                        && now.saturating_duration_since(entry.added) < TTL
                })
                .flat_map(|entry| {
                    let result = &entry.receipt.invocation;
                    result.targets.iter().filter_map(move |row| {
                        repro_row(result, row, test).map(|outcome| (entry, outcome))
                    })
                });
        let (entry, outcome) = candidates.next()?;
        (candidates.next().is_none() && !entry.conflict && !entry.edited).then_some(
            ReproObservation {
                serial: entry.serial,
                outcome,
            },
        )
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

pub(super) fn observed(extension: &CommandResultExtension) -> Option<&CommandResultObservation> {
    let CommandResultExtension::Observed(result) = extension else {
        return None;
    };
    (result.is_supported_cargo_libtest()
        && matches!(result.selection, Selection::Known(_))
        && result.validate().is_ok())
    .then_some(result)
}

/// Exact positive observations bound to a target rebuilt in the same command.
pub(super) struct FailedTest<'a> {
    pub(super) package: &'a str,
    pub(super) target: &'a str,
    pub(super) name: &'a str,
    pub(super) build_directory: Sha256Digest,
}

pub(super) fn failed_tests(result: &CommandResultObservation) -> Option<Vec<FailedTest<'_>>> {
    let build = result.cargo_lib_rebuild.as_ref()?;
    if result.completion != Completion::FinishedTests
        || result.execution_dir != ExecutionDirectory::HookCwd
        || !matches!(result.termination, Termination::Exit { code } if code != 0)
    {
        return None;
    }
    let mut failed = Vec::new();
    for row in result
        .targets
        .iter()
        .filter(|row| row.coverage == Coverage::Complete)
    {
        if row.identity.package != "unknown" || !row.identity.executable.starts_with("reported/") {
            continue;
        }
        failed.extend(
            row.named
                .iter()
                .filter(|test| test.outcome == TestOutcome::Failed)
                .map(|test| FailedTest {
                    package: &build.package,
                    target: &row.identity.target,
                    name: &test.name,
                    build_directory: build.directory_sha256,
                }),
        );
    }
    Some(failed)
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

fn repro_row(
    result: &CommandResultObservation,
    row: &TargetRow,
    test: &ReproTest,
) -> Option<TestOutcome> {
    let Selection::Known(selection) = &result.selection else {
        return None;
    };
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
    (attributed || hook_failure).then_some(outcome)
}

fn word(text: &mut FactText, kind: TokenKind, value: &str) -> Option<()> {
    text.push(&render_token(kind, value)?)
}

fn executable_label(
    text: &mut FactText,
    identity: &TargetIdentity,
    scan: &ScanBudget<'_>,
) -> Option<()> {
    let label = &identity.executable;
    if !valid_relative_path(label) {
        return None;
    }
    let mut components = scan.iter(label.rsplit('/'));
    let filename = render_token(TokenKind::Value, components.next()?.ok()?);
    if filename.is_none() && !identity.is_cargo_build_unit_executable() {
        return None;
    }
    let directories: Vec<_> = components
        .map(|part| render_token(TokenKind::Value, part.ok()?))
        .collect::<Option<_>>()?;
    // A matching Cargo unit hash can make its generated filename opaque.
    // Keep the checked outcome without exposing any part of that label.
    if let Some(filename) = filename {
        text.literal(" (")?;
        for part in directories.iter().rev() {
            text.push(part)?;
            text.literal("/")?;
        }
        text.push(&filename)?;
        text.literal(")")?;
    }
    Some(())
}

fn render(
    result: &CommandResultObservation,
    name: &str,
    edited: bool,
    limit: usize,
    scan: &ScanBudget<'_>,
) -> Option<FactText> {
    let mut text = FactText::new(limit);
    text.literal("Cargo test receipt (AIRK, observed invocation): ")?;
    word(&mut text, TokenKind::Identifier, name)?;
    text.literal("\nCandidate revision unverified.")?;
    if edited {
        text.literal(" An edit was observed after this receipt. The summary is historical.")?;
    }
    if let Some(cause) = incomplete_cause(result) {
        text.literal("\nIncomplete receipt (")?;
        text.literal(cause)?;
        text.literal(").")?;
        // An incomplete roster can identify a reconciled failure, never a pass or zero.
        let failure = if result.completion == Completion::FinishedTests
            && result.target_coverage == Coverage::Partial
        {
            let mut failed = None;
            for row in scan.iter(&result.targets) {
                let row = row.ok()?;
                if row.coverage == Coverage::Complete
                    && exact_in(row, name) == Some(TestOutcome::Failed)
                {
                    failed = Some(row);
                    break;
                }
            }
            failed
        } else {
            None
        };
        if let Some(row) = failure {
            text.literal("\n")?;
            word(&mut text, TokenKind::Value, &row.identity.target)?;
            if result.is_pinned_cargo_libtest() {
                executable_label(&mut text, &row.identity, scan)?;
            }
            // The live hook capture's executable label contains an internal
            // correlation digest. Its single reconciled row names the target.
            text.literal(": ")?;
            word(&mut text, TokenKind::Identifier, name)?;
            text.literal(" failed in this invocation.")?;
        } else {
            text.literal(" Execution of ")?;
            word(&mut text, TokenKind::Identifier, name)?;
            text.literal(" is unverified.")?;
        }
        return Some(text);
    }
    let (mut selected, mut executed, mut ignored) = (0u64, 0u64, 0u64);
    for row in scan.iter(&result.targets) {
        let row = row.ok()?;
        let (Some(s), Some(e), Some(i)) = (row.selected, row.executed, row.ignored) else {
            text.literal("\nIncomplete receipt (missing counts).")?;
            return Some(text);
        };
        selected += u64::from(s);
        executed += u64::from(e);
        ignored += u64::from(i);
    }
    text.literal("\nAcross ")?;
    word(
        &mut text,
        TokenKind::Value,
        &result.targets.len().to_string(),
    )?;
    text.literal(" executables: ")?;
    word(&mut text, TokenKind::Value, &selected.to_string())?;
    text.literal(" selected, ")?;
    word(&mut text, TokenKind::Value, &executed.to_string())?;
    text.literal(" executed, ")?;
    word(&mut text, TokenKind::Value, &ignored.to_string())?;
    text.literal(" ignored.")?;

    let mut named = false;
    for row in scan.iter(&result.targets) {
        let row = row.ok()?;
        let disposition = match exact_in(row, name) {
            Some(TestOutcome::Passed) if !edited => "executed (passed in this invocation)",
            Some(TestOutcome::Passed) => "executed",
            Some(TestOutcome::Failed) => "executed (failed in this invocation)",
            Some(TestOutcome::Ignored) => "ignored. Execution is unverified",
            None => continue,
        };
        named = true;
        text.literal("\n")?;
        word(&mut text, TokenKind::Value, &row.identity.package)?;
        text.literal("/")?;
        word(&mut text, TokenKind::Value, &row.identity.target)?;
        // This is the adapter's executable label. No file read is claimed.
        executable_label(&mut text, &row.identity, scan)?;
        text.literal(": ")?;
        word(&mut text, TokenKind::Identifier, name)?;
        text.literal(" ")?;
        text.literal(disposition)?;
        text.literal(".")?;
    }
    if !named {
        text.literal("\nExecution of ")?;
        word(&mut text, TokenKind::Identifier, name)?;
        text.literal(" is unverified.")?;
    }
    Some(text)
}

fn request<'a>(
    sessions: &'a Sessions,
    actor: &SessionKey,
    root: &str,
) -> Option<(TaskId, &'a str)> {
    let slot = sessions.task_slot(actor, TaskKind::TestReceipt, root)?;
    let TaskPayload::TestReceipt(name) = slot.payload else {
        return None;
    };
    Some((slot.id, name))
}

struct ReceiptEvent {
    state: Arc<State>,
    actor: SessionKey,
    ticket: Ticket,
    folder: Located,
    observation: Option<Box<CommandResultObservation>>,
    edits_at_start: u64,
    max_bytes: usize,
}

impl ReceiptEvent {
    fn prepare(
        self,
        scan: &ScanBudget<'_>,
    ) -> Option<(TaskId, DeliveryToken, VerifiedInvocationFact)> {
        let root = Path::new(&self.folder.root);
        let cwd = Path::new(&self.ticket.cwd);
        let directory = self
            .observation
            .as_ref()
            .map(|result| &result.execution_dir);
        let resolved = resolve_scope(self.folder.index.clone(), root, cwd, directory);
        scan.token().checkpoint().ok()?;
        let Some((scope, directory)) = resolved else {
            if let Ok(mut hooks) = self.state.agent_hooks.lock()
                && scan.token().checkpoint().is_ok()
                && hooks.sessions.ticket(&self.actor).as_ref() == Some(&self.ticket)
            {
                hooks.receipts.clear_actor(&self.actor, false);
                hooks.sessions.close_test_receipt(&self.actor);
            }
            return None;
        };
        let evidence = Evidence::open(root, scan.token(), READ_LIMITS).ok()?;
        if evidence.root_identity().ok()? != scope.identity {
            return None;
        }
        let directory_identity =
            evidence.directory_identity(directory.strip_prefix(evidence.root()).ok()?)?;
        let (slot, name, token, observation) = {
            let mut hooks = self.state.agent_hooks.lock().ok()?;
            scan.token().checkpoint().ok()?;
            let now = Instant::now();
            if hooks.sessions.ticket(&self.actor).as_ref() != Some(&self.ticket) {
                return None;
            }
            hooks.receipts.prune(now);
            hooks
                .receipts
                .retain_scope(&self.actor, self.ticket.generation, &scope);
            let current = self.observation.as_ref().map(|result| result.invocation_id);
            if let Some(invocation) = self.observation {
                hooks.receipts.insert(
                    Receipt {
                        actor: self.actor.clone(),
                        generation: self.ticket.generation,
                        scope: scope.clone(),
                        directory,
                        directory_identity,
                        invocation,
                    },
                    now,
                    self.edits_at_start,
                );
            }
            let (slot, name) = request(&hooks.sessions, &self.actor, &self.folder.root)?;
            scan.charge_matches(hooks.receipts.entries.len()).ok()?;
            let (token, result) = hooks.receipts.select(&self.actor, &scope, name, current)?;
            (slot, name.to_owned(), token, result)
        };
        let text = render(&observation, &name, token.edited, self.max_bytes, scan)?;
        let verified =
            evidence.verify_invocation_root(root, &token.directory, &token.directory_identity)?;
        let fact = text.finish_invocation(verified)?;
        scan.charge_bytes(fact.text().len()).ok()?;
        Some((slot, token, fact))
    }
}

/// Keep the receipt resolution future out of the shared Windows dispatcher frame.
#[inline(never)]
pub(super) fn after_event<'a>(
    cx: &'a Context<'_>,
    folder: &'a Located,
    extension: Option<&'a CommandResultExtension>,
    deadline: Instant,
) -> impl std::future::Future<Output = Option<HookReply>> + 'a {
    Box::pin(resolve_after_event(cx, folder, extension, deadline))
}

async fn resolve_after_event(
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
        Some(extension) => Some(Box::new(observed(extension)?.clone())),
        None => None,
    };
    let (gate, edits_at_start) = {
        let hooks = cx.state.agent_hooks.lock().ok()?;
        if hooks.sessions.ticket(cx.key).as_ref() != Some(ticket)
            || (observation.is_none()
                && (request(&hooks.sessions, cx.key, &folder.root).is_none()
                    || !hooks
                        .receipts
                        .has_actor(cx.key, ticket.generation, Instant::now())))
        {
            return None;
        }
        (hooks.generated.clone(), hooks.receipts.edits)
    };
    let mut work =
        Resolution::begin(&gate, format!("{:?}", cx.key), deadline, FALLBACK_RESERVE).ok()?;
    let cutoff = work.deadline();
    let event = ReceiptEvent {
        state: cx.state.clone(),
        actor: cx.key.clone(),
        ticket: ticket.clone(),
        folder: folder.clone(),
        observation,
        edits_at_start,
        max_bytes: cx.wording.max_bytes,
    };
    let (slot, token, fact) = work
        .blocking(SCAN_LIMITS, move |scan| event.prepare(scan))
        .await
        .ok()??;
    let reply = admit_receipt_after_read(cx, &token, fact, cutoff, |sessions| {
        request(sessions, cx.key, &folder.root).is_some_and(|(id, _)| id == slot)
    });
    (reply.reason != super::HookReason::Late).then_some(reply)
}

#[cfg(test)]
mod tests;
