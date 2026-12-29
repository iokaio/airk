// SPDX-License-Identifier: Apache-2.0
//! Generated files that a scan leaves out (Decision 201). The count for the
//! coverage check and the size measurement must leave out the same ones.
use airk_core::{
    Snapshot,
    generated_files::{
        GeneratedFilesChoices, GeneratedFilesDefault, JudgedFiles, KeptFolder, KeptFolders, RULE,
    },
    identity::{Incarnation, Sha256Digest},
    index_catalog::{CatalogRevision, DenyId, IndexId, PathScope, SourceRootId},
    size_exclusions::AllowedSize,
    source_policy::{DenyReason, DenyRule, POLICY_SCHEMA, SourcePolicy, SourceRoot},
};
use airk_ingest::remembered_folders::RememberedFolders;
use airk_ingest::{
    ExtractionExecution, ScanLimits,
    adapters::profile::ExtractionPolicy,
    folder_size::{Measured, SizeRequest, SizeRoot, measure},
    generated_files::SourceRules,
    inventory::{InventoryLimits, InventoryPolicy, scan_roots_with_source_policy},
    observations::{DisappearanceCause, ScanObservation},
    scan_payloads_with_execution_source_policy,
};
use anyhow::{Context, Result};
use std::{
    cell::RefCell,
    collections::{BTreeMap, BTreeSet},
    fs,
    path::{Path, PathBuf},
    rc::Rc,
    time::{Duration, Instant},
};

struct Folders {
    _owner: tempfile::TempDir,
    main: PathBuf,
    other: PathBuf,
    data: PathBuf,
}

fn write(root: &Path, path: &str, content: &str) -> Result<()> {
    let path = root.join(path);
    fs::create_dir_all(path.parent().context("fixture parent")?)?;
    fs::write(path, content)?;
    Ok(())
}

fn log(at: usize) -> String {
    format!("call-20260303T1015{:02}.{at:03}.json", at % 60)
}

fn write_logs(root: &Path, folder: &str, count: usize) -> Result<()> {
    (0..count).try_for_each(|at| write(root, &format!("{folder}/{}", log(at)), "{\"a\":1}"))
}

/// The main folder holds 60 logs, a plan and a dated page beside them, and a
/// Python environment. The other one has 50 logs.
fn folders() -> Result<Folders> {
    let owner = tempfile::tempdir()?;
    let base = owner.path().canonicalize()?;
    let folders = Folders {
        main: base.join("main"),
        other: base.join("other"),
        data: base.join("data"),
        _owner: owner,
    };
    fs::create_dir(&folders.data)?;
    let main = &folders.main;
    write_logs(main, "out/calls", 60)?;
    write(main, "out/calls/plan.md", "a plan")?;
    write(
        main,
        "out/calls/page-20260303T101500.123.html",
        "<p>page</p>",
    )?;
    write(main, "out/notes.md", "notes")?;
    write(main, "out/more.md", "more")?;
    write(main, "out/last.md", "last")?;
    write(main, "src/main.py", "print()")?;
    write(main, "env/pyvenv.cfg", "home = x")?;
    write(main, "env/app.py", "print()")?;
    write(main, "env/Lib/site-packages/a/b.py", "print()")?;
    write(main, "env/Lib/site-packages/a/b.png", "\0png")?;
    write(main, "picture.png", "\0png")?;
    write_logs(&folders.other, "logs", 50)?;
    write(&folders.other, "read.md", "text")?;
    Ok(folders)
}

const STAYS: [&str; 9] = [
    "@other/read.md",
    "env/app.py",
    "env/pyvenv.cfg",
    "out/calls/page-20260303T101500.123.html",
    "out/calls/plan.md",
    "out/last.md",
    "out/more.md",
    "out/notes.md",
    "src/main.py",
];

fn text(path: &Path) -> Result<String> {
    Ok(path.to_str().context("UTF-8 fixture")?.into())
}

fn root_id() -> SourceRootId {
    SourceRootId::from_identity(Incarnation::from_bytes([1; 16]))
}

/// Without `excluded`, nothing in the policy restricts the walk.
fn policy(
    folders: &Folders,
    choices: Option<(bool, &[&str])>,
    excluded: &[&str],
) -> Result<SourcePolicy> {
    let source = |byte, path: &Path, alias: Option<&str>| {
        Ok::<_, anyhow::Error>(SourceRoot {
            id: SourceRootId::from_identity(Incarnation::from_bytes([byte; 16])),
            canonical_path: text(path)?,
            aliases: alias.map(String::from).into_iter().collect(),
            owner: alias.is_none(),
        })
    };
    let denies = excluded.iter().zip(10..).map(|(path, number)| DenyRule {
        source_root_id: root_id(),
        kind: PathScope::Subtree,
        path: (*path).into(),
        rule_id: DenyId::from_identity(Incarnation::from_bytes([number; 16])),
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
        roots: vec![
            source(1, &folders.main, None)?,
            source(2, &folders.other, Some("other"))?,
        ],
        positive_includes: None,
        denies: denies.collect(),
        generated_files: choices.map(|(on, kept)| GeneratedFilesChoices {
            rule: RULE,
            on,
            kept: kept
                .iter()
                .map(|path| {
                    KeptFolders::Folder(KeptFolder {
                        root: root_id(),
                        path: (*path).into(),
                    })
                })
                .collect(),
        }),
    };
    policy.validate()?;
    Ok(policy)
}

fn on(policy: Option<&SourcePolicy>) -> SourceRules<'_> {
    SourceRules {
        policy,
        generated_files: Some(GeneratedFilesDefault::ON),
        remembered: RememberedFolders::none(),
    }
}

impl Folders {
    fn roots(&self) -> Result<BTreeMap<String, String>> {
        Ok(BTreeMap::from([("other".into(), text(&self.other)?)]))
    }

    fn empty(&self) -> Result<Snapshot> {
        let mut empty = Snapshot::empty(text(&self.main)?);
        empty.roots = self.roots()?;
        Ok(empty)
    }

    fn scan(
        &self,
        previous: &Snapshot,
        rules: SourceRules<'_>,
        paths: Option<&BTreeSet<String>>,
    ) -> Result<(Snapshot, ScanObservation)> {
        self.scan_with(previous, rules, paths, &mut || {})
    }

    /// `document` is called for each document that the scan has read.
    fn scan_with(
        &self,
        previous: &Snapshot,
        rules: SourceRules<'_>,
        paths: Option<&BTreeSet<String>>,
        document: &mut dyn FnMut(),
    ) -> Result<(Snapshot, ScanObservation)> {
        let (snapshot, _, observation) = scan_payloads_with_execution_source_policy(
            &self.main,
            &self.data,
            previous,
            &self.roots()?,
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
            paths,
            rules,
            |_| Ok(None),
            |_, artifact, _, _| {
                document();
                Ok(artifact.clone())
            },
        )?;
        Ok((snapshot, observation))
    }
}

fn indexed(snapshot: &Snapshot) -> Vec<&str> {
    snapshot.artifacts.keys().map(String::as_str).collect()
}

/// `(folder, files)` of what one source folder reports.
fn reported(files: Option<&JudgedFiles>) -> Vec<(&str, u64)> {
    let folders = files.into_iter().flat_map(|files| &files.folders);
    folders
        .map(|folder| (folder.path.as_str(), folder.files))
        .collect()
}

fn generated(observation: &ScanObservation) -> Vec<Option<&JudgedFiles>> {
    let examined = observation.examined.values();
    examined
        .map(|source| source.generated_files.as_ref())
        .collect()
}

#[test]
fn a_scan_leaves_out_generated_files_and_names_them_only_there() -> Result<()> {
    let folders = folders()?;
    let whole = policy(&folders, None, &[])?;
    let restricted = policy(&folders, None, &["src/gone"])?;
    for policy in [None, Some(&whole), Some(&restricted)] {
        let (snapshot, seen) = folders.scan(&folders.empty()?, on(policy), None)?;
        assert_eq!(indexed(&snapshot), STAYS);
        let [main, other] = generated(&seen)[..] else {
            panic!("two source folders");
        };
        assert_eq!(
            reported(main),
            [("env/Lib/site-packages", 1), ("out/calls", 60)]
        );
        assert_eq!(reported(other), [("logs", 50)]);
        let main = main.context("a result")?;
        assert_eq!(main.left_out_by, on(policy).setting().digest()?);
        // 60 logs of 7 bytes, and `print()`.
        assert_eq!((main.files, main.source_bytes), (61, 427));
        // Only the picture outside the packages is a format that AIRK omits.
        assert_eq!(seen.examined[""].omitted.files(), 1);

        // The same files and settings give the same answer again.
        let (again, seen_again) = folders.scan(&snapshot, on(policy), None)?;
        assert_eq!(indexed(&again), STAYS);
        assert_eq!(generated(&seen_again), generated(&seen));
        assert!(seen_again.disappeared.is_empty());
    }
    Ok(())
}

#[test]
fn a_suggestion_changes_nothing_and_a_rule_that_is_off_finds_nothing() -> Result<()> {
    let folders = folders()?;
    let (all, seen) = folders.scan(&folders.empty()?, None.into(), None)?;
    assert_eq!(all.artifacts.len(), 9 + 60 + 1 + 50);
    let suggested = generated(&seen)[0].context("a suggestion")?;
    assert_eq!(suggested.left_out_by, None);
    let (left, seen_left) = folders.scan(&all, on(None), None)?;
    let left_out = generated(&seen_left)[0].context("a result")?;
    assert!(left_out.left_out_by.is_some());
    assert_eq!(suggested.folders, left_out.folders);
    // What was in the index until then is gone from it, and not deleted.
    assert_eq!(seen_left.disappeared.len(), 111);
    let causes = seen_left.disappeared.values();
    assert_eq!(
        causes.collect::<Vec<_>>(),
        vec![&DisappearanceCause::ExcludedFromDiscovery; 111]
    );
    assert_eq!(indexed(&left), STAYS);

    let off = policy(&folders, Some((false, &[])), &[])?;
    let (back, seen) = folders.scan(&left, on(Some(&off)), None)?;
    assert_eq!(indexed(&back), indexed(&all));
    assert_eq!(generated(&seen), [None, None]);
    Ok(())
}

/// The judgment needs the whole list first. Without it nothing is held back.
#[test]
fn a_scan_reads_documents_during_the_walk_only_if_the_rule_is_off() -> Result<()> {
    let folders = folders()?;
    let off = policy(&folders, Some((false, &[])), &[])?;
    let excluded = policy(&folders, Some((false, &[])), &["src/gone"])?;
    for (rules, during_the_walk) in [
        (on(None), false),
        (None.into(), false),
        (on(Some(&off)), true),
        (on(Some(&excluded)), true),
    ] {
        let events = Rc::new(RefCell::new(Vec::new()));
        let found = events.clone();
        let (snapshot, _) = airk_ingest::with_discovery_progress(
            move |files| found.borrow_mut().push(Some(files)),
            || {
                let document = &mut || events.borrow_mut().push(None);
                folders.scan_with(&folders.empty()?, rules, None, document)
            },
        )?;
        let events = events.borrow();
        let first_document = events.iter().position(Option::is_none);
        let last_files = events.iter().rposition(Option::is_some);
        assert_eq!(first_document < last_files, during_the_walk);
        // Each file is announced once, the pictures too.
        let files: u64 = events.iter().flatten().sum();
        assert_eq!(files, 9 + 60 + 1 + 50 + 2);
        let documents = events.iter().filter(|event| event.is_none()).count();
        assert_eq!(documents, snapshot.artifacts.len());
    }
    Ok(())
}

#[test]
fn a_kept_folder_stays_in_the_index_and_in_every_count() -> Result<()> {
    let folders = folders()?;
    let kept = policy(&folders, Some((true, &["out/calls"])), &[])?;
    let (snapshot, seen) = folders.scan(&folders.empty()?, SourceRules::from(Some(&kept)), None)?;
    assert_eq!(snapshot.artifacts.len(), 9 + 60);
    assert_eq!(
        reported(generated(&seen)[0]),
        [("env/Lib/site-packages", 1)]
    );
    assert_eq!(reported(generated(&seen)[1]), [("logs", 50)]);
    Ok(())
}

/// 60 logs, of which the user or an ignore file already leaves out 11. The other
/// 49 stay, because only what would be indexed is judged.
#[test]
fn files_that_are_left_out_already_take_no_part() -> Result<()> {
    for by_user in [true, false] {
        let folders = folders()?;
        for at in 0..11 {
            let from = folders.main.join("out/calls").join(log(at));
            let to = folders.main.join("out/calls/old").join(log(at));
            fs::create_dir_all(to.parent().context("a folder")?)?;
            fs::rename(from, to)?;
        }
        let excluded: &[&str] = if by_user { &["out/calls/old"] } else { &[] };
        if !by_user {
            write(&folders.main, ".airkignore", "old/\n")?;
        }
        let policy = policy(&folders, None, excluded)?;
        let (snapshot, seen) = folders.scan(&folders.empty()?, on(Some(&policy)), None)?;
        assert_eq!(
            reported(generated(&seen)[0]),
            [("env/Lib/site-packages", 1)]
        );
        let logs = indexed(&snapshot);
        let logs = logs
            .iter()
            .filter(|path| path.starts_with("out/calls/call-"));
        assert_eq!(logs.count(), 49);
    }
    Ok(())
}

/// A look at single paths sees too little for a judgment.
#[test]
fn a_scan_of_single_paths_refuses_while_the_rule_is_on() -> Result<()> {
    let folders = folders()?;
    let paths = BTreeSet::from(["src/main.py".to_owned()]);
    let empty = folders.empty()?;
    assert!(folders.scan(&empty, on(None), Some(&paths)).is_err());
    let (snapshot, seen) = folders.scan(&empty, None.into(), Some(&paths))?;
    assert_eq!(indexed(&snapshot), ["src/main.py"]);
    assert!(seen.examined.is_empty());
    Ok(())
}

#[test]
fn the_coverage_count_and_the_size_measurement_leave_out_the_same_files() -> Result<()> {
    let folders = folders()?;
    let kept = policy(&folders, Some((true, &["out/calls"])), &[])?;
    let off = policy(&folders, Some((false, &[])), &[])?;
    let excluding = policy(&folders, None, &["out/calls"])?;
    let size_roots = [
        SizeRoot {
            path: folders.main.clone(),
            alias: None,
        },
        SizeRoot {
            path: folders.other.clone(),
            alias: Some("other".into()),
        },
    ];
    for rules in [
        SourceRules::default(),
        on(None),
        on(Some(&kept)),
        on(Some(&off)),
        on(Some(&excluding)),
    ] {
        let empty = folders.empty()?;
        let (snapshot, seen) = folders.scan(&empty, rules.clone(), None)?;
        let inventory = scan_roots_with_source_policy(
            &folders.main,
            &folders.data,
            &empty,
            &empty.roots,
            None,
            InventoryLimits::default(),
            InventoryPolicy {
                scan_limits: ScanLimits::default(),
                source_rules: rules.clone(),
                checkpoint: &|| Ok(()),
            },
        )?;
        assert!(inventory.complete);
        let eligible = inventory.entries.iter().filter(|(_, entry)| {
            entry.eligibility == airk_ingest::inventory::Eligibility::Eligible
        });
        let eligible = eligible.map(|(path, _)| path.as_str()).collect::<Vec<_>>();
        assert_eq!(eligible, indexed(&snapshot));

        let sizes = measure(
            &SizeRequest {
                roots: &size_roots,
                data_dir: &folders.data,
                source_rules: rules.clone(),
                file_bytes: airk_ingest::MAX_FILE_BYTES as u64,
                allowed: AllowedSize {
                    source_bytes: 1,
                    files: 1,
                    extracted_bytes: 1,
                },
                entries: 10_000,
                deadline: Instant::now() + Duration::from_secs(120),
            },
            &|_| Ok(()),
        )?;
        assert_eq!(sizes.measured, Measured::Decided);
        assert_eq!(sizes.folders.total().files, snapshot.artifacts.len() as u64);
        let measured = sizes.generated_files.iter().map(Option::as_ref);
        assert_eq!(measured.collect::<Vec<_>>(), generated(&seen));
    }
    Ok(())
}

/// Too few entries for the whole folder. Neither count may then say that the
/// logs are missing from the index, or that they are left out.
#[test]
fn an_incomplete_list_judges_nothing() -> Result<()> {
    let folders = folders()?;
    let empty = folders.empty()?;
    let inventory = scan_roots_with_source_policy(
        &folders.main,
        &folders.data,
        &empty,
        &empty.roots,
        None,
        InventoryLimits {
            candidates: 70,
            ..InventoryLimits::default()
        },
        InventoryPolicy {
            scan_limits: ScanLimits::default(),
            source_rules: on(None),
            checkpoint: &|| Ok(()),
        },
    )?;
    assert!(!inventory.complete && inventory.budget_exhausted);
    assert!(inventory.entries.is_empty());
    let sizes = measure(
        &SizeRequest {
            roots: &[SizeRoot {
                path: folders.main.clone(),
                alias: None,
            }],
            data_dir: &folders.data,
            source_rules: on(None),
            file_bytes: airk_ingest::MAX_FILE_BYTES as u64,
            allowed: AllowedSize {
                source_bytes: 1 << 40,
                files: 1 << 20,
                extracted_bytes: 1 << 40,
            },
            entries: 70,
            deadline: Instant::now() + Duration::from_secs(120),
        },
        &|_| Ok(()),
    )?;
    assert_eq!(sizes.measured, Measured::SomeNames);
    assert!(sizes.generated_files.is_empty());
    Ok(())
}
