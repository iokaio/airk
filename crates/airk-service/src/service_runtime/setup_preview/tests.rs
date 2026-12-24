// SPDX-License-Identifier: Apache-2.0
use super::*;
use airk_core::{
    catalog_setup::{IndexSetupDraft, IndexSetupRequest, SetupSource, SetupStorageAction},
    identity::{Incarnation, Sha256Digest},
    index_catalog::CatalogRevision,
    service::{ProjectRegistration, RequestKey},
};
use anyhow::{Context, Result};

/// A folder with two PDFs, one of them in a folder that its own rules exclude.
fn folder() -> Result<(tempfile::TempDir, PathBuf)> {
    let owner = tempfile::tempdir()?;
    let root = owner.path().canonicalize()?.join("source");
    std::fs::create_dir_all(root.join("private"))?;
    std::fs::write(root.join("a.pdf"), "fixture")?;
    std::fs::write(root.join("private/b.pdf"), "fixture")?;
    std::fs::write(root.join(".airkignore"), "private/\n")?;
    Ok((owner, root))
}

#[tokio::test]
async fn a_draft_is_answered_unchanged_beside_its_counts() -> Result<()> {
    let (_owner, folder) = folder()?;
    let root = folder.to_str().context("UTF-8 fixture")?.to_owned();
    let data = folder.with_file_name("data");
    let request = IndexSetupRequest {
        caller: Incarnation::from_bytes([1; 16]),
        key: RequestKey {
            namespace: Incarnation::from_bytes([2; 16]),
            epoch: 1,
            nonce: Incarnation::from_bytes([3; 16]),
        },
        expected_catalog_revision: CatalogRevision::INITIAL,
        name: "First".into(),
        registration: ProjectRegistration::new(
            root.clone(),
            data.to_str().context("UTF-8 fixture")?.into(),
            "first".into(),
        )?,
        sources: vec![SetupSource {
            canonical_path: root,
            aliases: vec![],
            owner: true,
        }],
        setup_watch: true,
        exclusions: vec![],
        moves: None,
    };
    let response = ControlResponse::CatalogIndexSetupDraft {
        request_digest: request.identity()?,
        draft: IndexSetupDraft::new(
            request,
            SetupStorageAction::CreateMissingLeaf,
            Sha256Digest::from_bytes([4; 32]),
        )?,
        likely_omitted: None,
    };
    let before = serde_json::to_value(&response)?;
    assert!(before.get("likely_omitted").is_none());
    let mut after = serde_json::to_value(attach(response).await)?;
    let added = after
        .as_object_mut()
        .context("reply object")?
        .remove("likely_omitted");
    assert_eq!(
        added,
        Some(serde_json::json!({"state":"complete","files":1,
            "formats":[{"extension":"pdf","files":1}]}))
    );
    assert_eq!(after, before);
    Ok(())
}
/// The walks end only when the test says so, as on a share that stopped
/// answering.
#[tokio::test]
async fn a_walk_that_never_ends_delays_nothing_and_keeps_its_place() -> Result<()> {
    static PLACES: Semaphore = Semaphore::const_new(1);
    let unavailable = LikelyOmissions::Unavailable {};
    let (release, held) = std::sync::mpsc::channel::<()>();
    let (told, stopped) = tokio::sync::oneshot::channel();
    let stuck = move |abandoned: &AtomicBool| {
        let _ = held.recv();
        let _ = told.send(abandoned.load(Ordering::Acquire));
        LikelyOmissions::of(&[], true)
    };
    let seen = within(&PLACES, Duration::from_millis(1), stuck).await;
    assert_eq!(seen, unavailable);
    let next = within(&PLACES, WAIT, |_: &AtomicBool| {
        LikelyOmissions::of(&[], true)
    })
    .await;
    assert_eq!(next, unavailable, "the only place is still taken");
    drop(release);
    assert!(stopped.await?, "the walk was told that nobody waits");
    let _place = PLACES.acquire().await?;
    Ok(())
}
