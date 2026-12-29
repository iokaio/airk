// SPDX-License-Identifier: Apache-2.0
//! What indexing would do with folders, or with exclusions, that nobody approved
//! yet. The look at likely omissions reads only names. The size check reads names
//! and, only for folders over a limit, the first part of files. Neither reads an
//! index.
use crate::limits::{ScanLimits, automatic_scan_limits, effective_scan_limits, machine};
use airk_core::{
    catalog_setup::{
        IndexSetupRequest, MAX_SETUP_EXCLUSIONS, SetupExclusion, setup_exclusions_fit,
        setup_policy, setup_source_ids,
    },
    generated_files::{GeneratedFilesDefault, GeneratedFilesStatus, JudgedRoot},
    index_catalog::{MAX_ATOMS, PathScope, SourceRootId},
    index_omissions::LikelyOmissions,
    service::ProjectRegistration,
    service_configuration::exclusions_for_size_fit,
    size_exclusions::{
        AllowedSize, ChosenFolder, IndexedSize, OversizedFolder, Room, SizeCheck, SizeExclusion,
    },
    source_policy::SourcePolicy,
};
use airk_ingest::{
    folder_size::{Measured, SizeRequest, SizeRoot, measure},
    generated_files::SourceRules,
    remembered_folders::RememberedFolders,
    repository_discovery::{PreviewLimits, UNDECIDED_BYTES, preview_exact},
};
use airk_store::service::collection::Collection;
use anyhow::{Result, ensure};
use std::{
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

/// What a look at folders under review found.
#[derive(Debug, PartialEq)]
pub struct Looked {
    pub size: SizeCheck,
    /// The generated files that the index would leave out. `None` if the look did
    /// not see every name.
    pub generated_files: Option<GeneratedFilesStatus>,
}

impl Looked {
    const UNAVAILABLE: Self = Self {
        size: SizeCheck::Unavailable {},
        generated_files: None,
    };
}

/// Measure the sources of a new folder together, without what its request
/// excludes, against the limits that its first index will have. That index has
/// no saved limits yet, so these are the automatic ones. `abandoned` ends the
/// measurement.
pub fn size_check(
    request: &IndexSetupRequest,
    duration: Duration,
    abandoned: &dyn Fn() -> bool,
) -> Looked {
    let limits = automatic_scan_limits(machine::memory_bytes());
    size_check_within(request, limits, Instant::now() + duration, abandoned)
        .unwrap_or(Looked::UNAVAILABLE)
}

/// The same for the index of `registration` with the exclusions of `policy`,
/// which nobody approved yet, the folders that they remember, and with the limits
/// that this index has.
pub fn size_check_with(
    registration: &ProjectRegistration,
    policy: &SourcePolicy,
    remembered: RememberedFolders,
    duration: Duration,
    abandoned: &dyn Fn() -> bool,
) -> Looked {
    let deadline = Instant::now() + duration;
    let settings = || {
        let selected = Collection::existing(
            Path::new(&registration.data_root),
            &registration.root,
            &registration.collection,
        )?
        .select()?;
        let directory = selected.store.directory();
        let limits =
            effective_scan_limits(directory, &registration.root, &registration.collection)?;
        let rules = SourceRules {
            policy: Some(policy),
            generated_files: airk_store::generated_files::load(directory)?,
            remembered: remembered.clone(),
        };
        anyhow::Ok((limits, rules))
    };
    settings()
        .and_then(|(limits, rules)| {
            policy_check_within(registration, policy, rules, limits, deadline, abandoned)
        })
        .unwrap_or(Looked::UNAVAILABLE)
}

fn policy_check_within(
    registration: &ProjectRegistration,
    policy: &SourcePolicy,
    rules: SourceRules<'_>,
    limits: ScanLimits,
    deadline: Instant,
    abandoned: &dyn Fn() -> bool,
) -> Result<Looked> {
    let roots = policy
        .roots
        .iter()
        .map(|source| {
            let root = SizeRoot {
                path: PathBuf::from(&source.canonical_path),
                alias: source.aliases.first().cloned(),
            };
            (source.id, root)
        })
        .collect::<Vec<_>>();
    let storable = |chosen: &[ChosenFolder], total: &IndexedSize, allowed: &AllowedSize| {
        let folders: Vec<_> = chosen
            .iter()
            .map(|chosen| OversizedFolder {
                source: chosen.folder.source.clone(),
                path: chosen.folder.path.clone(),
                size: SizeExclusion::of(chosen, total, allowed),
            })
            .collect();
        exclusions_for_size_fit(policy, &folders, None).is_ok()
    };
    check_within(
        &roots,
        Path::new(&registration.data_root),
        rules,
        (MAX_ATOMS - policy.denies.len(), &storable),
        limits,
        deadline,
        abandoned,
    )
}

fn size_check_within(
    request: &IndexSetupRequest,
    limits: ScanLimits,
    deadline: Instant,
    abandoned: &dyn Fn() -> bool,
) -> Result<Looked> {
    let ids = setup_source_ids(request)?;
    let policy = setup_policy(request, &ids, None)?;
    let roots = ids
        .into_iter()
        .zip(&request.sources)
        .map(|(id, source)| {
            let root = SizeRoot {
                path: PathBuf::from(&source.canonical_path),
                alias: source.aliases.first().cloned(),
            };
            (id, root)
        })
        .collect::<Vec<_>>();
    // What the request can still exclude.
    let storable = |chosen: &[ChosenFolder], _: &IndexedSize, _: &AllowedSize| {
        let mut request = request.clone();
        request
            .exclusions
            .extend(chosen.iter().map(|chosen| SetupExclusion {
                source: chosen.folder.source.clone(),
                kind: PathScope::Subtree,
                path: chosen.folder.path.clone(),
                size: None,
            }));
        setup_exclusions_fit(&request, None, None).is_ok()
    };
    check_within(
        &roots,
        Path::new(&request.registration.data_root),
        first_scan(policy.as_ref()),
        (
            MAX_SETUP_EXCLUSIONS.saturating_sub(request.exclusions.len()),
            &storable,
        ),
        limits,
        deadline,
        abandoned,
    )
}

/// Whether these folders can also be left out, in an index of this size.
type Storable<'a> = &'a dyn Fn(&[ChosenFolder], &IndexedSize, &AllowedSize) -> bool;

/// What decides in the first scan of a new index.
fn first_scan(policy: Option<&SourcePolicy>) -> SourceRules<'_> {
    SourceRules {
        policy,
        generated_files: Some(GeneratedFilesDefault::ON),
        // No exclusion of a new index has met its folder yet.
        remembered: RememberedFolders::none(),
    }
}

fn check_within(
    sources: &[(SourceRootId, SizeRoot)],
    data_dir: &Path,
    source_rules: SourceRules<'_>,
    (folders, storable): (usize, Storable<'_>),
    limits: ScanLimits,
    deadline: Instant,
    abandoned: &dyn Fn() -> bool,
) -> Result<Looked> {
    let allowed = AllowedSize {
        source_bytes: limits.corpus_bytes as u64,
        // Refreshes and exclusions refuse a folder with more files than this,
        // whatever its own limit is.
        files: limits.files.min(airk_ingest::MAX_FILES) as u64,
        extracted_bytes: limits.extracted_bytes as u64,
    };
    let roots = sources
        .iter()
        .map(|(_, root)| root.clone())
        .collect::<Vec<_>>();
    let seen = measure(
        &SizeRequest {
            roots: &roots,
            data_dir,
            source_rules: source_rules.clone(),
            file_bytes: limits.file_bytes as u64,
            allowed,
            entries: limits.discovery_entries,
            deadline,
        },
        &|_| {
            ensure!(!abandoned(), "nobody waits for this measurement");
            Ok(())
        },
    )?;
    let named = sources
        .iter()
        .map(|(id, root)| JudgedRoot {
            id: *id,
            alias: root.alias.as_deref().unwrap_or_default(),
        })
        .collect::<Vec<_>>();
    let judged = named
        .iter()
        .zip(&seen.generated_files)
        .filter_map(|(root, judged)| Some((*root, judged.as_ref()?)))
        .collect::<Vec<_>>();
    let generated_files = if seen.measured == Measured::SomeNames {
        None
    } else {
        GeneratedFilesStatus::of(&source_rules.setting(), &named, Some(&judged))?
    };
    let total = seen.folders.total();
    let storable = |chosen: &[ChosenFolder]| storable(chosen, &total, &allowed);
    let room = Room {
        folders,
        storable: &storable,
    };
    let size = match seen.measured {
        Measured::Decided => {
            match SizeCheck::decided(&seen.folders, &allowed, room, &|| {
                ensure!(
                    !abandoned() && Instant::now() < deadline,
                    "the time for a choice has ended"
                );
                Ok(())
            }) {
                Ok(decided) => decided,
                Err(error) if abandoned() => return Err(error),
                // The sizes are known, but no choice was finished.
                Err(_) => SizeCheck::bounded(&seen.folders, &allowed),
            }
        }
        Measured::UpperBounds => SizeCheck::bounded(&seen.folders, &allowed),
        Measured::SomeNames => SizeCheck::unfinished(&allowed),
    };
    Ok(Looked {
        size,
        generated_files,
    })
}

/// Count over all sources of `request`, with the admission rules and the
/// exclusions of its first scan. Each root is a canonical path from the draft; one that no longer resolves to itself, or
/// that changes identity during its walk, is refused. The duration limit is an
/// entry-loop budget for all roots together, counted from the start of the
/// first: resolving a root and reading its identity are not cut short by it.
/// The entry limit is for each root. A refused or unreadable root, or one that a
/// scan would refuse, contributes nothing and leaves the count partial, or
/// unavailable when no root contributed. `abandoned` ends the walk at its next
/// entry.
pub fn likely_omissions(
    request: &IndexSetupRequest,
    entries: usize,
    duration: Duration,
    abandoned: &dyn Fn() -> bool,
) -> LikelyOmissions {
    let started = Instant::now();
    let policy = setup_source_ids(request).and_then(|ids| setup_policy(request, &ids, None));
    let Ok(policy) = policy else {
        return LikelyOmissions::Unavailable {};
    };
    let file_bytes = automatic_scan_limits(machine::memory_bytes()).file_bytes as u64;
    let data = Path::new(&request.registration.data_root);
    let mut omitted = Vec::with_capacity(request.sources.len());
    let mut skipped_links = 0u64;
    let mut complete = true;
    for source in &request.sources {
        let limits = PreviewLimits {
            entries,
            duration: duration.saturating_sub(started.elapsed()),
            file_bytes,
            // `@alias/`
            path_prefix: source.aliases.first().map_or(0, |alias| alias.len() + 2),
            undecided_bytes: UNDECIDED_BYTES,
        };
        let root = Path::new(&source.canonical_path);
        let seen = preview_exact(root, data, first_scan(policy.as_ref()), limits, &|| {
            ensure!(!abandoned(), "nobody waits for this walk");
            Ok(())
        });
        match seen {
            Ok(seen) => {
                complete &= seen.complete;
                skipped_links = skipped_links.saturating_add(seen.skipped_links);
                omitted.push(seen.omitted);
            }
            Err(_) => complete = false,
        }
    }
    if omitted.is_empty() {
        return LikelyOmissions::Unavailable {};
    }
    LikelyOmissions::of_with_links(&omitted, skipped_links, complete)
}

#[cfg(test)]
mod tests {
    use super::*;
    use airk_core::{
        catalog_setup::{SetupExclusion, SetupSource},
        identity::Incarnation,
        index_catalog::{CatalogRevision, PathScope},
        service::{ProjectRegistration, RequestKey},
    };
    use anyhow::Context;
    use std::fs;

    const LIMITS: (usize, Duration) = (1000, Duration::from_secs(60));

    struct Folders {
        _owner: tempfile::TempDir,
        first: PathBuf,
        second: PathBuf,
        data: PathBuf,
    }

    /// `first` holds two PDFs and an old Word file, `second` one more PDF. Each
    /// also holds a file of those formats that its own rules exclude.
    fn folders() -> Result<Folders> {
        let owner = tempfile::tempdir()?;
        let base = owner.path().canonicalize()?;
        let folders = Folders {
            first: base.join("first"),
            second: base.join("second"),
            data: base.join("not-made-yet"),
            _owner: owner,
        };
        for (root, files) in [
            (
                &folders.first,
                &[
                    "a.pdf",
                    "policies/b.pdf",
                    "policies/old.doc",
                    "notes.txt",
                    "private/c.pdf",
                ][..],
            ),
            (&folders.second, &["d.pdf", "private/e.doc"][..]),
        ] {
            for file in files {
                let path = root.join(file);
                fs::create_dir_all(path.parent().context("fixture parent")?)?;
                fs::write(path, "fixture")?;
            }
            fs::write(root.join(".airkignore"), "private/\n")?;
        }
        Ok(folders)
    }

    /// The counts of a new index with these source folders and without a choice.
    fn likely(
        folders: &Folders,
        roots: &[PathBuf],
        (entries, duration): (usize, Duration),
        abandoned: bool,
    ) -> Result<LikelyOmissions> {
        let request = request_of(folders, roots, vec![])?;
        Ok(likely_omissions(&request, entries, duration, &|| abandoned))
    }

    fn text(value: &LikelyOmissions) -> String {
        serde_json::to_string(value).unwrap()
    }

    #[test]
    fn counts_cover_every_root_and_nothing_that_its_own_rules_exclude() -> Result<()> {
        let folders = folders()?;
        let roots = [folders.first.clone(), folders.second.clone()];
        let seen = likely(&folders, &roots, LIMITS, false)?;
        assert_eq!(
            text(&seen),
            r#"{"state":"complete","files":4,"formats":[{"extension":"pdf","files":3},{"extension":"doc","files":1}]}"#
        );
        assert!(!folders.data.exists(), "looking creates nothing");
        Ok(())
    }

    /// The first scan leaves out what the draft excludes, so nobody has to decide
    /// about it.
    #[test]
    fn counts_leave_out_what_the_draft_excludes() -> Result<()> {
        let folders = folders()?;
        let mut request = request(&folders, vec![])?;
        request.exclusions = vec![SetupExclusion {
            source: request.sources[1].canonical_path.clone(),
            kind: PathScope::Exact,
            path: "d.pdf".into(),
            size: None,
        }];
        let seen = likely_omissions(&request, LIMITS.0, LIMITS.1, &|| false);
        assert_eq!(
            text(&seen),
            r#"{"state":"complete","files":3,"formats":[{"extension":"pdf","files":2},{"extension":"doc","files":1}]}"#
        );
        Ok(())
    }

    #[test]
    fn a_cut_or_failed_look_never_passes_as_complete() -> Result<()> {
        let folders = folders()?;
        let missing = folders.first.with_file_name("missing");
        let first = std::slice::from_ref(&folders.first);
        let look = |roots: &[PathBuf], limits, abandoned: bool| {
            anyhow::Ok(text(&likely(&folders, roots, limits, abandoned)?))
        };
        for limits in [(0, LIMITS.1), (LIMITS.0, Duration::ZERO)] {
            assert_eq!(
                look(first, limits, false)?,
                r#"{"state":"partial","files":0,"formats":[]}"#
            );
        }
        assert_eq!(
            look(&[missing.clone(), folders.second.clone()], LIMITS, false)?,
            r#"{"state":"partial","files":1,"formats":[{"extension":"pdf","files":1}]}"#
        );
        let unavailable = r#"{"state":"unavailable"}"#;
        assert_eq!(look(&[missing], LIMITS, false)?, unavailable);
        assert_eq!(look(first, LIMITS, true)?, unavailable);
        Ok(())
    }

    /// A junction on Windows and a symbolic link elsewhere. Neither needs a
    /// privilege.
    fn link_directory(link: &Path, target: &Path) -> Result<()> {
        #[cfg(unix)]
        std::os::unix::fs::symlink(target, link)?;
        #[cfg(windows)]
        {
            let plain = |path: &Path| {
                let text = path.to_str().expect("UTF-8 fixture");
                text.strip_prefix(r"\\?\").unwrap_or(text).to_owned()
            };
            let status = std::process::Command::new("cmd")
                .args(["/C", "mklink", "/J"])
                .arg(plain(link))
                .arg(plain(target))
                .stdout(std::process::Stdio::null())
                .status()?;
            ensure!(status.success(), "junction creation failed");
        }
        Ok(())
    }

    #[test]
    fn a_reviewed_root_that_now_leads_elsewhere_counts_nothing() -> Result<()> {
        let folders = folders()?;
        let moved = folders.first.with_file_name("moved");
        fs::rename(&folders.first, &moved)?;
        link_directory(&folders.first, &moved)?;
        let look = |roots: &[PathBuf]| anyhow::Ok(text(&likely(&folders, roots, LIMITS, false)?));
        assert_eq!(
            look(&[folders.first.clone(), folders.second.clone()])?,
            r#"{"state":"partial","files":1,"formats":[{"extension":"pdf","files":1}]}"#
        );
        assert_eq!(
            look(std::slice::from_ref(&folders.first))?,
            r#"{"state":"unavailable"}"#
        );
        assert_eq!(
            look(std::slice::from_ref(&moved))?,
            r#"{"state":"complete","files":3,"formats":[{"extension":"pdf","files":2},{"extension":"doc","files":1}]}"#,
            "the folder itself still counts under its own path"
        );
        Ok(())
    }

    fn request(folders: &Folders, exclusions: Vec<SetupExclusion>) -> Result<IndexSetupRequest> {
        let roots = [folders.first.clone(), folders.second.clone()];
        request_of(folders, &roots, exclusions)
    }

    /// The first root is the primary one. The second has the alias `other`.
    fn request_of(
        folders: &Folders,
        roots: &[PathBuf],
        exclusions: Vec<SetupExclusion>,
    ) -> Result<IndexSetupRequest> {
        let path = |path: &Path| path.to_str().map(String::from).context("UTF-8 fixture");
        let sources = roots.iter().enumerate().map(|(position, root)| {
            Ok(SetupSource {
                canonical_path: path(root)?,
                aliases: if position == 0 {
                    vec![]
                } else {
                    vec!["other".into()]
                },
                owner: position == 0,
            })
        });
        let sources = sources.collect::<Result<Vec<_>>>()?;
        Ok(IndexSetupRequest {
            caller: Incarnation::from_bytes([1; 16]),
            key: RequestKey {
                namespace: Incarnation::from_bytes([2; 16]),
                epoch: 1,
                nonce: Incarnation::from_bytes([3; 16]),
            },
            expected_catalog_revision: CatalogRevision::INITIAL,
            name: "First".into(),
            registration: ProjectRegistration::new(
                sources[0].canonical_path.clone(),
                path(&folders.data)?,
                "first".into(),
            )?,
            sources,
            setup_watch: true,
            exclusions,
            moves: None,
            generated_files: None,
        })
    }

    fn state(looked: &Looked) -> serde_json::Value {
        serde_json::to_value(&looked.size).unwrap()
    }

    /// The text files are `notes.txt` and `policies/old.doc` in `first`, and an
    /// `.airkignore` of 9 bytes in each folder. The PDFs never count.
    #[test]
    fn the_size_check_covers_every_source_and_follows_the_exclusions_of_the_draft() -> Result<()> {
        let folders = folders()?;
        for path in ["big/a.txt", "big/b.txt", "small/c.txt"] {
            let path = folders.second.join(path);
            fs::create_dir_all(path.parent().context("fixture parent")?)?;
            fs::write(path, "1234567890")?;
        }
        let limits = |corpus_bytes| ScanLimits {
            corpus_bytes,
            ..ScanLimits::default()
        };
        let later = Instant::now() + Duration::from_secs(120);
        let whole = request(&folders, vec![])?;
        let check = |request: &IndexSetupRequest, bytes| {
            size_check_within(request, limits(bytes), later, &|| false).map(|check| state(&check))
        };
        // 9 + 7 + 7 in the first folder and 9 + 20 + 10 in the second.
        assert_eq!(
            check(&whole, 62)?,
            serde_json::json!({
                "state": "fits", "limits": {"source_bytes": 62, "files": 100_000},
                "measured": {"source_bytes": 62, "files": 7}
            })
        );
        let over = check(&whole, 50)?;
        assert_eq!(over["state"], "over");
        // 12 too many. `small` and `policies` are too small.
        assert_eq!(
            over["suggested"],
            serde_json::json!([{
                "source": whole.sources[1].canonical_path, "path": "big",
                "source_bytes": 20, "files": 2
            }])
        );
        let without = request(
            &folders,
            vec![SetupExclusion {
                source: whole.sources[1].canonical_path.clone(),
                kind: PathScope::Subtree,
                path: "big".into(),
                size: None,
            }],
        )?;
        assert_eq!(
            check(&without, 50)?["measured"],
            serde_json::json!({"source_bytes": 42, "files": 5})
        );
        assert!(!folders.data.exists(), "measuring creates nothing");
        Ok(())
    }

    /// The review of a new folder shows what its first scan would leave out, with
    /// the choices of the user. 60 logs are enough for the rule.
    #[test]
    fn a_look_at_a_new_folder_names_the_generated_files_of_every_source() -> Result<()> {
        use airk_core::{catalog_setup::SetupGeneratedFiles, generated_files::FolderPlace};
        let folders = folders()?;
        for run in 1..=2 {
            let logs = folders.second.join(format!("runs/{run}/logs"));
            fs::create_dir_all(&logs)?;
            for at in 0..60 {
                let name = format!("call-20260303T1015{at:02}.{at:03}.json");
                fs::write(logs.join(name), "{\"a\":123}\n")?;
            }
            // Without these, all of `runs` is one folder with generated files.
            for part in 0..5 {
                fs::write(logs.with_file_name(format!("part{part}.md")), "text\n")?;
            }
        }
        let later = Instant::now() + Duration::from_secs(120);
        let look = |request: &IndexSetupRequest, deadline| {
            let looked = size_check_within(request, ScanLimits::default(), deadline, &|| false)?;
            let size = serde_json::to_value(&looked.size)?["measured"]["files"].clone();
            anyhow::Ok((size, serde_json::to_value(&looked.generated_files)?))
        };
        let mut request = request(&folders, vec![])?;
        let id = String::from(setup_source_ids(&request)?[1]);
        let logs = |place: serde_json::Value, folders: u64| {
            serde_json::json!({"files": 60 * folders, "source_bytes": 600 * folders,
            "total_folders": folders, "places": [{
                "root": id, "alias": "other", "place": place, "folders": folders,
                "reason": "generated_files", "files": 60 * folders, "source_bytes": 600 * folders,
            }]})
        };
        let class = serde_json::json!({"parent": "runs", "name": "logs"});
        // Ten notes, and two text files and an ignore file in each folder: see
        // `folders`.
        let (files, found) = look(&request, later)?;
        assert_eq!(files, 14);
        assert_eq!(
            found,
            serde_json::json!({"rule": 1, "state": "on", "left_out": logs(class.clone(), 2)})
        );
        let source = request.sources[1].canonical_path.clone();
        let mut choose = |on, place: Option<FolderPlace>| {
            let kept = place.map(|place| airk_core::catalog_setup::SetupKept {
                source: source.clone(),
                place,
            });
            request.generated_files = SetupGeneratedFiles::chosen(on, kept.into_iter().collect());
            look(&request, later)
        };
        assert_eq!(
            choose(true, Some(FolderPlace::class("runs", "logs")))?,
            (
                134.into(),
                serde_json::json!({"rule": 1, "state": "on", "kept": [
                    {"root": id, "alias": "other", "place": class}
                ]})
            )
        );
        assert_eq!(
            choose(true, Some(FolderPlace::folder("runs/1/logs")))?,
            (
                74.into(),
                serde_json::json!({"rule": 1, "state": "on", "kept": [
                        {"root": id, "alias": "other", "place": {"path": "runs/1/logs"}}
                    ],
                    "left_out": logs(serde_json::json!({"path": "runs/2/logs"}), 1)})
            )
        );
        assert_eq!(
            choose(false, None)?,
            (134.into(), serde_json::json!({"rule": 1, "state": "off"}))
        );
        // A look that did not see every name says nothing.
        assert!(look(&request, Instant::now())?.1.is_null());
        Ok(())
    }

    /// 64 paths are the most that a new folder can exclude. Five subfolders of
    /// 100 bytes must go here, and 59 exclusions leave room for exactly five.
    #[test]
    fn a_suggestion_never_needs_more_exclusions_than_the_request_still_takes() -> Result<()> {
        let folders = folders()?;
        for index in 0..6 {
            let path = folders.second.join(format!("part{index}/a.txt"));
            fs::create_dir_all(path.parent().context("fixture parent")?)?;
            fs::write(path, "1234567890".repeat(10))?;
        }
        let limits = ScanLimits {
            corpus_bytes: 140,
            ..ScanLimits::default()
        };
        let later = Instant::now() + Duration::from_secs(120);
        for (excluded, expected) in [(59, 5), (60, 0)] {
            let source = request(&folders, vec![])?.sources[1].canonical_path.clone();
            let exclusions = (0..excluded).map(|index| SetupExclusion {
                source: source.clone(),
                kind: PathScope::Subtree,
                path: format!("gone{index:02}"),
                size: None,
            });
            let request = request(&folders, exclusions.collect())?;
            let check = state(&size_check_within(&request, limits, later, &|| false)?);
            assert_eq!(check["fits_after"], expected > 0, "{excluded}");
            let suggested = check["suggested"].as_array().context("a list")?;
            assert_eq!(suggested.len(), expected, "{excluded}");
        }
        Ok(())
    }

    #[test]
    fn a_higher_file_limit_is_judged_by_what_later_work_accepts() -> Result<()> {
        let folders = folders()?;
        let limits = ScanLimits {
            files: 1_000_000,
            ..ScanLimits::default()
        };
        let later = Instant::now() + Duration::from_secs(120);
        let check = size_check_within(&request(&folders, vec![])?, limits, later, &|| false)?;
        assert_eq!(state(&check)["limits"]["files"], 100_000);
        Ok(())
    }

    #[test]
    fn a_size_check_that_ended_early_never_says_that_the_folder_fits() -> Result<()> {
        let folders = folders()?;
        let whole = request(&folders, vec![])?;
        let limits = ScanLimits::default();
        let late = size_check_within(&whole, limits, Instant::now(), &|| false)?;
        assert_eq!(state(&late)["state"], "incomplete");
        assert_eq!(state(&late).get("measured"), None);
        let minute = Duration::from_secs(60);
        assert_eq!(
            state(&size_check(&whole, minute, &|| true)),
            serde_json::json!({"state": "unavailable"})
        );
        fs::rename(&folders.second, folders.second.with_file_name("moved"))?;
        assert_eq!(
            state(&size_check(&whole, minute, &|| false)),
            serde_json::json!({"state": "unavailable"}),
            "one folder that cannot be measured leaves no answer for the rest"
        );
        Ok(())
    }

    #[test]
    fn preview_counts_admitted_links_and_excludes_ignored_links() -> Result<()> {
        let folders = folders()?;
        let outside = tempfile::tempdir()?;
        fs::write(outside.path().join("outside.pdf"), "not followed")?;
        link_directory(&folders.first.join("linked_ext"), outside.path())?;
        // Link inside ignored `private/` must NOT be counted.
        link_directory(&folders.first.join("private/ignored_link"), outside.path())?;
        let first = std::slice::from_ref(&folders.first);
        let seen = likely(&folders, first, LIMITS, false)?;
        assert_eq!(
            text(&seen),
            r#"{"state":"complete","files":3,"formats":[{"extension":"pdf","files":2},{"extension":"doc","files":1}],"skipped_links":1}"#
        );
        Ok(())
    }
}
