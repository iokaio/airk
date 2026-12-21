// SPDX-License-Identifier: Apache-2.0
//! Probes that the test holds, as a drive that does not answer would.
use super::*;
use airk_store::service::registry::catalog::look::question;
use std::{
    sync::{
        atomic::{AtomicUsize, Ordering},
        mpsc::{Receiver, Sender, channel},
    },
    time::Duration,
};
use tokio_util::sync::CancellationToken;

const LONG: Duration = Duration::from_secs(60);
const SHORT: Duration = Duration::from_millis(20);

fn read(limit: Duration) -> ReadAttemptContext {
    ReadAttemptContext::new(Instant::now() + limit, CancellationToken::new())
}

impl RootProbes {
    /// The service with other limits.
    pub(in crate::service_runtime) fn with_limits(most: usize, most_on_a_drive: usize) -> Self {
        Self::bounded(most, most_on_a_drive)
    }

    /// A look at a healthy root answers.
    async fn answers(&self, root: &str) -> bool {
        self.run(Path::new(root), &read(LONG), |_| ())
            .await
            .is_some()
    }

    fn running(&self) -> Vec<PathBuf> {
        let mut roots: Vec<_> = self.running.roots().iter().cloned().collect();
        roots.sort();
        roots
    }
}

/// Drives that hang until the test answers for them, and what began on them.
#[derive(Clone)]
struct Drives {
    begun: Arc<Mutex<Vec<&'static str>>>,
    told: tokio::sync::mpsc::UnboundedSender<&'static str>,
}

impl Drives {
    fn new() -> (Self, tokio::sync::mpsc::UnboundedReceiver<&'static str>) {
        let (told, tells) = tokio::sync::mpsc::unbounded_channel();
        let begun = Arc::default();
        (Self { begun, told }, tells)
    }

    /// A probe of `root` that ends when the returned sender is used or dropped.
    fn hangs(
        &self,
        root: &'static str,
    ) -> (
        Sender<()>,
        impl FnOnce(&dyn Fn() -> bool) -> &'static str + Send + use<>,
    ) {
        let (answers, drive): (_, Receiver<()>) = channel();
        let drives = self.clone();
        let probe = move |_: &dyn Fn() -> bool| {
            drives.begun.lock().unwrap().push(root);
            let _ = drives.told.send(root);
            let _ = drive.recv();
            root
        };
        (answers, probe)
    }

    fn begun(&self) -> Vec<&'static str> {
        std::mem::take(&mut self.begun.lock().unwrap())
    }
}

/// However many reads of a root expire while its drive hangs, one call waits
/// for the drive. The reads that gave up never begin a call, not even when the
/// drive answers again, and another root answers all the time.
#[tokio::test]
async fn a_hanging_root_holds_one_probe_and_no_other_root() {
    let probes = Arc::new(RootProbes::default());
    let (drives, mut began) = Drives::new();
    let gone = Path::new("/w/gone");
    let (answers, hanging) = drives.hangs("gone");
    let first = tokio::spawn({
        let probes = probes.clone();
        async move { probes.run(gone, &read(LONG), hanging).await }
    });
    assert_eq!(began.recv().await, Some("gone"));
    for _ in 0..5 {
        let (_, again) = drives.hangs("again");
        assert_eq!(probes.run(gone, &read(SHORT), again).await, None);
        assert!(probes.answers("/w/here").await);
        // Nothing stays for a reader that left.
        assert_eq!(probes.running(), [gone]);
    }
    assert_eq!(drives.begun(), ["gone"]);

    // One more read waits, and the drive answers within its time.
    let last = read(LONG);
    let waiting = probes.run(gone, &last, |_| "answered");
    let (waited, ()) = tokio::join!(waiting, async { answers.send(()).unwrap() });
    assert_eq!(waited, Some("answered"));
    assert_eq!(first.await.unwrap(), Some("gone"));
    assert!(drives.begun().is_empty());
    assert!(probes.running().is_empty());
}

/// The caller of a read that hangs may leave. The probe learns it at its next
/// step, and a probe that fails is no answer.
#[tokio::test]
async fn a_probe_learns_that_its_reader_left() {
    let probes = RootProbes::default();
    let gone = Path::new("/w/gone");
    let (answers, drive) = channel::<()>();
    let (told, mut tells) = tokio::sync::mpsc::unbounded_channel();
    let context = read(LONG);
    let hanging = probes.run(gone, &context, move |waits| {
        let _ = told.send(waits());
        let _ = drive.recv();
        let _ = told.send(waits());
    });
    let (left, ()) = tokio::join!(hanging, async {
        assert_eq!(tells.recv().await, Some(true));
        context.cancellation().cancel();
    });
    assert_eq!(left, None);
    answers.send(()).unwrap();
    assert_eq!(tells.recv().await, Some(false));
    let failed: Option<()> = probes
        .run(gone, &read(LONG), |_| panic!("the probe of the test fails"))
        .await;
    assert_eq!(failed, None);
    assert_eq!(probes.run(gone, &read(LONG), |_| 7).await, Some(7));
}

/// The thread of a probe can start late. When its read has expired or its caller
/// has left by then, nothing is opened, and the next read of the root goes on.
#[tokio::test]
async fn a_thread_that_starts_after_its_read_ended_opens_nothing() {
    let gone = Path::new("/w/gone");
    for expires in [true, false] {
        let mut probes = RootProbes::default();
        let (starts, mut started) = tokio::sync::mpsc::unbounded_channel();
        let (goes, held) = channel::<()>();
        let held = Mutex::new(held);
        probes.started = Some(Arc::new(move || {
            let _ = starts.send(());
            let _ = held.lock().unwrap().recv();
        }));
        let begun = Arc::new(AtomicUsize::new(0));
        let count = || {
            let begun = begun.clone();
            move |_: &dyn Fn() -> bool| begun.fetch_add(1, Ordering::SeqCst)
        };
        let context = read(if expires { SHORT } else { LONG });
        let late = probes.run(gone, &context, count());
        let (answer, ()) = tokio::join!(late, async {
            started.recv().await.unwrap();
            if !expires {
                context.cancellation().cancel();
            }
        });
        assert_eq!(answer, None);
        assert_eq!(probes.running(), [gone], "its thread has not ended");
        // The thread goes on only now. The next read waits for its end.
        goes.send(()).unwrap();
        goes.send(()).unwrap();
        assert_eq!(probes.run(gone, &read(LONG), count()).await, Some(0));
        assert_eq!(begun.load(Ordering::SeqCst), 1);
    }
}

/// A place comes free in the moment in which the read that waits for it expires
/// or is cancelled. No thread starts for that read, and the next one gets the
/// place.
#[tokio::test]
async fn a_read_that_ends_as_its_place_comes_free_starts_no_thread() {
    let gone = Path::new("/w/gone");
    for expires in [true, false] {
        let mut probes = RootProbes::default();
        let threads = Arc::new(AtomicUsize::new(0));
        probes.started = Some(Arc::new({
            let threads = threads.clone();
            move || {
                threads.fetch_add(1, Ordering::SeqCst);
            }
        }));
        let place = probes.running.try_enter(gone).unwrap();
        let context = read(if expires { SHORT } else { LONG });
        // The read waits first. The other half then runs without a pause, so the
        // read learns of its end and of the free place at once.
        let (answer, ()) = tokio::join!(biased; probes.run(gone, &context, |_| ()), async {
            if expires {
                std::thread::sleep(SHORT * 2);
            } else {
                context.cancellation().cancel();
            }
            drop(place);
        });
        assert_eq!(answer, None);
        assert_eq!(threads.load(Ordering::SeqCst), 0, "expires: {expires}");
        assert!(probes.running().is_empty());
        assert!(probes.answers("/w/gone").await);
        assert_eq!(threads.load(Ordering::SeqCst), 1);
    }

    // The read ends between the question before the place and the one after it.
    let probes = RootProbes::default();
    let asked = AtomicUsize::new(0);
    let waits = || asked.fetch_add(1, Ordering::SeqCst) == 0;
    assert!(probes.running.enter(gone, waits).await.is_none());
    assert_eq!(asked.load(Ordering::SeqCst), 2);
    assert!(probes.running().is_empty());
    // One that has ended before does not even ask for a place.
    assert!(probes.running.enter(gone, || false).await.is_none());
}

/// Roots on drives that hang fill the places of the service, one each, and keep
/// them after their reads have ended. The next read then ends with its time and
/// opens nothing. The end of one call makes room for one.
#[tokio::test]
async fn calls_that_hang_fill_a_fixed_number_of_places() {
    let probes = RootProbes::with_limits(3, 3);
    let (drives, _began) = Drives::new();
    let mut hung = Vec::new();
    for (root, path) in [("a", "/a/x/1"), ("b", "/b/x/1"), ("c", "/c/x/1")] {
        // With one drive hung, and with two, another one answers.
        assert!(probes.answers("/w/here").await);
        let (answers, hanging) = drives.hangs(root);
        let context = read(LONG);
        let (ended, ()) = tokio::join!(probes.run(Path::new(path), &context, hanging), async {
            while !drives.begun.lock().unwrap().contains(&root) {
                tokio::task::yield_now().await;
            }
            context.cancellation().cancel();
        });
        assert_eq!(ended, None);
        hung.push(answers);
    }
    assert_eq!(drives.begun(), ["a", "b", "c"]);
    let full = ["/a/x/1", "/b/x/1", "/c/x/1"].map(PathBuf::from);
    for root in ["/d/x/1", "/w/here", "/a/x/1"] {
        let (_, more) = drives.hangs("more");
        assert_eq!(
            probes.run(Path::new(root), &read(SHORT), more).await,
            None,
            "{root}"
        );
        assert_eq!(probes.running(), full, "{root}");
    }
    assert!(drives.begun().is_empty());

    hung.remove(1).send(()).unwrap();
    assert!(probes.answers("/w/here").await);
    assert_eq!(probes.running(), [full[0].clone(), full[2].clone()]);
}

/// The folders of one drive cannot take every place, so a drive that hangs
/// leaves the others readable however many folders it has.
#[tokio::test]
async fn one_drive_that_hangs_leaves_room_for_the_others() {
    let probes = RootProbes::with_limits(4, 2);
    let (drives, mut began) = Drives::new();
    let share = ["/mnt/share/1", "/mnt/share/2", "/mnt/share/3"].map(Path::new);
    let mut hung = Vec::new();
    for root in &share[..2] {
        let (answers, hanging) = drives.hangs("share");
        let context = read(LONG);
        let (ended, _) = tokio::join!(probes.run(root, &context, hanging), async {
            began.recv().await.unwrap();
            context.cancellation().cancel();
        });
        assert_eq!(ended, None);
        hung.push(answers);
    }
    let (_, third) = drives.hangs("third");
    assert_eq!(probes.run(share[2], &read(SHORT), third).await, None);
    assert_eq!(probes.running(), share[..2]);
    assert!(probes.answers("/mnt/other/1").await);
    hung.clear();
    assert!(probes.answers("/mnt/share/3").await);
}

#[test]
fn a_path_names_the_drive_that_can_hold_it_up() {
    let same = |a: &str, b: &str| drive(Path::new(a)) == drive(Path::new(b));
    assert!(same("/mnt/share/a", "/mnt/share/b/c"));
    assert!(!same("/mnt/share/a", "/mnt/other/a"));
    assert!(!same("/Volumes/One", "/Volumes/Two"));
    if cfg!(windows) {
        assert!(same(r"C:\work\a", r"\\?\c:\other\b"));
        assert!(!same(r"C:\work\a", r"D:\work\a"));
        assert!(same(r"\\Files\one\a", r"\\?\UNC\files\two\b"));
        assert!(!same(r"\\files\one\a", r"\\backup\one\a"));
    }
}

/// One look asks every root at once, each in its own place. It answers only when
/// all of them have, and a root that hangs costs no other look its answer.
#[tokio::test]
async fn one_look_probes_its_roots_side_by_side() {
    let owner = tempfile::tempdir().unwrap();
    let base = owner.path().canonicalize().unwrap();
    let roots = ["one", "two"].map(|name| base.join(name));
    roots
        .iter()
        .for_each(|root| std::fs::create_dir(root).unwrap());
    let wanted = |roots: &[PathBuf]| {
        roots
            .iter()
            .map(|root| question(root, false, &[]))
            .collect()
    };
    let probes = Arc::new(RootProbes::default());
    let look = eyes(probes.clone());
    let answers = look(wanted(&roots), Instant::now() + LONG).await;
    assert_eq!(answers.unwrap().len(), 2);

    let place = probes.running.try_enter(&roots[0]).unwrap();
    let began = Instant::now();
    assert!(look(wanted(&roots), Instant::now() + SHORT).await.is_none());
    assert!(began.elapsed() >= SHORT);
    let other = look(wanted(&roots[1..]), Instant::now() + LONG).await;
    assert_eq!(other.unwrap().len(), 1);
    drop(place);
    assert!(look(wanted(&roots), Instant::now() + LONG).await.is_some());
    assert!(probes.running().is_empty());
}

/// Probes whose threads report themselves and then wait to be let go.
fn held_threads() -> (
    Arc<RootProbes>,
    tokio::sync::mpsc::UnboundedReceiver<()>,
    Sender<()>,
) {
    let (starts, started) = tokio::sync::mpsc::unbounded_channel();
    let (goes, held) = channel::<()>();
    let held = Mutex::new(held);
    let wait = move || {
        let _ = starts.send(());
        let _ = held.lock().unwrap().recv();
    };
    let probes = RootProbes {
        started: Some(Arc::new(wait)),
        ..RootProbes::default()
    };
    (Arc::new(probes), started, goes)
}

impl RootProbes {
    /// A reader of its own that looks at a root.
    fn reader(
        self: &Arc<Self>,
        question: &Question,
        limit: Duration,
    ) -> tokio::task::JoinHandle<Option<Answer>> {
        let (probes, question) = (self.clone(), question.clone());
        tokio::spawn(async move { probes.look(question, Instant::now() + limit).await })
    }

    /// Wait until so many readers wait for the next look at a root.
    async fn queued(&self, root: &Path, readers: usize) {
        while self.waiting().get(root).map_or(0, Vec::len) != readers {
            tokio::task::yield_now().await;
        }
    }
}

/// However many readers wait for a root, one look answers them. It is the next
/// one: the look that had begun when they asked answers only the reader that it
/// is for. Each reader gets what its own look would have shown it.
#[tokio::test]
async fn readers_that_wait_for_a_root_share_its_next_look() {
    let owner = tempfile::tempdir().unwrap();
    let root = owner.path().canonicalize().unwrap();
    std::fs::create_dir(root.join("b")).unwrap();
    let (probes, mut started, goes) = held_threads();
    let asks_a = question(&root, false, &["a"]);
    let before = asks_a.clone().look(&|| true);
    let first = probes.reader(&asks_a, LONG);
    started.recv().await.unwrap();
    // This look has begun. These readers wait for the next one.
    let asked: Vec<_> = [
        question(&root, false, &["a"]),
        question(&root, true, &[]),
        question(&root, false, &["b", "b/none"]),
    ]
    .into_iter()
    .cycle()
    .take(12)
    .collect();
    let mut readers: Vec<_> = (asked.iter())
        .map(|question| probes.reader(question, LONG))
        .collect();
    probes.queued(&root, 12).await;
    goes.send(()).unwrap();
    assert_eq!(first.await.unwrap(), before);
    tokio::select! {
        second = started.recv() => second.unwrap(),
        _ = &mut readers[0] => panic!("the look that had begun answered a later reader"),
    }
    assert!(readers.iter().all(|reader| !reader.is_finished()));

    // The directory comes before the second look, so that look shows it.
    std::fs::create_dir(root.join("a")).unwrap();
    goes.send(()).unwrap();
    for (question, reader) in asked.into_iter().zip(readers) {
        let own = question.clone().look(&|| true);
        assert_eq!(reader.await.unwrap(), own, "{question:?}");
    }
    assert_ne!(before, asks_a.look(&|| true));
    assert!(started.try_recv().is_err(), "a third look");
    assert!(probes.running().is_empty() && probes.waiting().is_empty());
}

/// A reader whose time ends or whose caller leaves has no answer. The others
/// that share its look have theirs, also when the look began for that reader.
#[tokio::test]
async fn a_reader_that_ends_leaves_the_look_to_the_others() {
    let owner = tempfile::tempdir().unwrap();
    let root = owner.path().canonicalize().unwrap();
    let asks = question(&root, true, &[]);
    for expires in [true, false] {
        for first in [true, false] {
            let (probes, mut started, goes) = held_threads();
            // The readers wait while something else has the place.
            let place = probes.running.try_enter(&root).unwrap();
            let limit = if expires { SHORT * 10 } else { LONG };
            let stays = |probes: &Arc<RootProbes>| probes.reader(&asks, LONG);
            let mut before = Vec::new();
            if !first {
                before.push(stays(&probes));
                probes.queued(&root, 1).await;
            }
            let ends = probes.reader(&asks, limit);
            probes.queued(&root, before.len() + 1).await;
            before.push(stays(&probes));
            probes.queued(&root, before.len() + 1).await;
            drop(place);
            started.recv().await.unwrap();
            if expires {
                assert_eq!(ends.await.unwrap(), None);
            } else {
                ends.abort();
                assert!(ends.await.unwrap_err().is_cancelled());
            }
            assert!(before.iter().all(|reader| !reader.is_finished()));
            goes.send(()).unwrap();
            for reader in before {
                assert!(reader.await.unwrap().is_some(), "expires: {expires}");
            }
            assert!(started.try_recv().is_err(), "one look for all");
        }
    }
}

/// Readers that end while they wait leave nothing behind, and no thread starts
/// for them, not even when their time ends as the place comes free.
#[tokio::test]
async fn no_look_begins_for_readers_that_have_ended() {
    let gone = Path::new("/w/gone");
    let (probes, mut started, _goes) = held_threads();
    let asks = question(gone, true, &[]);
    let place = probes.running.try_enter(gone).unwrap();
    let left = probes.reader(&asks, LONG);
    probes.queued(gone, 1).await;
    left.abort();
    probes.queued(gone, 0).await;
    assert_eq!(probes.reader(&asks, SHORT).await.unwrap(), None);
    assert!(probes.waiting().is_empty());

    let until = Instant::now() + SHORT;
    let late = probes.look(asks.clone(), until);
    let (late, ()) = tokio::join!(biased; late, async {
        std::thread::sleep(SHORT * 2);
        drop(place);
    });
    assert_eq!(late, None);
    let place = probes.running.try_enter(gone).unwrap();
    // What `begin` finds when the time of its only reader has just ended.
    let (answer, mut answered) = oneshot::channel();
    let reader = Reader {
        id: u64::MAX,
        question: asks,
        deadline: Instant::now(),
        answer,
    };
    probes.waiting().insert(gone.into(), vec![reader]);
    probes.begin(place);
    assert!(answered.try_recv().is_err());
    assert!(started.try_recv().is_err(), "a thread started");
    assert!(probes.running().is_empty() && probes.waiting().is_empty());
}

/// A look that panics and one whose thread cannot start answer none of their
/// readers and give the place back. The next look answers.
#[tokio::test]
async fn a_look_that_fails_answers_nobody_and_frees_its_place() {
    let owner = tempfile::tempdir().unwrap();
    let root = owner.path().canonicalize().unwrap();
    let asks = question(&root, true, &[]);
    for panics in [true, false] {
        let mut probes = RootProbes::default();
        let looks = Arc::new(AtomicUsize::new(0));
        if panics {
            let looks = looks.clone();
            probes.started = Some(Arc::new(move || {
                let earlier = looks.fetch_add(1, Ordering::SeqCst);
                assert!(earlier > 0, "the first look of the test fails");
            }));
        } else {
            probes.stack = Some(1 << 50);
        }
        let mut probes = Arc::new(probes);
        let place = probes.running.try_enter(&root).unwrap();
        let readers = [(); 3].map(|()| probes.reader(&asks, LONG));
        probes.queued(&root, 3).await;
        drop(place);
        for reader in readers {
            assert_eq!(reader.await.unwrap(), None, "panics: {panics}");
        }
        assert!(probes.running().is_empty() && probes.waiting().is_empty());
        if !panics {
            Arc::get_mut(&mut probes).unwrap().stack = None;
        }
        assert!(probes.reader(&asks, LONG).await.unwrap().is_some());
    }
}
