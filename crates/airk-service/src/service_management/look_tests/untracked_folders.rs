// SPDX-License-Identifier: Apache-2.0
//! The owner's review of a new folder names the excluded folders that AIRK cannot
//! follow, before anything is added (Decision 210).
use super::*;
use airk_core::{
    catalog_setup::{IndexSetupSelection, SetupAdditionalRoot, SetupExclusionSelection},
    index_catalog::PathScope,
};

/// The reply to the review of one folder with an additional source folder. Both
/// have a folder `secret`.
async fn reviewed(service: &Service, nonce: u8) -> Result<serde_json::Value> {
    let epoch = service
        .management
        .request(ControlMethod::RequestEpoch)
        .await;
    let ControlResponse::RequestEpoch { namespace, epoch } = epoch else {
        anyhow::bail!("epoch: {}", told(&epoch));
    };
    let base = service._owner.path().canonicalize()?;
    let path = |name: &str| base.join(name).to_str().map(str::to_owned).context("path");
    let excluded = |root: Option<&str>, kind, path: &str| SetupExclusionSelection {
        root: root.map(str::to_owned),
        kind,
        path: path.into(),
    };
    let selection = IndexSetupSelection {
        key: RequestKey {
            namespace,
            epoch,
            nonce: Incarnation::from_bytes([nonce; 16]),
        },
        expected_catalog_revision: (service.saved()?.catalog_state()?.context("catalog")?).revision,
        name: "Added folder".into(),
        primary_root: path("added")?,
        data_root: path("added-data")?,
        collection: "added".into(),
        additional_roots: vec![SetupAdditionalRoot {
            alias: "shared".into(),
            path: path("shared")?,
        }],
        setup_watch: false,
        exclusions: vec![
            excluded(None, PathScope::Exact, "notes.txt"),
            excluded(Some("shared"), PathScope::Subtree, "secret"),
            excluded(None, PathScope::Subtree, "secret"),
            excluded(None, PathScope::Subtree, "later"),
        ],
        generated_files: None,
    };
    let review = ControlMethod::CatalogIndexSetupDraft { selection };
    Ok(serde_json::to_value(
        service.management.request(review).await,
    )?)
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_review_of_a_new_folder_names_what_airk_cannot_follow_and_is_then_applied() -> Result<()>
{
    let service = Service::start(eyes_here())?;
    let base = service._owner.path().canonicalize()?;
    for folder in ["added/secret", "shared/secret"] {
        std::fs::create_dir_all(base.join(folder))?;
    }
    std::fs::write(base.join("added/notes.txt"), "notes")?;
    let plain = reviewed(&service, 41).await?;
    assert_eq!(plain["status"], "catalog_index_setup_draft", "{plain}");
    assert!(plain.get("untracked_folders").is_none(), "{plain}");

    let shared = base.join("shared").to_str().context("path")?.to_owned();
    let reviews = service.gate.reviewed_folders();
    reviews.put_elsewhere(&shared, "secret");
    let named = reviewed(&service, 42).await?;
    let list = serde_json::json!([{"source": shared, "path": "secret"}]);
    assert_eq!(named["untracked_folders"], list, "{named}");
    // The list is no part of what the owner approves, and one review tells it
    // every time.
    let draft = named["draft"].to_string();
    assert!(!draft.contains("untracked"), "{draft}");
    let draft: airk_core::catalog_setup::IndexSetupDraft = serde_json::from_str(&draft)?;
    assert_eq!(
        named["request_digest"],
        serde_json::json!(draft.request.identity()?)
    );
    assert_eq!(reviewed(&service, 42).await?, named);

    let applied = ControlMethod::CatalogIndexSetupApply { draft };
    let applied = service.management.request(applied).await;
    let text = serde_json::to_string(&applied)?;
    assert!(
        matches!(&applied, ControlResponse::CatalogIndexSetupApplied { .. }),
        "{text}"
    );
    assert!(!text.contains("untracked"), "{text}");
    Ok(())
}
