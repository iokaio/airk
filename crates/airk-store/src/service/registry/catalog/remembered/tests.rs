// SPDX-License-Identifier: Apache-2.0
use super::*;
use airk_core::{
    identity::Incarnation,
    index_catalog::{CatalogRevision, PathScope},
    source_policy::DenyReason,
};

/// Another drive can lie inside a source folder. Its numbers do not belong to the
/// source folder, so AIRK cannot follow a folder there, whatever that drive says
/// about it.
#[test]
fn a_folder_on_another_volume_than_its_source_is_not_followed() -> Result<()> {
    let owner = tempfile::tempdir()?;
    let base = owner.path().canonicalize()?;
    std::fs::create_dir(base.join("secret"))?;
    let id = Incarnation::from_bytes([1; 16]);
    let root = SourceRoot {
        id: airk_core::index_catalog::SourceRootId::from_identity(id),
        canonical_path: base.to_str().context("path")?.into(),
        aliases: vec![],
        owner: true,
    };
    let rule = |path: &str| DenyRule {
        source_root_id: root.id,
        kind: PathScope::Subtree,
        path: path.into(),
        rule_id: DenyId::from_identity(id),
        reason: DenyReason::Trim,
        created_epoch: CatalogRevision::INITIAL,
        size: None,
    };
    let (held, source) = open_source(&root)?;
    let folder = FolderIdentity::of(&base.join("secret"))?.context("folder")?;
    let look = |source: &FolderIdentity, path: &str| look_at(&held, &root, source, &rule(path));
    if folder.lasts() {
        assert!(matches!(look(&source, "secret")?, AtPath::Folder(_)));
    }
    let elsewhere = FolderIdentity {
        volume: source.volume ^ 1,
        ..source
    };
    let found = look(&elsewhere, "secret")?;
    assert_eq!(found, AtPath::NoCreationTime(number(&folder)));
    assert_eq!(look(&elsewhere, "later")?, AtPath::NotThere);
    Ok(())
}
