// SPDX-License-Identifier: Apache-2.0
//! One page of the tree from the parts of every selected folder.
//!
//! The page token and the byte limit belong to the whole page, so they are
//! decided here and never by one folder's worker.
use super::{
    LocationRow, LocationTreeMemberReply, LocationTreePage, LocationTreeReply, MAX_NAMED_TREE_GAPS,
    MAX_TREE_DIRECTORIES, TREE_VERSION, TreeRefused,
};
use crate::{
    evidence_report::{CoverageGap, CoverageState, ReadStatus, SelectedMember, UnavailableCause},
    identity::Sha256Digest,
    index_catalog::IndexId,
    location_selection::LocationSet,
    read_continuation::{self, ContinuationRefused},
    read_scope::{MemberPublication, read_publications},
    result_page::ResultTotal,
};
use anyhow::{Result, ensure};
use std::collections::BTreeSet;

/// What one selected folder answered. No reply means that it could not
/// answer.
pub struct TreeAnswer {
    pub index_id: IndexId,
    pub name: String,
    pub reply: Option<LocationTreeMemberReply>,
    pub unavailable: Option<UnavailableCause>,
}

/// Which rows of the next folder belong to the page, and what is left of the
/// work that the whole read may do. Folders are read one after another in the
/// order of the page, so each part begins where the parts before it end.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TreeCursor {
    next: TreeShare,
}

/// What the next folder may show and count.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TreeShare {
    /// Rows of this folder that earlier pages showed.
    pub position: u32,
    pub limit: u32,
    /// Distinct directories left of the read's own bound.
    pub directories: u32,
    /// Named gaps left of the read's own bound.
    pub gaps: u32,
}

impl TreeCursor {
    /// `position` counts the rows of every folder that earlier pages showed.
    pub fn new(position: u32, limit: u32) -> Self {
        Self {
            next: TreeShare {
                position,
                limit,
                directories: MAX_TREE_DIRECTORIES,
                gaps: MAX_NAMED_TREE_GAPS,
            },
        }
    }

    pub fn next(&self) -> TreeShare {
        self.next
    }

    /// Move past one folder's part. Once a part leaves out one of its rows, or
    /// cannot prove where an earlier page ended, no later folder shows rows.
    pub fn take(&mut self, page: &LocationTreePage) {
        let next = &mut self.next;
        let named = page.gaps.iter().filter(|gap| is_named(gap)).count();
        next.gaps = next
            .gaps
            .saturating_sub(u32::try_from(named).unwrap_or(u32::MAX));
        let (count, exact) = match page.total {
            ResultTotal::Exact { count } => (count, true),
            ResultTotal::AtLeast { count } => (count, false),
            ResultTotal::Unknown {} => (0, false),
        };
        next.directories = next
            .directories
            .saturating_sub(u32::try_from(count).unwrap_or(u32::MAX));
        let position = u64::from(next.position);
        if exact && count <= position {
            next.position = u32::try_from(position - count).unwrap_or(0);
            return;
        }
        let shown = page.rows.len() as u64;
        if position + shown < count || (!exact && position > 0) {
            next.limit = 0;
        } else {
            next.limit = next
                .limit
                .saturating_sub(u32::try_from(shown).unwrap_or(u32::MAX));
        }
        next.position = 0;
    }
}

/// Whether a gap names a place of its folder, which is the detail that gives
/// way when a reply runs out of room.
fn is_named(gap: &CoverageGap) -> bool {
    matches!(gap, CoverageGap::RepositoryUncertain { .. })
}

/// One tree read over every selected folder.
pub struct TreeRead<'a> {
    /// `folder:<name>`, `group:<name>` or `selection`.
    pub label: &'a str,
    /// What the caller may see of the selection.
    pub selection: &'a LocationSet,
    pub scope: Sha256Digest,
    /// The publications that only proved this selection.
    pub proved: &'a [MemberPublication],
    /// Folders whose typed locations could not be proved and that no row can
    /// come from. Any of them leaves the total and the order of rows open.
    pub unproved: &'a [IndexId],
    /// The caller named a location or a parent. Whether that is missing or only
    /// not indexed yet cannot be told while nothing is published.
    pub located: bool,
    /// A folder did not answer, so nothing is known that the state or the
    /// position of a token could be judged by.
    pub undecided: bool,
    /// A folder answered from two publications, or said after the first one that
    /// it has none. Its later answer alone cannot show that.
    pub mixed: bool,
    pub request: Sha256Digest,
    pub continuation: Option<&'a str>,
    pub limit: u32,
    pub max_bytes: u64,
}

impl TreeRead<'_> {
    /// Rows that earlier pages showed, as the token claims. Its state and then
    /// its position are judged by [`Self::reply`], once the publications are
    /// known.
    pub fn position(&self) -> Result<u32, TreeRefused> {
        self.continuation.map_or(Ok(0), |token| {
            read_continuation::position(token, &self.request).map_err(TreeRefused::from)
        })
    }

    /// The page of these answers, in the order of the page.
    ///
    /// A resumed request checks its token before anything that the current
    /// rows decide, so a changed publication is a stale token rather than a
    /// missing location.
    pub fn reply(&self, answers: Vec<TreeAnswer>) -> Result<LocationTreeReply> {
        ensure!(
            !self.mixed || self.continuation.is_none(),
            TreeRefused::StaleContinuation
        );
        let read: Vec<_> = answers
            .iter()
            .map(|answer| MemberPublication {
                index_id: answer.index_id,
                revision: match &answer.reply {
                    Some(LocationTreeMemberReply::Page(page)) => Some(page.revision),
                    Some(LocationTreeMemberReply::Refused { revision, .. }) => Some(*revision),
                    Some(LocationTreeMemberReply::Unpublished) | None => None,
                },
            })
            .collect();
        let publications =
            read_publications(self.proved, read).ok_or(TreeRefused::StaleContinuation)?;
        let state = read_continuation::state_digest(&self.scope, &publications, &[TREE_VERSION])?;
        let first = match self.continuation {
            None => 0,
            Some(_) if self.undecided => 0,
            Some(token) => read_continuation::resume(token, &self.request, &state, u32::MAX)
                .map_err(TreeRefused::from)?,
        };
        let mut members = Vec::new();
        let mut gaps: BTreeSet<_> = self
            .unproved
            .iter()
            .map(|index_id| CoverageGap::MemberUnavailable {
                index_id: *index_id,
                cause: self
                    .proved
                    .iter()
                    .any(|one| one.index_id == *index_id && one.revision.is_none())
                    .then_some(UnavailableCause::NotIndexed),
            })
            .collect();
        let mut rows = Vec::new();
        // A folder whose typed locations are unproved may hold more of the
        // tree, and so may one that did not answer. The count is then only a
        // lower bound and no page follows.
        let (mut count, mut exact, mut selected) =
            (0, !self.undecided && self.unproved.is_empty(), false);
        for answer in answers {
            match answer.reply {
                Some(LocationTreeMemberReply::Refused { code, .. }) => return Err(code.into()),
                Some(LocationTreeMemberReply::Page(page)) => {
                    ensure!(
                        page.rows
                            .iter()
                            .all(|row| row.at.index_id == answer.index_id),
                        "invalid native location tree page"
                    );
                    match page.total {
                        ResultTotal::Exact { count: member } => count += member,
                        ResultTotal::AtLeast { count: member } => {
                            count += member;
                            exact = false;
                        }
                        ResultTotal::Unknown {} => exact = false,
                    }
                    selected |= page.selected;
                    gaps.extend(page.gaps);
                    rows.extend(page.rows);
                    members.push(SelectedMember {
                        index_id: answer.index_id,
                        name: answer.name,
                        revision: page.revision,
                    });
                }
                unread @ (Some(LocationTreeMemberReply::Unpublished) | None) => {
                    exact = false;
                    gaps.insert(CoverageGap::MemberUnavailable {
                        index_id: answer.index_id,
                        // The tree is the owner's read.
                        cause: unread
                            .map(|_| UnavailableCause::NotIndexed)
                            .or(answer.unavailable),
                    });
                }
            }
        }
        // Nothing of the selection is published now. Without a location that
        // could be missing, the empty page and its gaps say so.
        ensure!(
            !members.is_empty() || !self.located || self.undecided,
            TreeRefused::LocationNotFound
        );
        ensure!(selected || !exact, TreeRefused::SelectionEmpty);
        ensure!(
            rows.len() <= self.limit as usize,
            "invalid native location tree page"
        );
        if self.continuation.is_some() {
            if exact {
                // A token is issued only when more rows follow it.
                ensure!(
                    u64::from(first) < count,
                    TreeRefused::from(ContinuationRefused::Invalid)
                );
            } else {
                // A folder that did not finish proves no order of rows, so
                // nothing shows where the earlier page ended, in this folder
                // or in the ones that did finish.
                rows.clear();
            }
        }
        let mut page = Page {
            read: self,
            members,
            total: if exact {
                ResultTotal::Exact { count }
            } else {
                ResultTotal::AtLeast { count }
            },
            token: read_continuation::issue(&self.request, &state, 1)?,
        };
        let mut fitted = match page.room(&gaps)? {
            Some(room) => fill(&rows, room)?,
            None => 0,
        };
        // Named gaps are the detail that gives way: when the rest of the reply
        // leaves no room for a row, they become one size gap.
        if fitted == 0
            && (!rows.is_empty() || page.room(&gaps)?.is_none())
            && gaps.iter().any(is_named)
        {
            gaps.retain(|gap| !is_named(gap));
            gaps.insert(CoverageGap::SizeBudget {});
            fitted = fill(&rows, page.room(&gaps)?.ok_or(TreeRefused::Limits)?)?;
        }
        ensure!(page.room(&gaps)?.is_some(), TreeRefused::Limits);
        if fitted == 0 && (!rows.is_empty() || (exact && u64::from(first) < count)) {
            // Not one row fits beside the rest of the reply. The page is
            // partial and has no token, so a resumed read cannot repeat it,
            // and its total is only what is known to exist.
            gaps.insert(CoverageGap::SizeBudget {});
            page.total = ResultTotal::AtLeast { count };
        }
        rows.truncate(fitted);
        let end = u64::from(first) + fitted as u64;
        // A token only follows a page that moved the position forward.
        let continuation = (exact && fitted > 0 && end < count)
            .then(|| read_continuation::issue(&self.request, &state, u32::try_from(end)?))
            .transpose()?;
        let reply = page.reply(rows, gaps, continuation)?;
        ensure!(
            serde_json::to_vec(&reply)?.len() as u64 <= self.max_bytes,
            TreeRefused::Limits
        );
        Ok(reply)
    }
}

/// Everything of the reply beside its rows, gaps and token.
struct Page<'a> {
    read: &'a TreeRead<'a>,
    members: Vec<SelectedMember>,
    total: ResultTotal,
    /// A token of the size that every token has.
    token: String,
}

impl Page<'_> {
    /// The bytes that rows may use beside these gaps, one more size gap and a
    /// token.
    fn room(&self, gaps: &BTreeSet<CoverageGap>) -> Result<Option<u64>> {
        let mut reserved = gaps.clone();
        reserved.insert(CoverageGap::SizeBudget {});
        let rest = self.reply(Vec::new(), reserved, Some(self.token.clone()))?;
        Ok(self
            .read
            .max_bytes
            .checked_sub(serde_json::to_vec(&rest)?.len() as u64))
    }

    fn reply(
        &self,
        rows: Vec<LocationRow>,
        gaps: BTreeSet<CoverageGap>,
        continuation: Option<String>,
    ) -> Result<LocationTreeReply> {
        let answered = |index_id: IndexId| {
            self.members
                .iter()
                .any(|member| member.index_id == index_id)
        };
        let coverage_gaps = CoverageGap::bounded(gaps);
        Ok(LocationTreeReply {
            status: ReadStatus {
                scope: self.read.label.into(),
                members: self.members.clone(),
                selection: LocationSet {
                    include: self
                        .read
                        .selection
                        .include
                        .iter()
                        .filter(|arm| answered(arm.at.index_id))
                        .cloned()
                        .collect(),
                    exclude: self
                        .read
                        .selection
                        .exclude
                        .iter()
                        .filter(|at| answered(at.index_id))
                        .cloned()
                        .collect(),
                },
                coverage: if coverage_gaps.is_empty() {
                    CoverageState::Complete
                } else {
                    CoverageState::Partial
                },
                coverage_gaps,
                // The tree reports locations, not evidence of a publication's
                // freshness.
                index_freshness: None,
                folders: Vec::new(),
            }
            .checked()?,
            rows,
            total: self.total,
            continuation,
        })
    }
}

/// How many of these rows fit in `room` bytes.
fn fill(rows: &[LocationRow], room: u64) -> Result<usize> {
    let mut bytes = 0;
    for (fitted, row) in rows.iter().enumerate() {
        bytes += serde_json::to_vec(row)?.len() as u64 + 1;
        if bytes > room {
            return Ok(fitted);
        }
    }
    Ok(rows.len())
}

#[cfg(test)]
mod tests;
