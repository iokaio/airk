// SPDX-License-Identifier: Apache-2.0
//! Which checks may leave unchanged files unopened, and what a scan stores
//! about its files (Decision 186). The scan's own rule is in
//! `airk_ingest::file_checks`; the stored shapes are in the index contract.
//!
//! Only an automatic whole-folder check of a service index leaves files
//! unopened. These read every eligible file: a refresh that someone asked for,
//! a rebuild, the first index, a check after the configuration changed, a check
//! without a stored record, a check whose clock cannot be shown to have run on
//! since the last one, and the daily full read.
//!
//! The daily full read follows a recurring schedule: each folder has its own
//! time of day, [`offset_ms`], so that folders do not read together. A check
//! within [`GRACE_MS`] after that time reads every file. A check that finds the
//! time missed by more, after the computer slept or the service stopped,
//! records when it noticed and reads every file once the folder's own recovery
//! delay (below [`RECOVERY_MS`]) has passed; after that one read, the next read
//! is at the next scheduled time. Each check decides from the stored record
//! alone, so missed days never queue more than one read.
//!
//! The clock: stored values were kept against the wall clock. A check trusts
//! them only if this process recorded the anchor, the start of the last check
//! that opened every file, the stored record names that same start, and the
//! wall clock has since run as far as the monotonic clock, within
//! [`airk_ingest::file_checks`]' step allowance either way. A check that
//! leaves files unopened keeps the anchor where it was. After a restart, or a
//! clock step, the check reads every file; after a restart each folder first
//! waits for its own delay ([`startup_wait`]).
use airk_core::identity::framed_digest;
use airk_ingest::file_checks::{
    CLOCK_STEP_NS, CheckedFiles, FileStamp, FileValues, IDENTITY_BYTES, Refusal, RefusalCause,
};
use airk_store::{
    current::file_checks::{FILE_CHECKS_VERSION, FileChecks, ObservedFiles, StoredFiles},
    index::{FileStat, MAX_REFUSALS},
};
use std::collections::BTreeMap;

pub(crate) const DAY_MS: u64 = 24 * 60 * 60 * 1000;
/// How late after its time a check may start the daily read on schedule.
pub(crate) const GRACE_MS: u64 = 15 * 60 * 1000;
/// Bound of the delay before a missed daily read.
pub(crate) const RECOVERY_MS: u64 = 60 * 60 * 1000;
/// Bound of the delay before a folder's first automatic check after the
/// service starts.
pub(crate) const STARTUP_MS: u64 = 2 * 60 * 1000;
const STEP_MS: u64 = (CLOCK_STEP_NS / 1_000_000) as u64;

/// The daily full read, as one automatic check sees it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Daily {
    pub read_all: bool,
    /// Kept in the record while a missed full read waits for its delay.
    pub due_unix_ms: Option<u64>,
}

/// A folder's daily time, recovery delay and startup delay.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Schedule {
    pub offset_ms: u64,
    pub recovery_ms: u64,
    pub startup_ms: u64,
}

impl Schedule {
    pub(crate) fn of(collection: &str) -> Self {
        Self {
            offset_ms: spread(b"airk/full-read-time/1", collection, DAY_MS),
            recovery_ms: spread(b"airk/full-read-recovery/1", collection, RECOVERY_MS),
            startup_ms: spread(b"airk/startup-check/1", collection, STARTUP_MS),
        }
    }

    /// The latest scheduled time at or before `now`.
    pub(crate) fn slot_before(self, now_unix_ms: u64) -> Option<u64> {
        let since = now_unix_ms.checked_sub(self.offset_ms)?;
        Some(now_unix_ms - since % DAY_MS)
    }
}

fn spread(domain: &[u8], collection: &str, bound: u64) -> u64 {
    let digest = framed_digest(domain, &[collection.as_bytes()]);
    let mut first = [0; 8];
    first.copy_from_slice(&digest.as_bytes()[..8]);
    u64::from_be_bytes(first) % bound
}

/// Whether this automatic check is the folder's daily full read. A record
/// without a full read, or a clock now earlier than the last one, makes the
/// read due at once.
pub(crate) fn daily(now_unix_ms: u64, checks: Option<&FileChecks>, schedule: Schedule) -> Daily {
    let read_now = Daily {
        read_all: true,
        due_unix_ms: None,
    };
    let Some(last) = checks.and_then(|checks| checks.full_read_unix_ms) else {
        return read_now;
    };
    if now_unix_ms < last {
        return read_now;
    }
    let not_due = Daily {
        read_all: false,
        due_unix_ms: None,
    };
    let Some(slot) = schedule.slot_before(now_unix_ms) else {
        return not_due;
    };
    if last >= slot {
        return not_due;
    }
    if now_unix_ms - slot <= GRACE_MS {
        return read_now;
    }
    let noticed = checks
        .and_then(|checks| checks.due_unix_ms)
        .filter(|due| *due >= last && *due <= now_unix_ms)
        .unwrap_or(now_unix_ms);
    Daily {
        read_all: now_unix_ms - noticed >= schedule.recovery_ms,
        due_unix_ms: Some(noticed),
    }
}

/// The start of the last complete check that this process recorded, by
/// collection directory: wall clock and monotonic clock, in milliseconds.
static STARTS: std::sync::Mutex<BTreeMap<std::path::PathBuf, (u64, u64)>> =
    std::sync::Mutex::new(BTreeMap::new());
static ORIGIN: std::sync::OnceLock<std::time::Instant> = std::sync::OnceLock::new();

/// The origin of this process's monotonic clock for file checks: when it was
/// first asked for.
pub(crate) fn origin() -> std::time::Instant {
    *ORIGIN.get_or_init(std::time::Instant::now)
}

pub(crate) fn last_start(directory: &std::path::Path) -> Option<(u64, u64)> {
    STARTS
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .get(directory)
        .copied()
}

/// Forget a folder's anchor, as a restart of the service does.
#[cfg(test)]
pub(crate) fn forget_start(directory: &std::path::Path) {
    STARTS
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .remove(directory);
}

/// Whether an automatic check must wait before its first full read after the
/// service started: the folder has a record, this process has no anchor for
/// it, and the folder's own startup delay since the process's first check has
/// not passed. Folders therefore start their full reads at different times;
/// one without a record (a first index) never waits.
pub(crate) fn startup_wait(
    checks: Option<&FileChecks>,
    last: Option<(u64, u64)>,
    now_monotonic_ms: u64,
    schedule: Schedule,
) -> bool {
    checks.is_some() && last.is_none() && now_monotonic_ms < schedule.startup_ms
}

/// Record the anchor of a complete check whose record was written.
pub(crate) fn record_start(directory: &std::path::Path, start: (u64, u64)) {
    STARTS
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .insert(directory.to_path_buf(), start);
}

/// Whether the wall clock ran on without a step since the anchor (the start of
/// the last check that opened every file): this process saw that start, the
/// record names it, and the wall clock moved as far as the monotonic one,
/// within the allowance either way. A step forward counts too: a later step
/// back by the same amount would otherwise go unseen.
pub(crate) fn continuous(
    checks: Option<&FileChecks>,
    last: Option<(u64, u64)>,
    now: (u64, u64),
) -> bool {
    let (Some(checked), Some((wall, monotonic))) =
        (checks.and_then(|checks| checks.checked_unix_ms), last)
    else {
        return false;
    };
    let (now_wall, now_monotonic) = (now.0, now.1);
    let expected = wall.saturating_add(now_monotonic.saturating_sub(monotonic));
    checked == wall
        && now_monotonic >= monotonic
        && now_wall.saturating_add(STEP_MS) >= expected
        && now_wall <= expected.saturating_add(STEP_MS)
}

/// The stored values in the scan's form. A value of another shape is left
/// out, so its file is opened.
pub(crate) fn scan_values(
    stored: &StoredFiles,
) -> (BTreeMap<String, FileStamp>, BTreeMap<String, Refusal>) {
    let entries = stored
        .stats
        .iter()
        .filter_map(|(path, stat)| Some((path.clone(), stamp(stat)?)))
        .collect();
    let refused = scan_refusals(stored);
    (entries, refused)
}

/// Only the stored refusals in the scan's form, so full reads can still
/// recognize held refused files without leaving any readable file unopened.
pub(crate) fn scan_refusals(stored: &StoredFiles) -> BTreeMap<String, Refusal> {
    stored
        .refusals
        .iter()
        .filter_map(|(path, refusal)| {
            Some((
                path.clone(),
                Refusal {
                    cause: RefusalCause::parse(&refusal.cause)?,
                    reason: refusal.reason.clone(),
                    stamp: stamp(&refusal.stat)?,
                },
            ))
        })
        .collect()
}

fn stamp(stat: &FileStat) -> Option<FileStamp> {
    Some(FileStamp {
        values: FileValues {
            size: stat.size,
            modified_ns: stat.modified_ns,
            changed_ns: stat.changed_ns,
            identity: <[u8; IDENTITY_BYTES]>::try_from(stat.file_id.as_slice()).ok()?,
        },
        rules: stat.rules,
    })
}

fn stat(stamp: &FileStamp) -> FileStat {
    FileStat {
        size: stamp.values.size,
        modified_ns: stamp.values.modified_ns,
        changed_ns: stamp.values.changed_ns,
        file_id: stamp.values.identity.to_vec(),
        rules: stamp.rules,
    }
}

/// The start that later checks measure the clock against. Only a check that
/// opened every file it found moves it to its own start: every stored value is
/// then its own. A check that left files unopened keeps the earlier start, so
/// that small steps back over several checks add up against the oldest stored
/// value instead of being forgiven one check at a time. A check whose clock
/// went back keeps none.
pub(crate) fn anchor(
    checked: &CheckedFiles,
    stored: Option<&FileChecks>,
    started_unix_ms: u64,
) -> Option<u64> {
    if checked.clock_stepped {
        None
    } else if checked.unopened_files == 0 {
        Some(started_unix_ms)
    } else {
        stored.and_then(|stored| stored.checked_unix_ms)
    }
}

/// How a finished scan stands to the stored record.
pub(crate) struct Finished<'a> {
    pub checked: &'a CheckedFiles,
    pub stored: &'a StoredFiles,
    /// A complete scan of every root.
    pub complete: bool,
    /// Stored values were offered to the scan.
    pub skipping: bool,
    pub daily: Daily,
    pub started_unix_ms: u64,
    /// Every stored file is this build's extractor's after the batch.
    pub produced: bool,
}

/// What the scan's final batch writes about its files. A complete scan
/// replaces the record and writes the refusals that differ from the stored
/// ones. A narrower scan writes values only under the stored inputs, and
/// otherwise clears those of the files it read.
pub(crate) fn observed(finished: Finished<'_>) -> ObservedFiles {
    let Finished {
        checked,
        stored,
        complete,
        skipping,
        daily,
        started_unix_ms,
        produced,
    } = finished;
    let Some(inputs) = checked.inputs else {
        return ObservedFiles {
            produced,
            ..Default::default()
        };
    };
    let stored_checks = stored.checks.as_ref();
    let same_inputs = stored_checks.is_some_and(|stored| stored.inputs == inputs);
    let keep = complete || same_inputs;
    let stats = checked
        .opened
        .iter()
        .map(|(path, kept)| (path.clone(), kept.as_ref().filter(|_| keep).map(stat)))
        .collect();
    if !complete {
        return ObservedFiles {
            stats,
            produced,
            ..Default::default()
        };
    }
    // No file could stay unopened: this scan read every eligible file.
    let full_read = !skipping || !same_inputs;
    let remembered: BTreeMap<_, _> = checked
        .refused
        .iter()
        .take(MAX_REFUSALS)
        .map(|(path, refusal)| {
            (
                path.as_str(),
                airk_store::index::Refusal {
                    cause: refusal.cause.as_str().into(),
                    reason: refusal.reason.clone(),
                    stat: stat(&refusal.stamp),
                },
            )
        })
        .collect();
    let mut refusals: Vec<_> = stored
        .refusals
        .keys()
        .filter(|path| !remembered.contains_key(path.as_str()))
        .map(|path| (path.clone(), None))
        .collect();
    refusals.extend(
        remembered
            .into_iter()
            .filter(|(path, refusal)| stored.refusals.get(*path) != Some(refusal))
            .map(|(path, refusal)| (path.to_owned(), Some(refusal))),
    );
    refusals.sort_by(|left, right| left.0.cmp(&right.0));
    ObservedFiles {
        checks: Some(FileChecks {
            version: FILE_CHECKS_VERSION,
            inputs,
            // A clock set back during the check leaves no full read standing.
            full_read_unix_ms: if checked.clock_stepped {
                None
            } else if full_read {
                Some(started_unix_ms)
            } else {
                stored_checks.and_then(|stored| stored.full_read_unix_ms)
            },
            due_unix_ms: if full_read || checked.clock_stepped {
                None
            } else {
                daily.due_unix_ms
            },
            checked_unix_ms: anchor(checked, stored_checks, started_unix_ms),
        }),
        stats,
        refusals,
        produced,
    }
}

#[cfg(test)]
mod tests;
