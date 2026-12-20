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
    location::{ByteSpan, RegionLocation},
    location_selection::{Location, LocationSet},
};
use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Deserializer, Serialize};

/// Gaps in one reply. A producer with more reports the first ones in their
/// declared order and `size_budget`, so the cut stays visible.
pub const MAX_COVERAGE_GAPS: usize = 256;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CoverageState {
    Complete,
    Partial,
}

/// Why a read could not examine everything it was asked to. A further page is
/// not a gap. A gap that names a folder, path or count is reported only to a
/// caller who may see that fact. Anyone else gets `Restricted`.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(tag = "reason", rename_all = "snake_case", deny_unknown_fields)]
pub enum CoverageGap {
    MemberUnavailable {
        index_id: IndexId,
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
    UnsupportedFormat {
        index_id: IndexId,
        files: u64,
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

/// One folder the read used, at the publication it read.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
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
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "UncheckedReadStatus")]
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
        Ok(Self {
            scope: value.scope,
            members: value.members,
            selection: value.selection,
            coverage: value.coverage,
            coverage_gaps: value.coverage_gaps,
        })
    }
}

/// One original passage at the revision that was read. It holds everything a
/// reference needs to reopen the passage, and grants no access. A result with
/// no exact locator names its file instead and has no citation.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "UncheckedCitation")]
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

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct UncheckedCitation {
    at: Location,
    revision: RevisionToken,
    content_hash: Sha256Digest,
    #[serde(with = "StrictLocator")]
    location: DocumentLocation,
    #[serde(default, deserialize_with = "crate::verification::present_value")]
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
    Page {
        number: usize,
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
        DocumentLocation::Page { number }
        | DocumentLocation::Block { number }
        | DocumentLocation::Slide { number } => *number > 0,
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
