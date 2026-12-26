// SPDX-License-Identifier: Apache-2.0
//! The `map` operation of the one executor.
//!
//! The rules of a map run here, over the whole selection
//! ([`airk_kernel::change_map`]). They ask for what they need next, each folder
//! answers its part of that in one batch, and they run again until nothing is
//! open. Every answer of a folder comes from one publication. The last batch
//! looks at the live files that the page cites.
use super::*;
use airk_core::{
    change_map::{
        ChangeMapRequest,
        member::{MAX_ASK_BYTES, MAX_CHECKED_FILES, MapLookup, MemberMap, MemberMapAsk, batches},
    },
    verification::SourceCheckState,
};
use airk_kernel::change_map::Mapping;

/// Batches that one map asks for. The rules need far fewer; past this the open
/// lookups are cuts.
const MAX_ROUNDS: usize = 16;
/// The room for questions beside a folder's selection that a map needs.
const LEAST_ROOM: usize = 1_024;
/// The part of the read's time that is kept for the live checks and the reply,
/// and the most that is kept.
const CLOSING_SHARE: u32 = 5;
const MOST_CLOSING: Duration = Duration::from_secs(10);

/// What one folder said last, with every gap of its answers.
type Pages<'a> = Vec<(&'a ResolvedRead, Option<EvidenceMemberPage>)>;

/// The service transport, or a local worker in executor tests.
pub(super) enum MemberReader<'a> {
    Service(&'a Arc<State>),
    #[cfg(test)]
    Fixture(&'a airk_kernel::Kernel),
}

impl MemberReader<'_> {
    async fn ask(
        &self,
        call: Call<'_>,
        resolved: &Resolved,
        read: &ResolvedRead,
        operation: MemberOperation,
        evaluated: &mut Evaluated,
    ) -> Result<Option<EvidenceMemberReply>, Stopped> {
        match self {
            Self::Service(state) => call.ask(state, resolved, read, operation, evaluated).await,
            #[cfg(test)]
            Self::Fixture(kernel) => {
                let reply = kernel
                    .scoped_evidence_member(
                        read.index.backing.binding,
                        &call.member(resolved, read, operation),
                        call.context.deadline(),
                    )
                    .map_err(|error| failed(&error))?;
                Ok(evaluated.answer(read.index.id, Ok(reply)))
            }
        }
    }
}

pub(super) async fn map(
    worker: MemberReader<'_>,
    call: Call<'_>,
    resolved: &Resolved,
    input: &ChangeMapRequest,
    evaluated: &mut Evaluated,
) -> Result<EvidenceReadReply, Stopped> {
    let Call {
        request,
        request_digest,
        reader,
        max_bytes,
        context,
        ..
    } = call;
    let position = call.start()?;
    #[cfg(all(windows, debug_assertions, feature = "test-i4-fixture"))]
    delivery_gate::hold(delivery_gate::Step::Members, context).await?;
    let mut pages: Pages<'_> = (resolved.resolution.members.iter())
        .map(|read| (read, None))
        .collect();
    let mut rooms: BTreeMap<IndexId, usize> = BTreeMap::new();
    for read in &resolved.resolution.members {
        // A selection that leaves no room for a question is too large to map.
        let room = room(call.member(resolved, read, asking_for(Vec::new(), Vec::new())))
            .filter(|room| *room >= LEAST_ROOM)
            .ok_or_else(|| reader.refuse(EvidenceRefused::SelectionTooLarge))?;
        rooms.insert(read.index.id, room.min(MAX_ASK_BYTES));
    }
    let mut mapping = Mapping::new(
        input,
        (resolved.resolution.members.iter())
            .map(|read| (read.member.clone(), rooms[&read.index.id])),
    );
    let mut unread: BTreeSet<IndexId> = BTreeSet::new();
    // Folders whose answer the time for lookups cut off.
    let mut stalled: BTreeSet<IndexId> = BTreeSet::new();
    // The lookups end before the read does, then the questions what a folder
    // is, then the live checks. So a folder that keeps one of them waiting
    // takes nothing from what the others said.
    let left = context.deadline().saturating_duration_since(Instant::now());
    let closing = (left / CLOSING_SHARE).min(MOST_CLOSING);
    let ending = |before: Duration| context.narrowed(context.deadline() - before);
    let (asking, naming, checking) = (ending(closing), ending(closing / 2), ending(closing / 4));
    let within = |context| Call { context, ..call };
    let lookups = within(&asking);
    let over = |error: &Stopped| {
        error.code == EvidenceRefused::ReadAttemptExpired.code() && live(context).is_ok()
    };
    let mut gaps: BTreeSet<CoverageGap> =
        resolved.unproved(evaluated, reader).into_iter().collect();
    if !gaps.is_empty() {
        mapping.unproved();
    }
    let mut refused = None;
    let mut round = 0;
    let answer = loop {
        let step = |last| mapping.step(last).map_err(|error| failed(&error));
        let open = match step(false)? {
            Ok(answer) => break answer,
            Err(open) => open,
        };
        let out_of_time = asking.deadline() <= Instant::now();
        if out_of_time || round == MAX_ROUNDS {
            gaps.insert(if out_of_time {
                CoverageGap::TimeBudget {}
            } else {
                CoverageGap::SizeBudget {}
            });
            match step(true)? {
                Ok(answer) => break answer,
                Err(_) => return Err(stop(EvidenceRefused::ScopedReadUnavailable)),
            }
        }
        round += 1;
        for asked in open {
            // Its worker stopped answering in this round. An answer to a later
            // batch would come from a folder whose earlier ones are missing.
            if unread.contains(&asked.index_id) {
                continue;
            }
            let Some((read, page)) = pages
                .iter_mut()
                .find(|(read, _)| read.index.id == asked.index_id)
            else {
                return Err(stop(EvidenceRefused::ScopedReadUnavailable));
            };
            let operation = asking_for(asked.lookups.clone(), Vec::new());
            let started = live(&asking).is_ok();
            let answered = worker
                .ask(lookups, resolved, read, operation, evaluated)
                .await;
            one_publication(call, evaluated)?;
            match answered {
                Ok(Some(EvidenceMemberReply::Page(found))) => {
                    let mut found = *found;
                    gaps.extend(found.gaps.iter().cloned());
                    let revision = found.revision;
                    let answers = std::mem::take(&mut part(&mut found)?.answers);
                    mapping
                        .answered(asked, revision, answers)
                        .map_err(|error| failed(&error))?;
                    *page = Some(found);
                }
                Ok(Some(EvidenceMemberReply::Refused { code, .. })) => {
                    refused.get_or_insert(code);
                    mapping.unread(asked.index_id);
                    unread.insert(asked.index_id);
                    *page = None;
                }
                Ok(Some(EvidenceMemberReply::DocumentRefused { .. })) => {
                    return Err(stop(EvidenceRefused::ScopedReadUnavailable));
                }
                Ok(Some(EvidenceMemberReply::Unpublished) | None) => {
                    mapping.unread(asked.index_id);
                    unread.insert(asked.index_id);
                    *page = None;
                }
                // Only the time for lookups is over. What every folder said
                // before stays, and each open lookup is a cut. A folder that was
                // asked and never said anything is silent, like one whose worker
                // is lost: it does not take away what another one proved.
                Err(error) if over(&error) => {
                    if started {
                        gaps.insert(CoverageGap::TimeBudget {});
                        stalled.insert(asked.index_id);
                        if page.is_none() {
                            mapping.unread(asked.index_id);
                        }
                        if reader.agent {
                            evaluated.add(asked.index_id, Err(Silence::Lost));
                        }
                    }
                }
                Err(error) => return Err(error),
            }
        }
    };
    // Every question for a folder was too long to send, or none was sent in
    // time. The folder is there all the same, so it says what it is, and its
    // cuts are not its silence. One that kept a lookup waiting is not asked.
    for (read, page) in &mut pages {
        if page.is_some() || unread.contains(&read.index.id) || refused.is_some() {
            continue;
        }
        let answered = if stalled.contains(&read.index.id) {
            None
        } else {
            let operation = asking_for(Vec::new(), Vec::new());
            match worker
                .ask(within(&naming), resolved, read, operation, evaluated)
                .await
            {
                Err(error) if over(&error) => None,
                answered => Some(answered?),
            }
        };
        one_publication(call, evaluated)?;
        match answered {
            Some(Some(EvidenceMemberReply::Page(found))) => {
                gaps.extend(found.gaps.iter().cloned());
                *page = Some(*found);
            }
            Some(Some(EvidenceMemberReply::Refused { code, .. })) => refused = Some(code),
            Some(_) => {}
            None => evaluated.add(read.index.id, Err(Silence::Lost)),
        }
    }
    call.require_places(resolved, evaluated)?;
    if reader.agent
        && airk_kernel::change_map::names_path(&input.subject)
        && pages.iter().any(|(_, page)| page.is_none())
    {
        return Err(stop(EvidenceRefused::ScopedReadUnavailable));
    }
    if reader.agent
        && let Some(code) = refused
    {
        return Err(reader.refuse(code));
    }
    // Time ended before any folder said anything.
    if !stalled.is_empty() && pages.iter().all(|(_, page)| page.is_none()) {
        return Err(stop(EvidenceRefused::ReadAttemptExpired));
    }
    // Only a settled map ran the rules that its token names. The page of
    // another one is empty and says what was cut.
    let settled = answer.stable.then_some(&answer);
    if let Some(changed) = call.superseded(resolved.scope, evaluated, settled)? {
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
    let state_digest = sequence_state(&request.operation, &read_context, Some(&answer))?;
    for (read, page) in &pages {
        if page.is_none() {
            gaps.insert(evaluated.unread(read.index.id, reader));
        }
    }

    let rows = answer.relationships.len().min(MAX_DEPTH as usize);
    let shown = page_of(
        position as usize,
        input.limit as usize,
        rows,
        (page_token(request).is_some(), answer.stable),
    )
    .map_err(|refused| reader.refuse(refused.into()))?;
    let mut output = answer
        .page(shown.start, shown.len())
        .map_err(|error| failed(&error))?;
    #[cfg(all(windows, debug_assertions, feature = "test-i4-fixture"))]
    delivery_gate::hold(delivery_gate::Step::Checks, context).await?;
    output.verification = checks(
        &worker,
        within(&checking),
        (resolved, &output, &rooms),
        &mut pages,
        evaluated,
        over,
    )
    .await?;
    call.require_places(resolved, evaluated)?;
    if let Some(changed) = call.superseded(resolved.scope, evaluated, settled)? {
        return Err(changed);
    }
    let next = (!shown.is_empty() && answer.continues(shown.start, shown.len()))
        .then_some(shown.end as u32);
    let continuation = next
        .map(|next| read_continuation::issue(request_digest, &state_digest, next))
        .transpose()
        .map_err(|error| failed(&error))?;
    // A map that is not settled, or that holds back a part of its
    // relationships, is a part, also when its own bounds and no folder's cut
    // it. A renamed import adds its own gap without hiding a size limit cut.
    for &index_id in &answer.renamed_import_indexes {
        gaps.insert(CoverageGap::RenamedImport { index_id });
    }
    let limited = !answer.stable || answer.limited;
    if limited && gaps.iter().all(is_named) {
        gaps.insert(CoverageGap::SizeBudget {});
    }
    if resolved.resolution.restricted {
        gaps.insert(CoverageGap::Restricted {});
    }
    fit(
        EvidenceReadReply {
            status: status(resolved, &observed(&pages), gaps)?,
            result: EvidenceResult::Map(Box::new(output)),
            continuation,
            context: read_context,
        },
        max_bytes,
        Some(&Sequence {
            request: request_digest,
            state: state_digest,
            start: position,
            settled: answer.stable,
        }),
    )
}

/// Whether a gap says nothing about a cut of the work.
fn is_named(gap: &CoverageGap) -> bool {
    !matches!(
        gap,
        CoverageGap::TimeBudget {}
            | CoverageGap::SizeBudget {}
            | CoverageGap::DepthLimit {}
            | CoverageGap::MemberUnavailable { .. }
    )
}

fn part(page: &mut EvidenceMemberPage) -> Result<&mut MemberMap, Stopped> {
    match &mut page.output {
        MemberOutput::Map(map) => Ok(map),
        _ => Err(stop(EvidenceRefused::ScopedReadUnavailable)),
    }
}

fn asking_for(lookups: Vec<MapLookup>, checks: Vec<Location>) -> MemberOperation {
    MemberOperation::Map(Box::new(MemberMapAsk { lookups, checks }))
}

/// No map describes two publications of one folder, and none answers a caller
/// who names another one. A mixed map cannot finish proving an agent's
/// places, so it refuses before comparing the agent's token or context.
pub(super) fn one_publication(call: Call<'_>, evaluated: &Evaluated) -> Result<(), Stopped> {
    if call.reader.agent && evaluated.mixed {
        return Err(stop(EvidenceRefused::ScopedReadUnavailable));
    }
    let sent = call.request.context.as_ref();
    if sent.is_some_and(|sent| evaluated.moved(sent)) {
        return Err(call.reader.changed(ChangedBinding::Publication));
    }
    if !evaluated.mixed {
        return Ok(());
    }
    // The page before this one read one of the two at most.
    Err(call.reader.refuse(if page_token(call.request).is_some() {
        EvidenceRefused::StaleContinuation
    } else {
        EvidenceRefused::ScopedReadUnavailable
    }))
}

/// The live state of every file that this page cites, in location order. A
/// folder's freshness is the one of its last answer, which saw these files. A
/// file that nobody looked at before the time for checks was `over` says so.
async fn checks(
    worker: &MemberReader<'_>,
    call: Call<'_>,
    (resolved, output, rooms): (&Resolved, &ChangeMapReply, &BTreeMap<IndexId, usize>),
    pages: &mut Pages<'_>,
    evaluated: &mut Evaluated,
    over: impl Fn(&Stopped) -> bool,
) -> Result<Vec<CitedSource>, Stopped> {
    let cited: BTreeSet<Location> = (output.relationships.iter())
        .flat_map(|row| row.citations.iter().chain(&row.target_citations))
        .map(|citation| citation.at.clone())
        .collect();
    let mut found = Vec::new();
    for (read, page) in pages {
        let files: Vec<Location> = (cited.iter())
            .filter(|at| at.index_id == read.index.id)
            .cloned()
            .collect();
        let unchecked = |at, check| CitedSource { at, check };
        let (sent, unsent) = batches(files, MAX_CHECKED_FILES, rooms[&read.index.id])
            .map_err(|error| failed(&error))?;
        found.extend(
            (unsent.into_iter()).map(|at| unchecked(at, SourceCheckState::BudgetExhausted)),
        );
        let mut silent = None;
        for files in sent {
            let answered = if silent.is_some() {
                None
            } else {
                let operation = asking_for(Vec::new(), files.clone());
                match worker.ask(call, resolved, read, operation, evaluated).await {
                    Err(error) if over(&error) => {
                        silent = Some(SourceCheckState::BudgetExhausted);
                        None
                    }
                    answered => answered?,
                }
            };
            one_publication(call, evaluated)?;
            match answered {
                Some(EvidenceMemberReply::Page(mut last)) => {
                    found.append(&mut part(&mut last)?.verification);
                    if let Some(page) = page {
                        page.freshness = last.freshness;
                    }
                }
                // The folder answered the map, and nobody could look at its files.
                _ => {
                    let state = *silent.get_or_insert(SourceCheckState::Unreadable);
                    if call.reader.agent {
                        evaluated.add(read.index.id, Err(Silence::Lost));
                    }
                    found.extend((files.into_iter()).map(|at| unchecked(at, state)));
                }
            }
        }
    }
    found.sort_by(|one: &CitedSource, two| one.at.cmp(&two.at));
    Ok(found)
}
