// SPDX-License-Identifier: Apache-2.0
//! What indexing would probably leave out of folders that nobody approved yet.
//! Only names are read, no document and no index.
use airk_core::index_omissions::LikelyOmissions;
pub use airk_ingest::repository_discovery::PreviewLimits as WalkLimits;
use airk_ingest::repository_discovery::preview_exact;
use anyhow::ensure;
use std::{
    path::{Path, PathBuf},
    time::Instant,
};

/// Count over all `roots`, with the scan's own admission rules. Each root is
/// a canonical path from the draft; one that no longer resolves to itself, or
/// that changes identity during its walk, is refused. The duration limit is an
/// entry-loop budget for all roots together, counted from the start of the
/// first: resolving a root and reading its identity are not cut short by it.
/// The entry limit is for each root. A refused or unreadable root, or one that a
/// scan would refuse, contributes nothing and leaves the count partial, or
/// unavailable when no root contributed. `abandoned` ends the walk at its next
/// entry.
pub fn likely_omissions(
    roots: &[PathBuf],
    data: &Path,
    limits: WalkLimits,
    abandoned: &dyn Fn() -> bool,
) -> LikelyOmissions {
    let started = Instant::now();
    let mut omitted = Vec::with_capacity(roots.len());
    let mut complete = true;
    for root in roots {
        let limits = WalkLimits {
            duration: limits.duration.saturating_sub(started.elapsed()),
            ..limits
        };
        let seen = preview_exact(root, data, None, limits, &|| {
            ensure!(!abandoned(), "nobody waits for this walk");
            Ok(())
        });
        match seen {
            Ok(seen) => {
                complete &= seen.complete;
                omitted.push(seen.omitted);
            }
            Err(_) => complete = false,
        }
    }
    if omitted.is_empty() {
        return LikelyOmissions::Unavailable {};
    }
    LikelyOmissions::of(&omitted, complete)
}

#[cfg(test)]
mod tests {
    use super::*;
    use anyhow::{Context, Result};
    use std::{fs, time::Duration};

    const LIMITS: WalkLimits = WalkLimits {
        entries: 1000,
        duration: Duration::from_secs(60),
    };

    struct Folders {
        _owner: tempfile::TempDir,
        first: PathBuf,
        second: PathBuf,
        data: PathBuf,
    }

    /// `first` holds two PDFs and an old Word file, `second` one more PDF. Each
    /// also holds a file of those formats that its own rules exclude.
    fn folders() -> Result<Folders> {
        let owner = tempfile::tempdir()?;
        let base = owner.path().canonicalize()?;
        let folders = Folders {
            first: base.join("first"),
            second: base.join("second"),
            data: base.join("not-made-yet"),
            _owner: owner,
        };
        for (root, files) in [
            (
                &folders.first,
                &[
                    "a.pdf",
                    "policies/b.pdf",
                    "policies/old.doc",
                    "notes.txt",
                    "private/c.pdf",
                ][..],
            ),
            (&folders.second, &["d.pdf", "private/e.doc"][..]),
        ] {
            for file in files {
                let path = root.join(file);
                fs::create_dir_all(path.parent().context("fixture parent")?)?;
                fs::write(path, "fixture")?;
            }
            fs::write(root.join(".airkignore"), "private/\n")?;
        }
        Ok(folders)
    }

    fn text(value: &LikelyOmissions) -> String {
        serde_json::to_string(value).unwrap()
    }

    #[test]
    fn counts_cover_every_root_and_nothing_that_its_own_rules_exclude() -> Result<()> {
        let folders = folders()?;
        let roots = [folders.first.clone(), folders.second.clone()];
        let seen = likely_omissions(&roots, &folders.data, LIMITS, &|| false);
        assert_eq!(
            text(&seen),
            r#"{"state":"complete","files":4,"formats":[{"extension":"pdf","files":3},{"extension":"doc","files":1}]}"#
        );
        assert!(!folders.data.exists(), "looking creates nothing");
        Ok(())
    }

    #[test]
    fn a_cut_or_failed_look_never_passes_as_complete() -> Result<()> {
        let folders = folders()?;
        let missing = folders.first.with_file_name("missing");
        let first = std::slice::from_ref(&folders.first);
        let look = |roots: &[PathBuf], limits, abandoned: bool| {
            text(&likely_omissions(roots, &folders.data, limits, &|| {
                abandoned
            }))
        };
        for limits in [
            WalkLimits {
                entries: 0,
                ..LIMITS
            },
            WalkLimits {
                duration: Duration::ZERO,
                ..LIMITS
            },
        ] {
            assert_eq!(
                look(first, limits, false),
                r#"{"state":"partial","files":0,"formats":[]}"#
            );
        }
        assert_eq!(
            look(&[missing.clone(), folders.second.clone()], LIMITS, false),
            r#"{"state":"partial","files":1,"formats":[{"extension":"pdf","files":1}]}"#
        );
        let unavailable = r#"{"state":"unavailable"}"#;
        assert_eq!(look(&[missing], LIMITS, false), unavailable);
        assert_eq!(look(first, LIMITS, true), unavailable);
        Ok(())
    }

    /// A junction on Windows and a symbolic link elsewhere. Neither needs a
    /// privilege.
    fn link_directory(link: &Path, target: &Path) -> Result<()> {
        #[cfg(unix)]
        std::os::unix::fs::symlink(target, link)?;
        #[cfg(windows)]
        {
            let plain = |path: &Path| {
                let text = path.to_str().expect("UTF-8 fixture");
                text.strip_prefix(r"\\?\").unwrap_or(text).to_owned()
            };
            let status = std::process::Command::new("cmd")
                .args(["/C", "mklink", "/J"])
                .arg(plain(link))
                .arg(plain(target))
                .stdout(std::process::Stdio::null())
                .status()?;
            ensure!(status.success(), "junction creation failed");
        }
        Ok(())
    }

    #[test]
    fn a_reviewed_root_that_now_leads_elsewhere_counts_nothing() -> Result<()> {
        let folders = folders()?;
        let moved = folders.first.with_file_name("moved");
        fs::rename(&folders.first, &moved)?;
        link_directory(&folders.first, &moved)?;
        let look =
            |roots: &[PathBuf]| text(&likely_omissions(roots, &folders.data, LIMITS, &|| false));
        assert_eq!(
            look(&[folders.first.clone(), folders.second.clone()]),
            r#"{"state":"partial","files":1,"formats":[{"extension":"pdf","files":1}]}"#
        );
        assert_eq!(
            look(std::slice::from_ref(&folders.first)),
            r#"{"state":"unavailable"}"#
        );
        assert_eq!(
            look(std::slice::from_ref(&moved)),
            r#"{"state":"complete","files":3,"formats":[{"extension":"pdf","files":2},{"extension":"doc","files":1}]}"#,
            "the folder itself still counts under its own path"
        );
        Ok(())
    }
}
