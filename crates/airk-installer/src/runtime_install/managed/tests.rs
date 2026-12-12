// SPDX-License-Identifier: Apache-2.0
use super::*;

pub(in crate::runtime_install) fn fixture(
    lifecycle: ManagedLifecycle,
) -> Result<(tempfile::TempDir, PathBuf, Managed)> {
    fixture_with_layout(lifecycle, false)
}
fn fixture_with_layout(
    lifecycle: ManagedLifecycle,
    historical: bool,
) -> Result<(tempfile::TempDir, PathBuf, Managed)> {
    fixture_with_origin(lifecycle, historical, false)
}

pub(in crate::runtime_install) fn reserved_fixture(
    lifecycle: ManagedLifecycle,
) -> Result<(tempfile::TempDir, PathBuf, Managed)> {
    fixture_with_origin(lifecycle, false, true)
}

fn fixture_with_origin(
    lifecycle: ManagedLifecycle,
    historical: bool,
    reserved: bool,
) -> Result<(tempfile::TempDir, PathBuf, Managed)> {
    let owner = airk_host::test_support::tempdir()?;
    let root = owner.path().join("metadata");
    local_ipc::prepare_root(&root)?;
    if !reserved {
        layout::initialize(&root, Some(&root), RuntimeChannel::Stable)?;
    }
    let source = owner.path().join("provider");
    fs::create_dir(&source)?;
    let identity = if historical {
        super::super::tests::historical_pair_fixture(&source)?
    } else {
        super::super::tests::fixture(&source)?
    };
    let source = source.canonicalize()?;
    let policy = Managed {
        schema: 1,
        install: root.canonicalize()?,
        source: source.clone(),
        approval: Approval {
            schema: 1,
            manifest_sha256: identity,
            version: if historical {
                super::super::tests::HISTORICAL_PAIR_VERSION
            } else {
                env!("CARGO_PKG_VERSION")
            }
            .into(),
            verification_basis: VerificationBasis::OrganizationDigest,
        },
        executable_sha256: runtime_pair::digest_file(&source.join(main_name()))?,
        lifecycle,
    };
    if reserved {
        let canonical_root = root.canonicalize()?;
        let lock = install_lock(&root)?;
        let authority = InstallerAuthority {
            root: &canonical_root,
            _lock: &lock,
        };
        let reservation =
            catalog::VerifiedManagedReservation::prepare(&authority, &policy, &canonical_root)?;
        layout::initialize_managed(
            &canonical_root,
            Some(&canonical_root),
            RuntimeChannel::Stable,
            &reservation,
        )?;
    } else {
        replace_json(&root, POLICY, &policy)?;
    }
    Ok((owner, root, policy))
}

#[test]
fn container_entrypoint_requires_the_pinned_service_image() -> Result<()> {
    let owner = airk_host::test_support::tempdir()?;
    let split = owner.path().join("split");
    fs::create_dir(&split)?;
    let approved = super::super::tests::split_pair_fixture(&split)?;
    let service = split.join(super::super::tests::split_fixture_service_name());
    require_container_entrypoint(&split, &approved, &service)?;
    assert!(
        require_container_entrypoint(&split, &approved, &split.join(main_name()))
            .unwrap_err()
            .to_string()
            .contains("own service executable")
    );
    assert!(require_container_entrypoint(&split, &"0".repeat(64), &service).is_err());

    let legacy = owner.path().join("legacy");
    fs::create_dir(&legacy)?;
    let approved = super::super::tests::fixture(&legacy)?;
    require_container_entrypoint(&legacy, &approved, &legacy.join(main_name()))?;
    assert!(require_container_entrypoint(&legacy, &approved, &service).is_err());
    Ok(())
}

#[test]
fn pinned_provider_files_are_verified_without_copying_into_user_installation() -> Result<()> {
    let (_owner, root, policy) = fixture(ManagedLifecycle::UserOnDemand)?;
    let original = fs::read(policy.source.join(main_name()))?;
    let (main, approval) = verify_runtime(&root, &policy.approval.manifest_sha256)?;
    assert_eq!(main, policy.source.join(main_name()));
    assert_eq!(approval, policy.approval);
    assert!(!root.join("runtimes").exists());
    assert!(!launcher_path(&root).exists());
    assert!(require_unmanaged(&root).is_err());
    assert_eq!(fs::read(&main)?, original);
    Ok(())
}

#[test]
fn unlisted_or_changed_provider_files_are_preserved_and_block_execution() -> Result<()> {
    let (_owner, root, policy) = fixture(ManagedLifecycle::UserOnDemand)?;
    let unknown = policy.source.join("unlisted-library.dll");
    fs::write(&unknown, b"Preserve unlisted provider bytes.")?;
    assert!(verify_runtime(&root, &policy.approval.manifest_sha256).is_err());
    assert_eq!(fs::read(&unknown)?, b"Preserve unlisted provider bytes.");
    fs::remove_file(unknown)?;
    let main = policy.source.join(main_name());
    fs::write(&main, b"Changed provider executable.")?;
    assert!(verify_runtime(&root, &policy.approval.manifest_sha256).is_err());
    assert_eq!(fs::read(&main)?, b"Changed provider executable.");
    assert!(
        read(&root)?.is_some(),
        "policy diagnosis should survive unavailable provider code"
    );
    Ok(())
}

#[test]
fn client_preparation_preserves_single_main_and_historical_owned_copy_contracts() -> Result<()> {
    for historical in [false, true] {
        let (_owner, root, policy) = fixture_with_layout(ManagedLifecycle::External, historical)?;
        let before = fs::read(root.join(POLICY))?;
        let (main, _) = policy.verify()?;
        let (_, _, inventory) = policy.verify_inventory_checked(&|| Ok(()))?;
        prepare_launcher(&root, &main, &inventory)?;
        if historical {
            assert_eq!(
                runtime_pair::digest_file(&verified_launcher(&root)?)?,
                inventory.files[standalone_launcher_name(&inventory.os, &inventory.version)?
                    .unwrap_or(main_name())]
            );
        } else {
            assert!(!launcher_path(&root).exists());
            assert!(!root.join("launcher.json").exists());
            prepare_client_launcher(&root, &main, &policy.approval, &inventory)?;
            assert!(!launcher_path(&root).exists());
            assert!(!root.join("launcher.json").exists());
        }
        prepare_launcher(&root, &main, &inventory)?;
        assert_eq!(fs::read(root.join(POLICY))?, before);
        assert!(!root.join("airk-embed.exe").exists());
        assert!(!root.join("airk-embed").exists());
        assert!(!root.join("runtimes").exists());
        assert!(!root.join("selected.json").exists());
        assert!(!layout::control(&root)?.exists());
        assert!(require_unmanaged(&root).is_err());
        fs::write(launcher_path(&root), b"Changed owned client copy")?;
        if historical {
            assert!(prepare_launcher(&root, &main, &inventory).is_err());
        } else {
            prepare_launcher(&root, &main, &inventory)?;
            prepare_client_launcher(&root, &main, &policy.approval, &inventory)?;
            assert!(!root.join("launcher.json").exists());
        }
        assert_eq!(
            fs::read(launcher_path(&root))?,
            b"Changed owned client copy"
        );
        assert_eq!(runtime_pair::digest_file(&main)?, policy.executable_sha256);
    }
    Ok(())
}

#[test]
fn foreign_policy_cannot_rebind_an_installation() -> Result<()> {
    let (_owner, root, mut policy) = fixture(ManagedLifecycle::External)?;
    policy.install = root.join("foreign-installation");
    replace_json(&root, POLICY, &policy)?;
    let before = fs::read(root.join(POLICY))?;
    assert!(read(&root).is_err());
    assert!(require_unmanaged(&root).is_err());
    assert_eq!(fs::read(root.join(POLICY))?, before);
    Ok(())
}

#[test]
fn unavailable_external_supervisor_never_spawns_a_user_process_or_selects_unverified_health()
-> Result<()> {
    let (_owner, root, policy) = fixture(ManagedLifecycle::External)?;
    tokio::runtime::Runtime::new()?.block_on(async {
        assert!(ensure(&root).await.is_err());
    });
    assert!(!root.join("selected.json").exists());
    assert!(!root.join("bootstrap.json").exists());
    assert!(!fs::read_dir(&root)?.any(|entry| {
        entry.is_ok_and(|entry| entry.file_name().to_string_lossy().starts_with("startup-"))
    }));
    assert_eq!(
        runtime_pair::digest_file(&policy.source.join(main_name()))?,
        policy.executable_sha256
    );
    Ok(())
}

#[test]
fn invalid_managed_selection_is_a_policy_failure_instead_of_supervisor_unavailability() -> Result<()>
{
    let (_owner, root, _policy) = fixture(ManagedLifecycle::External)?;
    fs::write(root.join("selected.json"), b"Unrecognized selection bytes.")?;
    let error = tokio::runtime::Runtime::new()?
        .block_on(async { ensure(&root).await })
        .err()
        .context("invalid managed selection was accepted")?;
    assert!(error.downcast_ref::<SupervisorUnavailable>().is_none());
    assert_eq!(
        fs::read(root.join("selected.json"))?,
        b"Unrecognized selection bytes."
    );
    Ok(())
}

#[test]
fn detach_preserves_provider_payload_state_and_an_external_owner() -> Result<()> {
    let (_owner, root, policy) = fixture(ManagedLifecycle::External)?;
    let control = layout::control(&root)?;
    local_ipc::prepare_root(&control)?;
    let lease = airk_store::service::ServiceLease::acquire(&control)?;
    let before = fs::read(policy.source.join(main_name()))?;
    tokio::runtime::Runtime::new()?.block_on(async {
        let result = detach(&root).await?;
        assert_eq!(result["external_supervisor_continues"], true);
        Ok::<(), anyhow::Error>(())
    })?;
    assert!(airk_store::service::ServiceLease::acquire(&control).is_err());
    assert_eq!(fs::read(policy.source.join(main_name()))?, before);
    assert!(control.exists());
    assert!(!root.join(POLICY).exists());
    assert!(!root.join(DETACH).exists());
    drop(lease);
    Ok(())
}

#[test]
fn user_managed_detach_does_not_require_provider_files_to_remain_present() -> Result<()> {
    let (_owner, root, policy) = fixture(ManagedLifecycle::UserOnDemand)?;
    let missing = policy.source.join(main_name());
    let retained = policy.source.join("provider-retained-main");
    fs::rename(&missing, &retained)?;
    tokio::runtime::Runtime::new()?.block_on(async { detach(&root).await })?;
    assert!(retained.exists());
    assert!(!missing.exists());
    assert!(!root.join(POLICY).exists());
    Ok(())
}

#[test]
fn interrupted_detach_resumes_after_reference_removal_without_touching_provider() -> Result<()> {
    let (_owner, root, policy) = fixture(ManagedLifecycle::External)?;
    replace_json(&root, DETACH, &policy)?;
    fs::remove_file(root.join(POLICY))?;
    let before = fs::read(policy.source.join(main_name()))?;
    tokio::runtime::Runtime::new()?.block_on(async { detach(&root).await })?;
    assert_eq!(fs::read(policy.source.join(main_name()))?, before);
    assert!(!root.join(DETACH).exists());
    Ok(())
}
