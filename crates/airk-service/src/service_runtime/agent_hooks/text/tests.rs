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
fn code_projection_keeps_literal_shape_and_layout_and_excludes_comments() {
    let flag = AtomicBool::new(false);
    let budget = ScanBudget::new(
        StopToken::new(&flag, None),
        ScanLimits {
            matches: 128,
            bytes: 1024,
        },
    );
    let source = "fn fixture() {\n /* hidden_sink(\"wrong\")\n still hidden */ query(\"read // literal\");\n}\n";
    let projection = code_projection(source, TextFormat::Rust, &budget).unwrap();
    let code = projection.as_str();
    assert!(!code.contains("hidden_sink") && !code.contains("still hidden"));
    assert_eq!(
        code.lines().nth(2).unwrap().trim(),
        "query(\"read // literal\");"
    );
    assert_eq!(code.len(), source.len());
    let call = code.find("query").unwrap();
    assert!(projection.is_structural(&code[call..call + 5]));
    let operand = code.find("read").unwrap();
    assert!(!projection.is_structural(&code[operand..operand + 4]));

    let cs = "f('x', @\"known\");";
    assert_eq!(
        code_projection(cs, TextFormat::CSharp, &budget)
            .unwrap()
            .as_str(),
        cs
    );
    let only_hole = r#"f($"{Borrow()}");"#;
    assert!(code_projection(only_hole, TextFormat::CSharp, &budget).is_none());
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

fn read_structural(text: &str, format: TextFormat) -> StructuralSpans<'_> {
    let flag = AtomicBool::new(false);
    let budget = ScanBudget::new(
        StopToken::new(&flag, None),
        ScanLimits {
            matches: 128,
            bytes: 16 * 1024,
        },
    );
    structural_spans(text.as_bytes(), format, &budget).unwrap()
}

#[test]
fn live_fences_are_typed_operands_and_default_prose_is_identical() {
    for (language, kind) in [
        ("shell", FenceLanguage::Shell),
        ("powershell", FenceLanguage::PowerShell),
        ("ps1", FenceLanguage::Ps1),
        ("bash", FenceLanguage::Bash),
        ("sh", FenceLanguage::Shell),
        ("zsh", FenceLanguage::Shell),
        ("console", FenceLanguage::Shell),
        ("shell-session", FenceLanguage::Shell),
        ("pwsh", FenceLanguage::PowerShell),
        ("bash title=x", FenceLanguage::Bash),
        ("bash\ttitle=x", FenceLanguage::Bash),
        ("output", FenceLanguage::Output),
        ("text", FenceLanguage::Output),
        ("stdout title=x", FenceLanguage::Output),
        ("log", FenceLanguage::Output),
        ("plaintext", FenceLanguage::Output),
        ("result", FenceLanguage::Output),
    ] {
        let text = format!("before\n~~~~{language}\nprepare --check\r\napply\n~~~~\nafter\n");
        let layout = read_structural(&text, TextFormat::Markdown);
        assert_eq!(
            layout.operands,
            [OperandSpan {
                line: 3,
                text: "prepare --check\r\napply\n",
                kind: OperandKind::Fence(kind),
            }]
        );
        let prose: Vec<_> = layout
            .live
            .iter()
            .map(|span| (span.line, span.text))
            .collect();
        assert_eq!(prose, [(1, "before"), (6, "after")]);
        assert_eq!(read(&text, 1..=6, TextFormat::Markdown).unwrap(), prose);
    }
}

#[test]
fn untagged_fences_do_not_supply_typed_shell_operands() {
    let text = "before\n~~~\nprepare --check\n~~~\nafter\n";
    let spans = read_structural(text, TextFormat::Markdown);
    assert!(spans.operands.is_empty());
    assert_eq!(
        spans.live,
        [
            LiveSpan {
                line: 1,
                text: "before"
            },
            LiveSpan {
                line: 5,
                text: "after"
            },
        ]
    );
}

#[test]
fn a_fence_in_hidden_markup_remains_inert() {
    for (open, close) in [("<!--", "-->"), ("<div hidden>", "</div>")] {
        let text =
            format!("before\n{open}\n~~~powershell\nnot an instruction\n~~~\n{close}\nafter");
        let layout = read_structural(&text, TextFormat::Markdown);
        assert!(layout.operands.is_empty());
        assert_eq!(layout.live.len(), 2);
    }
}

#[test]
fn a_short_wrong_or_missing_closer_cannot_return_a_partial_operand() {
    let incomplete = "~~~~bash\none\n~~~\ntwo\n\x60\x60\x60\x60\nthree\n";
    assert!(
        read_structural(incomplete, TextFormat::Markdown)
            .operands
            .is_empty()
    );
    let closed = format!("{incomplete}~~~~~\n");
    let layout = read_structural(&closed, TextFormat::Markdown);
    assert_eq!(
        layout.operands,
        [OperandSpan {
            line: 2,
            text: "one\n~~~\ntwo\n\x60\x60\x60\x60\nthree\n",
            kind: OperandKind::Fence(FenceLanguage::Bash),
        }]
    );
}

#[test]
fn rust_literals_are_separate_from_live_code_and_comment_literals_are_inert() {
    let text = r###"// "unreachable"
let _value = "safe"; /* r#"ignored"# */
let _symbol = '"';
let _raw = r#"// literal
bytes"#;"###;
    let layout = read_structural(text, TextFormat::Rust);
    assert_eq!(
        layout.operands,
        [
            OperandSpan {
                line: 2,
                text: "\"safe\"",
                kind: OperandKind::RustString
            },
            OperandSpan {
                line: 3,
                text: "'\"'",
                kind: OperandKind::RustChar
            },
            OperandSpan {
                line: 4,
                text: "r#\"// literal\nbytes\"#",
                kind: OperandKind::RustString
            },
        ]
    );
    let code: Vec<_> = layout
        .live
        .iter()
        .map(|span| (span.line, span.text))
        .collect();
    assert_eq!(
        code,
        [
            (2, "let _value = "),
            (2, "; "),
            (3, "let _symbol = "),
            (3, ";"),
            (4, "let _raw = "),
            (5, ";")
        ]
    );
    assert_eq!(read(text, 1..=5, TextFormat::Rust).unwrap(), code);
}

#[test]
fn operand_emission_consumes_the_match_budget() {
    let flag = AtomicBool::new(false);
    let bytes = b"~~~~bash\none\n~~~~\n";
    let budget = ScanBudget::new(
        StopToken::new(&flag, None),
        ScanLimits {
            matches: 0,
            bytes: bytes.len(),
        },
    );
    assert!(matches!(
        structural_spans(bytes, TextFormat::Markdown, &budget),
        Err(TextError::Stop(Stop::Limit))
    ));
}

#[test]
fn inline_code_is_typed_by_matching_backtick_runs_in_live_prose() {
    let text = "say \x60\x60tool \x60arg\x60\x60 <!-- \x60hidden\x60 --> and \x60run\x60";
    let layout = read_structural(text, TextFormat::Markdown);
    assert_eq!(
        layout.operands,
        [
            OperandSpan {
                line: 1,
                text: "tool \x60arg",
                kind: OperandKind::InlineCode
            },
            OperandSpan {
                line: 1,
                text: "run",
                kind: OperandKind::InlineCode
            },
        ]
    );
    assert_eq!(
        read(text, 1..=1, TextFormat::Markdown).unwrap(),
        [(1, "say "), (1, " and ")]
    );
}

#[test]
fn csharp_string_bodies_exclude_comment_text_and_interpolation_expressions() {
    let text = r#"// $"hidden{Secret()}"
var regular = "hello\n";
var verbatim = @"quoted ""words""";
var expanded = $"before {Pick("also hidden", new[] { 1, 2 })} after";
var mixed = @$"name {Format("invisible")} size";"#;
    let layout = read_structural(text, TextFormat::CSharp);
    let tokens: Vec<_> = layout
        .operands
        .iter()
        .map(|span| (span.line, span.text, span.kind))
        .collect();
    let kind = |verbatim, interpolated| OperandKind::CSharpString {
        verbatim,
        interpolated,
    };
    assert_eq!(
        tokens,
        [
            (2, r"hello\n", kind(false, false)),
            (3, r#"quoted ""words"""#, kind(true, false)),
            (4, "before ", kind(false, true)),
            (4, " after", kind(false, true)),
            (5, "name ", kind(true, true)),
            (5, " size", kind(true, true)),
        ]
    );
    assert_eq!(
        layout.live.iter().map(|span| span.text).collect::<Vec<_>>(),
        [
            "var regular = ",
            ";",
            "var verbatim = ",
            ";",
            "var expanded = ",
            ";",
            "var mixed = ",
            ";"
        ]
    );
}

fn key(name: &str) -> DataKey {
    DataKey::Key(name.to_owned())
}

#[test]
fn yaml_values_have_nested_paths_and_exclude_comments() {
    let text = "# untouched: bad\nserver:\n  name: 'chosen # inside' # outside\n  retry: 3 # 15\nclient:\n  retry: 5\n";
    let layout = read_structural(text, TextFormat::Yaml);
    assert_eq!(
        layout.values,
        [
            DataValueSpan {
                path: vec![key("server"), key("name")],
                line: 3,
                text: "'chosen # inside'"
            },
            DataValueSpan {
                path: vec![key("server"), key("retry")],
                line: 4,
                text: "3"
            },
            DataValueSpan {
                path: vec![key("client"), key("retry")],
                line: 6,
                text: "5"
            },
        ]
    );
    assert!(layout.live.is_empty() && layout.operands.is_empty());
}

#[test]
fn toml_values_keep_source_locations_for_tables_dotted_keys_and_arrays() {
    let text =
        "# person = 'hidden'\n[feature]\nflags = [1, 2] # [3]\nvalue.one = \"# here\" # there\n";
    let layout = read_structural(text, TextFormat::Toml);
    assert_eq!(
        layout.values,
        [
            DataValueSpan {
                path: vec![key("feature"), key("flags"), DataKey::Index(0)],
                line: 3,
                text: "1"
            },
            DataValueSpan {
                path: vec![key("feature"), key("flags"), DataKey::Index(1)],
                line: 3,
                text: "2"
            },
            DataValueSpan {
                path: vec![key("feature"), key("value"), key("one")],
                line: 4,
                text: "\"# here\""
            },
        ]
    );
}

#[test]
fn json_values_distinguish_a_nested_path_from_a_key_containing_a_dot() {
    let text =
        "{\n \"a.b\": 4,\n \"a\": {\"b\": [\"# plain string\", false]},\n \"empty\": []\n}\n";
    let layout = read_structural(text, TextFormat::Json);
    assert_eq!(
        layout.values,
        [
            DataValueSpan {
                path: vec![key("a.b")],
                line: 2,
                text: "4"
            },
            DataValueSpan {
                path: vec![key("a"), key("b"), DataKey::Index(0)],
                line: 3,
                text: "\"# plain string\""
            },
            DataValueSpan {
                path: vec![key("a"), key("b"), DataKey::Index(1)],
                line: 3,
                text: "false"
            },
            DataValueSpan {
                path: vec![key("empty")],
                line: 4,
                text: "[]"
            },
        ]
    );
}

#[test]
fn ambiguous_or_malformed_structured_input_never_yields_partial_values() {
    for (format, text) in [
        (TextFormat::Yaml, "kind: 2\nkind: 3\n"),
        (TextFormat::Yaml, "kind: |-\n  ambiguous\n"),
        (TextFormat::Toml, "limit = 2\nlimit = 3\n"),
        (TextFormat::Json, "{\"limit\": 2, \"\\u006cimit\": 3}"),
        (TextFormat::Json, "{\"limit\": 2 // no comment syntax\n}"),
        (TextFormat::CSharp, r#"var s = $"before {unfinished(1)"#),
    ] {
        let cancel = AtomicBool::new(false);
        let scan = ScanBudget::new(
            StopToken::new(&cancel, None),
            ScanLimits {
                matches: 100,
                bytes: 1024,
            },
        );
        assert!(matches!(
            structural_spans(text.as_bytes(), format, &scan),
            Err(TextError::Unsupported)
        ));
    }
}

#[test]
fn rust_cfg_masks_literals_and_code_without_changing_live_physical_lines() {
    let source = concat!(
        "fn before() {}\n",
        "# [ cfg(any()) ]\n",
        "pub mod hidden { fn inside() { read(\"excluded\"); } }\n",
        "fn branch() { if cfg!(unix) { read(\"left\"); } else { read(\"right\"); } }\n",
        "fn after() { read(\"kept\"); }\n",
    );
    let flag = AtomicBool::new(false);
    let budget = ScanBudget::new(
        StopToken::new(&flag, None),
        ScanLimits {
            matches: 8192,
            bytes: 16384,
        },
    );
    let spans = structural_spans(source.as_bytes(), TextFormat::Rust, &budget).unwrap();
    assert_eq!(
        spans.live.iter().map(|span| span.line).collect::<Vec<_>>(),
        [1, 5, 5]
    );
    assert_eq!(
        spans.operands,
        [OperandSpan {
            line: 5,
            text: "\"kept\"",
            kind: OperandKind::RustString
        }]
    );
    assert!(
        live_spans(source.as_bytes(), 3..=4, TextFormat::Rust, &budget)
            .unwrap()
            .is_empty()
    );
    let unrelated = "fn active() { read(\"#[cfg(any())]\"); } // cfg!(any())";
    assert!(
        !live_spans(unrelated.as_bytes(), 1..=1, TextFormat::Rust, &budget)
            .unwrap()
            .is_empty()
    );
}

#[test]
fn csharp_conditional_regions_hide_every_branch_and_keep_ordinary_sources() {
    let source = concat!(
        "class Fixture {\n",
        "  #if FEATURE\n",
        "  void A() { Read(\"first\"); }\n",
        "    #if SECONDARY\n",
        "    void B() { Read(\"nested\"); }\n",
        "    #endif\n",
        "  #elif OTHER\n",
        "  void C() { Read(\"other\"); }\n",
        "  #else // no evaluation\n",
        "  void D() { Read(\"fallback\"); }\n",
        "  #endif\n",
        "  void Active() { Read(\"kept\"); }\n",
        "}\n",
    );
    let flag = AtomicBool::new(false);
    let budget = ScanBudget::new(
        StopToken::new(&flag, None),
        ScanLimits {
            matches: 8192,
            bytes: 16384,
        },
    );
    let spans = structural_spans(source.as_bytes(), TextFormat::CSharp, &budget).unwrap();
    assert_eq!(
        spans.live.iter().map(|span| span.line).collect::<Vec<_>>(),
        [1, 12, 12, 13]
    );
    assert_eq!(
        spans.operands,
        [OperandSpan {
            line: 12,
            text: "kept",
            kind: OperandKind::CSharpString {
                verbatim: false,
                interpolated: false
            },
        }]
    );
    let literal = "var text = @\"\n#if FEATURE\n\";\nvar active = 1;";
    assert_eq!(
        structural_spans(literal.as_bytes(), TextFormat::CSharp, &budget)
            .unwrap()
            .operands
            .len(),
        1
    );
    for malformed in [
        "#if A\nvar a = 0;",
        "#else\nvar a = 0;",
        "#if A\n#else\n#elif B\n#endif",
        "#if A\n/*\n#endif\n*/\n#endif\nvar a = 0;",
    ] {
        assert!(
            matches!(
                structural_spans(malformed.as_bytes(), TextFormat::CSharp, &budget),
                Err(TextError::Unsupported)
            ),
            "{malformed}"
        );
    }
}
