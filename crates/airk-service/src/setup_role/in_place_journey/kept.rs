// SPDX-License-Identifier: Apache-2.0
//! Reviewed Windows Setup after "Keep my indexes and settings".
use super::*;
use crate::setup_role;
use airk_core::install_record::setup_recovery::active::{ActiveSetup, Target};
use rusqlite::Connection;
use std::collections::BTreeMap;

const REUSE: &str = "Setup will use the kept indexes and settings";
const REINDEX: &str = "Setup will request a rebuild for these indexes.";
const ADD_AGAIN: &str = "Add your folders again";
const OTHER_FORMAT: &str = "in a format this version does";
const NEW_STORAGE: &str = "This setup starts with new, empty storage";
const START_EMPTY: &str = "To start with empty storage instead, choose other data folders";
const SEPARATE: &str = "To start empty and leave the kept files untouched, choose other data folders: go back in Setup, or pass /DATA and /CACHE";
const REGISTRY: &str = "service-1.4.sqlite3";

type Bases = [Option<PathBuf>; 4];
type Tree = BTreeMap<PathBuf, Option<Vec<u8>>>;
type Folders = airk_core::install_record::Locations;

struct KeptJourney {
    journey: ReinstallJourney,
    account: PathBuf,
}

/// What the wizard, silent Setup and the VS Code extension read before approval.
#[derive(Debug)]
struct Review {
    operation: SetupOperation,
    bases: [String; 4],
    unchosen: [bool; 4],
    storage: String,
    text: String,
}

fn untouched() -> Bases {
    [None, None, None, None]
}

fn all(base: &Path) -> Bases {
    std::array::from_fn(|_| Some(base.to_owned()))
}

fn tree(root: &Path, into: &mut Tree) -> Result<()> {
    if !root.try_exists()? {
        return Ok(());
    }
    for entry in fs::read_dir(root)? {
        let path = entry?.path();
        if path.is_dir() {
            into.insert(path.clone(), None);
            tree(&path, into)?;
        } else {
            into.insert(path.clone(), Some(fs::read(&path)?));
        }
    }
    Ok(())
}

fn snapshot(locations: &Folders) -> Result<Tree> {
    let mut found = Tree::new();
    for path in locations.retained_paths() {
        tree(Path::new(path), &mut found)?;
    }
    ensure!(!found.is_empty(), "the kept fixture is empty");
    Ok(found)
}

/// Compare two trees and name only the paths that differ.
fn unchanged(before: &Tree, after: &Tree) -> Result<()> {
    let changed: Vec<_> = before
        .keys()
        .chain(after.keys())
        .filter(|path| before.get(*path) != after.get(*path))
        .collect();
    ensure!(changed.is_empty(), "Setup changed kept files: {changed:?}");
    Ok(())
}

/// Setup adds its own receipts to the kept state folder.
fn without_receipts(tree: Tree) -> Tree {
    tree.into_iter()
        .filter(|(path, _)| !path.components().any(|part| part.as_os_str() == "setup"))
        .collect()
}

/// SQLite adds an empty log and its index beside a database that it only reads.
fn without_reader_files(tree: Tree) -> Tree {
    tree.into_iter()
        .filter(|(path, bytes)| {
            let path = path.to_string_lossy();
            !(path.ends_with("-shm")
                || path.ends_with("-wal") && bytes.as_ref().is_some_and(Vec::is_empty))
        })
        .collect()
}

/// The rebuild jobs of a stopped registry, as (project, state).
fn rebuilds(state: &str) -> Result<Vec<(String, String)>> {
    let connection = Connection::open(Path::new(state).join(REGISTRY))?;
    let mut statement = connection
        .prepare("SELECT project,state FROM service_jobs WHERE kind='rebuild' ORDER BY seq")?;
    let rows = statement
        .query_map([], |row| Ok((row.get(0)?, row.get(1)?)))?
        .collect::<rusqlite::Result<_>>()?;
    Ok(rows)
}

/// Every row that holds the folders, groups, settings and agent availability.
fn catalog_rows(state: &str) -> Result<BTreeMap<String, Vec<String>>> {
    let connection = Connection::open(Path::new(state).join(REGISTRY))?;
    let mut rows = BTreeMap::new();
    for table in [
        "projects",
        "index_definitions",
        "index_sources",
        "group_rules",
        "agent_availability",
        "project_default_indexes",
        "context_default_indexes",
    ] {
        let mut statement = connection.prepare(&format!("SELECT * FROM {table}"))?;
        let columns = statement.column_count();
        let mut found = statement
            .query_map([], |row| {
                (0..columns)
                    .map(|index| row.get_ref(index).map(|value| format!("{value:?}")))
                    .collect::<rusqlite::Result<Vec<_>>>()
                    .map(|values| values.join("|"))
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        found.sort();
        rows.insert(table.to_owned(), found);
    }
    Ok(rows)
}

fn index_database(locations: &Folders) -> Result<PathBuf> {
    let mut found = Tree::new();
    tree(Path::new(&locations.data), &mut found)?;
    let database = found
        .into_keys()
        .find(|path| path.ends_with(airk_store::index::DATABASE_FILE))
        .context("the kept index has no database")?;
    // SQLite opens a path of this length only in its verbatim form.
    Ok(database.canonicalize()?)
}

fn field(request: PathBuf, field: RecoveryField) -> Result<String> {
    recovery::emit(
        &managed_fixture_request(request.clone(), SetupMode::RecoveryField(field)),
        field,
        clock,
    )?;
    Ok(fs::read_to_string(
        request.with_file_name(format!("recovery-{}.txt", field.name())),
    )?)
}

fn summary(result: &Value) -> Result<&str> {
    result["summary"].as_str().context("no summary")
}

impl KeptJourney {
    fn new() -> Result<Self> {
        let journey = ReinstallJourney::new()?;
        let account = journey.program().with_file_name("local");
        airk_ipc::endpoint::prepare_root(&account)?;
        PLATFORM.with_borrow(|platform| {
            platform
                .as_ref()
                .unwrap()
                .account
                .replace(Some(account.clone()));
        });
        Ok(Self { journey, account })
    }

    /// One installation in the default folders with a searchable index.
    async fn installed() -> Result<(Self, RetainedFixture)> {
        let mut kept = Self::new()?;
        kept.install(1, untouched()).await?;
        let retained = seed_retained(&kept.journey.fixture)?;
        Ok((kept, retained))
    }

    fn default_base(&self) -> PathBuf {
        self.account.join("AIRK Service")
    }

    fn elsewhere(&self, name: &str) -> PathBuf {
        self.account.with_file_name(name)
    }

    fn folder(&self) -> &Path {
        self.journey.request.parent().unwrap()
    }

    fn scalar(&self, name: &str) -> Result<String> {
        let path = self.folder().join(format!("plan-{name}.txt"));
        let text = fs::read_to_string(&path).with_context(|| path.display().to_string())?;
        Ok(text.trim_end().to_owned())
    }

    async fn run_reviewed(
        &self,
        operation: &SetupOperation,
        mode: SetupMode,
        placement: ManagedPlacement,
    ) -> Result<()> {
        PLATFORM.with_borrow(|platform| {
            let time = &platform.as_ref().unwrap().reinstall_time;
            time.set(time.get() + 10);
        });
        write(&self.journey.request, &canonical(operation))?;
        run_with_placement(
            managed_fixture_request(self.journey.request.clone(), mode),
            || PLATFORM.with_borrow(|platform| platform.as_ref().unwrap().reinstall_time.get()),
            Some(placement),
            true,
        )
        .await
    }

    async fn review(&self, id: u8, bases: Bases) -> Result<Review> {
        self.review_operation(self.journey.operation(id, OperationKind::Install), bases)
            .await
    }

    async fn review_operation(&self, operation: SetupOperation, bases: Bases) -> Result<Review> {
        let unchosen = std::array::from_fn(|role| bases[role].is_none());
        let first = self.plan(operation.clone(), bases, [false; 4]).await?;
        if first.storage != "new" {
            return Ok(Review { unchosen, ..first });
        }
        // The wrapper reviews again with the four base folders that it shows.
        let shown = first.bases.map(|base| Some(base.into()));
        self.plan(operation, shown, unchosen).await
    }

    async fn plan(
        &self,
        mut operation: SetupOperation,
        bases: Bases,
        unchosen: [bool; 4],
    ) -> Result<Review> {
        // The wrapper sends folders of its own; the review replaces them.
        operation.locations = storage(
            &operation.locations.program,
            &self.elsewhere("not reviewed"),
        );
        self.run_reviewed(
            &operation,
            SetupMode::Plan,
            ManagedPlacement::Review {
                bases,
                unchosen,
                program_explicit: true,
            },
        )
        .await?;
        let text = fs::read_to_string(self.folder().join("plan.txt"))?;
        for (name, expected) in [
            ("transition", "fresh"),
            ("kind", "install"),
            ("action", "install"),
            ("has-location-problems", "false"),
            ("has-blockers", "false"),
            ("needs-predecessor-acknowledgement", "false"),
        ] {
            assert_eq!(self.scalar(name)?, expected, "{name}: {text}");
        }
        for (role, path) in [
            ("data", &mut operation.locations.data),
            ("state", &mut operation.locations.state),
            ("cache", &mut operation.locations.cache),
            ("logs", &mut operation.locations.logs),
        ] {
            *path = self.scalar(&format!("location-{role}"))?;
        }
        let result = installer_result(self.folder())?;
        assert_eq!(result["state"], "reviewed");
        assert_eq!(result["action"], "install");
        assert_eq!(
            result["locations"],
            serde_json::to_value(&operation.locations)?
        );
        assert_eq!(result["summary"], text.as_str());
        let base = |role: &str| self.scalar(&format!("base-{role}"));
        Ok(Review {
            operation,
            bases: [base("data")?, base("state")?, base("cache")?, base("logs")?],
            unchosen,
            storage: self.scalar("storage")?,
            text,
        })
    }

    async fn prepare(&self, review: &Review) -> Result<()> {
        self.approved(review, SetupMode::Prepare).await
    }

    async fn approved(&self, review: &Review, mode: SetupMode) -> Result<()> {
        self.run_reviewed(
            &review.operation,
            mode,
            ManagedPlacement::Initial(ReviewedPlacement {
                transition: Transition::Fresh,
                prior_digest: None,
                bases: review.bases.clone().map(|base| Some(base.into())),
                unchosen: review.unchosen,
                operation_digest: None,
            }),
        )
        .await
    }

    fn place(&self, operation: &SetupOperation) -> Result<()> {
        let program = Path::new(&operation.locations.program);
        package(
            program,
            &self.journey.fixture.original.record,
            VERSION,
            b"fixture service",
            &[],
        )?;
        write(&program.join("unins000.exe"), b"fixture uninstaller")?;
        write(&program.join("unins000.dat"), b"fixture uninstall log")
    }

    /// Finish an approved setup and return its result.
    async fn complete(&mut self, review: &Review) -> Result<(Installed, Value)> {
        let operation = &review.operation;
        self.place(operation)?;
        self.journey.run(operation, SetupMode::Complete).await?;
        self.journey.run(operation, SetupMode::SealInno).await?;
        reuse::report(&self.journey.request, false)?;
        let result = installer_result(self.folder())?;
        assert_eq!(result["state"], "complete");
        assert_eq!(result["action"], "install");
        assert_eq!(
            result["locations"],
            serde_json::to_value(&operation.locations)?
        );
        let installed = files::read_installation()?.context("installed fixture")?;
        self.now_installed_in(&installed.record.locations);
        // Every later uninstall and setup runs from a wrapper folder of its own.
        self.journey
            .use_wrapper(&operation.operation_id.to_string())?;
        Ok((installed, result))
    }

    fn now_installed_in(&mut self, locations: &Folders) {
        self.journey.fixture.operation.locations = locations.clone();
        self.journey.fixture.original.record.locations = locations.clone();
    }

    async fn install(&mut self, id: u8, bases: Bases) -> Result<(Review, Installed, Value)> {
        let review = self.review(id, bases).await?;
        self.prepare(&review).await?;
        let (installed, result) = self.complete(&review).await?;
        Ok((review, installed, result))
    }

    async fn finish_removal(&self, removal: &SetupOperation) -> Result<()> {
        self.journey.finish_removal(removal).await
    }

    /// "Keep my indexes and settings", with the outer Inno cleanup finished.
    async fn keep(&self, id: u8) -> Result<SetupOperation> {
        let keep = self.journey.operation(id, OperationKind::Uninstall);
        self.journey.run(&keep, SetupMode::Complete).await?;
        self.finish_removal(&keep).await?;
        Ok(keep)
    }

    /// A settled Keep of a release that wrote `airk-install-record/1` and stored
    /// its data in <base>\data\indexes and its siblings.
    async fn schema_one_keep(&mut self) -> Result<SetupOperation> {
        let mut first = self.journey.operation(1, OperationKind::Install);
        first.locations = storage(&first.locations.program, &self.default_base());
        airk_ipc::endpoint::prepare_root(&self.default_base())?;
        self.journey.install(&first).await?;
        self.now_installed_in(&first.locations);
        for (path, name) in [
            (&first.locations.data, "old.index"),
            (&first.locations.state, REGISTRY),
            (&first.locations.cache, "old.cache"),
            (&first.locations.logs, "old.log"),
        ] {
            write(&Path::new(path).join(name), b"a file of AIRK 1.8")?;
        }
        let keep = self.keep(2).await?;
        let mut active: ActiveSetup = serde_json::from_slice(&self.active()?)?;
        let Target::Remove { installation } = &mut active.target else {
            bail!("the fixture did not uninstall");
        };
        installation.record.schema = "airk-install-record/1".into();
        installation.record.version = "1.8.213".into();
        installation.record.executables.airk.path = "service/airk.exe".into();
        installation.record.executables.airkctl.path = "bin/airkctl.exe".into();
        installation.pointer.version = "1.8.213".into();
        installation.pointer.record_sha256 = files::digest_bytes(&canonical(&installation.record));
        write(
            &self
                .journey
                .fixture
                .pointer
                .with_file_name(transaction::ACTIVE_FILE),
            &canonical(&active),
        )?;
        self.journey.use_wrapper("after-schema-one")?;
        Ok(keep)
    }

    async fn purge(&self, id: u8) -> Result<SetupOperation> {
        let purge = self.journey.purge(id).await?;
        self.finish_removal(&purge).await?;
        Ok(purge)
    }

    fn active(&self) -> Result<Vec<u8>> {
        Ok(fs::read(
            self.journey
                .fixture
                .pointer
                .with_file_name(transaction::ACTIVE_FILE),
        )?)
    }

    /// Make the seeded folder an approved catalog index named `name`.
    fn approve_index(&self, name: &str) -> Result<()> {
        let state = Path::new(&self.journey.fixture.original.record.locations.state);
        let connection = Connection::open(state.join(REGISTRY))?;
        let (binding, payload): (String, Vec<u8>) =
            connection.query_row("SELECT binding,payload FROM projects", [], |row| {
                Ok((row.get(0)?, row.get(1)?))
            })?;
        let project: airk_core::service::ProjectRegistration = serde_json::from_slice(&payload)?;
        connection.execute(
            "INSERT INTO index_definitions VALUES('idx_77777777777777777777777777777777',?1,?1,?2,?3,'collections-1.4',?4,?5,1,1,0,NULL,0,'complete')",
            rusqlite::params![binding, project.root, project.data_root, project.collection, name],
        )?;
        Ok(())
    }

    /// Two kept installations: the older one in the default folders and the
    /// newer one in `elsewhere("second")`.
    async fn two_keeps() -> Result<(Self, SetupOperation, SetupOperation)> {
        let (mut kept, retained) = Self::installed().await?;
        drop(retained);
        let older = kept.keep(2).await?;
        let second = kept.elsewhere("second");
        let (_, newer, _) = kept.install(3, all(&second)).await?;
        drop(seed_retained(&kept.journey.fixture)?);
        let newest = kept.keep(4).await?;
        assert_eq!(newest.locations, newer.record.locations);
        kept.journey.use_wrapper("after two uninstalls")?;
        Ok((kept, older, newest))
    }

    fn history(&self, setup: &SetupOperation) -> PathBuf {
        self.journey
            .fixture
            .pointer
            .with_file_name("setup-history")
            .join(format!("{}.json", setup.operation_id))
    }

    /// The refusal of a review that must leave everything as it was.
    async fn refused(&self, id: u8, bases: Bases) -> Result<String> {
        let before = self.active()?;
        let error = match self.review(id, bases).await {
            Ok(review) => bail!("setup offered {review:?}"),
            Err(error) => format!("{error:#}"),
        };
        assert_eq!(self.active()?, before);
        assert!(!self.journey.fixture.pointer.try_exists()?);
        assert!(error.contains(SEPARATE), "{error}");
        Ok(error)
    }
}

#[tokio::test]
async fn default_folders_reuse_the_last_kept_data() -> Result<()> {
    let mut kept = KeptJourney::new()?;
    let (first, original, result) = kept.install(1, untouched()).await?;
    assert_eq!(first.storage, "new");
    assert!(
        Path::new(&first.operation.locations.data).starts_with(kept.default_base()),
        "{first:?}"
    );
    assert!(
        first
            .text
            .contains("No earlier AIRK installation was found.")
    );
    assert!(!summary(&result)?.contains("kept"), "{result}");

    let retained = seed_retained(&kept.journey.fixture)?;
    let keep = kept.keep(2).await?;
    let settled = kept.active()?;
    let before = snapshot(&keep.locations)?;

    let review = kept.review(3, untouched()).await?;
    assert_eq!(review.storage, "kept");
    assert_eq!(review.operation.locations, keep.locations);
    assert_eq!(review.bases, first.bases);
    assert!(review.text.contains(REUSE), "{}", review.text);
    assert!(review.text.contains(START_EMPTY), "{}", review.text);
    assert!(!review.text.contains("No earlier AIRK installation"));
    for path in keep.locations.retained_paths() {
        assert!(review.text.contains(path), "{path}: {}", review.text);
    }
    assert_eq!(kept.active()?, settled, "a review changes nothing");
    unchanged(&before, &snapshot(&keep.locations)?)?;

    kept.approved(&review, SetupMode::ConfirmReview).await?;
    kept.prepare(&review).await?;
    assert_eq!(
        without_receipts(snapshot(&keep.locations)?),
        without_receipts(before)
    );
    let (adopted, result) = kept.complete(&review).await?;
    assert_eq!(adopted.record.locations, original.record.locations);
    assert_ne!(adopted.record.install_id, original.record.install_id);
    let done = summary(&result)?;
    assert!(
        done.contains("uses the kept indexes and saved service settings"),
        "{done}"
    );
    assert!(done.contains(&keep.locations.data), "{done}");
    assert!(!done.contains("will use"), "{done}");
    assert!(rebuilds(&keep.locations.state)?.is_empty());
    retained.assert_preserved()
}

#[tokio::test]
async fn the_kept_base_folders_find_the_data_named_or_not() -> Result<()> {
    let mut kept = KeptJourney::new()?;
    let base = kept.elsewhere("My AIRK");
    let (_, original, _) = kept.install(1, all(&base)).await?;
    let retained = seed_retained(&kept.journey.fixture)?;
    kept.keep(2).await?;

    let shouting = PathBuf::from(base.to_str().unwrap().to_uppercase());
    let only_data = [Some(base.clone()), Some(base.clone()), None, None];
    for (id, bases) in [
        (3, all(&base)),
        (4, all(&shouting)),
        (5, only_data),
        (6, untouched()),
    ] {
        let review = kept.review(id, bases).await?;
        assert_eq!(review.storage, "kept", "request {id}");
        assert_eq!(review.operation.locations, original.record.locations);
        assert_eq!(review.bases, [(); 4].map(|()| display_path(&base)));
        assert!(review.text.contains(REUSE));
    }
    let (_, adopted, _) = kept.install(7, all(&base)).await?;
    assert_eq!(adopted.record.locations, original.record.locations);
    retained.assert_preserved()
}

#[tokio::test]
async fn separate_base_folders_start_empty_and_leave_the_kept_data() -> Result<()> {
    let (mut kept, retained) = KeptJourney::installed().await?;
    let keep = kept.keep(2).await?;
    let before = snapshot(&keep.locations)?;

    // One other folder is enough: kept state never gets another cache.
    let half = [None, None, Some(kept.elsewhere("other cache")), None];
    assert_eq!(kept.review(3, half).await?.storage, "new");

    let other = kept.elsewhere("empty start");
    let review = kept.review(4, all(&other)).await?;
    assert_eq!(review.storage, "new");
    assert!(review.text.contains(NEW_STORAGE), "{}", review.text);
    assert!(!review.text.contains(REUSE));
    for path in keep.locations.retained_paths() {
        assert!(review.text.contains(path), "{path}: {}", review.text);
    }
    kept.prepare(&review).await?;
    let (installed, result) = kept.complete(&review).await?;
    assert!(Path::new(&installed.record.locations.data).starts_with(&other));
    let done = summary(&result)?;
    assert!(done.contains("new, empty storage"), "{done}");
    assert!(done.contains(&keep.locations.data), "{done}");
    assert!(done.contains(ADD_AGAIN), "{done}");
    unchanged(&before, &snapshot(&keep.locations)?)?;
    retained.assert_preserved()
}

#[tokio::test]
async fn removing_everything_ends_an_earlier_keep() -> Result<()> {
    let mut kept = KeptJourney::new()?;
    kept.install(1, untouched()).await?;
    kept.keep(2).await?;
    let (reused, _, _) = kept.install(3, untouched()).await?;
    assert_eq!(reused.storage, "kept");
    let purge = kept.purge(4).await?;

    let (review, installed, _) = kept.install(5, untouched()).await?;
    assert_eq!(review.storage, "new");
    assert!(!review.text.contains("kept indexes"), "{}", review.text);
    assert_ne!(installed.record.locations, purge.locations);
    Ok(())
}

#[tokio::test]
async fn a_keep_that_a_later_installation_superseded_is_not_used() -> Result<()> {
    let (mut kept, retained) = KeptJourney::installed().await?;
    drop(retained);
    let keep = kept.keep(2).await?;
    let before = snapshot(&keep.locations)?;

    // Builds without reuse installed new storage below the same base folders.
    let mut later = kept.journey.operation(3, OperationKind::Install);
    later.locations = storage(
        &later.locations.program,
        &kept
            .default_base()
            .join("trim")
            .join(plan::fresh_install_id(later.operation_id).to_string())
            .join("state-3"),
    );
    kept.journey.install(&later).await?;
    kept.now_installed_in(&later.locations);
    kept.journey.use_wrapper("purge")?;
    kept.purge(4).await?;

    let review = kept.review(5, untouched()).await?;
    assert_eq!(review.storage, "new");
    assert!(!review.text.contains(REUSE));
    unchanged(&before, &snapshot(&keep.locations)?)?;
    Ok(())
}

#[tokio::test]
async fn a_second_keep_is_reused_in_the_same_folders() -> Result<()> {
    let mut kept = KeptJourney::new()?;
    let (_, first, _) = kept.install(1, untouched()).await?;
    let retained = seed_retained(&kept.journey.fixture)?;
    kept.keep(2).await?;
    let (_, second, _) = kept.install(3, untouched()).await?;
    kept.keep(4).await?;
    let (review, third, _) = kept.install(5, untouched()).await?;
    assert_eq!(review.storage, "kept");
    assert_eq!(third.record.locations, first.record.locations);
    let ids = [&first, &second, &third].map(|installed| installed.record.install_id);
    assert!(ids[0] != ids[1] && ids[1] != ids[2] && ids[0] != ids[2]);
    retained.assert_preserved()
}

#[tokio::test]
async fn the_newest_of_two_kept_installations_wins_and_the_other_can_be_named() -> Result<()> {
    let (mut kept, retained) = KeptJourney::installed().await?;
    drop(retained);
    let older = kept.keep(2).await?;
    let (_, newer, _) = kept.install(3, all(&kept.elsewhere("second"))).await?;
    kept.keep(4).await?;

    let newest = kept.review(5, untouched()).await?;
    assert_eq!(newest.operation.locations, newer.record.locations);
    assert!(
        newest.text.contains(&older.locations.data),
        "the other kept data is named: {}",
        newest.text
    );
    let named = kept.review(6, all(&kept.default_base())).await?;
    assert_eq!(named.storage, "kept");
    assert_eq!(named.operation.locations, older.locations);
    Ok(())
}

#[tokio::test]
async fn only_the_newest_keep_decides_when_nobody_named_a_folder() -> Result<()> {
    for gone in [false, true] {
        let (mut kept, older, newest) = KeptJourney::two_keeps().await?;
        if gone {
            fs::remove_dir_all(&newest.locations.data)?;
            fs::remove_dir_all(&newest.locations.state)?;
        } else {
            Connection::open(Path::new(&newest.locations.state).join(REGISTRY))?.pragma_update(
                None,
                "user_version",
                777_077,
            )?;
        }
        let before = [&older, &newest].map(|keep| snapshot(&keep.locations));

        // The person who names the base folders of the older Keep gets it.
        let named = kept.review(5, all(&kept.default_base())).await?;
        assert_eq!(named.storage, "kept", "{named:?}");
        assert_eq!(named.operation.locations, older.locations);

        let (review, installed, result) = kept.install(6, untouched()).await?;
        assert_eq!(review.storage, "new", "gone {gone}: {}", review.text);
        assert!(!review.text.contains(REUSE), "{}", review.text);
        assert!(review.text.contains(NEW_STORAGE), "{}", review.text);
        assert!(review.text.contains(&older.locations.data));
        assert!(installed.record.locations != older.locations);
        let done = summary(&result)?;
        assert!(done.contains(ADD_AGAIN), "{done}");
        assert!(done.contains(&older.locations.data), "{done}");
        for text in [&review.text, done] {
            // Custom folders do not hide that the format is another one.
            assert_eq!(text.contains(OTHER_FORMAT), !gone, "{text}");
            assert_eq!(text.contains(&newest.locations.data), !gone || text != done);
        }
        for (keep, before) in [&older, &newest].into_iter().zip(before) {
            unchanged(&before?, &snapshot(&keep.locations)?)?;
        }
    }
    Ok(())
}

#[tokio::test]
async fn two_newest_keeps_with_the_same_time_stop_setup() -> Result<()> {
    let (kept, older, newest) = KeptJourney::two_keeps().await?;
    let path = kept.history(&older);
    let mut saved: ActiveSetup = serde_json::from_slice(&fs::read(&path)?)?;
    let active: ActiveSetup = serde_json::from_slice(&kept.active()?)?;
    saved.admitted_unix_ms = active.admitted_unix_ms;
    write(&path, &canonical(&saved))?;
    let error = kept.refused(5, untouched()).await?;
    assert!(error.contains("kept_data_ambiguous"), "{error}");
    // Named base folders decide between the two.
    for (id, keep, base) in [
        (6, &older, kept.default_base()),
        (7, &newest, kept.elsewhere("second")),
    ] {
        assert_eq!(
            kept.review(id, all(&base)).await?.operation.locations,
            keep.locations
        );
    }
    assert_eq!(
        kept.review(8, all(&kept.elsewhere("third"))).await?.storage,
        "new"
    );

    // Another settled setup of the same folders at that time ends nothing.
    // Its name sorts first, so Setup reads it before the Keep.
    let id = Incarnation::from_bytes(*b"\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\x01");
    saved.operation.operation_id = id;
    saved.operation.options.delete_indexes = IndexDeletion::Purge;
    write(&kept.history(&saved.operation), &canonical(&saved))?;
    let error = kept.refused(9, all(&kept.default_base())).await?;
    assert!(error.contains("kept_data_ambiguous"), "{error}");
    Ok(())
}

#[tokio::test]
async fn a_leftover_cache_of_deleted_kept_data_stays_out_of_new_storage() -> Result<()> {
    let (kept, older, newest) = KeptJourney::two_keeps().await?;
    // Only the history still names the older Keep.
    assert!(kept.history(&older).try_exists()?);
    for keep in [&older, &newest] {
        fs::remove_dir_all(&keep.locations.data)?;
        fs::remove_dir_all(&keep.locations.state)?;
        for remaining in [&keep.locations.cache, &keep.locations.logs] {
            let error = kept.refused(5, all(Path::new(remaining))).await?;
            assert!(error.starts_with("location_refused: "), "{error}");
        }
    }
    assert_eq!(kept.review(6, untouched()).await?.storage, "new");
    Ok(())
}

#[tokio::test]
async fn setup_names_at_most_twenty_kept_folders() -> Result<()> {
    let (mut kept, older, newest) = KeptJourney::two_keeps().await?;
    let saved: ActiveSetup = serde_json::from_slice(&fs::read(kept.history(&older))?)?;
    let mut last = String::new();
    // Eight Keeps have 32 folders. The two real ones are the newest.
    for number in 1..=6_u8 {
        let base = kept.elsewhere(&format!("copy {number}"));
        let moved =
            |path: &str| path.replace(&display_path(&kept.default_base()), &display_path(&base));
        let mut copy = saved.clone();
        copy.operation.operation_id = Incarnation::from_bytes([0x60 + number; 16]);
        copy.admitted_unix_ms -= u64::from(number);
        let locations = &mut copy.operation.locations;
        for path in [
            &mut locations.data,
            &mut locations.state,
            &mut locations.cache,
            &mut locations.logs,
        ] {
            *path = moved(path);
            fs::create_dir_all(&*path)?;
            last.clone_from(path);
        }
        let Target::Remove { installation } = &mut copy.target else {
            bail!("the fixture did not uninstall");
        };
        installation.record.locations = copy.operation.locations.clone();
        write(&kept.history(&copy.operation), &canonical(&copy))?;
    }
    let (review, _, result) = kept.install(5, all(&kept.elsewhere("fresh"))).await?;
    let done = summary(&result)?;
    for text in [&review.text, done] {
        assert_eq!(text.matches("  - ").count(), 21, "{text}");
        assert!(text.contains("  - and 12 more\r\n"), "{text}");
        assert!(text.contains(ADD_AGAIN), "{text}");
    }
    assert!(review.text.contains(&newest.locations.data));
    kept.keep(6).await?;
    let error = kept.refused(7, all(Path::new(&last))).await?;
    assert!(error.starts_with("location_refused: "), "{error}");
    Ok(())
}

#[test]
fn the_base_folders_of_earlier_layouts_are_known() {
    let bases = |namespace: &str| {
        setup_role::kept::bases(&storage(r"C:\AIRK\program", Path::new(namespace)))
            .map(|base| display_path(&base))
    };
    let id = "6c".repeat(16);
    assert_eq!(bases(r"D:\My AIRK"), [(); 4].map(|()| r"D:\My AIRK"));
    assert_eq!(
        bases(&format!(r"D:\My AIRK\trim\{id}\state-1")),
        [(); 4].map(|()| r"D:\My AIRK")
    );
    let mut unknown = storage(r"C:\AIRK\program", Path::new(r"D:\My AIRK"));
    unknown.data = r"D:\elsewhere".into();
    assert_eq!(
        setup_role::kept::bases(&unknown)[0],
        Path::new(r"D:\elsewhere")
    );
}

pub(super) fn failed_first_pass(locations: &Folders, name: &str) -> Result<()> {
    use airk_core::service::{JobKind, JobOutcome, RequestKey};
    use airk_store::service::{ProjectLease, collection::Collection, registry::ServiceRegistry};

    let state = Path::new(&locations.state);
    let data = Path::new(&locations.data);
    let source = state.with_file_name(format!("source-{name}"));
    let project = register_folder(state, data, &source, name, "note.txt", b"source file")?;
    let id = |number| Incarnation::from_bytes([number; 16]);
    Collection::initialize(data, &project.root, &project.collection, id(0x32))?;
    let mut registry = ServiceRegistry::open(state, id(0x33))?;
    let (namespace, epoch) = registry.request_epoch()?;
    let nonce = airk_kernel::service_broker::new_instance_id;
    let job = registry.enqueue(
        project.binding,
        nonce()?,
        &RequestKey {
            namespace,
            epoch,
            nonce: nonce()?,
        },
        JobKind::Index,
    )?;
    let mut lease = ProjectLease::acquire(state, project.binding)?;
    registry.admit_worker(&mut lease)?;
    registry
        .claim_job_id(&lease, job.id)?
        .context("missing first indexing")?;
    registry.complete_job(
        &lease,
        job.id,
        JobOutcome::Failed {
            code: "source_unavailable".into(),
        },
    )?;
    Ok(())
}

#[tokio::test]
async fn g15_kept_data_finish_and_review_name_the_unindexed_folder_without_a_rebuild() -> Result<()>
{
    let (mut kept, retained) = KeptJourney::installed().await?;
    drop(retained);
    let keep = kept.keep(2).await?;
    failed_first_pass(&keep.locations, "new-folder")?;
    let request = kept.journey.request.clone();
    let (review, _, result) = kept.install(3, untouched()).await?;
    assert_eq!(review.storage, "kept");
    let done = summary(&result)?;
    for text in [review.text.as_str(), done] {
        assert!(text.contains("Nothing is indexed again."), "{text}");
        assert_eq!(text.matches("AIRK has not indexed this folder yet: \"new-folder\". Open it in AIRK Management to see why.").count(), 1, "{text}");
        assert!(
            !text.contains("Files kept in place and other setup observations"),
            "{text}"
        );
        assert!(!text.contains(REINDEX), "{text}");
    }
    assert_eq!(field(request, RecoveryField::KeepsIndexes)?, "true");
    let receipt = files::read_receipt(
        Path::new(&keep.locations.state),
        &review.operation.operation_id,
    )?
    .context("completion receipt missing")?;
    assert!(receipt.leftovers.iter().any(
        |item| item.item == "new-folder" && item.reason == "the folder has never been indexed"
    ));
    assert!(rebuilds(&keep.locations.state)?.is_empty());
    Ok(())
}

#[tokio::test]
async fn g15_in_place_repair_reports_both_folders_without_rebuilds() -> Result<()> {
    let mut same = SamePackage::new()?;
    same.operation.kind = OperationKind::Repair;
    same.operation.options.start = false;
    for name in ["a", "b"] {
        failed_first_pass(&same.original.record.locations, name)?;
    }
    fs::remove_file(same.installed_guide())?;
    let review = same.review().await?;
    let notice = "AIRK has not indexed these folders yet: \"a\", \"b\". Open them in AIRK Management to see why.";
    let plan = summary(&review)?;
    assert!(
        plan.contains("keeps its indexes, state, cache and logs"),
        "{plan}"
    );
    assert!(plan.contains(notice), "{plan}");
    let prior = files::read_installation()?.context("repair installation missing")?;
    same.run(
        SetupMode::Prepare,
        ManagedPlacement::Initial(ReviewedPlacement {
            transition: Transition::Retain,
            prior_digest: Some(prior.pointer.record_sha256),
            bases: [None, None, None, None],
            unchosen: [false; 4],
            operation_digest: None,
        }),
    )
    .await?;
    let request = same.folder.join("operation-request.json");
    place_fixture_payload(&same.operation, &request)?;
    run_inno_test_request(request.clone(), SetupMode::Complete).await?;
    run_inno_test_request(request.clone(), SetupMode::SealInno).await?;
    reuse::report(&request, false)?;
    let result = installer_result(&same.folder)?;
    let report = summary(&result)?;
    assert!(
        report.contains("Your indexes and saved service settings were kept."),
        "{report}"
    );
    assert!(report.contains(notice), "{report}");
    assert_eq!(field(request, RecoveryField::KeepsIndexes)?, "true");
    Ok(())
}

#[tokio::test]
async fn an_index_that_became_old_after_the_review_needs_a_new_review() -> Result<()> {
    let (kept, retained) = KeptJourney::installed().await?;
    drop(retained);
    let keep = kept.keep(2).await?;
    let review = kept.review(3, untouched()).await?;
    assert_eq!(review.storage, "kept");
    let settled = kept.active()?;
    Connection::open(index_database(&keep.locations)?)?.pragma_update(None, "user_version", 4)?;
    for mode in [SetupMode::ConfirmReview, SetupMode::Prepare] {
        let error = kept.approved(&review, mode).await.unwrap_err();
        assert!(
            format!("{error:#}").starts_with("setup_review_changed: "),
            "{error:#}"
        );
    }
    assert_eq!(kept.active()?, settled);
    let again = kept.review(4, untouched()).await?;
    assert_eq!(again.storage, "kept_reindex");
    kept.prepare(&again).await
}

#[tokio::test]
async fn a_refused_rebuild_is_not_called_indexed_again() -> Result<()> {
    let (mut kept, retained) = KeptJourney::installed().await?;
    drop(retained);
    kept.approve_index("My notes")?;
    let keep = kept.keep(2).await?;
    Connection::open(index_database(&keep.locations)?)?.pragma_update(None, "user_version", 4)?;
    let mut registry = Connection::open(Path::new(&keep.locations.state).join(REGISTRY))?;
    let project: String =
        registry.query_row("SELECT binding FROM projects", [], |row| row.get(0))?;
    // The queue holds at most 1024 jobs.
    let full = registry.transaction()?;
    for number in 0..1024 {
        full.execute(
            "INSERT INTO service_jobs(id,project,kind,state,epoch,attempts) VALUES(?1,?2,'verify','pending',0,0)",
            rusqlite::params![format!("{number:064x}"), project],
        )?;
    }
    full.commit()?;
    drop(registry);

    let request = kept.journey.request.clone();
    let (review, _, result) = kept.install(3, untouched()).await?;
    assert_eq!(review.storage, "kept_reindex");
    assert_eq!(
        field(request, RecoveryField::KeepsIndexes)?,
        "reindex_refused"
    );
    assert!(rebuilds(&keep.locations.state)?.is_empty());
    let done = summary(&result)?;
    assert!(done.contains("\"My notes\""), "{done}");
    assert!(!done.contains("indexed again"), "{done}");
    assert!(
        done.contains("Try Rebuild index in AIRK Management"),
        "{done}"
    );
    Ok(())
}

#[tokio::test]
async fn a_resumed_setup_reports_an_index_as_it_is_now() -> Result<()> {
    for available in [true, false] {
        let (mut kept, retained) = KeptJourney::installed().await?;
        drop(retained);
        kept.approve_index("My notes")?;
        let keep = kept.keep(2).await?;
        let database = index_database(&keep.locations)?;
        let version = |number: i64| -> Result<()> {
            Ok(Connection::open(&database)?.pragma_update(None, "user_version", number)?)
        };
        let current =
            Connection::open(&database)?
                .pragma_query_value(None, "user_version", |row| row.get(0))?;
        version(4)?;
        let review = kept.review(3, untouched()).await?;
        assert_eq!(review.storage, "kept_reindex");
        kept.prepare(&review).await?;

        // Setup stopped here. Until it resumes, the index changes.
        let collection = database
            .ancestors()
            .find(|path| {
                path.parent()
                    .is_some_and(|parent| parent.ends_with("collections-1.4"))
            })
            .context("the index is in no collection")?;
        if available {
            version(current)?;
        } else {
            fs::rename(collection, collection.with_extension("moved"))?;
        }
        let request = kept.journey.request.clone();
        let (_, result) = kept.complete(&review).await?;
        assert!(rebuilds(&keep.locations.state)?.is_empty());
        let done = summary(&result)?;
        if available {
            // The index is already current by the time Complete runs, so this
            // call enqueued nothing and must not claim a rebuild.
            assert!(
                done.contains("Nothing is indexed again.")
                    && !done.contains("queued it for rebuilding")
                    && !done.contains("queued these indexes for rebuilding")
                    && !done.contains("Try Rebuild index in AIRK Management"),
                "current index on resume must not claim a rebuild: {done}"
            );
            assert_eq!(field(request, RecoveryField::KeepsIndexes)?, "true");
        } else {
            assert!(
                done.contains("AIRK cannot rebuild the index of \"My notes\" because its stored index folder is missing. After Setup, open AIRK Management, remove the folder, then add it again with a new name.")
                    && !done.contains("indexed again")
                    && !done.contains("Try Rebuild index in AIRK Management"),
                "vanished index on resume must give the missing-storage instructions: {done}"
            );
            assert_eq!(
                field(request, RecoveryField::KeepsIndexes)?,
                "reindex_refused"
            );
        }
    }
    Ok(())
}

#[tokio::test]
async fn missing_or_replaced_kept_folders_stop_setup_and_separate_folders_work() -> Result<()> {
    for replaced in [false, true] {
        let (kept, retained) = KeptJourney::installed().await?;
        drop(retained);
        let keep = kept.keep(2).await?;
        let data = Path::new(&keep.locations.data);
        fs::rename(data, data.with_extension("moved"))?;
        if replaced {
            airk_ipc::endpoint::prepare_root(data)?;
        }
        for bases in [untouched(), all(&kept.default_base())] {
            let error = kept.refused(3, bases).await?;
            assert!(error.contains("kept_data_unverified"), "{error}");
        }
        let review = kept.review(4, all(&kept.elsewhere("separate"))).await?;
        assert_eq!(review.storage, "new");
    }
    Ok(())
}

#[tokio::test]
async fn kept_data_that_the_person_deleted_starts_empty() -> Result<()> {
    let (mut kept, retained) = KeptJourney::installed().await?;
    drop(retained);
    let keep = kept.keep(2).await?;
    fs::remove_dir_all(&keep.locations.data)?;
    fs::remove_dir_all(&keep.locations.state)?;
    let (review, installed, _) = kept.install(3, untouched()).await?;
    assert_eq!(review.storage, "new");
    assert!(review.text.contains("no longer"), "{}", review.text);
    assert!(review.text.contains(&keep.locations.state));
    assert_ne!(installed.record.locations, keep.locations);
    Ok(())
}

#[tokio::test]
async fn damaged_kept_data_stops_setup_without_a_change() -> Result<()> {
    let (kept, retained) = KeptJourney::installed().await?;
    drop(retained);
    let keep = kept.keep(2).await?;
    let registry = Path::new(&keep.locations.state).join(REGISTRY);
    let index = index_database(&keep.locations)?;
    let healthy = fs::read(&registry)?;
    // This build's schema number with other tables: no format check tells
    // another build from damage, so Setup does not guess.
    Connection::open(&registry)?.execute_batch("DROP TABLE service_requests")?;
    let other_tables = fs::read(&registry)?;
    for bytes in [b"unknown service registry format".to_vec(), other_tables] {
        fs::write(&registry, &bytes)?;
        let before = snapshot(&keep.locations)?;
        let error = kept.refused(3, untouched()).await?;
        assert!(error.contains("kept_data_format_unsupported"), "{error}");
        unchanged(&before, &snapshot(&keep.locations)?)?;
    }
    fs::write(&registry, &healthy)?;
    // An index written by a later schema version is still refused as unsupported.
    Connection::open(&index)?.pragma_update(None, "user_version", 32767)?;
    let error = kept.refused(4, untouched()).await?;
    assert!(error.contains("kept_data_format_unsupported"), "{error}");
    let separate = kept.review(5, all(&kept.elsewhere("separate"))).await?;
    assert_eq!(separate.storage, "new");
    Ok(())
}

#[tokio::test]
async fn damaged_kept_index_keeps_settings_and_healthy_sibling_and_rebuilds() -> Result<()> {
    let (mut kept, retained) = KeptJourney::installed().await?;
    drop(retained);
    kept.approve_index("My notes")?;
    let keep = kept.keep(2).await?;
    // Locate "My notes" database before adding the healthy sibling so we corrupt "My notes" only.
    let damaged_db = index_database(&keep.locations)?;
    // Seed a second healthy sibling index in the same kept storage.
    let sibling_src = kept
        .journey
        .fixture
        .pointer
        .parent()
        .unwrap()
        .parent()
        .unwrap()
        .join("kept-healthy-src");
    let (_, healthy_db) = super::register_real_indexed_folder(
        Path::new(&keep.locations.state),
        Path::new(&keep.locations.data),
        &sibling_src,
        "kept-healthy",
        "ok.txt",
        b"healthy kept sibling\n",
    )?;
    let healthy_before = fs::read(&healthy_db)?;
    // Corrupt "My notes" index database while leaving the registry and healthy sibling intact.
    fs::write(&damaged_db, b"no database at all")?;

    let review = kept.review(3, untouched()).await?;
    assert_eq!(review.storage, "kept_reindex");
    assert!(
        review.text.contains("\"My notes\"")
            && review.text.contains(REINDEX)
            && !review
                .text
                .contains("Setup will use the kept indexes and settings"),
        "kept review with damaged index must disclose rebuild truthfully: {}",
        review.text
    );
    assert_eq!(fs::read(&healthy_db)?, healthy_before);

    kept.prepare(&review).await?;
    assert_eq!(
        field(kept.journey.request.clone(), RecoveryField::KeepsIndexes)?,
        "reindex"
    );
    kept.place(&review.operation)?;
    let request = kept.journey.request.clone();
    let (_, result) = kept.complete(&review).await?;
    assert_eq!(field(request, RecoveryField::KeepsIndexes)?, "reindex");
    let queued = rebuilds(&keep.locations.state)?;
    assert_eq!(queued.len(), 1, "{queued:?}");
    assert_eq!(queued[0].1, "pending");
    assert_eq!(fs::read(&healthy_db)?, healthy_before);
    let done = summary(&result)?;
    assert!(
        done.contains("saved service settings and any healthy indexes")
            && done.contains("AIRK queued these indexes for rebuilding.")
            && done.contains("Use Add folder with a new name")
            && !done.contains("uses the kept indexes and saved service settings")
            && done.contains("My notes"),
        "kept completion summary must be truthful when an index is rebuilt: {done}"
    );
    Ok(())
}

#[tokio::test]
async fn an_old_index_format_keeps_the_settings_and_is_indexed_again_once() -> Result<()> {
    let (mut kept, retained) = KeptJourney::installed().await?;
    drop(retained);
    kept.approve_index("My notes")?;
    let keep = kept.keep(2).await?;
    Connection::open(index_database(&keep.locations)?)?.pragma_update(None, "user_version", 4)?;
    let kept_files = || snapshot(&keep.locations).map(without_reader_files);
    let before = kept_files()?;
    let catalog = catalog_rows(&keep.locations.state)?;

    let review = kept.review(3, untouched()).await?;
    assert_eq!(review.storage, "kept_reindex");
    assert_eq!(review.operation.locations, keep.locations);
    assert!(review.text.contains("\"My notes\""), "{}", review.text);
    assert!(review.text.contains(REINDEX), "{}", review.text);
    assert!(
        !review.text.contains("without indexing them again"),
        "{}",
        review.text
    );
    unchanged(&before, &kept_files()?)?;

    // Admission alone queues nothing, so a cancelled Setup leaves the registry.
    kept.prepare(&review).await?;
    assert_eq!(without_receipts(kept_files()?), without_receipts(before));
    assert_eq!(
        field(kept.journey.request.clone(), RecoveryField::KeepsIndexes)?,
        "reindex"
    );

    kept.place(&review.operation)?;
    for boundary in ["placed", "record", "pointer", "started"] {
        arm_interruption(boundary);
        let error = kept
            .journey
            .run(&review.operation, SetupMode::Complete)
            .await
            .expect_err("the interruption was armed");
        assert!(format!("{error:#}").contains("fixture interrupted"));
        assert_eq!(rebuilds(&keep.locations.state)?.len(), 1, "{boundary}");
        assert_eq!(
            field(kept.journey.request.clone(), RecoveryField::KeepsIndexes)?,
            "reindex",
            "{boundary}"
        );
    }
    let request = kept.journey.request.clone();
    let (_, result) = kept.complete(&review).await?;
    assert_eq!(field(request, RecoveryField::KeepsIndexes)?, "reindex");
    let queued = rebuilds(&keep.locations.state)?;
    assert_eq!(queued.len(), 1, "{queued:?}");
    assert_eq!(queued[0].1, "pending");
    assert_eq!(catalog_rows(&keep.locations.state)?, catalog);
    let done = summary(&result)?;
    assert!(done.contains("\"My notes\""), "{done}");
    assert!(
        done.contains("AIRK queued these indexes for rebuilding."),
        "{done}"
    );
    Ok(())
}

#[tokio::test]
async fn another_registry_version_gets_new_storage_and_stays_untouched() -> Result<()> {
    for change in [
        "PRAGMA user_version=777077",
        "UPDATE index_catalog_meta SET authority_contract=77",
    ] {
        let (mut kept, retained) = KeptJourney::installed().await?;
        drop(retained);
        let keep = kept.keep(2).await?;
        Connection::open(Path::new(&keep.locations.state).join(REGISTRY))?
            .execute_batch(change)
            .with_context(|| change.to_owned())?;
        let before = snapshot(&keep.locations)?;

        // Naming the base folders of the Keep changes nothing about that.
        let named = kept.review(3, all(&kept.default_base())).await?;
        assert_eq!(named.storage, "new", "{change}");
        let (review, installed, result) = kept.install(4, untouched()).await?;
        assert_eq!(review.storage, "new", "{change}");
        assert!(review.text.contains(NEW_STORAGE), "{}", review.text);
        assert!(review.text.contains("Add your folders again"));
        assert!(!review.text.contains(REUSE));
        let done = summary(&result)?;
        for path in keep.locations.retained_paths() {
            assert!(review.text.contains(path), "{path}: {}", review.text);
            assert!(done.contains(path), "{path}: {done}");
        }
        assert!(done.contains("Add your folders again"), "{done}");
        assert_ne!(installed.record.locations.data, keep.locations.data);
        unchanged(&before, &snapshot(&keep.locations)?)?;
    }
    Ok(())
}

#[tokio::test]
async fn kept_folders_of_another_layout_are_named_and_never_opened() -> Result<()> {
    let mut kept = KeptJourney::new()?;
    // 1.9 kept its data in <base>\data\indexes and its siblings.
    let mut first = kept.journey.operation(1, OperationKind::Install);
    first.locations = storage(&first.locations.program, &kept.default_base());
    airk_ipc::endpoint::prepare_root(&kept.default_base())?;
    kept.journey.install(&first).await?;
    kept.now_installed_in(&first.locations);
    write(
        &Path::new(&first.locations.state).join(REGISTRY),
        b"a registry of AIRK 1.9",
    )?;
    let keep = kept.keep(2).await?;
    let before = snapshot(&keep.locations)?;

    // New storage must not begin inside a folder that Setup leaves alone.
    let data = Path::new(&keep.locations.data);
    for inside in [
        data.to_owned(),
        data.join("new"),
        keep.locations.logs.clone().into(),
    ] {
        let error = kept.refused(4, all(&inside)).await?;
        assert!(error.starts_with("location_refused: "), "{error}");
        assert!(error.contains(&display_path(&inside)), "{error}");
    }
    unchanged(&before, &snapshot(&keep.locations)?)?;

    let (review, installed, _) = kept.install(3, untouched()).await?;
    assert_eq!(review.storage, "new");
    assert!(review.text.contains(NEW_STORAGE), "{}", review.text);
    assert!(review.text.contains(&keep.locations.state));
    assert!(Path::new(&installed.record.locations.state).starts_with(kept.default_base()));

    // The same holds when only the history still names the kept folders.
    kept.purge(4).await?;
    let error = kept.refused(5, all(data)).await?;
    assert!(error.starts_with("location_refused: "), "{error}");
    unchanged(&before, &snapshot(&keep.locations)?)?;
    Ok(())
}

#[tokio::test]
async fn a_file_left_in_the_program_folder_stops_reuse() -> Result<()> {
    let (kept, retained) = KeptJourney::installed().await?;
    kept.keep(2).await?;
    let left = kept.journey.program().join("notes.txt");
    write(&left, b"left by an unfinished cleanup")?;
    let error = kept.refused(3, untouched()).await?;
    assert!(error.contains("kept_program_cleanup_incomplete"), "{error}");
    assert_eq!(fs::read(left)?, b"left by an unfinished cleanup");
    retained.assert_preserved()
}

#[tokio::test]
async fn an_interrupted_reuse_continues_the_original_request() -> Result<()> {
    for boundary in ["drain", "placed", "pointer"] {
        let (mut kept, retained) = KeptJourney::installed().await?;
        let keep = kept.keep(2).await?;
        let review = kept.review(3, untouched()).await?;
        arm_interruption(boundary);
        let mut interrupted = kept.prepare(&review).await;
        if interrupted.is_ok() {
            kept.place(&review.operation)?;
            interrupted = kept
                .journey
                .run(&review.operation, SetupMode::Complete)
                .await;
        }
        let error = interrupted.expect_err("the interruption was armed");
        assert!(format!("{error:#}").contains("fixture interrupted"));

        // The next start of the same package finds and continues the request.
        let first_wrapper = kept.journey.request.clone();
        kept.journey.use_wrapper("next start")?;
        let next = kept
            .journey
            .request
            .with_file_name("operation-preview.json");
        let incoming = kept.journey.operation(4, OperationKind::Install);
        write(&next, &canonical(&incoming))?;
        let original = PathBuf::from(field(next, RecoveryField::MatchingInnoRequest)?);
        assert_eq!(fs::read(&original)?, canonical(&review.operation));
        let resume = installer_result(original.parent().unwrap())?;
        assert_eq!(resume["action"], "resume");
        assert_eq!(
            field(original.clone(), RecoveryField::KeepsIndexes)?,
            "true",
            "{boundary}"
        );
        assert_eq!(field(original, RecoveryField::Data)?, keep.locations.data);

        kept.journey.request = first_wrapper;
        if boundary == "drain" {
            kept.journey
                .run(&review.operation, SetupMode::Prepare)
                .await?;
        }
        let (installed, result) = kept.complete(&review).await?;
        assert_eq!(installed.record.locations, keep.locations);
        assert!(
            summary(&result)?.contains("uses the kept indexes and saved service settings"),
            "{boundary}: {result}"
        );
        retained.assert_preserved()?;
    }
    Ok(())
}

#[tokio::test]
async fn reuse_survives_an_interruption_before_admission() -> Result<()> {
    let (mut kept, retained) = KeptJourney::installed().await?;
    let keep = kept.keep(2).await?;
    let settled = kept.active()?;
    let review = kept.review(3, untouched()).await?;
    kept.approved(&review, SetupMode::ConfirmReview).await?;
    // Setup stopped after it archived the Keep and before it owned the slot.
    let history = kept.journey.fixture.pointer.with_file_name("setup-history");
    write(
        &history.join(format!("{}.json", keep.operation_id)),
        &settled,
    )?;
    assert_eq!(kept.active()?, settled);
    let (again, installed, _) = kept.install(4, untouched()).await?;
    assert_eq!(again.storage, "kept");
    assert_eq!(installed.record.locations, keep.locations);
    retained.assert_preserved()
}

#[tokio::test]
async fn another_package_takes_over_an_interrupted_reuse_with_the_kept_data() -> Result<()> {
    let (mut kept, retained) = KeptJourney::installed().await?;
    let keep = kept.keep(2).await?;
    let review = kept.review(3, untouched()).await?;
    arm_interruption("prepared");
    kept.prepare(&review)
        .await
        .expect_err("the interruption was armed");
    let expired = review.operation.expires_unix_ms + 1;
    PLATFORM.with_borrow(|platform| platform.as_ref().unwrap().reinstall_time.set(expired));

    let mut next = kept.journey.operation(5, OperationKind::Install);
    next.created_unix_ms = expired;
    next.expires_unix_ms = expired + 60_000;
    let takeover = kept.review_operation(next, untouched()).await?;
    assert_eq!(takeover.storage, "kept");
    assert_eq!(takeover.operation.locations, keep.locations);
    kept.prepare(&takeover).await?;
    let (installed, _) = kept.complete(&takeover).await?;
    assert_eq!(installed.record.locations, keep.locations);
    retained.assert_preserved()
}

#[tokio::test]
async fn kept_data_that_changed_after_the_review_needs_a_new_review() -> Result<()> {
    let (kept, retained) = KeptJourney::installed().await?;
    drop(retained);
    let keep = kept.keep(2).await?;
    let review = kept.review(3, untouched()).await?;
    let settled = kept.active()?;
    Connection::open(Path::new(&keep.locations.state).join(REGISTRY))?.pragma_update(
        None,
        "user_version",
        777_077,
    )?;
    let error = kept.prepare(&review).await.unwrap_err();
    assert!(
        format!("{error:#}").contains("setup_review_changed"),
        "{error:#}"
    );
    assert_eq!(kept.active()?, settled);
    assert!(!kept.journey.fixture.pointer.try_exists()?);
    Ok(())
}

#[tokio::test]
async fn a_settled_schema_one_uninstall_gets_new_storage_and_keeps_its_files() -> Result<()> {
    for consent in [false, true] {
        let mut kept = KeptJourney::new()?;
        let keep = kept.schema_one_keep().await?;
        let settled = kept.active()?;
        let before = snapshot(&keep.locations)?;

        let error = kept
            .refused(3, all(Path::new(&keep.locations.data)))
            .await?;
        assert!(error.starts_with("location_refused: "), "{error}");

        // A reset that somebody still asks for is accepted and deletes nothing.
        let mut asked = kept.journey.operation(4, OperationKind::Install);
        asked.acknowledgements.predecessor_removal = consent;
        asked.acknowledgements.index_reset = consent;
        let review = kept.review_operation(asked, untouched()).await?;
        assert_eq!(review.storage, "new");
        assert!(review.text.contains("1.8.213"), "{}", review.text);
        assert!(review.text.contains(NEW_STORAGE), "{}", review.text);
        assert!(review.text.contains("Add your folders again"));
        assert!(!review.text.contains("reset"), "{}", review.text);
        for path in keep.locations.retained_paths() {
            assert!(review.text.contains(path), "{path}: {}", review.text);
        }
        assert_eq!(kept.active()?, settled, "a review archives nothing");

        kept.journey
            .run(&review.operation, SetupMode::RetirePredecessor)
            .await?;
        let authority = kept.journey.fixture.pointer.parent().unwrap();
        assert!(!authority.join(transaction::ACTIVE_FILE).try_exists()?);
        assert_eq!(
            fs::read(
                authority
                    .join("setup-history")
                    .join(format!("{}.json", keep.operation_id))
            )?,
            settled
        );
        kept.prepare(&review).await?;
        let (installed, result) = kept.complete(&review).await?;
        assert_ne!(installed.record.locations.data, keep.locations.data);
        let done = summary(&result)?;
        for path in keep.locations.retained_paths() {
            assert!(done.contains(path), "{path}: {done}");
        }
        assert!(done.contains("Add your folders again"), "{done}");
        unchanged(&before, &snapshot(&keep.locations)?)?;

        // The archived uninstall still protects and names these folders.
        kept.purge(5).await?;
        let error = kept
            .refused(6, all(Path::new(&keep.locations.state)))
            .await?;
        assert!(error.starts_with("location_refused: "), "{error}");
        let later = kept.review(7, untouched()).await?;
        assert!(later.text.contains(&keep.locations.data), "{}", later.text);
        unchanged(&before, &snapshot(&keep.locations)?)?;
    }
    Ok(())
}

#[tokio::test]
async fn old_folders_that_an_earlier_release_emptied_are_not_named_as_kept_data() -> Result<()> {
    let mut kept = KeptJourney::new()?;
    let keep = kept.schema_one_keep().await?;
    // The reset of earlier releases left empty folders and the setup receipts.
    for path in keep.locations.retained_paths() {
        for entry in fs::read_dir(path)? {
            let entry = entry?.path();
            if entry.is_dir() {
                if !entry.ends_with("setup") {
                    fs::remove_dir_all(entry)?;
                }
            } else {
                fs::remove_file(entry)?;
            }
        }
    }
    let review = kept.review(3, untouched()).await?;
    assert_eq!(review.storage, "new");
    assert!(!review.text.contains("kept data"), "{}", review.text);
    assert!(
        !review.text.contains(&keep.locations.data),
        "{}",
        review.text
    );
    Ok(())
}

#[tokio::test]
async fn reinstalls_take_each_damaged_selection_through_setup_and_the_worker() -> Result<()> {
    use crate::setup_role::kept::rebuild_tests as real;
    use airk_core::service::{JobKind, RequestKey};
    use airk_kernel::service_broker::new_instance_id;
    use airk_store::service::registry::ServiceRegistry;

    let mut kept = KeptJourney::new()?;
    let (_, installed, _) = kept.install(1, untouched()).await?;
    let state = Path::new(&installed.record.locations.state);
    let data = Path::new(&installed.record.locations.data);
    let service = new_instance_id()?;
    let mut registry = if state.join(REGISTRY).is_file()
        && ServiceRegistry::open_saved(state)?
            .catalog_state()?
            .is_some_and(|catalog| catalog.activated)
    {
        ServiceRegistry::open(state, service)?
    } else {
        airk_host::catalog_test_fixture::authority_one(state, service)?
    };
    let project = real::register(
        &mut registry,
        state,
        &kept.elsewhere("rebuild-source"),
        data,
        "rebuild-notes",
        11,
    )?;
    let healthy = real::register(
        &mut registry,
        state,
        &kept.elsewhere("rebuild-sibling-source"),
        data,
        "healthy-notes",
        51,
    )?;
    let worker = real::start(state, &mut registry)?;
    for folder in [&project, &healthy] {
        let (namespace, epoch) = registry.saved_request_epoch()?;
        let job = registry.enqueue(
            folder.binding,
            new_instance_id()?,
            &RequestKey {
                namespace,
                epoch,
                nonce: new_instance_id()?,
            },
            JobKind::Index,
        )?;
        real::succeeded(&registry, job).await?;
    }
    drop(worker);
    registry.pause(healthy.binding, true)?;
    let healthy_path = real::collection(&healthy);
    let healthy_before = real::snapshot(&healthy_path)?;

    for (id, damage) in [
        (2, "truncated"),
        (4, "empty"),
        (6, "missing manifest"),
        (8, "missing slot"),
    ] {
        let before = registry
            .inspection(project.binding)?
            .context("inspection missing before Keep")?;
        drop(registry);
        kept.keep(id).await?;
        real::damage_index(&project, before.snapshot.incarnation, damage)?;
        let review = kept.review(id + 1, untouched()).await?;
        assert_eq!(review.storage, "kept_reindex", "{damage}: {}", review.text);
        assert!(
            review.text.contains("\"rebuild-notes\"") && review.text.contains(REINDEX),
            "{}",
            review.text
        );
        assert!(
            !review.text.contains("\"healthy-notes\""),
            "{}",
            review.text
        );
        kept.prepare(&review).await?;
        let (_, result) = kept.complete(&review).await?;
        let completion = summary(&result)?;
        assert!(
            completion.contains("AIRK queued these indexes for rebuilding.")
                && completion.contains("rebuild-notes"),
            "{completion}"
        );
        assert_eq!(real::snapshot(&healthy_path)?, healthy_before);
        assert!(queued_rebuild_jobs(state, healthy.binding)?.is_empty());
        let queued = queued_rebuild_jobs(state, project.binding)?;
        assert_eq!(queued.len(), 1, "{damage}: {queued:?}");
        registry = ServiceRegistry::open(state, new_instance_id()?)?;
        let job = registry.job(queued[0])?;
        let worker = real::start(state, &mut registry)?;
        real::succeeded(&registry, job).await?;
        drop(worker);
        real::check_rebuilt(&registry, &project, &before)
            .with_context(|| format!("after reinstall rebuilt {damage}"))?;
        assert_eq!(real::snapshot(&healthy_path)?, healthy_before);
    }
    Ok(())
}
