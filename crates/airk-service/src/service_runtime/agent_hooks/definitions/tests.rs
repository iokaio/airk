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
    let root = airk_host::test_support::tempdir().unwrap();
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

fn markers_of(text: &str) -> Markers {
    let flag = AtomicBool::new(false);
    let budget = ScanBudget::new(
        StopToken::new(&flag, None),
        ScanLimits {
            matches: SCAN_MATCHES,
            bytes: MAX_DOC_BYTES as usize,
        },
    );
    statuses_within(text, &budget)
        .expect("a complete status scan")
        .0
}

fn run(root: &Path, returned: &[Observation], extra: &[String], cancelled: bool) -> Option<String> {
    let flag = AtomicBool::new(cancelled);
    let budget = ScanBudget::new(
        StopToken::new(&flag, None),
        ScanLimits {
            matches: SCAN_MATCHES,
            bytes: (MAX_EXTRA_DOCS + 1) * MAX_DOC_BYTES as usize,
        },
    );
    let shown = Settings {
        style: CitationStyle::Code,
        prefix: true,
        limit: 4096,
    };
    prepare(root, &shown, "widget", returned, extra, &budget).map(VerifiedFact::into_text)
}

fn check(root: &Path, text: &str, extra: &[&str]) -> Option<String> {
    let extra: Vec<String> = extra.iter().map(|p| (*p).to_owned()).collect();
    run(root, &[whole(text)], &extra, false)
}

#[test]
fn returned_definition_requires_a_fresh_witness_and_makes_no_authority_claim() {
    let doc = "# Glossary\n\nA widget is a dispatch unit.\n\n## Open questions\n\nA widget is a parcel.\n";
    let tree = worktree(doc);
    let shown = Settings {
        style: CitationStyle::Code,
        prefix: true,
        limit: 4096,
    };
    let check = |first, last| {
        let stop = AtomicBool::new(false);
        let budget = ScanBudget::new(
            StopToken::new(&stop, None),
            ScanLimits {
                matches: SCAN_MATCHES,
                bytes: MAX_DOC_BYTES as usize,
            },
        );
        returned_definition(
            tree.path(),
            DOC,
            &shown,
            "widget",
            &[observed(DOC, doc, first, last)],
            &budget,
        )
        .map(VerifiedFact::into_text)
    };
    let fact = check(1, 3).expect("the read showed the definition");
    assert!(fact.contains("`docs/terms.md:3`") && fact.contains("could not be established"));
    assert!(check(1, 2).is_none());
    assert!(check(5, 7).is_none());
    put(tree.path(), DOC, &doc.replace("dispatch unit", "package"));
    assert!(check(1, 3).is_none());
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
    let (accepted, superseded) = (
        line(TERMS, "Status: Accepted"),
        line(TERMS, "Superseded by"),
    );
    assert!(
        got.contains(&format!(
            "`{DOC}:{current}` accepted (marker `{DOC}:{accepted}`)"
        )),
        "{got}"
    );
    assert!(
        got.contains(&format!(
            "`{DOC}:{legacy}` superseded (marker `{DOC}:{superseded}`)"
        )),
        "{got}"
    );
    assert!(
        got.contains(&format!("`{DOC}:{open}`")) && got.contains("inside open questions"),
        "{got}"
    );
    assert!(
        got.contains(&format!("Accepted: `{DOC}:{current}`")),
        "{got}"
    );
    assert!(
        got.contains(&format!("superseded `{DOC}:{legacy}`")),
        "{got}"
    );
    assert!(
        !got.contains("shipping box") && !got.contains("ships alone"),
        "{got}"
    );
}

#[test]
fn an_index_returned_file_adds_its_sites_and_labels() {
    let tree = worktree(TERMS);
    put(tree.path(), OTHER, PROPOSAL);
    let got = check(tree.path(), TERMS, &[OTHER]).unwrap();
    assert!(
        got.contains(&format!("`{OTHER}:5` proposed (marker `{OTHER}:3`)")),
        "{got}"
    );
    assert!(got.contains(&format!("proposed `{OTHER}:5`")), "{got}");
    assert!(got.contains("4 sites in 2 files"), "{got}");
}

#[test]
fn several_accepted_sites_choose_none() {
    let both = "# T\n\n## One\n\nStatus: Accepted\n\n**widget**: one.\n\n## Two\n\nDecided 2026-11-20\n\nThe widget is two.\n";
    let tree = worktree(both);
    let got = check(tree.path(), both, &[]).unwrap();
    assert!(
        got.contains("None chosen: several sites outside open questions have accepted markers"),
        "{got}"
    );
    assert!(!got.contains("Accepted: "), "{got}");
}

#[test]
fn glossary_rows_and_italic_leads_are_sites_but_headings_only_set_scope() {
    let text = "# Glossary\n\nStatus: Draft\n\n| Term | Meaning |\n|---|---|\n| `widget` | a unit |\n\n### Widget\n\n_widget_ means a box.\n";
    let tree = worktree(text);
    let got = check(tree.path(), text, &[]).unwrap();
    assert!(got.contains("`docs/terms.md:7` draft"), "{got}");
    assert!(got.contains("`docs/terms.md:11` no status marker"), "{got}");
    assert!(!got.contains("`docs/terms.md:9`"), "{got}");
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
    assert!(!admitted(
        &settings,
        Some("widget"),
        &[observed("src/lib.rs", "a\n", 1, 1)]
    ));
}

#[test]
fn unusable_evidence_falls_through_to_the_ordinary_path() {
    let tree = worktree(TERMS);
    let stale = observed(
        DOC,
        "a\nb\nc\nd\ne\nf\ng\nh\ni\nj\nk\nl\nm\nn\no\np\nq\n",
        3,
        4,
    );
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
    let names: Vec<String> = (0..=MAX_EXTRA_DOCS)
        .map(|n| format!("docs/x{n}.md"))
        .collect();
    for name in &names {
        put(tree.path(), name, PROPOSAL);
    }
    let names: Vec<&str> = names.iter().map(String::as_str).collect();
    assert!(check(tree.path(), TERMS, &names).is_none());
}

fn result(path: &str) -> Value {
    json!({ "path": path, "line": 1, "kind": "text", "role": "document", "live": "unchecked" })
}

fn search_reply(results: Vec<Value>) -> Value {
    json!({
        "schema": FIND_SCHEMA, "query": "widget", "kind": "text", "revision": COMMIT,
        "outcome": if results.is_empty() { "nothing_found" } else { "found" },
        "total": results.len(), "dropped": 0, "results": results
    })
}

#[test]
fn indexed_markdown_keeps_a_bounded_distinct_list_of_other_documents() {
    let paths = [
        "docs/terms.md",
        "src/a.rs",
        "docs/a.md",
        "docs/a.md",
        "docs/c.markdown",
    ];
    let reply = search_reply(paths.into_iter().map(result).collect());
    assert_eq!(
        indexed_markdown(reply, DOC, "widget", 32).unwrap(),
        ["docs/a.md", "docs/c.markdown"]
    );
    let reply = search_reply((0..7).map(|n| result(&format!("docs/m{n}.md"))).collect());
    assert!(indexed_markdown(reply, DOC, "widget", 32).is_none());
    assert_eq!(
        indexed_markdown(search_reply(vec![]), DOC, "widget", 32),
        Some(vec![])
    );
}

#[test]
fn a_capped_partial_or_unsafe_search_reply_gives_no_documents() {
    let ok = search_reply(vec![result("docs/a.md")]);
    assert!(indexed_markdown(ok.clone(), DOC, "widget", 32).is_some());
    for (field, value) in [
        ("total", json!(2)),
        ("total", json!(0)),
        ("dropped", json!(1)),
        ("limit_reached", json!("size")),
        ("limit_reached", json!("time")),
        ("outcome", json!("not_indexed")),
        ("query", json!("another")),
    ] {
        let mut reply = ok.clone();
        reply[field] = value;
        assert!(
            indexed_markdown(reply, DOC, "widget", 32).is_none(),
            "{field}"
        );
    }
    let mut not_indexed = search_reply(vec![]);
    not_indexed["outcome"] = json!("not_indexed");
    assert!(indexed_markdown(not_indexed, DOC, "widget", 32).is_none());
    let full_page = search_reply(vec![result("docs/a.md"); 32]);
    assert!(indexed_markdown(full_page, DOC, "widget", 32).is_none());
    let lower_limit = search_reply(vec![result("docs/a.md"); 16]);
    assert!(indexed_markdown(lower_limit, DOC, "widget", 16).is_none());
    let mut missing_total = ok;
    missing_total.as_object_mut().unwrap().remove("total");
    assert!(indexed_markdown(missing_total, DOC, "widget", 32).is_none());

    let mut missing_path = result("docs/a.md");
    missing_path.as_object_mut().unwrap().remove("path");
    let mut number_path = result("docs/a.md");
    number_path["path"] = json!(13);
    for malformed in [
        missing_path,
        number_path,
        result("../b.md"),
        result("docs/ghp_CANARY0123.md"),
    ] {
        let reply = search_reply(vec![result("docs/a.md"), malformed]);
        assert!(indexed_markdown(reply, DOC, "widget", 32).is_none());
    }
}

#[test]
fn credential_looking_text_and_paths_never_appear() {
    let canary = "sk-live-CANARY0123456789";
    let text = format!(
        "# T\n\n## Now\n\nStatus: Accepted\n\n**widget**: {canary}\n\n## Old\n\nSuperseded by now.\n\nThe widget is {canary}.\n"
    );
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
    assert!(
        got.contains(&format!("`{DOC}:{current}` accepted")),
        "{got}"
    );
    assert!(
        got.contains(&format!("`{DOC}:{later}` no status marker")),
        "{got}"
    );

    let elsewhere = "# T\n\n## Notes\n\nStatus: Accepted\n\n## A\n\n**widget**: one.\n\n## B\n\n**widget**: two.\n";
    let tree = worktree(elsewhere);
    assert!(check(tree.path(), elsewhere, &[]).is_none());

    let mixed =
        "# T\n\nStatus: Accepted\n\nStatus: Draft\n\n**widget**: one.\n\n**widget** means two.\n";
    let tree = worktree(mixed);
    assert!(check(tree.path(), mixed, &[]).is_none());
}

#[test]
fn hidden_markdown_is_not_read() {
    let nested = "# T\n\n````\n```\nStatus: Accepted\n**widget**: hidden.\n```\n**widget**: still hidden.\n````\n\n**widget**: shown.\n";
    assert_eq!(sites(nested, "widget"), [line(nested, "shown")]);
    assert!(markers_of(nested).is_empty());
    let commented = "<!--\nStatus: Accepted\n**widget**: hidden.\n-->\n<!-- Status: Draft -->\n**widget**: shown.\n";
    assert_eq!(sites(commented, "widget"), [line(commented, "shown")]);
    assert!(markers_of(commented).is_empty());
    let mixed = "~~~\n```\n**widget**: hidden.\n~~~\n**widget**: shown.\n";
    assert_eq!(sites(mixed, "widget"), [line(mixed, "shown")]);
}

#[test]
fn a_comment_sharing_a_live_line_refuses_the_document() {
    let text = "# T\n\n<!-- Status: Accepted --> Notes follow.\n\n**widget**: a unit.\n\nSee below. <!-- **widget**: hidden. -->\n\n## Two\n\nStatus: Draft\n\n**widget**: two.\n";
    let tree = worktree(text);
    assert!(check(tree.path(), text, &[]).is_none());
    let plain = "# T\n\nNotes follow.\n\n**widget**: a unit.\n\nSee below.\n\n## Two\n\nStatus: Draft\n\n**widget**: two.\n";
    put(tree.path(), DOC, plain);
    let got = check(tree.path(), plain, &[]).unwrap();
    let first = line(plain, "a unit");
    assert!(
        got.contains(&format!("`{DOC}:{first}` no status marker")),
        "{got}"
    );
}

#[test]
fn a_trailing_inline_operand_keeps_a_status_line_whole() {
    let qualified = "# T\n\n## One\n\nStatus: Accepted `pending review`\n\n**widget**: one.\n\n## Two\n\nStatus: Draft\n\n**widget**: two.\n";
    let tree = worktree(qualified);
    let got = check(tree.path(), qualified, &[]);
    assert!(
        got.as_deref().is_none_or(|got| !got.contains("Accepted: ")),
        "{got:?}"
    );
    let bare = qualified.replace(" `pending review`", "");
    put(tree.path(), DOC, &bare);
    let got = check(tree.path(), &bare, &[]).unwrap();
    let one = line(&bare, "one.");
    assert!(got.contains(&format!("Accepted: `{DOC}:{one}`")), "{got}");
}

#[test]
fn indented_or_quoted_examples_cannot_supply_an_accepted_definition() {
    for inert in [
        "    ## Widget\n    Status: Accepted\n    **widget**: example.\n",
        "\t## Widget\n\tStatus: Accepted\n\t**widget**: example.\n",
        "> ## Widget\n> Status: Accepted\n> **widget**: example.\n",
        "> Excerpt from an older version\nStatus: Accepted\n**widget**: example.\n",
        "- > ## Widget\n  > Status: Accepted\n  > **widget**: example.\n",
        "````\n    ````\nStatus: Accepted\n**widget**: example.\n````\n",
        "Preface <!--\nStatus: Accepted\n**widget**: example.\n-->\n",
    ] {
        let doc = format!("# T\n\n{inert}\n## Proposal\n\n{PROPOSAL}");
        let tree = worktree(&doc);
        assert!(check(tree.path(), &doc, &[]).is_none(), "{inert}");
    }

    for quote in ["> Status: Accepted", "`Status: Accepted`"] {
        let doc = format!(
            "# T\n\n## Example\n\n{quote}\n\n**widget**: one.\n\n## Proposal\n\nStatus: Proposed\n\n**widget**: two.\n"
        );
        let tree = worktree(&doc);
        let got = check(tree.path(), &doc, &[]).unwrap();
        assert!(
            got.contains("no status marker") && got.contains("proposed"),
            "{got}"
        );
        assert!(!got.contains("Accepted: "), "{got}");
    }
}

#[test]
fn hidden_html_or_uncertain_front_matter_prevents_a_choice() {
    for prefix in [
        "---\nStatus: Accepted\n**widget**: private metadata.\n---\n",
        "\u{feff}+++\nStatus: Accepted\n**widget**: private metadata.\n+++\n",
        "<div ARIA-HIDDEN=\"true\">\nStatus: Accepted\n**widget**: hidden.\n</div>\n",
        "<div\n    aria-hidden='true'>\nStatus: Accepted\n**widget**: hidden.\n</div>\n",
    ] {
        let doc = format!("{prefix}\n{TERMS}");
        let tree = worktree(&doc);
        assert!(check(tree.path(), &doc, &[]).is_none(), "{prefix}");
    }
}

#[test]
fn an_incidental_heading_or_uncertain_date_cannot_establish_authority() {
    let proposed = "## Proposal\n\nStatus: Proposed\n\n**widget**: two.\n";
    for heading in [
        "## Why widget is deprecated",
        "## Widget",
        "## Widget is deprecated",
    ] {
        let doc =
            format!("# T\n\n{heading}\n\nDecided 2026-11-20\n\nUnrelated notes.\n\n{proposed}");
        let tree = worktree(&doc);
        assert!(check(tree.path(), &doc, &[]).is_none(), "{heading}");
    }
    for suspect in [
        "Decided 20 Nov?",
        "Decided 2026-99-99 — pending review",
        "Decided 2026-11-20 — pending review",
    ] {
        let doc = format!("# T\n\n## Old notes\n\n{suspect}\n\n**widget**: one.\n\n{proposed}");
        let tree = worktree(&doc);
        assert!(check(tree.path(), &doc, &[]).is_none(), "{suspect}");
    }
}

#[test]
fn a_competing_site_with_conflicting_or_uncertain_markers_prevents_a_choice() {
    for conflicting in [
        "Status: Accepted\nStatus: Proposed",
        "Status: Accepted?",
        "Accepted?",
        "Decided on 20 Nov?",
    ] {
        let tree = worktree(TERMS);
        let other = format!(
            "# Competing definition\n\n{conflicting}\n\n**widget**: another proposed scope.\n"
        );
        put(tree.path(), OTHER, &other);
        assert!(
            check(tree.path(), TERMS, &[OTHER]).is_none(),
            "{conflicting}"
        );
    }
}

#[test]
fn line_chunks_and_scoped_markers_spend_the_shared_budget() {
    let wide = "|".repeat(1_000);
    let idle = AtomicBool::new(false);
    let live = StopToken::new(&idle, None);
    let small = ScanBudget::new(
        live,
        ScanLimits {
            matches: 3,
            bytes: 4096,
        },
    );
    assert!(bounded_lines(&wide, &small).is_none());
    let by_bytes = ScanBudget::new(
        live,
        ScanLimits {
            matches: 100,
            bytes: 999,
        },
    );
    assert!(bounded_lines(&wide, &by_bytes).is_none());

    let limits = ScanLimits {
        matches: 100,
        bytes: 10_000,
    };
    let budget = ScanBudget::new(live, limits);
    let hostile = format!(
        "# T\n\nStatus: Accepted\n\n|{}\n\n**widget**: one.\n",
        "|".repeat(4096)
    );
    assert!(bounded_lines(&hostile, &budget).is_none());

    let text = "# T\nStatus: Accepted\nStatus: Accepted\n**widget**: one.\n";
    let setup = ScanBudget::new(live, limits);
    let lines = bounded_lines(text, &setup).unwrap();
    let scan = scan_until(&lines, "widget", &setup, 8, None).unwrap();
    let small = ScanBudget::new(
        live,
        ScanLimits {
            matches: 1,
            bytes: 4096,
        },
    );
    assert!(scan.scoped(4, &small).is_none());
    assert_eq!(scan.scoped(4, &setup), Some(Some((3, Status::Accepted))));
    idle.store(true, std::sync::atomic::Ordering::Relaxed);
    assert!(scan.scoped(4, &setup).is_none());
    assert!(scan_until(&lines, "widget", &setup, 8, None).is_none());

    let stop = AtomicBool::new(false);
    let active = ScanBudget::new(StopToken::new(&stop, None), limits);
    let lines = ["**widget**: one.", "**widget**: two."];
    assert!(scan_until(&lines, "widget", &active, 1, None).is_none());
}

#[test]
fn a_term_outside_the_prose_token_shape_delivers_nothing() {
    let tree = worktree(TERMS);
    let flag = AtomicBool::new(false);
    let budget = ScanBudget::new(
        StopToken::new(&flag, None),
        ScanLimits {
            matches: 64,
            bytes: 1 << 20,
        },
    );
    let shown = Settings {
        style: CitationStyle::Code,
        prefix: false,
        limit: 4096,
    };
    for term in ["wid|get", "widget: x", "wid\u{202e}get"] {
        assert!(
            prepare(tree.path(), &shown, term, &[whole(TERMS)], &[], &budget).is_none(),
            "{term}"
        );
    }
}

#[test]
fn module_source_has_no_evaluation_repository_literals() {
    let source = include_str!("../definitions.rs");
    for word in [
        concat!("muna", "rium"),
        concat!("MUNA", "RIUM"),
        concat!("askthe", "files"),
        concat!("Service", "Wire"),
        "artifact-damage",
    ] {
        assert!(!source.contains(word), "{word}");
    }
}

#[test]
fn dated_decisions_and_status_words_are_a_closed_vocabulary() {
    for marker_line in [
        "Decided 2026-11-20",
        "Decided on 20 Nov 2026.",
        "Decided November 20, 2026",
        "Decided 2024-02-29",
    ] {
        assert_eq!(
            marker(marker_line),
            Some(DeclaredStatus::Clear(Status::Decided)),
            "{marker_line}"
        );
    }
    for invalid in [
        "Decided 20 Nov",
        "Decided on 20 Nov 2026 by the maintainers",
        "Decided 2026-02-29",
        "Decided 2026-04-31",
        "Decided 2026-01-01?",
        "Decided 2026-01-01...",
        "Decided later, see 2026-11-20",
        "Status: maybe",
        "Status: Accepted?",
        "Status: accepted pending review",
    ] {
        assert_eq!(
            marker(invalid),
            Some(DeclaredStatus::Uncertain),
            "{invalid}"
        );
    }
    assert_eq!(
        marker("Status: Deprecated"),
        Some(DeclaredStatus::Clear(Status::Deprecated))
    );
    assert_eq!(
        marker("**Superseded**"),
        Some(DeclaredStatus::Clear(Status::Superseded))
    );
    assert_eq!(marker("We decided to wait"), None);
    assert_eq!(marker("Not decided on 2026-11-20"), None);
}
