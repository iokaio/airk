// SPDX-License-Identifier: Apache-2.0
//! Every case says which text the user finds afterwards, and which files are
//! left beside it.
use super::*;
use crate::agent_clients::{
    io::{edit_file, preflight_edit, read_config, with_before_publish},
    tests::support,
};
use std::{
    cell::{Cell, RefCell},
    collections::VecDeque,
    fs,
};

type Swap = Box<dyn FnOnce(&Path, &Path, &Path) -> Option<io::Result<()>>>;

thread_local! {
    static SWAPS: RefCell<VecDeque<Swap>> = const { RefCell::new(VecDeque::new()) };
    static FLUSHES: RefCell<VecDeque<io::Result<()>>> = const { RefCell::new(VecDeque::new()) };
    static WRITTEN: Cell<Option<usize>> = const { Cell::new(None) };
}

/// Runs before each change of the settings' name, with the live file, the one
/// that takes its place and the one for the displaced file. An answer replaces
/// the change.
pub(super) fn before_swap(place: &Place, from: &OsStr, out: &OsStr) -> Option<io::Result<()>> {
    let run = SWAPS.with(|swaps| swaps.borrow_mut().pop_front())?;
    let at = |name: &OsStr| place.folder_path.join(name);
    run(&place.path, &at(from), &at(out))
}

fn at_swap(run: impl FnOnce(&Path, &Path, &Path) -> Option<io::Result<()>> + 'static) {
    SWAPS.with(|swaps| swaps.borrow_mut().push_back(Box::new(run)));
}

/// The answers of the next flushes of the folder, then the native one again.
pub(super) fn flush_outcome() -> Option<io::Result<()>> {
    FLUSHES.with(|flushes| flushes.borrow_mut().pop_front())
}

/// The flush before the change works, and the one after it does not.
fn fail_the_second_flush() {
    let failed = Err(io::Error::other("fixture flush"));
    FLUSHES.with(|flushes| flushes.replace(VecDeque::from([Ok(()), failed])));
}

/// The next write of AIRK's file stops after so many bytes.
pub(super) fn interrupted_after() -> Option<usize> {
    WRITTEN.take()
}

const BEFORE: &str = "{\"mcpServers\": {}, \"mine\": \"before\"}\r\n";
const AFTER: &str = "{\"mcpServers\": {\"airk\": {}}, \"mine\": \"before\"}\r\n";
const THEIRS: &str = "{\"mcpServers\": {}, \"mine\": \"saved by someone else\"}\r\n";
const LATEST: &str = "{\"mcpServers\": {}, \"mine\": \"saved once more\"}\r\n";

const NEW: &str = "settings.json.airk-new";
const OLD: &str = "settings.json.airk-old";
/// The displaced version of the first exchange has this name.
const DISPLACED: &str = if cfg!(windows) { OLD } else { NEW };

struct Folder {
    folder: tempfile::TempDir,
    file: PathBuf,
}

type Outcome = std::result::Result<bool, EditFailure>;

impl Folder {
    fn new() -> Self {
        let folder = Self::empty();
        fs::write(&folder.file, BEFORE).unwrap();
        folder
    }

    fn empty() -> Self {
        let folder = support::folder();
        let file = folder.path().join("settings.json");
        Self { folder, file }
    }

    fn at(&self, name: &str) -> PathBuf {
        self.folder.path().join(name)
    }

    fn edit(&self) -> Outcome {
        edit_file(&self.file, None, false, |text| {
            assert_eq!(text, Some(BEFORE));
            Ok(AFTER.into())
        })
    }

    fn create(&self) -> Outcome {
        edit_file(&self.file, None, true, |text| {
            assert_eq!(text, None);
            Ok(AFTER.into())
        })
    }

    fn names(&self) -> Vec<String> {
        let mut names: Vec<_> = fs::read_dir(self.folder.path())
            .unwrap()
            .map(|entry| entry.unwrap().file_name().into_string().unwrap())
            .collect();
        names.sort();
        names
    }

    /// Exactly these files, with these texts.
    #[track_caller]
    fn holds(&self, files: &[(&str, &str)]) {
        let mut names: Vec<_> = files.iter().map(|(name, _)| *name).collect();
        names.sort_unstable();
        assert_eq!(self.names(), names);
        for (name, text) in files {
            assert_eq!(fs::read_to_string(self.at(name)).unwrap(), *text, "{name}");
        }
    }

    /// The user finds `text` and no file of AIRK.
    #[track_caller]
    fn holds_only(&self, text: &str) {
        self.holds(&[("settings.json", text)]);
    }

    /// The change is uncertain, all these files are there, and the message
    /// names each. No later change touches them.
    #[track_caller]
    fn keeps(&self, outcome: Outcome, files: &[(&str, &str)]) {
        let failure = outcome.unwrap_err();
        assert_eq!(failure.kind, EditFailureKind::OutcomeUnknown, "{failure}");
        self.holds(files);
        let message = failure.to_string();
        for (name, _) in files {
            let named = shown(&self.at(name).canonicalize().unwrap());
            assert!(message.contains(&named), "{name}: {message}");
        }
        assert_eq!(
            message.contains("settings.json is missing"),
            !files.iter().any(|(name, _)| *name == "settings.json"),
            "{message}"
        );
        if files.len() > 1 {
            let refused = edit_file(&self.file, None, true, |_| panic!("no edit is prepared"));
            assert_eq!(refused.unwrap_err().kind, EditFailureKind::Unfinished);
            self.holds(files);
        }
    }
}

#[track_caller]
fn fails(outcome: Outcome, kind: EditFailureKind) -> String {
    let failure = outcome.unwrap_err();
    assert_eq!(failure.kind, kind, "{failure}");
    failure.to_string()
}

/// A save as editors make it: a new file takes the name.
fn save_by_rename(file: &Path, text: &str) {
    let fresh = file.with_extension("editor");
    fs::write(&fresh, text).unwrap();
    fs::rename(fresh, file).unwrap();
}

fn os_error(windows: i32, unix: i32) -> io::Error {
    io::Error::from_raw_os_error(if cfg!(windows) { windows } else { unix })
}

const SHARING_VIOLATION: i32 = 32;
const UNABLE_TO_MOVE_REPLACEMENT: i32 = 1176;
const UNABLE_TO_MOVE_REPLACEMENT_2: i32 = 1177;
const INPUT_OUTPUT: i32 = 5;
#[cfg(unix)]
const BUSY: i32 = libc::EBUSY;
#[cfg(windows)]
const BUSY: i32 = 0;

fn halfway() -> Option<io::Result<()>> {
    Some(Err(os_error(UNABLE_TO_MOVE_REPLACEMENT_2, INPUT_OUTPUT)))
}

fn identity_of(file: &Path) -> ObjectIdentity {
    airk_process::directory::identity(&File::open(file).unwrap()).unwrap()
}

#[test]
fn an_edit_replaces_the_text_and_leaves_no_other_file() {
    let folder = Folder::new();
    assert!(folder.edit().unwrap());
    folder.holds_only(AFTER);
    // The same text again changes nothing, not even the file's identity.
    let before = identity_of(&folder.file);
    assert!(!edit_file(&folder.file, None, false, |text| Ok(text.unwrap().into())).unwrap());
    assert_eq!(identity_of(&folder.file), before);
}

#[test]
fn a_new_file_never_replaces_one_that_appeared_meanwhile() {
    let folder = Folder::empty();
    let outcome = with_before_publish(|path| fs::write(path, THEIRS).unwrap(), || folder.create());
    fails(outcome, EditFailureKind::Changed);
    folder.holds_only(THEIRS);

    let folder = Folder::empty();
    at_swap(|target, _, _| {
        fs::write(target, THEIRS).unwrap();
        None
    });
    fails(folder.create(), EditFailureKind::Changed);
    folder.holds_only(THEIRS);

    let folder = Folder::empty();
    assert!(folder.create().unwrap());
    folder.holds_only(AFTER);
}

#[test]
fn a_save_before_the_swap_is_kept() {
    for save in [
        (|path: &Path| fs::write(path, THEIRS).unwrap()) as fn(&Path),
        |path| save_by_rename(path, THEIRS),
    ] {
        let folder = Folder::new();
        at_swap(|_, _, _| None);
        fails(
            with_before_publish(save, || folder.edit()),
            EditFailureKind::Changed,
        );
        folder.holds_only(THEIRS);
        let unused = SWAPS.with(|swaps| std::mem::take(&mut *swaps.borrow_mut()));
        assert_eq!(
            unused.len(),
            1,
            "AIRK exchanged a file that it knew was changed"
        );
    }
}

#[test]
fn a_save_at_the_moment_of_the_swap_is_put_back() {
    for save in [
        (|path: &Path| fs::write(path, THEIRS).unwrap()) as fn(&Path),
        |path| save_by_rename(path, THEIRS),
    ] {
        let folder = Folder::new();
        at_swap(move |target, _, _| {
            save(target);
            None
        });
        fails(folder.edit(), EditFailureKind::Changed);
        folder.holds_only(THEIRS);
    }
}

#[test]
fn two_saves_during_one_change_are_both_kept() {
    let folder = Folder::new();
    for text in [THEIRS, LATEST] {
        at_swap(move |target, _, _| {
            fs::write(target, text).unwrap();
            None
        });
    }
    folder.keeps(folder.edit(), &[("settings.json", THEIRS), (NEW, LATEST)]);
}

#[test]
fn a_failed_way_back_keeps_the_other_program_s_version() {
    let folder = Folder::new();
    at_swap(|target, _, _| {
        fs::write(target, THEIRS).unwrap();
        None
    });
    at_swap(|_, _, _| Some(Err(io::Error::other("fixture"))));
    folder.keeps(
        folder.edit(),
        &[("settings.json", AFTER), (DISPLACED, THEIRS)],
    );
}

#[test]
fn a_file_that_the_user_deletes_does_not_come_back() {
    let folder = Folder::new();
    let outcome = with_before_publish(|path| fs::remove_file(path).unwrap(), || folder.edit());
    fails(outcome, EditFailureKind::Changed);
    folder.holds(&[]);

    let folder = Folder::new();
    at_swap(|target, _, _| {
        fs::remove_file(target).unwrap();
        None
    });
    fails(folder.edit(), EditFailureKind::Changed);
    folder.holds(&[]);
}

/// Windows documents two partial results of its exchange.
#[test]
fn a_swap_that_stops_halfway_gives_the_settings_their_name_back() {
    // 1176: both files keep their names.
    let folder = Folder::new();
    let before = identity_of(&folder.file);
    at_swap(|_, _, _| Some(Err(os_error(UNABLE_TO_MOVE_REPLACEMENT, INPUT_OUTPUT))));
    fails(folder.edit(), EditFailureKind::Refused);
    folder.holds_only(BEFORE);
    assert_eq!(identity_of(&folder.file), before);

    // 1177: the settings have the name of the displaced file.
    let folder = Folder::new();
    let before = identity_of(&folder.file);
    let old = folder.at(OLD);
    at_swap(move |target, _, _| {
        fs::rename(target, old).unwrap();
        halfway()
    });
    fails(folder.edit(), EditFailureKind::Refused);
    folder.holds_only(BEFORE);
    assert_eq!(identity_of(&folder.file), before);

    // 1177 on the way back.
    let folder = Folder::new();
    at_swap(|target, _, _| {
        fs::write(target, THEIRS).unwrap();
        None
    });
    let free = folder.at(if cfg!(windows) { NEW } else { OLD });
    at_swap(move |target, _, _| {
        fs::rename(target, free).unwrap();
        halfway()
    });
    // Elsewhere AIRK's text has the second name, which AIRK never gives it.
    if cfg!(windows) {
        fails(folder.edit(), EditFailureKind::Changed);
        folder.holds_only(THEIRS);
    } else {
        folder.keeps(folder.edit(), &[("settings.json", THEIRS), (OLD, AFTER)]);
    }
}

/// The exchange stops halfway, and another program saves in the same moment.
/// AIRK cannot know which version the user wants.
#[test]
fn a_save_during_a_swap_that_stops_halfway_loses_nothing() {
    // The save comes first, so the version without a name is not the one that
    // AIRK read.
    let folder = Folder::new();
    let old = folder.at(OLD);
    at_swap(move |target, _, _| {
        fs::write(target, THEIRS).unwrap();
        fs::rename(target, old).unwrap();
        halfway()
    });
    folder.keeps(folder.edit(), &[(NEW, AFTER), (OLD, THEIRS)]);

    // The save takes the free name.
    let folder = Folder::new();
    let old = folder.at(OLD);
    at_swap(move |target, _, _| {
        fs::rename(target, old).unwrap();
        fs::write(target, THEIRS).unwrap();
        halfway()
    });
    folder.keeps(
        folder.edit(),
        &[("settings.json", THEIRS), (NEW, AFTER), (OLD, BEFORE)],
    );

    // On the way back: one save displaced AIRK's text before the exchange.
    let folder = Folder::new();
    at_swap(|target, _, _| {
        fs::write(target, THEIRS).unwrap();
        None
    });
    let second = if cfg!(windows) { NEW } else { OLD };
    let free = folder.at(second);
    at_swap(move |target, _, _| {
        save_by_rename(target, LATEST);
        fs::rename(target, free).unwrap();
        halfway()
    });
    folder.keeps(
        folder.edit(),
        &[("settings.json", THEIRS), (second, LATEST)],
    );

    // On the way back: the save takes the free name.
    let folder = Folder::new();
    at_swap(|target, _, _| {
        fs::write(target, THEIRS).unwrap();
        None
    });
    let free = folder.at(second);
    at_swap(move |target, _, _| {
        fs::rename(target, free).unwrap();
        fs::write(target, LATEST).unwrap();
        halfway()
    });
    folder.keeps(
        folder.edit(),
        &[
            ("settings.json", LATEST),
            (second, AFTER),
            (DISPLACED, THEIRS),
        ],
    );
}

/// The exchange as the system makes it, for a case that goes on after it.
fn exchange(target: &Path, from: &Path, out: &Path) {
    let aside = target.with_extension("aside");
    fs::rename(target, &aside).unwrap();
    fs::rename(from, target).unwrap();
    fs::rename(aside, out).unwrap();
}

/// Only the file that AIRK made proves the change. Another one with the same
/// bytes does not, and neither does one that was saved after the swap.
#[test]
fn another_file_in_the_place_of_airk_s_own_keeps_the_original() {
    for text in [AFTER, THEIRS] {
        // Before the exchange: nothing happens to the settings.
        let folder = Folder::new();
        let new = folder.at(NEW);
        let outcome = with_before_publish(move |_| save_by_rename(&new, text), || folder.edit());
        let message = fails(outcome, EditFailureKind::Refused);
        folder.holds(&[("settings.json", BEFORE), (NEW, text)]);
        assert!(message.contains(NEW), "{message}");

        // At the exchange.
        let folder = Folder::new();
        at_swap(move |_, from, _| {
            save_by_rename(from, text);
            None
        });
        folder.keeps(
            folder.edit(),
            &[("settings.json", text), (DISPLACED, BEFORE)],
        );

        // After it.
        let folder = Folder::new();
        at_swap(move |target, from, out| {
            exchange(target, from, out);
            save_by_rename(target, text);
            Some(Ok(()))
        });
        folder.keeps(
            folder.edit(),
            &[("settings.json", text), (DISPLACED, BEFORE)],
        );

        // A new settings file, before and at its publication.
        let folder = Folder::empty();
        let new = folder.at(NEW);
        let outcome = with_before_publish(move |_| save_by_rename(&new, text), || folder.create());
        fails(outcome, EditFailureKind::Refused);
        folder.holds(&[(NEW, text)]);

        let folder = Folder::empty();
        at_swap(move |_, from, _| {
            save_by_rename(from, text);
            None
        });
        folder.keeps(folder.create(), &[("settings.json", text)]);
    }
}

/// The settings disappear right after the exchange.
#[test]
fn a_missing_file_after_the_swap_keeps_the_original() {
    let folder = Folder::new();
    at_swap(|target, from, out| {
        exchange(target, from, out);
        fs::remove_file(target).unwrap();
        Some(Ok(()))
    });
    folder.keeps(folder.edit(), &[(DISPLACED, BEFORE)]);
}

/// A second name appears after AIRK looked. The exchange would separate the
/// two names.
#[test]
fn a_late_second_name_is_never_separated_silently() {
    let folder = Folder::new();
    let second = folder.at("second.json");
    let outcome = with_before_publish(
        move |path| fs::hard_link(path, second).unwrap(),
        || folder.edit(),
    );
    fails(outcome, EditFailureKind::Refused);
    folder.holds(&[("settings.json", BEFORE), ("second.json", BEFORE)]);
    assert_eq!(
        identity_of(&folder.file),
        identity_of(&folder.at("second.json"))
    );

    let folder = Folder::new();
    let second = folder.at("second.json");
    at_swap(move |target, _, _| {
        fs::hard_link(target, second).unwrap();
        None
    });
    let message = fails(folder.edit(), EditFailureKind::OutcomeUnknown);
    folder.holds(&[
        ("settings.json", AFTER),
        (DISPLACED, BEFORE),
        ("second.json", BEFORE),
    ]);
    assert!(message.contains(DISPLACED), "{message}");
}

#[test]
fn an_interrupted_write_of_the_new_text_leaves_nothing() {
    for folder in [Folder::new(), Folder::empty()] {
        let existed = folder.file.exists();
        WRITTEN.set(Some(9));
        let outcome = if existed {
            folder.edit()
        } else {
            folder.create()
        };
        fails(outcome, EditFailureKind::Refused);
        if existed {
            folder.holds_only(BEFORE);
        } else {
            folder.holds(&[]);
        }
    }
}

#[test]
fn a_failed_flush_of_the_folder_keeps_the_original() {
    let failed = || Err(io::Error::other("fixture flush"));
    // Before the change, it is refused.
    for folder in [Folder::new(), Folder::empty()] {
        let existed = folder.file.exists();
        FLUSHES.with(|flushes| flushes.replace(VecDeque::from([failed()])));
        let outcome = if existed {
            folder.edit()
        } else {
            folder.create()
        };
        fails(outcome, EditFailureKind::Refused);
        let left: &[_] = if existed {
            &[("settings.json", BEFORE)]
        } else {
            &[]
        };
        folder.holds(left);
    }
    // After the change.
    let folder = Folder::new();
    fail_the_second_flush();
    folder.keeps(
        folder.edit(),
        &[("settings.json", AFTER), (DISPLACED, BEFORE)],
    );
    let folder = Folder::empty();
    fail_the_second_flush();
    folder.keeps(folder.create(), &[("settings.json", AFTER)]);
    // After the way back.
    let folder = Folder::new();
    at_swap(|target, _, _| {
        fs::write(target, THEIRS).unwrap();
        None
    });
    fail_the_second_flush();
    folder.keeps(folder.edit(), &[("settings.json", THEIRS), (NEW, AFTER)]);
}

#[test]
fn a_file_in_use_is_tried_again_for_a_short_time() {
    let folder = Folder::new();
    for _ in 0..3 {
        at_swap(|_, _, _| Some(Err(os_error(SHARING_VIOLATION, BUSY))));
    }
    assert!(folder.edit().unwrap());
    folder.holds_only(AFTER);
}

/// Another program holds the file open and lets no one replace it.
#[cfg(windows)]
#[test]
fn a_file_that_stays_in_use_is_left_alone() {
    use std::os::windows::fs::OpenOptionsExt;
    use windows_sys::Win32::Storage::FileSystem::{FILE_SHARE_READ, FILE_SHARE_WRITE};
    let folder = Folder::new();
    let held = fs::OpenOptions::new()
        .read(true)
        .share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE)
        .open(&folder.file)
        .unwrap();
    fails(folder.edit(), EditFailureKind::Refused);
    drop(held);
    folder.holds_only(BEFORE);
}

#[test]
fn files_that_cannot_be_exchanged_safely_are_refused_before_the_edit() {
    let refuse = |file: &Path| {
        assert!(preflight_edit(file).is_err());
        let failure = edit_file(file, None, false, |_| panic!("no edit is prepared")).unwrap_err();
        assert_eq!(failure.kind, EditFailureKind::Refused, "{failure}");
    };
    // Read-only.
    let folder = Folder::new();
    let mut permissions = fs::metadata(&folder.file).unwrap().permissions();
    let writable = permissions.clone();
    permissions.set_readonly(true);
    fs::set_permissions(&folder.file, permissions).unwrap();
    refuse(&folder.file);
    fs::set_permissions(&folder.file, writable).unwrap();
    folder.holds_only(BEFORE);
    // A second name.
    let folder = Folder::new();
    let second = folder.folder.path().join("second.json");
    fs::hard_link(&folder.file, &second).unwrap();
    refuse(&folder.file);
    assert_eq!(fs::read_to_string(&folder.file).unwrap(), BEFORE);
    assert_eq!(fs::read_to_string(second).unwrap(), BEFORE);
    // Not text, or too large.
    for bytes in [vec![b'{', 0xff, b'}'], vec![b' '; MAX_BYTES + 1]] {
        let folder = Folder::new();
        fs::write(&folder.file, &bytes).unwrap();
        let failure = edit_file(&folder.file, None, false, |_| panic!()).unwrap_err();
        assert_eq!(failure.kind, EditFailureKind::Refused);
        assert_eq!(fs::read(&folder.file).unwrap(), bytes);
        assert_eq!(folder.names(), ["settings.json"]);
    }
    #[cfg(windows)]
    {
        let folder = Folder::new();
        let mut stream = folder.file.clone().into_os_string();
        stream.push(":mark");
        fs::write(&stream, "of the user").unwrap();
        refuse(&folder.file);
        assert_eq!(fs::read_to_string(stream).unwrap(), "of the user");
    }
}

/// The path leads to another file, in its last part or before it.
#[test]
fn a_link_is_never_followed() {
    let folder = Folder::new();
    let real = folder.folder.path().join("real");
    fs::create_dir(&real).unwrap();
    fs::write(real.join("settings.json"), BEFORE).unwrap();
    let link = folder.folder.path().join("link");
    support::link(&real, &link);
    #[cfg(unix)]
    {
        let file = folder.folder.path().join("file-link.json");
        std::os::unix::fs::symlink(real.join("settings.json"), &file).unwrap();
        assert!(edit_file(&file, None, false, |_| Ok(AFTER.into())).is_err());
    }
    let through = link.join("settings.json");
    let failure = preflight_edit(&through).unwrap_err();
    assert_eq!(failure.kind, EditFailureKind::Refused);
    let reason = "AIRK does not follow linked configuration folders";
    assert!(failure.message.contains(reason), "{failure:?}");
    let read_error = read_config(&through).unwrap_err();
    assert!(read_error.contains(reason), "{read_error}");
    let write_error =
        edit_file(&through, None, false, |_| panic!("linked folder opened")).unwrap_err();
    assert!(write_error.message.contains(reason), "{write_error:?}");
    assert_eq!(
        fs::read_to_string(real.join("settings.json")).unwrap(),
        BEFORE
    );
    assert_eq!(fs::read_dir(&real).unwrap().count(), 1);
}

/// AIRK does not judge a file of another change. It can be running, or it can
/// hold the only copy of the settings.
#[test]
fn a_file_of_another_change_stops_every_change() {
    for (left, settings) in [
        (&[(NEW, AFTER)][..], Some(BEFORE)),
        (&[(OLD, BEFORE)], Some(AFTER)),
        (&[(NEW, AFTER), (OLD, BEFORE)], None),
        (&[(OLD, "")], None),
    ] {
        let folder = Folder::empty();
        let mut files = left.to_vec();
        files.extend(settings.map(|text| ("settings.json", text)));
        for (name, text) in &files {
            fs::write(folder.at(name), text).unwrap();
        }
        let edit = edit_file(&folder.file, None, true, |_| panic!("no edit is prepared"));
        let review = preflight_edit(&folder.file).map(|()| false);
        for outcome in [edit, review] {
            let message = fails(outcome, EditFailureKind::Unfinished);
            for (name, _) in left {
                assert!(message.contains(name), "{message}");
            }
            assert_eq!(message.contains("is missing"), settings.is_none());
            folder.holds(&files);
        }
    }
    // Names that are not exactly AIRK's belong to someone else.
    let folder = Folder::new();
    let theirs = "settings.json.airk-new.txt";
    fs::write(folder.at(theirs), LATEST).unwrap();
    assert!(folder.edit().unwrap());
    folder.holds(&[("settings.json", AFTER), (theirs, LATEST)]);
}

/// Two changes at the same time: the second one stops at the name of the first.
#[test]
fn a_second_change_never_uses_the_file_of_the_first() {
    let folder = Folder::new();
    let file = folder.file.clone();
    let outcome = with_before_publish(
        move |_| {
            let second = edit_file(&file, None, false, |_| panic!("no edit is prepared"));
            fails(second, EditFailureKind::Unfinished);
        },
        || folder.edit(),
    );
    assert!(outcome.unwrap());
    folder.holds_only(AFTER);
}

/// A new project folder is made inside the held project, and nowhere else.
#[test]
fn a_linked_project_folder_never_gets_a_folder_or_a_file() {
    let (folder, elsewhere) = (support::folder(), support::folder());
    let root = folder.path().join("project");
    fs::create_dir(&root).unwrap();
    support::link(elsewhere.path(), &root.join(".vscode"));
    let file = root.join(".vscode").join("deeper").join("mcp.json");
    let outcome = edit_file(&file, Some(&root), true, |_| panic!("no edit is prepared"));
    fails(outcome, EditFailureKind::Refused);
    assert_eq!(fs::read_dir(elsewhere.path()).unwrap().count(), 0);
    let file = root.join(".codex").join("deeper").join("config.toml");
    assert!(edit_file(&file, Some(&root), true, |_| Ok(AFTER.into())).unwrap());
    assert_eq!(fs::read_to_string(file).unwrap(), AFTER);
    // Outside the project no folder is made.
    let file = folder.path().join("other").join("mcp.json");
    for project in [Some(root.as_path()), None] {
        let outcome = edit_file(&file, project, true, |_| panic!("no edit is prepared"));
        fails(outcome, EditFailureKind::Refused);
    }
    assert!(!folder.path().join("other").exists());
}

#[cfg(unix)]
#[test]
fn the_new_file_has_the_access_of_the_old_one() {
    use std::os::unix::fs::{MetadataExt, PermissionsExt};
    for mode in [0o600, 0o640, 0o664] {
        let folder = Folder::new();
        fs::set_permissions(&folder.file, fs::Permissions::from_mode(mode)).unwrap();
        let group = fs::metadata(&folder.file).unwrap().gid();
        with_before_publish(
            move |path| {
                let staged = fs::read_dir(path.parent().unwrap())
                    .unwrap()
                    .map(|entry| entry.unwrap().path())
                    .find(|other| other != path)
                    .unwrap();
                let staged = fs::metadata(staged).unwrap().mode() & 0o777;
                assert_eq!(staged & !mode, 0, "{staged:o}");
            },
            || folder.edit(),
        )
        .unwrap();
        folder.holds_only(AFTER);
        let metadata = fs::metadata(&folder.file).unwrap();
        assert_eq!((metadata.mode() & 0o7777, metadata.gid()), (mode, group));
    }
    // A change of the mode at the moment of the swap stands too.
    let folder = Folder::new();
    at_swap(|target, _, _| {
        fs::set_permissions(target, fs::Permissions::from_mode(0o600)).unwrap();
        None
    });
    fs::set_permissions(&folder.file, fs::Permissions::from_mode(0o644)).unwrap();
    assert_eq!(folder.edit().unwrap_err().kind, EditFailureKind::Changed);
    folder.holds_only(BEFORE);
    assert_eq!(fs::metadata(&folder.file).unwrap().mode() & 0o777, 0o600);
}

/// The folder gives every new file an entry for another account. It is asleep
/// while the file is private, and would wake up with the mode of the original.
#[cfg(target_os = "linux")]
#[test]
fn a_default_access_list_of_the_folder_lets_no_one_else_in() {
    use std::os::unix::{ffi::OsStrExt, fs::PermissionsExt};
    let folder = Folder::new();
    fs::set_permissions(&folder.file, fs::Permissions::from_mode(0o640)).unwrap();
    // POSIX ACL, version 2: owner rwx, account 12345 rw, group r, mask rw.
    let mut list = 2_u32.to_le_bytes().to_vec();
    for (tag, rights, id) in [
        (0x01_u16, 7_u16, u32::MAX),
        (0x02, 6, 12345),
        (0x04, 4, u32::MAX),
        (0x10, 6, u32::MAX),
        (0x20, 0, u32::MAX),
    ] {
        list.extend(tag.to_le_bytes());
        list.extend(rights.to_le_bytes());
        list.extend(id.to_le_bytes());
    }
    let path = std::ffi::CString::new(folder.folder.path().as_os_str().as_bytes()).unwrap();
    // SAFETY: a terminated path and name, and a live value of its length.
    let set = unsafe {
        libc::setxattr(
            path.as_ptr(),
            c"system.posix_acl_default".as_ptr(),
            list.as_ptr().cast(),
            list.len(),
            0,
        )
    };
    assert_eq!(set, 0, "{}", io::Error::last_os_error());
    let message = fails(folder.edit(), EditFailureKind::Refused);
    assert!(message.contains("permissions"), "{message}");
    folder.holds_only(BEFORE);
}

/// Opening a FIFO without a writer waits for one.
#[cfg(unix)]
#[test]
fn a_fifo_is_refused_at_once() {
    use std::os::unix::ffi::OsStrExt;
    let folder = Folder::empty();
    let path = std::ffi::CString::new(folder.file.as_os_str().as_bytes()).unwrap();
    // SAFETY: a terminated path; the mode is a plain number.
    assert_eq!(unsafe { libc::mkfifo(path.as_ptr(), 0o600) }, 0);
    assert!(read_config(&folder.file).is_err());
    fails(folder.create(), EditFailureKind::Refused);
    assert_eq!(folder.names(), ["settings.json"]);
}

/// Someone changes the permissions right after the swap. The earlier text goes
/// back. Windows keeps the new permissions, and Unix those of the file itself.
#[test]
fn a_change_of_the_permissions_after_the_swap_undoes_the_change() {
    let access = |file: &Path| native::Access::of(&File::open(file).unwrap()).unwrap();
    let folder = Folder::new();
    let before = access(&folder.file);
    let changed = std::rc::Rc::new(RefCell::new(None));
    let seen = changed.clone();
    at_swap(move |target, from, out| {
        let aside = target.with_extension("aside");
        fs::rename(target, &aside).unwrap();
        fs::rename(from, target).unwrap();
        // The place of the displaced file differs between the systems.
        fs::rename(&aside, if cfg!(windows) { out } else { from }).unwrap();
        #[cfg(windows)]
        support::set_access(target, "(A;;FR;;;BG)");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(target, fs::Permissions::from_mode(0o666)).unwrap();
        }
        *seen.borrow_mut() = Some(access(target));
        Some(Ok(()))
    });
    let failure = folder.edit().unwrap_err();
    assert_eq!(failure.kind, EditFailureKind::Refused, "{failure}");
    assert!(failure.to_string().contains("permissions"), "{failure}");
    folder.holds_only(BEFORE);
    let changed = changed.take().unwrap();
    assert_ne!(changed, before);
    let expected = if cfg!(windows) { changed } else { before };
    assert_eq!(access(&folder.file), expected);
}

/// A folder that a team shares: everyone who signed in may change what is in
/// it. The file has this from the folder, or a grant of its own.
#[cfg(windows)]
#[test]
fn a_shared_folder_keeps_every_grant() {
    use support::{access, set_access, share};
    const GUESTS: &str = "(A;;0x1301bf;;;AU)(A;;FR;;;BG)";
    for own_grant in [false, true] {
        let folder = support::folder();
        share(folder.path());
        let file = folder.path().join("settings.json");
        fs::write(&file, BEFORE).unwrap();
        if own_grant {
            // Guests may read this one file.
            set_access(&file, GUESTS);
        }
        let folder = Folder { folder, file };
        let before = access(&folder.file);
        assert!(before.contains(";;;AU)"), "{before}");
        assert_eq!(before.contains(";;;BG)"), own_grant);
        with_before_publish(
            |path| {
                let staged = fs::read_dir(path.parent().unwrap())
                    .unwrap()
                    .map(|entry| entry.unwrap().path())
                    .find(|other| other.file_name() != path.file_name())
                    .unwrap();
                // Until the swap, no one else can read or change the new text.
                let staged = access(&staged);
                assert!(
                    !staged.contains(";;;AU)") && !staged.contains(";;;BU)"),
                    "{staged}"
                );
            },
            || folder.edit(),
        )
        .unwrap();
        folder.holds_only(AFTER);
        assert_eq!(access(&folder.file), before);
    }
    // A change of the access at the moment of the swap stands too.
    let folder = Folder::new();
    at_swap(|target, _, _| {
        set_access(target, GUESTS);
        None
    });
    let failure = folder.edit().unwrap_err();
    assert_eq!(failure.kind, EditFailureKind::Changed, "{failure}");
    folder.holds_only(BEFORE);
    assert!(access(&folder.file).contains(";;;BG)"));
}
