// SPDX-License-Identifier: Apache-2.0
//! Keep Core ML from reusing compiled models that this service did not build.
//!
//! ONNX Runtime compiles each Core ML session into a fresh temporary
//! `.mlmodelc` and removes it. Core ML's E5RT runtime also keeps compiled
//! bundles under `~/Library/Caches/<bundle id>/com.apple.e5rt.e5bundlecache`.
//! That directory is mutable user state, not part of the signed app, and on the
//! Mac Neo it was never reused across processes: each run added about 2.3 GB.
//!
//! Every Core ML compile and every purge in the service holds one process-wide
//! lock. Before the first compile of a resident, AIRK purges the cache and
//! confirms it is absent or empty; later buckets of the same resident compile
//! under the same lock. After the last Core ML session closes, AIRK purges
//! again. A failed purge refuses the route, and a failed purge after close is
//! recorded so the route retires with `session_failed` until the owner changes
//! a scoring setting. Purging cost nothing measurable: admission took 7.5 s with
//! an empty cache and 6.7 to 6.8 s with a populated one.
//!
//! Trust boundary (scoring contract): a process running as the same user can
//! change this cache at any time. That is outside AIRK's local trust model
//! (decision 24 and the local trust simplification), so the purge is a
//! consistency step, not an fd-bound transaction.

#[cfg(any(target_os = "macos", all(test, unix)))]
use std::path::Path;
#[cfg(target_os = "macos")]
use std::path::PathBuf;
use std::{
    io,
    sync::{
        Mutex, MutexGuard,
        atomic::{AtomicBool, Ordering},
    },
};

/// The service app's `CFBundleIdentifier` (scripts/build-service-runtime.py).
#[cfg(any(target_os = "macos", all(test, unix)))]
pub(super) const SERVICE_BUNDLE_ID: &str = "io.iokaio.airk.service";
#[cfg(any(target_os = "macos", all(test, unix)))]
const E5RT_CACHE: &str = "com.apple.e5rt.e5bundlecache";

static COMPILE: Mutex<()> = Mutex::new(());
static CLEANUP_FAILED: AtomicBool = AtomicBool::new(false);

/// Held across a Core ML purge, its emptiness check and the compile that
/// follows, so no two AIRK turns or buckets can interleave them.
pub(super) struct CompileLock {
    _guard: MutexGuard<'static, ()>,
}

pub(super) fn lock() -> CompileLock {
    CompileLock {
        _guard: COMPILE
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner),
    }
}

/// A cleanup after the sessions closed failed; the route stays retired.
pub(super) fn cleanup_failed() -> bool {
    CLEANUP_FAILED.load(Ordering::Acquire)
}

/// A scoring settings change retries the route and its cleanup.
pub(super) fn clear_cleanup_failure() {
    CLEANUP_FAILED.store(false, Ordering::Release);
}

/// Refuse a link at removal time for the cache, the bundle directory and the
/// caches folder that holds it. macOS has no reparse points; a symlink is the
/// only redirection.
#[cfg(any(target_os = "macos", all(test, unix)))]
fn unredirected(path: &Path, owner: u32) -> io::Result<bool> {
    use std::os::unix::fs::MetadataExt;
    match std::fs::symlink_metadata(path) {
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(false),
        Err(error) => Err(error),
        Ok(facts) if facts.file_type().is_symlink() => Err(io::Error::other(format!(
            "Core ML cache path is a link: {}",
            path.display()
        ))),
        Ok(facts) if !facts.file_type().is_dir() || facts.uid() != owner => {
            Err(io::Error::other(format!(
                "Core ML cache path is not a directory owned by this user: {}",
                path.display()
            )))
        }
        Ok(_) => Ok(true),
    }
}

/// Remove the E5RT cache below `caches` (the user's `Library/Caches`).
///
/// `before_remove` runs between the first observation and the removal-time
/// checks; tests use it to replace paths. Removal never follows links: the
/// caches folder, the bundle directory and the cache must each be a real
/// directory owned by this user when removal starts, and the recursive removal
/// does not traverse links inside the tree.
#[cfg(any(target_os = "macos", all(test, unix)))]
fn purge_with(caches: &Path, before_remove: impl FnOnce()) -> io::Result<()> {
    // SAFETY: scalar identity query with no pointers.
    let owner = unsafe { libc::geteuid() };
    let bundle = caches.join(SERVICE_BUNDLE_ID);
    let cache = bundle.join(E5RT_CACHE);
    if !unredirected(&bundle, owner)? || !unredirected(&cache, owner)? {
        return Ok(());
    }
    before_remove();
    // Removal-time checks, from the caches folder down to the cache itself.
    for path in [caches, bundle.as_path(), cache.as_path()] {
        if !unredirected(path, owner)? {
            return Ok(());
        }
    }
    // std's recursive removal opens each directory without following links
    // and unlinks links rather than traversing them.
    match std::fs::remove_dir_all(&cache) {
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
        other => other,
    }
}

#[cfg(any(target_os = "macos", all(test, unix)))]
pub(super) fn purge_at(caches: &Path) -> io::Result<()> {
    purge_with(caches, || {})
}

/// The cache must be absent or an empty real directory before a first compile.
#[cfg(any(target_os = "macos", all(test, unix)))]
fn confirm_empty(caches: &Path) -> io::Result<()> {
    // SAFETY: scalar identity query with no pointers.
    let owner = unsafe { libc::geteuid() };
    let bundle = caches.join(SERVICE_BUNDLE_ID);
    let cache = bundle.join(E5RT_CACHE);
    if !unredirected(&bundle, owner)? || !unredirected(&cache, owner)? {
        return Ok(());
    }
    if std::fs::read_dir(&cache)?.next().is_some() {
        return Err(io::Error::other(
            "Core ML compiled-model cache was repopulated after the purge",
        ));
    }
    Ok(())
}

/// Purge, then confirm the cache is absent or empty; both under the caller's lock.
#[cfg(any(target_os = "macos", all(test, unix)))]
fn prepare_at(caches: &Path, purge: impl FnOnce(&Path) -> io::Result<()>) -> io::Result<()> {
    purge(caches)?;
    confirm_empty(caches)
}

/// The logged-in user's caches folder, from the passwd entry rather than HOME.
#[cfg(target_os = "macos")]
fn caches() -> io::Result<PathBuf> {
    Ok(airk_process::user_folders::home()
        .map_err(io::Error::other)?
        .join("Library/Caches"))
}

/// Before a resident's first Core ML compile: purge and confirm, under `_lock`.
#[cfg(target_os = "macos")]
pub(super) fn prepare_first_compile(_lock: &CompileLock) -> io::Result<()> {
    prepare_at(&caches()?, purge_at)
}

#[cfg(not(target_os = "macos"))]
pub(super) fn prepare_first_compile(_lock: &CompileLock) -> io::Result<()> {
    Ok(())
}

#[cfg(target_os = "macos")]
fn purge_now() -> io::Result<()> {
    purge_at(&caches()?)
}

#[cfg(not(target_os = "macos"))]
fn purge_now() -> io::Result<()> {
    Ok(())
}

/// Purges when the last Core ML session of a resident closes, under the lock.
/// A failure is recorded, so the route retires instead of looking clean.
pub(super) struct PurgeOnDrop {
    purge: fn() -> io::Result<()>,
}

impl PurgeOnDrop {
    pub(super) fn new() -> Self {
        Self { purge: purge_now }
    }
}

impl Drop for PurgeOnDrop {
    fn drop(&mut self) {
        let _lock = lock();
        if (self.purge)().is_err() {
            CLEANUP_FAILED.store(true, Ordering::Release);
        }
    }
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;

    // Tests that touch the process-wide lock or flag run one at a time.
    static SERIAL: Mutex<()> = Mutex::new(());

    fn caches() -> tempfile::TempDir {
        tempfile::tempdir().unwrap()
    }

    fn cache_in(root: &Path) -> std::path::PathBuf {
        root.join(SERVICE_BUNDLE_ID).join(E5RT_CACHE)
    }

    #[test]
    fn a_stale_or_tampered_cache_is_removed_before_use() {
        let root = caches();
        let cache = cache_in(root.path());
        // A bundle for a later bucket, as another process could have left it.
        let stale =
            cache.join("25F80/7BF77EC529E973E4A7A4C641B0704356B3AB47CD56FC1F177F61534DEA8FBB05");
        std::fs::create_dir_all(&stale).unwrap();
        std::fs::write(stale.join("model.bundle"), b"tampered compiled model").unwrap();
        prepare_at(root.path(), purge_at).unwrap();
        assert!(!cache.exists());
        assert!(root.path().join(SERVICE_BUNDLE_ID).is_dir());
        // A second purge with nothing left is a no-op.
        purge_at(root.path()).unwrap();
    }

    #[test]
    fn an_absent_or_empty_cache_needs_no_purge() {
        let root = caches();
        prepare_at(root.path(), purge_at).unwrap();
        std::fs::create_dir_all(cache_in(root.path())).unwrap();
        confirm_empty(root.path()).unwrap();
    }

    #[test]
    fn a_cache_repopulated_after_the_purge_refuses_the_compile() {
        let root = caches();
        std::fs::create_dir_all(cache_in(root.path())).unwrap();
        // The injected purge succeeds, then another producer refills the cache.
        let refused = prepare_at(root.path(), |caches| {
            purge_at(caches)?;
            std::fs::create_dir_all(cache_in(caches).join("25F80"))
        });
        assert!(refused.is_err());
        // A purge failure refuses before any compile, too.
        let failed = prepare_at(root.path(), |_| Err(io::Error::other("injected")));
        assert!(failed.is_err());
    }

    #[test]
    fn a_linked_cache_parent_or_cache_file_refuses() {
        let root = caches();
        let elsewhere = caches();
        std::os::unix::fs::symlink(elsewhere.path(), root.path().join(SERVICE_BUNDLE_ID)).unwrap();
        assert!(purge_at(root.path()).is_err());
        assert!(confirm_empty(root.path()).is_err());

        let other = caches();
        std::fs::create_dir(other.path().join(SERVICE_BUNDLE_ID)).unwrap();
        std::fs::write(cache_in(other.path()), b"not a directory").unwrap();
        assert!(purge_at(other.path()).is_err());
    }

    #[test]
    fn a_bundle_replaced_by_a_link_at_removal_time_refuses_and_deletes_nothing() {
        let root = caches();
        let outside = caches();
        let target = outside.path().join(E5RT_CACHE);
        std::fs::create_dir_all(target.join("keep")).unwrap();
        std::fs::write(target.join("keep/file"), b"outside AIRK").unwrap();
        std::fs::create_dir_all(cache_in(root.path()).join("25F80")).unwrap();
        let bundle = root.path().join(SERVICE_BUNDLE_ID);
        let swapped = purge_with(root.path(), || {
            std::fs::remove_dir_all(&bundle).unwrap();
            std::os::unix::fs::symlink(outside.path(), &bundle).unwrap();
        });
        assert!(swapped.is_err());
        assert_eq!(
            std::fs::read(target.join("keep/file")).unwrap(),
            b"outside AIRK"
        );
    }

    #[test]
    fn a_cache_replaced_by_a_link_at_removal_time_refuses_and_deletes_nothing() {
        let root = caches();
        let outside = caches();
        std::fs::write(outside.path().join("keep"), b"outside AIRK").unwrap();
        let cache = cache_in(root.path());
        std::fs::create_dir_all(&cache).unwrap();
        let swapped = purge_with(root.path(), || {
            std::fs::remove_dir_all(&cache).unwrap();
            std::os::unix::fs::symlink(outside.path(), &cache).unwrap();
        });
        assert!(swapped.is_err());
        assert_eq!(
            std::fs::read(outside.path().join("keep")).unwrap(),
            b"outside AIRK"
        );
    }

    #[test]
    fn a_caches_folder_replaced_by_a_link_at_removal_time_refuses() {
        let parent = caches();
        let root = parent.path().join("Caches");
        std::fs::create_dir_all(cache_in(&root).join("25F80")).unwrap();
        let moved = parent.path().join("moved");
        let swapped = purge_with(&root, || {
            std::fs::rename(&root, &moved).unwrap();
            std::os::unix::fs::symlink(&moved, &root).unwrap();
        });
        assert!(swapped.is_err());
        assert!(cache_in(&moved).join("25F80").is_dir());
    }

    #[test]
    fn a_link_inside_the_cache_is_removed_without_following_it() {
        let root = caches();
        let outside = caches();
        let kept = outside.path().join("keep.txt");
        std::fs::write(&kept, b"outside the cache").unwrap();
        let cache = cache_in(root.path());
        std::fs::create_dir_all(&cache).unwrap();
        std::os::unix::fs::symlink(outside.path(), cache.join("link")).unwrap();
        purge_at(root.path()).unwrap();
        assert!(!cache.exists());
        assert_eq!(std::fs::read(&kept).unwrap(), b"outside the cache");
    }

    #[test]
    fn a_failed_cleanup_after_close_is_recorded_until_settings_change() {
        let _serial = SERIAL
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        clear_cleanup_failure();
        drop(PurgeOnDrop { purge: || Ok(()) });
        assert!(!cleanup_failed());
        drop(PurgeOnDrop {
            purge: || Err(io::Error::other("injected cleanup failure")),
        });
        assert!(cleanup_failed());
        clear_cleanup_failure();
        assert!(!cleanup_failed());
    }

    #[test]
    fn compiles_and_purges_are_serialized() {
        let _serial = SERIAL
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let held = lock();
        let (sender, receiver) = std::sync::mpsc::channel();
        let waiter = std::thread::spawn(move || {
            let _second = lock();
            sender.send(()).unwrap();
        });
        assert!(
            receiver
                .recv_timeout(std::time::Duration::from_millis(100))
                .is_err(),
            "a second compile entered while the first held the lock"
        );
        drop(held);
        receiver
            .recv_timeout(std::time::Duration::from_secs(10))
            .expect("the second compile proceeds after release");
        waiter.join().unwrap();
    }

    #[test]
    fn the_bundle_identifier_matches_the_runtime_builder() {
        let builder = include_str!("../../../../../scripts/build-service-runtime.py");
        assert!(builder.contains("\"CFBundleIdentifier\": \"io.iokaio.airk.service\""));
        assert_eq!(SERVICE_BUNDLE_ID, "io.iokaio.airk.service");
    }
}
