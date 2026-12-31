// SPDX-License-Identifier: Apache-2.0
//! The `read` operation of the one executor: one code range, one document, one
//! cited passage or one page of an outline, from the one member that holds the
//! file.
use super::*;
use airk_core::{
    DocumentLocation,
    evidence_read::{CitedPassage, OUTLINE_PAGE, OutlineRead},
};

/// The folder qualifier names a member of this read; the path must lie inside
/// what the read selects. A reference names both itself.
pub(super) async fn read(
    state: &Arc<State>,
    call: Call<'_>,
    resolved: &Resolved,
    input: &ReadInput,
    evaluated: &mut Evaluated,
) -> Result<EvidenceReadReply, Stopped> {
    read_with(
        call,
        resolved,
        input,
        evaluated,
        async |read, operation, evaluated| {
            call.ask(state, resolved, read, operation, evaluated).await
        },
    )
    .await
}

/// Run the passage with the caller's worker transport.
pub(super) async fn read_with(
    call: Call<'_>,
    resolved: &Resolved,
    input: &ReadInput,
    evaluated: &mut Evaluated,
    ask: impl AsyncFnOnce(
        &ResolvedRead,
        MemberOperation,
        &mut Evaluated,
    ) -> Result<Option<EvidenceMemberReply>, Stopped>,
) -> Result<EvidenceReadReply, Stopped> {
    let Call {
        request,
        request_digest,
        reader,
        cited,
        ..
    } = call;
    let position = call.start()?;
    let (read, at) = resolved
        .resolution
        .target()
        .ok_or_else(|| stop(EvidenceRefused::ScopedReadUnavailable))?;
    let absent = if cited.is_some() {
        EvidenceRefused::ReferenceNotFound
    } else {
        EvidenceRefused::LocationNotFound
    };
    let spelled = indexed_spelling(&read.roots, at).ok_or_else(|| reader.refuse(absent))?;
    let unproved = resolved.unproved(evaluated, reader);
    #[cfg(all(windows, debug_assertions, feature = "test-i4-fixture"))]
    delivery_gate::hold(delivery_gate::Step::Members, call.context).await?;
    let payload_bytes = match payload_bytes(call, resolved, read, &unproved) {
        // The worker must check the path before the caller can learn whether
        // the reply has room. A zero allowance exports no document content.
        Err(error) if reader.agent && error.code == EvidenceRefused::InvalidArguments.code() => 0,
        other => other?,
    };
    let operation = if input.outline {
        MemberOperation::Outline {
            path: spelled,
            start: position,
            count: OUTLINE_PAGE,
            payload_bytes,
        }
    } else {
        let passage = cited.map_or_else(|| input.clone(), passage);
        MemberOperation::Read {
            request: passage.document(spelled, request.continuation.clone()),
            lines: passage.lines,
            binding: document_binding(request_digest, &resolved.scope),
            payload_bytes,
            cited: cited.map(|cited| {
                Box::new(CitedPassage {
                    content_hash: cited.content_hash,
                    location: cited.location.clone(),
                })
            }),
        }
    };
    let answer = ask(read, operation, evaluated).await?;
    // The answer is compared with what the caller names before a refusal of the
    // member is chosen.
    let own = evaluated.of(read.index.id);
    call.require_places(resolved, evaluated)?;
    let reopened = match cited {
        Some(_) if reader.agent => reopens(&answer),
        _ => Reopened::Confirmed,
    };
    if reopened == Reopened::Unconfirmed {
        return Err(stop(EvidenceRefused::ScopedReadUnavailable));
    }
    if let Some(changed) = call.superseded(resolved.scope, &own, None)? {
        return Err(changed);
    }
    if reopened == Reopened::Changed {
        return Err(stop(EvidenceRefused::ReferenceChanged));
    }
    let page = match answer {
        Some(EvidenceMemberReply::Page(page)) => *page,
        Some(EvidenceMemberReply::Refused {
            code, total_lines, ..
        }) => {
            let mut refusal = reader.refuse(match code {
                EvidenceRefused::LocationNotFound => absent,
                code => code,
            });
            if let (EvidenceRefused::InvalidArguments, Some(total)) = (code, total_lines) {
                refusal.message = past_last_line(total);
            }
            return Err(refusal);
        }
        Some(EvidenceMemberReply::DocumentRefused { code, known, .. }) => {
            return Err(reader.document(code, known));
        }
        // The owner's folder is not indexed yet, which it may be soon.
        Some(EvidenceMemberReply::Unpublished) if !reader.agent => {
            return Err(document_refused(
                airk_core::agent_assist::tools::AgentToolErrorCode::IndexUnavailable,
            ));
        }
        // A member that cannot answer is not evidence that the path is absent.
        Some(EvidenceMemberReply::Unpublished) | None => {
            return Err(own
                .unanswered()
                .unwrap_or_else(|| stop(EvidenceRefused::ScopedReadUnavailable)));
        }
    };
    let read_context = own.context(resolved.scope);
    let mut gaps: BTreeSet<CoverageGap> = page.gaps.iter().cloned().chain(unproved).collect();
    if resolved.resolution.restricted {
        gaps.insert(CoverageGap::Restricted {});
    }
    let EvidenceMemberPage {
        revision,
        freshness,
        gaps: _,
        output,
    } = page;
    let MemberOutput::Read(mut output) = output else {
        return Err(stop(EvidenceRefused::ScopedReadUnavailable));
    };
    let continuation = match output.as_mut() {
        // T10's excerpt token is the native continuation; the legacy tool shape
        // translates it back.
        ReadOutput::Document(reply) => reply.continuation.take(),
        ReadOutput::Code(_) => None,
        ReadOutput::Outline(outline) => {
            let (next, cut) =
                follows(outline, position).map_err(|refused| reader.refuse(refused.into()))?;
            if cut {
                gaps.insert(CoverageGap::DepthLimit {});
            }
            let state = sequence_state(&request.operation, &read_context, None)?;
            next.map(|next| read_continuation::issue(request_digest, &state, next))
                .transpose()
                .map_err(|error| failed(&error))?
        }
    };
    let max_bytes = call.room(&read_context)?;
    fit(
        EvidenceReadReply {
            status: status(resolved, &[(read, Some((revision, &freshness)))], gaps)?,
            result: EvidenceResult::Read(output),
            continuation,
            context: read_context,
        },
        max_bytes,
        None,
    )
}

/// Where the outline goes on after this page, and whether it ends here only
/// because no page reaches further.
fn follows(
    outline: &OutlineRead,
    position: u32,
) -> Result<(Option<u32>, bool), ContinuationRefused> {
    if position > 0 && outline.entries.is_empty() {
        return Err(ContinuationRefused::Invalid);
    }
    let end = position.saturating_add(outline.entries.len() as u32);
    let (count, whole) = match outline.total {
        ResultTotal::Exact { count } => (count, true),
        ResultTotal::AtLeast { count } => (count, false),
        ResultTotal::Unknown {} => (0, false),
    };
    let more = u64::from(end) < count;
    Ok((more.then_some(end), !more && !whole))
}

/// What a worker's answer says about an agent's reference.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Reopened {
    /// The original, proved passage.
    Confirmed,
    /// A file that the agent may read, with other content than the cited one.
    Changed,
    Unconfirmed,
}

/// For an agent a reference reopens only the original, proved passage.
/// A withheld, removed, or unknown citation gives the same refusal.
///
/// A changed file is told apart from those. The worker compares the content
/// only after the agent's access to the path and after it found the file in
/// the index, and a page comes only from a file that the agent may read. So
/// `Changed` says no more than a read of the same path does.
fn reopens(answer: &Option<EvidenceMemberReply>) -> Reopened {
    use airk_core::verification::SourceCheckState;
    let page = match answer {
        Some(EvidenceMemberReply::Page(page)) => page,
        // The index holds other content at the cited place.
        Some(EvidenceMemberReply::Refused {
            code: EvidenceRefused::ReferenceChanged,
            ..
        }) => return Reopened::Changed,
        _ => return Reopened::Unconfirmed,
    };
    let MemberOutput::Read(output) = &page.output else {
        return Reopened::Unconfirmed;
    };
    match output.as_ref() {
        ReadOutput::Code(code) => match code.verification {
            SourceCheckState::Matched => Reopened::Confirmed,
            // The file was edited and the index does not hold the edit yet.
            SourceCheckState::Mismatch => Reopened::Changed,
            _ => Reopened::Unconfirmed,
        },
        ReadOutput::Document(document)
            if matches!(
                document.outcome,
                airk_core::agent_assist::document::DocumentOutcome::Found
            ) =>
        {
            Reopened::Confirmed
        }
        ReadOutput::Document(_) | ReadOutput::Outline(_) => Reopened::Unconfirmed,
    }
}

/// The refusal of a read whose first line lies after the last line of the
/// indexed file. Every reader of the file gets the same sentence.
pub(super) fn past_last_line(total_lines: u64) -> String {
    match total_lines {
        0 => "The indexed copy of this file has no lines.".into(),
        1 => "The indexed copy of this file has only 1 line. Choose line 1.".into(),
        total => format!(
            "The indexed copy of this file has only {total} lines. Choose lines from 1 to {total}."
        ),
    }
}

/// The selectors that open the passage of a reference. The folder's worker
/// finds the lines of one that has lines.
fn passage(cited: &EvidenceReference) -> ReadInput {
    let mut input = ReadInput {
        folder: None,
        path: Some(cited.at.path.clone()),
        reference: None,
        outline: false,
        lines: None,
        section: None,
        slide: None,
        block: None,
        table: None,
        row: None,
        sheet: None,
        range: None,
        header: None,
        phrase: None,
        detail: false,
    };
    match &cited.location {
        DocumentLocation::Block { number } => input.block = Some(*number),
        DocumentLocation::Slide { number } => input.slide = Some(*number),
        DocumentLocation::TableRow { table, row } => {
            input.table = Some(*table);
            input.row = Some(*row);
        }
        DocumentLocation::WorksheetRow { sheet, row } => {
            input.sheet = Some(sheet.clone());
            match &cited.cells {
                Some(cells) => input.range = Some(cells.clone()),
                None => input.row = Some(*row),
            }
        }
        DocumentLocation::Lines { .. } | DocumentLocation::Mapped { .. } => {}
    }
    input
}
