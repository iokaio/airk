// SPDX-License-Identifier: Apache-2.0
//! One selection for every native read (read contract, section 2).
//!
//! The resolver works over one catalog listing and, for an agent, one shared
//! availability snapshot. It reads no storage. What it cannot decide without a
//! publication it asks for ([`Step::Prove`]): which of several members
//! publishes a typed path, and whether the typed locations of a member that
//! the operation does not read are published. Its caller sends each
//! [`MemberProof`] to that folder's worker, records the answer in [`Proofs`]
//! and asks again, until the selection is [`Step::Done`]. The typed locations
//! of a member that is read travel with the read, and its worker refuses with
//! the same codes.
//!
//! Resolution order:
//! 1. the base and any folder qualifier, from identities the caller may use;
//!    a group rule outside the folders the caller holds or named never
//!    refuses;
//! 2. the catalog, policy and publication revisions are those of `listing`;
//! 3. for an agent, the availability denials leave the base first, so every
//!    later lookup and error sees only the effective base;
//! 4. each requested inclusion inside that base;
//! 5. each requested inclusion intersected with each base inclusion;
//! 6. saved, requested and policy exclusions;
//! 7. duplicates only when equal, and at most `MAX_SET_LOCATIONS`.
use airk_core::{
    agent_availability::{AvailabilitySnapshot, withholds},
    agent_scope::{self, CatalogListing},
    evidence_read::{
        ErrorDetails, EvidenceMember, EvidenceMemberReply, EvidenceRefused, FolderRefresh,
        MAX_CANDIDATES, MemberOperation, MemberOutput,
    },
    group_rules::{GroupRule, contains},
    identity::{RevisionToken, Sha256Digest},
    index_catalog::{IndexDefinition, IndexId, QueryProjectId},
    location_selection::{
        Location, LocationArm, LocationMode, LocationRequest, LocationSelector, LocationSet,
        MAX_SET_LOCATIONS,
    },
    location_tree::{TreeRoot, indexed_spelling, split},
    read_scope::{
        EffectiveArm, EffectiveMember, EffectiveScope, GroupRevision, MemberPublication,
        ReadAudience, ResolvedBase,
    },
    scoped_reads::{MemberSelection, ReadArm},
};
use std::collections::{BTreeMap, BTreeSet};

/// A refusal of the resolver, with the details an owner may see.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ResolveRefused {
    pub code: EvidenceRefused,
    pub details: Option<ErrorDetails>,
    /// The place that the operation addresses refused, inside a selection that
    /// resolved. Otherwise it was the base or a typed row of the selection.
    pub target: bool,
}

impl ResolveRefused {
    fn of_target(self) -> Self {
        Self {
            target: true,
            ..self
        }
    }
}

impl From<EvidenceRefused> for ResolveRefused {
    fn from(code: EvidenceRefused) -> Self {
        Self {
            code,
            details: None,
            target: false,
        }
    }
}

impl std::fmt::Display for ResolveRefused {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.code.fmt(f)
    }
}
impl std::error::Error for ResolveRefused {}

type Resolved<T> = Result<T, ResolveRefused>;

/// The base a caller named, before any location narrows it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BaseChoice {
    pub folders: Vec<IndexId>,
    pub groups: Vec<QueryProjectId>,
}

impl BaseChoice {
    /// The closed identity of this base at the listing's revisions.
    fn resolved(&self, listing: &CatalogListing) -> Resolved<ResolvedBase> {
        let revision = |id: &QueryProjectId| {
            listing
                .projects
                .iter()
                .find(|project| project.id == *id)
                .map(|project| GroupRevision {
                    group_id: *id,
                    revision: project.scope_revision,
                })
                .ok_or(EvidenceRefused::ScopeNameUnknown)
        };
        Ok(match (self.folders.as_slice(), self.groups.as_slice()) {
            ([index_id], []) => ResolvedBase::Folder {
                index_id: *index_id,
            },
            ([], [group]) => {
                let group = revision(group)?;
                ResolvedBase::Group {
                    group_id: group.group_id,
                    revision: group.revision,
                }
            }
            (folders, groups) => {
                let mut folders = folders.to_vec();
                folders.sort();
                let mut groups = groups.iter().map(revision).collect::<Result<Vec<_>, _>>()?;
                groups.sort();
                ResolvedBase::Selection { folders, groups }
            }
        })
    }

    /// `folder:<name>`, `group:<name>` or `selection`.
    fn label(&self, listing: &CatalogListing) -> String {
        match (self.folders.as_slice(), self.groups.as_slice()) {
            ([id], []) => listing
                .indexes
                .iter()
                .find(|index| index.id == *id)
                .map_or_else(
                    || "selection".into(),
                    |index| format!("folder:{}", index.name),
                ),
            ([], [id]) => listing
                .projects
                .iter()
                .find(|project| project.id == *id)
                .map_or_else(
                    || "selection".into(),
                    |project| format!("group:{}", project.name),
                ),
            _ => "selection".into(),
        }
    }
}

/// One name as a base: an ID, `folder:<name>`, `group:<name>`, or a name that
/// only one folder or group has.
pub fn named_base(listing: &CatalogListing, name: &str) -> Resolved<BaseChoice> {
    let folder = |id| BaseChoice {
        folders: vec![id],
        groups: Vec::new(),
    };
    let group = |id| BaseChoice {
        folders: Vec::new(),
        groups: vec![id],
    };
    if let Some(name) = name.strip_prefix("folder:") {
        return agent_scope::index_by_name(listing, name)
            .map(folder)
            .map_err(|code| name_refusal(listing, name, code));
    }
    if let Some(name) = name.strip_prefix("group:") {
        return agent_scope::set_by_name(listing, name)
            .map(group)
            .map_err(|code| name_refusal(listing, name, code));
    }
    let unknown = airk_core::service_http::open_refusal::SCOPE_NAME_UNKNOWN;
    match (
        agent_scope::index_by_name(listing, name),
        agent_scope::set_by_name(listing, name),
    ) {
        (Ok(id), Err(code)) if code == unknown => Ok(folder(id)),
        (Err(code), Ok(id)) if code == unknown => Ok(group(id)),
        (Err(code), Err(other)) if code == unknown && other == unknown => {
            Err(EvidenceRefused::ScopeNameUnknown.into())
        }
        _ => Err(name_refusal(
            listing,
            name,
            airk_core::service_http::open_refusal::SCOPE_NAME_AMBIGUOUS,
        )),
    }
}

/// An ambiguous name names its candidates, at most 32, as `folder:` and
/// `group:` spellings the caller can send back.
fn name_refusal(listing: &CatalogListing, name: &str, code: &str) -> ResolveRefused {
    let code = EvidenceRefused::from_code(code).unwrap_or(EvidenceRefused::ScopeNameUnknown);
    if code != EvidenceRefused::ScopeNameAmbiguous {
        return code.into();
    }
    let folded = name.to_lowercase();
    let mut names: Vec<String> = listing
        .indexes
        .iter()
        .filter(|index| !index.tombstone && index.name.to_lowercase() == folded)
        .map(|index| format!("folder:{}", index.id))
        .chain(
            listing
                .projects
                .iter()
                .filter(|project| project.name.to_lowercase() == folded)
                .map(|project| format!("group:{}", project.id)),
        )
        .collect();
    names.sort();
    names.truncate(MAX_CANDIDATES);
    ResolveRefused {
        code,
        details: Some(ErrorDetails::Candidates { names }),
        target: false,
    }
}

/// A stored workspace default, which is used or refused, never replaced.
pub fn stored_base(
    listing: &CatalogListing,
    folders: &[IndexId],
    groups: &[QueryProjectId],
) -> Resolved<BaseChoice> {
    agent_scope::validate_defaults(listing, folders, groups).map_err(|code| {
        ResolveRefused::from(
            EvidenceRefused::from_code(code).unwrap_or(EvidenceRefused::ScopeNameUnknown),
        )
    })?;
    if folders.is_empty() && groups.is_empty() {
        return Err(EvidenceRefused::ScopeRequired.into());
    }
    Ok(BaseChoice {
        folders: folders.to_vec(),
        groups: groups.to_vec(),
    })
}

/// The only live folder with an enabled root that covers `path`.
pub fn covering_base(listing: &CatalogListing, path: &str) -> Resolved<BaseChoice> {
    let covering: BTreeSet<_> = listing
        .sources
        .iter()
        .filter(|source| {
            source.enabled && airk_core::agent_workspace::covers(&source.canonical_path, path)
        })
        .map(|source| source.index_id)
        .filter(|id| {
            listing
                .indexes
                .iter()
                .any(|index| index.id == *id && !index.tombstone)
        })
        .collect();
    match covering.into_iter().collect::<Vec<_>>().as_slice() {
        [id] => Ok(BaseChoice {
            folders: vec![*id],
            groups: Vec::new(),
        }),
        [] => Err(EvidenceRefused::ScopeRequired.into()),
        _ => Err(EvidenceRefused::ScopeNameAmbiguous.into()),
    }
}

/// One member of a resolved read.
#[derive(Clone, Debug)]
pub struct ResolvedRead {
    pub index: IndexDefinition,
    /// The enabled roots, the primary first.
    pub roots: Vec<TreeRoot>,
    /// The authorized base of this member: its granted arms, less the saved
    /// exclusions of every selected group and, for an agent, the shared
    /// denials. The worker session holds exactly this authority, so every
    /// requested location is proved against it before the request's own
    /// exclusions apply.
    pub base: MemberSelection,
    /// What this read selects: the requested inclusions intersected with the
    /// base arms, less the base's and the request's exclusions. The worker
    /// compiles it against the publication it reads and admits nothing else.
    pub member: MemberSelection,
    /// The requested inclusions in this member, which must hold a published
    /// path in the base.
    pub included: Vec<Location>,
    /// The requested exclusions in this member, which must hold one too.
    pub excluded: Vec<Location>,
    /// The requested repository arms, which must be settled repositories.
    pub repositories: Vec<Location>,
    /// The display selection of this member.
    pub shown: LocationSet,
    pub effective: EffectiveMember,
}

impl ResolvedRead {
    /// Every enabled root, read whole, with no exclusion of any kind.
    pub fn whole_folder(&self) -> bool {
        let roots: Vec<_> = self.roots.iter().map(|root| root.source_root_id).collect();
        self.member.whole_folder(&roots)
    }
}

/// A selection resolved against one listing.
#[derive(Clone, Debug)]
pub struct Resolution {
    pub label: String,
    pub scope: EffectiveScope,
    pub members: Vec<ResolvedRead>,
    /// The agent's answer may use only part of the requested area.
    pub restricted: bool,
    /// The one position that a [`Target`] names, in one of `members`.
    pub target: Option<Location>,
    /// Folders whose typed locations could not be proved because no worker
    /// answered. The operation returns nothing from them, so its status says
    /// they are unavailable.
    pub unproved: Vec<IndexId>,
}

impl Resolution {
    /// The display selection of the whole read.
    pub fn shown(&self) -> LocationSet {
        let mut include: Vec<LocationArm> = Vec::new();
        let mut exclude: Vec<Location> = Vec::new();
        for member in &self.members {
            include.extend(member.shown.include.iter().cloned());
            exclude.extend(member.shown.exclude.iter().cloned());
        }
        include.sort();
        include.dedup();
        exclude.sort();
        exclude.dedup();
        LocationSet { include, exclude }
    }

    /// Whether a finished refresh covers this read: every member is read
    /// whole, and the list names exactly these members, each once.
    pub fn refreshed_by(&self, refresh: &[FolderRefresh]) -> bool {
        self.members.iter().all(ResolvedRead::whole_folder)
            && self.members.len() == refresh.len()
            && (self.members.iter())
                .all(|member| (refresh.iter()).any(|folder| folder.index_id == member.index.id))
    }

    pub fn member(&self, index_id: IndexId) -> Option<&ResolvedRead> {
        self.members
            .iter()
            .find(|member| member.index.id == index_id)
    }

    /// The member and position that the read's [`Target`] names.
    pub fn target(&self) -> Option<(&ResolvedRead, &Location)> {
        let at = self.target.as_ref()?;
        Some((self.member(at.index_id)?, at))
    }
}

/// The base arms of one folder before any narrowing.
struct BaseMember<'a> {
    index: &'a IndexDefinition,
    roots: Vec<TreeRoot>,
    arms: Vec<ReadArm>,
    /// Saved exclusions of every selected group. They end the whole union.
    exclude: Vec<Location>,
    /// The shared denials of an agent's read.
    withheld: Vec<Location>,
}

impl BaseMember<'_> {
    fn selection(&self) -> MemberSelection {
        MemberSelection {
            index_id: self.index.id,
            arms: self.arms.clone(),
            exclude: self.exclude.clone(),
            withheld: self.withheld.clone(),
        }
    }
}

fn roots(listing: &CatalogListing, index: IndexId) -> Vec<TreeRoot> {
    let mut roots: Vec<TreeRoot> = listing
        .sources
        .iter()
        .filter(|source| source.enabled && source.index_id == index)
        .map(|source| TreeRoot {
            source_root_id: source.id,
            aliases: source.aliases.clone(),
        })
        .collect();
    roots.sort_by(|one, two| {
        (one.aliases.first(), one.source_root_id).cmp(&(two.aliases.first(), two.source_root_id))
    });
    roots
}

/// Whether the reader may see this place. The owner sees every place.
fn permitted(availability: Option<&AvailabilitySnapshot>, at: &Location) -> bool {
    availability.is_none_or(|snapshot| snapshot.permits(at))
}

/// The rules of a group inside what this read holds and its audience may
/// reach. A rule outside, in review or not, is left out; for an agent it makes
/// the answer `restricted` when only the shared policy put it outside.
fn group_set(
    project: &airk_core::index_catalog::QueryProject,
    rows: &[airk_core::group_rules::GroupMember],
    held: &dyn Fn(IndexId) -> bool,
    availability: Option<&AvailabilitySnapshot>,
    restricted: &mut bool,
) -> Resolved<LocationSet> {
    let permits = |at: &Location| permitted(availability, at);
    *restricted |= rows
        .iter()
        .flat_map(|row| &row.rules)
        .any(|rule| held(rule.at.index_id) && !permits(&rule.at));
    project
        .location_set_within(rows, |rule| held(rule.at.index_id) && permits(&rule.at))
        .map_err(
            |error| match error.downcast::<airk_core::group_rules::GroupReviewRequired>() {
                // The reader strips the rules before an agent sees them.
                Ok(required) => ResolveRefused {
                    code: EvidenceRefused::GroupReviewRequired,
                    details: Some(ErrorDetails::Rules {
                        rules: required.rules,
                    }),
                    target: false,
                },
                Err(_) => EvidenceRefused::ScopedReadUnavailable.into(),
            },
        )
}

fn base_members<'a>(
    listing: &'a CatalogListing,
    base: &BaseChoice,
    held: &dyn Fn(IndexId) -> bool,
    availability: Option<&AvailabilitySnapshot>,
    restricted: &mut bool,
) -> Resolved<BTreeMap<IndexId, BaseMember<'a>>> {
    let mut members: BTreeMap<IndexId, BaseMember<'a>> = BTreeMap::new();
    let mut add = |index_id: IndexId, arms: Vec<ReadArm>| -> Resolved<()> {
        let index = listing
            .indexes
            .iter()
            .find(|index| index.id == index_id && !index.tombstone)
            .ok_or(EvidenceRefused::ScopeNameUnknown)?;
        let roots = roots(listing, index_id);
        // A disabled root grants nothing.
        let enabled: BTreeSet<_> = roots.iter().map(|root| root.source_root_id).collect();
        let arms: Vec<ReadArm> = arms
            .into_iter()
            .filter(|arm| enabled.contains(&arm.include.at.source_root_id))
            .collect();
        if arms.is_empty() {
            return Ok(());
        }
        let member = members.entry(index_id).or_insert_with(|| BaseMember {
            index,
            roots,
            arms: Vec::new(),
            exclude: Vec::new(),
            withheld: Vec::new(),
        });
        member.arms.extend(arms);
        member.arms.sort();
        member.arms.dedup();
        Ok(())
    };
    for index_id in base.folders.iter().filter(|index_id| held(**index_id)) {
        let whole = MemberSelection::whole(
            *index_id,
            roots(listing, *index_id)
                .iter()
                .map(|root| root.source_root_id),
        );
        add(*index_id, whole.arms)?;
    }
    let mut saved: BTreeSet<Location> = BTreeSet::new();
    for group in &base.groups {
        let project = listing
            .projects
            .iter()
            .find(|project| project.id == *group)
            .ok_or(EvidenceRefused::ScopeNameUnknown)?;
        let rows: Vec<_> = listing
            .memberships
            .iter()
            .filter(|member| member.project_id == *group)
            .cloned()
            .collect();
        let set = group_set(project, &rows, held, availability, restricted)?;
        let indexes: BTreeSet<IndexId> = set.include.iter().map(|arm| arm.at.index_id).collect();
        for index_id in indexes {
            add(index_id, ReadArm::of_set(&set, index_id))?;
        }
        saved.extend(set.exclude);
    }
    // Every selected group's exclusions end the whole union, whichever group
    // or folder granted the member they lie in.
    for at in saved {
        if let Some(member) = members.get_mut(&at.index_id) {
            member.exclude.push(at);
        }
    }
    Ok(members)
}

/// The folders an in-process adapter narrows its base to.
#[derive(Clone, Copy, Debug, Default)]
pub struct Within<'a> {
    /// The folders the adapter's grant names. They bound the read and are
    /// never the caller's to widen.
    pub held: Option<&'a [IndexId]>,
    /// The folders the caller named (`index_ids`). Each must belong to the
    /// base, as a direct folder or a member of one of its groups, and lie
    /// inside `held`; otherwise the call is `invalid_arguments`.
    pub requested: Option<&'a [IndexId]>,
}

/// What the operation addresses inside the selection.
#[derive(Clone, Copy, Debug, Default)]
pub enum Target<'a> {
    /// The whole selection: every member is read.
    #[default]
    Selection,
    /// One published file, for Read. `folder` names a member of this read,
    /// never another folder of the catalog.
    File {
        folder: Option<&'a str>,
        path: &'a str,
    },
    /// A directory inside what the read selects, or above part of it, for a
    /// tree that starts below it.
    Directory {
        folder: Option<&'a str>,
        path: &'a str,
    },
    /// The file that a reference names, by its own position. Nothing is asked
    /// about it here: a position outside the selection refuses, and it does not
    /// matter whether something was ever published there. `everywhere` reads
    /// every member all the same.
    Place { at: &'a Location, everywhere: bool },
    /// A file or a directory inside the selection that the answer centers on.
    /// Every member is read all the same.
    Center {
        folder: Option<&'a str>,
        path: &'a str,
    },
}

impl Target<'_> {
    /// Whether the operation reads every member of the selection, and not
    /// only the one that holds the target.
    const fn reads_all(&self) -> bool {
        matches!(
            self,
            Self::Selection
                | Self::Center { .. }
                | Self::Place {
                    everywhere: true,
                    ..
                }
        )
    }
}

/// One selection to resolve. `availability` is required exactly for an agent.
///
/// `within` narrows the base before availability and before anything the
/// caller typed is resolved, so no selector reaches a folder outside it, and
/// its refusals are decided from the base alone, never from what availability
/// withholds.
#[derive(Clone, Copy, Debug)]
pub struct ReadSelection<'a> {
    pub listing: &'a CatalogListing,
    pub base: &'a BaseChoice,
    pub within: Within<'a>,
    pub audience: ReadAudience,
    pub availability: Option<&'a AvailabilitySnapshot>,
    pub request: &'a LocationRequest,
    pub target: Target<'a>,
}

/// One round of a resolution.
#[derive(Clone, Debug)]
pub enum Step {
    Done(Box<Resolution>),
    /// What the publications must answer first. `folders` is every folder of
    /// the base, for the custody that the proofs are read under. Each proof
    /// names another folder.
    Prove {
        folders: Vec<IndexId>,
        proofs: Vec<MemberProof>,
        target: FileFolders,
    },
}

/// The folders that can hold the file of a [`Target::File`]. Empty for any
/// other target.
#[derive(Clone, Debug, Default)]
pub struct FileFolders {
    /// The folder that the request names, whether it holds the path or not.
    named: Option<IndexId>,
    places: Vec<(Location, bool)>,
}

impl FileFolders {
    /// The one folder that the read is about: the one that the request names,
    /// or the only one that can still hold the path after these answers.
    pub fn only(&self, proofs: &Proofs) -> Option<IndexId> {
        let mut places = self.places.clone();
        proofs.narrow(true, &mut places);
        match &places[..] {
            _ if self.named.is_some() => self.named,
            [(at, _)] => Some(at.index_id),
            _ => None,
        }
    }
}

/// The question one folder's worker answers. It is ready to send: open the
/// folder's session with `base` and `scope`, then send `member`.
#[derive(Clone, Debug)]
pub struct MemberProof {
    /// The authorized base of the folder, which its session holds.
    pub base: MemberSelection,
    /// `airk/read-scope/1` of the read's whole base, before its locations.
    pub scope: Sha256Digest,
    pub member: EvidenceMember,
    /// The question is about the operation's target, inside what the read
    /// selects, and also proves the folder's typed locations.
    target: bool,
}

/// A place whose publication was asked: in the base, or as the target.
type Place = (bool, Location);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Published {
    Yes,
    No,
    /// The folder could not answer, which is not evidence of absence.
    Unknown,
}

/// The answers of one resolution so far.
#[derive(Clone, Debug, Default)]
pub struct Proofs {
    /// Each folder that answered, and the publication it answered from, or
    /// nothing when it has none yet.
    answered: BTreeMap<IndexId, Option<RevisionToken>>,
    unavailable: BTreeSet<IndexId>,
    places: BTreeMap<Place, Published>,
    /// The folders whose typed locations are proved.
    checked: BTreeSet<IndexId>,
}

impl Proofs {
    /// Record a worker's answer, or `None` when the folder could not answer.
    /// A typed location that is not published refuses here, with the code
    /// that the same location has in a folder that is read. The publication
    /// it was decided against is in [`Proofs::publications`] by then.
    pub fn record(
        &mut self,
        proof: &MemberProof,
        reply: Option<EvidenceMemberReply>,
    ) -> Resolved<()> {
        let index_id = proof.member.index_id;
        let MemberOperation::Locate { at, .. } = &proof.member.operation else {
            return Err(EvidenceRefused::ScopedReadUnavailable.into());
        };
        let answers = match reply {
            Some(EvidenceMemberReply::Page(page)) => {
                self.answer(index_id, Some(page.revision))?;
                match page.output {
                    MemberOutput::Located(located) if located.len() == at.len() => located
                        .into_iter()
                        .map(|held| if held { Published::Yes } else { Published::No })
                        .collect(),
                    _ => return Err(EvidenceRefused::ScopedReadUnavailable.into()),
                }
            }
            Some(EvidenceMemberReply::Refused {
                code, evaluated, ..
            }) => {
                self.answer(index_id, Some(evaluated))?;
                return Err(code.into());
            }
            Some(EvidenceMemberReply::DocumentRefused { .. }) => {
                return Err(EvidenceRefused::ScopedReadUnavailable.into());
            }
            Some(EvidenceMemberReply::Unpublished) => {
                self.answer(index_id, None)?;
                // Nothing is published there, so no typed place is; whether
                // a typed location was ever valid stays unproved.
                self.unavailable.insert(index_id);
                vec![Published::No; at.len()]
            }
            None => {
                self.unavailable.insert(index_id);
                vec![Published::Unknown; at.len()]
            }
        };
        for (at, answer) in at.iter().zip(answers) {
            self.places.insert((proof.target, at.clone()), answer);
        }
        if proof.target || at.is_empty() {
            self.checked.insert(index_id);
        }
        Ok(())
    }

    /// Keep the typed places that these answers leave possible. A folder that
    /// was not asked or could not answer still counts.
    fn narrow(&self, target: bool, places: &mut Vec<(Location, bool)>) {
        let answer = |at: &Location| self.places.get(&(target, at.clone()));
        places.retain(|(at, _)| answer(at) != Some(&Published::No));
        if places
            .iter()
            .any(|(at, aliased)| *aliased && answer(at) == Some(&Published::Yes))
        {
            places.retain(|(_, aliased)| *aliased);
        }
    }

    /// Two answers of one folder must come from one publication.
    fn answer(&mut self, index_id: IndexId, revision: Option<RevisionToken>) -> Resolved<()> {
        let known = *self.answered.entry(index_id).or_insert(revision);
        if known != revision {
            return Err(EvidenceRefused::ScopedReadUnavailable.into());
        }
        Ok(())
    }

    /// Every publication that a proof was read from, in folder order.
    pub fn publications(&self) -> Vec<MemberPublication> {
        self.answered
            .iter()
            .map(|(index_id, revision)| MemberPublication {
                index_id: *index_id,
                revision: *revision,
            })
            .collect()
    }
}

/// The places still to ask, by folder.
type Asked = BTreeMap<IndexId, BTreeSet<Location>>;

impl<'a> ReadSelection<'a> {
    /// Whether the caller's grant and the folders that it named hold this one.
    fn holds(&self, index_id: IndexId) -> bool {
        [self.within.held, self.within.requested]
            .iter()
            .flatten()
            .all(|folders| folders.contains(&index_id))
    }

    /// The group rules whose places this read uses and nobody has found wanting
    /// yet, each with its group. The caller looks at those places before it asks
    /// for a step. A rule counts exactly if the reader may see it: inside the
    /// grant, the folders that the caller named and, for an agent, the shared
    /// limit. A saved exclusion counts like an inclusion, because it shapes what
    /// is read. A rule that the typed locations or the target leave out does not
    /// count, so a folder that nobody asked for is never opened.
    pub fn rules_in_use(&self) -> Vec<(QueryProjectId, &'a GroupRule)> {
        let listing = self.listing;
        listing
            .memberships
            .iter()
            .filter(|member| self.base.groups.contains(&member.project_id))
            .flat_map(|member| member.rules.iter().map(|rule| (member.project_id, rule)))
            .filter(|(_, rule)| {
                rule.review.is_none()
                    && self.holds(rule.at.index_id)
                    && permitted(self.availability, &rule.at)
                    && self.asks_for(&rule.at)
            })
            .collect()
    }

    /// Whether the typed locations and the target can reach a place. A path that
    /// names no folder can lie in any of them.
    fn asks_for(&self, at: &Location) -> bool {
        let roots = roots(self.listing, at.index_id);
        let index = (self.listing.indexes.iter()).find(|index| index.id == at.index_id);
        let typed = |folder: Option<&str>, path: &str| -> Option<Location> {
            if !folder.is_none_or(|name| index.is_some_and(|index| is_named(index, name))) {
                return None;
            }
            let (root, path) = split(&roots, path)?;
            Some(Location {
                index_id: at.index_id,
                source_root_id: root.source_root_id,
                path: path.into(),
            })
        };
        let near = |folder: Option<&str>, path: &str| {
            typed(folder, path).is_some_and(|typed| contains(&typed, at) || contains(at, &typed))
        };
        let included = self.request.include.as_ref().is_none_or(|rows| {
            rows.iter()
                .any(|row| near(row.at.folder.as_deref(), &row.at.path))
        });
        // An exclusion without a folder may be about another one.
        let excluded = self.request.exclude.iter().any(|row| {
            row.folder.is_some()
                && typed(row.folder.as_deref(), &row.path).is_some_and(|gone| contains(&gone, at))
        });
        let targeted = match self.target {
            target if target.reads_all() => true,
            Target::File { folder, path } | Target::Directory { folder, path } => {
                near(folder, path)
            }
            Target::Place { at: place, .. } => contains(place, at) || contains(at, place),
            Target::Selection | Target::Center { .. } => true,
        };
        included && !excluded && targeted
    }

    /// Resolve as far as `proofs` allows.
    pub fn step(&self, proofs: &Proofs) -> Resolved<Step> {
        let Self {
            listing,
            base,
            within,
            audience,
            availability,
            request,
            target,
        } = *self;
        let agent = audience == ReadAudience::Agent;
        if agent != availability.is_some() {
            return Err(EvidenceRefused::ScopedReadUnavailable.into());
        }
        let nothing = || -> ResolveRefused {
            if agent {
                EvidenceRefused::ScopedReadUnavailable
            } else {
                EvidenceRefused::SelectionEmpty
            }
            .into()
        };
        // Step 1: the base and its folders.
        let resolved = base.resolved(listing)?;
        if let Some(requested) = within.requested {
            let belongs = |index_id: &IndexId| {
                (base.folders.contains(index_id)
                    || listing.memberships.iter().any(|member| {
                        member.index_id == *index_id && base.groups.contains(&member.project_id)
                    }))
                    && within.held.is_none_or(|held| held.contains(index_id))
            };
            if requested.is_empty() || !requested.iter().all(belongs) {
                return Err(EvidenceRefused::InvalidArguments.into());
            }
        }
        let held = |index_id: IndexId| self.holds(index_id);
        let mut restricted = false;
        let mut members = base_members(listing, base, &held, availability, &mut restricted)?;
        // Step 3: an agent never sees what the shared policy withholds. Every
        // later lookup and error sees only the effective base.
        if let Some(snapshot) = availability {
            members.retain(|index_id, member| match snapshot.folder(*index_id) {
                None => {
                    restricted = true;
                    false
                }
                Some(denials) => {
                    let mut withheld: Vec<Location> =
                        denials.iter().map(|row| row.at.clone()).collect();
                    withheld.sort();
                    withheld.dedup();
                    member.arms.retain(|arm| {
                        let at = &arm.include.at;
                        let covered = withheld.iter().any(|gone| withholds(gone, at));
                        restricted |= covered || withheld.iter().any(|gone| withholds(at, gone));
                        !covered
                    });
                    member.withheld = withheld;
                    !member.arms.is_empty()
                }
            });
        }
        // Saved exclusions end the whole union: an arm wholly inside one reaches
        // nothing.
        members.retain(|_, member| {
            let exclude = member.exclude.clone();
            member
                .arms
                .retain(|arm| !exclude.iter().any(|gone| contains(gone, &arm.include.at)));
            !member.arms.is_empty()
        });
        if members.is_empty() {
            return Err(nothing());
        }
        let bases: BTreeMap<IndexId, MemberSelection> = members
            .iter()
            .map(|(index_id, member)| (*index_id, member.selection()))
            .collect();
        let folders: Vec<IndexId> = members.keys().copied().collect();
        let session = Session {
            audience,
            scope: EffectiveScope {
                audience,
                base: resolved.clone(),
                availability_revision: availability.map(|snapshot| snapshot.revision),
                members: members
                    .values()
                    .map(|member| effective(member.index, member.selection().include(), Vec::new()))
                    .collect(),
            }
            .canonical()
            .and_then(|scope| scope.digest())
            .map_err(|_| EvidenceRefused::ScopedReadUnavailable)?,
            bases: &bases,
            roots: members
                .iter()
                .map(|(index_id, member)| (*index_id, member.roots.clone()))
                .collect(),
        };
        // Step 4: what the caller typed, inside the effective base. Each
        // supplied row must reach that base, or it is refused.
        let places: Vec<Candidate<'_>> = members
            .values()
            .map(|member| Candidate {
                index: member.index,
                roots: &member.roots,
                selection: &bases[&member.index.id],
            })
            .collect();
        let mut asked = Asked::new();
        let mut requested: BTreeMap<IndexId, Vec<LocationArm>> = BTreeMap::new();
        for row in request.include.iter().flatten() {
            if let Some(at) = locate(&places, &row.at, false, reaches, proofs, &mut asked)? {
                requested
                    .entry(at.index_id)
                    .or_default()
                    .push(LocationArm { mode: row.mode, at });
            }
        }
        let mut excluded: BTreeMap<IndexId, Vec<Location>> = BTreeMap::new();
        for selector in &request.exclude {
            if let Some(at) = locate(&places, selector, false, reaches, proofs, &mut asked)? {
                excluded.entry(at.index_id).or_default().push(at);
            }
        }
        if !asked.is_empty() {
            return Ok(Step::Prove {
                folders,
                proofs: asked
                    .into_iter()
                    .map(|(index_id, at)| {
                        session.proof(index_id, bases[&index_id].clone(), Typed::default(), at)
                    })
                    .collect(),
                target: file_folders(&places, target),
            });
        }
        // Every folder's own typed locations, which some worker must prove.
        let typed: BTreeMap<IndexId, Typed> = requested
            .keys()
            .chain(excluded.keys())
            .map(|index_id| {
                let rows = requested.get(index_id).map_or(&[][..], Vec::as_slice);
                (
                    *index_id,
                    Typed {
                        included: ordered(rows.iter().map(|row| row.at.clone())),
                        excluded: ordered(excluded.get(index_id).into_iter().flatten().cloned()),
                        repositories: ordered(
                            rows.iter()
                                .filter(|row| row.mode == LocationMode::Repository)
                                .map(|row| row.at.clone()),
                        ),
                    },
                )
            })
            .collect();
        // Steps 5 and 6.
        let mut reads = Vec::new();
        let mut total = 0usize;
        for (index_id, base_member) in members {
            let base_selection = bases[&index_id].clone();
            let asked = requested.get(&index_id).cloned().unwrap_or_default();
            let arms: Vec<ReadArm> = match &request.include {
                None => base_member.arms.clone(),
                Some(_) => {
                    let mut arms = Vec::new();
                    for row in &asked {
                        let wanted = EffectiveArm {
                            repository: (row.mode == LocationMode::Repository)
                                .then(|| row.at.clone()),
                            at: row.at.clone(),
                        };
                        let before = arms.len();
                        for arm in &base_member.arms {
                            if let Some(include) = arm.include.intersect(&wanted) {
                                arms.push(ReadArm { include });
                            }
                        }
                        // A supplied inclusion that intersects no base arm is
                        // outside the effective base.
                        if arms.len() == before {
                            return Err(EvidenceRefused::LocationNotFound.into());
                        }
                    }
                    arms
                }
            };
            if arms.is_empty() {
                continue;
            }
            let Typed {
                included,
                excluded: asked_exclude,
                repositories,
            } = typed.get(&index_id).cloned().unwrap_or_default();
            let mut exclude = base_selection.exclude.clone();
            exclude.extend(asked_exclude.iter().cloned());
            exclude.sort();
            exclude.dedup();
            let mut arms: Vec<ReadArm> = arms
                .into_iter()
                .filter(|arm| !exclude.iter().any(|gone| contains(gone, &arm.include.at)))
                .collect();
            arms.sort();
            arms.dedup();
            if arms.is_empty() {
                continue;
            }
            let member = MemberSelection {
                index_id,
                arms,
                exclude,
                withheld: base_selection.withheld.clone(),
            };
            member
                .validate()
                .map_err(|_| EvidenceRefused::SelectionTooLarge)?;
            // Step 7.
            total += member.arms.len() + member.exclude.len();
            if total > MAX_SET_LOCATIONS {
                return Err(EvidenceRefused::SelectionTooLarge.into());
            }
            let shown = LocationSet {
                include: match &request.include {
                    None => base_member
                        .arms
                        .iter()
                        .map(|arm| LocationArm {
                            mode: if arm.include.repository.is_some() {
                                LocationMode::Repository
                            } else {
                                LocationMode::Subtree
                            },
                            at: arm.include.at.clone(),
                        })
                        .collect(),
                    Some(_) => {
                        let mut shown = asked.clone();
                        shown.sort();
                        shown.dedup();
                        shown
                    }
                },
                exclude: {
                    // The owner sees the group's exclusions; an agent sees only
                    // what it typed.
                    let mut shown = asked_exclude.clone();
                    if !agent {
                        shown.extend(base_member.exclude.iter().cloned());
                    }
                    shown.sort();
                    shown.dedup();
                    shown
                },
            };
            let effective = effective(base_member.index, member.include(), asked_exclude.clone());
            reads.push(ResolvedRead {
                index: base_member.index.clone(),
                roots: base_member.roots,
                base: base_selection,
                member,
                included,
                excluded: asked_exclude,
                repositories,
                shown,
                effective,
            });
        }
        // What the operation addresses inside the selection.
        let mut asked = Asked::new();
        let places: Vec<Candidate<'_>> = reads
            .iter()
            .map(|read| Candidate {
                index: &read.index,
                roots: &read.roots,
                selection: &read.member,
            })
            .collect();
        let named = match target {
            Target::Selection => None,
            _ if reads.is_empty() => None,
            Target::File { folder, path } | Target::Center { folder, path } => {
                let selector = selector(folder, path);
                locate(&places, &selector, true, covers, proofs, &mut asked)
                    .map_err(ResolveRefused::of_target)?
            }
            Target::Place { at, .. } => Some(
                places
                    .iter()
                    .any(|member| {
                        member.index.id == at.index_id
                            && member
                                .roots
                                .iter()
                                .any(|root| root.source_root_id == at.source_root_id)
                            // A path that the folder spells as a place of
                            // another root names nothing in this one.
                            && indexed_spelling(member.roots, at).is_some()
                            && covers(*member, at)
                    })
                    .then(|| at.clone())
                    .ok_or_else(|| {
                        ResolveRefused::from(EvidenceRefused::ReferenceNotFound).of_target()
                    })?,
            ),
            Target::Directory { folder, path } => {
                let selector = selector(folder, path);
                locate(&places, &selector, true, reaches, proofs, &mut asked)
                    .map_err(ResolveRefused::of_target)?
            }
        };
        // A typed location of a folder that the operation does not read still
        // has to be published there. The folder proves it with an answer of
        // its own, in the same call as a target question.
        let mut unproved = Vec::new();
        for (index_id, typed) in &typed {
            let read = if target.reads_all() {
                reads.iter().any(|read| read.index.id == *index_id)
            } else {
                named.as_ref().is_some_and(|at| at.index_id == *index_id)
            };
            if read || typed.is_empty() {
                continue;
            }
            if !proofs.checked.contains(index_id) {
                asked.entry(*index_id).or_default();
            } else if proofs.unavailable.contains(index_id) {
                unproved.push(*index_id);
            }
        }
        if !asked.is_empty() {
            return Ok(Step::Prove {
                folders,
                proofs: asked
                    .into_iter()
                    .map(|(index_id, at)| {
                        let selection = reads
                            .iter()
                            .find(|read| read.index.id == index_id)
                            .map_or_else(|| bases[&index_id].clone(), |read| read.member.clone());
                        let typed = typed.get(&index_id).cloned().unwrap_or_default();
                        MemberProof {
                            target: true,
                            ..session.proof(index_id, selection, typed, at)
                        }
                        .files(matches!(target, Target::File { .. }))
                    })
                    .collect(),
                target: file_folders(&places, target),
            });
        }
        if reads.is_empty() {
            return Err(nothing());
        }
        let scope = EffectiveScope {
            audience,
            base: resolved,
            availability_revision: availability.map(|snapshot| snapshot.revision),
            members: reads.iter().map(|read| read.effective.clone()).collect(),
        }
        .canonical()
        .map_err(|_| EvidenceRefused::ScopedReadUnavailable)?;
        Ok(Step::Done(Box::new(Resolution {
            label: base.label(listing),
            scope,
            members: reads,
            restricted,
            target: named,
            unproved,
        })))
    }
}

/// The typed locations of one folder, each list sorted and unique.
#[derive(Clone, Debug, Default)]
struct Typed {
    included: Vec<Location>,
    excluded: Vec<Location>,
    repositories: Vec<Location>,
}

impl Typed {
    fn is_empty(&self) -> bool {
        self.included.is_empty() && self.excluded.is_empty()
    }
}

fn ordered(rows: impl Iterator<Item = Location>) -> Vec<Location> {
    rows.collect::<BTreeSet<_>>().into_iter().collect()
}

fn effective(
    index: &IndexDefinition,
    include: Vec<EffectiveArm>,
    exclude: Vec<Location>,
) -> EffectiveMember {
    EffectiveMember {
        index_id: index.id,
        source_revision: index.source_revision,
        policy_epoch: index.policy.as_ref().map_or(0, |policy| policy.epoch.get()),
        policy_digest: index.policy.as_ref().map(|policy| policy.digest),
        include,
        exclude,
    }
}

/// What the sessions that answer proofs hold.
struct Session<'a> {
    audience: ReadAudience,
    scope: Sha256Digest,
    bases: &'a BTreeMap<IndexId, MemberSelection>,
    roots: BTreeMap<IndexId, Vec<TreeRoot>>,
}

impl Session<'_> {
    fn proof(
        &self,
        index_id: IndexId,
        selection: MemberSelection,
        typed: Typed,
        at: BTreeSet<Location>,
    ) -> MemberProof {
        MemberProof {
            base: self.bases[&index_id].clone(),
            scope: self.scope,
            member: EvidenceMember {
                audience: self.audience,
                index_id,
                roots: self.roots[&index_id].clone(),
                selection,
                included: typed.included,
                excluded: typed.excluded,
                repositories: typed.repositories,
                refresh: None,
                operation: MemberOperation::Locate {
                    at: at.into_iter().collect(),
                    files: false,
                },
            },
            target: false,
        }
    }
}

impl MemberProof {
    fn files(mut self, exact: bool) -> Self {
        if let MemberOperation::Locate { files, .. } = &mut self.member.operation {
            *files = exact;
        }
        self
    }
}

/// One member that may hold a typed place.
#[derive(Clone, Copy)]
struct Candidate<'a> {
    index: &'a IndexDefinition,
    roots: &'a [TreeRoot],
    selection: &'a MemberSelection,
}

/// Inside the selection, or a directory above part of it.
fn reaches(member: Candidate<'_>, at: &Location) -> bool {
    member.selection.reaches(at)
}

fn covers(member: Candidate<'_>, at: &Location) -> bool {
    member.selection.covers(at)
}

fn selector(folder: Option<&str>, path: &str) -> LocationSelector {
    LocationSelector {
        folder: folder.map(Into::into),
        path: path.into(),
    }
}

/// Whether a folder qualifier names this folder: by its name or its ID, or by
/// either after `folder:`.
fn is_named(index: &IndexDefinition, qualifier: &str) -> bool {
    let name = qualifier.strip_prefix("folder:").unwrap_or(qualifier);
    index.id.to_string() == name || index.name.to_lowercase() == name.to_lowercase()
}

/// The members a folder qualifier names, among `members` only. A qualifier
/// is a member's name, its ID, or either after `folder:`. No qualifier keeps
/// every member.
fn qualified<'m>(members: &[Candidate<'m>], folder: Option<&str>) -> Resolved<Vec<Candidate<'m>>> {
    let Some(name) = folder else {
        return Ok(members.to_vec());
    };
    let found: Vec<Candidate<'m>> = members
        .iter()
        .copied()
        .filter(|member| is_named(member.index, name))
        .collect();
    match found.len() {
        0 => Err(EvidenceRefused::ScopeNameUnknown.into()),
        1 => Ok(found),
        _ => Err(EvidenceRefused::ScopeNameAmbiguous.into()),
    }
}

/// A typed path as a position in one member's own roots, and whether one of
/// that member's aliases names it there.
fn spelled(member: Candidate<'_>, path: &str) -> Option<(Location, bool)> {
    let (root, relative) = split(member.roots, path)?;
    let at = Location {
        index_id: member.index.id,
        source_root_id: root.source_root_id,
        path: relative.into(),
    };
    Some((at, !root.aliases.is_empty()))
}

/// Where `path` lies in each member whose selection `holds` it by position.
fn placed(
    members: &[Candidate<'_>],
    path: &str,
    holds: fn(Candidate<'_>, &Location) -> bool,
) -> Vec<(Location, bool)> {
    members
        .iter()
        .filter_map(|member| spelled(*member, path).filter(|(at, _)| holds(*member, at)))
        .collect()
}

fn file_folders(members: &[Candidate<'_>], target: Target<'_>) -> FileFolders {
    let Target::File { folder, path } = target else {
        return FileFolders::default();
    };
    // A name that is no member is refused elsewhere, and nothing is about it.
    let Ok(members) = qualified(members, folder) else {
        return FileFolders::default();
    };
    FileFolders {
        named: folder.and(members.first()).map(|member| member.index.id),
        places: placed(&members, path, covers),
    }
}

/// One typed place among `members`, or nothing while a publication still has
/// to say which of them holds it.
///
/// A member counts only when the place `holds` by position in its selection.
/// One such member is the answer; its own worker proves the place. Among
/// several, only those that publish the place count, inside their repository
/// stops and permanent policy, and exactly one must remain. A member that
/// could not answer still counts, because its silence proves nothing. A
/// hidden place and an absent one refuse alike.
///
/// An alias reserves its spelling: a place that one names wins over the
/// ordinary directories that other folders have at the same path. It does so
/// only once its own publication proves it inside the selection, so an alias
/// whose place the caller may not read hides nothing and is never told.
fn locate(
    members: &[Candidate<'_>],
    selector: &LocationSelector,
    target: bool,
    holds: fn(Candidate<'_>, &Location) -> bool,
    proofs: &Proofs,
    asked: &mut Asked,
) -> Resolved<Option<Location>> {
    let candidates = qualified(members, selector.folder.as_deref())?;
    let mut found = placed(&candidates, &selector.path, holds);
    if found.len() > 1 {
        let mut pending = false;
        for (at, _) in &found {
            if !proofs.places.contains_key(&(target, at.clone())) {
                asked.entry(at.index_id).or_default().insert(at.clone());
                pending = true;
            }
        }
        if pending {
            return Ok(None);
        }
        proofs.narrow(target, &mut found);
    }
    match found.len() {
        0 => Err(EvidenceRefused::LocationNotFound.into()),
        1 => Ok(found.pop().map(|(at, _)| at)),
        _ => {
            let mut names: Vec<String> = found
                .iter()
                .map(|(at, _)| format!("folder:{}", at.index_id))
                .collect();
            names.sort();
            names.dedup();
            names.truncate(MAX_CANDIDATES);
            Err(ResolveRefused {
                code: EvidenceRefused::LocationFolderRequired,
                details: Some(ErrorDetails::Candidates { names }),
                target: false,
            })
        }
    }
}
#[cfg(test)]
mod tests;
