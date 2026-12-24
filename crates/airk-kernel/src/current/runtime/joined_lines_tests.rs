// SPDX-License-Identifier: Apache-2.0
//! Lines of a file, from its saved text or joined from its passages.
use super::{CodeLine, LINES_PER_CHECK, joined_lines, saved_lines};
use airk_core::{Artifact, Chunk, DocumentLocation};
use std::{cell::Cell, ops::RangeInclusive};

fn passage(start_line: usize, end_line: usize, text: &str, location: DocumentLocation) -> Chunk {
    Chunk {
        start_line,
        end_line,
        text: text.into(),
        location,
    }
}

fn artifact(chunks: Vec<Chunk>) -> Artifact {
    Artifact {
        path: "a.rs".into(),
        content_hash: "sha256:00".into(),
        bytes: 1,
        chunks,
        language: "rust".into(),
        extraction_method: "fixture".into(),
        parse_status: "ok".into(),
        facts: Vec::new(),
        retained: None,
    }
}

fn within(chunks: Vec<Chunk>, span: RangeInclusive<usize>) -> (Vec<CodeLine>, usize) {
    joined_lines(&artifact(chunks), &span, &|| false).unwrap()
}

/// Every line, of which there are as many as were counted.
fn lines(chunks: Vec<Chunk>) -> Vec<CodeLine> {
    let (lines, total) = within(chunks, 1..=usize::MAX);
    assert_eq!(lines.len(), total);
    lines
}

fn texts(lines: &[CodeLine]) -> Vec<&str> {
    lines.iter().map(|line| line.text.as_str()).collect()
}

/// Line 2 runs over three passages, the last of which ends it and holds line
/// 3 as well. Nothing is repeated, dropped or invented.
#[test]
fn a_line_cut_into_passages_is_one_line() {
    let own = |start, end| DocumentLocation::Lines { start, end };
    let joined = lines(vec![
        passage(1, 2, "one\r\nbegins ", own(1, 2)),
        passage(2, 2, "goes on ", own(2, 2)),
        passage(2, 3, "and ends\r\nthree\n", own(2, 3)),
        // Line 4 is blank and in no passage.
        passage(5, 5, "five", own(5, 5)),
    ]);
    assert_eq!(
        texts(&joined),
        ["one", "begins goes on and ends", "three", "", "five"]
    );
    assert!(joined.iter().all(|line| line.native.is_none()));
}

/// A passage that overlaps an earlier one adds only its new lines.
#[test]
fn an_overlapping_passage_repeats_no_line() {
    let own = |start, end| DocumentLocation::Lines { start, end };
    let joined = lines(vec![
        passage(1, 2, "one\ntwo\n", own(1, 2)),
        passage(2, 3, "two\nthree\n", own(2, 3)),
    ]);
    assert_eq!(texts(&joined), ["one", "two", "three"]);
}

/// Where a line number is not the original locator, each line keeps its own.
#[test]
fn a_line_keeps_its_native_locator() {
    let slide = |number| DocumentLocation::Slide { number };
    let joined = lines(vec![
        passage(1, 1, "title\n", slide(1)),
        passage(2, 2, "body\n", slide(2)),
    ]);
    assert_eq!(texts(&joined), ["title", "body"]);
    assert_eq!(joined[0].native, Some(slide(1)));
    assert_eq!(joined[1].native, Some(slide(2)));
}

/// A span takes only its own lines, also where it starts or ends inside a cut
/// line or among lines that no passage holds. The others are counted.
#[test]
fn a_span_takes_its_own_lines_and_counts_the_rest() {
    let own = |start, end| DocumentLocation::Lines { start, end };
    let file = || {
        vec![
            passage(1, 2, "one\r\nbegins ", own(1, 2)),
            passage(2, 3, "and ends\r\nthree\n", own(2, 3)),
            // Lines 4 to 6 are blank and in no passage.
            passage(7, 8, "seven\neight", own(7, 8)),
        ]
    };
    for (span, expected) in [
        (1..=1, vec!["one"]),
        (2..=2, vec!["begins and ends"]),
        (3..=5, vec!["three", "", ""]),
        (5..=7, vec!["", "", "seven"]),
        (8..=20, vec!["eight"]),
        (9..=20, vec![]),
    ] {
        let (found, total) = within(file(), span.clone());
        assert_eq!((texts(&found), total), (expected, 8), "{span:?}");
    }
    let text = "one\r\ntwo\n\nfour";
    for (span, expected) in [
        (1..=2, vec!["one", "two"]),
        (3..=9, vec!["", "four"]),
        (5..=9, vec![]),
    ] {
        let (found, total) = saved_lines(text, &span, &|| false).unwrap();
        assert_eq!((texts(&found), total), (expected, 4), "{span:?}");
    }
}

/// A short span near the end of a file of many lines keeps only its own, and
/// the clock is asked while the lines before it are passed over.
#[test]
fn time_ends_the_way_to_a_late_span() {
    let count = 20 * LINES_PER_CHECK;
    let text = "\n".repeat(count);
    let chunks = || {
        (0..20)
            .map(|n| {
                let start = n * LINES_PER_CHECK + 1;
                let end = start + LINES_PER_CHECK - 1;
                passage(
                    start,
                    end,
                    &"\n".repeat(LINES_PER_CHECK),
                    DocumentLocation::Lines { start, end },
                )
            })
            .collect::<Vec<_>>()
    };
    let span = count - 1..=count;
    let joined = artifact(chunks());
    let read = |saved: bool, stop_after: usize| {
        let asked = Cell::new(0);
        let stopped = || {
            asked.set(asked.get() + 1);
            asked.get() > stop_after
        };
        let found = if saved {
            saved_lines(&text, &span, &stopped)
        } else {
            joined_lines(&joined, &span, &stopped)
        };
        (
            found.map(|(lines, total)| (lines.len(), total)).ok(),
            asked.get(),
        )
    };
    for saved in [true, false] {
        assert_eq!(read(saved, 100), (Some((2, count)), 20));
        // Stopped at the fourth look, a fifth of the way.
        assert_eq!(read(saved, 3), (None, 4));
    }
}
