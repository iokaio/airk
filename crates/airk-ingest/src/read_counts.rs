// SPDX-License-Identifier: Apache-2.0
//! What a scan read, by kind, so that two builds can be compared with the same
//! counting code at the same read owners (Decision 186 measurement). The counts
//! cover the reads this crate makes itself: documents, ignore controls that
//! the protected walker captures, repository markers and header
//! configurations, and metadata probes. The ordinary walk's own reads of
//! ignore controls happen inside the `ignore` crate and are not seen here.
//!
//! Counting is per thread and costs one check per read. A scan counts on the
//! thread that walks and reads; [`last`] returns the counts of the last scan
//! in this process that finished.
use std::{cell::RefCell, sync::Mutex};

/// Opens and bytes of one kind of read.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Tally {
    pub opens: u64,
    pub bytes: u64,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ReadCounts {
    /// Source documents whose content was read.
    pub documents: Tally,
    /// `.airkignore`, `.ignore`, `.gitignore`, `info/exclude`, and the global
    /// configuration and excludes files, captured by the protected walker.
    pub ignore: Tally,
    /// `.git` marker files read to recognize a repository.
    pub repository: Tally,
    /// Header configuration files, such as `compile_commands.json`.
    pub headers: Tally,
    /// Metadata probes of files that stored values might leave unopened.
    pub probes: u64,
}

#[derive(Clone, Copy, Debug)]
pub(crate) enum Kind {
    Document,
    Ignore,
    Repository,
    Header,
}

thread_local! {
    static CURRENT: RefCell<Option<ReadCounts>> = const { RefCell::new(None) };
    static LAST_HERE: RefCell<Option<ReadCounts>> = const { RefCell::new(None) };
}
static LAST: Mutex<Option<ReadCounts>> = Mutex::new(None);

/// Count one read of `bytes` bytes, if this thread is counting.
pub(crate) fn read(kind: Kind, bytes: usize) {
    CURRENT.with(|current| {
        if let Some(counts) = current.borrow_mut().as_mut() {
            let tally = match kind {
                Kind::Document => &mut counts.documents,
                Kind::Ignore => &mut counts.ignore,
                Kind::Repository => &mut counts.repository,
                Kind::Header => &mut counts.headers,
            };
            tally.opens += 1;
            tally.bytes = tally.bytes.saturating_add(bytes as u64);
        }
    });
}

/// Count one metadata probe, if this thread is counting.
#[allow(dead_code, reason = "a build without file checks has no probe")]
pub(crate) fn probe() {
    CURRENT.with(|current| {
        if let Some(counts) = current.borrow_mut().as_mut() {
            counts.probes += 1;
        }
    });
}

/// Counts this thread's reads from [`start`] until it is dropped, then keeps
/// them as the last scan's, whether the scan succeeded or not.
pub(crate) struct Counting {
    outer: Option<ReadCounts>,
}

pub(crate) fn start() -> Counting {
    Counting {
        outer: CURRENT.with(|current| current.replace(Some(ReadCounts::default()))),
    }
}

impl Drop for Counting {
    fn drop(&mut self) {
        let counts = CURRENT
            .with(|current| current.replace(self.outer.take()))
            .unwrap_or_default();
        LAST_HERE.with(|last| *last.borrow_mut() = Some(counts));
        *LAST
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = Some(counts);
    }
}

/// The counts of the last scan on this thread, which other tests running at
/// the same time cannot replace.
#[cfg(test)]
#[allow(
    dead_code,
    reason = "a build without file checks has no test that reads it"
)]
pub(crate) fn last_here() -> Option<ReadCounts> {
    LAST_HERE.with(|last| *last.borrow())
}

/// The counts of the last scan in this process that finished.
pub fn last() -> Option<ReadCounts> {
    *LAST
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}
