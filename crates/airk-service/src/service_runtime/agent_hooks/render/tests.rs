// SPDX-License-Identifier: Apache-2.0

use super::*;

fn verified_fixture() -> (tempfile::TempDir, VerifiedEvidence) {
    use super::super::{
        budget::StopToken,
        evidence::{Evidence, ReadLimits},
    };
    use std::{fs, sync::atomic::AtomicBool};
    let root = airk_host::test_support::tempdir().unwrap();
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
fn invocation_directory_proof_cannot_finish_a_citation() {
    use super::super::{
        budget::StopToken,
        evidence::{Evidence, ReadLimits},
    };
    use std::{fs, path::Path, sync::atomic::AtomicBool};

    let tree = airk_host::test_support::tempdir().unwrap();
    fs::write(tree.path().join("visible.md"), "sample").unwrap();
    let stop = AtomicBool::new(false);
    let evidence = Evidence::open(
        tree.path(),
        StopToken::new(&stop, None),
        ReadLimits {
            files: 0,
            file_bytes: 0,
            total_bytes: 0,
        },
    )
    .unwrap();
    let identity = evidence.directory_identity(Path::new("")).unwrap();
    let verify = || {
        evidence
            .verify_invocation_root(tree.path(), evidence.root(), &identity)
            .unwrap()
    };
    assert!(evidence.verify_cited(tree.path()).is_none());

    let mut cited = FactText::new(256);
    cited
        .push(&render_citation("visible.md", None, CitationStyle::Code).unwrap())
        .unwrap();
    assert!(cited.finish_invocation(verify()).is_none());

    let mut invocation = FactText::new(256);
    invocation.literal("Command result").unwrap();
    assert_eq!(
        invocation.finish_invocation(verify()).unwrap().text(),
        "Command result",
    );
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
fn restricted_claims_render_only_by_the_typed_path() {
    use super::super::search::{SearchCompleteness, classify};
    use airk_core::agent_assist::tools::FindReply;
    let search: FindReply = serde_json::from_str(
        r#"{"schema":"airk.agent.find/1","query":"sample","revision":"current","outcome":"nothing_found","results":[],"total":0,"dropped":0}"#,
    ).unwrap();
    let SearchCompleteness::Complete(search) = classify(&search, 4) else {
        panic!("uncapped empty search");
    };

    for (wording, expected) in [
        (AbsenceClaim::NotFound, "not found in the completed search"),
        (
            AbsenceClaim::NoResults,
            "no matching result found in the completed search",
        ),
        (
            AbsenceClaim::Unmeasured,
            "unmeasured in the checked evidence",
        ),
        (
            AbsenceClaim::NoIndependentSource,
            "No independent source found in the completed search",
        ),
    ] {
        let mut text = ClaimText::new(128);
        text.absence(wording, &search).unwrap();
        assert_eq!(text.finish(verified_fixture().1).unwrap().text(), expected);
    }

    let values = [
        (ProtectionProof::redacted("raw", "[redacted]"), "redacted"),
        (ProtectionProof::masked("raw", "***"), "masked"),
        (
            ProtectionProof::skipped(TokenKind::Value, "contains spaces"),
            "skipped by the token guard",
        ),
    ];
    for (proof, expected) in values {
        let mut text = ClaimText::new(128);
        text.protection(&proof.unwrap()).unwrap();
        assert_eq!(text.finish(verified_fixture().1).unwrap().text(), expected);
    }
    assert!(ProtectionProof::redacted("raw", "raw").is_none());
    assert!(ProtectionProof::masked("***", "***").is_none());
    assert!(ProtectionProof::skipped(TokenKind::Value, "safe").is_none());
}

#[test]
fn protected_requires_an_owner_private_file_handle() {
    let temporary = airk_host::test_support::tempdir().unwrap();
    let root = temporary.path().join("private");
    airk_ipc::endpoint::prepare_root(&root).unwrap();
    airk_ipc::private_record::write_private(&root, "sample", b"sample", 16, false).unwrap();
    let file = File::open(root.join("sample")).unwrap();
    let proof = ProtectionProof::owner_private(&file).unwrap();
    let mut text = ClaimText::new(128);
    text.protection(&proof).unwrap();
    assert_eq!(
        text.finish(verified_fixture().1).unwrap().text(),
        "protected by owner-private file permissions"
    );

    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        file.set_permissions(std::fs::Permissions::from_mode(0o644))
            .unwrap();
        assert!(ProtectionProof::owner_private(&file).is_none());
        let mut text = ClaimText::new(128);
        assert!(text.protection(&proof).is_none());
        assert!(text.finish(verified_fixture().1).is_none());
    }
}

#[test]
fn equivalent_context_requires_two_matching_guarded_operands() {
    let left = render_token(TokenKind::Value, "ms").unwrap();
    let right = render_token(TokenKind::Value, "ms").unwrap();
    let other = render_token(TokenKind::Value, "s").unwrap();
    for (dimension, expected) in [
        (EquivalenceDimension::Period, "same period"),
        (EquivalenceDimension::Unit, "same unit"),
        (EquivalenceDimension::Scope, "same scope"),
        (EquivalenceDimension::Precision, "same precision"),
    ] {
        assert!(EquivalenceProof::compare(dimension, &left, &other).is_none());
        let proof = EquivalenceProof::compare(dimension, &left, &right).unwrap();
        let mut text = ClaimText::new(64);
        text.equivalence(&proof).unwrap();
        assert_eq!(text.finish(verified_fixture().1).unwrap().text(), expected);
    }
}

#[test]
fn unproved_vocabulary_is_refused_across_literals_guarded_tokens_and_proof_boundaries() {
    for phrase in [
        "redacted",
        "masked",
        "protected",
        "skipped",
        "unmeasured",
        "not found",
        "no separate source was found",
        "no results",
        "no matching result",
        "no independent source",
        "same period",
        "same unit",
        "same scope",
        "same precision",
    ] {
        let mut text = ClaimText::new(128);
        text.literal(phrase).unwrap();
        assert!(text.finish(verified_fixture().1).is_none(), "{phrase}");
    }

    let mut text = ClaimText::new(128);
    text.literal("the same ").unwrap();
    text.push(&render_token(TokenKind::Value, "period").unwrap())
        .unwrap();
    assert!(text.finish(verified_fixture().1).is_none());

    let value = render_token(TokenKind::Value, "ms").unwrap();
    let unit = EquivalenceProof::compare(EquivalenceDimension::Unit, &value, &value).unwrap();
    let mut text = ClaimText::new(128);
    text.literal("no ").unwrap();
    text.equivalence(&unit).unwrap();
    text.literal(" found").unwrap();
    assert!(text.finish(verified_fixture().1).is_none());

    let mut text = ClaimText::new(128);
    text.literal("See ").unwrap();
    text.push(&render_citation("visible.md", None, CitationStyle::Code).unwrap())
        .unwrap();
    assert_eq!(text.remaining_bytes(), 112);
    assert_eq!(
        text.finish(verified_fixture().1).unwrap().text(),
        "See `visible.md`"
    );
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
