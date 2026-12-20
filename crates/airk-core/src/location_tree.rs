// SPDX-License-Identifier: Apache-2.0
//! The folder tree that a selection applies to, one page at a time.
//!
//! The service resolves the base and the caller's spelling. The index worker
//! then builds one page from the published files of one pinned publication, so
//! the page, its total and its token describe the same snapshot. Nothing here
//! opens a source directory.
use crate::{
    evidence_report::{CoverageGap, CoverageState, MAX_COVERAGE_GAPS, ReadStatus, SelectedMember},
    group_rules::{contains, path_contains},
    identity::{RevisionToken, Sha256Digest},
    index_catalog::{IndexId, MAX_LABEL_BYTES, MAX_SOURCE_ROOTS, SourceRootId, unique_bounded},
    location_selection::{
        Location, LocationArm, LocationMode, LocationRequest, LocationSelector, LocationSet,
    },
    read_attempt::ReadAttemptBudget,
    read_continuation::{self, ContinuationRefused, ReadLimits},
    read_scope::{EffectiveArm, EvidenceBase, MemberPublication},
    repository_boundaries::SourceBoundaries,
    result_page::ResultTotal,
};
use anyhow::{Result, ensure};
use serde::{Deserialize, Deserializer, Serialize, de::Error as _};
use std::{
    collections::{BTreeMap, BTreeSet},
    fmt,
};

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
/// Distinct directories one read keeps before it stops counting.
pub const MAX_TREE_DIRECTORIES: usize = 262_144;

/// What shapes the sequence of rows. This is the operation input that the
/// request digest binds.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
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
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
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
#[derive(Clone, Debug, Serialize, Deserialize)]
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

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LocationKind {
    /// A source root that is not a detected repository.
    Root,
    Directory,
    Repository,
}

/// Whether the repository facts of a row are settled.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RowCoverage {
    Complete,
    /// A repository boundary at, above or below this directory is uncertain.
    RepositoryUncertain,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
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

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LocationTreeReply {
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
    /// A folder qualifier names another folder.
    ScopeNameUnknown,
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
            Self::ScopeNameUnknown => "scope_name_unknown",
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
    fn spell(&self, path: &str) -> String {
        match (self.aliases.first(), path.is_empty()) {
            (None, true) => ".".into(),
            (None, false) => path.into(),
            (Some(alias), true) => format!("@{alias}"),
            (Some(alias), false) => format!("@{alias}/{path}"),
        }
    }
}

/// The root and root-relative path of one indexed spelling. A primary path
/// that starts with a registered alias cannot exist, because the alias form is
/// reserved.
fn split<'a>(roots: &'a [TreeRoot], spelled: &'a str) -> Option<(&'a TreeRoot, &'a str)> {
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

/// Resolve what the caller typed against the one folder of the base.
pub struct TreeFolder<'a> {
    pub index_id: IndexId,
    pub name: &'a str,
    pub roots: &'a [TreeRoot],
}

impl TreeFolder<'_> {
    pub fn locate(&self, selector: &LocationSelector) -> Result<Location, TreeRefused> {
        if selector
            .folder
            .as_deref()
            .is_some_and(|folder| folder != self.name && folder != self.index_id.to_string())
        {
            return Err(TreeRefused::ScopeNameUnknown);
        }
        let (root, path) =
            split(self.roots, &selector.path).ok_or(TreeRefused::LocationNotFound)?;
        Ok(Location {
            index_id: self.index_id,
            source_root_id: root.source_root_id,
            path: path.into(),
        })
    }

    /// The effective inclusions and the requested exclusions, sorted.
    pub fn narrow(
        &self,
        request: &LocationRequest,
    ) -> Result<(Vec<EffectiveArm>, Vec<Location>), TreeRefused> {
        let include: BTreeSet<_> = match &request.include {
            None => self
                .roots
                .iter()
                .map(|root| EffectiveArm {
                    at: Location {
                        index_id: self.index_id,
                        source_root_id: root.source_root_id,
                        path: String::new(),
                    },
                    repository: None,
                })
                .collect(),
            Some(include) => include
                .iter()
                .map(|row| {
                    let at = self.locate(&row.at)?;
                    Ok(EffectiveArm {
                        repository: (row.mode == LocationMode::Repository).then(|| at.clone()),
                        at,
                    })
                })
                .collect::<Result<_, TreeRefused>>()?,
        };
        let exclude: BTreeSet<_> = request
            .exclude
            .iter()
            .map(|selector| self.locate(selector))
            .collect::<Result<_, _>>()?;
        Ok((include.into_iter().collect(), exclude.into_iter().collect()))
    }
}

impl LocationTreeMember {
    /// The reply to the caller, with the scope that the page covers.
    /// It is refused when its encoding exceeds `max_bytes`.
    pub fn reply(&self, folder: &str, page: LocationTreePage) -> Result<LocationTreeReply> {
        ensure!(
            page.rows.len() <= self.limit as usize
                && page.rows.iter().all(|row| row.at.index_id == self.index_id),
            "invalid native location tree page"
        );
        let reply = self.envelope(folder, page);
        ensure!(
            serde_json::to_vec(&reply)?.len() as u64 <= self.max_bytes,
            TreeRefused::Limits
        );
        Ok(reply)
    }

    fn envelope(&self, folder: &str, page: LocationTreePage) -> LocationTreeReply {
        LocationTreeReply {
            status: ReadStatus {
                scope: format!("folder:{folder}"),
                members: vec![SelectedMember {
                    index_id: self.index_id,
                    name: folder.into(),
                    revision: page.revision,
                }],
                selection: LocationSet {
                    include: self
                        .include
                        .iter()
                        .map(|arm| LocationArm {
                            at: arm.at.clone(),
                            mode: if arm.repository.is_some() {
                                LocationMode::Repository
                            } else {
                                LocationMode::Subtree
                            },
                        })
                        .collect(),
                    exclude: self.exclude.clone(),
                },
                coverage: if page.gaps.is_empty() {
                    CoverageState::Complete
                } else {
                    CoverageState::Partial
                },
                coverage_gaps: page.gaps,
            },
            rows: page.rows,
            total: page.total,
            continuation: page.continuation,
        }
    }
}

/// What the service sends to the index worker of one folder. It carries stable
/// positions only, and the worker holds the installed read authority.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LocationTreeMember {
    pub index_id: IndexId,
    /// In the order that the tree shows them, with the primary root first.
    pub roots: Vec<TreeRoot>,
    pub include: Vec<EffectiveArm>,
    pub exclude: Vec<Location>,
    pub parent: Option<Location>,
    pub depth: u32,
    pub repositories_only: bool,
    pub limit: u32,
    pub max_bytes: u64,
    pub scope: Sha256Digest,
    pub request: Sha256Digest,
    pub continuation: Option<String>,
}

impl LocationTreeMember {
    /// The refusal for a folder that has no current publication. A resumed
    /// request is judged by its token against the state without one, so a
    /// folder that lost its publication answers with a stale token.
    pub fn unpublished(&self) -> Result<TreeRefused> {
        let Some(token) = &self.continuation else {
            return Ok(TreeRefused::LocationNotFound);
        };
        let state = read_continuation::state_digest(
            &self.scope,
            &[MemberPublication {
                index_id: self.index_id,
                revision: None,
            }],
            &[TREE_VERSION],
        )?;
        Ok(
            match read_continuation::resume(token, &self.request, &state, u32::MAX) {
                Err(refused) => refused.into(),
                // No page without a publication issues a token.
                Ok(_) => ContinuationRefused::Stale.into(),
            },
        )
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LocationTreePage {
    pub revision: RevisionToken,
    pub rows: Vec<LocationRow>,
    pub total: ResultTotal,
    pub gaps: Vec<CoverageGap>,
    pub continuation: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "state", content = "value", rename_all = "snake_case")]
pub enum LocationTreeMemberReply {
    Page(LocationTreePage),
    Refused(TreeRefused),
}

/// Rows sort by root, then by path component. `None` sorts a parent before
/// everything below it.
type RowKey = (usize, Vec<String>);

#[derive(Clone, Copy)]
struct Seen {
    level: u32,
    children: bool,
}

/// Builds one page from the published paths, given in any order.
pub struct TreeBuilder<'a> {
    member: &'a LocationTreeMember,
    boundaries: &'a BTreeMap<SourceRootId, SourceBoundaries>,
    starts: Vec<Location>,
    /// The included and excluded locations that no published path matched yet.
    unmatched: BTreeSet<&'a Location>,
    parent_seen: bool,
    selected: bool,
    rows: BTreeMap<RowKey, Seen>,
    full: bool,
    /// A repository arm that the current rosters do not settle. It is reported
    /// after the token, which a changed publication makes stale first.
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
                && member.parent.as_ref().is_none_or(own)
                && (1..=MAX_TREE_ROWS).contains(&member.limit)
                && (1..=MAX_TREE_DEPTH).contains(&member.depth)
                && (MIN_TREE_BYTES..=MAX_TREE_BYTES).contains(&member.max_bytes),
            "invalid native location tree request"
        );
        let refused = member
            .include
            .iter()
            .filter_map(|arm| arm.repository.as_ref())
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
            unmatched: member
                .include
                .iter()
                .map(|arm| &arm.at)
                .chain(&member.exclude)
                .collect(),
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

    /// Add one published file by its indexed spelling.
    pub fn push(&mut self, published: &str) -> Result<()> {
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
            for length in base.len()..=parts.len() {
                let level = u32::try_from(length - base.len())?;
                if level == 0 && self.member.parent.is_some() {
                    continue;
                }
                let shown = if self.member.repositories_only {
                    repository(boundaries, &parts[..length].join("/"))
                } else {
                    level <= self.member.depth
                };
                if !shown {
                    continue;
                }
                let key = (
                    position,
                    parts[..length]
                        .iter()
                        .map(|part| part.to_string())
                        .collect(),
                );
                let children = length < parts.len();
                if let Some(seen) = self.rows.get_mut(&key) {
                    seen.children |= children;
                } else if self.rows.len() < MAX_TREE_DIRECTORIES {
                    self.rows.insert(key, Seen { level, children });
                } else {
                    self.full = true;
                }
            }
        }
        Ok(())
    }

    /// `complete` is false when the caller stopped early because time ran out.
    ///
    /// A resumed request checks its token's version, request and state before
    /// anything that the current rows decide, so a changed publication is a
    /// stale token rather than a missing location.
    pub fn finish(self, revision: RevisionToken, complete: bool) -> Result<LocationTreePage> {
        let state = read_continuation::state_digest(
            &self.member.scope,
            &[MemberPublication {
                index_id: self.member.index_id,
                revision: Some(revision),
            }],
            &[TREE_VERSION],
        )?;
        let resumed = self
            .member
            .continuation
            .as_deref()
            .map(|token| {
                read_continuation::resume(token, &self.member.request, &state, u32::MAX)
                    .map_err(TreeRefused::from)
            })
            .transpose()?;
        if let Some(refused) = self.refused {
            return Err(refused.into());
        }
        if complete {
            ensure!(self.unmatched.is_empty(), TreeRefused::LocationNotFound);
            ensure!(self.selected, TreeRefused::SelectionEmpty);
            ensure!(self.parent_seen, TreeRefused::LocationNotFound);
        }
        let count = self.rows.len();
        let settled = complete && !self.full;
        let first = match resumed {
            None => 0,
            // A token is issued only when more rows follow it.
            Some(position) if settled => {
                let position = usize::try_from(position)?;
                ensure!(
                    position < count,
                    TreeRefused::from(ContinuationRefused::Invalid)
                );
                position
            }
            // A read that stopped early has no proved order of rows, so it
            // shows none after a token.
            Some(_) => count,
        };
        let (uncertain, restricted) = self.uncertain();
        let mut gaps = BTreeSet::new();
        for at in &uncertain {
            // Room for the size, time and restricted gaps.
            if gaps.len() == MAX_COVERAGE_GAPS - 3 {
                gaps.insert(CoverageGap::SizeBudget {});
                break;
            }
            gaps.insert(CoverageGap::RepositoryUncertain { at: at.clone() });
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
        let total = if settled {
            ResultTotal::Exact {
                count: count as u64,
            }
        } else {
            ResultTotal::AtLeast {
                count: count as u64,
            }
        };
        // The whole reply fits `max_bytes`: the rows get what the rest of it,
        // with the longest folder name and a token, leaves.
        let room = |gaps: &BTreeSet<CoverageGap>| -> Result<Option<u64>> {
            let mut reserved = gaps.clone();
            reserved.insert(CoverageGap::SizeBudget {});
            let skeleton = LocationTreePage {
                revision,
                rows: Vec::new(),
                total,
                gaps: reserved.into_iter().collect(),
                continuation: Some(read_continuation::issue(&self.member.request, &state, 1)?),
            };
            let name = "\"".repeat(MAX_LABEL_BYTES);
            let envelope = serde_json::to_vec(&self.member.envelope(&name, skeleton))?.len();
            Ok(self.member.max_bytes.checked_sub(envelope as u64))
        };
        let fill = |room: u64| -> Result<Vec<LocationRow>> {
            let mut bytes = 0;
            let mut rows = Vec::new();
            for (key, seen) in self.rows.iter().skip(first) {
                if rows.len() == self.member.limit as usize {
                    break;
                }
                let row = self.row(key, *seen, &uncertain);
                bytes += serde_json::to_vec(&row)?.len() as u64 + 1;
                if bytes > room {
                    break;
                }
                rows.push(row);
            }
            Ok(rows)
        };
        // Named gaps are the detail that gives way: when the rest of the reply
        // leaves no room for a row, they become one size gap.
        let detailed = |gaps: &BTreeSet<CoverageGap>| {
            gaps.iter()
                .any(|gap| matches!(gap, CoverageGap::RepositoryUncertain { .. }))
        };
        let reduce = |gaps: &mut BTreeSet<CoverageGap>| {
            gaps.retain(|gap| !matches!(gap, CoverageGap::RepositoryUncertain { .. }));
            gaps.insert(CoverageGap::SizeBudget {});
        };
        let mut rows = match room(&gaps)? {
            Some(room) => fill(room)?,
            None => Vec::new(),
        };
        if rows.is_empty() && (first < count || room(&gaps)?.is_none()) && detailed(&gaps) {
            reduce(&mut gaps);
            rows = fill(room(&gaps)?.ok_or(TreeRefused::Limits)?)?;
        }
        ensure!(room(&gaps)?.is_some(), TreeRefused::Limits);
        if rows.is_empty() && first < count {
            // Not one row fits beside the rest of the reply. The page is
            // partial and has no token, so a resumed read cannot repeat it.
            gaps.insert(CoverageGap::SizeBudget {});
        }
        let end = first + rows.len();
        Ok(LocationTreePage {
            revision,
            total,
            gaps: gaps.into_iter().collect(),
            // A token only follows a page that moved the position forward.
            continuation: (settled && !rows.is_empty() && end < count)
                .then(|| {
                    read_continuation::issue(&self.member.request, &state, u32::try_from(end)?)
                })
                .transpose()?,
            rows,
        })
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
