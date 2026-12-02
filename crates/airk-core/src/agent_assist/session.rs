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
use super::hook::{
    EvidenceCandidate, EvidenceSource, HookClient, MAX_EVENT_PATHS, MAX_OBSERVED_LINES,
    Observation, PromptClues, intent::RequestIntents,
};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet, VecDeque};

#[cfg(test)]
mod foundation_tests;

pub const STATE_SCHEMA: &str = "airk.agent.sessions/1";

fn same_session_path(left: &str, right: &str) -> bool {
    left == right || cfg!(windows) && super::locate::same_path(left, right, true)
}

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

/// One compared pair of an explicit N25 benchmark question: the backticked row it names and two
/// `(number, unit)` values, in prompt order (decision A52).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MeasurePair {
    pub row: String,
    pub values: [(String, String); 2],
}

/// The pairs and the prompt's other context numbers (versions, runtimes, years).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MeasureScope {
    pub pairs: Vec<MeasurePair>,
    pub terms: Vec<String>,
}

/// The transient N20 selectors extracted from a bounded prompt.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BehaviorScope {
    pub value: Option<String>,
    pub revision: Option<String>,
    pub identifiers: Vec<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct ResearchReads {
    paths: BTreeMap<(String, String), BTreeMap<u32, String>>,
    line_count: usize,
    generation: u64,
    incomplete: bool,
}

pub struct ResearchReadSnapshot {
    pub lines: BTreeMap<String, BTreeMap<u32, String>>,
    pub generation: u64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct ObservedLine {
    digest: String,
    turn: u64,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Working {
    pub read: BTreeSet<String>,
    pub edited: BTreeSet<String>,
    /// Returned filenames and ranges qualified by working tree. Never serialized.
    observations: BTreeMap<(String, String), BTreeMap<u32, ObservedLine>>,
    observation_lines: usize,
    /// Last turn in which the observation cap prevented recording a path or line.
    observation_limit_turn: Option<u64>,
    evidence: VecDeque<(String, EvidenceCandidate)>,
    activation: Option<(String, RequestIntents)>,
    research_reads: ResearchReads,
    /// Names and paths from the session's prompts (`hooks.prompt.useNames`).
    pub names: BTreeSet<String>,
    /// Bounded clues from the current prompt, kept in working memory only.
    pub clues: PromptClues,
    tasks: BTreeMap<TaskKind, ScopedTaskSlot>,
    /// C7's explicit diagnose request and its working root, open until the next turn or edit.
    diagnose_root: Option<String>,
}

impl Working {
    fn clear_activation(&mut self) {
        self.activation = None;
        self.evidence
            .retain(|(_, item)| item.source != EvidenceSource::PromptPath);
    }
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
    ChangeHandoff,
    /// C6 (A25): an explicit unit-fix request.
    UnitFix,
    RequirementAudit,
    Contention,
    MeasureComparison,
    DocLinkRepair,
    ProfileConditionals,
    /// C8 (A35): an explicit request to update a failing expectation.
    ExpectationUpdate,
    /// N13 (A43): an explicit upgrade-guide request.
    UpgradeGuide,
    /// N30 (A44): an explicit QA matrix request.
    TestMatrix,
    DependencyTarget,
    Reproduction,
    /// N42 (A61): an explicit demo request and its audience constraints.
    DemoCheckpoints,
    ReleaseNotes,
    ReleaseReadiness,
    ReviewChange,
    ReportReconciliation,
    /// A21: an exact test requested for an invocation receipt.
    TestReceipt,
    OptionEvidence,
    DataHandling,
    AcceptanceReview,
    /// N4 (A67): an explicit rollout or compatibility review.
    RolloutReview,
    ClaimCheck,
    Definition,
    ProposalCheck,
    ProseEdit,
    /// C5 (A34): an explicit request to change a persisted encoding.
    PersistedEncoding,
    /// N26 (A39): an explicit request to draft a support answer for one product version.
    SupportAnswer,
    ContributorOnboarding,
    /// N37 (A53): an explicit request to summarize decisions or action items.
    SpeakerAttribution,
    ApiDeclaration,
    Tutorial,
    /// N38 (A48): an explicit request to brief a named audience.
    MeasureCaption,
    /// N39 (A54): an explicit accessibility review.
    Accessibility,
    /// N24 (A58): an explicit timeline request.
    Timeline,
    /// N35 (A50): an explicit research-synthesis request.
    Research,
    RestoreReverted,
    FindingReview,
    PlanCheck,
}

/// N40 (A38): the numeric source accepted earlier in this turn, as the exact returned lines.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HeldReport {
    pub path: String,
    /// Line numbers and their SHA-256 digests, as returned by that read.
    pub lines: Vec<(u32, String)>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TaskPayload {
    Tutorial(TutorialRequest),
    ConfigurationLaunch(String),
    ChangeHandoff(HandoffRequest),
    /// The prompt's identifiers, which link a field when several are returned.
    UnitFix(Vec<String>),
    /// N34's explicit requirement-audit request.
    RequirementAudit,
    Contention,
    /// N25's compared pairs (A52).
    MeasureComparison(MeasureScope),
    DocLinkRepair,
    ProfileConditionals(BehaviorScope),
    ExpectationUpdate,
    ClaimCheck,
    Definition(String),
    ProposalCheck,
    /// The one Markdown file the prompt names for the rewrite.
    ProseEdit(String),
    UpgradeGuide {
        from: String,
        to: String,
    },
    TestMatrix,
    DependencyTarget {
        selector: String,
        package: Option<String>,
        file: Option<String>,
    },
    Reproduction(String),
    /// The closed audience codes of the request, such as `no-cloud-account`.
    DemoCheckpoints(Vec<String>),
    ReleaseNotes(ReleaseNotesRequest),
    ReleaseReadiness(ReadinessRequest),
    ReviewChange {
        base: String,
        head: String,
    },
    ReportReconciliation(Option<HeldReport>),
    TestReceipt(String),
    OptionEvidence(Vec<String>),
    /// N5's one named field (`Type.field` or a snake_case name), decision A37.
    DataHandling(String),
    /// N3's explicit request to review a change against its requirement.
    AcceptanceReview,
    /// N29's explicit request to plan an implementation from a plan or contract document.
    PlanCheck,
    FindingReview(FindingReviewRequest),
    RestoreReverted(String),
    /// The two versions of an N4 rollout review, in request order.
    RolloutReview([String; 2]),
    PersistedEncoding(Vec<String>),
    /// The requested product version and the first search term.
    SupportAnswer {
        version: String,
        term: Option<String>,
    },
    ContributorOnboarding(Option<String>),
    SpeakerAttribution,
    ApiDeclaration {
        field: String,
        tag: Option<String>,
    },
    MeasureCaption,
    Accessibility,
    Timeline,
    Research,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReadinessRequest {
    pub candidate: String,
    pub rollback: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReleaseNotesRequest {
    pub release: String,
    pub previous: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FindingReviewRequest {
    pub base: String,
    pub head: String,
    pub witness: String,
    pub receipt: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HandoffRequest {
    pub base: String,
    pub head: String,
    pub handoff: Option<String>,
    pub receipts: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TutorialRequest {
    pub tag: String,
    pub script: Option<Observation>,
    pub guide: Option<Observation>,
}

impl TaskPayload {
    pub fn finding_review(clues: &PromptClues) -> Option<Self> {
        let (base, head, witness, receipt) = clues.finding_review()?;
        Some(Self::FindingReview(FindingReviewRequest {
            base: base.to_owned(),
            head: head.to_owned(),
            witness: witness.to_owned(),
            receipt: receipt.map(str::to_owned),
        }))
    }

    pub fn change_handoff(clues: &PromptClues) -> Option<Self> {
        let (base, head, handoff, receipts) = clues.change_handoff()?;
        Some(Self::ChangeHandoff(HandoffRequest {
            base: base.to_owned(),
            head: head.to_owned(),
            handoff: handoff.map(str::to_owned),
            receipts: receipts.to_vec(),
        }))
    }

    pub fn release_notes(clues: &PromptClues) -> Option<Self> {
        let (release, previous) = clues.release_notes()?;
        Some(Self::ReleaseNotes(ReleaseNotesRequest {
            release: release.to_owned(),
            previous: previous.map(str::to_owned),
        }))
    }

    pub fn release_readiness(clues: &PromptClues) -> Option<Self> {
        let (candidate, rollback) = clues.release_readiness()?;
        Some(Self::ReleaseReadiness(ReadinessRequest {
            candidate: candidate.to_owned(),
            rollback: rollback.map(str::to_owned),
        }))
    }

    fn kind(&self) -> TaskKind {
        match self {
            Self::ConfigurationLaunch(_) => TaskKind::ConfigurationLaunch,
            Self::ChangeHandoff(_) => TaskKind::ChangeHandoff,
            Self::UnitFix(_) => TaskKind::UnitFix,
            Self::RequirementAudit => TaskKind::RequirementAudit,
            Self::Timeline => TaskKind::Timeline,
            Self::Research => TaskKind::Research,
            Self::Contention => TaskKind::Contention,
            Self::MeasureComparison(_) => TaskKind::MeasureComparison,
            Self::DocLinkRepair => TaskKind::DocLinkRepair,
            Self::ProfileConditionals(_) => TaskKind::ProfileConditionals,
            Self::ExpectationUpdate => TaskKind::ExpectationUpdate,
            Self::UpgradeGuide { .. } => TaskKind::UpgradeGuide,
            Self::TestMatrix => TaskKind::TestMatrix,
            Self::DependencyTarget { .. } => TaskKind::DependencyTarget,
            Self::Reproduction(_) => TaskKind::Reproduction,
            Self::DemoCheckpoints(_) => TaskKind::DemoCheckpoints,
            Self::ReleaseNotes(_) => TaskKind::ReleaseNotes,
            Self::ReleaseReadiness(_) => TaskKind::ReleaseReadiness,
            Self::ReviewChange { .. } => TaskKind::ReviewChange,
            Self::ReportReconciliation(_) => TaskKind::ReportReconciliation,
            Self::TestReceipt(_) => TaskKind::TestReceipt,
            Self::OptionEvidence(_) => TaskKind::OptionEvidence,
            Self::RestoreReverted(_) => TaskKind::RestoreReverted,
            Self::DataHandling(_) => TaskKind::DataHandling,
            Self::AcceptanceReview => TaskKind::AcceptanceReview,
            Self::FindingReview(_) => TaskKind::FindingReview,
            Self::RolloutReview(_) => TaskKind::RolloutReview,
            Self::ClaimCheck => TaskKind::ClaimCheck,
            Self::Definition(_) => TaskKind::Definition,
            Self::ProposalCheck => TaskKind::ProposalCheck,
            Self::ProseEdit(_) => TaskKind::ProseEdit,
            Self::PersistedEncoding(_) => TaskKind::PersistedEncoding,
            Self::SupportAnswer { .. } => TaskKind::SupportAnswer,
            Self::ContributorOnboarding(_) => TaskKind::ContributorOnboarding,
            Self::SpeakerAttribution => TaskKind::SpeakerAttribution,
            Self::ApiDeclaration { .. } => TaskKind::ApiDeclaration,
            Self::Tutorial(_) => TaskKind::Tutorial,
            Self::MeasureCaption => TaskKind::MeasureCaption,
            Self::Accessibility => TaskKind::Accessibility,
            Self::PlanCheck => TaskKind::PlanCheck,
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
    /// The session turn the slot was installed in (A58 binds evidence to it).
    turn: u64,
}

pub struct TaskSlotRef<'a> {
    pub id: TaskId,
    pub payload: &'a TaskPayload,
    pub turn: u64,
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
            None => self.records.get(key).is_none_or(|record| {
                record.turn == 0 && same_session_path(&record.cwd, &pending.cwd)
            }),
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
        if let Some(record) = self.records.get_mut(key) {
            let turn = record.turn;
            if let Some(working) = record.working.as_mut() {
                for TaskInstall { root, payload } in update.tasks {
                    working.tasks.insert(
                        payload.kind(),
                        ScopedTaskSlot {
                            id: TaskId(permit.0),
                            root: root.to_owned(),
                            payload,
                            turn,
                        },
                    );
                }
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

    /// Replace the payload of a task slot of the same kind, root and identity (A38).
    pub fn replace_task_payload(
        &mut self,
        key: &SessionKey,
        root: &str,
        id: TaskId,
        payload: TaskPayload,
    ) -> bool {
        let Some(slot) = self
            .records
            .get_mut(key)
            .and_then(|record| record.working.as_mut())
            .and_then(|working| working.tasks.get_mut(&payload.kind()))
        else {
            return false;
        };
        if slot.root != root || slot.id != id {
            return false;
        }
        slot.payload = payload;
        true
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
            turn: slot.turn,
        })
    }

    /// Keep the latest unambiguous read of each kind in the current tutorial slot.
    pub fn note_tutorial_reads(
        &mut self,
        key: &SessionKey,
        root: &str,
        script: Option<&Observation>,
        guide: Option<&Observation>,
    ) -> Option<()> {
        let slot = self
            .records
            .get_mut(key)?
            .working
            .as_mut()?
            .tasks
            .get_mut(&TaskKind::Tutorial)?;
        if slot.root != root {
            return None;
        }
        let TaskPayload::Tutorial(request) = &mut slot.payload else {
            return None;
        };
        if let Some(script) = script {
            request.script = Some(script.clone());
        }
        if let Some(guide) = guide {
            request.guide = Some(guide.clone());
        }
        Some(())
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
            .is_some_and(|pending| !same_session_path(&pending.cwd, cwd))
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
        if !same_session_path(&record.cwd, cwd) {
            if let Some(working) = &mut record.working {
                working.tasks.clear();
            }
            record.cwd = cwd.to_owned();
        }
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
                working.clear_activation();
                working.tasks.remove(&TaskKind::TestReceipt);
                working.research_reads = ResearchReads::default();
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
        let Some(record) = self.records.get_mut(key) else {
            return;
        };
        let turn = record.turn;
        let Some(working) = record.working.as_mut() else {
            return;
        };
        if !new.valid() {
            return;
        }
        let id = (root.to_owned(), new.path);
        if working.observations.len() >= policy.max_paths && !working.observations.contains_key(&id)
        {
            working.observation_limit_turn = Some(turn);
            return;
        }
        let lines = working.observations.entry(id).or_default();
        if let Some(first) = new.first_line {
            for (offset, digest) in new.line_sha256.into_iter().enumerate() {
                let line = first + offset as u32;
                let observed = ObservedLine { digest, turn };
                if let Some(old) = lines.get_mut(&line) {
                    *old = observed;
                } else if working.observation_lines < policy.max_paths {
                    lines.insert(line, observed);
                    working.observation_lines += 1;
                } else {
                    working.observation_limit_turn = Some(turn);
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
        let Some(working) = self.records.get(key).and_then(|r| r.working.as_ref()) else {
            return false;
        };
        let observations: Vec<_> = working
            .observations
            .iter()
            .filter_map(|((folder, observed), lines)| {
                (same_session_path(folder, root) && same_session_path(observed, path))
                    .then_some(lines)
            })
            .collect();
        let count = (last - first) as usize + 1;
        if count > observations.iter().map(|lines| lines.len()).sum::<usize>() {
            return false;
        }
        let mut source = source.split('\n').skip(first as usize - 1);
        (first..=last).all(|line| {
            source.next().is_some_and(|text| {
                let expected = super::hook::line_sha256(text);
                observations
                    .iter()
                    .any(|lines| lines.get(&line).is_some_and(|item| item.digest == expected))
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
                        .map(|(line, item)| (*line, item.digest.clone()))
                        .collect(),
                )
            })
            .collect()
    }

    /// A bounded snapshot of lines returned in turn `since` or later (A58).
    /// A session observation cap reached in those turns leaves the evidence incomplete.
    pub fn observations_since(
        &self,
        key: &SessionKey,
        root: &str,
        since: u64,
        matches: impl Fn(&str) -> bool,
        max_paths: usize,
        max_lines: usize,
    ) -> Option<BTreeMap<String, BTreeMap<u32, String>>> {
        let working = self.records.get(key)?.working.as_ref()?;
        if working
            .observation_limit_turn
            .is_some_and(|turn| turn >= since)
        {
            return None;
        }
        Some(
            working
                .observations
                .iter()
                .filter(|((folder, path), _)| folder == root && matches(path))
                .filter_map(|((_, path), lines)| {
                    let mut current = lines
                        .iter()
                        .filter(|(_, item)| item.turn >= since)
                        .peekable();
                    current.peek()?;
                    Some((
                        path.clone(),
                        current
                            .take(max_lines)
                            .map(|(line, item)| (*line, item.digest.clone()))
                            .collect(),
                    ))
                })
                .take(max_paths)
                .collect(),
        )
    }

    /// Keep fingerprints returned by actual reads in this request. A conflict or truncated
    /// observation makes the synthesis ineligible.
    pub fn note_research_read(
        &mut self,
        policy: &Policy,
        key: &SessionKey,
        root: &str,
        new: &Observation,
    ) {
        let Some(working) = self.records.get_mut(key).and_then(|r| r.working.as_mut()) else {
            return;
        };
        let reads = &mut working.research_reads;
        reads.generation = reads.generation.wrapping_add(1);
        if reads.incomplete {
            return;
        }
        let Some(first) = new
            .first_line
            .filter(|_| new.valid() && !new.line_sha256.is_empty())
        else {
            reads.incomplete = true;
            return;
        };
        let id = (root.to_owned(), new.path.clone());
        if reads.paths.len() >= policy.max_paths && !reads.paths.contains_key(&id) {
            reads.incomplete = true;
            return;
        }
        let lines = reads.paths.entry(id).or_default();
        for (offset, digest) in new.line_sha256.iter().enumerate() {
            let line = first + offset as u32;
            if let Some(old) = lines.get(&line) {
                if old != digest {
                    reads.incomplete = true;
                    return;
                }
            } else if reads.line_count < policy.max_paths {
                lines.insert(line, digest.clone());
                reads.line_count += 1;
            } else {
                reads.incomplete = true;
                return;
            }
        }
    }

    /// Current-turn read fingerprints only. The caller requests a bounded overflow witness.
    pub fn research_reads(
        &self,
        key: &SessionKey,
        root: &str,
        turn: u64,
        matches: impl Fn(&str) -> bool,
        max_paths: usize,
        max_lines: usize,
    ) -> Option<ResearchReadSnapshot> {
        let record = self.records.get(key).filter(|record| record.turn == turn)?;
        let reads = &record.working.as_ref()?.research_reads;
        if reads.incomplete {
            return None;
        }
        let lines = reads
            .paths
            .iter()
            .filter(|((folder, path), _)| folder == root && matches(path))
            .take(max_paths)
            .map(|((_, path), lines)| {
                (
                    path.clone(),
                    lines
                        .iter()
                        .take(max_lines)
                        .map(|(line, hash)| (*line, hash.clone()))
                        .collect(),
                )
            })
            .collect();
        Some(ResearchReadSnapshot {
            lines,
            generation: reads.generation,
        })
    }

    pub fn research_reads_current(&self, key: &SessionKey, turn: u64, generation: u64) -> bool {
        self.records
            .get(key)
            .filter(|record| record.turn == turn)
            .and_then(|record| record.working.as_ref())
            .is_some_and(|working| {
                !working.research_reads.incomplete
                    && working.research_reads.generation == generation
            })
    }

    pub fn forget_observations(&mut self, key: &SessionKey) {
        if let Some(working) = self.records.get_mut(key).and_then(|r| r.working.as_mut()) {
            working.observations.clear();
            working.observation_lines = 0;
            working.observation_limit_turn = None;
            working.evidence.clear();
            working.activation = None;
            working.research_reads = ResearchReads::default();
        }
    }

    pub fn forget_edited_ranges(&mut self, root: &str, paths: &[String]) {
        for record in self.records.values_mut() {
            if let Some(working) = &mut record.working {
                working.evidence.retain(|(folder, item)| {
                    item.source == EvidenceSource::PromptPath
                        || folder != root
                        || !paths.contains(&item.observation.path)
                });
                if !paths.is_empty() {
                    working.observations.retain(|(folder, path), lines| {
                        let edited = same_session_path(folder, root)
                            && paths
                                .iter()
                                .any(|candidate| same_session_path(candidate, path));
                        if edited {
                            working.observation_lines -= lines.len();
                        }
                        !edited
                    });
                }
            }
        }
    }

    pub fn set_clues(&mut self, key: &SessionKey, clues: &PromptClues) {
        if let Some(working) = self.records.get_mut(key).and_then(|r| r.working.as_mut()) {
            working.clues.clone_from(clues);
        }
    }

    pub fn set_activation(&mut self, key: &SessionKey, root: &str, situation: &RequestIntents) {
        if let Some(working) = self.records.get_mut(key).and_then(|r| r.working.as_mut()) {
            working.activation = Some((root.to_owned(), situation.clone()));
        }
    }

    /// Current-turn request projection for one working root.
    pub fn activation(
        &self,
        key: &SessionKey,
        ticket: &Ticket,
        root: &str,
    ) -> Option<&RequestIntents> {
        let (folder, situation) = self.working_at(key, ticket)?.activation.as_ref()?;
        (folder == root).then_some(situation)
    }

    /// Bounded recent candidates, newest first. Eviction prevents completeness claims.
    pub fn session_evidence(
        &self,
        key: &SessionKey,
        ticket: &Ticket,
        root: &str,
    ) -> Vec<EvidenceCandidate> {
        self.working_at(key, ticket)
            .into_iter()
            .flat_map(|working| working.evidence.iter().rev())
            .filter(|(folder, _)| folder == root)
            .map(|(_, item)| item.clone())
            .collect()
    }

    fn working_at(&self, key: &SessionKey, ticket: &Ticket) -> Option<&Working> {
        let current = self.records.get(key)?;
        if current.generation != ticket.generation
            || current.turn != ticket.turn
            || current.cwd != ticket.cwd
        {
            return None;
        }
        current.working.as_ref()
    }

    pub fn note_session_evidence(
        &mut self,
        policy: &Policy,
        key: &SessionKey,
        root: &str,
        item: EvidenceCandidate,
    ) {
        fn weight(item: &EvidenceCandidate) -> usize {
            item.observation.line_sha256.len().max(1)
        }
        let Some(working) = self.records.get_mut(key).and_then(|r| r.working.as_mut()) else {
            return;
        };
        let cap = policy.max_paths.min(MAX_OBSERVED_LINES);
        if !item.observation.valid() || weight(&item) > cap {
            return;
        }
        let evidence = &mut working.evidence;
        evidence.retain(|(folder, old)| folder != root || old != &item);
        let mut used = evidence.iter().map(|(_, old)| weight(old)).sum::<usize>();
        while evidence.len() >= MAX_EVENT_PATHS || used + weight(&item) > cap {
            let Some((_, removed)) = evidence.pop_front() else {
                break;
            };
            used -= weight(&removed);
        }
        evidence.push_back((root.to_owned(), item));
    }

    pub fn close_configuration_launch(&mut self, key: &SessionKey) {
        if let Some(working) = self.records.get_mut(key).and_then(|r| r.working.as_mut()) {
            working.tasks.clear();
        }
    }

    /// Close the receipt request on observed scope loss, without affecting other tasks.
    pub fn close_test_receipt(&mut self, key: &SessionKey) {
        if let Some(working) = self.records.get_mut(key).and_then(|r| r.working.as_mut()) {
            working.tasks.remove(&TaskKind::TestReceipt);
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

    /// A prompt that is not otherwise handled still starts a new turn (decision A16).
    pub fn new_turn(&mut self, key: &SessionKey) {
        if let Some(record) = self.records.get_mut(key) {
            record.turn = record.turn.wrapping_add(1);
            if let Some(working) = &mut record.working {
                working.tasks.remove(&TaskKind::TestReceipt);
                working.clear_activation();
            }
        }
        self.close_configuration_launch(key);
        self.close_diagnose_root(key);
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
        let admission =
            self.check_admission(policy, key, ticket, Some(fact), bytes, max_prompt_bytes);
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
        if admission == Admission::Admitted
            && record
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
            current
                .supplied
                .iter()
                .any(|item| item.fact == fact && !item.possibly_forgotten)
        }) {
            return Admission::AlreadySupplied;
        }
        let new_persistent =
            fact.is_some_and(|fact| !current.supplied.iter().any(|s| s.fact == fact));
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
    fn receipt_transient_admission_shares_budgets_without_persisting_fact_keys() {
        let policy = Policy {
            request_budget: 1,
            ..Policy::default()
        };
        let mut sessions = Sessions::default();
        let k = key("receipt");
        let start_task = |sessions: &mut Sessions, actor: &SessionKey| {
            let permit = sessions
                .begin_hook_prompt(actor, "/work", &policy, 100)
                .unwrap();
            assert_eq!(
                sessions.finish_hook_prompt(
                    actor,
                    permit,
                    PromptUpdate {
                        policy: &policy,
                        now: 100,
                        ordinary_enabled: true,
                        tasks: vec![TaskInstall {
                            root: "/work",
                            payload: TaskPayload::TestReceipt("tests::example".into()),
                        }],
                    }
                ),
                PromptFinish::Tasks
            );
        };
        start_task(&mut sessions, &k);
        let slot = sessions
            .task_slot(&k, TaskKind::TestReceipt, "/work")
            .unwrap();
        assert!(matches!(slot.payload, TaskPayload::TestReceipt(name) if name == "tests::example"));
        assert!(
            sessions
                .task_slot(&k, TaskKind::TestReceipt, "/other")
                .is_none()
        );
        let ticket = sessions.ticket(&k).unwrap();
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
        let child = SessionKey {
            agent: Some("child".into()),
            ..k.clone()
        };
        start_task(&mut sessions, &child);
        sessions.task_boundary(&k, TaskBoundary::Clear);
        assert!(
            sessions
                .task_slot(&k, TaskKind::TestReceipt, "/work")
                .is_none()
        );
        assert!(
            sessions
                .task_slot(&child, TaskKind::TestReceipt, "/work")
                .is_none()
        );
        start_task(&mut sessions, &k);
        sessions.new_turn(&k);
        assert!(
            sessions
                .task_slot(&k, TaskKind::TestReceipt, "/work")
                .is_none()
        );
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
        let update = |now| PromptUpdate {
            policy: &policy,
            now,
            ordinary_enabled: true,
            tasks: vec![TaskInstall {
                root: "/repo",
                payload: TaskPayload::change_handoff(&clues).unwrap(),
            }],
        };
        let permit = sessions
            .begin_hook_prompt(&key, "/repo", &policy, 1)
            .unwrap();
        assert_eq!(
            sessions.finish_hook_prompt(&key, permit, update(1)),
            PromptFinish::Tasks
        );
        assert!(
            sessions
                .task_slot(&key, TaskKind::ChangeHandoff, "/repo")
                .is_some()
        );
        assert!(
            sessions
                .task_slot(&key, TaskKind::ChangeHandoff, "/other")
                .is_none()
        );
        let ticket = sessions.ticket(&key).unwrap();
        assert_eq!(
            sessions.admit(&policy, &key, &ticket, "n32:fact", 120, 200, 1, true),
            Admission::Admitted
        );
        assert_eq!(
            sessions.admit(&policy, &key, &ticket, "n32:fact", 120, 200, 1, true),
            Admission::AlreadySupplied
        );
        sessions.new_turn(&key);
        assert!(
            sessions
                .task_slot(&key, TaskKind::ChangeHandoff, "/repo")
                .is_none()
        );
        assert_eq!(
            sessions.admit(&policy, &key, &ticket, "n32:old-turn", 20, 200, 2, true),
            Admission::Stale
        );
        assert!(!sessions.was_supplied(&key, "n32:old-turn"));

        let permit = sessions
            .begin_hook_prompt(&key, "/repo", &policy, 3)
            .unwrap();
        sessions.task_boundary(&key, TaskBoundary::Edit);
        assert_eq!(
            sessions.finish_hook_prompt(&key, permit, update(3)),
            PromptFinish::Ordinary
        );
        assert!(
            sessions
                .task_slot(&key, TaskKind::ChangeHandoff, "/repo")
                .is_none()
        );
    }
}
