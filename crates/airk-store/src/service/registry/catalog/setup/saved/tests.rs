// SPDX-License-Identifier: Apache-2.0
use super::*;
use airk_core::{
    catalog_setup::MAX_SETUP_EXCLUSIONS,
    index_catalog::PathScope,
    remembered_folders::{FolderNumber, RememberedFolder},
};

fn receipt(name: &str, paths: &[String]) -> Result<IndexSetupReceipt> {
    let (_temp, mut registry, mut request) = super::super::tests::fixture()?;
    request.name = name.into();
    request.exclusions = canonical_setup_exclusions(
        paths
            .iter()
            .map(|path| SetupExclusion {
                source: request.sources[0].canonical_path.clone(),
                kind: PathScope::Subtree,
                path: path.clone(),
                size: None,
            })
            .collect(),
    );
    registry.reserve_index_setup(&request)
}

/// The largest numbers that a file system can give.
fn largest(rule_id: DenyId) -> AtPath {
    let number = FolderNumber::new(u128::MAX, Some(i64::MIN));
    AtPath::Folder(RememberedFolder {
        rule_id,
        volume: Some(u64::MAX),
        source: number,
        folder: number,
        place: FolderPlace::AtPath,
    })
}

fn reviewed(receipt: &IndexSetupReceipt, at: fn(DenyId) -> AtPath) -> Result<Reviewed> {
    let rules = followed(receipt)?.into_iter();
    Ok(rules.map(|rule| (rule, at(rule))).collect())
}

/// The row of the largest setup, and of an index with a tricky name.
#[test]
fn the_reviewed_folders_are_kept_beside_the_receipt_and_come_back_whole() -> Result<()> {
    let most = |count| {
        (0..count)
            .map(|n| format!("folder-{n}"))
            .collect::<Vec<_>>()
    };
    for (name, paths) in [
        ("Index", most(MAX_SETUP_EXCLUSIONS)),
        ("a\",\"reviewed_folders\":[]", most(1)),
    ] {
        let receipt = receipt(name, &paths)?;
        for at in [
            largest as fn(DenyId) -> AtPath,
            |_| AtPath::NotThere,
            |_| AtPath::NoCreationTime(FolderNumber::new(7, None)),
        ] {
            let saved = SavedSetup::new(receipt.clone(), Some(reviewed(&receipt, at)?))?;
            let bytes = saved.encode()?;
            assert!(serde_json::from_slice::<serde_json::Value>(&bytes)?.is_object());
            assert!(bytes.len() <= MAX_ROW_BYTES, "{}", bytes.len());
            assert_eq!(SavedSetup::decode(&bytes)?, saved);
        }
        let plain = SavedSetup::new(receipt.clone(), None)?;
        assert_eq!(plain.encode()?, serde_json::to_vec(&receipt)?);
        assert_eq!(SavedSetup::decode(&plain.encode()?)?, plain);
    }
    Ok(())
}

#[test]
fn a_review_of_something_else_is_refused() -> Result<()> {
    let receipt = receipt("Index", &["one".to_owned(), "two".to_owned()])?;
    let whole = reviewed(&receipt, largest)?;
    let refused = |reviewed: Reviewed| SavedSetup::new(receipt.clone(), Some(reviewed)).is_err();
    assert!(!refused(whole.clone()));
    assert!(refused(Vec::new()));
    assert!(refused(whole[..1].to_vec()));
    assert!(refused(vec![whole[1].clone(), whole[0].clone()]));
    assert!(refused(vec![
        (whole[0].0, whole[1].1.clone()),
        whole[1].clone()
    ]));
    let mut moved = whole.clone();
    if let AtPath::Folder(folder) = &mut moved[0].1 {
        folder.place = FolderPlace::Gone;
    }
    assert!(refused(moved));

    // Bytes that no AIRK wrote.
    let bytes = SavedSetup::new(receipt.clone(), Some(whole))?.encode()?;
    let text = String::from_utf8(bytes)?;
    for damaged in [
        text[..text.len() - 1].to_owned(),
        format!("{},\"more\":1}}", &text[..text.len() - 1]),
        text.replacen("\"schema\":1", "\"schema\":1,\"more\":1", 1),
        text.replace("reviewed_folders", "reviewed_folder"),
        text.replacen(']', &format!("]{}", " ".repeat(MAX_REVIEWED_BYTES)), 1),
    ] {
        assert!(SavedSetup::decode(damaged.as_bytes()).is_err(), "{damaged}");
    }
    Ok(())
}
