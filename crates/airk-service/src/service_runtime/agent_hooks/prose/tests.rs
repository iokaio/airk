// SPDX-License-Identifier: Apache-2.0
use super::super::budget::StopToken;
use super::*;
use airk_core::agent_assist::hook::line_sha256;
use std::sync::atomic::AtomicBool;

const DOC: &str = "docs/guide.md";
const OTHER: &str = "docs/other.md";

const GUIDE: &str = "# Retry guidance\n\n| Slug | `kind` | `action` | Meaning |\n|---|---|---|---|\n| `busy` | `true` | `repeat` | Wait for the limiting condition to clear. |\n| `slow`, `late` | `false` | `later` | Decide again later. |\n\nEvery other slug carries neither member. A block clears only after a verified repair.\nSession turns remain non-retryable regardless of these members.\n\nOn a budget failure, `kind: false` rules out a repeat and `later` means wait.\n\n## Types\n\nEach row carries a stable anchor, `#row-<slug>`. The console links every slug it\nshows to that anchor, and `coverage_check` checks that every slug has one.\n";
const OTHER_TEXT: &str = "# Checks\n\n| `coverage_check` | verifies the anchors |\n";

fn put(root: &Path, path: &str, text: &str) {
    let path = root.join(path);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, text).unwrap();
}

fn worktree(doc: &str) -> tempfile::TempDir {
    let root = airk_host::test_support::tempdir().unwrap();
    put(root.path(), DOC, doc);
    put(root.path(), OTHER, OTHER_TEXT);
    root
}

fn lines(path: &str, text: &str, first: u32, last: u32) -> Observation {
    Observation {
        path: path.into(),
        first_line: Some(first),
        last_line: Some(last),
        line_sha256: text
            .lines()
            .skip(first as usize - 1)
            .take((last - first + 1) as usize)
            .map(line_sha256)
            .collect(),
    }
}

fn budget(stop: &AtomicBool) -> ScanBudget<'_> {
    ScanBudget::new(
        StopToken::new(stop, None),
        ScanLimits {
            matches: SCAN_MATCHES,
            bytes: SCAN_BYTES,
        },
    )
}

fn shared(root: &Path, returned: Vec<Observation>) -> Shared {
    Shared {
        root: root.to_owned(),
        doc: DOC.into(),
        style: CitationStyle::Code,
        prefix: true,
        limit: 8192,
        returned,
    }
}

fn run(
    root: &Path,
    doc: &str,
    first: u32,
    last: u32,
    found: &[(&str, &[&str])],
) -> Option<Resolved> {
    let stop = AtomicBool::new(false);
    let found: Vec<(String, Vec<String>)> = found
        .iter()
        .map(|(t, p)| ((*t).to_owned(), p.iter().map(|x| (*x).to_owned()).collect()))
        .collect();
    resolve(
        &shared(root, vec![lines(DOC, doc, first, last)]),
        &found,
        &budget(&stop),
    )
}

fn text(got: Option<Resolved>) -> String {
    got.unwrap().fact.unwrap().into_text()
}

fn at(n: u32) -> String {
    format!("`{DOC}:{n}`")
}

#[test]
fn exceptions_and_a_defined_term_are_listed_without_quoting_prose() {
    let tree = worktree(GUIDE);
    let t = text(run(tree.path(), GUIDE, 8, 11, &[]));
    assert!(
        t.starts_with(&format!(
            "Meaning inside the span `{DOC}:8-11` (AIRK, read from the working folder):"
        )),
        "{t}"
    );
    assert!(
        t.contains(&format!(
            "- exception clause (cue `only after`) at {}",
            at(8)
        )),
        "{t}"
    );
    assert!(
        t.contains(&format!(
            "- exception clause (cue `regardless of`) at {}",
            at(9)
        )),
        "{t}"
    );
    assert!(
        t.contains(&format!(
            "- defined term `later` at {}; defined at {}",
            at(11),
            at(6)
        )),
        "{t}"
    );
    assert!(t.ends_with("\nKeep these when rewriting the span."), "{t}");
    for prose in ["verified repair", "Session turns", "limiting condition"] {
        assert!(!t.contains(prose), "{t}");
    }
}

#[test]
fn a_placeholder_is_listed_and_a_term_is_defined_in_a_searched_document() {
    let tree = worktree(GUIDE);
    let first = run(tree.path(), GUIDE, 15, 16, &[]).unwrap();
    assert_eq!(first.needs, ["coverage_check"]);
    assert!(
        first
            .fact
            .unwrap()
            .into_text()
            .contains(&format!("- placeholder `<slug>` at {}", at(15)))
    );
    let t = text(run(
        tree.path(),
        GUIDE,
        15,
        16,
        &[("coverage_check", &[OTHER])],
    ));
    assert!(
        t.contains(&format!(
            "- defined term `coverage_check` at {}; defined at `{OTHER}:3`",
            at(16)
        )),
        "{t}"
    );
}

#[test]
fn a_control_span_delivers_nothing() {
    let tree = worktree(GUIDE);
    assert!(run(tree.path(), GUIDE, 16, 16, &[]).unwrap().fact.is_none());
}

#[test]
fn a_discontiguous_or_oversized_span_is_refused() {
    let tree = worktree(GUIDE);
    let stop = AtomicBool::new(false);
    let split = vec![lines(DOC, GUIDE, 8, 8), lines(DOC, GUIDE, 15, 15)];
    assert!(resolve(&shared(tree.path(), split), &[], &budget(&stop)).is_none());
}

#[test]
fn code_fences_comments_and_longer_backtick_runs_are_inert() {
    let doc = "# T\n\n````\n```\nEvery value MUST stay, unless noted.\n```\nregardless of this\n````\n\n<!--\nunless hidden\n-->\n\n``a ` MUST b`` and `unless`\n";
    let tree = worktree(doc);
    assert!(
        run(tree.path(), doc, 1, doc.lines().count() as u32, &[])
            .unwrap()
            .fact
            .is_none()
    );
}

#[test]
fn a_conflicting_or_truncated_definition_is_omitted() {
    let tree = worktree(GUIDE);
    put(
        tree.path(),
        "docs/third.md",
        "# More\n\n| `coverage_check` | also defined here |\n",
    );
    let got = run(
        tree.path(),
        GUIDE,
        15,
        16,
        &[("coverage_check", &[OTHER, "docs/third.md"])],
    )
    .unwrap();
    assert!(!got.fact.unwrap().into_text().contains("coverage_check"));
    let mut full = definition_page();
    full["results"] = serde_json::json!(
        (0..SEARCH_LIMIT)
            .map(|n| {
                let mut result = definition_page()["results"][0].clone();
                result["path"] = format!("docs/d{n}.md").into();
                result
            })
            .collect::<Vec<_>>()
    );
    full["total"] = SEARCH_LIMIT.into();
    let cancel = AtomicBool::new(false);
    assert!(markdown_hits(full, "widget", DOC, &budget(&cancel)).is_none());
}

#[test]
fn an_unavailable_candidate_refuses_uniqueness() {
    let tree = worktree(GUIDE);
    assert!(
        run(
            tree.path(),
            GUIDE,
            15,
            16,
            &[("coverage_check", &["docs/missing.md", OTHER])]
        )
        .is_none()
    );
    put(tree.path(), "docs/dir.md/x", "x");
    assert!(
        run(
            tree.path(),
            GUIDE,
            15,
            16,
            &[("coverage_check", &["docs/dir.md"])]
        )
        .is_none()
    );
}

#[test]
fn credential_shaped_placeholders_are_never_emitted() {
    let doc = "# T\n\nSet `${ghp_SYNTHETIC123}` and {{api_key_canary}} and \x60<TOKEN>\x60 now.\n";
    let tree = worktree(doc);
    let t = text(run(tree.path(), doc, 1, 3, &[]));
    assert!(t.contains("<TOKEN>"), "{t}");
    assert!(!t.contains("ghp_") && !t.contains("canary"), "{t}");
}

#[test]
fn a_document_that_changes_after_the_read_is_refused() {
    let tree = worktree(GUIDE);
    put(
        tree.path(),
        DOC,
        &GUIDE.replace("only after", "only before"),
    );
    assert!(run(tree.path(), GUIDE, 8, 11, &[]).is_none());
}

#[test]
fn over_cap_lines_and_items_are_refused() {
    let many: String = (0..=LINE_CAP).map(|n| format!("{{{{n{n}}}}} ")).collect();
    let stop = AtomicBool::new(false);
    assert!(placeholders(&many, false, &mut Vec::new(), &budget(&stop)).is_none());
    let long = format!("# T\n\n{}\n", "x".repeat(1025));
    let tree = worktree(&long);
    assert!(run(tree.path(), &long, 3, 3, &[]).is_none());
}

fn definition_page() -> Value {
    serde_json::json!({
        "schema": airk_core::agent_assist::tools::FIND_SCHEMA,
        "query": "widget",
        "kind": "text",
        "revision": "revision-one",
        "outcome": "found",
        "results": [{
            "path": OTHER,
            "line": 3,
            "kind": "text",
            "role": "document",
            "live": "current"
        }],
        "total": 1,
        "dropped": 0
    })
}

#[test]
fn a_definition_candidate_requires_a_complete_find_page() {
    let full = definition_page();
    let cancel = AtomicBool::new(false);
    let scan = budget(&cancel);
    assert_eq!(
        markdown_hits(full.clone(), "widget", DOC, &scan),
        Some(vec![OTHER.to_owned()])
    );
    for (field, incomplete) in [
        ("limit_reached", serde_json::json!("time")),
        ("dropped", serde_json::json!(1)),
        ("total", serde_json::json!(2)),
        ("outcome", serde_json::json!("not_indexed")),
        ("changed", serde_json::json!([OTHER])),
        ("query", serde_json::json!("another term")),
        ("kind", serde_json::json!("definition")),
    ] {
        let mut reply = full.clone();
        reply[field] = incomplete;
        assert!(
            markdown_hits(reply, "widget", DOC, &scan).is_none(),
            "{field}"
        );
    }
    let mut wrong_hit = full;
    wrong_hit["results"][0]["kind"] = serde_json::json!("definition");
    assert!(markdown_hits(wrong_hit, "widget", DOC, &scan).is_none());
}

#[test]
fn a_comment_cannot_supply_a_missing_definition() {
    let doc = "# Notes\n\nUse `widget` unless the lease ended.\n\n| `widget` | <!-- undecided entry --> |\n";
    let tree = worktree(doc);
    let text = text(run(tree.path(), doc, 3, 3, &[]));
    assert!(text.contains("unless"), "{text}");
    assert!(
        !text.contains("defined term") && !text.contains("undecided"),
        "{text}"
    );
}

#[test]
fn a_hidden_gap_cannot_turn_a_prohibition_into_an_affirmative_modal() {
    let doc = "# Notes\n\nClients MUST <!-- rationale --> NOT reuse a token.\n";
    let tree = worktree(doc);
    assert!(run(tree.path(), doc, 3, 3, &[]).unwrap().fact.is_none());
}

#[test]
fn opaque_inline_negation_cannot_supply_an_affirmative_modal() {
    let doc = "# Notes\n\nClients MUST `NOT` reuse a token.\nClients MUST authenticate.\nClients MUST NOT retry.\nClients MUST\n";
    let tree = worktree(doc);
    let report = text(run(tree.path(), doc, 3, 6, &[]));
    assert!(
        report.contains("normative keyword `MUST` at `docs/guide.md:4`"),
        "{report}"
    );
    assert!(
        report.contains("normative keyword `MUST NOT` at `docs/guide.md:5`"),
        "{report}"
    );
    assert!(
        !report.contains("at `docs/guide.md:3`") && !report.contains("at `docs/guide.md:6`"),
        "{report}"
    );
}

#[test]
fn live_words_are_not_joined_across_a_comment_or_html_tag() {
    let doc = "# Notes\n\nThe client MUST NOT retry.\nA retry is allowed only <!-- aside --> after reset.\n<p hidden>The client SHALL retry, unless expired.</p>\n";
    let tree = worktree(doc);
    let text = text(run(tree.path(), doc, 3, 5, &[]));
    assert!(text.contains("normative keyword `MUST NOT` at"), "{text}");
    assert!(
        !text.contains("only after") && !text.contains("SHALL") && !text.contains("unless"),
        "{text}"
    );
}
