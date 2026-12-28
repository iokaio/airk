// SPDX-License-Identifier: Apache-2.0
//! Feedback #31 at the level of files: real folders are renamed, replaced and
//! exchanged, and nothing of an excluded one may be named or read.
use super::{
    hook::{Step, with},
    *,
};
use crate::{
    ExtractionExecution, ScanLimits,
    adapters::profile::ExtractionPolicy,
    folder_size::{SizeRequest, SizeRoot, measure},
    generated_files::SourceRules,
    inventory::{InventoryLimits, InventoryPolicy, scan_roots_with_source_policy},
    source_read,
};
use airk_core::{
    Snapshot,
    identity::{Incarnation, Sha256Digest},
    index_catalog::{CatalogRevision, IndexId, PathScope, SourceRootId},
    size_exclusions::AllowedSize,
    source_policy::{DenyReason, DenyRule, POLICY_SCHEMA, SourcePolicy, SourceRoot},
    verification::SourceCheckState,
};
use std::{
    cell::{Cell, RefCell},
    collections::BTreeMap,
    fs,
    rc::Rc,
    time::{Duration, Instant},
};

const SECRET: &str = "pelicanledger";

fn rule_id(number: usize) -> DenyId {
    DenyId::from_identity(Incarnation::from_bytes([number as u8 + 10; 16]))
}

struct Tree {
    owner: tempfile::TempDir,
    root: PathBuf,
    data: PathBuf,
    policy: SourcePolicy,
}

fn write(root: &Path, path: &str, text: &str) -> Result<()> {
    let path = root.join(path);
    fs::create_dir_all(path.parent().expect("a fixture file has a folder"))?;
    Ok(fs::write(path, text)?)
}

impl Tree {
    /// `secret` holds two memos, a PDF and an ignore file that no parser takes.
    /// `open` holds files with the same names. `excluded` are the exclusions.
    fn new(excluded: &[&str]) -> Result<Self> {
        let owner = tempfile::tempdir()?;
        let root = owner.path().canonicalize()?.join("source");
        let data = owner.path().canonicalize()?.join("data");
        fs::create_dir(&data)?;
        for (folder, text) in [("secret", SECRET), ("open", "open")] {
            write(&root, &format!("{folder}/1.md"), text)?;
            write(&root, &format!("{folder}/2.md"), text)?;
            write(&root, &format!("{folder}/inner/3.md"), text)?;
        }
        write(&root, "secret/plan.pdf", SECRET)?;
        write(&root, "secret/.airkignore", "\0")?;
        write(&root, "zz.md", "last")?;
        let id = SourceRootId::from_identity(Incarnation::from_bytes([1; 16]));
        let denies = excluded.iter().enumerate().map(|(number, path)| DenyRule {
            source_root_id: id,
            kind: PathScope::Subtree,
            path: (*path).into(),
            rule_id: rule_id(number),
            reason: DenyReason::Trim,
            created_epoch: CatalogRevision::INITIAL,
            size: None,
        });
        let policy = SourcePolicy {
            schema: POLICY_SCHEMA.into(),
            index_id: IndexId::from_identity(Incarnation::from_bytes([2; 16])),
            owner_binding: Sha256Digest::from_bytes([3; 32]),
            namespace: "collections-1.4".into(),
            collection: "fixture".into(),
            epoch: CatalogRevision::INITIAL,
            roots: vec![SourceRoot {
                id,
                canonical_path: root.to_str().expect("UTF-8 fixture").into(),
                aliases: vec![],
                owner: true,
            }],
            positive_includes: None,
            denies: denies.collect(),
            generated_files: None,
        };
        policy.validate()?;
        Ok(Self {
            owner,
            root,
            data,
            policy,
        })
    }

    fn rules(&self) -> Vec<Followed> {
        let denies = self.policy.denies.iter();
        denies
            .map(|rule| Followed {
                rule_id: rule.rule_id,
                source: self.root.clone(),
                path: rule.path.clone(),
            })
            .collect()
    }

    /// What the exclusions remember if every folder lies at its path now.
    fn known(&self) -> Result<Vec<Remembered>> {
        let mut known = Vec::new();
        for rule in self.rules() {
            if let Some(folder) = self.identity(&rule.path)? {
                known.push(Remembered {
                    rule_id: rule.rule_id,
                    source: self.root.clone(),
                    folder,
                });
            }
        }
        Ok(known)
    }

    fn folders(&self) -> Result<RememberedFolders> {
        Ok(RememberedFolders::known(self.rules(), self.known()?))
    }

    fn identity(&self, path: &str) -> Result<Option<FolderIdentity>> {
        match FolderIdentity::of(&self.root.join(path)) {
            Err(error) if is_gone(&error) => Ok(None),
            other => other,
        }
    }

    fn rename(&self, from: &str, to: &str) -> Result<()> {
        Ok(fs::rename(self.root.join(from), self.root.join(to))?)
    }

    fn scan(&self, remembered: &RememberedFolders) -> Result<Snapshot> {
        self.scan_after(
            remembered,
            &Snapshot::empty(self.root.to_string_lossy().into_owned()),
        )
    }

    fn scan_after(&self, remembered: &RememberedFolders, previous: &Snapshot) -> Result<Snapshot> {
        let (snapshot, report, observation) = crate::scan_payloads_with_execution_source_policy(
            &self.root,
            &self.data,
            previous,
            &BTreeMap::new(),
            ScanLimits::default(),
            &ExtractionPolicy {
                retained_profile: None,
                legacy_fallback_detail: None,
                detail: None,
                version: 1,
                rules: vec![],
            },
            false,
            ExtractionExecution::default(),
            None,
            self.source_rules(remembered),
            |_| Ok(None),
            |_, artifact, _, _| Ok(artifact.clone()),
        )?;
        for told in [format!("{report:?}"), format!("{observation:?}")] {
            assert!(!told.contains("plan.pdf"), "{told}");
        }
        assert!(!serde_json::to_string(&snapshot)?.contains(SECRET));
        Ok(snapshot)
    }

    fn source_rules(&self, remembered: &RememberedFolders) -> SourceRules<'_> {
        SourceRules {
            policy: Some(&self.policy),
            generated_files: None,
            remembered: remembered.clone(),
        }
    }

    fn found(&self, remembered: &RememberedFolders) -> Result<Vec<String>> {
        Ok(self.scan(remembered)?.artifacts.into_keys().collect())
    }
}

const OPEN: [&str; 4] = ["open/1.md", "open/2.md", "open/inner/3.md", "zz.md"];

fn places(folders: &RememberedFolders) -> Vec<Option<String>> {
    folders.places().into_iter().map(|met| met.path).collect()
}

fn owned(places: &[Option<&str>]) -> Vec<Option<String>> {
    places.iter().map(|place| place.map(Into::into)).collect()
}

struct Case {
    name: &'static str,
    excluded: &'static [&'static str],
    change: fn(&Tree) -> Result<()>,
    /// Beside the open files.
    found: &'static [&'static str],
    /// Where the remembered folders are, in the order of the exclusions.
    places: &'static [Option<&'static str>],
}

/// The names under which an excluded folder can lie. The coverage check and the
/// size measurement leave out the same files as the scan, and none of the three
/// opens anything in the folder, not even its ignore file.
#[test]
fn an_excluded_folder_stays_out_under_every_name() -> Result<()> {
    let cases = [
        Case {
            name: "at its path",
            excluded: &["secret"],
            change: |_| Ok(()),
            found: &[],
            places: &[Some("secret")],
        },
        Case {
            name: "renamed",
            excluded: &["secret"],
            change: |tree| tree.rename("secret", "renamed"),
            found: &[],
            places: &[Some("renamed")],
        },
        Case {
            name: "moved",
            excluded: &["secret"],
            change: |tree| tree.rename("secret", "open/inner/secret"),
            found: &[],
            places: &[Some("open/inner/secret")],
        },
        Case {
            name: "the folder around it renamed",
            excluded: &["secret/inner"],
            change: |tree| {
                fs::remove_file(tree.root.join("secret/.airkignore"))?;
                fs::remove_file(tree.root.join("secret/plan.pdf"))?;
                for name in ["1.md", "2.md"] {
                    fs::write(tree.root.join("secret").join(name), "not excluded")?;
                }
                tree.rename("secret", "around")
            },
            found: &["around/1.md", "around/2.md"],
            places: &[Some("around/inner")],
        },
        Case {
            name: "one excluded folder in another, both moved apart",
            excluded: &["secret", "secret/inner"],
            change: |tree| {
                tree.rename("secret/inner", "alone")?;
                tree.rename("secret", "renamed")
            },
            found: &[],
            places: &[Some("renamed"), Some("alone")],
        },
        Case {
            name: "deleted",
            excluded: &["secret"],
            change: |tree| Ok(fs::remove_dir_all(tree.root.join("secret"))?),
            found: &[],
            places: &[None],
        },
        Case {
            name: "a new folder with another name after a deletion",
            excluded: &["secret"],
            change: |tree| {
                // ext4 can give the new folder the number and the creation time of
                // the deleted one. It cannot while the deleted one is open.
                #[cfg(target_os = "linux")]
                let deleted = File::open(tree.root.join("secret"))?;
                #[cfg(target_os = "linux")]
                assert_eq!(
                    tree.identity("secret")?,
                    Some(FolderIdentity::of_opened(&deleted)?)
                );
                fs::remove_dir_all(tree.root.join("secret"))?;
                write(&tree.root, "fresh/new.md", "new")?;
                #[cfg(target_os = "linux")]
                {
                    use std::os::unix::fs::MetadataExt;
                    let number = |folder: fs::Metadata| (folder.dev(), folder.ino());
                    assert_ne!(
                        number(deleted.metadata()?),
                        number(fs::metadata(tree.root.join("fresh"))?),
                        "the new folder is not another one"
                    );
                }
                Ok(())
            },
            found: &["fresh/new.md"],
            places: &[None],
        },
        Case {
            name: "a copy is a new folder",
            excluded: &["secret"],
            change: |tree| write(&tree.root, "copy/1.md", "copied"),
            found: &["copy/1.md"],
            places: &[Some("secret")],
        },
    ];
    for case in cases {
        let tree = Tree::new(case.excluded)?;
        let known = tree.known()?;
        let folders = || RememberedFolders::known(tree.rules(), known.clone());
        (case.change)(&tree)?;
        let opened = Rc::new(RefCell::new(Vec::new()));
        let seen = opened.clone();
        let root = tree.root.clone();
        let hook = move |step, path: &Path| {
            if step == Step::Open
                && let Ok(path) = path.strip_prefix(&root)
            {
                let path = path.to_string_lossy().replace('\\', "/");
                seen.borrow_mut().push(path);
            }
        };
        let mut expected: Vec<_> = OPEN.iter().chain(case.found).copied().collect();
        expected.sort_unstable();
        let (scan, inventory, size) = with(hook, || -> Result<_> {
            let scan = folders();
            let found = tree.found(&scan)?;
            let inventory = scan_roots_with_source_policy(
                &tree.root,
                &tree.data,
                &Snapshot::empty(tree.root.to_string_lossy().into_owned()),
                &BTreeMap::new(),
                None,
                InventoryLimits::default(),
                InventoryPolicy {
                    scan_limits: ScanLimits::default(),
                    source_rules: tree.source_rules(&folders()),
                    checkpoint: &|| Ok(()),
                },
            )?;
            let size = measure(
                &SizeRequest {
                    roots: &[SizeRoot {
                        path: tree.root.clone(),
                        alias: None,
                    }],
                    data_dir: &tree.data,
                    source_rules: tree.source_rules(&folders()),
                    file_bytes: crate::MAX_FILE_BYTES as u64,
                    allowed: AllowedSize {
                        source_bytes: 1,
                        files: 1,
                        extracted_bytes: 1,
                    },
                    entries: 1000,
                    deadline: std::time::Instant::now() + std::time::Duration::from_secs(120),
                },
                &|_| Ok(()),
            )?;
            Ok(((scan, found), inventory, size))
        })?;
        assert_eq!(scan.1, expected, "{}", case.name);
        assert_eq!(places(&scan.0), owned(case.places), "{}", case.name);
        assert!(scan.0.looked_everywhere(), "{}", case.name);
        let counted: Vec<_> = inventory.entries.keys().map(String::as_str).collect();
        assert_eq!(counted, expected, "{}", case.name);
        assert_eq!(
            size.folders.total().files,
            expected.len() as u64,
            "{}",
            case.name
        );
        for path in opened.borrow().iter() {
            for place in case.places.iter().flatten() {
                assert!(
                    !path.starts_with(&format!("{place}/")),
                    "{}: {path} was opened",
                    case.name
                );
            }
        }
    }
    Ok(())
}

/// ext4 can give a new folder the number and the creation time of a deleted one.
/// Nothing tells the two apart then, so the new folder stays out and nothing in it
/// is opened. Here the exclusion remembers the new folder itself, so the test
/// needs no such coincidence.
#[test]
fn a_new_folder_with_the_identity_of_the_excluded_one_stays_out() -> Result<()> {
    let tree = Tree::new(&["secret"])?;
    let mut known = tree.known()?;
    fs::remove_dir_all(tree.root.join("secret"))?;
    write(&tree.root, "fresh/new.md", "new")?;
    write(&tree.root, "fresh/inner/more.md", "new")?;
    // Its path does not keep it out.
    let mut everything = vec!["fresh/inner/more.md", "fresh/new.md"];
    everything.extend(OPEN);
    assert_eq!(tree.found(&RememberedFolders::none())?, everything);

    known[0].folder = tree.identity("fresh")?.expect("the new folder");
    let folders = RememberedFolders::known(tree.rules(), known);
    let opened = Rc::new(RefCell::new(Vec::new()));
    let seen = opened.clone();
    let hook = move |step, path: &Path| {
        if step == Step::Open {
            seen.borrow_mut().push(path.to_path_buf());
        }
    };
    assert_eq!(with(hook, || tree.found(&folders))?, OPEN);
    assert_eq!(places(&folders), owned(&[Some("fresh")]));
    assert!(folders.looked_everywhere());
    let opened = opened.borrow();
    assert!(opened.contains(&tree.root.join("open/1.md")), "{opened:?}");
    let fresh = tree.root.join("fresh");
    assert!(
        !opened.iter().any(|path| path.starts_with(&fresh)),
        "{opened:?}"
    );
    // A read that is given the path refuses the folder too.
    let read = |path: &str| crate::read_live_source(&tree.root, Path::new(path), 4096, &folders);
    let refused = read("fresh/new.md").map(drop).unwrap_err();
    assert!(refused.is::<ExcludedFolderMet>(), "{refused:#}");
    read("open/1.md").map(drop)
}

/// The next scan knows the files of the folder from before its exclusion, and it
/// does not keep them under the new name either.
#[test]
fn a_scan_after_a_rename_keeps_nothing_of_an_earlier_one() -> Result<()> {
    let tree = Tree::new(&["secret"])?;
    fs::remove_file(tree.root.join("secret/.airkignore"))?;
    fs::remove_file(tree.root.join("secret/plan.pdf"))?;
    for name in ["1.md", "2.md", "inner/3.md"] {
        fs::write(tree.root.join("secret").join(name), "harmless")?;
    }
    let folders = tree.folders()?;
    tree.rename("secret", "renamed")?;
    let before = tree.scan(&RememberedFolders::none())?;
    assert!(before.artifacts.contains_key("renamed/1.md"));
    let after = tree.scan_after(&folders, &before)?;
    assert_eq!(after.artifacts.into_keys().collect::<Vec<_>>(), OPEN);
    Ok(())
}

/// A new folder at the path is saved before the scan goes on, and it follows its
/// own renames then. Both folders stay out. Without room for it, the path still
/// covers it.
#[test]
fn a_new_folder_at_the_old_path_is_remembered_during_the_scan() -> Result<()> {
    for room in [true, false] {
        let tree = Tree::new(&["secret"])?;
        let known = tree.known()?;
        tree.rename("secret", "old")?;
        write(&tree.root, "secret/new.md", SECRET)?;
        let new = tree.identity("secret")?;
        let saved = Arc::new(Mutex::new(Vec::new()));
        let kept = saved.clone();
        let folders = RememberedFolders::new(
            tree.rules(),
            known,
            Box::new(move |rule, folder| {
                kept.lock().unwrap().push((rule, folder));
                Ok(room)
            }),
        );
        assert_eq!(tree.found(&folders)?, OPEN);
        let expected = [(rule_id(0), new.expect("the new folder"))];
        let first = if room { &expected[..] } else { &[] };
        assert_eq!(saved.lock().unwrap()[..1], expected);
        assert_eq!(
            places(&folders)[1..],
            owned(if room { &[Some("secret")] } else { &[] })
        );
        // Its folder has no name in the walk of the second scan.
        tree.rename("secret", "second")?;
        fs::remove_dir_all(tree.root.join("second"))?;
        assert_eq!(tree.found(&folders)?, OPEN);
        assert_eq!(saved.lock().unwrap()[..first.len()], *first);
    }
    Ok(())
}

/// If the record cannot be written, the scan ends before it reads anything more.
#[test]
fn a_folder_that_cannot_be_saved_ends_the_scan() -> Result<()> {
    let tree = Tree::new(&["secret"])?;
    let folders = RememberedFolders::new(
        tree.rules(),
        vec![],
        Box::new(|_, _| anyhow::bail!("the record is busy")),
    );
    let refused = tree.found(&folders).unwrap_err();
    assert!(format!("{refused:#}").contains("the record is busy"));
    Ok(())
}

/// A link or junction to the excluded folder is not followed.
#[test]
fn a_link_to_an_excluded_folder_leads_nowhere() -> Result<()> {
    let tree = Tree::new(&["secret"])?;
    let folders = tree.folders()?;
    tree.rename("secret", "renamed")?;
    let source = tree.owner.path().join("source");
    link_folder(&source.join("renamed"), &source.join("link"))?;
    assert_eq!(tree.found(&folders)?, OPEN);
    assert_eq!(places(&folders), owned(&[Some("renamed")]));
    Ok(())
}

/// A link or junction at the path of an exclusion is no folder. It is left out by
/// its path, and nothing about it is saved.
#[test]
fn a_link_at_the_path_of_an_exclusion_is_not_remembered() -> Result<()> {
    let tree = Tree::new(&["secret", "link"])?;
    let source = tree.owner.path().join("source");
    link_folder(&source.join("open"), &source.join("link"))?;
    assert_eq!(FolderIdentity::of(&source.join("link"))?, None);
    let saved = Arc::new(Mutex::new(0));
    let count = saved.clone();
    let folders = RememberedFolders::new(
        tree.rules(),
        tree.known()?,
        Box::new(move |_, _| {
            *count.lock().unwrap() += 1;
            Ok(true)
        }),
    );
    assert_eq!(tree.found(&folders)?, OPEN);
    assert_eq!(*saved.lock().unwrap(), 0);
    assert_eq!(places(&folders), owned(&[Some("secret")]));
    Ok(())
}

/// Where case makes no difference, a folder that only changed its case is still at
/// the path of its exclusion. Otherwise a restored source folder would pause the
/// updates although the folder is there.
#[cfg(any(windows, target_os = "macos"))]
#[test]
fn a_change_of_case_is_no_new_place() -> Result<()> {
    let tree = Tree::new(&["secret"])?;
    let folders = tree.folders()?;
    tree.rename("secret", "SECRET")?;
    assert_eq!(tree.found(&folders)?, OPEN);
    assert_eq!(places(&folders), owned(&[Some("secret")]));
    Ok(())
}

#[cfg(unix)]
fn link_folder(target: &Path, link: &Path) -> Result<()> {
    Ok(std::os::unix::fs::symlink(target, link)?)
}

#[cfg(windows)]
fn link_folder(target: &Path, link: &Path) -> Result<()> {
    let made = std::process::Command::new("cmd")
        .args(["/d", "/c", "mklink", "/j"])
        .args([link, target])
        .output()?;
    ensure!(made.status.success(), "no junction");
    Ok(())
}

/// The excluded folder takes the place of `open` at `take` and gives it back at
/// `back`. Each step is the first one at that path after the exchange before.
fn exchanged(
    tree: &Tree,
    take: (Step, &'static str),
    back: Option<(Step, &'static str)>,
) -> (impl FnMut(Step, &Path) + 'static, Rc<Cell<u8>>) {
    let root = tree.root.clone();
    let turns = Rc::new(Cell::new(0));
    let done = turns.clone();
    let hook = move |step, path: &Path| {
        let at = |wanted: (Step, &str)| step == wanted.0 && path == root.join(wanted.1);
        let swap = |pairs: [(&str, &str); 2]| {
            for (from, to) in pairs {
                fs::rename(root.join(from), root.join(to)).expect("the fixture can rename");
            }
        };
        if turns.get() == 0 && at(take) {
            swap([("open", "aside"), ("secret", "open")]);
            turns.set(1);
        } else if turns.get() == 1 && back.is_some_and(at) {
            swap([("open", "secret"), ("aside", "open")]);
            turns.set(2);
        }
    };
    (hook, done)
}

/// Between the walk's check and the read, the excluded folder takes the place of
/// an ordinary one with the same file names. The read holds the folder and asks
/// again, so the scan ends without a byte of it. The scan after it is in order.
#[test]
fn an_exchange_between_the_walk_and_the_read_ends_the_scan() -> Result<()> {
    for take in [
        (Step::Open, "open/1.md"),
        (Step::Open, "open/2.md"),
        (Step::Open, "open/inner/3.md"),
    ] {
        let tree = Tree::new(&["secret"])?;
        let folders = tree.folders()?;
        let (hook, turns) = exchanged(&tree, take, None);
        let refused = with(hook, || tree.scan(&folders)).unwrap_err();
        assert_eq!(turns.get(), 1, "{take:?}");
        assert!(refused.is::<ExcludedFolderMet>(), "{take:?}: {refused:#}");
        assert_eq!(
            tree.found(&folders)?,
            ["aside/1.md", "aside/2.md", "aside/inner/3.md", "zz.md"]
        );
        assert_eq!(places(&folders), owned(&[Some("open")]));
    }
    Ok(())
}

/// The same with both folders back at their places before the scan ends. The
/// names that the walk listed meanwhile are those of the excluded folder. None
/// of them may stand in a report, also not of a file that is never opened.
#[test]
fn an_exchange_that_is_undone_leaves_no_name_behind() -> Result<()> {
    for (take, back) in [
        ((Step::Walk, "open"), (Step::Open, "open/1.md")),
        ((Step::Open, "open/1.md"), (Step::Open, "open/2.md")),
        ((Step::Walk, "open/inner"), (Step::Open, "open/inner/3.md")),
    ] {
        let tree = Tree::new(&["secret"])?;
        let folders = tree.folders()?;
        write(&tree.root, "secret/only-there.md", SECRET)?;
        write(&tree.root, "secret/inner/only-there.md", SECRET)?;
        let (hook, turns) = exchanged(&tree, take, Some(back));
        let ended = with(hook, || tree.scan(&folders));
        assert!(turns.get() > 0, "{take:?}");
        if let Ok(snapshot) = &ended {
            let found: Vec<_> = snapshot.artifacts.keys().collect();
            assert!(
                found.iter().all(|path| !path.contains("only-there")),
                "{take:?}: {found:?}"
            );
            // It was not undone, so the excluded folder has the other name now.
            if turns.get() == 1 {
                let name = format!("{}/", take.1.trim_end_matches("/1.md"));
                assert!(
                    found.iter().all(|path| !path.starts_with(&name)),
                    "{take:?}: {found:?}"
                );
            }
        }
        // `scan` itself looked for the PDF and for the text in all it returned.
    }
    Ok(())
}

/// Every way to read a path below a source folder, with the old and the new path
/// of the excluded folder, and with the folder itself as the last part.
#[test]
fn no_reader_takes_anything_from_an_excluded_folder() -> Result<()> {
    type Reader = fn(&Tree, &RememberedFolders, &str) -> Result<()>;
    let readers: [(&str, Reader); 9] = [
        ("live source", |tree, folders, path| {
            crate::read_live_source(&tree.root, Path::new(path), 4096, folders).map(drop)
        }),
        ("import and settings file", |tree, folders, path| {
            crate::read_protected_path(&tree.root.join(path), 4096, false, folders).map(drop)
        }),
        ("bounded import", |tree, folders, path| {
            crate::semantic::read_bounded(&tree.root.join(path), 4096, folders).map(drop)
        }),
        ("administrative input", |tree, folders, path| {
            crate::capture_input(&tree.root.join(path), 4096, false, folders, &|_| Ok(())).map(drop)
        }),
        ("build input", |tree, folders, path| {
            let snapshot = Snapshot::empty(tree.root.to_string_lossy().into_owned());
            let inputs = [path.to_owned()];
            crate::semantic::prepare(&tree.root, &snapshot, "a", "1", &inputs, folders).map(drop)
        }),
        ("selected source", |tree, folders, path| {
            crate::read_selected_source_with_policy(
                &tree.root,
                &tree.data,
                path,
                Some(&tree.policy),
                folders,
            )
            .map(drop)
        }),
        ("size measurement", |tree, folders, path| {
            source_read::starts_as_text(&tree.root, &tree.root.join(path), 64, folders).map(drop)
        }),
        ("ignore file", |tree, folders, path| {
            crate::control_capture::strict_path(&tree.root.join(path), folders)?
                .read(4096, 4097)
                .map(drop)
        }),
        ("missing ignore file", |tree, folders, path| {
            let absent = tree.root.join(path).with_file_name(".gitignore");
            source_read::missing_protected_path(&absent, folders).map(drop)
        }),
    ];
    let tree = Tree::new(&["secret"])?;
    // The rule covers the old path by itself. These readers get no rule, so they
    // show that the folder is known there too.
    for path in ["secret", "open/deeper"] {
        let folders = tree.folders()?;
        let folders = if path == "secret" {
            folders
        } else {
            tree.rename("secret", path)?;
            folders
        };
        for (reader, read) in readers {
            for file in ["1.md", "inner/3.md"] {
                let refused = read(&tree, &folders, &format!("{path}/{file}")).unwrap_err();
                // Source selection leaves the file out before it is opened.
                assert!(
                    refused.is::<ExcludedFolderMet>() || reader == "selected source",
                    "{reader} {path}/{file}: {refused:#}"
                );
            }
            read(&tree, &folders, "open/1.md")
                .map_err(|error| error.context(format!("{reader} of an open file")))?;
        }
        assert!(!crate::may_stay(&tree.root.join(path), &folders));
        assert!(!crate::may_stay(
            &tree.root.join(path).join("inner"),
            &folders
        ));
        assert!(crate::may_stay(&tree.root.join("open"), &folders));
        assert!(!crate::may_stay(&tree.root.join("not there"), &folders));
        assert!(
            !source_read::stands(&tree.root.join(path).join("1.md"), &folders).unwrap_or(false)
        );
        let git = crate::read_git_marker(&tree.root.join(path), Path::new(".git"), &folders);
        assert!(git.unwrap_err().is::<ExcludedFolderMet>());
        let check = crate::verify_saved_source(
            &tree.root,
            Path::new(&format!("{path}/1.md")),
            &folders,
            Sha256Digest::from_bytes([0; 32]),
            4096,
            Instant::now() + Duration::from_secs(30),
            &|| false,
        );
        assert_eq!(check.state, SourceCheckState::OutOfScope);
        assert_eq!((check.bytes_read, check.observed_hash), (0, None));
        if path != "secret" {
            tree.rename(path, "secret")?;
        }
    }
    Ok(())
}

/// If the remembered folders cannot be read, nothing is walked or read. That is
/// not the same as an index without them.
#[test]
fn unknown_folders_stop_every_walk_and_read() -> Result<()> {
    let tree = Tree::new(&["secret"])?;
    let unknown = RememberedFolders::unknown();
    assert!(unknown.any());
    assert!(tree.scan(&unknown).is_err());
    let read = crate::read_live_source(&tree.root, Path::new("open/1.md"), 4096, &unknown);
    assert!(read.unwrap_err().is::<FoldersUnknown>());
    assert!(!crate::may_stay(&tree.root.join("open"), &unknown));
    assert_eq!(tree.found(&RememberedFolders::none())?, OPEN);
    Ok(())
}

/// A file or a folder that got the number of a remembered folder on another
/// volume, or a file with its number, is not the folder.
#[test]
fn only_the_folder_itself_is_refused() -> Result<()> {
    let tree = Tree::new(&["secret"])?;
    let mut known = tree.known()?;
    let open = tree.identity("open")?.expect("the open folder");
    known[0].folder = FolderIdentity {
        volume: open.volume ^ 1,
        ..open
    };
    let folders = RememberedFolders::known(tree.rules(), known.clone());
    assert_eq!(tree.found(&folders)?, OPEN);
    let file = File::open(tree.root.join("zz.md"))?;
    let (volume, number) = FolderIdentity::number_of(&file)?;
    known[0].folder = FolderIdentity {
        volume,
        file: number,
        ..open
    };
    let folders = RememberedFolders::known(tree.rules(), known);
    assert_eq!(tree.found(&folders)?, OPEN);
    Ok(())
}
