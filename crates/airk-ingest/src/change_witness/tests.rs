// SPDX-License-Identifier: Apache-2.0
//! Decision 88 witness cases. Expected hashes are SHA-256 of the literal
//! fixture bytes and expected line counts are written by hand.
use super::*;
use std::{fs, time::Duration};

const OLD: Duration = Duration::from_secs(3600);

fn sha(bytes: &[u8]) -> Option<Sha256Digest> {
    Some(Sha256Digest::from_bytes(Sha256::digest(bytes).into()))
}

struct Fixture {
    _temp: tempfile::TempDir,
    root: PathBuf,
}

impl Fixture {
    fn new() -> Result<Self> {
        let temp = tempfile::tempdir()?;
        let root = temp.path().join("project");
        fs::create_dir(&root)?;
        let root = root.canonicalize()?;
        Ok(Self { _temp: temp, root })
    }

    /// Write a file whose modification time lies well before the baseline.
    fn old(&self, relative: &str, bytes: &[u8]) -> Result<()> {
        let path = self.root.join(relative);
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        fs::write(&path, bytes)?;
        set_modified(&path, SystemTime::now() - OLD)
    }

    fn folder(&self) -> WitnessFolder {
        WitnessFolder {
            source_root: self.root.clone(),
            write_folder: PathBuf::new(),
            data_dir: None,
            policy: None,
        }
    }

    fn baseline(&self, limits: WitnessLimits) -> Result<Baseline> {
        Baseline::take(self.folder(), limits, SystemTime::now())
    }
}

fn set_modified(path: &Path, time: SystemTime) -> Result<()> {
    fs::File::options()
        .write(true)
        .open(path)?
        .set_times(fs::FileTimes::new().set_modified(time))?;
    Ok(())
}

fn background(baseline: Baseline) -> Result<Baseline> {
    let shared = Mutex::new(baseline);
    Baseline::hash_in_background(&shared, &AtomicBool::new(false), &|| true)?;
    shared.into_inner().map_err(|_| anyhow::anyhow!("poisoned"))
}

fn change(
    path: &str,
    change: WorkspaceChangeKind,
    before: Option<&[u8]>,
    after: Option<&[u8]>,
    lines: Option<(u32, u32)>,
) -> Change {
    Change {
        path: path.into(),
        change,
        sensitive: false,
        before_sha256: before.and_then(sha),
        before_unavailable: None,
        after_sha256: after.and_then(sha),
        lines: lines.map(|(added, removed)| LineCounts { added, removed }),
    }
}

#[test]
fn witness_reports_added_modified_removed_and_renamed_files() -> Result<()> {
    let f = Fixture::new()?;
    f.old("a.txt", b"one\ntwo\nthree\n")?;
    f.old("keep.txt", b"keep\n")?;
    f.old("c.txt", b"gone\n")?;
    f.old("r.txt", b"rename me\n")?;
    let mut baseline = background(f.baseline(WitnessLimits::default())?)?;
    fs::write(f.root.join("a.txt"), b"one\nTWO\nthree\nfour\n")?;
    fs::write(f.root.join("d.txt"), b"new\nfile\n")?;
    fs::remove_file(f.root.join("c.txt"))?;
    fs::rename(f.root.join("r.txt"), f.root.join("s.txt"))?;
    let settled = baseline.settle()?;
    use WorkspaceChangeKind::*;
    assert_eq!(
        settled.changes,
        vec![
            change(
                "a.txt",
                Modified,
                Some(b"one\ntwo\nthree\n"),
                Some(b"one\nTWO\nthree\nfour\n"),
                Some((2, 1)),
            ),
            change("c.txt", Removed, Some(b"gone\n"), None, Some((0, 1))),
            change("d.txt", Added, None, Some(b"new\nfile\n"), Some((2, 0))),
            change("r.txt", Removed, Some(b"rename me\n"), None, Some((0, 1))),
            change("s.txt", Added, None, Some(b"rename me\n"), Some((1, 0))),
        ]
    );
    assert_eq!(
        (
            settled.added,
            settled.modified,
            settled.removed,
            settled.unlisted
        ),
        (2, 1, 2, 0)
    );
    assert!(settled.limits.is_empty(), "{:?}", settled.limits);
    Ok(())
}

#[test]
fn witness_ignores_build_dependency_and_gitignored_folders() -> Result<()> {
    let f = Fixture::new()?;
    f.old(".gitignore", b"dist/\n")?;
    f.old("target/debug/out.txt", b"1")?;
    f.old("node_modules/pkg/index.js", b"1")?;
    f.old("dist/bundle.js", b"1")?;
    f.old("src/lib.rs", b"fn a() {}\n")?;
    let mut baseline = background(f.baseline(WitnessLimits::default())?)?;
    for path in [
        "target/debug/out.txt",
        "node_modules/pkg/index.js",
        "dist/bundle.js",
    ] {
        fs::write(f.root.join(path), b"changed")?;
    }
    fs::write(f.root.join("target/new.txt"), b"x")?;
    let settled = baseline.settle()?;
    assert_eq!(settled.changes, Vec::new());
    // target, node_modules and dist are each pruned once.
    assert_eq!(settled.ignored, 3);
    assert!(settled.limits.is_empty());
    Ok(())
}

#[test]
fn witness_detects_a_same_size_edit_that_keeps_its_timestamp() -> Result<()> {
    let f = Fixture::new()?;
    let started = SystemTime::now();
    fs::write(f.root.join("hot.txt"), b"abcd\n")?;
    // A coarse file system rounds both writes to the same second.
    let coarse = started - Duration::from_millis(500);
    set_modified(&f.root.join("hot.txt"), coarse)?;
    f.old("cold.txt", b"same\n")?;
    let mut baseline = background(Baseline::take(
        f.folder(),
        WitnessLimits::default(),
        started,
    )?)?;
    fs::write(f.root.join("hot.txt"), b"wxyz\n")?;
    set_modified(&f.root.join("hot.txt"), coarse)?;
    let settled = baseline.settle()?;
    assert_eq!(
        settled.changes,
        vec![change(
            "hot.txt",
            WorkspaceChangeKind::Modified,
            Some(b"abcd\n"),
            Some(b"wxyz\n"),
            Some((1, 1)),
        )]
    );
    assert!(settled.limits.is_empty());
    Ok(())
}

#[test]
fn witness_never_follows_a_link_out_of_the_root() -> Result<()> {
    let f = Fixture::new()?;
    let outside = f.root.parent().unwrap().join("outside");
    fs::create_dir(&outside)?;
    fs::write(outside.join("secret.txt"), b"before")?;
    f.old("inside.txt", b"in\n")?;
    let link = f.root.join("link");
    #[cfg(unix)]
    std::os::unix::fs::symlink(&outside, &link)?;
    #[cfg(windows)]
    {
        // A junction needs no symlink privilege.
        let status = std::process::Command::new("cmd")
            .args(["/C", "mklink", "/J"])
            .arg(&link)
            .arg(&outside)
            .stdout(std::process::Stdio::null())
            .status()?;
        anyhow::ensure!(status.success(), "junction creation failed");
    }
    let mut baseline = background(f.baseline(WitnessLimits::default())?)?;
    fs::write(outside.join("secret.txt"), b"after!")?;
    fs::write(outside.join("added.txt"), b"x")?;
    let settled = baseline.settle()?;
    assert_eq!(settled.changes, Vec::new());
    assert_eq!(settled.links_not_followed, 1);
    Ok(())
}

#[test]
fn witness_discloses_file_row_and_hash_budgets() -> Result<()> {
    let f = Fixture::new()?;
    f.old("a.txt", b"a\n")?;
    f.old("b.txt", b"b\n")?;
    f.old("c.txt", b"c\n")?;
    // File budget: the walk stops after two files.
    let mut limited = background(f.baseline(WitnessLimits {
        files: 2,
        ..WitnessLimits::default()
    })?)?;
    fs::write(f.root.join("d.txt"), b"d\n")?;
    let settled = limited.settle()?;
    assert!(settled.limits.contains(&CoverageLimit::Files));
    // The settlement walk has the same budget, so the new file is unseen;
    // the coverage limit is the disclosure.
    assert_eq!(settled.changes, Vec::new());

    // Row budget: two additions, one row.
    let g = Fixture::new()?;
    let mut rows = background(g.baseline(WitnessLimits {
        rows: 1,
        ..WitnessLimits::default()
    })?)?;
    fs::write(g.root.join("x.txt"), b"x\n")?;
    fs::write(g.root.join("y.txt"), b"y\n")?;
    let settled = rows.settle()?;
    assert_eq!(settled.changes.len(), 1);
    assert_eq!((settled.added, settled.unlisted), (2, 1));
    assert_eq!(
        settled.limits.iter().copied().collect::<Vec<_>>(),
        vec![CoverageLimit::Rows]
    );

    // Hash budget: the before hash is withheld with its reason.
    let h = Fixture::new()?;
    h.old("big.txt", b"0123456789\n")?;
    let mut hashed = background(h.baseline(WitnessLimits {
        before_bytes: 4,
        ..WitnessLimits::default()
    })?)?;
    fs::write(h.root.join("big.txt"), b"changed\n")?;
    let settled = hashed.settle()?;
    assert_eq!(
        settled.changes,
        vec![Change {
            before_unavailable: Some(BeforeUnavailable::Budget),
            ..change(
                "big.txt",
                WorkspaceChangeKind::Modified,
                None,
                Some(b"changed\n"),
                None,
            )
        }]
    );
    Ok(())
}

#[test]
fn witness_reports_a_file_changed_before_the_background_hash() -> Result<()> {
    let f = Fixture::new()?;
    f.old("early.txt", b"first\n")?;
    let baseline = f.baseline(WitnessLimits::default())?;
    // The agent edits before the background hasher reaches the file.
    fs::write(f.root.join("early.txt"), b"second!\n")?;
    let mut baseline = background(baseline)?;
    let settled = baseline.settle()?;
    assert_eq!(
        settled.changes,
        vec![Change {
            before_unavailable: Some(BeforeUnavailable::ChangedBeforeHashed),
            ..change(
                "early.txt",
                WorkspaceChangeKind::Modified,
                None,
                Some(b"second!\n"),
                None,
            )
        }]
    );
    Ok(())
}

#[test]
fn witness_stopped_hasher_reports_the_budget_reason() -> Result<()> {
    let f = Fixture::new()?;
    f.old("slow.txt", b"one\n")?;
    let shared = Mutex::new(f.baseline(WitnessLimits::default())?);
    // Settlement arrives first: the hasher stops before any file.
    Baseline::hash_in_background(&shared, &AtomicBool::new(true), &|| true)?;
    let mut baseline = shared.into_inner().unwrap();
    fs::write(f.root.join("slow.txt"), b"two!\n")?;
    let settled = baseline.settle()?;
    assert_eq!(
        settled.changes[0].before_unavailable,
        Some(BeforeUnavailable::Budget)
    );
    Ok(())
}

#[test]
fn witness_keeps_only_path_and_kind_for_sensitive_files() -> Result<()> {
    let f = Fixture::new()?;
    f.old(".env", b"TOKEN=one\n")?;
    f.old("certs/server.pem", b"pem\n")?;
    let mut baseline = background(f.baseline(WitnessLimits::default())?)?;
    fs::write(f.root.join(".env"), b"TOKEN=two2\n")?;
    fs::write(f.root.join("id_rsa"), b"key\n")?;
    fs::remove_file(f.root.join("certs/server.pem"))?;
    let settled = baseline.settle()?;
    let bare = |path: &str, kind| Change {
        path: path.into(),
        change: kind,
        sensitive: true,
        before_sha256: None,
        before_unavailable: None,
        after_sha256: None,
        lines: None,
    };
    assert_eq!(
        settled.changes,
        vec![
            bare(".env", WorkspaceChangeKind::Modified),
            bare("certs/server.pem", WorkspaceChangeKind::Removed),
            bare("id_rsa", WorkspaceChangeKind::Added),
        ]
    );
    Ok(())
}

fn listing(root: &Path) -> Result<Vec<String>> {
    let mut names = fs::read_dir(root)?
        .map(|entry| Ok(entry?.file_name().to_string_lossy().into_owned()))
        .collect::<Result<Vec<_>>>()?;
    names.sort();
    Ok(names)
}

#[test]
fn witness_reports_case_and_unicode_renames_by_their_stored_spelling() -> Result<()> {
    let nfc = "caf\u{e9}.txt";
    let nfd = "cafe\u{301}.txt";
    let f = Fixture::new()?;
    f.old("Readme.md", b"read\n")?;
    f.old(nfc, b"menu\n")?;
    let mut baseline = background(f.baseline(WitnessLimits::default())?)?;
    fs::rename(f.root.join("Readme.md"), f.root.join("README.md"))?;
    fs::rename(f.root.join(nfc), f.root.join(nfd))?;
    // The expectation comes from the file system's own listing, so it holds
    // for case-sensitive, case-insensitive and normalizing volumes alike.
    let names = listing(&f.root)?;
    let mut expected = Vec::new();
    for (old, new, bytes) in [("Readme.md", "README.md", b"read\n"), (nfc, nfd, b"menu\n")] {
        let stored_new = names.iter().any(|name| name == new);
        let stored_old = names.iter().any(|name| name == old);
        if stored_new && !stored_old {
            expected.push(change(
                new,
                WorkspaceChangeKind::Added,
                None,
                Some(bytes),
                Some((1, 0)),
            ));
            expected.push(change(
                old,
                WorkspaceChangeKind::Removed,
                Some(bytes),
                None,
                Some((0, 1)),
            ));
        }
    }
    expected.sort_by(|left, right| {
        left.path
            .cmp(&right.path)
            .then(left.change.cmp(&right.change))
    });
    let settled = baseline.settle()?;
    assert_eq!(settled.changes, expected);
    Ok(())
}

#[test]
fn witness_keeps_case_distinct_files_apart_on_case_sensitive_volumes() -> Result<()> {
    let f = Fixture::new()?;
    f.old("A.rs", b"upper\n")?;
    fs::write(f.root.join("a.rs"), b"lower\n")?;
    set_modified(&f.root.join("a.rs"), SystemTime::now() - OLD)?;
    let distinct = listing(&f.root)?.len() == 2;
    let mut baseline = background(f.baseline(WitnessLimits::default())?)?;
    fs::write(f.root.join("a.rs"), b"lower2\n")?;
    let settled = baseline.settle()?;
    if distinct {
        // Linux: two files; only the lower-case one changed.
        assert_eq!(
            settled.changes,
            vec![change(
                "a.rs",
                WorkspaceChangeKind::Modified,
                Some(b"lower\n"),
                Some(b"lower2\n"),
                Some((1, 1)),
            )]
        );
    } else {
        // A case-insensitive volume holds one file under its first spelling.
        assert_eq!(settled.changes.len(), 1);
        assert_eq!(settled.changes[0].path, "A.rs");
    }
    Ok(())
}

#[test]
fn witness_observes_only_the_write_folder() -> Result<()> {
    let f = Fixture::new()?;
    f.old("crates/foo/src/lib.rs", b"a\n")?;
    f.old("crates/bar/src/lib.rs", b"b\n")?;
    let mut folder = f.folder();
    folder.write_folder = PathBuf::from("crates").join("foo");
    let mut baseline = background(Baseline::take(
        folder,
        WitnessLimits::default(),
        SystemTime::now(),
    )?)?;
    fs::write(f.root.join("crates/foo/src/lib.rs"), b"a2\n")?;
    fs::write(f.root.join("crates/bar/src/lib.rs"), b"b2\n")?;
    let settled = baseline.settle()?;
    assert_eq!(
        settled.changes,
        vec![change(
            "crates/foo/src/lib.rs",
            WorkspaceChangeKind::Modified,
            Some(b"a\n"),
            Some(b"a2\n"),
            Some((1, 1)),
        )]
    );
    Ok(())
}

#[test]
fn line_counts_follow_the_shortest_edit_script() {
    let lines = |text: &str| line_hashes(text);
    let counts = |a: &str, b: &str| line_counts(&lines(a), &lines(b), 10_000);
    assert_eq!(
        counts("a\nb\nc\n", "a\nb\nc\n"),
        Some(LineCounts {
            added: 0,
            removed: 0
        })
    );
    assert_eq!(
        counts("a\nb\nc\n", "a\nc\n"),
        Some(LineCounts {
            added: 0,
            removed: 1
        })
    );
    assert_eq!(
        counts("a\nc\n", "a\nb\nc\n"),
        Some(LineCounts {
            added: 1,
            removed: 0
        })
    );
    assert_eq!(
        counts("a\nb\nc\n", "x\ny\n"),
        Some(LineCounts {
            added: 2,
            removed: 3
        })
    );
    // A moved line counts as one removal and one addition.
    assert_eq!(
        counts("a\nb\nc\n", "b\nc\na\n"),
        Some(LineCounts {
            added: 1,
            removed: 1
        })
    );
    // CRLF and LF lines compare equal.
    assert_eq!(
        counts("a\r\nb\r\n", "a\nb\n"),
        Some(LineCounts {
            added: 0,
            removed: 0
        })
    );
    // Distance above the cap yields no count.
    assert_eq!(
        line_counts(&lines("a\nb\nc\n"), &lines("x\ny\nz\n"), 2),
        None
    );
}

/// A directory link: a junction on Windows (no symlink privilege needed),
/// a symbolic link elsewhere.
fn link_directory(link: &Path, target: &Path) -> Result<()> {
    #[cfg(unix)]
    std::os::unix::fs::symlink(target, link)?;
    #[cfg(windows)]
    {
        let status = std::process::Command::new("cmd")
            .args(["/C", "mklink", "/J"])
            .arg(link)
            .arg(target)
            .stdout(std::process::Stdio::null())
            .status()?;
        anyhow::ensure!(status.success(), "junction creation failed");
    }
    Ok(())
}

fn removed(path: &str, before: &[u8]) -> Change {
    change(
        path,
        WorkspaceChangeKind::Removed,
        Some(before),
        None,
        Some((0, 1)),
    )
}

#[test]
fn witness_reports_a_file_replaced_by_a_directory_as_removed() -> Result<()> {
    let f = Fixture::new()?;
    f.old("x.txt", b"file\n")?;
    let mut baseline = background(f.baseline(WitnessLimits::default())?)?;
    fs::remove_file(f.root.join("x.txt"))?;
    fs::create_dir(f.root.join("x.txt"))?;
    let settled = baseline.settle()?;
    assert_eq!(settled.changes, vec![removed("x.txt", b"file\n")]);
    assert_eq!((settled.removed, settled.ignored), (1, 0));
    assert!(settled.limits.is_empty(), "{:?}", settled.limits);
    Ok(())
}

#[test]
fn witness_reports_a_file_replaced_by_a_link_as_removed_without_following_it() -> Result<()> {
    let f = Fixture::new()?;
    let outside = f.root.parent().unwrap().join("outside-file");
    fs::create_dir(&outside)?;
    fs::write(outside.join("payload.txt"), b"outside")?;
    f.old("y.txt", b"file\n")?;
    let mut baseline = background(f.baseline(WitnessLimits::default())?)?;
    fs::remove_file(f.root.join("y.txt"))?;
    #[cfg(unix)]
    std::os::unix::fs::symlink(outside.join("payload.txt"), f.root.join("y.txt"))?;
    #[cfg(windows)]
    link_directory(&f.root.join("y.txt"), &outside)?;
    let settled = baseline.settle()?;
    assert_eq!(settled.changes, vec![removed("y.txt", b"file\n")]);
    assert_eq!((settled.removed, settled.links_not_followed), (1, 1));
    assert!(settled.limits.is_empty(), "{:?}", settled.limits);
    Ok(())
}

#[test]
fn witness_reports_files_under_a_folder_replaced_by_a_link_as_removed() -> Result<()> {
    let f = Fixture::new()?;
    let outside = f.root.parent().unwrap().join("outside-folder");
    fs::create_dir(&outside)?;
    // The link target holds a file with the same name, which must not count.
    fs::write(outside.join("a.txt"), b"inside\n")?;
    f.old("sub/a.txt", b"inside\n")?;
    let mut baseline = background(f.baseline(WitnessLimits::default())?)?;
    fs::remove_dir_all(f.root.join("sub"))?;
    link_directory(&f.root.join("sub"), &outside)?;
    let settled = baseline.settle()?;
    assert_eq!(settled.changes, vec![removed("sub/a.txt", b"inside\n")]);
    assert_eq!((settled.removed, settled.links_not_followed), (1, 1));
    assert!(settled.limits.is_empty(), "{:?}", settled.limits);
    Ok(())
}

/// Holds a file so that no other open can read it, while its metadata
/// stays visible. The witness must still report it, because it never reads
/// a privacy-excluded file.
struct Unreadable {
    #[cfg(windows)]
    _held: fs::File,
    #[cfg(unix)]
    path: PathBuf,
}

impl Unreadable {
    fn hold(path: &Path) -> Result<Self> {
        #[cfg(windows)]
        {
            use std::os::windows::fs::OpenOptionsExt;
            let held = fs::OpenOptions::new().read(true).share_mode(0).open(path)?;
            anyhow::ensure!(fs::read(path).is_err(), "exclusive hold failed");
            Ok(Self { _held: held })
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(path, fs::Permissions::from_mode(0o000))?;
            Ok(Self { path: path.into() })
        }
    }
}

#[cfg(unix)]
impl Drop for Unreadable {
    fn drop(&mut self) {
        use std::os::unix::fs::PermissionsExt;
        let _ = fs::set_permissions(&self.path, fs::Permissions::from_mode(0o600));
    }
}

#[test]
fn witness_never_reads_privacy_excluded_files() -> Result<()> {
    let f = Fixture::new()?;
    let started = SystemTime::now();
    // A hot sensitive file would otherwise be hashed before launch.
    fs::write(f.root.join(".env"), b"TOKEN=one\n")?;
    f.old("certs/server.key", b"key\n")?;
    let hot = Unreadable::hold(&f.root.join(".env"))?;
    let mut baseline = background(Baseline::take(
        f.folder(),
        WitnessLimits::default(),
        started,
    )?)?;
    drop(hot);
    fs::write(f.root.join("certs/server.key"), b"rotated key\n")?;
    let _key = Unreadable::hold(&f.root.join("certs/server.key"))?;
    let settled = baseline.settle()?;
    assert_eq!(
        settled.changes,
        vec![Change {
            path: "certs/server.key".into(),
            change: WorkspaceChangeKind::Modified,
            sensitive: true,
            before_sha256: None,
            before_unavailable: None,
            after_sha256: None,
            lines: None,
        }]
    );
    // Neither file was opened, so nothing was unreadable. The hot .env kept
    // its stat and cannot be decided without reading: it is unlisted.
    assert_eq!((settled.unreadable, settled.unlisted), (0, 1));
    Ok(())
}

#[test]
fn witness_hasher_yields_while_not_admitted_and_reports_the_budget() -> Result<()> {
    let f = Fixture::new()?;
    f.old("wait.txt", b"one\n")?;
    let shared = Mutex::new(f.baseline(WitnessLimits::default())?);
    let stop = AtomicBool::new(false);
    let asked = std::sync::atomic::AtomicUsize::new(0);
    // The resource owner refuses; settlement then stops the hasher.
    let refused = || {
        if asked.fetch_add(1, Ordering::AcqRel) >= 2 {
            stop.store(true, Ordering::Release);
        }
        false
    };
    Baseline::hash_in_background(&shared, &stop, &refused)?;
    assert!(asked.load(Ordering::Acquire) >= 3);
    let mut baseline = shared.into_inner().unwrap();
    fs::write(f.root.join("wait.txt"), b"two!\n")?;
    let settled = baseline.settle()?;
    assert_eq!(
        settled.changes[0].before_unavailable,
        Some(BeforeUnavailable::Budget)
    );
    Ok(())
}
