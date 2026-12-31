// SPDX-License-Identifier: Apache-2.0
//! The one entry of every agent tool call: `/mcp`, `/api/v1/tools` and
//! `airk mcp call`. It translates the call into the shared read, chooses the
//! folder or group and takes the agent's lease; the read decides the rest.
//!
//! The arguments are judged first, so their refusal says nothing about any
//! folder. The base is the scope that the client's owner configured or, with
//! none, the saved default of its working folders. An agent can only narrow
//! it. A base that is missing, unknown, ambiguous or withheld, and a place that
//! is withheld or absent, all refuse with one code and one text.
use super::{super::agent_usage, *};
use airk_core::{
    agent_scope::{CatalogListing, NamedScope},
    agent_tools,
    location_selection::LocationRequest,
};
use airk_mcp::read_attempt::AgentSelection;

/// One call as its transport received it.
pub(in crate::service_runtime) struct AgentCall {
    pub(in crate::service_runtime) tool: String,
    pub(in crate::service_runtime) arguments: serde_json::Map<String, Value>,
    /// Said by the transport and never by an argument.
    pub(in crate::service_runtime) selection: AgentSelection,
    pub(in crate::service_runtime) client: airk_core::usage::ClientFamily,
}

const UNAVAILABLE: &str = "Nothing that agents may read is there. Check the path, or ask the user to check the default search location and Available to AI agents in Admin.";
const UNFIT: &str = "The answer does not fit `max_bytes`, or the place is not in this file. Give a larger `max_bytes`, narrower places or other `lines`.";
/// An agent has no tool that verifies a reference, so its text names what it can do.
const CHANGED: &str =
    "The file changed after this reference was issued. Read the file by `path`, or search again.";

/// Establish the native attempt before dispatch, using the typed read errors.
pub(in crate::service_runtime) fn read_context(
    name: &str,
    attempt: ReadAttemptBudget,
) -> Result<ReadAttemptContext, Stopped> {
    let context = sampled(attempt, name, airk_process::monotonic::now_ns)?.within_operation(name);
    live(&context)?;
    Ok(context)
}

/// The complete tool result of one call.
pub(in crate::service_runtime) async fn answer(
    state: &Arc<State>,
    call: AgentCall,
    context: ReadAttemptContext,
) -> Value {
    let (client, tool) = (call.client, call.tool.clone());
    let caller = context.cancellation().clone();
    let mut asked = Asked::default();
    let reply = if tool == agent_tools::HELP {
        let answer = airk_mcp::help::agent_answer(call.arguments);
        asked.accepted = answer.accepted;
        answer.result
    } else {
        match Box::pin(evidence(state, call, context, &mut asked)).await {
            Ok(reply) => airk_mcp::response::success(reply),
            Err(error) => refused(*error),
        }
    };
    // The reply is ready. A caller who left gets none, so nothing is counted.
    if asked.accepted && !caller.is_cancelled() {
        let answered = agent_usage::Answered {
            client,
            tool,
            folders: asked.evaluated.used(),
            failed: reply["isError"] == true,
        };
        state.usage.count(agent_usage::today(), answered);
    }
    reply
}

/// What the owner's counts learn of a call while it is answered.
#[derive(Default)]
struct Asked {
    /// Its arguments were valid, whatever happened after that.
    accepted: bool,
    evaluated: Evaluated,
}

/// A refusal as an agent receives it.
pub(in crate::service_runtime) fn refused(mut error: EvidenceReadError) -> Value {
    error.context = None;
    if error.code == EvidenceRefused::ScopedReadUnavailable.code() {
        error.message = UNAVAILABLE.into();
    } else if error.code == EvidenceRefused::ReferenceChanged.code() {
        error.message = CHANGED.into();
    }
    tool_failure(&error)
}

/// A refusal of a request whose arguments were valid, so only the answer can
/// be wrong. A read that starts after the last line of the file says so
/// itself and keeps its text.
pub(in crate::service_runtime) fn after_acceptance(mut error: Stopped) -> Stopped {
    if error.code == EvidenceRefused::InvalidArguments.code()
        && error.message == EvidenceRefused::InvalidArguments.to_string()
    {
        error.message = UNFIT.into();
    }
    error
}

async fn evidence(
    state: &Arc<State>,
    call: AgentCall,
    context: ReadAttemptContext,
    asked: &mut Asked,
) -> Result<Value, Stopped> {
    live(&context)?;
    let request = agent_tools::request(
        &call.tool,
        call.arguments,
        call.client,
        held_attempt(&context),
    )?;
    let limits = request.check().map_err(stop)?;
    validate_continuation(&request)?;
    asked.accepted = true;
    // Everything from here to the last byte ends by the read's own limit.
    let context = context.narrowed(Instant::now() + Duration::from_millis(limits.time_ms));
    let held = bounded(&context, leased(state, &call.selection, &context)).await?;
    let reading = read(
        state,
        &request,
        Some(&held),
        Shape::Agent,
        &context,
        ReadAudience::Agent,
        &mut asked.evaluated,
    );
    let reply = deliverable(&context, Box::pin(reading).await).map_err(after_acceptance)?;
    // The page token binds the state, and the context would name what each
    // folder answered from.
    let mut reply = serde_json::to_value(&reply).map_err(|error| failed(&error.into()))?;
    reply
        .as_object_mut()
        .and_then(|reply| reply.remove("context"));
    Ok(reply)
}

/// Accept only the representation here. Binding a valid token is part of the
/// authorized read after it has resolved the requested place.
fn validate_continuation(request: &EvidenceReadRequest) -> Result<(), Stopped> {
    let Some(token) = request.continuation.as_deref() else {
        return Ok(());
    };
    match &request.operation {
        EvidenceOperation::Read(input) => {
            let line_reference = input.reference.as_deref().is_some_and(|reference| {
                EvidenceReference::parse(reference).is_ok_and(|reference| {
                    matches!(
                        reference.location,
                        airk_core::DocumentLocation::Lines { .. }
                            | airk_core::DocumentLocation::Mapped { .. }
                    )
                })
            });
            if input.lines.is_some()
                || line_reference
                || token.len() > 256
                || token.contains('\0')
                || airk_core::agent_assist::document::continuation_parts(token)
                    .is_none_or(|(binding, _, _)| binding.parse::<Sha256Digest>().is_err())
            {
                let mut error = stop(EvidenceRefused::InvalidArguments);
                error.message = "Argument `continuation` must be a document page token and cannot be used with a line range or line reference.".into();
                return Err(error);
            }
            Ok(())
        }
        EvidenceOperation::Search(_)
        | EvidenceOperation::Overview(_)
        | EvidenceOperation::Map(_) => {
            read_continuation::check_format(token).map_err(|code| stop(code.into()))
        }
        EvidenceOperation::Verify(_) => Err(stop(EvidenceRefused::InvalidArguments)),
    }
}

/// The base of the call under the agent's own lease, which is held on
/// `context` until the last byte is written.
async fn leased(
    state: &Arc<State>,
    selection: &AgentSelection,
    context: &ReadAttemptContext,
) -> Result<Held, Stopped> {
    let unavailable = || stop(EvidenceRefused::ScopedReadUnavailable);
    let listing = listing_for_custody(state, context, ReadAudience::Agent).await?;
    let availability = availability(state, context).await?;
    let revision = listing.revision.ok_or_else(unavailable)?;
    let gate = state.catalog_gate.as_ref().ok_or_else(unavailable)?;
    let check_clock = || {
        gate.begin_issue(listing.namespace, revision)
            .map(|_| ())
            .map_err(|error| from_selection(tools_call::setup_refusal(error)))
    };
    let base = lookup_under_catalog(check_clock, async {
        Ok(match &selection.scope {
            // A configured scope is used or refused. The default never replaces it.
            Some(name) => configured(&listing, &availability, name),
            None => {
                let defaults = open_reads::load_workspace_defaults(state, listing.namespace)
                    .await
                    .map_err(|error| failed(&error))?;
                saved(&listing, &availability, &defaults, &selection.workspaces)
            }
        })
    })
    .await?
    .ok_or_else(unavailable)?;
    let named = NamedScope {
        index_ids: base.folders.clone(),
        project_ids: base.groups.clone(),
    };
    let grant = open_reads::lease(state, &listing, &named).map_err(|refused| match refused {
        agent_plane::LeaseRefused::Capacity => selection_busy(),
        agent_plane::LeaseRefused::Stale => {
            service_code(airk_core::catalog_management::CatalogRevisionChanged::CODE)
        }
        agent_plane::LeaseRefused::Unavailable => unavailable(),
    })?;
    source_delivery::retain_selection(state, context, listing.namespace, grant)
        .map_err(|error| from_selection(tools_call::setup_refusal(error)))?;
    context.retain_delivery().map_err(|_| unavailable())?;
    Ok(Held::new(base, None, grant))
}

/// A change can begin while a lookup is in flight. Both checks precede any
/// observation that would tell whether the requested scope resolved.
async fn lookup_under_catalog<T>(
    check: impl Fn() -> Result<(), Stopped>,
    lookup: impl std::future::Future<Output = Result<T, Stopped>>,
) -> Result<T, Stopped> {
    check()?;
    let found = lookup.await;
    check()?;
    found
}

/// The configured folder or group, found only among those that an agent may
/// read. A withheld one of the same name changes nothing and is not told.
fn configured(
    listing: &CatalogListing,
    availability: &AvailabilitySnapshot,
    name: &str,
) -> Option<BaseChoice> {
    let mut offered = listing.clone();
    offered.indexes.retain(|index| {
        !index.tombstone
            && readable(
                listing,
                availability,
                &BaseChoice {
                    folders: vec![index.id],
                    groups: Vec::new(),
                },
            )
    });
    offered.projects.retain(|group| {
        readable(
            listing,
            availability,
            &BaseChoice {
                folders: Vec::new(),
                groups: vec![group.id],
            },
        )
    });
    location_resolution::named_base(&offered, name).ok()
}

fn readable(
    listing: &CatalogListing,
    availability: &AvailabilitySnapshot,
    base: &BaseChoice,
) -> bool {
    ReadSelection {
        listing,
        base,
        within: location_resolution::Within::default(),
        audience: ReadAudience::Agent,
        availability: Some(availability),
        request: &LocationRequest::default(),
        target: Target::Selection,
    }
    .step(&Proofs::default())
    .is_ok()
}

/// Choose the single distinct saved default that is open to agents.
fn saved(
    listing: &CatalogListing,
    availability: &AvailabilitySnapshot,
    defaults: &airk_core::agent_workspace::WorkspaceDefaults,
    workspaces: &[String],
) -> Option<BaseChoice> {
    let mut chosen = None;
    for entry in workspaces
        .iter()
        .filter_map(|workspace| defaults.matching(workspace))
    {
        let mut folders = entry.index_ids.clone();
        let mut groups = entry.index_set_ids.clone();
        folders.sort_unstable();
        groups.sort_unstable();
        let Ok(base) = location_resolution::stored_base(listing, &folders, &groups) else {
            continue;
        };
        if !readable(listing, availability, &base) {
            continue;
        }
        if let Some(previous) = &chosen {
            if previous != &base {
                return None;
            }
        } else {
            chosen = Some(base);
        }
    }
    chosen
}

#[cfg(test)]
mod tests;
