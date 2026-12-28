// SPDX-License-Identifier: Apache-2.0
use super::*;
use airk_core::{
    catalog_setup::{IndexSetupDraft, IndexSetupRequest, SetupSource, SetupStorageAction},
    identity::{Incarnation, Sha256Digest},
    index_catalog::CatalogRevision,
    service::{ProjectRegistration, RequestKey},
    size_exclusions::SizeCheck,
};
use anyhow::{Context, Result};
use std::path::PathBuf;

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

fn request(folder: &std::path::Path) -> Result<IndexSetupRequest> {
    let root = folder.to_str().context("UTF-8 fixture")?.to_owned();
    let data = folder.with_file_name("data");
    Ok(IndexSetupRequest {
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
        generated_files: None,
    })
}

#[tokio::test]
async fn a_draft_is_answered_unchanged_beside_its_counts() -> Result<()> {
    let (_owner, folder) = folder()?;
    let request = request(&folder)?;
    let response = ControlResponse::CatalogIndexSetupDraft {
        request_digest: request.identity()?,
        draft: IndexSetupDraft::new(
            request,
            SetupStorageAction::CreateMissingLeaf,
            Sha256Digest::from_bytes([4; 32]),
        )?,
        likely_omitted: None,
        untracked_folders: Vec::new(),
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

#[tokio::test]
async fn a_measurement_starts_only_after_the_registry_accepted_it() -> Result<()> {
    let (_owner, folder) = folder()?;
    let request = request(&folder)?;
    let refused = ControlResponse::Failure {
        code: "invalid_registry_request".into(),
    };
    let before = serde_json::to_value(&refused)?;
    let after = measure(refused, request.clone()).await;
    assert_eq!(serde_json::to_value(after)?, before);

    let accepted = ControlResponse::CatalogIndexSetupMeasured {
        request_digest: request.identity()?,
        size_check: SizeCheck::Unavailable {},
        generated_files: None,
    };
    let answer = serde_json::to_value(measure(accepted, request.clone()).await)?;
    assert_eq!(answer["status"], "catalog_index_setup_measured");
    assert_eq!(
        answer["request_digest"],
        serde_json::to_value(request.identity()?)?
    );
    // Only .airkignore, which holds 9 bytes. No PDF is ever indexed.
    assert_eq!(answer["size_check"]["state"], "fits");
    assert_eq!(
        answer["size_check"]["measured"],
        serde_json::json!({"source_bytes": 9, "files": 1})
    );
    // The same look also says what it found about generated files.
    assert_eq!(
        answer["generated_files"],
        serde_json::json!({"rule": 1, "state": "on"})
    );
    Ok(())
}

/// Only an accepted review of other exclusions is measured, and an index that
/// is not there claims no size.
#[tokio::test]
async fn a_change_is_measured_only_after_the_registry_accepted_it() -> Result<()> {
    let policy: SourcePolicy = serde_json::from_value(serde_json::json!({
        "schema": airk_core::source_policy::POLICY_SCHEMA,
        "index_id": format!("idx_{}", "02".repeat(16)), "owner_binding": "03".repeat(32),
        "namespace": "collections-1.4", "collection": "first", "epoch": 1,
        "roots": [{"id": format!("src_{}", "04".repeat(16)), "canonical_path": "/work",
            "aliases": [], "owner": true}],
        "positive_includes": null, "denies": [],
    }))?;
    let reviewed = Some((policy, CatalogRevision::INITIAL));
    let nobody = |_: ControlMethod| async { panic!("nothing is looked up") };
    let refused = || ControlResponse::Failure {
        code: "catalog_preview_changed".into(),
    };
    let answer = measure_policy(refused(), reviewed.clone(), Default::default(), nobody).await;
    assert!(
        matches!(answer, ControlResponse::Failure { code } if code == "catalog_preview_changed")
    );
    let accepted = || ControlResponse::CatalogPolicyMeasured {
        request_digest: Sha256Digest::from_bytes([5; 32]),
        size_check: SizeCheck::Unavailable {},
        generated_files: None,
    };
    let answer = measure_policy(accepted(), None, Default::default(), nobody).await;
    assert!(matches!(
        answer,
        ControlResponse::CatalogPolicyMeasured { .. }
    ));
    let asked = std::cell::Cell::new(false);
    let answer = measure_policy(accepted(), reviewed, Default::default(), |method| {
        asked.set(matches!(
            method,
            ControlMethod::CatalogDetail {
                expected_catalog_revision: Some(CatalogRevision::INITIAL),
                ..
            }
        ));
        async { refused() }
    })
    .await;
    assert!(asked.get());
    assert_eq!(
        serde_json::to_value(answer)?["size_check"],
        serde_json::json!({"state": "unavailable"})
    );
    Ok(())
}

/// The walks end only when the test says so, as on a share that stopped
/// answering.
#[tokio::test]
async fn a_walk_that_never_ends_delays_nothing_and_keeps_its_place() -> Result<()> {
    static PLACES: Semaphore = Semaphore::const_new(1);
    let (release, held) = std::sync::mpsc::channel::<()>();
    let (told, stopped) = tokio::sync::oneshot::channel();
    let stuck = move |abandoned: &AtomicBool| {
        let _ = held.recv();
        let _ = told.send(abandoned.load(Ordering::Acquire));
        LikelyOmissions::of(&[], true)
    };
    let seen = within(&PLACES, Duration::from_millis(1), stuck).await;
    assert_eq!(seen, None);
    let next = within(&PLACES, WAIT, |_: &AtomicBool| {
        LikelyOmissions::of(&[], true)
    })
    .await;
    assert_eq!(next, None, "the only place is still taken");
    drop(release);
    assert!(stopped.await?, "the walk was told that nobody waits");
    let _place = PLACES.acquire().await?;
    Ok(())
}

/// A closed request drops its future.
#[tokio::test]
async fn a_look_whose_caller_goes_away_is_told_to_stop() -> Result<()> {
    static PLACES: Semaphore = Semaphore::const_new(1);
    let (started, running) = tokio::sync::oneshot::channel();
    let (told, stopped) = tokio::sync::oneshot::channel();
    let look = move |abandoned: &AtomicBool| {
        let _ = started.send(());
        while !abandoned.load(Ordering::Acquire) {
            std::thread::yield_now();
        }
        let _ = told.send(());
    };
    let caller = tokio::spawn(within(&PLACES, Duration::from_secs(600), look));
    running.await?;
    caller.abort();
    stopped.await?;
    let _place = PLACES.acquire().await?;
    Ok(())
}
