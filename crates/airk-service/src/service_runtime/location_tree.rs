// SPDX-License-Identifier: Apache-2.0
//! The folder tree of one folder, for the owner on the protected pipe.
//!
//! The owner's custody is a selection of its own kind, held until the last
//! byte is written. The worker reads under a lease that this custody backs and
//! that ends with its answer. An edit of agent availability ends neither.
//! Delivery keeps the owner's catalog issue, which any other catalog change
//! ends, the owner's selection, and custody of the publication of the page,
//! which no writer can replace until the last byte. A page whose publication
//! moved before that custody is never transmitted. Losing the issue or the
//! selection leaves only `scoped_read_unavailable`, or ends a reply already
//! being written.
use super::{
    State, agent_plane, open_reads, revoke_nonces_in_gate, revoke_scopes,
    scope_grant::SCOPE_UNAVAILABLE, source_delivery, tools_call,
};
use airk_core::{
    identity::Incarnation,
    location_tree::{self, LocationTreeMemberReply, LocationTreeRequest, TREE_OPERATION},
    location_tree_base,
    read_scope::EvidenceBase,
    scoped_reads::{SelectionOwnerKind, SelectionScopeRef},
    service::{ControlResponse, ManagementRetry, REGISTRY_BUSY_RETRY_MS},
};
use airk_mcp::read_attempt::ReadAttemptContext;
use anyhow::{Context, Result};
use serde_json::Value;
use std::{
    future::Future,
    path::PathBuf,
    sync::Arc,
    task::Poll,
    time::{Duration, Instant},
};

/// The context of this call: the caller's deadline, narrowed by the tree's
/// own time limit. Every step uses it, from the catalog listing to the last
/// written byte. A limit that is out of range is refused later, by the read.
pub(super) fn read_context(request: &LocationTreeRequest) -> Result<ReadAttemptContext> {
    let context = tools_call::read_context(TREE_OPERATION, Some(request.read_attempt))?;
    Ok(match request.limits.settle() {
        Ok(limits) => context.narrowed(Instant::now() + Duration::from_millis(limits.time_ms)),
        Err(_) => context,
    })
}

/// A step of the read that must finish before the narrowed deadline.
pub(super) async fn within<T>(
    context: &ReadAttemptContext,
    step: impl Future<Output = Result<T, Stopped>>,
) -> Result<T, Stopped> {
    tokio::time::timeout_at(tokio::time::Instant::from_std(context.deadline()), step)
        .await
        .map_err(|_| {
            failed(anyhow::anyhow!(
                "Original canonical read deadline or cancellation before dispatch/delivery"
            ))
        })?
}

/// A nonce registered with the catalog gate, revoked when this is dropped.
struct Lease {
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
fn lease(state: &Arc<State>, selection: &SelectionScopeRef) -> Result<Lease, Stopped> {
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
fn owner_read(
    state: &Arc<State>,
    reader: &SelectionScopeRef,
    owner: &SelectionScopeRef,
) -> Result<Lease, Stopped> {
    let gate = state
        .catalog_gate
        .as_ref()
        .ok_or_else(|| refused(SCOPE_UNAVAILABLE))?;
    gate.register_owner_read(reader, owner)
        .map_err(|_| refused(SCOPE_UNAVAILABLE))?;
    Ok(Lease {
        state: Arc::clone(state),
        nonce: reader.grant_nonce,
    })
}

/// Hold the publication of the folder's index until the last byte, under the
/// read deadline. A writer or a replacement that holds the index now answers
/// `publication_busy`, to repeat the same request; any other failure leaves
/// the fixed refusal.
async fn hold_publication(
    context: &ReadAttemptContext,
    registration: &airk_core::service::ProjectRegistration,
) -> Result<airk_store::service::collection::HeldPublication, Stopped> {
    use airk_store::{current::CurrentGateContention, service::collection};
    let (data_root, root, name) = (
        PathBuf::from(&registration.data_root),
        registration.root.clone(),
        registration.collection.clone(),
    );
    let held = within(context, async {
        tokio::task::spawn_blocking(move || {
            collection::Collection::existing(&data_root, &root, &name)?.hold_publication()
        })
        .await
        .map_err(|error| failed(error.into()))
    })
    .await?;
    held.map_err(|error| {
        if error.downcast_ref::<CurrentGateContention>().is_some()
            || error
                .downcast_ref::<collection::SelectionContention>()
                .is_some()
        {
            Box::new(ControlResponse::Retry(ManagementRetry {
                code: PUBLICATION_BUSY.into(),
                retry_after_ms: PUBLICATION_BUSY_RETRY_MS,
            }))
        } else {
            refused(SCOPE_UNAVAILABLE)
        }
    })
}

/// The index of the folder is being written or replaced. The same request can
/// be repeated.
const PUBLICATION_BUSY: &str = "publication_busy";
const PUBLICATION_BUSY_RETRY_MS: std::num::NonZeroU64 = std::num::NonZeroU64::new(250).unwrap();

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
    let answer = read(state, &request, &context).await;
    // Nothing that was resolved may describe a folder that is no longer
    // readable, so this comes before every other outcome.
    if matches!(
        context.poll_source_delivery(&mut || Poll::Ready(Ok(0))),
        Poll::Ready(Err(_))
    ) {
        return *refused(SCOPE_UNAVAILABLE);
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
    request
        .limits
        .settle()
        .map_err(|code| refused(code.code()))?;
    let listing = within(context, async {
        open_reads::listing_before_query(state, true)
            .await
            .map_err(stopped)
    })
    .await?;
    let defaults;
    let stored = match &request.base {
        EvidenceBase::Named { .. } => None,
        EvidenceBase::Workspace { path } => {
            defaults = within(context, async {
                open_reads::load_workspace_defaults(state, listing.namespace)
                    .await
                    .map_err(failed)
            })
            .await?;
            defaults.matching(path)
        }
    };
    let folder =
        location_tree_base::one_folder(&listing, &request.base, stored).map_err(refused)?;
    let revision = listing.revision.ok_or_else(|| refused(SCOPE_UNAVAILABLE))?;
    let member = request.member(&listing, folder).map_err(tree_failure)?;

    let identity = agent_plane::open_scope_identity(listing.namespace, revision, &[folder.id])
        .map_err(failed)?;
    let nonce =
        || airk_kernel::service_broker::new_instance_id().map_err(|error| failed(error.into()));
    // The owner's custody, until the context ends.
    let owner = SelectionScopeRef {
        owner: SelectionOwnerKind::Admin,
        scope_identity: identity,
        catalog_revision: revision,
        service_instance: state.instance,
        grant_nonce: nonce()?,
    };
    context
        .retain_lifetime_guard(Arc::new(lease(state, &owner)?))
        .map_err(failed)?;
    let delivery =
        source_delivery::retain(state, context, owner).map_err(|_| refused(SCOPE_UNAVAILABLE))?;
    // The worker reads for the owner, under a lease that the owner's custody
    // backs: an edit of agent availability leaves it, and it ends with its
    // answer or with the owner's custody.
    let reader = SelectionScopeRef {
        owner: SelectionOwnerKind::Agent,
        grant_nonce: nonce()?,
        ..owner
    };
    let reading = owner_read(state, &reader, &owner)?;
    let (backend, registration) = within(context, async {
        tools_call::open_folder_session(
            state,
            reader,
            listing.namespace,
            folder.id,
            airk_core::usage::ClientFamily::Cli,
        )
        .await
        .map_err(stopped)
    })
    .await?;
    let answer = backend.location_tree(member.clone(), context.clone()).await;
    // Releasing the session is part of the read, so it has the same deadline.
    let answer = within(context, async {
        tools_call::released(backend.as_ref(), answer)
            .await
            .map_err(|error| {
                if error.is::<airk_core::scoped_reads::ScopeReadRefused>() {
                    refused(SCOPE_UNAVAILABLE)
                } else {
                    failed(error)
                }
            })
    })
    .await?;
    drop(reading);
    match member_reply(answer)? {
        LocationTreeMemberReply::Refused(code) => Err(refused(code.code())),
        LocationTreeMemberReply::Page(page) => {
            // The page is transmitted only from the publication it was read
            // from, held until the last byte.
            let custody = hold_publication(context, &registration).await?;
            delivery
                .pin(source_delivery::PublicationPin {
                    revision: page.revision,
                    deadline: context.deadline(),
                    custody: Box::new(custody),
                })
                .map_err(|_| refused(SCOPE_UNAVAILABLE))?;
            Ok(ControlResponse::LocationTree {
                reply: Box::new(member.reply(&folder.name, page).map_err(failed)?),
            })
        }
    }
}

/// A refusal of the typed spelling, or a fault of this service.
fn tree_failure(error: anyhow::Error) -> Stopped {
    match error.downcast::<location_tree::TreeRefused>() {
        Ok(code) => refused(code.code()),
        Err(error) => failed(error),
    }
}

/// The worker's typed answer. Anything else is a setup refusal envelope, which
/// was made before the worker read any evidence.
fn member_reply(value: Value) -> Result<LocationTreeMemberReply, Stopped> {
    if value.get("state").is_some() {
        return serde_json::from_value(value)
            .context("invalid native location tree reply")
            .map_err(failed);
    }
    let body = value
        .pointer("/content/0/text")
        .and_then(Value::as_str)
        .and_then(|text| serde_json::from_str::<Value>(text).ok());
    let error = value
        .pointer("/structuredContent/error")
        .or_else(|| body.as_ref()?.get("error"));
    let (Some(error), true) = (
        error,
        error.is_some_and(|error| error["retryable"] == Value::Bool(true)),
    ) else {
        return Err(refused(SCOPE_UNAVAILABLE));
    };
    Err(match error["code"].as_str() {
        Some(code) => Box::new(ControlResponse::Retry(ManagementRetry {
            code: code.into(),
            retry_after_ms: error["retry_after_ms"]
                .as_u64()
                .and_then(std::num::NonZeroU64::new)
                .unwrap_or(REGISTRY_BUSY_RETRY_MS),
        })),
        None => refused(SCOPE_UNAVAILABLE),
    })
}

#[cfg(test)]
mod tests;
