// SPDX-License-Identifier: Apache-2.0
use super::*;
use airk_process::directory::OpenedDirectory;

fn fixture() -> (tempfile::TempDir, AliasContext) {
    let temp = airk_host::test_support::tempdir().unwrap();
    let home = temp.path().join("private");
    airk_ipc::endpoint::prepare_root(&home).unwrap();
    let program = home.join("program");
    let target = program
        .join("bin")
        .join(if cfg!(windows) { "airk.exe" } else { "airk" });
    let context = AliasContext {
        program,
        home,
        target,
        install_id: Incarnation::from_bytes([9; 16]),
        allow_owned: false,
        lookup_directory: std::env::current_dir().unwrap(),
    };
    (temp, context)
}

#[test]
fn alias_names_refuse_paths_reserved_devices_and_shell_syntax() {
    for name in ["rk", "rk123", "my_cli-2"] {
        validate_alias(name).unwrap();
    }
    for name in [
        "", "../rk", "/rk", "r.k", "1rk", "airk", "AIRKCTL", "NuL", "COM1", "lpt9", "a b", "x%",
        "x!", "x\n",
    ] {
        assert!(validate_alias(name).is_err(), "{name:?}");
    }
    assert!(validate_alias(&"a".repeat(33)).is_err());
}

#[test]
fn auto_alias_observes_path_and_destination_and_selects_first_free() {
    let (_temp, context) = fixture();
    let external = context.home.as_path().join("external");
    std::fs::create_dir(&external).unwrap();
    std::fs::write(external.join("rk"), b"foreign command").unwrap();
    let destination = expected(&context.home, &context.target, context.install_id, "rk1")
        .unwrap()
        .launcher_path;
    std::fs::create_dir_all(destination.parent().unwrap()).unwrap();
    std::fs::write(&destination, b"foreign destination").unwrap();
    let search = external.to_str().unwrap();
    let selected = select(
        &context,
        &crate::setup_role::CliAliasSelection::Auto,
        search,
    )
    .unwrap();
    assert_eq!(selected.alias.as_deref(), Some("rk2"));
    assert!(
        select(
            &context,
            &crate::setup_role::CliAliasSelection::Named("rk".into()),
            search
        )
        .is_err()
    );
    assert_eq!(std::fs::read(destination).unwrap(), b"foreign destination");
}

#[test]
fn automatic_repair_preserves_installed_custom_and_none_choices() -> Result<()> {
    use crate::setup_role::CliAliasSelection;
    let (_owner, mut context) = fixture();
    context.allow_owned = true;
    airk_ipc::endpoint::prepare_root(&context.program)?;
    airk_ipc::endpoint::prepare_root(context.target.parent().unwrap())?;
    let root = OpenedDirectory::open(&context.program)?;
    let external = context.home.join("external");
    airk_ipc::endpoint::prepare_root(&external)?;
    let search = external.to_str().unwrap();

    install(
        &root,
        &context.home,
        &context.target,
        context.install_id,
        "custom",
        |_| Ok(()),
    )?;
    write_note(
        &root,
        &context.home,
        &context.target,
        context.install_id,
        Some("custom"),
    )?;
    assert_eq!(
        select(&context, &CliAliasSelection::Auto, search)?
            .alias
            .as_deref(),
        Some("custom")
    );

    let conflict = external.join("custom");
    std::fs::write(&conflict, b"unrelated command")?;
    let error = select(&context, &CliAliasSelection::Auto, search).unwrap_err();
    assert!(format!("{error:#}").contains("cli_alias_collision"));
    assert_eq!(std::fs::read(&conflict)?, b"unrelated command");
    remove(&root, &context.home, &context.target, context.install_id)?;
    write_note(
        &root,
        &context.home,
        &context.target,
        context.install_id,
        None,
    )?;
    assert_eq!(
        select(&context, &CliAliasSelection::Auto, search)?.alias,
        None
    );
    Ok(())
}

#[cfg(windows)]
#[test]
fn windows_path_skip_classifies_only_the_two_refusals() {
    use super::intent::{PathSkipReason, path_skip_reason};
    for (error, expected) in [
        (5, Some(PathSkipReason::AccessDenied)),
        (448, Some(PathSkipReason::UntrustedMountPoint)),
        (2, None),
        (3, None),
        (32, None),
        (123, None),
    ] {
        assert_eq!(
            path_skip_reason(&std::io::Error::from_raw_os_error(error)),
            expected
        );
    }
}

#[cfg(windows)]
#[test]
fn windows_alias_probe_skips_a_real_untrusted_junction_on_path() {
    use super::intent::PathSkipReason;
    use crate::setup_role::CliAliasSelection;
    use std::{os::windows::process::CommandExt, process::Command};
    use windows_sys::Win32::System::Threading::{
        ProcessRedirectionTrustPolicy, SetProcessMitigationPolicy,
    };

    const CHILD: &str = "AIRK_TEST_ALIAS_JUNCTION_ROOT";
    let (_temp, context) = fixture();
    if let Some(root) = std::env::var_os(CHILD) {
        let root = PathBuf::from(root);
        let junction = root.join("junction");
        let direct = root.join("direct");
        let search = std::env::join_paths([&junction, &direct]).unwrap();
        let search = search.to_str().unwrap();
        let flags = 1_u32; // EnforceRedirectionTrust in PROCESS_MITIGATION_REDIRECTION_TRUST_POLICY.
        // SAFETY: valid Win32 policy and pointer to its four-byte flags for this child only.
        let enabled = unsafe {
            SetProcessMitigationPolicy(
                ProcessRedirectionTrustPolicy,
                (&flags as *const u32).cast(),
                std::mem::size_of_val(&flags),
            )
        };
        assert_ne!(enabled, 0, "{}", std::io::Error::last_os_error());
        assert_eq!(
            std::fs::symlink_metadata(junction.join("rk"))
                .unwrap_err()
                .raw_os_error(),
            Some(448)
        );

        let operation = context.home.join("operation.json");
        let digest = Sha256Digest::from_bytes([5; 32]);
        let chosen = bind(
            &operation,
            digest,
            &context,
            Some(&CliAliasSelection::Auto),
            Some(search),
            false,
        )
        .unwrap()
        .unwrap();
        // The direct entry occupies rk. The blocked entry cannot reserve a
        // name, even though its target has a file named rk1.
        assert_eq!(chosen.alias.as_deref(), Some("rk1"));
        assert_eq!(
            chosen.skipped_paths,
            PathSkips::from([(0, PathSkipReason::UntrustedMountPoint)])
        );
        let retained = load_intent(&operation, digest).unwrap().unwrap();
        assert_eq!(retained.skipped_paths, chosen.skipped_paths);
        assert_eq!(std::fs::read(root.join("target/rk1")).unwrap(), b"foreign");
        return;
    }

    let target = context.home.join("target");
    let direct = context.home.join("direct");
    let junction = context.home.join("junction");
    std::fs::create_dir(&target).unwrap();
    std::fs::create_dir(&direct).unwrap();
    std::fs::write(target.join("rk"), b"foreign").unwrap();
    std::fs::write(target.join("rk1"), b"foreign").unwrap();
    std::fs::write(direct.join("rk"), b"ordinary collision").unwrap();
    let create = Command::new("cmd.exe")
        .args(["/d", "/c", "mklink", "/J"])
        .arg(&junction)
        .arg(&target)
        .creation_flags(0x0800_0000)
        .output()
        .unwrap();
    assert!(
        create.status.success(),
        "{}",
        String::from_utf8_lossy(&create.stderr)
    );

    let test =
        "setup_role::shortcuts::tests::windows_alias_probe_skips_a_real_untrusted_junction_on_path";
    let result = Command::new(std::env::current_exe().unwrap())
        .args(["--exact", test, "--nocapture"])
        .env(CHILD, &context.home)
        .creation_flags(0x0800_0000)
        .output()
        .unwrap();
    // Remove only the fixture junction. Leave its target to the TempDir owner.
    std::fs::remove_dir(&junction).unwrap();
    assert!(
        result.status.success() && String::from_utf8_lossy(&result.stdout).contains("1 passed"),
        "child stdout:\n{}\nchild stderr:\n{}",
        String::from_utf8_lossy(&result.stdout),
        String::from_utf8_lossy(&result.stderr),
    );
}

#[test]
fn alias_intent_binds_original_operation_and_refuses_recovery_overrides() {
    let (_temp, context) = fixture();
    let operation = context.home.as_path().join("operation.json");
    let digest = Sha256Digest::from_bytes([3; 32]);
    bind(
        &operation,
        digest,
        &context,
        Some(&crate::setup_role::CliAliasSelection::None),
        None,
        false,
    )
    .unwrap();
    let saved = load_intent(&operation, digest).unwrap().unwrap();
    assert!(saved.alias.is_none());
    assert!(
        bind(&operation, digest, &context, None, None, true)
            .unwrap()
            .is_some()
    );
    assert!(
        bind(
            &operation,
            digest,
            &context,
            Some(&crate::setup_role::CliAliasSelection::Auto),
            Some(""),
            true
        )
        .is_err()
    );
    assert!(load_intent(&operation, Sha256Digest::from_bytes([4; 32])).is_err());
}

#[test]
fn refused_prepare_can_retry_the_same_or_a_changed_shortcut() -> Result<()> {
    use crate::setup_role::CliAliasSelection;
    let (_temp, context) = fixture();
    let operation = context.home.as_path().join("operation.json");
    let digest = Sha256Digest::from_bytes([3; 32]);
    let name = CliAliasSelection::Named("rkprobe".into());

    // The first Prepare saved an intent, then was refused before admission.
    bind(&operation, digest, &context, Some(&name), Some(""), false)?;
    let original = bind(&operation, digest, &context, Some(&name), Some(""), false)?
        .context("same shortcut choice disappeared")?;
    assert_eq!(original.alias.as_deref(), Some("rkprobe"));

    let changed = bind(
        &operation,
        digest,
        &context,
        Some(&CliAliasSelection::None),
        None,
        false,
    )?
    .context("changed shortcut choice disappeared")?;
    assert_eq!(changed.alias, None);
    assert_eq!(load_intent(&operation, digest)?.unwrap().alias, None);
    assert!(bind(&operation, digest, &context, Some(&name), Some(""), true).is_err());
    assert_eq!(load_intent(&operation, digest)?.unwrap().alias, None);
    Ok(())
}

#[test]
fn legacy_operation_does_not_guess_alias_and_admitted_request_cannot_add_choice() {
    let (_temp, context) = fixture();
    let operation = context.home.as_path().join("operation.json");
    let digest = Sha256Digest::from_bytes([3; 32]);
    assert!(
        bind(&operation, digest, &context, None, None, true)
            .unwrap()
            .is_none()
    );
    assert!(load_intent(&operation, digest).unwrap().is_none());
    assert!(
        bind(
            &operation,
            digest,
            &context,
            Some(&crate::setup_role::CliAliasSelection::None),
            None,
            true
        )
        .is_err()
    );
    assert!(
        !context
            .home
            .as_path()
            .join("cli-alias-intent.json")
            .exists()
    );
}

#[test]
fn alias_note_changes_selection_without_leaking_path_and_preserves_modified_note() {
    let (_temp, context) = fixture();
    let root = OpenedDirectory::open(context.home.as_path()).unwrap();
    write_note(
        &root,
        &context.home,
        &context.target,
        context.install_id,
        Some("rk2"),
    )
    .unwrap();
    let text = std::fs::read_to_string(context.home.as_path().join("airkctl-aliases.txt")).unwrap();
    assert!(text.contains("Selected alias: rk2\n"));
    assert!(text.contains(&format!(
        "Canonical executable: {}",
        context.target.display()
    )));
    write_note(
        &root,
        &context.home,
        &context.target,
        context.install_id,
        None,
    )
    .unwrap();
    let text = std::fs::read_to_string(context.home.as_path().join("airkctl-aliases.txt")).unwrap();
    assert!(text.contains("Selected alias: none\n"));
    std::fs::write(
        context.home.as_path().join("airkctl-aliases.txt"),
        b"user text",
    )
    .unwrap();
    assert!(remove_note(&root, &context.home, &context.target, context.install_id).is_err());
    assert_eq!(
        std::fs::read(context.home.as_path().join("airkctl-aliases.txt")).unwrap(),
        b"user text"
    );
}

#[test]
fn alias_note_never_adopts_unowned_identical_text() {
    let (_temp, context) = fixture();
    let root = OpenedDirectory::open(context.home.as_path()).unwrap();
    write_note(
        &root,
        &context.home,
        &context.target,
        context.install_id,
        None,
    )
    .unwrap();
    std::fs::remove_file(context.home.as_path().join("cli-alias-note-owner.json")).unwrap();
    let before = std::fs::read(context.home.as_path().join("airkctl-aliases.txt")).unwrap();
    assert!(
        write_note(
            &root,
            &context.home,
            &context.target,
            context.install_id,
            None
        )
        .is_err()
    );
    assert_eq!(
        std::fs::read(context.home.as_path().join("airkctl-aliases.txt")).unwrap(),
        before
    );
}

#[test]
fn saved_lookup_directory_keeps_relative_and_empty_path_meaning() {
    let (_temp, mut context) = fixture();
    let original = context.home.as_path().join("original");
    let changed = context.home.as_path().join("changed");
    std::fs::create_dir_all(original.join("tools")).unwrap();
    std::fs::create_dir_all(changed.join("tools")).unwrap();
    std::fs::write(original.join("tools/rk"), b"original conflict").unwrap();
    context.lookup_directory = original.clone();
    assert_eq!(
        probe(&context, "rk", "tools", &[], &mut PathSkips::new()).unwrap(),
        "collision"
    );
    let selection = select(
        &context,
        &crate::setup_role::CliAliasSelection::Auto,
        "tools",
    )
    .unwrap();
    assert_eq!(selection.alias.as_deref(), Some("rk1"));
    context.lookup_directory = changed;
    assert_eq!(
        probe(&context, "rk", "tools", &[], &mut PathSkips::new()).unwrap(),
        "available"
    );
    // Replay restores the saved context, independent of the later observer cwd.
    context.lookup_directory = selection.lookup_directory;
    assert_eq!(
        probe(
            &context,
            "rk",
            &selection.search_path,
            &selection.path_extensions,
            &mut PathSkips::new(),
        )
        .unwrap(),
        "collision"
    );
    std::fs::write(original.join("rk"), b"empty entry conflict").unwrap();
    assert_eq!(
        probe(&context, "rk", "", &[], &mut PathSkips::new()).unwrap(),
        "collision"
    );
}

#[test]
fn saved_named_selection_refuses_new_collision_without_reselecting() {
    let (_temp, context) = fixture();
    let external = context.home.as_path().join("external");
    std::fs::create_dir(&external).unwrap();
    let selected = select(
        &context,
        &crate::setup_role::CliAliasSelection::Auto,
        external.to_str().unwrap(),
    )
    .unwrap();
    assert_eq!(selected.alias.as_deref(), Some("rk"));
    std::fs::write(external.join("rk"), b"new foreign command").unwrap();
    assert_eq!(
        probe(
            &context,
            selected.alias.as_deref().unwrap(),
            &selected.search_path,
            &selected.path_extensions,
            &mut PathSkips::new(),
        )
        .unwrap(),
        "collision"
    );
    assert_eq!(selected.alias.as_deref(), Some("rk"));
}

#[cfg(windows)]
#[test]
fn windows_alias_note_and_owner_ads_refuse_update_and_removal() {
    for name in ["airkctl-aliases.txt", "cli-alias-note-owner.json"] {
        let (_temp, context) = fixture();
        let root = OpenedDirectory::open(context.home.as_path()).unwrap();
        write_note(
            &root,
            &context.home,
            &context.target,
            context.install_id,
            Some("rk"),
        )
        .unwrap();
        let note = context.home.as_path().join("airkctl-aliases.txt");
        let owner = context.home.as_path().join("cli-alias-note-owner.json");
        let old_note = std::fs::read(&note).unwrap();
        let old_owner = std::fs::read(&owner).unwrap();
        let stream = context.home.as_path().join(format!("{name}:foreign"));
        std::fs::write(&stream, b"retained stream").unwrap();
        assert!(remove_note(&root, &context.home, &context.target, context.install_id).is_err());
        assert!(
            write_note(
                &root,
                &context.home,
                &context.target,
                context.install_id,
                None
            )
            .is_err()
        );
        assert_eq!(std::fs::read(&note).unwrap(), old_note);
        assert_eq!(std::fs::read(&owner).unwrap(), old_owner);
        assert_eq!(std::fs::read(&stream).unwrap(), b"retained stream");
    }
}

#[test]
fn orphaned_unix_launcher_target_matches_only_exact_generated_airk_launcher() {
    let linux_target = Path::new("/home/alice/.local/lib/airk-service/bin/airk");
    let linux_bytes = b"#!/bin/sh\n# SPDX-License-Identifier: Apache-2.0\nexec '/home/alice/.local/lib/airk-service/bin/airk' \"$@\"\n";
    assert_eq!(
        orphaned_unix_launcher_target(linux_bytes),
        Some(linux_target.to_path_buf())
    );
    let mac_target = Path::new("/Users/alice/Applications/AIRK.app/Contents/MacOS/airk");
    let mac_bytes = b"#!/bin/sh\n# SPDX-License-Identifier: Apache-2.0\nexec '/Users/alice/Applications/AIRK.app/Contents/MacOS/airk' \"$@\"\n";
    assert_eq!(
        orphaned_unix_launcher_target(mac_bytes),
        Some(mac_target.to_path_buf())
    );
    let quoted_target = Path::new("/Users/o'connor/AIRK/bin/airk");
    let quoted_bytes = b"#!/bin/sh\n# SPDX-License-Identifier: Apache-2.0\nexec '/Users/o'\\''connor/AIRK/bin/airk' \"$@\"\n";
    assert_eq!(
        orphaned_unix_launcher_target(quoted_bytes),
        Some(quoted_target.to_path_buf())
    );
    // Any modification or non-AIRK target is rejected.
    let mut modified = linux_bytes.to_vec();
    modified.extend_from_slice(b"# user edit\n");
    assert_eq!(orphaned_unix_launcher_target(&modified), None);
    let foreign_bytes =
        b"#!/bin/sh\n# SPDX-License-Identifier: Apache-2.0\nexec '/usr/local/bin/other' \"$@\"\n";
    assert_eq!(orphaned_unix_launcher_target(foreign_bytes), None);
    assert_eq!(orphaned_unix_launcher_target(b"#!/bin/sh\necho hi\n"), None);
}

#[cfg(unix)]
#[test]
fn unmounted_removable_volume_alias_launcher_is_preserved_and_named() -> Result<()> {
    use crate::setup_role::CliAliasSelection;
    use std::os::unix::fs::PermissionsExt;

    for (old_target, expected_mount) in [
        ("/mnt/airk-unplugged/old/bin/airk", "/mnt/airk-unplugged"),
        (
            "/media/alice/airk-unplugged/old/bin/airk",
            "/media/alice/airk-unplugged",
        ),
        (
            "/run/media/alice/airk-unplugged/old/bin/airk",
            "/run/media/alice/airk-unplugged",
        ),
        (
            "/Volumes/AirkUnplugged/AIRK.app/Contents/MacOS/airk",
            "/Volumes/AirkUnplugged",
        ),
    ] {
        let (_temp, context) = fixture();
        let bin = context.home.join(".local/bin");
        airk_ipc::endpoint::prepare_root(context.home.join(".local").as_path())?;
        airk_ipc::endpoint::prepare_root(&bin)?;
        let rk_path = bin.join("rk");
        let launcher_bytes = posix_launcher(Path::new(old_target))?;
        std::fs::write(&rk_path, &launcher_bytes)?;
        std::fs::set_permissions(&rk_path, std::fs::Permissions::from_mode(0o700))?;

        // Must NOT be treated as orphaned/replaceable when the volume is not mounted.
        assert!(
            !is_orphaned_launcher(&context.home, &context.target, "rk")?,
            "{old_target}"
        );
        // Must be reported so Setup leaves it in place and names it.
        let preserved = unverified_orphaned_launcher(&context.home, &context.target, "rk")
            .expect("unmounted volume launcher must be named");
        assert_eq!(preserved.0, rk_path);
        assert_eq!(preserved.1, PathBuf::from(old_target));
        assert!(preserved.2.contains(expected_mount), "{}", preserved.2);

        // Auto-selection leaves rk in place and chooses rk1; Named("rk") refuses and names it.
        let auto = select(&context, &CliAliasSelection::Auto, "")?;
        assert_eq!(auto.alias.as_deref(), Some("rk1"));
        let named_err = select(&context, &CliAliasSelection::Named("rk".into()), "").unwrap_err();
        let err_text = format!("{named_err:#}");
        assert!(err_text.contains("cli_alias_collision"), "{err_text}");
        assert!(err_text.contains(expected_mount), "{err_text}");
        assert_eq!(std::fs::read(&rk_path)?, launcher_bytes);
    }

    // By contrast, a deleted local path on a connected readable parent IS replaceable.
    let (_temp, context) = fixture();
    let bin = context.home.join(".local/bin");
    airk_ipc::endpoint::prepare_root(context.home.join(".local").as_path())?;
    airk_ipc::endpoint::prepare_root(&bin)?;
    let deleted_local = context.home.join("deleted-install/bin/airk");
    let rk_path = bin.join("rk");
    let launcher_bytes = posix_launcher(&deleted_local)?;
    std::fs::write(&rk_path, &launcher_bytes)?;
    std::fs::set_permissions(&rk_path, std::fs::Permissions::from_mode(0o700))?;
    assert!(is_orphaned_launcher(&context.home, &context.target, "rk")?);
    assert!(unverified_orphaned_launcher(&context.home, &context.target, "rk").is_none());
    let auto = select(&context, &CliAliasSelection::Auto, "")?;
    assert_eq!(auto.alias.as_deref(), Some("rk"));
    Ok(())
}
