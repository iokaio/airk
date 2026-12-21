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
use std::{
    collections::HashSet,
    path::{Component, Path, PathBuf, Prefix},
    sync::{Arc, Mutex, MutexGuard, PoisonError},
    time::Instant,
};
use tokio::sync::{Notify, oneshot};

/// The most calls that run at once in the service.
const MOST: usize = 32;
/// The most of them on one drive. One that hangs then leaves room for the others.
const MOST_ON_A_DRIVE: usize = 8;

pub(super) struct RootProbes {
    running: Arc<Running>,
    /// Runs on the thread of a probe before anything else, so that a test can
    /// hold the thread there.
    #[cfg(test)]
    started: Option<Arc<dyn Fn() + Send + Sync>>,
}

impl Default for RootProbes {
    fn default() -> Self {
        Self::bounded(MOST, MOST_ON_A_DRIVE)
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

    async fn enter(self: &Arc<Self>, root: &Path) -> Place {
        loop {
            let mut ended = std::pin::pin!(self.ended.notified());
            // From here on no end is missed.
            ended.as_mut().enable();
            if let Some(place) = self.try_enter(root) {
                return place;
            }
            ended.await;
        }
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
    fn bounded(most: usize, most_on_a_drive: usize) -> Self {
        Self {
            running: Arc::new(Running {
                roots: Mutex::default(),
                ended: Notify::new(),
                most,
                most_on_a_drive,
            }),
            #[cfg(test)]
            started: None,
        }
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
        #[cfg(test)]
        let started = self.started.clone();
        let answered = async {
            let place = self.running.enter(root).await;
            let (answer, answered) = oneshot::channel();
            std::thread::Builder::new()
                .name("airk-root-probe".into())
                .spawn(move || {
                    #[cfg(test)]
                    if let Some(started) = started {
                        started();
                    }
                    let waits = || {
                        !answer.is_closed()
                            && !cancelled.is_cancelled()
                            && Instant::now() < deadline
                    };
                    let found = waits().then(|| probe(&waits));
                    drop(place);
                    if let Some(found) = found {
                        let _ = answer.send(found);
                    }
                })
                .ok()?;
            answered.await.ok()
        };
        while_awaited(context, answered).await.flatten()
    }
}

#[cfg(test)]
mod tests;
