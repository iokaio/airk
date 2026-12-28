// SPDX-License-Identifier: Apache-2.0
//! The folders that exclusions remember (Decision 210), with real directories
//! that are renamed, replaced and made anew between two looks.
use super::{size, *};
use crate::service::registry::catalog::remembered::{
    self, AtPath, Became, ExcludedFolderUnplaced, FoldersMet, look,
};
use airk_core::remembered_folders::{FolderPlace, RememberedFolder};
use airk_process::root_identity::FolderIdentity;
use std::path::{Path, PathBuf};

struct Fixture {
    _temp: tempfile::TempDir,
    source: PathBuf,
    registry: ServiceRegistry,
    /// Excludes the folder `secret`. Nothing is accepted yet.
    request: CatalogRequest,
    id: IndexId,
    root: SourceRootId,
}

fn trim(root: SourceRootId, path: &str, rule: u8) -> PolicyChange {
    PolicyChange::Trim {
        rule_id: DenyId::from_identity(Incarnation::from_bytes([rule; 16])),
        selector: ScopeAtom {
            source_root_id: root,
            kind: PathScope::Subtree,
            path: path.into(),
        },
    }
}

impl Fixture {
    fn new() -> Result<Self> {
        let (temp, registry, original) = fixture()?;
        let source = temp.path().canonicalize()?.join("source");
        std::fs::create_dir_all(source.join("secret/inner"))?;
        let root = size::root_of(&original);
        let request = size::first(&registry, &original, trim(root, "secret", 20))?;
        Ok(Self {
            id: index(&request),
            _temp: temp,
            source,
            registry,
            request,
            root,
        })
    }

    /// The exclusion is accepted, with what lies at its path now.
    fn excluded() -> Result<Self> {
        let mut fixture = Self::new()?;
        let request = fixture.request.clone();
        fixture.accept(&request)?;
        Ok(fixture)
    }

    fn accept(&mut self, request: &CatalogRequest) -> Result<()> {
        let seen = seen(request)?;
        self.registry.see_new_folders(seen);
        self.commit(request)
    }

    fn commit(&mut self, request: &CatalogRequest) -> Result<()> {
        apply(&mut self.registry, request)?;
        size::applied(&mut self.registry, self.id, 100)
    }

    fn change(&mut self, change: PolicyChange, nonce: u8) -> Result<()> {
        let request = next_policy_request(&self.registry, &self.request, change, nonce)?;
        self.accept(&request)
    }

    fn project(&self) -> Result<ProjectBinding> {
        Ok(index_record(&self.registry.connection, self.id)?
            .backing
            .binding)
    }

    fn record(&self) -> Result<PolicySnapshot> {
        snapshot(&self.registry.connection, self.id)?.context("policy")
    }

    fn list(&self) -> Result<Vec<RememberedFolder>> {
        self.registry.remembered_folders(self.project()?)
    }

    fn at(&self, path: &str) -> PathBuf {
        self.source.join(path)
    }

    fn rename(&self, from: &str, to: &str) -> Result<()> {
        Ok(std::fs::rename(self.at(from), self.at(to))?)
    }

    /// A scan of the whole index that meets the folders at `places`.
    fn scan(&mut self, places: &[Option<&str>]) -> Result<()> {
        let project = self.project()?;
        let (policy, list) = self.registry.remember_folders(project)?;
        assert_eq!(list.len(), places.len());
        self.registry.record_folders_met(
            project,
            &FoldersMet {
                policy,
                list,
                places: owned(places),
                complete: true,
            },
        )
    }

    fn became(&self) -> Result<Vec<(String, Became)>> {
        let record = self.record()?;
        let (told, complete) = remembered::became(
            &record.policy,
            &record.policy.roots[0],
            &record.remembered,
            &|| true,
        );
        assert!(complete);
        Ok(told)
    }
}

fn owned(places: &[Option<&str>]) -> Vec<Option<String>> {
    places.iter().map(|place| place.map(Into::into)).collect()
}

fn seen(request: &CatalogRequest) -> Result<Vec<(DenyId, AtPath)>> {
    let Some((policy, rules)) = request.operation.followed_folders() else {
        return Ok(Vec::new());
    };
    rules
        .into_iter()
        .map(|rule| Ok((rule.rule_id, remembered::at_path(policy, rule)?)))
        .collect()
}

fn number(path: &Path) -> Result<u128> {
    Ok(FolderIdentity::of(path)?.context("a folder")?.file)
}

fn moved(path: &str) -> FolderPlace {
    FolderPlace::Moved(Some(path.into()))
}

/// The folder of the review is remembered, although it has another name when the
/// change is accepted. No reply of the policy shows the list, and its digest is
/// the one of the reviewed exclusions.
#[test]
fn an_accepted_exclusion_remembers_the_reviewed_folder() -> Result<()> {
    let mut fixture = Fixture::new()?;
    let request = fixture.request.clone();
    let folder = number(&fixture.at("secret"))?;
    fixture.registry.see_new_folders(seen(&request)?);
    fixture.rename("secret", "renamed")?;
    std::fs::create_dir(fixture.at("secret"))?;
    fixture.commit(&request)?;

    let list = fixture.list()?;
    assert_eq!(list.len(), 1);
    assert_eq!(list[0].folder.file(), folder);
    assert_eq!(list[0].place, FolderPlace::AtPath);
    let CatalogOperation::ChangeIndexPolicy { configuration, .. } = &request.operation else {
        unreachable!()
    };
    let ProjectConfiguration::ApplySourcePolicy { policy, .. } = &configuration.configuration
    else {
        unreachable!()
    };
    let status = fixture
        .registry
        .catalog_policy_status(fixture.id)?
        .context("status")?;
    assert_eq!(status.policy.identity()?, policy.identity()?);
    assert!(status.application.is_some() && status.remembered.is_empty());
    assert!(!serde_json::to_string(&status)?.contains("remembered"));

    // The next scan adds the folder that lies at the path since.
    fixture.scan(&[Some("renamed"), Some("secret")])?;
    let list = fixture.list()?;
    assert_eq!(list[0].place, moved("renamed"));
    assert_eq!(list[1].folder.file(), number(&fixture.at("secret"))?);
    assert_eq!(
        fixture.became()?,
        [("secret".into(), Became::Renamed("renamed".into()))]
    );
    Ok(())
}

/// Nothing, a file and a link at the path name no folder. The folder that comes
/// there later is remembered by the next scan.
#[test]
fn an_exclusion_of_a_path_without_a_folder_waits_for_it() -> Result<()> {
    let mut fixture = Fixture::new()?;
    let request = fixture.request.clone();
    let look = |request: &CatalogRequest| -> Result<AtPath> { Ok(seen(request)?.remove(0).1) };
    assert!(matches!(look(&request)?, AtPath::Folder(_)));
    fixture.rename("secret", "other")?;
    assert_eq!(look(&request)?, AtPath::NotThere);
    std::fs::write(fixture.at("secret"), "a file")?;
    assert_eq!(look(&request)?, AtPath::NotThere);
    std::fs::remove_file(fixture.at("secret"))?;
    link(&fixture.at("other"), &fixture.at("secret"))?;
    assert_eq!(look(&request)?, AtPath::NotThere);
    remove_link(&fixture.at("secret"))?;

    fixture.accept(&request)?;
    assert!(fixture.list()?.is_empty() && fixture.became()?.is_empty());
    fixture.scan(&[])?;
    fixture.rename("other", "secret")?;
    fixture.scan(&[Some("secret")])?;
    assert_eq!(
        fixture.list()?[0].folder.file(),
        number(&fixture.at("secret"))?
    );
    Ok(())
}

#[cfg(windows)]
fn link(target: &Path, link: &Path) -> Result<()> {
    // `cmd` does not take the verbatim form of a canonical path.
    let plain = |path: &Path| path.to_string_lossy().replace(r"\\?\", "");
    let made = std::process::Command::new("cmd")
        .args(["/d", "/c", "mklink", "/j", &plain(link), &plain(target)])
        .output()?;
    ensure!(made.status.success(), "no junction");
    Ok(())
}
#[cfg(unix)]
fn link(target: &Path, link: &Path) -> Result<()> {
    Ok(std::os::unix::fs::symlink(target, link)?)
}
fn remove_link(link: &Path) -> Result<()> {
    if cfg!(windows) {
        std::fs::remove_dir(link)?;
    } else {
        std::fs::remove_file(link)?;
    }
    Ok(())
}

/// Two renames, an undo, a deletion and a folder made anew. Each answer to the
/// owner is about now, also before the next scan.
#[test]
fn the_record_follows_the_folder_from_scan_to_scan() -> Result<()> {
    let mut fixture = Fixture::excluded()?;
    let digest = fixture.record()?.policy.identity()?;
    fixture.scan(&[Some("secret")])?;
    fixture.rename("secret", "one")?;
    fixture.scan(&[Some("one")])?;
    fixture.rename("one", "two")?;
    assert!(fixture.became()?.is_empty(), "it is not at `one` any more");
    fixture.scan(&[Some("two")])?;
    assert_eq!(
        fixture.became()?,
        [("secret".into(), Became::Renamed("two".into()))]
    );
    fixture.rename("two", "secret")?;
    assert!(fixture.became()?.is_empty(), "an undo leaves no note");
    fixture.scan(&[Some("secret")])?;
    assert_eq!(fixture.list()?[0].place, FolderPlace::AtPath);

    std::fs::remove_dir_all(fixture.at("secret"))?;
    fixture.scan(&[None])?;
    assert_eq!(fixture.list()?[0].place, FolderPlace::Gone);
    assert!(fixture.became()?.is_empty());
    let record = fixture.record()?;
    assert_eq!(record.policy.identity()?, digest);
    assert!(record.application.is_some());
    Ok(())
}

/// Only a scan with these exclusions and this list may say where the folders
/// are, and only a complete one may say that a folder is gone.
#[test]
fn a_late_or_incomplete_scan_changes_nothing() -> Result<()> {
    let mut fixture = Fixture::excluded()?;
    let project = fixture.project()?;
    let (policy, list) = fixture.registry.remember_folders(project)?;
    let met = FoldersMet {
        policy,
        list: list.clone(),
        places: owned(&[None]),
        complete: false,
    };
    fixture.registry.record_folders_met(project, &met)?;
    assert_eq!(fixture.list()?, list);

    let late = FoldersMet {
        places: owned(&[Some("late")]),
        complete: true,
        ..met
    };
    fixture.rename("secret", "renamed")?;
    std::fs::create_dir(fixture.at("secret"))?;
    fixture.registry.remember_folders(project)?;
    let two = fixture.list()?;
    assert_eq!(two.len(), 2);
    fixture.registry.record_folders_met(project, &late)?;
    assert_eq!(fixture.list()?, two, "the list is another one");

    fixture.change(trim(fixture.root, "public", 21), 30)?;
    let stale = FoldersMet {
        list: two.clone(),
        places: owned(&[Some("late"), None]),
        ..late
    };
    fixture.registry.record_folders_met(project, &stale)?;
    assert_eq!(fixture.list()?, two, "the exclusions are other ones");
    assert!(
        fixture
            .registry
            .remember_met(project, policy.context("digest")?, &two[0])
            .is_err()
    );
    Ok(())
}

/// Removing the exclusion forgets its folders. Excluding the path again means
/// the folder that lies there then.
#[test]
fn a_removed_exclusion_forgets_its_folders() -> Result<()> {
    let mut fixture = Fixture::excluded()?;
    fixture.scan(&[Some("secret")])?;
    fixture.rename("secret", "renamed")?;
    fixture.scan(&[Some("renamed")])?;
    fixture.change(trim(fixture.root, "public", 21), 30)?;
    assert_eq!(fixture.list()?[0].place, moved("renamed"));

    let rule_id = DenyId::from_identity(Incarnation::from_bytes([20; 16]));
    fixture.change(PolicyChange::Unblock { rule_id }, 31)?;
    assert!(fixture.list()?.is_empty());
    std::fs::create_dir(fixture.at("secret"))?;
    fixture.change(trim(fixture.root, "secret", 22), 32)?;
    let list = fixture.list()?;
    assert_eq!(list.len(), 1);
    assert_eq!(list[0].folder.file(), number(&fixture.at("secret"))?);
    Ok(())
}

/// Four folders have been at the path and still exist. A fifth one is covered by
/// the path only, and the owner is told so.
#[test]
fn a_fifth_folder_is_covered_by_its_path_only() -> Result<()> {
    let mut fixture = Fixture::excluded()?;
    for number in 1..=4 {
        fixture.registry.remember_folders(fixture.project()?)?;
        fixture.rename("secret", &format!("was{number}"))?;
        std::fs::create_dir(fixture.at("secret"))?;
    }
    let places = ["was1", "was2", "was3", "was4"].map(Some);
    fixture.scan(&places)?;
    let four = fixture.list()?;
    assert!(
        fixture
            .became()?
            .contains(&("secret".into(), Became::Untracked))
    );
    fixture.scan(&places)?;
    assert_eq!(fixture.list()?, four);

    std::fs::remove_dir(fixture.at("was2"))?;
    fixture.scan(&[Some("was1"), None, Some("was3"), Some("was4")])?;
    fixture.scan(&[Some("was1"), Some("was3"), Some("was4"), Some("secret")])?;
    assert!(
        !fixture
            .became()?
            .contains(&("secret".into(), Became::Untracked))
    );
    Ok(())
}

/// An inner folder that moved with the outer one needs no line of its own.
#[test]
fn a_folder_in_a_renamed_one_moved_along() -> Result<()> {
    let mut fixture = Fixture::excluded()?;
    fixture.change(trim(fixture.root, "secret/inner", 21), 30)?;
    fixture.scan(&[Some("secret"), None])?;
    assert_eq!(
        fixture.list()?[1].place,
        FolderPlace::AtPath,
        "no scan looks below another exclusion"
    );
    fixture.rename("secret", "renamed")?;
    fixture.scan(&[Some("renamed"), None])?;
    assert_eq!(
        fixture.became()?,
        [
            ("secret".into(), Became::Renamed("renamed".into())),
            ("secret/inner".into(), Became::MovedAlong),
        ]
    );
    // It can leave the outer one by itself too.
    fixture.rename("renamed/inner", "alone")?;
    fixture.scan(&[Some("renamed"), Some("alone")])?;
    assert_eq!(
        fixture.became()?,
        [
            ("secret".into(), Became::Renamed("renamed".into())),
            ("secret/inner".into(), Became::Renamed("alone".into())),
        ]
    );
    Ok(())
}

/// The source folder is another one after a restore or a replacement. A folder at
/// the path of the exclusion takes the place of the old one. Without it, or if
/// the old one had moved, nothing says where it is, so no scan may start.
#[test]
fn a_restored_source_needs_the_folder_at_its_path() -> Result<()> {
    let restore = |fixture: &Fixture, folders: &[&str]| -> Result<()> {
        std::fs::rename(&fixture.source, fixture.source.with_file_name("old"))?;
        for folder in folders {
            std::fs::create_dir_all(fixture.at(folder))?;
        }
        Ok(())
    };
    let unplaced = |fixture: &mut Fixture| -> Result<()> {
        let before = fixture.list()?;
        let project = fixture.project()?;
        let refused = fixture.registry.remember_folders(project).unwrap_err();
        assert!(refused.is::<ExcludedFolderUnplaced>(), "{refused:#}");
        assert_eq!(fixture.list()?, before);
        assert_eq!(fixture.became()?, [("secret".into(), Became::Unplaced)]);
        Ok(())
    };

    let mut present = Fixture::excluded()?;
    let old = present.list()?;
    restore(&present, &["secret"])?;
    present.scan(&[Some("secret")])?;
    let now = present.list()?;
    assert_eq!(now.len(), 1);
    assert_ne!(now[0].source, old[0].source);
    assert_eq!(now[0].folder.file(), number(&present.at("secret"))?);

    let mut missing = Fixture::excluded()?;
    restore(&missing, &["renamed"])?;
    unplaced(&mut missing)?;
    // It goes on when the folder is back, or when its exclusion is removed.
    std::fs::rename(missing.at("renamed"), missing.at("secret"))?;
    missing.scan(&[Some("secret")])?;

    let mut elsewhere = Fixture::excluded()?;
    elsewhere.rename("secret", "renamed")?;
    elsewhere.scan(&[Some("renamed")])?;
    restore(&elsewhere, &["secret", "renamed"])?;
    unplaced(&mut elsewhere)?;
    let rule_id = DenyId::from_identity(Incarnation::from_bytes([20; 16]));
    elsewhere.change(PolicyChange::Unblock { rule_id }, 31)?;
    elsewhere.scan(&[])?;

    let mut gone = Fixture::excluded()?;
    std::fs::remove_dir_all(gone.at("secret"))?;
    gone.scan(&[None])?;
    restore(&gone, &["public"])?;
    gone.scan(&[])
}

/// A source folder that cannot be opened is an error. It never means that the
/// excluded folder is gone.
#[test]
fn an_unreadable_source_is_an_error() -> Result<()> {
    let mut fixture = Fixture::excluded()?;
    let list = fixture.list()?;
    std::fs::rename(&fixture.source, fixture.source.with_file_name("away"))?;
    let project = fixture.project()?;
    assert!(fixture.registry.remember_folders(project).is_err());
    let record = fixture.record()?;
    assert!(look(&record.policy, &record.remembered).is_err());
    let (told, complete) = remembered::became(
        &record.policy,
        &record.policy.roots[0],
        &record.remembered,
        &|| true,
    );
    assert!(told.is_empty() && !complete);
    assert_eq!(fixture.list()?, list);
    Ok(())
}

/// A record that an earlier version wrote has no list. The first look of this
/// version remembers the folder that lies at the path then.
#[test]
fn a_record_of_an_earlier_version_gets_its_folders_with_the_first_look() -> Result<()> {
    let mut fixture = Fixture::new()?;
    let request = fixture.request.clone();
    fixture.registry.see_new_folders(Vec::new());
    fixture.commit(&request)?;
    let stored = |fixture: &Fixture| -> Result<String> {
        let bytes: Vec<u8> = fixture.registry.connection.query_row(
            "SELECT payload FROM index_source_policies",
            [],
            |row| row.get(0),
        )?;
        Ok(String::from_utf8(bytes)?)
    };
    assert!(!stored(&fixture)?.contains("remembered"));
    let digest = fixture.record()?.policy.identity()?;
    fixture.scan(&[Some("secret")])?;
    assert_eq!(fixture.record()?.policy.identity()?, digest);
    assert!(stored(&fixture)?.contains(r#""remembered":["#));
    assert_eq!(
        fixture.list()?[0].folder.file(),
        number(&fixture.at("secret"))?
    );
    Ok(())
}

/// Every saved policy came with its job, whose configuration has a limit of its own.
/// So the largest record, with a full list and the longest reports, stays far below
/// the limit of a record, and saving it never takes anything from the list.
#[test]
fn the_largest_record_has_room_for_a_full_list() -> Result<()> {
    use airk_core::{
        remembered_folders::{FolderNumber, MAX_FOLDERS_PER_EXCLUSION, MAX_REMEMBERED_BYTES},
        service_configuration::policy_fits,
    };
    let fixture = Fixture::excluded()?;
    let first = fixture.record()?;
    // The record with an exclusion more at a time, until the job has no room.
    let largest = |path_bytes: usize| -> Result<PolicySnapshot> {
        let mut record = first.clone();
        for n in 0..=u8::MAX {
            let mut policy = record.policy.clone();
            let mut rule = policy.denies[0].clone();
            rule.rule_id = DenyId::from_identity(Incarnation::from_bytes([n; 16]));
            rule.path = format!("{n:03}{}", "x".repeat(path_bytes));
            if policy
                .denies
                .iter()
                .any(|other| other.rule_id == rule.rule_id)
            {
                continue;
            }
            policy.denies.push(rule);
            policy.denies.sort_by_key(|rule| rule.rule_id);
            if policy_fits(policy.clone()).is_err() {
                break;
            }
            record.policy = policy;
        }
        record.policy.validate()?;
        Ok(record)
    };
    for path_bytes in [1, 200, 3000] {
        let mut record = largest(path_bytes)?;
        let policy_bytes = serde_json::to_vec(&record.policy)?.len();
        // As many folders as the exclusions can have, each at a long new path, and
        // the last ones without it as soon as the list is full.
        record.remembered.clear();
        for (at, rule) in record.policy.denies.iter().enumerate() {
            for folder in 0..MAX_FOLDERS_PER_EXCLUSION {
                let file = u128::MAX - (at * MAX_FOLDERS_PER_EXCLUSION + folder) as u128;
                let kept = airk_core::remembered_folders::remember(
                    &mut record.remembered,
                    RememberedFolder {
                        rule_id: rule.rule_id,
                        volume: Some(u64::MAX),
                        source: FolderNumber::new(u128::MAX, Some(i64::MIN)),
                        folder: FolderNumber::new(file, Some(i64::MIN)),
                        place: moved(&"y".repeat(4000)),
                    },
                );
                assert!(kept, "no exclusion loses its folder");
            }
        }
        assert_eq!(
            record.remembered.len(),
            record.policy.denies.len() * MAX_FOLDERS_PER_EXCLUSION
        );
        // A control character takes six bytes in a record.
        let longest = "\u{1}".repeat(1024);
        record.application = Some(airk_core::catalog_policy::SourcePolicyApplyReport {
            observed_unix_ms: i64::MAX as u64,
            policy_digest: record.policy.identity()?,
            operation_id: record.operation_id,
            removal_publication: Some(airk_core::identity::RevisionToken {
                incarnation: Incarnation::from_bytes([255; 16]),
                generation: u64::MAX,
                revision: Sha256Digest::from_bytes([255; 32]),
            }),
            no_index: false,
            removed_artifacts: u64::MAX,
            retired_components: vec!["analysis".into(), "embedding_cache".into()],
            physical_cleanup_pending: true,
            reclaimed_files: u64::MAX,
            reclaimed_bytes: Some(u64::MAX),
            cleanup_error: Some(longest.clone()),
        });
        record.application_job = Some(record.job);
        record.last_error = Some(longest);
        record.size_adjustment_open = true;
        write_snapshot(&fixture.registry.connection, &record)?;
        let (saved, reserve): (Vec<u8>, i64) = fixture.registry.connection.query_row(
            "SELECT payload,length(completion_reserve) FROM index_source_policies",
            [],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )?;
        let list_bytes = serde_json::to_vec(&record.remembered)?.len();
        eprintln!(
            "exclusions {} with {path_bytes}-byte paths: policy {policy_bytes}, list {list_bytes}, record {}, reserve {reserve}, limit {MAX_POLICY_BYTES}",
            record.policy.denies.len(),
            saved.len(),
        );
        assert_eq!(serde_json::from_slice::<PolicySnapshot>(&saved)?, record);
        assert!(list_bytes <= MAX_REMEMBERED_BYTES);
        assert!(saved.len() + usize::try_from(reserve)? < MAX_POLICY_BYTES / 4);
    }
    Ok(())
}
