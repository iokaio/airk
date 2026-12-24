// SPDX-License-Identifier: Apache-2.0
//! The system's change notifications and the checks on them. They are hints: the
//! periodic inventory remains authoritative.
use airk_ingest::root_identity::RootIdentity;
use notify::EventKind;
use std::{
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc::SyncSender,
    },
    time::Duration,
};

#[cfg(windows)]
mod windows;
/// The system's change notifications. On Windows this is AIRK's own adapter,
/// because the one in `notify` does not report lost notices.
#[cfg(not(windows))]
pub(crate) use notify::RecommendedWatcher as DirectoryWatcher;
#[cfg(windows)]
pub(crate) use windows::WindowsWatcher as DirectoryWatcher;

const EVENT_PATH_BYTES: usize = 32768;

/// The terminal failure of a watcher, which no event reports. `notify` offers
/// none for the other systems.
pub(crate) fn health(watcher: &DirectoryWatcher) -> notify::Result<()> {
    #[cfg(windows)]
    {
        watcher.health()
    }
    #[cfg(not(windows))]
    {
        let _ = watcher;
        Ok(())
    }
}

/// Whether every notice that the watcher had queued when this call began has
/// been handed to its callback, and none arrived while it asked. On Windows the
/// answer is never yes while a folder off local fixed disks is covered (see the
/// adapter's `MARK_PASSES`). `notify` cannot be asked on the other systems.
pub(crate) fn caught_up(watcher: &mut DirectoryWatcher, limit: Duration) -> notify::Result<bool> {
    #[cfg(windows)]
    {
        watcher.caught_up(limit)
    }
    #[cfg(not(windows))]
    {
        let _ = (watcher, limit);
        Ok(true)
    }
}

/// Whether this process may create no further directory watcher. Only the
/// Windows adapter has such a limit (see its `MAX_ABANDONED`).
pub(crate) fn adapters_exhausted() -> bool {
    #[cfg(windows)]
    {
        windows::exhausted(&windows::ABANDONED)
    }
    #[cfg(not(windows))]
    {
        false
    }
}

/// What the watch of a path has open, compared with the directory it should.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[cfg_attr(
    not(windows),
    allow(dead_code, reason = "only the Windows adapter can tell")
)]
pub(crate) enum Attachment {
    /// Exactly that directory.
    Attached,
    /// No watch covers the path, or its watch has another directory open. The
    /// path is not covered.
    Detached,
    /// A watch covers the path and reports its changes, but which directory it
    /// has open cannot be read. It proves nothing.
    Unidentified,
}

/// Whether the watch of `path` has exactly this directory open. A watch attaches
/// to a directory and stays with it when something else takes the path. `notify`
/// does not say which one it has. `path` is the registered spelling.
pub(crate) fn attached(
    watcher: &DirectoryWatcher,
    path: &Path,
    directory: &RootIdentity,
) -> notify::Result<Attachment> {
    #[cfg(windows)]
    {
        use windows::Held;
        Ok(match watcher.identity(path)? {
            Held::Folder(watched) if watched.same(directory) => Attachment::Attached,
            Held::Folder(_) | Held::Nothing => Attachment::Detached,
            Held::Unknown => Attachment::Unidentified,
        })
    }
    #[cfg(not(windows))]
    {
        let _ = (watcher, path, directory);
        Ok(Attachment::Attached)
    }
}

pub(crate) fn deliver(
    sender: &SyncSender<Vec<PathBuf>>,
    overflow: &AtomicBool,
    result: notify::Result<notify::Event>,
) {
    let Ok(event) = result else {
        overflow.store(true, Ordering::Release);
        return;
    };
    if event.need_rescan() {
        overflow.store(true, Ordering::Release);
    }
    if matches!(event.kind, EventKind::Access(_)) {
        return;
    }
    if event.paths.is_empty()
        || event.paths.len() > 8
        || event
            .paths
            .iter()
            .map(|path| path.as_os_str().len())
            .sum::<usize>()
            > EVENT_PATH_BYTES
    {
        overflow.store(true, Ordering::Release);
        return;
    }
    if sender.try_send(event.paths).is_err() {
        overflow.store(true, Ordering::Release);
    }
}

pub(crate) fn comparison_path(path: &Path) -> PathBuf {
    #[cfg(windows)]
    {
        PathBuf::from(
            path.to_string_lossy()
                .trim_start_matches(r"\\?\")
                .to_lowercase(),
        )
    }
    #[cfg(not(windows))]
    {
        path.to_path_buf()
    }
}

/// Whether the last name has the form Windows generates for old programs, such
/// as `LONGNA~1.TXT`. A notice may use it in place of the long name.
pub(crate) fn short_name(path: &Path) -> bool {
    let Some(name) = path.file_name().and_then(|name| name.to_str()) else {
        return false;
    };
    let (stem, extension) = name.split_once('.').unwrap_or((name, ""));
    stem.len() <= 8
        && extension.len() <= 3
        && stem.rsplit_once('~').is_some_and(|(start, number)| {
            !start.is_empty()
                && !number.is_empty()
                && number.bytes().all(|byte| byte.is_ascii_digit())
        })
}

pub(crate) fn relevant(path: &Path, root: &Path, data: &Path) -> bool {
    let path = comparison_path(path);
    let root = comparison_path(root);
    if path.starts_with(comparison_path(data)) {
        return false;
    }
    let Ok(relative) = path.strip_prefix(root) else {
        return false;
    };
    // Credential defaults are left to the scan, which honors user whitelists.
    !relative
        .components()
        .any(|component| airk_ingest::excluded(&component.as_os_str().to_string_lossy()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc;

    #[test]
    fn bounded_callback_marks_overflow_and_ignores_access() {
        let (sender, receiver) = mpsc::sync_channel(1);
        let overflow = AtomicBool::new(false);
        let event = || notify::Event::new(EventKind::Any).add_path(PathBuf::from("fixture"));
        deliver(&sender, &overflow, Ok(event()));
        deliver(&sender, &overflow, Ok(event()));
        assert!(overflow.swap(false, Ordering::AcqRel));
        assert_eq!(receiver.try_iter().count(), 1);
        deliver(
            &sender,
            &overflow,
            Ok(notify::Event::new(EventKind::Access(
                notify::event::AccessKind::Any,
            ))),
        );
        assert!(!overflow.load(Ordering::Acquire));
        assert!(receiver.try_recv().is_err());
        deliver(
            &sender,
            &overflow,
            Ok(event().set_flag(notify::event::Flag::Rescan)),
        );
        assert!(overflow.load(Ordering::Acquire));
    }

    #[test]
    fn excluded_folders_and_the_data_root_are_not_relevant() {
        let root = std::env::temp_dir().join("source");
        let data = root.join("managed");
        assert!(relevant(&root.join("src/main.rs"), &root, &data));
        assert!(!relevant(&data.join("index.sqlite3"), &root, &data));
        assert!(!relevant(&root.join("target/build"), &root, &data));
        assert!(!relevant(&std::env::temp_dir(), &root, &data));
    }
}
