// SPDX-License-Identifier: Apache-2.0
//! From the members' parts to one reply: the requested component or active
//! path, the merged order, per-section totals, detail pages and the briefing
//! budget.
//!
//! A briefing is measured as the `data` that `airk.cli/1` prints: the page's
//! status fields, the output's fields and, when the page has one, the
//! continuation, flattened into one compact object. Freshness and source
//! checks are measured at their longest, so their results never change which
//! claims fit. The normal, missing and ambiguous outcomes share one path that
//! pages members and fits that budget.
use super::{COVERED, member::cites, scan::ALL};
use airk_core::{
    evidence_read::MAX_DEPTH,
    evidence_report::{CoverageGap, CoverageState, ReadStatus},
    index_catalog::IndexId,
    index_freshness::IndexFreshness,
    location_selection::{Location, LocationSet},
    project_profile::{
        BRIEF_BYTES, BRIEF_COMPONENTS, BRIEF_ENTRY_POINTS, BRIEF_LANGUAGES, BRIEF_TEST_FILES,
        CitedSource, Claim, ClaimBasis, ClaimGap, ComponentRank, MAX_PROFILE_CANDIDATES,
        MemberProfile, NextRead, PROFILE_SCHEMA, ProfileCandidate, ProfileFocus, ProfileReply,
        ProfileRequest, Property, RankedCandidate, SectionTotal, Statement, Subject, SubjectKind,
    },
    result_page::ResultTotal,
    verification::SourceCheckState,
};
use anyhow::{Result, bail, ensure};
use serde_json::Value;
use std::{
    cmp::Reverse,
    collections::{BTreeMap, BTreeSet},
    ops::Range,
};

/// The part of a briefing that gaps naming a folder, a place or a count may
/// use, as of a member's payload.
const NAMED_GAP_SHARE: u64 = 4;
/// The member that carries the next page's token beside the status.
const CONTINUATION_FIELD: &str = "continuation";
/// A continuation as long as every one the outer reply carries: `p_` and 74
/// digits. A briefing that has one is measured with it.
const CONTINUATION: &str =
    "p_00000000000000000000000000000000000000000000000000000000000000000000000000";

/// One member of the inventory and its part, absent when it did not answer.
type Answered = (IndexId, Option<MemberProfile>);

/// What the service resolved and its members answered.
#[derive(Clone, Debug)]
pub struct ProfileParts {
    /// The status of the whole read. Its gaps already name each member that
    /// did not answer and whatever cut the members' work.
    pub status: ReadStatus,
    /// The whole authorized inventory in index order. A member without a part
    /// makes every total a lower bound, and so does a folder outside this
    /// inventory that the status names as unavailable.
    pub members: Vec<Answered>,
    /// Claims of the focused section that the one member left out
    /// (`MemberOverview::skip`).
    pub skipped: u32,
    /// This page resumes a sequence whose state nobody can compare, because a
    /// folder did not answer. Its position then says nothing, so the page
    /// shows no claim and no candidate and issues no token.
    pub undecided: bool,
}

impl ProfileParts {
    /// Whether a gap names a folder that this read returns nothing from and
    /// that is no member of it: one whose typed locations nobody could prove.
    fn beside(&self, gap: &CoverageGap) -> bool {
        matches!(gap, CoverageGap::MemberUnavailable { index_id, .. }
            if !self.members.iter().any(|(member, _)| member == index_id))
    }

    /// The one rule for whether something is known of the whole selection: the
    /// state of the read is decided, no folder beside the inventory is missing,
    /// and `read` holds for the part of every member.
    fn whole(&self, read: impl Fn(&MemberProfile) -> bool) -> bool {
        !self.undecided
            && !self.status.coverage_gaps.iter().any(|gap| self.beside(gap))
            && self
                .members
                .iter()
                .all(|(_, part)| part.as_ref().is_some_and(&read))
    }
}

/// One page: the status to deliver with it, which a briefing narrows to the
/// members it shows, the reply, and where the next page starts.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProfilePage {
    pub status: ReadStatus,
    pub reply: ProfileReply,
    pub next_position: Option<u32>,
}

/// The same output with every source check at its longest. Whoever fits a page
/// into a reply compares this size, beside [`ReadStatus::reserved`], so the same
/// publication gives the same page whatever the live checks find. It is only
/// measured and never sent.
pub fn reserved_checks(reply: &ProfileReply) -> Result<Box<ProfileReply>> {
    let mut reserved = Box::new(reply.clone());
    let longest = longest_state()?;
    for source in &mut reserved.verification {
        source.check = longest;
    }
    Ok(reserved)
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ProfileOutcome {
    Page(Box<ProfilePage>),
    /// `brief_scope_too_large`: one member's reserved part alone exceeds the
    /// briefing budget.
    BriefScopeTooLarge,
    /// `continuation_invalid`: the position is outside the sequence.
    PositionOutOfRange,
}

/// Build one page of the profile. `position` is the count of results earlier
/// pages held, zero for the first: claims for a focused detail read, members
/// for a briefing. A detail page shows at most `limit` claims per section,
/// which the caller lowers below the request's own limit when a page does not
/// fit the reply.
pub fn profile_page(
    parts: &ProfileParts,
    request: &ProfileRequest,
    position: u32,
    limit: usize,
) -> Result<ProfileOutcome> {
    page(parts, request, position, limit, BRIEF_BYTES)
}

/// [`profile_page`] with the briefing's bytes as a parameter.
pub(super) fn page(
    parts: &ProfileParts,
    request: &ProfileRequest,
    position: u32,
    limit: usize,
    brief_bytes: usize,
) -> Result<ProfileOutcome> {
    request.validate()?;
    let view = View::new(parts, request);
    if request.brief {
        brief(&view, position, brief_bytes)
    } else {
        detail(&view, position, limit.clamp(1, request.limit))
    }
}

/// Every source check state, so the briefing can reserve the longest.
const CHECK_STATES: [SourceCheckState; 10] = [
    SourceCheckState::Matched,
    SourceCheckState::Mismatch,
    SourceCheckState::Missing,
    SourceCheckState::Unreadable,
    SourceCheckState::FileInUse,
    SourceCheckState::OutOfScope,
    SourceCheckState::ChangedDuringCheck,
    SourceCheckState::BudgetExhausted,
    SourceCheckState::PublicationExpired,
    SourceCheckState::Unsupported,
];

/// An exhaustive match: a new check state does not compile until it is
/// listed in [`CHECK_STATES`] too.
const fn known(state: SourceCheckState) -> bool {
    match state {
        SourceCheckState::Matched
        | SourceCheckState::Mismatch
        | SourceCheckState::Missing
        | SourceCheckState::Unreadable
        | SourceCheckState::FileInUse
        | SourceCheckState::OutOfScope
        | SourceCheckState::ChangedDuringCheck
        | SourceCheckState::BudgetExhausted
        | SourceCheckState::PublicationExpired
        | SourceCheckState::Unsupported => true,
    }
}

/// The check state whose encoding is longest.
pub fn longest_state() -> Result<SourceCheckState> {
    let mut longest = CHECK_STATES[0];
    let mut bytes = 0;
    for state in CHECK_STATES.into_iter().filter(|state| known(*state)) {
        let size = serde_json::to_vec(&state)?.len();
        if size > bytes {
            (longest, bytes) = (state, size);
        }
    }
    Ok(longest)
}

/// The compact flat `data` of one page: status fields, output fields and,
/// when `continuation`, a token. A name used twice is refused, as
/// the CLI projection refuses it.
fn flat(status: &ReadStatus, reply: &ProfileReply, continuation: bool) -> Result<Vec<u8>> {
    let Value::Object(mut data) = serde_json::to_value(status)? else {
        bail!("a read status encodes as an object");
    };
    let Value::Object(output) = serde_json::to_value(reply)? else {
        bail!("a profile reply encodes as an object");
    };
    for (key, value) in output {
        ensure!(
            key != CONTINUATION_FIELD && !data.contains_key(&key),
            "the profile page reuses the field {key:?}"
        );
        data.insert(key, value);
    }
    if continuation {
        data.insert(CONTINUATION_FIELD.into(), CONTINUATION.into());
    }
    Ok(serde_json::to_vec(&Value::Object(data))?)
}

/// One claim of the merged order and the position of its member.
#[derive(Clone, Copy)]
struct Shown<'a> {
    member: usize,
    claim: &'a Claim,
}

/// What the request centers on.
enum Center<'a> {
    /// The whole selection.
    All,
    /// One component, folder or file of the member at this position.
    One(usize, &'a Subject),
    /// No component has the requested name.
    Missing,
    /// Several components could be meant, or one was found and others may
    /// exist. The first of them in rank order.
    Candidates {
        count: u64,
        candidates: Vec<(usize, &'a RankedCandidate)>,
    },
}

/// Components by weight, fixtures last, then whatever a folder owns. Members
/// follow in inventory order, which a stable sort keeps.
fn rank_key(rank: Option<&ComponentRank>) -> (bool, bool, Reverse<u64>) {
    match rank {
        Some(rank) => (false, rank.fixture, Reverse(rank.weight)),
        None => (true, false, Reverse(0)),
    }
}

struct View<'a> {
    parts: &'a ProfileParts,
    request: &'a ProfileRequest,
    center: Center<'a>,
    /// Every component that the request could mean was looked at.
    settled: bool,
    /// Every claim the members sent, in one total order.
    claims: Vec<Shown<'a>>,
    checks: BTreeMap<&'a Location, SourceCheckState>,
}

impl<'a> View<'a> {
    fn new(parts: &'a ProfileParts, request: &'a ProfileRequest) -> Self {
        let answered: Vec<(usize, &'a MemberProfile)> = parts
            .members
            .iter()
            .enumerate()
            .filter_map(|(index, (_, part))| Some((index, part.as_ref()?)))
            .collect();
        let subject = answered
            .iter()
            .find_map(|(index, part)| Some(Center::One(*index, part.subject.as_ref()?)));
        let count: u64 = answered.iter().map(|(_, part)| part.matching).sum();
        // A name may stand in any folder. An active path concerns only the
        // member that holds it.
        let named = request.component.is_some();
        let settled = !parts.undecided
            && if named {
                parts.whole(|part| part.discovered)
            } else {
                answered.iter().all(|(_, part)| part.discovered)
            };
        let center = match (named, count, subject) {
            (false, 0, subject) => subject.unwrap_or(Center::All),
            (true, 0, _) => Center::Missing,
            (true, 1, Some(subject)) if settled => subject,
            _ => {
                let mut candidates: Vec<(usize, &'a RankedCandidate)> = answered
                    .iter()
                    .flat_map(|(index, part)| {
                        part.candidates
                            .iter()
                            .map(|candidate| (*index, candidate))
                            .collect::<Vec<_>>()
                    })
                    .collect();
                candidates.sort_by_key(|(_, candidate)| rank_key(Some(&candidate.rank)));
                Center::Candidates { count, candidates }
            }
        };
        // A member that alone has a requested name sends its claims before
        // anyone knows that another member has the name too.
        let mut claims: Vec<(Option<&'a ComponentRank>, Shown<'a>)> = Vec::new();
        if matches!(center, Center::All | Center::One(..)) {
            for (member, part) in &answered {
                claims.extend(part.claims.iter().map(|ranked| {
                    let shown = Shown {
                        member: *member,
                        claim: &ranked.claim,
                    };
                    (ranked.component.as_ref(), shown)
                }));
            }
            claims.sort_by_key(|(rank, shown)| (shown.claim.section, rank_key(*rank)));
        }
        Self {
            parts,
            request,
            center,
            settled,
            claims: claims.into_iter().map(|(_, shown)| shown).collect(),
            checks: answered
                .iter()
                .flat_map(|(_, part)| &part.verification)
                .map(|source| (&source.at, source.check))
                .collect(),
        }
    }

    /// Whether every member read every input of a section.
    fn complete(&self, section: ProfileFocus) -> bool {
        self.parts.whole(|part| {
            part.sections
                .iter()
                .any(|found| found.section == section && found.complete)
        })
    }

    /// How many claims of a section the members in `window` have.
    fn count(&self, section: ProfileFocus, window: &[Answered]) -> u64 {
        if matches!(self.center, Center::Missing | Center::Candidates { .. }) {
            return 0;
        }
        window
            .iter()
            .filter_map(|(_, part)| part.as_ref())
            .flat_map(|part| &part.sections)
            .filter(|found| found.section == section)
            .map(|found| found.count)
            .sum()
    }

    fn total(&self, section: ProfileFocus, count: u64) -> ResultTotal {
        if !COVERED.contains(&section) {
            ResultTotal::Unknown {}
        } else if self.complete(section) {
            ResultTotal::Exact { count }
        } else {
            ResultTotal::AtLeast { count }
        }
    }

    /// How many components have the requested name or could own the active
    /// path: exact once every one that could was looked at, whatever cut the
    /// claims.
    fn matches(&self, count: u64) -> ResultTotal {
        if self.settled {
            ResultTotal::Exact { count }
        } else {
            ResultTotal::AtLeast { count }
        }
    }

    /// The sections the request covers, with what the page shows and what
    /// the members in `window` have.
    fn sections(
        &self,
        chosen: &[Shown<'_>],
        candidates: usize,
        window: &[Answered],
    ) -> Vec<SectionTotal> {
        let covered = match (&self.center, self.request.focus) {
            (Center::Candidates { count, .. }, _) => {
                return vec![SectionTotal {
                    section: ProfileFocus::Components,
                    shown: candidates as u32,
                    total: self.matches(*count),
                }];
            }
            (Center::Missing, _) => {
                return vec![SectionTotal {
                    section: ProfileFocus::Components,
                    shown: 0,
                    total: self.matches(0),
                }];
            }
            (_, Some(focus)) => vec![focus],
            (_, None) => ALL.to_vec(),
        };
        covered
            .into_iter()
            .map(|section| SectionTotal {
                section,
                shown: chosen
                    .iter()
                    .filter(|shown| shown.claim.section == section)
                    .count() as u32,
                total: self.total(section, self.count(section, window)),
            })
            .collect()
    }

    /// The first section with more than it shows, as a focused detail read.
    fn next(&self, sections: &[SectionTotal]) -> Option<NextRead> {
        match &self.center {
            Center::Missing => {
                return Some(NextRead::Overview(ProfileRequest {
                    component: None,
                    ..self.request.clone()
                }));
            }
            Center::Candidates { .. } => return None,
            Center::All | Center::One(..) => {}
        }
        if self.request.focus.is_some() && !self.request.brief {
            return None;
        }
        let section = sections.iter().find(|total| match total.total {
            ResultTotal::Exact { count } | ResultTotal::AtLeast { count } => {
                count > u64::from(total.shown)
            }
            ResultTotal::Unknown {} => false,
        })?;
        Some(NextRead::Overview(ProfileRequest {
            component: self.request.component.clone(),
            active_path: self.request.active_path.clone(),
            focus: Some(section.section),
            brief: false,
            limit: self.request.limit,
        }))
    }

    /// The source checks to deliver: `allowance` stands in for every result
    /// while a briefing chooses what fits, so the choice never depends on
    /// them.
    fn verification(
        &self,
        claims: &[Claim],
        candidates: &[ProfileCandidate],
        allowance: Option<SourceCheckState>,
    ) -> Vec<CitedSource> {
        let cited: BTreeSet<&Location> = claims
            .iter()
            .flat_map(cites)
            .chain(candidates.iter().map(|candidate| &candidate.citation))
            .map(|citation| &citation.at)
            .collect();
        cited
            .into_iter()
            .filter_map(|at| {
                let state = *self.checks.get(at)?;
                Some(CitedSource {
                    at: at.clone(),
                    check: allowance.unwrap_or(state),
                })
            })
            .collect()
    }

    /// `window` holds the positions of the members whose records the page
    /// carries. A subject is named only beside its own member.
    fn reply(
        &self,
        window: &Range<usize>,
        candidates: Vec<ProfileCandidate>,
        claims: Vec<Claim>,
        sections: Vec<SectionTotal>,
        allowance: Option<SourceCheckState>,
    ) -> ProfileReply {
        ProfileReply {
            schema: PROFILE_SCHEMA.to_owned(),
            member_total: ResultTotal::Exact {
                count: self.parts.members.len() as u64,
            },
            subject: match &self.center {
                Center::One(member, subject) if window.contains(member) => Some((*subject).clone()),
                _ => None,
            },
            verification: self.verification(&claims, &candidates, allowance),
            next: self.next(&sections),
            candidates,
            claims,
            sections,
        }
    }

    /// The gaps a page reports: those of the members in `window`, those of no
    /// member, and `more`.
    fn gaps(&self, window: &[Answered], more: Option<CoverageGap>) -> BTreeSet<CoverageGap> {
        let kept = |id: &IndexId| window.iter().any(|(member, _)| member == id);
        self.parts
            .status
            .coverage_gaps
            .iter()
            .filter(|gap| match gap {
                CoverageGap::MemberUnavailable { index_id, .. } => {
                    kept(index_id) || self.parts.beside(gap)
                }
                CoverageGap::ScanIncomplete { index_id }
                | CoverageGap::ExtractionFailed { index_id, .. }
                | CoverageGap::UnsupportedFormat { index_id, .. }
                | CoverageGap::LeftOutForSize { index_id, .. }
                | CoverageGap::FilesInUse { index_id, .. }
                | CoverageGap::SkippedLinks { index_id, .. }
                | CoverageGap::GeneratedFiles { index_id, .. }
                | CoverageGap::RenamedImport { index_id } => kept(index_id),
                CoverageGap::RepositoryUncertain { at } => kept(&at.index_id),
                CoverageGap::TimeBudget {}
                | CoverageGap::SizeBudget {}
                | CoverageGap::DepthLimit {}
                | CoverageGap::Restricted {} => true,
            })
            .cloned()
            .chain(more)
            .collect()
    }

    /// The status a page delivers: the records of the members in `window`, and
    /// `coverage_gaps`. A folder that gave no evidence makes its freshness
    /// `unknown`, also on a page without any record.
    fn status(&self, window: &[Answered], coverage_gaps: Vec<CoverageGap>) -> Result<ReadStatus> {
        let status = &self.parts.status;
        let kept = |id: &IndexId| window.iter().any(|(member, _)| member == id);
        let folders: Vec<_> = status
            .folders
            .iter()
            .filter(|folder| folder.index_id.as_ref().is_none_or(kept))
            .cloned()
            .collect();
        let unread = coverage_gaps
            .iter()
            .any(|gap| matches!(gap, CoverageGap::MemberUnavailable { .. }));
        ReadStatus {
            scope: status.scope.clone(),
            members: status
                .members
                .iter()
                .filter(|member| kept(&member.index_id))
                .cloned()
                .collect(),
            selection: LocationSet {
                include: status
                    .selection
                    .include
                    .iter()
                    .filter(|arm| kept(&arm.at.index_id))
                    .cloned()
                    .collect(),
                exclude: status
                    .selection
                    .exclude
                    .iter()
                    .filter(|at| kept(&at.index_id))
                    .cloned()
                    .collect(),
            },
            coverage: if coverage_gaps.is_empty() {
                CoverageState::Complete
            } else {
                CoverageState::Partial
            },
            coverage_gaps,
            index_freshness: status.index_freshness.and_then(|_| {
                if unread {
                    Some(IndexFreshness::Unknown)
                } else {
                    IndexFreshness::summary(&folders)
                }
            }),
            folders,
        }
        .checked()
    }
}

/// A delivered page, checked as a client would decode it.
fn deliver(
    status: ReadStatus,
    reply: ProfileReply,
    next_position: Option<u32>,
) -> Result<ProfileOutcome> {
    reply.validate()?;
    Ok(ProfileOutcome::Page(Box::new(ProfilePage {
        status,
        reply,
        next_position,
    })))
}

fn detail(view: &View<'_>, position: u32, limit: usize) -> Result<ProfileOutcome> {
    let request = view.request;
    let members = &view.parts.members;
    let every = 0..members.len();
    let whole = |more| view.status(members, CoverageGap::bounded(view.gaps(members, more)));
    // Nobody knows which page this is, so it holds no result, whatever its
    // position says and whatever the request centers on.
    if view.parts.undecided {
        let sections = view.sections(&[], 0, members);
        let reply = view.reply(&every, vec![], vec![], sections, None);
        return deliver(whole(None)?, reply, None);
    }
    // Without every component known, an earlier page may have centered on one
    // that this attempt could not settle; it then shows no claim.
    let unnumbered = matches!(view.center, Center::Missing | Center::Candidates { .. });
    if position > 0 && (request.focus.is_none() || (unnumbered && view.settled)) {
        return Ok(ProfileOutcome::PositionOutOfRange);
    }
    // The reply's byte limit ended the page early.
    let shortened = (limit < request.limit).then_some(CoverageGap::SizeBudget {});
    match &view.center {
        Center::Missing => {
            let sections = view.sections(&[], 0, members);
            let reply = view.reply(&every, vec![], vec![], sections, None);
            return deliver(whole(None)?, reply, None);
        }
        Center::Candidates { candidates, .. } => {
            let most = match shortened {
                Some(_) => limit,
                None => MAX_PROFILE_CANDIDATES,
            };
            let shown: Vec<ProfileCandidate> = candidates
                .iter()
                .take(most)
                .map(|(_, ranked)| ranked.candidate.clone())
                .collect();
            let sections = view.sections(&[], shown.len(), members);
            let reply = view.reply(&every, shown, vec![], sections, None);
            return deliver(whole(shortened)?, reply, None);
        }
        Center::All | Center::One(..) => {}
    }
    let of = |section: ProfileFocus| {
        view.claims
            .iter()
            .copied()
            .filter(move |shown| shown.claim.section == section)
    };
    let claims = |chosen: &[Shown<'_>]| chosen.iter().map(|shown| shown.claim.clone()).collect();
    let Some(focus) = request.focus else {
        let chosen: Vec<Shown<'_>> = ALL
            .into_iter()
            .flat_map(|section| of(section).take(limit))
            .collect();
        let sections = view.sections(&chosen, 0, members);
        let reply = view.reply(&every, vec![], claims(&chosen), sections, None);
        return deliver(whole(shortened)?, reply, None);
    };

    // Only a section whose every input was read has a settled order: a missing
    // member, a cut or the deadline could place an omitted claim anywhere, so
    // no offset into it is issued, and one from an earlier page shows nothing.
    let total = view.count(focus, members);
    let stable = view.complete(focus);
    if position > 0 && stable && u64::from(position) >= total {
        return Ok(ProfileOutcome::PositionOutOfRange);
    }
    let shown = if position > 0 && !stable { 0 } else { limit };
    let chosen: Vec<Shown<'_>> = of(focus)
        .skip(position.saturating_sub(view.parts.skipped) as usize)
        .take(shown)
        .take(MAX_DEPTH.saturating_sub(position) as usize)
        .collect();
    let end = position + chosen.len() as u32;
    let more = u64::from(end) < total;
    // The sequence offers no position past the depth limit.
    let deep = more && end >= MAX_DEPTH;
    let next_position = (more && stable && !deep && end > position).then_some(end);
    let gap = if deep {
        Some(CoverageGap::DepthLimit {})
    } else if next_position.is_none() {
        shortened
    } else {
        None
    };
    let mut sections = view.sections(&chosen, 0, members);
    if deep {
        for section in &mut sections {
            section.total = ResultTotal::AtLeast { count: total };
        }
    }
    let reply = view.reply(&every, vec![], claims(&chosen), sections, None);
    deliver(whole(gap)?, reply, next_position)
}

/// A claim as the briefing shows it. A component keeps the one citation of
/// the line that declares it. Any other claim keeps every source it needs, or
/// it waits for the detail read when it does not fit. Disagreeing sources are
/// left to the detail read, and the claim says they exist.
pub(super) fn compact(claim: &Claim) -> Claim {
    let mut claim = claim.clone();
    if is_component(&claim) {
        claim.citations.truncate(1);
    }
    if !claim.counterevidence.is_empty() {
        claim.counterevidence.clear();
        if !claim.gaps.contains(&ClaimGap::Conflicting) {
            claim.gaps.push(ClaimGap::Conflicting);
            claim.gaps.sort();
        }
    }
    claim
}

fn is_component(claim: &Claim) -> bool {
    claim.subject.kind == SubjectKind::Component
        && matches!(
            claim.statement,
            Statement::Property {
                property: Property::BuildTarget,
                ..
            }
        )
}

fn is_entry_point(claim: &Claim) -> bool {
    claim.section == ProfileFocus::Components
        && claim.basis != ClaimBasis::Unknown
        && matches!(
            claim.statement,
            Statement::Property {
                property: Property::EntryPoint,
                ..
            }
        )
}

fn is_language(claim: &Claim) -> bool {
    claim.section == ProfileFocus::Stack
        && claim.basis != ClaimBasis::Unknown
        && matches!(
            claim.statement,
            Statement::Property {
                property: Property::Language,
                ..
            }
        )
}

fn is_test_file(claim: &Claim) -> bool {
    claim.section == ProfileFocus::Tests
        && claim.basis != ClaimBasis::Unknown
        && matches!(
            claim.statement,
            Statement::Property {
                property: Property::TestFile,
                ..
            }
        )
}

fn is_test_project(claim: &Claim) -> bool {
    claim.section == ProfileFocus::Tests && !is_test_file(claim)
}

/// Displayed order of an unfocused briefing: components, entry point,
/// languages, test projects, requirements, guidance, test files, then the
/// remaining unknown gaps.
fn brief_display_bucket(claim: &Claim) -> u8 {
    if is_component(claim) {
        0
    } else if is_entry_point(claim) {
        1
    } else if is_language(claim) {
        2
    } else if is_test_project(claim) {
        3
    } else if claim.section == ProfileFocus::Requirements {
        4
    } else if claim.section == ProfileFocus::Guidance {
        5
    } else if is_test_file(claim) {
        6
    } else {
        7
    }
}

/// The briefing's admission order: core facts first (components, test
/// projects, requirements and guidance, as in briefing v1), then the new
/// facts (entry point, distinct languages and loose test files) only as
/// remaining space allows, then unknown gaps not yet shown; a focused
/// briefing only its section. Each section shows at most `limit` claims,
/// and an unfocused briefing caps components ([`BRIEF_COMPONENTS`]), entry
/// points ([`BRIEF_ENTRY_POINTS`]), distinct languages ([`BRIEF_LANGUAGES`])
/// and loose test files ([`BRIEF_TEST_FILES`]).
///
/// A member applies this to its own claims before it sends them. The merged
/// choice takes no claim that the member's own choice left out: every bound
/// that excluded it there is reached at least as early here.
pub(super) fn brief_claims<'a, T: Copy>(
    request: &ProfileRequest,
    eligible: &[T],
    claim: impl Fn(T) -> &'a Claim,
) -> Vec<T> {
    let mut order: Vec<T> = Vec::new();
    let mut add = |wanted: &dyn Fn(&Claim) -> bool| {
        order.extend(eligible.iter().copied().filter(|item| wanted(claim(*item))));
    };
    match request.focus {
        Some(ProfileFocus::Tests) => {
            add(&is_test_project);
            add(&is_test_file);
        }
        Some(focus) => add(&|claim| claim.section == focus),
        None => {
            // Core claims first so new facts never displace a component, test
            // project, requirement or guidance claim that fitted before.
            add(&is_component);
            add(&is_test_project);
            add(&|claim| claim.section == ProfileFocus::Requirements);
            add(&|claim| claim.section == ProfileFocus::Guidance);
            // New briefing facts, admitted only as remaining space allows.
            add(&is_entry_point);
            add(&is_language);
            add(&is_test_file);
            // Remaining unknown gaps last, in one pass.
            add(&|claim| {
                claim.basis == ClaimBasis::Unknown
                    && !is_component(claim)
                    && !is_test_project(claim)
                    && !matches!(
                        claim.section,
                        ProfileFocus::Requirements | ProfileFocus::Guidance
                    )
                    && !is_entry_point(claim)
                    && !is_language(claim)
                    && !is_test_file(claim)
            });
        }
    }
    let mut per_section: BTreeMap<ProfileFocus, usize> = BTreeMap::new();
    let mut components = 0usize;
    let mut entry_points = 0usize;
    let mut languages: BTreeSet<&str> = BTreeSet::new();
    let mut test_files = 0usize;
    let unfocused = request.focus.is_none();
    order.retain(|item| {
        let claim = claim(*item);
        let shown = per_section.entry(claim.section).or_default();
        if *shown == request.limit {
            return false;
        }
        if is_component(claim) {
            if components == BRIEF_COMPONENTS {
                return false;
            }
            components += 1;
        } else if unfocused && is_entry_point(claim) {
            if entry_points == BRIEF_ENTRY_POINTS {
                return false;
            }
            entry_points += 1;
        } else if unfocused && is_language(claim) {
            let Statement::Property { value, .. } = &claim.statement else {
                unreachable!("is_language matched a non-property statement");
            };
            if languages.len() == BRIEF_LANGUAGES || !languages.insert(value.as_str()) {
                return false;
            }
        } else if is_test_file(claim) {
            if test_files == BRIEF_TEST_FILES {
                return false;
            }
            test_files += 1;
        }
        *shown += 1;
        true
    });
    order
}

/// One path for every briefing: page the members from `position`, as many
/// as fit with their reserved part, then fill what fits in the fixed order.
/// A page is measured as it is delivered, with a token only when members
/// follow it, and with the longest freshness and source checks.
///
/// Named gaps use at most a quarter of the budget. Several members share a
/// page only when that is enough for all their gaps. A page of one member cuts
/// its own, down to the first folder that gave no evidence, before it refuses.
///
/// An undecided page starts at the first folder that did not answer and shows
/// only the records and totals.
fn brief(view: &View<'_>, position: u32, brief_bytes: usize) -> Result<ProfileOutcome> {
    let members = &view.parts.members;
    let undecided = view.parts.undecided;
    let start = if undecided {
        members
            .iter()
            .position(|(_, part)| part.is_none())
            .unwrap_or(0)
    } else {
        position as usize
    };
    if start > 0 && start >= members.len() {
        return Ok(ProfileOutcome::PositionOutOfRange);
    }
    let allowance = Some(longest_state()?);
    for count in (1..=members.len().saturating_sub(start)).rev() {
        let window = start..start + count;
        let here = &members[window.clone()];
        let next_position = (!undecided && window.end < members.len()).then_some(window.end as u32);
        let measured = |status: &ReadStatus, reply: &ProfileReply| -> Result<bool> {
            Ok(flat(status, reply, next_position.is_some())?.len() <= brief_bytes)
        };
        let assemble = |chosen: &[Shown<'_>], candidates: &[&RankedCandidate], allowance| {
            view.reply(
                &window,
                candidates
                    .iter()
                    .map(|ranked| ranked.candidate.clone())
                    .collect(),
                chosen.iter().map(|shown| shown.claim.clone()).collect(),
                view.sections(chosen, candidates.len(), here),
                allowance,
            )
        };
        // The reserved part first: status, totals, the next read and any token.
        let gaps = view.gaps(here, None);
        let share = CoverageGap::fitted(gaps.clone(), brief_bytes as u64 / NAMED_GAP_SHARE);
        let choices = if count == 1 {
            vec![share, CoverageGap::fitted(gaps, 0)]
        } else if share.iter().eq(&gaps) {
            vec![share]
        } else {
            continue;
        };
        let empty = assemble(&[], &[], allowance);
        let mut fitting = None;
        for gaps in choices {
            let status = view.status(here, gaps)?;
            let reserved = status.reserved();
            if measured(&reserved, &empty)? {
                fitting = Some((status, reserved));
                break;
            }
        }
        let Some((status, reserved)) = fitting else {
            continue;
        };
        let fits = |reply: &ProfileReply| measured(&reserved, reply);
        let mut chosen: Vec<Shown<'_>> = Vec::new();
        let mut shown: Vec<&RankedCandidate> = Vec::new();
        match &view.center {
            _ if undecided => {}
            Center::Candidates { candidates, .. } => {
                let all: Vec<&RankedCandidate> = candidates
                    .iter()
                    .filter(|(member, _)| window.contains(member))
                    .map(|(_, ranked)| *ranked)
                    .take(MAX_PROFILE_CANDIDATES)
                    .collect();
                if fits(&assemble(&[], &all, allowance))? {
                    shown = all;
                } else if count > 1 {
                    // Fewer members, so none of a page's candidates is skipped.
                    continue;
                } else {
                    for candidate in all {
                        shown.push(candidate);
                        if !fits(&assemble(&[], &shown, allowance))? {
                            shown.pop();
                        }
                    }
                }
            }
            Center::Missing => {}
            Center::All | Center::One(..) => {
                let eligible: Vec<Shown<'_>> = view
                    .claims
                    .iter()
                    .copied()
                    .filter(|shown| window.contains(&shown.member))
                    .collect();
                let ordered = brief_claims(view.request, &eligible, |shown| shown.claim);
                if view.request.focus.is_some() {
                    for claim in ordered {
                        chosen.push(claim);
                        if !fits(&assemble(&chosen, &[], allowance))? {
                            chosen.pop();
                        }
                    }
                } else {
                    let mut keyed: Vec<(u8, usize, Shown<'_>)> = Vec::new();
                    for (seq, claim) in ordered.into_iter().enumerate() {
                        let key = (brief_display_bucket(claim.claim), seq);
                        let pos = keyed.partition_point(|(b, s, _)| (*b, *s) < key);
                        keyed.insert(pos, (key.0, key.1, claim));
                        let candidate: Vec<Shown<'_>> =
                            keyed.iter().map(|(_, _, shown)| *shown).collect();
                        if !fits(&assemble(&candidate, &[], allowance))? {
                            keyed.remove(pos);
                        }
                    }
                    chosen = keyed.into_iter().map(|(_, _, shown)| shown).collect();
                }
            }
        }
        let reply = assemble(&chosen, &shown, None);
        ensure!(
            measured(&status, &reply)?,
            "a briefing page is longer than its budget"
        );
        return deliver(status, reply, next_position);
    }
    Ok(ProfileOutcome::BriefScopeTooLarge)
}
