// SPDX-License-Identifier: Apache-2.0
//! The counts of agent calls, in one small database beside the registry
//! (Decision 191). `CONTRACT.md` beside this file has the rules.
//!
//! Every function blocks. The service calls them on a thread of their own, and
//! no agent call waits for one.
use airk_core::{
    agent_usage::{PERIODS, RETAINED_DAYS, UsageLoss, UtcDay},
    index_catalog::IndexId,
    usage::ClientFamily,
};
use rusqlite::{Connection, ErrorCode, OpenFlags, TransactionBehavior, params};
use std::{
    collections::{BTreeMap, BTreeSet},
    ffi::OsString,
    fs,
    io::{self, Read},
    path::{Path, PathBuf},
    time::{Duration, UNIX_EPOCH},
};

const DATABASE: &str = "agent-usage-1.sqlite3";
/// The one copy of a damaged database that is kept.
const DAMAGED: &str = "agent-usage-1.damaged.sqlite3";
const LABEL: &str = "airk.agent-usage/1";
const JOURNAL: &str = "-journal";
/// Another program, such as a backup, can hold the file for a moment.
const BUSY: Duration = Duration::from_secs(2);
/// The largest count that every reader of the reply holds exactly. Thirty days
/// of it are still far from the end of SQLite's integers.
const MAX_CALLS: u64 = (1 << 53) - 1;

/// An empty `folder` is the total of the agent, which no folder row takes part in.
const TABLES: &str = "
CREATE TABLE label(name TEXT NOT NULL, first_day INTEGER NOT NULL) STRICT;
CREATE TABLE calls(
  day INTEGER NOT NULL, agent TEXT NOT NULL, tool TEXT NOT NULL, folder TEXT NOT NULL,
  calls INTEGER NOT NULL CHECK(calls>0), failed INTEGER NOT NULL CHECK(failed BETWEEN 0 AND calls),
  PRIMARY KEY(day,agent,tool,folder)) STRICT, WITHOUT ROWID;
CREATE TABLE losses(day INTEGER NOT NULL, cause TEXT NOT NULL, PRIMARY KEY(day,cause)) STRICT, WITHOUT ROWID;
";

/// What one count is about. `None` is the agent's total.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct CallKey {
    pub day: UtcDay,
    pub agent: ClientFamily,
    pub tool: String,
    pub folder: Option<IndexId>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Calls {
    pub calls: u64,
    pub failed: u64,
}

impl Calls {
    pub fn add(&mut self, more: Self) {
        self.calls = self.calls.saturating_add(more.calls).min(MAX_CALLS);
        self.failed = self.failed.saturating_add(more.failed).min(self.calls);
    }
}

/// What the next save adds and deletes, in one transaction.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Batch {
    pub counted: BTreeMap<CallKey, Calls>,
    /// Days whose counts were given up.
    pub lost: BTreeSet<UtcDay>,
    /// Folders whose stored index was purged.
    pub purged: BTreeSet<IndexId>,
}

impl Batch {
    pub fn is_empty(&self) -> bool {
        self.counted.is_empty() && self.lost.is_empty() && self.purged.is_empty()
    }
}

/// The counts of one period, by agent, tool and folder.
pub type Period = BTreeMap<(ClientFamily, String, Option<IndexId>), Calls>;

/// What is stored now, for the periods of [`PERIODS`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Stored {
    pub first_day: UtcDay,
    pub incomplete: Option<UsageLoss>,
    pub periods: [Period; PERIODS.len()],
}

impl Stored {
    pub fn empty(today: UtcDay) -> Self {
        Self {
            first_day: today,
            incomplete: None,
            periods: Default::default(),
        }
    }

    /// Add counts that are not saved yet.
    pub fn include(&mut self, counted: &BTreeMap<CallKey, Calls>, today: UtcDay) {
        for (key, calls) in counted {
            for (days, period) in PERIODS.into_iter().zip(&mut self.periods) {
                let from = today.first_of(days).max(self.first_day);
                if (from..=today).contains(&key.day) {
                    let row = (key.agent, key.tool.clone(), key.folder);
                    period.entry(row).or_default().add(*calls);
                }
            }
        }
    }
}

/// Why nothing was read or saved. The database is as it was before.
#[derive(Debug)]
pub enum UsageFault {
    /// Another version of AIRK owns the file. Nothing was written.
    OtherVersion,
    Failed(anyhow::Error),
}

impl From<rusqlite::Error> for UsageFault {
    fn from(error: rusqlite::Error) -> Self {
        Self::Failed(error.into())
    }
}
impl From<io::Error> for UsageFault {
    fn from(error: io::Error) -> Self {
        Self::Failed(error.into())
    }
}

type Outcome<T> = Result<T, UsageFault>;

/// The database of one service. The service lease makes it the only owner.
pub struct AgentUsageFile {
    directory: PathBuf,
    /// The most pages that the database may have, as on a full disk.
    #[cfg(test)]
    pages: std::cell::Cell<Option<u32>>,
}

impl AgentUsageFile {
    /// `directory` is the private state folder of the service.
    pub fn new(directory: impl Into<PathBuf>) -> Self {
        Self {
            directory: directory.into(),
            #[cfg(test)]
            pages: Default::default(),
        }
    }

    /// Save a batch whole or not at all, and end the counts that are too old.
    pub fn save(&self, today: UtcDay, batch: &Batch) -> Outcome<()> {
        self.with(today, |db| {
            // A damaged copy cannot be searched, so a purge deletes it whole. This
            // comes first: after the commit nothing may fail, or the batch would
            // be counted again.
            self.end_copy(today, !batch.purged.is_empty())?;
            let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
            for (key, calls) in &batch.counted {
                tx.prepare_cached(
                    "INSERT INTO calls VALUES(?1,?2,?3,?4,?5,?6) ON CONFLICT DO UPDATE SET \
                     calls=min(calls+excluded.calls,?7),failed=min(failed+excluded.failed,?7)",
                )?
                .execute(params![
                    key.day.number(),
                    name(&key.agent)?,
                    key.tool,
                    key.folder.map(|id| id.to_string()).unwrap_or_default(),
                    integer(calls.calls),
                    integer(calls.failed),
                    integer(MAX_CALLS),
                ])?;
            }
            for day in &batch.lost {
                lose(&tx, *day, UsageLoss::NotSaved)?;
            }
            for folder in &batch.purged {
                tx.execute("DELETE FROM calls WHERE folder=?1", [folder.to_string()])?;
            }
            // Tomorrow stays, so a clock that is put back over midnight loses
            // nothing. A day after that can only come from a wrong clock.
            let kept = params![
                today.first_of(RETAINED_DAYS).number(),
                today.next().number()
            ];
            tx.execute("DELETE FROM calls WHERE day NOT BETWEEN ?1 AND ?2", kept)?;
            tx.execute("DELETE FROM losses WHERE day NOT BETWEEN ?1 AND ?2", kept)?;
            tx.execute(
                "UPDATE label SET first_day=?1",
                [covered(first_day(&tx)?, today).number()],
            )?;
            tx.commit()?;
            Ok(())
        })
    }

    pub fn read(&self, today: UtcDay) -> Outcome<Stored> {
        if !exists(&self.path(DATABASE))? {
            return Ok(Stored::empty(today));
        }
        self.with(today, |db| {
            let tx = db.transaction()?;
            let mut stored = Stored::empty(today);
            stored.first_day = covered(first_day(&tx)?, today);
            for (days, period) in PERIODS.into_iter().zip(&mut stored.periods) {
                let from = today.first_of(days).max(stored.first_day);
                *period = sums(&tx, from, today)?;
            }
            stored.incomplete = losses(&tx, today)?;
            Ok(stored)
        })
    }

    /// Run on the open database. A database that SQLite calls damaged is set
    /// aside, and the work runs once more on a new one.
    fn with<T>(&self, today: UtcDay, run: impl Fn(&mut Connection) -> Outcome<T>) -> Outcome<T> {
        // The connection is closed before the file gets another name.
        let once = || self.open(today).and_then(|mut db| run(&mut db));
        match once() {
            Err(UsageFault::Failed(error)) if damaged(&error) => {
                self.set_aside()?;
                once()
            }
            outcome => outcome,
        }
    }

    fn open(&self, today: UtcDay) -> Outcome<Connection> {
        let path = self.path(DATABASE);
        // Authorize the rollback journal before SQLite can replay it. WAL and
        // its sidecars belong to a format this writer never creates.
        let journal = suffixed(&path, JOURNAL);
        let has_journal = found(&journal)?
            .map(|metadata| require_own_file(&journal, &metadata))
            .transpose()
            .map_err(UsageFault::Failed)?
            .is_some();
        if let Some(metadata) = found(&path)? {
            require_own_file(&path, &metadata).map_err(UsageFault::Failed)?;
            if metadata.len() != 0 || has_journal {
                Self::probe(&path, has_journal)?;
            }
        } else if has_journal {
            return Err(UsageFault::OtherVersion);
        }
        let mut db = Connection::open_with_flags(
            &path,
            OpenFlags::SQLITE_OPEN_READ_WRITE
                | OpenFlags::SQLITE_OPEN_CREATE
                | OpenFlags::SQLITE_OPEN_NO_MUTEX
                | OpenFlags::SQLITE_OPEN_NOFOLLOW,
        )?;
        db.busy_timeout(BUSY)?;
        db.execute_batch("PRAGMA temp_store=MEMORY; PRAGMA secure_delete=ON;")?;
        #[cfg(test)]
        if let Some(pages) = self.pages.get() {
            db.pragma_update_and_check(None, "max_page_count", pages, |_| Ok(()))?;
        }
        if empty_database(&db)? {
            self.create(&mut db, today)?;
        } else if !ours(&db)? {
            return Err(UsageFault::OtherVersion);
        }
        Ok(db)
    }

    fn probe(path: &Path, has_journal: bool) -> Outcome<()> {
        let mut header = [0; 20];
        match fs::File::open(path)?.read_exact(&mut header) {
            // SQLite header bytes 18 and 19 name the WAL format. Do not open
            // it through SQLite, which could write or create shared memory.
            Ok(())
                if &header[..16] == b"SQLite format 3\0"
                    && header[18..20].iter().any(|&version| version > 1) =>
            {
                return Err(UsageFault::OtherVersion);
            }
            Ok(()) => {}
            Err(error) if error.kind() == io::ErrorKind::UnexpectedEof => {}
            Err(error) => return Err(error.into()),
        }
        let db = Connection::open_with_flags(
            path,
            OpenFlags::SQLITE_OPEN_READ_ONLY
                | OpenFlags::SQLITE_OPEN_NO_MUTEX
                | OpenFlags::SQLITE_OPEN_NOFOLLOW,
        )?;
        db.busy_timeout(BUSY)?;
        match ours(&db) {
            Ok(true) => Ok(()),
            Ok(false) if !has_journal && empty_database(&db)? => Ok(()),
            Ok(false) => Err(UsageFault::OtherVersion),
            Err(rusqlite::Error::SqliteFailure(code, _))
                if has_journal && code.extended_code == rusqlite::ffi::SQLITE_READONLY_ROLLBACK =>
            {
                drop(db);
                // SQLite needs a write to roll back a hot journal. Our label
                // never changes after creation. Read it without recovery first.
                let immutable = crate::sqlite::open_immutable(path).map_err(UsageFault::Failed)?;
                if ours(&immutable)? {
                    Ok(())
                } else {
                    Err(UsageFault::OtherVersion)
                }
            }
            Err(error) => Err(error.into()),
        }
    }

    /// The tables, the label and the first day appear together or not at all.
    fn create(&self, db: &mut Connection, today: UtcDay) -> Outcome<()> {
        let replaced = exists(&self.path(DAMAGED))?;
        let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
        tx.execute_batch(TABLES)?;
        tx.execute(
            "INSERT INTO label VALUES(?1,?2)",
            params![LABEL, today.number()],
        )?;
        if replaced {
            lose(&tx, today, UsageLoss::FileReplaced)?;
        }
        tx.commit()?;
        Ok(())
    }

    /// Give the damaged database another name, in place of an earlier copy. Its
    /// journal goes first: beside a new database it would be taken for its own.
    fn set_aside(&self) -> Outcome<()> {
        for suffix in [JOURNAL, ""] {
            let copy = suffixed(&self.path(DAMAGED), suffix);
            match fs::rename(suffixed(&self.path(DATABASE), suffix), &copy) {
                Err(error) if error.kind() == io::ErrorKind::NotFound => remove(&copy)?,
                renamed => renamed?,
            }
        }
        Ok(())
    }

    /// The damaged copy holds counts too, so it ends when they would.
    fn end_copy(&self, today: UtcDay, purging: bool) -> Outcome<()> {
        let copy = self.path(DAMAGED);
        let Some(metadata) = found(&copy)? else {
            return Ok(());
        };
        let written = metadata
            .modified()?
            .duration_since(UNIX_EPOCH)
            .map_or(0, |since| {
                u64::try_from(since.as_millis()).unwrap_or(u64::MAX)
            });
        let kept = today.first_of(RETAINED_DAYS)..=today.next();
        if purging || !kept.contains(&UtcDay::from_unix_ms(written)) {
            remove(&suffixed(&copy, JOURNAL))?;
            remove(&copy)?;
        }
        Ok(())
    }

    fn path(&self, name: &str) -> PathBuf {
        self.directory.join(name)
    }
}

/// The first day whose counts are all here. A clock that is put back before it
/// starts the coverage again.
fn covered(first: UtcDay, today: UtcDay) -> UtcDay {
    first.max(today.first_of(RETAINED_DAYS)).min(today)
}

fn first_day(db: &Connection) -> rusqlite::Result<UtcDay> {
    db.query_row("SELECT first_day FROM label", [], |row| {
        row.get(0).map(UtcDay::from_number)
    })
}

fn empty_database(db: &Connection) -> rusqlite::Result<bool> {
    let number = |name| db.pragma_query_value(None, name, |row| row.get::<_, i64>(0));
    let no_tables: bool =
        db.query_row("SELECT count(*)=0 FROM sqlite_schema", [], |row| row.get(0))?;
    Ok(no_tables && number("user_version")? == 0 && number("application_id")? == 0)
}

/// Whether the label table is there in its form and names this version.
fn ours(db: &Connection) -> rusqlite::Result<bool> {
    let labelled: bool = db.query_row(
        "SELECT count(*)=2 FROM pragma_table_info('label') WHERE name IN('name','first_day')",
        [],
        |row| row.get(0),
    )?;
    Ok(labelled
        && db.query_row(
            "SELECT EXISTS(SELECT 1 FROM label WHERE name=?1)",
            [LABEL],
            |row| row.get(0),
        )?)
}

fn lose(db: &Connection, day: UtcDay, cause: UsageLoss) -> Outcome<()> {
    db.execute(
        "INSERT OR IGNORE INTO losses VALUES(?1,?2)",
        params![day.number(), name(&cause)?],
    )?;
    Ok(())
}

/// The first cause that applies to a day that is still kept.
fn losses(db: &Connection, today: UtcDay) -> rusqlite::Result<Option<UsageLoss>> {
    let mut statement =
        db.prepare("SELECT DISTINCT cause FROM losses WHERE day BETWEEN ?1 AND ?2")?;
    let causes = statement.query_map(
        params![today.first_of(RETAINED_DAYS).number(), today.number()],
        |row| row.get::<_, String>(0),
    )?;
    let causes = causes.collect::<rusqlite::Result<Vec<_>>>()?;
    Ok(causes
        .into_iter()
        .filter_map(|cause| serde_json::from_value(cause.into()).ok())
        .min())
}

fn sums(db: &Connection, from: UtcDay, to: UtcDay) -> rusqlite::Result<Period> {
    let mut statement = db.prepare(
        "SELECT agent,tool,folder,sum(calls),sum(failed) FROM calls \
         WHERE day BETWEEN ?1 AND ?2 GROUP BY agent,tool,folder",
    )?;
    let mut rows = statement.query(params![from.number(), to.number()])?;
    let mut period = Period::new();
    while let Some(row) = rows.next()? {
        let folder: String = row.get(2)?;
        let folder = match folder.as_str() {
            "" => None,
            // The one writer of this table wrote an ID.
            id => match id.parse() {
                Ok(id) => Some(id),
                Err(_) => continue,
            },
        };
        // A program that this version does not know is another one.
        let agent = serde_json::from_value(row.get::<_, String>(0)?.into())
            .unwrap_or(ClientFamily::Unknown);
        let count = |at| row.get::<_, i64>(at).map(|n| u64::try_from(n).unwrap_or(0));
        period
            .entry((agent, row.get(1)?, folder))
            .or_default()
            .add(Calls {
                calls: count(3)?,
                failed: count(4)?,
            });
    }
    Ok(period)
}

/// The written name of a closed value.
fn name(value: &impl serde::Serialize) -> Outcome<String> {
    match serde_json::to_value(value) {
        Ok(serde_json::Value::String(name)) => Ok(name),
        _ => Err(UsageFault::Failed(anyhow::anyhow!("a value has no name"))),
    }
}

fn integer(count: u64) -> i64 {
    i64::try_from(count.min(MAX_CALLS)).unwrap_or(i64::MAX)
}

const fn unreadable(code: ErrorCode) -> bool {
    matches!(code, ErrorCode::DatabaseCorrupt | ErrorCode::NotADatabase)
}

/// SQLite says that the file is damaged. Busy, full and denied are not that.
fn damaged(error: &anyhow::Error) -> bool {
    error
        .downcast_ref::<rusqlite::Error>()
        .and_then(rusqlite::Error::sqlite_error_code)
        .is_some_and(unreadable)
}

fn suffixed(path: &Path, suffix: &str) -> PathBuf {
    let mut name = OsString::from(path);
    name.push(suffix);
    name.into()
}

/// One regular file of this account, with no other name.
fn require_own_file(path: &Path, metadata: &fs::Metadata) -> anyhow::Result<()> {
    crate::managed_collection::reject_file_aliases(path, metadata)?;
    crate::private_storage::require_file_owner(&fs::File::open(path)?)
}

fn found(path: &Path) -> io::Result<Option<fs::Metadata>> {
    match fs::symlink_metadata(path) {
        Ok(metadata) => Ok(Some(metadata)),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error),
    }
}

fn exists(path: &Path) -> io::Result<bool> {
    Ok(found(path)?.is_some())
}

fn remove(path: &Path) -> io::Result<()> {
    match fs::remove_file(path) {
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
        removed => removed,
    }
}

#[cfg(test)]
mod tests;
