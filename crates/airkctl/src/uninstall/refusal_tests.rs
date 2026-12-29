// SPDX-License-Identifier: Apache-2.0
//! What a refused removal says, and which refusals give up its copy.
use super::*;
use crate::install::tests::{Fixture, finished_fixture, finished_fixture_with};
use crate::install::{Discovery, with_fixture_pointer};

const NOTICES: &str = "THIRD-PARTY-NOTICES";

type Signature = fn(&Signing, &[&Path]) -> Result<(), (String, String)>;

fn accept(_: &Signing, _: &[&Path]) -> Result<(), (String, String)> {
    Ok(())
}

/// Every image but the program copies of a removal is accepted.
fn refuse_copies(_: &Signing, images: &[&Path]) -> Result<(), (String, String)> {
    match images
        .iter()
        .find(|image| image.to_string_lossy().contains("recovery-program"))
    {
        Some(image) => Err((
            "signature_refused".into(),
            format!("{} has no accepted signature", image.display()),
        )),
        None => Ok(()),
    }
}

/// Uninstall as the command does it.
fn uninstall(fixture: &Fixture, signature: Signature) -> ErrorLine {
    uninstall_signed(fixture, Ok(()), signature)
}

/// As the command does it, with the result of the installed programs' check.
fn uninstall_signed(
    fixture: &Fixture,
    installed: Result<(), (String, String)>,
    signature: Signature,
) -> ErrorLine {
    with_fixture_pointer(
        &fixture.pointer,
        installed,
        || match crate::install::discover() {
            Discovery::Verified(verified) => {
                launch_with(&verified, IndexDeletion::Purge, signature)
                    .err()
                    .expect("the removal is refused")
            }
            Discovery::Unverified { code, message } => {
                explain_unverified(crate::cli::unverified_installation(&code, message))
            }
            Discovery::NotFound => panic!("the fixture is installed"),
        },
    )
}

/// The folders that removals of this installation made.
fn copies(fixture: &Fixture) -> Vec<PathBuf> {
    let parent = fixture.pointer.parent().unwrap().join("removal-operations");
    let Ok(entries) = std::fs::read_dir(parent) else {
        return Vec::new();
    };
    entries.map(|entry| entry.unwrap().path()).collect()
}

fn assert_first_steps(line: &ErrorLine, file: &Path) {
    let text = &line.message;
    assert!(text.starts_with(NOTHING_REMOVED), "{text}");
    assert!(text.contains(&file.display().to_string()), "{text}");
    assert!(
        text.contains("Repair AIRK first, then run this command again."),
        "{text}"
    );
    assert!(text.contains("To repair it, "), "{text}");
    assert!(!text.contains('\n'), "{text}");
}

#[test]
fn a_missing_program_file_is_named_with_the_repair_and_no_copy_is_made() {
    let fixture = finished_fixture(b"service image");
    for relative in [NOTICES, "payload-inventory.json"] {
        let file = fixture.program.join(relative);
        let kept = std::fs::read(&file).unwrap();
        std::fs::remove_file(&file).unwrap();
        let line = uninstall(&fixture, accept);
        assert_eq!(
            (line.class, line.code.as_str()),
            (ExitClass::Refused, "uninstall_not_started")
        );
        assert_first_steps(&line, &file);
        assert!(
            line.message.contains(&format!(
                "This program file is missing: {}.",
                file.display()
            )),
            "{}",
            line.message
        );
        assert!(!line.message.contains("another folder"), "{}", line.message);
        assert_eq!(copies(&fixture), Vec::<PathBuf>::new());
        crate::install::tests::private(&file, &kept);
    }
}

/// A missing executable stops the check of the installation itself.
#[test]
fn a_missing_program_is_named_although_the_installation_is_unverified() {
    let fixture = finished_fixture(b"service image");
    let client = if cfg!(windows) {
        "bin/airk.exe"
    } else {
        "bin/airk"
    };
    let file = fixture.program.join(client.split('/').collect::<PathBuf>());
    std::fs::remove_file(&file).unwrap();
    let line = uninstall(&fixture, accept);
    assert_eq!(
        (line.class, line.code.as_str()),
        (ExitClass::InstallationUnverified, "installation_unverified")
    );
    assert_first_steps(&line, &file);

    assert_eq!(copies(&fixture), Vec::<PathBuf>::new());
}

/// The records of the installation cannot be read. The reason and its code
/// stay, and the text still says that nothing was removed.
#[test]
fn damaged_records_keep_their_own_code_and_say_that_nothing_was_removed() {
    type Damage = fn(&Fixture) -> PathBuf;
    let record: Damage = |fixture| fixture.program.join("install-record.json");
    let pointer: Damage = |fixture| fixture.pointer.clone();
    for (file, code) in [
        (record, "install_record_digest_mismatch"),
        (pointer, "install_file_malformed"),
    ] {
        let fixture = finished_fixture(b"service image");
        std::fs::write(file(&fixture), b"{").unwrap();
        let line = uninstall(&fixture, accept);
        assert_eq!(
            (line.class, line.class.code(), line.code.as_str()),
            (ExitClass::InstallationUnverified, 7, code)
        );
        assert!(line.message.starts_with(NOTHING_REMOVED), "{line:?}");
        assert!(!line.message.contains("missing"), "{line:?}");
        assert_eq!(copies(&fixture), Vec::<PathBuf>::new());
    }
}

/// macOS seals every file of `AIRK.app`. A damaged one that is no program is
/// found by the signature check, after both programs matched their record.
#[test]
fn a_failed_signature_check_names_the_damaged_file_and_the_whole_app() {
    const SEALED: &str = "AIRK.app/Contents/Info.plist";
    let check = || {
        Err((
            "signature_unverified".to_owned(),
            "codesign verification failed".to_owned(),
        ))
    };
    let install = || {
        let fixture = finished_fixture_with(b"service image", &[(SEALED, b"sealed")]);
        let sealed = fixture.program.join(SEALED.split('/').collect::<PathBuf>());
        (fixture, sealed)
    };
    type Damage = fn(&Path);
    let missing: Damage = |file| std::fs::remove_file(file).unwrap();
    let changed: Damage = |file| std::fs::write(file, b"Sealed").unwrap();
    for damage in [missing, changed] {
        let (fixture, sealed) = install();
        damage(&sealed);
        let line = uninstall_signed(&fixture, check(), accept);
        assert_eq!(
            (line.class, line.class.code(), line.code.as_str()),
            (ExitClass::InstallationUnverified, 7, "signature_unverified")
        );
        assert_first_steps(&line, &sealed);
        assert!(
            line.message.contains(&format!(
                "Before the repair, move {} to another folder.",
                fixture.program.join("AIRK.app").display()
            )),
            "{line:?}"
        );
        assert_eq!(copies(&fixture), Vec::<PathBuf>::new());
    }
    // Every listed file is as installed, so the check itself is the reason.
    let (fixture, _) = install();
    let line = uninstall_signed(&fixture, check(), accept);
    assert_eq!(line.code, "signature_unverified");
    assert_eq!(
        line.message,
        format!("{NOTHING_REMOVED} codesign verification failed.")
    );
}

/// The fixture's programs are not signed, so the platform's own check gives
/// this code.
#[cfg(windows)]
#[test]
fn the_platform_check_of_an_unsigned_program_is_explained_with_its_own_code() {
    let fixture = finished_fixture(b"service image");
    let file = fixture.program.join(NOTICES);
    std::fs::remove_file(&file).unwrap();
    let image = airk_ipc::install_reader::read_metadata(&fixture.pointer)
        .unwrap()
        .unwrap();
    let programs = [
        &image.record.executables.airk,
        &image.record.executables.airkctl,
    ]
    .map(|program| fixture.program.join(&program.path));
    let check =
        crate::install::platform_signature(&image.record.signing, &[&programs[0], &programs[1]]);
    let code = check.clone().unwrap_err().0;
    assert_eq!(code, "signature_unverified");
    let line = uninstall_signed(&fixture, check, accept);
    assert_eq!(
        (line.class, line.code),
        (ExitClass::InstallationUnverified, code)
    );
    assert!(
        line.message.contains(&file.display().to_string()),
        "{}",
        line.message
    );
}

#[test]
fn a_changed_program_file_is_named_with_what_to_move_before_the_repair() {
    let fixture = finished_fixture(b"service image");
    let file = fixture.program.join(NOTICES);
    std::fs::write(&file, b"noticed").unwrap();
    let line = uninstall(&fixture, accept);
    assert_first_steps(&line, &file);
    assert!(
        line.message.contains(&format!(
            "This program file was changed: {}.",
            file.display()
        )),
        "{}",
        line.message
    );
    assert!(
        line.message
            .contains("Before the repair, move the changed file to another folder."),
        "{}",
        line.message
    );
    assert_eq!(copies(&fixture), Vec::<PathBuf>::new());
}

#[cfg(windows)]
const TRY_AGAIN: &str = " Close any program using the file and check that you can read it. Then try removing AIRK again.";

/// Another program has the file open and shares it with nobody.
#[cfg(windows)]
fn in_use(file: &Path) -> std::fs::File {
    use std::os::windows::fs::OpenOptionsExt;
    std::fs::OpenOptions::new()
        .read(true)
        .share_mode(0)
        .open(file)
        .unwrap()
}

/// The refusal names the file and the cause that Windows gives, and ends with
/// the advice to try again. `known` is what AIRK found out about other files.
#[cfg(windows)]
fn assert_try_again(line: &ErrorLine, known: &str, file: &Path, code: u32) {
    let start = format!(
        "{NOTHING_REMOVED}{known} AIRK could not read this program file: {} (",
        file.display()
    );
    let cause = line
        .message
        .strip_prefix(&start)
        .and_then(|rest| rest.strip_suffix(&format!(").{TRY_AGAIN}")))
        .unwrap_or_else(|| panic!("{}", line.message));
    assert!(cause.ends_with(&format!("(os error {code})")), "{cause}");
}

/// A repair cannot help while the file is in use, and it may be intact.
#[cfg(windows)]
#[test]
fn a_program_file_that_is_in_use_asks_to_try_again_and_not_to_repair() {
    for (relative, class, code) in [
        (NOTICES, ExitClass::Refused, "uninstall_not_started"),
        (INVENTORY_FILE, ExitClass::Refused, "uninstall_not_started"),
        (
            "bin/airk.exe",
            ExitClass::InstallationUnverified,
            "installation_unverified",
        ),
    ] {
        let fixture = finished_fixture(b"service image");
        let file = fixture
            .program
            .join(relative.split('/').collect::<PathBuf>());
        let held = in_use(&file);
        let line = uninstall(&fixture, accept);
        assert_eq!((line.class, line.code.as_str()), (class, code));
        assert_try_again(&line, "", &file, 32);
        assert_eq!(copies(&fixture), Vec::<PathBuf>::new());
        drop(held);
    }
}

/// What is known about the other files stays visible. The repair comes when
/// every file can be read.
#[cfg(windows)]
#[test]
fn a_changed_or_missing_file_is_named_and_its_repair_waits_for_the_file_in_use() {
    const HELP: &str = "share/help.html";
    const APP_FILE: &str = "AIRK.app/Contents/Info.plist";
    let fixture = finished_fixture_with(b"service image", &[(HELP, b"help"), (APP_FILE, b"app")]);
    let [help, app_file] =
        [HELP, APP_FILE].map(|name| fixture.program.join(name.split('/').collect::<PathBuf>()));
    let notices = fixture.program.join(NOTICES);
    std::fs::write(&help, b"HELP").unwrap();
    let changed = format!(" This program file was changed: {}.", help.display());
    for file in [&notices, &app_file] {
        let held = in_use(file);
        assert_try_again(&uninstall(&fixture, accept), &changed, file, 32);
        drop(held);
    }
    let line = uninstall(&fixture, accept);
    assert_first_steps(&line, &help);
    assert!(
        line.message
            .contains("Before the repair, move the changed file to another folder."),
        "{line:?}"
    );

    std::fs::remove_file(&app_file).unwrap();
    let held = in_use(&notices);
    let missing = format!(" This program file is missing: {}.", app_file.display());
    let line = uninstall(&fixture, accept);
    assert_eq!(line.code, "uninstall_not_started");
    assert_try_again(&line, &format!("{missing}{changed}"), &notices, 32);
    drop(held);
    assert_eq!(copies(&fixture), Vec::<PathBuf>::new());
}

/// Closing a program does not help here: AIRK can read the file, and refuses
/// its second name.
#[test]
fn a_program_file_with_a_second_name_still_needs_the_repair() {
    let fixture = finished_fixture(b"service image");
    let file = fixture.program.join(NOTICES);
    std::fs::hard_link(&file, fixture.program.join("second")).unwrap();
    let line = uninstall(&fixture, accept);
    assert_first_steps(&line, &file);
    assert!(
        line.message.contains(&format!(
            "AIRK could not read this program file: {} (aliased runtime file).",
            file.display()
        )),
        "{line:?}"
    );
    assert!(!line.message.contains("Close any program"), "{line:?}");
    assert_eq!(copies(&fixture), Vec::<PathBuf>::new());
}

/// An open uninstaller holds its data file.
#[cfg(windows)]
#[test]
fn an_uninstaller_that_is_in_use_asks_to_try_again_and_not_to_repair() {
    use airk_core::install_record::inno_handoff::HANDOFF_FILE;
    for name in ["unins000.exe", "unins000.dat", HANDOFF_FILE] {
        let fixture = finished_fixture(b"service image");
        let file = fixture.program.join(name);
        let held = in_use(&file);
        let line = uninstall(&fixture, accept);
        assert_eq!(
            (line.class, line.code.as_str()),
            (ExitClass::Refused, "uninstall_not_started")
        );
        assert_try_again(&line, "", &file, 32);
        assert_eq!(copies(&fixture), Vec::<PathBuf>::new());
        drop(held);
    }
}

/// The file opens, and the system refuses to read it. Opening it again would
/// succeed, so the refusal can only come from the read itself.
#[cfg(windows)]
#[test]
fn a_file_that_opens_and_cannot_be_read_asks_to_try_again_and_not_to_repair() {
    use airk_core::install_record::inno_handoff::HANDOFF_FILE;
    for name in [
        NOTICES,
        INVENTORY_FILE,
        HANDOFF_FILE,
        "unins000.exe",
        "unins000.dat",
    ] {
        let fixture = finished_fixture(b"service image");
        let file = fixture.program.join(name);
        let locked = std::fs::File::open(&file).unwrap();
        locked.lock().unwrap();
        assert!(std::fs::File::open(&file).is_ok(), "{name}");
        let line = uninstall(&fixture, accept);
        assert_eq!(
            (line.class, line.code.as_str()),
            (ExitClass::Refused, "uninstall_not_started")
        );
        assert_try_again(&line, "", &file, 33);
        assert_eq!(copies(&fixture), Vec::<PathBuf>::new());
        // The same intact file no longer stops the check.
        locked.unlock().unwrap();
        let line = uninstall(&fixture, refuse_copies);
        assert!(!line.message.contains("Close any program"), "{line:?}");
    }
}

/// The uninstaller is not in the payload list, and it is checked first too.
#[cfg(windows)]
#[test]
fn a_damaged_windows_uninstaller_is_refused_before_a_copy_is_made() {
    for name in ["unins000.exe", "unins000.dat"] {
        let fixture = finished_fixture(b"service image");
        std::fs::remove_file(fixture.program.join(name)).unwrap();
        let line = uninstall(&fixture, accept);
        assert_first_steps(&line, &fixture.program);
        assert!(line.message.contains("its uninstaller"), "{line:?}");
        assert_eq!(copies(&fixture), Vec::<PathBuf>::new());
    }
}

#[test]
fn a_removal_without_a_finished_setup_says_to_run_the_installer_again() {
    let fixture = finished_fixture(b"service image");
    std::fs::remove_file(fixture.pointer.with_file_name("active-setup.json")).unwrap();
    let line = uninstall(&fixture, accept);
    assert!(line.message.starts_with(NOTHING_REMOVED), "{line:?}");
    assert!(
        line.message.contains("Run the AIRK 1.9.0 installer again"),
        "{line:?}"
    );
    assert_eq!(copies(&fixture), Vec::<PathBuf>::new());
}

/// The whole copy exists when its programs are refused.
#[test]
fn a_removal_that_fails_during_its_copy_deletes_the_copy() {
    let fixture = finished_fixture(b"service image");
    let line = uninstall(&fixture, refuse_copies);
    assert_eq!(line.code, "uninstall_not_started");
    assert!(
        line.message
            .contains("AIRK could not make the copy of its program that a removal needs"),
        "{line:?}"
    );
    // The text names the installed program, because its copy is gone.
    assert!(!line.message.contains("removal-operations"), "{line:?}");
    assert!(
        line.message
            .contains(&fixture.program.display().to_string()),
        "{line:?}"
    );
    assert_eq!(copies(&fixture), Vec::<PathBuf>::new());
}

#[test]
fn a_copy_that_stops_between_two_files_is_deleted() {
    let fixture = finished_fixture(b"service image");
    let (mut own, operation, verified) = own_folder(&fixture);
    let folder = own.path().to_owned();
    let bytes = std::fs::read(fixture.program.join(INVENTORY_FILE)).unwrap();
    let digest = Sha256Digest::from_bytes(Sha256::digest(&bytes).into());
    let inventory = PayloadInventory::decode(&bytes, digest).unwrap();
    // The last listed file goes away after the check.
    std::fs::remove_file(fixture.program.join(inventory.files.keys().last().unwrap())).unwrap();
    let line = retain_program(
        &mut own,
        &fixture.program,
        &verified,
        &operation,
        (&bytes, &inventory),
        accept,
    )
    .unwrap_err();
    assert!(folder.join("recovery-program").read_dir().unwrap().count() > 0);
    let line = withdraw(own, &fixture.program, line);
    assert!(!line.message.contains("could not delete"), "{line:?}");
    assert!(!folder.exists());
}

/// The refusal of a removal that has its whole copy, before the copy is given up.
fn refused_copy(fixture: &Fixture) -> (OwnFolder, PathBuf, ErrorLine) {
    let (mut own, operation, verified) = own_folder(fixture);
    let folder = own.path().to_owned();
    copy_program(&mut own, fixture, &operation, &verified, accept).unwrap();
    for name in [OPERATION_FILE, INVENTORY_FILE] {
        assert!(folder.join(name).is_file(), "{name}");
    }
    assert!(folder.join("recovery-program").join(NOTICES).is_file());
    let refusal = removal_not_started(&format!("{NOTHING_REMOVED} Close AIRK first"));
    (own, folder, refusal)
}

/// Copy the program as `launch` does it.
fn copy_program(
    own: &mut OwnFolder,
    fixture: &Fixture,
    operation: &SetupOperation,
    verified: &Verified,
    signature: Signature,
) -> Result<PathBuf, ErrorLine> {
    let bytes = std::fs::read(fixture.program.join(INVENTORY_FILE)).unwrap();
    let digest = Sha256Digest::from_bytes(Sha256::digest(&bytes).into());
    let inventory = PayloadInventory::decode(&bytes, digest).unwrap();
    retain_program(
        own,
        &fixture.program,
        verified,
        operation,
        (&bytes, &inventory),
        signature,
    )
}

fn kept_folder(folder: &Path) -> String {
    format!(
        "{NOTHING_REMOVED} Close AIRK first. AIRK could not identify or delete everything in its temporary folder {}, so it kept the folder. Check what is in it before you delete it.",
        plain(folder)
    )
}

#[test]
fn an_intact_copy_is_deleted_completely() {
    let fixture = finished_fixture(b"service image");
    let (own, folder, refusal) = refused_copy(&fixture);
    let expected = refusal.message.clone();
    let line = withdraw(own, &fixture.program, refusal);
    assert_eq!(line.message, expected);
    assert!(!folder.exists());
    assert_eq!(copies(&fixture), Vec::<PathBuf>::new());
}

/// A new folder does not say who made what is in it now.
#[test]
fn files_and_folders_that_this_removal_did_not_make_are_kept() {
    let fixture = finished_fixture(b"service image");
    let (own, folder, refusal) = refused_copy(&fixture);
    let recovery = folder.join("recovery-program");
    let unknown = [
        folder.join("notes.txt"),
        folder.join("mine").join("inner.txt"),
        recovery.join("extra.bin"),
    ];
    std::fs::create_dir(folder.join("mine")).unwrap();
    for file in &unknown {
        std::fs::write(file, b"not from AIRK").unwrap();
    }
    std::fs::create_dir(folder.join("empty")).unwrap();
    let line = withdraw(own, &fixture.program, refusal);
    for file in &unknown {
        assert_eq!(std::fs::read(file).unwrap(), b"not from AIRK");
    }
    assert!(folder.join("empty").is_dir());
    for own in [
        folder.join(OPERATION_FILE),
        folder.join(INVENTORY_FILE),
        recovery.join(NOTICES),
        recovery.join("bin"),
    ] {
        assert!(!own.exists(), "{}", own.display());
    }
    assert_eq!(
        (line.class, line.code.as_str()),
        (ExitClass::Refused, "removal_not_started")
    );
    assert_eq!(line.message, kept_folder(&folder));
}

/// The name and the place of a file do not prove who wrote it.
#[test]
fn a_file_that_replaced_a_copied_one_is_kept() {
    type Replace = fn(&Path, &[u8]);
    let replacements: [(&str, Replace, &[u8]); 3] = [
        (
            "another file",
            |file, bytes| {
                std::fs::rename(file, file.with_extension("moved")).unwrap();
                std::fs::write(file, bytes).unwrap();
            },
            b"other data",
        ),
        (
            "another file with the same bytes",
            |file, bytes| {
                std::fs::rename(file, file.with_extension("moved")).unwrap();
                std::fs::write(file, bytes).unwrap();
            },
            b"notices",
        ),
        (
            "other bytes in the same file",
            |file, bytes| std::fs::write(file, bytes).unwrap(),
            b"noticed",
        ),
    ];
    for (case, replace, bytes) in replacements {
        let fixture = finished_fixture(b"service image");
        let (own, folder, refusal) = refused_copy(&fixture);
        let file = folder.join("recovery-program").join(NOTICES);
        replace(&file, bytes);
        let line = withdraw(own, &fixture.program, refusal);
        assert_eq!(std::fs::read(&file).unwrap(), bytes, "{case}");
        assert!(!folder.join(OPERATION_FILE).exists(), "{case}");
        assert_eq!(line.message, kept_folder(&folder), "{case}");
    }
}

/// The copy's own folder moved away, and another one has its name.
#[test]
fn a_folder_that_replaced_a_copied_one_is_kept() {
    for content in [Some(b"other data"), None] {
        let fixture = finished_fixture(b"service image");
        let (own, folder, refusal) = refused_copy(&fixture);
        let bin = folder.join("recovery-program").join("bin");
        std::fs::rename(&bin, folder.join("moved")).unwrap();
        std::fs::create_dir(&bin).unwrap();
        let client = bin.join(if cfg!(windows) { "airk.exe" } else { "airk" });
        if let Some(bytes) = content {
            std::fs::write(&client, bytes).unwrap();
        }
        let line = withdraw(own, &fixture.program, refusal);
        assert!(bin.is_dir());
        assert_eq!(
            std::fs::read(&client).ok().as_deref(),
            content.map(<[u8; 10]>::as_slice)
        );
        assert_eq!(line.message, kept_folder(&folder));
    }
}

/// Windows deletes the data streams of an empty folder with it. AIRK writes
/// none, so a stream on its folder or file is somebody's content.
#[cfg(windows)]
#[test]
fn an_entry_with_a_data_stream_is_kept() {
    let bin = Path::new(RECOVERY_PROGRAM).join("bin");
    let notices = Path::new(RECOVERY_PROGRAM).join(NOTICES);
    for owner in [
        Path::new(""),
        Path::new(RECOVERY_PROGRAM),
        &bin,
        &notices,
        Path::new(OPERATION_FILE),
    ] {
        let fixture = finished_fixture(b"service image");
        let (own, folder, refusal) = refused_copy(&fixture);
        // `components` drops the separator that joining nothing leaves.
        let path: PathBuf = folder.join(owner).components().collect();
        let mut stream = path.clone().into_os_string();
        stream.push(":note");
        std::fs::write(&stream, b"not from AIRK").unwrap();
        let line = withdraw(own, &fixture.program, refusal);
        let case = owner.display();
        assert!(path.exists(), "{case}");
        assert_eq!(std::fs::read(&stream).unwrap(), b"not from AIRK", "{case}");
        assert!(!folder.join(INVENTORY_FILE).exists(), "{case}");
        assert_eq!(
            (line.class, line.code.as_str()),
            (ExitClass::Refused, "removal_not_started")
        );
        assert_eq!(line.message, kept_folder(&folder), "{case}");
    }
}

/// A name that is taken stops the copy, and its file stays.
#[test]
fn a_file_that_stands_where_the_copy_goes_is_kept() {
    for taken in ["operation.json", "operation.json.writing", INVENTORY_FILE] {
        let fixture = finished_fixture(b"service image");
        let (mut own, operation, verified) = own_folder(&fixture);
        let file = own.path().join(taken);
        std::fs::write(&file, b"not from AIRK").unwrap();
        let line = copy_program(&mut own, &fixture, &operation, &verified, accept).unwrap_err();
        let line = withdraw(own, &fixture.program, line);
        assert_eq!(std::fs::read(&file).unwrap(), b"not from AIRK", "{taken}");
        assert!(line.message.contains("so it kept the folder"), "{line:?}");
    }
}

/// Only a message that this admission program wrote says that nothing began.
#[test]
fn a_message_from_before_the_admission_keeps_the_copy() {
    let fixture = finished_fixture(b"service image");
    let (mut own, operation, verified) = own_folder(&fixture);
    let folder = own.path().to_owned();
    copy_program(&mut own, &fixture, &operation, &verified, accept).unwrap();
    crate::install::tests::private(
        &folder.join("error.txt"),
        b"removal_not_started: from another run",
    );
    let result = run_admission(own, &fixture, &operation, &verified, "exit /b 1", "exit 1");
    let line = result.unwrap_err();
    assert_eq!(line.class, ExitClass::OutcomeUnknown, "{line:?}");
    assert!(folder.join(OPERATION_FILE).is_file());
    assert!(folder.join("recovery-program").join(NOTICES).is_file());
}

/// This run's folder and request, as `launch` makes them.
fn own_folder(fixture: &Fixture) -> (OwnFolder, SetupOperation, Verified) {
    with_fixture_pointer(&fixture.pointer, Ok(()), || {
        let Discovery::Verified(verified) = crate::install::discover() else {
            panic!("the fixture verifies");
        };
        let id = Incarnation::from_bytes([0x31; 16]);
        let digest = Sha256Digest::from_bytes([0x32; 32]);
        let operation = operation(&verified, id, digest, now_unix_ms(), IndexDeletion::Purge);
        let parent = recovery_parent().unwrap();
        let own = OwnFolder::create(&parent, &format!("airk-setup-{id}")).unwrap();
        (own, operation, *verified)
    })
}

/// Run a script as the admission program of a removal that has its whole copy.
fn admission(windows: &str, unix: &str) -> (Fixture, PathBuf, Result<(), ErrorLine>) {
    let fixture = finished_fixture(b"service image");
    let (mut own, operation, verified) = own_folder(&fixture);
    let folder = own.path().to_owned();
    copy_program(&mut own, &fixture, &operation, &verified, accept).unwrap();
    let result = run_admission(own, &fixture, &operation, &verified, windows, unix);
    (fixture, folder, result)
}

fn run_admission(
    own: OwnFolder,
    fixture: &Fixture,
    operation: &SetupOperation,
    verified: &Verified,
    windows: &str,
    unix: &str,
) -> Result<(), ErrorLine> {
    let scripts = tempfile::tempdir().unwrap();
    let script = if cfg!(windows) {
        // The request's folder is where Setup writes its reason.
        let path = scripts.path().join("admission.cmd");
        std::fs::write(&path, format!("@echo off\r\n{windows}\r\n")).unwrap();
        path
    } else {
        let path = scripts.path().join("admission");
        std::fs::write(&path, format!("#!/bin/sh\numask 077\n{unix}\n")).unwrap();
        path
    };
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o700)).unwrap();
    }
    let image = InstallationImage {
        pointer: verified.pointer.clone(),
        record: verified.record.clone(),
    };
    with_fixture_pointer(&fixture.pointer, Ok(()), || {
        admit(own, &fixture.program, &script, operation, &image)
    })
}

#[test]
fn setup_says_the_removal_did_not_start_and_the_copy_is_deleted() {
    let (fixture, folder, result) = admission(
        "<nul set /p =\"removal_not_started: Close AIRK first\">\"%~dp4error.txt\"\r\nexit /b 1",
        "printf 'removal_not_started: Close AIRK first' >\"${4%/*}/error.txt\"\nexit 1",
    );
    let line = result.unwrap_err();
    assert_eq!(
        (line.class, line.code.as_str()),
        (ExitClass::Refused, "removal_not_started")
    );
    assert_eq!(line.message, format!("{NOTHING_REMOVED} Close AIRK first."));
    assert!(!folder.exists());
    assert_eq!(copies(&fixture), Vec::<PathBuf>::new());
}

/// Setup may have admitted the removal in each of these cases.
#[test]
fn an_admission_that_was_ended_or_gave_no_reason_keeps_the_copy() {
    for (windows, unix) in [
        ("exit /b 1", "exit 1"),
        ("exit /b -1073741510", "kill -KILL $$"),
        (
            "<nul set /p =\"setup_failed: disk full\">\"%~dp4error.txt\"\r\nexit /b 1",
            "printf 'setup_failed: disk full' >\"${4%/*}/error.txt\"\nexit 1",
        ),
        // It reports success, and no admitted removal is on record.
        ("exit /b 0", "exit 0"),
    ] {
        let (_fixture, folder, result) = admission(windows, unix);
        let line = result.unwrap_err();
        assert_eq!(
            (line.class, line.code.as_str()),
            (ExitClass::OutcomeUnknown, "uninstall_outcome_unknown"),
            "{windows}"
        );
        assert!(line.message.contains(&folder.display().to_string()));
        assert!(folder.join(OPERATION_FILE).is_file(), "{windows}");
        assert!(folder.join("recovery-program").join(NOTICES).is_file());
    }
}

/// A program that cannot start says nothing either.
#[test]
fn an_admission_that_never_answers_keeps_the_copy() {
    let fixture = finished_fixture(b"service image");
    let (mut own, operation, verified) = own_folder(&fixture);
    let folder = own.path().to_owned();
    copy_program(&mut own, &fixture, &operation, &verified, accept).unwrap();
    let image = InstallationImage {
        pointer: verified.pointer.clone(),
        record: verified.record.clone(),
    };
    let line = with_fixture_pointer(&fixture.pointer, Ok(()), || {
        admit(
            own,
            &fixture.program,
            &folder.join("absent"),
            &operation,
            &image,
        )
    })
    .unwrap_err();
    assert_eq!(line.class, ExitClass::OutcomeUnknown);
    assert!(folder.join(OPERATION_FILE).is_file());
}

/// The person continues an admitted removal, and it is refused again.
#[test]
fn a_continued_removal_keeps_its_folder() {
    let fixture = finished_fixture(b"service image");
    let journal = crate::install::tests::write_portable_removal_journal(&fixture, false);
    let active: airk_core::install_record::setup_recovery::active::ActiveSetup =
        serde_json::from_slice(&std::fs::read(journal).unwrap()).unwrap();
    let folder = with_fixture_pointer(&fixture.pointer, Ok(()), || recovery_parent().unwrap())
        .join(format!("airk-setup-{}", active.operation.operation_id));
    airk_ipc::endpoint::prepare_root(&folder).unwrap();
    airk_ipc::endpoint::prepare_root(&folder.join("recovery-program")).unwrap();
    crate::install::tests::private(&folder.join("error.txt"), b"removal_not_started: earlier");
    let purge = active.operation.options.delete_indexes == IndexDeletion::Purge;
    for purge in [purge, !purge] {
        let line = with_fixture_pointer(&fixture.pointer, Ok(()), || resume_started(purge))
            .err()
            .expect("the continuation is refused");
        assert!(
            line.message.starts_with("retained original operation "),
            "{line:?}"
        );
        assert!(folder.join("recovery-program").is_dir());
        assert!(folder.join("error.txt").is_file());
        assert_eq!(copies(&fixture).len(), 1);
    }
}

/// A finished native run of a continued removal: the reason is shown without
/// a command to resume, and this program deletes nothing.
#[cfg(unix)]
#[test]
fn a_continued_native_removal_that_did_not_start_shows_only_its_reason() {
    let fixture = finished_fixture(b"service image");
    let (mut own, operation, _) = own_folder(&fixture);
    let folder = own.path().to_owned();
    own.publish(OPERATION_FILE, &canonical(&operation)).unwrap();
    let request = folder.join(OPERATION_FILE);
    drop(own);
    crate::install::tests::private(
        &folder.join("error.txt"),
        b"removal_not_started: Close AIRK first",
    );
    let process = spawn_setup(Path::new("/usr/bin/false"), &request).unwrap();
    let line = process
        .finish(&operation, &request, &folder.join("receipt.json"))
        .unwrap_err();
    assert_eq!(line.code, "removal_not_started");
    assert_eq!(line.message, "AIRK was not removed. Close AIRK first.");
    assert!(request.is_file());
}

#[cfg(windows)]
fn link_folder(target: &Path, link: &Path) {
    let made = std::process::Command::new("cmd.exe")
        .args(["/d", "/c", "mklink", "/J"])
        .arg(link)
        .arg(target)
        .output()
        .unwrap();
    assert!(made.status.success(), "{made:?}");
}

#[cfg(unix)]
fn link_folder(target: &Path, link: &Path) {
    std::os::unix::fs::symlink(target, link).unwrap();
}

/// The refusal stays, and the folder that is left is named after it.
#[test]
fn a_link_in_the_folder_is_not_followed_and_the_folder_is_named() {
    let fixture = finished_fixture(b"service image");
    let elsewhere = tempfile::tempdir().unwrap();
    let kept = elsewhere.path().join("keep.txt");
    std::fs::write(&kept, b"keep").unwrap();
    let (own, folder, refusal) = refused_copy(&fixture);
    // One link has a new name, and one took the place of a copied folder.
    link_folder(elsewhere.path(), &folder.join("link"));
    let bin = folder.join("recovery-program").join("bin");
    std::fs::rename(&bin, folder.join("moved")).unwrap();
    let client = if cfg!(windows) { "airk.exe" } else { "airk" };
    std::fs::copy(
        folder.join("moved").join(client),
        elsewhere.path().join(client),
    )
    .unwrap();
    link_folder(elsewhere.path(), &bin);

    let line = withdraw(own, &fixture.program, refusal);
    assert_eq!(std::fs::read(&kept).unwrap(), b"keep");
    assert!(elsewhere.path().join(client).is_file());
    assert!(!folder.join(OPERATION_FILE).exists(), "the rest is deleted");
    assert_eq!(
        (line.class, line.code.as_str()),
        (ExitClass::Refused, "removal_not_started")
    );
    assert_eq!(line.message, kept_folder(&folder));
}

/// The name alone does not say which folder is deleted, and the refusal does
/// not send the person to delete the other one.
#[cfg(unix)]
#[test]
fn another_folder_with_the_same_name_is_kept() {
    let fixture = finished_fixture(b"service image");
    let (own, folder, refusal) = refused_copy(&fixture);
    let moved = folder.with_extension("moved");
    std::fs::rename(&folder, &moved).unwrap();
    std::fs::create_dir(&folder).unwrap();
    std::fs::write(folder.join(OPERATION_FILE), b"keep").unwrap();
    let line = withdraw(own, &fixture.program, refusal);
    assert_eq!(std::fs::read(folder.join(OPERATION_FILE)).unwrap(), b"keep");
    assert!(moved.join(OPERATION_FILE).is_file());
    assert_eq!(
        line.message,
        format!(
            "{NOTHING_REMOVED} Close AIRK first. AIRK could not confirm that the folder {} is its own temporary folder, so it did not delete it. Do not delete it unless you know what is in it.",
            plain(&folder)
        )
    );
}

/// Windows refuses to move or replace the folder while this run holds it.
#[cfg(windows)]
#[test]
fn nobody_can_replace_the_folder_of_a_running_removal() {
    let fixture = finished_fixture(b"service image");
    let (own, _, _) = own_folder(&fixture);
    let folder = own.path().to_owned();
    std::fs::rename(&folder, folder.with_extension("moved")).unwrap_err();
    own.delete().unwrap();
    assert!(!folder.exists());
}

#[test]
fn a_name_that_is_taken_is_not_used_or_deleted() {
    let fixture = finished_fixture(b"service image");
    let (own, _, _) = own_folder(&fixture);
    let folder = own.path().to_owned();
    drop(own);
    std::fs::write(folder.join("keep.txt"), b"keep").unwrap();
    let name = folder.file_name().unwrap().to_str().unwrap();
    assert!(OwnFolder::create(folder.parent().unwrap(), name).is_err());
    assert!(folder.join("keep.txt").is_file());
}

#[test]
fn a_refusal_never_names_a_file_in_the_deleted_folder() {
    let folder = Path::new("/private/removal-operations/airk-setup-31");
    let program = Path::new("/programs/AIRK");
    let copy = folder.join("recovery-program").join("airk");
    assert_eq!(
        without_copy(
            &format!("signature_refused: {}", copy.display()),
            folder,
            program
        ),
        format!("signature_refused: {}", program.join("airk").display())
    );
    for named in [folder.to_owned(), folder.join("error.txt")] {
        assert_eq!(
            without_copy(&format!("see {}", named.display()), folder, program),
            format!("{NOTHING_REMOVED} AIRK could not prepare the removal.")
        );
    }
    assert_eq!(
        without_copy("Close AIRK first.", folder, program),
        "Close AIRK first."
    );
}
