// SPDX-License-Identifier: Apache-2.0
use super::*;
use anyhow::{Context, Result, ensure};
use notify::ErrorKind;
use std::sync::mpsc::RecvTimeoutError;

type Events = Receiver<notify::Result<Event>>;

/// A record written field by field, as the Windows documentation lays it out.
fn raw_units(next: u32, action: u32, name_bytes: u32, name: &[u16]) -> Vec<u8> {
    let mut bytes = Vec::new();
    for field in [next, action, name_bytes] {
        bytes.extend(field.to_ne_bytes());
    }
    for unit in name {
        bytes.extend(unit.to_ne_bytes());
    }
    bytes
}
fn raw(next: u32, action: u32, name_bytes: u32, name: &str) -> Vec<u8> {
    let name = name.encode_utf16().collect::<Vec<_>>();
    raw_units(next, action, name_bytes, &name)
}
/// Decode a buffer that Windows filled completely.
fn decode_all(bytes: &[u8], code: u32) -> Decoded {
    decode(bytes, bytes.len() as u32, code)
}
fn change(kind: EventKind, name: &str) -> Change {
    Change {
        kind,
        name: name.into(),
    }
}
fn only(loss: Loss) -> Decoded {
    Decoded {
        changes: Vec::new(),
        loss: Some(loss),
    }
}

#[test]
fn each_action_becomes_the_event_that_callers_expect() {
    for (action, kind) in [
        (1, EventKind::Create(CreateKind::Any)),
        (2, EventKind::Remove(RemoveKind::Any)),
        (3, EventKind::Modify(ModifyKind::Any)),
        (4, EventKind::Modify(ModifyKind::Name(RenameMode::From))),
        (5, EventKind::Modify(ModifyKind::Name(RenameMode::To))),
        (77, EventKind::Any),
    ] {
        assert_eq!(
            decode_all(&raw(0, action, 10, r"sub\ü"), 0),
            Decoded {
                changes: vec![change(kind, r"sub\ü")],
                loss: None,
            }
        );
    }
}

#[test]
fn several_records_and_a_rename_pair_keep_their_order() {
    // "a.txt" takes 12 + 10 bytes and two of padding.
    let mut bytes = raw(24, 1, 10, "a.txt");
    bytes.extend([0, 0]);
    bytes.extend(raw(20, 4, 8, "old1"));
    bytes.extend(raw(20, 5, 8, "new1"));
    bytes.extend(raw(0, 2, 2, "z"));
    assert_eq!(
        decode_all(&bytes, 0),
        Decoded {
            changes: vec![
                change(EventKind::Create(CreateKind::Any), "a.txt"),
                change(
                    EventKind::Modify(ModifyKind::Name(RenameMode::From)),
                    "old1"
                ),
                change(EventKind::Modify(ModifyKind::Name(RenameMode::To)), "new1"),
                change(EventKind::Remove(RemoveKind::Any), "z"),
            ],
            loss: None,
        }
    );
}

#[test]
fn a_damaged_record_is_a_loss_and_keeps_the_records_before_it() {
    let whole = raw(0, 1, 8, "four");
    for length in 1..whole.len() {
        assert_eq!(
            decode_all(&whole[..length], 0),
            only(Loss::Unreadable),
            "cut to {length} bytes"
        );
    }
    let follower = raw(0, 2, 8, "next");
    for (name, next, name_bytes) in [
        ("offset that is no multiple of four", 22, 8),
        ("offset into its own name", 16, 8),
        ("offset into its own header", 4, 8),
        ("offset to the end of the data", 40, 8),
        ("offset far outside", u32::MAX - 3, 8),
        ("half a character", 0, 7),
        ("no name", 0, 0),
        ("name far outside", 0, u32::MAX - 1),
    ] {
        let mut bytes = raw(next, 1, name_bytes, "four");
        bytes.extend(&follower);
        assert_eq!(bytes.len(), 40);
        assert_eq!(decode_all(&bytes, 0), only(Loss::Unreadable), "{name}");
    }
    let mut bytes = raw(20, 1, 8, "four");
    bytes.extend(&follower[..15]);
    assert_eq!(
        decode_all(&bytes, 0),
        Decoded {
            changes: vec![change(EventKind::Create(CreateKind::Any), "four")],
            loss: Some(Loss::Unreadable),
        }
    );
}

#[test]
fn only_the_bytes_that_windows_wrote_are_read() {
    let mut buffer = raw(20, 1, 8, "four");
    buffer.extend(raw(0, 2, 8, "next"));
    // The second record is left over from an earlier read.
    assert_eq!(
        decode(&buffer, 20, 0),
        Decoded {
            changes: Vec::new(),
            loss: Some(Loss::Unreadable),
        }
    );
    let count = buffer.len() as u32;
    assert_eq!(decode(&buffer, count, 0).changes.len(), 2);
    for beyond in [count + 1, u32::MAX] {
        assert_eq!(decode(&buffer, beyond, 0), only(Loss::Unreadable));
    }
}

#[test]
fn a_name_cannot_leave_the_watched_folder() {
    for name in [
        "..",
        ".",
        r".\here",
        r"..\up",
        r"a\..\..\up",
        r"C:\other",
        "C:other",
        r"\other",
        r"\\server\share\other",
        r"\\?\C:\other",
        "zero\0name",
    ] {
        let bytes = raw(0, 3, 2 * name.encode_utf16().count() as u32, name);
        assert_eq!(decode_all(&bytes, 0), only(Loss::Unreadable), "{name:?}");
    }
    // A `.` after the first name is allowed. Comparing paths ignores it.
    assert_eq!(
        decode_all(&raw(0, 3, 10, r"a\.\b"), 0).changes,
        [change(EventKind::Modify(ModifyKind::Any), r"a\b")]
    );
    // Windows allows a name that is not valid Unicode. It stays as it is.
    let name = [u16::from(b'a'), 0xD800, u16::from(b'b')];
    let decoded = decode_all(&raw_units(0, 3, 6, &name), 0);
    assert_eq!(decoded.loss, None);
    assert_eq!(
        decoded.changes[0]
            .name
            .as_os_str()
            .encode_wide()
            .collect::<Vec<_>>(),
        name
    );
}

#[test]
fn zero_bytes_and_each_result_code_name_their_loss() {
    let stale = raw(0, 1, 8, "four");
    assert_eq!(decode(&stale, 0, 0), only(Loss::Discarded));
    for bytes in [&[][..], &stale] {
        // ERROR_NOTIFY_ENUM_DIR keeps the watch; every other failure ends it.
        assert_eq!(decode_all(bytes, 1022), only(Loss::MustEnumerate));
        for code in [
            5,    // ERROR_ACCESS_DENIED
            64,   // ERROR_NETNAME_DELETED
            87,   // ERROR_INVALID_PARAMETER
            303,  // ERROR_DELETE_PENDING
            995,  // ERROR_OPERATION_ABORTED
            1450, // ERROR_NO_SYSTEM_RESOURCES
        ] {
            assert_eq!(decode_all(bytes, code), only(Loss::Ended(code)));
        }
    }
}

#[test]
fn paths_match_without_their_prefix_but_not_otherwise() {
    let same = |left: &str, right: &str| same_path(Path::new(left), Path::new(right));
    assert!(same(r"\\?\C:\Work\Über", r"C:\Work\Über"));
    assert!(!same(r"\\?\C:\Work", r"C:\work"));
    assert!(!same(r"\\?\UNC\server\share\A", r"\\server\share\a"));
    assert!(same(r"C:\work\", r"C:\work"));
    assert!(same(r"\\?\UNC\server\share\a", r"\\server\share\a"));
    assert!(!same(r"C:\work", r"C:\work2"));
    assert!(!same(r"C:\work", r"D:\work"));
    assert!(!same(r"C:\work\a", r"C:\work"));
    // Two names that a lossy conversion would make equal.
    let odd = |unit| PathBuf::from(OsString::from_wide(&[u16::from(b'a'), unit]));
    assert!(same_path(&odd(0xD800), &odd(0xD800)));
    assert!(!same_path(&odd(0xD800), &odd(0xD801)));
}

fn deadline() -> Instant {
    Instant::now() + Duration::from_secs(30)
}
/// A private folder, in the spelling that the source planner uses.
fn private_folder() -> Result<(tempfile::TempDir, PathBuf)> {
    let owner = tempfile::tempdir()?;
    let path = owner.path().canonicalize()?;
    Ok((owner, path))
}
fn folder(parent: &Path, name: &str) -> Result<PathBuf> {
    let path = parent.join(name);
    fs::create_dir(&path)?;
    Ok(path)
}
fn path_of(event: &Event) -> &Path {
    event.paths.first().expect("every event names a path")
}
fn created(path: &Path, event: &Event) -> bool {
    event.kind.is_create() && path_of(event) == path
}
/// Take events until one matches, and return all of them.
fn until(
    events: &Events,
    deadline: Instant,
    matches: impl Fn(&Event) -> bool,
) -> Result<Vec<Event>> {
    let mut seen = Vec::new();
    loop {
        let wait = deadline.saturating_duration_since(Instant::now());
        let event = events
            .recv_timeout(wait)
            .with_context(|| format!("awaited event is missing after {seen:?}"))??;
        let found = matches(&event);
        seen.push(event);
        if found {
            return Ok(seen);
        }
    }
}
/// Whether nobody holds the folder open.
fn released(path: &Path) -> bool {
    OpenOptions::new()
        .access_mode(FILE_LIST_DIRECTORY)
        .share_mode(0)
        .custom_flags(FILE_FLAG_BACKUP_SEMANTICS)
        .open(path)
        .is_ok()
}

#[test]
fn a_real_folder_reports_its_changes_until_the_watcher_is_dropped() -> Result<()> {
    let deadline = deadline();
    let (_private, base) = private_folder()?;
    // A plain path beyond 260 characters, without the verbatim prefix.
    let base = plain(&base)
        .join("a".repeat(120))
        .join("b".repeat(120))
        .join("c".repeat(60));
    ensure!(base.as_os_str().len() > 260 && !base.as_os_str().to_string_lossy().starts_with('\\'));
    let (tree, single) = (base.join("tree"), base.join("single"));
    fs::create_dir_all(tree.join("below"))?;
    fs::create_dir_all(single.join("below"))?;
    let existing = tree.join(r"below\existing.txt");
    fs::write(&existing, "one")?;
    let (sender, events) = mpsc::channel();
    let mut watcher = WindowsWatcher::new(sender, Config::default())?;
    watcher.watch(&tree, RecursiveMode::NonRecursive)?;
    watcher.watch(&tree.join("below"), RecursiveMode::NonRecursive)?;
    assert!(
        released(&tree.join("below")),
        "the tree keeps no child handle"
    );
    watcher.watch(&single, RecursiveMode::NonRecursive)?;

    fs::write(&existing, "two, longer")?;
    until(&events, deadline, |event| {
        event.kind == EventKind::Modify(ModifyKind::Any) && path_of(event) == existing
    })?;
    let (first, second) = (tree.join(r"below\first.txt"), tree.join("second.txt"));
    fs::write(&first, "one")?;
    until(&events, deadline, |event| created(&first, event))?;
    let third = tree.join(r"below\third.txt");
    fs::rename(&first, &third)?;
    until(&events, deadline, |event| {
        event.kind == EventKind::Modify(ModifyKind::Name(RenameMode::From))
            && path_of(event) == first
    })?;
    until(&events, deadline, |event| {
        event.kind == EventKind::Modify(ModifyKind::Name(RenameMode::To)) && path_of(event) == third
    })?;
    fs::remove_file(&third)?;
    until(&events, deadline, |event| {
        event.kind.is_remove() && path_of(event) == third
    })?;

    // A single-directory watch says nothing about the folders below it.
    fs::write(single.join(r"below\unseen.txt"), "one")?;
    let seen = single.join("seen.txt");
    fs::write(&seen, "one")?;
    let direct = until(&events, deadline, |event| created(&seen, event))?;
    assert!(
        !direct
            .iter()
            .any(|event| path_of(event).ends_with("unseen.txt")),
        "{direct:?}"
    );

    // Deleting a watched folder ends its watch with one notice. The other
    // folder stays covered.
    fs::remove_dir_all(&single)?;
    let ended = until(&events, deadline, |event| {
        event.kind == EventKind::Remove(RemoveKind::Folder)
    })?;
    assert_eq!(path_of(ended.last().unwrap()), single);
    assert!(ended.iter().all(|event| !event.need_rescan()), "{ended:?}");
    assert_eq!(watcher.identity(&single)?, Held::Nothing);

    // A folder that cannot be watched is an error each time, and no event.
    for _ in 0..2 {
        let error = watcher
            .watch(&single, RecursiveMode::NonRecursive)
            .unwrap_err();
        assert_eq!(error.paths, slice::from_ref(&single));
    }
    fs::write(&second, "one")?;
    let after = until(&events, deadline, |event| created(&second, event))?;
    assert!(after.iter().all(|event| !event.need_rescan()), "{after:?}");

    // The thread drops the callback, and with it the only sender, before the
    // watcher is gone. Nothing can therefore arrive afterwards.
    watcher.health()?;
    let (done, dropped) = mpsc::channel();
    let closing = thread::spawn(move || {
        drop(watcher);
        let _ = done.send(());
    });
    dropped
        .recv_timeout(deadline.saturating_duration_since(Instant::now()))
        .context("the watcher did not stop")?;
    closing.join().expect("dropping does not panic");
    while events.try_recv().is_ok() {}
    assert_eq!(
        events.recv_timeout(Duration::ZERO).err(),
        Some(RecvTimeoutError::Disconnected)
    );
    assert!(released(&tree), "the folder handle leaked");
    Ok(())
}

/// A worker that the test drives turn by turn, so that the test decides when a
/// completed read is taken up.
struct Driven {
    worker: Worker,
    events: Events,
    marks: Receiver<Mark>,
    deadline: Instant,
}
/// A count of abandoned adapters that no other test shares.
fn own_count() -> &'static AtomicUsize {
    Box::leak(Box::new(AtomicUsize::new(0)))
}
impl Driven {
    fn new() -> Result<Self> {
        Self::counted(own_count())
    }
    fn counted(abandoned: &'static AtomicUsize) -> Result<Self> {
        let (sender, events) = mpsc::channel();
        let (passed, marks) = mpsc::sync_channel(1);
        let worker = Worker::new(
            Arc::new(open_port()?),
            Box::new(sender),
            mpsc::sync_channel(0).1,
            passed,
            Arc::default(),
            abandoned,
        );
        Ok(Self {
            worker,
            events,
            marks,
            deadline: deadline(),
        })
    }
    fn turn(&mut self) -> Result<()> {
        ensure!(
            Instant::now() < self.deadline,
            "the awaited turn is missing"
        );
        self.worker.step(100).map_err(anyhow::Error::msg)
    }
    /// Hand the worker one packet that the test took from the port itself.
    fn feed(&mut self, packet: Packet) -> Result<()> {
        self.worker.take(packet).map_err(anyhow::Error::msg)
    }
    fn pump(&mut self, matches: impl Fn(&Event) -> bool) -> Result<Event> {
        loop {
            while let Ok(event) = self.events.try_recv() {
                let event = event?;
                if matches(&event) {
                    return Ok(event);
                }
            }
            self.turn()?;
        }
    }
    /// Take turns until only this many watches remain.
    fn drain(&mut self, watches: usize) -> Result<()> {
        while self.worker.watches.len() > watches {
            self.turn()?;
        }
        Ok(())
    }
    fn read(&mut self) -> Result<Completion> {
        loop {
            ensure!(Instant::now() < self.deadline, "no read completed");
            if let Packet::Read(completion) = next_packet(&self.worker.port, 100)? {
                return Ok(completion);
            }
        }
    }
    /// The reports so far that need a rescan: their path and reason.
    fn losses(&self) -> Result<Vec<(PathBuf, String)>> {
        let mut losses = Vec::new();
        while let Ok(event) = self.events.try_recv() {
            let event = event?;
            if event.need_rescan() {
                let info = event.info().unwrap_or_default().to_owned();
                losses.push((path_of(&event).to_path_buf(), info));
            }
        }
        Ok(losses)
    }
    fn key(&self, path: &Path) -> Option<usize> {
        self.worker.covered.get(path).copied()
    }
    /// Make every wait fail, and return the port that still has the packets. A
    /// handle that is no completion port does that.
    fn break_port(&mut self) -> Result<Arc<OwnedHandle>> {
        let file = OwnedHandle::from(tempfile::tempfile()?);
        Ok(mem::replace(&mut self.worker.port, Arc::new(file)))
    }
}

#[test]
fn same_volume_trees_share_a_watch_with_either_prefix_and_registration_order() -> Result<()> {
    let (_private, base) = private_folder()?;
    let top = folder(&base, "top")?;
    let child = folder(&top, "child")?;
    let plain_top = plain(&top);
    let plain_child = plain(&child);
    assert_ne!(top, plain_top);
    assert_ne!(child, plain_child);

    for (top, child) in [(&top, &plain_child), (&plain_top, &child)] {
        for (first, second) in [(top, child), (child, top)] {
            let mut driven = Driven::new()?;
            driven.worker.register(first)?;
            let first_key = driven.key(first).context("first folder is not covered")?;
            driven.worker.register(second)?;
            let top_key = driven.key(top).context("top is not covered")?;
            assert_eq!(driven.key(child), Some(top_key));
            if first == child {
                assert_ne!(top_key, first_key);
                assert_eq!(
                    driven.losses()?,
                    [(top.clone(), "watch replaced".to_owned())]
                );
            } else {
                assert_eq!(top_key, first_key);
                assert_eq!(driven.losses()?, []);
            }
            driven.drain(1)?;
            assert_eq!(driven.worker.watches.len(), 1);
        }
    }
    Ok(())
}

#[test]
fn dropping_the_top_registration_keeps_reporting_the_registered_child() -> Result<()> {
    let (_private, top) = private_folder()?;
    let child = folder(&top, "child")?;
    let mut driven = Driven::new()?;
    driven.worker.register(&top)?;
    driven.worker.register(&child)?;
    let key = driven.key(&child).context("child is not covered")?;
    assert_eq!(driven.key(&top), Some(key));
    driven.worker.unwatch(&top);
    assert_eq!(driven.key(&top), None);
    assert_eq!(driven.key(&child), Some(key));

    let file = child.join("child.txt");
    fs::write(&file, "detect this")?;
    let event = driven.pump(|event| !event.need_rescan())?;
    assert_eq!(path_of(&event), file);
    assert_eq!(driven.losses()?, []);
    Ok(())
}

#[test]
fn a_vanished_short_name_below_an_unregistered_leading_folder_reports_loss() -> Result<()> {
    let (_private, base) = private_folder()?;
    let ancestor = folder(&base, "ignored")?;
    let inner = folder(&ancestor, "LongSubdirectory")?;
    let mut driven = Driven::new()?;
    driven.worker.register(&base)?;
    driven.worker.register(&inner)?;
    let key = driven.key(&base).context("top watch")?;
    assert_eq!(driven.key(&inner), Some(key));
    assert_eq!(driven.key(&ancestor), None);

    // The kernel can deliver the old name after the directory has moved away.
    fs::rename(&inner, base.join("moved"))?;
    let name = PathBuf::from(r"ignored\LONGSU~1\a.txt");
    assert!(!base.join(name.parent().unwrap()).exists());
    let change = Change {
        kind: EventKind::Modify(ModifyKind::Any),
        name,
    };
    assert!(matches!(
        driven.worker.watches[&key].place(&change),
        Place::Unknown
    ));
    Ok(())
}

/// Windows itself discards the notices and ends the watch here.
#[test]
fn a_real_overflow_and_a_real_end_of_watch_are_each_reported() -> Result<()> {
    let (_private, base) = private_folder()?;
    let folder = folder(&base, "folder")?;
    let mut driven = Driven::new()?;
    driven.worker.register(&folder)?;

    // The first change completes the only read. The rest, at least 100 KiB of
    // records, must fit the 16 KiB that Windows keeps until the next one.
    for ordinal in 0..200 {
        fs::write(folder.join(format!("{ordinal:0>250}")), "one")?;
    }
    let lost = driven.pump(Event::need_rescan)?;
    assert_eq!(path_of(&lost), folder);
    assert!(
        matches!(
            lost.info(),
            Some("notices discarded" | "notices not recorded")
        ),
        "{lost:?}"
    );
    let after = folder.join("after.txt");
    fs::write(&after, "one")?;
    driven.pump(|event| created(&after, event))?;
    driven.losses()?;

    while let Some(key) = driven.key(&folder) {
        // SAFETY: the watch keeps the folder handle open during the call. The
        // null pointer selects every read on it.
        unsafe {
            CancelIoEx(
                driven.worker.watches[&key].folder.as_raw_handle(),
                ptr::null(),
            )
        };
        driven.turn()?;
    }
    assert_eq!(
        driven.losses()?,
        [(folder.clone(), "watch ended, Windows error 995".into())]
    );
    assert!(driven.worker.watches.is_empty());

    driven.worker.register(&folder)?;
    let again = folder.join("again.txt");
    fs::write(&again, "one")?;
    driven.pump(|event| created(&again, event))?;
    Ok(())
}

#[test]
fn asking_again_changes_nothing_and_a_replacement_reports_one_loss() -> Result<()> {
    let (_private, base) = private_folder()?;
    let path = folder(&base, "folder")?;
    let mut driven = Driven::new()?;
    driven.worker.register(&path)?;
    let (first, identity) = (driven.key(&path), driven.worker.identity(&path));
    assert!(matches!(identity, Held::Folder(_)));

    // The same folder: the waiting notice is still delivered.
    let kept = path.join("kept.txt");
    fs::write(&kept, "one")?;
    driven.worker.register(&path)?;
    assert_eq!(driven.key(&path), first);
    assert_eq!(driven.worker.watches.len(), 1);
    driven.pump(|event| created(&kept, event))?;
    assert_eq!(driven.losses()?, []);

    let replaced = || vec![(path.clone(), "watch replaced".to_owned())];

    // Another folder at the same path. The first still exists, so its file ID
    // cannot be reused.
    fs::rename(&path, base.join("moved"))?;
    fs::create_dir(&path)?;
    driven.worker.register(&path)?;
    assert_ne!(driven.worker.identity(&path), identity);
    assert_eq!(driven.losses()?, replaced());
    driven.drain(1)?;
    let seen = path.join("seen.txt");
    fs::write(&seen, "one")?;
    driven.pump(|event| created(&seen, event))?;

    // The replacement fails: one loss for the watch that was given up, and only
    // errors after that.
    fs::rename(&path, base.join("moved again"))?;
    assert!(driven.worker.register(&path).is_err());
    assert_eq!(driven.losses()?, replaced());
    assert!(driven.worker.register(&path).is_err());
    assert_eq!(driven.key(&path), None);
    driven.drain(0)?;
    assert_eq!(driven.losses()?, []);
    Ok(())
}

#[test]
fn files_and_links_are_refused_with_an_error_and_no_event() -> Result<()> {
    let (_private, base) = private_folder()?;
    let real = folder(&base, "real")?;
    let below = folder(&real, "below")?;
    let file = base.join("file.txt");
    fs::write(&file, "one")?;
    let link = base.join("link");
    // A junction needs no privilege.
    let made = std::process::Command::new("cmd")
        .args(["/C", "mklink", "/J"])
        .args([plain(&link), plain(&real)])
        .stdout(std::process::Stdio::null())
        .status()?;
    ensure!(made.success(), "junction creation failed");

    let mut driven = Driven::new()?;
    for (refused, reason) in [
        (&file, "not a folder"),
        (&link, "a link"),
        // A link took the place of a folder above the one that was asked for.
        (&link.join("below"), "another folder"),
    ] {
        ensure!(refused.exists());
        let error = driven.worker.register(refused).unwrap_err();
        let ErrorKind::Io(cause) = &error.kind else {
            anyhow::bail!("unexpected error {error:?}");
        };
        assert!(cause.to_string().contains(reason), "{error:?}");
        assert_eq!(error.paths, slice::from_ref(refused));
    }
    assert!(driven.worker.watches.is_empty());
    assert!(driven.events.try_recv().is_err());
    driven.worker.register(&below)?;
    Ok(())
}

/// Two folders whose names differ only in case, one a link to the other.
#[test]
fn a_link_to_a_folder_that_differs_only_in_case_is_refused() -> Result<()> {
    let (_private, base) = private_folder()?;
    let made = std::process::Command::new("fsutil")
        .args(["file", "setCaseSensitiveInfo"])
        .arg(plain(&base))
        .arg("enable")
        .stdout(std::process::Stdio::null())
        .status()?;
    if !made.success() {
        eprintln!("SKIPPED: Windows refused to make the folder case-sensitive");
        return Ok(());
    }
    let leaf = folder(&folder(&base, "admitted")?, "leaf")?;
    let link = base.join("Admitted");
    let made = std::process::Command::new("cmd")
        .args(["/C", "mklink", "/J"])
        .args([plain(&link), plain(&base.join("admitted"))])
        .stdout(std::process::Stdio::null())
        .status()?;
    ensure!(made.success(), "junction creation failed");
    let through = link.join("leaf");
    assert_eq!(through.canonicalize()?, leaf, "the link leads elsewhere");

    let mut driven = Driven::new()?;
    let error = driven.worker.register(&through).unwrap_err();
    assert!(error.to_string().contains("another folder"), "{error:?}");
    assert!(driven.worker.watches.is_empty());
    driven.worker.register(&leaf)?;
    Ok(())
}

/// Opening a folder never asks for its identity, so one without any is watched
/// like every other.
#[test]
fn a_folder_without_an_identity_is_never_taken_for_the_same() -> Result<()> {
    // The null device has no file ID.
    assert_eq!(identity_of(&File::open("NUL")?), None);
    let (_private, base) = private_folder()?;
    let [one, other] = [folder(&base, "one")?, folder(&base, "other")?]
        .map(|path| identity_of(&open_folder(&path).unwrap()));
    let (one, other) = (one.context("one")?, other.context("other")?);
    assert!(same_folder(Some(&one), Some(&one.clone())));
    assert!(!same_folder(Some(&one), Some(&other)));
    assert!(!same_folder(None, Some(&one)));
    assert!(!same_folder(Some(&one), None));
    assert!(!same_folder(None, None));
    Ok(())
}

/// A mark follows every completion that was queued before it, so the callback
/// has those changes when the caller learns of the mark. Here the test takes the
/// turns, so the packets really wait.
#[test]
fn a_mark_follows_the_reads_queued_before_it() -> Result<()> {
    let (_private, base) = private_folder()?;
    let (one, other) = (folder(&base, "one")?, folder(&base, "other")?);
    let mut driven = Driven::new()?;
    driven.worker.register(&one)?;
    driven.worker.register(&other)?;
    let files = [one.join("first.txt"), other.join("first.txt")];
    for file in &files {
        fs::write(file, "one")?;
    }
    pass_marks(&mut driven)?;
    let mut arrived = Vec::new();
    while let Ok(event) = driven.events.try_recv() {
        arrived.push(event?);
    }
    for file in &files {
        assert!(
            arrived.iter().any(|event| created(file, event)),
            "{file:?} came after the mark"
        );
    }
    Ok(())
}

/// Send a mark and take turns until it comes back. Returns its answer.
fn pass_marks(driven: &mut Driven) -> Result<bool> {
    post(&driven.worker.port, 1)?;
    loop {
        if let Ok(certified) = driven.marks.try_recv() {
            return Ok(certified == Mark::Certain);
        }
        driven.turn()?;
    }
}

/// A read taken while a mark passes arms the next one. Windows may complete that
/// one later than the last pass, so the mark certifies nothing, even though the
/// test hands every pass back and never the read that was armed.
#[test]
fn a_mark_with_a_read_between_its_passes_certifies_nothing() -> Result<()> {
    let (_private, base) = private_folder()?;
    let one = folder(&base, "one")?;
    let mut driven = Driven::new()?;
    driven.worker.register(&one)?;
    assert!(pass_marks(&mut driven)?, "nothing happened yet");

    // The first pass is taken. Then a change completes the pending read, whose
    // completion the worker takes before the second pass; that arms the next
    // read, which another change completes and the test withholds.
    post(&driven.worker.port, 1)?;
    let Packet::Mark(1) = next_packet(&driven.worker.port, 100)? else {
        anyhow::bail!("the first pass is not first");
    };
    driven.feed(Packet::Mark(1))?;
    fs::write(one.join("taken.txt"), "one")?;
    let (mut taken, mut withheld) = (false, None);
    let certified = loop {
        if let Ok(certified) = driven.marks.try_recv() {
            break certified;
        }
        ensure!(
            Instant::now() < driven.deadline,
            "the mark did not come back"
        );
        match next_packet(&driven.worker.port, 100)? {
            Packet::Read(completion) if !taken => {
                driven.feed(Packet::Read(completion))?;
                taken = true;
                fs::write(one.join("withheld.txt"), "one")?;
            }
            // The completion of the read that was armed while the mark passed.
            Packet::Read(completion) => withheld = Some(completion),
            // The last pass waits until the read was taken, as if it had come
            // later.
            Packet::Mark(pass) if !taken => post(&driven.worker.port, pass)?,
            packet => driven.feed(packet)?,
        }
    };
    assert!(taken);
    assert_eq!(
        certified,
        Mark::Busy,
        "a read was taken and armed between the passes"
    );
    let withheld_file = one.join("withheld.txt");
    assert!(
        driven
            .events
            .try_iter()
            .all(|event| event.is_ok_and(|event| !created(&withheld_file, &event))),
        "the withheld read reached the callback"
    );
    // Hand the read over now, so that the worker can end without waiting for it.
    let withheld = match withheld {
        Some(completion) => completion,
        None => driven.read()?,
    };
    driven.feed(Packet::Read(withheld))?;
    driven.pump(|event| created(&withheld_file, event))?;
    Ok(())
}

fn units(text: &str) -> Vec<u16> {
    text.encode_utf16().chain(Some(0)).collect()
}

/// The volume that counts is the one holding the folder, found from its whole
/// path. A volume mounted in a folder of a fixed drive is classified on its
/// own, and one that Windows cannot name is not fixed.
#[test]
fn a_volume_mounted_below_a_fixed_drive_is_classified_on_its_own() {
    let path = Path::new(r"\\?\C:\data\mounted\folder");
    let (drive, mounted) = (units(r"\\?\C:\"), units(r"\\?\C:\data\mounted\"));
    let kind = |root: &[u16]| match root {
        root if root == drive.as_slice() => DRIVE_FIXED,
        root if root == mounted.as_slice() => 2, // DRIVE_REMOVABLE
        _ => 0,
    };
    let asked = std::cell::RefCell::new(Vec::new());
    let record = &asked;
    let found = |root: Vec<u16>| {
        move |name: &[u16]| {
            record.borrow_mut().push(name.to_vec());
            Some(root)
        }
    };
    assert!(on_fixed_volume(path, found(drive.clone()), kind));
    assert!(!on_fixed_volume(path, found(mounted.clone()), kind));
    let whole = units(r"\\?\C:\data\mounted\folder");
    assert_eq!(
        *asked.borrow(),
        [whole.clone(), whole],
        "the whole path names the volume"
    );
    assert!(!on_fixed_volume(path, |_| None, |_| DRIVE_FIXED));
    for network in [r"\\?\UNC\server\share\folder", r"\\server\share\folder"] {
        assert!(!on_fixed_volume(
            Path::new(network),
            |_| Some(units(r"\\?\UNC\server\share\")),
            |_| DRIVE_FIXED
        ));
    }
}

/// A folder on a network share or another volume that is not local and fixed
/// never lets a mark certify anything.
#[test]
fn a_folder_off_local_fixed_disks_is_never_certified() -> Result<()> {
    assert!(!fixed_volume(Path::new(r"\\?\UNC\server\share\folder")));
    assert!(!fixed_volume(Path::new(r"\\server\share\folder")));
    assert!(
        !fixed_volume(Path::new(
            r"\\?\Volume{00000000-0000-0000-0000-000000000000}\x"
        )),
        "a volume that Windows cannot name"
    );
    let (_private, base) = private_folder()?;
    let (one, other) = (folder(&base, "one")?, folder(&base, "other")?);
    assert!(fixed_volume(&base), "a temporary folder is on a fixed disk");
    let mut driven = Driven::new()?;
    driven.worker.register(&one)?;
    driven.worker.register(&other)?;
    assert!(pass_marks(&mut driven)?);
    let key = driven.key(&other).context("other is covered")?;
    driven
        .worker
        .watches
        .get_mut(&key)
        .context("its watch")?
        .fixed = false;
    assert!(!pass_marks(&mut driven)?, "a remote folder is covered");
    driven.worker.unwatch(&other);
    driven.drain(1)?;
    assert!(pass_marks(&mut driven)?, "only local folders are left");
    Ok(())
}

#[test]
fn a_busy_mark_retries_only_with_budget_left() -> Result<()> {
    let start = Instant::now();
    let limit = Duration::from_millis(50);
    for expired in [false, true] {
        let (send, marks) = mpsc::sync_channel(2);
        send.send(Mark::Busy)?;
        if !expired {
            send.send(Mark::Certain)?;
        }
        let mut watcher = WindowsWatcher {
            port: Arc::new(open_port()?),
            commands: mpsc::sync_channel(0).0,
            marks,
            marked: false,
            shared: Arc::default(),
            thread: None,
        };
        let mut calls = 0;
        assert_eq!(
            watcher.caught_up_with_clock(limit, || {
                calls += 1;
                if expired && calls >= 3 {
                    start + limit
                } else {
                    start
                }
            })?,
            !expired
        );
        assert!(!watcher.marked);
        assert!(matches!(next_packet(&watcher.port, 0)?, Packet::Mark(1)));
        if !expired {
            assert!(matches!(next_packet(&watcher.port, 0)?, Packet::Mark(1)));
        }
        assert!(matches!(next_packet(&watcher.port, 0)?, Packet::Idle));
    }
    Ok(())
}

#[test]
fn an_adapter_that_is_held_up_has_not_caught_up() -> Result<()> {
    let (_private, base) = private_folder()?;
    let path = folder(&base, "folder")?;
    let (entered, entry) = mpsc::channel();
    let (release, gate) = mpsc::channel::<()>();
    let mut watcher = WindowsWatcher::counted(
        move |_: notify::Result<Event>| {
            let _ = entered.send(());
            let _ = gate.recv();
        },
        own_count(),
    )?;
    watcher.watch(&path, RecursiveMode::NonRecursive)?;
    let limit = deadline().saturating_duration_since(Instant::now());
    assert!(watcher.caught_up(limit)?, "nothing has happened yet");

    // The callback holds the thread, as a stalled system call would.
    fs::write(path.join("file.txt"), "one")?;
    entry.recv_timeout(limit)?;
    assert!(!watcher.caught_up(Duration::from_millis(1))?);
    let before = Instant::now();
    assert!(!watcher.caught_up(limit)?, "the first mark is still out");
    assert!(before.elapsed() < limit, "it did not wait for that mark");

    // Once the thread runs again, that mark comes back, and a new one can.
    drop(release);
    let give_up = deadline();
    while !watcher.caught_up(limit)? {
        ensure!(Instant::now() < give_up, "the thread did not catch up");
        thread::yield_now();
    }
    watcher.fail();
    while watcher.caught_up(Duration::from_millis(1)).is_ok() {
        ensure!(Instant::now() < give_up, "the failure was not reported");
    }
    Ok(())
}

#[test]
fn a_retired_watch_counts_until_its_last_completion() -> Result<()> {
    let (_private, base) = private_folder()?;
    let [first, second, third] = [
        folder(&base, "first")?,
        folder(&base, "second")?,
        folder(&base, "third")?,
    ];
    let mut driven = Driven::new()?;
    assert_eq!(driven.worker.capacity, 32_768);
    driven.worker.capacity = 2;
    let full = |result: notify::Result<()>| matches!(result, Err(error) if matches!(error.kind, ErrorKind::MaxFilesWatch));
    driven.worker.register(&first)?;
    driven.worker.register(&second)?;
    assert!(full(driven.worker.register(&third)));
    driven.worker.unwatch(&first);
    assert_eq!(driven.key(&first), None);
    assert!(full(driven.worker.register(&third)));
    driven.drain(1)?;
    assert!(released(&first), "the folder handle leaked");
    driven.worker.register(&third)?;
    // Neither giving a watch up nor a refusal is a loss.
    assert_eq!(driven.losses()?, []);
    Ok(())
}

#[test]
fn a_turn_takes_one_request_and_one_wake_serves_many() -> Result<()> {
    let mut driven = Driven::new()?;
    let (commands, queue) = mpsc::sync_channel(8);
    driven.worker.commands = queue;
    let port = driven.worker.port.clone();
    let shared = driven.worker.shared.clone();
    let mut watcher = WindowsWatcher {
        port: port.clone(),
        commands,
        marks: mpsc::sync_channel(1).1,
        marked: false,
        shared: shared.clone(),
        thread: None,
    };
    for _ in 0..3 {
        watcher.unwatch(Path::new(r"C:\unknown"))?;
    }
    assert!(shared.woken.load(Ordering::Acquire));
    driven.turn()?;
    assert!(!shared.woken.load(Ordering::Acquire));
    assert!(matches!(next_packet(&port, 0)?, Packet::Idle));
    // Two requests are left. Their turns do not wait, whatever they are told.
    for waiting in [true, true, false] {
        assert!(driven.worker.more);
        driven.worker.step(u32::MAX).map_err(anyhow::Error::msg)?;
        assert_eq!(driven.worker.more, waiting);
    }
    Ok(())
}

#[test]
fn a_failed_port_ends_the_adapter_without_freeing_pending_memory() -> Result<()> {
    let (_private, base) = private_folder()?;
    let (active, retired) = (folder(&base, "active")?, folder(&base, "retired")?);
    let mut driven = Driven::new()?;
    driven.worker.register(&active)?;
    driven.worker.register(&retired)?;
    driven.worker.unwatch(&retired);

    let port = driven.break_port()?;
    driven.worker.run();
    let reason = driven.worker.shared.failure.get();
    assert!(
        reason.is_some_and(|reason| reason.contains("completion port")),
        "{reason:?}"
    );
    assert!(driven.events.try_recv().is_err(), "the callback was used");
    // Nothing proves that Windows is done, so both reads keep their memory.
    assert_eq!(driven.worker.settle(SETTLE_LIMIT), 2);
    assert!(driven.worker.watches.values().all(|watch| watch.pending));
    driven.worker.port = port;
    assert_eq!(driven.worker.settle(SETTLE_LIMIT), 0);
    assert!(released(&active) && released(&retired));
    Ok(())
}

/// The closes here are deliberate, as a policy fence, a checkpoint or a stop
/// makes them, so no failure is published. They count all the same.
#[test]
fn the_third_adapter_that_abandons_reads_is_the_last() -> Result<()> {
    let (_private, base) = private_folder()?;
    let (active, retired) = (folder(&base, "active")?, folder(&base, "retired")?);
    let abandoned = own_count();
    let another = || WindowsWatcher::counted(|_: notify::Result<Event>| (), abandoned);

    let mut settled = Driven::counted(abandoned)?;
    settled.worker.register(&active)?;
    settled
        .worker
        .shared
        .stopping
        .store(true, Ordering::Release);
    drop(settled);
    assert_eq!(abandoned.load(Ordering::Acquire), 0);

    for count in 1..=3 {
        drop(another().context("the limit came too early")?);
        let mut driven = Driven::counted(abandoned)?;
        driven.worker.register(&active)?;
        driven.worker.register(&retired)?;
        driven.worker.unwatch(&retired);
        driven.break_port()?;
        driven.worker.shared.stopping.store(true, Ordering::Release);
        let shared = driven.worker.shared.clone();
        drop(driven);
        assert!(shared.failure.get().is_none());
        // One for the adapter, not one for each read.
        assert_eq!(abandoned.load(Ordering::Acquire), count);
    }
    for _ in 0..2 {
        assert!(another().is_err());
    }
    Ok(())
}

#[test]
fn packets_do_not_extend_the_time_to_settle() -> Result<()> {
    let (_private, base) = private_folder()?;
    let path = folder(&base, "folder")?;
    let mut driven = Driven::new()?;
    driven.worker.register(&path)?;
    let key = driven.key(&path).context("the folder is covered")?;
    assert_eq!(driven.worker.settle(Duration::ZERO), 1);
    // Take the last completion away, so that the read never settles.
    let completion = driven.read()?;
    assert!(driven.worker.watches[&key].owns(&completion));

    let port = driven.worker.port.clone();
    let (stop, stopped) = mpsc::channel::<()>();
    let busy = thread::spawn(move || {
        let give_up = deadline();
        while Instant::now() < give_up
            && stopped.recv_timeout(Duration::from_millis(5)) == Err(RecvTimeoutError::Timeout)
        {
            // SAFETY: this thread keeps the port open. The call passes no memory.
            unsafe { PostQueuedCompletionStatus(port.as_raw_handle(), 0, WAKE, ptr::null()) };
        }
    });
    assert_eq!(driven.worker.settle(Duration::from_millis(200)), 1);
    assert!(!busy.is_finished(), "only the end of the packets ended it");
    drop(stop);
    busy.join().expect("posting does not panic");
    // The completion was seen, so this read's memory can go.
    driven.worker.watches.get_mut(&key).unwrap().pending = false;
    Ok(())
}

#[test]
fn a_key_is_never_used_twice() -> Result<()> {
    let (_private, base) = private_folder()?;
    let (first, second) = (folder(&base, "first")?, folder(&base, "second")?);
    let mut driven = Driven::new()?;
    driven.worker.last_key = usize::MAX - 1;
    driven.worker.register(&first)?;
    assert_eq!(driven.key(&first), Some(usize::MAX));
    let error = driven.worker.register(&second).unwrap_err();
    assert!(matches!(error.kind, ErrorKind::MaxFilesWatch), "{error:?}");
    assert_eq!(driven.worker.watches.len(), 1);
    assert_eq!(driven.losses()?, []);
    Ok(())
}

#[test]
fn a_completion_that_names_no_pending_read_is_fatal() -> Result<()> {
    let (_private, base) = private_folder()?;
    let path = folder(&base, "folder")?;
    let mut driven = Driven::new()?;
    driven.worker.register(&path)?;
    let key = driven.key(&path).context("the folder is covered")?;
    let first = path.join("first.txt");
    fs::write(&first, "one")?;
    let mut completion = driven.read()?;
    assert_eq!(completion.key, key);
    let request = completion.request;

    let another = OVERLAPPED::default();
    completion.request = &raw const another;
    assert!(driven.worker.complete(&completion).is_err());
    completion.request = request;
    completion.key = key + 1;
    assert!(driven.worker.complete(&completion).is_err());
    assert!(driven.worker.watches[&key].pending, "the read was given up");
    assert!(driven.events.try_recv().is_err());

    completion.key = key;
    driven
        .worker
        .complete(&completion)
        .map_err(anyhow::Error::msg)?;
    driven.pump(|event| created(&first, event))?;
    Ok(())
}

#[test]
fn a_panicking_callback_ends_the_adapter_for_every_later_call() -> Result<()> {
    let (_private, base) = private_folder()?;
    let (first, second) = (folder(&base, "first")?, folder(&base, "second")?);
    let (alive, ended) = mpsc::channel::<()>();
    let mut watcher = WindowsWatcher::new(
        move |_: notify::Result<Event>| {
            let _owned = &alive;
            panic!("the callback of this test fails on purpose");
        },
        Config::default(),
    )?;
    watcher.watch(&first, RecursiveMode::NonRecursive)?;
    watcher.watch(&second, RecursiveMode::NonRecursive)?;
    watcher.health()?;
    fs::write(first.join("file.txt"), "one")?;
    // The thread drops the callback last, after its reads have settled.
    assert_eq!(
        ended.recv_timeout(Duration::from_secs(30)),
        Err(RecvTimeoutError::Disconnected)
    );
    assert!(watcher.health().is_err());
    assert!(watcher.watch(&first, RecursiveMode::NonRecursive).is_err());
    assert!(watcher.unwatch(&first).is_err());
    assert!(watcher.identity(&first).is_err());
    assert!(released(&first) && released(&second));
    Ok(())
}

#[test]
fn a_watch_that_cannot_read_again_ends_after_its_last_changes() -> Result<()> {
    let (_private, base) = private_folder()?;
    let path = folder(&base, "folder")?;
    let mut driven = Driven::new()?;
    driven.worker.register(&path)?;
    let key = driven.key(&path).context("the folder is covered")?;
    let last = path.join("last.txt");
    fs::write(&last, "one")?;
    let completion = driven.read()?;
    // This handle may not list the folder, so Windows refuses the next read.
    let powerless = OpenOptions::new()
        .access_mode(FILE_READ_ATTRIBUTES)
        .custom_flags(FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OVERLAPPED)
        .open(&path)?;
    driven.worker.watches.get_mut(&key).unwrap().folder = powerless;
    driven
        .worker
        .complete(&completion)
        .map_err(anyhow::Error::msg)?;
    let events = driven
        .events
        .try_iter()
        .collect::<notify::Result<Vec<_>>>()?;
    let [changes @ .., end] = events.as_slice() else {
        anyhow::bail!("no event");
    };
    assert!(changes.iter().any(|event| created(&last, event)));
    assert!(changes.iter().all(|event| !event.need_rescan()));
    assert_eq!(end.info(), Some("watch ended, Windows error 5"));
    assert!(end.need_rescan() && path_of(end) == path);
    assert!(driven.worker.watches.is_empty() && driven.worker.covered.is_empty());
    Ok(())
}

#[test]
fn the_identity_is_that_of_the_folder_the_watch_has_open() -> Result<()> {
    let (_private, base) = private_folder()?;
    let path = folder(&base, "folder")?;
    let (sender, _events) = mpsc::channel();
    let mut watcher = WindowsWatcher::new(sender, Config::default())?;
    assert_eq!(watcher.identity(&path)?, Held::Nothing);
    watcher.watch(&path, RecursiveMode::NonRecursive)?;
    let Held::Folder(first) = watcher.identity(&path)? else {
        anyhow::bail!("the folder is covered");
    };
    // The same form and units as the identity that the walk reads from the path.
    assert_eq!(first, RootIdentity::of(&path)?);

    // Something else takes the path. The watch still has the first folder open,
    // and a caller can see that by reading the path again.
    fs::rename(&path, base.join("moved"))?;
    fs::create_dir(&path)?;
    let Held::Folder(still) = watcher.identity(&path)? else {
        anyhow::bail!("the folder is open");
    };
    assert_eq!(still, RootIdentity::of(&base.join("moved"))?);
    assert_eq!((still.volume, still.file), (first.volume, first.file));
    let now = RootIdentity::of(&path)?;
    assert_eq!((now.volume, &now.path), (first.volume, &first.path));
    assert_ne!(now.file, first.file);
    assert!(!still.same(&now));

    watcher.watch(&path, RecursiveMode::NonRecursive)?;
    assert_eq!(watcher.identity(&path)?, Held::Folder(now));
    watcher.unwatch(&path)?;
    assert_eq!(watcher.identity(&path)?, Held::Nothing);
    Ok(())
}

/// A watch whose folder Windows cannot identify is still a watch: it is
/// reported as such, not as missing, and its changes still arrive.
#[test]
fn a_watch_without_an_identity_still_reports_changes() -> Result<()> {
    let (_private, base) = private_folder()?;
    let path = folder(&base, "folder")?;
    let (sender, events) = mpsc::channel();
    let mut watcher = WindowsWatcher::new(sender, Config::default())?;
    watcher.watch(&path, RecursiveMode::NonRecursive)?;
    watcher.hide_identity(&path);
    assert_eq!(watcher.identity(&path)?, Held::Unknown);
    let file = path.join("file.txt");
    fs::write(&file, "one")?;
    until(&events, deadline(), |event| created(&file, event))?;
    assert_eq!(watcher.identity(&path)?, Held::Unknown);
    Ok(())
}

#[test]
fn trim_ntfs_posts_a_buffered_directory_completion_before_the_second_mark() -> Result<()> {
    let (_owner, root) = private_folder()?;
    buffered_completion_before_second_mark(&root, "NTFS")
}

#[test]
#[ignore = "set AIRK_TEST_WATCH_REFS_DIR to an existing human-owned fixed ReFS output parent"]
fn trim_refs_posts_a_buffered_directory_completion_before_the_second_mark() -> Result<()> {
    let parent =
        std::env::var_os("AIRK_TEST_WATCH_REFS_DIR").context("missing fixed ReFS fixture")?;
    let owner = tempfile::tempdir_in(parent)?;
    buffered_completion_before_second_mark(&owner.path().canonicalize()?, "ReFS")
}

fn buffered_completion_before_second_mark(root: &Path, filesystem: &str) -> Result<()> {
    for buffered_before_mark in [false, true] {
        let path = folder(
            root,
            if buffered_before_mark {
                "before"
            } else {
                "between"
            },
        )?;
        let port = open_port()?;
        let mut watch = Watch::start(&path, open_folder(&path)?, &port, 1)?;
        let mut fs_name = [0_u16; 32];
        // SAFETY: The live directory handle is borrowed. The only output points
        // to the initialized writable buffer and its length is in UTF-16 units.
        let status = unsafe {
            windows_sys::Win32::Storage::FileSystem::GetVolumeInformationByHandleW(
                watch.folder.as_raw_handle(),
                ptr::null_mut(),
                0,
                ptr::null_mut(),
                ptr::null_mut(),
                ptr::null_mut(),
                fs_name.as_mut_ptr(),
                fs_name.len() as u32,
            )
        };
        ensure!(
            status != 0,
            "file system query: {}",
            io::Error::last_os_error()
        );
        let end = fs_name
            .iter()
            .position(|unit| *unit == 0)
            .context("filesystem name terminator")?;
        let observed = String::from_utf16(&fs_name[..end])?;
        ensure!(
            watch.fixed && observed.eq_ignore_ascii_case(filesystem),
            "this test requires fixed {filesystem}, got {observed}"
        );

        let read = |watch: &mut Watch, name: &str| -> Result<()> {
            let Packet::Read(packet) = next_packet(&port, 5_000)? else {
                anyhow::bail!(
                    "expected a read containing {name} before the next mark, buffered before first mark: {buffered_before_mark}"
                );
            };
            assert_eq!(packet.key, 1);
            assert!(watch.owns(&packet));
            watch.pending = false;
            let decoded = decode(watch.received(), packet.bytes, packet.code);
            assert_eq!(decoded.loss, None);
            assert!(
                decoded
                    .changes
                    .iter()
                    .any(|entry| { entry.kind.is_create() && entry.name == Path::new(name) }),
                "{decoded:?}"
            );
            Ok(())
        };

        fs::create_dir(path.join("first"))?;
        read(&mut watch, "first")?;
        if buffered_before_mark {
            fs::create_dir(path.join("buffered"))?;
        }
        post(&port, 1)?;
        if buffered_before_mark {
            // The buffered change is armed behind an already posted first pass.
            watch.arm()?;
        }
        assert!(matches!(next_packet(&port, 5_000)?, Packet::Mark(1)));
        if !buffered_before_mark {
            fs::create_dir(path.join("buffered"))?;
            watch.arm()?;
        }
        post(&port, 2)?;
        read(&mut watch, "buffered")?;
        assert!(matches!(next_packet(&port, 5_000)?, Packet::Mark(2)));
        eprintln!(
            "fixed {filesystem} queued the buffered read before mark 2 (change before mark 1: {buffered_before_mark})"
        );
    }
    Ok(())
}
