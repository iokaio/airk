// SPDX-License-Identifier: Apache-2.0
//! Map change rules against hand-written evidence.
//!
//! The fixture stands in for the evidence seam over one canonical resolved
//! selection. Each file declares its definitions and every reference by hand:
//! the syntax kind, the name as written, what positive evidence binds it to,
//! its output field identity and its written guards. The source lines appear
//! in comments only. The fixture admits members, roots and paths before it
//! counts or caps anything, and finds references by the spelling of their
//! last segment, as a posting list would. Every expected value below was
//! worked out by hand from these declarations.
use super::rules::{MapAnswer, Ownership, SelectionEvidence, map_change};
use airk_core::{
    DocumentLocation,
    agent_assist::FileRole,
    change_map::{
        ChangeMapRequest, ChangeRole, ChangeSubject, Relationship, Support,
        member::{
            Binding, DefinitionSite, Definitions, Found, Guard, LineSite, PathMatch, Reference,
            UseKind,
        },
    },
    evidence_reference::reference_to,
    evidence_report::EvidenceCitation,
    location_selection::Location,
    project_profile::{RelationshipFocus, Subject, SubjectKind},
    result_page::{ResultCategory, ResultFilters, ResultOrder, ResultTotal},
};
use anyhow::Result;
use serde_json::{Value, json};

const EXPORTER: &str = "idx_11111111111111111111111111111111";
const EXPORTER_ROOT: &str = "src_33333333333333333333333333333333";
const IMPORTER: &str = "idx_22222222222222222222222222222222";
const IMPORTER_ROOT: &str = "src_44444444444444444444444444444444";
/// A member the caller may not know.
const DENIED: &str = "idx_77777777777777777777777777777777";
const DENIED_ROOT: &str = "src_88888888888888888888888888888888";
const REVISION: &str = "airk-r1:44444444444444444444444444444444:7:5555555555555555555555555555555555555555555555555555555555555555";
/// A revision the selection did not pin.
const STALE: &str = "airk-r1:44444444444444444444444444444444:8:5555555555555555555555555555555555555555555555555555555555555555";
const HASH: &str = "6666666666666666666666666666666666666666666666666666666666666666";
const WRITER_REF: &str = "ref_AREREREREREREREREREREREzMzMzMzMzMzMzMzMzMzMzZmZmZmZmZmZmZmZmZmZmZmZmZmZmZmZmZmZmZmZmZmYKc3JjL2Nzdi5ycwAGBgC-61C7he7OIw";
const MODEL_REF: &str = "ref_AREREREREREREREREREREREzMzMzMzMzMzMzMzMzMzMzZmZmZmZmZmZmZmZmZmZmZmZmZmZmZmZmZmZmZmZmZmYMc3JjL21vZGVsLnJzAAMDAAcwdm8I7P0C";
/// The CSV column that the exporter writes and the importer reads.
const CSV_FIELD: &str = "payout-csv:settlement_date";

#[derive(Clone)]
enum Binds {
    /// Positive evidence ties the name to the definition with this ID.
    To(&'static str),
    Elsewhere,
    /// A member of a value of unknown type, with a name that the selection
    /// does not define.
    Member,
    Unproven,
}

#[derive(Clone)]
struct Use {
    line: usize,
    kind: UseKind,
    written: &'static str,
    binds: Binds,
    field: Option<&'static str>,
    /// Line, expression and polarity, outermost first.
    guards: Vec<(usize, &'static str, bool)>,
    complete: bool,
}

fn r(line: usize, kind: UseKind, written: &'static str, binds: Binds) -> Use {
    Use {
        line,
        kind,
        written,
        binds,
        field: None,
        guards: Vec::new(),
        complete: true,
    }
}

impl Use {
    fn field(mut self, field: &'static str) -> Self {
        self.field = Some(field);
        self
    }

    fn guard(mut self, line: usize, expression: &'static str, negated: bool) -> Self {
        self.guards.push((line, expression, negated));
        self
    }

    fn incomplete(mut self) -> Self {
        self.complete = false;
        self
    }
}

#[derive(Clone)]
struct Def {
    id: &'static str,
    /// The qualified name.
    name: &'static str,
    start: usize,
    end: usize,
    /// Line, expression and polarity of each guard under which the
    /// definition exists, outermost first.
    guards: Vec<(usize, &'static str, bool)>,
    complete: bool,
}

fn def(id: &'static str, name: &'static str, start: usize, end: usize) -> Def {
    Def {
        id,
        name,
        start,
        end,
        guards: Vec::new(),
        complete: true,
    }
}

impl Def {
    fn guard(mut self, line: usize, expression: &'static str, negated: bool) -> Self {
        self.guards.push((line, expression, negated));
        self
    }

    fn incomplete(mut self) -> Self {
        self.complete = false;
        self
    }
}

#[derive(Clone)]
struct File {
    at: Location,
    role: FileRole,
    language: &'static str,
    defs: Vec<Def>,
    uses: Vec<Use>,
}

fn location(index: &str, path: &str) -> Location {
    let root = match index {
        EXPORTER => EXPORTER_ROOT,
        IMPORTER => IMPORTER_ROOT,
        _ => DENIED_ROOT,
    };
    serde_json::from_value(json!({"index_id": index, "source_root_id": root, "path": path}))
        .expect("fixture location")
}

fn file(index: &str, path: &str, role: FileRole, defs: Vec<Def>, uses: Vec<Use>) -> File {
    let language = if path.ends_with(".py") {
        "python"
    } else if path.ends_with(".md") {
        "markdown"
    } else {
        "rust"
    };
    File {
        at: location(index, path),
        role,
        language,
        defs,
        uses,
    }
}

fn leak(text: String) -> &'static str {
    Box::leak(text.into_boxed_str())
}

fn segments(name: &str) -> Vec<String> {
    name.replace("::", ".")
        .split('.')
        .map(str::to_owned)
        .collect()
}

fn terminal(name: &str) -> String {
    segments(name).pop().unwrap_or_default()
}

/// The selection and what the caller may know about the rest.
#[derive(Clone)]
struct Fixture {
    files: Vec<File>,
    /// Admitted members, less `exclude`.
    include: Vec<&'static str>,
    exclude: Vec<(&'static str, &'static str)>,
    /// Members the caller may know without selecting them.
    known: Vec<&'static str>,
    /// Pinned component evidence per member. A member without it is unproven.
    components: Vec<(&'static str, &'static str)>,
    /// Paths whose citations carry a revision the selection did not pin.
    stale: Vec<&'static str>,
    /// A faulty seam that returns references outside the selection.
    leak: bool,
    /// Written names whose definition lookup a deadline stops before it
    /// returns anything.
    deadline: Vec<&'static str>,
    /// The lookup of a file's component is cut.
    components_cut: bool,
}

fn selection(files: Vec<File>, include: &[&'static str]) -> Fixture {
    Fixture {
        files,
        include: include.to_vec(),
        exclude: Vec::new(),
        known: Vec::new(),
        components: vec![(EXPORTER, "exporter"), (IMPORTER, "importer")],
        stale: Vec::new(),
        leak: false,
        deadline: Vec::new(),
        components_cut: false,
    }
}

type FileKey = (String, String, Vec<String>);

fn file_key(at: &Location) -> FileKey {
    (
        at.index_id.to_string(),
        serde_json::to_string(&at.source_root_id).unwrap_or_default(),
        at.path.split('/').map(str::to_owned).collect(),
    )
}

impl Fixture {
    fn admitted(&self, at: &Location) -> bool {
        let index = at.index_id.to_string();
        let under = |prefix: &str| at.path == prefix || at.path.starts_with(&format!("{prefix}/"));
        self.include.contains(&index.as_str())
            && !self
                .exclude
                .iter()
                .any(|(member, prefix)| *member == index && under(prefix))
    }

    fn known_member(&self, at: &Location) -> bool {
        let index = at.index_id.to_string();
        self.include.contains(&index.as_str()) || self.known.contains(&index.as_str())
    }

    fn citation(&self, at: &Location, start: usize, end: usize) -> EvidenceCitation {
        let revision = if self.stale.contains(&at.path.as_str()) {
            STALE
        } else {
            REVISION
        };
        serde_json::from_value(json!({
            "at": at,
            "revision": revision,
            "content_hash": HASH,
            "location": {"Lines": {"start": start, "end": end}},
        }))
        .expect("fixture citation")
    }

    fn sorted(&self) -> Vec<&File> {
        let mut files: Vec<&File> = self.files.iter().collect();
        files.sort_by_key(|file| file_key(&file.at));
        files
    }

    fn definition(&self, file: &File, definition: &Def) -> DefinitionSite {
        DefinitionSite {
            subject: Subject {
                kind: SubjectKind::Symbol,
                at: file.at.clone(),
                location: Some(DocumentLocation::Lines {
                    start: definition.start,
                    end: definition.end,
                }),
                name: terminal(definition.name),
            },
            phrase: None,
            file_role: file.role,
            language: file.language.to_owned(),
            citation: self.citation(&file.at, definition.start, definition.end),
            guards: self.guards(&file.at, &definition.guards),
            guards_complete: definition.complete,
            declared: false,
            cited_cells: Vec::new(),
        }
    }

    fn guards(&self, at: &Location, guards: &[(usize, &'static str, bool)]) -> Vec<Guard> {
        guards
            .iter()
            .map(|&(line, expression, negated)| Guard {
                expression: expression.to_owned(),
                negated,
                citation: self.citation(at, line, line),
            })
            .collect()
    }

    fn site(&self, file: &File, line: usize) -> LineSite {
        let enclosing = file
            .defs
            .iter()
            .filter(|definition| definition.start <= line && line <= definition.end)
            .min_by_key(|definition| definition.end - definition.start);
        match enclosing {
            Some(definition) => {
                let site = self.definition(file, definition);
                LineSite {
                    subject: site.subject.clone(),
                    definition: Some(Box::new(site)),
                    file_role: file.role,
                    language: file.language.to_owned(),
                    citation: self.citation(&file.at, line, line),
                }
            }
            None => LineSite {
                subject: Subject {
                    kind: SubjectKind::File,
                    at: file.at.clone(),
                    location: None,
                    name: file
                        .at
                        .path
                        .rsplit('/')
                        .next()
                        .unwrap_or_default()
                        .to_owned(),
                },
                definition: None,
                file_role: file.role,
                language: file.language.to_owned(),
                citation: self.citation(&file.at, line, line),
            },
        }
    }

    fn binding(&self, binds: &Binds) -> Binding {
        match binds {
            Binds::Elsewhere => Binding::Elsewhere,
            Binds::Member => Binding::Member,
            Binds::Unproven => Binding::Unproven,
            Binds::To(id) => {
                let found = self.files.iter().find_map(|file| {
                    file.defs
                        .iter()
                        .find(|definition| definition.id == *id)
                        .map(|definition| (file, definition))
                });
                match found {
                    Some((file, definition)) if self.admitted(&file.at) => {
                        Binding::Bound(Box::new(self.definition(file, definition)))
                    }
                    Some((file, _)) if self.known_member(&file.at) => Binding::Outside,
                    // A definition the caller may not know reads as absent.
                    _ => Binding::Unproven,
                }
            }
        }
    }

    fn reference(&self, file: &File, reference: &Use) -> Reference {
        Reference {
            site: self.site(file, reference.line),
            kind: reference.kind,
            written: reference.written.to_owned(),
            binding: self.binding(&reference.binds),
            link: None,
            field: reference.field.map(str::to_owned),
            guards: self.guards(&file.at, &reference.guards),
            guards_complete: reference.complete,
        }
    }

    fn uses_in_order(file: &File) -> Vec<&Use> {
        let mut uses: Vec<&Use> = file.uses.iter().collect();
        uses.sort_by_key(|reference| reference.line);
        uses
    }
}

fn found<T>(mut items: Vec<T>, max: usize) -> Found<T> {
    let complete = items.len() <= max;
    items.truncate(max);
    Found { items, complete }
}

impl SelectionEvidence for Fixture {
    fn admits(&self, citation: &EvidenceCitation) -> bool {
        self.admitted(&citation.at)
            && serde_json::to_value(citation.revision).ok() == Some(json!(REVISION))
    }

    fn admits_location(&self, at: &Location) -> bool {
        self.admitted(at)
    }

    fn definitions(&mut self, written: &str, max: usize) -> Result<Definitions> {
        let wanted = segments(written);
        let mut inside = Vec::new();
        let mut places = 0;
        for file in self.sorted() {
            for definition in &file.defs {
                if !segments(definition.name).ends_with(&wanted) {
                    continue;
                }
                if self.admitted(&file.at) {
                    inside.push(self.definition(file, definition));
                } else if self.known_member(&file.at) {
                    places += 1;
                }
            }
        }
        let outside = airk_core::change_map::member::PlacesOutside::of(places);
        if self.deadline.contains(&written) {
            return Ok(Definitions {
                outside,
                ..Definitions::cut()
            });
        }
        let Found { items, complete } = found(inside, max);
        Ok(Definitions {
            inside: items,
            proven: true,
            complete,
            outside,
        })
    }

    fn path(&mut self, path: &str, line: Option<usize>, max: usize) -> Result<PathMatch> {
        let copies: Vec<&File> = self
            .sorted()
            .into_iter()
            .filter(|file| file.at.path == path && self.admitted(&file.at))
            .collect();
        let file = match copies.as_slice() {
            [] => {
                let outside = self.files.iter().any(|file| {
                    file.at.path == path && !self.admitted(&file.at) && self.known_member(&file.at)
                });
                return Ok(if outside {
                    PathMatch::Outside
                } else {
                    PathMatch::Absent
                });
            }
            [only] => *only,
            _ => return Ok(PathMatch::Copies),
        };
        let items: Vec<DefinitionSite> = match line {
            Some(line) => file
                .defs
                .iter()
                .filter(|definition| definition.start <= line && line <= definition.end)
                .min_by_key(|definition| definition.end - definition.start)
                .map(|definition| self.definition(file, definition))
                .into_iter()
                .collect(),
            None => file
                .defs
                .iter()
                .filter(|inner| {
                    !file.defs.iter().any(|outer| {
                        outer.start <= inner.start
                            && inner.end <= outer.end
                            && (outer.start, outer.end) != (inner.start, inner.end)
                    })
                })
                .map(|definition| self.definition(file, definition))
                .collect(),
        };
        Ok(PathMatch::Found(found(items, max)))
    }

    fn references_to(
        &mut self,
        target: &DefinitionSite,
        max: usize,
    ) -> Result<super::rules::FoundReferences> {
        let mut items = Vec::new();
        for file in self.sorted() {
            // Admission comes before the cap.
            if !self.leak && !self.admitted(&file.at) {
                continue;
            }
            for reference in Self::uses_in_order(file) {
                if terminal(reference.written) == target.subject.name {
                    items.push(self.reference(file, reference));
                }
            }
        }
        Ok(found(items, max).into())
    }

    fn calls_in(&mut self, definition: &DefinitionSite, max: usize) -> Result<Found<Reference>> {
        let Some(&DocumentLocation::Lines { start, end }) = definition.subject.location.as_ref()
        else {
            return Ok(found(Vec::new(), max));
        };
        let file = self
            .files
            .iter()
            .find(|file| file.at == definition.subject.at)
            .expect("the definition's file");
        let items = Self::uses_in_order(file)
            .into_iter()
            .filter(|reference| {
                reference.kind == UseKind::Call && start <= reference.line && reference.line <= end
            })
            .map(|reference| self.reference(file, reference))
            .collect();
        Ok(found(items, max))
    }

    fn same_component(&mut self, left: &Location, right: &Location) -> Result<Ownership> {
        if self.components_cut {
            return Ok(Ownership::Cut);
        }
        let component = |at: &Location| {
            let index = at.index_id.to_string();
            self.components
                .iter()
                .find(|(member, _)| *member == index)
                .map(|(_, component)| *component)
        };
        Ok(match (component(left), component(right)) {
            (Some(left), Some(right)) if left == right => Ownership::Same,
            (Some(_), Some(_)) => Ownership::Apart,
            _ => Ownership::Unproven,
        })
    }
}

// The Payments fixture.

fn model() -> File {
    // 1 pub struct PayoutRow {
    // 2     pub payout_id: String,
    // 3     pub settlement_date: String,
    // 4 }
    file(
        EXPORTER,
        "src/model.rs",
        FileRole::Source,
        vec![
            def("model.PayoutRow", "PayoutRow", 1, 4),
            def("model.payout_id", "PayoutRow::payout_id", 2, 2),
            def("model.settlement_date", "PayoutRow::settlement_date", 3, 3),
        ],
        Vec::new(),
    )
}

/// The one writer.
fn csv() -> File {
    // 1 use crate::model::PayoutRow;
    // 2
    // 3 pub fn write_payout_row(payout: &Payout) -> PayoutRow {
    // 4     let mut row = PayoutRow::default();
    // 5     row.payout_id = payout.id.clone();
    // 6     row.settlement_date = format_date(payout.submitted_at);
    // 7     row
    // 8 }
    // The CSV header binds the field to its column.
    file(
        EXPORTER,
        "src/csv.rs",
        FileRole::Source,
        vec![def("csv.write", "write_payout_row", 3, 8)],
        vec![
            r(
                1,
                UseKind::Import,
                "crate::model::PayoutRow",
                Binds::To("model.PayoutRow"),
            ),
            r(4, UseKind::Call, "PayoutRow::default", Binds::Elsewhere),
            r(
                5,
                UseKind::Assignment,
                "payout_id",
                Binds::To("model.payout_id"),
            ),
            r(5, UseKind::Call, "clone", Binds::Elsewhere),
            r(
                6,
                UseKind::Assignment,
                "settlement_date",
                Binds::To("model.settlement_date"),
            )
            .field(CSV_FIELD),
            r(
                6,
                UseKind::Call,
                "format_date",
                Binds::To("dates.format_date"),
            ),
            r(6, UseKind::Read, "submitted_at", Binds::Elsewhere),
        ],
    )
}

/// The reader in the writer's component.
fn report() -> File {
    // 1 pub fn render_summary(row: &PayoutRow) -> String {
    // 2     format!("{} settled {}", row.payout_id, row.settlement_date)
    // 3 }
    file(
        EXPORTER,
        "src/report.rs",
        FileRole::Source,
        vec![def("report.render", "render_summary", 1, 3)],
        vec![
            r(2, UseKind::Read, "payout_id", Binds::To("model.payout_id")),
            r(
                2,
                UseKind::Read,
                "settlement_date",
                Binds::To("model.settlement_date"),
            ),
        ],
    )
}

fn dates() -> File {
    // 1 pub fn format_date(value: Timestamp) -> String {
    // 2     value.to_rfc3339()
    // 3 }
    file(
        EXPORTER,
        "shared/dates.rs",
        FileRole::Source,
        vec![def("dates.format_date", "format_date", 1, 3)],
        vec![r(2, UseKind::Call, "to_rfc3339", Binds::Elsewhere)],
    )
}

fn check() -> File {
    // 1 from exporter import write_payout_row
    // 2
    // 3 def test_settlement_date_spelling():
    // 4     row = write_payout_row(sample_payout())
    // 5     assert row["settlement_date"] == "2026-01-02"
    // The asserted value is the column of a bound call to the writer, so the
    // assertion's expression is bound to the field.
    file(
        EXPORTER,
        "checks/test_csv_export.py",
        FileRole::Test,
        vec![def("check.test", "test_settlement_date_spelling", 3, 5)],
        vec![
            r(
                1,
                UseKind::Import,
                "exporter.write_payout_row",
                Binds::To("csv.write"),
            ),
            r(4, UseKind::Call, "write_payout_row", Binds::To("csv.write")),
            r(
                5,
                UseKind::Assertion,
                "settlement_date",
                Binds::To("model.settlement_date"),
            )
            .field(CSV_FIELD),
        ],
    )
}

/// The reader in another folder, which only shares the CSV column.
fn importer() -> File {
    // 1 pub fn parse_payout(record: &CsvRecord) -> Payout {
    // 2     let submitted = record.get("settlement_date");
    // 3     Payout::new(submitted)
    // 4 }
    file(
        IMPORTER,
        "src/payout.rs",
        FileRole::Source,
        vec![def("importer.parse", "parse_payout", 1, 4)],
        vec![
            r(2, UseKind::Read, "settlement_date", Binds::Unproven).field(CSV_FIELD),
            r(3, UseKind::Call, "Payout::new", Binds::Elsewhere),
        ],
    )
}

fn payments() -> Fixture {
    selection(
        vec![model(), csv(), report(), dates(), check(), importer()],
        &[EXPORTER, IMPORTER],
    )
}

fn request(subject: ChangeSubject) -> ChangeMapRequest {
    ChangeMapRequest {
        subject,
        focus: None,
        filters: ResultFilters::default(),
        order: ResultOrder::Best,
        limit: 4,
    }
}

fn target(text: &str) -> ChangeMapRequest {
    request(ChangeSubject::Target {
        target: text.to_owned(),
    })
}

fn change(text: &str) -> ChangeMapRequest {
    request(ChangeSubject::Change {
        change: text.to_owned(),
    })
}

fn focused(mut request: ChangeMapRequest, focus: RelationshipFocus) -> ChangeMapRequest {
    request.focus = Some(focus);
    request
}

fn folder(index: &str) -> &'static str {
    match index {
        EXPORTER => "exporter",
        IMPORTER => "importer",
        _ => "other",
    }
}

/// `role support basis folder:path:line`, one per relationship.
fn rows(answer: &MapAnswer) -> Vec<String> {
    answer
        .relationships
        .iter()
        .map(|row| {
            let value = serde_json::to_value(row).expect("relationship");
            let line = match row.citations.first().map(|citation| &citation.location) {
                Some(DocumentLocation::Lines { start, .. }) => format!(":{start}"),
                _ => String::new(),
            };
            format!(
                "{} {} {} {}:{}{line}",
                value["role"].as_str().unwrap_or_default(),
                value["support"].as_str().unwrap_or_default(),
                value["basis"].as_str().unwrap_or_default(),
                folder(&row.subject.at.index_id.to_string()),
                row.subject.at.path,
            )
        })
        .collect()
}

/// The tokens of both ends. `one_writer_and_two_readers` compares two of them
/// with values written by hand; elsewhere a token has to be the one of the
/// end's first citation.
fn ends(row: &Relationship) -> (Value, Value) {
    let token = |citations: &[EvidenceCitation]| json!(citations.first().and_then(reference_to));
    (token(&row.citations), token(&row.target_citations))
}

fn missing(answer: &MapAnswer) -> Value {
    serde_json::to_value(&answer.missing).expect("missing")
}

fn names(answer: &MapAnswer) -> Vec<String> {
    answer.rules.iter().map(|rule| rule.id.clone()).collect()
}

fn conditions(answer: &MapAnswer) -> Vec<Option<String>> {
    answer
        .relationships
        .iter()
        .map(|row| row.condition.clone())
        .collect()
}

/// The start lines cited at the subject's end of each relationship.
fn cited_lines(citations: &[EvidenceCitation]) -> Vec<usize> {
    citations
        .iter()
        .filter_map(|citation| match citation.location {
            DocumentLocation::Lines { start, .. } => Some(start),
            _ => None,
        })
        .collect()
}

fn at_json(index: &str, path: &str) -> Value {
    let root = match index {
        EXPORTER => EXPORTER_ROOT,
        IMPORTER => IMPORTER_ROOT,
        _ => DENIED_ROOT,
    };
    json!({"index_id": index, "source_root_id": root, "path": path})
}

fn cite_json(index: &str, path: &str, line: usize) -> Value {
    span_json(index, path, line, line)
}

fn span_json(index: &str, path: &str, start: usize, end: usize) -> Value {
    json!({
        "at": at_json(index, path),
        "revision": REVISION,
        "content_hash": HASH,
        "location": {"Lines": {"start": start, "end": end}}
    })
}

fn has_gap(answer: &MapAnswer, entry: &Value) -> bool {
    missing(answer)
        .as_array()
        .is_some_and(|entries| entries.contains(entry))
}

fn symbol_json(index: &str, path: &str, start: usize, end: usize, name: &str) -> Value {
    json!({
        "kind": "symbol",
        "at": at_json(index, path),
        "location": {"Lines": {"start": start, "end": end}},
        "name": name
    })
}

const MAP_RULE_IDS: [&str; 12] = [
    "map.assignment",
    "map.binding",
    "map.call",
    "map.configuration",
    "map.definition",
    "map.document",
    "map.order",
    "map.reader",
    "map.shared-field",
    "map.target",
    "map.test-assertion",
    "map.unproven-consumer",
];
const TRACE_RULE_IDS: [&str; 5] = [
    "map.binding",
    "map.definition",
    "map.order",
    "map.target",
    "map.trace",
];
const ABSTAINED_RULE_IDS: [&str; 2] = ["map.order", "map.target"];

#[test]
fn one_writer_and_two_readers() -> Result<()> {
    let answer = map_change(
        &change("Write the bank posting date into settlement_date"),
        &mut payments(),
    )?;

    assert_eq!(answer.targets.len(), 1);
    assert_eq!(answer.targets[0].name, "settlement_date");
    assert_eq!(answer.targets[0].at.path, "src/model.rs");
    // One per role first, strongest first; the unknown compatibility last,
    // anchored at the writer it is about.
    assert_eq!(
        rows(&answer),
        [
            "edit_site definition observed exporter:src/model.rs:3",
            "test source_check observed exporter:checks/test_csv_export.py:5",
            "possible_consumer read observed exporter:src/report.rs:2",
            "edit_site assignment observed exporter:src/csv.rs:6",
            "possible_consumer shared_field inferred importer:src/payout.rs:2",
            "compatibility missing unknown exporter:src/csv.rs:6",
        ]
    );
    assert_eq!(answer.total, ResultTotal::Exact { count: 6 });
    assert!(answer.stable);
    assert_eq!(
        missing(&answer),
        json!([
            {"gap": "no_supporting_evidence", "evidence": "end_to_end_test", "check": "end_to_end_test"},
            {"gap": "no_supporting_evidence", "evidence": "requirement", "check": "requirement_review"}
        ])
    );

    // The writer's edge: an observed assignment, cited at both ends.
    let writer = serde_json::to_value(&answer.relationships[3])?;
    assert_eq!(writer["relation"], "produces");
    assert_eq!(writer["subject"]["name"], "write_payout_row");
    assert_eq!(
        writer["target"],
        json!({"state": "resolved", "subject": symbol_json(EXPORTER, "src/model.rs", 3, 3, "settlement_date")})
    );
    assert_eq!(
        writer["citations"],
        json!([cite_json(EXPORTER, "src/csv.rs", 6)])
    );
    assert_eq!(
        writer["target_citations"],
        json!([cite_json(EXPORTER, "src/model.rs", 3)])
    );
    // `map writer` and `map model` of `scripts/dev/read_vectors.py`.
    assert_eq!(writer["ref"], WRITER_REF);
    assert_eq!(writer["target_ref"], MODEL_REF);
    assert_eq!(writer["condition"], Value::Null);

    // The test was read, not run.
    let test = serde_json::to_value(&answer.relationships[1])?;
    assert_eq!(test["relation"], "tests");
    assert_eq!(
        test["rule"],
        json!({"id": "map.test-assertion", "version": 1})
    );

    // The exact second page.
    let second = answer.page(4, 4)?;
    let (shared, open) = (
        ends(&second.relationships[0]),
        ends(&second.relationships[1]),
    );
    assert!(shared.0.is_string() && shared.1.is_string());
    assert!(open.0.is_string() && open.1.is_null());
    assert_eq!(
        serde_json::to_value(&second.relationships)?,
        json!([
            {
                "role": "possible_consumer",
                "support": "shared_field",
                "basis": "inferred",
                "subject": symbol_json(IMPORTER, "src/payout.rs", 1, 4, "parse_payout"),
                "relation": "consumes",
                "target": {"state": "resolved", "subject": symbol_json(EXPORTER, "src/csv.rs", 3, 8, "write_payout_row")},
                "condition": null,
                "rule": {"id": "map.shared-field", "version": 1},
                "citations": [cite_json(IMPORTER, "src/payout.rs", 2)],
                "target_citations": [cite_json(EXPORTER, "src/csv.rs", 6)],
                "ref": shared.0,
                "target_ref": shared.1,
                "missing": []
            },
            {
                "role": "compatibility",
                "support": "missing",
                "basis": "unknown",
                "subject": symbol_json(EXPORTER, "src/csv.rs", 3, 8, "write_payout_row"),
                "relation": "produces",
                "target": {"state": "unresolved", "written": "settlement_date"},
                "condition": null,
                "rule": {"id": "map.unproven-consumer", "version": 1},
                "citations": [cite_json(EXPORTER, "src/csv.rs", 6)],
                "target_citations": [],
                "ref": open.0,
                "target_ref": open.1,
                "missing": [{"gap": "no_supporting_evidence", "evidence": "end_to_end_test", "check": "end_to_end_test"}]
            }
        ])
    );
    assert_eq!(second.total, ResultTotal::Exact { count: 6 });
    assert!(answer.continues(0, 4));
    assert!(!answer.continues(4, 4));
    assert_eq!(answer.page(0, 4)?.relationships, answer.relationships[..4]);

    // Every rule that ran is bound, whether or not it kept a row.
    assert_eq!(names(&answer), MAP_RULE_IDS);
    assert_eq!(
        answer.version_names(),
        [
            "airk.map.assignment/1",
            "airk.map.binding/2",
            "airk.map.call/1",
            "airk.map.configuration/1",
            "airk.map.definition/1",
            "airk.map.document/1",
            "airk.map.order/1",
            "airk.map.reader/1",
            "airk.map.shared-field/1",
            "airk.map.target/2",
            "airk.map.test-assertion/1",
            "airk.map.unproven-consumer/1",
        ]
    );
    Ok(())
}

fn without_importer() -> Fixture {
    selection(
        vec![model(), csv(), report(), dates(), check()],
        &[EXPORTER],
    )
}

#[test]
fn a_missing_importer_stays_unknown() -> Result<()> {
    // The writer and its local reader are unchanged; only the importer is
    // missing. The local read does not settle the CSV consumer.
    let answer = map_change(&target("settlement_date"), &mut without_importer())?;
    assert_eq!(
        rows(&answer),
        [
            "edit_site definition observed exporter:src/model.rs:3",
            "test source_check observed exporter:checks/test_csv_export.py:5",
            "possible_consumer read observed exporter:src/report.rs:2",
            "edit_site assignment observed exporter:src/csv.rs:6",
            "compatibility missing unknown exporter:src/csv.rs:6",
        ]
    );
    let open = serde_json::to_value(&answer.relationships[4])?;
    assert_eq!(
        open["citations"],
        json!([cite_json(EXPORTER, "src/csv.rs", 6)])
    );
    assert_eq!(open["target_citations"], json!([]));
    assert_eq!(
        open["target"],
        json!({"state": "unresolved", "written": "settlement_date"})
    );
    assert_eq!(
        open["missing"],
        json!([{"gap": "no_supporting_evidence", "evidence": "consumer", "check": "consumer_check"}])
    );
    let consumer_and_requirement = json!([
        {"gap": "no_supporting_evidence", "evidence": "consumer", "check": "consumer_check"},
        {"gap": "no_supporting_evidence", "evidence": "requirement", "check": "requirement_review"}
    ]);
    assert_eq!(missing(&answer), consumer_and_requirement);
    assert_eq!(answer.total, ResultTotal::Exact { count: 5 });

    // A page without the row still carries the gap.
    assert_eq!(
        serde_json::to_value(&answer.page(0, 1)?.missing)?,
        consumer_and_requirement
    );

    // A filter that hides the row keeps the gap.
    let mut tests_only = target("settlement_date");
    tests_only.filters.exclude_categories = vec![ResultCategory::Code];
    let filtered = map_change(&tests_only, &mut without_importer())?;
    assert_eq!(
        rows(&filtered),
        ["test source_check observed exporter:checks/test_csv_export.py:5"]
    );
    assert_eq!(filtered.filtered.hidden, 4);
    assert_eq!(
        filtered.filtered.roles,
        [
            ChangeRole::EditSite,
            ChangeRole::PossibleConsumer,
            ChangeRole::Compatibility
        ]
    );
    assert_eq!(missing(&filtered), consumer_and_requirement);
    assert_eq!(names(&filtered), MAP_RULE_IDS);

    // So does a focus that leaves it out.
    let focus = map_change(
        &focused(target("settlement_date"), RelationshipFocus::Tests),
        &mut without_importer(),
    )?;
    assert_eq!(
        rows(&focus),
        ["test source_check observed exporter:checks/test_csv_export.py:5"]
    );
    assert_eq!(
        missing(&focus),
        json!([{"gap": "no_supporting_evidence", "evidence": "consumer", "check": "consumer_check"}])
    );

    // An importer the caller may not know, or one the selection excludes,
    // gives the same answer as none, and is never named.
    let mut denied = without_importer();
    denied.files.push(importer());
    let mut excluded = denied.clone();
    excluded.known.push(IMPORTER);
    for mut fixture in [denied, excluded] {
        let other = map_change(&target("settlement_date"), &mut fixture)?;
        assert_eq!(other, answer);
        let text = serde_json::to_string(&other.page(0, 32)?)?;
        assert!(
            !text.contains(IMPORTER)
                && !text.contains("payout.rs")
                && !text.contains("parse_payout")
        );
    }
    Ok(())
}

/// The rows that are known stay, but a map whose component lookup was cut is
/// neither complete nor paged.
#[test]
fn a_component_that_was_cut_leaves_the_total_open() -> Result<()> {
    let whole = map_change(&target("settlement_date"), &mut payments())?;
    assert!(whole.stable);
    let mut cut = payments();
    cut.components_cut = true;
    let cut = map_change(&target("settlement_date"), &mut cut)?;
    assert!(!cut.stable && !cut.relationships.is_empty());
    assert_eq!(
        cut.total,
        ResultTotal::AtLeast {
            count: cut.relationships.len() as u64
        }
    );
    assert!(has_gap(
        &cut,
        &json!({"gap": "budget", "evidence": "coverage", "check": "narrow_request"})
    ));
    Ok(())
}

/// A call on a value of unknown type ends a trace too, although nothing of the
/// selection has its name. The map says that the call stays open, without a row.
#[test]
fn a_call_on_an_unknown_value_leaves_no_only_step() -> Result<()> {
    // 1 fn run(thing: impl Any) {
    // 2     known();
    // 3     thing.resolve();
    // 4 }
    let files = |receiver: Binds| {
        vec![
            file(
                EXPORTER,
                "src/run.rs",
                FileRole::Source,
                vec![def("run", "run", 1, 4)],
                vec![
                    r(2, UseKind::Call, "known", Binds::To("known")),
                    r(3, UseKind::Call, "resolve", receiver),
                ],
            ),
            file(
                EXPORTER,
                "src/known.rs",
                FileRole::Source,
                vec![def("known", "known", 1, 1)],
                Vec::new(),
            ),
        ]
    };
    let run = |request: &ChangeMapRequest, receiver| {
        map_change(request, &mut selection(files(receiver), &[EXPORTER]))
    };
    let start = "edit_site definition observed exporter:src/run.rs:1";
    let step = "edit_site call observed exporter:src/run.rs:2";
    let traced = run(&trace("run"), Binds::Member)?;
    assert_eq!(rows(&traced), [start]);
    assert_eq!(
        missing(&traced),
        json!([{"gap": "no_supporting_evidence", "evidence": "trace_step", "check": "read_source"}])
    );
    // A call that is known to be elsewhere hides nothing.
    assert_eq!(rows(&run(&trace("run"), Binds::Elsewhere)?), [start, step]);

    let open =
        json!({"gap": "no_supporting_evidence", "evidence": "binding", "check": "read_source"});
    let mapped = run(&target("run"), Binds::Member)?;
    let settled = run(&target("run"), Binds::Elsewhere)?;
    assert_eq!(rows(&mapped), rows(&settled));
    assert!(has_gap(&mapped, &open) && !has_gap(&settled, &open));
    Ok(())
}

/// A call whose callee has no name ends a trace, and has no candidates.
#[test]
fn an_unnamed_callee_leaves_no_only_step() -> Result<()> {
    // 1 fn run(callbacks: Vec<fn()>) {
    // 2     known();
    // 3     callbacks[0]();
    // 4 }
    let files = || {
        vec![
            file(
                EXPORTER,
                "src/run.rs",
                FileRole::Source,
                vec![def("run", "run", 1, 4)],
                vec![
                    r(2, UseKind::Call, "known", Binds::To("known")),
                    r(3, UseKind::Call, "callbacks[0]", Binds::Unproven),
                ],
            ),
            file(
                EXPORTER,
                "src/known.rs",
                FileRole::Source,
                vec![def("known", "known", 1, 1)],
                Vec::new(),
            ),
        ]
    };
    let traced = map_change(&trace("run"), &mut selection(files(), &[EXPORTER]))?;
    assert_eq!(
        rows(&traced),
        ["edit_site definition observed exporter:src/run.rs:1"]
    );
    assert_eq!(
        missing(&traced),
        json!([{"gap": "no_supporting_evidence", "evidence": "trace_step", "check": "read_source"}])
    );
    let mapped = map_change(&target("run"), &mut selection(files(), &[EXPORTER]))?;
    let open = (mapped.relationships.iter())
        .find(|row| row.support == Support::Candidate)
        .expect("the open call");
    assert_eq!(
        serde_json::to_value(&open.target)?,
        json!({"state": "unresolved", "written": "callbacks[0]"})
    );
    Ok(())
}

#[test]
fn a_proven_downstream_reader_settles_the_consumer() -> Result<()> {
    // The importer's read is bound to the field through a shared type, and
    // the component evidence proves it is another component.
    let bound_importer = || {
        let mut file = importer();
        file.uses[0] = r(
            2,
            UseKind::Read,
            "settlement_date",
            Binds::To("model.settlement_date"),
        )
        .field(CSV_FIELD);
        file
    };
    let fixture = || {
        selection(
            vec![model(), csv(), report(), check(), bound_importer()],
            &[EXPORTER, IMPORTER],
        )
    };
    let answer = map_change(&target("settlement_date"), &mut fixture())?;
    assert_eq!(
        rows(&answer),
        [
            "edit_site definition observed exporter:src/model.rs:3",
            "test source_check observed exporter:checks/test_csv_export.py:5",
            "possible_consumer read observed exporter:src/report.rs:2",
            "edit_site assignment observed exporter:src/csv.rs:6",
            "possible_consumer read observed importer:src/payout.rs:2",
        ]
    );
    assert_eq!(
        missing(&answer),
        json!([{"gap": "no_supporting_evidence", "evidence": "requirement", "check": "requirement_review"}])
    );

    // Without component evidence for the importer, nothing proves it is
    // downstream: the end-to-end question stays open.
    let mut unproven = fixture();
    unproven.components = vec![(EXPORTER, "exporter")];
    let answer = map_change(&target("settlement_date"), &mut unproven)?;
    assert_eq!(
        rows(&answer).last().map(String::as_str),
        Some("compatibility missing unknown exporter:src/csv.rs:6")
    );
    assert_eq!(
        missing(&answer),
        json!([
            {"gap": "no_supporting_evidence", "evidence": "end_to_end_test", "check": "end_to_end_test"},
            {"gap": "no_supporting_evidence", "evidence": "requirement", "check": "requirement_review"}
        ])
    );

    // Only a citable, bound read of the field that applies in the writer's
    // guarded case settles it.
    // 1 pub fn write_payout_row(row: &mut PayoutRow, payout: &Payout) {
    // 2     if payout.is_manual {
    // 3         row.settlement_date = format_date(payout.entered_at);
    let guarded_writer = || {
        file(
            EXPORTER,
            "src/csv.rs",
            FileRole::Source,
            vec![def("csv.write", "write_payout_row", 1, 5)],
            vec![
                r(
                    3,
                    UseKind::Assignment,
                    "settlement_date",
                    Binds::To("model.settlement_date"),
                )
                .field(CSV_FIELD)
                .guard(2, "payout.is_manual", false),
            ],
        )
    };
    let bound_read = || {
        r(
            2,
            UseKind::Read,
            "settlement_date",
            Binds::To("model.settlement_date"),
        )
        .field(CSV_FIELD)
    };
    let case = |reader: Use| {
        let mut file = importer();
        file.uses[0] = reader;
        selection(vec![model(), guarded_writer(), file], &[EXPORTER, IMPORTER])
    };
    // The same guard with the same polarity applies: settled.
    let applies = map_change(
        &target("settlement_date"),
        &mut case(bound_read().guard(1, "payout.is_manual", false)),
    )?;
    assert_eq!(
        rows(&applies),
        [
            "edit_site definition observed exporter:src/model.rs:3",
            "possible_consumer read observed importer:src/payout.rs:2",
            "edit_site assignment observed exporter:src/csv.rs:3",
        ]
    );
    assert_eq!(
        missing(&applies),
        json!([
            {"gap": "no_supporting_evidence", "evidence": "test", "check": "test_assertion"},
            {"gap": "no_supporting_evidence", "evidence": "requirement", "check": "requirement_review"}
        ])
    );

    let consumer_gap =
        json!({"gap": "no_supporting_evidence", "evidence": "consumer", "check": "consumer_check"});
    let end_to_end = json!({"gap": "no_supporting_evidence", "evidence": "end_to_end_test", "check": "end_to_end_test"});
    for (reader, gap, also) in [
        // The reader's guard was withheld, so its read cannot be cited.
        (
            bound_read().incomplete(),
            consumer_gap.clone(),
            Some(
                json!({"gap": "unsupported_format", "evidence": "condition", "check": "read_source"}),
            ),
        ),
        // The complementary guard: the read is not in the writer's case.
        (
            bound_read().guard(1, "payout.is_manual", true),
            end_to_end.clone(),
            None,
        ),
        // An import shows no read of the written output.
        (
            r(
                1,
                UseKind::Import,
                "settlement_date",
                Binds::To("model.settlement_date"),
            )
            .field(CSV_FIELD),
            end_to_end.clone(),
            None,
        ),
    ] {
        let open = map_change(&target("settlement_date"), &mut case(reader.clone()))?;
        let anchor = open
            .relationships
            .iter()
            .find(|row| row.role == ChangeRole::Compatibility)
            .expect("the writer's open consumer");
        let ends = ends(anchor);
        assert_eq!(
            serde_json::to_value(anchor)?,
            json!({
                "role": "compatibility",
                "support": "missing",
                "basis": "unknown",
                "subject": symbol_json(EXPORTER, "src/csv.rs", 1, 5, "write_payout_row"),
                "relation": "produces",
                "target": {"state": "unresolved", "written": "settlement_date"},
                "condition": "payout.is_manual",
                "rule": {"id": "map.unproven-consumer", "version": 1},
                "citations": [cite_json(EXPORTER, "src/csv.rs", 3), cite_json(EXPORTER, "src/csv.rs", 2)],
                "target_citations": [],
                "ref": ends.0,
                "target_ref": ends.1,
                "missing": [gap]
            })
        );
        assert!(has_gap(&open, &gap));
        if let Some(also) = &also {
            assert!(has_gap(&open, also));
        }
        // A filter that hides every row keeps the gap.
        let mut hidden = target("settlement_date");
        hidden.filters.exclude_categories = vec![ResultCategory::Code];
        let filtered = map_change(&hidden, &mut case(reader))?;
        assert!(filtered.relationships.is_empty());
        assert!(has_gap(&filtered, &gap));
    }
    Ok(())
}

fn without_shared() -> Fixture {
    let mut fixture = selection(
        vec![model(), csv(), report(), dates(), check()],
        &[EXPORTER],
    );
    fixture.exclude = vec![(EXPORTER, "shared")];
    fixture
}

#[test]
fn a_proven_outside_endpoint_has_no_name() -> Result<()> {
    // The writer calls a helper that positive evidence binds to a definition
    // the selection excludes.
    let answer = map_change(&target("write_payout_row"), &mut without_shared())?;
    assert_eq!(
        rows(&answer),
        [
            "edit_site definition observed exporter:src/csv.rs:3",
            "test reference observed exporter:checks/test_csv_export.py:1",
            "edit_site candidate inferred exporter:src/csv.rs:6",
            "test reference observed exporter:checks/test_csv_export.py:4",
        ]
    );
    let ends = ends(&answer.relationships[2]);
    assert_eq!(
        serde_json::to_value(&answer.relationships[2])?,
        json!({
            "role": "edit_site",
            "support": "candidate",
            "basis": "inferred",
            "subject": symbol_json(EXPORTER, "src/csv.rs", 3, 8, "write_payout_row"),
            "relation": "calls",
            "target": {"state": "outside_selection"},
            "condition": null,
            "rule": {"id": "map.call", "version": 1},
            "citations": [cite_json(EXPORTER, "src/csv.rs", 6)],
            "target_citations": [],
            "ref": ends.0,
            "target_ref": ends.1,
            "missing": [{"gap": "outside_selection", "evidence": "target_end", "check": "widen_selection"}]
        })
    );
    assert_eq!(
        serde_json::to_value(&answer.relationships[1].missing)?,
        json!([{"gap": "no_supporting_evidence", "evidence": "assertion", "check": "read_test"}])
    );
    assert_eq!(
        missing(&answer),
        json!([
            {"gap": "no_supporting_evidence", "evidence": "assertion", "check": "read_test"},
            {"gap": "no_supporting_evidence", "evidence": "requirement", "check": "requirement_review"}
        ])
    );
    let text = serde_json::to_string(&answer.page(0, 32)?)?;
    assert!(!text.contains("format_date") && !text.contains("shared/") && !text.contains("dates"));

    // Mapping the excluded helper itself names nothing either.
    let helper = map_change(&target("format_date"), &mut without_shared())?;
    assert!(helper.targets.is_empty() && helper.relationships.is_empty());
    assert_eq!(
        missing(&helper),
        json!([{"gap": "outside_selection", "evidence": "definition", "check": "widen_selection"}])
    );
    assert_eq!(helper.total, ResultTotal::Unknown {});
    assert_eq!(names(&helper), ABSTAINED_RULE_IDS);
    Ok(())
}

#[test]
fn a_denied_endpoint_reads_as_absent() -> Result<()> {
    // The helper is in a member the caller may not know.
    let mut denied = selection(vec![model(), csv(), report(), check()], &[EXPORTER]);
    let mut helper = dates();
    helper.at = location(DENIED, "shared/dates.rs");
    denied.files.push(helper);
    // The helper does not exist at all.
    let mut absent = selection(vec![model(), csv(), report(), check()], &[EXPORTER]);

    let from_denied = map_change(&target("write_payout_row"), &mut denied)?;
    let from_absent = map_change(&target("write_payout_row"), &mut absent)?;
    assert_eq!(from_denied, from_absent);
    // The call is still shown, unresolved, never dropped.
    let ends = ends(&from_denied.relationships[2]);
    assert_eq!(
        serde_json::to_value(&from_denied.relationships[2])?,
        json!({
            "role": "edit_site",
            "support": "candidate",
            "basis": "inferred",
            "subject": symbol_json(EXPORTER, "src/csv.rs", 3, 8, "write_payout_row"),
            "relation": "calls",
            "target": {"state": "unresolved", "written": "format_date"},
            "condition": null,
            "rule": {"id": "map.call", "version": 1},
            "citations": [cite_json(EXPORTER, "src/csv.rs", 6)],
            "target_citations": [],
            "ref": ends.0,
            "target_ref": ends.1,
            "missing": [{"gap": "no_supporting_evidence", "evidence": "binding", "check": "read_source"}]
        })
    );
    let text = serde_json::to_string(&from_denied.page(0, 32)?)?;
    assert!(!text.contains(DENIED) && !text.contains("shared/"));

    // The helper as a target: absent and denied give the same missing
    // definition, never `outside_selection`.
    let denied_target = map_change(&target("format_date"), &mut denied)?;
    let absent_target = map_change(&target("format_date"), &mut absent)?;
    assert_eq!(denied_target, absent_target);
    assert_eq!(
        missing(&denied_target),
        json!([{"gap": "no_supporting_evidence", "evidence": "definition", "check": "qualify_target"}])
    );
    Ok(())
}

#[test]
fn an_unrelated_outside_homonym_changes_nothing() -> Result<()> {
    let baseline = map_change(&target("settlement_date"), &mut payments())?;
    // Another `settlement_date` in an excluded subtree of the importer.
    let mut fixture = payments();
    fixture.files.push(file(
        IMPORTER,
        "legacy/old.rs",
        FileRole::Source,
        vec![def("legacy.date", "OldRow::settlement_date", 3, 3)],
        Vec::new(),
    ));
    fixture.exclude = vec![(IMPORTER, "legacy")];
    let answer = map_change(&target("settlement_date"), &mut fixture)?;
    assert_eq!(answer, baseline);
    Ok(())
}

/// Callers of `b::format_date` written in every way the binding rule must
/// tell apart.
fn naming() -> Vec<File> {
    vec![
        // 1 pub fn format_date(value: Timestamp) -> String {
        // 2     value.to_rfc3339()
        // 3 }
        file(
            EXPORTER,
            "b/dates.rs",
            FileRole::Source,
            vec![def("b.fd", "b::format_date", 1, 3)],
            vec![r(2, UseKind::Call, "to_rfc3339", Binds::Elsewhere)],
        ),
        // 1 pub fn render(other: &Other, ts: Timestamp) {
        // 2     let s = b::format_date(ts);
        // 3     other.format_date();
        // 4     let format_date = 1; use_it(format_date);
        // 5     // format_date is called above
        // 6     log("format_date failed");
        // 7 }
        file(
            EXPORTER,
            "src/caller.rs",
            FileRole::Source,
            vec![def("caller.render", "render", 1, 7)],
            vec![
                r(2, UseKind::Call, "b::format_date", Binds::To("b.fd")),
                // The receiver's type is unknown.
                r(3, UseKind::Call, "format_date", Binds::Unproven),
                // A shadowing local.
                r(4, UseKind::Read, "format_date", Binds::Elsewhere),
                // A comment and a string.
                r(5, UseKind::Mention, "format_date", Binds::Unproven),
                r(6, UseKind::Mention, "format_date", Binds::Unproven),
            ],
        ),
        // 1 def fmt(x):
        // 2     return format_date(x)
        // Python cannot bind to the Rust definition.
        file(
            EXPORTER,
            "scripts/fmt.py",
            FileRole::Source,
            vec![def("fmt.fmt", "fmt", 1, 2)],
            vec![r(2, UseKind::Call, "format_date", Binds::Unproven)],
        ),
        // 1 #[test] fn formats() {
        // 2     // assert format_date never panics
        // 3     assert_eq!(b::format_date(t), "2026-01-02T00:00:00Z");
        // 4 }
        file(
            EXPORTER,
            "tests/dates_test.rs",
            FileRole::Test,
            vec![def("test.formats", "formats", 1, 4)],
            vec![
                r(2, UseKind::Mention, "format_date", Binds::Unproven),
                r(3, UseKind::Assertion, "b::format_date", Binds::To("b.fd")),
            ],
        ),
        // 1 ## Comparing format_date
        // 2
        // 3 `b::format_date`: renders a timestamp as RFC 3339.
        file(
            EXPORTER,
            "docs/dates.md",
            FileRole::Document,
            Vec::new(),
            vec![
                r(1, UseKind::Mention, "format_date", Binds::Unproven),
                r(
                    3,
                    UseKind::DocumentDefinition,
                    "b::format_date",
                    Binds::To("b.fd"),
                ),
            ],
        ),
    ]
}

fn a_dates() -> File {
    file(
        EXPORTER,
        "a/dates.rs",
        FileRole::Source,
        vec![def("a.fd", "a::format_date", 1, 3)],
        Vec::new(),
    )
}

#[test]
fn only_positive_binding_resolves_a_name() -> Result<()> {
    let answer = map_change(
        &target("format_date"),
        &mut selection(naming(), &[EXPORTER]),
    )?;
    assert_eq!(
        rows(&answer),
        [
            "edit_site definition observed exporter:b/dates.rs:1",
            "requirement documented_definition documented exporter:docs/dates.md:3",
            "test source_check observed exporter:tests/dates_test.rs:3",
            "possible_consumer call observed exporter:src/caller.rs:2",
            "requirement candidate inferred exporter:docs/dates.md:1",
            "test candidate inferred exporter:tests/dates_test.rs:2",
            "possible_consumer candidate inferred exporter:scripts/fmt.py:2",
            "possible_consumer candidate inferred exporter:src/caller.rs:3",
        ]
    );
    assert_eq!(answer.total, ResultTotal::Exact { count: 8 });
    assert_eq!(missing(&answer), json!([]));
    let b = symbol_json(EXPORTER, "b/dates.rs", 1, 3, "format_date");
    // The unrelated receiver stays a candidate.
    let receiver = serde_json::to_value(&answer.relationships[7])?;
    assert_eq!(
        receiver["target"],
        json!({"state": "unresolved", "written": "format_date", "candidates": [b]})
    );
    assert_eq!(
        receiver["missing"],
        json!([{"gap": "no_supporting_evidence", "evidence": "binding", "check": "read_source"}])
    );
    // A mention-only heading is a candidate mention, not a definition.
    let heading = serde_json::to_value(&answer.relationships[4])?;
    assert_eq!(heading["relation"], "mentions");
    // A commented "assert" is a candidate mention, not a source check.
    let comment = serde_json::to_value(&answer.relationships[5])?;
    assert_eq!(comment["relation"], "mentions");
    assert_eq!(
        comment["subject"],
        symbol_json(EXPORTER, "tests/dates_test.rs", 1, 4, "formats")
    );

    // A qualified name keeps its qualifier.
    let only_b = map_change(
        &target("a::format_date"),
        &mut selection(naming(), &[EXPORTER]),
    )?;
    assert!(only_b.targets.is_empty());
    assert_eq!(only_b.total, ResultTotal::Unknown {});
    assert_eq!(
        missing(&only_b),
        json!([{"gap": "no_supporting_evidence", "evidence": "definition", "check": "qualify_target"}])
    );
    let qualified = map_change(
        &target("b::format_date"),
        &mut selection(naming(), &[EXPORTER]),
    )?;
    assert_eq!(qualified.relationships, answer.relationships);

    // With both definitions, the bare name maps each and says it is
    // ambiguous; the qualified name maps one.
    let mut both = naming();
    both.push(a_dates());
    let bare = map_change(
        &target("format_date"),
        &mut selection(both.clone(), &[EXPORTER]),
    )?;
    assert_eq!(
        bare.targets
            .iter()
            .map(|subject| subject.at.path.as_str())
            .collect::<Vec<_>>(),
        ["a/dates.rs", "b/dates.rs"]
    );
    assert!(
        bare.missing
            .iter()
            .any(|entry| serde_json::to_value(entry).ok()
                == Some(json!({"gap": "ambiguous", "evidence": "unique_definition", "check": "qualify_target"})))
    );
    let a = map_change(&target("a::format_date"), &mut selection(both, &[EXPORTER]))?;
    assert_eq!(
        a.targets
            .iter()
            .map(|subject| subject.at.path.as_str())
            .collect::<Vec<_>>(),
        ["a/dates.rs"]
    );
    Ok(())
}

/// Six writes of one field under different guards.
fn manual() -> File {
    //  1 pub fn apply_manual(row: &mut PayoutRow, payout: &Payout, kind: Kind) {
    //  2     if payout.is_manual {
    //  3         row.settlement_date = payout.entered_at.clone();
    //  4         if payout.late {
    //  5             row.settlement_date = payout.late_at.clone();
    //  6         }
    //  7     }
    //  8     if kind == Kind::Bank {
    //  9         row.settlement_date = payout.bank_at.clone();
    // 10     } else if kind == Kind::Card {
    // 11         row.settlement_date = payout.card_at.clone();
    // 12     }
    // 13     if (payout.ready) && payout.enabled {
    // 14         row.settlement_date = payout.ready_at.clone();
    // 15     }
    // 16     if payout.split
    // 17         && payout.parts > 1 {
    // 18         row.settlement_date = payout.split_at.clone();
    // 19     }
    // 20 }
    let write = |line| {
        r(
            line,
            UseKind::Assignment,
            "settlement_date",
            Binds::To("model.settlement_date"),
        )
    };
    file(
        EXPORTER,
        "src/manual.rs",
        FileRole::Source,
        vec![def("manual.apply", "apply_manual", 1, 20)],
        vec![
            write(3).guard(2, "payout.is_manual", false),
            write(5)
                .guard(2, "payout.is_manual", false)
                .guard(4, "payout.late", false),
            write(9).guard(8, "kind == Kind::Bank", false),
            write(11)
                .guard(8, "kind == Kind::Bank", true)
                .guard(10, "kind == Kind::Card", false),
            write(14).guard(13, "(payout.ready) && payout.enabled", false),
            // The seam could not read the multiline condition completely.
            write(18).guard(16, "payout.split", false).incomplete(),
        ],
    )
}

#[test]
fn conditions_keep_every_guard_and_cite_it() -> Result<()> {
    let answer = map_change(
        &target("settlement_date"),
        &mut selection(vec![model(), manual()], &[EXPORTER]),
    )?;
    assert_eq!(
        rows(&answer),
        [
            "edit_site definition observed exporter:src/model.rs:3",
            "edit_site assignment observed exporter:src/manual.rs:3",
            "edit_site assignment observed exporter:src/manual.rs:5",
            "edit_site assignment observed exporter:src/manual.rs:9",
            "edit_site assignment observed exporter:src/manual.rs:11",
            "edit_site assignment observed exporter:src/manual.rs:14",
            "compatibility missing unknown exporter:src/manual.rs:3",
            "compatibility missing unknown exporter:src/manual.rs:5",
            "compatibility missing unknown exporter:src/manual.rs:9",
            "compatibility missing unknown exporter:src/manual.rs:11",
            "compatibility missing unknown exporter:src/manual.rs:14",
        ]
    );
    let written = [
        Some("payout.is_manual"),
        Some("(payout.is_manual) && (payout.late)"),
        Some("kind == Kind::Bank"),
        Some("!(kind == Kind::Bank) && (kind == Kind::Card)"),
        Some("(payout.ready) && payout.enabled"),
    ];
    let expected: Vec<Option<String>> = std::iter::once(None)
        .chain(written.iter().map(|text| text.map(str::to_owned)))
        .chain(written.iter().map(|text| text.map(str::to_owned)))
        .collect();
    assert_eq!(conditions(&answer), expected);
    let lines: Vec<Vec<usize>> = answer
        .relationships
        .iter()
        .map(|row| cited_lines(&row.citations))
        .collect();
    assert_eq!(
        lines,
        [
            vec![3],
            vec![3, 2],
            vec![5, 2, 4],
            vec![9, 8],
            vec![11, 8, 10],
            vec![14, 13],
            vec![3, 2],
            vec![5, 2, 4],
            vec![9, 8],
            vec![11, 8, 10],
            vec![14, 13],
        ]
    );
    // The multiline guard withholds its write and says so.
    assert_eq!(
        missing(&answer),
        json!([
            {"gap": "no_supporting_evidence", "evidence": "consumer", "check": "consumer_check"},
            {"gap": "no_supporting_evidence", "evidence": "test", "check": "test_assertion"},
            {"gap": "no_supporting_evidence", "evidence": "requirement", "check": "requirement_review"},
            {"gap": "unsupported_format", "evidence": "condition", "check": "read_source"}
        ])
    );
    assert_eq!(answer.total, ResultTotal::AtLeast { count: 11 });
    assert!(answer.stable);
    Ok(())
}

#[test]
fn a_shared_field_keeps_both_conditions() -> Result<()> {
    // 1 pub fn write_payout_row(row: &mut PayoutRow, payout: &Payout) {
    // 2     if payout.is_manual {
    // 3         row.settlement_date = format_date(payout.entered_at);
    // 4     }
    // 5 }
    let writer = file(
        EXPORTER,
        "src/csv.rs",
        FileRole::Source,
        vec![def("csv.write", "write_payout_row", 1, 5)],
        vec![
            r(
                3,
                UseKind::Assignment,
                "settlement_date",
                Binds::To("model.settlement_date"),
            )
            .field(CSV_FIELD)
            .guard(2, "payout.is_manual", false),
        ],
    );
    // 1 pub fn parse_payout(record: &CsvRecord) -> Payout {
    // 2     if record.has_header() {
    // 3         let submitted = record.get("settlement_date");
    let reader = file(
        IMPORTER,
        "src/payout.rs",
        FileRole::Source,
        vec![def("importer.parse", "parse_payout", 1, 5)],
        vec![
            r(3, UseKind::Read, "settlement_date", Binds::Unproven)
                .field(CSV_FIELD)
                .guard(2, "record.has_header()", false),
        ],
    );
    // Four guards: five citations at one end cannot be represented.
    let deep = file(
        IMPORTER,
        "src/deep.rs",
        FileRole::Source,
        vec![def("importer.deep", "deep", 1, 7)],
        vec![
            r(6, UseKind::Read, "settlement_date", Binds::Unproven)
                .field(CSV_FIELD)
                .guard(2, "a", false)
                .guard(3, "b", false)
                .guard(4, "c", false)
                .guard(5, "d", false),
        ],
    );
    let answer = map_change(
        &target("settlement_date"),
        &mut selection(vec![model(), writer, reader, deep], &[EXPORTER, IMPORTER]),
    )?;
    assert_eq!(
        rows(&answer),
        [
            "edit_site definition observed exporter:src/model.rs:3",
            "possible_consumer shared_field inferred importer:src/payout.rs:3",
            "edit_site assignment observed exporter:src/csv.rs:3",
            "compatibility missing unknown exporter:src/csv.rs:3",
        ]
    );
    let shared = &answer.relationships[1];
    assert_eq!(
        shared.condition.as_deref(),
        Some("(record.has_header()) && (payout.is_manual)")
    );
    assert_eq!(cited_lines(&shared.citations), [3, 2]);
    assert_eq!(cited_lines(&shared.target_citations), [3, 2]);
    assert_eq!(
        serde_json::to_value(&shared.target_citations)?,
        json!([
            cite_json(EXPORTER, "src/csv.rs", 3),
            cite_json(EXPORTER, "src/csv.rs", 2)
        ])
    );
    assert_eq!(
        conditions(&answer),
        [
            None,
            Some("(record.has_header()) && (payout.is_manual)".to_owned()),
            Some("payout.is_manual".to_owned()),
            Some("payout.is_manual".to_owned()),
        ]
    );
    assert_eq!(
        missing(&answer),
        json!([
            {"gap": "no_supporting_evidence", "evidence": "end_to_end_test", "check": "end_to_end_test"},
            {"gap": "no_supporting_evidence", "evidence": "test", "check": "test_assertion"},
            {"gap": "no_supporting_evidence", "evidence": "requirement", "check": "requirement_review"},
            {"gap": "budget", "evidence": "condition", "check": "read_source"}
        ])
    );
    assert_eq!(answer.total, ResultTotal::AtLeast { count: 4 });
    Ok(())
}

#[test]
fn distinct_relations_on_one_line_stay_distinct() -> Result<()> {
    // Line 6 of the writer both assigns the field and calls the helper.
    let both = change("Format settlement_date with format_date");
    let answer = map_change(&both, &mut payments())?;
    let listed = rows(&answer);
    assert!(listed.contains(&"edit_site assignment observed exporter:src/csv.rs:6".to_owned()));
    assert!(listed.contains(&"possible_consumer call observed exporter:src/csv.rs:6".to_owned()));

    // Focus comes before deduplication: the call on the assignment line
    // survives a callers focus.
    let callers = map_change(&focused(both, RelationshipFocus::Callers), &mut payments())?;
    assert_eq!(
        rows(&callers),
        ["possible_consumer call observed exporter:src/csv.rs:6"]
    );
    assert_eq!(callers.total, ResultTotal::Exact { count: 1 });
    assert_eq!(
        missing(&callers),
        json!([{"gap": "no_supporting_evidence", "evidence": "end_to_end_test", "check": "end_to_end_test"}])
    );

    // Every call site reaches the rules; identical statements collapse to the
    // first, a guarded one stays.
    // 1 pub fn twice(t: Timestamp) {
    // 3     format_date(t);
    // 4     if late {
    // 5         format_date(t);
    // 6     format_date(t);
    let twice = file(
        EXPORTER,
        "src/twice.rs",
        FileRole::Source,
        vec![def("twice", "twice", 1, 7)],
        vec![
            r(
                3,
                UseKind::Call,
                "format_date",
                Binds::To("dates.format_date"),
            ),
            r(
                5,
                UseKind::Call,
                "format_date",
                Binds::To("dates.format_date"),
            )
            .guard(4, "late", false),
            r(
                6,
                UseKind::Call,
                "format_date",
                Binds::To("dates.format_date"),
            ),
        ],
    );
    let callees = map_change(
        &focused(target("twice"), RelationshipFocus::Callees),
        &mut selection(vec![dates(), twice], &[EXPORTER]),
    )?;
    assert_eq!(
        rows(&callees),
        [
            "edit_site call observed exporter:src/twice.rs:3",
            "edit_site call observed exporter:src/twice.rs:5",
        ]
    );
    assert_eq!(conditions(&callees), [None, Some("late".to_owned())]);
    assert_eq!(callees.total, ResultTotal::Exact { count: 2 });
    Ok(())
}

fn reads_field(index: &str, path: &str, id: &'static str) -> File {
    file(
        index,
        path,
        FileRole::Source,
        vec![def(id, id, 1, 3)],
        vec![r(
            2,
            UseKind::Read,
            "settlement_date",
            Binds::To("model.settlement_date"),
        )],
    )
}

#[test]
fn path_order_compares_roots_and_components() -> Result<()> {
    let fixture = || {
        selection(
            vec![
                model(),
                reads_field(EXPORTER, "a-foo.rs", "read_a"),
                reads_field(EXPORTER, "a/z.rs", "read_z"),
                reads_field(IMPORTER, "a/b.rs", "read_b"),
            ],
            &[EXPORTER, IMPORTER],
        )
    };
    let mut by_path = target("settlement_date");
    by_path.order = ResultOrder::Path;
    let answer = map_change(&by_path, &mut fixture())?;
    // `a` sorts before `a-foo.rs` as a path component, and the exporter's
    // root before the importer's.
    assert_eq!(
        rows(&answer),
        [
            "possible_consumer read observed exporter:a/z.rs:2",
            "possible_consumer read observed exporter:a-foo.rs:2",
            "edit_site definition observed exporter:src/model.rs:3",
            "possible_consumer read observed importer:a/b.rs:2",
        ]
    );
    let best = map_change(&target("settlement_date"), &mut fixture())?;
    assert_eq!(
        rows(&best),
        [
            "edit_site definition observed exporter:src/model.rs:3",
            "possible_consumer read observed exporter:a/z.rs:2",
            "possible_consumer read observed exporter:a-foo.rs:2",
            "possible_consumer read observed importer:a/b.rs:2",
        ]
    );
    Ok(())
}

fn reader(path: String, name: String, reads: &[(&'static str, &'static str)]) -> File {
    let name = leak(name);
    let uses = reads
        .iter()
        .enumerate()
        .map(|(index, &(written, id))| r(index + 2, UseKind::Read, written, Binds::To(id)))
        .collect();
    file(
        EXPORTER,
        &path,
        FileRole::Source,
        vec![def(name, name, 1, reads.len() + 2)],
        uses,
    )
}

#[test]
fn role_diversity_when_readers_dominate() -> Result<()> {
    let crowded = || {
        let mut files = vec![model(), csv(), check()];
        for n in 1..=6 {
            files.push(reader(
                format!("src/readers/r{n}.rs"),
                format!("read_{n}"),
                &[("settlement_date", "model.settlement_date")],
            ));
        }
        selection(files, &[EXPORTER])
    };
    let answer = map_change(&target("settlement_date"), &mut crowded())?;
    // Reads in the writer's own component do not settle the consumer.
    assert_eq!(
        rows(&answer),
        [
            "edit_site definition observed exporter:src/model.rs:3",
            "test source_check observed exporter:checks/test_csv_export.py:5",
            "possible_consumer read observed exporter:src/readers/r1.rs:2",
            "edit_site assignment observed exporter:src/csv.rs:6",
            "possible_consumer read observed exporter:src/readers/r2.rs:2",
            "possible_consumer read observed exporter:src/readers/r3.rs:2",
            "possible_consumer read observed exporter:src/readers/r4.rs:2",
            "possible_consumer read observed exporter:src/readers/r5.rs:2",
            "possible_consumer read observed exporter:src/readers/r6.rs:2",
            "compatibility missing unknown exporter:src/csv.rs:6",
        ]
    );
    // A focus follows one relationship and drops diversity.
    let consumers = map_change(
        &focused(target("settlement_date"), RelationshipFocus::Consumers),
        &mut crowded(),
    )?;
    assert_eq!(consumers.relationships.len(), 6);
    assert!(
        consumers
            .relationships
            .iter()
            .all(|row| row.role == ChangeRole::PossibleConsumer)
    );
    assert_eq!(
        missing(&consumers),
        json!([{"gap": "no_supporting_evidence", "evidence": "consumer", "check": "consumer_check"}])
    );
    Ok(())
}

/// `f0` calls `f1`, which calls `f2`, and so on.
fn chain(count: usize) -> Vec<File> {
    (0..count)
        .map(|k| {
            let name = leak(format!("f{k}"));
            let uses = if k + 1 < count {
                let next = leak(format!("f{}", k + 1));
                vec![r(2, UseKind::Call, next, Binds::To(next))]
            } else {
                Vec::new()
            };
            file(
                EXPORTER,
                &format!("src/chain/f{k}.rs"),
                FileRole::Source,
                vec![def(name, name, 1, 3)],
                uses,
            )
        })
        .collect()
}

fn trace(name: &str) -> ChangeMapRequest {
    focused(target(name), RelationshipFocus::Trace)
}

#[test]
fn a_trace_follows_unique_bound_steps_in_path_order() -> Result<()> {
    let answer = map_change(&trace("f3"), &mut selection(chain(7), &[EXPORTER]))?;
    assert_eq!(
        rows(&answer),
        [
            "possible_consumer call observed exporter:src/chain/f0.rs:2",
            "possible_consumer call observed exporter:src/chain/f1.rs:2",
            "possible_consumer call observed exporter:src/chain/f2.rs:2",
            "edit_site definition observed exporter:src/chain/f3.rs:1",
            "edit_site call observed exporter:src/chain/f3.rs:2",
            "edit_site call observed exporter:src/chain/f4.rs:2",
            "edit_site call observed exporter:src/chain/f5.rs:2",
        ]
    );
    assert_eq!(answer.total, ResultTotal::Exact { count: 7 });
    assert_eq!(missing(&answer), json!([]));
    assert_eq!(names(&answer), TRACE_RULE_IDS);

    // Exactly four steps down ends cleanly.
    let four = map_change(&trace("f0"), &mut selection(chain(5), &[EXPORTER]))?;
    assert_eq!(four.relationships.len(), 5);
    assert_eq!(four.total, ResultTotal::Exact { count: 5 });
    assert_eq!(missing(&four), json!([]));

    // A longer path is cut at four steps, and the cut is reported.
    let long = map_change(&trace("f0"), &mut selection(chain(10), &[EXPORTER]))?;
    assert_eq!(
        rows(&long),
        [
            "edit_site definition observed exporter:src/chain/f0.rs:1",
            "edit_site call observed exporter:src/chain/f0.rs:2",
            "edit_site call observed exporter:src/chain/f1.rs:2",
            "edit_site call observed exporter:src/chain/f2.rs:2",
            "edit_site call observed exporter:src/chain/f3.rs:2",
        ]
    );
    assert_eq!(long.total, ResultTotal::AtLeast { count: 5 });
    assert!(long.stable);
    assert_eq!(
        missing(&long),
        json!([{"gap": "budget", "evidence": "trace_step", "check": "narrow_request"}])
    );
    Ok(())
}

#[test]
fn a_trace_stops_where_the_path_is_not_unique_or_complete() -> Result<()> {
    let ambiguous_step =
        json!([{"gap": "ambiguous", "evidence": "trace_step", "check": "read_source"}]);
    // 1 fn fork() {
    // 2     left();
    // 3     right();
    // 4 }
    let fork = || {
        file(
            EXPORTER,
            "src/fork.rs",
            FileRole::Source,
            vec![def("fork", "fork", 1, 4)],
            vec![
                r(2, UseKind::Call, "left", Binds::To("left")),
                r(3, UseKind::Call, "right", Binds::To("right")),
            ],
        )
    };
    let leaf = |name: &'static str| {
        file(
            EXPORTER,
            &format!("src/{name}.rs"),
            FileRole::Source,
            vec![def(name, name, 1, 3)],
            Vec::new(),
        )
    };
    // Two callees.
    let down = map_change(
        &trace("fork"),
        &mut selection(vec![fork(), leaf("left"), leaf("right")], &[EXPORTER]),
    )?;
    assert_eq!(
        rows(&down),
        ["edit_site definition observed exporter:src/fork.rs:1"]
    );
    assert_eq!(missing(&down), ambiguous_step);

    // Two callers.
    let other = file(
        EXPORTER,
        "src/other.rs",
        FileRole::Source,
        vec![def("other", "other", 1, 3)],
        vec![r(2, UseKind::Call, "left", Binds::To("left"))],
    );
    let up = map_change(
        &trace("left"),
        &mut selection(
            vec![fork(), other, leaf("left"), leaf("right")],
            &[EXPORTER],
        ),
    )?;
    assert_eq!(
        rows(&up),
        ["edit_site definition observed exporter:src/left.rs:1"]
    );
    assert_eq!(missing(&up), ambiguous_step);

    // A cycle.
    let ping = file(
        EXPORTER,
        "src/ping.rs",
        FileRole::Source,
        vec![def("ping", "ping", 1, 3)],
        vec![r(2, UseKind::Call, "pong", Binds::To("pong"))],
    );
    let pong = file(
        EXPORTER,
        "src/pong.rs",
        FileRole::Source,
        vec![def("pong", "pong", 1, 3)],
        vec![r(2, UseKind::Call, "ping", Binds::To("ping"))],
    );
    let cycle = map_change(
        &trace("ping"),
        &mut selection(vec![ping, pong], &[EXPORTER]),
    )?;
    assert_eq!(
        rows(&cycle),
        [
            "possible_consumer call observed exporter:src/pong.rs:2",
            "edit_site definition observed exporter:src/ping.rs:1",
        ]
    );
    assert_eq!(missing(&cycle), ambiguous_step);

    // An unproven caller: the path up is incomplete.
    let mut files = chain(2);
    files.push(file(
        EXPORTER,
        "src/maybe.rs",
        FileRole::Source,
        vec![def("maybe", "maybe", 1, 3)],
        vec![r(2, UseKind::Call, "f0", Binds::Unproven)],
    ));
    let unproven = map_change(&trace("f0"), &mut selection(files, &[EXPORTER]))?;
    assert_eq!(
        rows(&unproven),
        [
            "edit_site definition observed exporter:src/chain/f0.rs:1",
            "edit_site call observed exporter:src/chain/f0.rs:2",
        ]
    );
    assert_eq!(
        missing(&unproven),
        json!([{"gap": "no_supporting_evidence", "evidence": "trace_step", "check": "read_source"}])
    );

    // A capped call scan: the prefix is unstable.
    let busy = file(
        EXPORTER,
        "src/busy.rs",
        FileRole::Source,
        vec![def("busy", "busy", 1, 20)],
        (2..=18)
            .map(|line| r(line, UseKind::Call, "noop", Binds::Elsewhere))
            .collect(),
    );
    let capped = map_change(&trace("busy"), &mut selection(vec![busy], &[EXPORTER]))?;
    assert_eq!(
        rows(&capped),
        ["edit_site definition observed exporter:src/busy.rs:1"]
    );
    assert_eq!(
        missing(&capped),
        json!([
            {"gap": "budget", "evidence": "trace_step", "check": "narrow_request"},
            {"gap": "budget", "evidence": "coverage", "check": "narrow_request"}
        ])
    );
    assert_eq!(capped.total, ResultTotal::AtLeast { count: 1 });
    assert!(!capped.stable);

    // Two targets compete for the start.
    let one = file(
        EXPORTER,
        "src/one.rs",
        FileRole::Source,
        vec![def("one.step", "one::step", 1, 3)],
        Vec::new(),
    );
    let two = file(
        EXPORTER,
        "src/two.rs",
        FileRole::Source,
        vec![def("two.step", "two::step", 1, 3)],
        Vec::new(),
    );
    let competing = map_change(&trace("step"), &mut selection(vec![one, two], &[EXPORTER]))?;
    assert!(competing.relationships.is_empty());
    assert_eq!(competing.total, ResultTotal::Unknown {});
    assert_eq!(
        missing(&competing),
        json!([{"gap": "ambiguous", "evidence": "unique_definition", "check": "qualify_target"}])
    );
    assert_eq!(names(&competing), ABSTAINED_RULE_IDS);
    Ok(())
}

fn words(count: usize) -> String {
    (1..=count)
        .map(|n| format!("word{n:02}"))
        .collect::<Vec<_>>()
        .join(" ")
}

#[test]
fn change_words_are_counted_distinct_before_any_is_dropped() -> Result<()> {
    // Repeats spend nothing: 23 distinct words and the field make 24.
    let repeated = format!(
        "{} {} settlement_date",
        "word01 ".repeat(30).trim_end(),
        words(23)
    );
    let at_limit = map_change(
        &change(&repeated),
        &mut selection(vec![model()], &[EXPORTER]),
    )?;
    assert_eq!(at_limit.targets.len(), 1);
    assert_eq!(at_limit.total, ResultTotal::Exact { count: 1 });
    assert!(at_limit.stable);

    // A 25th distinct word is cut, with the field behind it.
    let past = map_change(
        &change(&format!("{} settlement_date", words(24))),
        &mut selection(vec![model()], &[EXPORTER]),
    )?;
    assert!(past.targets.is_empty());
    assert_eq!(past.total, ResultTotal::Unknown {});
    assert!(!past.stable);
    assert_eq!(
        missing(&past),
        json!([{"gap": "budget", "evidence": "coverage", "check": "narrow_request"}])
    );
    Ok(())
}

fn fields() -> File {
    file(
        EXPORTER,
        "src/fields.rs",
        FileRole::Source,
        vec![
            def("fields.alpha_one", "alpha_one", 1, 1),
            def("fields.alpha_two", "alpha_two", 2, 2),
            def("fields.alpha_three", "alpha_three", 3, 3),
            def("fields.alpha_four", "alpha_four", 4, 4),
            def("fields.alpha_five", "alpha_five", 5, 5),
        ],
        Vec::new(),
    )
}

#[test]
fn seeds_and_definitions_are_counted_before_any_is_dropped() -> Result<()> {
    let four = map_change(
        &change("alpha_one alpha_two alpha_three alpha_four"),
        &mut selection(vec![fields()], &[EXPORTER]),
    )?;
    assert_eq!(four.targets.len(), 4);
    assert_eq!(four.total, ResultTotal::Exact { count: 4 });

    let five = map_change(
        &change("alpha_one alpha_two alpha_three alpha_four alpha_five"),
        &mut selection(vec![fields()], &[EXPORTER]),
    )?;
    assert_eq!(
        five.targets
            .iter()
            .map(|subject| subject.name.as_str())
            .collect::<Vec<_>>(),
        ["alpha_one", "alpha_two", "alpha_three", "alpha_four"]
    );
    assert_eq!(five.total, ResultTotal::AtLeast { count: 4 });
    assert!(!five.stable);
    assert!(
        five.missing
            .iter()
            .any(|entry| serde_json::to_value(entry).ok()
                == Some(
                    json!({"gap": "budget", "evidence": "coverage", "check": "narrow_request"})
                ))
    );

    // Four definitions of one name: each is mapped and the ambiguity shown.
    let copies = |count: usize| {
        (1..=count)
            .map(|n| {
                let id = leak(format!("m{n}::dup"));
                file(
                    EXPORTER,
                    &format!("src/m{n}.rs"),
                    FileRole::Source,
                    vec![def(id, id, 1, 1)],
                    Vec::new(),
                )
            })
            .collect::<Vec<_>>()
    };
    let at_limit = map_change(&target("dup"), &mut selection(copies(4), &[EXPORTER]))?;
    assert_eq!(at_limit.targets.len(), 4);
    assert_eq!(at_limit.total, ResultTotal::Exact { count: 4 });
    // Five: the target is too broad and nothing is mapped.
    let past = map_change(&target("dup"), &mut selection(copies(5), &[EXPORTER]))?;
    assert!(past.targets.is_empty() && past.relationships.is_empty());
    assert_eq!(past.total, ResultTotal::Unknown {});
    assert_eq!(
        missing(&past),
        json!([{"gap": "ambiguous", "evidence": "unique_definition", "check": "qualify_target"}])
    );

    // A candidate list is cut at four and the cut is disclosed.
    let user = file(
        EXPORTER,
        "src/user.rs",
        FileRole::Source,
        vec![def("user", "user", 1, 3)],
        vec![r(2, UseKind::Read, "dup", Binds::Unproven)],
    );
    for (count, expected) in [
        (
            4,
            json!([{"gap": "ambiguous", "evidence": "binding", "check": "read_source"}]),
        ),
        (
            5,
            json!([
                {"gap": "ambiguous", "evidence": "binding", "check": "read_source"},
                {"gap": "budget", "evidence": "unique_definition", "check": "qualify_target"}
            ]),
        ),
    ] {
        let mut files = copies(count);
        files.push(user.clone());
        let answer = map_change(&target("m1::dup"), &mut selection(files, &[EXPORTER]))?;
        let row = answer
            .relationships
            .iter()
            .find(|row| row.subject.name == "user")
            .expect("the candidate reader");
        let value = serde_json::to_value(row)?;
        assert_eq!(
            value["target"]["candidates"].as_array().map(Vec::len),
            Some(4)
        );
        assert_eq!(value["missing"], expected);
    }
    Ok(())
}

fn readers(count: usize, prefix: &str) -> Vec<File> {
    (1..=count)
        .map(|n| {
            reader(
                format!("{prefix}/r{n:02}.rs"),
                format!("read_{n:02}"),
                &[("settlement_date", "model.settlement_date")],
            )
        })
        .collect()
}

fn late_writer() -> File {
    file(
        EXPORTER,
        "zz/late.rs",
        FileRole::Source,
        vec![def("late", "late", 1, 3)],
        vec![r(
            2,
            UseKind::Assignment,
            "settlement_date",
            Binds::To("model.settlement_date"),
        )],
    )
}

#[test]
fn references_are_admitted_before_they_are_capped() -> Result<()> {
    let read = "possible_consumer read observed";
    // Ten excluded readers sort ahead of 64 admitted ones and spend nothing.
    let mut files = vec![model()];
    files.extend(readers(10, "aa"));
    files.extend(readers(64, "src/readers"));
    let mut fixture = selection(files, &[EXPORTER]);
    fixture.exclude = vec![(EXPORTER, "aa")];
    let at_limit = map_change(&target("settlement_date"), &mut fixture)?;
    assert_eq!(
        rows(&at_limit)
            .iter()
            .filter(|row| row.starts_with(read))
            .count(),
        64
    );
    assert_eq!(at_limit.total, ResultTotal::Exact { count: 65 });
    assert!(at_limit.stable);

    // The 65th admitted reference is cut: a lower bound with no
    // continuation.
    let mut files = vec![model()];
    files.extend(readers(65, "src/readers"));
    let past = map_change(
        &target("settlement_date"),
        &mut selection(files.clone(), &[EXPORTER]),
    )?;
    assert_eq!(past.relationships.len(), 65);
    assert_eq!(past.total, ResultTotal::AtLeast { count: 65 });
    assert!(!past.stable);
    assert!(!past.continues(0, 32));
    assert!(
        past.missing
            .iter()
            .any(|entry| serde_json::to_value(entry).ok()
                == Some(
                    json!({"gap": "budget", "evidence": "coverage", "check": "narrow_request"})
                ))
    );
    // The same evidence in another order gives the same answer.
    files.reverse();
    assert_eq!(
        map_change(
            &target("settlement_date"),
            &mut selection(files, &[EXPORTER])
        )?,
        past
    );

    // Late evidence: a writer behind 64 readers is cut, and the answer does
    // not pretend there is none.
    let mut files = vec![model(), late_writer()];
    files.extend(readers(64, "src/readers"));
    let late = map_change(
        &target("settlement_date"),
        &mut selection(files, &[EXPORTER]),
    )?;
    assert!(
        !rows(&late)
            .iter()
            .any(|row| row.starts_with("edit_site assignment"))
    );
    assert_eq!(late.total, ResultTotal::AtLeast { count: 65 });
    assert!(!late.stable);

    // The uncut control: 63 readers and the writer.
    let mut files = vec![model(), late_writer()];
    files.extend(readers(63, "src/readers"));
    let control = map_change(
        &target("settlement_date"),
        &mut selection(files, &[EXPORTER]),
    )?;
    let listed = rows(&control);
    assert!(listed.contains(&"edit_site assignment observed exporter:zz/late.rs:2".to_owned()));
    assert!(listed.contains(&"compatibility missing unknown exporter:zz/late.rs:2".to_owned()));
    assert_eq!(control.total, ResultTotal::Exact { count: 66 });
    assert!(control.stable);
    Ok(())
}

#[test]
fn the_result_cap_keeps_a_stable_prefix() -> Result<()> {
    let both = [
        ("alpha_one", "fields.alpha_one"),
        ("alpha_two", "fields.alpha_two"),
    ];
    let fixture = |extra: bool| {
        let mut files = vec![fields()];
        for n in 1..=63 {
            files.push(reader(
                format!("src/readers/r{n:02}.rs"),
                format!("read_{n:02}"),
                &both,
            ));
        }
        if extra {
            files.push(reader(
                "src/readers/r64.rs".to_owned(),
                "read_64".to_owned(),
                &both[..1],
            ));
        }
        selection(files, &[EXPORTER])
    };
    let request = change("alpha_one alpha_two");
    // Two definitions and 126 reads: exactly 128.
    let at_limit = map_change(&request, &mut fixture(false))?;
    assert_eq!(at_limit.relationships.len(), 128);
    assert_eq!(at_limit.total, ResultTotal::Exact { count: 128 });
    // One more: 128 are kept from the fully ordered sequence, so pages may
    // continue, and the cut is reported.
    let past = map_change(&request, &mut fixture(true))?;
    assert_eq!(past.relationships.len(), 128);
    assert_eq!(past.total, ResultTotal::AtLeast { count: 128 });
    assert!(past.stable);
    assert!(past.continues(0, 32));
    assert!(
        past.missing
            .iter()
            .any(|entry| serde_json::to_value(entry).ok()
                == Some(
                    json!({"gap": "budget", "evidence": "coverage", "check": "narrow_request"})
                ))
    );
    Ok(())
}

#[test]
fn paths_resolve_to_one_admitted_copy() -> Result<()> {
    let names_of = |answer: &MapAnswer| {
        answer
            .targets
            .iter()
            .map(|subject| subject.name.clone())
            .collect::<Vec<_>>()
    };
    let whole = map_change(&target("src/model.rs"), &mut payments())?;
    assert_eq!(names_of(&whole), ["PayoutRow"]);
    let line = map_change(&target("src/model.rs:3"), &mut payments())?;
    assert_eq!(names_of(&line), ["settlement_date"]);
    // Lines are one-based. Zero, or a line too large for `usize`, names
    // nothing and is never read as the whole file.
    for invalid in ["src/model.rs:0", "src/model.rs:99999999999999999999999999"] {
        let answer = map_change(&target(invalid), &mut payments())?;
        assert!(answer.targets.is_empty() && answer.relationships.is_empty());
        assert_eq!(answer.total, ResultTotal::Unknown {});
        assert_eq!(
            missing(&answer),
            json!([{"gap": "no_supporting_evidence", "evidence": "definition", "check": "qualify_target"}])
        );
    }

    // The same relative path in two admitted members.
    let mut copies = payments();
    copies.files.push(file(
        IMPORTER,
        "src/model.rs",
        FileRole::Source,
        vec![def("copy.row", "PayoutRow", 1, 4)],
        Vec::new(),
    ));
    let ambiguous = map_change(&target("src/model.rs"), &mut copies)?;
    assert!(ambiguous.targets.is_empty());
    assert_eq!(ambiguous.total, ResultTotal::Unknown {});
    assert_eq!(
        missing(&ambiguous),
        json!([{"gap": "ambiguous", "evidence": "unique_definition", "check": "qualify_target"}])
    );

    // An excluded path is outside; a denied one reads as absent.
    let outside = map_change(&target("shared/dates.rs"), &mut without_shared())?;
    assert_eq!(
        missing(&outside),
        json!([{"gap": "outside_selection", "evidence": "definition", "check": "widen_selection"}])
    );
    let mut denied = selection(vec![model()], &[EXPORTER]);
    let mut helper = dates();
    helper.at = location(DENIED, "shared/dates.rs");
    denied.files.push(helper);
    let absent = map_change(
        &target("shared/dates.rs"),
        &mut selection(vec![model()], &[EXPORTER]),
    )?;
    let from_denied = map_change(&target("shared/dates.rs"), &mut denied)?;
    assert_eq!(from_denied, absent);
    assert_eq!(
        missing(&absent),
        json!([{"gap": "no_supporting_evidence", "evidence": "definition", "check": "qualify_target"}])
    );
    Ok(())
}

#[test]
fn evidence_outside_the_selection_fails_the_read() {
    // A faulty seam that returns an excluded reference.
    let mut files = vec![model()];
    files.extend(readers(1, "aa"));
    let mut leaky = selection(files, &[EXPORTER]);
    leaky.exclude = vec![(EXPORTER, "aa")];
    leaky.leak = true;
    let error = map_change(&target("settlement_date"), &mut leaky)
        .expect_err("an excluded reference fails the read");
    assert!(error.to_string().contains("outside the selection"));

    // A citation at a revision the selection did not pin.
    let mut stale = payments();
    stale.stale = vec!["src/report.rs"];
    assert!(map_change(&target("settlement_date"), &mut stale).is_err());
}

#[test]
fn every_contributing_rule_is_bound() -> Result<()> {
    // A filter that hides every result keeps the rules that produced them.
    let mut documents = target("settlement_date");
    documents.filters.categories = vec![ResultCategory::Documents];
    let hidden = map_change(&documents, &mut payments())?;
    assert!(hidden.relationships.is_empty());
    assert_eq!(hidden.total, ResultTotal::Exact { count: 0 });
    assert_eq!(names(&hidden), MAP_RULE_IDS);
    assert_eq!(hidden.filtered.hidden, 6);

    // An answer that abstained binds only the rules that ran.
    let empty = map_change(&target("no_such_name"), &mut payments())?;
    assert_eq!(names(&empty), ABSTAINED_RULE_IDS);
    assert_eq!(
        empty.version_names(),
        ["airk.map.order/1", "airk.map.target/2"]
    );
    assert_eq!(empty.total, ResultTotal::Unknown {});
    Ok(())
}

#[test]
fn repeat_runs_give_equal_answers() -> Result<()> {
    let request = change("Write the bank posting date into settlement_date");
    let first = map_change(&request, &mut payments())?;
    let second = map_change(&request, &mut payments())?;
    assert_eq!(first, second);
    // The order does not depend on the order in which evidence arrives.
    let mut reversed = payments();
    reversed.files.reverse();
    let third = map_change(&request, &mut reversed)?;
    assert_eq!(first, third);
    assert_eq!(
        serde_json::to_vec(&first.page(0, 4)?)?,
        serde_json::to_vec(&third.page(0, 4)?)?
    );
    Ok(())
}

fn dup_copies(count: usize) -> Vec<File> {
    (1..=count)
        .map(|n| {
            let id = leak(format!("m{n}::dup"));
            file(
                EXPORTER,
                &format!("src/m{n}.rs"),
                FileRole::Source,
                vec![def(id, id, 1, 1)],
                Vec::new(),
            )
        })
        .collect()
}

#[test]
fn an_incomplete_lookup_is_a_cut_where_it_is_read() -> Result<()> {
    let coverage = json!({"gap": "budget", "evidence": "coverage", "check": "narrow_request"});
    // `alpha_one` and three readers. `beta_value` names nothing, unless a
    // deadline stops its lookup.
    let fixture = |cut: bool| {
        let mut files = vec![fields()];
        for n in 1..=3 {
            files.push(reader(
                format!("src/readers/r{n}.rs"),
                format!("read_{n}"),
                &[("alpha_one", "fields.alpha_one")],
            ));
        }
        let mut fixture = selection(files, &[EXPORTER]);
        if cut {
            fixture.deadline = vec!["beta_value"];
        }
        fixture
    };
    let request = change("alpha_one beta_value");
    let mapped = [
        "edit_site definition observed exporter:src/fields.rs:1",
        "possible_consumer read observed exporter:src/readers/r1.rs:2",
        "possible_consumer read observed exporter:src/readers/r2.rs:2",
        "possible_consumer read observed exporter:src/readers/r3.rs:2",
    ];
    // The uncut control: exact, and pages may continue.
    let control = map_change(&request, &mut fixture(false))?;
    assert_eq!(rows(&control), mapped);
    assert_eq!(control.total, ResultTotal::Exact { count: 4 });
    assert!(control.stable && control.continues(0, 2));
    // One valid seed and one cut seed: the same rows, a lower bound, and no
    // continuation of an unstable prefix.
    let seeded = map_change(&request, &mut fixture(true))?;
    assert_eq!(rows(&seeded), mapped);
    assert_eq!(seeded.total, ResultTotal::AtLeast { count: 4 });
    assert!(!seeded.stable && !seeded.continues(0, 2));
    assert!(has_gap(&seeded, &coverage));

    // A trace needs a provably unique start: the cut seed could be it.
    let traced = map_change(
        &focused(request.clone(), RelationshipFocus::Trace),
        &mut fixture(false),
    )?;
    assert_eq!(
        rows(&traced),
        ["edit_site definition observed exporter:src/fields.rs:1"]
    );
    assert_eq!(traced.total, ResultTotal::Exact { count: 1 });
    let unproven = map_change(
        &focused(request, RelationshipFocus::Trace),
        &mut fixture(true),
    )?;
    assert!(unproven.relationships.is_empty());
    assert_eq!(unproven.total, ResultTotal::Unknown {});
    assert_eq!(
        missing(&unproven),
        json!([
            {"gap": "budget", "evidence": "unique_definition", "check": "qualify_target"},
            {"gap": "budget", "evidence": "coverage", "check": "narrow_request"}
        ])
    );
    assert_eq!(names(&unproven), ABSTAINED_RULE_IDS);
    // So could a competing seed that stayed ambiguous.
    let mut competing = fixture(false);
    competing
        .files
        .extend(dup_copies(2).into_iter().map(|mut file| {
            file.defs[0].name = if file.at.path == "src/m1.rs" {
                "m1::step"
            } else {
                "m2::step"
            };
            file
        }));
    let ambiguous = map_change(
        &focused(change("alpha_one step"), RelationshipFocus::Trace),
        &mut competing,
    )?;
    assert!(ambiguous.relationships.is_empty());
    assert_eq!(ambiguous.total, ResultTotal::Unknown {});
    assert_eq!(
        missing(&ambiguous),
        json!([{"gap": "ambiguous", "evidence": "unique_definition", "check": "qualify_target"}])
    );

    // An empty, incomplete lookup with an authorized definition outside the
    // selection claims neither outside-only nor missing.
    let mut outside = without_shared();
    outside.deadline = vec!["format_date"];
    let named = map_change(&target("format_date"), &mut outside.clone())?;
    assert!(named.targets.is_empty());
    assert_eq!(named.total, ResultTotal::Unknown {});
    assert!(!named.stable);
    assert_eq!(
        missing(&named),
        json!([
            {"gap": "budget", "evidence": "unique_definition", "check": "qualify_target"},
            {"gap": "budget", "evidence": "coverage", "check": "narrow_request"}
        ])
    );
    let written = map_change(&change("Use format_date"), &mut outside)?;
    assert_eq!(written.total, ResultTotal::Unknown {});
    assert_eq!(missing(&written), json!([coverage.clone()]));
    // Without the deadline, the same lookup is complete and outside.
    let settled = map_change(&target("format_date"), &mut without_shared())?;
    assert_eq!(
        missing(&settled),
        json!([{"gap": "outside_selection", "evidence": "definition", "check": "widen_selection"}])
    );

    // A candidate whose alternatives were cut keeps the cut in the map even
    // when a filter hides the candidate.
    let user = file(
        EXPORTER,
        "src/user.rs",
        FileRole::Source,
        vec![def("user", "user", 1, 3)],
        vec![r(2, UseKind::Read, "dup", Binds::Unproven)],
    );
    let mut documents = target("m1::dup");
    documents.filters.categories = vec![ResultCategory::Documents];
    for (count, cut) in [(4, false), (6, true)] {
        let mut files = dup_copies(count);
        files.push(user.clone());
        let fixture = selection(files, &[EXPORTER]);
        let all = map_change(&target("m1::dup"), &mut fixture.clone())?;
        let candidate = all
            .relationships
            .iter()
            .find(|row| row.subject.name == "user")
            .expect("the candidate reader");
        assert_eq!(
            serde_json::to_value(&candidate.target)?["candidates"]
                .as_array()
                .map(Vec::len),
            Some(4)
        );
        let filtered = map_change(&documents, &mut fixture.clone())?;
        assert!(filtered.relationships.is_empty());
        assert_eq!(filtered.filtered.hidden, 2);
        if cut {
            assert_eq!(filtered.total, ResultTotal::AtLeast { count: 0 });
            assert!(!filtered.stable);
            assert!(has_gap(&filtered, &coverage));
        } else {
            assert_eq!(filtered.total, ResultTotal::Exact { count: 0 });
            assert!(filtered.stable);
            assert!(!has_gap(&filtered, &coverage));
        }
    }
    Ok(())
}

fn field_writer(path: &str, id: &'static str) -> File {
    // 1 pub fn <id>(row: &mut PayoutRow, payout: &Payout) {
    // 2     row.settlement_date = format_date(payout.submitted_at);
    // 3 }
    file(
        EXPORTER,
        path,
        FileRole::Source,
        vec![def(id, id, 1, 3)],
        vec![
            r(
                2,
                UseKind::Assignment,
                "settlement_date",
                Binds::To("model.settlement_date"),
            )
            .field(CSV_FIELD),
        ],
    )
}

#[test]
fn a_cut_scan_names_no_unique_writer() -> Result<()> {
    // One writer sorts before the reader of the CSV column, the other after
    // the bound readers that fill the scan.
    // 1 pub fn parse(record: &CsvRecord) -> Payout {
    // 2     let submitted = record.get("settlement_date");
    // 3 }
    let parse = file(
        EXPORTER,
        "b/parse.rs",
        FileRole::Source,
        vec![def("parse", "parse", 1, 3)],
        vec![r(2, UseKind::Read, "settlement_date", Binds::Unproven).field(CSV_FIELD)],
    );
    let fixture = |fillers: usize| {
        let mut files = vec![
            model(),
            field_writer("a/first.rs", "write_first"),
            parse.clone(),
        ];
        files.extend(readers(fillers, "m"));
        files.push(field_writer("z/second.rs", "write_second"));
        selection(files, &[EXPORTER])
    };
    let reader_row = |answer: &MapAnswer| -> Result<Value> {
        let row = answer
            .relationships
            .iter()
            .find(|row| row.subject.name == "parse")
            .expect("the reader");
        Ok(serde_json::to_value(row)?)
    };
    let first = symbol_json(EXPORTER, "a/first.rs", 1, 3, "write_first");
    let second = symbol_json(EXPORTER, "z/second.rs", 1, 3, "write_second");

    // 64 references: the first writer, the reader and 62 bound readers; the
    // second writer is the 65th and is cut. The reader stays a candidate
    // with the writer it has and the budget gap.
    let cut = map_change(&target("settlement_date"), &mut fixture(62))?;
    let row = reader_row(&cut)?;
    assert_eq!(row["support"], "candidate");
    assert_eq!(row["rule"], json!({"id": "map.shared-field", "version": 1}));
    assert_eq!(
        row["target"],
        json!({"state": "unresolved", "written": "settlement_date", "candidates": [first]})
    );
    assert_eq!(row["target_citations"], json!([]));
    assert_eq!(
        row["missing"],
        json!([
            {"gap": "ambiguous", "evidence": "binding", "check": "read_source"},
            {"gap": "budget", "evidence": "unique_definition", "check": "qualify_target"}
        ])
    );
    assert!(
        !cut.relationships
            .iter()
            .any(|row| row.support == airk_core::change_map::Support::SharedField)
    );
    assert!(matches!(cut.total, ResultTotal::AtLeast { .. }));
    assert!(!cut.stable);

    // The complete control: 61 bound readers, both writers seen, and the
    // reader names both.
    let complete = map_change(&target("settlement_date"), &mut fixture(61))?;
    let row = reader_row(&complete)?;
    assert_eq!(row["support"], "candidate");
    assert_eq!(
        row["target"],
        json!({"state": "unresolved", "written": "settlement_date", "candidates": [first, second]})
    );
    assert_eq!(
        row["missing"],
        json!([{"gap": "ambiguous", "evidence": "binding", "check": "read_source"}])
    );
    assert!(matches!(complete.total, ResultTotal::Exact { .. }));
    assert!(complete.stable);
    Ok(())
}

#[test]
fn writes_on_one_line_keep_their_own_conditions() -> Result<()> {
    // 1 pub fn pick(row: &mut PayoutRow, payout: &Payout) {
    // 2     if payout.is_manual {
    // 3         row.settlement_date = payout.entered_at } else { row.settlement_date = payout.bank_at
    // 4     }
    // 5 }
    let write = || {
        r(
            3,
            UseKind::Assignment,
            "settlement_date",
            Binds::To("model.settlement_date"),
        )
    };
    let pick = file(
        EXPORTER,
        "src/pick.rs",
        FileRole::Source,
        vec![def("pick", "pick", 1, 5)],
        vec![
            write().guard(2, "payout.is_manual", false),
            write().guard(2, "payout.is_manual", true),
        ],
    );
    let answer = map_change(
        &target("settlement_date"),
        &mut selection(vec![model(), pick], &[EXPORTER]),
    )?;
    assert_eq!(
        rows(&answer),
        [
            "edit_site definition observed exporter:src/model.rs:3",
            "edit_site assignment observed exporter:src/pick.rs:3",
            "edit_site assignment observed exporter:src/pick.rs:3",
            "compatibility missing unknown exporter:src/pick.rs:3",
            "compatibility missing unknown exporter:src/pick.rs:3",
        ]
    );
    let negated = Some("!(payout.is_manual)".to_owned());
    let positive = Some("payout.is_manual".to_owned());
    assert_eq!(
        conditions(&answer),
        [None, negated.clone(), positive.clone(), negated, positive]
    );
    // Each assignment row cites its own use and its own guard.
    for row in &answer.relationships[1..3] {
        assert_eq!(
            serde_json::to_value(&row.citations)?,
            json!([
                cite_json(EXPORTER, "src/pick.rs", 3),
                cite_json(EXPORTER, "src/pick.rs", 2)
            ])
        );
        assert_eq!(
            serde_json::to_value(&row.target_citations)?,
            json!([cite_json(EXPORTER, "src/model.rs", 3)])
        );
    }
    assert_eq!(answer.total, ResultTotal::Exact { count: 5 });
    Ok(())
}

/// A caller in one file and a callee that exists only under a feature, in
/// another.
fn gated(complete: bool) -> Fixture {
    // src/fast.rs
    // 1 #[cfg(feature = "fast")]
    // 2 pub fn fast_format(value: Timestamp) -> String {
    // 3     value.to_string()
    // 4 }
    let mut callee = def("fast", "fast_format", 2, 4).guard(1, "feature = \"fast\"", false);
    if !complete {
        callee = callee.incomplete();
    }
    // src/render.rs
    // 1 pub fn render(ts: Timestamp) -> String {
    // 2     fast_format(ts)
    // 3 }
    selection(
        vec![
            file(
                EXPORTER,
                "src/fast.rs",
                FileRole::Source,
                vec![callee],
                Vec::new(),
            ),
            file(
                EXPORTER,
                "src/render.rs",
                FileRole::Source,
                vec![def("render", "render", 1, 3)],
                vec![r(2, UseKind::Call, "fast_format", Binds::To("fast"))],
            ),
        ],
        &[EXPORTER],
    )
}

#[test]
fn a_guarded_definition_carries_its_guards_at_both_ends() -> Result<()> {
    let feature = Some("feature = \"fast\"".to_owned());
    let callee_end = json!([
        span_json(EXPORTER, "src/fast.rs", 2, 4),
        cite_json(EXPORTER, "src/fast.rs", 1)
    ]);
    // An ordinary call: the callee's guard is composed and cited at its end.
    let callees = map_change(
        &focused(target("render"), RelationshipFocus::Callees),
        &mut gated(true),
    )?;
    assert_eq!(
        rows(&callees),
        ["edit_site call observed exporter:src/render.rs:2"]
    );
    let call = &callees.relationships[0];
    assert_eq!(call.condition, feature);
    assert_eq!(
        serde_json::to_value(&call.citations)?,
        json!([cite_json(EXPORTER, "src/render.rs", 2)])
    );
    assert_eq!(serde_json::to_value(&call.target_citations)?, callee_end);
    assert_eq!(callees.total, ResultTotal::Exact { count: 1 });

    // The guarded definition's own row and its caller carry the guard too.
    let mapped = map_change(&target("fast_format"), &mut gated(true))?;
    assert_eq!(
        rows(&mapped),
        [
            "edit_site definition observed exporter:src/fast.rs:2",
            "possible_consumer call observed exporter:src/render.rs:2",
        ]
    );
    assert_eq!(conditions(&mapped), [feature.clone(), feature.clone()]);
    assert_eq!(
        serde_json::to_value(&mapped.relationships[0].citations)?,
        callee_end
    );
    assert_eq!(
        serde_json::to_value(&mapped.relationships[1].target_citations)?,
        callee_end
    );

    // The trace, down and up.
    let down = map_change(&trace("render"), &mut gated(true))?;
    assert_eq!(
        rows(&down),
        [
            "edit_site definition observed exporter:src/render.rs:1",
            "edit_site call observed exporter:src/render.rs:2",
        ]
    );
    assert_eq!(conditions(&down), [None, feature.clone()]);
    assert_eq!(
        serde_json::to_value(&down.relationships[1].target_citations)?,
        callee_end
    );
    assert_eq!(down.total, ResultTotal::Exact { count: 2 });
    let up = map_change(&trace("fast_format"), &mut gated(true))?;
    assert_eq!(
        rows(&up),
        [
            "possible_consumer call observed exporter:src/render.rs:2",
            "edit_site definition observed exporter:src/fast.rs:2",
        ]
    );
    assert_eq!(conditions(&up), [feature.clone(), feature]);

    // A far-end guard that cannot be represented withholds the edge and says
    // so; the trace also reports where its path ended.
    let condition_gap =
        json!({"gap": "unsupported_format", "evidence": "condition", "check": "read_source"});
    let step_gap =
        json!({"gap": "unsupported_format", "evidence": "trace_step", "check": "read_source"});
    let withheld = map_change(
        &focused(target("render"), RelationshipFocus::Callees),
        &mut gated(false),
    )?;
    assert!(withheld.relationships.is_empty());
    assert_eq!(missing(&withheld), json!([condition_gap.clone()]));
    assert_eq!(withheld.total, ResultTotal::AtLeast { count: 0 });
    let down = map_change(&trace("render"), &mut gated(false))?;
    assert_eq!(
        rows(&down),
        ["edit_site definition observed exporter:src/render.rs:1"]
    );
    assert_eq!(
        missing(&down),
        json!([condition_gap.clone(), step_gap.clone()])
    );
    assert_eq!(down.total, ResultTotal::AtLeast { count: 1 });
    let up = map_change(&trace("fast_format"), &mut gated(false))?;
    assert!(up.relationships.is_empty());
    assert_eq!(missing(&up), json!([condition_gap, step_gap]));
    assert_eq!(up.total, ResultTotal::AtLeast { count: 0 });
    Ok(())
}
