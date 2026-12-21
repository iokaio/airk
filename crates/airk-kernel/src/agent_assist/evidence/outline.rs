// SPDX-License-Identifier: Apache-2.0
//! The outline of one indexed file: the definitions of a code file, or the
//! headings, slides, tables and worksheets of a document. Every entry comes
//! from the indexed facts and cites its own place.
use super::{MAX_TEXT_BYTES, Stopped, bounded, digest, encloses};
use airk_core::{
    Artifact, DocumentLocation, Fact,
    evidence_read::{MAX_OUTLINE_ENTRIES, OutlineEntry},
    evidence_reference::reference_to,
    evidence_report::{EvidenceCitation, citable},
    identity::RevisionToken,
    location_selection::Location,
    result_page::ResultTotal,
};
use anyhow::{Result, ensure};
use std::{
    borrow::Cow,
    cmp::Reverse,
    collections::{BTreeMap, BTreeSet},
};

/// Facts and passages looked at between two looks at the time.
const LOOK_EVERY: usize = 1024;

/// One part of a file before it is cited.
struct Part<'a> {
    line: usize,
    level: usize,
    kind: &'a str,
    name: Name<'a>,
    location: &'a DocumentLocation,
}

/// A name that is written only for an entry that is shown.
#[derive(PartialEq, Eq)]
enum Name<'a> {
    Is(&'a str),
    Slide(usize),
    Table(usize, usize),
}

/// The entries `start` to `start + count` of the outline, and how many there
/// are. Every page is cut from the same list.
#[allow(clippy::too_many_arguments)]
pub(super) fn outline(
    artifact: &Artifact,
    document: bool,
    at: &Location,
    revision: RevisionToken,
    start: usize,
    count: usize,
    stopped: &Stopped,
) -> Result<(Vec<OutlineEntry>, ResultTotal)> {
    let reachable = MAX_OUTLINE_ENTRIES as usize;
    let mut parts = if document {
        sections(artifact, reachable + 1, stopped)?
    } else {
        definitions(artifact, reachable + 1, stopped)?
    };
    let total = if parts.len() > reachable {
        parts.truncate(reachable);
        ResultTotal::AtLeast {
            count: reachable as u64,
        }
    } else {
        ResultTotal::Exact {
            count: parts.len() as u64,
        }
    };
    let content_hash = digest(&artifact.content_hash)?;
    let shown = start.min(parts.len())..start.saturating_add(count).min(parts.len());
    let tables = parts[shown.clone()]
        .iter()
        .filter_map(|part| match part.name {
            Name::Table(table, row) => Some((table, row)),
            _ => None,
        });
    let mut tables = table_names(artifact, tables, stopped)?;
    let entries = parts
        .drain(shown)
        .map(|part| {
            let name = match part.name {
                Name::Is(name) => Cow::Borrowed(name),
                Name::Slide(number) => format!("Slide {number}").into(),
                Name::Table(table, row) => tables.remove(&(table, row)).unwrap_or_default().into(),
            };
            let citation = EvidenceCitation::new(
                at.clone(),
                revision,
                content_hash,
                part.location.clone(),
                None,
            )?;
            Ok(OutlineEntry {
                level: u32::try_from(part.level)?,
                kind: part.kind.to_owned(),
                name: bounded(&name),
                reference: reference_to(&citation),
                citation,
            })
        })
        .collect::<Result<_>>()?;
    Ok((entries, total))
}

fn look(at: usize, stopped: &Stopped) -> Result<()> {
    ensure!(
        !at.is_multiple_of(LOOK_EVERY) || !stopped(),
        "the outline ran out of time"
    );
    Ok(())
}

/// The first `most` definitions in file order. One that lies inside another is
/// one level deeper.
fn definitions<'a>(
    artifact: &'a Artifact,
    most: usize,
    stopped: &Stopped,
) -> Result<Vec<Part<'a>>> {
    let place = |fact: &Fact| {
        let span = fact.code.as_ref().and_then(|code| code.span.as_ref());
        span.map(|span| (span.start_byte, Reverse(span.end_byte)))
    };
    let mut defined: Vec<&Fact> = Vec::new();
    for (at, fact) in artifact.facts.iter().enumerate() {
        look(at, stopped)?;
        if fact.kind == "definition" && citable(&fact.location) {
            defined.push(fact);
        }
    }
    defined.sort_by_key(|fact| (fact.start_line, place(fact), Reverse(fact.end_line)));
    defined.dedup_by(|one, two| {
        one.name == two.name && one.location == two.location && place(one) == place(two)
    });
    defined.truncate(most);
    let mut open: Vec<&Fact> = Vec::new();
    let mut parts = Vec::with_capacity(defined.len());
    for (at, fact) in defined.into_iter().enumerate() {
        look(at, stopped)?;
        while open.last().is_some_and(|outer| !encloses(outer, fact)) {
            open.pop();
        }
        parts.push(Part {
            line: fact.start_line,
            level: open.len(),
            kind: &fact.syntax_kind,
            name: Name::Is(&fact.name),
            location: &fact.location,
        });
        open.push(fact);
    }
    Ok(parts)
}

/// The first `most` headings, slides, tables and worksheets in document order.
fn sections<'a>(artifact: &'a Artifact, most: usize, stopped: &Stopped) -> Result<Vec<Part<'a>>> {
    let mut parts = Vec::new();
    let mut titles: BTreeMap<usize, &str> = BTreeMap::new();
    for (at, fact) in artifact.facts.iter().enumerate() {
        look(at, stopped)?;
        let heading = |document: &&airk_core::DocumentEvidence| document.basis.ends_with("heading");
        let Some(document) = fact.document.as_ref().filter(heading) else {
            continue;
        };
        if fact.kind != "section" {
            continue;
        }
        // The title of a slide names the slide.
        if let DocumentLocation::Slide { number } = fact.location {
            titles.entry(number).or_insert(&fact.name);
        } else if citable(&fact.location) {
            parts.push(Part {
                line: fact.start_line,
                level: document.heading_path.len().saturating_sub(1),
                kind: "heading",
                name: Name::Is(&fact.name),
                location: &fact.location,
            });
        }
    }
    let (mut slides, mut tables, mut sheets) = (BTreeSet::new(), BTreeSet::new(), BTreeSet::new());
    for (at, chunk) in artifact.chunks.iter().enumerate() {
        look(at, stopped)?;
        // Each one shows once, at its first passage.
        let (kind, name) = match &chunk.location {
            DocumentLocation::Slide { number } if slides.insert(*number) => {
                let title = titles.get(number).copied();
                ("slide", title.map_or(Name::Slide(*number), Name::Is))
            }
            DocumentLocation::TableRow { table, row } if tables.insert(*table) => {
                ("table", Name::Table(*table, *row))
            }
            DocumentLocation::WorksheetRow { sheet, .. } if sheets.insert(sheet) => {
                ("sheet", Name::Is(sheet))
            }
            _ => continue,
        };
        parts.push(Part {
            line: chunk.start_line,
            level: 0,
            kind,
            name,
            location: &chunk.location,
        });
    }
    parts.sort_by_key(|part| part.line);
    parts.dedup_by(|one, two| one.location == two.location && one.name == two.name);
    parts.truncate(most);
    // A table lies in the section above it.
    let mut above = 0;
    for part in &mut parts {
        if part.kind == "heading" {
            above = part.level + 1;
        } else {
            part.level = above;
        }
    }
    Ok(parts)
}

/// `Table 2: Date, Amount` for each of `shown`, a table and its first row, by the
/// cells of that row. The facts are gone through once for all of them, and no
/// name grows past what an entry shows.
fn table_names(
    artifact: &Artifact,
    shown: impl IntoIterator<Item = (usize, usize)>,
    stopped: &Stopped,
) -> Result<BTreeMap<(usize, usize), String>> {
    let mut names: BTreeMap<(usize, usize), String> = (shown.into_iter())
        .map(|(table, row)| ((table, row), format!("Table {table}")))
        .collect();
    let mut open: BTreeSet<(usize, usize)> = names.keys().copied().collect();
    for (at, fact) in artifact.facts.iter().enumerate() {
        if open.is_empty() {
            break;
        }
        look(at, stopped)?;
        let DocumentLocation::TableRow { table, row } = fact.location else {
            continue;
        };
        let Some(cells) = (fact.document.as_ref())
            .and_then(|document| document.table.as_ref())
            .filter(|_| open.remove(&(table, row)))
            .map(|table| &table.cells)
        else {
            continue;
        };
        let mut joint = ": ";
        for (at, cell) in cells.iter().enumerate() {
            look(at, stopped)?;
            let name = names.entry((table, row)).or_default();
            let left = MAX_TEXT_BYTES.saturating_sub(name.len());
            if left == 0 {
                break;
            }
            let value = cell.value.trim();
            if !value.is_empty() {
                name.push_str(joint);
                name.extend(value.chars().take(left));
                joint = ", ";
            }
        }
    }
    Ok(names)
}

#[cfg(test)]
mod tests {
    use super::*;
    use airk_core::{
        identity::{Incarnation, Sha256Digest},
        index_catalog::{IndexId, SourceRootId},
    };

    fn entries(path: &str, text: &str) -> Vec<(u32, String, String, DocumentLocation)> {
        pages(path, text, 100)
    }

    /// The whole outline, read in pages of `count` entries.
    fn pages(path: &str, text: &str, count: usize) -> Vec<(u32, String, String, DocumentLocation)> {
        let folder = super::super::fixture::indexed(&[(path, text)]).unwrap();
        let read = folder.kernel.current_reader().unwrap();
        let extracted = folder.kernel.current_artifact(&read, path, false).unwrap();
        let at = Location {
            index_id: IndexId::from_identity(Incarnation::from_bytes([1; 16])),
            source_root_id: SourceRootId::from_identity(Incarnation::from_bytes([2; 16])),
            path: path.into(),
        };
        let revision = RevisionToken {
            incarnation: Incarnation::from_bytes([3; 16]),
            generation: 1,
            revision: Sha256Digest::from_bytes([4; 32]),
        };
        let document = path.ends_with(".md");
        let never: Stopped = std::sync::Arc::new(|| false);
        let mut found = Vec::new();
        loop {
            let start = found.len();
            let (page, total) =
                outline(&extracted, document, &at, revision, start, count, &never).unwrap();
            assert!(page.len() <= count);
            let ended = page.len() < count;
            found.extend(page);
            if ended {
                let count = found.len() as u64;
                assert_eq!(total, ResultTotal::Exact { count });
                break;
            }
        }
        found
            .into_iter()
            .map(|entry| {
                assert_eq!(entry.reference, reference_to(&entry.citation));
                (entry.level, entry.kind, entry.name, entry.citation.location)
            })
            .collect()
    }

    fn lines(start: usize, end: usize) -> DocumentLocation {
        DocumentLocation::Lines { start, end }
    }

    #[test]
    fn a_code_outline_nests_definitions() {
        let text = "mod a {\n    fn one() {}\n    struct Two;\n}\nfn three() {}\n";
        assert_eq!(
            entries("src/x.rs", text),
            [
                (0, "mod_item".into(), "a".into(), lines(1, 4)),
                (1, "function_item".into(), "one".into(), lines(2, 2)),
                (1, "struct_item".into(), "Two".into(), lines(3, 3)),
                (0, "function_item".into(), "three".into(), lines(5, 5)),
            ]
        );
    }

    /// The bytes of two functions on one line lie side by side, and those of a
    /// method lie in its block, on whatever line it begins.
    #[test]
    fn definitions_on_one_line_nest_only_when_one_holds_the_other() {
        let text = "fn alpha() {} fn beta() { fn inner() {} } fn gamma() {}\n";
        let expected = [
            (0, "function_item".into(), "alpha".into(), lines(1, 1)),
            (0, "function_item".into(), "beta".into(), lines(1, 1)),
            (1, "function_item".into(), "inner".into(), lines(1, 1)),
            (0, "function_item".into(), "gamma".into(), lines(1, 1)),
        ];
        assert_eq!(entries("src/x.rs", text), expected);
        // The pages of one entry are cut from the same list.
        assert_eq!(pages("src/x.rs", text, 1), expected);
    }

    #[test]
    fn an_outline_past_its_limit_is_a_lower_bound_and_time_ends_the_work() {
        let most = MAX_OUTLINE_ENTRIES as usize;
        let text: String = (0..=most).map(|n| format!("fn f{n}() {{}}\n")).collect();
        let folder = super::super::fixture::indexed(&[("a.rs", &text)]).unwrap();
        let read = folder.kernel.current_reader().unwrap();
        let extracted = folder
            .kernel
            .current_artifact(&read, "a.rs", false)
            .unwrap();
        if extracted.facts.len() <= most {
            panic!("the index holds only {} facts", extracted.facts.len());
        }
        let at = Location {
            index_id: IndexId::from_identity(Incarnation::from_bytes([1; 16])),
            source_root_id: SourceRootId::from_identity(Incarnation::from_bytes([2; 16])),
            path: "a.rs".into(),
        };
        let revision = RevisionToken {
            incarnation: Incarnation::from_bytes([3; 16]),
            generation: 1,
            revision: Sha256Digest::from_bytes([4; 32]),
        };
        let page =
            |stopped: Stopped| outline(&extracted, false, &at, revision, most - 2, 100, &stopped);
        let (last, total) = page(std::sync::Arc::new(|| false)).unwrap();
        assert_eq!(total, ResultTotal::AtLeast { count: most as u64 });
        let names: Vec<_> = last.iter().map(|entry| entry.name.as_str()).collect();
        assert_eq!(names, [format!("f{}", most - 2), format!("f{}", most - 1)]);
        assert!(page(std::sync::Arc::new(|| true)).is_err());
    }

    /// Every table is named in one pass, by a first row that is read only as far
    /// as an entry shows it, and time ends the work inside it.
    #[test]
    fn tables_are_named_in_one_pass_of_the_facts() {
        use std::sync::{
            Arc,
            atomic::{AtomicUsize, Ordering},
        };
        const TABLES: usize = 40;
        const ROWS: usize = 100;
        let folder = super::super::fixture::indexed(&[("doc.md", "# One\n")]).unwrap();
        let read = folder.kernel.current_reader().unwrap();
        let mut artifact = (folder.kernel)
            .current_artifact(&read, "doc.md", false)
            .unwrap();
        artifact.facts.clear();
        for table in 1..=TABLES {
            for row in 1..=ROWS {
                let cells = if table == 2 && row == 1 { 3_000 } else { 2 };
                let cells: Vec<_> = (0..cells)
                    .map(|cell| airk_core::TableCellEvidence {
                        value: format!(" c{row}-{cell} "),
                        ..Default::default()
                    })
                    .collect();
                artifact.facts.push(Fact {
                    name: String::new(),
                    kind: "table_row".into(),
                    syntax_kind: "table_row".into(),
                    start_line: row,
                    end_line: row,
                    location: DocumentLocation::TableRow { table, row },
                    document: Some(airk_core::DocumentEvidence {
                        table: Some(airk_core::TableEvidence {
                            cells,
                            ..Default::default()
                        }),
                        ..Default::default()
                    }),
                    code: None,
                });
            }
        }
        let run = |ends: usize| {
            let looks = Arc::new(AtomicUsize::new(0));
            let seen = looks.clone();
            let stopped: Stopped = Arc::new(move || seen.fetch_add(1, Ordering::Relaxed) >= ends);
            let names = table_names(&artifact, (1..=TABLES).map(|table| (table, 1)), &stopped);
            (names, looks.load(Ordering::Relaxed))
        };
        let (names, looks) = run(usize::MAX);
        let names = names.unwrap();
        assert_eq!(names.len(), TABLES);
        assert_eq!(names[&(1, 1)], "Table 1: c1-0, c1-1");
        let long = &names[&(2, 1)];
        assert!(long.starts_with("Table 2: c1-0, c1-1, "), "{long}");
        assert!(long.len() <= MAX_TEXT_BYTES + 2, "{}", long.len());
        // Up to the first row of the last table, once each 1,024 facts, and
        // once for the cells of each table.
        assert_eq!(looks, ((TABLES - 1) * ROWS).div_ceil(LOOK_EVERY) + TABLES);
        for ends in 0..looks {
            assert!(run(ends).0.is_err(), "{ends}");
        }
    }

    #[test]
    fn a_document_outline_nests_headings_and_an_empty_one_is_no_error() {
        let text = "# One\n\ntext\n\n## Two\n\ntext\n\n### Three\n\ntext\n\n# Four\n\ntext\n";
        let found = entries("doc.md", text);
        let seen: Vec<(u32, &str, &str)> = found
            .iter()
            .map(|(level, kind, name, _)| (*level, kind.as_str(), name.as_str()))
            .collect();
        assert_eq!(
            seen,
            [
                (0, "heading", "One"),
                (1, "heading", "Two"),
                (2, "heading", "Three"),
                (0, "heading", "Four"),
            ]
        );
        assert!(entries("src/x.rs", "// only a comment\n").is_empty());
    }
}
