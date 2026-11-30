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
    let root = tempfile::tempdir().unwrap();
    put(root.path(), DOC, doc);
    put(root.path(), OTHER, OTHER_TEXT);
    root
}

fn lines(path: &str, text: &str, first: u32, last: u32) -> Observation {
    Observation {
        path: path.into(),
        first_line: Some(first),
        last_line: Some(last),
        line_sha256: text.lines().skip(first as usize - 1).take((last - first + 1) as usize).map(line_sha256).collect(),
    }
}

fn budget(stop: &AtomicBool) -> ScanBudget<'_> {
    ScanBudget::new(StopToken::new(stop, None), ScanLimits { matches: SCAN_MATCHES, bytes: SCAN_BYTES })
}

fn shared(root: &Path, returned: Vec<Observation>) -> Shared {
    Shared { root: root.to_owned(), doc: DOC.into(), style: CitationStyle::Code, prefix: true, limit: 8192, returned }
}

fn run(root: &Path, doc: &str, first: u32, last: u32, found: &[(&str, &[&str])]) -> Option<Resolved> {
    let stop = AtomicBool::new(false);
    let found: Vec<(String, Vec<String>)> =
        found.iter().map(|(t, p)| ((*t).to_owned(), p.iter().map(|x| (*x).to_owned()).collect())).collect();
    resolve(&shared(root, vec![lines(DOC, doc, first, last)]), &found, &budget(&stop))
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
    assert!(t.starts_with(&format!("Meaning inside the span `{DOC}:8-11` (AIRK, read from the working folder):")), "{t}");
    assert!(t.contains(&format!("- exception clause (cue `only after`) at {}", at(8))), "{t}");
    assert!(t.contains(&format!("- exception clause (cue `regardless of`) at {}", at(9))), "{t}");
    assert!(t.contains(&format!("- defined term `later` at {}; defined at {}", at(11), at(6))), "{t}");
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
    assert!(first.fact.unwrap().into_text().contains(&format!("- placeholder `<slug>` at {}", at(15))));
    let t = text(run(tree.path(), GUIDE, 15, 16, &[("coverage_check", &[OTHER])]));
    assert!(t.contains(&format!("- defined term `coverage_check` at {}; defined at `{OTHER}:3`", at(16))), "{t}");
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
    assert!(run(tree.path(), doc, 1, doc.lines().count() as u32, &[]).unwrap().fact.is_none());
}

#[test]
fn a_conflicting_or_truncated_definition_is_omitted() {
    let tree = worktree(GUIDE);
    put(tree.path(), "docs/third.md", "# More\n\n| `coverage_check` | also defined here |\n");
    let got = run(tree.path(), GUIDE, 15, 16, &[("coverage_check", &[OTHER, "docs/third.md"])]).unwrap();
    assert!(!got.fact.unwrap().into_text().contains("coverage_check"));
    let reply = serde_json::json!({"results": (0..SEARCH_LIMIT).map(|n| serde_json::json!({"path": format!("docs/d{n}.md")})).collect::<Vec<_>>()});
    assert!(markdown_hits(&reply, DOC).is_none());
}

#[test]
fn an_unreadable_candidate_refuses_and_an_absent_one_is_skipped() {
    let tree = worktree(GUIDE);
    assert!(run(tree.path(), GUIDE, 15, 16, &[("coverage_check", &["docs/missing.md", OTHER])]).unwrap().fact.is_some());
    put(tree.path(), "docs/dir.md/x", "x");
    assert!(run(tree.path(), GUIDE, 15, 16, &[("coverage_check", &["docs/dir.md"])]).is_none());
}

#[test]
fn credential_shaped_placeholders_are_never_emitted() {
    let doc = "# T\n\nSet `${ghp_SYNTHETIC123}` and {{api_key_canary}} and <TOKEN> now.\n";
    let tree = worktree(doc);
    let t = text(run(tree.path(), doc, 1, 3, &[]));
    assert!(t.contains("<TOKEN>"), "{t}");
    assert!(!t.contains("ghp_") && !t.contains("canary"), "{t}");
}

#[test]
fn a_document_that_changes_after_the_read_is_refused() {
    let tree = worktree(GUIDE);
    put(tree.path(), DOC, &GUIDE.replace("only after", "only before"));
    assert!(run(tree.path(), GUIDE, 8, 11, &[]).is_none());
}

#[test]
fn over_cap_lines_and_items_are_refused() {
    let many: String = (0..=LINE_CAP).map(|n| format!("{{{{n{n}}}}} ")).collect();
    assert!(placeholders(&many).is_none());
    let long = format!("# T\n\n{}\n", "x".repeat(MAX_LINE_BYTES + 1));
    let tree = worktree(&long);
    assert!(run(tree.path(), &long, 3, 3, &[]).is_none());
}

#[test]
fn the_module_names_no_evaluation_corpus() {
    let source = include_str!("../prose.rs");
    let source = source.split("#[cfg(test)]").next().unwrap();
    for word in ["munarium", "MUNARIUM", "askthefiles", "ServiceWire", "ClearView", "COMPAT", "retry_later", "docs_coverage"] {
        assert!(!source.contains(word), "{word}");
    }
}
