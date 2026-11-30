// SPDX-License-Identifier: Apache-2.0
//! Replay history controls use a private local repository and no AIRK runtime.

use super::super::{Tree, directory};
use super::git_command;
use crate::bearing::format::{CaseBook, Source};
use anyhow::{Context, Result, ensure};
use std::{fs, path::Path};

struct Repository {
    owner: tempfile::TempDir,
    path: std::path::PathBuf,
    base: String,
    tip: String,
    tag: String,
}

impl Repository {
    fn new() -> Result<Self> {
        let owner = directory()?;
        let path = owner.path().join("munarium");
        fs::create_dir(&path)?;
        git(
            &path,
            &[
                "init",
                "--template=",
                "--object-format=sha1",
                "--initial-branch=replay-topic",
            ],
        )?;
        fs::write(path.join("handoff.md"), "Original note\n")?;
        git(&path, &["add", "handoff.md"])?;
        git(&path, &["commit", "-m", "Original note"])?;
        let base = git(&path, &["rev-parse", "HEAD"])?;
        git(&path, &["tag", "-am", "Release point", "release-v1"])?;
        let tag = git(&path, &["rev-parse", "refs/tags/release-v1"])?;
        fs::write(path.join("handoff.md"), "Reviewed note\n")?;
        git(&path, &["commit", "-am", "Reviewed note"])?;
        let tip = git(&path, &["rev-parse", "HEAD"])?;
        git(&path, &["switch", "-c", "unselected"])?;
        fs::write(path.join("unselected.md"), "Do not import\n")?;
        git(&path, &["add", "unselected.md"])?;
        git(&path, &["commit", "-m", "Another branch"])?;
        fs::write(path.join("handoff.md"), "Uncommitted working note\n")?;
        Ok(Self {
            owner,
            path,
            base,
            tip,
            tag,
        })
    }

    fn source(&self) -> Result<Source> {
        toml::from_str(&format!(
            r#"kind = "external_history"
repository = "munarium"
commit = "{}"
files = ["handoff.md"]
history = {{ depth = 2, refs = {{ replay-topic = "{}" }}, tags = {{ release-v1 = "{}" }} }}
"#,
            self.tip, self.tip, self.base
        ))
        .context("synthetic history declaration")
    }

    fn failed(&self, source: &Source) -> Result<String> {
        let (path, error) = {
            let fixture = directory()?;
            let error = match Tree::load(source, Some(self.owner.path()), fixture.path()) {
                Err(error) => error,
                Ok(_) => anyhow::bail!("accepted an invalid history source"),
            };
            (fixture.path().to_owned(), error)
        };
        assert!(!path.exists());
        Ok(format!("{error:#}"))
    }
}

fn git(path: &Path, args: &[&str]) -> Result<String> {
    let output = git_command(path)
        .args([
            "-c",
            "user.name=Bearing Fixture",
            "-c",
            "user.email=replay@example.invalid",
        ])
        .args(args)
        .output()?;
    ensure!(
        output.status.success(),
        "synthetic Git {} failed: {}",
        args[0],
        String::from_utf8_lossy(&output.stderr)
    );
    Ok(String::from_utf8(output.stdout)?.trim().to_owned())
}

#[test]
fn materializes_pinned_tag_and_branch_with_only_declared_worktree_files() -> Result<()> {
    let repo = Repository::new()?;
    let source = repo.source()?;
    let path = {
        let fixture = directory()?;
        let root = fixture.path();
        let tree = Tree::load(&source, Some(repo.owner.path()), root)?
            .context("missing synthetic history")?;
        tree.write(root)?;
        assert_eq!(git(root, &["rev-parse", "HEAD"])?, repo.tip);
        assert_eq!(
            git(root, &["rev-parse", "refs/heads/replay-topic"])?,
            repo.tip
        );
        assert_eq!(git(root, &["rev-parse", "refs/tags/release-v1"])?, repo.tag);
        assert_eq!(
            git(root, &["rev-parse", "refs/tags/release-v1^{commit}"])?,
            repo.base
        );
        assert_eq!(
            git(root, &["rev-parse", "--is-shallow-repository"])?,
            "false"
        );
        assert_eq!(git(root, &["rev-list", "--count", "--all"])?, "2");
        assert_eq!(
            git(root, &["show", "refs/tags/release-v1:handoff.md"])?,
            "Original note"
        );
        assert_eq!(fs::read(root.join("handoff.md"))?, b"Reviewed note\n");
        assert!(!root.join("unselected.md").exists());
        let unrelated = git(&repo.path, &["rev-parse", "refs/heads/unselected"])?;
        assert!(
            !git_command(root)
                .args(["cat-file", "-e", &unrelated])
                .output()?
                .status
                .success()
        );
        root.to_owned()
    };
    assert!(!path.exists());
    assert_eq!(
        git(&repo.path, &["symbolic-ref", "HEAD"])?,
        "refs/heads/unselected"
    );
    assert_eq!(
        fs::read(repo.path.join("handoff.md"))?,
        b"Uncommitted working note\n"
    );
    Ok(())
}

#[test]
fn missing_ref_fails_and_names_the_ref() -> Result<()> {
    let repo = Repository::new()?;
    let mut source = repo.source()?;
    let Source::ExternalHistory { history, .. } = &mut source else {
        unreachable!()
    };
    history
        .refs
        .insert("missing-topic".into(), repo.tip.clone());
    let error = repo.failed(&source)?;
    assert!(
        error.contains("missing history ref refs/heads/missing-topic"),
        "{error}"
    );
    Ok(())
}

#[test]
fn ref_commit_mismatch_fails_and_names_the_ref() -> Result<()> {
    let repo = Repository::new()?;
    let mut source = repo.source()?;
    let Source::ExternalHistory { history, .. } = &mut source else {
        unreachable!()
    };
    history.tags.insert("release-v1".into(), repo.tip.clone());
    let error = repo.failed(&source)?;
    assert!(
        error.contains("history ref refs/tags/release-v1 expected"),
        "{error}"
    );
    assert!(
        error.contains(&repo.tip) && error.contains(&repo.base),
        "{error}"
    );
    Ok(())
}

#[test]
fn refuses_over_bound_depth_object_count_and_expanded_size() -> Result<()> {
    let repo = Repository::new()?;
    for (depth, objects, bytes, expected) in [
        (1, 32, 8192, "history commit count exceeds depth 1"),
        (2, 1, 8192, "could not enumerate history within 1 objects"),
        (2, 32, 1, "history expanded object bytes exceed 1"),
    ] {
        let mut source = repo.source()?;
        let Source::ExternalHistory { history, .. } = &mut source else {
            unreachable!()
        };
        history.depth = depth;
        history.max_objects = objects;
        history.max_bytes = bytes;
        let error = repo.failed(&source)?;
        assert!(error.contains(expected), "{error}");
    }
    Ok(())
}

#[test]
fn public_n32_uses_pinned_history() -> Result<()> {
    let book: CaseBook = toml::from_str(include_str!("../../cases.toml"))?;
    book.validate()?;
    let case = book
        .cases
        .iter()
        .find(|c| c.id == "N32")
        .context("missing N32 case")?;
    assert_eq!(
        case.requires_setting.as_deref(),
        Some("hooks.facts.changeHandoff")
    );
    assert!(matches!(
        book.sources[&case.source],
        Source::ExternalHistory { .. }
    ));
    Ok(())
}
