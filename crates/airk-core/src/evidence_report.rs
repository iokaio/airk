// SPDX-License-Identifier: Apache-2.0
//! What every evidence read reports about its scope, coverage and sources.
//!
//! Search coverage is separate from index freshness and from whether a cited
//! span still matches its saved source. Everything here is safe to deliver: it
//! holds only what the caller may see.
use crate::{
    DocumentLocation,
    agent_assist::document::CellRange,
    identity::{RevisionToken, Sha256Digest},
    index_catalog::{IndexId, MAX_SELECTION, label, unique_bounded},
    index_freshness::{FolderFreshness, IndexFreshness},
    location::{ByteSpan, RegionLocation},
    location_selection::{Location, LocationSet},
};
use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Deserializer, Serialize, de::Error as _};
use std::collections::BTreeSet;

/// Gaps in one reply. A producer with more reports the first ones in their
/// declared order and `size_budget`, so the cut stays visible.
pub const MAX_COVERAGE_GAPS: usize = 256;

#[derive(
    Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, schemars::JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum CoverageState {
    Complete,
    Partial,
}

pub use crate::in_use_files::ContentStaleness;

/// Why a read could not examine everything it was asked to. A further page is
/// not a gap. A gap that names a folder, path or count is reported only to a
/// caller who may see that fact. Anyone else gets `Restricted`.
#[derive(
    Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, schemars::JsonSchema,
)]
#[serde(tag = "reason", rename_all = "snake_case", deny_unknown_fields)]
pub enum CoverageGap {
    /// A selected folder gave no evidence. `cause` says why, only to the owner
    /// and only when the index state or its policy application was proved.
    MemberUnavailable {
        index_id: IndexId,
        #[serde(
            default,
            deserialize_with = "read_member_cause",
            skip_serializing_if = "Option::is_none"
        )]
        cause: Option<UnavailableCause>,
    },
    /// A branch was left out of a repository because its boundary is uncertain.
    RepositoryUncertain {
        at: Location,
    },
    ScanIncomplete {
        index_id: IndexId,
    },
    ExtractionFailed {
        index_id: IndexId,
        files: u64,
    },
    /// Files whose format has no extraction. With `files`, the roster of the
    /// last complete scan proves that count for the selection this request
    /// read; a producer that can prove there are none sends no gap. Without
    /// it, such files may exist there and their number is not known.
    UnsupportedFormat {
        index_id: IndexId,
        #[serde(
            default,
            deserialize_with = "counted",
            skip_serializing_if = "Option::is_none"
        )]
        files: Option<u64>,
    },
    /// Folders inside or around the selection that AIRK left out of the index
    /// because it was over a size limit. `folders` counts them, and `paths`
    /// names the largest ones as the index spells paths. Both are absent for a
    /// caller who may not read the whole folder.
    LeftOutForSize {
        index_id: IndexId,
        #[serde(
            default,
            deserialize_with = "counted",
            skip_serializing_if = "Option::is_none"
        )]
        folders: Option<u64>,
        #[serde(
            default,
            deserialize_with = "named_paths",
            skip_serializing_if = "Vec::is_empty"
        )]
        paths: Vec<String>,
    },
    /// Files another program held during the last scan or live read. With
    /// `files`, the roster proves the count for this selection; without it,
    /// some admitted files are held and no count is disclosed.
    FilesInUse {
        index_id: IndexId,
        #[serde(
            default,
            deserialize_with = "counted",
            skip_serializing_if = "Option::is_none"
        )]
        files: Option<u64>,
        #[serde(
            default,
            deserialize_with = "stated",
            skip_serializing_if = "Option::is_none"
        )]
        stale_files: Option<u64>,
    },
    /// Symbolic links or Windows junctions skipped during the last complete
    /// scan. With `links`, the roster proves the count for this selection;
    /// without it, some admitted links were skipped and no count is disclosed.
    SkippedLinks {
        index_id: IndexId,
        #[serde(
            default,
            deserialize_with = "counted",
            skip_serializing_if = "Option::is_none"
        )]
        links: Option<u64>,
        #[serde(
            default,
            deserialize_with = "counted",
            skip_serializing_if = "Option::is_none"
        )]
        directories: Option<u64>,
    },
    /// Files that a program wrote, such as logs, that the last complete scan left
    /// out. With `files`, the count is proved for this selection; without it,
    /// such files are missing and no count is disclosed.
    GeneratedFiles {
        index_id: IndexId,
        #[serde(
            default,
            deserialize_with = "counted",
            skip_serializing_if = "Option::is_none"
        )]
        files: Option<u64>,
    },
    /// An admitted file imports the target under a different name; uses under
    /// that alias are not followed.
    RenamedImport {
        index_id: IndexId,
    },
    /// A work limit ended the read before its order was established.
    TimeBudget {},
    /// A byte or count limit cut the work, or this list.
    SizeBudget {},
    /// More results exist beyond the deepest page the service offers.
    DepthLimit {},
    /// `selection` describes the requested area, and the answer used only the
    /// part this caller may read. It appears once and says nothing more, so it
    /// cannot identify or count what was withheld.
    Restricted {},
}

/// Why a folder gave no evidence. It describes the moment the folder answered,
/// so a first index that is published later does not make the reply wrong.
#[derive(
    Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, schemars::JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum UnavailableCause {
    /// Nothing of the folder was published yet.
    NotIndexed,
    /// An owner's saved folder policy is still being applied.
    PolicyApplying,
}

// A reader with an older list of causes can still show the generic gap.
fn read_member_cause<'de, D: Deserializer<'de>>(
    deserializer: D,
) -> Result<Option<UnavailableCause>, D::Error> {
    Ok(match String::deserialize(deserializer)?.as_str() {
        "not_indexed" => Some(UnavailableCause::NotIndexed),
        "policy_applying" => Some(UnavailableCause::PolicyApplying),
        _ => None,
    })
}

/// A field that is either absent or has a value, and is never null.
fn stated<'de, D: Deserializer<'de>, T: Deserialize<'de>>(
    deserializer: D,
) -> Result<Option<T>, D::Error> {
    T::deserialize(deserializer).map(Some)
}

/// A proved count: present, a number, and never zero.
fn counted<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Option<u64>, D::Error> {
    std::num::NonZeroU64::deserialize(deserializer).map(|files| Some(files.get()))
}

/// The most folders that one `left_out_for_size` gap names.
pub const MAX_LEFT_OUT_PATHS: usize = 4;

/// Some distinct names, never an empty list.
fn named_paths<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Vec<String>, D::Error> {
    let paths = Vec::<String>::deserialize(deserializer)?;
    unique_bounded(&paths, MAX_LEFT_OUT_PATHS).map_err(D::Error::custom)?;
    if paths.is_empty() || paths.iter().any(String::is_empty) {
        return Err(D::Error::custom("a list of paths names something"));
    }
    Ok(paths)
}

impl CoverageGap {
    /// This gap with one detail less, for a reply that is too long: first
    /// without the paths, then without the number of folders.
    pub fn shorter(&self) -> Option<Self> {
        let Self::LeftOutForSize {
            index_id,
            folders: folders @ Some(_),
            paths,
        } = self
        else {
            return None;
        };
        Some(Self::LeftOutForSize {
            index_id: *index_id,
            folders: folders.filter(|_| !paths.is_empty()),
            paths: Vec::new(),
        })
    }

    /// The one bounded projection of a gap list, used by every reply. Past the
    /// bound, `size_budget` stands for what was cut and `restricted` is never
    /// dropped.
    pub fn bounded(mut gaps: BTreeSet<Self>) -> Vec<Self> {
        if gaps.len() <= MAX_COVERAGE_GAPS {
            return gaps.into_iter().collect();
        }
        let restricted = gaps.remove(&Self::Restricted {});
        gaps.remove(&Self::SizeBudget {});
        let keep = MAX_COVERAGE_GAPS - 1 - usize::from(restricted);
        let mut kept: Vec<Self> = gaps.into_iter().take(keep).collect();
        kept.push(Self::SizeBudget {});
        if restricted {
            kept.push(Self::Restricted {});
        }
        kept.sort();
        kept
    }

    /// Whether a selected member could not be read, which makes the freshness
    /// of the whole read unknown.
    fn is_unread(&self) -> bool {
        matches!(self, Self::MemberUnavailable { .. })
    }

    /// Whether this gap names a folder, a place or a count.
    fn names(&self) -> bool {
        !matches!(
            self,
            Self::TimeBudget {} | Self::SizeBudget {} | Self::DepthLimit {} | Self::Restricted {}
        )
    }

    /// [`Self::bounded`], with the gaps that name something held to `bytes`,
    /// serialized. A gap that is too long loses its details first.
    /// `size_budget` stands for the ones cut, and the others stay.
    /// The first `member_unavailable` stays too, whatever its size: the reply's
    /// `unknown` freshness rests on it.
    pub fn fitted(gaps: BTreeSet<Self>, mut bytes: u64) -> Vec<Self> {
        let (mut cut, mut unread) = (false, false);
        let mut kept: BTreeSet<Self> = Self::bounded(gaps)
            .into_iter()
            .filter_map(|gap| {
                let size = |gap: &Self| {
                    serde_json::to_vec(gap).map_or(u64::MAX, |gap| gap.len() as u64 + 1)
                };
                let first = gap.is_unread() && !std::mem::replace(&mut unread, true);
                if !gap.names() || first {
                    if gap.names() {
                        bytes = bytes.saturating_sub(size(&gap));
                    }
                    return Some(gap);
                }
                let kept = (!cut)
                    .then(|| {
                        std::iter::successors(Some(gap), Self::shorter)
                            .find(|gap| size(gap) <= bytes)
                    })
                    .flatten();
                match &kept {
                    Some(gap) => bytes -= size(gap),
                    None => cut = true,
                }
                kept
            })
            .collect();
        if cut {
            kept.insert(Self::SizeBudget {});
        }
        kept.into_iter().collect()
    }
}

/// One folder the read used, at the publication it read.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SelectedMember {
    pub index_id: IndexId,
    pub name: String,
    pub revision: RevisionToken,
}

/// The scope and coverage that accompany every evidence reply.
///
/// This is display data, projected once after the service enforced the scope.
/// `selection` holds the authorized inclusions and the exclusions this caller
/// may see. It is not the predicate that was applied: the compiled scope,
/// policy exceptions and withheld branches stay inside the service. Decoding
/// checks structure and grants nothing. A producer validates what it builds.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(try_from = "UncheckedReadStatus")]
#[schemars(!try_from, deny_unknown_fields)]
pub struct ReadStatus {
    /// The base as resolved: `folder:<name>`, `group:<name>`, or `selection`
    /// when it combines several.
    pub scope: String,
    pub members: Vec<SelectedMember>,
    pub selection: LocationSet,
    pub coverage: CoverageState,
    /// Present exactly when `coverage` is partial.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub coverage_gaps: Vec<CoverageGap>,
    /// The least certain freshness among `folders`. It is always `unknown`
    /// when a selected member could not be read, which `member_unavailable`
    /// then reports. An evidence reply always has it. The folder tree reports
    /// neither this nor `folders`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub index_freshness: Option<IndexFreshness>,
    /// The freshness of each reported member at the publication it read, in
    /// member order. It never names or counts anything outside the selection.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub folders: Vec<FolderFreshness>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct UncheckedReadStatus {
    scope: String,
    members: Vec<SelectedMember>,
    selection: LocationSet,
    coverage: CoverageState,
    #[serde(default)]
    coverage_gaps: Vec<CoverageGap>,
    #[serde(default)]
    index_freshness: Option<IndexFreshness>,
    #[serde(default)]
    folders: Vec<FolderFreshness>,
}

impl ReadStatus {
    /// A status a producer built, checked as decoding checks it.
    pub fn checked(self) -> anyhow::Result<Self> {
        Self::try_from(UncheckedReadStatus {
            scope: self.scope,
            members: self.members,
            selection: self.selection,
            coverage: self.coverage,
            coverage_gaps: self.coverage_gaps,
            index_freshness: self.index_freshness,
            folders: self.folders,
        })
    }

    /// This status with every freshness answer replaced by the longest one
    /// the same folder could have. A page chooses what fits by this size, so
    /// a change of freshness never changes what it shows.
    pub fn reserved(&self) -> Self {
        Self {
            index_freshness: self
                .index_freshness
                .map(|_| IndexFreshness::ChangesDetected),
            folders: self.folders.iter().map(FolderFreshness::longest).collect(),
            ..self.clone()
        }
    }

    /// An evidence reply states the freshness of every folder it read, and
    /// `unknown` when it could read none.
    pub fn for_evidence(self) -> anyhow::Result<Self> {
        ensure!(
            self.index_freshness.is_some() && self.folders.len() == self.members.len(),
            "an evidence reply states the freshness of every folder it read"
        );
        Ok(self)
    }

    /// The folder tree describes locations and reports no freshness.
    pub fn for_tree(self) -> anyhow::Result<Self> {
        ensure!(
            self.index_freshness.is_none() && self.folders.is_empty(),
            "the folder tree reports no freshness"
        );
        Ok(self)
    }
}

/// Decode the status of an evidence reply.
pub(crate) fn evidence_status<'de, D: Deserializer<'de>>(
    deserializer: D,
) -> Result<ReadStatus, D::Error> {
    ReadStatus::deserialize(deserializer)?
        .for_evidence()
        .map_err(D::Error::custom)
}

/// Decode the status of a folder tree reply.
pub(crate) fn tree_status<'de, D: Deserializer<'de>>(
    deserializer: D,
) -> Result<ReadStatus, D::Error> {
    ReadStatus::deserialize(deserializer)?
        .for_tree()
        .map_err(D::Error::custom)
}

impl TryFrom<UncheckedReadStatus> for ReadStatus {
    type Error = anyhow::Error;
    fn try_from(value: UncheckedReadStatus) -> anyhow::Result<Self> {
        if value.scope != "selection" {
            let name = value
                .scope
                .strip_prefix("folder:")
                .or_else(|| value.scope.strip_prefix("group:"))
                .context("unsupported scope label")?;
            label(name)?;
        }
        let indexes: Vec<_> = value.members.iter().map(|member| member.index_id).collect();
        unique_bounded(&indexes, MAX_SELECTION)?;
        for member in &value.members {
            label(&member.name)?;
        }
        ensure!(
            value
                .selection
                .include
                .iter()
                .map(|arm| &arm.at)
                .chain(&value.selection.exclude)
                .all(|at| indexes.contains(&at.index_id)),
            "a selected location belongs to no reported folder"
        );
        ensure!(
            (value.coverage == CoverageState::Partial) != value.coverage_gaps.is_empty(),
            "coverage does not agree with its gaps"
        );
        unique_bounded(&value.coverage_gaps, MAX_COVERAGE_GAPS)?;
        ensure!(
            value.coverage_gaps.iter().all(|gap| match gap {
                CoverageGap::LeftOutForSize { folders, paths, .. } =>
                    paths.len() as u64 <= folders.unwrap_or(0),
                _ => true,
            }),
            "more folders are named than were left out"
        );
        // One record per reported member at most, in member order.
        let mut next = 0;
        for folder in &value.folders {
            let position = folder
                .index_id
                .and_then(|id| indexes.iter().position(|known| *known == id))
                .filter(|position| *position >= next)
                .context("freshness records are not distinct reported members in order")?;
            next = position + 1;
            ensure!(
                folder.states_only_its_coverage(),
                "a selection's freshness describes the whole folder"
            );
        }
        // A member that could not be read makes the summary unknown, whatever
        // the others report and also when none could be read. No other gap
        // does. A folder tree states no summary at all.
        let unread = value.coverage_gaps.iter().any(CoverageGap::is_unread);
        let tree = value.index_freshness.is_none() && value.folders.is_empty();
        let summary = if unread && !tree {
            Some(IndexFreshness::Unknown)
        } else {
            IndexFreshness::summary(&value.folders)
        };
        ensure!(
            value.index_freshness == summary,
            "freshness does not agree with the reported folders"
        );
        Ok(Self {
            scope: value.scope,
            members: value.members,
            selection: value.selection,
            coverage: value.coverage,
            coverage_gaps: value.coverage_gaps,
            index_freshness: value.index_freshness,
            folders: value.folders,
        })
    }
}

/// One original passage at the revision that was read. It holds everything a
/// reference needs to reopen the passage, and grants no access. A result with
/// no exact locator names its file instead and has no citation.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(try_from = "UncheckedCitation")]
#[schemars(!try_from, deny_unknown_fields)]
pub struct EvidenceCitation {
    /// The cited file.
    pub at: Location,
    pub revision: RevisionToken,
    /// The indexed source bytes.
    pub content_hash: Sha256Digest,
    /// The original locator, never an invented line for a document.
    pub location: DocumentLocation,
    /// A cell or a range within the cited worksheet row, such as `B18:D18`. A
    /// range over several rows is a document read, not one citation.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cells: Option<String>,
}

impl EvidenceCitation {
    /// A citation of an exact original locator, checked as decoding checks it.
    pub fn new(
        at: Location,
        revision: RevisionToken,
        content_hash: Sha256Digest,
        location: DocumentLocation,
        cells: Option<String>,
    ) -> anyhow::Result<Self> {
        ensure!(!at.path.is_empty(), "a citation names a file");
        original_locator(&location, cells.as_deref())?;
        Ok(Self {
            at,
            revision,
            content_hash,
            location,
            cells,
        })
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct UncheckedCitation {
    at: Location,
    revision: RevisionToken,
    content_hash: Sha256Digest,
    #[serde(with = "StrictLocator")]
    location: DocumentLocation,
    #[serde(default, deserialize_with = "crate::read_arguments::present_value")]
    cells: Option<String>,
}

impl TryFrom<UncheckedCitation> for EvidenceCitation {
    type Error = anyhow::Error;
    fn try_from(value: UncheckedCitation) -> anyhow::Result<Self> {
        ensure!(!value.at.path.is_empty(), "a citation names a file");
        original_locator(&value.location, value.cells.as_deref())?;
        Ok(Self {
            at: value.at,
            revision: value.revision,
            content_hash: value.content_hash,
            location: value.location,
            cells: value.cells,
        })
    }
}

/// The locator's own shape with no unknown field at any level. Ordinary document
/// callers decode [`DocumentLocation`] itself, which ignores unknown fields.
#[derive(Deserialize)]
#[serde(remote = "DocumentLocation", deny_unknown_fields)]
pub(crate) enum StrictLocator {
    Mapped {
        #[serde(with = "StrictRegion")]
        region: RegionLocation,
    },
    Lines {
        start: usize,
        end: usize,
    },
    Block {
        number: usize,
    },
    Slide {
        number: usize,
    },
    TableRow {
        table: usize,
        row: usize,
    },
    WorksheetRow {
        sheet: String,
        row: usize,
    },
}

#[derive(Deserialize)]
#[serde(
    remote = "RegionLocation",
    tag = "kind",
    rename_all = "snake_case",
    deny_unknown_fields
)]
enum StrictRegion {
    Embedded {
        region_id: String,
        #[serde(with = "StrictSpan")]
        local_span: ByteSpan,
        #[serde(deserialize_with = "strict_spans")]
        original_spans: Vec<ByteSpan>,
    },
    NotebookCell {
        cell_id: Option<String>,
        position: usize,
        local_start_line: usize,
        local_end_line: usize,
        #[serde(deserialize_with = "strict_spans")]
        original_spans: Vec<ByteSpan>,
    },
}

#[derive(Deserialize)]
#[serde(remote = "ByteSpan", deny_unknown_fields)]
struct StrictSpan {
    start: usize,
    end: usize,
}

fn strict_spans<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Vec<ByteSpan>, D::Error> {
    #[derive(Deserialize)]
    struct Span(#[serde(with = "StrictSpan")] ByteSpan);
    let spans = Vec::<Span>::deserialize(deserializer)?;
    Ok(spans.into_iter().map(|Span(span)| span).collect())
}

/// Whether a stored locator can be cited exactly. A result without one names
/// its file and has no citation.
pub fn citable(location: &DocumentLocation) -> bool {
    original_locator(location, None).is_ok()
}

/// Check a locator admitted as evidence. Every ordinal counts from one, and the
/// cells lie in the worksheet row that the locator names. Whether the span
/// exists in the indexed source is checked when it is produced or reopened.
pub(crate) fn original_locator(location: &DocumentLocation, cells: Option<&str>) -> Result<()> {
    let valid = match location {
        DocumentLocation::Mapped { region } => {
            region.validate_shape()?;
            true
        }
        DocumentLocation::Lines { start, end } => 1 <= *start && start <= end,
        DocumentLocation::Block { number } | DocumentLocation::Slide { number } => *number > 0,
        DocumentLocation::TableRow { table, row } => *table > 0 && *row > 0,
        DocumentLocation::WorksheetRow { sheet, row } => {
            !sheet.trim().is_empty()
                && sheet.len() <= 256
                && !sheet.contains('\0')
                && (1..=1_048_576).contains(row)
        }
    };
    ensure!(valid, "invalid original locator");
    let Some(cells) = cells else { return Ok(()) };
    let DocumentLocation::WorksheetRow { row, .. } = location else {
        anyhow::bail!("only a worksheet row has cells");
    };
    let range = CellRange::parse(cells).context("invalid cited cells")?;
    ensure!(
        // Canonical spelling: upper case, and one cell is not written as a range.
        !cells.bytes().any(|byte| byte.is_ascii_lowercase())
            && cells
                .split_once(':')
                .is_none_or(|(start, end)| start != end),
        "cited cells are not in canonical form"
    );
    ensure!(
        range.contains_row(*row) && !range.contains_row(*row - 1) && !range.contains_row(*row + 1),
        "cited cells are outside the cited row"
    );
    Ok(())
}
