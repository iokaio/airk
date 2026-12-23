// SPDX-License-Identifier: Apache-2.0
//! The search of one member at and one past each of its bounds, over a small
//! real index. Every expected row and count is written by hand.
use super::*;
use crate::agent_assist::evidence::fixture::{Indexed, indexed, member, without};
use airk_core::result_page::{ResultFilters, ResultOrder};
use std::{
    sync::atomic::{AtomicUsize, Ordering},
    time::{Duration, Instant},
};

const DEFINES: &str = "pub fn needle() {}\n";
const USES: &str = "pub fn other() {\n    needle();\n}\n";

/// What a search answered and which of its bounds ended it.
struct Answer {
    found: MemberSearch,
    size: bool,
    time: bool,
    /// How often the search asked whether to stop.
    looks: usize,
}

impl Answer {
    fn paths(&self) -> Vec<&str> {
        self.found
            .hits
            .iter()
            .map(|hit| hit.result.path.as_str())
            .collect()
    }

    /// Finished: an exact total that a page token may continue.
    fn exact(&self, count: u64) {
        assert_eq!(self.found.total, ResultTotal::Exact { count });
        assert!(self.found.stable && !self.size && !self.time);
    }

    /// Ended at a size bound with `count` matches known.
    fn cut(&self, count: u64) {
        assert_eq!(self.found.total, ResultTotal::AtLeast { count });
        assert!(!self.found.stable && self.size && !self.time);
    }
}

impl Indexed {
    fn search(
        &self,
        scope: &CompiledReadScope,
        input: &SearchInput,
        with: Bounds,
    ) -> Result<Answer> {
        self.search_for(scope, input, with, usize::MAX)
    }

    /// [`Self::search`], out of time once it asked `looks` times.
    fn search_for(
        &self,
        scope: &CompiledReadScope,
        input: &SearchInput,
        with: Bounds,
        looks: usize,
    ) -> Result<Answer> {
        let read = self.kernel.current_reader()?;
        let revision = crate::current::runtime::envelope(&read)?.token;
        let member = member();
        let deadline = Instant::now() + Duration::from_secs(120);
        let asked = Arc::new(AtomicUsize::new(0));
        let seen = asked.clone();
        let mut search = Search::new(
            &self.kernel,
            &read,
            &member,
            scope,
            input,
            with,
            deadline,
            Arc::new(move || seen.fetch_add(1, Ordering::Relaxed) >= looks),
        );
        let found = search.run(revision, 32, 0)?;
        Ok(Answer {
            found,
            size: search.cut.size,
            time: search.cut.time,
            looks: asked.load(Ordering::Relaxed),
        })
    }
}

fn input(query: &str, match_mode: MatchMode, kind: HitKind) -> SearchInput {
    SearchInput {
        query: query.into(),
        match_mode,
        kind: Some(kind),
        filters: ResultFilters::default(),
        order: ResultOrder::Best,
        limit: 10,
        detail: false,
    }
}

/// A6: every bound counts what it bounds, so the evidence that just fits is a
/// complete answer and one more is a disclosed cut.
#[test]
fn each_bound_holds_what_fits_and_discloses_one_more() -> Result<()> {
    type Lower = fn(&mut Bounds, usize);
    let folder = indexed(&[
        ("defines/a.rs", DEFINES),
        ("defines/b.rs", DEFINES),
        ("defines/c.rs", DEFINES),
        ("named/needle_a.txt", "plain\n"),
        ("named/needle_b.txt", "plain\n"),
        ("named/needle_c.txt", "plain\n"),
    ])?;
    let bounds: [(HitKind, Lower); 6] = [
        (HitKind::Definition, |b, n| b.definition_files = n),
        (HitKind::Definition, |b, n| b.named_files = n),
        (HitKind::Definition, |b, n| b.matches = n),
        (HitKind::File, |b, n| b.file_matches = n),
        (HitKind::Text, |b, n| b.matches = n),
        (HitKind::Text, |b, n| b.passages = n),
    ];
    for (place, (kind, lower)) in bounds.into_iter().enumerate() {
        // Text matches both the definitions and the paths of the named files.
        let all: usize = if kind == HitKind::Text { 6 } else { 3 };
        let ask = input("needle", MatchMode::Terms, kind);
        let mut at = Bounds::service();
        lower(&mut at, all);
        let whole = folder.search(&without(&[]), &ask, at)?;
        assert_eq!(whole.paths().len(), all, "bound {place}");
        whole.exact(all as u64);
        let mut past = at;
        lower(&mut past, all - 1);
        folder
            .search(&without(&[]), &ask, past)?
            .cut(all as u64 - 1);
    }
    Ok(())
}

/// A6: uses are counted one by one, also inside one passage.
#[test]
fn the_match_bound_counts_each_use() -> Result<()> {
    let folder = indexed(&[("a.rs", "pub fn a() {\n    needle();\n    needle();\n}\n")])?;
    let ask = input("needle", MatchMode::Terms, HitKind::Reference);
    let mut bounds = Bounds::service();
    bounds.matches = 2;
    folder.search(&without(&[]), &ask, bounds)?.exact(2);
    bounds.matches = 1;
    folder.search(&without(&[]), &ask, bounds)?.cut(1);
    Ok(())
}

/// A6: what one search retains is settled before a file is loaded.
#[test]
fn retained_files_stay_within_their_byte_bound() -> Result<()> {
    let folder = indexed(&[("a.rs", USES), ("b.rs", USES), ("c.rs", USES)])?;
    let two = folder.stored("a.rs")? + folder.stored("b.rs")?;
    let three = two + folder.stored("c.rs")?;
    let ask = input("needle", MatchMode::Terms, HitKind::Reference);
    let mut bounds = Bounds::service();
    bounds.retained_bytes = three;
    folder.search(&without(&[]), &ask, bounds)?.exact(3);
    for short in [three - 1, two] {
        bounds.retained_bytes = short;
        let cut = folder.search(&without(&[]), &ask, bounds)?;
        assert_eq!(cut.paths(), ["a.rs", "b.rs"]);
        cut.cut(2);
    }
    bounds.retained_bytes = two - 1;
    let cut = folder.search(&without(&[]), &ask, bounds)?;
    assert_eq!(cut.paths(), ["a.rs"]);
    Ok(())
}

/// A6: a prefix that the private frame cannot hold ends there and is never
/// continued; the known matches still count.
#[test]
fn rows_that_do_not_fit_the_frame_are_cut_without_a_stable_prefix() -> Result<()> {
    let folder = indexed(&[("a.rs", USES), ("b.rs", USES), ("c.rs", USES)])?;
    let ask = input("needle", MatchMode::Terms, HitKind::Reference);
    let whole = folder.search(&without(&[]), &ask, Bounds::service())?;
    whole.exact(3);
    // Each row, the check of its file, and the comma after each. A check
    // takes the room of the longest one, whatever it says.
    let rows = whole.found.hits.iter().map(serde_json::to_vec);
    let checks = whole.found.verification.iter().map(serde_json::to_vec);
    let written: usize = rows
        .chain(checks)
        .map(|part| part.map(|part| part.len() + 1))
        .sum::<serde_json::Result<_>>()?;
    assert_eq!(whole.found.verification.len(), 3);
    for found in &whole.found.verification {
        assert_eq!(found.check, SourceCheckState::Matched);
    }
    let bytes = written + 3 * ("changed_during_check".len() - "matched".len());
    let mut bounds = Bounds::service();
    bounds.payload_bytes = bytes as u64;
    folder.search(&without(&[]), &ask, bounds)?.exact(3);
    bounds.payload_bytes -= 1;
    let cut = folder.search(&without(&[]), &ask, bounds)?;
    assert_eq!(cut.paths(), ["a.rs", "b.rs"]);
    cut.cut(3);
    Ok(())
}

/// B3: withheld evidence uses up no bound. With each bound at exactly what is
/// visible, the answer is the one of a folder without the withheld files.
#[test]
fn withheld_evidence_uses_up_no_bound() -> Result<()> {
    let visible = [("z/needle.rs", DEFINES), ("z/uses.rs", USES)];
    let quiet = indexed(&visible)?;
    let mut files = visible.to_vec();
    files.extend([
        ("private/a_needle.rs", DEFINES),
        ("private/b_needle.rs", DEFINES),
        ("private/c.rs", USES),
        ("private/d.rs", USES),
        ("private/e.rs", USES),
    ]);
    let loud = indexed(&files)?;
    let scope = without(&["private"]);
    let mut tight = Bounds::service();
    tight.definition_files = 1;
    // A use of the name carries it too, so both files are examined.
    tight.named_files = 2;
    tight.file_matches = 1;
    tight.matches = 2;
    tight.passages = 2;
    tight.retained_bytes = quiet.stored("z/needle.rs")? + quiet.stored("z/uses.rs")?;
    for (kind, count) in [
        (HitKind::Definition, 1),
        (HitKind::File, 1),
        (HitKind::Reference, 1),
        (HitKind::Text, 2),
    ] {
        let ask = input("needle", MatchMode::Terms, kind);
        let mut rows = Vec::new();
        for folder in [&quiet, &loud] {
            let answer = folder.search(&scope, &ask, tight)?;
            answer.exact(count);
            assert_eq!(answer.found.filtered, None);
            rows.push(
                answer
                    .found
                    .hits
                    .iter()
                    .map(|hit| {
                        (
                            hit.rank,
                            hit.result.path.clone(),
                            hit.result.text.clone(),
                            hit.result.citation.as_ref().map(|c| c.location.clone()),
                        )
                    })
                    .collect::<Vec<_>>(),
            );
        }
        assert_eq!(rows[0], rows[1], "{kind:?}");
    }
    Ok(())
}

/// A5: a passage that holds every word but not the phrase is examined, and
/// uses up no match.
#[test]
fn near_misses_use_up_no_match() -> Result<()> {
    let near = "// the window, then the payment\n";
    let mut files = vec![("z.rs", "// the payment window closes\n")];
    files.extend(["a.rs", "b.rs", "c.rs", "d.rs"].map(|path| (path, near)));
    let folder = indexed(&files)?;
    let ask = input("payment window", MatchMode::Phrase, HitKind::Text);
    let mut bounds = Bounds::service();
    bounds.matches = 1;
    bounds.passages = 5;
    let found = folder.search(&without(&[]), &ask, bounds)?;
    assert_eq!(found.paths(), ["z.rs"]);
    found.exact(1);
    // The passages examined have their own bound, and passing it is a cut.
    bounds.passages = 4;
    let cut = folder.search(&without(&[]), &ask, bounds)?;
    assert!(cut.size && !cut.found.stable);
    Ok(())
}

/// A5: the filter notice names a category only when an actual match in it was
/// hidden, not when all its words were.
#[test]
fn the_filter_notice_needs_an_actual_match() -> Result<()> {
    for (text, hidden) in [
        ("// the window, then the payment\n", None),
        ("// the payment window\n", Some(true)),
    ] {
        let folder = indexed(&[("tests/case.rs", text), ("src/a.rs", "pub fn a() {}\n")])?;
        let mut ask = input("payment window", MatchMode::Phrase, HitKind::Text);
        ask.filters.exclude_categories = vec![ResultCategory::Tests];
        let found = folder.search(&without(&[]), &ask, Bounds::service())?;
        found.exact(0);
        let expected = hidden.map(|hid_every_match| FilterNotice {
            hid_every_match,
            hidden: vec![ResultCategory::Tests],
        });
        assert_eq!(found.found.filtered, expected, "{text}");
        // A withheld test file is never what a filter hid.
        let withheld = folder.search(&without(&["tests"]), &ask, Bounds::service())?;
        assert_eq!(withheld.found.filtered, None);
    }
    Ok(())
}

/// A5: an exact query keeps its qualifier; only a search by terms accepts the
/// last segment alone.
#[test]
fn an_exact_reference_keeps_its_qualifier() -> Result<()> {
    let folder = indexed(&[
        ("bare.rs", "pub fn one() {\n    settle();\n}\n"),
        ("other.rs", "pub fn two() {\n    pay::settle_all();\n}\n"),
        ("whole.rs", "pub fn three() {\n    pay::settle();\n}\n"),
    ])?;
    let ask = |mode| input("pay::settle", mode, HitKind::Reference);
    let exact = folder.search(&without(&[]), &ask(MatchMode::Exact), Bounds::service())?;
    assert_eq!(exact.paths(), ["whole.rs"]);
    exact.exact(1);
    let terms = folder.search(&without(&[]), &ask(MatchMode::Terms), Bounds::service())?;
    assert_eq!(terms.paths(), ["bare.rs", "whole.rs"]);
    terms.exact(2);
    Ok(())
}

/// A5: one line has one row, from the first of the four legs that found it:
/// definition, file, reference, text.
#[test]
fn legs_keep_their_order_and_share_no_row() -> Result<()> {
    let folder = indexed(&[
        (
            "a_text.md",
            "Needles need care.\n\nThread the NEEDLE here.\n",
        ),
        ("b_uses.rs", USES),
        ("c_needle.rs", DEFINES),
    ])?;
    let mut ask = input("needle", MatchMode::Terms, HitKind::Text);
    ask.kind = None;
    let found = folder.search(&without(&[]), &ask, Bounds::service())?;
    let rows: Vec<_> = found
        .found
        .hits
        .iter()
        .map(|hit| (hit.result.path.as_str(), hit.result.hit, hit.rank))
        .collect();
    assert_eq!(
        rows,
        [
            ("c_needle.rs", HitKind::Definition, 0),
            ("c_needle.rs", HitKind::File, 1),
            ("b_uses.rs", HitKind::Reference, 2),
            // Not the written name, so only the text leg finds this line.
            ("a_text.md", HitKind::Text, 3),
        ]
    );
    found.exact(4);
    Ok(())
}

/// The line that the one text result of `folder` cites, with its excerpt.
fn cited(folder: &Indexed, query: &str, mode: MatchMode) -> Result<(usize, String)> {
    let found = folder.search(
        &without(&[]),
        &input(query, mode, HitKind::Text),
        Bounds::service(),
    )?;
    found.exact(1);
    let hit = &found.found.hits[0].result;
    let citation = hit.citation.as_ref().expect("a citation");
    let DocumentLocation::Lines { start, end } = citation.location else {
        panic!("not cited by lines: {:?}", citation.location);
    };
    assert_eq!(start, end, "{query}");
    Ok((start, hit.text.clone().expect("an excerpt")))
}

/// A search by terms cites the line that holds the most distinct ones, the
/// first of equals. A phrase or an ID is still cited where it stands first.
#[test]
fn a_terms_match_cites_the_line_with_the_most_terms() -> Result<()> {
    const RECEIPTS: &str = "Bundles are listed here.\n\
        A bundle: a bundle, the bundle, v1.4.\n\
        No word of it.\n\
        The export and the vendored v1.4 bundle are the same.\n\
        The vendored v1.4 bundles are what they are.\n\
        A vendored v1.4 bundle, which files are byte-identical.\n\
        Every vendored v1.4 bundle and its files are byte-identical.\n";
    let folder = indexed(&[("receipts.txt", RECEIPTS)])?;
    for (query, line) in [
        // Every term: line 6 before line 7.
        ("vendored v1.4 bundle are byte-identical", 6),
        // The most on any line is four of five: line 4 before line 6. Line 2
        // repeats one term, which counts once.
        ("export vendored bundle are identical", 4),
        // One term: the first line that has it.
        ("vendored", 4),
        ("bundle", 2),
    ] {
        let (cited, text) = cited(&folder, query, MatchMode::Terms)?;
        assert_eq!(cited, line, "{query}");
        assert_eq!(Some(text.as_str()), RECEIPTS.lines().nth(line - 1));
    }
    assert_eq!(cited(&folder, "bundle are", MatchMode::Phrase)?.0, 4);
    assert_eq!(cited(&folder, "v1.4", MatchMode::Exact)?.0, 2);

    // The parts of a name are terms, and the path may hold one that no line has.
    let folder = indexed(&[(
        "ledger.txt",
        "The date.\nNo settlement.\nlet settlementDate = 1;\n",
    )])?;
    assert_eq!(
        cited(&folder, "ledger settlement date", MatchMode::Terms)?,
        (3, "let settlementDate = 1;".into())
    );
    Ok(())
}

/// A slide, a page or a cell keeps its own locator. Its best line gives the
/// excerpt. A passage that only its path matches is cited whole.
#[test]
fn the_best_line_of_a_document_passage_keeps_its_locator() {
    let ask = input("red green blue", MatchMode::Terms, HitKind::Text);
    let matcher = Matcher::new(&ask);
    let slide = DocumentLocation::Slide { number: 7 };
    let mut chunk = Chunk {
        start_line: 40,
        end_line: 43,
        text: "red\nblue\ngreen, red\nblue, green".into(),
        location: slide.clone(),
    };
    assert_eq!(
        matcher.place(&chunk, &slide),
        Some((Some(42), slide.clone()))
    );
    chunk.text = "no colour".into();
    assert_eq!(matcher.place(&chunk, &slide), Some((None, slide)));
}

/// A5: the line that the text leg now cites has one row, also when another leg
/// found it first.
#[test]
fn a_better_line_shares_the_row_of_a_reference() -> Result<()> {
    let folder = indexed(&[(
        "a.rs",
        "pub fn close() {\n    // The ledger comes first.\n    Ledger::settle();\n}\n",
    )])?;
    let mut ask = input("Ledger::settle", MatchMode::Terms, HitKind::Text);
    ask.kind = None;
    let found = folder.search(&without(&[]), &ask, Bounds::service())?;
    found.exact(1);
    assert_eq!(found.found.hits[0].result.hit, HitKind::Reference);
    assert_eq!(cited(&folder, "Ledger::settle", MatchMode::Terms)?.0, 3);
    Ok(())
}

/// A5: equal passages follow path order, and a shorter one leads a longer one
/// whatever their paths.
#[test]
fn text_ranks_by_length_and_settles_ties_by_path() -> Result<()> {
    let folder = indexed(&[
        (
            "a.rs",
            "// needle among several other quite ordinary words\n",
        ),
        ("b.rs", "// needle\n"),
        ("c.rs", "// needle\n"),
    ])?;
    let ask = input("needle", MatchMode::Terms, HitKind::Text);
    let found = folder.search(&without(&[]), &ask, Bounds::service())?;
    assert_eq!(found.paths(), ["b.rs", "c.rs", "a.rs"]);
    Ok(())
}

/// Row 16: BM25 (k1 1.2, b 0.75) over five passages of 36 terms together, three
/// of which hold the one query term. By hand: the inverse document frequency
/// is ln(1 + 2.5 / 3.5) = 0.5389965, and the average length is 7.2.
#[test]
fn a_score_follows_the_selected_corpus() {
    let weights = Weights::new(5, 36, &[("alpha".to_owned(), 3)]);
    assert!((weights.score(4) - 0.658_773_5).abs() < 1e-6);
    assert!((weights.score(16) - 0.359_331_0).abs() < 1e-6);
}

/// A6: a search out of time is a time cut, never an error or a claim.
#[test]
fn a_search_out_of_time_is_a_time_cut() -> Result<()> {
    let folder = indexed(&[("a.rs", USES)])?;
    let ask = input("needle", MatchMode::Terms, HitKind::Text);
    let none = folder.search_for(&without(&[]), &ask, Bounds::service(), 0)?;
    assert!(none.time && !none.found.stable && none.found.hits.is_empty());
    assert_eq!(none.found.total, ResultTotal::AtLeast { count: 0 });
    Ok(())
}

/// Row 16: time also ends the work inside one file, between its facts and
/// between its uses, and the rows found by then still count.
#[test]
fn time_ends_the_work_inside_one_file() -> Result<()> {
    let others: String = (0..300)
        .map(|n| format!("pub fn other_{n}() {{}}\n"))
        .collect();
    let facts = format!("{DEFINES}{others}");
    let many = indexed(&[("a.rs", &facts)])?;
    let few = indexed(&[("a.rs", DEFINES)])?;
    let ask = input("needle", MatchMode::Terms, HitKind::Definition);
    let all = Bounds::service();
    let whole = many.search(&without(&[]), &ask, all)?;
    whole.exact(1);
    // Each of the other 300 facts was preceded by a look at the clock.
    let least = few.search(&without(&[]), &ask, all)?.looks;
    assert!(whole.looks >= least + 300, "{} looks", whole.looks);
    let ended = many.search_for(&without(&[]), &ask, all, least + 100)?;
    assert!(ended.time && !ended.found.stable);
    assert_eq!(ended.found.total, ResultTotal::AtLeast { count: 0 });

    let calls = format!("pub fn other() {{\n{}}}\n", "    needle();\n".repeat(40));
    let uses = indexed(&[("a.rs", &calls)])?;
    let ask = input("needle", MatchMode::Terms, HitKind::Reference);
    let whole = uses.search(&without(&[]), &ask, all)?;
    whole.exact(40);
    let one = indexed(&[("a.rs", USES)])?;
    let single = one.search(&without(&[]), &ask, all)?;
    assert!(whole.looks >= single.looks + 39, "{} looks", whole.looks);
    // The keys of 40 rows and the 32 that are built take the last looks.
    let last = whole.looks - 40 - 32;
    // While the keys are made nothing is ordered yet, so no row is returned.
    let keys = uses.search_for(&without(&[]), &ask, all, last + 20)?;
    assert!(keys.time && !keys.found.stable && keys.found.hits.is_empty());
    assert_eq!(keys.found.total, ResultTotal::AtLeast { count: 40 });
    assert_eq!(keys.looks, last + 21, "the first refusal ends the work");
    let ended = uses.search_for(&without(&[]), &ask, all, last - 20)?;
    assert!(ended.time && !ended.found.stable);
    let ResultTotal::AtLeast { count } = ended.found.total else {
        panic!("a cut search has no exact total");
    };
    assert!((1..40).contains(&count), "{count} uses");
    Ok(())
}

/// Two passages that relevance puts in the order b, a and the request in the
/// order a, b, with the number of looks at the clock of the whole search. The
/// last four of those are one before each sort key and one before each row.
fn two_ordered_rows() -> Result<(Indexed, SearchInput, usize)> {
    let folder = indexed(&[
        (
            "a.rs",
            "pub fn first() {\n    needle(one, two, three);\n}\n",
        ),
        ("b.rs", "fn b() {\n    needle();\n}\n"),
    ])?;
    let mut ask = input("needle", MatchMode::Terms, HitKind::Text);
    let found = folder.search(&without(&[]), &ask, Bounds::service())?;
    assert_eq!(found.paths(), ["b.rs", "a.rs"]);
    ask.order = ResultOrder::Path;
    let whole = folder.search(&without(&[]), &ask, Bounds::service())?;
    whole.exact(2);
    assert_eq!(whole.paths(), ["a.rs", "b.rs"]);
    Ok((folder, ask, whole.looks))
}

/// Row 16: without every sort key there is no order, so no row is returned.
#[test]
fn time_before_the_second_sort_key_returns_no_row() -> Result<()> {
    let (folder, ask, whole) = two_ordered_rows()?;
    // The first key was built. The second key and both rows were not.
    let looks = whole - 3;
    let ended = folder.search_for(&without(&[]), &ask, Bounds::service(), looks)?;
    assert_eq!(ended.looks, looks + 1, "the first refusal ends the work");
    assert!(ended.found.hits.is_empty());
    assert!(ended.time && !ended.size && !ended.found.stable);
    assert_eq!(ended.found.total, ResultTotal::AtLeast { count: 2 });
    Ok(())
}

/// Row 16: once the rows are ordered, the ones already built are returned.
#[test]
fn time_before_the_second_ordered_row_returns_the_first() -> Result<()> {
    let (folder, ask, whole) = two_ordered_rows()?;
    // Both keys and the first row were built. The second row was not.
    let looks = whole - 1;
    let ended = folder.search_for(&without(&[]), &ask, Bounds::service(), looks)?;
    assert_eq!(ended.looks, looks + 1, "the first refusal ends the work");
    assert_eq!(ended.paths(), ["a.rs"]);
    assert!(ended.time && !ended.size && !ended.found.stable);
    assert_eq!(ended.found.total, ResultTotal::AtLeast { count: 2 });
    Ok(())
}

/// Row 16: the same clock ends the look for a match that a filter hid, inside
/// one file. The notice is then left out, and nothing else changes.
#[test]
fn time_ends_the_look_for_a_hidden_definition() -> Result<()> {
    let others: String = (0..300)
        .map(|n| format!("pub fn other_{n}() {{}}\n"))
        .collect();
    let mut ask = input("needle", MatchMode::Terms, HitKind::Definition);
    ask.filters.exclude_categories = vec![ResultCategory::Tests];
    let all = Bounds::service();
    let hidden = |text: &str| indexed(&[("tests/a.rs", text)]);
    let least = hidden(DEFINES)?.search(&without(&[]), &ask, all)?.looks;
    let many = hidden(&format!("{others}{DEFINES}"))?;
    let whole = many.search(&without(&[]), &ask, all)?;
    whole.exact(0);
    assert!(whole.found.filtered.is_some());
    assert!(whole.looks >= least + 300, "{} looks", whole.looks);
    let cut = least + 100;
    let ended = many.search_for(&without(&[]), &ask, all, cut)?;
    ended.exact(0);
    assert_eq!(ended.found.filtered, None);
    assert_eq!(ended.looks, cut + 1, "the first refusal ends the work");
    Ok(())
}

/// Row 16: one file with more definitions than are left keeps its first ones.
#[test]
fn a_file_with_too_many_definitions_keeps_the_permitted_ones() -> Result<()> {
    let folder = indexed(&[(
        "a.rs",
        "pub fn needle() {}\npub mod inner {\n    pub fn needle() {}\n}\n",
    )])?;
    let ask = input("needle", MatchMode::Terms, HitKind::Definition);
    let starts = |answer: &Answer| -> Vec<_> {
        answer
            .found
            .hits
            .iter()
            .filter_map(|hit| Some(hit.result.definition.as_ref()?.start_line))
            .collect()
    };
    let mut bounds = Bounds::service();
    bounds.matches = 2;
    let whole = folder.search(&without(&[]), &ask, bounds)?;
    whole.exact(2);
    assert_eq!(starts(&whole), [1, 3]);
    bounds.matches = 1;
    let cut = folder.search(&without(&[]), &ask, bounds)?;
    cut.cut(1);
    assert_eq!(starts(&cut), [1]);
    Ok(())
}

/// Row 16: a match at a locator that already has its row needs no room. The
/// parts of one long document row have one locator between them, so they fit
/// where one result fits, and only another row does not.
#[test]
fn a_repeated_locator_uses_up_no_match() -> Result<()> {
    let long = "needle and thread ".repeat(1_500);
    let one = format!("name,note\nfirst,{long}\n");
    let two = format!("{one}second,{long}\n");
    for kind in [HitKind::Reference, HitKind::Text] {
        let ask = input("needle", MatchMode::Terms, kind);
        let folder = indexed(&[("a.csv", &one)])?;
        let read = folder.kernel.current_reader()?;
        let compact = read.artifact("a.csv")?.expect("an indexed file");
        let parts = read.load_retained(&compact)?.chunks;
        let row = parts.last().expect("a row").location.clone();
        let split = parts.iter().filter(|part| part.location == row).count();
        assert!(split > 1, "the row is in {split} passage: {row:?}");
        let mut bounds = Bounds::service();
        bounds.matches = 1;
        folder.search(&without(&[]), &ask, bounds)?.exact(1);

        let folder = indexed(&[("a.csv", &two)])?;
        folder.search(&without(&[]), &ask, bounds)?.cut(1);
        bounds.matches = 2;
        folder.search(&without(&[]), &ask, bounds)?.exact(2);
    }
    Ok(())
}

/// Row 16: what the filters leave out uses up no bound either, and is only
/// named in the notice.
#[test]
fn filtered_evidence_uses_up_no_bound() -> Result<()> {
    let visible = [("z/needle.rs", DEFINES), ("z/uses.rs", USES)];
    let quiet = indexed(&visible)?;
    let mut files = visible.to_vec();
    files.extend([
        ("tests/a_needle.rs", DEFINES),
        ("tests/b_needle.rs", DEFINES),
        ("tests/c.rs", USES),
    ]);
    let loud = indexed(&files)?;
    let mut tight = Bounds::service();
    tight.definition_files = 1;
    // A use of the name carries it too, so both files are examined.
    tight.named_files = 2;
    tight.file_matches = 1;
    tight.matches = 2;
    tight.passages = 2;
    tight.retained_bytes = quiet.stored("z/needle.rs")? + quiet.stored("z/uses.rs")?;
    for (kind, count) in [
        (HitKind::Definition, 1),
        (HitKind::File, 1),
        (HitKind::Reference, 1),
        (HitKind::Text, 2),
    ] {
        let mut ask = input("needle", MatchMode::Terms, kind);
        ask.filters.exclude_categories = vec![ResultCategory::Tests];
        let alone = quiet.search(&without(&[]), &ask, tight)?;
        let beside = loud.search(&without(&[]), &ask, tight)?;
        alone.exact(count);
        beside.exact(count);
        assert_eq!(alone.paths(), beside.paths(), "{kind:?}");
        assert_eq!(alone.found.filtered, None);
        assert_eq!(
            beside.found.filtered,
            Some(FilterNotice {
                hid_every_match: false,
                hidden: vec![ResultCategory::Tests],
            })
        );
    }
    Ok(())
}
