// SPDX-License-Identifier: Apache-2.0
//! The `verify` operation of the one executor: judge one reference against the
//! files as they are now.
//!
//! The folder of the reference looks at the cited file itself. Only when the
//! file is gone does every selected folder look for its content. The whole file
//! is compared, so a change outside the cited passage is `changed` as well.
//!
//! A token proves nothing about the past. So no byte is read of a file that the
//! index does not hold: an agent is told that the index does not hold the
//! place, and the owner whether anything lies there.
use super::*;
use airk_core::evidence_read::{CitedFileState, MemberCopies};
use airk_core::evidence_reference::{
    PublishedPlace, ReferenceOutcome, UncheckedCause, VerifyOutput,
};

pub(super) async fn verify(
    state: &Arc<State>,
    call: Call<'_>,
    resolved: &Resolved,
    input: &VerifyInput,
    evaluated: &mut Evaluated,
) -> Result<EvidenceReadReply, Stopped> {
    let Call {
        reader,
        cited,
        max_bytes,
        ..
    } = call;
    let unavailable = || stop(EvidenceRefused::ScopedReadUnavailable);
    let (Some(cited), Some((owner, at))) = (cited, resolved.resolution.target()) else {
        return Err(unavailable());
    };
    let path = indexed_spelling(&owner.roots, at)
        .ok_or_else(|| reader.refuse(EvidenceRefused::ReferenceNotFound))?;
    #[cfg(all(windows, debug_assertions, feature = "test-i4-fixture"))]
    delivery_gate::hold(delivery_gate::Step::Members, call.context).await?;
    let operation = MemberOperation::CitedFile {
        at: at.clone(),
        content_hash: cited.content_hash,
    };
    let answer = call
        .ask(state, resolved, owner, operation, evaluated)
        .await?;
    call.require_places(resolved, evaluated)?;
    if let Some(changed) = call.superseded(resolved.scope, evaluated, None)? {
        return Err(changed);
    }
    let mut pages: Vec<(&ResolvedRead, Option<EvidenceMemberPage>)> = Vec::new();
    let here = match answer {
        Some(EvidenceMemberReply::Page(page)) => {
            let MemberOutput::CitedFile(here) = page.output else {
                return Err(unavailable());
            };
            pages.push((owner, Some(*page)));
            here
        }
        Some(EvidenceMemberReply::Refused { code, .. }) => return Err(reader.refuse(code)),
        Some(EvidenceMemberReply::DocumentRefused { .. }) => return Err(unavailable()),
        // Nobody could look, which is no evidence that the file is gone.
        Some(EvidenceMemberReply::Unpublished) | None => {
            if let Some(unanswered) = evaluated.unanswered() {
                return Err(unanswered);
            }
            pages.push((owner, None));
            CitedFileState::Unchecked
        }
    };
    let mut found = Found::default();
    if matches!(here, CitedFileState::Gone | CitedFileState::Absent) {
        for read in &resolved.resolution.members {
            let operation = MemberOperation::Copies {
                content_hash: cited.content_hash,
            };
            let answer = match call
                .ask(state, resolved, read, operation, evaluated)
                .await?
            {
                Some(EvidenceMemberReply::Page(page)) => Some(*page),
                Some(EvidenceMemberReply::Refused { code, .. }) => {
                    return Err(reader.refuse(code));
                }
                Some(EvidenceMemberReply::DocumentRefused { .. }) => return Err(unavailable()),
                Some(EvidenceMemberReply::Unpublished) | None => None,
            };
            match &answer {
                Some(page) => {
                    let MemberOutput::Copies(copies) = &page.output else {
                        return Err(unavailable());
                    };
                    found.add(copies, &page.gaps);
                }
                None => found.cut = true,
            }
            pages.retain(|(other, _)| other.index.id != read.index.id);
            pages.push((read, answer));
        }
        call.require_places(resolved, evaluated)?;
        if let Some(changed) = call.superseded(resolved.scope, evaluated, None)? {
            return Err(changed);
        }
    }
    let unproved = resolved.unproved(evaluated, reader);
    found.cut |= !unproved.is_empty();
    let Judged {
        outcome,
        cause,
        moved_to,
        copies,
    } = judge(here, found, at, reader.agent);
    let output = VerifyOutput {
        reference: input.reference.clone(),
        outcome,
        cause,
        cited: PublishedPlace {
            at: at.clone(),
            path,
        },
        content_hash: cited.content_hash,
        location: cited.location.clone(),
        cells: cited.cells.clone(),
        moved_to,
        copies,
    };
    output.validate().map_err(|error| failed(&error))?;
    let mut gaps: BTreeSet<CoverageGap> = unproved.into_iter().collect();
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
    fit(
        EvidenceReadReply {
            status: status(resolved, &observed(&pages), gaps)?,
            result: EvidenceResult::Verify(Box::new(output)),
            continuation: None,
            context: evaluated.context(resolved.scope),
        },
        max_bytes,
        None,
    )
}

/// The files of all selected folders that hold the cited content now.
#[derive(Default)]
struct Found {
    places: Vec<PublishedPlace>,
    count: u32,
    /// Some file or folder was not looked at, so another copy may exist.
    cut: bool,
}

impl Found {
    /// A part of the folder that nothing settles, and that its gaps name, may
    /// hold the content too.
    fn add(&mut self, copies: &MemberCopies, gaps: &[CoverageGap]) {
        self.places.extend(copies.places.iter().cloned());
        self.count = self.count.saturating_add(copies.count);
        self.cut |= !copies.complete || !gaps.is_empty();
    }
}

/// What is said of a reference.
#[derive(Debug, PartialEq, Eq)]
struct Judged {
    outcome: ReferenceOutcome,
    cause: Option<UncheckedCause>,
    /// The new place of a moved file.
    moved_to: Option<PublishedPlace>,
    /// How many files share the content when several do. Only the owner is told
    /// that number, because an agent may not see every one of them.
    copies: Option<u32>,
}

fn judge(here: CitedFileState, found: Found, at: &Location, agent: bool) -> Judged {
    let alone = |outcome| Judged {
        outcome,
        cause: None,
        moved_to: None,
        copies: None,
    };
    let unchecked = |cause| Judged {
        cause: Some(cause),
        ..alone(ReferenceOutcome::Unchecked)
    };
    match here {
        CitedFileState::Matched => alone(ReferenceOutcome::Matched),
        CitedFileState::Changed => alone(ReferenceOutcome::Changed),
        CitedFileState::NotIndexed => unchecked(UncheckedCause::NotIndexed),
        CitedFileState::Unchecked => unchecked(UncheckedCause::Unreadable),
        // It came back while the folders looked.
        CitedFileState::Gone if found.places.iter().any(|place| place.at == *at) => {
            alone(ReferenceOutcome::Matched)
        }
        CitedFileState::Gone | CitedFileState::Absent if found.cut => {
            unchecked(UncheckedCause::SearchIncomplete)
        }
        CitedFileState::Gone | CitedFileState::Absent => match found.count {
            0 => alone(ReferenceOutcome::Missing),
            1 => Judged {
                moved_to: found.places.into_iter().next(),
                ..alone(ReferenceOutcome::Moved)
            },
            count => Judged {
                copies: (!agent).then_some(count),
                ..alone(ReferenceOutcome::Missing)
            },
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use airk_core::index_catalog::SourceRootId;

    fn place(path: &str) -> PublishedPlace {
        PublishedPlace {
            at: Location {
                index_id: IndexId::from_identity(Incarnation::from_bytes([1; 16])),
                source_root_id: SourceRootId::from_identity(Incarnation::from_bytes([2; 16])),
                path: path.into(),
            },
            path: path.into(),
        }
    }

    fn found(places: &[&str], count: u32, cut: bool) -> Found {
        Found {
            places: places.iter().map(|path| place(path)).collect(),
            count,
            cut,
        }
    }

    /// Outcome, cause, new place and number of copies.
    type Said = (
        ReferenceOutcome,
        Option<UncheckedCause>,
        Option<String>,
        Option<u32>,
    );

    fn said(here: CitedFileState, found: Found, agent: bool) -> Said {
        let judged = judge(here, found, &place("a.rs").at, agent);
        (
            judged.outcome,
            judged.cause,
            judged.moved_to.map(|place| place.path),
            judged.copies,
        )
    }

    #[test]
    fn a_file_in_its_place_is_judged_there_whatever_lies_elsewhere() {
        for (here, outcome, cause) in [
            (CitedFileState::Matched, ReferenceOutcome::Matched, None),
            (CitedFileState::Changed, ReferenceOutcome::Changed, None),
            (
                CitedFileState::Unchecked,
                ReferenceOutcome::Unchecked,
                Some(UncheckedCause::Unreadable),
            ),
            (
                CitedFileState::NotIndexed,
                ReferenceOutcome::Unchecked,
                Some(UncheckedCause::NotIndexed),
            ),
        ] {
            assert_eq!(
                said(here, found(&["b.rs"], 1, false), false),
                (outcome, cause, None, None)
            );
        }
    }

    #[test]
    fn a_folder_with_a_part_that_nothing_settles_ends_no_look() {
        let copies = MemberCopies {
            places: vec![place("b.rs")],
            count: 1,
            complete: true,
            contradicted: false,
        };
        let uncertain = CoverageGap::RepositoryUncertain {
            at: place("sub").at,
        };
        for (complete, gaps, cut) in [
            (true, vec![], false),
            (false, vec![], true),
            (true, vec![uncertain], true),
        ] {
            let mut found = Found::default();
            let copies = MemberCopies {
                complete,
                ..copies.clone()
            };
            found.add(&copies, &gaps);
            // A later folder that finished settles nothing for the first one.
            let settled = MemberCopies {
                complete: true,
                ..MemberCopies::default()
            };
            found.add(&settled, &[]);
            assert_eq!((found.count, found.cut), (1, cut));
        }
    }

    #[test]
    fn a_file_that_is_gone_moved_only_to_one_proved_place() {
        for here in [CitedFileState::Gone, CitedFileState::Absent] {
            let gone = |found, agent| said(here, found, agent);
            assert_eq!(
                gone(found(&["b.rs"], 1, false), false),
                (ReferenceOutcome::Moved, None, Some("b.rs".into()), None)
            );
            assert_eq!(
                gone(found(&[], 0, false), false),
                (ReferenceOutcome::Missing, None, None, None)
            );
            // Several are no single place, and only the owner learns how many.
            assert_eq!(
                gone(found(&["b.rs", "c.rs"], 5, false), false),
                (ReferenceOutcome::Missing, None, None, Some(5))
            );
            assert_eq!(
                gone(found(&["b.rs", "c.rs"], 5, false), true),
                (ReferenceOutcome::Missing, None, None, None)
            );
            // A look that was cut proves neither a move nor a loss.
            for (places, count) in [(&["b.rs"][..], 1), (&[][..], 0), (&["b.rs", "c.rs"][..], 2)] {
                assert_eq!(
                    gone(found(places, count, true), false),
                    (
                        ReferenceOutcome::Unchecked,
                        Some(UncheckedCause::SearchIncomplete),
                        None,
                        None
                    )
                );
            }
        }
        assert_eq!(
            said(CitedFileState::Gone, found(&["a.rs"], 1, false), false),
            (ReferenceOutcome::Matched, None, None, None)
        );
    }
}
