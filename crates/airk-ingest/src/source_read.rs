// SPDX-License-Identifier: Apache-2.0
//! Read-only source handles with no-follow traversal, independent of discovery metadata.
use crate::{remembered_folders::RememberedFolders, root_identity::RootIdentity};
use anyhow::{Context, Result, ensure};
use std::{
    fs::File,
    io::Read,
    path::{Component, Path},
};

#[derive(Debug)]
struct PrivateArchive;
impl std::fmt::Display for PrivateArchive {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str("private retained agent-edit input is excluded")
    }
}
impl std::error::Error for PrivateArchive {}

/// Another program held a regular source file (Windows sharing/lock violation
/// or Unix mandatory lock `WouldBlock`). Never emitted for ancestor
/// directories, links, missing files, permission errors, or private archives.
#[derive(Debug)]
pub struct SourceFileInUse;
impl std::fmt::Display for SourceFileInUse {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str("source file is in use by another program")
    }
}
impl std::error::Error for SourceFileInUse {}

pub fn is_source_file_in_use(error: &anyhow::Error) -> bool {
    error.chain().any(|cause| cause.is::<SourceFileInUse>())
}

fn is_in_use_io_error(error: &std::io::Error) -> bool {
    #[cfg(windows)]
    {
        matches!(error.raw_os_error(), Some(32 | 33))
    }
    #[cfg(unix)]
    {
        error.kind() == std::io::ErrorKind::WouldBlock
    }
    #[cfg(not(any(windows, unix)))]
    {
        let _ = error;
        false
    }
}

#[cfg(any(test, feature = "test-support"))]
static IN_USE_FAULTS: std::sync::Mutex<std::collections::BTreeSet<std::path::PathBuf>> =
    std::sync::Mutex::new(std::collections::BTreeSet::new());

/// Cross-platform test seam: forces protected reads of `path` (regular leaf
/// files only) to report [`SourceFileInUse`] until dropped.
#[cfg(any(test, feature = "test-support"))]
pub struct InUseFaultGuard(std::path::PathBuf);

#[cfg(any(test, feature = "test-support"))]
pub fn inject_in_use(path: &Path) -> InUseFaultGuard {
    let key = path.canonicalize().unwrap_or_else(|_| path.to_path_buf());
    IN_USE_FAULTS
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .insert(key.clone());
    InUseFaultGuard(key)
}

#[cfg(any(test, feature = "test-support"))]
impl Drop for InUseFaultGuard {
    fn drop(&mut self) {
        IN_USE_FAULTS
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .remove(&self.0);
    }
}

fn fault_injected_in_use(path: &Path) -> bool {
    #[cfg(any(test, feature = "test-support"))]
    {
        let guard = IN_USE_FAULTS
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if guard.is_empty() {
            return false;
        }
        if guard.contains(path) {
            return true;
        }
        path.canonicalize()
            .ok()
            .is_some_and(|canonical| guard.contains(&canonical))
    }
    #[cfg(not(any(test, feature = "test-support")))]
    {
        let _ = path;
        false
    }
}

fn is_reparse_or_symlink(meta: &std::fs::Metadata) -> bool {
    #[cfg(windows)]
    let reparse = {
        use std::os::windows::fs::MetadataExt;
        meta.file_attributes() & 0x400 != 0
    };
    #[cfg(not(windows))]
    let reparse = false;
    reparse || meta.file_type().is_symlink()
}

/// Confirm a leaf path is a regular non-link, non-archive file before
/// classifying an OS sharing/lock failure as [`SourceFileInUse`].
fn confirm_regular_leaf_in_use(path: &Path) -> bool {
    let Ok(meta) = std::fs::symlink_metadata(path) else {
        return false;
    };
    if !meta.is_file() || is_reparse_or_symlink(&meta) {
        return false;
    }
    require_nonarchive(path).is_ok()
}

/// Observe names only, never substitute a resolved spelling for authorized
/// no-follow traversal. Repeat after opening/pinning directories, before bytes.
fn require_nonarchive(path: &Path) -> Result<()> {
    let check = |path: &Path| -> Result<()> {
        ensure!(
            !airk_core::source_policy::retained_agent_edit_path(&path.to_string_lossy()),
            PrivateArchive
        );
        Ok(())
    };
    check(path)?;
    check(&path.canonicalize()?)
}

/// Read only a `.git` marker at the selected root or one direct child, using
/// protected no-follow traversal. At most 4097 bytes are returned; the extra byte
/// reports truncation and must never be parsed as a complete gitdir reference.
/// This starts no discovery, extraction, model, writer or indexing operation.
pub fn read_git_marker(
    root: &Path,
    relative: &Path,
    remembered: &RememberedFolders,
) -> Result<Vec<u8>> {
    ensure!(
        root.is_absolute() && relative.as_os_str().len() <= 4096,
        "invalid repository marker root or locator size"
    );
    let components = relative.components().take(3).collect::<Vec<_>>();
    ensure!(
        (1..=2).contains(&components.len())
            && components
                .iter()
                .all(|part| matches!(part, Component::Normal(_)))
            && relative.file_name().is_some_and(|name| name == ".git"),
        "invalid repository marker locator"
    );
    read(root, &root.join(relative), 4096, 4097, remembered)
}

/// Look at one place below a source root that is known by its `identity`, and
/// hash the file there when `expected` names its content.
///
/// The root is held open and compared before the first byte is read, and again
/// after a place was not found. So `Missing` says that nothing lies at this
/// place of this very directory: a link on the way, another directory at the
/// root's path and a traversal that did not end are `Unreadable` or
/// `Unsupported`, never `Missing`. Without `expected` nothing is read, and
/// whatever lies there is `Unreadable`.
#[allow(clippy::too_many_arguments)]
pub fn verify_admitted_source(
    root: &Path,
    identity: &RootIdentity,
    relative: &Path,
    remembered: &RememberedFolders,
    expected: Option<airk_core::identity::Sha256Digest>,
    max_bytes: u64,
    deadline: std::time::Instant,
    cancelled: &dyn Fn() -> bool,
) -> airk_core::verification::SourceCheck {
    use airk_core::verification::{SourceCheck, SourceCheckState as State};
    let hold = || -> Result<Opened> {
        let held = open_directory(root, remembered)?;
        ensure!(
            RootIdentity::of_opened(&held.file, Path::new(&identity.path))?.same(identity),
            "another directory is at the path of the source root"
        );
        Ok(held)
    };
    let unproved = |bytes| SourceCheck::unchecked(State::Unreadable, bytes, "source_root_unproved");
    let Ok(held) = hold() else {
        return unproved(0);
    };
    let check = saved_source(
        root,
        relative,
        remembered,
        expected,
        max_bytes,
        deadline,
        cancelled,
        &|opened| {
            let below = opened
                ._directories
                .get(held._directories.len())
                .context("a source has no root handle")?;
            ensure!(
                self::identity(below)? == self::identity(&held.file)?,
                "another directory is at the path of the source root"
            );
            Ok(())
        },
    );
    if check.state == State::Missing && hold().is_err() {
        return unproved(check.bytes_read);
    }
    check
}

/// Hash a complete saved source without discovery, extraction or publication work.
/// The caller supplies current authorized roots/policy and retains its read permit
/// until this cooperative operation returns, even when a filesystem call blocks.
pub fn verify_saved_source(
    root: &Path,
    relative: &Path,
    remembered: &RememberedFolders,
    expected: airk_core::identity::Sha256Digest,
    max_bytes: u64,
    deadline: std::time::Instant,
    cancelled: &dyn Fn() -> bool,
) -> airk_core::verification::SourceCheck {
    saved_source(
        root,
        relative,
        remembered,
        Some(expected),
        max_bytes,
        deadline,
        cancelled,
        &|_| Ok(()),
    )
}

/// `admits` sees the open handles before any byte is read.
#[allow(clippy::too_many_arguments)]
fn saved_source(
    root: &Path,
    relative: &Path,
    remembered: &RememberedFolders,
    expected: Option<airk_core::identity::Sha256Digest>,
    max_bytes: u64,
    deadline: std::time::Instant,
    cancelled: &dyn Fn() -> bool,
    admits: &dyn Fn(&Opened) -> Result<()>,
) -> airk_core::verification::SourceCheck {
    use airk_core::verification::{STREAM_BYTES, SourceCheck, SourceCheckState as State};
    use sha2::{Digest, Sha256};
    let Some(logical) = relative.to_str() else {
        return SourceCheck::unchecked(State::Unsupported, 0, "non_utf8_locator");
    };
    if !root.is_absolute()
        || logical.is_empty()
        || logical.contains(['\\', ':', '\0'])
        || logical
            .split('/')
            .any(|part| matches!(part, "" | "." | ".."))
        || !relative
            .components()
            .all(|part| matches!(part, Component::Normal(_)))
    {
        return SourceCheck::unchecked(State::OutOfScope, 0, "invalid_source_locator");
    }
    let stopped = || cancelled() || std::time::Instant::now() >= deadline;
    if stopped() {
        return SourceCheck::unchecked(State::BudgetExhausted, 0, "deadline_or_cancellation");
    }
    let mut bytes_read = 0;
    // Only the protected traversal says that nothing is there.
    let opened = std::cell::Cell::new(false);
    let attempt = (|| -> Result<SourceCheck> {
        // A dangling link has no canonical path, and still stands at its place.
        require_nonarchive(&root.join(relative)).or_else(|error| {
            if not_found(&error) {
                return Ok(());
            }
            Err(error)
        })?;
        let mut held = open(root, relative, remembered)?;
        opened.set(true);
        admits(&held)?;
        let Some(expected) = expected else {
            return Ok(SourceCheck::unchecked(
                State::Unreadable,
                0,
                "source_not_read",
            ));
        };
        require_nonarchive(&root.join(relative))?;
        let before = held.file.metadata()?;
        ensure!(before.is_file(), "source is not a regular file");
        let original_identity = identity(&held.file)?;
        // Reserve one possible byte for an EOF probe. It consumes no raw-byte
        // budget at EOF, but a growing/pseudo file must never exceed the limit
        // or be certified merely because metadata reported the old length.
        if before.len() >= max_bytes {
            return Ok(SourceCheck::unchecked(
                State::BudgetExhausted,
                0,
                "aggregate_byte_budget_including_eof_probe",
            ));
        }
        let mut hasher = Sha256::new();
        let mut buffer = [0_u8; STREAM_BYTES];
        while bytes_read < before.len() {
            if stopped() {
                return Ok(SourceCheck::unchecked(
                    State::BudgetExhausted,
                    bytes_read,
                    "deadline_or_cancellation",
                ));
            }
            let count = usize::try_from((before.len() - bytes_read).min(STREAM_BYTES as u64))?;
            let n = match held.file.read(&mut buffer[..count]) {
                Ok(n) => n,
                Err(error) if error.kind() == std::io::ErrorKind::Interrupted => continue,
                Err(error) if is_in_use_io_error(&error) => {
                    return Ok(SourceCheck::unchecked(
                        State::FileInUse,
                        bytes_read,
                        "file_in_use",
                    ));
                }
                Err(error) => return Err(error.into()),
            };
            if n == 0 {
                return Ok(SourceCheck::unchecked(
                    State::ChangedDuringCheck,
                    bytes_read,
                    "source_length_changed",
                ));
            }
            bytes_read += n as u64;
            hasher.update(&buffer[..n]);
        }
        loop {
            if stopped() {
                return Ok(SourceCheck::unchecked(
                    State::BudgetExhausted,
                    bytes_read,
                    "deadline_or_cancellation",
                ));
            }
            match held.file.read(&mut buffer[..1]) {
                Ok(0) => break,
                Ok(n) => {
                    return Ok(SourceCheck::unchecked(
                        State::ChangedDuringCheck,
                        bytes_read + n as u64,
                        "source_length_changed",
                    ));
                }
                Err(error) if error.kind() == std::io::ErrorKind::Interrupted => continue,
                Err(error) if is_in_use_io_error(&error) => {
                    return Ok(SourceCheck::unchecked(
                        State::FileInUse,
                        bytes_read,
                        "file_in_use",
                    ));
                }
                Err(error) => return Err(error.into()),
            }
        }
        if stopped() {
            return Ok(SourceCheck::unchecked(
                State::BudgetExhausted,
                bytes_read,
                "deadline_or_cancellation",
            ));
        }
        let after = held.file.metadata()?;
        if before.len() != after.len()
            || before.modified()? != after.modified()?
            || !unchanged(&before, &after)
            || original_identity != identity(&held.file)?
        {
            return Ok(SourceCheck::unchecked(
                State::ChangedDuringCheck,
                bytes_read,
                "source_metadata_changed",
            ));
        }
        let current = match open(root, relative, remembered) {
            Ok(current) => current,
            Err(error) if is_source_file_in_use(&error) => {
                return Ok(SourceCheck::unchecked(
                    State::FileInUse,
                    bytes_read,
                    "file_in_use",
                ));
            }
            Err(_) => {
                return Ok(SourceCheck::unchecked(
                    State::ChangedDuringCheck,
                    bytes_read,
                    "source_binding_changed",
                ));
            }
        };
        if original_identity != identity(&current.file)?
            || held._directories.len() != current._directories.len()
            || held
                ._directories
                .iter()
                .zip(&current._directories)
                .any(|(before, after)| {
                    identity(before)
                        .ok()
                        .zip(identity(after).ok())
                        .is_none_or(|(before, after)| before != after)
                })
        {
            return Ok(SourceCheck::unchecked(
                State::ChangedDuringCheck,
                bytes_read,
                "source_binding_changed",
            ));
        }
        // Reopened handles still pin the binding. A second observation catches
        // detectable writes during pathname validation on platforms permitting them.
        let final_metadata = current.file.metadata()?;
        if after.len() != final_metadata.len()
            || after.modified()? != final_metadata.modified()?
            || !unchanged(&after, &final_metadata)
        {
            return Ok(SourceCheck::unchecked(
                State::ChangedDuringCheck,
                bytes_read,
                "source_metadata_changed",
            ));
        }
        if stopped() {
            return Ok(SourceCheck::unchecked(
                State::BudgetExhausted,
                bytes_read,
                "deadline_or_cancellation",
            ));
        }
        let observed = airk_core::identity::Sha256Digest::from_bytes(hasher.finalize().into());
        Ok(SourceCheck {
            state: if observed == expected {
                State::Matched
            } else {
                State::Mismatch
            },
            observed_hash: Some(observed),
            bytes_read,
            reason: None,
        })
    })();
    attempt.unwrap_or_else(|error| {
        if error.is::<PrivateArchive>() {
            return SourceCheck::unchecked(
                State::OutOfScope,
                bytes_read,
                "private_archive_excluded",
            );
        }
        if error.is::<crate::remembered_folders::ExcludedFolderMet>() {
            return SourceCheck::unchecked(State::OutOfScope, bytes_read, "excluded_source");
        }
        if is_source_file_in_use(&error) {
            return SourceCheck::unchecked(State::FileInUse, bytes_read, "file_in_use");
        }
        let state = error
            .chain()
            .find_map(|cause| cause.downcast_ref::<std::io::Error>())
            .map_or(State::Unsupported, |cause| {
                if cause.kind() != std::io::ErrorKind::NotFound {
                    State::Unreadable
                } else if opened.get() {
                    State::ChangedDuringCheck
                } else {
                    State::Missing
                }
            });
        SourceCheck::unchecked(state, bytes_read, "protected_source_capture_failed")
    })
}

/// Read one live source file under a registered root, read-only and no-follow, for live
/// confirmation of a location (`agent_assist/CONTRACT.md` decision A10). The locator rules are
/// `verify_saved_source`'s; a file longer than `limit` is refused, never cut.
pub fn read_live_source(
    root: &Path,
    relative: &Path,
    limit: usize,
    remembered: &RememberedFolders,
) -> Result<Vec<u8>> {
    let logical = relative.to_str().context("non-UTF-8 source locator")?;
    ensure!(
        root.is_absolute()
            && !logical.is_empty()
            && !logical.contains(['\\', ':', '\0'])
            && !logical
                .split('/')
                .any(|part| matches!(part, "" | "." | ".."))
            && relative
                .components()
                .all(|part| matches!(part, Component::Normal(_))),
        "invalid source locator"
    );
    let path = root.join(relative);
    require_nonarchive(&path)?;
    let bytes = read(root, &path, limit, limit.saturating_add(1), remembered)?;
    ensure!(bytes.len() <= limit, "live source exceeds byte limit");
    Ok(bytes)
}

/// Capture an explicit administrative input using one authorized canonical path.
/// Authorization runs before resolution and again on the exact resolved path
/// passed to protected traversal; no subsequent resolution may redirect capture.
pub fn capture_input(
    path: &Path,
    limit: usize,
    require_single_link: bool,
    remembered: &RememberedFolders,
    authorize: &dyn Fn(&Path) -> Result<()>,
) -> Result<(std::path::PathBuf, Vec<u8>)> {
    ensure!(path.is_absolute(), "administrative input must be absolute");
    authorize(path)?;
    require_nonarchive(path)?;
    let canonical = path.canonicalize()?;
    authorize(&canonical)?;
    let bytes = read_protected_path(&canonical, limit, require_single_link, remembered)?;
    Ok((canonical, bytes))
}

/// Read an already selected absolute path without resolving any redirects.
/// Callers authorize this exact spelling; every component is opened no-follow.
pub fn read_protected_path(
    path: &Path,
    limit: usize,
    require_single_link: bool,
    remembered: &RememberedFolders,
) -> Result<Vec<u8>> {
    ensure!(path.is_absolute(), "protected input must be absolute");
    require_nonarchive(path)?;
    let parent = path.parent().context("input has no parent")?;
    let bytes = read_with_alias_policy(
        parent,
        path,
        limit,
        limit.saturating_add(1),
        require_single_link,
        remembered,
    )?;
    ensure!(
        bytes.len() <= limit,
        "administrative input exceeds byte limit"
    );
    Ok(bytes)
}

/// Observe absence through the same no-follow pinned traversal as source
/// capture. Permission/type/redirect errors are uncertainty, never absence.
/// Does not enumerate directories or read bytes from an existing file.
pub(crate) fn missing_protected_path(path: &Path, remembered: &RememberedFolders) -> Result<bool> {
    ensure!(
        path.is_absolute(),
        "protected missing locator must be absolute"
    );
    let root = path
        .ancestors()
        .last()
        .context("protected missing locator has no root")?;
    let relative = path.strip_prefix(root)?;
    match open(root, relative, remembered) {
        Ok(_) => Ok(false),
        Err(error) if not_found(&error) => Ok(true),
        Err(error) => Err(error),
    }
}

fn not_found(error: &anyhow::Error) -> bool {
    error
        .downcast_ref::<std::io::Error>()
        .is_some_and(|error| error.kind() == std::io::ErrorKind::NotFound)
}

pub(crate) fn read(
    root: &Path,
    path: &Path,
    limit: usize,
    remaining: usize,
    remembered: &RememberedFolders,
) -> Result<Vec<u8>> {
    read_with_alias_policy(root, path, limit, remaining, false, remembered)
}

/// Maximum prefix bytes read for adapter selection and the first incremental
/// text-validation step during workspace scans.
pub(crate) const SCAN_PREFIX_BYTES: usize = 4_096;
/// Step size for incremental UTF-8/NUL validation after the initial prefix.
pub(crate) const SCAN_STEP_BYTES: usize = 65_536;

/// Outcome of a bounded, protected scan read (`read_scan_source`).
pub(crate) enum ScanReadOutcome<S> {
    /// Complete source bytes read within all budgets and verified unchanged.
    Complete {
        bytes: Vec<u8>,
        selection: S,
        bytes_read: usize,
    },
    /// Open-handle size exceeds the configured `file_bytes` limit; no bytes read.
    Oversized,
    /// Non-Office file exceeds the 32 MiB text extraction limit; stopped after
    /// reading at most `SCAN_PREFIX_BYTES` for adapter selection. No partial
    /// bytes or hash are exposed.
    OverTextLimit { selection: S, bytes_read: usize },
    /// Non-Office file up to 32 MiB hit a NUL byte, invalid UTF-8, or an
    /// incomplete UTF-8 sequence at EOF. No partial bytes or hash are exposed.
    NotText { selection: S, bytes_read: usize },
}

/// Incrementally validate UTF-8 and absence of NUL bytes over `bytes[*checked..]`.
/// Returns `false` if a NUL byte or invalid UTF-8 is found; returns `true`
/// otherwise, advancing `*checked` up to any incomplete trailing multi-byte
/// UTF-8 sequence (1..=3 bytes) carried over to the next read step.
fn check_utf8_step(bytes: &[u8], checked: &mut usize) -> bool {
    match std::str::from_utf8(&bytes[*checked..]) {
        Ok(valid) => {
            if valid.as_bytes().contains(&0) {
                return false;
            }
            *checked = bytes.len();
            true
        }
        Err(error) => {
            let valid_end = *checked + error.valid_up_to();
            if bytes[*checked..valid_end].contains(&0) {
                return false;
            }
            if error.error_len().is_some() {
                return false;
            }
            *checked = valid_end;
            true
        }
    }
}

/// Verify that an opened source file did not change or get replaced during a
/// complete or early-stopped read, returning the settled `FileValues` when
/// `values` and `started_ns` were supplied.
fn finish_identity_check(
    held: &Opened,
    path: &Path,
    before: &std::fs::Metadata,
    first: Option<crate::file_checks::Observation>,
    reopen: impl Fn() -> Result<Opened>,
    mut values: Option<&mut (dyn crate::file_checks::ValueSource + '_)>,
    started_ns: Option<i64>,
) -> Result<Option<Option<crate::file_checks::FileValues>>> {
    let after = held.file.metadata()?;
    let second = values
        .as_deref_mut()
        .map(|values| values.file(&held.file, path));
    if let (
        Some(crate::file_checks::Observation::Reliable(first)),
        Some(crate::file_checks::Observation::Reliable(second)),
    ) = (first, second)
    {
        ensure!(
            first == second,
            "source changed during scan; retry indexing"
        );
    }
    ensure!(
        before.len() == after.len()
            && before.modified()? == after.modified()?
            && unchanged(before, &after),
        "source changed during scan; retry indexing"
    );
    let current = reopen()?;
    let full = match (
        second,
        values.map(|values| values.file(&current.file, path)),
    ) {
        (
            Some(crate::file_checks::Observation::Reliable(read)),
            Some(crate::file_checks::Observation::Reliable(now)),
        ) => Some(read.identity == now.identity),
        _ => None,
    };
    let same = match full {
        Some(same) => same,
        None => identity(&held.file)? == identity(&current.file)?,
    };
    ensure!(same, "source replaced during scan; retry indexing");
    Ok(match (first.zip(second), started_ns) {
        (Some((before_obs, after_obs)), Some(started_ns)) => Some(crate::file_checks::settle(
            before_obs, after_obs, started_ns,
        )),
        _ => None,
    })
}

/// Protected, budget-aware scan reader. Uses one no-follow handle, reads at
/// most `SCAN_PREFIX_BYTES` first for adapter selection, reads full bytes for
/// Office adapters (`is_office == true`), stops after the prefix for non-Office
/// files over 32 MiB, and incrementally validates UTF-8/NUL in bounded steps
/// for non-Office files up to 32 MiB. Always completes full before/after
/// metadata, value, and reopen identity checks before returning.
#[allow(clippy::too_many_arguments)]
pub(crate) fn read_scan_source<S>(
    root: &Path,
    path: &Path,
    remembered: &RememberedFolders,
    file_limit: usize,
    remaining: usize,
    mut values: Option<&mut (dyn crate::file_checks::ValueSource + '_)>,
    started_ns: Option<i64>,
    select: impl FnOnce(&[u8]) -> Result<(S, bool)>,
) -> Result<(
    ScanReadOutcome<S>,
    Option<Option<crate::file_checks::FileValues>>,
)> {
    let relative = source_relative(root, path)?;
    let mut held = open(root, relative, remembered)?;
    require_nonarchive(path)?;
    let before = held.file.metadata()?;
    ensure!(before.is_file(), "source is not a regular file");
    let first = values
        .as_deref_mut()
        .map(|values| values.file(&held.file, path));
    let before_len = before.len();
    if before_len > file_limit as u64 {
        return Ok((ScanReadOutcome::Oversized, None));
    }
    let before_len_usize =
        usize::try_from(before_len).context("source size exceeds addressable limit")?;
    let target_prefix = before_len_usize.min(SCAN_PREFIX_BYTES);
    ensure!(
        target_prefix <= remaining,
        "workspace raw source read budget exhausted; previous generation retained"
    );

    let mut bytes = Vec::with_capacity(target_prefix);
    let mut step_buf = [0u8; SCAN_PREFIX_BYTES];
    while bytes.len() < target_prefix {
        let want = target_prefix - bytes.len();
        let n = match held.file.read(&mut step_buf[..want]) {
            Ok(n) => n,
            Err(error) if error.kind() == std::io::ErrorKind::Interrupted => continue,
            Err(error) if is_in_use_io_error(&error) => {
                return Err(anyhow::Error::new(SourceFileInUse));
            }
            Err(error) => return Err(error.into()),
        };
        ensure!(n > 0, "source changed during scan; retry indexing");
        bytes.extend_from_slice(&step_buf[..n]);
    }

    let (selection, is_office) = select(&bytes)?;

    if is_office {
        ensure!(
            before_len_usize <= remaining,
            "workspace raw source read budget exhausted; previous generation retained"
        );
        let mut buf = vec![0u8; SCAN_STEP_BYTES];
        while bytes.len() < before_len_usize {
            let want = (before_len_usize - bytes.len()).min(SCAN_STEP_BYTES);
            let n = match held.file.read(&mut buf[..want]) {
                Ok(n) => n,
                Err(error) if error.kind() == std::io::ErrorKind::Interrupted => continue,
                Err(error) if is_in_use_io_error(&error) => {
                    return Err(anyhow::Error::new(SourceFileInUse));
                }
                Err(error) => return Err(error.into()),
            };
            ensure!(n > 0, "source changed during scan; retry indexing");
            bytes.extend_from_slice(&buf[..n]);
        }
        let bytes_read = bytes.len();
        let settled = finish_identity_check(
            &held,
            path,
            &before,
            first,
            || open(root, relative, remembered),
            values,
            started_ns,
        )?;
        return Ok((
            ScanReadOutcome::Complete {
                bytes,
                selection,
                bytes_read,
            },
            settled,
        ));
    }

    if before_len_usize > crate::documents::MAX_EXTRACTED {
        let bytes_read = bytes.len();
        let settled = finish_identity_check(
            &held,
            path,
            &before,
            first,
            || open(root, relative, remembered),
            values,
            started_ns,
        )?;
        return Ok((
            ScanReadOutcome::OverTextLimit {
                selection,
                bytes_read,
            },
            settled,
        ));
    }

    let mut checked = 0usize;
    let mut is_text = check_utf8_step(&bytes, &mut checked);
    if is_text && bytes.len() < before_len_usize {
        let mut buf = vec![0u8; SCAN_STEP_BYTES];
        while is_text && bytes.len() < before_len_usize {
            let budget_left = remaining.saturating_sub(bytes.len());
            ensure!(
                budget_left > 0,
                "workspace raw source read budget exhausted; previous generation retained"
            );
            let want = (before_len_usize - bytes.len())
                .min(SCAN_STEP_BYTES)
                .min(budget_left);
            let n = match held.file.read(&mut buf[..want]) {
                Ok(n) => n,
                Err(error) if error.kind() == std::io::ErrorKind::Interrupted => continue,
                Err(error) if is_in_use_io_error(&error) => {
                    return Err(anyhow::Error::new(SourceFileInUse));
                }
                Err(error) => return Err(error.into()),
            };
            ensure!(n > 0, "source changed during scan; retry indexing");
            bytes.extend_from_slice(&buf[..n]);
            is_text = check_utf8_step(&bytes, &mut checked);
        }
    }
    // Incomplete trailing UTF-8 sequence at true EOF is not valid text (R8).
    if is_text && bytes.len() == before_len_usize && checked < bytes.len() {
        is_text = false;
    }

    let bytes_read = bytes.len();
    let settled = finish_identity_check(
        &held,
        path,
        &before,
        first,
        || open(root, relative, remembered),
        values,
        started_ns,
    )?;
    if is_text {
        Ok((
            ScanReadOutcome::Complete {
                bytes,
                selection,
                bytes_read,
            },
            settled,
        ))
    } else {
        Ok((
            ScanReadOutcome::NotText {
                selection,
                bytes_read,
            },
            settled,
        ))
    }
}

/// Whether a source starts as text, judged from at most `limit` bytes of it.
/// The file is opened through the same protected traversal as a read. A longer
/// file can still turn out not to be text, which only a complete read shows.
pub(crate) fn starts_as_text(
    root: &Path,
    path: &Path,
    limit: usize,
    remembered: &RememberedFolders,
) -> Result<bool> {
    ensure!(
        !airk_core::source_policy::retained_agent_edit_path(&path.to_string_lossy()),
        PrivateArchive
    );
    let held = open(root, source_relative(root, path)?, remembered)?;
    let length = held.file.metadata()?.len();
    let mut bytes = Vec::with_capacity(limit.min(usize::try_from(length).unwrap_or(limit)));
    (&held.file).take(limit as u64).read_to_end(&mut bytes)?;
    Ok(if length > bytes.len() as u64 {
        crate::documents::starts_as_text(&bytes)
    } else {
        crate::documents::source_text(&bytes).is_ok()
    })
}

/// The values of a source now, without its content: the file is opened
/// through the same protected traversal as a read, and the values and the
/// verdict on its file system come from that handle. A file that cannot be
/// opened so has no reliable values; the protected read then decides.
pub(crate) fn probe(
    root: &Path,
    path: &Path,
    remembered: &RememberedFolders,
    values: &mut dyn crate::file_checks::ValueSource,
) -> crate::file_checks::Observation {
    let _stage = airk_core::stage_timing::scope("scan.probe");
    crate::read_counts::probe();
    match source_relative(root, path).and_then(|relative| open(root, relative, remembered)) {
        Ok(held) => values.file(&held.file, path),
        Err(_) => crate::file_checks::Observation::Unreliable,
    }
}

/// Whether an entry that the walk named still stands there, below folders that
/// may be read. What is recorded by its name alone was never opened, so its name
/// could else come out of an excluded folder that took another one's place.
pub(crate) fn stands(path: &Path, remembered: &RememberedFolders) -> Result<bool> {
    if remembered.parts_below(path) == 0 {
        return Ok(true);
    }
    let (Some(parent), Some(name)) = (path.parent(), path.file_name()) else {
        return Ok(true);
    };
    let held = match open_directory(parent, remembered) {
        Ok(held) => held,
        Err(error) if not_found(&error) => return Ok(false),
        Err(error) => return Err(error),
    };
    match entry_of(&held, path, name) {
        Ok(()) => Ok(true),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(false),
        Err(error) => Err(error.into()),
    }
}

/// Whether published files of `directory` may stay in the index: it is there, and
/// neither it nor a folder above it is one that an exclusion remembers. Whatever
/// cannot be told counts as no. The next scan finds the files again.
pub fn may_stay(directory: &Path, remembered: &RememberedFolders) -> bool {
    open_directory(directory, remembered).is_ok()
}

/// The held directories cannot be renamed on Windows, so the path is still theirs.
#[cfg(windows)]
fn entry_of(_held: &Opened, path: &Path, _name: &std::ffi::OsStr) -> std::io::Result<()> {
    std::fs::symlink_metadata(path).map(drop)
}

#[cfg(unix)]
fn entry_of(held: &Opened, _path: &Path, name: &std::ffi::OsStr) -> std::io::Result<()> {
    use std::os::{fd::AsRawFd, unix::ffi::OsStrExt};
    let name = std::ffi::CString::new(name.as_bytes())?;
    let mut found = std::mem::MaybeUninit::<libc::stat>::uninit();
    // SAFETY: the held directory and the name outlive the call, and the output
    // has the size that the call writes. It is never read.
    let status = unsafe {
        libc::fstatat(
            held.file.as_raw_fd(),
            name.as_ptr(),
            found.as_mut_ptr(),
            libc::AT_SYMLINK_NOFOLLOW,
        )
    };
    if status == 0 {
        Ok(())
    } else {
        Err(std::io::Error::last_os_error())
    }
}

fn source_relative<'a>(root: &Path, path: &'a Path) -> Result<&'a Path> {
    let relative = path
        .strip_prefix(root)
        .context("source escaped workspace")?;
    ensure!(
        relative
            .components()
            .all(|part| matches!(part, Component::Normal(_))),
        "invalid source path"
    );
    Ok(relative)
}

fn read_with_alias_policy(
    root: &Path,
    path: &Path,
    limit: usize,
    remaining: usize,
    require_single_link: bool,
    remembered: &RememberedFolders,
) -> Result<Vec<u8>> {
    let relative = source_relative(root, path)?;
    read_opened(
        open(root, relative, remembered)?,
        path,
        limit,
        remaining,
        require_single_link,
        || open(root, relative, remembered),
    )
}

/// Read a held source and verify before/after metadata and reopen identity via
/// `finish_identity_check`.
fn read_opened(
    mut held: Opened,
    path: &Path,
    limit: usize,
    remaining: usize,
    require_single_link: bool,
    reopen: impl Fn() -> Result<Opened>,
) -> Result<Vec<u8>> {
    require_nonarchive(path)?;
    let before = held.file.metadata()?;
    ensure!(before.is_file(), "source is not a regular file");
    if require_single_link {
        require_unaliased(&held.file)?;
    }
    let mut bytes = Vec::new();
    if let Err(error) = held
        .file
        .by_ref()
        .take(limit.saturating_add(1).min(remaining) as u64)
        .read_to_end(&mut bytes)
    {
        if is_in_use_io_error(&error) {
            return Err(anyhow::Error::new(SourceFileInUse));
        }
        return Err(error.into());
    }
    finish_identity_check(&held, path, &before, None, reopen, None, None)?;
    ensure!(
        bytes.len() as u64 == before.len() || bytes.len() > limit,
        "workspace raw source read budget exhausted; previous generation retained"
    );
    Ok(bytes)
}

/// Only the fixed control owner supplies this already-validated directory FD.
/// Ordinary source/admin callers retain their root-to-leaf no-follow traversal.
#[cfg(target_os = "macos")]
pub(crate) fn read_control_at(
    directory: &File,
    relative: &Path,
    original: &Path,
    limit: usize,
    remaining: usize,
) -> Result<Vec<u8>> {
    read_opened(
        open_control_at(directory, relative)?,
        original,
        limit,
        remaining,
        false,
        || open_control_at(directory, relative),
    )
}
#[cfg(target_os = "macos")]
fn open_control_at(directory: &File, relative: &Path) -> Result<Opened> {
    use std::{
        ffi::CString,
        os::{
            fd::{AsRawFd, FromRawFd},
            unix::ffi::OsStrExt,
        },
    };
    let components: Vec<_> = relative.components().collect();
    ensure!(
        !components.is_empty() && components.len() <= 256 && relative.as_os_str().len() <= 4096,
        "invalid control suffix"
    );
    let mut directories = vec![directory.try_clone()?];
    for (index, component) in components.iter().enumerate() {
        let Component::Normal(name) = component else {
            anyhow::bail!("invalid control suffix");
        };
        let name = CString::new(name.as_bytes())?;
        let is_directory = index + 1 != components.len();
        let flags = libc::O_RDONLY
            | libc::O_NOFOLLOW
            | libc::O_CLOEXEC
            | libc::O_NONBLOCK
            | if is_directory { libc::O_DIRECTORY } else { 0 };
        // SAFETY: parent and component remain live; fresh successful FD has one owner.
        let fd = unsafe {
            libc::openat(
                directories.last().unwrap().as_raw_fd(),
                name.as_ptr(),
                flags,
            )
        };
        if fd < 0 {
            return Err(std::io::Error::last_os_error())
                .context("open control suffix without links");
        }
        let file = unsafe { File::from_raw_fd(fd) };
        if is_directory {
            crate::native_name_boundary::qualify_directory_handle(&file)?;
            directories.push(file);
        } else {
            return Ok(Opened {
                file,
                _directories: directories,
            });
        }
    }
    anyhow::bail!("empty control suffix")
}

#[cfg(unix)]
fn require_unaliased(file: &File) -> Result<()> {
    use std::os::unix::fs::MetadataExt;
    ensure!(file.metadata()?.nlink() == 1, "aliased runtime file");
    Ok(())
}

#[cfg(windows)]
fn require_unaliased(file: &File) -> Result<()> {
    use std::os::windows::io::AsRawHandle;
    use windows_sys::Win32::Storage::FileSystem::{
        BY_HANDLE_FILE_INFORMATION, GetFileInformationByHandle,
    };
    // SAFETY: this native output structure admits zero initialization.
    let mut information: BY_HANDLE_FILE_INFORMATION = unsafe { std::mem::zeroed() };
    // SAFETY: the owned file handle and initialized output outlive the call.
    ensure!(
        unsafe { GetFileInformationByHandle(file.as_raw_handle().cast(), &mut information) } != 0,
        "cannot inspect runtime file aliases"
    );
    ensure!(information.nNumberOfLinks == 1, "aliased runtime file");
    Ok(())
}

struct Opened {
    file: File,
    // Windows directory handles deny deletion/rename while the source is read.
    // Unix openat traversal pins directory identities directly through handles.
    _directories: Vec<File>,
}

fn open(root: &Path, relative: &Path, remembered: &RememberedFolders) -> Result<Opened> {
    #[cfg(test)]
    crate::remembered_folders::hook::at(
        crate::remembered_folders::hook::Step::Open,
        &root.join(relative),
    );
    traverse(root, relative, false, remembered)
}

/// The root itself, held like the directories above it.
fn open_directory(root: &Path, remembered: &RememberedFolders) -> Result<Opened> {
    traverse(root, Path::new(""), true, remembered)
}

#[cfg(unix)]
fn traverse(
    root: &Path,
    relative: &Path,
    to_directory: bool,
    remembered: &RememberedFolders,
) -> Result<Opened> {
    use std::{
        ffi::CString,
        os::{
            fd::{AsRawFd, FromRawFd},
            unix::{ffi::OsStrExt, fs::OpenOptionsExt},
        },
    };
    ensure!(root.is_absolute(), "source root must be absolute");
    let mut directories = vec![
        std::fs::OpenOptions::new()
            .read(true)
            .custom_flags(libc::O_DIRECTORY | libc::O_NOFOLLOW | libc::O_CLOEXEC)
            .open("/")?,
    ];
    let joined = root.join(relative);
    let components: Vec<_> = joined
        .components()
        .filter(|part| !matches!(part, Component::RootDir))
        .collect();
    let checked = components
        .len()
        .saturating_sub(remembered.parts_below(&joined));
    for (index, part) in components.iter().enumerate() {
        let Component::Normal(name) = part else {
            anyhow::bail!("invalid source traversal");
        };
        let name = CString::new(name.as_bytes())?;
        let last = index + 1 == components.len();
        let directory = !last || to_directory;
        if !directory && fault_injected_in_use(&joined) && confirm_regular_leaf_in_use(&joined) {
            return Err(anyhow::Error::new(SourceFileInUse));
        }
        let flags = libc::O_RDONLY
            | libc::O_NOFOLLOW
            | libc::O_CLOEXEC
            | libc::O_NONBLOCK
            | if directory { libc::O_DIRECTORY } else { 0 };
        // SAFETY: parent and name remain valid; successful openat returns an owned descriptor.
        let fd = unsafe {
            libc::openat(
                directories.last().unwrap().as_raw_fd(),
                name.as_ptr(),
                flags,
            )
        };
        if fd < 0 {
            let err = std::io::Error::last_os_error();
            if !directory && is_in_use_io_error(&err) && confirm_regular_leaf_in_use(&joined) {
                return Err(anyhow::Error::new(SourceFileInUse));
            }
            return Err(err).context("open source without following links");
        }
        let file = unsafe { File::from_raw_fd(fd) };
        if index >= checked {
            remembered.refuse(&file)?;
        }
        if !last {
            directories.push(file);
        } else {
            return Ok(Opened {
                file,
                _directories: directories,
            });
        }
    }
    anyhow::bail!("source file path is empty")
}

#[cfg(windows)]
fn traverse(
    root: &Path,
    relative: &Path,
    to_directory: bool,
    remembered: &RememberedFolders,
) -> Result<Opened> {
    use std::os::windows::fs::{MetadataExt, OpenOptionsExt};
    use windows_sys::Win32::Storage::FileSystem::{
        FILE_ATTRIBUTE_REPARSE_POINT, FILE_FLAG_BACKUP_SEMANTICS, FILE_FLAG_OPEN_REPARSE_POINT,
        FILE_SHARE_READ, FILE_SHARE_WRITE,
    };
    ensure!(root.is_absolute(), "source root must be absolute");
    let joined = root.join(relative);
    let parts: Vec<_> = joined.components().collect();
    let mut current = std::path::PathBuf::new();
    let mut directories = Vec::new();
    let checked = parts.len().saturating_sub(remembered.parts_below(&joined));
    for (index, part) in parts.iter().enumerate() {
        ensure!(
            !matches!(part, Component::ParentDir | Component::CurDir),
            "invalid source traversal"
        );
        current.push(part.as_os_str());
        if matches!(part, Component::Prefix(_)) {
            continue;
        }
        let last = index + 1 == parts.len();
        let directory = !last || to_directory;
        if !directory && fault_injected_in_use(&current) && confirm_regular_leaf_in_use(&current) {
            return Err(anyhow::Error::new(SourceFileInUse));
        }
        let file = match std::fs::OpenOptions::new()
            .read(true)
            .share_mode(FILE_SHARE_READ | if directory { FILE_SHARE_WRITE } else { 0 })
            .custom_flags(
                FILE_FLAG_OPEN_REPARSE_POINT
                    | if directory {
                        FILE_FLAG_BACKUP_SEMANTICS
                    } else {
                        0
                    },
            )
            .open(&current)
        {
            Ok(file) => file,
            Err(err) => {
                if !directory && is_in_use_io_error(&err) && confirm_regular_leaf_in_use(&current) {
                    return Err(anyhow::Error::new(SourceFileInUse));
                }
                return Err(err).context("open source through pinned directories");
            }
        };
        let metadata = file.metadata()?;
        ensure!(
            metadata.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT == 0,
            "source traversal encountered a reparse point"
        );
        ensure!(
            if directory {
                metadata.is_dir()
            } else {
                metadata.is_file()
            },
            "source traversal changed type"
        );
        if index >= checked {
            remembered.refuse(&file)?;
        }
        if !last {
            directories.push(file);
        } else {
            return Ok(Opened {
                file,
                _directories: directories,
            });
        }
    }
    anyhow::bail!("source file path is empty")
}

#[cfg(unix)]
fn identity(file: &File) -> Result<(u64, u64)> {
    use std::os::unix::fs::MetadataExt;
    let metadata = file.metadata()?;
    Ok((metadata.dev(), metadata.ino()))
}

#[cfg(windows)]
fn identity(file: &File) -> Result<(u64, u64)> {
    use std::os::windows::io::AsRawHandle;
    use windows_sys::Win32::Storage::FileSystem::{
        BY_HANDLE_FILE_INFORMATION, GetFileInformationByHandle,
    };
    let mut info: BY_HANDLE_FILE_INFORMATION = unsafe { std::mem::zeroed() };
    // SAFETY: valid owned handle and initialized writable information buffer.
    ensure!(
        unsafe { GetFileInformationByHandle(file.as_raw_handle().cast(), &mut info) } != 0,
        "read source handle identity: {}",
        std::io::Error::last_os_error()
    );
    Ok((
        u64::from(info.dwVolumeSerialNumber),
        (u64::from(info.nFileIndexHigh) << 32) | u64::from(info.nFileIndexLow),
    ))
}

#[cfg(unix)]
fn unchanged(before: &std::fs::Metadata, after: &std::fs::Metadata) -> bool {
    use std::os::unix::fs::MetadataExt;
    before.ctime() == after.ctime() && before.ctime_nsec() == after.ctime_nsec()
}
#[cfg(windows)]
fn unchanged(_: &std::fs::Metadata, _: &std::fs::Metadata) -> bool {
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn administrative_capture_keeps_exact_identity_bounds_and_link_policy() -> Result<()> {
        use std::cell::RefCell;
        let owner = tempfile::tempdir()?;
        let root = owner.path().canonicalize()?;
        let path = root.join("input.json");
        std::fs::write(&path, b"original input")?;
        let admitted = RefCell::new(Vec::new());
        let (canonical, bytes) =
            capture_input(&path, 14, true, &RememberedFolders::none(), &|candidate| {
                admitted.borrow_mut().push(candidate.to_path_buf());
                Ok(())
            })?;
        assert_eq!(canonical, path);
        assert_eq!(bytes, b"original input");
        assert_eq!(admitted.into_inner(), vec![path.clone(), path.clone()]);
        assert!(capture_input(&path, 13, true, &RememberedFolders::none(), &|_| Ok(())).is_err());
        let alias = root.join("alias.json");
        std::fs::hard_link(&path, &alias)?;
        assert!(capture_input(&path, 14, true, &RememberedFolders::none(), &|_| Ok(())).is_err());
        assert_eq!(
            read_protected_path(&path, 14, false, &RememberedFolders::none())?,
            b"original input"
        );
        Ok(())
    }

    #[cfg(unix)]
    #[test]
    fn administrative_capture_refuses_redirects_installed_after_canonical_admission() -> Result<()>
    {
        use std::{cell::Cell, os::unix::fs::symlink};
        for replace_parent in [false, true] {
            let owner = tempfile::tempdir()?;
            let root = owner.path().canonicalize()?;
            let allowed = root.join("allowed");
            let denied = root.join("denied");
            std::fs::create_dir(&allowed)?;
            std::fs::create_dir(&denied)?;
            let input = allowed.join("input.json");
            std::fs::write(&input, b"allowed input")?;
            std::fs::write(denied.join("input.json"), b"denied content")?;
            let checks = Cell::new(0);
            let result = capture_input(
                &input,
                100,
                false,
                &RememberedFolders::none(),
                &|candidate| {
                    ensure!(!candidate.starts_with(&denied), "denied input");
                    checks.set(checks.get() + 1);
                    if checks.get() == 2 {
                        if replace_parent {
                            std::fs::rename(&allowed, root.join("retained-allowed"))?;
                            symlink(&denied, &allowed)?;
                        } else {
                            std::fs::remove_file(&input)?;
                            symlink(denied.join("input.json"), &input)?;
                        }
                    }
                    Ok(())
                },
            );
            assert!(result.is_err(), "redirected parent={replace_parent}");
            assert_eq!(checks.get(), 2);
            assert_eq!(std::fs::read(denied.join("input.json"))?, b"denied content");
        }
        Ok(())
    }

    #[cfg(unix)]
    #[test]
    fn administrative_capture_checks_resolved_target_before_reading() -> Result<()> {
        use std::{cell::Cell, os::unix::fs::symlink};
        let owner = tempfile::tempdir()?;
        let root = owner.path().canonicalize()?;
        let denied = root.join("denied.json");
        let allowed = root.join("allowed.json");
        std::fs::write(&denied, b"denied content")?;
        symlink(&denied, &allowed)?;
        let checks = Cell::new(0);
        assert!(
            capture_input(
                &allowed,
                100,
                false,
                &RememberedFolders::none(),
                &|candidate| {
                    checks.set(checks.get() + 1);
                    ensure!(candidate != denied.as_path(), "denied input");
                    Ok(())
                }
            )
            .is_err()
        );
        assert_eq!(checks.get(), 2);
        Ok(())
    }

    #[test]
    fn repository_marker_reads_are_fixed_name_shallow_and_bounded() -> Result<()> {
        let owner = tempfile::tempdir()?;
        let root = owner.path().canonicalize()?;
        std::fs::create_dir(root.join("child"))?;
        std::fs::write(root.join(".git"), "gitdir: outside\n")?;
        std::fs::write(root.join("child/.git"), vec![b'x'; 9000])?;
        assert_eq!(
            read_git_marker(&root, Path::new(".git"), &RememberedFolders::none())?,
            b"gitdir: outside\n"
        );
        assert_eq!(
            read_git_marker(&root, Path::new("child/.git"), &RememberedFolders::none())?.len(),
            4097
        );
        for invalid in ["secret.txt", "../.git", "child/deeper/.git"] {
            assert!(
                read_git_marker(&root, Path::new(invalid), &RememberedFolders::none()).is_err()
            );
        }
        assert!(read_git_marker(&root, &root.join(".git"), &RememberedFolders::none()).is_err());
        assert_eq!(std::fs::metadata(root.join("child/.git"))?.len(), 9000);
        Ok(())
    }

    #[test]
    fn verification_hashes_complete_raw_sources_and_keeps_failures_unchecked() -> Result<()> {
        use airk_core::{identity::Sha256Digest, verification::SourceCheckState as State};
        use sha2::{Digest, Sha256};
        use std::time::{Duration, Instant};
        let source = tempfile::tempdir()?;
        let root = source.path().canonicalize()?;
        // Raw binary across several streaming buffers; no parser or text normalization.
        let bytes: Vec<u8> = (0..196_619).map(|n| (n % 251) as u8).collect();
        let expected = Sha256Digest::from_bytes(Sha256::digest(&bytes).into());
        std::fs::write(root.join("raw.bin"), &bytes)?;
        let deadline = || Instant::now() + Duration::from_secs(30);
        let matched = verify_saved_source(
            &root,
            Path::new("raw.bin"),
            &RememberedFolders::none(),
            expected,
            bytes.len() as u64 + 1,
            deadline(),
            &|| false,
        );
        assert_eq!(matched.state, State::Matched);
        assert_eq!(matched.observed_hash, Some(expected));
        assert_eq!(matched.bytes_read, bytes.len() as u64);
        let mismatch = verify_saved_source(
            &root,
            Path::new("raw.bin"),
            &RememberedFolders::none(),
            Sha256Digest::from_bytes([0; 32]),
            bytes.len() as u64 + 1,
            deadline(),
            &|| false,
        );
        assert_eq!(mismatch.state, State::Mismatch);
        assert_eq!(mismatch.observed_hash, Some(expected));
        let bounded = verify_saved_source(
            &root,
            Path::new("raw.bin"),
            &RememberedFolders::none(),
            expected,
            bytes.len() as u64 - 1,
            deadline(),
            &|| false,
        );
        assert_eq!(bounded.state, State::BudgetExhausted);
        assert_eq!(bounded.bytes_read, 0);
        assert!(bounded.observed_hash.is_none());
        let exact = verify_saved_source(
            &root,
            Path::new("raw.bin"),
            &RememberedFolders::none(),
            expected,
            bytes.len() as u64,
            deadline(),
            &|| false,
        );
        assert_eq!(
            exact.state,
            State::BudgetExhausted,
            "full EOF evidence needs one byte of prospective headroom"
        );
        assert_eq!(exact.bytes_read, 0);
        std::fs::write(root.join("empty.bin"), b"")?;
        let empty_hash = Sha256Digest::from_bytes(Sha256::digest(b"").into());
        let empty = verify_saved_source(
            &root,
            Path::new("empty.bin"),
            &RememberedFolders::none(),
            empty_hash,
            1,
            deadline(),
            &|| false,
        );
        assert_eq!(empty.state, State::Matched);
        assert_eq!(empty.bytes_read, 0);
        let missing = verify_saved_source(
            &root,
            Path::new("missing.bin"),
            &RememberedFolders::none(),
            expected,
            10,
            deadline(),
            &|| false,
        );
        assert_eq!(missing.state, State::Missing);
        let expired = verify_saved_source(
            &root,
            Path::new("raw.bin"),
            &RememberedFolders::none(),
            expected,
            u64::MAX,
            Instant::now(),
            &|| false,
        );
        assert_eq!(expired.state, State::BudgetExhausted);
        assert_eq!(expired.bytes_read, 0);
        for path in [
            "../outside.bin",
            "/outside.bin",
            "a//b",
            "a/./b",
            "a/../b",
            "raw.bin:stream",
            "a\\b",
            "raw.bin/",
        ] {
            let result = verify_saved_source(
                &root,
                Path::new(path),
                &RememberedFolders::none(),
                expected,
                u64::MAX,
                deadline(),
                &|| false,
            );
            assert_eq!(result.state, State::OutOfScope, "{path}");
            assert_eq!(result.bytes_read, 0);
        }
        assert_eq!(std::fs::read(root.join("raw.bin"))?, bytes);
        Ok(())
    }

    #[test]
    fn verification_cancellation_stops_between_buffers_without_a_partial_hash() -> Result<()> {
        use airk_core::{
            identity::Sha256Digest,
            verification::{STREAM_BYTES, SourceCheckState as State},
        };
        use std::{
            cell::Cell,
            time::{Duration, Instant},
        };
        let source = tempfile::tempdir()?;
        let root = source.path().canonicalize()?;
        std::fs::write(root.join("large.bin"), vec![1; STREAM_BYTES * 3])?;
        let checks = Cell::new(0);
        let result = verify_saved_source(
            &root,
            Path::new("large.bin"),
            &RememberedFolders::none(),
            Sha256Digest::from_bytes([0; 32]),
            u64::MAX,
            Instant::now() + Duration::from_secs(30),
            &|| {
                checks.set(checks.get() + 1);
                checks.get() >= 3
            },
        );
        assert_eq!(result.state, State::BudgetExhausted);
        assert_eq!(result.bytes_read, STREAM_BYTES as u64);
        assert_eq!(result.observed_hash, None);
        Ok(())
    }

    /// A directory link: a junction on Windows, which needs no privilege.
    fn link_directory(link: &Path, target: &Path) -> Result<()> {
        #[cfg(unix)]
        std::os::unix::fs::symlink(target, link)?;
        #[cfg(windows)]
        {
            let status = std::process::Command::new("cmd")
                .args(["/C", "mklink", "/J"])
                .arg(link)
                .arg(target)
                .stdout(std::process::Stdio::null())
                .status()?;
            ensure!(status.success(), "no junction");
        }
        Ok(())
    }

    #[test]
    fn an_admitted_source_is_judged_only_in_the_very_directory_that_was_admitted() -> Result<()> {
        use airk_core::{identity::Sha256Digest, verification::SourceCheckState as State};
        use sha2::{Digest, Sha256};
        let holder = tempfile::tempdir()?;
        let holder = holder.path().canonicalize()?;
        let root = holder.join("root");
        std::fs::create_dir_all(root.join("sub"))?;
        std::fs::write(root.join("sub/kept.rs"), b"kept")?;
        let hash = Sha256Digest::from_bytes(Sha256::digest(b"kept").into());
        let identity = RootIdentity::of(&root)?;
        let look = |path: &str, expected| {
            let check = verify_admitted_source(
                &root,
                &identity,
                Path::new(path),
                &RememberedFolders::none(),
                expected,
                u64::MAX,
                std::time::Instant::now() + std::time::Duration::from_secs(30),
                &|| false,
            );
            (check.state, check.bytes_read)
        };
        assert_eq!(look("sub/kept.rs", Some(hash)), (State::Matched, 4));
        assert_eq!(look("sub/gone.rs", Some(hash)), (State::Missing, 0));
        assert_eq!(look("gone/kept.rs", None), (State::Missing, 0));
        // Without content to compare, no byte is read.
        assert_eq!(look("sub/kept.rs", None), (State::Unreadable, 0));
        assert_eq!(look("sub", None), (State::Unreadable, 0));
        // A link stands at its place, whether or not it leads anywhere.
        let elsewhere = holder.join("elsewhere");
        std::fs::create_dir(&elsewhere)?;
        link_directory(&root.join("link"), &elsewhere)?;
        for expected in [None, Some(hash)] {
            for path in ["link", "link/kept.rs"] {
                assert_ne!(look(path, expected).0, State::Missing, "{path}");
            }
        }
        std::fs::remove_dir(&elsewhere)?;
        for expected in [None, Some(hash)] {
            for path in ["link", "link/kept.rs"] {
                let (state, bytes) = look(path, expected);
                assert!(matches!(state, State::Unreadable | State::Unsupported));
                assert_eq!(bytes, 0, "{path}");
            }
        }
        // The same files in another directory at the same path prove nothing.
        std::fs::rename(&root, holder.join("first"))?;
        std::fs::create_dir_all(root.join("sub"))?;
        std::fs::write(root.join("sub/kept.rs"), b"kept")?;
        for path in ["sub/kept.rs", "sub/gone.rs"] {
            assert_eq!(look(path, Some(hash)), (State::Unreadable, 0), "{path}");
        }
        std::fs::remove_dir_all(&root)?;
        assert_eq!(look("sub/kept.rs", Some(hash)), (State::Unreadable, 0));
        Ok(())
    }

    #[cfg(unix)]
    #[test]
    fn verification_rejects_links_and_detects_writes_during_a_check() -> Result<()> {
        use airk_core::{
            identity::Sha256Digest,
            verification::{STREAM_BYTES, SourceCheckState as State},
        };
        use std::{
            cell::Cell,
            time::{Duration, Instant},
        };
        let source = tempfile::tempdir()?;
        let outside = tempfile::tempdir()?;
        let root = source.path().canonicalize()?;
        std::fs::write(outside.path().join("secret.bin"), b"outside")?;
        std::os::unix::fs::symlink(outside.path(), root.join("redirect"))?;
        let no_link = verify_saved_source(
            &root,
            Path::new("redirect/secret.bin"),
            &RememberedFolders::none(),
            Sha256Digest::from_bytes([0; 32]),
            u64::MAX,
            Instant::now() + Duration::from_secs(30),
            &|| false,
        );
        assert!(!matches!(no_link.state, State::Matched | State::Mismatch));
        assert_eq!(no_link.bytes_read, 0);
        std::fs::write(root.join("large.bin"), vec![1; STREAM_BYTES * 3])?;
        let checks = Cell::new(0);
        let raced = verify_saved_source(
            &root,
            Path::new("large.bin"),
            &RememberedFolders::none(),
            Sha256Digest::from_bytes([0; 32]),
            u64::MAX,
            Instant::now() + Duration::from_secs(30),
            &|| {
                checks.set(checks.get() + 1);
                if checks.get() == 3 {
                    std::fs::write(root.join("large.bin"), b"short").unwrap();
                }
                false
            },
        );
        assert_eq!(raced.state, State::ChangedDuringCheck);
        assert!(raced.observed_hash.is_none());
        Ok(())
    }

    #[test]
    fn regular_sources_are_bounded_and_ancestors_cannot_redirect_reads() -> Result<()> {
        let source = tempfile::tempdir()?;
        let outside = tempfile::tempdir()?;
        let root = source.path().canonicalize()?;
        std::fs::write(root.join("safe.txt"), b"source")?;
        std::fs::write(outside.path().join("secret.txt"), b"not source")?;
        assert_eq!(
            read(
                &root,
                &root.join("safe.txt"),
                16,
                17,
                &RememberedFolders::none()
            )?,
            b"source"
        );
        assert!(
            read(
                &root,
                &root.join("safe.txt"),
                16,
                3,
                &RememberedFolders::none()
            )
            .is_err()
        );
        #[cfg(unix)]
        std::os::unix::fs::symlink(outside.path(), root.join("redirected"))?;
        #[cfg(windows)]
        {
            // Junctions need no symlink privilege. The command receives only fixture paths.
            let status = std::process::Command::new("cmd")
                .args(["/c", "mklink", "/J"])
                .arg(root.join("redirected"))
                .arg(outside.path())
                .output()?;
            ensure!(status.status.success(), "junction fixture creation failed");
        }
        assert!(
            read(
                &root,
                &root.join("redirected/secret.txt"),
                16,
                17,
                &RememberedFolders::none()
            )
            .is_err()
        );
        assert_eq!(
            std::fs::read(outside.path().join("secret.txt"))?,
            b"not source"
        );
        Ok(())
    }

    #[cfg(windows)]
    #[test]
    fn held_windows_source_denies_write_and_directory_replacement() -> Result<()> {
        let source = tempfile::tempdir()?;
        let root = source.path().canonicalize()?;
        std::fs::create_dir(root.join("nested"))?;
        std::fs::write(root.join("nested/source.txt"), b"stable")?;
        let held = open(
            &root,
            Path::new("nested/source.txt"),
            &RememberedFolders::none(),
        )?;
        assert!(std::fs::write(root.join("nested/source.txt"), b"changed").is_err());
        assert!(std::fs::rename(root.join("nested"), root.join("replaced")).is_err());
        drop(held);
        std::fs::write(root.join("nested/source.txt"), b"changed")?;
        use std::os::windows::fs::OpenOptionsExt;
        let writer = std::fs::OpenOptions::new()
            .read(true)
            .write(true)
            .share_mode(0)
            .open(root.join("nested/source.txt"))?;
        let check = verify_saved_source(
            &root,
            Path::new("nested/source.txt"),
            &RememberedFolders::none(),
            airk_core::identity::Sha256Digest::from_bytes([0; 32]),
            1024,
            std::time::Instant::now() + std::time::Duration::from_secs(1),
            &|| false,
        );
        assert_eq!(
            check.state,
            airk_core::verification::SourceCheckState::FileInUse
        );
        assert_eq!(check.bytes_read, 0);
        drop(writer);
        Ok(())
    }

    #[cfg(unix)]
    #[test]
    fn held_unix_source_does_not_follow_replaced_path() -> Result<()> {
        let source = tempfile::tempdir()?;
        let outside = tempfile::tempdir()?;
        let root = source.path().canonicalize()?;
        std::fs::write(root.join("source.txt"), b"stable")?;
        std::fs::write(outside.path().join("secret.txt"), b"outside")?;
        let mut held = open(&root, Path::new("source.txt"), &RememberedFolders::none())?;
        std::fs::rename(root.join("source.txt"), root.join("original.txt"))?;
        std::os::unix::fs::symlink(outside.path().join("secret.txt"), root.join("source.txt"))?;
        let mut bytes = Vec::new();
        held.file.read_to_end(&mut bytes)?;
        assert_eq!(bytes, b"stable");
        assert!(open(&root, Path::new("source.txt"), &RememberedFolders::none()).is_err());
        Ok(())
    }

    /// Answers every file it is shown with the same values, and counts them.
    struct AnyValues(usize);

    impl crate::file_checks::ValueSource for AnyValues {
        fn file(&mut self, _file: &std::fs::File, _path: &Path) -> crate::file_checks::Observation {
            self.0 += 1;
            crate::file_checks::Observation::Reliable(crate::file_checks::FileValues {
                size: 6,
                modified_ns: 100,
                changed_ns: 100,
                identity: [1; crate::file_checks::IDENTITY_BYTES],
            })
        }
        fn now_unix_ns(&mut self) -> i64 {
            0
        }
        fn elapsed_ns(&mut self) -> i64 {
            0
        }
    }

    // Ruling 4 of T06d r1: a probe takes its values from a file opened through
    // the protected traversal, so a folder replaced by a link to another
    // folder yields no values, however equal they would be.
    #[test]
    fn a_probe_through_a_replaced_directory_reports_no_values() -> Result<()> {
        let source = tempfile::tempdir()?;
        let outside = tempfile::tempdir()?;
        let root = source.path().canonicalize()?;
        std::fs::create_dir(root.join("nested"))?;
        std::fs::write(root.join("nested/source.txt"), b"stable")?;
        std::fs::write(outside.path().join("source.txt"), b"stable")?;
        let mut values = AnyValues(0);
        assert!(matches!(
            probe(
                &root,
                &root.join("nested/source.txt"),
                &RememberedFolders::none(),
                &mut values
            ),
            crate::file_checks::Observation::Reliable(_)
        ));
        assert_eq!(values.0, 1);
        std::fs::rename(root.join("nested"), root.join("moved"))?;
        #[cfg(unix)]
        std::os::unix::fs::symlink(outside.path(), root.join("nested"))?;
        #[cfg(windows)]
        {
            // Junctions need no symlink privilege. The command receives only fixture paths.
            let status = std::process::Command::new("cmd")
                .args(["/c", "mklink", "/J"])
                .arg(root.join("nested"))
                .arg(outside.path())
                .output()?;
            ensure!(status.status.success(), "junction fixture creation failed");
        }
        assert_eq!(
            probe(
                &root,
                &root.join("nested/source.txt"),
                &RememberedFolders::none(),
                &mut values
            ),
            crate::file_checks::Observation::Unreliable
        );
        assert_eq!(values.0, 1, "no file was shown to the value source");
        assert_eq!(
            probe(
                &root,
                &outside.path().join("source.txt"),
                &RememberedFolders::none(),
                &mut values
            ),
            crate::file_checks::Observation::Unreliable,
            "a path outside the root is not probed"
        );
        assert_eq!(values.0, 1);
        Ok(())
    }

    #[test]
    fn injected_in_use_classifies_regular_file_and_saved_source_check() -> Result<()> {
        use airk_core::identity::Sha256Digest;
        use sha2::{Digest, Sha256};
        let dir = tempfile::tempdir()?;
        let root = dir.path().canonicalize()?;
        let file = root.join("budget.txt");
        let bytes = b"quarterly total 42\n";
        std::fs::write(&file, bytes)?;
        let expected = Sha256Digest::from_bytes(Sha256::digest(bytes).into());

        let _guard = inject_in_use(&file);
        let err = read(&root, &file, 1024, 1024, &RememberedFolders::none()).unwrap_err();
        assert!(
            is_source_file_in_use(&err),
            "expected SourceFileInUse: {err:#}"
        );

        let check = verify_saved_source(
            &root,
            Path::new("budget.txt"),
            &RememberedFolders::none(),
            expected,
            1024,
            std::time::Instant::now() + std::time::Duration::from_secs(5),
            &|| false,
        );
        assert_eq!(
            check.state,
            airk_core::verification::SourceCheckState::FileInUse
        );
        assert_eq!(check.reason.as_deref(), Some("file_in_use"));

        // Missing file must NOT be classified as SourceFileInUse.
        let missing = read(
            &root,
            &root.join("missing.txt"),
            1024,
            1024,
            &RememberedFolders::none(),
        )
        .unwrap_err();
        assert!(
            !is_source_file_in_use(&missing),
            "missing file misclassified: {missing:#}"
        );
        Ok(())
    }

    #[cfg(windows)]
    #[test]
    fn windows_real_locks_classify_as_source_file_in_use() -> Result<()> {
        use airk_core::identity::Sha256Digest;
        use sha2::{Digest, Sha256};
        use std::os::windows::fs::OpenOptionsExt;
        use std::os::windows::io::AsRawHandle;
        use windows_sys::Win32::Storage::FileSystem::{
            FILE_SHARE_READ, LOCKFILE_EXCLUSIVE_LOCK, LOCKFILE_FAIL_IMMEDIATELY, LockFileEx,
        };

        let dir = tempfile::tempdir()?;
        let root = dir.path().canonicalize()?;
        let bytes = b"locked spreadsheet text\n";
        let expected = Sha256Digest::from_bytes(Sha256::digest(bytes).into());

        // 1. No sharing (share_mode(0)) -> ERROR_SHARING_VIOLATION (32)
        let f1 = root.join("no_share.txt");
        std::fs::write(&f1, bytes)?;
        let _hold1 = std::fs::OpenOptions::new()
            .read(true)
            .write(true)
            .share_mode(0)
            .open(&f1)?;
        let err1 = read(&root, &f1, 1024, 1024, &RememberedFolders::none()).unwrap_err();
        assert!(is_source_file_in_use(&err1), "share_mode(0): {err1:#}");
        let chk1 = verify_saved_source(
            &root,
            Path::new("no_share.txt"),
            &RememberedFolders::none(),
            expected,
            1024,
            std::time::Instant::now() + std::time::Duration::from_secs(5),
            &|| false,
        );
        assert_eq!(
            chk1.state,
            airk_core::verification::SourceCheckState::FileInUse
        );
        assert_eq!(chk1.reason.as_deref(), Some("file_in_use"));

        // 2. Open writer sharing only FILE_SHARE_READ -> ERROR_SHARING_VIOLATION (32)
        // because source_read opens without FILE_SHARE_WRITE.
        let f2 = root.join("writer_share_read.txt");
        std::fs::write(&f2, bytes)?;
        let _hold2 = std::fs::OpenOptions::new()
            .read(true)
            .write(true)
            .share_mode(FILE_SHARE_READ)
            .open(&f2)?;
        let err2 = read(&root, &f2, 1024, 1024, &RememberedFolders::none()).unwrap_err();
        assert!(
            is_source_file_in_use(&err2),
            "writer with FILE_SHARE_READ: {err2:#}"
        );

        // 3. Shared read/write open + exclusive byte-range lock -> ERROR_LOCK_VIOLATION (33)
        let f3 = root.join("byte_locked.txt");
        std::fs::write(&f3, bytes)?;
        let hold3 = std::fs::OpenOptions::new()
            .read(true)
            .write(true)
            .share_mode(FILE_SHARE_READ | windows_sys::Win32::Storage::FileSystem::FILE_SHARE_WRITE)
            .open(&f3)?;
        let mut overlapped: windows_sys::Win32::System::IO::OVERLAPPED =
            unsafe { std::mem::zeroed() };
        let locked = unsafe {
            LockFileEx(
                hold3.as_raw_handle() as _,
                LOCKFILE_EXCLUSIVE_LOCK | LOCKFILE_FAIL_IMMEDIATELY,
                0,
                bytes.len() as u32,
                0,
                &mut overlapped,
            )
        };
        assert_ne!(locked, 0, "LockFileEx failed");
        let err3 = read(&root, &f3, 1024, 1024, &RememberedFolders::none()).unwrap_err();
        assert!(
            is_source_file_in_use(&err3),
            "LockFileEx byte range: {err3:#}"
        );
        let chk3 = verify_saved_source(
            &root,
            Path::new("byte_locked.txt"),
            &RememberedFolders::none(),
            expected,
            1024,
            std::time::Instant::now() + std::time::Duration::from_secs(5),
            &|| false,
        );
        assert_eq!(
            chk3.state,
            airk_core::verification::SourceCheckState::FileInUse
        );
        assert_eq!(chk3.reason.as_deref(), Some("file_in_use"));
        Ok(())
    }
}
