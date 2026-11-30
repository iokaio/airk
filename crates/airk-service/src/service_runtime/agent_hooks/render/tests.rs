// SPDX-License-Identifier: Apache-2.0

use super::*;

fn verified_fixture() -> (tempfile::TempDir, VerifiedEvidence) {
    use super::super::{
        budget::StopToken,
        evidence::{Evidence, ReadLimits},
    };
    use std::{fs, sync::atomic::AtomicBool};
    let root = tempfile::tempdir().unwrap();
    fs::write(root.path().join("visible.md"), "sample").unwrap();
    let stop = AtomicBool::new(false);
    let mut evidence = Evidence::open(
        root.path(),
        StopToken::new(&stop, None),
        ReadLimits {
            files: 2,
            file_bytes: 12,
            total_bytes: 16,
        },
    )
    .unwrap();
    evidence.load("visible.md").unwrap().unwrap();
    let verified = evidence.verify_cited(root.path()).unwrap();
    (root, verified)
}

#[test]
fn citation_must_be_one_of_the_reopened_files() {
    let (_root, verified) = verified_fixture();
    let mut text = FactText::new(256);
    text.push(&render_citation("other.md", None, CitationStyle::Code).unwrap())
        .unwrap();
    assert!(text.finish(verified).is_none());

    let (_root, verified) = verified_fixture();
    let mut text = FactText::new(256);
    text.push(&render_citation("visible.md", None, CitationStyle::Code).unwrap())
        .unwrap();
    assert_eq!(text.finish(verified).unwrap().text(), "`visible.md`");
}

#[test]
fn citation_refuses_paths_outside_normalized_worktree_components() {
    for path in [
        "/home/a/item.md",
        "C:/work/item.md",
        "c:item.md",
        "//host/share/item.md",
        r"\\host\share\item.md",
        r"\\?\C:\work\item.md",
        "../item.md",
        "docs/../item.md",
        "docs/./item.md",
        "docs//item.md",
        "",
    ] {
        for style in [
            CitationStyle::Plain,
            CitationStyle::Code,
            CitationStyle::Wiki,
        ] {
            assert!(render_citation(path, None, style).is_none(), "{path}");
        }
    }
}

#[test]
fn token_shapes_are_distinct_and_reject_markup() {
    assert!(render_token(TokenKind::Identifier, "crate::limits::MAX_COUNT").is_some());
    assert!(render_token(TokenKind::Identifier, "an entire source sentence").is_none());
    assert!(render_token(TokenKind::Identifier, "item]]").is_none());
    assert!(render_token(TokenKind::Value, "false").is_some());
    assert!(render_token(TokenKind::Value, "unsafe configuration").is_none());
    let role = TokenKind::Role(&["application arguments"]);
    assert!(render_token(role, "application arguments").is_some());
    assert!(render_token(role, "internal reviewer").is_none());

    let prose = TokenKind::Prose(&["The sample was unchanged.", "[[private]]"]);
    assert!(render_token(prose, "The sample was unchanged.").is_some());
    assert!(render_token(prose, "The code name is Plum.").is_none());
    assert!(render_token(prose, "[[private]]").is_none());
}

#[test]
fn value_guard_refuses_opaque_runs_but_keeps_ordinary_values() {
    for value in [
        "d7e116b2bce42f497b27a833c9521d77a929ecae",
        "config.fG7Qj9sT4mzK2VnX5AwDy0LcB8rZ6uP3",
        "config.fG7Qj9s-4mzK2VnX5AwDy0_cB8rZ6uP3",
        "label-d7e116b2bce42f497b27a833c9521d77a929ecae",
    ] {
        assert!(render_token(TokenKind::Value, value).is_none());
    }
    for value in [
        "false",
        "42",
        "99.95%",
        "default-profile-2026.05",
        "111111111111111111111111",
    ] {
        assert!(render_token(TokenKind::Value, value).is_some());
    }
}

#[test]
fn source_canary_cannot_enter_any_token_kind() {
    const PHRASES: &[&str] = &[
        "safe_token",
        "github_pat_syntheticcanaryvalue",
        "safe\nnext-line",
    ];
    for kind in [
        TokenKind::Identifier,
        TokenKind::Path,
        TokenKind::Value,
        TokenKind::Role(PHRASES),
        TokenKind::Prose(PHRASES),
    ] {
        assert!(render_token(kind, "github_pat_syntheticcanaryvalue").is_none());
        assert!(render_token(kind, "safe\nnext-line").is_none());
        assert!(render_token(kind, &"a".repeat(513)).is_none());
        assert!(render_token(kind, "safe_token").is_some());
    }
    assert!(
        render_citation(
            "docs/github_pat_syntheticcanaryvalue.md",
            None,
            CitationStyle::Wiki
        )
        .is_none()
    );
}

#[test]
fn wiki_delimiters_fall_back_to_a_code_span() {
    let anchor = Some(LineAnchor {
        first: 7,
        through: Some(9),
        outside: true,
    });
    for (path, expected) in [
        ("docs/safe.md", "[[docs/safe.md]]:7-9"),
        ("docs/a]]b.md", "`docs/a]]b.md:7-9`"),
        ("docs/a[[b.md", "`docs/a[[b.md:7-9`"),
        ("docs/a|b.md", "`docs/a|b.md:7-9`"),
        ("docs/a``b.md", "```docs/a``b.md:7-9```"),
    ] {
        assert_eq!(
            render_citation(path, anchor, CitationStyle::Wiki)
                .unwrap()
                .text(),
            expected
        );
    }
}

#[test]
fn code_spans_keep_significant_outer_spaces() {
    for (path, expected) in [(" docs/item.md ", "`  docs/item.md  `"), (" ", "` `")] {
        let citation = render_citation(path, None, CitationStyle::Code).unwrap();
        assert_eq!(citation.text(), expected);
    }
}

#[test]
fn output_bound_rejects_the_whole_piece() {
    let mut text = FactText::new(8);
    text.literal("ID ").unwrap();
    text.push(&render_token(TokenKind::Identifier, "item").unwrap())
        .unwrap();
    assert!(text.literal(" extra").is_none());
    assert!(text.finish(verified_fixture().1).is_none());
}
