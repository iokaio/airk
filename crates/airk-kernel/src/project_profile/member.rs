// SPDX-License-Identifier: Apache-2.0
//! One member's part of a profile, made in that folder's worker: scan the
//! member, put its claims in order and send what the page may need.
//!
//! The rules join evidence only inside one member, so a member's claims and
//! counts are final here. Between members only their order is open, and that
//! needs a claim's section and the rank of the component that owns it.
use super::{
    COVERED,
    evidence::{CurrentEvidence, ProfileEvidence, interrupted, spelled},
    page::{brief_claims, compact, longest_state},
    scan::{Found, Nearest, Owner, Scan, anchor, anchor_subject, scan},
};
use airk_core::{
    DocumentLocation,
    evidence_read::{EvidenceMember, EvidenceRefused},
    evidence_report::{CoverageGap, EvidenceCitation},
    location_selection::Location,
    project_profile::{
        CitedSource, Claim, ComponentRank, MAX_PROFILE_CANDIDATES, MemberOverview, MemberProfile,
        MemberSection, ProfileCandidate, ProfileFocus, ProfileWork, RankedCandidate, RankedClaim,
    },
    scoped_reads::CompiledReadScope,
    verification::SourceCheckState,
};
use airk_store::current::CurrentRead;
use anyhow::{Result, ensure};
use std::{
    collections::{BTreeMap, BTreeSet},
    sync::Arc,
    time::Instant,
};

/// One selected member as the rules see it.
pub(crate) struct ProfileMember<'a> {
    /// The folder's catalog name.
    pub(crate) folder: &'a str,
    pub(crate) evidence: &'a dyn ProfileEvidence,
    /// Whether a location lies inside the effective selection. Listing, every
    /// emitted subject and every relationship target pass through it.
    pub(crate) admits: &'a dyn Fn(&Location) -> bool,
    /// The deadline: true once it has passed. Listing, reads and rule loops
    /// check it; what completed is kept and reported as a time gap.
    pub(crate) expired: &'a dyn Fn() -> bool,
    /// The configured file stems that mark an entry point (`map.entryNames`).
    pub(crate) entry_names: &'a [String],
    /// Indexing may have left files of this selection out for their format. A
    /// requirement may stand in one, so their total is a lower bound.
    pub(crate) omits: bool,
    /// The encoded bytes this part may use. Claims past them are a size cut
    /// of their section.
    pub(crate) max_bytes: usize,
}

/// What the evidence read hands to a member's part: the pinned publication,
/// this read's selection compiled against it, and its deadline.
pub(crate) struct ProfileSource<'a> {
    pub(crate) read: &'a Arc<CurrentRead>,
    pub(crate) narrowed: &'a CompiledReadScope,
    pub(crate) deadline: Instant,
    pub(crate) entry_names: &'a [String],
    pub(crate) omits: bool,
    pub(crate) max_bytes: usize,
}

/// The live check of one cited file against the pinned identity of its
/// citation. Its results stay outside the claims.
pub(crate) type SourceChecker<'a> = &'a mut dyn FnMut(&EvidenceCitation) -> SourceCheckState;

/// A member's part of an overview, and what cut its work.
pub(crate) type MemberPart = (MemberProfile, Vec<CoverageGap>);

/// The part of the member whose publication `source` holds. `check` compares
/// one published file with its source. A location typed as the active path
/// must hold a published file of this selection.
pub(crate) fn overview_member(
    source: &ProfileSource<'_>,
    member: &EvidenceMember,
    ask: &MemberOverview,
    check: &mut dyn FnMut(&str) -> SourceCheckState,
) -> Result<MemberPart> {
    let ProfileSource {
        read,
        narrowed,
        deadline,
        entry_names,
        omits,
        max_bytes,
    } = *source;
    let evidence = CurrentEvidence::new(Arc::clone(read), member.index_id, member.roots.clone())?;
    let admits = |at: &Location| {
        at.index_id == member.index_id
            && if at.path.is_empty() {
                selects_root(member, at)
            } else {
                spelled(&member.roots, at)
                    .is_some_and(|path| read.accepts_path(&path) && narrowed.allows_path(&path))
            }
    };
    let expired = || Instant::now() >= deadline;
    if let Some(active) = &ask.active
        && active.index_id == member.index_id
    {
        ensure!(admits(active), EvidenceRefused::LocationNotFound);
        match evidence.holds(active, &admits, &expired) {
            Ok(held) => ensure!(held, EvidenceRefused::LocationNotFound),
            // Whether anything is there was not settled, so nothing is said.
            Err(error) if interrupted(&error) => {
                return Ok((unread(), vec![CoverageGap::TimeBudget {}]));
            }
            Err(error) => return Err(error),
        }
    }
    let mut checker = |citation: &EvidenceCitation| {
        spelled(&member.roots, &citation.at)
            .map_or(SourceCheckState::Unreadable, |path| check(&path))
    };
    member_profile(
        &ProfileMember {
            folder: &ask.folder,
            evidence: &evidence,
            admits: &admits,
            expired: &expired,
            entry_names,
            omits,
            max_bytes,
        },
        ask,
        Some(&mut checker),
    )
}

/// Whether the read selects a source root itself: an arm at the root, or the
/// repository there. The path predicate has no spelling for a primary root.
fn selects_root(member: &EvidenceMember, root: &Location) -> bool {
    !member.selection.exclude.contains(root)
        && member.selection.arms.iter().any(|arm| {
            let arm = &arm.include;
            arm.at == *root && arm.repository.as_ref().is_none_or(|at| at == root)
        })
}

/// What the request centers on in this member.
enum Center {
    All,
    Owner(Owner),
    /// No claim here is part of the answer: an active path whose folder holds
    /// no listed file, or components of which no single one is established.
    Nothing,
}

/// One member's part under `ask`. `checker` runs once for each distinct file
/// the part cites.
pub(super) fn member_profile(
    member: &ProfileMember<'_>,
    ask: &MemberOverview,
    checker: Option<SourceChecker<'_>>,
) -> Result<MemberPart> {
    ask.input.validate()?;
    ensure!(
        ask.input.active_path.is_some() == ask.active.is_some(),
        "an active path is resolved before a member runs"
    );
    if let Some(active) = &ask.active
        && active.index_id != member.evidence.index_id()
    {
        // The active path lies in another member, which answers alone.
        return Ok((beside(member.omits), Vec::new()));
    }
    let include_loose_tests =
        ask.input.focus.is_none() || ask.input.focus == Some(ProfileFocus::Tests);
    let mut scan = scan(member, ask.work, include_loose_tests)?;
    if member.omits {
        scan.partial.insert(ProfileFocus::Requirements);
    }
    order(&mut scan, member.expired)?;
    // The last checkpoint before the part is assembled.
    if !scan.interrupted && (member.expired)() {
        scan.interrupt();
    }

    let mut matching: Vec<usize> = Vec::new();
    let mut discovered = true;
    let mut subject = None;
    let center = if let Some(name) = &ask.input.component {
        matching.extend(
            ranked(&scan)
                .iter()
                .filter(|index| scan.components[**index].subject.name == *name),
        );
        discovered = scan.discovered();
        match matching.as_slice() {
            [index] if discovered => Center::Owner(Owner::Component(*index)),
            _ => Center::Nothing,
        }
    } else if let Some(active) = &ask.active {
        ensure!((member.admits)(active), EvidenceRefused::LocationNotFound);
        match scan.nearest(member.admits, active) {
            Nearest::Owner(owner) => Center::Owner(owner),
            Nearest::Components { found, settled } => {
                matching = found;
                discovered = settled;
                Center::Nothing
            }
            Nearest::Nothing => {
                let place = anchor(member.admits, active);
                // A directory is its own anchor too, when nothing above it is
                // admitted, and a source root always is.
                let file = place == *active && member.evidence.is_file(active)?;
                subject = Some(anchor_subject(member.folder, &place, file));
                Center::Nothing
            }
        }
    } else {
        Center::All
    };
    if let Center::Owner(owner) = center {
        subject = Some(scan.owner_subject(owner).clone());
    }

    let eligible: Vec<&Found> = scan
        .found
        .iter()
        .filter(|found| match center {
            Center::All => true,
            Center::Owner(owner) => found.owner == owner || found.related.contains(&owner),
            Center::Nothing => false,
        })
        .collect();
    let sections: Vec<MemberSection> = COVERED
        .iter()
        .map(|section| MemberSection {
            section: *section,
            count: eligible
                .iter()
                .filter(|found| found.claim.section == *section)
                .count() as u64,
            complete: !scan.partial.contains(section),
        })
        .collect();

    let mut part = MemberProfile {
        subject,
        matching: matching.len() as u64,
        discovered,
        candidates: Vec::new(),
        claims: Vec::new(),
        sections,
        verification: Vec::new(),
        spent: scan.spent,
    };
    let mut room = Room::new(&part, member.max_bytes)?;
    // The first candidate without room ends their list. `matching` counts the
    // ones that are left out.
    let mut unlisted = false;
    for index in matching.iter().take(MAX_PROFILE_CANDIDATES) {
        let candidate = RankedCandidate {
            rank: rank(&scan, *index),
            candidate: ProfileCandidate {
                subject: scan.components[*index].subject.clone(),
                citation: scan.components[*index].declared.clone(),
            },
        };
        let cited = std::iter::once(&candidate.candidate.citation);
        unlisted = !room.admits(&candidate, cited)?;
        if unlisted {
            break;
        }
        part.candidates.push(candidate);
    }
    let mut dropped: BTreeSet<ProfileFocus> = BTreeSet::new();
    for found in wanted(ask, &eligible) {
        let claim = RankedClaim {
            component: match found.owner {
                Owner::Component(index) => Some(rank(&scan, index)),
                Owner::Folder(_) => None,
            },
            claim: if ask.input.brief {
                compact(&found.claim)
            } else {
                found.claim.clone()
            },
        };
        // The first claim without room ends the part, so what it sends stays
        // the start of the member's order.
        if dropped.is_empty() && room.admits(&claim, cites(&claim.claim))? {
            part.claims.push(claim);
        } else {
            dropped.insert(found.claim.section);
        }
    }
    for section in &mut part.sections {
        section.complete &= !dropped.contains(&section.section);
    }
    let mut gaps = Vec::new();
    if scan.interrupted {
        gaps.push(CoverageGap::TimeBudget {});
    }
    if scan.size_cut || unlisted || !dropped.is_empty() {
        gaps.push(CoverageGap::SizeBudget {});
    }
    part.verification = verification(&part.claims, &part.candidates, checker);
    Ok((part, gaps))
}

/// The encoded bytes a part has left. Each candidate and claim is charged with
/// the check of every file it is the first to cite, at the longest state, so
/// what the checks find never changes what the part holds.
struct Room {
    left: usize,
    longest: SourceCheckState,
    cited: BTreeSet<Location>,
}

impl Room {
    /// The room beside `part`, which holds everything but its candidates, its
    /// claims and their checks.
    fn new(part: &MemberProfile, max_bytes: usize) -> Result<Self> {
        let mut whole = part.clone();
        for section in &mut whole.sections {
            section.complete = false;
        }
        Ok(Self {
            left: max_bytes.saturating_sub(serde_json::to_vec(&whole)?.len()),
            longest: longest_state()?,
            cited: BTreeSet::new(),
        })
    }

    /// Take the room that `item`, which cites `citations`, needs, if there is
    /// enough.
    fn admits<'a>(
        &mut self,
        item: &impl serde::Serialize,
        citations: impl Iterator<Item = &'a EvidenceCitation>,
    ) -> Result<bool> {
        let bytes = serde_json::to_vec(item)?.len() + 1 + self.checks(citations)?;
        let fits = bytes <= self.left;
        if fits {
            self.left -= bytes;
        }
        Ok(fits)
    }

    /// What the checks of the files that `citations` name first will use.
    fn checks<'a>(
        &mut self,
        citations: impl Iterator<Item = &'a EvidenceCitation>,
    ) -> Result<usize> {
        let mut bytes = 0;
        for citation in citations {
            if self.cited.insert(citation.at.clone()) {
                let check = CitedSource {
                    at: citation.at.clone(),
                    check: self.longest,
                };
                bytes += serde_json::to_vec(&check)?.len() + 1;
            }
        }
        Ok(bytes)
    }
}

/// The part of a member whose deadline passed before its rules ran.
fn unread() -> MemberProfile {
    let mut part = empty();
    part.discovered = false;
    for section in &mut part.sections {
        section.complete = false;
    }
    part
}

/// The part of a member that the active path does not concern. Files that
/// indexing left out bound the requirements here as in any other part.
fn beside(omits: bool) -> MemberProfile {
    let mut part = empty();
    for section in &mut part.sections {
        section.complete = !(omits && section.section == ProfileFocus::Requirements);
    }
    part
}

fn empty() -> MemberProfile {
    MemberProfile {
        subject: None,
        matching: 0,
        discovered: true,
        candidates: Vec::new(),
        claims: Vec::new(),
        sections: COVERED
            .iter()
            .map(|section| MemberSection {
                section: *section,
                count: 0,
                complete: true,
            })
            .collect(),
        verification: Vec::new(),
        spent: ProfileWork::default(),
    }
}

/// The claims a page may show, whatever the other members hold: a merged page
/// takes from each member a prefix of its own order.
fn wanted<'a>(ask: &MemberOverview, eligible: &[&'a Found]) -> Vec<&'a Found> {
    let request = &ask.input;
    if request.brief {
        return brief_claims(request, eligible, |found: &'a Found| &found.claim);
    }
    let of = |section: ProfileFocus| {
        eligible
            .iter()
            .copied()
            .filter(move |found| found.claim.section == section)
    };
    match request.focus {
        Some(focus) => of(focus)
            .take(ask.depth as usize)
            .skip(ask.skip as usize)
            .collect(),
        None => COVERED
            .iter()
            .flat_map(|section| of(*section).take(request.limit))
            .collect(),
    }
}

/// The state of each distinct cited file. The last claims are checked first:
/// a deep page shows the end of what a member sends.
fn verification(
    claims: &[RankedClaim],
    candidates: &[RankedCandidate],
    checker: Option<SourceChecker<'_>>,
) -> Vec<CitedSource> {
    let Some(checker) = checker else {
        return Vec::new();
    };
    let mut states: BTreeMap<&Location, SourceCheckState> = BTreeMap::new();
    for citation in claims
        .iter()
        .rev()
        .flat_map(|ranked| cites(&ranked.claim))
        .chain(candidates.iter().map(|ranked| &ranked.candidate.citation))
    {
        states
            .entry(&citation.at)
            .or_insert_with(|| checker(citation));
    }
    states
        .into_iter()
        .map(|(at, check)| CitedSource {
            at: at.clone(),
            check,
        })
        .collect()
}

pub(super) fn cites(claim: &Claim) -> impl Iterator<Item = &EvidenceCitation> {
    claim.citations.iter().chain(&claim.counterevidence)
}

fn rank(scan: &Scan, component: usize) -> ComponentRank {
    let component = &scan.components[component];
    ComponentRank {
        fixture: component.fixture,
        weight: component.weight,
    }
}

/// Components by source weight, fixtures last, then by stable identity.
fn ranked(scan: &Scan) -> Vec<usize> {
    let mut ranked: Vec<usize> = (0..scan.components.len()).collect();
    ranked.sort_by(|a, b| {
        let (a, b) = (&scan.components[*a], &scan.components[*b]);
        a.fixture
            .cmp(&b.fixture)
            .then(b.weight.cmp(&a.weight))
            .then_with(|| a.subject.at.cmp(&b.subject.at))
            .then_with(|| a.subject.name.cmp(&b.subject.name))
    });
    ranked
}

/// Put the member's claims in one total order: section, owner rank, cited
/// file and line, encoding. The keys are built under the deadline; when it
/// passes, the claims keep the order they were found in and the scan is
/// interrupted, so no page continues over them.
fn order(scan: &mut Scan, expired: &dyn Fn() -> bool) -> Result<()> {
    let rank: BTreeMap<usize, usize> = ranked(scan)
        .into_iter()
        .enumerate()
        .map(|(rank, component)| (component, rank))
        .collect();
    let owner_key = |owner: Owner| match owner {
        Owner::Component(index) => (0u8, rank[&index]),
        Owner::Folder(index) => (1u8, index),
    };
    let mut keys = Vec::with_capacity(scan.found.len());
    for (index, found) in scan.found.iter().enumerate() {
        if expired() {
            scan.interrupt();
            return Ok(());
        }
        keys.push((
            found.claim.section,
            owner_key(found.owner),
            cited(&found.claim),
            serde_json::to_string(&found.claim)?,
            index,
        ));
    }
    keys.sort();
    let mut found: Vec<Option<Found>> = std::mem::take(&mut scan.found)
        .into_iter()
        .map(Some)
        .collect();
    scan.found = keys
        .into_iter()
        .filter_map(|(.., index)| found[index].take())
        .collect();
    Ok(())
}

/// The first cited file and line, so claims read in source order.
fn cited(claim: &Claim) -> (Location, usize) {
    match claim.citations.first() {
        Some(citation) => (
            citation.at.clone(),
            match &citation.location {
                DocumentLocation::Lines { start, .. } => *start,
                _ => 0,
            },
        ),
        None => (claim.subject.at.clone(), 0),
    }
}
