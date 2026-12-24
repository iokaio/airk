// SPDX-License-Identifier: Apache-2.0
//! Translating the inputs of a saved recipe into result filters.
use super::*;
use crate::{Artifact, evidence_read::EvidenceRefused, read_arguments::ReadArgumentError};

fn artifact(path: &str, language: &str) -> Artifact {
    Artifact {
        path: path.into(),
        content_hash: String::new(),
        bytes: 0,
        chunks: vec![],
        language: language.into(),
        extraction_method: "fixture".into(),
        parse_status: "ok".into(),
        facts: vec![],
        retained: None,
    }
}

#[test]
fn a_recipe_keeps_the_files_its_evidence_kind_named() -> anyhow::Result<()> {
    let files = [
        artifact("src/session.rs", "rust"),
        artifact("tests/session.rs", "rust"),
        artifact("docs/guide.md", "markdown"),
        artifact("policy.toml", "toml"),
        artifact("notes.txt", "text"),
    ];
    for (kind, expected) in [
        (None, &[0, 1, 2, 3, 4][..]),
        (Some(EvidenceKind::Code), &[0, 1]),
        (Some(EvidenceKind::Document), &[2]),
        (Some(EvidenceKind::Configuration), &[3]),
        (Some(EvidenceKind::Unknown), &[4]),
    ] {
        let filters = ResultFilters::from_recipe(None, kind, false)?;
        assert_eq!(filters.is_empty(), kind.is_none());
        let found: Vec<_> = (0..files.len())
            .filter(|&file| filters.matches(&files[file]))
            .collect();
        assert_eq!(found, expected, "{kind:?}");
    }
    let rust = ResultFilters::from_recipe(Some("rust".into()), None, false)?;
    assert!(rust.matches(&files[0]) && !rust.matches(&files[2]));
    let both =
        ResultFilters::from_recipe(Some("rust".into()), Some(EvidenceKind::Document), false)?;
    assert!(files.iter().all(|file| !both.matches(file)));
    Ok(())
}

#[test]
fn a_recipe_is_refused_for_a_path_prefix_exclusion_or_an_invalid_language() {
    let refused = ResultFilters::from_recipe(Some("rust".into()), None, true).unwrap_err();
    assert_eq!(
        refused.downcast_ref::<EvidenceRefused>(),
        Some(&EvidenceRefused::RecipeFilterUnsupported)
    );
    for language in [String::new(), "x".repeat(129)] {
        let refused = ResultFilters::from_recipe(Some(language), None, false).unwrap_err();
        let invalid = refused.downcast_ref::<ReadArgumentError>().unwrap();
        assert_eq!(
            (invalid.code, invalid.field.as_str()),
            ("invalid_arguments", "language")
        );
    }
    assert!(ResultFilters::from_recipe(Some("x".repeat(128)), None, false).is_ok());
}
