// SPDX-License-Identifier: Apache-2.0
//! The folder tree that a selection applies to, one page at a time.
//!
//! The service resolves the base and the caller's spelling with the shared
//! resolver. The index worker of each selected folder then builds that
//! folder's part from the published files of one pinned publication, and
//! [`TreeRead`] joins the parts into one page. Nothing here opens a source
//! directory.
use crate::{
    evidence_report::{CoverageGap, MAX_COVERAGE_GAPS, ReadStatus},
    group_rules::{contains, path_contains},
    identity::{RevisionToken, Sha256Digest},
    index_catalog::{IndexId, MAX_SOURCE_ROOTS, SourceRootId, unique_bounded},
    location_selection::{Location, LocationRequest, LocationSelector},
    read_attempt::ReadAttemptBudget,
    read_continuation::{self, ContinuationRefused, ReadLimits},
    read_scope::{EffectiveArm, EvidenceBase},
    repository_boundaries::SourceBoundaries,
    result_page::ResultTotal,
};
use anyhow::{Result, ensure};
use serde::{Deserialize, Deserializer, Serialize, de::Error as _};
use std::{
    collections::{BTreeMap, BTreeSet},
    fmt,
};

mod assembly;
pub use assembly::{TreeAnswer, TreeCursor, TreeRead, TreeShare};

/// The version name that a tree page binds in its token.
pub const TREE_VERSION: &str = "airk.location-tree/1";
/// The operation name in the request digest. It also selects the ordinary read
/// allowance on the native pipe.
pub const TREE_OPERATION: &str = "locations";
pub const TREE_ROWS: u32 = 100;
pub const MAX_TREE_ROWS: u32 = 500;
pub const MAX_TREE_DEPTH: u32 = 16;
pub const TREE_TIME_MS: u64 = 120_000;
pub const TREE_BYTES: u64 = 256 * 1024;
pub const MAX_TREE_BYTES: u64 = 1024 * 1024;
const MIN_TREE_BYTES: u64 = 16 * 1024;
/// Distinct directories one read counts over all its folders before it stops.
pub const MAX_TREE_DIRECTORIES: u32 = 262_144;
/// Gaps that one read names over all its folders. The rest of the bound is for
/// the size, time and restricted gaps.
pub const MAX_NAMED_TREE_GAPS: u32 = MAX_COVERAGE_GAPS as u32 - 3;
/// One folder's named gaps use at most this part of its byte limit, so rows
/// always have room beside them.
const NAMED_GAP_SHARE: u64 = 4;

/// What shapes the sequence of rows. This is the operation input that the
/// request digest binds.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct LocationTreeInput {
    /// Show what lies below this directory. Null starts at every included
    /// location and also shows it.
    #[serde(default)]
    pub parent: Option<LocationSelector>,
    /// Levels below each start.
    #[serde(default = "one", deserialize_with = "depth")]
    pub depth: u32,
    /// Show detected repositories at any depth, and nothing else.
    #[serde(default)]
    pub repositories_only: bool,
    #[serde(default = "rows", deserialize_with = "limit")]
    pub limit: u32,
}

impl Default for LocationTreeInput {
    fn default() -> Self {
        Self {
            parent: None,
            depth: one(),
            repositories_only: false,
            limit: rows(),
        }
    }
}

const fn one() -> u32 {
    1
}
const fn rows() -> u32 {
    TREE_ROWS
}

fn within<'de, D: Deserializer<'de>>(
    deserializer: D,
    maximum: u32,
    what: &str,
) -> Result<u32, D::Error> {
    let value = u32::deserialize(deserializer)?;
    if !(1..=maximum).contains(&value) {
        return Err(D::Error::custom(format!("{what} must be 1 to {maximum}")));
    }
    Ok(value)
}
fn depth<'de, D: Deserializer<'de>>(deserializer: D) -> Result<u32, D::Error> {
    within(deserializer, MAX_TREE_DEPTH, "depth")
}
fn limit<'de, D: Deserializer<'de>>(deserializer: D) -> Result<u32, D::Error> {
    within(deserializer, MAX_TREE_ROWS, "limit")
}

/// The tagged operation as the request digest encodes it.
#[derive(Serialize)]
struct TreeOperation<'a> {
    op: &'static str,
    input: &'a LocationTreeInput,
}

/// Limits as a caller sends them. The service fills in an absent value and
/// refuses one above its ceiling.
#[derive(
    Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema,
)]
#[serde(deny_unknown_fields)]
pub struct RequestedLimits {
    #[serde(default)]
    pub time_ms: Option<u64>,
    #[serde(default)]
    pub max_bytes: Option<u64>,
}

impl RequestedLimits {
    pub fn settle(self) -> Result<ReadLimits, TreeRefused> {
        let limits = ReadLimits {
            time_ms: self.time_ms.unwrap_or(TREE_TIME_MS),
            max_bytes: self.max_bytes.unwrap_or(TREE_BYTES),
        };
        if !(1..=TREE_TIME_MS).contains(&limits.time_ms)
            || !(MIN_TREE_BYTES..=MAX_TREE_BYTES).contains(&limits.max_bytes)
        {
            return Err(TreeRefused::Limits);
        }
        Ok(limits)
    }
}

/// One request on the protected native method. `read_attempt` is the deadline
/// of this call and no part of the request identity.
#[derive(Clone, Debug, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct LocationTreeRequest {
    pub base: EvidenceBase,
    /// Absent means the whole base.
    #[serde(default)]
    pub locations: LocationRequest,
    #[serde(default)]
    pub input: LocationTreeInput,
    #[serde(default)]
    pub limits: RequestedLimits,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub continuation: Option<String>,
    pub read_attempt: ReadAttemptBudget,
}

impl LocationTreeRequest {
    /// The first and every resumed request share this digest, because the page
    /// token is not one of its fields.
    pub fn digest(&self, limits: &ReadLimits) -> Result<Sha256Digest> {
        read_continuation::request_digest(
            &self.base,
            &self.locations,
            &TreeOperation {
                op: TREE_OPERATION,
                input: &self.input,
            },
            limits,
        )
    }
}

#[derive(
    Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, schemars::JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum LocationKind {
    /// A source root that is not a detected repository.
    Root,
    Directory,
    Repository,
}

/// Whether the repository facts of a row are settled.
#[derive(
    Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, schemars::JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum RowCoverage {
    Complete,
    /// A repository boundary at, above or below this directory is uncertain.
    RepositoryUncertain,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct LocationRow {
    pub at: Location,
    /// The indexed spelling. A caller can paste it back as a path.
    pub path: String,
    pub kind: LocationKind,
    /// Levels below the start that this row belongs to.
    pub level: u32,
    /// Selected directories lie below this one.
    pub children: bool,
    pub coverage: RowCoverage,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct LocationTreeReply {
    #[serde(deserialize_with = "crate::evidence_report::tree_status")]
    pub status: ReadStatus,
    pub rows: Vec<LocationRow>,
    pub total: ResultTotal,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub continuation: Option<String>,
}

/// Why a tree is refused once its base is known. Every code is shown to the
/// protected owner only.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TreeRefused {
    Limits,
    /// Nothing is published there in this selection.
    LocationNotFound,
    /// The directory exists and is not a detected repository.
    RepositoryNotFound,
    RepositoryUnresolved,
    SelectionEmpty,
    ContinuationInvalid,
    ContinuationMismatch,
    StaleContinuation,
}

impl TreeRefused {
    pub const fn code(self) -> &'static str {
        match self {
            Self::Limits => "invalid_arguments",
            Self::LocationNotFound => "location_not_found",
            Self::RepositoryNotFound => "repository_not_found",
            Self::RepositoryUnresolved => "repository_unresolved",
            Self::SelectionEmpty => "selection_empty",
            Self::ContinuationInvalid => ContinuationRefused::Invalid.code(),
            Self::ContinuationMismatch => ContinuationRefused::Mismatch.code(),
            Self::StaleContinuation => ContinuationRefused::Stale.code(),
        }
    }
}

impl fmt::Display for TreeRefused {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.code())
    }
}
impl std::error::Error for TreeRefused {}

impl From<ContinuationRefused> for TreeRefused {
    fn from(refused: ContinuationRefused) -> Self {
        match refused {
            ContinuationRefused::Invalid => Self::ContinuationInvalid,
            ContinuationRefused::Mismatch => Self::ContinuationMismatch,
            ContinuationRefused::Stale => Self::StaleContinuation,
        }
    }
}

/// One source root as published paths spell it. The primary root has no alias.
/// Any other root has at least one, and the tree shows the first.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TreeRoot {
    pub source_root_id: SourceRootId,
    pub aliases: Vec<String>,
}

impl TreeRoot {
    pub fn spell(&self, path: &str) -> String {
        match (self.aliases.first(), path.is_empty()) {
            (None, true) => ".".into(),
            (None, false) => path.into(),
            (Some(alias), true) => format!("@{alias}"),
            (Some(alias), false) => format!("@{alias}/{path}"),
        }
    }
}

/// The indexed spelling of one location: its path below the primary root, or
/// `@alias/…` below an extra one. None when the location is in none of these
/// roots, or when its spelling names a place in another one, so an answer never
/// speaks for another root.
pub fn indexed_spelling(roots: &[TreeRoot], at: &Location) -> Option<String> {
    let root = roots
        .iter()
        .find(|root| root.source_root_id == at.source_root_id)?;
    let spelled = match (root.aliases.first(), at.path.is_empty()) {
        (None, _) => at.path.clone(),
        (Some(alias), true) => format!("@{alias}"),
        (Some(alias), false) => format!("@{alias}/{}", at.path),
    };
    split(roots, &spelled)
        .is_some_and(|(found, _)| found.source_root_id == at.source_root_id)
        .then_some(spelled)
}

/// The root and root-relative path of one indexed spelling. A primary path
/// that starts with a registered alias cannot exist, because the alias form is
/// reserved.
pub fn split<'a>(roots: &'a [TreeRoot], spelled: &'a str) -> Option<(&'a TreeRoot, &'a str)> {
    if let Some(aliased) = spelled.strip_prefix('@') {
        let (alias, path) = aliased.split_once('/').unwrap_or((aliased, ""));
        if let Some(root) = roots
            .iter()
            .find(|root| root.aliases.iter().any(|known| known == alias))
        {
            return Some((root, path));
        }
    }
    roots
        .iter()
        .find(|root| root.aliases.is_empty())
        .map(|root| (root, if spelled == "." { "" } else { spelled }))
}

/// What the service sends to the index worker of one selected folder. It
/// carries stable positions only, and the worker holds the installed read
/// authority. The page token stays with the service, because its state covers
/// every selected folder.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LocationTreeMember {
    pub index_id: IndexId,
    /// In the order that the tree shows them, with the primary root first.
    pub roots: Vec<TreeRoot>,
    /// What this read selects here: the base arms narrowed by the request.
    pub include: Vec<EffectiveArm>,
    /// Saved and requested exclusions.
    pub exclude: Vec<Location>,
    /// The locations the caller typed, each of which must hold a published
    /// path. An arm of a group rule is not one of them.
    pub required: Vec<Location>,
    /// The repositories the caller typed, which must be settled.
    pub repositories: Vec<Location>,
    pub parent: Option<Location>,
    pub depth: u32,
    pub repositories_only: bool,
    /// Rows of this folder that earlier pages showed.
    pub position: u32,
    /// Rows wanted. Zero asks only for the total and the gaps.
    pub limit: u32,
    /// The rows and the named gaps of this part stay within this size.
    pub max_bytes: u64,
    /// Distinct directories this folder may count.
    pub directories: u32,
    /// Gaps this folder may name.
    pub gaps: u32,
}

/// One folder's part of a page.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LocationTreePage {
    pub revision: RevisionToken,
    /// The rows after `position`, up to the limit and the size.
    pub rows: Vec<LocationRow>,
    /// Every row this folder has, on this page or not.
    pub total: ResultTotal,
    pub gaps: Vec<CoverageGap>,
    /// At least one published file lies in the selection.
    pub selected: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "state", content = "value", rename_all = "snake_case")]
pub enum LocationTreeMemberReply {
    Page(LocationTreePage),
    /// The revision comes along, because a changed publication makes a page
    /// token stale before this refusal counts.
    Refused {
        revision: RevisionToken,
        code: TreeRefused,
    },
    /// This folder has no current publication.
    Unpublished,
}

/// Rows sort by root, then by path component. `None` sorts a parent before
/// everything below it.
type RowKey = (usize, Vec<String>);

#[derive(Clone, Copy)]
struct Seen {
    level: u32,
    children: bool,
}

/// Add the directories of one file, from the top. False at the first one over
/// `bound`, and none after it is looked at.
fn admit(
    rows: &mut BTreeMap<RowKey, Seen>,
    bound: usize,
    directories: impl Iterator<Item = (RowKey, Seen)>,
) -> bool {
    for (key, found) in directories {
        if let Some(seen) = rows.get_mut(&key) {
            seen.children |= found.children;
        } else if rows.len() < bound {
            rows.insert(key, found);
        } else {
            return false;
        }
    }
    true
}

/// Builds one part from the published paths, given in any order.
pub struct TreeBuilder<'a> {
    member: &'a LocationTreeMember,
    boundaries: &'a BTreeMap<SourceRootId, SourceBoundaries>,
    starts: Vec<Location>,
    /// The typed locations that no published path matched yet.
    unmatched: BTreeSet<&'a Location>,
    parent_seen: bool,
    selected: bool,
    rows: BTreeMap<RowKey, Seen>,
    full: bool,
    /// A typed repository that the current rosters do not settle.
    refused: Option<TreeRefused>,
    /// Whether the caller may learn of a directory, by its indexed spelling.
    /// Rows come from published files that the read already allows; gap names
    /// come from a roster and are checked here.
    gap_shown: Option<GapShown<'a>>,
}

type GapShown<'a> = Box<dyn Fn(&str) -> bool + 'a>;

impl<'a> TreeBuilder<'a> {
    pub fn new(
        member: &'a LocationTreeMember,
        boundaries: &'a BTreeMap<SourceRootId, SourceBoundaries>,
    ) -> Result<Self> {
        let roots: Vec<_> = member
            .roots
            .iter()
            .map(|root| root.source_root_id)
            .collect();
        unique_bounded(&roots, MAX_SOURCE_ROOTS)?;
        let own =
            |at: &Location| at.index_id == member.index_id && roots.contains(&at.source_root_id);
        ensure!(
            !roots.is_empty()
                && !member.include.is_empty()
                && member.include.iter().all(|arm| own(&arm.at))
                && member.exclude.iter().all(own)
                && member.required.iter().all(own)
                && member.repositories.iter().all(own)
                && member.parent.as_ref().is_none_or(own)
                && member.limit <= MAX_TREE_ROWS
                && member.directories <= MAX_TREE_DIRECTORIES
                && member.gaps <= MAX_NAMED_TREE_GAPS
                && (1..=MAX_TREE_DEPTH).contains(&member.depth)
                && (MIN_TREE_BYTES..=MAX_TREE_BYTES).contains(&member.max_bytes),
            "invalid native location tree request"
        );
        let refused = member
            .repositories
            .iter()
            .find_map(|repository| settled(repository, boundaries).err());
        let starts = match &member.parent {
            Some(parent) => vec![parent.clone()],
            // An inclusion below another one is already part of its subtree.
            None => member
                .include
                .iter()
                .map(|arm| &arm.at)
                .filter(|at| {
                    !member
                        .include
                        .iter()
                        .any(|other| other.at != **at && contains(&other.at, at))
                })
                .cloned()
                .collect::<BTreeSet<_>>()
                .into_iter()
                .collect(),
        };
        Ok(Self {
            member,
            boundaries,
            starts,
            unmatched: member.required.iter().collect(),
            parent_seen: member.parent.is_none(),
            selected: false,
            rows: BTreeMap::new(),
            full: false,
            refused,
            gap_shown: None,
        })
    }

    /// Name a coverage gap only where `shown` allows its directory, given in
    /// the spelling a row uses. Others become one anonymous gap.
    #[must_use]
    pub fn show_gaps_where(mut self, shown: impl Fn(&str) -> bool + 'a) -> Self {
        self.gap_shown = Some(Box::new(shown));
        self
    }

    /// Add one published file by its indexed spelling. Once the part is
    /// [`Self::full`], nothing more is added.
    pub fn push(&mut self, published: &str) -> Result<()> {
        if self.full {
            return Ok(());
        }
        let Some((root, path)) = split(&self.member.roots, published) else {
            return Ok(());
        };
        let file = Location {
            index_id: self.member.index_id,
            source_root_id: root.source_root_id,
            path: path.into(),
        };
        self.unmatched.retain(|at| !contains(at, &file));
        let boundaries = self.boundaries.get(&file.source_root_id);
        if self.member.exclude.iter().any(|at| contains(at, &file))
            || !self.member.include.iter().any(|arm| {
                contains(&arm.at, &file)
                    && arm.repository.as_ref().is_none_or(|repository| {
                        nearest(boundaries, path) == Some(&repository.path)
                    })
            })
        {
            return Ok(());
        }
        self.selected = true;
        self.parent_seen |= self
            .member
            .parent
            .as_ref()
            .is_some_and(|parent| contains(parent, &file));
        let Some(position) = self
            .member
            .roots
            .iter()
            .position(|known| known.source_root_id == file.source_root_id)
        else {
            return Ok(());
        };
        let directory = path.rsplit_once('/').map_or("", |(directory, _)| directory);
        for start in &self.starts {
            if !contains(start, &file) || !path_contains(&start.path, directory) {
                continue;
            }
            let base = components(&start.path);
            let parts = components(directory);
            let member = self.member;
            let directories = (base.len()..=parts.len()).filter_map(|length| {
                let level = u32::try_from(length - base.len()).unwrap_or(u32::MAX);
                if level == 0 && member.parent.is_some() {
                    return None;
                }
                let shown = if member.repositories_only {
                    repository(boundaries, &parts[..length].join("/"))
                } else {
                    level <= member.depth
                };
                let children = length < parts.len();
                shown.then(|| {
                    let names = parts[..length].iter().map(|part| part.to_string());
                    ((position, names.collect()), Seen { level, children })
                })
            });
            if !admit(&mut self.rows, member.directories as usize, directories) {
                self.full = true;
                return Ok(());
            }
        }
        Ok(())
    }

    /// Whether the directory bound is reached. Nothing after it can be
    /// counted, so the caller stops reading paths.
    pub fn full(&self) -> bool {
        self.full
    }

    /// `complete` is false when the caller stopped early because time ran out.
    /// A part that is [`Self::full`] stopped early for its size, and neither
    /// one proves that a location is missing.
    pub fn finish(
        self,
        revision: RevisionToken,
        complete: bool,
    ) -> Result<LocationTreeMemberReply> {
        let settled = complete && !self.full;
        let missing =
            settled && (!self.unmatched.is_empty() || (self.selected && !self.parent_seen));
        if let Some(code) = self
            .refused
            .or(missing.then_some(TreeRefused::LocationNotFound))
        {
            return Ok(LocationTreeMemberReply::Refused { revision, code });
        }
        let (uncertain, restricted) = self.uncertain();
        let mut gaps = BTreeSet::new();
        let mut bytes = 0;
        for at in &uncertain {
            let gap = CoverageGap::RepositoryUncertain { at: at.clone() };
            let size = serde_json::to_vec(&gap)?.len() as u64 + 1;
            if gaps.len() == self.member.gaps as usize
                || bytes + size > self.member.max_bytes / NAMED_GAP_SHARE
            {
                gaps.insert(CoverageGap::SizeBudget {});
                break;
            }
            bytes += size;
            gaps.insert(gap);
        }
        if restricted {
            gaps.insert(CoverageGap::Restricted {});
        }
        if !complete {
            gaps.insert(CoverageGap::TimeBudget {});
        }
        if self.full {
            gaps.insert(CoverageGap::SizeBudget {});
        }
        let count = self.rows.len() as u64;
        let mut rows = Vec::new();
        // A read that stopped early has no proved order of rows, so it shows
        // none after an earlier page.
        if settled || self.member.position == 0 {
            for (key, seen) in self.rows.iter().skip(self.member.position as usize) {
                if rows.len() == self.member.limit as usize {
                    break;
                }
                let row = self.row(key, *seen, &uncertain);
                bytes += serde_json::to_vec(&row)?.len() as u64 + 1;
                if bytes > self.member.max_bytes {
                    break;
                }
                rows.push(row);
            }
        }
        Ok(LocationTreeMemberReply::Page(LocationTreePage {
            revision,
            rows,
            total: if settled {
                ResultTotal::Exact { count }
            } else {
                ResultTotal::AtLeast { count }
            },
            gaps: gaps.into_iter().collect(),
            selected: self.selected,
        }))
    }

    fn row(
        &self,
        (position, parts): &RowKey,
        seen: Seen,
        gaps: &BTreeSet<Location>,
    ) -> LocationRow {
        let root = &self.member.roots[*position];
        let path = parts.join("/");
        let boundaries = self.boundaries.get(&root.source_root_id);
        let uncertain = gaps.iter().any(|gap| {
            gap.source_root_id == root.source_root_id
                && (path_contains(&gap.path, &path) || path_contains(&path, &gap.path))
        });
        LocationRow {
            path: root.spell(&path),
            kind: if repository(boundaries, &path) {
                LocationKind::Repository
            } else if path.is_empty() {
                LocationKind::Root
            } else {
                LocationKind::Directory
            },
            at: Location {
                index_id: self.member.index_id,
                source_root_id: root.source_root_id,
                path,
            },
            level: seen.level,
            children: seen.children,
            coverage: if uncertain {
                RowCoverage::RepositoryUncertain
            } else {
                RowCoverage::Complete
            },
        }
    }

    /// What the page may show: each included location, narrowed to the parent
    /// when there is one, with the repository that its arm stops at.
    fn views(&self) -> Vec<(&Location, Option<&Location>)> {
        self.member
            .include
            .iter()
            .filter_map(|arm| {
                let at = &arm.at;
                let view = match &self.member.parent {
                    None => at,
                    Some(parent) if contains(parent, at) => at,
                    Some(parent) if contains(at, parent) => parent,
                    Some(_) => return None,
                };
                Some((view, arm.repository.as_ref()))
            })
            .collect()
    }

    /// The uncertain branches of the shown view, and whether one was left out
    /// because its name is not the caller's to learn.
    ///
    /// A gap above a shown location is reported at that location, so no gap
    /// names a path outside the view. A gap inside an exclusion, or inside a
    /// repository nested in the repository that an arm stops at, is not
    /// reported, because no row of the page can lie there. A gap whose
    /// directory the source policy withholds is replaced by the one anonymous
    /// [`CoverageGap::Restricted`]. A root without a roster is one gap at the
    /// root.
    fn uncertain(&self) -> (BTreeSet<Location>, bool) {
        let views = self.views();
        let (mut found, mut restricted) = (BTreeSet::new(), false);
        for root in &self.member.roots {
            let boundaries = self.boundaries.get(&root.source_root_id);
            let paths: Vec<&str> = match boundaries {
                None => vec![""],
                Some(boundaries) if boundaries.unlocalized.is_some() => vec![""],
                Some(boundaries) => boundaries
                    .gaps
                    .iter()
                    .map(|gap| gap.path.as_str())
                    .collect(),
            };
            for path in paths {
                let gap = Location {
                    index_id: self.member.index_id,
                    source_root_id: root.source_root_id,
                    path: path.into(),
                };
                for (view, stop) in &views {
                    let clipped = if contains(&gap, view) {
                        (*view).clone()
                    } else if contains(view, &gap) {
                        gap.clone()
                    } else {
                        continue;
                    };
                    if self
                        .member
                        .exclude
                        .iter()
                        .any(|gone| contains(gone, &clipped))
                    {
                        continue;
                    }
                    // The arm stops at its repository: a nested one, and every
                    // gap inside it, is outside the arm.
                    let nested = stop.is_some_and(|stop| {
                        boundaries.is_some_and(|boundaries| {
                            boundaries.repositories.iter().any(|row| {
                                row.path != stop.path
                                    && path_contains(&stop.path, &row.path)
                                    && path_contains(&row.path, &clipped.path)
                            })
                        })
                    });
                    if nested {
                        continue;
                    }
                    if self
                        .gap_shown
                        .as_ref()
                        .is_some_and(|shown| !shown(&root.spell(&clipped.path)))
                    {
                        restricted = true;
                        continue;
                    }
                    found.insert(clipped);
                }
            }
        }
        (found, restricted)
    }
}

fn components(path: &str) -> Vec<&str> {
    path.split('/').filter(|part| !part.is_empty()).collect()
}

fn repository(boundaries: Option<&SourceBoundaries>, path: &str) -> bool {
    boundaries.is_some_and(|boundaries| {
        boundaries
            .repositories
            .binary_search_by(|row| row.path.as_str().cmp(path))
            .is_ok()
    })
}

/// The directory of the nearest detected repository of one file, or nothing
/// when a gap leaves it uncertain.
fn nearest<'a>(boundaries: Option<&'a SourceBoundaries>, file: &str) -> Option<&'a String> {
    let boundaries = boundaries?;
    if boundaries.unlocalized.is_some()
        || boundaries
            .gaps
            .iter()
            .any(|gap| path_contains(&gap.path, file))
    {
        return None;
    }
    boundaries
        .repositories
        .iter()
        .map(|row| &row.path)
        .filter(|path| path_contains(path, file))
        .max_by_key(|path| path.len())
}

fn settled(
    at: &Location,
    boundaries: &BTreeMap<SourceRootId, SourceBoundaries>,
) -> Result<(), TreeRefused> {
    let known = boundaries
        .get(&at.source_root_id)
        .filter(|known| {
            known.unlocalized.is_none()
                && !known
                    .gaps
                    .iter()
                    .any(|gap| path_contains(&gap.path, &at.path))
        })
        .ok_or(TreeRefused::RepositoryUnresolved)?;
    if repository(Some(known), &at.path) {
        Ok(())
    } else {
        Err(TreeRefused::RepositoryNotFound)
    }
}
