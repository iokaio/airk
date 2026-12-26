// SPDX-License-Identifier: Apache-2.0
use super::*;
use airk_core::{
    identity::Incarnation,
    index_catalog::{IndexId, SourceRootId},
};
use anyhow::{Context, Result};
use std::fs;

fn candidate(root: &Path, path: &str) -> Result<GroupExclusionProbe> {
    Ok(GroupExclusionProbe {
        at: Location {
            index_id: IndexId::from_identity(Incarnation::from_bytes([1; 16])),
            source_root_id: SourceRootId::from_identity(Incarnation::from_bytes([2; 16])),
            path: path.to_owned(),
        },
        root: root.to_owned(),
        witness: RootWitness::of(&RootIdentity::of(root)?.canonical_bytes()),
        spelling: None,
    })
}

fn read_for(duration: Duration) -> ReadAttemptContext {
    ReadAttemptContext::new(Instant::now() + duration, Default::default())
}

#[tokio::test]
async fn a_group_reports_a_missing_directory_only_under_its_reviewed_root() -> Result<()> {
    let temp = airk_host::test_support::tempdir()?;
    let base = temp.path().canonicalize()?;
    let root = base.join("source");
    fs::create_dir_all(root.join("reports"))?;
    let saved = candidate(&root, "reports")?;
    fs::rename(root.join("reports"), root.join("archive"))?;
    let probes = Arc::new(RootProbes::bounded(4, 2));
    let context = read_for(Duration::from_secs(5));
    let report = observe(
        &probes,
        &context,
        1,
        0,
        vec![candidate(&root, "reports")?],
        1024,
    )
    .await
    .context("confirmed group exclusion")?;
    assert_eq!(report.paths, vec![saved.at.clone()]);
    assert!(!report.truncated);
    fs::rename(&root, base.join("former-source"))?;
    fs::create_dir(&root)?;
    assert!(
        observe(&probes, &context, 1, 0, vec![saved], 1024)
            .await
            .is_none()
    );
    Ok(())
}

#[cfg(windows)]
#[tokio::test]
async fn a_nested_case_rename_reports_only_the_directory_seen_in_the_group_look() -> Result<()> {
    let temp = airk_host::test_support::tempdir()?;
    let root = temp.path().canonicalize()?;
    let docs = root.join("docs");
    let original = docs.join("archive");
    let renamed = docs.join("Archive");
    let moved = docs.join("moved");
    fs::create_dir_all(&original)?;
    let mut saved = candidate(&root, "docs/archive")?;
    fs::rename(&original, &moved)?;
    fs::rename(&moved, &renamed)?;
    let actual = RootIdentity::of(&renamed)?;
    let spelling = (
        "docs/Archive".to_owned(),
        RootWitness::of(&actual.canonical_bytes()),
    );
    saved.spelling = Some(spelling.clone());
    let at = saved.at.clone();
    let probes = Arc::new(RootProbes::bounded(4, 2));
    let context = read_for(Duration::from_secs(5));
    let report = observe(&probes, &context, 1, 0, vec![saved], 1024)
        .await
        .context("confirmed nested case rename")?;
    assert_eq!(report.paths, vec![at]);
    assert!(!report.truncated);

    fs::rename(&renamed, &moved)?;
    fs::create_dir(&renamed)?;
    let mut replaced = candidate(&root, "docs/archive")?;
    replaced.spelling = Some(spelling);
    let opened = OpenedDirectory::open(&root)?;
    assert_eq!(check(&opened, &replaced, &|| true), Finding::Unknown);
    Ok(())
}

#[test]
fn a_directory_exclusion_inside_a_file_is_unknown() -> Result<()> {
    let temp = airk_host::test_support::tempdir()?;
    let root = temp.path().canonicalize()?;
    fs::write(root.join("parent"), b"not a directory")?;
    let saved = candidate(&root, "parent/archive")?;
    let opened = OpenedDirectory::open(&root)?;
    assert_eq!(check(&opened, &saved, &|| true), Finding::Unknown);
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        use windows_sys::Win32::Storage::FileSystem::FILE_FLAG_BACKUP_SEMANTICS;
        fs::create_dir(root.join("locked"))?;
        let saved = candidate(&root, "locked/archive")?;
        let _unreadable = fs::OpenOptions::new()
            .read(true)
            .share_mode(0)
            .custom_flags(FILE_FLAG_BACKUP_SEMANTICS)
            .open(root.join("locked"))?;
        assert_eq!(check(&opened, &saved, &|| true), Finding::Unknown);
    }
    Ok(())
}

#[tokio::test]
async fn a_blocked_group_probe_releases_the_reply_and_never_borrows_required_capacity() -> Result<()>
{
    let temp = airk_host::test_support::tempdir()?;
    let root = temp.path().canonicalize()?;
    let saved = candidate(&root, "archive")?;
    let probes = Arc::new(RootProbes::bounded(4, 2));
    let required = RootProbes::default();
    let (entered, started) = tokio::sync::oneshot::channel();
    let (release, blocked) = std::sync::mpsc::channel::<()>();
    let held = {
        let probes = probes.clone();
        let root = root.clone();
        tokio::spawn(async move {
            probes
                .run(&root, &read_for(Duration::from_secs(10)), move |_| {
                    let _ = entered.send(());
                    let _ = blocked.recv();
                })
                .await
        })
    };
    tokio::time::timeout(Duration::from_secs(5), started).await??;
    let optional = async {
        let context = read_for(GROUP_WAIT - GROUP_POSTCHECK_RESERVE);
        observe(&probes, &context, 1, 0, vec![saved], 1024).await
    };
    let outcome = tokio::time::timeout(Duration::from_secs(2), optional).await?;
    assert!(outcome.is_none());
    let second = required
        .run(&root, &read_for(Duration::from_secs(2)), {
            let root = root.clone();
            move |waits| held_root(&root, waits).is_some()
        })
        .await;
    assert_eq!(second, Some(true));
    release.send(())?;
    assert_eq!(held.await?, Some(()));
    Ok(())
}
