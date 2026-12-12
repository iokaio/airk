// SPDX-License-Identifier: Apache-2.0
use super::*;

fn fixture() -> Result<(tempfile::TempDir, PathBuf, String)> {
    let owner = airk_host::test_support::tempdir()?;
    let root = owner.path().canonicalize()?.join("installation");
    local_ipc::prepare_root(&root)?;
    local_ipc::prepare_root(&root.join("runtimes"))?;
    let directory = root.join("fixture");
    local_ipc::prepare_root(&directory)?;
    let identity = super::super::tests::historical_pair_fixture(&directory)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(directory.join("notices"), fs::Permissions::from_mode(0o700))?;
    }
    replace_json(
        &directory,
        "approval.json",
        &Approval {
            schema: 1,
            manifest_sha256: identity.clone(),
            version: super::super::tests::HISTORICAL_PAIR_VERSION.into(),
            verification_basis: VerificationBasis::OrganizationDigest,
        },
    )?;
    fs::rename(directory, root.join("runtimes").join(&identity))?;
    Ok((owner, root, identity))
}

fn old_launcher(root: &Path) -> Result<Vec<u8>> {
    let bytes = b"Original known preceding launcher.".to_vec();
    fs::write(launcher_path(root), &bytes)?;
    replace_json(
        root,
        "launcher.json",
        &LauncherReceipt {
            schema: 1,
            sha256: format!("{:x}", Sha256::digest(&bytes)),
        },
    )?;
    Ok(bytes)
}

fn image(root: &Path, runtime: &str) -> Result<PathBuf> {
    let (main, _, inventory) = verify_runtime_inventory(root, runtime)?;
    launcher_image(runtime_pair::payload_root(&main)?, &inventory)
}

#[test]
fn modern_repair_never_creates_or_replaces_predecessor_launcher_or_receipt() -> Result<()> {
    for retained in [false, true] {
        let (_owner, root, identity) = super::super::tests::unselected_fixture()?;
        let (main, _) = verify_runtime(&root, &identity)?;
        let original = retained.then(|| old_launcher(&root)).transpose()?;
        let receipt = root.join("launcher.json");
        let receipt_before = retained.then(|| fs::read(&receipt)).transpose()?;
        assert!(replacement_guard(&root, &main)?.is_none());
        assert!(!repair(&root, &identity)?);
        assert!(begin_verified(&root, &identity, &main).is_err());
        assert!(!root.join(INTENT).try_exists()?);
        if retained {
            assert_eq!(fs::read(launcher_path(&root))?, original.unwrap());
            assert_eq!(fs::read(&receipt)?, receipt_before.unwrap());
        } else {
            assert!(!launcher_path(&root).try_exists()? && !receipt.try_exists()?);
        }
        // A pending historical transaction cannot be silently called repaired
        // or destroyed just because the new selected transport is HTTPS.
        let pending = b"Retain unresolved predecessor repair intent";
        fs::write(root.join(INTENT), pending)?;
        assert!(repair(&root, &identity).is_err());
        assert_eq!(fs::read(root.join(INTENT))?, pending);
    }
    Ok(())
}

#[cfg(windows)]
#[test]
fn modern_repair_does_not_require_write_access_to_retained_launcher() -> Result<()> {
    use std::os::windows::fs::OpenOptionsExt;
    let (_owner, root, identity) = super::super::tests::unselected_fixture()?;
    let (main, _) = verify_runtime(&root, &identity)?;
    let original = old_launcher(&root)?;
    let _held = OpenOptions::new()
        .read(true)
        .share_mode(1)
        .open(launcher_path(&root))?;
    assert!(replacement_guard(&root, &main)?.is_none());
    assert!(!repair(&root, &identity)?);
    assert_eq!(fs::read(launcher_path(&root))?, original);
    Ok(())
}

#[cfg(target_os = "macos")]
#[test]
fn selected_mac_client_refresh_and_exact_resume_preserve_explicit_stop_and_unknown_bytes()
-> Result<()> {
    let (_owner, root, identity) = fixture()?;
    let (main, approval, inventory) = verify_runtime_inventory(&root, &identity)?;
    let expected = image(&root, &identity)?;
    let control = root.join("independent-control-fixture");
    local_ipc::prepare_root(&control)?;
    let namespace = airk_kernel::service_broker::new_instance_id()?;
    drop(airk_store::service::registry::ServiceRegistry::open(
        &control, namespace,
    )?);
    let database = control.join("service-1.4.sqlite3");
    let connection = rusqlite::Connection::open(&database)?;
    connection.execute(
        "UPDATE service_lifecycle_state SET stopped=1 WHERE id=1",
        [],
    )?;
    drop(connection);
    let stopped_bytes = fs::read(&database)?;
    let old = old_launcher(&root)?;
    prepare_client_launcher(&root, &main, &approval, &inventory)?;
    assert_ne!(fs::read(launcher_path(&root))?, old);
    assert_eq!(
        runtime_pair::digest_file(&verified_launcher(&root)?)?,
        runtime_pair::digest_file(&expected)?
    );
    assert!(!root.join("selected.json").exists());
    assert!(!root.join("activation.json").exists());
    assert!(fs::read(&database)? == stopped_bytes);
    assert!(
        airk_store::service::registry::ServiceRegistry::open_saved(&control)?
            .service_explicitly_stopped()?
    );
    // A durable matching client-copy intent resumes without starting the service.
    old_launcher(&root)?;
    let mut intent = begin(&root, &identity)?;
    fs::write(intent.partial(&root), b"owned unfinished copy")?;
    intent.runtime = "f".repeat(64);
    replace_json(&root, INTENT, &intent)?;
    let partial_before = fs::read(intent.partial(&root))?;
    assert!(prepare_client_launcher(&root, &main, &approval, &inventory).is_err());
    assert_eq!(fs::read(intent.partial(&root))?, partial_before);
    intent.runtime = identity;
    replace_json(&root, INTENT, &intent)?;
    prepare_client_launcher(&root, &main, &approval, &inventory)?;
    assert!(pending(&root)?.is_none());
    assert!(fs::read(&database)? == stopped_bytes);
    fs::write(launcher_path(&root), b"unrecognized client image")?;
    assert!(prepare_client_launcher(&root, &main, &approval, &inventory).is_err());
    assert_eq!(
        fs::read(launcher_path(&root))?,
        b"unrecognized client image"
    );
    assert!(!root.join(INTENT).exists());
    Ok(())
}

#[cfg(windows)]
#[test]
fn launcher_in_use_is_rejected_before_any_repair_intent() -> Result<()> {
    use std::os::windows::fs::OpenOptionsExt;
    let (_owner, root, identity) = fixture()?;
    let old = old_launcher(&root)?;
    let main = image(&root, &identity)?;
    let held = OpenOptions::new()
        .read(true)
        .share_mode(1)
        .open(launcher_path(&root))?;
    let error = replacement_guard(&root, &main).unwrap_err();
    assert!(error.to_string().contains("airk_client_restart_required"));
    assert!(!root.join(INTENT).exists());
    assert!(!root.join("activation.json").exists());
    assert_eq!(fs::read(launcher_path(&root))?, old);
    drop(held);
    let guard = replacement_guard(&root, &main)?;
    assert!(guard.is_some());
    drop(guard);
    Ok(())
}

#[test]
fn missing_launcher_and_owned_partial_repair_from_approved_payload() -> Result<()> {
    let (_owner, root, identity) = fixture()?;
    old_launcher(&root)?;
    fs::remove_file(launcher_path(&root))?;
    let intent = begin(&root, &identity)?;
    fs::write(intent.partial(&root), b"unfinished")?;
    assert_eq!(pending(&root)?, Some(identity.clone()));
    assert!(require_settled(&root).is_err());
    let unknown = root.join(".airk-launcher-user-note.part");
    fs::write(&unknown, b"Preserve unrelated user bytes.")?;
    repair(&root, &identity)?;
    let main = image(&root, &identity)?;
    assert_eq!(
        runtime_pair::digest_file(&verified_launcher(&root)?)?,
        runtime_pair::digest_file(&main)?
    );
    assert!(pending(&root)?.is_none());
    assert!(!intent.partial(&root).exists());
    assert_eq!(fs::read(&unknown)?, b"Preserve unrelated user bytes.");
    Ok(())
}

#[test]
fn unknown_changed_oversized_and_aliased_launcher_files_are_preserved() -> Result<()> {
    let (_owner, root, identity) = fixture()?;
    fs::write(launcher_path(&root), b"Unknown launcher.")?;
    assert!(repair(&root, &identity).is_err());
    assert!(!root.join(INTENT).exists());
    let old = old_launcher(&root)?;
    let intent = begin(&root, &identity)?;
    fs::write(launcher_path(&root), b"User modified the launcher.")?;
    assert!(repair(&root, &identity).is_err());
    assert!(abort(&root).is_err());
    assert_eq!(
        fs::read(launcher_path(&root))?,
        b"User modified the launcher."
    );
    fs::write(launcher_path(&root), &old)?;
    let partial = intent.partial(&root);
    fs::write(&partial, vec![0; intent.bytes as usize + 1])?;
    assert!(repair(&root, &identity).is_err());
    assert!(abort(&root).is_err());
    fs::write(&partial, b"unfinished")?;
    let alias = root.join("unrelated-alias");
    fs::hard_link(&partial, &alias)?;
    assert!(repair(&root, &identity).is_err());
    assert!(abort(&root).is_err());
    assert_eq!(fs::read(&alias)?, b"unfinished");
    fs::remove_file(&alias)?;
    abort(&root)?;
    assert!(!root.join(INTENT).exists());
    assert!(!partial.exists());
    assert_eq!(fs::read(launcher_path(&root))?, old);
    Ok(())
}

#[test]
fn launcher_rename_child_fixture() -> Result<()> {
    let Some(root) = std::env::var_os("AIRK_LAUNCHER_RENAME_FIXTURE") else {
        return Ok(());
    };
    let root = PathBuf::from(root);
    let identity = std::env::var("AIRK_LAUNCHER_RUNTIME_FIXTURE")?;
    let _guard = install_lock(&root)?;
    let intent = begin(&root, &identity)?;
    copy(&root, &intent, &image(&root, &identity)?)?;
    fs::rename(intent.partial(&root), launcher_path(&root))?;
    sync_directory(&root)?;
    std::process::exit(80);
}

#[test]
fn process_death_after_rename_resumes_receipt_without_overwriting_the_image() -> Result<()> {
    let (_owner, root, identity) = fixture()?;
    old_launcher(&root)?;
    let mut command = Command::new(std::env::current_exe()?);
    command
        .args([
            "--exact",
            "runtime_install::launcher_repair::tests::launcher_rename_child_fixture",
            "--nocapture",
        ])
        .env("AIRK_LAUNCHER_RENAME_FIXTURE", &root)
        .env("AIRK_LAUNCHER_RUNTIME_FIXTURE", &identity)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    let status = airk_host::native_process::spawn(&mut command)?.wait()?;
    assert_eq!(status.code(), Some(80));
    assert!(verified_launcher(&root).is_err());
    assert!(abort(&root).is_err());
    let before = fs::read(launcher_path(&root))?;
    repair(&root, &identity)?;
    assert_eq!(fs::read(verified_launcher(&root)?)?, before);
    require_settled(&root)?;
    Ok(())
}

#[test]
fn uninstall_settles_only_existing_owned_repair_bytes() -> Result<()> {
    let (_owner, root, identity) = fixture()?;
    let old = old_launcher(&root)?;
    let intent = begin(&root, &identity)?;
    fs::write(intent.partial(&root), b"unfinished")?;
    settle_for_uninstall(&root)?;
    assert_eq!(fs::read(launcher_path(&root))?, old);
    let intent = begin(&root, &identity)?;
    copy(&root, &intent, &image(&root, &identity)?)?;
    fs::rename(intent.partial(&root), launcher_path(&root))?;
    settle_for_uninstall(&root)?;
    verified_launcher(&root)?;
    require_settled(&root)?;
    Ok(())
}
