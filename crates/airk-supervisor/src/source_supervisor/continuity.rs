// SPDX-License-Identifier: Apache-2.0
//! What the running watcher last reported about each folder.
//!
//! The board lives in service memory only. A new service instance starts with
//! an empty one, so nothing is vouched for across a restart. It orders reports
//! by watcher, gap epoch and change count, never by time. The clock serves one
//! purpose: it ends a closing report when the watcher has been silent.
//!
//! The project supervisor samples the board, and a reader compares its sample
//! with the board again at delivery. Both run in the service process.
use airk_core::{
    identity::{Incarnation, Sha256Digest},
    service::ProjectBinding,
    service_watch::{WatchContinuity, WatchMark, WatchReading},
};
use std::{
    collections::BTreeMap,
    sync::{Arc, Condvar, Mutex},
    time::{Duration, Instant},
};

/// The watcher's own project bound.
const MAX_FOLDERS: usize = 1024;
/// A watcher ends a turn about four times a second. Once this much time has
/// passed since it found its queue empty, a notice may have been waiting there
/// unseen for as long. This is the longest that an answer can survive a notice.
const LONGEST_SILENCE: Duration = Duration::from_secs(1);

struct Folder {
    /// Numbers this report among all that the board has taken up.
    report: u64,
    /// The watcher that sent this report. It outlives that watcher, so that its
    /// change count is never compared with another watcher's.
    watcher: Incarnation,
    configuration_epoch: u64,
    continuity: WatchContinuity,
    /// The last finished job to close, and whether the watcher was asked.
    closing: Option<(Sha256Digest, bool)>,
}

impl Folder {
    /// Keep only the changes that were seen. They stay a fact about the watcher
    /// that counted them.
    fn withdraw(&mut self, report: u64) {
        self.report = report;
        self.continuity = WatchContinuity {
            changes: self.continuity.changes,
            ..WatchContinuity::default()
        };
        self.closing = None;
    }
}

#[derive(Default)]
struct Board {
    /// The only watcher whose reports are accepted.
    watcher: Option<Incarnation>,
    /// When that watcher last found its queue empty. `None` while it knows of
    /// notices there, for whatever folder.
    emptied: Option<Instant>,
    /// The number of the last change to this board. It is never used again.
    reports: u64,
    /// How many replies of that watcher the reply thread has taken up.
    taken: u64,
    #[cfg(all(windows, debug_assertions, feature = "test-support"))]
    test_time: Option<Instant>,
    folders: BTreeMap<ProjectBinding, Folder>,
}

#[derive(Default)]
struct Shared {
    board: Mutex<Board>,
    /// Signals each reply taken up and each change of the accepted watcher.
    taken: Condvar,
}

/// Written by the watcher's reply thread and read by the project supervisor.
/// Through `source_worker::Standing`, the watcher itself ends its standing
/// here and waits for its replies to be taken up; it runs on a service thread.
#[derive(Clone, Default)]
pub struct ContinuityBoard(Arc<Shared>);

impl ContinuityBoard {
    /// Accept a new watcher. Nothing watched the folders before it.
    pub(super) fn adopt(&self, watcher: Incarnation) {
        self.end(Some(watcher), |_| true);
    }
    /// The watcher is gone or no longer trusted.
    pub(super) fn release(&self, watcher: Incarnation) {
        self.end(None, |current| current == Some(watcher));
    }
    /// Whether a watcher is running whose reports count.
    pub(super) fn watched(&self) -> bool {
        self.0
            .board
            .lock()
            .is_ok_and(|board| board.watcher.is_some())
    }
    fn end(&self, next: Option<Incarnation>, applies: impl Fn(Option<Incarnation>) -> bool) {
        // Nothing panics while holding this lock; a poisoned board only ever
        // withholds evidence, as `reading` then returns none.
        let Ok(mut board) = self.0.board.lock() else {
            return;
        };
        if !applies(board.watcher) {
            return;
        }
        board.watcher = next;
        #[cfg(all(windows, debug_assertions, feature = "test-support"))]
        {
            board.test_time = None;
        }
        board.emptied = None;
        board.taken = 0;
        board.reports += 1;
        let report = board.reports;
        for folder in board.folders.values_mut() {
            folder.withdraw(report);
        }
        self.0.taken.notify_all();
    }
    /// The reply thread has taken up one more reply of this watcher.
    pub(super) fn taken(&self, watcher: Incarnation) {
        if let Ok(mut board) = self.0.board.lock()
            && board.watcher == Some(watcher)
        {
            board.taken += 1;
            self.0.taken.notify_all();
        }
    }
    /// Wait until the reply thread has taken up the first `sent` replies of this
    /// watcher, so that the board shows what they say, or until the board no
    /// longer accepts the watcher, so that nothing it said counts. False if
    /// neither happens within `limit`.
    pub(super) fn settle(&self, watcher: Incarnation, sent: u64, limit: Duration) -> bool {
        let deadline = Instant::now() + limit;
        let Ok(mut board) = self.0.board.lock() else {
            return false;
        };
        loop {
            if board.watcher != Some(watcher) || board.taken >= sent {
                return true;
            }
            let remaining = deadline.saturating_duration_since(Instant::now());
            if remaining.is_zero() {
                return false;
            }
            board = match self.0.taken.wait_timeout(board, remaining) {
                Ok((board, _)) => board,
                Err(_) => return false,
            };
        }
    }
    /// The folder is no longer watched as it was last reported.
    pub(super) fn withdraw(&self, project: ProjectBinding) {
        self.withdraw_if(project, |_| true);
    }
    /// Only `epoch` is the folder's watch configuration now.
    pub(super) fn withdraw_other_configurations(&self, project: ProjectBinding, epoch: u64) {
        self.withdraw_if(project, |folder| {
            folder.configuration_epoch != epoch && folder.continuity.gap_epoch.is_some()
        });
    }
    fn withdraw_if(&self, project: ProjectBinding, applies: impl Fn(&Folder) -> bool) {
        let Ok(mut board) = self.0.board.lock() else {
            return;
        };
        let board = &mut *board;
        if let Some(folder) = board.folders.get_mut(&project)
            && applies(folder)
        {
            board.reports += 1;
            folder.withdraw(board.reports);
        }
    }
    /// The watcher ended a turn. `emptied` is when it last found its queue
    /// empty; `None` means that notices still wait in it.
    pub(super) fn turn(&self, watcher: Incarnation, emptied: Option<Instant>) {
        if let Ok(mut board) = self.0.board.lock()
            && board.watcher == Some(watcher)
        {
            board.emptied = emptied;
        }
    }
    /// False if the report breaks the folder bound. A report from a replaced
    /// watcher is ignored.
    pub(super) fn record(
        &self,
        watcher: Incarnation,
        project: ProjectBinding,
        configuration_epoch: u64,
        continuity: WatchContinuity,
    ) -> bool {
        let Ok(mut board) = self.0.board.lock() else {
            return false;
        };
        if board.watcher != Some(watcher) {
            return true;
        }
        if !board.folders.contains_key(&project) && board.folders.len() >= MAX_FOLDERS {
            return false;
        }
        let closing = board
            .folders
            .get(&project)
            .and_then(|folder| folder.closing)
            .filter(|(job, _)| continuity.closed != Some(*job));
        board.reports += 1;
        let report = board.reports;
        board.folders.insert(
            project,
            Folder {
                report,
                watcher,
                configuration_epoch,
                continuity,
                closing,
            },
        );
        true
    }
    pub(super) fn forget(&self, project: ProjectBinding) {
        if let Ok(mut board) = self.0.board.lock() {
            board.folders.remove(&project);
        }
    }
    /// What the watcher supports now. Read this before the registry; see
    /// `ServiceRegistry::source_freshness`.
    pub fn reading(&self, project: ProjectBinding) -> Option<WatchReading> {
        self.reading_at(project, Instant::now())
    }
    #[cfg(all(windows, debug_assertions, feature = "test-support"))]
    pub(super) fn test_time(&self, watcher: Incarnation, at: Option<Instant>) {
        if let Ok(mut board) = self.0.board.lock()
            && board.watcher == Some(watcher)
        {
            board.test_time = at;
        }
    }

    fn reading_at(&self, project: ProjectBinding, now: Instant) -> Option<WatchReading> {
        let board = self.0.board.lock().ok()?;
        #[cfg(all(windows, debug_assertions, feature = "test-support"))]
        let now = board.test_time.unwrap_or(now);
        let folder = board.folders.get(&project)?;
        let heard = board
            .emptied
            .and_then(|emptied| now.checked_duration_since(emptied))
            .is_some_and(|silence| silence < LONGEST_SILENCE);
        Some(WatchReading {
            report: folder.report,
            mark: WatchMark {
                watcher: folder.watcher,
                configuration_epoch: folder.configuration_epoch,
                gap_epoch: folder.continuity.gap_epoch,
                changes: folder.continuity.changes,
            },
            pending: folder.continuity.pending,
            roots: folder.continuity.roots,
            closed: folder.continuity.closed.filter(|_| heard),
        })
    }
    /// Ask the watcher to report once it has taken up every notice received
    /// before now. Call this only after the registry showed that the job ended.
    pub fn close(&self, project: ProjectBinding, job: Sha256Digest) {
        if let Ok(mut board) = self.0.board.lock()
            && let Some(folder) = board.folders.get_mut(&project)
            && folder.continuity.gap_epoch.is_some()
            && folder.continuity.closed != Some(job)
            && folder.closing.is_none_or(|(asked, _)| asked != job)
        {
            folder.closing = Some((job, false));
        }
    }
    /// Deliver waiting close requests; `send` returns false when the watcher
    /// cannot take one now.
    pub(super) fn deliver_closes(
        &self,
        watcher: Incarnation,
        mut send: impl FnMut(ProjectBinding, Sha256Digest) -> bool,
    ) {
        let Ok(mut board) = self.0.board.lock() else {
            return;
        };
        if board.watcher != Some(watcher) {
            return;
        }
        for (project, folder) in &mut board.folders {
            if let Some((job, sent)) = folder.closing.as_mut()
                && !*sent
            {
                if !send(*project, *job) {
                    break;
                }
                *sent = true;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const PROJECT: Sha256Digest = Sha256Digest::from_bytes([1; 32]);
    const ROOTS: Sha256Digest = Sha256Digest::from_bytes([2; 32]);
    const JOB: Sha256Digest = Sha256Digest::from_bytes([3; 32]);
    const FIRST: Incarnation = Incarnation::from_bytes([1; 16]);
    const SECOND: Incarnation = Incarnation::from_bytes([2; 16]);
    const UNBROKEN: WatchContinuity = WatchContinuity {
        gap_epoch: Some(4),
        changes: 20,
        pending: true,
        roots: Some(ROOTS),
        closed: None,
    };

    fn mark(watcher: Incarnation, gap_epoch: Option<u64>, changes: u64) -> WatchMark {
        WatchMark {
            watcher,
            configuration_epoch: 7,
            gap_epoch,
            changes,
        }
    }

    #[test]
    fn a_lost_or_replaced_watcher_vouches_for_nothing_but_its_seen_changes() {
        let board = ContinuityBoard::default();
        assert!(board.reading(PROJECT).is_none() && !board.watched());
        board.adopt(FIRST);
        assert!(board.watched());
        assert!(board.record(FIRST, PROJECT, 7, UNBROKEN));
        let reported = board.reading(PROJECT).unwrap();
        assert_eq!(
            reported,
            WatchReading {
                report: reported.report,
                mark: mark(FIRST, Some(4), 20),
                pending: true,
                roots: Some(ROOTS),
                closed: None,
            }
        );

        let lost = |report| WatchReading {
            report,
            mark: mark(FIRST, None, 20),
            pending: false,
            roots: None,
            closed: None,
        };
        board.release(FIRST);
        assert!(!board.watched());
        let released = board.reading(PROJECT).unwrap();
        assert_eq!(released, lost(released.report));
        assert_ne!(released.report, reported.report);
        // Late reports from the old watcher no longer count.
        board.adopt(SECOND);
        assert!(board.record(FIRST, PROJECT, 7, UNBROKEN));
        board.release(FIRST);
        let late = board.reading(PROJECT).unwrap();
        assert_eq!(late, lost(late.report));

        // Another watcher starts its own numbers. The same epoch number under
        // another name is another epoch.
        assert!(board.record(SECOND, PROJECT, 7, UNBROKEN));
        let renewed = board.reading(PROJECT).unwrap().mark;
        assert_eq!(renewed, mark(SECOND, Some(4), 20));
        assert!(!renewed.comparable(&mark(FIRST, Some(4), 20)));
        board.forget(PROJECT);
        assert!(board.reading(PROJECT).is_none());
    }

    #[test]
    fn a_close_is_sent_once_and_only_to_the_watcher_that_has_an_epoch() {
        let board = ContinuityBoard::default();
        board.adopt(FIRST);
        let delivered = |watcher, accept: bool| {
            let mut sent = vec![];
            board.deliver_closes(watcher, |project, job| {
                sent.push((project, job));
                accept
            });
            sent
        };
        let broken = WatchContinuity {
            gap_epoch: None,
            roots: None,
            ..UNBROKEN
        };
        board.close(PROJECT, JOB);
        assert!(board.record(FIRST, PROJECT, 7, broken));
        board.close(PROJECT, JOB);
        assert!(delivered(FIRST, true).is_empty());

        assert!(board.record(FIRST, PROJECT, 7, UNBROKEN));
        board.close(PROJECT, JOB);
        assert!(delivered(SECOND, true).is_empty());
        // A busy queue keeps the request for the next turn.
        assert_eq!(delivered(FIRST, false), [(PROJECT, JOB)]);
        assert_eq!(delivered(FIRST, true), [(PROJECT, JOB)]);
        board.close(PROJECT, JOB);
        assert!(delivered(FIRST, true).is_empty());
        // An unrelated report does not repeat it, and the answer settles it.
        assert!(board.record(FIRST, PROJECT, 7, UNBROKEN));
        assert!(delivered(FIRST, true).is_empty());
        let closed = WatchContinuity {
            closed: Some(JOB),
            ..UNBROKEN
        };
        assert!(board.record(FIRST, PROJECT, 7, closed));
        board.close(PROJECT, JOB);
        assert!(delivered(FIRST, true).is_empty());
        board.turn(FIRST, Some(Instant::now()));
        assert_eq!(board.reading(PROJECT).unwrap().closed, Some(JOB));
    }

    /// A job was closed, and then notices arrive faster than one turn takes them
    /// up. They may be about any folder, so no earlier closing report counts.
    #[test]
    fn a_closing_report_counts_only_while_the_watchers_queue_is_known_to_be_empty() {
        let board = ContinuityBoard::default();
        let start = Instant::now();
        let closed = |at: Duration| board.reading_at(PROJECT, start + at).unwrap().closed;
        board.adopt(FIRST);
        let report = WatchContinuity {
            pending: false,
            closed: Some(JOB),
            ..UNBROKEN
        };
        assert!(board.record(FIRST, PROJECT, 7, report));
        assert_eq!(closed(Duration::ZERO), None, "no turn has ended yet");
        board.turn(FIRST, Some(start));
        assert_eq!(closed(Duration::ZERO), Some(JOB));

        board.turn(FIRST, None);
        let waiting = board.reading_at(PROJECT, start).unwrap();
        assert_eq!(waiting.closed, None);
        assert_eq!(waiting.mark, mark(FIRST, Some(4), 20));
        // A silent watcher counts for one second from its last empty queue, also
        // when the report of it arrives later.
        board.turn(FIRST, Some(start));
        assert_eq!(closed(Duration::ZERO), Some(JOB));
        assert_eq!(closed(Duration::from_millis(999)), Some(JOB));
        assert_eq!(closed(Duration::from_millis(1000)), None);
        // Another watcher's turns say nothing about this queue.
        board.turn(SECOND, Some(start + Duration::from_secs(1)));
        assert_eq!(closed(Duration::from_millis(1000)), None);
    }

    /// A watcher waits for its replies to reach the board. They have once the
    /// reply thread took them up, and they no longer matter once the board let
    /// the watcher go. Another watcher's replies count for nothing.
    #[test]
    fn a_watcher_waits_until_its_replies_are_taken_up_or_it_is_let_go() {
        let board = ContinuityBoard::default();
        board.adopt(FIRST);
        assert!(board.settle(FIRST, 0, Duration::ZERO));
        assert!(
            !board.settle(FIRST, 1, Duration::ZERO),
            "nothing was taken up"
        );
        board.taken(SECOND);
        assert!(
            !board.settle(FIRST, 1, Duration::ZERO),
            "another watcher's reply"
        );

        let (started, start) = std::sync::mpsc::channel();
        let waiting = board.clone();
        let waiter = std::thread::spawn(move || {
            let _ = started.send(());
            waiting.settle(FIRST, 2, Duration::from_secs(60))
        });
        start.recv_timeout(Duration::from_secs(60)).unwrap();
        board.taken(FIRST);
        board.taken(FIRST);
        assert!(waiter.join().unwrap());

        let waiting = board.clone();
        let waiter = std::thread::spawn(move || waiting.settle(FIRST, 3, Duration::from_secs(60)));
        board.release(FIRST);
        assert!(waiter.join().unwrap(), "a released watcher waits no longer");
        board.adopt(SECOND);
        assert!(
            !board.settle(SECOND, 1, Duration::ZERO),
            "the count starts again"
        );
    }

    /// Every change gives the folder's reading another number, so a sample
    /// taken before it can be told apart, also when both look the same.
    #[test]
    fn a_withdrawn_or_repeated_report_is_another_report() {
        let board = ContinuityBoard::default();
        board.adopt(FIRST);
        let mut seen = std::collections::BTreeSet::new();
        let mut another = |board: &ContinuityBoard| {
            let reading = board.reading(PROJECT).unwrap();
            assert!(seen.insert(reading.report), "{}", reading.report);
            reading
        };
        assert!(board.record(FIRST, PROJECT, 7, UNBROKEN));
        another(&board);
        assert!(board.record(FIRST, PROJECT, 7, UNBROKEN));
        another(&board);
        // The same configuration is still in force.
        board.withdraw_other_configurations(PROJECT, 7);
        assert_eq!(board.reading(PROJECT).unwrap().mark.gap_epoch, Some(4));
        board.withdraw_other_configurations(PROJECT, 8);
        assert_eq!(another(&board).mark, mark(FIRST, None, 20));
        assert!(board.record(FIRST, PROJECT, 8, UNBROKEN));
        another(&board);
        board.withdraw(PROJECT);
        assert_eq!(another(&board).mark.gap_epoch, None);
        board.forget(PROJECT);
        assert!(board.record(FIRST, PROJECT, 8, UNBROKEN));
        another(&board);
    }
}
