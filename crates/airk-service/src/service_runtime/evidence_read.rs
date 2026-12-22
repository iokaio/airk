// SPDX-License-Identifier: Apache-2.0
//! The one executor of `EvidenceRead` (read contract, section 5).
//!
//! It resolves access, the selection and the publications before any
//! discovery, sends each member its part under that member's frozen authority,
//! merges the members with one ranking, cuts the page and produces one
//! `ReadStatus`. The reader is a Rust argument and never a request field: the
//! protected pipe reads as the owner, and the agent audience applies the
//! shared availability policy before any lookup, total, rank or page.
//!
//! The read takes its catalog issue and live selection before it resolves any
//! name and keeps them until the last byte is written. Losing either one leaves
//! only `scoped_read_unavailable`, for a page and for a refusal alike. Neither
//! depends on a publication staying the newest one: the reply names the
//! publication that each member answered from, and no read keeps a writer
//! waiting. The pipe reads under the owner's custody; an adapter reads under
//! the grant it already holds; an agent reads under its own lease. Every phase
//! ends by the call's original deadline.
use super::{
    State, agent_plane, location_tree, open_reads, source_delivery,
    tools_call::{self, SelectionRead},
};
use airk_core::{
    agent_availability::AvailabilitySnapshot,
    change_map::{ChangeMapReply, MAP_EVIDENCE_VERSION, Relationship},
    combined_reads::rank_contribution,
    evidence_read::{
        ChangedBinding, ErrorDetails, EvidenceMember, EvidenceMemberPage, EvidenceMemberReply,
        EvidenceOperation, EvidenceReadError, EvidenceReadReply, EvidenceReadRequest,
        EvidenceRefused, EvidenceResult, FilterNotice, FinishedRefresh, FolderRefresh, MAX_DEPTH,
        MAX_OUTLINE_ENTRIES, MemberOperation, MemberOutput, OUTLINE_VERSION, ReadContext,
        ReadInput, ReadOutput, SEARCH_VERSIONS, SearchInput, SearchOutput, SearchResult,
        document_binding,
    },
    evidence_reference::{EvidenceReference, VerifyInput},
    evidence_report::{CoverageGap, CoverageState, ReadStatus, SelectedMember, UnavailableCause},
    identity::{Incarnation, RevisionToken, Sha256Digest, framed_digest},
    index_catalog::{CatalogRevision, IndexId},
    index_freshness::{FolderFreshness, FreshnessCoverage, IndexFreshness},
    location_selection::{Location, LocationRequest, LocationSet},
    location_tree::indexed_spelling,
    native_reads::NativeRead,
    project_profile::CitedSource,
    read_attempt::{ReadAttemptBudget, ReadClock},
    read_continuation::{self, ContinuationRefused},
    read_scope::{EvidenceBase, MemberPublication, ReadAudience},
    result_page::ResultTotal,
    scoped_reads::{MemberSelection, ScopeReadRefused, SelectionOwnerKind, SelectionScopeRef},
    service::{
        ControlResponse, JobError, JobKind, JobOutcome, JobState, MAX_FRAME_BYTES, ManagementRetry,
        ProjectBinding, REGISTRY_BUSY_RETRY_MS, ToolResponseMode,
    },
    service_resources::{WORKER_START_EXHAUSTED, WORKER_START_EXHAUSTED_MESSAGE},
};
use airk_kernel::location_resolution::{
    self, BaseChoice, FileFolders, Proofs, ReadSelection, Resolution, ResolveRefused, ResolvedRead,
    Step, Target,
};
use airk_kernel::{change_map::MapAnswer, project_profile::longest_state};
use airk_mcp::read_attempt::ReadAttemptContext;
use airk_store::service::registry::{ServiceRegistry, catalog::look::looking};
use anyhow::{Context, Result};
use serde_json::Value;
use std::{
    cmp::Ordering,
    collections::{BTreeMap, BTreeSet},
    sync::Arc,
    task::Poll,
    time::{Duration, Instant},
};

/// The context of this call: the caller's deadline, which the request always
/// carries, narrowed by the read's own time limit. Every step uses it, from
/// the catalog listing to the last written byte. An attempt that is malformed
/// or out of range, or a limit that is, is `invalid_arguments`; one whose
/// deadline already passed is the retryable `read_attempt_expired` (contract
/// section 5). A host clock that cannot be read is the service's own fault.
pub(super) fn read_context(request: &EvidenceReadRequest) -> Result<ReadAttemptContext, Stopped> {
    let context = sampled(
        request.read_attempt,
        request.operation.tool(),
        airk_process::monotonic::now_ns,
    )?;
    live(&context)?;
    let limits = request.check().map_err(stop)?;
    Ok(context.narrowed(Instant::now() + Duration::from_millis(limits.time_ms)))
}

const HOST_CLOCK: ReadClock = if cfg!(windows) {
    ReadClock::WindowsPerformanceCounter
} else {
    ReadClock::UnixMonotonic
};

/// The caller's attempt, judged and built from one sample of the host clock.
/// Only a fault that the judgement finds is the caller's. The clock is the
/// service's own.
fn sampled(
    attempt: ReadAttemptBudget,
    tool: &str,
    clock: impl FnOnce() -> Result<u64>,
) -> Result<ReadAttemptContext, Stopped> {
    let unavailable = |_| stop(EvidenceRefused::ScopedReadUnavailable);
    // Instant first, tick second, so that the sampling itself is charged.
    let now = Instant::now();
    let ticks = clock().map_err(unavailable)?;
    attempt
        .remaining_for_tool(tool, HOST_CLOCK, ticks)
        .map_err(|_| stop(EvidenceRefused::InvalidArguments))?;
    airk_host::read_attempt::decode_sampled(attempt, now, ticks).map_err(unavailable)
}

/// The original attempt is still running and nobody cancelled it.
fn live(context: &ReadAttemptContext) -> Result<(), Stopped> {
    tools_call::require_live(context).map_err(|_| stop(EvidenceRefused::ReadAttemptExpired))
}

/// A read that ended early, with its typed refusal.
pub(super) type Stopped = Box<EvidenceReadError>;

fn stop(code: EvidenceRefused) -> Stopped {
    Box::new(code.error())
}

/// An existing service code, unchanged.
fn service_code(code: &str) -> Stopped {
    match EvidenceRefused::from_code(code) {
        Some(refused) => stop(refused),
        None => Box::new(EvidenceReadError {
            code: code.into(),
            message: code.replace('_', " "),
            retryable: false,
            retry_after_ms: None,
            details: None,
            context: None,
        }),
    }
}

fn retry(retry: ManagementRetry) -> Stopped {
    Box::new(EvidenceReadError {
        code: retry.code,
        message: "the service is busy. Try again".into(),
        retryable: true,
        retry_after_ms: Some(retry.retry_after_ms.get()),
        details: None,
        context: None,
    })
}

/// A folder's worker used up its starts. It says something about the service
/// and nothing about any evidence.
fn exhausted() -> Stopped {
    Box::new(EvidenceReadError {
        message: WORKER_START_EXHAUSTED_MESSAGE.into(),
        ..*service_code(WORKER_START_EXHAUSTED)
    })
}

fn failed(error: &anyhow::Error) -> Stopped {
    if let Some(code) = error.downcast_ref::<EvidenceRefused>() {
        return stop(*code);
    }
    // No error text of a lower layer crosses this boundary.
    stop(EvidenceRefused::ScopedReadUnavailable)
}

/// One phase of the read. It does not start once the read has ended, and it
/// ends with it.
pub(super) async fn bounded<T>(
    context: &ReadAttemptContext,
    step: impl std::future::Future<Output = Result<T, Stopped>>,
) -> Result<T, Stopped> {
    while_awaited(context, step)
        .await
        .unwrap_or_else(|| Err(stop(EvidenceRefused::ReadAttemptExpired)))
}

/// Run `step` while the read's deadline is ahead and its caller waits. `None`
/// is a step that did not start, or that did not finish before the read ended.
pub(super) async fn while_awaited<T>(
    context: &ReadAttemptContext,
    step: impl std::future::Future<Output = T>,
) -> Option<T> {
    live(context).ok()?;
    let finished = tokio::select! {
        biased;
        () = context.cancellation().cancelled() => None,
        finished = until_deadline(context, step) => finished,
    }?;
    // A step can finish in the same moment as the read ends.
    live(context).ok().map(|()| finished)
}

async fn until_deadline<T>(
    context: &ReadAttemptContext,
    step: impl std::future::Future<Output = T>,
) -> Option<T> {
    tokio::time::timeout_at(tokio::time::Instant::from_std(context.deadline()), step)
        .await
        .ok()
}

/// One read through a folder's session, and the session's release. The caller
/// may leave during the read. Releasing belongs to the session's owner, so only
/// the deadline ends it. `None` is a read that ended early.
pub(super) async fn read_and_release(
    backend: &dyn airk_mcp::remote::RemoteTools,
    read: airk_mcp::remote::RemoteFuture<'_>,
    context: &ReadAttemptContext,
) -> Option<Result<Value>> {
    let answer = while_awaited(context, read).await;
    let left = answer.is_none();
    let answer = answer.unwrap_or_else(|| Err(anyhow::anyhow!("the read ended early")));
    let released = until_deadline(context, tools_call::released(backend, answer)).await;
    released.filter(|_| !left)
}

fn from_selection(read: SelectionRead) -> Stopped {
    match read {
        SelectionRead::Refused(code) => service_code(code),
        SelectionRead::Retry(busy) => retry(busy),
        SelectionRead::Failed(error) => failed(&error),
    }
}

/// The reader's view of a refusal. An agent gets only codes that say nothing
/// about what it may not see, and never details.
struct Reader {
    agent: bool,
}

impl Reader {
    fn refuse(&self, code: EvidenceRefused) -> Stopped {
        stop(if self.agent { code.for_agent() } else { code })
    }

    fn resolve(&self, refused: ResolveRefused) -> Stopped {
        let mut error = self.refuse(refused.code);
        if !self.agent {
            error.details = refused.details;
        }
        error
    }

    /// The worker's typed document refusal. A format is judged from the name
    /// alone, so an agent is told of it only for a file that the publication
    /// proves inside the selection, which is `known`. Any other name is refused
    /// as a withheld or absent path is.
    fn document(
        &self,
        code: airk_core::agent_assist::tools::AgentToolErrorCode,
        known: bool,
    ) -> Stopped {
        if self.agent && !known {
            return self.refuse(EvidenceRefused::LocationNotFound);
        }
        document_refused(code)
    }

    /// The caller's context names another scope or publication. Which one is
    /// a detail, so an agent is not told.
    fn changed(&self, what: ChangedBinding) -> Stopped {
        let mut error = self.refuse(EvidenceRefused::ReadContextChanged);
        if !self.agent {
            error.details = Some(ErrorDetails::Changed { what });
        }
        error
    }
}

pub(super) async fn response(
    state: &Arc<State>,
    request: EvidenceReadRequest,
    context: ReadAttemptContext,
    audience: ReadAudience,
) -> ControlResponse {
    // The steps below nest, so each deep one lives on the heap.
    let answer = Box::pin(read(
        state,
        &request,
        None,
        Shape::Native,
        &context,
        audience,
        &mut Evaluated::default(),
    ))
    .await;
    match deliverable(&context, answer) {
        Ok(reply) => ControlResponse::EvidenceRead {
            reply: Box::new(reply),
        },
        Err(error) => ControlResponse::EvidenceReadFailed { error },
    }
}

/// What may leave after the read: its answer, only while its deadline has not
/// passed and everything it holds is still held. Nothing that was resolved may
/// describe a folder that is no longer readable, so both come before every
/// other outcome, and neither refusal says anything about one.
fn deliverable<T>(context: &ReadAttemptContext, answer: Result<T, Stopped>) -> Result<T, Stopped> {
    live(context)?;
    if matches!(
        context.poll_source_delivery(&mut || Poll::Ready(Ok(0))),
        Poll::Ready(Err(_))
    ) {
        return Err(stop(EvidenceRefused::ScopedReadUnavailable));
    }
    answer
}

/// How this read reaches a folder's worker.
#[derive(Clone, Copy)]
pub(super) struct Worker {
    /// The agent nonce each folder's worker reads under.
    pub(super) reader: SelectionScopeRef,
    pub(super) namespace: Incarnation,
}

/// Everything resolved before the members run.
struct Resolved {
    resolution: Resolution,
    scope: Sha256Digest,
    worker: Worker,
    /// Whether the named refresh ended just now, so that its check may date
    /// this reply.
    just_refreshed: bool,
}

/// A selection that resolved, with the proofs that it rests on and the reader
/// that they were read under. The members are read under the same one.
pub(super) struct Proved {
    pub(super) resolution: Resolution,
    pub(super) proofs: Proofs,
    pub(super) worker: Worker,
    /// Keeps the reader registered.
    pub(super) reading: Option<location_tree::Lease>,
}

/// Why a selection did not resolve.
pub(super) enum Unresolved {
    /// The catalog, or which folder publishes a typed place, decided it.
    Selection(ResolveRefused),
    /// A folder's worker found a typed location missing.
    Location(ResolveRefused),
}

/// Resolve a selection under the custody that the read already holds, asking
/// the folders' workers for what only their publications can say. What each of
/// them answered from goes to `evaluated`, for a refusal as well.
pub(super) async fn prove(
    state: &Arc<State>,
    context: &ReadAttemptContext,
    custody: &Custody,
    selection: &ReadSelection<'_>,
    client: airk_core::usage::ClientFamily,
    evaluated: &mut Evaluated,
) -> Result<Result<Proved, Unresolved>, Stopped> {
    let listing = selection.listing;
    let mut proofs = Proofs::default();
    let mut opened: Option<(Worker, Option<location_tree::Lease>)> = None;
    let mut about = FileFolders::default();
    // The typed locations, the target, and the locations of folders that the
    // operation does not read.
    for _ in 0..4 {
        let step = match selection.step(&proofs) {
            Ok(step) => step,
            Err(refused) => {
                evaluated.about = about.only(&proofs);
                return Ok(Err(Unresolved::Selection(refused)));
            }
        };
        let (worker, reading) = match opened.take() {
            Some(opened) => opened,
            None => {
                let folders = match &step {
                    Step::Done(resolution) => resolution
                        .members
                        .iter()
                        .map(|member| member.index.id)
                        .collect(),
                    Step::Prove { folders, .. } => folders.clone(),
                };
                let revision = listing
                    .revision
                    .ok_or_else(|| stop(EvidenceRefused::ScopedReadUnavailable))?;
                let identity =
                    agent_plane::open_scope_identity(listing.namespace, revision, &folders)
                        .map_err(|error| failed(&error))?;
                #[cfg(all(windows, debug_assertions, feature = "test-i4-fixture"))]
                delivery_gate::hold(delivery_gate::Step::Setup, context).await?;
                live(context)?;
                let (reader, reading) = custody.reader(state, identity)?;
                let worker = Worker {
                    reader,
                    namespace: listing.namespace,
                };
                (worker, reading)
            }
        };
        let asked = match step {
            Step::Done(resolution) => {
                return Ok(Ok(Proved {
                    resolution: *resolution,
                    proofs,
                    worker,
                    reading,
                }));
            }
            Step::Prove { proofs, target, .. } => {
                about = target;
                proofs
            }
        };
        for proof in asked {
            let authority = (proof.base.clone(), proof.scope);
            let member = proof.member.clone();
            let answer = member_call(state, worker, authority, member, client, context).await?;
            let reply = evaluated.answer(proof.member.index_id, answer);
            if let Err(refused) = proofs.record(&proof, reply) {
                evaluated.about = about.only(&proofs);
                return Ok(Err(Unresolved::Location(refused)));
            }
        }
        opened = Some((worker, reading));
    }
    Err(stop(EvidenceRefused::ScopedReadUnavailable))
}

/// The authority an in-process adapter already holds: its base and, for a
/// window grant, the folders it names. The request can only narrow it.
#[derive(Clone)]
pub(super) struct Held {
    pub(super) base: BaseChoice,
    pub(super) within: Option<Vec<airk_core::index_catalog::IndexId>>,
    /// The grant the adapter retained on this call's context, which the read
    /// stays under. Only the owner's reads (the pipe and a project selection)
    /// have none and read under the owner's custody.
    pub(super) grant: Option<SelectionScopeRef>,
    /// The folders the caller named with a legacy `index_ids`, set only by
    /// [`Held::narrow`].
    requested: Option<Vec<airk_core::index_catalog::IndexId>>,
}

impl Held {
    pub(super) fn new(
        base: BaseChoice,
        within: Option<Vec<airk_core::index_catalog::IndexId>>,
        grant: SelectionScopeRef,
    ) -> Self {
        Self {
            base,
            within,
            grant: Some(grant),
            requested: None,
        }
    }

    /// The legacy combined selectors of a tool call, translated onto this
    /// authority before anything is resolved. Nothing is ever widened.
    ///
    /// - `project_ids` keeps those groups of the held base, and only them:
    ///   the held direct folders drop out unless `index_ids` names them.
    /// - `index_ids` keeps those folders; each must be a held direct folder
    ///   or a member of a kept group, inside the grant (the resolver checks).
    /// - `member_availability: report` is what every read does already.
    ///
    /// As before, `index_ids` and `member_availability` need `project_ids`.
    /// `member_availability: require`, `origin_publication`,
    /// `limit_per_index`, `project`, `index_set_ids` and `workspace` have no
    /// equivalent on the one executor and are `invalid_arguments`.
    fn narrow(
        &mut self,
        arguments: &mut serde_json::Map<String, Value>,
    ) -> Result<(), EvidenceRefused> {
        use airk_core::{
            combined_reads::MemberAvailability,
            index_catalog::{IndexId, QueryProjectId},
        };
        fn take<T: serde::de::DeserializeOwned>(
            arguments: &mut serde_json::Map<String, Value>,
            key: &str,
        ) -> Result<Option<T>, EvidenceRefused> {
            arguments
                .remove(key)
                .map(serde_json::from_value)
                .transpose()
                .map_err(|_| EvidenceRefused::InvalidArguments)
        }
        const UNSUPPORTED: [&str; 6] = [
            "origin_publication",
            "limit_per_index",
            "project",
            "index_set_ids",
            "workspace",
            "configured_scope",
        ];
        if UNSUPPORTED.iter().any(|key| arguments.contains_key(*key)) {
            return Err(EvidenceRefused::InvalidArguments);
        }
        let projects = take::<Vec<QueryProjectId>>(arguments, "project_ids")?;
        let indexes = take::<Vec<IndexId>>(arguments, "index_ids")?;
        let availability = take::<MemberAvailability>(arguments, "member_availability")?;
        if availability == Some(MemberAvailability::Require) {
            return Err(EvidenceRefused::InvalidArguments);
        }
        let Some(projects) = projects else {
            return match (indexes, availability) {
                (None, None) => Ok(()),
                _ => Err(EvidenceRefused::InvalidArguments),
            };
        };
        let unique: BTreeSet<_> = projects.iter().collect();
        if unique.len() != projects.len()
            || projects
                .iter()
                .any(|project| !self.base.groups.contains(project))
        {
            return Err(EvidenceRefused::InvalidArguments);
        }
        let folders = match &indexes {
            Some(ids) => {
                let unique: BTreeSet<_> = ids.iter().collect();
                if unique.len() != ids.len() {
                    return Err(EvidenceRefused::InvalidArguments);
                }
                self.base
                    .folders
                    .iter()
                    .filter(|id| ids.contains(id))
                    .copied()
                    .collect()
            }
            None => Vec::new(),
        };
        if folders.is_empty() && projects.is_empty() {
            return Err(EvidenceRefused::InvalidArguments);
        }
        self.base = BaseChoice {
            folders,
            groups: projects,
        };
        self.requested = indexes;
        Ok(())
    }
}

/// The catalog custody of a read: its original issue and live selection, held
/// on the call's context from before the first name is resolved to the last
/// byte.
pub(super) struct Custody {
    /// What a worker's reader is backed by, or the agent's own open lease.
    backing: SelectionScopeRef,
}

/// Take the custody of a read over the catalog at `revision`. The pipe takes
/// the owner's, which no agent lease stands in for; an adapter already holds a
/// window or Admin grant, or an agent's open lease.
pub(super) fn custody(
    state: &Arc<State>,
    context: &ReadAttemptContext,
    held: Option<&Held>,
    audience: ReadAudience,
    namespace: Incarnation,
    revision: CatalogRevision,
) -> Result<Custody, Stopped> {
    let unavailable = || stop(EvidenceRefused::ScopedReadUnavailable);
    if let Some(backing) = held.and_then(|held| held.grant) {
        return Ok(Custody { backing });
    }
    if audience == ReadAudience::Agent {
        // An agent never reads without the lease its adapter holds.
        return Err(unavailable());
    }
    let owner = SelectionScopeRef {
        owner: SelectionOwnerKind::Admin,
        grant_nonce: nonce()?,
        service_instance: state.instance,
        scope_identity: framed_digest(
            b"airk/evidence-owner-custody/1",
            &[namespace.as_bytes(), &revision.get().to_be_bytes()],
        ),
        catalog_revision: revision,
    };
    context
        .retain_lifetime_guard(Arc::new(
            location_tree::lease(state, &owner).map_err(|_| unavailable())?,
        ))
        .map_err(|_| unavailable())?;
    source_delivery::retain_selection(state, context, owner).map_err(|_| unavailable())?;
    // The held issue is for the catalog that was listed, and not for one that
    // changed in between.
    state
        .catalog_gate
        .as_ref()
        .ok_or_else(unavailable)?
        .begin_issue(namespace, revision)
        .map_err(|error| from_selection(tools_call::setup_refusal(error)))?;
    Ok(Custody { backing: owner })
}

fn nonce() -> Result<Incarnation, Stopped> {
    airk_kernel::service_broker::new_instance_id()
        .map_err(|error| failed(&anyhow::Error::from(error)))
}

impl Custody {
    /// The nonce this read's workers read under. An agent's open lease reads
    /// directly. Any other custody backs a reader for this read only, which is
    /// revoked when the returned lease is dropped, or with its backing.
    pub(super) fn reader(
        &self,
        state: &Arc<State>,
        identity: Sha256Digest,
    ) -> Result<(SelectionScopeRef, Option<location_tree::Lease>), Stopped> {
        if self.backing.owner == SelectionOwnerKind::Agent {
            return Ok((self.backing, None));
        }
        let reader = SelectionScopeRef {
            owner: SelectionOwnerKind::Agent,
            grant_nonce: nonce()?,
            scope_identity: identity,
            ..self.backing
        };
        let reading = location_tree::owner_read(state, &reader, &self.backing)
            .map_err(|_| stop(EvidenceRefused::ScopedReadUnavailable))?;
        Ok((reader, Some(reading)))
    }
}

/// What the folders of a read answered from, for a proof of its selection and
/// for its operation alike, a refusal included: the evidence that an outcome is
/// decided against.
#[derive(Clone, Default)]
pub(super) struct Evaluated {
    folders: BTreeMap<IndexId, Folder>,
    /// One folder answered from two publications, so no page and no refusal
    /// describes either of them. The later one is recorded.
    pub(super) mixed: bool,
    /// The folder that a document read is about, when its selection or its path
    /// did not resolve and one folder is known all the same.
    about: Option<IndexId>,
    /// The folders that the operation is for, once the selection is proved.
    selected: Vec<IndexId>,
}

#[derive(Clone, Default)]
struct Folder {
    answered: Option<Answered>,
    /// The first freshness of this read that was not `current`.
    contradicted: Option<FolderFreshness>,
    /// It gave no answer when it was last asked, and why.
    silent: Option<Silence>,
}

/// Why a folder gave no answer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Silence {
    /// Its worker used up its starts, and only a person can restart it.
    Exhausted,
    Lost,
}

/// The publication that one folder answered from, `None` before the first.
type Answered = Option<RevisionToken>;

impl Evaluated {
    /// A folder without an answer could not be read this time, which says
    /// nothing about its publication.
    pub(super) fn add(&mut self, index_id: IndexId, answered: Result<Answered, Silence>) {
        let folder = self.folders.entry(index_id).or_default();
        folder.silent = answered.err();
        if let Ok(answered) = answered {
            self.mixed |= folder
                .answered
                .as_ref()
                .is_some_and(|before| *before != answered);
            folder.answered = Some(answered);
        }
    }

    /// Record what a folder's worker answered from, and return the answer.
    fn answer(
        &mut self,
        index_id: IndexId,
        answer: Result<EvidenceMemberReply, Silence>,
    ) -> Option<EvidenceMemberReply> {
        let reply = match answer {
            Ok(reply) => reply,
            Err(silence) => {
                self.add(index_id, Err(silence));
                return None;
            }
        };
        let published = match &reply {
            EvidenceMemberReply::Page(page) => Some(page.revision),
            EvidenceMemberReply::Refused { evaluated, .. }
            | EvidenceMemberReply::DocumentRefused { evaluated, .. } => Some(*evaluated),
            EvidenceMemberReply::Unpublished => None,
        };
        self.add(index_id, Ok(published));
        Some(reply)
    }

    /// A folder that one answer of this read found changed is not `current` in
    /// a later one, which may have looked at other files.
    fn keep_contradiction(&mut self, index_id: IndexId, freshness: &mut FolderFreshness) {
        let folder = self.folders.entry(index_id).or_default();
        if freshness.state != IndexFreshness::Current {
            folder.contradicted.get_or_insert_with(|| freshness.clone());
        } else if let Some(before) = &folder.contradicted {
            *freshness = before.clone();
        }
    }

    /// The folders that the read used, for the owner's counts. A read that was
    /// refused before it had a selection used those that it asked.
    fn used(&self) -> BTreeSet<IndexId> {
        if !self.selected.is_empty() {
            return self.selected.iter().copied().collect();
        }
        match self.about {
            Some(folder) => [folder].into(),
            None => self.folders.keys().copied().collect(),
        }
    }

    /// Whether some folder gave no answer when it was last asked.
    pub(super) fn silent(&self) -> bool {
        self.folders.values().any(|folder| folder.silent.is_some())
    }

    /// Whether some folder is silent because its worker used up its starts.
    pub(super) fn exhausted(&self) -> bool {
        self.folders
            .values()
            .any(|folder| folder.silent == Some(Silence::Exhausted))
    }

    /// The refusal of a read that no folder answered and one could not start
    /// for. With an answer of another folder it is that folder's gap instead.
    fn unanswered(&self) -> Option<Stopped> {
        (self.exhausted() && self.folders.values().all(|folder| folder.silent.is_some()))
            .then(exhausted)
    }

    /// Whether some folder answered that it has no publication yet. What is
    /// missing may appear with its first one.
    pub(super) fn unpublished(&self) -> bool {
        self.folders
            .values()
            .any(|folder| folder.answered == Some(None))
    }

    /// The gap of a folder that this read returns nothing from. Only the owner
    /// is told that it has no index yet, and only when the folder said so.
    fn unread(&self, index_id: IndexId, reader: &Reader) -> CoverageGap {
        let not_indexed = self
            .folders
            .get(&index_id)
            .is_some_and(|folder| folder.silent.is_none() && folder.answered == Some(None));
        CoverageGap::MemberUnavailable {
            index_id,
            cause: (not_indexed && !reader.agent).then_some(UnavailableCause::NotIndexed),
        }
    }

    /// The context of the reply: null for a folder that was not read.
    fn context(&self, scope: Sha256Digest) -> ReadContext {
        ReadContext {
            scope,
            publications: self
                .folders
                .iter()
                .map(|(id, folder)| MemberPublication {
                    index_id: *id,
                    revision: folder.answered.flatten(),
                })
                .collect(),
        }
    }

    /// Whether `sent` names another publication of a folder that answered now.
    /// One that was unread then and is published now differs.
    fn moved(&self, sent: &ReadContext) -> bool {
        sent.publications.iter().any(|sent| {
            self.folders
                .get(&sent.index_id)
                .and_then(|folder| folder.answered)
                .is_some_and(|published| published != sent.revision)
        })
    }

    /// Whether a search finds what `sent` names changed: a folder that it does
    /// not use, or another publication of one that answered. A folder that
    /// `sent` does not name is not bound yet, so it is no difference.
    fn differs(&self, sent: &ReadContext) -> bool {
        sent.publications
            .iter()
            .any(|sent| !self.folders.contains_key(&sent.index_id))
            || self.moved(sent)
    }

    /// The part of the one folder that a document read reads. The folders that
    /// only helped to find its path are asked again by every read, so nothing
    /// is bound to them.
    fn of(&self, index_id: IndexId) -> Self {
        Self {
            folders: self
                .folders
                .get(&index_id)
                .map(|folder| (index_id, folder.clone()))
                .into_iter()
                .collect(),
            mixed: self.mixed,
            about: self.about,
            selected: self.selected.clone(),
        }
    }

    /// What a page token is judged against, or `None` when a folder did not
    /// answer. Nobody knows the state then, which is not a change, and nothing
    /// is decided about the token or its position.
    fn state(&self, scope: Sha256Digest) -> Option<ReadContext> {
        (!self.silent()).then(|| self.context(scope))
    }
}

/// One read, as its search or document runs it.
#[derive(Clone, Copy)]
struct Call<'a> {
    request: &'a EvidenceReadRequest,
    request_digest: &'a Sha256Digest,
    reader: &'a Reader,
    /// What the reference of the request names. Its text was judged; whether
    /// the reader may see any of it was not.
    cited: Option<&'a EvidenceReference>,
    /// What the reply may take after reserving any legacy schema field.
    max_bytes: u64,
    shape: Shape,
    context: &'a ReadAttemptContext,
}

/// How a reply leaves this executor. Its byte limit applies to that form.
#[derive(Clone, Copy)]
enum Shape {
    Native,
    /// A legacy tool reply with its extra schema field.
    Legacy(u64),
    /// An agent's reply, without the read context.
    Agent,
}

impl Call<'_> {
    /// What the native reply around `context` may take.
    fn room(&self, context: &ReadContext) -> Result<u64, Stopped> {
        Ok(match self.shape {
            Shape::Native | Shape::Legacy(_) => self.max_bytes,
            Shape::Agent => {
                let context = serde_json::to_vec(context).map_err(|error| failed(&error.into()))?;
                self.max_bytes + (r#","context":"#.len() + context.len()) as u64
            }
        })
    }
}

/// The refusals that say nothing about any evidence: the fixed scope refusal,
/// an expired attempt, a busy service and a worker that cannot start. They carry no context.
fn evidence_free(error: &EvidenceReadError) -> bool {
    error.code == EvidenceRefused::ScopedReadUnavailable.code()
        || error.code == EvidenceRefused::ReadAttemptExpired.code()
        || error.code == WORKER_START_EXHAUSTED
        || error.retry_after_ms.is_some()
}

async fn read(
    state: &Arc<State>,
    request: &EvidenceReadRequest,
    held: Option<&Held>,
    shape: Shape,
    context: &ReadAttemptContext,
    audience: ReadAudience,
    evaluated: &mut Evaluated,
) -> Result<EvidenceReadReply, Stopped> {
    live(context)?;
    let reader = Reader {
        agent: audience == ReadAudience::Agent,
    };
    // The caller of this function narrowed the context by the read's limit.
    let limits = request.check().map_err(|code| reader.refuse(code))?;
    let request_digest = request.digest(&limits).map_err(|error| failed(&error))?;
    let cited = match &request.operation {
        EvidenceOperation::Read(ReadInput { reference, .. }) => reference.as_deref(),
        EvidenceOperation::Verify(VerifyInput { reference }) => Some(reference.as_str()),
        _ => None,
    }
    .map(EvidenceReference::parse)
    .transpose()
    .map_err(|invalid| reader.refuse(invalid.into()))?;
    let listing = bounded(context, async {
        open_reads::listing_before_query(state)
            .await
            .map_err(from_selection)
    })
    .await?;
    let revision = listing
        .revision
        .ok_or_else(|| stop(EvidenceRefused::ScopedReadUnavailable))?;
    // The catalog is held from here on, so no refusal about a name or a scope
    // outlives the catalog that it describes.
    let custody = custody(state, context, held, audience, listing.namespace, revision)?;
    let unresolved = |refused| {
        lost(request, &request_digest, &reader).unwrap_or_else(|| reader.resolve(refused))
    };
    let base = match held {
        Some(held) => held.base.clone(),
        None => bounded(context, choose_base(state, &listing, &request.base))
            .await?
            .map_err(unresolved)?,
    };
    // The agent audience reads one shared snapshot of the availability
    // policy, and the service-wide fence goes into the scope digest.
    let availability = match audience {
        ReadAudience::Agent => Some(bounded(context, availability(state, context)).await?),
        ReadAudience::Owner => None,
    };
    // A held subset narrows the base before any selector is resolved.
    let mut selection = ReadSelection {
        listing: &listing,
        base: &base,
        within: location_resolution::Within {
            held: held.and_then(|held| held.within.as_deref()),
            requested: held.and_then(|held| held.requested.as_deref()),
        },
        audience,
        availability: availability.as_ref(),
        request: &request.locations,
        target: match &request.operation {
            EvidenceOperation::Search(_) | EvidenceOperation::Map(_) => Target::Selection,
            EvidenceOperation::Read(input) => match &cited {
                // A reference names its place whole, so no folder is asked
                // for it and nothing else is looked for.
                Some(cited) => Target::Place {
                    at: &cited.at,
                    everywhere: false,
                },
                None => Target::File {
                    folder: input.folder.as_deref(),
                    path: input.path.as_deref().unwrap_or_default(),
                },
            },
            EvidenceOperation::Verify(_) => Target::Place {
                at: &cited
                    .as_ref()
                    .ok_or_else(|| reader.refuse(EvidenceRefused::InvalidArguments))?
                    .at,
                // A file that is gone is looked for in every folder.
                everywhere: true,
            },
            EvidenceOperation::Overview(input) => match &input.active_path {
                None => Target::Selection,
                Some(active) => Target::Center {
                    folder: active.folder.as_deref(),
                    path: &active.path,
                },
            },
        },
    };
    // The selection says which places this reader uses, so nothing else is
    // opened for it, and a drive that hangs elsewhere holds up nobody here.
    let reviewed = bounded(context, async {
        open_reads::review_places(&state.root_probes, &selection, context)
            .await
            .map_err(from_selection)
    })
    .await?;
    if let Some(reviewed) = &reviewed {
        selection.listing = reviewed;
    }
    let call = Call {
        request,
        request_digest: &request_digest,
        reader: &reader,
        cited: cited.as_ref(),
        max_bytes: match shape {
            Shape::Legacy(bytes) => limits.max_bytes.saturating_sub(bytes),
            _ => limits.max_bytes,
        },
        shape,
        context,
    };
    let deciding = evaluate(state, call, &selection, &custody, evaluated);
    let outcome = match Box::pin(deciding).await {
        Err(error) if evidence_free(&error) => return Err(error),
        // The catalog alone decided it, and the catalog is held.
        Err(error) if evaluated.folders.is_empty() => return Err(error),
        outcome => outcome,
    };
    // The refusal of an earlier context or token describes a change.
    let changed = outcome.as_ref().is_err_and(|error| {
        [
            EvidenceRefused::ReadContextChanged,
            EvidenceRefused::StaleContinuation,
        ]
        .iter()
        .any(|code| error.code == code.code())
    });
    if evaluated.mixed && !changed {
        return Err(stop(EvidenceRefused::ScopedReadUnavailable));
    }
    #[cfg(all(windows, debug_assertions, feature = "test-i4-fixture"))]
    delivery_gate::park(context).await?;
    // What the agent may read is derived again before delivery. A reviewed place
    // that is lost can withhold more before the policy's own fence moves.
    if let Some(admitted) = &availability {
        let now = bounded(context, self::availability(state, context)).await?;
        if !reads_alike(admitted, &now, &read_folders(&listing, &base, held)) {
            return Err(stop(EvidenceRefused::ScopedReadUnavailable));
        }
    }
    outcome
}

/// Prove the selection, compare it with the context that the caller names, and
/// run the operation on it.
async fn evaluate(
    state: &Arc<State>,
    call: Call<'_>,
    selection: &ReadSelection<'_>,
    custody: &Custody,
    evaluated: &mut Evaluated,
) -> Result<EvidenceReadReply, Stopped> {
    let Call {
        request,
        reader,
        context,
        ..
    } = call;
    let client = request.usage_client;
    let proved = prove(state, context, custody, selection, client, evaluated).await?;
    let Proved {
        resolution,
        worker,
        reading: _reading,
        ..
    } = match proved {
        Ok(proved) => proved,
        Err(refused) => {
            // Asked so far are only folders that could hold what is missing.
            let unpublished = evaluated.unpublished();
            let rebound = rebound(state, call, selection, custody, &refused, evaluated);
            let changed = Box::pin(rebound).await?;
            return Err(changed.unwrap_or_else(|| unproven(call, refused, unpublished, evaluated)));
        }
    };
    evaluated.selected = match (&request.operation, resolution.target()) {
        // The other folders only helped to find the file.
        (EvidenceOperation::Read(_), Some((read, _))) => vec![read.index.id],
        _ => resolution
            .members
            .iter()
            .map(|member| member.index.id)
            .collect(),
    };
    let scope = resolution.scope.digest().map_err(|error| failed(&error))?;
    if let Some(sent) = &request.context
        && sent.scope != scope
    {
        return Err(reader.changed(ChangedBinding::Scope));
    }
    let just_refreshed = if request.refresh.is_empty() {
        false
    } else {
        let named = named_refresh(state, &resolution, &request.refresh);
        match bounded(context, named).await? {
            NamedRefresh::Invalid => {
                return Err(reader.refuse(EvidenceRefused::InvalidArguments));
            }
            NamedRefresh::Past => false,
            NamedRefresh::JustEnded => true,
        }
    };
    let resolved = Resolved {
        resolution,
        scope,
        worker,
        just_refreshed,
    };
    let outcome = match &request.operation {
        EvidenceOperation::Search(input) => {
            Box::pin(search(state, call, &resolved, input, evaluated)).await
        }
        EvidenceOperation::Read(input) => {
            Box::pin(passage::read(state, call, &resolved, input, evaluated)).await
        }
        EvidenceOperation::Overview(input) => {
            Box::pin(overview::overview(state, call, &resolved, input, evaluated)).await
        }
        EvidenceOperation::Map(input) => {
            Box::pin(map::map(
                map::MemberReader::Service(state),
                call,
                &resolved,
                input,
                evaluated,
            ))
            .await
        }
        EvidenceOperation::Verify(input) => {
            Box::pin(verify::verify(state, call, &resolved, input, evaluated)).await
        }
    };
    // Any refusal after resolution names the context while access holds.
    outcome.map_err(|mut error| {
        if !evidence_free(&error) {
            error.context.get_or_insert_with(|| {
                match (&request.operation, resolved.resolution.target()) {
                    // Only a document read uses the one folder it names.
                    (EvidenceOperation::Read(_), Some((read, _))) => {
                        evaluated.of(read.index.id).context(scope)
                    }
                    _ => evaluated.context(scope),
                }
            });
        }
        error
    })
}

/// The change that a refusal of an overview may hide from a caller who names an
/// earlier read. The place that the overview centers on, or the one folder that
/// was asked, refused before anything was compared with that read. So the
/// selection is resolved without the place and its scope is compared. Then each
/// folder of it that was not asked says which publication it has, also one that
/// cannot hold the place. `evaluated` has the answers.
async fn rebound(
    state: &Arc<State>,
    call: Call<'_>,
    selection: &ReadSelection<'_>,
    custody: &Custody,
    refused: &Unresolved,
    evaluated: &mut Evaluated,
) -> Result<Option<Stopped>, Stopped> {
    let Call {
        request,
        reader,
        context,
        ..
    } = call;
    let (EvidenceOperation::Overview(_), Some(sent)) = (&request.operation, &request.context)
    else {
        return Ok(None);
    };
    // Without a selection there is nothing to compare: a row of it refused.
    if matches!(refused, Unresolved::Selection(refused) if !refused.target) {
        return Ok(None);
    }
    let alone = ReadSelection {
        target: Target::Selection,
        ..*selection
    };
    let client = request.usage_client;
    let proved = prove(state, context, custody, &alone, client, evaluated).await?;
    let Proved {
        resolution,
        worker,
        reading: _reading,
        ..
    } = match proved {
        Ok(proved) => proved,
        Err(refused) => {
            let unpublished = evaluated.unpublished();
            return Ok(Some(unproven(call, refused, unpublished, evaluated)));
        }
    };
    let scope = resolution.scope.digest().map_err(|error| failed(&error))?;
    if sent.scope != scope {
        return Ok(Some(reader.changed(ChangedBinding::Scope)));
    }
    for read in &resolution.members {
        if evaluated.folders.contains_key(&read.index.id) {
            continue;
        }
        let locate = MemberOperation::Locate {
            at: Vec::new(),
            files: false,
        };
        let member = member_of(&resolution, read, None, locate);
        let authority = (read.base.clone(), scope);
        let answer = member_call(state, worker, authority, member, client, context).await?;
        evaluated.answer(read.index.id, answer);
    }
    Ok(evaluated
        .differs(sent)
        .then(|| reader.changed(ChangedBinding::Publication)))
}

/// The refusal of a selection that did not resolve. A changed publication comes
/// first: of any folder for a search or an overview, and for a document read only
/// of the folder that it is about. A resumed read then decides nothing while some
/// folder is silent, because what is missing may be there. `unpublished` says
/// that some folder which could hold it has no publication yet.
fn unproven(
    call: Call<'_>,
    refused: Unresolved,
    unpublished: bool,
    evaluated: &Evaluated,
) -> Stopped {
    let Call {
        request,
        request_digest,
        reader,
        ..
    } = call;
    if reader.agent {
        if call.names_place() && evaluated.silent() {
            return stop(EvidenceRefused::ScopedReadUnavailable);
        }
        let refusal = match &refused {
            Unresolved::Selection(refusal) | Unresolved::Location(refusal) => refusal,
        };
        if matches!(
            refusal.code,
            EvidenceRefused::LocationNotFound
                | EvidenceRefused::RepositoryNotFound
                | EvidenceRefused::RepositoryUnresolved
        ) {
            return reader.refuse(refusal.code);
        }
    }
    let sent = request.context.as_ref();
    let changed = |sent| match &request.operation {
        EvidenceOperation::Search(_)
        | EvidenceOperation::Overview(_)
        | EvidenceOperation::Map(_)
        | EvidenceOperation::Verify(_) => evaluated.moved(sent),
        EvidenceOperation::Read(_) => evaluated
            .about
            .is_some_and(|index_id| evaluated.of(index_id).moved(sent)),
    };
    if sent.is_some_and(changed) {
        return reader.changed(ChangedBinding::Publication);
    }
    let resumed = sent.is_some() || page_token(request).is_some();
    let undecided = match &refused {
        Unresolved::Selection(refused) | Unresolved::Location(refused) => {
            refused.code == EvidenceRefused::ScopedReadUnavailable
        }
    };
    if evaluated.exhausted() && (resumed || undecided) {
        return exhausted();
    }
    if evaluated.silent() && resumed {
        return stop(EvidenceRefused::ScopedReadUnavailable);
    }
    match refused {
        Unresolved::Selection(refused) => {
            // A place that is missing where nothing is published may appear
            // with the first publication, so its absence is not reported.
            let unproven = refused.code == EvidenceRefused::LocationNotFound && unpublished;
            let gone = match page_token(request) {
                _ if !refused.target => lost(request, request_digest, reader),
                // An earlier page proved the place, so its state has changed.
                Some(token) if !reader.agent => Some(stop(
                    read_continuation::unresolved(token, request_digest).into(),
                )),
                // No earlier page held the place, and `rebound` found that
                // nothing else changed.
                _ => None,
            };
            gone.unwrap_or_else(|| {
                if unproven {
                    stop(EvidenceRefused::ScopedReadUnavailable)
                } else {
                    reader.resolve(refused)
                }
            })
        }
        Unresolved::Location(refused) => moved(request, request_digest, reader, refused.code)
            .unwrap_or_else(|| reader.resolve(refused)),
    }
}

/// The refusal of an owner's paged read that names an earlier page, when its
/// selection no longer resolves: a group or a folder changed since. An agent
/// may have lost access instead, which only the scope refusal says.
fn lost(
    request: &EvidenceReadRequest,
    request_digest: &Sha256Digest,
    reader: &Reader,
) -> Option<Stopped> {
    if matches!(
        &request.operation,
        EvidenceOperation::Read(_) | EvidenceOperation::Verify(_)
    ) {
        return None;
    }
    if reader.agent {
        return None;
    }
    if request.context.is_some() {
        return Some(reader.changed(ChangedBinding::Scope));
    }
    let token = request.continuation.as_deref()?;
    Some(stop(
        read_continuation::unresolved(token, request_digest).into(),
    ))
}

/// The refusal of a paged read that names an earlier page, when a location of its
/// selection is missing now. That page proved each location, so a state that
/// could not be compared, because another member did not answer, has changed.
/// The version and the request of the token are judged before that.
fn moved(
    request: &EvidenceReadRequest,
    request_digest: &Sha256Digest,
    reader: &Reader,
    code: EvidenceRefused,
) -> Option<Stopped> {
    if reader.agent {
        return None;
    }
    let token = page_token(request)?;
    matches!(
        code,
        EvidenceRefused::LocationNotFound
            | EvidenceRefused::RepositoryNotFound
            | EvidenceRefused::RepositoryUnresolved
    )
    .then(|| stop(read_continuation::unresolved(token, request_digest).into()))
}

/// Where a resumed read starts. The version and the request of its token are
/// judged now. A position out of range is judged after the state, by
/// [`read_continuation::resume`]; until then the read starts at the front.
fn start(token: &str, request: &Sha256Digest, deepest: u32) -> Result<u32, ContinuationRefused> {
    let position = read_continuation::position(token, request)?;
    Ok(if position > deepest { 0 } else { position })
}

/// The page token of a search, an overview, a map or an outline. A document's
/// token is judged by its producer.
fn page_token(request: &EvidenceReadRequest) -> Option<&str> {
    match &request.operation {
        EvidenceOperation::Search(_)
        | EvidenceOperation::Overview(_)
        | EvidenceOperation::Map(_)
        | EvidenceOperation::Read(ReadInput { outline: true, .. }) => {
            request.continuation.as_deref()
        }
        EvidenceOperation::Read(_) | EvidenceOperation::Verify(_) => None,
    }
}

/// The deepest position that a page token of this operation may hold.
fn deepest(operation: &EvidenceOperation) -> u32 {
    match operation {
        EvidenceOperation::Read(_) => MAX_OUTLINE_ENTRIES,
        _ => MAX_DEPTH,
    }
}

/// The state that a page token binds: `context` and the versions of what the
/// operation's answers depend on. A token is issued and judged against this
/// one, so a changed ranking or rule ends old pages. The versions of a map are
/// the ones of the rules that `answer` ran.
fn sequence_state(
    operation: &EvidenceOperation,
    context: &ReadContext,
    answer: Option<&MapAnswer>,
) -> Result<Sha256Digest, Stopped> {
    let rules;
    let versions: Vec<&str> = match operation {
        EvidenceOperation::Search(_) => SEARCH_VERSIONS.to_vec(),
        EvidenceOperation::Read(ReadInput { outline: true, .. }) => vec![OUTLINE_VERSION],
        EvidenceOperation::Read(_) => vec![airk_core::agent_assist::document::DOCUMENT_SCHEMA],
        EvidenceOperation::Overview(_) => {
            rules = airk_kernel::project_profile::rule_versions();
            rules.iter().map(String::as_str).collect()
        }
        EvidenceOperation::Map(_) => {
            rules = answer
                .ok_or_else(|| stop(EvidenceRefused::ScopedReadUnavailable))?
                .version_names();
            let mut versions: Vec<_> = rules
                .iter()
                .map(String::as_str)
                .chain([MAP_EVIDENCE_VERSION])
                .collect();
            versions.sort_unstable();
            versions
        }
        // One answer has no sequence.
        EvidenceOperation::Verify(_) => Vec::new(),
    };
    context.state(&versions).map_err(|error| failed(&error))
}

/// The refusal of a request that names an earlier context or page which the
/// publications in `now` no longer answer, in the order the contract gives:
/// the context, then the token's state and position. A search or an overview is
/// compared with every folder that the context names, and a document read or a
/// verification with the folders that it asked.
fn superseded(
    request: &EvidenceReadRequest,
    request_digest: &Sha256Digest,
    scope: Sha256Digest,
    now: &Evaluated,
    reader: &Reader,
    answer: Option<&MapAnswer>,
) -> Result<Option<Stopped>, Stopped> {
    let sent = request.context.as_ref();
    let changed = |sent| match &request.operation {
        EvidenceOperation::Search(_)
        | EvidenceOperation::Overview(_)
        | EvidenceOperation::Map(_) => now.differs(sent),
        EvidenceOperation::Read(_) | EvidenceOperation::Verify(_) => now.moved(sent),
    };
    if sent.is_some_and(changed) {
        return Ok(Some(reader.changed(ChangedBinding::Publication)));
    }
    let Some(token) = page_token(request) else {
        return Ok(None);
    };
    let refuse = |refused| {
        let code = match refused {
            ContinuationRefused::Mismatch if reader.agent => EvidenceRefused::StaleContinuation,
            refused => refused.into(),
        };
        reader.refuse(code)
    };
    let Some(state) = now.state(scope) else {
        // Request binding is independent of whether all publications answered.
        return Ok(read_continuation::position(token, request_digest)
            .err()
            .map(refuse));
    };
    if answer.is_none() && matches!(request.operation, EvidenceOperation::Map(_)) {
        // No rule ran to an end, and a refusal of the read comes next.
        return Ok(None);
    }
    let state = sequence_state(&request.operation, &state, answer)?;
    let deepest = deepest(&request.operation);
    Ok(
        read_continuation::resume(token, request_digest, &state, deepest)
            .err()
            .map(refuse),
    )
}

impl Call<'_> {
    fn names_place(&self) -> bool {
        let locations = &self.request.locations;
        locations.include.is_some()
            || !locations.exclude.is_empty()
            || match &self.request.operation {
                EvidenceOperation::Read(_) | EvidenceOperation::Verify(_) => true,
                EvidenceOperation::Overview(input) => input.active_path.is_some(),
                EvidenceOperation::Map(input) => {
                    airk_kernel::change_map::names_path(&input.subject)
                }
                EvidenceOperation::Search(_) => false,
            }
    }

    /// A typed place needs an answer from the member that could hold it.
    /// An agent cannot learn why a place could not be proved.
    fn require_places(&self, resolved: &Resolved, evaluated: &Evaluated) -> Result<(), Stopped> {
        if !self.reader.agent {
            return Ok(());
        }
        let selection = &resolved.resolution;
        let map_path = matches!(
            &self.request.operation,
            EvidenceOperation::Map(input) if airk_kernel::change_map::names_path(&input.subject)
        );
        let unanswered = selection.members.iter().any(|read| {
            let id = read.index.id;
            let typed = map_path
                || selection
                    .target
                    .as_ref()
                    .is_some_and(|at| at.index_id == id)
                || !read.included.is_empty()
                || !read.excluded.is_empty()
                || !read.repositories.is_empty();
            typed
                && !evaluated.folders.get(&id).is_some_and(|folder| {
                    folder.silent.is_none() && matches!(folder.answered, Some(Some(_)))
                })
        });
        if unanswered || !selection.unproved.is_empty() {
            return Err(stop(EvidenceRefused::ScopedReadUnavailable));
        }
        Ok(())
    }

    fn superseded(
        &self,
        scope: Sha256Digest,
        now: &Evaluated,
        answer: Option<&MapAnswer>,
    ) -> Result<Option<Stopped>, Stopped> {
        let Self {
            request,
            request_digest,
            reader,
            ..
        } = self;
        superseded(request, request_digest, scope, now, reader, answer)
    }

    /// Where the page that this read shows begins, before its token's state is
    /// judged.
    fn start(&self) -> Result<u32, Stopped> {
        let Some(token) = page_token(self.request) else {
            return Ok(0);
        };
        match start(token, self.request_digest, deepest(&self.request.operation)) {
            // The agent's page binding is judged only after proving its place.
            Err(ContinuationRefused::Mismatch) if self.reader.agent => Ok(0),
            Err(refused) => Err(self.reader.refuse(refused.into())),
            Ok(position) => Ok(position),
        }
    }

    /// What one folder is asked.
    fn member(
        &self,
        resolved: &Resolved,
        read: &ResolvedRead,
        operation: MemberOperation,
    ) -> EvidenceMember {
        let refresh = resolved
            .just_refreshed
            .then(|| refreshed(self.request, read.index.id))
            .flatten();
        member_of(&resolved.resolution, read, refresh, operation)
    }

    /// One operation for one folder of the selection. What it answered from
    /// goes to `evaluated`.
    async fn ask(
        &self,
        state: &Arc<State>,
        resolved: &Resolved,
        read: &ResolvedRead,
        operation: MemberOperation,
        evaluated: &mut Evaluated,
    ) -> Result<Option<EvidenceMemberReply>, Stopped> {
        let member = self.member(resolved, read, operation);
        let authority = (read.base.clone(), resolved.scope);
        let client = self.request.usage_client;
        #[cfg(all(windows, debug_assertions, feature = "test-i4-fixture"))]
        delivery_gate::hold_member(read.index.id, self.context).await?;
        let answer = member_call(
            state,
            resolved.worker,
            authority,
            member,
            client,
            self.context,
        )
        .await?;
        let mut answer = evaluated.answer(read.index.id, answer);
        if let Some(EvidenceMemberReply::Page(page)) = &mut answer {
            evaluated.keep_contradiction(read.index.id, &mut page.freshness);
        }
        Ok(answer)
    }
}

/// What the frame of a worker's query holds beside the member of an evidence
/// read: its own names, the read attempt and the status receipt.
const QUERY_ENVELOPE_BYTES: usize = 1_024;

/// The bytes that the frame of a query with this member still has, or nothing
/// when the frame does not hold it.
fn room(member: EvidenceMember) -> Option<usize> {
    let bytes = serde_json::to_vec(&NativeRead::EvidenceRead(Box::new(member))).ok()?;
    (MAX_FRAME_BYTES - QUERY_ENVELOPE_BYTES).checked_sub(bytes.len())
}

/// The part of one folder in an operation.
fn member_of(
    resolution: &Resolution,
    read: &ResolvedRead,
    refresh: Option<FinishedRefresh>,
    operation: MemberOperation,
) -> EvidenceMember {
    EvidenceMember {
        audience: resolution.scope.audience,
        index_id: read.index.id,
        roots: read.roots.clone(),
        selection: read.member.clone(),
        included: read.included.clone(),
        excluded: read.excluded.clone(),
        repositories: read.repositories.clone(),
        refresh,
        operation,
    }
}

pub(super) async fn choose_base(
    state: &Arc<State>,
    listing: &airk_core::agent_scope::CatalogListing,
    base: &EvidenceBase,
) -> Result<Result<BaseChoice, ResolveRefused>, Stopped> {
    Ok(match base {
        EvidenceBase::Named { name } => location_resolution::named_base(listing, name),
        EvidenceBase::Workspace { path } => {
            let defaults = open_reads::load_workspace_defaults(state, listing.namespace)
                .await
                .map_err(|error| failed(&error))?;
            match defaults.matching(path) {
                Some(stored) => location_resolution::stored_base(
                    listing,
                    &stored.index_ids,
                    &stored.index_set_ids,
                ),
                None => location_resolution::covering_base(listing, path),
            }
        }
    })
}

/// The folders that the read's base names, inside the grant that holds it.
fn read_folders(
    listing: &airk_core::agent_scope::CatalogListing,
    base: &BaseChoice,
    held: Option<&Held>,
) -> BTreeSet<IndexId> {
    let within = held.and_then(|held| held.within.as_ref());
    let members = listing.memberships.iter();
    base.folders
        .iter()
        .copied()
        .chain(
            members
                .filter(|member| base.groups.contains(&member.project_id))
                .map(|member| member.index_id),
        )
        .filter(|index_id| within.is_none_or(|within| within.contains(index_id)))
        .collect()
}

/// Whether an agent may read exactly the same of `folders` under both.
fn reads_alike(
    admitted: &AvailabilitySnapshot,
    now: &AvailabilitySnapshot,
    folders: &BTreeSet<IndexId>,
) -> bool {
    admitted.revision == now.revision
        && folders
            .iter()
            .all(|index_id| admitted.folder(*index_id) == now.folder(*index_id))
}

/// What agents may read now. The rows are read in a transaction of their own,
/// and the registered directories are looked at after it, within the time of the
/// read. The rows are then read again, so the look answers for the rows of the
/// snapshot that is returned.
async fn availability(
    state: &Arc<State>,
    context: &ReadAttemptContext,
) -> Result<AvailabilitySnapshot, Stopped> {
    #[cfg(all(windows, debug_assertions, feature = "test-i4-fixture"))]
    let guarded = delivery_gate::availability_eyes(&state.eyes, context);
    #[cfg(all(windows, debug_assertions, feature = "test-i4-fixture"))]
    let eyes = &guarded;
    #[cfg(not(all(windows, debug_assertions, feature = "test-i4-fixture")))]
    let eyes = &state.eyes;
    let deadline = context.deadline();
    looking(eyes, deadline, |look| {
        let control = state.control_root.clone();
        async move {
            tokio::task::spawn_blocking(move || {
                ServiceRegistry::with_saved_before(&control, Some(deadline), None, |registry| {
                    registry.with_look(&look, |registry| registry.agent_availability_snapshot())
                })
            })
            .await?
        }
    })
    .await
    .map_err(|error| from_selection(tools_call::setup_refusal(error)))
}

/// How long after the last of its jobs a refresh can date the read that names
/// it. A later read may miss an edit that nothing reported.
const REFRESH_DATES_MS: u64 = 60_000;

/// What the refresh that a read names is to this read.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum NamedRefresh {
    /// Not a finished refresh of exactly the folders of this read.
    Invalid,
    /// It ended too long ago, or at a time that the clock has not reached.
    /// Freshness is derived as for any read.
    Past,
    JustEnded,
}

async fn named_refresh(
    state: &Arc<State>,
    resolution: &Resolution,
    refresh: &[FolderRefresh],
) -> Result<NamedRefresh, Stopped> {
    if !resolution.refreshed_by(refresh) {
        return Ok(NamedRefresh::Invalid);
    }
    let jobs: Vec<_> = (refresh.iter())
        .filter_map(|folder| {
            let member = resolution.member(folder.index_id)?;
            Some((*folder, member.index.backing.binding))
        })
        .collect();
    let control = state.control_root.clone();
    tokio::task::spawn_blocking(move || {
        let registry = ServiceRegistry::open_saved(&control)?;
        named_jobs(&registry, &jobs, super::unix_ms())
    })
    .await
    .map_err(|_| stop(EvidenceRefused::ScopedReadUnavailable))?
    .map_err(|_| stop(EvidenceRefused::ScopedReadUnavailable))
}

/// Judge each entry by its job record: an index job of its folder that
/// succeeded, with this attempt and this publication.
fn named_jobs(
    registry: &ServiceRegistry,
    jobs: &[(FolderRefresh, ProjectBinding)],
    now_ms: u64,
) -> Result<NamedRefresh> {
    let mut last = None;
    for (named, folder) in jobs {
        let job = match registry.job(named.job_id) {
            Ok(job) => job,
            Err(error) if error.downcast_ref() == Some(&JobError::UnknownJob) => {
                return Ok(NamedRefresh::Invalid);
            }
            Err(error) => return Err(error),
        };
        let finished = job.project == *folder
            && job.kind == JobKind::Index
            && job.state == JobState::Succeeded
            && job.attempts == named.attempt
            && job.outcome
                == Some(JobOutcome::Succeeded {
                    revision: Some(named.publication),
                });
        if !finished {
            return Ok(NamedRefresh::Invalid);
        }
        last = last.max(registry.job_succeeded_at(named.job_id, named.attempt)?);
    }
    Ok(if just_ended(last, now_ms) {
        NamedRefresh::JustEnded
    } else {
        NamedRefresh::Past
    })
}

/// Whether the last known end of the jobs is recent at `now_ms`. A job without
/// a known end ended before all others.
fn just_ended(last_ms: Option<u64>, now_ms: u64) -> bool {
    last_ms
        .and_then(|last| now_ms.checked_sub(last))
        .is_some_and(|age| age <= REFRESH_DATES_MS)
}

/// This member's own entry of the refresh list.
fn refreshed(
    request: &EvidenceReadRequest,
    folder: airk_core::index_catalog::IndexId,
) -> Option<FinishedRefresh> {
    (request.refresh.iter().copied())
        .find(|refresh| refresh.index_id == folder)
        .map(Into::into)
}

/// One folder's part, through a session that holds exactly `authority`. A
/// folder that could not answer is silent; access lost is a refusal. Opening,
/// reading and releasing the session all end by the call's original deadline,
/// and a caller that leaves ends the first two at once.
async fn member_call(
    state: &Arc<State>,
    worker: Worker,
    authority: (MemberSelection, Sha256Digest),
    member: EvidenceMember,
    client: airk_core::usage::ClientFamily,
    context: &ReadAttemptContext,
) -> Result<Result<EvidenceMemberReply, Silence>, Stopped> {
    // A selection that no frame holds is refused as one, before a session of
    // the folder opens. Its silence would look like a folder that is away.
    if room(member.clone()).is_none() {
        let refused = EvidenceRefused::SelectionTooLarge;
        return Err(stop(if member.audience == ReadAudience::Agent {
            refused.for_agent()
        } else {
            refused
        }));
    }
    let session = async {
        tools_call::open_folder_session(
            state,
            worker.reader,
            worker.namespace,
            member.index_id,
            Some((authority, member.audience)),
            client,
        )
        .await
        .map_err(from_selection)
    };
    let (backend, _) = bounded(context, Box::pin(session)).await?;
    let read = backend.evidence_member(member, context.clone());
    match Box::pin(read_and_release(backend.as_ref(), read, context)).await {
        None => Err(stop(EvidenceRefused::ReadAttemptExpired)),
        Some(Ok(value)) => member_reply(value),
        Some(Err(error)) if error.is::<ScopeReadRefused>() => {
            Err(stop(EvidenceRefused::ScopedReadUnavailable))
        }
        Some(Err(_)) => Ok(Err(Silence::Lost)),
    }
}

/// What a worker's envelope says instead of a typed answer. The worker had read
/// no evidence when it was made.
pub(super) enum Envelope {
    /// The session was admitted, and only then did its worker fail to start.
    Exhausted,
    Retry(ManagementRetry),
    /// Anything else, whose text goes no further.
    Unavailable,
}

/// The worker's own failure is a bare body. A tool result has the same body as
/// its structured copy or its text. A setup refusal is an `error` in that body,
/// and a read that found the storage busy has its retry in the body itself,
/// with `status` `retry`.
pub(super) fn envelope(value: &Value) -> Envelope {
    let body = value
        .get("structuredContent")
        .cloned()
        .or_else(|| {
            let text = value.pointer("/content/0/text")?.as_str()?;
            serde_json::from_str(text).ok()
        })
        .unwrap_or_else(|| value.clone());
    let busy = if body["status"] == "retry" {
        &body
    } else {
        &body["error"]
    };
    if busy["code"] == WORKER_START_EXHAUSTED {
        return Envelope::Exhausted;
    }
    match busy["code"].as_str() {
        Some(code) if busy["retryable"] == Value::Bool(true) => Envelope::Retry(ManagementRetry {
            code: code.into(),
            retry_after_ms: busy["retry_after_ms"]
                .as_u64()
                .and_then(std::num::NonZeroU64::new)
                .unwrap_or(REGISTRY_BUSY_RETRY_MS),
        }),
        _ => Envelope::Unavailable,
    }
}

/// The worker's typed answer, or what its envelope says instead.
fn member_reply(value: Value) -> Result<Result<EvidenceMemberReply, Silence>, Stopped> {
    if value.get("state").is_some() {
        return serde_json::from_value(value)
            .context("invalid native evidence member reply")
            .map(Ok)
            .map_err(|error| failed(&error));
    }
    match envelope(&value) {
        Envelope::Exhausted => Ok(Err(Silence::Exhausted)),
        Envelope::Retry(busy) => Err(retry(busy)),
        Envelope::Unavailable => Err(stop(EvidenceRefused::ScopedReadUnavailable)),
    }
}

/// One merged result: its member's equal-weight fusion score, then the result.
struct Ranked {
    score: f64,
    result: SearchResult,
}

fn merged_order(
    order: airk_core::result_page::ResultOrder,
    one: &Ranked,
    two: &Ranked,
) -> Ordering {
    one.result
        .order_key(order)
        .cmp(&two.result.order_key(order))
        .then(two.score.total_cmp(&one.score))
        .then_with(|| one.result.tie_key().cmp(&two.result.tie_key()))
}

async fn search(
    state: &Arc<State>,
    call: Call<'_>,
    resolved: &Resolved,
    input: &SearchInput,
    evaluated: &mut Evaluated,
) -> Result<EvidenceReadReply, Stopped> {
    let Call {
        request,
        request_digest,
        reader,
        ..
    } = call;
    let start = call.start()?;
    #[cfg(all(windows, debug_assertions, feature = "test-i4-fixture"))]
    delivery_gate::hold(delivery_gate::Step::Members, call.context).await?;
    // Every member reads as deep as the page needs, so the merged prefix is
    // exact up to its end.
    let depth = start.saturating_add(input.limit).min(MAX_DEPTH);
    let mut pages: Vec<(&ResolvedRead, Option<EvidenceMemberPage>)> = Vec::new();
    let mut refused = None;
    for read in &resolved.resolution.members {
        let operation = MemberOperation::Search {
            input: input.clone(),
            depth,
        };
        let page = match call
            .ask(state, resolved, read, operation, evaluated)
            .await?
        {
            Some(EvidenceMemberReply::Page(page)) => Some(*page),
            Some(EvidenceMemberReply::Refused { code, .. }) => {
                refused.get_or_insert(code);
                None
            }
            Some(EvidenceMemberReply::DocumentRefused { .. }) => {
                return Err(stop(EvidenceRefused::ScopedReadUnavailable));
            }
            Some(EvidenceMemberReply::Unpublished) | None => None,
        };
        pages.push((read, page));
    }
    if reader.agent
        && let Some(code) = refused
    {
        return Err(reader.refuse(code));
    }
    call.require_places(resolved, evaluated)?;
    // An owner can learn that their earlier page changed even when a member
    // refused. An agent needs a resolved place before learning page state.
    if let Some(changed) = call.superseded(resolved.scope, evaluated, None)? {
        return Err(changed);
    }
    if let Some(code) = refused {
        return Err(
            moved(request, request_digest, reader, code).unwrap_or_else(|| reader.refuse(code))
        );
    }
    if !reader.agent
        && let Some(unanswered) = evaluated.unanswered()
    {
        return Err(unanswered);
    }
    let read_context = evaluated.context(resolved.scope);
    let state_digest = sequence_state(&request.operation, &read_context, None)?;
    let answers: Vec<_> = pages
        .iter()
        .map(|(read, page)| {
            page.as_ref()
                .ok_or_else(|| evaluated.unread(read.index.id, reader))
        })
        .chain(resolved.unproved(evaluated, reader).into_iter().map(Err))
        .collect();
    let Merged {
        output,
        mut gaps,
        settled,
        next,
    } = merge(input, start, page_token(request).is_some(), &answers)
        .map_err(|code| reader.refuse(code))?;
    let continuation = next
        .map(|next| read_continuation::issue(request_digest, &state_digest, next))
        .transpose()
        .map_err(|error| failed(&error))?;
    if resolved.resolution.restricted {
        gaps.insert(CoverageGap::Restricted {});
    }
    let status = status(resolved, &observed(&pages), gaps)?;
    let max_bytes = call.room(&read_context)?;
    fit(
        EvidenceReadReply {
            status,
            result: EvidenceResult::Search(output),
            continuation,
            context: read_context,
        },
        max_bytes,
        Some(&Sequence {
            request: request_digest,
            state: state_digest,
            start,
            settled,
        }),
    )
}

impl Resolved {
    /// The gaps of the folders whose typed locations nobody could prove. This
    /// read returns nothing from them.
    fn unproved(&self, evaluated: &Evaluated, reader: &Reader) -> Vec<CoverageGap> {
        self.resolution
            .unproved
            .iter()
            .map(|index_id| evaluated.unread(*index_id, reader))
            .collect()
    }
}

/// One page of the merged members.
struct Merged {
    output: SearchOutput,
    gaps: BTreeSet<CoverageGap>,
    /// Every member's order is settled, so a token may continue the page.
    settled: bool,
    /// Where the next page starts, when there is one.
    next: Option<u32>,
}

/// Merge what the members found and cut the page that starts at `start`. A
/// member without a page leaves its gap.
///
/// The total is exact only when every member counted every match and settled its
/// order. A member that stopped early leaves the order after a token unsettled,
/// so a `resumed` page then shows no row. Such a read cannot say either that the
/// filter hid every match. No page reaches past the shared depth limit, whatever
/// the members hold together.
fn merge(
    input: &SearchInput,
    start: u32,
    resumed: bool,
    members: &[Result<&EvidenceMemberPage, CoverageGap>],
) -> Result<Merged, EvidenceRefused> {
    let mut merged: Vec<Ranked> = Vec::new();
    let mut gaps: BTreeSet<CoverageGap> = BTreeSet::new();
    let (mut complete, mut settled) = (true, true);
    let mut count = 0u64;
    let mut notice: Option<FilterNotice> = None;
    let mut every_hidden = true;
    let mut verification: Vec<CitedSource> = Vec::new();
    for member in members {
        let page = match member {
            Ok(page) => page,
            Err(gap) => {
                settled = false;
                gaps.insert(gap.clone());
                continue;
            }
        };
        gaps.extend(page.gaps.iter().cloned());
        let MemberOutput::Search(found) = &page.output else {
            return Err(EvidenceRefused::ScopedReadUnavailable);
        };
        if !found.stable {
            settled = false;
            // The reply says why it is partial, whatever the member said.
            if !page.gaps.contains(&CoverageGap::SizeBudget {}) {
                gaps.insert(CoverageGap::TimeBudget {});
            }
        }
        match found.total {
            ResultTotal::Exact { count: member } => count += member,
            ResultTotal::AtLeast { count: member } => {
                count += member;
                complete = false;
            }
            ResultTotal::Unknown {} => complete = false,
        }
        match &found.filtered {
            Some(filtered) => {
                every_hidden &= filtered.hid_every_match;
                notice
                    .get_or_insert(FilterNotice {
                        hid_every_match: false,
                        hidden: Vec::new(),
                    })
                    .hidden
                    .extend(filtered.hidden.iter().copied());
            }
            None => every_hidden &= found.hits.is_empty(),
        }
        verification.extend(found.verification.iter().cloned());
        merged.extend(found.hits.iter().map(|hit| Ranked {
            score: rank_contribution(hit.rank as usize),
            result: hit.result.clone(),
        }));
    }
    // Members never share evidence (each row names its folder), and each
    // member already holds one row per file and locator; a repeated row is
    // a producer fault, not a result.
    merged.sort_by(|one, two| merged_order(input.order, one, two));
    let before = merged.len();
    merged.dedup_by(|one, two| one.result.tie_key() == two.result.tie_key());
    if merged.len() != before {
        return Err(EvidenceRefused::ScopedReadUnavailable);
    }
    let filtered = notice.map(|mut notice| {
        notice.hid_every_match = every_hidden && merged.is_empty() && complete && settled;
        notice.hidden.sort();
        notice.hidden.dedup();
        notice
    });
    let reachable = merged.len().min(MAX_DEPTH as usize);
    let page = page_of(
        start as usize,
        input.limit as usize,
        reachable,
        (resumed, settled),
    )?;
    let end = page.end as u32;
    let results: Vec<SearchResult> = merged.drain(page).map(|ranked| ranked.result).collect();
    verification.sort_by(|one, two| one.at.cmp(&two.at));
    let mut exact = complete && settled;
    let mut next = None;
    if u64::from(end) < count {
        if end >= MAX_DEPTH {
            // The sequence offers no position past the depth limit.
            gaps.insert(CoverageGap::DepthLimit {});
            exact = false;
        } else if settled && !results.is_empty() {
            next = Some(end);
        }
    }
    Ok(Merged {
        output: SearchOutput {
            verification: beside(&results, &verification),
            results,
            total: if exact {
                ResultTotal::Exact { count }
            } else {
                ResultTotal::AtLeast { count }
            },
            filtered,
        },
        gaps,
        settled,
        next,
    })
}

/// The rows that a page shows, of the `rows` that the merged prefix can offer.
/// A resumed page shows none when the order is not settled. In a settled
/// sequence a token always has a row after it.
fn page_of(
    start: usize,
    limit: usize,
    rows: usize,
    (resumed, settled): (bool, bool),
) -> Result<std::ops::Range<usize>, ContinuationRefused> {
    if resumed && !settled {
        return Ok(0..0);
    }
    if resumed && start >= rows {
        return Err(ContinuationRefused::Invalid);
    }
    Ok(start..start.saturating_add(limit).min(rows))
}

/// What one member answered: its publication and freshness, or nothing.
type Observed<'a> = (
    &'a ResolvedRead,
    Option<(airk_core::identity::RevisionToken, &'a FolderFreshness)>,
);

fn observed<'a>(pages: &'a [(&'a ResolvedRead, Option<EvidenceMemberPage>)]) -> Vec<Observed<'a>> {
    pages
        .iter()
        .map(|(read, page)| {
            (
                *read,
                page.as_ref().map(|page| (page.revision, &page.freshness)),
            )
        })
        .collect()
}

/// Whether a gap names a folder that gave no evidence.
fn is_unavailable(gap: &CoverageGap) -> bool {
    matches!(gap, CoverageGap::MemberUnavailable { .. })
}

/// One `ReadStatus` for what the members read. It names only members that
/// answered and only locations in them. A folder that gave no evidence makes
/// the summary freshness `unknown`, also when none gave any.
fn status(
    resolved: &Resolved,
    observed: &[Observed<'_>],
    gaps: BTreeSet<CoverageGap>,
) -> Result<ReadStatus, Stopped> {
    let members: Vec<SelectedMember> = observed
        .iter()
        .filter_map(|(read, page)| {
            page.map(|(revision, _)| SelectedMember {
                index_id: read.index.id,
                name: read.index.name.clone(),
                revision,
            })
        })
        .collect();
    let shown = resolved.resolution.shown();
    let selection = LocationSet {
        include: shown
            .include
            .into_iter()
            .filter(|arm| {
                members
                    .iter()
                    .any(|member| member.index_id == arm.at.index_id)
            })
            .collect(),
        exclude: shown
            .exclude
            .into_iter()
            .filter(|at| members.iter().any(|member| member.index_id == at.index_id))
            .collect(),
    };
    let folders: Vec<FolderFreshness> = observed
        .iter()
        .filter_map(|(_, page)| page.map(|(_, freshness)| freshness.clone()))
        .filter(|freshness| freshness.index_id.is_some())
        .collect();
    let unread = gaps.iter().any(is_unavailable);
    let coverage_gaps = CoverageGap::bounded(gaps);
    let summary = IndexFreshness::summary(&folders);
    ReadStatus {
        scope: resolved.resolution.label.clone(),
        members,
        selection,
        coverage: if coverage_gaps.is_empty() {
            CoverageState::Complete
        } else {
            CoverageState::Partial
        },
        coverage_gaps,
        index_freshness: if unread {
            Some(IndexFreshness::Unknown)
        } else {
            summary
        },
        folders,
    }
    .checked()
    .and_then(ReadStatus::for_evidence)
    .map_err(|error| failed(&error))
}

/// Room for what one member adds to a read beside its gaps and output: its
/// freshness record, whose fields are all of bounded length, and the names that
/// wrap the output.
const MEMBER_ENVELOPE_BYTES: u64 = 1024;

/// What is left of the reply for the member's gaps and output, after the status
/// and context that this read will report around them. A limit that leaves
/// nothing is too small for this selection.
fn payload_bytes(
    call: Call<'_>,
    resolved: &Resolved,
    read: &ResolvedRead,
    unproved: &[CoverageGap],
) -> Result<u64, Stopped> {
    let longest = RevisionToken {
        incarnation: resolved.worker.namespace,
        generation: u64::MAX,
        revision: resolved.scope,
    };
    let freshness =
        FolderFreshness::unavailable(Some(read.index.id), FreshnessCoverage::Selection, u64::MAX);
    let gaps = [CoverageGap::SizeBudget {}, CoverageGap::Restricted {}]
        .into_iter()
        .chain(unproved.iter().cloned())
        .collect();
    let status = status(resolved, &[(read, Some((longest, &freshness)))], gaps)?;
    let context = ReadContext {
        scope: resolved.scope,
        publications: vec![MemberPublication {
            index_id: read.index.id,
            revision: Some(longest),
        }],
    };
    let max_bytes = call.room(&context)?;
    let around = serde_json::to_vec(&(status, context))
        .map_err(|error| failed(&error.into()))?
        .len() as u64;
    max_bytes
        .checked_sub(around + MEMBER_ENVELOPE_BYTES)
        .filter(|left| *left > 0)
        .ok_or_else(|| stop(EvidenceRefused::InvalidArguments))
}

/// T10's typed document refusal, with its own code and its own guidance, which
/// names no path. Its scope and not-indexed codes never reach here: the worker
/// reports those as `location_not_found`.
fn document_refused(code: airk_core::agent_assist::tools::AgentToolErrorCode) -> Stopped {
    use airk_core::agent_assist::{document::document_error, tools::AgentToolErrorCode};
    let retryable = matches!(
        code,
        AgentToolErrorCode::IndexUnavailable | AgentToolErrorCode::Stale
    );
    Box::new(EvidenceReadError {
        code: code.as_str().into(),
        message: document_error(code).message,
        retryable,
        retry_after_ms: None,
        details: None,
        context: None,
    })
}

/// How a search or a map goes on after a page that ends early: where the page starts,
/// under which request and state, and whether every member's order is settled,
/// so that a token may continue it.
struct Sequence<'a> {
    request: &'a Sha256Digest,
    state: Sha256Digest,
    start: u32,
    settled: bool,
}

/// Rows that cite files, whose source checks stand beside them.
trait Cites {
    fn cites(&self, at: &Location) -> bool;
}

impl Cites for SearchResult {
    fn cites(&self, at: &Location) -> bool {
        self.at == *at
    }
}

impl Cites for Relationship {
    fn cites(&self, at: &Location) -> bool {
        self.citations
            .iter()
            .chain(&self.target_citations)
            .any(|citation| citation.at == *at)
    }
}

/// The checks of the files that `rows` cite.
fn beside<T: Cites>(rows: &[T], checks: &[CitedSource]) -> Vec<CitedSource> {
    checks
        .iter()
        .filter(|check| rows.iter().any(|row| row.cites(&check.at)))
        .cloned()
        .collect()
}

/// `reply` as it is measured: the live state of its folders and files at its
/// longest, so equal requests at one publication show equal rows whatever the
/// files say now. A read of one file has room for its own check already.
fn measured(reply: &EvidenceReadReply) -> Result<EvidenceReadReply, Stopped> {
    let longest = longest_state().map_err(|error| failed(&error))?;
    let longest = |checks: &[CitedSource]| {
        checks
            .iter()
            .map(|check| CitedSource {
                at: check.at.clone(),
                check: longest,
            })
            .collect()
    };
    let result = match &reply.result {
        EvidenceResult::Search(output) => EvidenceResult::Search(SearchOutput {
            verification: longest(&output.verification),
            ..output.clone()
        }),
        EvidenceResult::Map(output) => EvidenceResult::Map(Box::new(ChangeMapReply {
            verification: longest(&output.verification),
            ..output.as_ref().clone()
        })),
        // Their parts were measured where they were made.
        EvidenceResult::Read(_) | EvidenceResult::Overview(_) | EvidenceResult::Verify(_) => {
            return Err(stop(EvidenceRefused::ScopedReadUnavailable));
        }
    };
    Ok(EvidenceReadReply {
        status: reply.status.reserved(),
        result,
        continuation: reply.continuation.clone(),
        context: reply.context.clone(),
    })
}

/// Hold a reply to its byte limit. Its named gaps give way to `size_budget`
/// before any row does, and the first of them that fit stay. Only then does a
/// search page end earlier, with a token where the shorter page ended, or with
/// the size gap when it may not continue. `restricted` is never dropped, nor is
/// the last gap that says why the summary freshness is unknown. Equal replies
/// are cut alike.
fn fit(
    reply: EvidenceReadReply,
    max_bytes: u64,
    sequence: Option<&Sequence<'_>>,
) -> Result<EvidenceReadReply, Stopped> {
    let fits = |reply: &EvidenceReadReply| match &reply.result {
        EvidenceResult::Search(_) | EvidenceResult::Map(_) => {
            measured(reply).is_ok_and(|reply| within(&reply, max_bytes))
        }
        _ => within(reply, max_bytes),
    };
    // Not even an empty page fits.
    trimmed(reply, fits, sequence)?.ok_or_else(|| stop(EvidenceRefused::InvalidArguments))
}

fn within(reply: &EvidenceReadReply, max_bytes: u64) -> bool {
    serde_json::to_vec(reply).is_ok_and(|bytes| bytes.len() as u64 <= max_bytes)
}

/// [`fit`] by the size that `fits` measures, or nothing when the reply is still
/// too long without its named gaps and its rows.
fn trimmed(
    mut reply: EvidenceReadReply,
    fits: impl Fn(&EvidenceReadReply) -> bool,
    sequence: Option<&Sequence<'_>>,
) -> Result<Option<EvidenceReadReply>, Stopped> {
    if fits(&reply) {
        return Ok(Some(reply));
    }
    let whole = Uncut::take(&mut reply);
    let named = whole.named.len();
    // The first in the declared order is a folder that gave no evidence.
    let floor = usize::from(whole.named.first().is_some_and(is_unavailable));
    let mut holds = |shown, kept| {
        whole.cut(&mut reply, shown, kept, sequence)?;
        Ok::<_, Stopped>(fits(&reply))
    };
    let mut found = None;
    for shown in (0..=whole.rows.count()).rev() {
        if holds(shown, named)? {
            found = Some((shown, named));
            break;
        }
        if holds(shown, floor)? {
            // Some of the named gaps fit, and one more never takes less room.
            let (mut kept, mut over) = (floor, named);
            while over - kept > 1 {
                let middle = kept + (over - kept) / 2;
                if holds(shown, middle)? {
                    kept = middle;
                } else {
                    over = middle;
                }
            }
            found = Some((shown, kept));
            break;
        }
    }
    let Some((shown, kept)) = found else {
        return Ok(None);
    };
    whole.cut(&mut reply, shown, kept, sequence)?;
    reply.status = reply.status.checked().map_err(|error| failed(&error))?;
    Ok(Some(reply))
}

/// The rows of a reply that has pages, with the checks of all their files.
enum Rows {
    None,
    Search(Vec<SearchResult>, Vec<CitedSource>),
    Map(Vec<Relationship>, Vec<CitedSource>),
}

impl Rows {
    fn count(&self) -> usize {
        match self {
            Self::None => 0,
            Self::Search(rows, _) => rows.len(),
            Self::Map(rows, _) => rows.len(),
        }
    }
}

/// What a reply held before [`fit`] cut it.
struct Uncut {
    rows: Rows,
    /// Only a search and a map have a total.
    total: Option<ResultTotal>,
    continuation: Option<String>,
    /// Gaps that name a folder, a path or a count, in their declared order.
    named: Vec<CoverageGap>,
    anonymous: Vec<CoverageGap>,
}

impl Uncut {
    fn take(reply: &mut EvidenceReadReply) -> Self {
        let (rows, total) = match &mut reply.result {
            EvidenceResult::Search(output) => (
                Rows::Search(
                    std::mem::take(&mut output.results),
                    std::mem::take(&mut output.verification),
                ),
                Some(output.total),
            ),
            EvidenceResult::Map(output) => (
                Rows::Map(
                    std::mem::take(&mut output.relationships),
                    std::mem::take(&mut output.verification),
                ),
                Some(output.total),
            ),
            // An overview shows fewer claims by building a shorter page, and an
            // outline ends where its worker's share did.
            EvidenceResult::Read(_) | EvidenceResult::Overview(_) | EvidenceResult::Verify(_) => {
                (Rows::None, None)
            }
        };
        let (anonymous, named) = std::mem::take(&mut reply.status.coverage_gaps)
            .into_iter()
            .partition(|gap| {
                matches!(
                    gap,
                    CoverageGap::TimeBudget {}
                        | CoverageGap::SizeBudget {}
                        | CoverageGap::DepthLimit {}
                        | CoverageGap::Restricted {}
                )
            });
        Self {
            rows,
            total,
            continuation: reply.continuation.take(),
            named,
            anonymous,
        }
    }

    /// Give `reply` the first `shown` rows and the first `kept` named gaps, and
    /// what follows from them: the token, the total, the coverage and the size
    /// gap.
    fn cut(
        &self,
        reply: &mut EvidenceReadReply,
        shown: usize,
        kept: usize,
        sequence: Option<&Sequence<'_>>,
    ) -> Result<(), Stopped> {
        let shorter = shown < self.rows.count();
        reply.continuation = match sequence {
            Some(sequence) if shorter && shown > 0 && sequence.settled => Some(
                read_continuation::issue(
                    sequence.request,
                    &sequence.state,
                    sequence.start + shown as u32,
                )
                .map_err(|error| failed(&error))?,
            ),
            _ if shorter => None,
            _ => self.continuation.clone(),
        };
        let ended = shorter && reply.continuation.is_none();
        let mut gaps: BTreeSet<CoverageGap> = self
            .anonymous
            .iter()
            .chain(&self.named[..kept])
            .cloned()
            .collect();
        if ended || kept < self.named.len() {
            gaps.insert(CoverageGap::SizeBudget {});
        }
        reply.status.coverage = if gaps.is_empty() {
            CoverageState::Complete
        } else {
            CoverageState::Partial
        };
        reply.status.coverage_gaps = CoverageGap::bounded(gaps);
        let total = |total: ResultTotal| match total {
            // The rest can no longer be reached from this page.
            ResultTotal::Exact { count } if ended => ResultTotal::AtLeast { count },
            total => total,
        };
        match (&mut reply.result, &self.rows, self.total) {
            (EvidenceResult::Search(output), Rows::Search(rows, checks), Some(all)) => {
                output.results = rows[..shown].to_vec();
                output.verification = beside(&output.results, checks);
                output.total = total(all);
            }
            (EvidenceResult::Map(output), Rows::Map(rows, checks), Some(all)) => {
                output.relationships = rows[..shown].to_vec();
                output.verification = beside(&output.relationships, checks);
                output.total = total(all);
            }
            _ => {}
        }
        Ok(())
    }
}

/// The legacy tools that run on this executor.
#[derive(Clone, Copy)]
enum LegacyTool {
    Find,
    Related,
    Document,
}

impl LegacyTool {
    fn of(tool: &str) -> Option<Self> {
        match airk_core::tool_names::operation(tool) {
            "find_code" => Some(Self::Find),
            "related_code" => Some(Self::Related),
            airk_core::agent_assist::document::TOOL => Some(Self::Document),
            _ => None,
        }
    }

    /// The schema that a Find or Related reply names beside the native fields.
    /// A document has its own shape.
    fn schema(self) -> Option<&'static str> {
        match self {
            Self::Find => Some(airk_core::evidence_read::SEARCH_VERSION),
            Self::Related => Some(airk_core::change_map::RELATED_SCHEMA),
            Self::Document => None,
        }
    }

    /// What [`Self::schema`] adds to the native reply.
    fn shape_bytes(self) -> u64 {
        self.schema()
            .map_or(0, |schema| (r#""schema":"","#.len() + schema.len()) as u64)
    }
}

/// Whether `tool` runs on this executor: `find_code`, `related_code` and
/// `read_document`.
pub(super) fn is_tool(tool: &str) -> bool {
    LegacyTool::of(tool).is_some()
}

/// A refusal that an agent's adapter decides before the executor runs, in the
/// executor's own shape and in the form an agent may see. A name that does not
/// exist and one that the owner withholds therefore look alike.
pub(super) fn agent_refusal(code: &str) -> Value {
    let code = EvidenceRefused::from_code(code).unwrap_or(EvidenceRefused::ScopedReadUnavailable);
    tool_failure(&Reader { agent: true }.refuse(code))
}

/// One legacy evidence tool call on this executor, under the adapter's held
/// authority. Its arguments are translated or refused before anything
/// resolves; Find replies `airk.agent.find/2`, Related `airk.agent.related/2`,
/// Read T10's `airk.agent.document/2`, and every refusal is the typed error in
/// the tool shape. A page token and read context travel as `continuation` and
/// `context`. A tool that the settings turned off answers that it is off, as
/// on every other route.
///
/// The reply of Find and Related is always the full one. `mode` stands for `response_mode` when
/// the arguments do not name it, as for every tool that takes one, and the
/// translator refuses a mode that the full reply does not satisfy. Read takes
/// no mode.
///
/// `context` ends at the operation's own time limit, which the entry of the
/// call took ([`ReadAttemptContext::within_operation`]).
#[allow(clippy::too_many_arguments)]
pub(super) async fn tool(
    state: &Arc<State>,
    mut held: Held,
    audience: ReadAudience,
    tool: &str,
    mut arguments: serde_json::Map<String, Value>,
    mode: ToolResponseMode,
    client: airk_core::usage::ClientFamily,
    context: ReadAttemptContext,
) -> Value {
    let Some(legacy) = LegacyTool::of(tool) else {
        return tool_failure(&stop(EvidenceRefused::ScopedReadUnavailable));
    };
    if let Some(refusal) = context.tool_availability_refusal(tool) {
        return serde_json::to_value(refusal)
            .unwrap_or_else(|_| tool_failure(&stop(EvidenceRefused::ScopedReadUnavailable)));
    }
    let translated = held.narrow(&mut arguments).and_then(|()| match legacy {
        LegacyTool::Document => read_request(&mut arguments, client, &context),
        LegacyTool::Find => {
            find_request(&mut arguments, mode, client, &context).map(|request| (request, None))
        }
        LegacyTool::Related => {
            related_request(&mut arguments, mode, client, &context).map(|request| (request, None))
        }
    });
    let (request, index) = match translated {
        Ok(translated) => translated,
        Err(code) => return tool_failure(&stop(code)),
    };
    let limits = match request.check() {
        Ok(limits) => limits,
        Err(code) => return tool_failure(&stop(code)),
    };
    let context = context.narrowed(Instant::now() + Duration::from_millis(limits.time_ms));
    let answer = Box::pin(read(
        state,
        &request,
        Some(&held),
        Shape::Legacy(legacy.shape_bytes()),
        &context,
        audience,
        &mut Evaluated::default(),
    ))
    .await;
    // Delivery is judged exactly as for the pipe's reply.
    let reply = match deliverable(&context, answer) {
        Ok(reply) => reply,
        Err(error) => return tool_failure(&error),
    };
    match legacy.schema() {
        None => document_reply(reply, index.as_deref()),
        Some(schema) => match serde_json::to_value(&reply) {
            Ok(mut body) => {
                body["schema"] = schema.into();
                airk_mcp::response::success(body)
            }
            Err(_) => tool_failure(&stop(EvidenceRefused::ScopedReadUnavailable)),
        },
    }
}

/// The evidence tools of a caller that makes several calls under one authority.
pub(super) struct Reads {
    pub(super) state: Arc<State>,
    pub(super) held: Held,
    pub(super) audience: ReadAudience,
    pub(super) client: airk_core::usage::ClientFamily,
}

/// A multi-read response can retain a map from before its later constituent
/// reads. Keep the original visibility until the full response is checked.
pub(super) struct ReviewAvailability {
    admitted: AvailabilitySnapshot,
    folders: BTreeSet<IndexId>,
}

impl Reads {
    pub(super) async fn review_availability(
        &self,
        context: &ReadAttemptContext,
    ) -> Result<Option<ReviewAvailability>, Stopped> {
        if self.audience == ReadAudience::Owner {
            return Ok(None);
        }
        let listing = bounded(context, async {
            open_reads::listing_before_query(&self.state)
                .await
                .map_err(from_selection)
        })
        .await?;
        let admitted = bounded(context, availability(&self.state, context)).await?;
        let folders = read_folders(&listing, &self.held.base, Some(&self.held));
        Ok(Some(ReviewAvailability { admitted, folders }))
    }

    pub(super) async fn finish_review(
        &self,
        context: &ReadAttemptContext,
        before: Option<ReviewAvailability>,
    ) -> Result<(), Stopped> {
        live(context)?;
        if let Some(before) = before {
            let now = bounded(context, availability(&self.state, context)).await?;
            if !reads_alike(&before.admitted, &now, &before.folders) {
                return Err(stop(EvidenceRefused::ScopedReadUnavailable));
            }
        }
        Ok(())
    }

    /// One [`tool`] call within its own time limit and the caller's.
    pub(super) async fn call(
        &self,
        name: &str,
        arguments: serde_json::Map<String, Value>,
        context: &ReadAttemptContext,
    ) -> Value {
        tool(
            &self.state,
            self.held.clone(),
            self.audience,
            name,
            arguments,
            ToolResponseMode::Full,
            self.client,
            context.clone().within_operation(name),
        )
        .await
    }
}

/// The owner's Find, Related or Read of one registered folder (`ToolSelection::Project`
/// over the pipe): that folder whole, under the owner's custody, on this
/// executor. A binding the catalog does not list reads nothing.
pub(super) async fn project_tool(
    state: &Arc<State>,
    binding: airk_core::service::ProjectBinding,
    tool: &str,
    arguments: serde_json::Map<String, Value>,
    mode: ToolResponseMode,
    client: airk_core::usage::ClientFamily,
    context: ReadAttemptContext,
) -> Value {
    let listing = match bounded(&context, async {
        open_reads::listing_before_query(state)
            .await
            .map_err(from_selection)
    })
    .await
    {
        Ok(listing) => listing,
        Err(error) => return tool_failure(&error),
    };
    let Some(folder) = listing.folder_of(binding) else {
        return tool_failure(&stop(EvidenceRefused::ScopedReadUnavailable));
    };
    let held = Held {
        base: BaseChoice {
            folders: vec![folder],
            groups: Vec::new(),
        },
        within: None,
        grant: None,
        requested: None,
    };
    self::tool(
        state,
        held,
        ReadAudience::Owner,
        tool,
        arguments,
        mode,
        client,
        context,
    )
    .await
}

/// The legacy `read_document` reply: T10's `airk.agent.document/2`, its
/// excerpt token sealed to the caller's `index` selector as the former router
/// sealed it. A code file has no document reply and is T10's
/// `use_file_tools`, as before.
fn document_reply(reply: EvidenceReadReply, index: Option<&str>) -> Value {
    use airk_core::agent_assist::{document::seal_continuation, tools::AgentToolErrorCode};
    let EvidenceResult::Read(output) = reply.result else {
        return tool_failure(&stop(EvidenceRefused::ScopedReadUnavailable));
    };
    let ReadOutput::Document(mut document) = *output else {
        return tool_failure(&document_refused(AgentToolErrorCode::UseFileTools));
    };
    document.continuation = match reply.continuation {
        Some(token) => match seal_continuation(&token, index) {
            Some(sealed) => Some(sealed),
            None => return tool_failure(&stop(EvidenceRefused::ScopedReadUnavailable)),
        },
        None => None,
    };
    match serde_json::to_value(&document) {
        Ok(body) => airk_mcp::response::success(body),
        Err(_) => tool_failure(&stop(EvidenceRefused::ScopedReadUnavailable)),
    }
}

/// The `read_document` arguments as one read. `index` qualifies the folder
/// that holds `path`; the excerpt token was sealed to that selector, as sent,
/// and is opened with it, so a token resumed under another selector binds
/// nothing. Also returns the selector, to seal the next token.
fn read_request(
    arguments: &mut serde_json::Map<String, Value>,
    client: airk_core::usage::ClientFamily,
    context: &ReadAttemptContext,
) -> Result<(EvidenceReadRequest, Option<String>), EvidenceRefused> {
    use airk_core::agent_assist::document::{DocumentRequest, seal_continuation};
    let request: DocumentRequest = serde_json::from_value(Value::Object(std::mem::take(arguments)))
        .map_err(|_| EvidenceRefused::InvalidArguments)?;
    request
        .validate()
        .map_err(|_| EvidenceRefused::InvalidArguments)?;
    let continuation = request
        .continuation
        .as_deref()
        .map(|token| {
            seal_continuation(token, request.index.as_deref())
                .ok_or(EvidenceRefused::ContinuationInvalid)
        })
        .transpose()?;
    let input = ReadInput {
        folder: request.index.clone(),
        path: Some(request.path),
        reference: None,
        outline: false,
        lines: None,
        section: request.section,
        slide: request.slide,
        block: request.block,
        table: request.table,
        row: request.row,
        sheet: request.sheet,
        range: request.range,
        header: request.header,
        phrase: request.phrase,
        detail: request.detail,
    };
    Ok((
        EvidenceReadRequest {
            // The adapter's base is held, never named (as for Find).
            base: EvidenceBase::Named {
                name: "selection".into(),
            },
            locations: LocationRequest::default(),
            operation: EvidenceOperation::Read(input),
            limits: airk_core::location_tree::RequestedLimits::default(),
            continuation,
            context: None,
            refresh: Vec::new(),
            usage_client: client,
            read_attempt: held_attempt(context),
        },
        request.index,
    ))
}

/// The `find_code` arguments as one search. `path` narrows to one subtree,
/// and a `uses` kind is a reference.
fn find_request(
    arguments: &mut serde_json::Map<String, Value>,
    mode: ToolResponseMode,
    client: airk_core::usage::ClientFamily,
    context: &ReadAttemptContext,
) -> Result<EvidenceReadRequest, EvidenceRefused> {
    use airk_core::{
        agent_assist::tools::FindKind,
        location_selection::{LocationInclude, LocationMode, LocationSelector},
        result_page::{HitKind, MAX_PAGE, MatchMode, ResultFilters, ResultOrder, SEARCH_PAGE},
    };
    let page = LegacyPage::take(arguments, mode)?;
    let find = airk_mcp::combined::find_code_arguments(arguments)
        .map_err(|_| EvidenceRefused::InvalidArguments)?;
    let limit = u32::try_from(find.limit.unwrap_or(SEARCH_PAGE))
        .ok()
        .filter(|limit| (1..=MAX_PAGE as u32).contains(limit))
        .ok_or(EvidenceRefused::InvalidArguments)?;
    let locations = match find.path {
        Some(path) => LocationRequest {
            include: Some(vec![LocationInclude {
                mode: LocationMode::Subtree,
                at: LocationSelector { folder: None, path },
            }]),
            exclude: Vec::new(),
        },
        None => LocationRequest::default(),
    };
    let operation = EvidenceOperation::Search(SearchInput {
        query: find.query,
        match_mode: MatchMode::Terms,
        kind: find.kind.map(|kind| match kind {
            FindKind::Definition => HitKind::Definition,
            FindKind::Uses => HitKind::Reference,
            FindKind::Text => HitKind::Text,
        }),
        filters: ResultFilters::default(),
        order: ResultOrder::Best,
        limit,
        detail: find.detail,
    });
    Ok(page.request(locations, operation, None, client, context))
}

/// The `related_code` arguments as one map. `purpose: trace` follows the call
/// path; a change gets the diverse map. `deadline_ms` can only shorten the
/// read. `detail` changes nothing: a map always states its rules, citations
/// and conditions.
fn related_request(
    arguments: &mut serde_json::Map<String, Value>,
    mode: ToolResponseMode,
    client: airk_core::usage::ClientFamily,
    context: &ReadAttemptContext,
) -> Result<EvidenceReadRequest, EvidenceRefused> {
    let page = LegacyPage::take(arguments, mode)?;
    let (map, time_ms) = airk_mcp::combined::related_code_arguments(arguments)
        .map_err(|_| EvidenceRefused::InvalidArguments)?;
    Ok(page.request(
        LocationRequest::default(),
        EvidenceOperation::Map(map),
        time_ms,
        client,
        context,
    ))
}

/// The paging and size arguments that Find and Related share.
struct LegacyPage {
    continuation: Option<String>,
    context: Option<ReadContext>,
    max_bytes: Option<u64>,
}

impl LegacyPage {
    /// Take them out of `arguments`, which keep the tool's own. `mode` stands
    /// for a `response_mode` that they do not name.
    fn take(
        arguments: &mut serde_json::Map<String, Value>,
        mode: ToolResponseMode,
    ) -> Result<Self, EvidenceRefused> {
        fn taken<T: serde::de::DeserializeOwned>(
            arguments: &mut serde_json::Map<String, Value>,
            key: &str,
        ) -> Result<Option<T>, EvidenceRefused> {
            arguments
                .remove(key)
                .map(serde_json::from_value)
                .transpose()
                .map_err(|_| EvidenceRefused::InvalidArguments)
        }
        let page = Self {
            continuation: taken(arguments, "continuation")?,
            context: taken(arguments, "context")?,
            // The former combined byte budget is the reply's byte limit,
            // checked against the executor's own range.
            max_bytes: taken(arguments, "max_bytes")?,
        };
        if arguments.get("response_mode").is_none_or(Value::is_null) {
            arguments.insert("response_mode".into(), serde_json::json!(mode));
        }
        Ok(page)
    }

    fn request(
        self,
        locations: LocationRequest,
        operation: EvidenceOperation,
        time_ms: Option<u64>,
        client: airk_core::usage::ClientFamily,
        context: &ReadAttemptContext,
    ) -> EvidenceReadRequest {
        EvidenceReadRequest {
            // The adapter's base is held, never named. This value only enters
            // the request digest, the same for every page of the sequence.
            base: EvidenceBase::Named {
                name: "selection".into(),
            },
            locations,
            operation,
            limits: airk_core::location_tree::RequestedLimits {
                time_ms,
                max_bytes: self.max_bytes,
            },
            continuation: self.continuation,
            context: self.context,
            refresh: Vec::new(),
            usage_client: client,
            read_attempt: held_attempt(context),
        }
    }
}

/// The in-process executor reads its deadline from the context and never
/// from this field, which only the pipe's delivery context consumes.
fn held_attempt(context: &ReadAttemptContext) -> airk_core::read_attempt::ReadAttemptBudget {
    context
        .wire_attempt()
        .unwrap_or(airk_core::read_attempt::ReadAttemptBudget {
            schema: 1,
            request_id: context
                .request_id()
                .unwrap_or(airk_core::identity::Incarnation::from_bytes([0; 16])),
            clock: airk_core::read_attempt::ReadClock::UnixMonotonic,
            expires_monotonic_ns: 0,
            remaining_ns: 0,
            native_retry_expires_monotonic_ns: None,
        })
}

pub(super) use airk_mcp::response::evidence_failure as tool_failure;

#[cfg(all(windows, debug_assertions, feature = "test-i4-fixture"))]
pub(super) mod delivery_gate;

pub(super) mod agent;
mod map;
mod overview;
mod passage;
mod verify;

#[cfg(test)]
mod tests;
