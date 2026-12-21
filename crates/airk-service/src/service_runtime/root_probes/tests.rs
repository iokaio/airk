// SPDX-License-Identifier: Apache-2.0
//! Probes that the test holds, as a drive that does not answer would.
use super::*;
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
