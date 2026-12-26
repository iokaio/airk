// SPDX-License-Identifier: Apache-2.0
//! What one folder's worker finds for a map: the private lookups between the
//! service and a worker, and the evidence they return.
//!
//! The map rules run in the service over the merged evidence of all selected
//! folders. They ask for what they need next, so a worker answers a batch of
//! lookups from one publication and keeps nothing between two batches. A
//! worker returns only evidence of its own folder that the selection admits.
//! It proves a binding only within its folder.
use super::MAX_MAP_TARGETS;
use crate::{
    agent_assist::FileRole,
    evidence_report::EvidenceCitation,
    location_selection::Location,
    project_profile::{CitedSource, Subject},
};
use anyhow::Result;
use serde::{Deserialize, Serialize};

/// References read for one target, counted after admission.
pub const REFERENCES_PER_TARGET: usize = 64;
/// Calls read inside one definition, counted after admission.
pub const CALLS_PER_DEFINITION: usize = 16;
/// Admitted definitions looked up for one written name: one more than a map
/// starts from or a candidate list holds, so an over-broad name is detected.
pub const DEFINITIONS_LOOKED_UP: usize = MAX_MAP_TARGETS + 1;
/// Lookups in one batch, and files in one batch of live checks.
pub const MAX_LOOKUPS: usize = 256;
pub const MAX_CHECKED_FILES: usize = 288;
/// Encoded questions in one batch at most. A worker's request frame also holds
/// the folder's selection, which can leave less room.
pub const MAX_ASK_BYTES: usize = 32 * 1024;

/// `questions` in their order, in batches of at most `most` and of `room`
/// encoded bytes, and the ones that no batch holds.
#[allow(clippy::type_complexity)]
pub fn batches<T: Serialize>(
    questions: Vec<T>,
    most: usize,
    room: usize,
) -> Result<(Vec<Vec<T>>, Vec<T>)> {
    let (mut batches, mut unsent): (Vec<Vec<T>>, _) = (Vec::new(), Vec::new());
    let mut bytes = 0;
    for question in questions {
        let size = serde_json::to_vec(&question)?.len() + 1;
        if size > room {
            unsent.push(question);
            continue;
        }
        match batches.last_mut() {
            Some(batch) if batch.len() < most && bytes + size <= room => {
                bytes += size;
                batch.push(question);
            }
            _ => {
                bytes = size;
                batches.push(vec![question]);
            }
        }
    }
    Ok((batches, unsent))
}

/// One admitted definition.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DefinitionSite {
    /// A `symbol` subject whose locator is the definition's range and whose
    /// name is the indexed name, or a `document_part` that defines a phrase
    /// or a requirement ID. A cell of a worksheet is named by its address.
    pub subject: Subject,
    /// The phrase or the requirement ID that a passage defines.
    pub phrase: Option<String>,
    pub file_role: FileRole,
    pub language: String,
    /// The definition's range in the indexed source, at a pinned revision.
    pub citation: EvidenceCitation,
    /// Every written guard under which the definition exists, outermost
    /// first, such as a feature gate or a conditional declaration. Each is
    /// in the definition's file.
    pub guards: Vec<Guard>,
    /// False when a guard could not be read completely.
    pub guards_complete: bool,
    /// A field, a constant or a local variable that the source declares and
    /// the index does not hold as a definition. It stands in only for a name
    /// that no indexed definition has.
    pub declared: bool,
    /// Cells that a comment directly above the definition, or inside it,
    /// names literally by file, sheet and cell.
    pub cited_cells: Vec<CitedCells>,
}

/// A literal reference to cells, such as `Payments.xlsx cell Payouts!D18`.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CitedCells {
    /// The workbook as the comment writes it, with `/` between its folders.
    pub file: String,
    pub sheet: String,
    /// One cell, in canonical spelling.
    pub cell: String,
    /// The lines of the comment, from the workbook to the cell.
    pub start_line: usize,
    pub end_line: usize,
}

impl CitedCells {
    /// Whether `path` ends with the written path, folder by folder. Letter case
    /// does not count, and `.` and `..` at its start say nothing here.
    pub fn may_name(&self, path: &str) -> bool {
        let written = || {
            self.file
                .split('/')
                .skip_while(|part| matches!(*part, "" | "." | ".."))
        };
        written().next().is_some()
            && path.split('/').count() >= written().count()
            && path
                .rsplit('/')
                .zip(written().collect::<Vec<_>>().into_iter().rev())
                .all(|(held, named)| held.to_lowercase() == named.to_lowercase())
    }
}

/// An admitted file that a comment's written workbook could name.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CitedFile {
    /// As [`CitedCells::file`] writes it.
    pub file: String,
    pub at: Location,
}

/// One admitted, cited span.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LineSite {
    /// The innermost enclosing definition, or the file when there is none.
    /// Its `at` is the cited file.
    pub subject: Subject,
    /// The enclosing definition itself, with its own range and guards, when
    /// `subject` is a definition.
    pub definition: Option<Box<DefinitionSite>>,
    pub file_role: FileRole,
    pub language: String,
    /// The cited use.
    pub citation: EvidenceCitation,
}

/// What the syntax facts say a reference does. A worker never derives a kind
/// from line text: without a syntax fact a reference is a mention.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum UseKind {
    Assignment,
    Read,
    Call,
    Import,
    /// An assertion whose asserted expression contains the reference.
    Assertion,
    /// A name in a comment, a string, a heading or any other text.
    Mention,
    /// Document definition text for the name, such as `name: text`.
    DocumentDefinition,
}

/// What positive evidence ties a written name to.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub enum Binding {
    /// One admitted definition.
    Bound(Box<DefinitionSite>),
    /// The one definition of this name in an authorized file that the selection
    /// excludes, as the import or the path at the use says. A file that the
    /// caller may not know is never reported this way.
    Outside,
    /// Something that is not an indexed definition: a local, a parameter or
    /// a library item.
    Elsewhere,
    /// The cell that the target's own comment names in `file`, as it writes
    /// it. It binds when exactly one file of the selection has that path.
    CitedCells { file: String },
    /// A member of a value whose type is not known. A call of it is unproven,
    /// and one that no definition of the selection has the name of has no
    /// candidates either.
    Member,
    /// No positive evidence. A spelling match alone is unproven.
    Unproven,
}

/// One written guard that encloses a reference or a definition, outermost
/// first.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Guard {
    /// The complete condition, as written, without its keyword.
    pub expression: String,
    /// The guarded item applies when the expression is false: an `else`
    /// branch, an earlier branch of an `else if` chain, or `unless`.
    pub negated: bool,
    /// Where the guard is written, in the guarded item's file.
    pub citation: EvidenceCitation,
}

/// One admitted reference to a name.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Reference {
    pub site: LineSite,
    pub kind: UseKind,
    /// The name as written, with any qualifier. A method receiver is not a
    /// qualifier.
    pub written: String,
    pub binding: Binding,
    /// The place in the target's file that makes the link, when the use itself
    /// does not: the comment that names a cell.
    pub link: Option<EvidenceCitation>,
    /// The output field identity (format and field) that the reference
    /// writes or reads, when the source proves one.
    pub field: Option<String>,
    /// Every written guard that encloses the use in its file, outermost
    /// first, including one on an enclosing definition.
    pub guards: Vec<Guard>,
    /// False when a guard could not be read completely.
    pub guards_complete: bool,
}

/// A bounded lookup. `complete` is false when a bound or a deadline cut it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Found<T> {
    pub items: Vec<T>,
    pub complete: bool,
}

impl<T> Found<T> {
    /// What a lookup that did not run says.
    pub fn cut() -> Self {
        Self {
            items: Vec::new(),
            complete: false,
        }
    }
}

/// The admitted definitions of one written name.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Definitions {
    /// In index, root, path and line order.
    pub inside: Vec<DefinitionSite>,
    /// False when the written name also has modules that only the ends of the
    /// files' paths agree with. Each definition is then a candidate.
    pub proven: bool,
    pub complete: bool,
    /// Asked only when nothing is inside. A file the caller may not know never
    /// shows here.
    pub outside: PlacesOutside,
}

/// How many definitions in the authorized files that the selection excludes
/// have the whole written name. Only the sum over every folder says that there
/// is one.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PlacesOutside {
    None,
    One,
    Several,
    /// Nobody looked, or not everywhere.
    Unproven,
}

impl PlacesOutside {
    pub fn of(count: usize) -> Self {
        match count {
            0 => Self::None,
            1 => Self::One,
            _ => Self::Several,
        }
    }

    /// The places of two folders.
    pub fn and(self, other: Self) -> Self {
        match (self, other) {
            (Self::None, known) | (known, Self::None) => known,
            (Self::Unproven, _) | (_, Self::Unproven) => Self::Unproven,
            _ => Self::Several,
        }
    }
}

impl Definitions {
    /// What a lookup that did not run says.
    pub fn cut() -> Self {
        Self {
            inside: Vec::new(),
            proven: true,
            complete: false,
            outside: PlacesOutside::Unproven,
        }
    }
}

/// What an indexed path names in one folder.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub enum PathMatch {
    /// Not indexed in the selection, or only in a member the caller may not
    /// know.
    Absent,
    /// Indexed only in an authorized member that the selection excludes.
    Outside,
    /// The same at more than one place of this folder, which names none.
    OutsideTwice,
    /// Indexed in more than one admitted member or root.
    Copies,
    /// The lookup ended before it knew which file has the path.
    Cut,
    /// The one admitted file: the definition enclosing the line, or its
    /// outermost definitions in file order. Several definitions that share the
    /// line are all given. A cut says that the file is known and its
    /// definitions are not.
    Found(Found<DefinitionSite>),
    /// One admitted line-based file matched, and the requested line is past its end.
    LineOutOfRange { path: String, total_lines: u64 },
}

/// What owns a file.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub enum ComponentOwner {
    /// The directory of the nearest manifest that names a component.
    Component(Location),
    /// No manifest of the selection settles it.
    Unsettled,
    /// The lookup ended before it knew.
    Cut,
}

/// One question to one folder.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub enum MapLookup {
    /// Definitions whose qualified name ends with `written`, segment by
    /// segment. For a phrase or a requirement ID, the passages that define it.
    Definitions { written: String, max: u32 },
    /// What an indexed path, or `path:line`, names.
    Path {
        path: String,
        line: Option<usize>,
        max: u32,
    },
    /// References whose written name could name `target`, outside its own
    /// definition. A value written in the declaration itself is an
    /// assignment.
    References {
        target: Box<DefinitionSite>,
        max: u32,
    },
    /// Every call site written inside one definition of this folder.
    Calls {
        definition: Box<DefinitionSite>,
        max: u32,
    },
    /// The component that owns a file of this folder.
    Component { at: Location },
}

/// The first admitted renamed import (or local export alias) found in one
/// folder for a target, together with whether its binding to the target was
/// proven (`bound == true`) or unproven (`bound == false`).
///
/// Ordered so a proven binding (`bound == true`) sorts before an unproven one,
/// then by location (index, source folder, path) and line.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MemberRenamedImport {
    pub bound: bool,
    pub at: Location,
    pub line: u64,
}

impl Ord for MemberRenamedImport {
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        (!self.bound, &self.at, self.line).cmp(&(!other.bound, &other.at, other.line))
    }
}

impl PartialOrd for MemberRenamedImport {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}

impl MemberRenamedImport {
    /// Keep the earlier site in `slot` under [`Ord`] (bound before unproven,
    /// then earliest location and line).
    pub fn keep_earlier(slot: &mut Option<Self>, candidate: Self) {
        if slot.as_ref().is_none_or(|current| &candidate < current) {
            *slot = Some(candidate);
        }
    }
}

/// The answer to one [`MapLookup`], of the same kind.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub enum MapEvidence {
    Definitions(Definitions),
    Path(PathMatch),
    References {
        found: Found<Reference>,
        /// Admitted files that a workbook of the target's comment could name,
        /// at most two for each one, in order.
        cited: Vec<CitedFile>,
        /// True when an admitted file imports (or may import) the target under
        /// another name whose uses are not followed, or exports the target
        /// under a local alias in its defining file.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        renamed_import: bool,
        /// True when at least one such renamed import lies in an admitted test
        /// file.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        renamed_import_in_test: bool,
        /// First admitted renamed import in this folder, preferring a bound
        /// import over an unproven one, then ordered by location and line.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        renamed_import_site: Option<MemberRenamedImport>,
    },
    Calls(Found<Reference>),
    Component(ComponentOwner),
}

/// One batch for one folder: lookups, then live checks of files that the page
/// cites.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MemberMapAsk {
    pub lookups: Vec<MapLookup>,
    pub checks: Vec<Location>,
}

/// The answers in the order of the questions. A question that the time or the
/// reply's size did not reach is answered as cut, so nothing is ever left out
/// silently.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MemberMap {
    pub answers: Vec<MapEvidence>,
    pub verification: Vec<CitedSource>,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::identity::Incarnation;
    use crate::index_catalog::{IndexId, SourceRootId};

    fn loc(index_byte: u8, path: &str) -> Location {
        Location {
            index_id: IndexId::from_identity(Incarnation::from_bytes([index_byte; 16])),
            source_root_id: SourceRootId::from_identity(Incarnation::from_bytes([0x01; 16])),
            path: path.to_owned(),
        }
    }

    #[test]
    fn member_renamed_import_orders_bound_before_unproven_then_location_and_line() {
        let bound_later = MemberRenamedImport {
            bound: true,
            at: loc(2, "z.py"),
            line: 99,
        };
        let unproven_earlier = MemberRenamedImport {
            bound: false,
            at: loc(1, "a.py"),
            line: 1,
        };
        let bound_earlier = MemberRenamedImport {
            bound: true,
            at: loc(2, "z.py"),
            line: 10,
        };
        assert!(bound_earlier < bound_later);
        assert!(bound_later < unproven_earlier);

        let mut slot = None;
        MemberRenamedImport::keep_earlier(&mut slot, unproven_earlier);
        MemberRenamedImport::keep_earlier(&mut slot, bound_later);
        MemberRenamedImport::keep_earlier(&mut slot, bound_earlier.clone());
        assert_eq!(slot, Some(bound_earlier));
    }
}
