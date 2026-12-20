// SPDX-License-Identifier: Apache-2.0
//! Native administrative capture retains policy and exact source locations.
use airk_core::{
    identity::Incarnation,
    index_catalog::{CatalogRevision, DenyId, IndexId, PathScope, SourceRootId},
    service::ProjectRegistration,
    source_policy::{DenyReason, DenyRule, POLICY_SCHEMA, SourcePolicy, SourceRoot},
};
use airk_kernel::Kernel;
use anyhow::{Context, Result};
use std::{fs, path::Path};

fn owner() -> Result<tempfile::TempDir> {
    Ok(match std::env::var_os("AIRK_PRIVATE_CENSUS_BASE") {
        Some(base) => tempfile::Builder::new()
            .prefix("airk-admin-capture-")
            .tempdir_in(base)?,
        None => tempfile::tempdir()?,
    })
}

#[test]
fn retained_agent_edits_are_not_administrative_inputs_without_a_policy() -> Result<()> {
    let owner = owner()?;
    let root = owner.path().join("source");
    let archive = root.join(".AiRk/agent-edits/v1/transaction");
    let data = owner.path().join("data");
    fs::create_dir_all(&archive)?;
    fs::create_dir(&data)?;
    let ordinary = root.join("public.json");
    let displaced = archive.join("displaced.json");
    fs::write(&ordinary, b"{\"public\":true}")?;
    fs::write(&displaced, b"{\"private\":true}")?;
    let kernel = Kernel::open(&root, Some(data))?;
    let pin = kernel.prepare_source_input(&ordinary, 1024)?;
    assert_eq!(
        kernel.verified_source_input(&pin, 1024)?,
        b"{\"public\":true}"
    );
    assert!(kernel.prepare_source_input(&displaced, 1024).is_err());
    assert_eq!(fs::read(&displaced)?, b"{\"private\":true}");
    Ok(())
}

fn restrict(kernel: &Kernel) -> Result<()> {
    let registration = ProjectRegistration::new(
        kernel
            .root()
            .canonicalize()?
            .to_str()
            .context("root UTF-8")?
            .into(),
        kernel
            .data_dir()
            .canonicalize()?
            .to_str()
            .context("data UTF-8")?
            .into(),
        kernel.collection().into(),
    )?;
    let root_id = SourceRootId::from_identity(Incarnation::from_bytes([122; 16]));
    let policy = SourcePolicy {
        schema: POLICY_SCHEMA.into(),
        index_id: IndexId::from_identity(Incarnation::from_bytes([121; 16])),
        owner_binding: registration.binding,
        namespace: "collections-1.4".into(),
        collection: kernel.collection().into(),
        epoch: CatalogRevision::INITIAL,
        roots: vec![SourceRoot {
            id: root_id,
            canonical_path: registration.root,
            aliases: vec![],
            owner: true,
        }],
        positive_includes: None,
        denies: vec![DenyRule {
            source_root_id: root_id,
            kind: PathScope::Subtree,
            path: "private".into(),
            rule_id: DenyId::from_identity(Incarnation::from_bytes([123; 16])),
            reason: DenyReason::Trim,
            created_epoch: CatalogRevision::INITIAL,
        }],
    };
    kernel.apply_source_policy(&policy, Incarnation::from_bytes([124; 16]))?;
    Ok(())
}

#[test]
fn native_administrative_pins_preserve_canonical_identity_and_permanent_denials() -> Result<()> {
    let owner = owner()?;
    let root = owner.path().join("source");
    let data = owner.path().join("data");
    fs::create_dir_all(root.join("private"))?;
    fs::create_dir_all(&data)?;
    fs::write(root.join("allowed.json"), b"{\"allowed\":true}")?;
    fs::write(root.join("private/denied.json"), b"{\"denied\":true}")?;
    let kernel = Kernel::open_service_collection(&root, Some(data), "default")?;
    kernel.configure_vectors(false)?;
    restrict(&kernel)?;
    let allowed = root.join("allowed.json").canonicalize()?;
    let pin = kernel.prepare_source_input(&allowed, 1024)?;
    assert_eq!(Path::new(&pin.path), allowed);
    assert_eq!(
        kernel.verified_source_input(&pin, 1024)?,
        b"{\"allowed\":true}"
    );
    assert!(
        kernel
            .prepare_source_input(&root.join("private/denied.json"), 1024)
            .is_err()
    );
    fs::write(
        root.join("tokenizer.json"),
        br#"{"schema":2,"tokenizer_file":"asset.json"}"#,
    )?;
    let calibration = kernel
        .usage_calibrate(airk_kernel::usage::CalibrationRequest {
            tokenizer: &root.join("tokenizer.json"),
            baseline: &allowed,
            returned: &allowed,
            generation: 1,
            content_kind: airk_core::usage::ContentKind::PlainText,
            record: false,
        })
        .err()
        .context("denied calibration input directory accepted")?;
    assert!(calibration.is::<airk_kernel::SourcePolicyReadUnavailable>());
    fs::write(&allowed, b"{\"allowed\":false}")?;
    assert!(kernel.verified_source_input(&pin, 1024).is_err());
    Ok(())
}

#[cfg(unix)]
#[test]
fn pinned_inputs_refuse_late_leaf_and_directory_redirects() -> Result<()> {
    use std::os::unix::fs::symlink;
    let owner = owner()?;
    let root = owner.path().canonicalize()?;
    let allowed = root.join("allowed");
    let denied = root.join("denied");
    for directory in [&allowed, &denied] {
        fs::create_dir(directory)?;
        fs::write(directory.join("selection.json"), b"{}")?;
    }
    let prepared =
        airk_kernel::service_configuration::prepare_input(&allowed.join("selection.json"), 16_384)?;
    fs::remove_file(allowed.join("selection.json"))?;
    symlink(
        denied.join("selection.json"),
        allowed.join("selection.json"),
    )?;
    assert!(airk_kernel::service_configuration::verified_input(&prepared, 16_384).is_err());
    fs::remove_file(allowed.join("selection.json"))?;
    fs::rename(&allowed, root.join("retained-allowed"))?;
    symlink(&denied, &allowed)?;
    assert!(airk_kernel::service_configuration::verified_input(&prepared, 16_384).is_err());
    Ok(())
}
