// SPDX-License-Identifier: Apache-2.0
use super::super::claims::MAX_DOC_BYTES;
use super::*;
use airk_core::agent_assist::hook::line_sha256;

const COMMIT: &str = "1234567890abcdef1234567890abcdef12345678";
const DOC: &str = "docs/terms.md";
const OTHER: &str = "docs/other.md";

// A legacy definition, a newer accepted one and an unresolved choice.
const TERMS: &str = "# Terms\n\n## Current\n\nStatus: Accepted\n\n**widget**: a unit that ships alone.\n\n## Legacy\n\nSuperseded by the current section.\n\nThe widget is an old shipping box.\n\n## Open questions\n\nThe widget means whatever the window decides.\n";
const PROPOSAL: &str = "# Proposal\n\nStatus: Proposed\n\n**Widget** means a pair of units.\n";

fn put(root: &Path, path: &str, text: &str) {
    let path = root.join(path);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, text).unwrap();
}

fn worktree(doc: &str) -> tempfile::TempDir {
    let root = tempfile::tempdir().unwrap();
    put(root.path(), ".git/HEAD", &format!("{COMMIT}\n"));
    put(root.path(), DOC, doc);
    root
}

fn line(text: &str, needle: &str) -> u32 {
    text.lines().position(|l| l.contains(needle)).unwrap() as u32 + 1
}

fn observed(path: &str, text: &str, first: u32, last: u32) -> Observation {
    Observation {
        path: path.into(),
        first_line: Some(first),
        last_line: Some(last),
        line_sha256: (first..=last)
            .map(|n| line_sha256(text.lines().nth(n as usize - 1).unwrap()))
            .collect(),
    }
}

fn whole(text: &str) -> Observation {
    observed(DOC, text, 1, text.lines().count() as u32)
}

fn run(root: &Path, returned: &[Observation], extra: &[String], cancelled: bool) -> Option<String> {
    let flag = AtomicBool::new(cancelled);
    let budget = ScanBudget::new(
        StopToken::new(&flag, None),
        ScanLimits { matches: 64, bytes: 8 * MAX_DOC_BYTES as usize },
    );
    let shown = Settings { style: CitationStyle::Code, prefix: true, limit: 4096 };
    prepare(root, &shown, "widget", returned, extra, &budget).map(VerifiedFact::into_text)
}

fn check(root: &Path, text: &str, extra: &[&str]) -> Option<String> {
    let extra: Vec<String> = extra.iter().map(|p| (*p).to_owned()).collect();
    run(root, &[whole(text)], &extra, false)
}

#[test]
fn lists_sites_markers_labels_and_the_single_accepted_site() {
    let tree = worktree(TERMS);
    let got = check(tree.path(), TERMS, &[]).unwrap();
    let (current, legacy, open) = (
        line(TERMS, "**widget**"),
        line(TERMS, "old shipping"),
        line(TERMS, "whatever the window"),
    );
    let (accepted, superseded) = (line(TERMS, "Status: Accepted"), line(TERMS, "Superseded by"));
    assert!(got.contains(&format!("`{DOC}:{current}` accepted (marker `{DOC}:{accepted}`)")), "{got}");
    assert!(got.contains(&format!("`{DOC}:{legacy}` superseded (marker `{DOC}:{superseded}`)")), "{got}");
    assert!(got.contains(&format!("`{DOC}:{open}`")) && got.contains("inside open questions"), "{got}");
    assert!(got.contains(&format!("Accepted: `{DOC}:{current}`")), "{got}");
    assert!(got.contains(&format!("superseded `{DOC}:{legacy}`")), "{got}");
    assert!(!got.contains("shipping box") && !got.contains("ships alone"), "{got}");
}

#[test]
fn an_index_returned_file_adds_its_sites_and_labels() {
    let tree = worktree(TERMS);
    put(tree.path(), OTHER, PROPOSAL);
    let got = check(tree.path(), TERMS, &[OTHER]).unwrap();
    assert!(got.contains(&format!("`{OTHER}:5` proposed (marker `{OTHER}:3`)")), "{got}");
    assert!(got.contains(&format!("proposed `{OTHER}:5`")), "{got}");
    assert!(got.contains("4 sites in 2 files"), "{got}");
}

#[test]
fn several_accepted_sites_choose_none() {
    let both = "# T\n\n## One\n\nStatus: Accepted\n\n**widget**: one.\n\n## Two\n\nDecided 2026-11-20\n\nThe widget is two.\n";
    let tree = worktree(both);
    let got = check(tree.path(), both, &[]).unwrap();
    assert!(got.contains("None chosen: the term has several unlabelled definitions"), "{got}");
    assert!(!got.contains("Accepted: "), "{got}");
}

#[test]
fn glossary_rows_headings_and_italic_leads_are_sites() {
    let text = "# Glossary\n\nStatus: Draft\n\n| Term | Meaning |\n|---|---|\n| `widget` | a unit |\n\n### Widget\n\n_widget_ means a box.\n";
    let tree = worktree(text);
    let got = check(tree.path(), text, &[]).unwrap();
    for needle in ["| `widget`", "### Widget", "_widget_ means"] {
        assert!(got.contains(&format!("{DOC}:{}", line(text, needle))), "{needle}: {got}");
    }
    assert!(got.contains("draft "), "{got}");
}

#[test]
fn the_public_control_delivers_nothing() {
    let one = "# T\n\nStatus: Accepted\n\n**widget**: a unit.\n";
    let tree = worktree(one);
    assert!(check(tree.path(), one, &[]).is_none());
    let unmarked = "# T\n\n**widget**: a unit.\n\nThe widget is a box.\n";
    put(tree.path(), DOC, unmarked);
    assert!(check(tree.path(), unmarked, &[]).is_none());
    let mention = "# T\n\nStatus: Accepted\n\nWe use the widget daily. A widget helps.\n\nSee widget below.\n";
    put(tree.path(), DOC, mention);
    assert!(check(tree.path(), mention, &[]).is_none());
}

#[test]
fn disabled_switch_or_missing_request_admits_nothing() {
    let returned = [whole(TERMS)];
    let mut settings = AssistSettings::default();
    assert!(!admitted(&settings, Some("widget"), &returned));
    settings.fact_term_definitions = true;
    assert!(admitted(&settings, Some("widget"), &returned));
    assert!(!admitted(&settings, None, &returned));
    assert!(!admitted(&settings, Some("widget"), &[observed("src/lib.rs", "a\n", 1, 1)]));
}

#[test]
fn unusable_evidence_falls_through_to_the_ordinary_path() {
    let tree = worktree(TERMS);
    let stale = observed(DOC, "a\nb\nc\nd\ne\nf\ng\nh\ni\nj\nk\nl\nm\nn\no\np\nq\n", 3, 4);
    let got = run(tree.path(), &[stale], &[], false);
    assert!(got.is_none());
    assert!(check(tree.path(), TERMS, &["docs/missing.md"]).is_none());
    assert!(run(tree.path(), &[whole(TERMS)], &[], true).is_none());
    let outside = observed("../x.md", "a\n", 1, 1);
    assert!(run(tree.path(), &[outside], &[], false).is_none());
}

#[test]
fn over_bound_documents_and_site_counts_deliver_nothing() {
    let tree = worktree(TERMS);
    let huge = format!("{TERMS}{}", "x".repeat(MAX_DOC_BYTES as usize));
    put(tree.path(), DOC, &huge);
    assert!(check(tree.path(), &huge, &[]).is_none());

    let many: String = std::iter::once("Status: Accepted\n\n".to_owned())
        .chain((0..=MAX_SITES).map(|n| format!("**widget**: meaning {n}.\n\n")))
        .collect();
    let tree = worktree(&many);
    assert!(check(tree.path(), &many, &[]).is_none());

    let tree = worktree(TERMS);
    let names: Vec<String> = (0..=MAX_EXTRA_DOCS).map(|n| format!("docs/x{n}.md")).collect();
    for name in &names {
        put(tree.path(), name, PROPOSAL);
    }
    let names: Vec<&str> = names.iter().map(String::as_str).collect();
    assert!(check(tree.path(), TERMS, &names).is_none());
}

#[test]
fn indexed_markdown_keeps_a_bounded_distinct_list_of_other_documents() {
    let paths = ["docs/terms.md", "src/a.rs", "docs/a.md", "docs/a.md", "docs/c.markdown"];
    let items: Vec<Value> = paths.iter().map(|p| json!({ "path": p })).collect();
    let reply = json!({ "results": items, "total": 5, "dropped": 0 });
    assert_eq!(indexed_markdown(&reply, "docs/terms.md").unwrap(), ["docs/a.md", "docs/c.markdown"]);
    let many: Vec<Value> = (0..=MAX_EXTRA_DOCS).map(|n| json!({ "path": format!("docs/m{n}.md") })).collect();
    let reply = json!({ "results": many, "total": many.len(), "dropped": 0 });
    assert!(indexed_markdown(&reply, "x.md").is_none());
}

#[test]
fn a_capped_partial_or_unsafe_search_reply_gives_no_documents() {
    let item = || vec![json!({ "path": "docs/a.md" })];
    let ok = json!({ "results": item(), "total": 1, "dropped": 0 });
    assert!(indexed_markdown(&ok, "x.md").is_some());
    for reply in [
        json!({ "results": item(), "total": 2, "dropped": 0 }),
        json!({ "results": item(), "total": 1, "dropped": 1 }),
        json!({ "results": item(), "total": 1, "dropped": 0, "limit_reached": "size" }),
        json!({ "results": item(), "dropped": 0 }),
        json!({ "results": [{ "path": "docs/a.md" }, { "path": "../b.md" }], "total": 2, "dropped": 0 }),
        json!({ "results": [{ "path": "docs/ghp_CANARY0123.md" }], "total": 1, "dropped": 0 }),
    ] {
        assert!(indexed_markdown(&reply, "x.md").is_none(), "{reply}");
    }
}

#[test]
fn credential_looking_text_and_paths_never_appear() {
    let canary = "sk-live-CANARY0123456789";
    let text = format!("# T\n\n## Now\n\nStatus: Accepted\n\n**widget**: {canary}\n\n## Old\n\nSuperseded by now.\n\nThe widget is {canary}.\n");
    let tree = worktree(&text);
    let got = check(tree.path(), &text, &[]).unwrap();
    assert!(!got.contains("CANARY") && !got.contains("sk-"), "{got}");
    assert!(got.contains("Accepted: "), "{got}");

    let tree = worktree(TERMS);
    put(tree.path(), "docs/ghp_CANARY0123.md", PROPOSAL);
    assert!(check(tree.path(), TERMS, &["docs/ghp_CANARY0123.md"]).is_none());
    let hidden = "docs/ghp_CANARY0123.md";
    put(tree.path(), hidden, TERMS);
    let returned = observed(hidden, TERMS, 1, TERMS.lines().count() as u32);
    let got = run(tree.path(), &[returned], &[], false);
    assert!(got.is_none());
    assert!(check(tree.path(), TERMS, &[]).is_some_and(|text| !text.contains("CANARY")));
}

#[test]
fn a_status_marker_applies_only_within_its_own_section() {
    let split = "# T\n\n## Current\n\nStatus: Accepted\n\n**widget**: a unit.\n\n## Later\n\n**widget** means a pair.\n";
    let tree = worktree(split);
    let got = check(tree.path(), split, &[]).unwrap();
    let (current, later) = (line(split, "a unit"), line(split, "a pair"));
    assert!(got.contains(&format!("`{DOC}:{current}` accepted")), "{got}");
    assert!(got.contains(&format!("`{DOC}:{later}` no status marker")), "{got}");

    let elsewhere = "# T\n\n## Notes\n\nStatus: Accepted\n\n## A\n\n**widget**: one.\n\n## B\n\n**widget**: two.\n";
    let tree = worktree(elsewhere);
    assert!(check(tree.path(), elsewhere, &[]).is_none());

    let mixed = "# T\n\nStatus: Accepted\n\nStatus: Draft\n\n**widget**: one.\n\n**widget** means two.\n";
    let tree = worktree(mixed);
    assert!(check(tree.path(), mixed, &[]).is_none());
}

#[test]
fn hidden_markdown_is_not_read() {
    let nested = "# T\n\n````\n```\nStatus: Accepted\n**widget**: hidden.\n```\n**widget**: still hidden.\n````\n\n**widget**: shown.\n";
    assert_eq!(sites(nested, "widget"), [line(nested, "shown")]);
    assert!(statuses(nested).0.is_empty());
    let commented = "<!--\nStatus: Accepted\n**widget**: hidden.\n-->\n<!-- Status: Draft -->\n**widget**: shown.\n";
    assert_eq!(sites(commented, "widget"), [line(commented, "shown")]);
    assert!(statuses(commented).0.is_empty());
    let mixed = "~~~\n```\n**widget**: hidden.\n~~~\n**widget**: shown.\n";
    assert_eq!(sites(mixed, "widget"), [line(mixed, "shown")]);
}

#[test]
fn a_scan_stops_on_cancellation_or_too_many_sites() {
    let many: String = (0..4).map(|n| format!("**widget**: {n}.\n")).collect();
    let idle = AtomicBool::new(false);
    let live = StopToken::new(&idle, None);
    assert!(scan_until(&many, "widget", live, 3).is_none());
    assert!(scan_until(&many, "widget", live, 4).is_some());
    let stopped = AtomicBool::new(true);
    assert!(scan_until(&many, "widget", StopToken::new(&stopped, None), 4).is_none());
}

#[test]
fn a_term_outside_the_prose_token_shape_delivers_nothing() {
    let tree = worktree(TERMS);
    let flag = AtomicBool::new(false);
    let budget = ScanBudget::new(StopToken::new(&flag, None), ScanLimits { matches: 64, bytes: 1 << 20 });
    let shown = Settings { style: CitationStyle::Code, prefix: false, limit: 4096 };
    for term in ["wid|get", "widget: x", "wid\u{202e}get"] {
        assert!(prepare(tree.path(), &shown, term, &[whole(TERMS)], &[], &budget).is_none(), "{term}");
    }
}

#[test]
fn module_source_has_no_evaluation_repository_literals() {
    let source = include_str!("../definitions.rs");
    for word in ["munarium", "MUNARIUM", "askthefiles", "ServiceWire", "artifact-damage"] {
        assert!(!source.contains(word), "{word}");
    }
}

#[test]
fn dated_decisions_and_status_words_are_a_closed_vocabulary() {
    assert_eq!(marker("Decided 2026-11-20"), Some(Status::Decided));
    assert_eq!(marker("Decided on 20 Nov 2026 by the maintainers"), Some(Status::Decided));
    assert_eq!(marker("We decided to wait"), None);
    assert_eq!(marker("Status: Deprecated"), Some(Status::Deprecated));
    assert_eq!(marker("**Superseded**"), Some(Status::Superseded));
    assert_eq!(marker("Status: maybe"), None);
    assert_eq!(marker("Status: Accepted?"), None);
    assert_eq!(marker("Status: accepted pending review"), None);
    assert_eq!(marker("Not decided on 2026-11-20"), None);
    assert_eq!(marker("Decided later, see 2026-11-20"), None);
}
