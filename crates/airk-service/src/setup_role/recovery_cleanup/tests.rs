// SPDX-License-Identifier: Apache-2.0
use super::*;
use airk_ipc::test_support::PrivateTempDir;

const WINDOWS: &str = "airk-setup-recovery-0123456789abcdef0123456789abcdef";
const UNIX: &str = ".airk-setup-recovery.A1b2C3d4E5";
const OP: &str = "airk-setup-0123456789abcdef0123456789abcdef";
const SHA: &str = "1000000000000000000000000000000000000000000000000000000000000000";

fn fixture(name: &str) -> Result<(PrivateTempDir, PathBuf, OpenedDirectory)> {
    let temp = PrivateTempDir::new()?;
    let base = temp.path().join("isolated");
    airk_ipc::endpoint::prepare_root(&base)?;
    let path = base.join(name);
    airk_ipc::endpoint::prepare_root(&path)?;
    let parent = OpenedDirectory::open(&base)?;
    Ok((temp, path, parent))
}

fn file(folder: &Path, name: &str, bytes: &[u8]) -> Result<()> {
    files::write_owner_file(folder, name, bytes)
}

#[test]
fn recovery_names_are_exact_and_checkpoint_names_are_distinct() {
    for (host, accepted) in [
        (Host::Windows, WINDOWS),
        (Host::Linux, UNIX),
        (Host::Macos, UNIX),
    ] {
        assert_eq!(name_parts(host, accepted), Some(false));
        assert_eq!(
            name_parts(host, &format!("{accepted}.removing")),
            Some(true)
        );
        for bad in [
            ".airk-setup-recovery",
            ".airk-setup-recovery.123456789",
            ".airk-setup-recovery.123456789-",
            "airk-setup-recovery-0123456789abcdef0123456789abcdeF",
            "airk-setup-recovery-0123456789abcdef0123456789abcde",
            "airk-setup-recovery-0123456789abcdef0123456789abcdef.removing.removing",
        ] {
            assert_eq!(name_parts(host, bad), None, "{bad}");
        }
        assert_eq!(
            name_parts(host, if host == Host::Windows { UNIX } else { WINDOWS }),
            None
        );
    }
}

const CLEANUP_STAGE: &str = "airk-setup-cleanup-0123456789abcdef0123456789abcdef";

#[test]
fn windows_cleanup_stage_only_retires_the_exact_private_shape() -> Result<()> {
    for bad in [
        "airk-setup-cleanup-0123456789abcdef0123456789abcde",
        "airk-setup-cleanup-0123456789abcdef0123456789abcdeF",
        "airk-setup-cleanup-0123456789abcdef0123456789abcdef.removing",
        WINDOWS,
    ] {
        assert!(!windows_cleanup_stage(OsStr::new(bad)), "{bad}");
    }
    let name = OsStr::new(CLEANUP_STAGE);
    assert!(windows_cleanup_stage(name));
    assert!(name_parts(Host::Windows, CLEANUP_STAGE).is_none());
    let (_temp, stage, parent) = fixture(CLEANUP_STAGE)?;
    let image = stage.join("airk-setup.exe");
    file(&stage, "airk-setup.exe", b"fixture image")?;
    file(&stage, "extra.txt", b"keep this")?;
    let refusal = sweep_windows_stage(&parent, name, &stage).unwrap_err();
    assert!(refusal.text().contains("extra.txt"));
    assert!(image.exists());
    std::fs::remove_file(stage.join("extra.txt"))?;
    let alias = stage.with_file_name("other-image");
    std::fs::hard_link(&image, &alias)?;
    assert!(sweep_windows_stage(&parent, name, &stage).is_err());
    assert!(image.exists());
    std::fs::remove_file(alias)?;
    sweep_windows_stage(&parent, name, &stage)
        .map_err(|notice| anyhow::anyhow!("{}", notice.text()))?;
    assert!(!stage.exists());

    airk_ipc::endpoint::prepare_root(&stage)?;
    sweep_windows_stage(&parent, name, &stage)
        .map_err(|notice| anyhow::anyhow!("{}", notice.text()))?;
    assert!(!stage.exists());
    Ok(())
}

#[cfg(windows)]
#[test]
fn windows_cleanup_stage_silently_keeps_the_held_image() -> Result<()> {
    use std::os::windows::fs::OpenOptionsExt;

    let (_temp, stage, parent) = fixture(CLEANUP_STAGE)?;
    let name = OsStr::new(CLEANUP_STAGE);
    let image = stage.join("airk-setup.exe");
    file(&stage, "airk-setup.exe", b"fixture image")?;
    let held = std::fs::OpenOptions::new()
        .read(true)
        .share_mode(3)
        .open(&image)?;
    sweep_windows_stage(&parent, name, &stage)
        .map_err(|notice| anyhow::anyhow!("{}", notice.text()))?;
    assert!(image.exists());

    drop(held);
    sweep_windows_stage(&parent, name, &stage)
        .map_err(|notice| anyhow::anyhow!("{}", notice.text()))?;
    assert!(!stage.exists());
    Ok(())
}

#[cfg(windows)]
#[test]
fn windows_cleanup_writes_both_reports_in_the_private_inno_folder() -> Result<()> {
    let (_temp, stage, _) = fixture(CLEANUP_STAGE)?;
    let root = stage.parent().context("fixture parent missing")?;
    let notice = root.join("inno-temp").join("airk-cleanup-notice");
    airk_ipc::endpoint::prepare_root(&notice)?;
    let setup = operation(root, "fedcba9876543210fedcba9876543210", Host::Windows)?;
    let first = Notice::keep(root.join(WINDOWS), None, "The first folder was kept.");
    report(None, Some(&notice), &setup, &[], &[first]);
    let full = std::fs::read_to_string(notice.join("leftovers.txt"))?;
    let summary = std::fs::read_to_string(notice.join("leftovers-summary.txt"))?;
    assert!(full.contains("The first folder was kept."));
    assert!(summary.contains("The first folder was kept."));
    assert!(summary.contains("The full list is available while this window is open."));

    let second = Notice::keep(root.join(WINDOWS), None, "The second folder was kept.");
    report(None, Some(&notice), &setup, &[], &[second]);
    assert_eq!(std::fs::read_to_string(notice.join("leftovers.txt"))?, full);
    assert_eq!(
        std::fs::read_to_string(notice.join("leftovers-summary.txt"))?,
        summary
    );
    assert!(std::fs::read_dir(stage)?.next().is_none());
    Ok(())
}

#[cfg(windows)]
#[test]
fn windows_cleanup_notice_rejects_other_names_and_setup_locations() -> Result<()> {
    let (_temp, stage, _) = fixture(CLEANUP_STAGE)?;
    let root = stage.parent().context("fixture parent missing")?;
    let mut setup = operation(root, "fedcba9876543210fedcba9876543210", Host::Windows)?;
    for path in [
        root.join("another-notice"),
        stage.join("airk-cleanup-notice"),
        root.join(WINDOWS.to_ascii_uppercase())
            .join("airk-cleanup-notice"),
        root.join("data").join("airk-cleanup-notice"),
    ] {
        airk_ipc::endpoint::prepare_root(&path)?;
        assert!(
            notice_directory(&path, &setup.locations).is_err(),
            "{path:?}"
        );
    }
    let notice = root.join("airk-cleanup-notice");
    let program = notice.join("program");
    airk_ipc::endpoint::prepare_root(&program)?;
    setup.locations.program = super::super::display_path(&program);
    assert!(notice_directory(&notice, &setup.locations).is_err());
    assert!(notice_directory(Path::new("airk-cleanup-notice"), &setup.locations).is_err());
    Ok(())
}

#[test]
fn complete_marker_needs_exact_state_and_hash() {
    assert!(marker(format!("complete\noperation_sha256={SHA}\n").as_bytes()).is_ok());
    for bad in [
        format!("failed\noperation_sha256={SHA}\n"),
        format!("native-complete-wrapper-removal-pending\noperation_sha256={SHA}\n"),
        format!("complete\noperation_sha256={SHA}\nextra\n"),
        format!("Complete\noperation_sha256={SHA}\n"),
        format!("complete\noperation_sha256={SHA}"),
        format!("complete\r\noperation_sha256={SHA}\r\n"),
        "complete\n".to_owned(),
        "complete\noperation_sha256=bad\n".to_owned(),
    ] {
        assert!(marker(bad.as_bytes()).is_err(), "{bad}");
    }
}

#[test]
fn a_finished_old_relay_log_belongs_to_one_exact_folder() {
    let root = Path::new(if cfg!(windows) {
        "C:\\tmp\\relay"
    } else {
        "/tmp/relay"
    });
    let log = |image: &Path, tail: &str| {
        format!(
            "2026-12-25 08:32:07.002   Original Setup EXE: {}\n{tail}",
            image.display(),
        )
    };
    let good = "2026-12-25 08:33:07.002   Installation process succeeded.\n2026-12-25 08:33:07.003   Deinitializing Setup.\n2026-12-25 08:33:07.004   Log closed.\n";
    assert!(successful_relay(
        log(&root.join("headless-setup.exe"), good).as_bytes(),
        root
    ));
    assert!(!successful_relay(
        log(&root.join("elsewhere.exe"), good).as_bytes(),
        root
    ));
    assert!(!successful_relay(
        log(
            &root.join("headless-setup.exe"),
            good.lines().next().unwrap()
        )
        .as_bytes(),
        root
    ));
    assert!(!successful_relay(good.as_bytes(), root));
}

#[test]
fn windows_relay_requires_the_exact_successful_shutdown_sequence() {
    let root = Path::new(if cfg!(windows) {
        "C:\\tmp\\fixture-relay"
    } else {
        "/tmp/fixture-relay"
    });
    let header = format!(
        "2026-01-02 08:32:07.001   Original Setup EXE: {}\r\n\
         2026-01-02 08:32:07.002   Setup version: AIRK 1.10.0\r\n",
        root.join("headless-setup.exe").display()
    );
    let succeeded = "2026-01-02 08:33:07.002   Installation process succeeded.\r\n";
    let no_restart = "2026-01-02 08:33:07.003   Need to restart Windows? No\r\n";
    let closed = concat!(
        "2026-01-02 08:33:07.004   Deinitializing Setup.\r\n",
        "2026-01-02 08:33:07.005   Log closed.\r\n",
    );
    let check = |tail: &str| successful_relay(format!("{header}{tail}").as_bytes(), root);

    assert!(check(&format!("{succeeded}{no_restart}{closed}")));
    assert!(!check(&format!(
        "{succeeded}2026-01-02 08:33:07.003   AIRK Service files are installed, but setup did not complete:\r\n\
         The fixture service did not start.\r\n{no_restart}{closed}"
    )));
    assert!(!check(&format!(
        "{succeeded}This line has no timestamp.\r\n{no_restart}{closed}"
    )));
    assert!(!check(&format!(
        "{succeeded}2026-01-02 08:33:07.003   Need to restart Windows? Yes\r\n{closed}"
    )));
    assert!(!check(&format!("{no_restart}{closed}")));
}

#[cfg(windows)]
#[test]
#[ignore = "read-only census of an explicitly supplied Windows recovery parent"]
fn recovery_cleanup_windows_read_only_census() -> Result<()> {
    let base = PathBuf::from(
        std::env::var_os("AIRK_RECOVERY_CENSUS_BASE").context("set AIRK_RECOVERY_CENSUS_BASE")?,
    );
    ensure!(base.is_absolute(), "the census root must be absolute");
    let parent = observed_directory(&base)?;
    require_protected_parent_handle(parent.as_file())?;
    let pointer = base.join("AIRK/install-pointer/current.json");
    let owner = transaction::read_active(&pointer)?.map(|(active, _)| active);
    let unsettled = owner.as_ref().and_then(unsettled_owner);
    let fallback = owner
        .as_ref()
        .map(|active| kept_custody(&pointer, active))
        .transpose()?
        .unwrap_or_default();
    let host = Host::Windows;
    let mut names = parent.entry_names(MAX_ENTRIES)?;
    names.sort_unstable();

    let [mut marker_count, mut relay_count, mut kept_count] = [0; 3];
    println!("folder\tclass\tbytes\treason");
    for name in names.into_iter().filter(|name| matches_prefix(host, name)) {
        let path = base.join(&name);
        let mut size = None;
        let mut inspect = || -> Result<Proof> {
            let retiring = name
                .to_str()
                .and_then(|name| name_parts(host, name))
                .context("not an exact setup recovery folder name")?;
            ensure!(!retiring, "interrupted cleanup checkpoint");
            let snapshot = scan(host, &parent, &name, &path, false)
                .map_err(|notice| anyhow::anyhow!("{}", notice.text()))?;
            size = Some(snapshot.bytes());
            let directory = open_dir(&parent, &name)?;
            ensure!(
                !fallback.contains(&directory.identity()?),
                "kept indexes and settings still need this folder's installed file list"
            );
            finished(host, &directory, &path, &snapshot, unsettled)
        };
        let (class, reason) = match inspect() {
            Ok(Proof::Request(_) | Proof::MarkerOnly) => {
                marker_count += 1;
                ("finished by marker", String::new())
            }
            Ok(Proof::Relay) => {
                relay_count += 1;
                ("finished relay", String::new())
            }
            Ok(Proof::Transient) => unreachable!("Windows folders cannot be transient"),
            Err(error) => {
                kept_count += 1;
                (
                    "kept",
                    format!("{error:#}").replace(['\r', '\n', '\t'], " "),
                )
            }
        };
        println!(
            "{}\t{class}\t{}\t{reason}",
            name.to_string_lossy(),
            size.map_or_else(|| "unknown".into(), |bytes| bytes.to_string()),
        );
    }
    let total = marker_count + relay_count + kept_count;
    println!("TOTAL\t{total}\tmarker={marker_count}\trelay={relay_count}\tkept={kept_count}");
    Ok(())
}

#[test]
fn an_unexpected_child_preserves_even_the_image_and_marker() -> Result<()> {
    let (_temp, path, parent) = fixture(WINDOWS)?;
    file(&path, "airk-setup.exe", b"image")?;
    file(
        &path,
        OUTCOME,
        format!("complete\noperation_sha256={SHA}\n").as_bytes(),
    )?;
    let name = OsStr::new(WINDOWS);
    let snapshot = scan(Host::Windows, &parent, name, &path, false)
        .map_err(|notice| anyhow::anyhow!("{}", notice.text()))?;
    let opened = open_dir(&parent, name)?;
    assert!(matches!(
        finished(Host::Windows, &opened, &path, &snapshot, None)?,
        Proof::MarkerOnly
    ));
    drop(opened);
    let alias = path.join("headless-setup.exe");
    std::fs::hard_link(path.join("airk-setup.exe"), &alias)?;
    assert!(scan(Host::Windows, &parent, name, &path, false).is_err());
    std::fs::remove_file(alias)?;
    file(&path, "foreign-notes.txt", b"keep")?;
    let Err(notice) = scan(Host::Windows, &parent, name, &path, false) else {
        panic!("an unknown file was accepted");
    };
    assert_eq!(notice.path, path.join("foreign-notes.txt"));
    assert_eq!(notice.bytes, Some(4));
    assert_eq!(std::fs::read(path.join("airk-setup.exe"))?, b"image");
    assert!(path.join(OUTCOME).exists());
    Ok(())
}

#[test]
fn checkpoint_accepts_only_the_remaining_proof_files_or_an_empty_folder() -> Result<()> {
    let name = format!("{WINDOWS}.removing");
    let (_temp, path, parent) = fixture(&name)?;
    windows_operation(&path, OP)?;
    std::fs::remove_file(path.join("airk-setup.exe"))?;
    let operation = path.join(OP);
    file(
        &operation,
        "payload-inventory.json",
        b"not a checkpoint entry",
    )?;
    assert!(
        retire_checkpoint(Host::Windows, &parent, OsStr::new(&name), &path, None, None).is_err()
    );
    assert!(path.join(OUTCOME).exists());
    assert!(operation.join(REQUEST).exists());
    std::fs::remove_file(operation.join("payload-inventory.json"))?;
    retire_checkpoint(Host::Windows, &parent, OsStr::new(&name), &path, None, None)
        .map_err(|notice| anyhow::anyhow!("{}", notice.text()))?;
    assert!(!path.exists());
    airk_ipc::endpoint::prepare_root(&path)?;
    retire_checkpoint(Host::Windows, &parent, OsStr::new(&name), &path, None, None)
        .map_err(|notice| anyhow::anyhow!("{}", notice.text()))?;
    assert!(!path.exists());
    Ok(())
}

#[test]
fn checkpoint_requires_valid_settled_proof_and_matching_hash() -> Result<()> {
    for fault in ["marker", "request", "hash", "active id", "active hash"] {
        let name = format!("{WINDOWS}.removing");
        let (_temp, path, parent) = fixture(&name)?;
        let setup = windows_operation(&path, OP)?;
        std::fs::remove_file(path.join("airk-setup.exe"))?;
        let request = path.join(OP).join(REQUEST);
        let hash = files::digest_bytes(&std::fs::read(&request)?);
        let other_id = Incarnation::from_bytes([17; 16]);
        let other_hash = Sha256Digest::from_bytes([17; 32]);
        let unsettled = match fault {
            "marker" => {
                std::fs::write(path.join(OUTCOME), b"failed\n")?;
                None
            }
            "request" => {
                std::fs::write(&request, b"{}")?;
                None
            }
            "hash" => {
                std::fs::write(
                    path.join(OUTCOME),
                    format!("complete\noperation_sha256={other_hash}\n"),
                )?;
                None
            }
            "active id" => Some((setup.operation_id, other_hash)),
            "active hash" => Some((other_id, hash)),
            _ => unreachable!(),
        };
        assert!(
            retire_checkpoint(
                Host::Windows,
                &parent,
                OsStr::new(&name),
                &path,
                None,
                unsettled
            )
            .is_err(),
            "{fault}"
        );
        assert!(path.join(OUTCOME).exists());
        assert!(request.exists());
    }
    Ok(())
}

#[cfg(windows)]
#[test]
fn windows_recovery_junctions_refuse_before_touching_the_target() -> Result<()> {
    let (temp, path, parent) = fixture(WINDOWS)?;
    std::fs::remove_dir(&path)?;
    let real = temp.path().join("real");
    airk_ipc::endpoint::prepare_root(&real)?;
    file(&real, "airk-setup.exe", b"untouched")?;
    let alias = temp.path().join("isolated").join(WINDOWS);
    let made = std::process::Command::new("cmd.exe")
        .args(["/d", "/c", "mklink", "/J"])
        .arg(&alias)
        .arg(&real)
        .output()?;
    assert!(
        made.status.success(),
        "{}",
        String::from_utf8_lossy(&made.stderr)
    );
    let result = scan(Host::Windows, &parent, OsStr::new(WINDOWS), &path, false);
    std::fs::remove_dir(&alias)?;
    assert!(result.is_err());
    assert_eq!(std::fs::read(real.join("airk-setup.exe"))?, b"untouched");
    Ok(())
}

#[cfg(unix)]
#[test]
fn unix_unreadable_parent_outside_recovery_is_no_match() -> Result<()> {
    use std::os::unix::fs::PermissionsExt;

    let (temp, _, parent) = fixture(UNIX)?;
    let unrelated = temp.path().join("unrelated");
    let image_directory = unrelated.join("image");
    std::fs::create_dir_all(&image_directory)?;
    let candidates = parent.entry_names(MAX_ENTRIES)?;
    let original = std::fs::metadata(&unrelated)?.permissions();
    std::fs::set_permissions(&unrelated, std::fs::Permissions::from_mode(0o111))?;
    let unreadable = observed_directory(&unrelated).is_err();
    let found = recovery_ancestor(Host::current(), &parent, &candidates, &image_directory);
    std::fs::set_permissions(&unrelated, original)?;
    assert!(
        unreadable,
        "fixture must run as the logged-in non-root account"
    );
    assert!(found?.is_none());
    Ok(())
}

#[test]
fn a_replaced_file_survives_retirement_of_the_observed_file() -> Result<()> {
    let (_temp, path, parent) = fixture(WINDOWS)?;
    windows_operation(&path, OP)?;
    let (opened, snapshot) = observed(Host::Windows, &parent, &path)?;
    let proof = finished(Host::Windows, &opened, &path, &snapshot, None)?;
    drop(opened);
    let image = path.join("airk-setup.exe");
    std::fs::rename(&image, path.with_file_name("earlier-image"))?;
    file(&path, "airk-setup.exe", b"new and unrelated bytes")?;
    assert!(
        retire(
            Host::Windows,
            &parent,
            OsStr::new(WINDOWS),
            &path,
            snapshot,
            proof,
            false
        )
        .is_err()
    );
    assert_eq!(std::fs::read(image)?, b"new and unrelated bytes");
    assert!(path.join(OUTCOME).exists());
    assert!(path.join(OP).join(REQUEST).exists());
    Ok(())
}

#[cfg(windows)]
#[test]
fn windows_recovery_spelling_is_resolved_by_file_identity() -> Result<()> {
    use std::os::windows::ffi::{OsStrExt, OsStringExt};
    use windows_sys::Win32::Storage::FileSystem::GetShortPathNameW;
    let (_temp, path, parent) = fixture(WINDOWS)?;
    windows_operation(&path, OP)?;
    let candidates = parent.entry_names(MAX_ENTRIES)?;
    let expected = Some(OsString::from(WINDOWS));
    let mixed = path.with_file_name(WINDOWS.to_ascii_uppercase()).join(OP);
    assert_eq!(
        recovery_ancestor(Host::Windows, &parent, &candidates, &mixed)?,
        expected
    );
    let request = path.join(OP);
    let wide: Vec<_> = request.as_os_str().encode_wide().chain([0]).collect();
    let mut short = [0_u16; 1024];
    // The shell can pass an 8.3 path when its volume enables short names.
    let len = unsafe { GetShortPathNameW(wide.as_ptr(), short.as_mut_ptr(), short.len() as u32) };
    if len != 0 && (len as usize) < short.len() {
        let alias = PathBuf::from(OsString::from_wide(&short[..len as usize]));
        if alias
            .components()
            .any(|part| part.as_os_str().to_string_lossy().contains('~'))
        {
            assert_eq!(
                recovery_ancestor(Host::Windows, &parent, &candidates, &alias)?,
                expected
            );
        }
    }
    Ok(())
}

#[test]
fn a_normal_empty_folder_cannot_be_retired() -> Result<()> {
    let (_temp, path, parent) = fixture(WINDOWS)?;
    let name = OsStr::new(WINDOWS);
    let snapshot = scan(Host::Windows, &parent, name, &path, false)
        .map_err(|notice| anyhow::anyhow!("{}", notice.text()))?;
    let directory = open_dir(&parent, name)?;
    assert!(finished(Host::Windows, &directory, &path, &snapshot, None).is_err());
    assert!(path.exists());
    Ok(())
}

#[cfg(unix)]
#[test]
fn a_link_and_a_writable_recovery_folder_are_refused() -> Result<()> {
    use std::os::unix::fs::{PermissionsExt, symlink};
    let (_temp, path, parent) = fixture(UNIX)?;
    let name = OsStr::new(UNIX);
    let target = path.with_file_name("source.txt");
    std::fs::write(&target, b"owned source")?;
    symlink(&target, path.join("airk-setup"))?;
    assert!(scan(Host::Linux, &parent, name, &path, false).is_err());
    assert_eq!(std::fs::read(&target)?, b"owned source");
    std::fs::remove_file(path.join("airk-setup"))?;
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o777))?;
    assert!(scan(Host::Linux, &parent, name, &path, false).is_err());
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o700))?;
    Ok(())
}

fn operation(path: &Path, id: &str, host: Host) -> Result<SetupOperation> {
    use airk_core::install_record::{
        Acknowledgements, IndexDeletion, Locations, OperationKind, SETUP_OPERATION_SCHEMA,
        SetupOptions,
    };
    // Canonicalized fixture handles carry a Windows verbatim path. The
    // installer writes the ordinary absolute path to the saved request.
    let location = |name: &str| super::super::display_path(&path.join(name));
    Ok(SetupOperation {
        schema: SETUP_OPERATION_SCHEMA.to_owned(),
        operation_id: id.parse()?,
        kind: OperationKind::Install,
        created_unix_ms: 1,
        expires_unix_ms: 1000,
        requested_by: if host == Host::Windows {
            "inno"
        } else {
            "install-sh"
        }
        .to_owned(),
        acknowledgements: Acknowledgements {
            predecessor_removal: false,
            index_reset: false,
        },
        locations: Locations {
            program: location("program"),
            data: location("data"),
            state: location("state"),
            cache: location("cache"),
            logs: location("logs"),
        },
        payload_inventory_sha256: SHA.parse()?,
        options: SetupOptions {
            login_startup: false,
            trust: None,
            start: false,
            delete_indexes: IndexDeletion::Keep,
            skip_path_alias_check: false,
        },
    })
}

fn observed(
    host: Host,
    parent: &OpenedDirectory,
    path: &Path,
) -> Result<(OpenedDirectory, Snapshot)> {
    let name = path.file_name().context("fixture folder name missing")?;
    let snapshot = scan(host, parent, name, path, false)
        .map_err(|notice| anyhow::anyhow!("{}", notice.text()))?;
    Ok((open_dir(parent, name)?, snapshot))
}

fn windows_operation(path: &Path, proof_dir: &str) -> Result<SetupOperation> {
    let owner_base = path.parent().context("fixture parent missing")?;
    let operation = operation(
        owner_base,
        "fedcba9876543210fedcba9876543210",
        Host::Windows,
    )?;
    let request = airk_core::install_record::canonical(&operation);
    let operation_dir = path.join(proof_dir);
    airk_ipc::endpoint::prepare_root(&operation_dir)?;
    file(&operation_dir, REQUEST, &request)?;
    file(
        path,
        OUTCOME,
        format!(
            "complete\noperation_sha256={}\n",
            files::digest_bytes(&request)
        )
        .as_bytes(),
    )?;
    file(path, "airk-setup.exe", b"old setup image")?;
    Ok(operation)
}

#[test]
fn older_windows_complete_requests_and_projection_are_retired() -> Result<()> {
    for request_folder in [OP, "recovery-projection"] {
        let (_temp, path, parent) = fixture(WINDOWS)?;
        windows_operation(&path, request_folder)?;
        if request_folder != OP {
            let review = path.join(OP);
            airk_ipc::endpoint::prepare_root(&review)?;
            file(&review, "operation-preview.json", b"earlier review")?;
            file(&review, "plan-program-review.json", b"F3 proof")?;
            file(&review, "orphaned-pointer.json", b"F3 proof")?;
        }
        let (opened, snapshot) = observed(Host::Windows, &parent, &path)?;
        let proof = finished(Host::Windows, &opened, &path, &snapshot, None)?;
        drop(opened);
        retire(
            Host::Windows,
            &parent,
            OsStr::new(WINDOWS),
            &path,
            snapshot,
            proof,
            false,
        )
        .map_err(|notice| anyhow::anyhow!("{}", notice.text()))?;
        assert!(!path.exists());
        assert!(!path.with_file_name(format!("{WINDOWS}.removing")).exists());
    }
    Ok(())
}

#[test]
fn windows_preserves_a_mismatched_request_a_pending_wrapper_and_another_active_request()
-> Result<()> {
    let (_temp, path, parent) = fixture(WINDOWS)?;
    let operation = windows_operation(&path, OP)?;
    let request_hash = files::digest_bytes(&airk_core::install_record::canonical(&operation));
    for outcome in [
        format!("complete\noperation_sha256={SHA}\n"),
        format!("native-complete-wrapper-removal-pending\noperation_sha256={request_hash}\n"),
        format!("failed\noperation_sha256={request_hash}\n"),
    ] {
        file(&path, OUTCOME, outcome.as_bytes())?;
        let (opened, snapshot) = observed(Host::Windows, &parent, &path)?;
        assert!(finished(Host::Windows, &opened, &path, &snapshot, None).is_err());
    }
    file(
        &path,
        OUTCOME,
        format!("complete\noperation_sha256={request_hash}\n").as_bytes(),
    )?;
    let separate = path.join("airk-setup-11111111111111111111111111111111");
    airk_ipc::endpoint::prepare_root(&separate)?;
    let other = super::tests::operation(
        path.parent().unwrap(),
        "11111111111111111111111111111111",
        Host::Windows,
    )?;
    let other_raw = airk_core::install_record::canonical(&other);
    file(&separate, "operation.json", &other_raw)?;
    let (opened, snapshot) = observed(Host::Windows, &parent, &path)?;
    assert!(
        finished(
            Host::Windows,
            &opened,
            &path,
            &snapshot,
            Some((other.operation_id, files::digest_bytes(&other_raw)))
        )
        .is_err()
    );
    assert!(path.join("airk-setup.exe").exists());
    assert!(path.join(OP).join(REQUEST).exists());
    Ok(())
}

#[test]
fn windows_requestless_resume_requires_exact_marker_exact_inventory_and_no_unsettled_hash()
-> Result<()> {
    let (_temp, path, parent) = fixture(WINDOWS)?;
    file(&path, "airk-setup.exe", b"image")?;
    file(
        &path,
        OUTCOME,
        format!("complete\noperation_sha256={SHA}\n").as_bytes(),
    )?;
    let (opened, snapshot) = observed(Host::Windows, &parent, &path)?;
    assert!(matches!(
        finished(Host::Windows, &opened, &path, &snapshot, None)?,
        Proof::MarkerOnly
    ));
    assert!(
        finished(
            Host::Windows,
            &opened,
            &path,
            &snapshot,
            Some(("11111111111111111111111111111111".parse()?, SHA.parse()?))
        )
        .is_err()
    );
    drop(opened);
    file(&path, RELAY_LOG, b"an extra otherwise known name")?;
    let (opened, extra) = observed(Host::Windows, &parent, &path)?;
    assert!(finished(Host::Windows, &opened, &path, &extra, None).is_err());
    drop(opened);
    std::fs::remove_file(path.join(RELAY_LOG))?;
    file(
        &path,
        OUTCOME,
        format!("failed\noperation_sha256={SHA}\n").as_bytes(),
    )?;
    let (opened, invalid) = observed(Host::Windows, &parent, &path)?;
    assert!(finished(Host::Windows, &opened, &path, &invalid, None).is_err());
    Ok(())
}

#[cfg(windows)]
#[test]
fn an_in_use_image_keeps_proof_and_retries_after_it_closes() -> Result<()> {
    use std::os::windows::fs::OpenOptionsExt;
    use windows_sys::Win32::Storage::FileSystem::FILE_SHARE_READ;
    let (_temp, path, parent) = fixture(WINDOWS)?;
    windows_operation(&path, OP)?;
    let locked = std::fs::OpenOptions::new()
        .read(true)
        .share_mode(FILE_SHARE_READ)
        .open(path.join("airk-setup.exe"))?;
    let (opened, snapshot) = observed(Host::Windows, &parent, &path)?;
    let proof = finished(Host::Windows, &opened, &path, &snapshot, None)?;
    drop(opened);
    let Err(notice) = retire(
        Host::Windows,
        &parent,
        OsStr::new(WINDOWS),
        &path,
        snapshot,
        proof,
        false,
    ) else {
        panic!("the image was deleted while in use");
    };
    assert!(notice.retry);
    assert_eq!(notice.path, path.join("airk-setup.exe"));
    assert_eq!(notice.bytes, Some(15));
    assert!(path.join(OUTCOME).exists());
    assert!(path.join(OP).join(REQUEST).exists());
    drop(locked);
    let (opened, snapshot) = observed(Host::Windows, &parent, &path)?;
    let proof = finished(Host::Windows, &opened, &path, &snapshot, None)?;
    drop(opened);
    retire(
        Host::Windows,
        &parent,
        OsStr::new(WINDOWS),
        &path,
        snapshot,
        proof,
        false,
    )
    .map_err(|notice| anyhow::anyhow!("{}", notice.text()))?;
    assert!(!path.exists());
    Ok(())
}

fn macos_bundle(path: &Path) -> Result<()> {
    // Independent roster of these packaged v1.10.2 paths, including signing output.
    for name in [
        "Contents/Info.plist",
        "Contents/Library/LaunchAgents/io.iokaio.airk.service.stable.plist",
        "Contents/Library/LaunchAgents/io.iokaio.airk.service.preview.plist",
        "Contents/MacOS/airk",
        "Contents/MacOS/airksvc",
        "Contents/_CodeSignature/CodeResources",
        "Contents/CodeResources",
    ] {
        let bundle_file = path.join("AIRK.app").join(name);
        let directory = bundle_file.parent().unwrap();
        airk_ipc::endpoint::prepare_root(directory)?;
        file(
            directory,
            bundle_file.file_name().unwrap().to_str().unwrap(),
            b"bundle fixture",
        )?;
    }
    Ok(())
}

#[test]
fn macos_package_launch_agents_and_signature_files_are_recognized() -> Result<()> {
    let (_temp, path, parent) = fixture(UNIX)?;
    macos_bundle(&path)?;
    let name = OsStr::new(UNIX);
    let snapshot = scan(Host::Macos, &parent, name, &path, false)
        .map_err(|notice| anyhow::anyhow!("{}", notice.text()))?;
    assert!(
        snapshot.has("AIRK.app/Contents/Library/LaunchAgents/io.iokaio.airk.service.stable.plist")
    );
    assert!(
        snapshot.has("AIRK.app/Contents/Library/LaunchAgents/io.iokaio.airk.service.preview.plist")
    );
    assert!(snapshot.has("AIRK.app/Contents/_CodeSignature/CodeResources"));
    file(
        &path.join("AIRK.app/Contents/Library/LaunchAgents"),
        "user.plist",
        b"keep",
    )?;
    assert!(scan(Host::Macos, &parent, name, &path, false).is_err());
    Ok(())
}

#[test]
fn unix_requires_a_closed_matching_native_receipt_and_no_wrapper_failure() -> Result<()> {
    use airk_core::install_record::{SETUP_RECEIPT_SCHEMA, SetupReceipt, SetupStep};
    for host in [Host::Linux, Host::Macos] {
        let (_temp, path, parent) = fixture(UNIX)?;
        let operation = operation(
            path.parent().unwrap(),
            "11111111111111111111111111111111",
            host,
        )?;
        if host == Host::Macos {
            macos_bundle(&path)?;
        }
        let operation_dir = path.join("operation-1");
        airk_ipc::endpoint::prepare_root(&operation_dir)?;
        let raw = airk_core::install_record::canonical(&operation);
        file(&operation_dir, REQUEST, &raw)?;
        let (opened, snapshot) = observed(host, &parent, &path)?;
        assert!(finished(host, &opened, &path, &snapshot, None).is_err());
        let state = Path::new(&operation.locations.state);
        airk_ipc::endpoint::prepare_root(state)?;
        let pinned = OpenedDirectory::open(state)?;
        let mut receipt = SetupReceipt {
            schema: SETUP_RECEIPT_SCHEMA.to_owned(),
            operation_id: operation.operation_id,
            operation_sha256: files::digest_bytes(&raw),
            kind: operation.kind,
            expires_unix_ms: operation.expires_unix_ms,
            retired: vec![],
            leftovers: vec![],
            failure: None,
            steps: vec![SetupStep {
                at_unix_ms: 5,
                phase: SetupPhase::Complete,
                outcome: "closed".to_owned(),
                detail: String::new(),
            }],
            closed: false,
        };
        files::write_receipt(&pinned, &receipt)?;
        assert!(finished(host, &opened, &path, &snapshot, None).is_err());
        receipt.closed = true;
        files::write_receipt(&pinned, &receipt)?;
        assert!(matches!(
            finished(host, &opened, &path, &snapshot, None)?,
            Proof::Request(_)
        ));
        drop(opened);
        file(&operation_dir, "failure.txt", b"wrapper failed")?;
        let (opened, failed) = observed(host, &parent, &path)?;
        assert!(finished(host, &opened, &path, &failed, None).is_err());
        drop(opened);
        std::fs::remove_file(operation_dir.join("failure.txt"))?;
        let (opened, snapshot) = observed(host, &parent, &path)?;
        let proof = finished(host, &opened, &path, &snapshot, None)?;
        drop(opened);
        retire(
            host,
            &parent,
            OsStr::new(UNIX),
            &path,
            snapshot,
            proof,
            false,
        )
        .map_err(|notice| anyhow::anyhow!("{}", notice.text()))?;
        assert!(!path.exists());
    }
    Ok(())
}

#[test]
fn only_a_matching_closed_failure_can_release_same_state_receipt_custody() -> Result<()> {
    use airk_core::install_record::{SETUP_RECEIPT_SCHEMA, SetupFailure, SetupReceipt};

    let (_temp, path, parent) = fixture(UNIX)?;
    let operation = operation(
        path.parent().unwrap(),
        "11111111111111111111111111111111",
        Host::Linux,
    )?;
    let directory = path.join("operation-1");
    airk_ipc::endpoint::prepare_root(&directory)?;
    let raw = airk_core::install_record::canonical(&operation);
    file(&directory, REQUEST, &raw)?;
    let state = Path::new(&operation.locations.state);
    airk_ipc::endpoint::prepare_root(state)?;
    let pinned = OpenedDirectory::open(state)?;
    let mut receipt = SetupReceipt {
        schema: SETUP_RECEIPT_SCHEMA.into(),
        operation_id: operation.operation_id,
        operation_sha256: files::digest_bytes(&raw),
        kind: operation.kind,
        expires_unix_ms: operation.expires_unix_ms,
        retired: vec![],
        leftovers: vec![],
        steps: vec![],
        failure: Some(SetupFailure {
            code: "fixture".into(),
            message: "fixture failed".into(),
            at_unix_ms: 2,
        }),
        closed: false,
    };
    let needs =
        || recovery_needs_receipt(Host::Linux, &parent, OsStr::new(UNIX), &path, &operation);
    files::write_receipt(&pinned, &receipt)?;
    assert!(needs()?);
    receipt.closed = true;
    files::write_receipt(&pinned, &receipt)?;
    assert!(!needs()?);
    receipt.operation_sha256 = files::digest_bytes(b"unrelated request");
    files::write_receipt(&pinned, &receipt)?;
    assert!(needs()?);
    Ok(())
}

#[test]
fn a_rename_collision_leaves_both_proofs_for_the_next_run() -> Result<()> {
    let (_temp, path, parent) = fixture(WINDOWS)?;
    windows_operation(&path, OP)?;
    let existing_checkpoint = path.with_file_name(format!("{WINDOWS}.removing"));
    airk_ipc::endpoint::prepare_root(&existing_checkpoint)?;
    file(
        &existing_checkpoint,
        "other.txt",
        b"leave this folder alone",
    )?;

    let (opened, snapshot) = observed(Host::Windows, &parent, &path)?;
    let proof = finished(Host::Windows, &opened, &path, &snapshot, None)?;
    drop(opened);
    let Err(notice) = retire(
        Host::Windows,
        &parent,
        OsStr::new(WINDOWS),
        &path,
        snapshot,
        proof,
        false,
    ) else {
        panic!("cleanup replaced an existing checkpoint");
    };
    assert!(notice.retry);
    assert!(!path.join("airk-setup.exe").exists());
    assert!(path.join(OUTCOME).exists());
    assert!(path.join(OP).join(REQUEST).exists());
    assert_eq!(
        std::fs::read(existing_checkpoint.join("other.txt"))?,
        b"leave this folder alone"
    );
    Ok(())
}
