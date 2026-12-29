// SPDX-License-Identifier: Apache-2.0
//! The folder tree of a selection, for the owner on the protected pipe.
//!
//! The base, the locations and the custody are those of the shared read
//! executor; only the operation is the tree's own. Each selected folder's
//! worker reads its part under a lease that the owner's custody backs and that
//! ends with the last answer. An edit of agent availability ends neither.
//! Delivery keeps the owner's catalog issue, which any other catalog change
//! ends, and the owner's selection. Losing either leaves only
//! `scoped_read_unavailable`, or ends a reply already being written. The page
//! and a refusal describe the publications that the folders answered from. A
//! writer never waits for a reply, and a publication that replaces one of them
//! later changes nothing of it.
use super::{
    State, evidence_read, open_reads, revoke_nonces_in_gate, revoke_scopes,
    scope_grant::SCOPE_UNAVAILABLE, tools_call,
};
use airk_core::{
    evidence_read::{EvidenceReadError, EvidenceRefused},
    evidence_report::UnavailableCause,
    identity::{Incarnation, Sha256Digest},
    location_tree::{
        LocationTreeMember, LocationTreeMemberReply, LocationTreeRequest, TREE_OPERATION,
        TreeAnswer, TreeCursor, TreeRead, TreeRefused,
    },
    read_continuation,
    read_scope::ReadAudience,
    scoped_reads::SelectionScopeRef,
    service::{ControlResponse, ManagementRetry},
    service_resources::WORKER_START_EXHAUSTED,
};
use airk_kernel::location_resolution::{
    ReadSelection, ResolveRefused, ResolvedRead, Target, Within,
};
use airk_mcp::read_attempt::ReadAttemptContext;
use airk_supervisor::project_supervisor::ConnectionSetupPending;
use anyhow::{Context, Result};
use evidence_read::{Envelope, Silence, Unresolved};
use serde_json::Value;
use std::{
    future::Future,
    sync::Arc,
    time::{Duration, Instant},
};

/// The context of this call: the caller's deadline, narrowed by the tree's
/// own time limit. Every step uses it, from the catalog listing to the last
/// written byte. A limit that is out of range is refused later, by the read.
pub(super) fn read_context(request: &LocationTreeRequest) -> Result<ReadAttemptContext> {
    let context = tools_call::read_context(TREE_OPERATION, request.read_attempt)?;
    Ok(match request.limits.settle() {
        Ok(limits) => context.narrowed(Instant::now() + Duration::from_millis(limits.time_ms)),
        Err(_) => context,
    })
}

/// A step of the read that must finish before the narrowed deadline, and that
/// ends when the caller leaves.
pub(super) async fn within<T>(
    context: &ReadAttemptContext,
    step: impl Future<Output = Result<T, Stopped>>,
) -> Result<T, Stopped> {
    evidence_read::while_awaited(context, step)
        .await
        .unwrap_or_else(|| Err(ended()))
}

/// The read's deadline passed, or its caller left.
fn ended() -> Stopped {
    failed(anyhow::anyhow!(
        "Original canonical read deadline or cancellation before dispatch/delivery"
    ))
}

/// A nonce registered with the catalog gate, revoked when this is dropped.
pub(super) struct Lease {
    state: Arc<State>,
    nonce: Incarnation,
}
impl Drop for Lease {
    fn drop(&mut self) {
        revoke_scopes(
            &self.state,
            revoke_nonces_in_gate(self.state.catalog_gate.as_ref(), vec![self.nonce]),
        );
    }
}
pub(super) fn lease(state: &Arc<State>, selection: &SelectionScopeRef) -> Result<Lease, Stopped> {
    let gate = state
        .catalog_gate
        .as_ref()
        .ok_or_else(|| refused(SCOPE_UNAVAILABLE))?;
    gate.register_selection(selection)
        .map_err(|_| refused(SCOPE_UNAVAILABLE))?;
    Ok(Lease {
        state: Arc::clone(state),
        nonce: selection.grant_nonce,
    })
}

/// The worker's lease, backed by the owner's custody.
pub(super) fn owner_read(
    state: &Arc<State>,
    reader: &SelectionScopeRef,
    owner: &SelectionScopeRef,
) -> anyhow::Result<Lease> {
    let gate = state
        .catalog_gate
        .as_ref()
        .ok_or(airk_core::scoped_reads::ScopeReadRefused)?;
    gate.register_owner_read(reader, owner)?;
    Ok(Lease {
        state: Arc::clone(state),
        nonce: reader.grant_nonce,
    })
}

/// A reply that ends the read early. Boxed, because a reply can be large.
pub(super) type Stopped = Box<ControlResponse>;

fn refused(code: &str) -> Stopped {
    Box::new(ControlResponse::Failure { code: code.into() })
}
fn failed(error: anyhow::Error) -> Stopped {
    Box::new(tools_call::failed(&error))
}
fn stopped(read: tools_call::SelectionRead) -> Stopped {
    Box::new(read.into_response())
}

pub(super) async fn response(
    state: &Arc<State>,
    request: LocationTreeRequest,
    context: ReadAttemptContext,
) -> ControlResponse {
    let answer = Box::pin(read(state, &request, &context)).await;
    // Nothing that was resolved may describe a folder that is no longer
    // readable, so this comes before every other outcome.
    if let Some(code) = context.source_delivery_refusal() {
        return *from_evidence(&evidence_read::service_code(code));
    }
    if let Err(error) = tools_call::require_live(&context) {
        return tools_call::failed(&error);
    }
    answer.unwrap_or_else(|response| *response)
}

async fn read(
    state: &Arc<State>,
    request: &LocationTreeRequest,
    context: &ReadAttemptContext,
) -> Result<ControlResponse, Stopped> {
    tools_call::require_live(context).map_err(failed)?;
    // `read_context` narrowed the deadline by these limits.
    let limits = request
        .limits
        .settle()
        .map_err(|code| refused(code.code()))?;
    let listing = within(context, async {
        evidence_read::listing_for_custody(state, context, ReadAudience::Owner)
            .await
            .map_err(|error| from_evidence(&error))
    })
    .await?;
    let revision = listing.revision.ok_or_else(|| refused(SCOPE_UNAVAILABLE))?;
    // The catalog is held before any name of it is resolved.
    let custody = evidence_read::custody(
        state,
        context,
        None,
        ReadAudience::Owner,
        listing.namespace,
        revision,
    )
    .map_err(|error| from_evidence(&error))?;
    let digest = request.digest(&limits).map_err(failed)?;
    // A resumed request is judged by its token before its base and its
    // locations: a selection that no longer resolves has changed state.
    let located = |code: ResolveRefused| match &request.continuation {
        Some(token) => refused(read_continuation::unresolved(token, &digest).code()),
        None => refused(code.code.code()),
    };
    let base = match within(context, async {
        evidence_read::choose_base(state, &listing, &request.base)
            .await
            .map_err(|error| from_evidence(&error))
    })
    .await?
    {
        Ok(base) => base,
        Err(code) => return Err(located(code)),
    };
    let mut selection = ReadSelection {
        listing: &listing,
        base: &base,
        within: Within::default(),
        audience: ReadAudience::Owner,
        availability: None,
        request: &request.locations,
        target: match &request.input.parent {
            None => Target::Selection,
            Some(parent) => Target::Directory {
                folder: parent.folder.as_deref(),
                path: &parent.path,
            },
        },
    };
    let reviewed = within(context, async {
        open_reads::review_places(&state.root_probes, &selection, context)
            .await
            .map_err(stopped)
    })
    .await?;
    if let Some(reviewed) = &reviewed {
        selection.listing = reviewed;
    }
    let mut evaluated = evidence_read::Evaluated::default();
    let proved = evidence_read::prove(
        state,
        context,
        &custody,
        &selection,
        airk_core::usage::ClientFamily::Cli,
        &mut evaluated,
    )
    .await
    .map_err(|error| from_evidence(&error))?;
    let unstarted = evaluated
        .undecided_start()
        .map(|error| from_evidence(&error));
    let outcome = match proved {
        Ok(proved) => {
            let page = page(
                state,
                request,
                &limits,
                digest,
                context,
                proved,
                &mut evaluated,
            );
            Box::pin(page).await
        }
        // A folder that could not start leaves the selection undecided.
        Err(Unresolved::Selection(missing) | Unresolved::Location(missing))
            if evaluated.exhausted()
                && (request.continuation.is_some()
                    || missing.code == EvidenceRefused::ScopedReadUnavailable) =>
        {
            Err(refused(WORKER_START_EXHAUSTED))
        }
        Err(Unresolved::Selection(missing) | Unresolved::Location(missing))
            if unstarted.is_some()
                && (request.continuation.is_some()
                    || missing.code == EvidenceRefused::ScopedReadUnavailable) =>
        {
            Err(unstarted.unwrap_or_else(|| refused(SCOPE_UNAVAILABLE)))
        }
        // What is missing may be in a folder that did not answer.
        Err(_) if evaluated.silent() && request.continuation.is_some() => {
            Err(refused(SCOPE_UNAVAILABLE))
        }
        // A place that is missing where nothing is published may appear with
        // the first publication, so its absence is not reported.
        Err(Unresolved::Selection(missing))
            if missing.code == EvidenceRefused::LocationNotFound
                && evaluated.unpublished()
                && request.continuation.is_none() =>
        {
            Err(refused(SCOPE_UNAVAILABLE))
        }
        Err(Unresolved::Selection(refused) | Unresolved::Location(refused)) => {
            Err(located(refused))
        }
    };
    // A resumed read whose publications moved is stale. Nothing else describes
    // a folder that answered from two of them.
    if evaluated.mixed && request.continuation.is_none() {
        return Err(refused(SCOPE_UNAVAILABLE));
    }
    #[cfg(all(windows, debug_assertions, feature = "test-i4-fixture"))]
    evidence_read::delivery_gate::hold(evidence_read::delivery_gate::Step::Tree, context)
        .await
        .map_err(|error| from_evidence(&error))?;
    evidence_read::notice_withdrawn_base(state, context, &listing, &base).await;
    outcome
}

/// The page of a selection that resolved. Each selected folder answers its own
/// part, from what the parts before it left over.
async fn page(
    state: &Arc<State>,
    request: &LocationTreeRequest,
    limits: &read_continuation::ReadLimits,
    digest: Sha256Digest,
    context: &ReadAttemptContext,
    proved: evidence_read::Proved,
    evaluated: &mut evidence_read::Evaluated,
) -> Result<ControlResponse, Stopped> {
    let evidence_read::Proved {
        resolution,
        proofs,
        worker,
        reading: _reading,
    } = proved;
    let parent = resolution.target();
    // What lies below one directory is read from its folder alone.
    let reads: Vec<&ResolvedRead> = match &parent {
        Some((read, _)) => vec![*read],
        None => resolution.members.iter().collect(),
    };
    let parent = parent.map(|(_, at)| at);
    let scope = resolution.scope.digest().map_err(failed)?;
    let selection = resolution.shown();
    let proved = proofs.publications();
    let mut tree = TreeRead {
        label: &resolution.label,
        selection: &selection,
        scope,
        proved: &proved,
        unproved: &resolution.unproved,
        located: parent.is_some()
            || request.locations.include.is_some()
            || !request.locations.exclude.is_empty(),
        undecided: false,
        mixed: false,
        request: digest,
        continuation: request.continuation.as_deref(),
        limit: request.input.limit,
        max_bytes: limits.max_bytes,
    };
    // Access is held from here on; only now are the token's fields read.
    let position = tree.position().map_err(|code| refused(code.code()))?;

    let mut cursor = TreeCursor::new(position, request.input.limit);
    let mut answers = Vec::with_capacity(reads.len());
    let mut lost = None;
    for (done, read) in reads.iter().enumerate() {
        let share = cursor.next();
        let member = LocationTreeMember {
            index_id: read.index.id,
            roots: read.roots.clone(),
            include: read
                .member
                .arms
                .iter()
                .map(|arm| arm.include.clone())
                .collect(),
            exclude: read.member.exclude.clone(),
            required: read
                .included
                .iter()
                .chain(&read.excluded)
                .cloned()
                .collect(),
            repositories: read.repositories.clone(),
            parent: parent.cloned(),
            depth: request.input.depth,
            repositories_only: request.input.repositories_only,
            position: share.position,
            limit: share.limit,
            max_bytes: limits.max_bytes,
            directories: share.directories,
            gaps: share.gaps,
        };
        // Each folder may use its share of the time that is left, so a slow
        // one leaves the others room to answer.
        let now = Instant::now();
        let time = context.deadline().saturating_duration_since(now)
            / u32::try_from(reads.len() - done).unwrap_or(u32::MAX);
        let answer = match evaluated.not_started(read.index.id) {
            Some(silence) => Ok(Err(silence.into())),
            None => {
                part(
                    state,
                    (worker.reader, worker.namespace, scope),
                    read,
                    member,
                    context,
                    now + time,
                )
                .await
            }
        };
        let mut unavailable = None;
        let reply = match answer {
            Err(refusal)
                if matches!(&*refusal, ControlResponse::Retry(retry)
                if retry.code == airk_core::catalog_management::POLICY_APPLYING_READ_CODE) =>
            {
                evaluated.add(read.index.id, Err(Silence::PolicyApplying));
                unavailable = Some(UnavailableCause::PolicyApplying);
                None
            }
            Err(refusal) => return Err(refusal),
            Ok(Ok(reply)) => {
                let published = match &reply {
                    LocationTreeMemberReply::Page(page) => {
                        cursor.take(page);
                        Some(page.revision)
                    }
                    LocationTreeMemberReply::Refused { revision, .. } => Some(*revision),
                    LocationTreeMemberReply::Unpublished => None,
                };
                evaluated.add(read.index.id, Ok(published));
                Some(reply)
            }
            Ok(Err(error)) => {
                let silence = match (error.downcast_ref(), error.downcast_ref()) {
                    (Some(ConnectionSetupPending::RestartExhausted), _) => Silence::Exhausted,
                    (_, Some(silence @ Silence::NotStarted(_))) => *silence,
                    _ => Silence::Lost,
                };
                evaluated.add(read.index.id, Err(silence));
                lost = Some(error);
                None
            }
        };
        answers.push(TreeAnswer {
            index_id: read.index.id,
            name: read.index.name.clone(),
            reply,
            unavailable,
        });
    }
    // A fault of every folder is this read's fault, never an empty tree.
    if answers.iter().all(|answer| answer.reply.is_none())
        && answers
            .iter()
            .any(|answer| answer.unavailable == Some(UnavailableCause::PolicyApplying))
    {
        return Err(Box::new(ControlResponse::Retry(ManagementRetry {
            code: airk_core::catalog_management::POLICY_APPLYING_READ_CODE.into(),
            retry_after_ms: airk_core::service::REGISTRY_BUSY_RETRY_MS,
        })));
    }
    if answers.iter().all(|answer| answer.reply.is_none())
        && let Some(error) = lost
    {
        if evaluated.exhausted() {
            return Err(refused(WORKER_START_EXHAUSTED));
        }
        if let Some(refused) = evaluated.lone_start() {
            return Err(from_evidence(&refused));
        }
        // Folders that did not start leave their gaps, also when no other
        // folder answered.
        if evaluated.undecided_start().is_none() {
            return Err(failed(error));
        }
    }
    tree.undecided = evaluated.silent();
    tree.mixed = evaluated.mixed;
    let published = answers.iter().any(|answer| {
        matches!(
            answer.reply,
            Some(LocationTreeMemberReply::Page(_) | LocationTreeMemberReply::Refused { .. })
        )
    });
    tree.reply(answers)
        .map(|reply| ControlResponse::LocationTree {
            reply: Box::new(reply),
        })
        .map_err(|error| match error.downcast_ref() {
            // Missing only because nothing is published yet.
            Some(TreeRefused::LocationNotFound) if !published => refused(SCOPE_UNAVAILABLE),
            _ => tree_failure(error),
        })
}

/// One folder's part, through a session that holds exactly its selection. The
/// inner error is a folder that could not answer.
async fn part(
    state: &Arc<State>,
    (reader, namespace, scope): (SelectionScopeRef, Incarnation, Sha256Digest),
    read: &ResolvedRead,
    member: LocationTreeMember,
    context: &ReadAttemptContext,
    deadline: Instant,
) -> Result<Result<LocationTreeMemberReply>, Stopped> {
    let (backend, _) = within(context, async {
        tools_call::open_folder_session(
            state,
            reader,
            namespace,
            read.index.id,
            Some(((read.base.clone(), scope), ReadAudience::Owner)),
            airk_core::usage::ClientFamily::Cli,
        )
        .await
        .map_err(stopped)
    })
    .await?;
    let answer = backend.location_tree(member, context.narrowed(deadline));
    #[cfg(all(windows, debug_assertions, feature = "test-i4-fixture"))]
    let answer: airk_mcp::remote::RemoteFuture<'_> = Box::pin(async {
        let (reply, held) = tokio::join!(
            answer,
            evidence_read::delivery_gate::hold(
                evidence_read::delivery_gate::Step::TreeWorker,
                context
            ),
        );
        held.map_err(|error| anyhow::anyhow!("{}", error.code))?;
        reply
    });
    match evidence_read::read_and_release(backend.as_ref(), answer, context).await {
        None => Err(ended()),
        Some(Ok(value)) => member_reply(value),
        Some(Err(error)) if error.is::<airk_core::scoped_reads::ScopeReadRefused>() => {
            Err(refused(SCOPE_UNAVAILABLE))
        }
        Some(Err(error)) => Ok(Err(error)),
    }
}

/// A refusal of the shared executor on this method's own reply: a busy
/// service or publication keeps its retry, and anything else is its code.
fn from_evidence(error: &EvidenceReadError) -> Stopped {
    if let Some(read) = ManagementRetry::for_catalog_read(&error.code) {
        return Box::new(ControlResponse::Retry(read));
    }
    match error.retry_after_ms.and_then(std::num::NonZeroU64::new) {
        Some(retry_after_ms) if error.retryable => {
            Box::new(ControlResponse::Retry(ManagementRetry {
                code: error.code.clone(),
                retry_after_ms,
            }))
        }
        _ => refused(&error.code),
    }
}

/// A refusal of the page, or a fault of this service.
fn tree_failure(error: anyhow::Error) -> Stopped {
    match error.downcast::<TreeRefused>() {
        Ok(code) => refused(code.code()),
        Err(error) => failed(error),
    }
}

/// The worker's typed answer, or what its envelope says instead.
fn member_reply(value: Value) -> Result<Result<LocationTreeMemberReply>, Stopped> {
    if value.get("state").is_some() {
        return serde_json::from_value(value)
            .context("invalid native location tree reply")
            .map(Ok)
            .map_err(failed);
    }
    match evidence_read::envelope(&value) {
        Envelope::Exhausted => Ok(Err(ConnectionSetupPending::RestartExhausted.into())),
        Envelope::NotStarted(wait) => Ok(Err(Silence::NotStarted(wait).into())),
        Envelope::Retry(busy, _) => Err(Box::new(ControlResponse::Retry(busy))),
        Envelope::Unavailable => Err(refused(SCOPE_UNAVAILABLE)),
    }
}

#[cfg(test)]
mod tests;
