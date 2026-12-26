// SPDX-License-Identifier: Apache-2.0
//! Calls into the file system on registered roots, one at a time for each root
//! and only so many at once in the whole service.
//!
//! A call on a drive that does not answer cannot be stopped, so its thread stays
//! until the system gives up, also when its read has ended or its folder has left
//! the library. Until then it keeps its place here. A reader that finds no place
//! waits for one within the time of its own read and leaves nothing behind.
//! Neither that wait nor a call uses the pool for blocking work that the service
//! shares.
use super::evidence_read::while_awaited;
use airk_mcp::read_attempt::ReadAttemptContext;
use airk_store::service::registry::catalog::look::{Answer, Eyes, Question, Wanted};
use std::{
    collections::{HashMap, HashSet},
    path::{Component, Path, PathBuf, Prefix},
    sync::{
        Arc, Mutex, MutexGuard, PoisonError,
        atomic::{AtomicU64, Ordering},
    },
    time::Instant,
};
use tokio::{
    sync::{Notify, oneshot},
    task::JoinSet,
};

/// The most calls that run at once in the service.
const MOST: usize = 32;
/// The most of them on one drive. One that hangs then leaves room for the others.
const MOST_ON_A_DRIVE: usize = 8;

pub(super) struct RootProbes {
    running: Arc<Running>,
    /// The readers of each root whose look has not begun. The next look at the
    /// root answers all of them.
    waiting: Mutex<HashMap<PathBuf, Vec<Reader>>>,
    readers: AtomicU64,
    /// Runs on the thread of a probe before anything else, so that a test can
    /// hold the thread there.
    #[cfg(test)]
    started: Option<Arc<dyn Fn() + Send + Sync>>,
    /// The stack of a thread, so that a test can ask for one that no system has.
    #[cfg(test)]
    stack: Option<usize>,
}

impl Default for RootProbes {
    fn default() -> Self {
        Self::bounded(MOST, MOST_ON_A_DRIVE)
    }
}

/// A reader that waits for the next look at a root.
struct Reader {
    id: u64,
    question: Question,
    deadline: Instant,
    answer: oneshot::Sender<Answer>,
}

impl Reader {
    fn waits(&self) -> bool {
        !self.answer.is_closed() && Instant::now() < self.deadline
    }
}

/// Takes its reader out of the waiting ones when the reader leaves.
struct Waits<'a> {
    probes: &'a RootProbes,
    root: PathBuf,
    id: u64,
}

impl Drop for Waits<'_> {
    fn drop(&mut self) {
        let mut waiting = self.probes.waiting();
        if let Some(readers) = waiting.get_mut(&self.root) {
            readers.retain(|reader| reader.id != self.id);
            if readers.is_empty() {
                waiting.remove(&self.root);
            }
        }
    }
}

/// The roots with a call that has not ended. Nobody who waits is in here.
struct Running {
    roots: Mutex<HashSet<PathBuf>>,
    ended: Notify,
    most: usize,
    most_on_a_drive: usize,
}

impl Running {
    fn roots(&self) -> MutexGuard<'_, HashSet<PathBuf>> {
        self.roots.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn try_enter(self: &Arc<Self>, root: &Path) -> Option<Place> {
        let mut roots = self.roots();
        let drive = drive(root);
        let beside = roots.iter().filter(|other| self::drive(other) == drive);
        if roots.contains(root)
            || roots.len() >= self.most
            || beside.count() >= self.most_on_a_drive
        {
            return None;
        }
        roots.insert(root.to_path_buf());
        Some(Place {
            running: Arc::clone(self),
            root: root.to_path_buf(),
        })
    }

    /// `None` once the reader no longer `waits`. A place can come free in the
    /// moment in which the read ends, so this is asked again after the place is
    /// taken: then it goes to the next reader and no thread starts for it.
    async fn enter(self: &Arc<Self>, root: &Path, waits: impl Fn() -> bool) -> Option<Place> {
        while waits() {
            let mut ended = std::pin::pin!(self.ended.notified());
            // From here on no end is missed.
            ended.as_mut().enable();
            if let Some(place) = self.try_enter(root) {
                return waits().then_some(place);
            }
            ended.await;
        }
        None
    }
}

/// The place of one call, held until the call has ended.
struct Place {
    running: Arc<Running>,
    root: PathBuf,
}

impl Drop for Place {
    fn drop(&mut self) {
        self.running.roots().remove(&self.root);
        self.running.ended.notify_waiters();
    }
}

/// What the calls on a root can hang on together, told from its path alone: the
/// drive letter, or the server of a share. A path without either gives its first
/// two directories, because a mounted drive is usually no deeper.
fn drive(root: &Path) -> PathBuf {
    match root.components().next() {
        Some(Component::Prefix(prefix)) => match prefix.kind() {
            Prefix::Disk(letter) | Prefix::VerbatimDisk(letter) => {
                char::from(letter.to_ascii_uppercase()).to_string().into()
            }
            Prefix::UNC(server, _) | Prefix::VerbatimUNC(server, _) => {
                Path::new(r"\\").join(server.to_ascii_lowercase())
            }
            _ => prefix.as_os_str().into(),
        },
        _ => root.components().take(3).collect(),
    }
}

impl RootProbes {
    pub(super) fn bounded(most: usize, most_on_a_drive: usize) -> Self {
        Self {
            running: Arc::new(Running {
                roots: Mutex::default(),
                ended: Notify::new(),
                most,
                most_on_a_drive,
            }),
            waiting: Mutex::default(),
            readers: AtomicU64::new(0),
            #[cfg(test)]
            started: None,
            #[cfg(test)]
            stack: None,
        }
    }

    fn waiting(&self) -> MutexGuard<'_, HashMap<PathBuf, Vec<Reader>>> {
        self.waiting.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Look at a root for a reader, until `deadline` at the latest. `None` is a
    /// look that did not run, did not finish, or finished after its reader.
    ///
    /// Readers that wait for the same root share its next look: whichever of them
    /// gets the place takes all of them along. A look that begins after a reader
    /// has asked proves as much for it as a look of its own. The look that runs
    /// already does not, so a reader waits for two looks at most, however many
    /// readers there are. Each one gets only what it asked. The look goes on for
    /// as long as one of them waits, and a look that fails answers none of them.
    async fn look(&self, question: Question, deadline: Instant) -> Option<Answer> {
        let root = question.root().to_path_buf();
        let id = self.readers.fetch_add(1, Ordering::Relaxed);
        // Made first, so that it goes last: the reader has no receiver by then.
        let waits = Waits {
            probes: self,
            root,
            id,
        };
        let (answer, mut answered) = oneshot::channel();
        let reader = Reader {
            id,
            question,
            deadline,
            answer,
        };
        let root = &waits.root;
        (self.waiting().entry(root.clone()).or_default()).push(reader);
        let answered = async {
            loop {
                let mut ended = std::pin::pin!(self.running.ended.notified());
                // From here on no end is missed.
                ended.as_mut().enable();
                let queued = (self.waiting().get(root))
                    .is_some_and(|readers| readers.iter().any(|reader| reader.id == id));
                if queued && let Some(place) = self.running.try_enter(root) {
                    self.begin(place);
                }
                tokio::select! {
                    biased;
                    answer = &mut answered => return answer.ok(),
                    () = ended => {}
                }
            }
        };
        let answer = tokio::time::timeout_at(deadline.into(), answered)
            .await
            .ok()??;
        (Instant::now() < deadline).then_some(answer)
    }

    /// Begin the look that everybody who waits for the root of `place` shares.
    /// Who asks from now on waits for the next one. Without a reader that still
    /// waits, no thread starts and the place is free again.
    fn begin(&self, place: Place) {
        let mut readers = self.waiting().remove(&place.root).unwrap_or_default();
        readers.retain(Reader::waits);
        let mut questions = readers.iter().map(|reader| &reader.question);
        let Some(first) = questions.next() else {
            return;
        };
        let question = questions.fold(first.clone(), Question::joined);
        self.start(move || {
            let waits = || readers.iter().any(Reader::waits);
            let found = question.look(&waits);
            drop(place);
            let Some(found) = found else { return };
            for reader in readers {
                let part = found.to(&reader.question);
                let _ = reader.answer.send(part);
            }
        });
    }

    /// A thread for one probe. One that cannot start drops `work` with the place
    /// and the readers that it holds.
    fn start(&self, work: impl FnOnce() + Send + 'static) {
        #[cfg(test)]
        let started = self.started.clone();
        let thread = std::thread::Builder::new().name("airk-root-probe".into());
        #[cfg(test)]
        let thread = match self.stack {
            Some(stack) => thread.stack_size(stack),
            None => thread,
        };
        let _ = thread.spawn(move || {
            #[cfg(test)]
            if let Some(started) = started {
                started();
            }
            work();
        });
    }

    /// Run `probe` on a thread of its own once there is a place for it, and wait
    /// for its answer while the read of `context` goes on. `None` is a probe that
    /// did not run, did not finish, or finished after its read.
    ///
    /// The thread itself asks whether the read goes on before it begins, and the
    /// probe is given the same question for each of its steps. So a read that has
    /// ended begins no call, even when its thread starts late. The place is held
    /// until the probe has ended.
    pub(super) async fn run<T: Send + 'static>(
        &self,
        root: &Path,
        context: &ReadAttemptContext,
        probe: impl FnOnce(&dyn Fn() -> bool) -> T + Send + 'static,
    ) -> Option<T> {
        // Only these two. The context also holds what the read must release.
        let (deadline, cancelled) = (context.deadline(), context.cancellation().clone());
        let answered = async {
            let goes_on = || !cancelled.is_cancelled() && Instant::now() < deadline;
            let place = self.running.enter(root, goes_on).await?;
            let cancelled = cancelled.clone();
            let (answer, answered) = oneshot::channel();
            self.start(move || {
                let waits = || {
                    !answer.is_closed() && !cancelled.is_cancelled() && Instant::now() < deadline
                };
                let found = waits().then(|| probe(&waits));
                drop(place);
                if let Some(found) = found {
                    let _ = answer.send(found);
                }
            });
            answered.await.ok()
        };
        while_awaited(context, answered).await.flatten()
    }
}

/// What the catalog looks at the registered directories with: one look for each
/// root, all at once.
pub(super) fn eyes(probes: Arc<RootProbes>) -> Eyes {
    Arc::new(move |wanted: Wanted, deadline| {
        let probes = Arc::clone(&probes);
        Box::pin(async move {
            // Dropping the set drops every wait, and a look that nobody waits for
            // begins no further call.
            let mut looks = JoinSet::new();
            for question in wanted.questions() {
                let probes = Arc::clone(&probes);
                looks.spawn(async move { probes.look(question, deadline).await });
            }
            let mut answers = Vec::with_capacity(looks.len());
            while let Some(answer) = looks.join_next().await {
                answers.push(answer.ok()??);
            }
            Some(answers)
        })
    })
}

#[cfg(test)]
mod tests;
