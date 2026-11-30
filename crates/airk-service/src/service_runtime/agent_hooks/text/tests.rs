// SPDX-License-Identifier: Apache-2.0

use super::*;
use crate::service_runtime::agent_hooks::budget::{ScanLimits, StopToken};
use std::sync::atomic::AtomicBool;

fn read(
    text: &str,
    range: RangeInclusive<usize>,
    format: TextFormat,
) -> Result<Vec<(usize, &str)>> {
    let flag = AtomicBool::new(false);
    let budget = ScanBudget::new(
        StopToken::new(&flag, None),
        ScanLimits {
            matches: 128,
            bytes: 16 * 1024,
        },
    );
    live_spans(text.as_bytes(), range, format, &budget).map(|spans| {
        spans
            .into_iter()
            .map(|span| (span.line, span.text))
            .collect()
    })
}

#[test]
fn markdown_spans_keep_source_lines_and_exclude_fences_indentation_and_inline_code() {
    let text = concat!(
        "alpha ``hidden ` not a close`` omega\n",
        "````sample\n",
        "concealed\n",
        "```\n",
        "still concealed\n",
        "~~~~\n",
        "wrong character\n",
        "```` trailing text\n",
        "not a closer\n",
        "`````  \n",
        "    indented sample\n",
        "\talso indented\n",
        "visible\n",
    );
    assert_eq!(
        read(text, 1..=13, TextFormat::Markdown).unwrap(),
        [(1, "alpha "), (1, " omega"), (13, "visible")]
    );
    assert_eq!(read(text, 4..=9, TextFormat::Markdown).unwrap(), []);
}

#[test]
fn pairs_of_backslashes_leave_the_following_inline_backtick_live_as_syntax() {
    let text = r"prefix \\`hidden` suffix and \`literal";
    assert_eq!(
        read(text, 1..=1, TextFormat::Markdown).unwrap(),
        [(1, r"prefix \\"), (1, r" suffix and \`literal")]
    );
}

#[test]
fn fence_trailers_and_unmatched_inline_runs_cannot_expose_partial_evidence() {
    let text = "````\nconcealed\n````\u{a0}\nstill concealed\n````\nvisible";
    assert_eq!(
        read(text, 1..=6, TextFormat::Markdown).unwrap(),
        [(6, "visible")]
    );
    assert_eq!(
        read(
            "plain\n``ambiguous fragment\n`still open",
            1..=3,
            TextFormat::Markdown
        ),
        Err(TextError::Unsupported)
    );
}

#[test]
fn nested_list_fences_require_a_clean_matching_closer() {
    let text = "- - ````\n    hidden\n    ```` tail\n    still hidden\n    ````\nafter";
    assert_eq!(
        read(text, 1..=6, TextFormat::Markdown).unwrap(),
        [(6, "after")]
    );
}

#[test]
fn multiline_comments_and_inline_code_can_begin_before_the_read_range() {
    let source = "outside <!-- on line one\nnot visible --> after\n``also\n` hidden``end\n";
    assert_eq!(
        read(source, 2..=4, TextFormat::Markdown).unwrap(),
        [(2, " after"), (4, "end")]
    );
    let html = "<p>first<!-- nested looking <p>\nsecret\n-->last</p>\r\n";
    assert_eq!(
        read(html, 1..=3, TextFormat::Html).unwrap(),
        [(1, "first"), (3, "last")]
    );
}

#[test]
fn dated_document_metadata_is_excluded_and_unclosed_front_matter_refuses() {
    for (source, format) in [
        (
            "\u{feff}---\nstatus: accepted\n...\nbody",
            TextFormat::YamlFrontMatter,
        ),
        (
            "+++\nstatus = \"accepted\"\n+++\nbody",
            TextFormat::TomlFrontMatter,
        ),
        ("---\nstatus: accepted\n---\nbody", TextFormat::Markdown),
    ] {
        assert_eq!(read(source, 2..=4, format).unwrap(), [(4, "body")]);
    }
    assert_eq!(
        read("---\nbody", 1..=2, TextFormat::Markdown),
        Err(TextError::Unsupported)
    );
}

#[test]
fn html_attributes_and_inert_elements_hide_entire_subtrees() {
    let source = concat!(
        "<section><p hidden>flag <b>nested</b></p>plain\n",
        "<div\n ArIa-HIDDEN = ' TRUE '>aria</div>",
        "<span style=\"DISPLAY : NoNe ! important\">styled</span>\n",
        "<i STYLE='VISIBILITY: Hidden'>styled</i>\n",
        "<template>template <span>nested</span></template>\n",
        "<noscript>fallback</noscript><script>if (a < b) alert('script')</script>\n",
        "<style>body { display: none; }</style>\n",
        "<span aria-hidden=false>kept</span></section>",
    );
    assert_eq!(
        read(source, 1..=8, TextFormat::Html).unwrap(),
        [(1, "plain"), (8, "kept")]
    );
    assert_eq!(
        read(source, 1..=8, TextFormat::Markdown).unwrap(),
        [(1, "plain"), (8, "kept")]
    );
}

#[test]
fn visibility_rules_match_whole_css_tokens_and_refuse_ambiguous_declarations() {
    assert_eq!(
        read(
            "<p style='dis play: none; display: none; display: block'>visible</p>",
            1..=1,
            TextFormat::Html
        )
        .unwrap(),
        [(1, "visible")]
    );
    for input in [
        "<p style=\"content:'a;display:none;'\">unsupported</p>",
        "<p style='display: n o n e'>unsupported</p>",
        "<p aria-hidden='true' aria-hidden='false'>unsupported</p>",
    ] {
        assert_eq!(
            read(input, 1..=1, TextFormat::Html),
            Err(TextError::Unsupported)
        );
    }
    let source = "<svg><text display='none' style='display: block'>visible</text><text style='display: none !important; display: block'>suppressed</text></svg>";
    assert_eq!(
        read(source, 1..=1, TextFormat::Svg).unwrap(),
        [(1, "visible")]
    );
}

#[test]
fn svg_nested_visibility_and_self_closing_metadata_do_not_leak() {
    let source = concat!(
        "<?xml version=\"1.0\"?>\n",
        "<svg><g visibility='HiDDen'><text>hidden child</text></g>\n",
        "<g aria-hidden=\"true\"><text>hidden child</text><path/></g>\n",
        "<text display='none'>paint suppressed</text>\n",
        "<text>Visible étiquette</text></svg>",
    );
    assert_eq!(
        read(source, 2..=5, TextFormat::Svg).unwrap(),
        [(5, "Visible étiquette")]
    );
}

#[test]
fn rust_comments_docs_and_escaped_or_raw_literals_are_inert() {
    let source = concat!(
        "/// documentation\n",
        "/*! outer /* inner */ still documentation */ struct Visible;\n",
        "let text = r##\"raw \"# not closed\nraw\"##; use crate::Visible;\n",
        "let byte = b'X'; let value = \"escaped \\\"inside\\\"\";\n",
        "fn reference<'a>(x: &'a str) {} // comment\n",
    );
    assert_eq!(
        read(source, 1..=6, TextFormat::Rust).unwrap(),
        [
            (2, " struct Visible;"),
            (3, "let text = "),
            (4, "; use crate::Visible;"),
            (5, "let byte = "),
            (5, "; let value = "),
            (5, ";"),
            (6, "fn reference<'a>(x: &'a str) {} "),
        ]
    );
}

#[test]
fn c_family_excludes_comments_docstrings_and_ordinary_verbatim_and_raw_literals() {
    let source = concat!(
        "/** hidden */ int kept;\n",
        "str = R\"f(hidden )x\" still hidden)f\"; code();\n",
        "str = @\"hidden \"\"quoted\"\"\"; code();\n",
        "str = \"\"\"\ntriple docstring\n\"\"\"; code(); // trailing\n",
    );
    assert_eq!(
        read(source, 1..=6, TextFormat::CFamily).unwrap(),
        [
            (1, " int kept;"),
            (2, "str = "),
            (2, "; code();"),
            (3, "str = "),
            (3, "; code();"),
            (4, "str = "),
            (6, "; code(); "),
        ]
    );
}

#[test]
fn malformed_markup_and_unsupported_lexical_conventions_refuse() {
    for (source, format) in [
        ("<span hidden>x</div>", TextFormat::Html),
        ("<div hidden/>possible text", TextFormat::Html),
        (
            "<p style='display&#58;none'>uncertain</p>",
            TextFormat::Html,
        ),
        ("// hidden \\\ncontinued", TextFormat::CFamily),
        ("$\"{Expression(\"nested string\")}\"", TextFormat::CFamily),
        ("<!-- unclosed", TextFormat::Markdown),
    ] {
        assert_eq!(
            read(source, 1..=1, format),
            Err(TextError::Unsupported),
            "{source}"
        );
    }
}

#[test]
fn a_pathological_line_or_stopped_scan_returns_no_partial_spans() {
    let source = format!("visible\n{}", "x".repeat(200_000));
    let stop = AtomicBool::new(false);
    let budget = ScanBudget::new(
        StopToken::new(&stop, None),
        ScanLimits {
            matches: 128,
            bytes: 256 * 1024,
        },
    );
    assert_eq!(
        live_spans(source.as_bytes(), 1..=2, TextFormat::Rust, &budget),
        Err(TextError::Limit)
    );
    stop.store(true, std::sync::atomic::Ordering::Relaxed);
    assert_eq!(
        live_spans(source.as_bytes(), 1..=2, TextFormat::Rust, &budget),
        Err(TextError::Stop(Stop::Cancelled))
    );
}

#[test]
fn rejects_invalid_utf8_and_ranges_without_leaking_partial_spans() {
    let stop = AtomicBool::new(false);
    let budget = ScanBudget::new(
        StopToken::new(&stop, None),
        ScanLimits {
            matches: 128,
            bytes: 4096,
        },
    );
    assert_eq!(
        live_spans(b"visible\n/* \xff */code", 1..=1, TextFormat::Rust, &budget),
        Err(TextError::Encoding)
    );
    assert_eq!(
        live_spans(b"visible", 1..=2, TextFormat::Rust, &budget),
        Err(TextError::InvalidRange)
    );
}
