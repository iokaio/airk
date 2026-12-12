// SPDX-License-Identifier: Apache-2.0
//! Synthetic page and SVG fixtures for A54. Test the source operands rather than a
//! computed accessible name.
use super::*;
use crate::service_runtime::agent_hooks::budget::StopToken;
use airk_core::agent_assist::hook::line_sha256;
use std::sync::atomic::AtomicBool;

const PAGE: &str = "docs/perf.md";
const SVG: &str = "docs/images/chart.svg";
const INLINE: &str = "docs/inline.html";
const LABEL: &str = "Bar chart of mean call cost in 2.0 and 3.0; 3.0 is faster in every one.";
const ALT: &str = "Call cost, 2.0 versus 3.0";
const CANARY: &str = "sk-live-CANARY0123456789";

fn svg_source(label: &str) -> String {
    format!(
        "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"900\" height=\"400\" role=\"img\" aria-label=\"{label}\">\n  <rect x=\"0\" y=\"0\" width=\"900\" height=\"400\"/>\n  <text x=\"40\" y=\"44\">Call cost: 2.0 vs 3.0</text>\n  <text x=\"40\" y=\"68\">Mean microseconds per call on one machine, same suite. Lower is better.</text>\n</svg>\n"
    )
}

fn page_source(alt: &str) -> String {
    format!(
        "# Performance\n\n![{alt}](images/chart.svg)\n\n## The numbers\n\nMeans are microseconds per call.\n"
    )
}

fn wording() -> Wording {
    Wording {
        full: false,
        prefix: true,
        wiki: false,
        max_bytes: 4096,
    }
}

fn put(root: &Path, path: &str, text: &str) {
    let path = root.join(path);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, text).unwrap();
}

fn worktree() -> tempfile::TempDir {
    let root = airk_host::test_support::tempdir().unwrap();
    put(root.path(), SVG, &svg_source(LABEL));
    put(root.path(), PAGE, &page_source(ALT));
    root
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

fn whole(path: &str, text: &str) -> Observation {
    observed(path, text, 1, text.lines().count() as u32)
}

fn prepare_with(
    root: &Path,
    returned: &[Observation],
    pages: &[String],
    cancel: &AtomicBool,
) -> Option<String> {
    let request = Request {
        returned,
        pages,
        wording: wording(),
    };
    let scan = ScanBudget::new(StopToken::new(cancel, None), SCAN);
    prepare(root, &request, &scan).map(VerifiedFact::into_text)
}

fn budget() -> ScanBudget<'static> {
    static CANCEL: AtomicBool = AtomicBool::new(false);
    ScanBudget::new(StopToken::new(&CANCEL, None), SCAN)
}

fn run(root: &Path, returned: &[Observation], pages: &[String]) -> Option<String> {
    prepare_with(root, returned, pages, &AtomicBool::new(false))
}

fn root_of(svg: &str) -> Option<Root> {
    let cancel = AtomicBool::new(false);
    let scan = ScanBudget::new(StopToken::new(&cancel, None), SCAN);
    svg_root(svg, &scan)
}

fn embedded_expectation() -> String {
    [
        "Accessibility evidence (AIRK, read from the working folder), from source only:".to_owned(),
        format!(
            "- `{PAGE}:3` embeds `{SVG}` as an image (Markdown ![alt](src)); alt text present, {} characters.",
            ALT.chars().count()
        ),
        format!(
            "- For reference, the SVG root at `{SVG}:1` has role img, aria-label at `{SVG}:1` ({} characters), no <title>, no <desc>.",
            LABEL.chars().count()
        ),
        "- A rendered check is needed to confirm.".to_owned(),
    ]
    .join("\n")
}

#[test]
fn positive_page_reports_embedding_and_root_metadata() {
    let tree = worktree();
    let page = page_source(ALT);
    assert_eq!(
        run(tree.path(), &[observed(PAGE, &page, 1, 5)], &[]).unwrap(),
        embedded_expectation()
    );
}

#[test]
fn positive_svg_read_finds_the_embedding_page() {
    let tree = worktree();
    let svg = svg_source(LABEL);
    assert_eq!(
        run(tree.path(), &[whole(SVG, &svg)], &[PAGE.to_owned()]).unwrap(),
        embedded_expectation()
    );
}

#[test]
fn an_inlined_svg_reports_its_aria_label_source() {
    let tree = worktree();
    let html = format!(
        "<html><body>\n<h1>Performance</h1>\n{}</body></html>\n",
        svg_source(LABEL)
    );
    put(tree.path(), INLINE, &html);
    let got = run(tree.path(), &[whole(INLINE, &html)], &[]).unwrap();
    assert!(
        got.contains(&format!(
            "- Inlined SVG: the SVG root at `{INLINE}:3` has role img, aria-label at `{INLINE}:3`"
        )),
        "{got}"
    );
    assert!(!got.contains("is the accessible name"), "{got}");
    assert!(
        got.ends_with("- A rendered check is needed to confirm."),
        "{got}"
    );
}

#[test]
fn absent_alt_and_html_img_forms_are_reported() {
    let tree = worktree();
    let page = page_source("");
    put(tree.path(), PAGE, &page);
    let got = run(tree.path(), &[observed(PAGE, &page, 1, 5)], &[]).unwrap();
    assert!(got.contains("alt text absent."), "{got}");

    let html = "<p>\n<img src=\"images/chart.svg\" alt=\"Short\">\n</p>\n";
    put(tree.path(), "docs/page.html", html);
    let got = run(tree.path(), &[whole("docs/page.html", html)], &[]).unwrap();
    assert!(got.contains("`docs/page.html:2` embeds `docs/images/chart.svg` as an image (<img>); alt text present, 5 characters."), "{got}");
    // A multi-line <img> tag is still one embedding.
    let split = "<p>\n<img\n  src=\"images/chart.svg\"\n  alt=\"Short\">\n</p>\n";
    put(tree.path(), "docs/page.html", split);
    let got = run(tree.path(), &[whole("docs/page.html", split)], &[]).unwrap();
    assert!(
        got.contains("`docs/page.html:2` embeds `docs/images/chart.svg` as an image (<img>)"),
        "{got}"
    );
}

// Review item 1: when the markup can take the name from elsewhere, nothing is attributed.
#[test]
fn another_name_source_refuses_the_attribution() {
    let tree = worktree();
    for tag in [
        "<img src=\"images/chart.svg\" alt=\"Short\" aria-labelledby=\"heading\">",
        "<img src=\"images/chart.svg\" alt=\"Short\" aria-label=\"Other\">",
        "<img src=\"images/chart.svg\" alt=\"Short\" title=\"Other\">",
    ] {
        let html = format!("<h2 id=\"heading\">Cost</h2>\n{tag}\n");
        put(tree.path(), "docs/page.html", &html);
        assert!(
            run(tree.path(), &[whole("docs/page.html", &html)], &[]).is_none(),
            "{tag}"
        );
    }
    let labelled = svg_source(LABEL).replace("role=\"img\"", "role=\"img\" aria-labelledby=\"t\"");
    let html = format!("<html><body>\n{labelled}</body></html>\n");
    put(tree.path(), INLINE, &html);
    assert!(run(tree.path(), &[whole(INLINE, &html)], &[]).is_none());
}

// Review item 2: examples in code or comments are not embeddings, and every inline SVG counts.
#[test]
fn code_and_comments_are_not_markup() {
    let tree = worktree();
    let fenced = "# Guide\n\n```markdown\n![Example](images/chart.svg)\n```\n\nUse `<img src=\"images/chart.svg\">` in pages.\n\n<!-- <img src=\"images/chart.svg\" alt=\"x\"> -->\n";
    put(tree.path(), PAGE, fenced);
    assert!(run(tree.path(), &[whole(PAGE, fenced)], &[]).is_none());

    let commented = format!(
        "<html><body>\n<!-- {} -->\n</body></html>\n",
        svg_source(LABEL)
    );
    put(tree.path(), INLINE, &commented);
    assert!(run(tree.path(), &[whole(INLINE, &commented)], &[]).is_none());

    let two = format!(
        "<html><body>\n{}{}</body></html>\n",
        svg_source(LABEL),
        svg_source("Second")
    );
    put(tree.path(), INLINE, &two);
    assert!(run(tree.path(), &[whole(INLINE, &two)], &[]).is_none());
}

// Review item 3: attributes are parsed with their quotes, and only direct children of the root
// count as its title and description.
#[test]
fn roots_attributes_and_children_are_parsed_structurally() {
    let svg = "<svg\n  role=\"img\"\n  data-note=\"aria-label='decoy' > not the end\"\n  aria-labelledby=\"t\"\n  aria-label='Short'>\n  <g><title>Nested</title></g>\n  <title id=\"t\">T</title>\n  <desc>D</desc>\n</svg>\n";
    let root = root_of(svg).unwrap();
    assert_eq!(root.line, 1);
    assert_eq!(root.role.as_deref(), Some("img"));
    assert_eq!(root.label, Some((5, 5)));
    assert!(root.labelledby);
    assert_eq!((root.title, root.desc), (Some(7), Some(8)));
    let bare = root_of("<svg role=\"img\">\n  <g><title>Nested</title></g>\n</svg>\n").unwrap();
    assert_eq!((bare.label, bare.title), (None, None));
    assert!(root_of("<svg role=\"img\" aria-label=\"never closed\n").is_none());
    assert!(root_of("<svg role=\"img\">\n<title>T</title>\n").is_none());
    let found = read_page(
        "See ![a b](x.svg \"title\") and <img alt=\"\" src=\"y.png\">.",
        PAGE,
        &budget(),
    )
    .unwrap()
    .images;
    assert_eq!(found.len(), 2);
    assert_eq!(
        (found[0].markdown, found[0].alt, found[0].src.as_str()),
        (true, Some(3), "x.svg")
    );
    assert_eq!(
        (found[1].markdown, found[1].alt, found[1].src.as_str()),
        (false, None, "y.png")
    );
    assert!(read_page("<img src=\"x.svg\" alt=\"unterminated", PAGE, &budget()).is_none());
    assert!(root_of("<svg></svg><svg aria-label=\"sibling\"></svg>").is_none());
}

#[test]
fn public_control_without_an_image_or_an_embedding_page_delivers_nothing() {
    let tree = worktree();
    let plain = "# Performance\n\nMeans are microseconds per call.\n";
    put(tree.path(), PAGE, plain);
    assert!(run(tree.path(), &[whole(PAGE, plain)], &[]).is_none());
    let svg = svg_source(LABEL);
    assert!(run(tree.path(), &[whole(SVG, &svg)], &[]).is_none());
    assert!(run(tree.path(), &[whole(SVG, &svg)], &[PAGE.to_owned()]).is_none());
}

#[test]
fn disabled_switch_or_missing_request_admits_nothing() {
    let returned = [whole(PAGE, &page_source(ALT))];
    let mut settings = AssistSettings::default();
    assert!(!settings.fact_rendered_accessibility);
    assert!(!admitted(&settings, true, &returned));
    settings.fact_rendered_accessibility = true;
    assert!(admitted(&settings, true, &returned));
    assert!(!admitted(&settings, false, &returned));
    assert!(admitted(&settings, true, &[whole(SVG, &svg_source(LABEL))]));
    assert!(!admitted(
        &settings,
        true,
        &[observed("src/lib.rs", "fn x() {}\n", 1, 1)]
    ));
}

#[test]
fn unusable_evidence_fails_open() {
    let tree = worktree();
    let stale = observed(PAGE, &"x\n".repeat(6), 1, 5);
    assert!(run(tree.path(), &[stale], &[]).is_none());
    std::fs::remove_file(tree.path().join(SVG)).unwrap();
    let page = page_source(ALT);
    assert!(run(tree.path(), &[observed(PAGE, &page, 1, 5)], &[]).is_none());
    let tree = worktree();
    assert!(
        prepare_with(
            tree.path(),
            &[observed(PAGE, &page, 1, 5)],
            &[],
            &AtomicBool::new(true)
        )
        .is_none()
    );
}

#[test]
fn over_bound_images_pages_and_files_deliver_nothing() {
    let tree = worktree();
    let many: String = (0..5)
        .map(|n| format!("![chart {n}](images/chart.svg)\n"))
        .collect();
    put(tree.path(), PAGE, &many);
    assert!(run(tree.path(), &[whole(PAGE, &many)], &[]).is_none());

    let tree = worktree();
    let pages: Vec<String> = (0..7).map(|n| format!("docs/p{n}.md")).collect();
    for path in &pages {
        put(tree.path(), path, "![x](images/chart.svg)\n");
    }
    assert!(run(tree.path(), &[whole(SVG, &svg_source(LABEL))], &pages).is_none());

    let tree = worktree();
    let huge = format!(
        "{}<!--{}-->\n",
        svg_source(LABEL),
        "x".repeat(MAX_DOC_BYTES as usize)
    );
    put(tree.path(), SVG, &huge);
    let page = page_source(ALT);
    assert!(run(tree.path(), &[observed(PAGE, &page, 1, 5)], &[]).is_none());
}

// Review item 4: no rendered role, path or text bypasses the shared guard.
#[test]
fn label_alt_role_path_and_secret_text_never_appear() {
    let tree = worktree();
    put(tree.path(), SVG, &svg_source(&format!("Chart {CANARY}")));
    let page = page_source(&format!("Chart {CANARY}"));
    put(tree.path(), PAGE, &page);
    let got = run(tree.path(), &[observed(PAGE, &page, 1, 5)], &[]).unwrap();
    for hidden in [
        CANARY,
        "CANARY",
        "sk-",
        "Chart ",
        "Bar chart",
        "Call cost",
        "faster",
        "Lower is better",
    ] {
        assert!(!got.contains(hidden), "{hidden}: {got}");
    }
    for claim in ["clipped", "overlap", "cut off", "contrast"] {
        assert!(!got.contains(claim), "{claim}: {got}");
    }

    let tree = worktree();
    put(
        tree.path(),
        SVG,
        &svg_source(LABEL).replace("role=\"img\"", &format!("role=\"{CANARY}\"")),
    );
    let got = run(tree.path(), &[observed(PAGE, &page_source(ALT), 1, 5)], &[]);
    assert!(
        got.as_deref().is_none_or(|text| !text.contains("CANARY")),
        "{got:?}"
    );

    let tree = worktree();
    let png = format!("# Page\n\n![Chart](images/{CANARY}.png)\n");
    put(tree.path(), PAGE, &png);
    let got = run(tree.path(), &[whole(PAGE, &png)], &[]).unwrap();
    assert!(!got.contains("CANARY"), "{got}");
    assert!(
        got.contains(
            "embeds an image file (Markdown ![alt](src)); alt text present, 5 characters."
        ),
        "{got}"
    );
}

#[test]
fn sources_have_no_evaluation_repository_literals() {
    let words = [
        ["Service", "Wire"].concat(),
        ["muna", "rium"].concat(),
        ["askthe", "files"].concat(),
        ["performance", ".svg"].concat(),
        ["Steady", "-state"].concat(),
    ];
    for source in [
        include_str!("../accessibility.rs"),
        include_str!("tests.rs"),
    ] {
        for word in &words {
            assert!(!source.contains(word.as_str()), "{word}");
        }
    }
}

// Re-review item 1: code spans of any backtick count, unmatched spans and inert containers are
// not rendered markup.
#[test]
fn inert_markup_is_never_an_image() {
    for page in [
        "# Guide\n\nUse ``![example](images/chart.svg)`` in pages.\n",
        "# Guide\n\nAn unmatched `` tick and ![x](images/chart.svg) here.\n",
        "# Guide\n\n````markdown\n```\n![x](images/chart.svg)\n````\n",
    ] {
        let tree = worktree();
        put(tree.path(), PAGE, page);
        assert!(
            run(tree.path(), &[whole(PAGE, page)], &[]).is_none(),
            "{page}"
        );
    }
    let tree = worktree();
    let html =
        "<template>\n<img src=\"images/chart.svg\" alt=\"Example\">\n</template>\n<p>Text</p>\n";
    put(tree.path(), "docs/page.html", html);
    assert!(run(tree.path(), &[whole("docs/page.html", html)], &[]).is_none());
}

// Re-review item 2: a hidden image or SVG never receives an accessible-name statement.
#[test]
fn hidden_elements_get_no_name() {
    let tree = worktree();
    let hidden = svg_source(LABEL).replace("role=\"img\"", "role=\"img\" aria-hidden=\"true\"");
    let html = format!("<html><body>\n{hidden}</body></html>\n");
    put(tree.path(), INLINE, &html);
    assert!(run(tree.path(), &[whole(INLINE, &html)], &[]).is_none());
    for tag in [
        "<img hidden src=\"images/chart.svg\" alt=\"Costs\">",
        "<img src=\"images/chart.svg\" alt=\"Costs\" style=\"display: none\">",
    ] {
        let html = format!("<p>\n{tag}\n</p>\n");
        put(tree.path(), "docs/page.html", &html);
        assert!(
            run(tree.path(), &[whole("docs/page.html", &html)], &[]).is_none(),
            "{tag}"
        );
    }
}

// Re-review item 3: a base URL or image selection refuses before an SVG is bound.
#[test]
fn base_urls_and_image_selection_refuse() {
    let tree = worktree();
    for html in [
        "<head><base href=\"variants/\"></head>\n<img src=\"images/chart.svg\" alt=\"Costs\">\n",
        "<p>\n<img src=\"images/chart.svg\" srcset=\"images/other.svg 2x\" alt=\"Costs\">\n</p>\n",
        "<picture>\n<source srcset=\"images/other.svg\">\n<img src=\"images/chart.svg\" alt=\"Costs\">\n</picture>\n",
    ] {
        put(tree.path(), "docs/page.html", html);
        assert!(
            run(tree.path(), &[whole("docs/page.html", html)], &[]).is_none(),
            "{html}"
        );
    }
}

// Re-review item 4: only a closed role set is rendered.
#[test]
fn only_known_roles_are_rendered() {
    let tree = worktree();
    put(
        tree.path(),
        SVG,
        &svg_source(LABEL).replace("role=\"img\"", "role=\"internalReviewAlias\""),
    );
    assert!(run(tree.path(), &[observed(PAGE, &page_source(ALT), 1, 5)], &[]).is_none());
    put(
        tree.path(),
        SVG,
        &svg_source(LABEL).replace("role=\"img\"", "role=\"presentation\""),
    );
    assert!(run(tree.path(), &[observed(PAGE, &page_source(ALT), 1, 5)], &[]).is_none());
    put(
        tree.path(),
        SVG,
        &svg_source(LABEL).replace("role=\"img\"", "role=\"graphics-document\""),
    );
    let got = run(tree.path(), &[observed(PAGE, &page_source(ALT), 1, 5)], &[]).unwrap();
    assert!(got.contains("has role graphics-document,"), "{got}");
}

// Re-review item 5: page scans stop at the first match over the bound, in linear time.
#[test]
fn page_scans_stop_at_their_bound() {
    let scan = budget();
    let many: String = (0..2000).map(|n| format!("![{n}](x{n}.svg)\n")).collect();
    let started = std::time::Instant::now();
    assert!(read_page(&many, PAGE, &scan).is_none());
    let svgs = "<svg></svg>\n".repeat(2000);
    assert!(read_page(&svgs, INLINE, &budget()).is_none());
    assert!(
        started.elapsed() < std::time::Duration::from_secs(5),
        "{:?}",
        started.elapsed()
    );
    let tree = worktree();
    put(tree.path(), PAGE, &many);
    assert!(run(tree.path(), &[whole(PAGE, &many)], &[]).is_none());
}

// Re-review item 6: an incomplete index reply refuses.
#[test]
fn incomplete_search_replies_refuse() {
    let hit = |path: &str| json!({ "path": path, "line": 1, "kind": "text", "role": "document", "live": "current" });
    let reply = |results: serde_json::Value, total: u64, dropped: u64, limit: Option<&str>| {
        let mut value = json!({
            "schema": FIND_SCHEMA,
            "query": "chart.svg",
            "revision": "1",
            "outcome": "found",
            "results": results,
            "total": total,
            "dropped": dropped,
        });
        if let Some(limit) = limit {
            value["limit_reached"] = json!(limit);
        }
        value
    };
    let results = json!([hit("docs/a.md"), hit("docs/b.html")]);
    let mut scoped = reply(results.clone(), 2, 0, None);
    scoped["read_scope"] = json!("working_folder");
    scoped["request_id"] = json!("synthetic-search");
    scoped["scope_observation"] = json!({"mismatches": []});
    assert_eq!(
        indexed_pages(scoped, SVG, MAX_PAGES, is_page, &budget()).unwrap(),
        ["docs/a.md", "docs/b.html"]
    );
    for reply in [
        reply(results.clone(), 7, 0, None),
        reply(results.clone(), 2, 1, None),
        reply(results, 2, 0, Some("time")),
        json!({ "results": [], "total": 0, "dropped": 0 }),
    ] {
        assert!(indexed_pages(reply, SVG, MAX_PAGES, is_page, &budget()).is_none());
    }
}

#[test]
fn a_comment_gap_cannot_make_an_embedded_image() {
    let page = "# Overview\n\n![An example<!-- history -->](images/chart.svg)\n";
    let tree = worktree();
    put(tree.path(), PAGE, page);
    assert!(run(tree.path(), &[whole(PAGE, page)], &[]).is_none());
}

#[test]
fn metadata_text_does_not_supply_markdown_images() {
    let body = "<svg role=\"img\"><title>![Example](images/decoy.svg)</title></svg>";
    let page = read_page(body, PAGE, &budget()).unwrap();
    assert!(page.images.is_empty());
    assert!(page.inline.unwrap().title.is_some());
}

#[test]
fn protected_audience_and_undecoded_text_operands_refuse() {
    let tree = worktree();
    let page = format!("---\naudience: internal\n---\n{}", page_source(ALT));
    put(tree.path(), PAGE, &page);
    assert!(run(tree.path(), &[whole(PAGE, &page)], &[]).is_none());
    assert!(root_of("<svg aria-label=\"Costs &amp; benefits\"></svg>").is_none());
}

// The dispatcher holds only a box, so this case cannot grow the shared future.
#[test]
fn n39_keeps_its_hook_future_out_of_the_shared_stack_frame() {
    fn inline_bytes<F: std::future::Future>(
        _: impl FnOnce(&'static Context<'static>) -> F,
    ) -> usize {
        std::mem::size_of::<F>()
    }
    assert_eq!(
        inline_bytes(|cx| after_read(cx, "", "", &[], Instant::now())),
        std::mem::size_of::<usize>()
    );
}
