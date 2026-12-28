// SPDX-License-Identifier: Apache-2.0
//! An older AIRK reserved a new folder with an exclusion and stopped before it was
//! done. It saved no review, so the setup does not go on (Decision 210). Its owner
//! removes the folder and adds it again, and nothing of it stays taken.
use super::*;
use airk_core::{
    catalog_setup::{IndexSetupDraft, IndexSetupSelection, SetupExclusionSelection, SetupStage},
    catalog_source_draft::{SourceMutationDraftSelection, SourceMutationSelection},
    index_catalog::PathScope,
};
use airk_store::service::ProjectLease;

/// Every client asks for the epoch first. That also clears away removed folders.
async fn new_key(service: &Service, nonce: u8) -> Result<RequestKey> {
    let epoch = service
        .management
        .request(ControlMethod::RequestEpoch)
        .await;
    let ControlResponse::RequestEpoch { namespace, epoch } = epoch else {
        anyhow::bail!("epoch: {}", told(&epoch));
    };
    Ok(RequestKey {
        namespace,
        epoch,
        nonce: Incarnation::from_bytes([nonce; 16]),
    })
}

async fn reviewed(service: &Service, nonce: u8, excluded: &str) -> Result<IndexSetupDraft> {
    let key = new_key(service, nonce).await?;
    let saved = service.saved()?;
    let base = service._owner.path().canonicalize()?;
    let path = |name: &str| base.join(name).to_str().map(str::to_owned).context("path");
    let selection = IndexSetupSelection {
        key,
        expected_catalog_revision: saved.catalog_state()?.context("catalog")?.revision,
        name: "Added folder".into(),
        primary_root: path("added")?,
        data_root: path("added-data")?,
        collection: "added".into(),
        additional_roots: Vec::new(),
        setup_watch: false,
        exclusions: vec![SetupExclusionSelection {
            root: None,
            kind: PathScope::Subtree,
            path: excluded.into(),
        }],
        generated_files: None,
    };
    drop(saved);
    let review = ControlMethod::CatalogIndexSetupDraft { selection };
    match service.management.request(review).await {
        ControlResponse::CatalogIndexSetupDraft { draft, .. } => Ok(draft),
        other => anyhow::bail!("{}", told(&other)),
    }
}

async fn apply(service: &Service, draft: &IndexSetupDraft) -> ControlResponse {
    let draft = draft.clone();
    let apply = ControlMethod::CatalogIndexSetupApply { draft };
    service.management.request(apply).await
}

/// The owner removes the folder, as every client asks for it.
async fn remove(service: &Service, id: IndexId, nonce: u8) -> Result<()> {
    let key = new_key(service, nonce).await?;
    let saved = service.saved()?;
    let selection = SourceMutationDraftSelection {
        key,
        expected_catalog_revision: saved.catalog_state()?.context("catalog")?.revision,
        index_id: id,
        change: SourceMutationSelection::RetireIndex,
    };
    drop(saved);
    let review = ControlMethod::CatalogSourceMutationDraft { selection };
    let draft = match service.management.request(review).await {
        ControlResponse::CatalogSourceMutationDraft { draft, .. } => draft,
        other => anyhow::bail!("removal: {}", told(&other)),
    };
    applied(&service.apply(draft.request, draft.preview_digest).await);
    Ok(())
}

async fn purge(service: &Service, id: IndexId) -> Result<()> {
    let detail = (service.saved()?).catalog_detail(&CatalogEntity::Index { id }, None)?;
    let Some(CatalogItem::Index(index)) = detail.item else {
        anyhow::bail!("the removed folder keeps its index files")
    };
    let purge = CatalogOperation::PurgeIndex {
        id,
        expected_definition_revision: index.definition_revision,
    };
    let (request, response) = service.preview(purge).await?;
    let ControlResponse::CatalogPreview { preview_digest, .. } = response else {
        anyhow::bail!("purge: {}", told(&response));
    };
    applied(&service.apply(request, preview_digest).await);
    Ok(())
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn an_older_reservation_without_its_review_is_removed_and_made_anew() -> Result<()> {
    tokio::try_join!(made_anew(false), made_anew(true)).map(drop)
}

async fn made_anew(prepared: bool) -> Result<()> {
    let service = Service::start(eyes_here())?;
    let source = service._owner.path().canonicalize()?.join("added");
    std::fs::create_dir_all(source.join("secret"))?;
    let old = reviewed(&service, 41, "secret").await?;
    let binding = old.request.registration.binding;

    // The setup is accepted and cannot go further while another holds the index.
    let held = ProjectLease::acquire(&service.root, binding)?;
    let stopped = apply(&service, &old).await;
    assert!(matches!(
        stopped,
        ControlResponse::CatalogOutcomeUnknown { .. }
    ));
    drop(held);
    let receipt = (service.saved()?)
        .index_setup_receipt(old.request.caller, &old.request.key)?
        .context("the reservation")?;
    assert_eq!(receipt.stage, SetupStage::Reserved);
    if prepared {
        let control = &service.root;
        let review = airk_catalog_control::catalog_index_setup::review(control, &old.request)?;
        airk_catalog_control::catalog_index_setup::prepare(&service.saved()?, control, review)?;
    }
    rusqlite::Connection::open(service.root.join("service-1.4.sqlite3"))?.execute(
        "UPDATE index_operation_receipts SET payload=?1 WHERE id=?2",
        rusqlite::params![
            serde_json::to_vec(&receipt)?,
            receipt.operation_id.to_string()
        ],
    )?;

    std::fs::rename(source.join("secret"), source.join("renamed"))?;
    let refused = apply(&service, &old).await;
    assert!(
        matches!(&refused, ControlResponse::Failure { code } if code == "change_review_expired"),
        "{}",
        told(&refused)
    );

    remove(&service, receipt.index_id, 43).await?;
    purge(&service, receipt.index_id).await?;
    // The service deletes the empty index files that the setup had made.
    let deleted = Instant::now() + Duration::from_secs(30);
    while !service.saved()?.project_removal_complete(binding)? {
        anyhow::ensure!(Instant::now() < deleted, "the index files stay");
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    let fresh = reviewed(&service, 42, "renamed").await.context("fresh")?;
    let done = apply(&service, &fresh).await;
    assert!(
        matches!(&done, ControlResponse::CatalogIndexSetupApplied { receipt }
            if receipt.stage == SetupStage::Ready),
        "{}",
        told(&done)
    );
    assert_eq!(service.saved()?.remembered_folders(binding)?.len(), 1);
    Ok(())
}
