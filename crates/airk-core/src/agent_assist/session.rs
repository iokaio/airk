// SPDX-License-Identifier: Apache-2.0
//! The session record kept by the service for each client session
//! (`docs/arbiter/back-to-rust.md` section 6.10, "The session record and the
//! hook adapter, session-aware"). Pure decisions over an injected clock: the
//! service owns the clock, the lock and the file. Contract: `CONTRACT.md`
//! decision A5.
//!
//! Two parts with different lifetimes: working state (the files and ranges the
//! agent read and edited, in memory only, one hour after the session's last
//! event) and the supplied-facts list (identifiers of what AIRK added; no
//! prompt text and no file content; 24 hours after the last event, kept in a
//! small state file). Both end at once when the client reports the session
//! ended. Caps apply as well as time; the oldest sessions go first.
use super::hook::{HookClient, Observation, PromptClues};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

#[cfg(test)]
mod foundation_tests;

pub const STATE_SCHEMA: &str = "airk.agent.sessions/1";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Policy {
    pub working_seconds: u64,
    pub supplied_seconds: u64,
    pub max_sessions: usize,
    pub max_facts: usize,
    pub max_paths: usize,
    /// Additions between two prompts of one session.
    pub request_budget: u32,
    /// Additions over one session.
    pub session_budget: u32,
}

impl From<&super::settings::AssistSettings> for Policy {
    fn from(settings: &super::settings::AssistSettings) -> Self {
        use super::settings::usize_of;
        Self {
            working_seconds: settings.session_working_seconds,
            supplied_seconds: settings.session_supplied_seconds,
            max_sessions: usize_of(settings.session_max),
            max_facts: usize_of(settings.session_max_facts),
            max_paths: usize_of(settings.session_max_paths),
            request_budget: u32::try_from(settings.budget_per_prompt).unwrap_or(u32::MAX),
            session_budget: u32::try_from(settings.budget_per_session).unwrap_or(u32::MAX),
        }
    }
}

impl Default for Policy {
    fn default() -> Self {
        Self {
            working_seconds: 3_600,
            supplied_seconds: 86_400,
            max_sessions: 256,
            max_facts: 512,
            max_paths: 2_048,
            request_budget: 6,
            session_budget: 60,
        }
    }
}

/// A session, or a sub-agent under its parent session.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SessionKey {
    pub client: HookClient,
    pub session: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub agent: Option<String>,
}

/// The transient N20 selectors extracted from a bounded prompt.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BehaviorScope {
    pub value: Option<String>,
    pub revision: Option<String>,
    pub identifiers: Vec<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Working {
    pub read: BTreeSet<String>,
    pub edited: BTreeSet<String>,
    /// Returned filenames and ranges qualified by working tree. Never serialized.
    observations: BTreeMap<(String, String), BTreeMap<u32, String>>,
    observation_lines: usize,
    /// Names and paths from the session's prompts (`hooks.prompt.useNames`).
    pub names: BTreeSet<String>,
    /// Bounded clues from the current prompt, kept in working memory only.
    pub clues: PromptClues,
    tasks: BTreeMap<TaskKind, ScopedTaskSlot>,
    /// N8's explicit fact-check request and the working root it was made in, open until the first edit.
    claim_check: Option<String>,
    /// N19's explicit definition request: the working root and the quoted term, open until the first edit.
    definition_check: Option<(String, String)>,
    /// N6's explicit proposal-review request and the working root it was made in, open until the first edit.
    proposal_check: Option<String>,
    /// N17's explicit prose-edit request and the working root it was made in, open until the first edit.
    prose_check: Option<String>,
    /// N34's explicit requirement-audit request and the working root it was made in, open until the first edit.
    requirement_audit: Option<String>,
    /// C8's explicit expectation-update request and the working root it was made in, open until the first edit.
    expectation_check: Option<String>,
    receipt_test: Option<String>,
    /// N20's bounded scope for this turn's working root, separate from ranking.
    profile_conditional_scope: Option<(String, BehaviorScope)>,
    /// N32's ordered selectors and authorized working root for the current prompt.
    change_handoff: Option<(String, PromptClues)>,
    /// N12 tag selectors for the authorized root and current prompt.
    release_notes: Option<(String, PromptClues)>,
    /// C9's explicit repair request, scoped to its working root before the first edit.
    contention_root: Option<String>,
    /// C6's explicit unit-fix request: the working root and the prompt's identifiers, open until
    /// the first edit.
    unit_fix: Option<(String, Vec<String>)>,
    review_change: Option<(String, PromptClues)>,
    review_closed: bool,
    release_readiness: Option<(String, PromptClues)>,
    /// C7's explicit diagnose request and its working root, open until the next turn or edit.
    diagnose_root: Option<String>,
    persisted_scope: Option<(String, Vec<String>)>,
    persisted_closed: Option<std::time::Instant>,
    /// N11's literal field and stable tag, bound to the pre-edit working root.
    api_declaration: Option<(String, String, Option<String>)>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Supplied {
    pub fact: String,
    pub at: u64,
    /// Marked before a compaction: the conversation may have lost it, so it may be given once more.
    #[serde(default)]
    pub possibly_forgotten: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Record {
    pub cwd: String,
    pub last_event: u64,
    pub working: Option<Working>,
    pub supplied: Vec<Supplied>,
    pub request_additions: u32,
    pub session_additions: u32,
    /// Bytes added since the last prompt, the map excluded.
    pub request_bytes: usize,
    /// The working state expired (or did not survive a restart) since the session began.
    pub expired: bool,
    /// Prompts seen by this record, in memory only: a result worked out before a newer prompt is
    /// dropped (decision A16).
    pub turn: u64,
    /// Which creation of this record this is, never reused in a service lifetime: a result worked
    /// out before the session ended and began again is dropped (decision A16).
    pub generation: u64,
}

/// What a delivery worked out outside the session lock was started against (decision A16).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Ticket {
    pub generation: u64,
    pub turn: u64,
    pub cwd: String,
}

/// The result of [`Sessions::admit`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Admission {
    /// Charged and recorded (or, for a shadow delivery, neither).
    Admitted,
    AlreadySupplied,
    BudgetSpent,
    /// A newer prompt, the session's end or another working folder since the ticket.
    Stale,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Decision {
    Supply,
    AlreadySupplied,
    BudgetSpent,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum TaskKind {
    ConfigurationLaunch,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TaskPayload {
    ConfigurationLaunch(&'static str),
}

impl TaskPayload {
    fn kind(&self) -> TaskKind {
        match self {
            Self::ConfigurationLaunch(_) => TaskKind::ConfigurationLaunch,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TaskId(u64);

#[derive(Clone, Debug, PartialEq, Eq)]
struct ScopedTaskSlot {
    id: TaskId,
    root: String,
    payload: TaskPayload,
}

pub struct TaskSlotRef<'a> {
    pub id: TaskId,
    pub payload: &'a TaskPayload,
}

#[derive(Clone, Copy)]
pub struct PromptPermit(u64);

#[derive(Clone, Debug)]
struct PendingPrompt {
    order: u64,
    cwd: String,
    ticket: Option<Ticket>,
    received: u64,
    tasks_open: bool,
}

pub struct TaskInstall<'a> {
    pub root: &'a str,
    pub payload: TaskPayload,
}

pub struct PromptUpdate<'a> {
    pub policy: &'a Policy,
    pub now: u64,
    pub ordinary_enabled: bool,
    pub tasks: Vec<TaskInstall<'a>>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PromptFinish {
    Stale,
    Ordinary,
    Tasks,
}

#[derive(Clone, Copy, Debug)]
pub enum TaskBoundary {
    Edit,
    Compact,
    Clear,
    End,
}

#[derive(Clone, Debug, Default)]
pub struct Sessions {
    records: BTreeMap<SessionKey, Record>,
    /// The next record generation (decision A16).
    next_generation: u64,
    next_hook_prompt: u64,
    pending_prompts: BTreeMap<SessionKey, PendingPrompt>,
    next_readiness_prompt: u64,
    pending_readiness: BTreeMap<SessionKey, u64>,
}

impl Sessions {
    /// Take before any folder lookup. A newer prompt invalidates its predecessor.
    pub fn begin_hook_prompt(
        &mut self,
        key: &SessionKey,
        cwd: &str,
        policy: &Policy,
        now: u64,
    ) -> Option<PromptPermit> {
        self.prune(policy, now);
        self.new_turn(key);
        if policy.max_sessions == 0 {
            return None;
        }
        while self.pending_prompts.len() >= policy.max_sessions {
            let oldest = self
                .pending_prompts
                .iter()
                .min_by_key(|(_, pending)| pending.order)?
                .0
                .clone();
            self.pending_prompts.remove(&oldest);
        }
        self.next_hook_prompt = self.next_hook_prompt.checked_add(1)?;
        self.pending_prompts.insert(
            key.clone(),
            PendingPrompt {
                order: self.next_hook_prompt,
                cwd: cwd.to_owned(),
                ticket: self.ticket(key),
                received: now,
                tasks_open: true,
            },
        );
        Some(PromptPermit(self.next_hook_prompt))
    }

    /// Consume the permit under the session lock. A stale prompt never mutates ordinary state.
    pub fn finish_hook_prompt(
        &mut self,
        key: &SessionKey,
        permit: PromptPermit,
        update: PromptUpdate<'_>,
    ) -> PromptFinish {
        if self
            .pending_prompts
            .get(key)
            .is_none_or(|pending| pending.order != permit.0)
        {
            return PromptFinish::Stale;
        }
        let pending = self
            .pending_prompts
            .remove(key)
            .expect("matched pending prompt");
        let same = match pending.ticket {
            Some(ticket) => self.ticket(key).as_ref() == Some(&ticket),
            None => self
                .records
                .get(key)
                .is_none_or(|record| record.turn == 0 && record.cwd == pending.cwd),
        };
        if !same || update.now.saturating_sub(pending.received) >= update.policy.working_seconds {
            return PromptFinish::Stale;
        }
        if !update.ordinary_enabled {
            return PromptFinish::Ordinary;
        }
        self.observe(update.policy, key, &pending.cwd, update.now);
        self.prompt(key);
        if !pending.tasks_open {
            return PromptFinish::Ordinary;
        }
        if let Some(working) = self
            .records
            .get_mut(key)
            .and_then(|record| record.working.as_mut())
        {
            for TaskInstall { root, payload } in update.tasks {
                working.tasks.insert(
                    payload.kind(),
                    ScopedTaskSlot {
                        id: TaskId(permit.0),
                        root: root.to_owned(),
                        payload,
                    },
                );
            }
        }
        PromptFinish::Tasks
    }

    pub fn task_boundary(&mut self, key: &SessionKey, boundary: TaskBoundary) {
        match boundary {
            TaskBoundary::Edit | TaskBoundary::Compact => {
                if let Some(pending) = self.pending_prompts.get_mut(key) {
                    pending.tasks_open = false;
                }
                if let Some(working) = self
                    .records
                    .get_mut(key)
                    .and_then(|record| record.working.as_mut())
                {
                    working.tasks.clear();
                }
            }
            TaskBoundary::End | TaskBoundary::Clear => {
                let applies = |actor: &SessionKey| {
                    actor.client == key.client
                        && actor.session == key.session
                        && (key.agent.is_none() || key.agent == actor.agent)
                };
                self.pending_prompts.retain(|actor, _| !applies(actor));
                for (actor, record) in self.records.iter_mut() {
                    if applies(actor)
                        && let Some(working) = &mut record.working
                    {
                        working.tasks.clear();
                    }
                }
            }
        }
    }

    pub fn task_slot(
        &self,
        key: &SessionKey,
        kind: TaskKind,
        root: &str,
    ) -> Option<TaskSlotRef<'_>> {
        let slot = self.records.get(key)?.working.as_ref()?.tasks.get(&kind)?;
        (slot.root == root).then_some(TaskSlotRef {
            id: slot.id,
            payload: &slot.payload,
        })
    }

    /// Note an event of this session at `now`, creating its record; expired and excess records go first.
    pub fn observe(
        &mut self,
        policy: &Policy,
        key: &SessionKey,
        cwd: &str,
        now: u64,
    ) -> &mut Record {
        self.prune(policy, now);
        if self
            .pending_prompts
            .get(key)
            .is_some_and(|pending| pending.cwd != cwd)
        {
            self.pending_prompts.remove(key);
        }
        if !self.records.contains_key(key)
            && self.records.len() >= policy.max_sessions
            && let Some(oldest) = self
                .records
                .iter()
                .min_by_key(|(k, r)| (r.last_event, (*k).clone()))
                .map(|(k, _)| k.clone())
        {
            self.records.remove(&oldest);
            self.pending_prompts.remove(&oldest);
        }
        let generation = self.next_generation;
        if !self.records.contains_key(key) {
            self.next_generation += 1;
        }
        let record = self.records.entry(key.clone()).or_insert_with(|| Record {
            cwd: cwd.to_owned(),
            last_event: now,
            working: None,
            supplied: Vec::new(),
            request_additions: 0,
            session_additions: 0,
            request_bytes: 0,
            expired: false,
            turn: 0,
            generation,
        });
        record.last_event = record.last_event.max(now);
        if record.cwd != cwd
            && let Some(working) = &mut record.working
        {
            working.tasks.clear();
        }
        record.cwd = cwd.to_owned();
        record.working.get_or_insert_with(Working::default);
        record
    }

    /// A new user prompt resets the per-request budget.
    pub fn prompt(&mut self, key: &SessionKey) {
        if let Some(record) = self.records.get_mut(key) {
            record.request_additions = 0;
            record.request_bytes = 0;
            record.turn = record.turn.wrapping_add(1);
            if let Some(working) = record.working.as_mut() {
                working.clues = PromptClues::default();
                working.receipt_test = None;
                working.change_handoff = None;
                working.release_notes = None;
                working.review_change = None;
            }
        }
    }

    pub fn note_paths(
        &mut self,
        policy: &Policy,
        key: &SessionKey,
        read: &[String],
        edited: &[String],
    ) {
        let Some(working) = self.records.get_mut(key).and_then(|r| r.working.as_mut()) else {
            return;
        };
        for (set, paths) in [(&mut working.read, read), (&mut working.edited, edited)] {
            for path in paths {
                if set.len() < policy.max_paths {
                    set.insert(path.clone());
                }
            }
        }
    }

    /// Returned paths and line fingerprints are independently bounded by the working path cap.
    pub fn note_observation(
        &mut self,
        policy: &Policy,
        key: &SessionKey,
        root: &str,
        new: Observation,
    ) {
        let Some(working) = self.records.get_mut(key).and_then(|r| r.working.as_mut()) else {
            return;
        };
        if !new.valid() {
            return;
        }
        let id = (root.to_owned(), new.path);
        if working.observations.len() >= policy.max_paths && !working.observations.contains_key(&id)
        {
            return;
        }
        let lines = working.observations.entry(id).or_default();
        if let Some(first) = new.first_line {
            for (offset, digest) in new.line_sha256.into_iter().enumerate() {
                let line = first + offset as u32;
                if let Some(old) = lines.get_mut(&line) {
                    *old = digest;
                } else if working.observation_lines < policy.max_paths {
                    lines.insert(line, digest);
                    working.observation_lines += 1;
                }
            }
        }
    }

    pub fn observed_live_range(
        &self,
        key: &SessionKey,
        root: &str,
        path: &str,
        first: u32,
        last: u32,
        source: &str,
    ) -> bool {
        if first == 0 || last < first {
            return false;
        }
        let Some(lines) = self
            .records
            .get(key)
            .and_then(|r| r.working.as_ref())
            .and_then(|w| w.observations.get(&(root.to_owned(), path.to_owned())))
        else {
            return false;
        };
        let count = (last - first) as usize + 1;
        if count > lines.len() {
            return false;
        }
        let mut source = source.split('\n').skip(first as usize - 1);
        (first..=last).all(|line| {
            lines.get(&line).is_some_and(|digest| {
                source
                    .next()
                    .is_some_and(|text| *digest == super::hook::line_sha256(text))
            })
        })
    }

    pub fn observed_path(&self, key: &SessionKey, root: &str, path: &str) -> bool {
        self.records
            .get(key)
            .and_then(|r| r.working.as_ref())
            .is_some_and(|w| {
                w.observations
                    .contains_key(&(root.to_owned(), path.to_owned()))
            })
    }

    /// A bounded snapshot of the returned lines in matching files under this root.
    pub fn matching_observations(
        &self,
        key: &SessionKey,
        root: &str,
        matches: impl Fn(&str) -> bool,
        max_paths: usize,
        max_lines: usize,
    ) -> BTreeMap<String, BTreeMap<u32, String>> {
        self.records
            .get(key)
            .and_then(|record| record.working.as_ref())
            .into_iter()
            .flat_map(|working| &working.observations)
            .filter(|((folder, path), _)| folder == root && matches(path))
            .take(max_paths)
            .map(|((_, path), lines)| {
                (
                    path.clone(),
                    lines
                        .iter()
                        .take(max_lines)
                        .map(|(line, digest)| (*line, digest.clone()))
                        .collect(),
                )
            })
            .collect()
    }

    pub fn forget_observations(&mut self, key: &SessionKey) {
        if let Some(working) = self.records.get_mut(key).and_then(|r| r.working.as_mut()) {
            working.observations.clear();
            working.observation_lines = 0;
            working.profile_conditional_scope = None;
            working.contention_root = None;
            working.api_declaration = None;
        }
    }

    pub fn forget_edited_ranges(&mut self, root: &str, paths: &[String]) {
        for record in self.records.values_mut() {
            if let Some(working) = &mut record.working {
                for path in paths {
                    if let Some(lines) = working
                        .observations
                        .remove(&(root.to_owned(), path.clone()))
                    {
                        working.observation_lines -= lines.len();
                    }
                }
            }
        }
    }

    pub fn set_clues(&mut self, key: &SessionKey, clues: &PromptClues) {
        if let Some(working) = self.records.get_mut(key).and_then(|r| r.working.as_mut()) {
            working.clues.clone_from(clues);
        }
    }

    pub fn close_configuration_launch(&mut self, key: &SessionKey) {
        if let Some(working) = self.records.get_mut(key).and_then(|r| r.working.as_mut()) {
            working.tasks.clear();
            working.claim_check = None;
            working.definition_check = None;
            working.unit_fix = None;
            working.proposal_check = None;
            working.requirement_audit = None;
            working.prose_check = None;
            working.expectation_check = None;
        }
    }

    /// Retain an explicit expectation-update request for the current worktree (decision A35).
    pub fn set_expectation_check(&mut self, key: &SessionKey, root: &str, clues: &PromptClues) {
        if let Some(working) = self.records.get_mut(key).and_then(|r| r.working.as_mut()) {
            working.expectation_check = clues.update_expectation().then(|| root.to_owned());
        }
    }

    pub fn expectation_check(&self, key: &SessionKey, root: &str) -> bool {
        self.records
            .get(key)
            .and_then(|record| record.working.as_ref())
            .and_then(|working| working.expectation_check.as_deref())
            == Some(root)
    }

    /// Retain an explicit prose-edit request for the current worktree (decision A31).
    pub fn set_prose_check(&mut self, key: &SessionKey, root: &str, clues: &PromptClues) {
        if let Some(working) = self.records.get_mut(key).and_then(|r| r.working.as_mut()) {
            working.prose_check = clues.edit_prose().then(|| root.to_owned());
        }
    }

    pub fn prose_check(&self, key: &SessionKey, root: &str) -> bool {
        self.records
            .get(key)
            .and_then(|record| record.working.as_ref())
            .and_then(|working| working.prose_check.as_deref())
            == Some(root)
    }

    /// Retain an explicit requirement-audit request for the current worktree (decision A33).
    pub fn set_requirement_audit(&mut self, key: &SessionKey, root: &str, clues: &PromptClues) {
        if let Some(working) = self.records.get_mut(key).and_then(|r| r.working.as_mut()) {
            working.requirement_audit = clues.audit_requirement().then(|| root.to_owned());
        }
    }

    pub fn requirement_audit(&self, key: &SessionKey, root: &str) -> bool {
        self.records
            .get(key)
            .and_then(|record| record.working.as_ref())
            .and_then(|working| working.requirement_audit.as_deref())
            == Some(root)
    }

    /// Retain an explicit proposal-review request for the current worktree (decision A28).
    pub fn set_proposal_check(&mut self, key: &SessionKey, root: &str, clues: &PromptClues) {
        if let Some(working) = self.records.get_mut(key).and_then(|r| r.working.as_mut()) {
            working.proposal_check = clues.review_proposal().then(|| root.to_owned());
        }
    }

    pub fn proposal_check(&self, key: &SessionKey, root: &str) -> bool {
        self.records
            .get(key)
            .and_then(|record| record.working.as_ref())
            .and_then(|working| working.proposal_check.as_deref())
            == Some(root)
    }

    /// Retain an explicit definition request for the current worktree (decision A27).
    pub fn set_definition_check(&mut self, key: &SessionKey, root: &str, clues: &PromptClues) {
        if let Some(working) = self.records.get_mut(key).and_then(|r| r.working.as_mut()) {
            working.definition_check = clues
                .define_term()
                .map(|term| (root.to_owned(), term.to_owned()));
        }
    }

    pub fn definition_check(&self, key: &SessionKey, root: &str) -> Option<&str> {
        let (worktree, term) = self
            .records
            .get(key)?
            .working
            .as_ref()?
            .definition_check
            .as_ref()?;
        (worktree == root).then_some(term.as_str())
    }

    /// Retain an explicit unit-fix request and the prompt's identifiers for the current worktree
    /// (decision A25).
    pub fn set_unit_fix(&mut self, key: &SessionKey, root: &str, clues: &PromptClues) {
        if let Some(working) = self.records.get_mut(key).and_then(|r| r.working.as_mut()) {
            working.unit_fix = clues
                .unit_fix()
                .then(|| (root.to_owned(), clues.identifiers.clone()));
        }
    }

    /// The prompt's identifiers when an explicit unit-fix request is open for `root`.
    pub fn unit_fix(&self, key: &SessionKey, root: &str) -> Option<&[String]> {
        let (worktree, identifiers) = self.records.get(key)?.working.as_ref()?.unit_fix.as_ref()?;
        (worktree == root).then_some(identifiers.as_slice())
    }

    /// Retain an explicit fact-check request for the current worktree (decision A20).
    pub fn set_claim_check(&mut self, key: &SessionKey, root: &str, clues: &PromptClues) {
        if let Some(working) = self.records.get_mut(key).and_then(|r| r.working.as_mut()) {
            working.claim_check = clues.fact_check().then(|| root.to_owned());
        }
    }

    pub fn claim_check(&self, key: &SessionKey, root: &str) -> bool {
        self.records
            .get(key)
            .and_then(|record| record.working.as_ref())
            .and_then(|working| working.claim_check.as_deref())
            == Some(root)
    }

    pub fn set_receipt_test(&mut self, key: &SessionKey, name: &str) {
        if let Some(working) = self.records.get_mut(key).and_then(|r| r.working.as_mut()) {
            working.receipt_test = Some(name.to_owned());
        }
    }

    /// Clear an actor's receipt purpose, including its subagents on a logical session reset.
    pub fn clear_receipt_intent(&mut self, key: &SessionKey, include_children: bool) {
        for (actor, record) in &mut self.records {
            if actor.client == key.client
                && actor.session == key.session
                && (actor.agent == key.agent || (include_children && key.agent.is_none()))
                && let Some(working) = &mut record.working
            {
                working.receipt_test = None;
            }
        }
    }

    pub fn receipt_test(&self, key: &SessionKey) -> Option<&str> {
        self.records.get(key)?.working.as_ref()?.receipt_test.as_deref()
    }

    pub fn set_profile_conditional_scope(
        &mut self,
        key: &SessionKey,
        root: &str,
        clues: &PromptClues,
    ) {
        if let Some(working) = self.records.get_mut(key).and_then(|r| r.working.as_mut()) {
            working.profile_conditional_scope = clues
                .profile_conditional_scope()
                .map(|scope| (root.to_owned(), scope));
        }
    }

    pub fn profile_conditional_scope(
        &self,
        key: &SessionKey,
        root: &str,
    ) -> Option<&BehaviorScope> {
        let (worktree, scope) = self
            .records
            .get(key)?
            .working
            .as_ref()?
            .profile_conditional_scope
            .as_ref()?;
        (worktree == root).then_some(scope)
    }

    /// Retain only a validated handoff request and bind it to the actual worktree.
    pub fn set_change_handoff(&mut self, key: &SessionKey, root: &str, clues: &PromptClues) {
        if clues.change_handoff().is_some()
            && let Some(working) = self.records.get_mut(key).and_then(|r| r.working.as_mut())
        {
            working.change_handoff = Some((root.to_owned(), clues.clone()));
        }
    }

    pub fn change_handoff(&self, key: &SessionKey, root: &str) -> Option<super::prompt::ChangeHandoff<'_>> {
        let (bound, clues) = self.records.get(key)?.working.as_ref()?.change_handoff.as_ref()?;
        (bound == root).then(|| clues.change_handoff()).flatten()
    }

    pub fn close_change_handoff(&mut self, key: &SessionKey) {
        if let Some(working) = self.records.get_mut(key).and_then(|r| r.working.as_mut()) {
            working.change_handoff = None;
        }
    }

    pub fn set_release_notes(&mut self, key: &SessionKey, root: &str, clues: &PromptClues) {
        if clues.release_notes().is_some()
            && let Some(working) = self.records.get_mut(key).and_then(|r| r.working.as_mut())
        {
            working.release_notes = Some((root.to_owned(), clues.clone()));
        }
    }

    pub fn release_notes(&self, key: &SessionKey, root: &str) -> Option<(&str, Option<&str>)> {
        let (bound, clues) = self.records.get(key)?.working.as_ref()?.release_notes.as_ref()?;
        (bound == root).then(|| clues.release_notes()).flatten()
    }

    pub fn close_release_notes(&mut self, key: &SessionKey) {
        if let Some(working) = self.records.get_mut(key).and_then(|r| r.working.as_mut()) {
            working.release_notes = None;
        }
    }

    pub fn set_contention_scope(&mut self, key: &SessionKey, root: &str, clues: &PromptClues) {
        if let Some(working) = self.records.get_mut(key).and_then(|r| r.working.as_mut()) {
            working.contention_root = clues.fixes_contended_write().then(|| root.to_owned());
        }
    }

    pub fn has_contention_scope(&self, key: &SessionKey, root: &str) -> bool {
        self.records
            .get(key)
            .and_then(|r| r.working.as_ref())
            .is_some_and(|working| working.contention_root.as_deref() == Some(root))
    }

    pub fn close_contention_scope(&mut self, key: &SessionKey) {
        if let Some(working) = self.records.get_mut(key).and_then(|r| r.working.as_mut()) {
            working.contention_root = None;
        }
    }

    /// Bind the ordered review selectors to the current worktree.
    pub fn set_review_change(&mut self, key: &SessionKey, root: &str, clues: &PromptClues) {
        if let Some(working) = self.records.get_mut(key).and_then(|r| r.working.as_mut())
            && !working.review_closed
        {
            working.review_change = clues.review_change().map(|_| (root.to_owned(), clues.clone()));
        }
    }

    pub fn review_change(&self, key: &SessionKey, root: &str) -> Option<(&str, &str)> {
        let (bound, clues) = self.records.get(key)?.working.as_ref()?.review_change.as_ref()?;
        (bound == root).then(|| clues.review_change()).flatten()
    }

    pub fn close_review_change(&mut self, key: &SessionKey) {
        if let Some(working) = self.records.get_mut(key).and_then(|r| r.working.as_mut()) {
            working.review_change = None;
            working.review_closed = true;
        }
    }

    /// A pending lookup cannot install a readiness request after its first edit.
    pub fn reserve_readiness(&mut self, key: &SessionKey, capacity: usize) -> Option<u64> {
        if capacity == 0 {
            return None;
        }
        if self.pending_readiness.len() > capacity {
            self.pending_readiness.clear();
        } else if self.pending_readiness.len() == capacity {
            let obsolete = self.pending_readiness.iter().min_by_key(|(_, stamp)| *stamp)?.0.clone();
            self.pending_readiness.remove(&obsolete);
        }
        self.next_readiness_prompt = self.next_readiness_prompt.checked_add(1)?;
        self.pending_readiness.insert(key.clone(), self.next_readiness_prompt);
        Some(self.next_readiness_prompt)
    }

    pub fn take_readiness(&mut self, key: &SessionKey, permit: Option<u64>) -> bool {
        if permit.is_none() || self.pending_readiness.get(key).copied() != permit {
            return false;
        }
        self.pending_readiness.remove(key);
        true
    }

    pub fn set_release_readiness(&mut self, key: &SessionKey, root: &str, clues: &PromptClues) {
        if clues.release_readiness().is_some()
            && let Some(working) = self.records.get_mut(key).and_then(|r| r.working.as_mut())
        {
            working.release_readiness = Some((root.to_owned(), clues.clone()));
        }
    }

    pub fn release_readiness(&self, key: &SessionKey, root: &str) -> Option<(&str, Option<&str>)> {
        let (bound, clues) = self.records.get(key)?.working.as_ref()?.release_readiness.as_ref()?;
        (bound == root).then(|| clues.release_readiness()).flatten()
    }

    pub fn close_release_readiness(&mut self, key: &SessionKey) {
        self.pending_readiness.remove(key);
        if let Some(working) = self.records.get_mut(key).and_then(|r| r.working.as_mut()) {
            working.release_readiness = None;
        }
    }

    pub fn clear_release_readiness(&mut self, key: &SessionKey) {
        let matches = |actor: &SessionKey| actor.client == key.client && actor.session == key.session
            && (key.agent.is_none() || actor.agent == key.agent);
        self.pending_readiness.retain(|actor, _| !matches(actor));
        for (actor, record) in &mut self.records {
            if matches(actor) && let Some(working) = &mut record.working {
                working.release_readiness = None;
            }
        }
    }

    /// Remember that this prompt asked to diagnose a failure in `root`.
    pub fn set_diagnose_root(&mut self, key: &SessionKey, root: &str, clues: &PromptClues) {
        if let Some(working) = self.records.get_mut(key).and_then(|r| r.working.as_mut()) {
            working.diagnose_root = clues.diagnoses().then(|| root.to_owned());
        }
    }

    pub fn diagnose_open(&self, key: &SessionKey, root: &str) -> bool {
        self.records
            .get(key)
            .and_then(|record| record.working.as_ref())
            .and_then(|working| working.diagnose_root.as_deref())
            == Some(root)
    }

    pub fn close_diagnose_root(&mut self, key: &SessionKey) {
        if let Some(working) = self.records.get_mut(key).and_then(|r| r.working.as_mut()) {
            working.diagnose_root = None;
        }
    }

    /// Retain encoding clues for the current worktree, unless an edit closed the prompt
    /// while its worktree lookup was pending.
    pub fn set_persisted_scope(
        &mut self,
        key: &SessionKey,
        root: &str,
        clues: &PromptClues,
        started: std::time::Instant,
    ) {
        if let Some(working) = self.records.get_mut(key).and_then(|r| r.working.as_mut())
            && working
                .persisted_closed
                .is_none_or(|closed| closed < started)
        {
            working.persisted_scope = clues
                .changes_encoding()
                .then(|| (root.to_owned(), clues.identifiers.clone()));
        }
    }

    pub fn persisted_scope(&self, key: &SessionKey, root: &str) -> Option<&[String]> {
        let (worktree, names) = self
            .records
            .get(key)?
            .working
            .as_ref()?
            .persisted_scope
            .as_ref()?;
        (worktree == root).then_some(names)
    }

    pub fn close_persisted_scope(&mut self, key: &SessionKey) {
        if let Some(working) = self.records.get_mut(key).and_then(|r| r.working.as_mut()) {
            working.persisted_scope = None;
            working.persisted_closed = Some(std::time::Instant::now());
        }
    }

    pub fn set_api_declaration(&mut self, key: &SessionKey, root: &str, clues: &PromptClues) {
        if let Some(working) = self.records.get_mut(key).and_then(|r| r.working.as_mut()) {
            working.api_declaration = clues
                .api_declaration()
                .map(|(field, tag)| (root.to_owned(), field.to_owned(), tag.map(str::to_owned)));
        }
    }

    pub fn api_declaration(&self, key: &SessionKey, root: &str) -> Option<(&str, Option<&str>)> {
        let (bound, field, tag) = self
            .records
            .get(key)?
            .working
            .as_ref()?
            .api_declaration
            .as_ref()?;
        (bound == root).then_some((field.as_str(), tag.as_deref()))
    }

    pub fn close_api_declaration(&mut self, key: &SessionKey) {
        if let Some(working) = self.records.get_mut(key).and_then(|r| r.working.as_mut()) {
            working.api_declaration = None;
        }
    }

    /// A prompt that is not otherwise handled still starts a new turn (decision A16).
    pub fn new_turn(&mut self, key: &SessionKey) {
        if let Some(record) = self.records.get_mut(key) {
            record.turn = record.turn.wrapping_add(1);
            if let Some(working) = &mut record.working {
                working.receipt_test = None;
                working.profile_conditional_scope = None;
                working.review_change = None;
                working.review_closed = false;
                working.persisted_scope = None;
            }
        }
        self.close_configuration_launch(key);
        self.close_change_handoff(key);
        self.close_release_notes(key);
        self.close_contention_scope(key);
        self.close_release_readiness(key);
        self.close_diagnose_root(key);
        self.close_api_declaration(key);
    }

    /// The turn and working folder a delivery is about to be worked out against.
    pub fn ticket(&self, key: &SessionKey) -> Option<Ticket> {
        self.records.get(key).map(|record| Ticket {
            generation: record.generation,
            turn: record.turn,
            cwd: record.cwd.clone(),
        })
    }

    /// Decide, charge and record one fact in a single step under the caller's lock: refused when
    /// the session moved on since `ticket`, when the fact was already given, when a budget, the
    /// bytes allowed before the next prompt or the fact list's capacity would be exceeded. With
    /// `record` false (shadow mode) the checks run and nothing is charged or recorded.
    #[allow(clippy::too_many_arguments)]
    pub fn admit(
        &mut self,
        policy: &Policy,
        key: &SessionKey,
        ticket: &Ticket,
        fact: &str,
        bytes: usize,
        max_prompt_bytes: usize,
        now: u64,
        record: bool,
    ) -> Admission {
        let admission = self.check_admission(policy, key, ticket, Some(fact), bytes, max_prompt_bytes);
        if admission == Admission::Admitted && record {
            self.supplied(policy, key, fact, now);
            self.add_bytes(key, bytes);
        }
        admission
    }

    /// Apply the same ticket and budgets without adding a persisted fact ID.
    /// The caller atomically deduplicates its transient fact under the state lock.
    pub fn admit_transient(
        &mut self,
        policy: &Policy,
        key: &SessionKey,
        ticket: &Ticket,
        bytes: usize,
        max_prompt_bytes: usize,
        record: bool,
    ) -> Admission {
        let admission = self.check_admission(policy, key, ticket, None, bytes, max_prompt_bytes);
        if admission == Admission::Admitted && record
            && let Some(session) = self.records.get_mut(key)
        {
            session.request_additions += 1;
            session.session_additions += 1;
            session.request_bytes = session.request_bytes.saturating_add(bytes);
        }
        admission
    }

    fn check_admission(
        &self,
        policy: &Policy,
        key: &SessionKey,
        ticket: &Ticket,
        fact: Option<&str>,
        bytes: usize,
        max_prompt_bytes: usize,
    ) -> Admission {
        let Some(current) = self.records.get(key) else {
            return Admission::Stale;
        };
        if current.generation != ticket.generation
            || current.turn != ticket.turn
            || current.cwd != ticket.cwd
            || current.working.is_none()
        {
            return Admission::Stale;
        }
        if fact.is_some_and(|fact| {
            current.supplied.iter().any(|item| item.fact == fact && !item.possibly_forgotten)
        }) {
            return Admission::AlreadySupplied;
        }
        let new_persistent = fact.is_some_and(|fact| !current.supplied.iter().any(|s| s.fact == fact));
        if current.request_additions >= policy.request_budget
            || current.session_additions >= policy.session_budget
            || current.request_bytes.saturating_add(bytes) > max_prompt_bytes
            || (new_persistent && current.supplied.len() >= policy.max_facts)
        {
            return Admission::BudgetSpent;
        }
        Admission::Admitted
    }

    /// Keep names from a prompt in the working state, within the path cap.
    pub fn note_names(&mut self, policy: &Policy, key: &SessionKey, names: &[String]) {
        let Some(working) = self.records.get_mut(key).and_then(|r| r.working.as_mut()) else {
            return;
        };
        for name in names {
            if working.names.len() < policy.max_paths {
                working.names.insert(name.clone());
            }
        }
    }

    /// Whether `fact` was ever added in this session, forgotten or not.
    pub fn was_supplied(&self, key: &SessionKey, fact: &str) -> bool {
        self.records
            .get(key)
            .is_some_and(|r| r.supplied.iter().any(|s| s.fact == fact))
    }

    /// Count bytes added since the last prompt.
    pub fn add_bytes(&mut self, key: &SessionKey, bytes: usize) {
        if let Some(record) = self.records.get_mut(key) {
            record.request_bytes = record.request_bytes.saturating_add(bytes);
        }
    }

    pub fn has_read(&self, key: &SessionKey, path: &str) -> bool {
        self.records
            .get(key)
            .and_then(|r| r.working.as_ref())
            .is_some_and(|w| w.read.contains(path))
    }

    /// Whether a fact may be added now: never twice (unless marked possibly forgotten), within budgets.
    pub fn decide(&self, policy: &Policy, key: &SessionKey, fact: &str) -> Decision {
        let Some(record) = self.records.get(key) else {
            return Decision::Supply;
        };
        if record
            .supplied
            .iter()
            .any(|s| s.fact == fact && !s.possibly_forgotten)
        {
            return Decision::AlreadySupplied;
        }
        if record.request_additions >= policy.request_budget
            || record.session_additions >= policy.session_budget
        {
            return Decision::BudgetSpent;
        }
        Decision::Supply
    }

    /// Record one delivery containing any number of fact IDs. Charge the budget once.
    pub fn supplied_batch(
        &mut self,
        policy: &Policy,
        key: &SessionKey,
        facts: &[String],
        now: u64,
    ) {
        self.record_delivery(policy, key, facts.iter().map(String::as_str), now);
    }

    pub fn supplied(&mut self, policy: &Policy, key: &SessionKey, fact: &str, now: u64) {
        self.record_delivery(policy, key, std::iter::once(fact), now);
    }

    fn record_delivery<'a>(
        &mut self,
        policy: &Policy,
        key: &SessionKey,
        facts: impl ExactSizeIterator<Item = &'a str>,
        now: u64,
    ) {
        if facts.len() == 0 {
            return;
        }
        let Some(record) = self.records.get_mut(key) else {
            return;
        };
        record.request_additions += 1;
        record.session_additions += 1;
        for fact in facts {
            if let Some(existing) = record.supplied.iter_mut().find(|s| s.fact == fact) {
                existing.at = now;
                existing.possibly_forgotten = false;
            } else if record.supplied.len() < policy.max_facts {
                record.supplied.push(Supplied {
                    fact: fact.to_owned(),
                    at: now,
                    possibly_forgotten: false,
                });
            }
        }
    }

    /// Before a compaction: earlier additions may be forgotten by the conversation, though the record keeps them.
    pub fn compacting(&mut self, key: &SessionKey) {
        if let Some(record) = self.records.get_mut(key) {
            for supplied in &mut record.supplied {
                supplied.possibly_forgotten = true;
            }
        }
    }

    /// The client reported the session ended: its record and its sub-agents' records end now.
    pub fn end(&mut self, key: &SessionKey) {
        self.task_boundary(key, TaskBoundary::End);
        self.clear_release_readiness(key);
        self.records.retain(|k, _| {
            !(k.client == key.client
                && k.session == key.session
                && (key.agent.is_none() || k.agent == key.agent))
        });
    }

    /// Clear one session (all its sub-agents) or, with `None`, every session.
    pub fn clear(&mut self, which: Option<(&HookClient, &str)>) -> usize {
        let before = self.records.len();
        self.pending_prompts.retain(|key, _| {
            which.is_some_and(|(client, session)| &key.client != client || key.session != session)
        });
        self.pending_readiness.retain(|key, _| which.is_some_and(|(client, session)| {
            &key.client != client || key.session != session
        }));
        match which {
            Some((client, session)) => self
                .records
                .retain(|k, _| !(&k.client == client && k.session == session)),
            None => self.records.clear(),
        }
        before - self.records.len()
    }

    /// Working state ends an hour after the last event; the whole record a day after it.
    pub fn prune(&mut self, policy: &Policy, now: u64) {
        self.pending_prompts
            .retain(|_, pending| now.saturating_sub(pending.received) < policy.working_seconds);
        self.records
            .retain(|_, record| now.saturating_sub(record.last_event) < policy.supplied_seconds);
        for record in self.records.values_mut() {
            if now.saturating_sub(record.last_event) >= policy.working_seconds
                && record.working.is_some()
            {
                record.working = None;
                record.expired = true;
            }
        }
    }

    pub fn get(&self, key: &SessionKey) -> Option<&Record> {
        self.records.get(key)
    }

    pub fn len(&self) -> usize {
        self.records.len()
    }

    pub fn is_empty(&self) -> bool {
        self.records.is_empty()
    }

    /// What may be written to the state file: keys, times and fact identifiers only.
    pub fn persisted(&self) -> PersistedSessions {
        PersistedSessions {
            schema: STATE_SCHEMA.into(),
            sessions: self
                .records
                .iter()
                .map(|(key, record)| PersistedSession {
                    key: key.clone(),
                    last_event: record.last_event,
                    supplied: record.supplied.clone(),
                })
                .collect(),
        }
    }

    /// A first prompt can take a permit before the service loads its persisted facts.
    pub fn install_restored(&mut self, mut restored: Self) {
        restored.next_hook_prompt = self.next_hook_prompt;
        restored.next_readiness_prompt = self.next_readiness_prompt;
        restored.pending_readiness = std::mem::take(&mut self.pending_readiness);
        *self = restored;
    }

    /// Restore the supplied-facts lists after a restart. Working state is never restored.
    pub fn restore(policy: &Policy, state: PersistedSessions, now: u64) -> anyhow::Result<Self> {
        anyhow::ensure!(
            state.schema == STATE_SCHEMA,
            "agent session state schema must be {STATE_SCHEMA}"
        );
        let mut sessions = Self::default();
        for (generation, session) in
            (0u64..).zip(state.sessions.into_iter().take(policy.max_sessions))
        {
            sessions.next_generation = generation + 1;
            let mut supplied = session.supplied;
            supplied.truncate(policy.max_facts);
            sessions.records.insert(
                session.key,
                Record {
                    cwd: String::new(),
                    last_event: session.last_event,
                    working: None,
                    supplied,
                    request_additions: 0,
                    session_additions: 0,
                    request_bytes: 0,
                    expired: true,
                    turn: 0,
                    generation,
                },
            );
        }
        sessions.prune(policy, now);
        Ok(sessions)
    }

    pub fn summaries(&self) -> Vec<SessionSummary> {
        self.records
            .iter()
            .map(|(key, record)| SessionSummary {
                key: key.clone(),
                cwd: record.cwd.clone(),
                last_event: record.last_event,
                working_state: record.working.is_some(),
                supplied: record.supplied.iter().map(|s| s.fact.clone()).collect(),
            })
            .collect()
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PersistedSessions {
    pub schema: String,
    pub sessions: Vec<PersistedSession>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PersistedSession {
    pub key: SessionKey,
    pub last_event: u64,
    pub supplied: Vec<Supplied>,
}

/// What `airkctl agents sessions` shows for one session.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SessionSummary {
    pub key: SessionKey,
    pub cwd: String,
    pub last_event: u64,
    pub working_state: bool,
    pub supplied: Vec<String>,
}

#[cfg(test)]
mod admission_tests {
    //! Decision A16: a delivery worked out outside the lock is admitted only against the turn and
    //! working folder it started in, once, within every budget, and recorded only when delivered.
    use super::*;

    fn key(session: &str) -> SessionKey {
        SessionKey {
            client: HookClient::ClaudeCode,
            session: session.into(),
            agent: None,
        }
    }

    fn started(policy: &Policy, sessions: &mut Sessions, key: &SessionKey) -> Ticket {
        sessions.observe(policy, key, "/work", 100);
        sessions.prompt(key);
        sessions.ticket(key).unwrap()
    }

    #[test]
    fn persisted_scope_is_root_bound_and_an_edit_fences_pending_prompts() {
        let mut sessions = Sessions::default();
        let key = key("encoding");
        started(&Policy::default(), &mut sessions, &key);
        let (_, clues) =
            crate::agent_assist::prompt::extract_prompt_with_detectors(
                "Change the WallTime encoding.", &[crate::agent_assist::prompt::PromptDetector::Encoding],
            );
        let opening = std::time::Instant::now();
        sessions.set_persisted_scope(&key, "/work", &clues, opening);
        assert_eq!(
            sessions.persisted_scope(&key, "/work"),
            Some(&["WallTime".to_owned()][..])
        );
        assert!(sessions.persisted_scope(&key, "/other").is_none());
        sessions.close_persisted_scope(&key);
        sessions.set_persisted_scope(&key, "/work", &clues, opening);
        assert!(sessions.persisted_scope(&key, "/work").is_none());
    }

    #[test]
    fn receipt_transient_admission_shares_budgets_without_persisting_fact_keys() {
        let policy = Policy { request_budget: 1, ..Policy::default() };
        let mut sessions = Sessions::default();
        let k = key("receipt");
        let ticket = started(&policy, &mut sessions, &k);
        sessions.set_receipt_test(&k, "tests::example");
        assert_eq!(sessions.receipt_test(&k), Some("tests::example"));
        let saved = sessions.persisted();
        assert_eq!(
            sessions.admit_transient(&policy, &k, &ticket, 100, 500, false),
            Admission::Admitted
        );
        assert_eq!(sessions.get(&k).unwrap().request_bytes, 0);
        assert_eq!(
            sessions.admit_transient(&policy, &k, &ticket, 100, 500, true),
            Admission::Admitted
        );
        assert_eq!(sessions.get(&k).unwrap().request_bytes, 100);
        assert_eq!(sessions.persisted(), saved);
        assert_eq!(
            sessions.admit_transient(&policy, &k, &ticket, 1, 500, true),
            Admission::BudgetSpent
        );
        let child = SessionKey { agent: Some("child".into()), ..k.clone() };
        sessions.observe(&policy, &child, "/work", 100);
        sessions.set_receipt_test(&child, "tests::child");
        sessions.clear_receipt_intent(&k, true);
        assert!(sessions.receipt_test(&k).is_none());
        assert!(sessions.receipt_test(&child).is_none());
        sessions.set_receipt_test(&k, "tests::example");
        sessions.new_turn(&k);
        assert!(sessions.receipt_test(&k).is_none());
        assert_eq!(
            sessions.admit_transient(&policy, &k, &ticket, 1, 500, true),
            Admission::Stale
        );
    }

    #[test]
    fn simultaneous_reads_deliver_a_fact_once() {
        let policy = Policy::default();
        let mut sessions = Sessions::default();
        let k = key("same-turn");
        let first = started(&policy, &mut sessions, &k);
        let second = sessions.ticket(&k).unwrap();
        assert_eq!(
            sessions.admit(
                &policy,
                &k,
                &first,
                "generated:i:a.cs",
                100,
                8_000,
                101,
                true
            ),
            Admission::Admitted
        );
        assert_eq!(
            sessions.admit(
                &policy,
                &k,
                &second,
                "generated:i:a.cs",
                100,
                8_000,
                101,
                true
            ),
            Admission::AlreadySupplied
        );
        let record = sessions.get(&k).unwrap();
        assert_eq!((record.request_additions, record.request_bytes), (1, 100));
        assert_eq!(
            record
                .supplied
                .iter()
                .filter(|s| s.fact == "generated:i:a.cs")
                .count(),
            1
        );
    }

    #[test]
    fn a_new_prompt_a_session_end_or_another_folder_drops_the_result_uncharged() {
        let policy = Policy::default();
        let mut sessions = Sessions::default();
        let k = key("turns");
        let ticket = started(&policy, &mut sessions, &k);
        sessions.prompt(&k);
        assert_eq!(
            sessions.admit(
                &policy,
                &k,
                &ticket,
                "generated:i:a.cs",
                10,
                8_000,
                101,
                true
            ),
            Admission::Stale
        );
        assert_eq!(sessions.get(&k).unwrap().request_additions, 0);
        assert!(!sessions.was_supplied(&k, "generated:i:a.cs"));
        let ticket = sessions.ticket(&k).unwrap();
        sessions.observe(&policy, &k, "/elsewhere", 102);
        assert_eq!(
            sessions.admit(
                &policy,
                &k,
                &ticket,
                "generated:i:a.cs",
                10,
                8_000,
                102,
                true
            ),
            Admission::Stale
        );
        let ticket = sessions.ticket(&k).unwrap();
        sessions.end(&k);
        assert_eq!(
            sessions.admit(
                &policy,
                &k,
                &ticket,
                "generated:i:a.cs",
                10,
                8_000,
                103,
                true
            ),
            Admission::Stale
        );
    }

    #[test]
    fn budgets_bytes_and_a_full_fact_list_refuse_without_recording() {
        let policy = Policy {
            request_budget: 1,
            max_facts: 8,
            ..Policy::default()
        };
        let mut sessions = Sessions::default();
        let k = key("budgets");
        let ticket = started(&policy, &mut sessions, &k);
        // The bytes still allowed before the next prompt.
        assert_eq!(
            sessions.admit(
                &policy,
                &k,
                &ticket,
                "generated:i:a.cs",
                900,
                800,
                101,
                true
            ),
            Admission::BudgetSpent
        );
        assert_eq!(
            sessions.admit(
                &policy,
                &k,
                &ticket,
                "generated:i:a.cs",
                100,
                800,
                101,
                true
            ),
            Admission::Admitted
        );
        // The per-prompt budget of one addition is now spent.
        assert_eq!(
            sessions.admit(
                &policy,
                &k,
                &ticket,
                "generated:i:b.cs",
                100,
                800,
                101,
                true
            ),
            Admission::BudgetSpent
        );
        // A full fact list cannot record a new fact, so nothing is added.
        let full = key("full");
        started(&policy, &mut sessions, &full);
        for n in 0..8 {
            sessions.supplied(&policy, &full, &format!("old:{n}"), 100);
        }
        sessions.prompt(&full);
        let ticket = sessions.ticket(&full).unwrap();
        assert_eq!(
            sessions.admit(
                &policy,
                &full,
                &ticket,
                "generated:i:a.cs",
                10,
                8_000,
                101,
                true
            ),
            Admission::BudgetSpent
        );
        assert!(!sessions.was_supplied(&full, "generated:i:a.cs"));
    }

    #[test]
    fn shadow_admission_charges_and_records_nothing() {
        let policy = Policy::default();
        let mut sessions = Sessions::default();
        let k = key("shadow");
        let ticket = started(&policy, &mut sessions, &k);
        assert_eq!(
            sessions.admit(
                &policy,
                &k,
                &ticket,
                "generated:i:a.cs",
                10,
                8_000,
                101,
                false
            ),
            Admission::Admitted
        );
        let record = sessions.get(&k).unwrap();
        assert_eq!((record.request_additions, record.request_bytes), (0, 0));
        assert!(!sessions.was_supplied(&k, "generated:i:a.cs"));
        // So a later real delivery is still possible.
        assert_eq!(
            sessions.admit(
                &policy,
                &k,
                &ticket,
                "generated:i:a.cs",
                10,
                8_000,
                101,
                true
            ),
            Admission::Admitted
        );
    }

    #[test]
    fn a_session_that_ended_and_began_again_refuses_older_tickets() {
        let policy = Policy::default();
        let mut sessions = Sessions::default();
        let k = key("again");
        let old = started(&policy, &mut sessions, &k);
        sessions.end(&k);
        // The same client session begins again in the same folder and reaches the same turn.
        let fresh = started(&policy, &mut sessions, &k);
        assert_eq!(
            (old.turn, old.cwd.as_str()),
            (fresh.turn, fresh.cwd.as_str())
        );
        assert_ne!(old.generation, fresh.generation);
        assert_eq!(
            sessions.admit(
                &policy,
                &k,
                &old,
                "generated:i:r:a.cs",
                10,
                8_000,
                101,
                true
            ),
            Admission::Stale
        );
        assert_eq!(
            sessions.admit(
                &policy,
                &k,
                &fresh,
                "generated:i:r:a.cs",
                10,
                8_000,
                101,
                true
            ),
            Admission::Admitted
        );
    }

    #[test]
    fn a_prompt_handled_only_as_a_new_turn_still_refuses_older_tickets() {
        let policy = Policy::default();
        let mut sessions = Sessions::default();
        let k = key("disabled-prompt");
        let ticket = started(&policy, &mut sessions, &k);
        sessions.new_turn(&k);
        assert_eq!(
            sessions.admit(
                &policy,
                &k,
                &ticket,
                "generated:i:r:a.cs",
                10,
                8_000,
                101,
                true
            ),
            Admission::Stale
        );
    }

    #[test]
    fn handoff_only_applies_to_the_admitted_turn_and_worktree() {
        let mut sessions = Sessions::default();
        let key = key("handoff");
        let policy = Policy::default();
        sessions.observe(&policy, &key, "/repo", 1);
        let (_, clues) = crate::agent_assist::hook::extract_prompt_with_detectors(
            "Prepare a change handoff from refs/heads/base to refs/heads/main",
            &[crate::agent_assist::hook::PromptDetector::ChangeHandoff],
        );
        sessions.set_change_handoff(&key, "/repo", &clues);
        assert!(sessions.change_handoff(&key, "/repo").is_some());
        assert!(sessions.change_handoff(&key, "/other").is_none());
        let ticket = sessions.ticket(&key).unwrap();
        assert_eq!(sessions.admit(&policy, &key, &ticket, "n32:fact", 120, 200, 1, true), Admission::Admitted);
        assert_eq!(sessions.admit(&policy, &key, &ticket, "n32:fact", 120, 200, 1, true), Admission::AlreadySupplied);
        sessions.new_turn(&key);
        assert!(sessions.change_handoff(&key, "/repo").is_none());
        assert_eq!(sessions.admit(&policy, &key, &ticket, "n32:old-turn", 20, 200, 2, true), Admission::Stale);
        assert!(!sessions.was_supplied(&key, "n32:old-turn"));
    }
}
