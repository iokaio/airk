// SPDX-License-Identifier: Apache-2.0

use super::*;
use crate::service_runtime::agent_hooks::budget::{ScanLimits, StopToken};
use std::sync::atomic::AtomicBool;

const LIMITS: ScanLimits = ScanLimits {
    matches: 200_000,
    bytes: 1024 * 1024,
};

fn scan(input: &str, format: TextFormat) -> Result<StructuralSpans<'_>> {
    let cancelled = AtomicBool::new(false);
    let budget = ScanBudget::new(StopToken::new(&cancelled, None), LIMITS);
    structural_spans(input.as_bytes(), format, &budget)
}

fn keys(words: &[&str]) -> Vec<DataKey> {
    words
        .iter()
        .map(|word| DataKey::Key((*word).into()))
        .collect()
}

#[test]
fn yaml_block_sequences_bind_steps_and_folded_operands_to_their_paths() {
    let input = concat!(
        "jobs:\n",
        "  compile:\n",
        "    runs-on: farm-x64 # fake: other\n",
        "    steps:\n",
        "    - run: cargo test # - run: do-not-use\n",
        "      name: quick\n",
        "    - name: full\n",
        "      run: >-\n",
        "        cargo test\n",
        "        --locked\n",
        "    matrix:\n",
        "      host: [farm-x64, farm-arm]\n",
    );
    let result = scan(input, TextFormat::YamlSequences).unwrap();
    let mut command = keys(&["jobs", "compile", "steps"]);
    command.extend([DataKey::Index(0), DataKey::Key("run".into())]);
    assert!(result.values.contains(&DataValueSpan {
        path: command.clone(),
        line: 5,
        text: "cargo test"
    }));
    command[3] = DataKey::Index(1);
    assert_eq!(
        result.folded,
        [DataValueSpan {
            path: command,
            line: 9,
            text: "cargo test\n        --locked",
        }]
    );
    let mut runner = keys(&["jobs", "compile", "matrix", "host"]);
    runner.push(DataKey::Index(1));
    assert!(result.values.contains(&DataValueSpan {
        path: runner,
        line: 12,
        text: "farm-arm"
    }));
    assert!(
        result
            .values
            .iter()
            .all(|v| !v.text.contains("do-not-use") && !v.text.contains("fake:"))
    );
    assert!(matches!(
        scan(input, TextFormat::Yaml),
        Err(TextError::Unsupported)
    ));
}

#[test]
fn unsupported_or_over_bound_yaml_returns_no_partial_results() {
    for input in [
        "steps:\n- &ready {run: make}\n",
        "steps:\n- - compact nested item\n",
        "steps:\n- run: - compact nested item\n",
        "steps:\n- *ready\n",
        "steps:\n- {run: make}\n",
        "steps:\n- [a, [b]]\n",
        "steps:\n- run: make\n  run: other\n",
        "steps:\n- run: >\n    make\n\n    --locked\n",
        "steps:\n- run: make\n wrong: misplaced\n",
        "steps:\n- run: make\n---\nsteps:\n- run: other\n",
    ] {
        assert!(
            matches!(
                scan(input, TextFormat::YamlSequences),
                Err(TextError::Unsupported)
            ),
            "{input}"
        );
    }
    let too_many = format!("steps:\n{}", "- run: make\n".repeat(257));
    assert!(matches!(
        scan(&too_many, TextFormat::YamlSequences),
        Err(TextError::Limit)
    ));
    let mut deep = String::new();
    for depth in 0..65 {
        deep.push_str(&" ".repeat(depth));
        deep.push_str("layer:\n");
    }
    deep.push_str(&" ".repeat(65));
    deep.push_str("x: leaf\n");
    assert!(matches!(
        scan(&deep, TextFormat::YamlSequences),
        Err(TextError::Limit)
    ));
}

#[test]
fn xml_attributes_and_values_bind_to_the_correct_repeated_element() {
    let input = concat!(
        "<?xml version=\"1.0\"?>\n",
        "<Project Sdk=\"Example.Sdk\">\n",
        "  <!-- <PropertyGroup Condition='never'/> -->\n",
        "  <PropertyGroup Condition=\"'$(OS)' == 'Windows_NT'\">\n",
        "    <TargetFramework>net8.0</TargetFramework>\n",
        "  </PropertyGroup>\n",
        "  <PropertyGroup Condition=\"'$(OS)' != 'Windows_NT'\">\n",
        "    <TargetFramework>net9.0</TargetFramework>\n",
        "    <Nested />\n",
        "  </PropertyGroup>\n",
        "</Project>\n",
    );
    let out = scan(input, TextFormat::Xml).unwrap();
    let group = |child| {
        vec![
            XmlSegment {
                name: "Project",
                child: 0,
            },
            XmlSegment {
                name: "PropertyGroup",
                child,
            },
        ]
    };
    assert_eq!(out.elements.len(), 6);
    assert_eq!(out.elements[1].path, group(0));
    assert_eq!(out.elements[1].line, 4);
    assert_eq!(
        out.elements[1].attributes,
        [XmlAttributeSpan {
            name: "Condition",
            text: "'$(OS)' == 'Windows_NT'"
        }]
    );
    assert_eq!(out.elements[3].path, group(1));
    assert_eq!(out.elements[3].line, 7);
    assert_eq!(
        out.elements[3].attributes,
        [XmlAttributeSpan {
            name: "Condition",
            text: "'$(OS)' != 'Windows_NT'"
        }]
    );
    let mut target = group(1);
    target.push(XmlSegment {
        name: "TargetFramework",
        child: 0,
    });
    assert_eq!(out.elements[4].path, target);
    assert_eq!(
        out.elements[4].value,
        Some(LiveSpan {
            line: 8,
            text: "net9.0"
        })
    );
    assert!(out.live.is_empty());
}

#[test]
fn xml_refuses_unpaired_ambiguous_or_unbounded_data() {
    for input in [
        "<root value='a' value='b'/>",
        "<root value=a/>",
        "<root flag />",
        "<root value='&clone;'/>",
        "<root><child/></other>",
        "<root/><second/>",
        "<root>literal<child/></root>",
        "<root><![CDATA[value]]></root>",
        "<!DOCTYPE root SYSTEM 'file:///example'>\n<root/>",
        "<ns:root/>",
    ] {
        assert!(
            matches!(scan(input, TextFormat::Xml), Err(TextError::Unsupported)),
            "{input}"
        );
    }
    let too_deep = "<p>".repeat(65) + &"</p>".repeat(65);
    assert!(matches!(
        scan(&too_deep, TextFormat::Xml),
        Err(TextError::Limit)
    ));
}

#[test]
fn markdown_and_prose_views_filter_html_code_without_changing_html_spans() {
    let source = "before <code>literal</code> after\n<pre>\n<code>nested</code>\n</pre>\nfinal";
    let html = [
        LiveSpan {
            line: 1,
            text: "before ",
        },
        LiveSpan {
            line: 1,
            text: "literal",
        },
        LiveSpan {
            line: 1,
            text: " after",
        },
        LiveSpan {
            line: 3,
            text: "nested",
        },
        LiveSpan {
            line: 5,
            text: "final",
        },
    ];
    let filtered = [
        LiveSpan {
            line: 1,
            text: "before ",
        },
        LiveSpan {
            line: 1,
            text: " after",
        },
        LiveSpan {
            line: 5,
            text: "final",
        },
    ];
    let flag = AtomicBool::new(false);
    let budget = ScanBudget::new(StopToken::new(&flag, None), LIMITS);
    // Both Markdown views mask HTML code. The HTML-specific view still reads its contents.
    assert_eq!(
        live_spans(source.as_bytes(), 1..=5, TextFormat::Markdown, &budget).unwrap(),
        filtered
    );
    assert_eq!(
        live_spans(source.as_bytes(), 1..=5, TextFormat::MarkdownProse, &budget).unwrap(),
        filtered
    );
    let markdown = scan(source, TextFormat::Markdown).unwrap();
    assert_eq!(markdown.live, filtered);
    assert!(
        markdown.operands.is_empty()
            && markdown.values.is_empty()
            && markdown.folded.is_empty()
            && markdown.elements.is_empty()
            && markdown.markup.is_empty()
            && !markdown.markup_comments
    );
    assert_eq!(scan(source, TextFormat::Html).unwrap().live, html);

    let mapping = "gate:\n  status: 'ready' # untouched\n";
    let data = [DataValueSpan {
        path: keys(&["gate", "status"]),
        line: 2,
        text: "'ready'",
    }];
    assert_eq!(scan(mapping, TextFormat::Yaml).unwrap().values, data);
    assert_eq!(
        scan(mapping, TextFormat::YamlSequences).unwrap().values,
        data
    );
}

fn assert_markdown_element_inert(tag: &str) {
    for format in [TextFormat::Markdown, TextFormat::MarkdownProse] {
        for body in [
            "# Hidden heading",
            "```bash\nhidden command\n```",
            "Hidden `operand`",
        ] {
            let source = format!("<{tag}>\n{body}\n</{tag}>");
            let spans = scan(&source, format).unwrap();
            assert!(
                spans.live.is_empty() && spans.operands.is_empty(),
                "{source}"
            );

            let cancelled = AtomicBool::new(false);
            let budget = ScanBudget::new(StopToken::new(&cancelled, None), LIMITS);
            assert!(
                statement_lines(source.as_bytes(), format, &budget)
                    .unwrap()
                    .is_empty(),
                "{source}"
            );
        }
    }
}

macro_rules! inert_markdown_element_tests {
    ($($tag:ident),+ $(,)?) => {
        $(
            #[test]
            fn $tag() {
                assert_markdown_element_inert(stringify!($tag));
            }
        )+
    };
}

inert_markdown_element_tests!(
    pre, code, script, style, textarea, del, s, strike, blockquote
);

#[test]
fn markdown_details_keep_visible_summary_and_fence() {
    let source = concat!(
        "<details>\n<summary>Setup</summary>\n\n",
        "# Install\n\n```bash\nrun setup\n```\n\n</details>\n",
    );
    for format in [TextFormat::Markdown, TextFormat::MarkdownProse] {
        let spans = scan(source, format).unwrap();
        assert_eq!(
            spans.live,
            [
                LiveSpan {
                    line: 2,
                    text: "Setup"
                },
                LiveSpan {
                    line: 4,
                    text: "# Install"
                },
            ]
        );
        assert_eq!(
            spans.operands,
            [OperandSpan {
                line: 7,
                text: "run setup\n",
                kind: OperandKind::Fence(FenceLanguage::Bash),
            }]
        );
    }
}

#[test]
fn markdown_inert_markup_still_requires_supported_balanced_tags() {
    for format in [TextFormat::Markdown, TextFormat::MarkdownProse] {
        for source in [
            "<pre>\n<span>\n</pre>",
            "<blockquote>\n<!unknown>\n</blockquote>",
            "<textarea>\n# Heading",
            "<details>\n<summary>Title\n</details>",
        ] {
            assert!(
                matches!(scan(source, format), Err(TextError::Unsupported)),
                "{source}"
            );
        }
    }
}

#[test]
fn strict_markdown_projection_blanks_inert_elements_at_their_original_lines() {
    let source = "# Real heading\n<blockquote>\n# Quoted heading\nQuoted `operand`\n</blockquote>\nRead `live`.";
    let cancelled = AtomicBool::new(false);
    let budget = ScanBudget::new(StopToken::new(&cancelled, None), LIMITS);
    assert_eq!(
        strict_markdown_statements(source, &budget).unwrap(),
        ["# Real heading", "", "", "", "", "Read `live`."]
    );
}

#[test]
fn generated_metadata_requires_a_closed_marker_in_a_leading_comment() {
    let cancelled = AtomicBool::new(false);
    let budget = ScanBudget::new(StopToken::new(&cancelled, None), LIMITS);
    for (text, format, expected) in [
        (
            "<!--\n| Key | Value |\n|---|---|\n-->\n# Visible policy",
            HeaderSyntax::Html,
            None,
        ),
        (
            "<!--\nGenerated by tools/render.py. Do not edit.\n-->\n# Policy\n",
            HeaderSyntax::Html,
            Some(2),
        ),
        (
            "// Copyright Example\n// DO NOT EDIT.\nfn f() {}\n",
            HeaderSyntax::Slash,
            Some(2),
        ),
        (
            "\n# @generated\nvalue: example\n",
            HeaderSyntax::Hash,
            Some(2),
        ),
        (
            "<!-- Report generated by a hand-run experiment -->\nText",
            HeaderSyntax::Html,
            None,
        ),
        (
            "<!-- Generated by tool --> live content",
            HeaderSyntax::Html,
            None,
        ),
        (
            "# Document title\n<!-- Do not edit. -->\n",
            HeaderSyntax::Html,
            None,
        ),
        ("fn f() {}\n// Do not edit.\n", HeaderSyntax::Slash, None),
        (
            "title: 'generated'\n# do not edit\n",
            HeaderSyntax::Hash,
            None,
        ),
        (
            "# Do not edit the example by hand.\n",
            HeaderSyntax::Hash,
            None,
        ),
    ] {
        assert_eq!(
            generated_header(text.as_bytes(), format, &budget)
                .unwrap()
                .map(|header| header.line),
            expected,
            "{text}"
        );
    }
    assert!(matches!(
        generated_header(b"<!-- generated", HeaderSyntax::Html, &budget),
        Err(TextError::Unsupported)
    ));
    let normal = scan("<!-- Do not edit. -->\n# Policy", TextFormat::Markdown).unwrap();
    assert_eq!(
        normal.live,
        [LiveSpan {
            line: 2,
            text: "# Policy"
        }]
    );
    assert!(normal.operands.is_empty());
}

#[test]
fn each_opt_in_obeys_the_shared_scan_budget() {
    let cancelled = AtomicBool::new(false);
    let small = ScanLimits {
        matches: 1,
        bytes: 4096,
    };
    for (source, format) in [
        ("steps:\n- run: cargo test\n", TextFormat::YamlSequences),
        ("<Project Title=\"bounded\"/>", TextFormat::Xml),
        ("first\n<pre>omitted</pre>\nlast", TextFormat::MarkdownProse),
    ] {
        let budget = ScanBudget::new(StopToken::new(&cancelled, None), small);
        assert!(matches!(
            structural_spans(source.as_bytes(), format, &budget),
            Err(TextError::Stop(Stop::Limit))
        ));
    }
    let budget = ScanBudget::new(StopToken::new(&cancelled, None), small);
    assert!(matches!(
        generated_header(
            b"// No marker\n// Do not edit.\n",
            HeaderSyntax::Slash,
            &budget
        ),
        Err(TextError::Stop(Stop::Limit))
    ));
}

fn read_markup(input: &str, format: TextFormat) -> Result<StructuralSpans<'_>> {
    let cancelled = AtomicBool::new(false);
    let budget = ScanBudget::new(StopToken::new(&cancelled, None), LIMITS);
    markup_spans(input.as_bytes(), format, &budget)
}

#[test]
fn markup_preserves_positions_depth_flags_and_literal_attributes() {
    let source = "<figure>\n<!-- example -->\n<img alt='Plot' src=\"chart.svg\">\n</figure>";
    let result = read_markup(source, TextFormat::Html).unwrap();
    assert!(result.live.is_empty() && result.markup_comments);
    let [opener, image, closer] = result.markup.as_slice() else {
        panic!("expected opening figure, image and closing figure");
    };
    assert_eq!((opener.name, opener.depth, opener.offset), ("figure", 0, 0));
    assert_eq!((image.name, image.depth, image.line), ("img", 1, 3));
    assert!(image.empty && !image.closing && !image.hidden);
    assert_eq!(&source[image.offset..image.offset + 4], "<img");
    let [alt, src] = image.attributes.as_slice() else {
        panic!("expected two literal attributes");
    };
    assert_eq!(
        (alt.name, alt.value, alt.quoted),
        ("alt", Some("Plot"), true)
    );
    assert_eq!(
        (src.name, src.value, src.quoted),
        ("src", Some("chart.svg"), true)
    );
    assert!(closer.closing && !closer.empty);
    assert_eq!((closer.name, closer.depth, closer.line), ("figure", 0, 4));
}

#[test]
fn captured_svg_keeps_metadata_tags_but_excludes_metadata_bodies_from_prose() {
    let source = concat!(
        "<svg>\n",
        "<title>Label only</title>\n",
        "<desc hidden>Hidden note</desc>\n",
        "<text>Visible caption</text>\n",
        "</svg>",
    );
    for format in [TextFormat::Svg, TextFormat::Html, TextFormat::Markdown] {
        let result = read_markup(source, format).unwrap();
        assert_eq!(
            result.live,
            [LiveSpan {
                line: 4,
                text: "Visible caption"
            }]
        );
        let title = &result.markup[1];
        assert_eq!((title.name, title.depth, title.line), ("title", 1, 2));
        assert!(!title.hidden && !result.markup[2].hidden);
        let desc = &result.markup[3];
        assert_eq!((desc.name, desc.depth, desc.line), ("desc", 1, 3));
        assert!(desc.hidden && result.markup[4].hidden);
    }
    assert_eq!(
        scan(source, TextFormat::Svg).unwrap().live,
        [
            LiveSpan {
                line: 2,
                text: "Label only"
            },
            LiveSpan {
                line: 4,
                text: "Visible caption"
            }
        ]
    );
    assert_eq!(
        read_markup(
            "<svg><foreignObject></foreignObject></svg>",
            TextFormat::Svg
        )
        .err(),
        Some(TextError::Unsupported)
    );
}

#[test]
fn captured_markup_uses_the_stricter_attribute_cap_without_narrowing_default_html() {
    let image = |count: usize| {
        let attrs: String = (0..count).map(|i| format!(" data-{i}='item'")).collect();
        format!("<img{attrs}>Visible")
    };
    assert_eq!(
        read_markup(&image(24), TextFormat::Html).unwrap().markup[0]
            .attributes
            .len(),
        24
    );
    let over = image(25);
    assert_eq!(
        read_markup(&over, TextFormat::Html).err(),
        Some(TextError::Limit)
    );
    assert_eq!(
        scan(&over, TextFormat::Html).unwrap().live[0].text,
        "Visible"
    );
    assert_eq!(
        read_markup("<img src='one.svg' SRC='two.svg'>", TextFormat::Html).err(),
        Some(TextError::Unsupported)
    );
    let stopped = AtomicBool::new(true);
    let budget = ScanBudget::new(StopToken::new(&stopped, None), LIMITS);
    assert_eq!(
        markup_spans(b"<img src='sample.svg'>", TextFormat::Html, &budget).err(),
        Some(TextError::Stop(Stop::Cancelled))
    );
}

fn statements(input: &str, format: TextFormat) -> Result<Vec<StatementLine>> {
    let flag = AtomicBool::new(false);
    let budget = ScanBudget::new(StopToken::new(&flag, None), LIMITS);
    statement_lines(input.as_bytes(), format, &budget)
}

#[test]
fn statement_inline_operand_keeps_its_source_and_view_ranges() {
    use super::statement::StatementPart;

    let result = statements("Use `--port` now.\r\n", TextFormat::Markdown).unwrap();
    assert_eq!(result.len(), 1);
    let line = &result[0];
    assert_eq!(line.line, 1);
    assert_eq!(line.contiguous_text(), Some("Use --port now."));
    assert_eq!(
        &line.parts[..],
        &[
            StatementPart {
                kind: StatementKind::Live,
                source: 0..4,
                syntax: 0..4,
                view: 0..4,
                gap_before: None
            },
            StatementPart {
                kind: StatementKind::Operand(OperandKind::InlineCode),
                source: 5..11,
                syntax: 4..12,
                view: 4..10,
                gap_before: None
            },
            StatementPart {
                kind: StatementKind::Live,
                source: 12..17,
                syntax: 12..17,
                view: 10..15,
                gap_before: None
            },
        ]
    );
    assert!(line.trailing_gap.is_none());
    let adjacent = statements("`left` `right`", TextFormat::Markdown).unwrap();
    assert_eq!(adjacent[0].contiguous_text(), Some("left right"));
    assert_eq!(adjacent[0].parts[1].kind, StatementKind::Live);
    assert_eq!(adjacent[0].parts[1].source, 6..7);
}

#[test]
fn strict_markdown_keeps_operand_syntax_and_original_line_numbers() {
    let flag = AtomicBool::new(false);
    let budget = ScanBudget::new(StopToken::new(&flag, None), LIMITS);
    let doc = concat!(
        "Use `--port` with ``a ` b``.\r\n",
        "<!-- old claim -->\r\n",
        "`bare`\r\n",
        "\r\n",
        "`--next` MUST remain.\r\n",
    );
    assert_eq!(
        strict_markdown_statements(doc, &budget).unwrap(),
        [
            "Use `--port` with ``a ` b``.",
            "",
            "",
            "",
            "`--next` MUST remain."
        ]
    );
}

#[test]
fn strict_markdown_refuses_the_document_on_any_gapped_live_row() {
    for doc in [
        "Full first line.\nMUST<!-- old -->NOT run.",
        "<em>Enabled</em> now.",
        "Use `open\nclose` now.",
    ] {
        let flag = AtomicBool::new(false);
        let budget = ScanBudget::new(StopToken::new(&flag, None), LIMITS);
        assert_eq!(
            strict_markdown_statements(doc, &budget),
            Err(TextError::Unsupported)
        );
    }
}

#[test]
fn statement_gaps_distinguish_removed_bytes_from_ordinary_whitespace() {
    let line = statements("MUST<!-- omit -->NOT", TextFormat::Markdown).unwrap();
    let line = &line[0];
    assert_eq!(line.text, "MUST NOT");
    assert_eq!(line.contiguous_text(), None);
    assert_eq!(line.parts[1].gap_before, Some(4..17));
    assert_eq!(line.parts[1].source, 17..20);
    let wrapped = statements("<span>x</span>", TextFormat::Markdown).unwrap();
    assert_eq!(wrapped[0].text, "x");
    assert_eq!(wrapped[0].parts[0].gap_before, Some(0..6));
    assert_eq!(wrapped[0].trailing_gap, Some(7..14));
    assert_eq!(wrapped[0].contiguous_text(), None);
    let old = scan("MUST<!-- omit -->NOT", TextFormat::Markdown).unwrap();
    assert_eq!(
        old.live,
        [
            LiveSpan {
                line: 1,
                text: "MUST"
            },
            LiveSpan {
                line: 1,
                text: "NOT"
            },
        ]
    );
    assert!(old.operands.is_empty());
}

#[test]
fn statement_removes_cross_line_or_interpolated_operands_without_joining_survivors() {
    let wrapped = statements("Use `first\nsecond` now.\n", TextFormat::Markdown).unwrap();
    assert_eq!(wrapped.len(), 2);
    assert_eq!(wrapped[0].text, "Use ");
    assert_eq!(wrapped[0].contiguous_text(), None);
    assert_eq!(wrapped[0].trailing_gap, Some(4..10));
    assert_eq!(wrapped[1].text, " now.");
    assert_eq!(wrapped[1].contiguous_text(), None);
    assert_eq!(wrapped[1].parts[0].gap_before, Some(11..18));

    let rust = statements("print(\"ok\");", TextFormat::Rust).unwrap();
    assert_eq!(rust[0].contiguous_text(), Some("print(\"ok\");"));
    assert_eq!(
        rust[0].parts[1].kind,
        StatementKind::Operand(OperandKind::RustString)
    );
    let dotnet = statements("Print(@\"two words\");", TextFormat::CSharp).unwrap();
    assert_eq!(dotnet[0].contiguous_text(), Some("Print(two words);"));
    assert_eq!(
        dotnet[0].parts[1].kind,
        StatementKind::Operand(OperandKind::CSharpString {
            verbatim: true,
            interpolated: false
        },)
    );
    let computed = statements("Print($\"a{Build()}b\");", TextFormat::CSharp).unwrap();
    assert_eq!(computed[0].text, "Print( );");
    assert_eq!(computed[0].contiguous_text(), None);
    assert_eq!(computed[0].parts.len(), 2);
}

#[test]
fn statement_view_charges_scan_work_before_returning_any_lines() {
    let flag = AtomicBool::new(false);
    let budget = ScanBudget::new(
        StopToken::new(&flag, None),
        ScanLimits {
            matches: 2,
            bytes: 4096,
        },
    );
    assert!(matches!(
        statement_lines(b"Use `port` now.", TextFormat::Markdown, &budget),
        Err(TextError::Stop(Stop::Limit)),
    ));
    flag.store(true, std::sync::atomic::Ordering::Relaxed);
    let budget = ScanBudget::new(StopToken::new(&flag, None), LIMITS);
    assert!(matches!(
        statement_lines(b"Visible", TextFormat::Markdown, &budget),
        Err(TextError::Stop(Stop::Cancelled)),
    ));
    assert!(matches!(
        statements(&"x\n".repeat(4097), TextFormat::Markdown),
        Err(TextError::Limit)
    ));
}
