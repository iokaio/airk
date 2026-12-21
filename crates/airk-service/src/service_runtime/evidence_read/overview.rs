// SPDX-License-Identifier: Apache-2.0
//! The `overview` operation of the one executor: resolve the active path, ask
//! each member for its part, and merge the parts into one page of the native
//! profile (`airk_kernel::project_profile`).
//!
//! The members run one after another, because each may use only the work that
//! the earlier ones left. Everything else is the shared read: the same scope,
//! the same workers under the same frozen authority, the same page token and
//! the same comparison of every publication before any refusal is chosen.
use super::*;
use airk_core::project_profile::{MemberOverview, MemberProfile, ProfileRequest, ProfileWork};
use airk_kernel::project_profile::{ProfileOutcome, ProfileParts, profile_page, reserved_checks};

pub(super) async fn overview(
    state: &Arc<State>,
    call: Call<'_>,
    resolved: &Resolved,
    input: &ProfileRequest,
    evaluated: &mut Evaluated,
) -> Result<EvidenceReadReply, Stopped> {
    let Call {
        request,
        request_digest,
        reader,
        max_bytes,
        context,
    } = call;
    let position = page_token(request)
        .map_or(Ok(0), |token| start(token, request_digest))
        .map_err(|refused| reader.refuse(refused.into()))?;
    let members = &resolved.resolution.members;
    // The working location lies in exactly one member of this read. Its worker
    // proves that something is published there.
    let active = resolved.resolution.target().map(|(_, at)| at.clone());
    #[cfg(all(windows, debug_assertions, feature = "test-i4-fixture"))]
    delivery_gate::hold(delivery_gate::Step::Members, context).await?;
    let ask = Ask::new(input, members.len(), position);
    let mut work = ProfileWork::SELECTION;
    let mut pages: Vec<(&ResolvedRead, Option<EvidenceMemberPage>)> = Vec::new();
    let mut refused = None;
    for read in members {
        let member = EvidenceMember {
            audience: resolved.resolution.scope.audience,
            index_id: read.index.id,
            roots: read.roots.clone(),
            selection: read.member.clone(),
            included: read.included.clone(),
            excluded: read.excluded.clone(),
            repositories: read.repositories.clone(),
            refresh: None,
            operation: MemberOperation::Overview(Box::new(MemberOverview {
                input: input.clone(),
                folder: read.index.name.clone(),
                active: active.clone(),
                skip: ask.skip,
                depth: ask.depth,
                work,
            })),
        };
        let authority = (read.base.clone(), resolved.scope);
        let client = request.usage_client;
        let answer = member_call(state, resolved.worker, authority, member, client, context);
        let page = match evaluated.answer(read.index.id, answer.await?) {
            Some(EvidenceMemberReply::Page(page)) => {
                work = work.less(part(&page)?.spent);
                Some(*page)
            }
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
    // Every answer is compared with what the caller names before the refusal of
    // any member is chosen.
    if let Some(changed) = call.superseded(resolved.scope, evaluated)? {
        return Err(changed);
    }
    if let Some(code) = refused {
        return Err(moved(request, request_digest, code).unwrap_or_else(|| reader.refuse(code)));
    }
    if let Some(unanswered) = evaluated.unanswered() {
        return Err(unanswered);
    }
    if let Some(at) = &active
        && pages
            .iter()
            .any(|(read, page)| read.index.id == at.index_id && page.is_none())
    {
        // Nothing can say whether the working location is there.
        return Err(evaluated
            .of(at.index_id)
            .unanswered()
            .unwrap_or_else(|| stop(EvidenceRefused::ScopedReadUnavailable)));
    }
    let read_context = evaluated.context(resolved.scope);
    let state_digest = sequence_state(&request.operation, &read_context)?;

    let mut gaps: BTreeSet<CoverageGap> =
        resolved.unproved(evaluated, reader).into_iter().collect();
    for (read, page) in &pages {
        match page {
            Some(page) => gaps.extend(page.gaps.iter().cloned()),
            None => {
                gaps.insert(evaluated.unread(read.index.id, reader));
            }
        }
    }
    if resolved.resolution.restricted {
        gaps.insert(CoverageGap::Restricted {});
    }
    let status = status(resolved, &observed(&pages), gaps)?;
    let mut answered = Vec::with_capacity(pages.len());
    for (read, page) in pages {
        let answer = match page.map(|page| page.output) {
            Some(MemberOutput::Overview(profile)) => Some(*profile),
            Some(_) => return Err(stop(EvidenceRefused::ScopedReadUnavailable)),
            None => None,
        };
        answered.push((read.index.id, answer));
    }
    let parts = ProfileParts {
        status,
        members: answered,
        skipped: ask.skip,
        undecided: undecided(request, request_digest, evaluated, &state_digest),
    };
    fitted(
        &parts,
        input,
        position,
        max_bytes,
        &read_context,
        || live(context),
        |end| {
            read_continuation::issue(request_digest, &state_digest, end)
                .map_err(|error| failed(&error))
        },
    )
    .map_err(|refused| match refused {
        Unanswered::Refused(code) => reader.refuse(code),
        Unanswered::Stopped(error) => error,
    })
}

/// Whether nobody can tell if the state of the page that `request` resumes
/// still holds, because a folder did not answer. A token that was issued while
/// the same folder was unread names exactly `now`, the state of this read, and
/// is decided.
fn undecided(
    request: &EvidenceReadRequest,
    request_digest: &Sha256Digest,
    evaluated: &Evaluated,
    now: &Sha256Digest,
) -> bool {
    evaluated.silent()
        && page_token(request).is_some_and(|token| {
            read_continuation::resume(token, request_digest, now, MAX_DEPTH).is_err()
        })
}

/// How much of a focused section each member sends. A lone member leaves out
/// what earlier pages held; merged members each send the whole prefix, because
/// only the merge says which claims those pages held.
struct Ask {
    skip: u32,
    depth: u32,
}

impl Ask {
    fn new(input: &ProfileRequest, members: usize, position: u32) -> Self {
        let limit = u32::try_from(input.limit).unwrap_or(MAX_DEPTH);
        let paged = !input.brief && input.focus.is_some();
        Self {
            skip: if paged && members == 1 { position } else { 0 },
            depth: position.saturating_add(limit).min(MAX_DEPTH),
        }
    }
}

fn part(page: &EvidenceMemberPage) -> Result<&MemberProfile, Stopped> {
    match &page.output {
        MemberOutput::Overview(profile) => Ok(profile),
        _ => Err(stop(EvidenceRefused::ScopedReadUnavailable)),
    }
}

/// Why no page answers a request: a refusal in the reader's own form, or a
/// failure of the service.
#[derive(Debug)]
enum Unanswered {
    Refused(EvidenceRefused),
    Stopped(Stopped),
}

/// The longest page that fits the reply's bytes. Its named gaps give way
/// first, as in every reply ([`trimmed`]). A shorter page shows fewer
/// claims of each section; `profile_page` gives it a token where it ended, or
/// a size gap when it cannot continue. A briefing has its own smaller budget,
/// so its length is never lowered here.
///
/// A page fits by its size under the longest freshness and source checks, not
/// under those of this moment, so equal requests at one publication show equal
/// claims and issue equal tokens whatever the live files say. Each attempt
/// looks at the call's deadline first.
fn fitted(
    parts: &ProfileParts,
    input: &ProfileRequest,
    position: u32,
    max_bytes: u64,
    context: &ReadContext,
    live: impl Fn() -> Result<(), Stopped>,
    issue: impl Fn(u32) -> Result<String, Stopped>,
) -> Result<EvidenceReadReply, Unanswered> {
    let shortest = if input.brief { input.limit } else { 1 };
    for limit in (shortest..=input.limit).rev() {
        live().map_err(Unanswered::Stopped)?;
        let page = match profile_page(parts, input, position, limit)
            .map_err(|error| Unanswered::Stopped(failed(&error)))?
        {
            ProfileOutcome::Page(page) => *page,
            ProfileOutcome::BriefScopeTooLarge => {
                return Err(Unanswered::Refused(EvidenceRefused::BriefScopeTooLarge));
            }
            ProfileOutcome::PositionOutOfRange => {
                return Err(Unanswered::Refused(EvidenceRefused::ContinuationInvalid));
            }
        };
        let continuation = page
            .next_position
            .map(&issue)
            .transpose()
            .map_err(Unanswered::Stopped)?;
        // The checks are measured at their longest and delivered as they are.
        let longest =
            reserved_checks(&page.reply).map_err(|error| Unanswered::Stopped(failed(&error)))?;
        let reply = EvidenceReadReply {
            status: page.status,
            result: EvidenceResult::Overview(Box::new(page.reply)),
            continuation,
            context: context.clone(),
        };
        let fits = |reply: &EvidenceReadReply| {
            let reserved = EvidenceReadReply {
                status: reply.status.reserved(),
                result: EvidenceResult::Overview(longest.clone()),
                continuation: reply.continuation.clone(),
                context: reply.context.clone(),
            };
            within(&reserved, max_bytes)
        };
        if let Some(reply) = trimmed(reply, fits, None).map_err(Unanswered::Stopped)? {
            return Ok(reply);
        }
    }
    // Not even one claim for each section fits.
    Err(Unanswered::Refused(EvidenceRefused::InvalidArguments))
}

#[cfg(test)]
mod tests;
