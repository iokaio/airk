// SPDX-License-Identifier: Apache-2.0
use super::*;
use std::{
    cell::{Cell, RefCell},
    os::unix::fs::{PermissionsExt, symlink},
};

thread_local! {
    static LOGIN_HOME: RefCell<Option<PathBuf>> = const { RefCell::new(None) };
}

/// Give the Setup entry points an account whose home and login shell belong to
/// a private installation. Without one they get no account at all.
pub(in crate::setup_role) fn with_login_home<T>(
    root: &Path,
    check: impl FnOnce() -> Result<T>,
) -> Result<T> {
    let home = root.join("login-home");
    if !home.try_exists()? {
        return check();
    }
    ensure!(
        home.canonicalize()? == home
            && home.starts_with(std::env::temp_dir().canonicalize()?)
            && home.join("zsh").canonicalize()? == home.join("zsh"),
        "the login home escaped its disposable installation"
    );
    airk_ipc::endpoint::require_existing_root(&home)?;
    LOGIN_HOME.with_borrow_mut(|selected| *selected = Some(home));
    let checked = check();
    LOGIN_HOME.with_borrow_mut(|selected| *selected = None);
    checked
}

pub(super) fn login_home() -> Option<Account> {
    LOGIN_HOME.with_borrow(Clone::clone).map(private_account)
}

fn private_account(home: PathBuf) -> Account {
    Account {
        shell: home.join("zsh"),
        home,
        zdot: None,
        // SAFETY: read-only process identity.
        uid: unsafe { libc::geteuid() },
        // A loaded machine may start a shell slowly.
        probe_limit: Duration::from_secs(10),
    }
}

fn home() -> Result<(tempfile::TempDir, Account)> {
    let directory = tempfile::tempdir_in(std::env::temp_dir().canonicalize()?)?;
    let account = private_account(directory.path().to_path_buf());
    Ok((directory, account))
}

fn edit(profile: Profile, text: &[u8], uid: u32) -> Result<Live> {
    profile.stage(text, uid)?.exchange()?.settle()
}

fn with_block(profile: &Profile) -> Vec<u8> {
    match append(profile.bytes()) {
        Change::Write(text) => text,
        _ => panic!("append"),
    }
}

/// A startup file as a person wrote it, and Setup's edit beside it.
fn staged(account: &Account, text: &str) -> Result<(PathBuf, PathBuf, Staged)> {
    let path = account.home.join(".zprofile");
    fs::write(&path, text)?;
    let profile = Profile::open(path.clone(), account.uid)?;
    let edited = with_block(&profile);
    let staged = profile.stage(&edited, account.uid)?;
    Ok((path.clone(), second_path(&path), staged))
}

/// Save as most editors do, with a new file in place of the old one.
fn save(path: &Path, text: &str) -> Result<()> {
    let other = path.with_file_name("editor-save");
    fs::write(&other, text)?;
    Ok(fs::rename(other, path)?)
}

fn object(path: &Path) -> Result<(u64, u64)> {
    let entry = fs::symlink_metadata(path)?;
    Ok((entry.dev(), entry.ino()))
}

/// Every name in the private home.
fn names(account: &Account) -> Result<Vec<String>> {
    let mut names = fs::read_dir(&account.home)?
        .map(|entry| Ok(entry?.file_name().to_string_lossy().into_owned()))
        .collect::<Result<Vec<_>>>()?;
    names.sort();
    Ok(names)
}

/// The error, for results whose value cannot be printed.
fn refused<T>(result: Result<T>) -> anyhow::Error {
    match result {
        Ok(_) => panic!("this must be refused"),
        Err(error) => error,
    }
}

fn beside<T>(result: Result<T>) -> Option<Beside> {
    refused(result).downcast_ref::<Beside>().copied()
}

/// A program folder with an executable, as Setup places one.
fn installed(account: &Account, mode: u32) -> Result<PathBuf> {
    let program = account.home.join("program");
    let cli = program.join("AIRK.app/Contents/MacOS/airk");
    fs::create_dir_all(cli.parent().unwrap())?;
    fs::set_permissions(&program, fs::Permissions::from_mode(mode))?;
    executable_file(&cli, "installed")?;
    Ok(cli)
}

fn executable_file(path: &Path, says: &str) -> Result<()> {
    fs::create_dir_all(path.parent().unwrap())?;
    fs::write(path, format!("#!/bin/sh\necho {says}\n"))?;
    fs::set_permissions(path, fs::Permissions::from_mode(0o700))?;
    Ok(())
}

/// A shell whose login file is `.zprofile`, without a real zsh.
const READS_ZPROFILE: &str = r#"
[ ! -f "$HOME/.zprofile" ] || . "$HOME/.zprofile"
printf 'AIRK\0%s\0%s\0' "$PATH" "$HOME""#;

fn block(origin: Origin) -> Vec<u8> {
    origin.block(b"\n")
}

fn script(account: &Account, text: &str) -> Result<()> {
    fs::write(&account.shell, format!("#!/bin/sh\n{text}\n"))?;
    fs::set_permissions(&account.shell, fs::Permissions::from_mode(0o700))?;
    Ok(())
}

#[test]
fn install_preserves_mode_owner_extended_attributes_and_existing_bytes() -> Result<()> {
    let (_home, account) = home()?;
    let path = account.home.join(".zprofile");
    let user_text = b"# Earlier setting\r\n# No final newline";
    fs::write(&path, user_text)?;
    fs::set_permissions(&path, fs::Permissions::from_mode(0o640))?;
    let original = File::open(&path)?;
    let key = c"com.airk.test.profile";
    let value = b"user metadata";
    // SAFETY: the native call gets a live descriptor and bounded buffers.
    let set = unsafe {
        libc::fsetxattr(
            original.as_raw_fd(),
            key.as_ptr(),
            value.as_ptr().cast(),
            value.len(),
            0,
            0,
        )
    };
    assert_eq!(set, 0, "{}", io::Error::last_os_error());
    let profile = Profile::open(path.clone(), account.uid)?;
    let Change::Write(bytes) = append(profile.bytes()) else {
        panic!("append")
    };
    assert_eq!(edit(profile, &bytes, account.uid)?, Live::Setup);
    assert_eq!(names(&account)?, [".zprofile"]);
    let edited = File::open(&path)?;
    let metadata = edited.metadata()?;
    assert_eq!(metadata.mode() & 0o777, 0o640);
    assert_eq!(metadata.uid(), account.uid);
    assert_eq!(metadata.gid(), original.metadata()?.gid());
    assert!(fs::read(&path)?.starts_with(user_text));
    let mut restored = [0; 32];
    // SAFETY: the native call gets a live descriptor and writable buffer.
    let count = unsafe {
        libc::fgetxattr(
            edited.as_raw_fd(),
            key.as_ptr(),
            restored.as_mut_ptr().cast(),
            restored.len(),
            0,
            0,
        )
    };
    assert_eq!(count as usize, value.len());
    assert_eq!(&restored[..value.len()], value);
    let mut account = account;
    account.shell = account.home.join("another-shell");
    assert!(remove_for(&account).is_empty());
    assert_eq!(fs::read(&path)?, user_text);
    let restored_file = File::open(&path)?;
    assert_eq!(restored_file.metadata()?.mode() & 0o777, 0o640);
    let mut restored = [0; 32];
    // SAFETY: the native call gets a live descriptor and writable buffer.
    let count = unsafe {
        libc::fgetxattr(
            restored_file.as_raw_fd(),
            key.as_ptr(),
            restored.as_mut_ptr().cast(),
            restored.len(),
            0,
            0,
        )
    };
    assert_eq!(count as usize, value.len());
    assert_eq!(&restored[..value.len()], value);
    assert_eq!(names(&account)?, [".zprofile"]);
    Ok(())
}

#[test]
fn refuses_links_nonregular_unwritable_and_foreign_profiles() -> Result<()> {
    let (_home, account) = home()?;
    let path = account.home.join(".zprofile");
    let target = account.home.join("another");
    fs::write(&target, b"owner data")?;
    symlink(&target, &path)?;
    assert!(matches!(
        Profile::open(path.clone(), account.uid),
        Err(error) if error.to_string().contains("link to another file")
    ));
    assert_eq!(fs::read(&target)?, b"owner data");
    fs::remove_file(&path)?;
    fs::create_dir(&path)?;
    assert!(matches!(
        Profile::open(path.clone(), account.uid),
        Err(error) if error.to_string().contains("not a regular file")
    ));
    fs::remove_dir(&path)?;
    fs::write(&path, b"private settings")?;
    fs::set_permissions(&path, fs::Permissions::from_mode(0o400))?;
    assert!(matches!(
        Profile::open(path.clone(), account.uid),
        Err(error) if error.to_string().contains("cannot be written")
    ));
    fs::set_permissions(&path, fs::Permissions::from_mode(0o600))?;
    let parent = OpenedDirectory::open(&account.home)?;
    assert!(matches!(
        Profile::observe(&parent, OsStr::new(".zprofile"), account.uid.wrapping_add(1)),
        Err(error) if error.to_string().contains("belongs to another account")
    ));
    assert_eq!(fs::read(path)?, b"private settings");
    Ok(())
}

#[test]
fn edits_during_setup_win_over_the_staged_block() -> Result<()> {
    let (_home, account) = home()?;
    let path = account.home.join(".profile");
    fs::write(&path, b"old")?;
    let before = Profile::open(path.clone(), account.uid)?;
    let Change::Write(bytes) = append(before.bytes()) else {
        panic!("append")
    };
    fs::write(&path, b"a new user edit")?;
    assert!(edit(before, &bytes, account.uid).is_err());
    assert_eq!(fs::read(&path)?, b"a new user edit");
    fs::remove_file(&path)?;
    let absent = Profile::open(path.clone(), account.uid)?;
    fs::write(&path, b"a new file")?;
    assert!(edit(absent, &bytes, account.uid).is_err());
    assert_eq!(fs::read(&path)?, b"a new file");
    assert_eq!(names(&account)?, [".profile"]);
    Ok(())
}

type Save = fn(&Path) -> Result<()>;

#[test]
fn a_save_just_before_the_exchange_stays() -> Result<()> {
    let by_rename: Save = |path| save(path, "# mine\n# last save\n");
    let in_place: Save = |path| Ok(fs::write(path, "# mine\n# last save\n")?);
    for late_save in [by_rename, in_place] {
        let (_home, account) = home()?;
        let (path, _, staged) = staged(&account, "# mine\n")?;
        late_save(&path)?;
        let saved = object(&path)?;
        assert_eq!(refused(staged.exchange()).to_string(), CHANGED);
        assert_eq!(fs::read(&path)?, b"# mine\n# last save\n");
        assert_eq!(object(&path)?, saved, "the same file, not a copy");
        assert_eq!(names(&account)?, [".zprofile"]);
    }
    Ok(())
}

#[test]
fn a_file_deleted_or_replaced_before_the_exchange_is_respected() -> Result<()> {
    let (_home, account) = home()?;
    let (path, _, edit) = staged(&account, "# mine\n")?;
    fs::remove_file(&path)?;
    assert_eq!(refused(edit.exchange()).to_string(), CHANGED);
    assert!(names(&account)?.is_empty(), "a deleted file came back");

    let (path, _, edit) = staged(&account, "# mine\n")?;
    let target = account.home.join("elsewhere");
    fs::write(&target, "# not for Setup\n")?;
    fs::remove_file(&path)?;
    symlink(&target, &path)?;
    assert_eq!(refused(edit.exchange()).to_string(), CHANGED);
    assert_eq!(fs::read_link(&path)?, target);
    assert_eq!(fs::read(&target)?, b"# not for Setup\n");
    assert_eq!(names(&account)?, [".zprofile", "elsewhere"]);

    fs::remove_file(&path)?;
    let (path, _, edit) = staged(&account, "# mine\n")?;
    fs::remove_file(&path)?;
    fs::create_dir(&path)?;
    fs::write(path.join("inside"), "kept")?;
    assert_eq!(refused(edit.exchange()).to_string(), CHANGED);
    assert_eq!(fs::read(path.join("inside"))?, b"kept");
    assert_eq!(names(&account)?, [".zprofile", "elsewhere"]);

    // A new startup file never replaces one that appeared meanwhile.
    let (_home, account) = home()?;
    let path = account.home.join(".zprofile");
    let absent = Profile::open(path.clone(), account.uid)?;
    let text = with_block(&absent);
    let edit = absent.stage(&text, account.uid)?;
    fs::write(&path, "# new\n")?;
    assert_eq!(refused(edit.exchange()).to_string(), CHANGED);
    assert_eq!(fs::read(&path)?, b"# new\n");
    assert_eq!(names(&account)?, [".zprofile"]);
    Ok(())
}

#[test]
fn two_saves_around_an_exchange_both_stay() -> Result<()> {
    // One before the exchange, one just before its return.
    let (_home, account) = home()?;
    let (path, second, edit) = staged(&account, "# mine\n")?;
    save(&path, "# first save\n")?;
    let calls = Cell::new(0);
    let result = edit.exchange_with(&|root, name, other| {
        calls.set(calls.get() + 1);
        if calls.get() == 2 {
            save(&path, "# second save\n")?;
        }
        swap_names(root, name, other)
    });
    assert_eq!(beside(result), Some(Beside::Saved));
    assert_eq!(calls.get(), 2, "there is no third exchange");
    assert_eq!(fs::read(&path)?, b"# first save\n");
    assert_eq!(fs::read(&second)?, b"# second save\n");
    assert_eq!(names(&account)?, [".zprofile", ".zprofile.airk-new"]);

    // One before the exchange, one after it.
    let (_home, account) = home()?;
    let (path, second, edit) = staged(&account, "# mine\n")?;
    save(&path, "# first save\n")?;
    let result = edit.exchange_with(&|root, name, other| {
        swap_names(root, name, other)?;
        save(&path, "# second save\n")
    });
    assert_eq!(beside(result), Some(Beside::Saved));
    assert_eq!(fs::read(&path)?, b"# second save\n");
    assert_eq!(fs::read(&second)?, b"# first save\n");
    assert_eq!(names(&account)?, [".zprofile", ".zprofile.airk-new"]);
    Ok(())
}

#[test]
fn a_save_after_the_exchange_stays() -> Result<()> {
    // A newer startup file wins, and only the exact original goes.
    let (_home, account) = home()?;
    let (path, _, edit) = staged(&account, "# mine\n")?;
    let settling = edit.exchange()?;
    save(&path, "# newer\n")?;
    assert_eq!(settling.settle()?, Live::Newer);
    assert_eq!(fs::read(&path)?, b"# newer\n");
    assert_eq!(names(&account)?, [".zprofile"]);

    // An editor that had the original open writes to it after the exchange.
    let (path, _, edit) = staged(&account, "# mine\n")?;
    let mut editor = fs::OpenOptions::new().append(true).open(&path)?;
    let original = object(&path)?;
    let settling = edit.exchange()?;
    editor.write_all(b"# last line\n")?;
    assert_eq!(refused(settling.settle()).to_string(), CHANGED);
    assert_eq!(fs::read(&path)?, b"# mine\n# last line\n");
    assert_eq!(object(&path)?, original);
    assert_eq!(names(&account)?, [".zprofile"]);

    // A deleted startup file does not come back.
    let (path, second, edit) = staged(&account, "# mine\n")?;
    let settling = edit.exchange()?;
    fs::remove_file(&path)?;
    assert_eq!(beside(settling.settle()), Some(Beside::Missing));
    assert_eq!(fs::read(&second)?, b"# mine\n");
    assert_eq!(names(&account)?, [".zprofile.airk-new"]);
    Ok(())
}

#[test]
fn a_volume_that_cannot_exchange_names_keeps_the_file() -> Result<()> {
    let unsupported = |_: &OpenedDirectory, _: &OsStr, _: &OsStr| -> Result<()> {
        Err(io::Error::from_raw_os_error(libc::ENOTSUP).into())
    };
    let (_home, account) = home()?;
    let (path, _, edit) = staged(&account, "# mine\n")?;
    let original = object(&path)?;
    let error = refused(edit.exchange_with(&unsupported));
    assert_eq!(error.to_string(), NOT_SAFE);
    assert_eq!(object(&path)?, original);
    assert_eq!(fs::read(&path)?, b"# mine\n");
    assert_eq!(names(&account)?, [".zprofile"]);

    // A save just before it is not blamed on the volume.
    let (path, _, edit) = staged(&account, "# mine\n")?;
    save(&path, "# saved\n")?;
    let error = refused(edit.exchange_with(&unsupported));
    assert_eq!(error.to_string(), CHANGED);
    assert_eq!(fs::read(&path)?, b"# saved\n");
    assert_eq!(names(&account)?, [".zprofile"]);

    // The names decide, not the report.
    let (path, _, edit) = staged(&account, "# mine\n")?;
    let settling = edit.exchange_with(&|root, name, other| {
        swap_names(root, name, other)?;
        bail!("reported as failed")
    })?;
    assert_eq!(settling.settle()?, Live::Setup);
    assert_eq!(marker_count(&fs::read(&path)?, MARKER), 1);
    assert_eq!(names(&account)?, [".zprofile"]);
    Ok(())
}

#[test]
fn a_file_with_the_second_name_is_named_and_never_touched() -> Result<()> {
    let (_home, account) = home()?;
    script(&account, READS_ZPROFILE)?;
    let cli = installed(&account, 0o755)?;
    let path = account.home.join(".zprofile");
    let second = second_path(&path);
    let shown = display_path(&path);
    fs::write(&path, "# mine\n")?;
    let reviewed = plan(&account, true, &cli);
    let profile = Profile::open(path.clone(), account.uid)?;
    fs::write(&second, "# somebody's\n")?;
    let kept = object(&second)?;
    let unchanged = |expected: &[u8]| -> Result<()> {
        assert_eq!(fs::read(&path)?, expected);
        assert_eq!(fs::read(&second)?, b"# somebody's\n");
        assert_eq!(object(&second)?, kept);
        Ok(())
    };

    // It appeared after the last check, or after the review.
    let text = with_block(&profile);
    assert_eq!(
        beside(profile.stage(&text, account.uid)),
        Some(Beside::Kept)
    );
    unchanged(b"# mine\n")?;
    let left = with_help(Beside::Kept.text(&shown), Shell::Profile);
    assert_eq!(finish(&account, reviewed, &cli, None), left);
    unchanged(b"# mine\n")?;
    // A review says so, and offers no edit.
    let found = plan(&account, true, &cli);
    assert_eq!((found.text(true), found.token()), (left, NO_EDIT.into()));

    // Removal leaves the lines and says that they are still there.
    let lines = [b"# mine\n".as_slice(), &block(Origin::Existing)].concat();
    for text in [&lines, &block(Origin::Created)] {
        fs::write(&path, text)?;
        assert_eq!(
            remove_for(&account),
            [format!(
                "{}\n{}",
                lines_kept(&shown, Some(NOT_SAFE)),
                Beside::Kept.text(&shown)
            )]
        );
        unchanged(text)?;
    }
    Ok(())
}

#[test]
fn removal_of_a_created_file_keeps_every_save() -> Result<()> {
    let created = |account: &Account| -> Result<(PathBuf, Staged)> {
        let path = account.home.join(".zprofile");
        fs::write(&path, block(Origin::Created))?;
        let staged = Profile::open(path.clone(), account.uid)?.stage_deletion(account.uid)?;
        Ok((path, staged))
    };
    let (_home, account) = home()?;
    let (_, removal) = created(&account)?;
    removal.exchange()?.settle()?;
    assert!(names(&account)?.is_empty());

    let by_rename: Save = |path| save(path, "# last save\n");
    let in_place: Save = |path| Ok(fs::write(path, "# last save\n")?);
    for late_save in [by_rename, in_place] {
        let (_home, account) = home()?;
        let (path, removal) = created(&account)?;
        late_save(&path)?;
        let saved = object(&path)?;
        assert_eq!(refused(removal.exchange()).to_string(), CHANGED);
        assert_eq!(fs::read(&path)?, b"# last save\n");
        assert_eq!(object(&path)?, saved);
        assert_eq!(names(&account)?, [".zprofile"]);
    }

    // A new file under the old name stays, and Setup's own file goes.
    let (path, removal) = created(&account)?;
    let settling = removal.exchange()?;
    fs::write(&path, "# new\n")?;
    settling.settle()?;
    assert_eq!(fs::read(&path)?, b"# new\n");
    assert_eq!(names(&account)?, [".zprofile"]);

    // An editor that still had it open.
    fs::remove_file(&path)?;
    let (path, removal) = created(&account)?;
    let mut editor = fs::OpenOptions::new().append(true).open(&path)?;
    let settling = removal.exchange()?;
    editor.write_all(b"# last line\n")?;
    assert_eq!(refused(settling.settle()).to_string(), CHANGED);
    let expected = [block(Origin::Created).as_slice(), b"# last line\n"].concat();
    assert_eq!(fs::read(&path)?, expected);
    assert_eq!(names(&account)?, [".zprofile"]);

    // The same, but the name is taken by then.
    fs::remove_file(&path)?;
    let (path, removal) = created(&account)?;
    let mut editor = fs::OpenOptions::new().append(true).open(&path)?;
    let settling = removal.exchange()?;
    editor.write_all(b"# last line\n")?;
    fs::write(&path, "# new\n")?;
    assert_eq!(beside(settling.settle()), Some(Beside::Saved));
    assert_eq!(fs::read(&path)?, b"# new\n");
    assert_eq!(fs::read(second_path(&path))?, expected);
    assert_eq!(names(&account)?, [".zprofile", ".zprofile.airk-new"]);
    Ok(())
}

#[test]
fn removal_from_an_existing_file_keeps_a_late_save() -> Result<()> {
    let (_home, account) = home()?;
    let path = account.home.join(".zprofile");
    fs::write(
        &path,
        [b"# mine\n".as_slice(), &block(Origin::Existing)].concat(),
    )?;
    let profile = Profile::open(path.clone(), account.uid)?;
    let Some(Change::Write(text)) = profile.bytes().map(subtract) else {
        panic!("subtract")
    };
    assert_eq!(text, b"# mine\n");
    let staged = profile.stage(&text, account.uid)?;
    save(&path, "# last save\n")?;
    assert_eq!(refused(staged.exchange()).to_string(), CHANGED);
    assert_eq!(fs::read(&path)?, b"# last save\n");
    assert_eq!(names(&account)?, [".zprofile"]);
    Ok(())
}

#[test]
fn an_interruption_leaves_every_version_and_the_next_run_names_it() -> Result<()> {
    let (_home, mut account) = home()?;
    script(&account, READS_ZPROFILE)?;
    let cli = installed(&account, 0o755)?;
    ensure_link(&account, &cli)?;
    let path = account.home.join(".zprofile");
    let second = second_path(&path);
    let shown = display_path(&path);
    let kept = Beside::Kept.text(&shown);

    // Stopped before the exchange: the startup file is as it was.
    let (_, _, edit) = staged(&account, "# mine\n")?;
    drop(edit);
    let copy = fs::read(&second)?;
    assert_eq!(fs::read(&path)?, b"# mine\n");
    assert_eq!(
        finish_for(&account, true, &cli, None),
        with_help(kept.clone(), Shell::Profile)
    );
    assert_eq!(fs::read(&path)?, b"# mine\n");
    assert_eq!(fs::read(&second)?, copy);
    fs::remove_file(&second)?;

    // Stopped after it: the edit is complete, the earlier version beside it.
    let (_, _, edit) = staged(&account, "# mine\n")?;
    drop(edit.exchange()?);
    let edited = fs::read(&path)?;
    assert_eq!(marker_count(&edited, MARKER), 1);
    assert_eq!(
        finish_for(&account, true, &cli, None),
        format!("{READY}\n{kept}")
    );
    assert_eq!(fs::read(&path)?, edited);
    assert_eq!(fs::read(&second)?, b"# mine\n");
    fs::remove_file(&second)?;

    // Stopped while a created file was removed. It is under the second name.
    account.shell = account.home.join("another-shell");
    fs::write(&path, block(Origin::Created))?;
    let removal = Profile::open(path.clone(), account.uid)?.stage_deletion(account.uid)?;
    drop(removal.exchange()?);
    assert!(!path.exists());
    for _ in 0..2 {
        assert_eq!(remove_for(&account), [kept.as_str()]);
        assert_eq!(fs::read(&second)?, block(Origin::Created));
    }
    Ok(())
}

#[test]
fn a_save_during_the_login_check_is_not_lost_or_run() -> Result<()> {
    // The shell adds to the displaced original as an editor would that still
    // has it open, and runs only the startup file.
    let (_home, account) = home()?;
    let cli = installed(&account, 0o755)?;
    let path = account.home.join(".zprofile");
    fs::write(&path, "# mine\n")?;
    script(
        &account,
        &format!(
            "if [ -f \"$HOME/.zprofile.airk-new\" ]; then\n\
             command cp \"$HOME/.zprofile.airk-new\" \"$HOME/displaced\"\n\
             printf '%s\\n' ': >\"$HOME/ran\"' >>\"$HOME/.zprofile.airk-new\"\n\
             fi{READS_ZPROFILE}"
        ),
    )?;
    let text = finish(&account, plan(&account, true, &cli), &cli, None);
    assert_eq!(
        text,
        left_alone(false, Shell::Profile, Some((&display_path(&path), CHANGED)))
    );
    // Only the proved original stood there when the login check started.
    assert_eq!(fs::read(account.home.join("displaced"))?, b"# mine\n");
    assert!(!account.home.join("ran").exists());
    assert_eq!(fs::read(&path)?, b"# mine\n: >\"$HOME/ran\"\n");
    assert!(!has_second_file(&path));
    Ok(())
}

#[test]
fn a_file_that_appears_beside_a_new_startup_file_stays_there() -> Result<()> {
    let (_home, account) = home()?;
    let cli = installed(&account, 0o755)?;
    let path = account.home.join(".zprofile");
    script(
        &account,
        &format!(
            "[ ! -f \"$HOME/.zprofile\" ] || printf '%s\\n' \"# somebody's\" >\"$HOME/.zprofile.airk-new\"{READS_ZPROFILE}"
        ),
    )?;
    assert_eq!(
        finish_for(&account, true, &cli, None),
        format!("{READY}\n{}", Beside::Kept.text(&display_path(&path)))
    );
    assert_eq!(fs::read(&path)?, block(Origin::Created));
    assert_eq!(fs::read(second_path(&path))?, b"# somebody's\n");
    Ok(())
}

#[test]
fn cleanup_deletes_only_its_own_complete_and_unchanged_block() -> Result<()> {
    let (_home, mut account) = home()?;
    account.shell = account.home.join("another-shell");
    let created = account.home.join(".profile");
    let existing = account.home.join(".zprofile");
    let edited = account.home.join(".bash_login");
    let Change::Write(block) = append(None) else {
        panic!("append")
    };
    let Change::Write(existing_block) = append(Some(b"")) else {
        panic!("append")
    };
    fs::write(&created, &block)?;
    fs::write(&existing, existing_block)?;
    let changed = String::from_utf8(block)?.replace("export PATH", "export EXTRA_PATH");
    fs::write(&edited, &changed)?;
    let notes = remove_for(&account);
    assert_eq!(
        notes,
        [format!(
            "Setup left the edited AIRK command lines in {}.",
            edited.display()
        )]
    );
    assert!(!created.exists());
    assert_eq!(fs::read(existing)?, b"");
    assert_eq!(fs::read(edited)?, changed.as_bytes());
    Ok(())
}

#[test]
fn zsh_uses_observed_zdotdir_and_no_block_is_added_if_login_path_already_has_the_directory()
-> Result<()> {
    let (_home, account) = home()?;
    let profile_dir = account.home.join("settings");
    fs::create_dir(&profile_dir)?;
    script(
        &account,
        r#"printf 'AIRK\0/usr/bin\0%s/settings\0' "$HOME""#,
    )?;
    let cli = account.home.join("program/airk");
    let Plan::Edit(profile, _) = plan(&account, true, &cli) else {
        panic!("no profile offered")
    };
    assert_eq!(profile.path, profile_dir.join(".zprofile"));
    assert!(!profile.path.exists());
    script(
        &account,
        r#"printf 'AIRK\0/usr/bin:%s/.local/bin\0%s/settings\0' "$HOME" "$HOME""#,
    )?;
    assert!(matches!(plan(&account, true, &cli), Plan::Folder));
    assert!(!profile.path.exists());
    Ok(())
}

#[test]
fn login_probe_has_no_input_and_rejects_extra_output_or_an_unsuccessful_exit() -> Result<()> {
    let (_home, account) = home()?;
    script(
        &account,
        r#"read ignored && exit 55
test ! -t 0 && test ! -t 1 && test ! -t 2 || exit 56
printf 'AIRK\0/usr/bin\0%s\0' "$HOME""#,
    )?;
    assert_eq!(account.observe()?.zdot, account.home);
    script(
        &account,
        r#"echo other; printf 'AIRK\0/usr/bin\0%s\0' "$HOME""#,
    )?;
    assert!(account.observe().is_err());
    script(
        &account,
        r#"echo other >&2; printf 'AIRK\0/usr/bin\0%s\0' "$HOME""#,
    )?;
    assert!(account.observe().is_err());
    script(&account, r#"printf 'AIRK\0/usr/bin\0%s\0' "$HOME"; exit 2"#)?;
    assert!(account.observe().is_err());
    Ok(())
}

#[test]
fn upgrading_an_older_installation_adds_the_block_once_and_later_repair_respects_deletion()
-> Result<()> {
    let (_home, account) = home()?;
    script(&account, READS_ZPROFILE)?;
    let cli = installed(&account, 0o700)?;
    let path = account.home.join(".zprofile");
    fs::write(&path, "# keep this")?;
    let change = || plan(&account, may_add(false, Some("1.10.3")), &cli);
    let before = change();
    let token = before.token();
    assert!(matches!(before, Plan::Edit(..)));
    assert_eq!(fs::read(&path)?, b"# keep this");

    // An editor save between review and apply must not be overwritten or
    // reinterpreted as an approval for a different startup file.
    fs::write(&path, "# the user's edit")?;
    assert_eq!(
        finish(&account, change(), &cli, Some(OsStr::new(&token))),
        left_alone(
            false,
            Shell::Profile,
            Some((&display_path(&path), "it changed during Setup"))
        )
    );
    assert_eq!(fs::read(&path)?, b"# the user's edit");
    // The review offered no edit, so none follows it.
    assert_eq!(
        finish(&account, change(), &cli, Some(OsStr::new(NO_EDIT))),
        left_alone(false, Shell::Profile, None)
    );
    assert_eq!(fs::read(&path)?, b"# the user's edit");

    let accepted = change().token();
    assert_eq!(
        finish(&account, change(), &cli, Some(OsStr::new(&accepted))),
        READY
    );
    assert_eq!(marker_count(&fs::read(&path)?, MARKER), 1);
    // A resumed Setup has the same original version and adds nothing more.
    assert!(matches!(change(), Plan::Ready));
    fs::write(&path, "# the user's edit")?;
    assert!(matches!(
        plan(&account, may_add(false, Some("1.10.4")), &cli),
        Plan::Leave(Shell::Profile, None)
    ));
    assert_eq!(fs::read(&path)?, b"# the user's edit");
    Ok(())
}

#[test]
fn a_direct_continuation_adds_the_link_and_receipt_in_an_ordinary_program_folder() -> Result<()> {
    for mode in [0o755, 0o700] {
        let (_home, account) = home()?;
        script(&account, READS_ZPROFILE)?;
        let cli = installed(&account, mode)?;
        // The wrapper never ran, so neither the link nor its receipt exists.
        assert_eq!(
            finish(&account, plan(&account, true, &cli), &cli, None),
            READY
        );
        assert_eq!(fs::read_link(account.command_link())?, cli);
        let receipt = account.home.join("program").join(LINK_RECEIPT);
        assert_eq!(
            fs::read_to_string(&receipt)?,
            format!(
                "airk-airkctl-link/1\n{}\n{}\n",
                account.command_link().display(),
                cli.display()
            )
        );
        assert_eq!(fs::metadata(&receipt)?.mode() & 0o777, 0o600);
        assert_eq!(
            fs::metadata(account.home.join("program"))?.mode() & 0o777,
            mode
        );
        // An interruption after the receipt finds it again and accepts it.
        fs::remove_file(account.command_link())?;
        ensure_link(&account, &cli)?;
        assert_eq!(fs::read_link(account.command_link())?, cli);
    }
    Ok(())
}

#[test]
fn a_program_folder_or_receipt_open_to_others_still_gets_no_link() -> Result<()> {
    let (_home, account) = home()?;
    script(&account, READS_ZPROFILE)?;
    let cli = installed(&account, 0o775)?;
    assert_eq!(
        finish(&account, plan(&account, true, &cli), &cli, None),
        UNAVAILABLE
    );
    assert!(fs::symlink_metadata(account.command_link()).is_err());
    let program = account.home.join("program");
    let receipt = program.join(LINK_RECEIPT);
    assert!(!receipt.exists());

    fs::set_permissions(&program, fs::Permissions::from_mode(0o755))?;
    let text = format!(
        "airk-airkctl-link/1\n{}\n{}\n",
        account.command_link().display(),
        cli.display()
    );
    fs::write(&receipt, &text)?;
    fs::set_permissions(&receipt, fs::Permissions::from_mode(0o644))?;
    assert!(ensure_link(&account, &cli).is_err());
    fs::set_permissions(&receipt, fs::Permissions::from_mode(0o600))?;
    fs::write(&receipt, "airk-airkctl-link/1\n/another/airk\n/another\n")?;
    assert!(ensure_link(&account, &cli).is_err());
    assert!(fs::symlink_metadata(account.command_link()).is_err());
    assert!(!account.home.join(".zprofile").exists());
    Ok(())
}

#[test]
fn removal_is_silent_about_files_that_never_held_the_lines() -> Result<()> {
    let (_home, mut account) = home()?;
    account.shell = account.home.join("another-shell");
    let owned = account.home.join(".zprofile");
    let read_only = account.home.join(".bash_profile");
    let linked = account.home.join(".profile");
    let elsewhere = account.home.join("dotfiles-profile");
    fs::write(&owned, block(Origin::Created))?;
    fs::write(&read_only, "# mine\n")?;
    fs::set_permissions(&read_only, fs::Permissions::from_mode(0o444))?;
    fs::write(&elsewhere, "# mine too\n")?;
    symlink(&elsewhere, &linked)?;
    symlink(
        account.home.join("missing"),
        account.home.join(".bash_login"),
    )?;
    assert!(remove_for(&account).is_empty());
    assert!(!owned.exists());
    assert_eq!(fs::read(&read_only)?, b"# mine\n");
    assert_eq!(fs::read(&elsewhere)?, b"# mine too\n");
    assert_eq!(fs::read_link(&linked)?, elsewhere);
    Ok(())
}

#[test]
fn removal_names_lines_it_cannot_take_out_once() -> Result<()> {
    let (_home, mut account) = home()?;
    account.shell = account.home.join("another-shell");
    let linked = account.home.join(".bash_profile");
    let elsewhere = account.home.join("dotfiles-profile");
    let lines = [b"# mine\n".as_slice(), &block(Origin::Existing)].concat();
    fs::write(&elsewhere, &lines)?;
    symlink(&elsewhere, &linked)?;
    let read_only = account.home.join(".profile");
    fs::write(&read_only, &lines)?;
    fs::set_permissions(&read_only, fs::Permissions::from_mode(0o400))?;
    let mut notes = remove_for(&account);
    notes.sort();
    assert_eq!(
        notes,
        [
            lines_kept(&display_path(&linked), Some("it is a link to another file")),
            lines_kept(&display_path(&read_only), Some("it cannot be written")),
        ]
    );
    assert_eq!(fs::read(&elsewhere)?, lines);
    assert_eq!(fs::read(&read_only)?, lines);

    // A link to a file that this removal cleans needs no note.
    let (_home, mut account) = home()?;
    account.shell = account.home.join("another-shell");
    let cleaned = account.home.join(".profile");
    fs::write(&cleaned, &lines)?;
    symlink(&cleaned, account.home.join(".bash_profile"))?;
    assert!(remove_for(&account).is_empty());
    assert_eq!(fs::read(&cleaned)?, b"# mine\n");
    Ok(())
}

#[test]
fn a_foreign_link_target_is_reported_before_any_suggestion() -> Result<()> {
    let (_home, mut account) = home()?;
    script(&account, READS_ZPROFILE)?;
    let cli = installed(&account, 0o755)?;
    let foreign = account.command_link();
    executable_file(&foreign, "foreign")?;
    let expect_foreign = |account: &Account, may_add| {
        let found = plan(account, may_add, &cli);
        assert_eq!(found.text(true), FOREIGN);
        assert_eq!(found.token(), NO_EDIT);
        assert_eq!(finish(account, found, &cli, None), FOREIGN);
    };
    expect_foreign(&account, true);
    // An ordinary repair of 1.10.4 adds nothing and suggests nothing either.
    expect_foreign(&account, may_add(false, Some("1.10.4")));
    let zsh = account.shell.clone();
    for shell in ["fish", "another-shell"] {
        account.shell = account.home.join(shell);
        script(&account, READS_ZPROFILE)?;
        expect_foreign(&account, true);
    }
    account.shell = zsh;
    assert!(!account.home.join(".zprofile").exists());
    assert!(!account.home.join("program").join(LINK_RECEIPT).exists());
    let output = Command::new(&foreign).output()?;
    assert_eq!(output.stdout, b"foreign\n");

    // One that appears after the review is caught before the edit.
    fs::remove_file(&foreign)?;
    let reviewed = plan(&account, true, &cli);
    assert!(matches!(reviewed, Plan::Edit(..)));
    executable_file(&foreign, "foreign")?;
    assert_eq!(finish(&account, reviewed, &cli, None), FOREIGN);
    assert!(!account.home.join(".zprofile").exists());
    Ok(())
}

#[test]
fn a_review_offers_guidance_for_a_file_that_setup_will_leave() -> Result<()> {
    let (_home, account) = home()?;
    script(&account, READS_ZPROFILE)?;
    let cli = installed(&account, 0o755)?;
    let path = account.home.join(".zprofile");
    let target = account.home.join("dotfiles-zprofile");
    fs::write(&target, "# mine\n")?;
    symlink(&target, &path)?;
    let found = plan(&account, true, &cli);
    let shown = display_path(&path);
    let file = Some((shown.as_str(), "it is a link to another file"));
    assert_eq!(found.text(true), left_alone(true, Shell::Profile, file));
    assert_eq!(found.token(), NO_EDIT);
    assert_eq!(
        finish(&account, found, &cli, Some(OsStr::new(NO_EDIT))),
        left_alone(false, Shell::Profile, file)
    );
    assert_eq!(fs::read(&target)?, b"# mine\n");
    Ok(())
}

#[test]
fn a_direct_continuation_keeps_a_startup_file_saved_while_it_ran() -> Result<()> {
    let (_home, account) = home()?;
    script(&account, READS_ZPROFILE)?;
    let cli = installed(&account, 0o755)?;
    let path = account.home.join(".zprofile");
    fs::write(&path, "# mine\n")?;
    let before = observe_for(&account).context("no startup file")?;
    fs::write(&path, "# saved meanwhile\n")?;
    let text = finish(
        &account,
        plan(&account, true, &cli),
        &cli,
        Some(OsStr::new(&before)),
    );
    assert!(text.contains("it changed during Setup"), "{text}");
    assert_eq!(fs::read(&path)?, b"# saved meanwhile\n");
    let before = observe_for(&account).context("no startup file")?;
    let next = plan(&account, true, &cli);
    assert_eq!(
        finish(&account, next, &cli, Some(OsStr::new(&before))),
        READY
    );
    Ok(())
}

/// Run `airk` and print a setting in a new login shell of the private home.
fn new_terminal(account: &Account) -> Result<String> {
    let mut command = Command::new(&account.shell);
    command
        .args(["-l", "-c", r#"airk; printf '[%s]\n' "$KEPT""#])
        .env_clear()
        .env("HOME", &account.home)
        .env("PATH", "/usr/bin:/bin:/usr/sbin:/sbin")
        .current_dir(&account.home)
        .stdin(Stdio::null());
    if let Some(zdot) = &account.zdot {
        command.env("ZDOTDIR", zdot);
    }
    let output = command.output()?;
    ensure!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    Ok(String::from_utf8(output.stdout)?)
}

#[test]
fn real_login_shells_find_the_command_and_keep_each_earlier_setting() -> Result<()> {
    for (shell, zdot, name) in [
        ("/bin/zsh", None, ".zprofile"),
        ("/bin/zsh", Some("settings"), "settings/.zprofile"),
        ("/bin/bash", None, ".profile"),
        ("/bin/bash", None, ".bash_profile"),
    ] {
        for original in [
            None,
            Some("export KEPT=value\n"),
            Some("export KEPT=value"),
            Some("# mine\r\nexport KEPT=value\r\n"),
            Some("# mine\r\nexport KEPT=value"),
        ] {
            let (_home, mut account) = home()?;
            account.shell = PathBuf::from(shell);
            if let Some(folder) = zdot {
                let folder = account.home.join(folder);
                fs::create_dir(&folder)?;
                account.zdot = Some(folder.into_os_string());
            }
            let path = account.home.join(name);
            match original {
                Some(text) => fs::write(&path, text)?,
                // With no file at all, bash gets a new .profile.
                None if name == ".bash_profile" => continue,
                None => {}
            }
            let case = format!("{shell} {name} {original:?}");
            let kept = match original {
                None => "[]",
                // The shell reads this carriage return as part of the value.
                // That was so before Setup, which must not change it.
                Some(text) if text.ends_with("\r\n") => "[value\r]",
                Some(_) => "[value]",
            };
            let cli = installed(&account, 0o755)?;
            let reviewed = plan(&account, true, &cli);
            assert!(matches!(reviewed, Plan::Edit(..)), "{case}");
            assert_eq!(finish(&account, reviewed, &cli, None), READY, "{case}");
            assert_eq!(
                new_terminal(&account)?,
                format!("installed\n{kept}\n"),
                "{case}"
            );
            assert!(matches!(plan(&account, true, &cli), Plan::Ready), "{case}");
            assert!(remove_for(&account).is_empty(), "{case}");
            assert_eq!(
                fs::read(&path).ok().as_deref(),
                original.map(str::as_bytes),
                "{case}"
            );
        }
    }
    Ok(())
}

#[test]
fn a_hung_probe_terminates_its_process_group() -> Result<()> {
    let (_home, mut account) = home()?;
    account.probe_limit = PROBE_LIMIT;
    script(
        &account,
        r#"/bin/sleep 30 &
printf '%s\n' "$!" > "$HOME/child-pid"
wait"#,
    )?;
    let print_deadline = Instant::now() + Duration::from_secs(5);
    assert!(account.observe().is_err());
    let pid: libc::pid_t = fs::read_to_string(account.home.join("child-pid"))?
        .trim()
        .parse()?;
    assert!(pid > 1);
    // Signal zero observes existence without sending a signal. The test
    // owns only the PID printed by its isolated login shell.
    while unsafe { libc::kill(pid, 0) } == 0 {
        ensure!(
            Instant::now() < print_deadline,
            "login probe child survived"
        );
        std::thread::sleep(Duration::from_millis(5));
    }
    Ok(())
}
