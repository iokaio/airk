// SPDX-License-Identifier: Apache-2.0
//! Map change, outlines and cited files through the worker's entry, over real
//! folders. The service's loop around the rules is played here by one folder.
//! Every expected row is written by hand from the files above it.
use super::*;
use airk_core::{
    change_map::{ChangeMapReply, ChangeMapRequest, Support, member::MemberMapAsk},
    evidence_read::{CitedFileState, CitedPassage, MemberCopies, OutlineRead},
    evidence_reference::{EvidenceReference, reference_to},
};
use airk_kernel::change_map::Mapping;
#[cfg(windows)]
use anyhow::ensure;
use serde_json::json;
use sha2::{Digest, Sha256};

fn request(target: &str) -> Result<ChangeMapRequest> {
    Ok(serde_json::from_value(json!({
        "subject": { "kind": "target", "target": target },
        "limit": 32,
    }))?)
}

impl Folder {
    /// The whole map of one request, as the service assembles it.
    fn map(&self, grant: &Grant, request: &ChangeMapRequest) -> Result<ChangeMapReply> {
        let mut mapping = Mapping::new(request, [(grant.selection.clone(), 32 * 1024)]);
        for _ in 0..16 {
            let open = match mapping.step(false)? {
                Ok(answer) => return answer.page(0, 32),
                Err(open) => open,
            };
            for asked in open {
                let operation = MemberOperation::Map(Box::new(MemberMapAsk {
                    lookups: asked.lookups.clone(),
                    checks: Vec::new(),
                }));
                let page = self.page(grant, operation, Instant::now() + LIMIT)?;
                // An agent whom something is withheld from is always told of
                // files that may have no reader.
                let told = !grant.selection.withheld.is_empty();
                assert_eq!(page.gaps.len(), usize::from(told), "{:?}", page.gaps);
                let MemberOutput::Map(answered) = page.output else {
                    bail!("a map returns map output");
                };
                mapping.answered(asked, page.revision, answered.answers)?;
            }
        }
        bail!("the map asks without an end")
    }

    fn outline(&self, grant: &Grant, path: &str, start: u32, count: u32) -> Result<OutlineRead> {
        let page = self.page(
            grant,
            MemberOperation::Outline {
                path: path.into(),
                start,
                count,
                payload_bytes: DEFAULT_REPLY_BYTES,
            },
            Instant::now() + LIMIT,
        )?;
        match page.output {
            MemberOutput::Read(output) => match *output {
                ReadOutput::Outline(outline) => Ok(*outline),
                other => bail!("not an outline: {other:?}"),
            },
            other => bail!("not a read: {other:?}"),
        }
    }

    fn cited(
        &self,
        grant: &Grant,
        path: &str,
        content_hash: Sha256Digest,
    ) -> Result<std::result::Result<CitedFileState, EvidenceRefused>> {
        let operation = MemberOperation::CitedFile {
            at: at(primary(), path),
            content_hash,
        };
        match self.reply(grant, operation, Instant::now() + LIMIT)? {
            EvidenceMemberReply::Page(page) => match page.output {
                MemberOutput::CitedFile(state) => Ok(Ok(state)),
                other => bail!("not a cited file: {other:?}"),
            },
            EvidenceMemberReply::Refused { code, .. } => Ok(Err(code)),
            other => bail!("expected a page, got {other:?}"),
        }
    }

    fn copies(&self, grant: &Grant, content_hash: Sha256Digest) -> Result<MemberCopies> {
        let operation = MemberOperation::Copies { content_hash };
        match self.page(grant, operation, Instant::now() + LIMIT)?.output {
            MemberOutput::Copies(found) => Ok(found),
            other => bail!("not copies: {other:?}"),
        }
    }

    fn hash(&self, path: &str) -> Result<Sha256Digest> {
        let bytes = fs::read(self.root.path().join(path))?;
        Ok(Sha256Digest::from_bytes(Sha256::digest(&bytes).into()))
    }
}

/// Role, support, basis, the near end, its first citation and the far end.
fn rows(map: &ChangeMapReply) -> Vec<String> {
    let place = |citation: &airk_core::evidence_report::EvidenceCitation| {
        let cells = citation.cells.as_deref();
        match (&citation.location, cells) {
            (DocumentLocation::Lines { start, end }, _) if start == end => {
                format!("{}:{start}", citation.at.path)
            }
            (DocumentLocation::Lines { start, end }, _) => {
                format!("{}:{start}-{end}", citation.at.path)
            }
            (DocumentLocation::WorksheetRow { sheet, .. }, Some(cells)) => {
                format!("{} {sheet}!{cells}", citation.at.path)
            }
            (other, _) => format!("{} {other:?}", citation.at.path),
        }
    };
    map.relationships
        .iter()
        .map(|row| {
            let far = match &row.target {
                RelationTarget::Resolved { subject } => subject.name.clone(),
                RelationTarget::Unresolved { written, .. } => format!("? {written}"),
                RelationTarget::OutsideSelection {} => "outside".into(),
            };
            let condition = row
                .condition
                .as_ref()
                .map(|condition| format!(" when {condition}"))
                .unwrap_or_default();
            // A reference is the one of the first citation, at both ends.
            assert_eq!(row.reference, row.citations.first().and_then(reference_to));
            format!(
                "{} {} {} | {} at {} | {:?} {far}{condition}",
                snake(&row.role),
                snake(&row.support),
                snake(&row.basis),
                row.subject.name,
                place(&row.citations[0]),
                row.relation,
            )
        })
        .collect()
}

fn snake(value: &impl serde::Serialize) -> String {
    serde_json::to_value(value)
        .ok()
        .and_then(|value| value.as_str().map(str::to_owned))
        .unwrap_or_default()
}

fn workspace() -> Result<Folder> {
    let root = tempfile::tempdir()?;
    let from = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/workbench-v2/workspace");
    for path in [
        "exporter/src/csv.rs",
        "exporter/checks/test_csv_export.py",
        "exporter/docs/export.md",
        "importer/tests/payout.rs",
        "payments/Payments.xlsx",
        "payments/payments-spec.md",
    ] {
        let to = root.path().join(path);
        fs::create_dir_all(to.parent().context("parent")?)?;
        fs::copy(from.join(path), to)?;
    }
    prepared(root, None)
}

/// The Payments example of the product, as its files are. The comment above
/// line 87 of the exporter cites the workbook cell, the test reads the
/// exporter's source, and nothing in the importer names the field.
#[test]
fn the_payments_example_is_mapped_from_its_cell_to_the_open_consumer() -> Result<()> {
    let folder = workspace()?;
    let map = folder.map(&folder.grant("", &[]), &request("settlement_date")?)?;
    assert_eq!(
        rows(&map),
        [
            "edit_site definition observed | settlement_date at exporter/src/csv.rs:87 | Declares settlement_date",
            "requirement documented_definition documented | Payouts!D18 at payments/Payments.xlsx Payouts!D18 | Documents settlement_date",
            "test source_check observed | test_settlement_uses_submission_date at exporter/checks/test_csv_export.py:28 | Tests settlement_date",
            // Line 93 takes the value and drops it; line 87 calls a method
            // whose receiver has no written type.
            "possible_consumer read observed | write_payout_row at exporter/src/csv.rs:93 | Consumes settlement_date",
            "edit_site assignment observed | write_payout_row at exporter/src/csv.rs:87 | Produces settlement_date",
            "requirement candidate inferred | export.md at exporter/docs/export.md:7 | Mentions ? settlement_date",
            "edit_site candidate inferred | write_payout_row at exporter/src/csv.rs:87 | Calls ? date",
            "requirement candidate inferred | payments-spec.md at payments/payments-spec.md:5 | Mentions ? settlement_date",
            "requirement candidate inferred | payments-spec.md at payments/payments-spec.md:7 | Documents ? settlement_date",
            "compatibility missing unknown | write_payout_row at exporter/src/csv.rs:87 | Produces ? settlement_date",
        ]
    );
    Ok(())
}

/// The ordinary place of Rust tests: a file of its own that only a test build
/// has. Its use of the target is an observed test, and stays a candidate behind
/// any other condition.
#[test]
fn a_test_beside_its_module_is_an_observed_test() -> Result<()> {
    let tests = |condition: &str| -> Result<Vec<String>> {
        let root = tempfile::tempdir()?;
        let money =
            format!("pub fn total(n: u32) -> u32 {{ n + n }}\n\n#[cfg({condition})]\nmod tests;\n");
        write(
            root.path(),
            &owned(&[
                (
                    "Cargo.toml",
                    "[package]\nname = \"money\"\nversion = \"1.0.0\"\n",
                ),
                ("src/lib.rs", "pub mod money;\n"),
                ("src/money.rs", &money),
                (
                    "src/money/tests.rs",
                    "use super::total;\n\n#[test]\nfn doubles() {\n    let twice = total(2);\n    assert!(twice == 4);\n}\n",
                ),
            ]),
        )?;
        let folder = prepared(root, None)?;
        let map = folder.map(&folder.grant("", &[]), &request("total")?)?;
        Ok(rows(&map)
            .into_iter()
            .filter(|row| row.contains("doubles"))
            .collect())
    };
    assert_eq!(
        tests("test")?,
        ["test reference observed | doubles at src/money/tests.rs:5 | References total"]
    );
    assert_eq!(
        tests("all(test, unix)")?,
        ["test candidate inferred | doubles at src/money/tests.rs:5 | References ? total"]
    );
    Ok(())
}

const EXPORTER: &str = r#"use serde::Serialize;

#[derive(Serialize)]
pub struct Row {
    /// Defined at Payments.xlsx cell Payouts!D18.
    pub settlement_date: String,
}

pub fn export(out: &mut csv::Writer<Vec<u8>>, posted: Option<&str>) {
    if let Some(day) = posted {
        let row = Row { settlement_date: day.to_string() };
        out.serialize(row);
    }
}
"#;
const EXPORTER_TEST: &str = r#"import pathlib

SOURCE = (pathlib.Path(__file__).resolve().parents[1] / "src" / "lib.rs").read_text()


def test_the_field_is_exported():
    assert "pub settlement_date: String" in SOURCE
"#;
const IMPORTER: &str = r#"import csv


def load(path):
    for row in csv.DictReader(open(path)):
        yield row["settlement_date"]
"#;

fn journey(importer: bool) -> Result<Folder> {
    let root = tempfile::tempdir()?;
    let mut files = owned(&[
        (
            "exporter/Cargo.toml",
            "[package]\nname = \"exporter\"\nversion = \"1.0.0\"\n",
        ),
        ("exporter/src/lib.rs", EXPORTER),
        ("exporter/tests/test_export.py", EXPORTER_TEST),
        (
            "importer/pyproject.toml",
            "[project]\nname = \"importer\"\nversion = \"1.0.0\"\n",
        ),
    ]);
    if importer {
        files.extend(owned(&[("importer/load.py", IMPORTER)]));
    }
    write(root.path(), &files)?;
    fs::create_dir_all(root.path().join("docs"))?;
    fs::write(root.path().join("docs/Payments.xlsx"), PAYMENTS)?;
    prepared(root, None)
}

/// The complete path of one field: the cell that defines it, the assignment
/// under its condition, the assertion about its source, and the reader in
/// another component, which only the shared field name suggests.
#[test]
fn a_field_is_followed_from_its_cell_to_a_possible_consumer() -> Result<()> {
    let folder = journey(true)?;
    let map = folder.map(&folder.grant("", &[]), &request("Row.settlement_date")?)?;
    assert_eq!(
        rows(&map),
        [
            "edit_site definition observed | settlement_date at exporter/src/lib.rs:6 | Declares settlement_date",
            "requirement documented_definition documented | Payouts!D18 at docs/Payments.xlsx Payouts!D18 | Documents settlement_date",
            "test source_check observed | test_the_field_is_exported at exporter/tests/test_export.py:7 | Tests settlement_date",
            "possible_consumer shared_field inferred | load at importer/load.py:6 | Consumes export when let Some(day) = posted",
            "edit_site assignment observed | export at exporter/src/lib.rs:11 | Produces settlement_date when let Some(day) = posted",
            "compatibility missing unknown | export at exporter/src/lib.rs:11 | Produces ? settlement_date when let Some(day) = posted",
        ]
    );
    // What is still open names the check that would settle it, and it did not
    // run: no process starts in this read.
    let open: Vec<_> = map
        .missing
        .iter()
        .map(|missing| snake(&missing.check))
        .collect();
    assert_eq!(open, ["end_to_end_test"]);
    Ok(())
}

/// Without the importer nothing says that the field is read, and the map says
/// that it is unknown.
#[test]
fn a_missing_importer_leaves_the_consumer_unknown() -> Result<()> {
    let folder = journey(false)?;
    let map = folder.map(&folder.grant("", &[]), &request("Row.settlement_date")?)?;
    assert!(
        map.relationships
            .iter()
            .all(|row| row.support != Support::SharedField)
    );
    let open = map
        .relationships
        .iter()
        .find(|row| row.support == Support::Missing)
        .context("the open consumer")?;
    let missing = &open.missing[0];
    assert_eq!(
        (snake(&missing.evidence), snake(&missing.check)),
        ("consumer".into(), "consumer_check".into())
    );
    assert_eq!(snake(&open.basis), "unknown");
    assert!(open.target_citations.is_empty() && open.target_reference.is_none());
    Ok(())
}

/// A second workbook with the cited name leaves the cell unbound.
#[test]
fn two_workbooks_with_the_cited_name_document_nothing() -> Result<()> {
    let folder = journey(true)?;
    fs::create_dir_all(folder.root.path().join("old"))?;
    fs::write(folder.root.path().join("old/Payments.xlsx"), PAYMENTS)?;
    folder.owner.index()?;
    let map = folder.map(&folder.grant("", &[]), &request("Row.settlement_date")?)?;
    assert!(
        map.relationships
            .iter()
            .all(|row| row.support != Support::DocumentedDefinition)
    );
    // With the selection narrowed to one of them, the cell is bound again.
    let map = folder.map(
        &folder.grant("", &["old"]),
        &request("Row.settlement_date")?,
    )?;
    assert!(
        map.relationships
            .iter()
            .any(|row| row.support == Support::DocumentedDefinition)
    );
    Ok(())
}

/// The comment writes a folder, so a workbook of the same name elsewhere is
/// another one. Where the path fits, the comment that makes the link is cited.
#[test]
fn a_cited_workbook_counts_with_its_folder() -> Result<()> {
    let mapped = |cited: &str| -> Result<ChangeMapReply> {
        let folder = journey(true)?;
        let text = EXPORTER.replace("Payments.xlsx", cited);
        fs::write(folder.root.path().join("exporter/src/lib.rs"), text)?;
        folder.owner.index()?;
        folder.map(&folder.grant("", &[]), &request("Row.settlement_date")?)
    };
    let documented = |map: &ChangeMapReply| {
        let mut rows = map.relationships.iter();
        rows.find(|row| row.support == Support::DocumentedDefinition)
            .cloned()
    };
    assert_eq!(documented(&mapped("archive/Payments.xlsx")?), None);
    let row = documented(&mapped("docs/Payments.xlsx")?).context("the cell")?;
    let far: Vec<_> = row
        .target_citations
        .iter()
        .map(|citation| (citation.at.path.as_str(), &citation.location))
        .collect();
    // The field, then the comment on the line above it.
    assert_eq!(
        far,
        [
            (
                "exporter/src/lib.rs",
                &DocumentLocation::Lines { start: 6, end: 6 }
            ),
            (
                "exporter/src/lib.rs",
                &DocumentLocation::Lines { start: 5, end: 5 }
            ),
        ]
    );
    Ok(())
}

/// Two cells of one row that both define a phrase are two places.
#[test]
fn two_cells_of_one_row_that_define_a_phrase_are_both_kept() -> Result<()> {
    let sheet = r#"<worksheet><sheetData><row r="2"><c r="A2" t="inlineStr"><is><t>Bank day: when the bank posts.</t></is></c><c r="B2" t="inlineStr"><is><t>Bank day: when the payout is due.</t></is></c></row></sheetData></worksheet>"#;
    let book = package(&[
        (
            "xl/workbook.xml",
            r#"<workbook xmlns:r="r"><sheets><sheet name="Terms" r:id="r1"/></sheets></workbook>"#,
        ),
        (
            "xl/_rels/workbook.xml.rels",
            r#"<Relationships><Relationship Id="r1" Type="o/worksheet" Target="worksheets/sheet1.xml"/></Relationships>"#,
        ),
        ("xl/worksheets/sheet1.xml", sheet),
    ]);
    let root = tempfile::tempdir()?;
    fs::write(root.path().join("terms.xlsx"), book)?;
    let folder = prepared(root, None)?;
    let map = folder.map(&folder.grant("", &[]), &request("Bank day")?)?;
    let names: Vec<_> = map.targets.iter().map(|target| &target.name).collect();
    assert_eq!(names, ["Terms!A2", "Terms!B2"]);
    // Each defines the phrase, and is a candidate beside the other one.
    let cells = |support: Support| -> Vec<_> {
        let rows = map.relationships.iter();
        rows.filter(|row| row.support == support)
            .filter_map(|row| row.citations[0].cells.as_deref())
            .collect()
    };
    assert_eq!(cells(Support::DocumentedDefinition), ["A2", "B2"]);
    assert_eq!(cells(Support::Candidate), ["A2", "B2"]);
    let ambiguous = map.missing.iter().any(|gap| snake(&gap.gap) == "ambiguous");
    assert!(ambiguous, "{:?}", map.missing);
    Ok(())
}

/// What an agent may not read changes nothing that it is told: the map over a
/// folder with a withheld part is the map of a folder that never had it.
#[test]
fn a_withheld_folder_changes_no_map_of_an_agent() -> Result<()> {
    let quiet = journey(true)?;
    let loud = journey(true)?;
    write(
        loud.root.path(),
        &owned(&[
            ("private/src/lib.rs", EXPORTER),
            ("private/reader.py", IMPORTER),
            ("private/notes.md", "Settlement date: something else.\n"),
        ]),
    )?;
    fs::write(loud.root.path().join("private/Payments.xlsx"), PAYMENTS)?;
    loud.owner.index()?;
    for target in [
        "Row.settlement_date",
        "export",
        "private/src/lib.rs",
        "load",
    ] {
        let request = request(target)?;
        let map = |folder: &Folder| -> Result<serde_json::Value> {
            let map = folder.map(&folder.agent(&["private"]), &request)?;
            let mut map = serde_json::to_value(map)?;
            // Two folders have two publications.
            blank(&mut map, "revision");
            Ok(map)
        };
        assert_eq!(map(&loud)?, map(&quiet)?, "{target}");
    }
    // The owner sees that the name is not the only one.
    let owner = loud.map(&loud.grant("", &[]), &request("Row.settlement_date")?)?;
    assert_eq!(owner.targets.len(), 2);
    Ok(())
}

fn blank(value: &mut serde_json::Value, key: &str) {
    match value {
        serde_json::Value::Object(fields) => {
            fields.remove(key);
            fields.values_mut().for_each(|value| blank(value, key));
        }
        serde_json::Value::Array(items) => items.iter_mut().for_each(|value| blank(value, key)),
        _ => {}
    }
}

/// An outline has its own pages, and an empty one is an answer.
#[test]
fn an_outline_has_pages_of_definitions_or_of_headings() -> Result<()> {
    let folder = folder(
        &owned(&[
            (
                "a.rs",
                "mod m {\n    fn one() {}\n    fn two() {}\n}\nfn three() {}\n",
            ),
            ("empty.rs", "// nothing is defined here\n"),
            (
                "doc.md",
                "# One\n\ntext\n\n## Two\n\ntext\n\n### Three\n\ntext\n",
            ),
        ]),
        None,
    )?;
    let grant = folder.grant("", &[]);
    let names = |outline: &OutlineRead| -> Vec<(u32, String)> {
        outline
            .entries
            .iter()
            .map(|entry| (entry.level, entry.name.clone()))
            .collect()
    };
    let first = folder.outline(&grant, "a.rs", 0, 3)?;
    assert_eq!(first.total, ResultTotal::Exact { count: 4 });
    assert_eq!(
        names(&first),
        [(0, "m".into()), (1, "one".into()), (1, "two".into())]
    );
    assert_eq!(first.verification, SourceCheckState::Matched);
    assert_eq!(
        names(&folder.outline(&grant, "a.rs", 3, 3)?),
        [(0, "three".into())]
    );
    let empty = folder.outline(&grant, "empty.rs", 0, 3)?;
    assert_eq!(empty.total, ResultTotal::Exact { count: 0 });
    assert!(empty.entries.is_empty());
    assert_eq!(
        names(&folder.outline(&grant, "doc.md", 0, 100)?),
        [(0, "One".into()), (1, "Two".into()), (2, "Three".into())]
    );
    // Without the place, or with it withheld, the file is not there.
    for (grant, path) in [
        (folder.grant("", &["a.rs"]), "a.rs"),
        (folder.agent(&["a.rs"]), "a.rs"),
        (folder.grant("", &[]), "none.rs"),
    ] {
        let operation = MemberOperation::Outline {
            path: path.into(),
            start: 0,
            count: 3,
            payload_bytes: DEFAULT_REPLY_BYTES,
        };
        let reply = folder.reply(&grant, operation, Instant::now() + LIMIT)?;
        assert!(
            matches!(
                reply,
                EvidenceMemberReply::Refused {
                    code: EvidenceRefused::LocationNotFound,
                    ..
                }
            ),
            "{reply:?}"
        );
    }
    Ok(())
}

/// The state of a cited file is the one of the live file, never of the index.
#[test]
fn a_cited_file_is_judged_where_it_lies_now() -> Result<()> {
    let folder = folder(
        &owned(&[
            ("a/kept.rs", "fn kept() {}\n"),
            ("a/edited.rs", "fn edited() {}\n"),
            ("a/moved.rs", "fn moved() {}\n"),
            ("a/gone.rs", "fn gone() {}\n"),
        ]),
        None,
    )?;
    let owner = folder.grant("", &[]);
    let hashes = ["kept", "edited", "moved", "gone"]
        .map(|name| folder.hash(&format!("a/{name}.rs")).expect("indexed"));
    let place = |path: &str| folder.root.path().join(path);
    fs::write(place("a/edited.rs"), "fn edited() { }\n")?;
    fs::create_dir(place("b"))?;
    fs::rename(place("a/moved.rs"), place("b/moved.rs"))?;
    fs::remove_file(place("a/gone.rs"))?;
    // The index still knows the old state.
    let state = |path: &str, hash| folder.cited(&owner, path, hash);
    assert_eq!(state("a/kept.rs", hashes[0])?, Ok(CitedFileState::Matched));
    assert_eq!(
        state("a/edited.rs", hashes[1])?,
        Ok(CitedFileState::Changed)
    );
    assert_eq!(state("a/moved.rs", hashes[2])?, Ok(CitedFileState::Gone));
    assert_eq!(state("a/gone.rs", hashes[3])?, Ok(CitedFileState::Gone));
    // The new place is not indexed, so the index names no copy yet.
    let none = folder.copies(&owner, hashes[2])?;
    assert_eq!((none.count, none.complete), (0, true));
    folder.owner.index()?;
    let one = folder.copies(&owner, hashes[2])?;
    assert_eq!((one.count, one.complete), (1, true));
    assert_eq!(one.places[0].path, "b/moved.rs");
    assert_eq!(folder.copies(&owner, hashes[3])?.count, 0);
    // A copy that the index still names but that is gone is none.
    fs::remove_file(place("b/moved.rs"))?;
    assert_eq!(folder.copies(&owner, hashes[2])?.count, 0);
    // Places that the index does not hold any more, or never held. The owner
    // is told only whether something lies there; it is not read.
    for path in ["a/moved.rs", "a/invented.rs", "none/invented.rs"] {
        assert_eq!(
            state(path, hashes[2])?,
            Ok(CitedFileState::Absent),
            "{path}"
        );
    }
    fs::write(place("a/moved.rs"), "fn moved() {}\n")?;
    assert_eq!(
        state("a/moved.rs", hashes[2])?,
        Ok(CitedFileState::NotIndexed)
    );
    Ok(())
}

/// A directory link: a junction on Windows, which needs no privilege.
fn link_directory(link: &Path, target: &Path) -> Result<()> {
    #[cfg(unix)]
    std::os::unix::fs::symlink(target, link)?;
    #[cfg(windows)]
    {
        let status = std::process::Command::new("cmd")
            .args(["/C", "mklink", "/J"])
            .arg(link)
            .arg(target)
            .stdout(std::process::Stdio::null())
            .status()?;
        ensure!(status.success(), "no junction");
    }
    Ok(())
}

/// "Gone" needs a proof. A link where the folder was, dangling or not, says
/// nothing about the file, and neither does it about a copy.
#[test]
fn a_link_on_the_way_proves_nothing_about_a_cited_file() -> Result<()> {
    let folder = folder(&owned(&[("a/kept.rs", "fn kept() {}\n")]), None)?;
    let owner = folder.grant("", &[]);
    let hash = folder.hash("a/kept.rs")?;
    let elsewhere = tempfile::tempdir()?;
    let target = elsewhere.path().join("a");
    fs::rename(folder.root.path().join("a"), &target)?;
    let kept = folder.cited(&owner, "a/kept.rs", hash)?;
    assert_eq!(kept, Ok(CitedFileState::Gone));
    link_directory(&folder.root.path().join("a"), &target)?;
    for dangling in [false, true] {
        if dangling {
            fs::remove_dir_all(&target)?;
        }
        assert_eq!(
            folder.cited(&owner, "a/kept.rs", hash)?,
            Ok(CitedFileState::Unchecked),
            "dangling: {dangling}"
        );
        let copies = folder.copies(&owner, hash)?;
        assert_eq!((copies.count, copies.complete), (0, false), "{dangling}");
    }
    Ok(())
}

/// Another directory at the path of the source root is not the indexed folder,
/// whatever it holds.
#[test]
fn a_replaced_source_root_answers_for_no_cited_file() -> Result<()> {
    let holder = tempfile::tempdir()?;
    let folder = folder(&owned(&[("kept.rs", "fn kept() {}\n")]), None)?;
    let owner = folder.grant("", &[]);
    let hash = folder.hash("kept.rs")?;
    assert_eq!(
        folder.cited(&owner, "kept.rs", hash)?,
        Ok(CitedFileState::Matched)
    );
    let root = folder.root.path().to_owned();
    fs::rename(&root, holder.path().join("first"))?;
    fs::create_dir(&root)?;
    fs::write(root.join("kept.rs"), "fn kept() {}\n")?;
    for path in ["kept.rs", "invented.rs"] {
        let judged = folder.cited(&owner, path, hash)?;
        assert!(
            matches!(
                judged,
                Ok(CitedFileState::Unchecked | CitedFileState::NotIndexed)
            ),
            "{path}: {judged:?}"
        );
    }
    let copies = folder.copies(&owner, hash)?;
    assert_eq!((copies.count, copies.complete), (0, false));
    // A scan of the directory that is there now makes it the folder again.
    folder.owner.index()?;
    assert_eq!(
        folder.cited(&owner, "kept.rs", hash)?,
        Ok(CitedFileState::Matched)
    );
    Ok(())
}

/// Copies are counted, two of them named, and only those the reader may see.
#[test]
fn copies_are_counted_within_what_the_reader_may_read() -> Result<()> {
    let text = "fn same() {}\n";
    let folder = folder(
        &owned(&[
            ("a.rs", text),
            ("b.rs", text),
            ("c.rs", text),
            ("private/d.rs", text),
        ]),
        None,
    )?;
    let hash = folder.hash("a.rs")?;
    let all = folder.copies(&folder.grant("", &[]), hash)?;
    assert_eq!((all.count, all.places.len(), all.complete), (4, 2, true));
    let agent = folder.copies(&folder.agent(&["private"]), hash)?;
    assert_eq!((agent.count, agent.complete), (3, true));
    assert!(!all.contradicted && !agent.contradicted);
    // A withheld place and one that never existed are the same to an agent.
    let agent = folder.agent(&["private"]);
    for path in ["private/d.rs", "private/none.rs", "none.rs"] {
        assert_eq!(
            folder.cited(&agent, path, hash)?,
            Err(EvidenceRefused::ReferenceNotFound),
            "{path}"
        );
    }
    // A listed file that was edited or removed since is no copy, and it proves
    // that the index is behind. The one that is withheld proves nothing.
    let edited = |path: &str, text: Option<&str>| match text {
        Some(text) => fs::write(folder.root.path().join(path), text),
        None => fs::remove_file(folder.root.path().join(path)),
    };
    edited("private/d.rs", Some("fn other() {}\n"))?;
    let seen = |grant: &Grant| -> Result<(u32, bool, bool)> {
        let found = folder.copies(grant, hash)?;
        Ok((found.count, found.complete, found.contradicted))
    };
    assert_eq!(seen(&agent)?, (3, true, false));
    assert_eq!(seen(&folder.grant("", &[]))?, (3, true, true));
    edited("private/d.rs", Some(text))?;
    edited("c.rs", None)?;
    assert_eq!(seen(&agent)?, (2, true, true));
    Ok(())
}

/// To an agent every place that the index does not hold is the same: a removed
/// file, one that was never there, a new one and one that a rule keeps out.
/// While the index still holds a file, its loss is told.
#[test]
fn an_agent_cannot_probe_for_a_file_that_is_not_indexed() -> Result<()> {
    let folder = folder(
        &owned(&[
            ("a.rs", "fn a() {}\n"),
            ("b.rs", "fn b() {}\n"),
            (".env", "KEY=value\n"),
            ("private/c.rs", "fn c() {}\n"),
        ]),
        None,
    )?;
    let (hash, secret) = (folder.hash("b.rs")?, folder.hash(".env")?);
    let open = folder.agent(&[]);
    let place = |path: &str| folder.root.path().join(path);
    fs::remove_file(place("b.rs"))?;
    assert_eq!(folder.cited(&open, "b.rs", hash)?, Ok(CitedFileState::Gone));
    folder.owner.index()?;
    fs::write(place("new.rs"), "fn b() {}\n")?;
    for (path, expected) in [
        ("b.rs", hash),
        ("invented.rs", hash),
        ("new.rs", hash),
        (".env", secret),
        (".env", hash),
    ] {
        assert_eq!(
            folder.cited(&open, path, expected)?,
            Ok(CitedFileState::NotIndexed),
            "{path}"
        );
        // Any other folder does not even say that much.
        assert_eq!(
            folder.cited(&folder.agent(&["private"]), path, expected)?,
            Err(EvidenceRefused::ReferenceNotFound),
            "{path}"
        );
    }
    Ok(())
}

/// A cited passage is read only from the content that was cited.
#[test]
fn a_cited_passage_is_read_until_the_index_has_other_content() -> Result<()> {
    let folder = folder(&owned(&[("a.rs", "fn a() {}\nfn b() {}\n")]), None)?;
    let grant = folder.grant("", &[]);
    let hash = folder.hash("a.rs")?;
    let read = |hash| -> Result<EvidenceMemberReply> {
        let operation = MemberOperation::Read {
            request: serde_json::from_value(json!({ "path": "a.rs" }))?,
            lines: Some(LineSpan { start: 2, end: 2 }),
            binding: Sha256Digest::from_bytes([9; 32]),
            payload_bytes: DEFAULT_REPLY_BYTES,
            cited: Some(Box::new(CitedPassage {
                content_hash: hash,
                location: DocumentLocation::Lines { start: 2, end: 2 },
            })),
        };
        folder.reply(&grant, operation, Instant::now() + LIMIT)
    };
    let EvidenceMemberReply::Page(page) = read(hash)? else {
        bail!("the cited content is indexed");
    };
    let MemberOutput::Read(output) = page.output else {
        bail!("a read returns read output");
    };
    let ReadOutput::Code(code) = *output else {
        bail!("code");
    };
    assert_eq!(code.text, "fn b() {}");
    let reference = EvidenceReference::parse(code.reference.as_deref().context("a reference")?)?;
    assert_eq!((reference.content_hash, reference.at), (hash, code.at));
    let other = read(Sha256Digest::from_bytes([1; 32]))?;
    assert!(matches!(
        other,
        EvidenceMemberReply::Refused {
            code: EvidenceRefused::ReferenceChanged,
            ..
        }
    ));
    Ok(())
}

/// A citation may name more lines than one read shows. The read then says that
/// it is cut, and a citation past the end of the file names nothing.
#[test]
fn a_long_cited_passage_is_shown_as_cut() -> Result<()> {
    let text: String = (1..=2_600).map(|line| format!("// {line}\n")).collect();
    let folder = folder(&owned(&[("long.rs", &text)]), None)?;
    let grant = folder.grant("", &[]);
    let hash = folder.hash("long.rs")?;
    let read = |start: usize, end: usize| -> Result<EvidenceMemberReply> {
        let operation = MemberOperation::Read {
            request: serde_json::from_value(json!({ "path": "long.rs" }))?,
            lines: None,
            binding: Sha256Digest::from_bytes([9; 32]),
            payload_bytes: DEFAULT_REPLY_BYTES,
            cited: Some(Box::new(CitedPassage {
                content_hash: hash,
                location: DocumentLocation::Lines { start, end },
            })),
        };
        folder.reply(&grant, operation, Instant::now() + LIMIT)
    };
    for (start, end, last, truncated) in [
        (101, 2_100, 2_100, false),
        (101, 2_101, 2_100, true),
        (101, 2_600, 2_100, true),
    ] {
        let EvidenceMemberReply::Page(page) = read(start, end)? else {
            bail!("the cited passage is indexed");
        };
        let MemberOutput::Read(output) = page.output else {
            bail!("a read returns read output");
        };
        let ReadOutput::Code(code) = *output else {
            bail!("code");
        };
        assert_eq!(code.text.lines().next(), Some("// 101"));
        assert_eq!(
            code.text.lines().last(),
            Some(format!("// {last}").as_str())
        );
        assert_eq!(code.truncated, truncated, "{start}-{end}");
    }
    assert!(matches!(
        read(2_590, 2_601)?,
        EvidenceMemberReply::Refused {
            code: EvidenceRefused::ReferenceNotFound,
            ..
        }
    ));
    Ok(())
}
