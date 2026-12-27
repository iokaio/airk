// SPDX-License-Identifier: Apache-2.0
//! Retirement of finished installer recovery folders. The wrappers reach this
//! only after their final platform work and result delivery.

use super::{Host, SetupOperation, files, transaction};
use airk_core::identity::{Incarnation, Sha256Digest};
use airk_core::install_record::setup_recovery::active::{ActiveSetup, Stage};
use airk_core::install_record::{MAX_SETUP_OPERATION_BYTES, SetupPhase};
use airk_ipc::endpoint::{require_private_directory_handle, require_protected_parent_handle};
use airk_process::directory::{EntryKind, ObjectIdentity, OpenedDirectory, identity};
use anyhow::{Context, Result, ensure};
use std::{
    ffi::{OsStr, OsString},
    fs::File,
    io::{self, Read},
    path::{Path, PathBuf},
};

mod names;

const REQUEST: &str = "operation-request.json";
const OUTCOME: &str = "wrapper-outcome.txt";
const RELAY_LOG: &str = "headless.log";
const NOTICE_FOLDER: &str = "airk-cleanup-notice";
const RETIRING: &str = ".removing";
const MAX_ENTRIES: usize = 8192;
const MAX_MARKER: usize = 4096;
const MAX_RELAY_LOG: usize = 2 * 1024 * 1024;

#[derive(Clone, Copy, Eq, PartialEq)]
enum Layout {
    Root,
    Operation,
    Projection,
    RetainedReplacement,
    Bundle,
    CleanupStage,
}

struct Item {
    relative: PathBuf,
    object: ObjectIdentity,
    bytes: Option<u64>,
    directory: bool,
}

struct Snapshot {
    root: ObjectIdentity,
    items: Vec<Item>,
}

impl Snapshot {
    fn has(&self, path: &str) -> bool {
        self.items
            .iter()
            .any(|item| item.relative == Path::new(path))
    }

    fn bytes(&self) -> u64 {
        self.items
            .iter()
            .filter_map(|item| item.bytes)
            .fold(0, u64::saturating_add)
    }

    fn operations(&self) -> impl Iterator<Item = &Item> {
        self.items.iter().filter(|item| {
            item.relative.components().count() == 2
                && matches!(
                    item.relative.file_name().and_then(OsStr::to_str),
                    Some(REQUEST | "operation.json")
                )
        })
    }

    fn requests(&self) -> impl Iterator<Item = &Item> {
        self.operations()
            .filter(|item| item.relative.file_name() == Some(OsStr::new(REQUEST)))
    }
}

pub(super) struct Notice {
    path: PathBuf,
    bytes: Option<u64>,
    reason: String,
    retry: bool,
    busy: bool,
    may_need_receipt: bool,
}

impl Notice {
    fn keep(path: PathBuf, bytes: Option<u64>, reason: impl Into<String>) -> Self {
        Self {
            path,
            bytes,
            reason: reason.into(),
            retry: false,
            busy: false,
            may_need_receipt: true,
        }
    }

    fn retry(path: PathBuf, bytes: Option<u64>, error: anyhow::Error) -> Self {
        let item = if bytes.is_some() { "file" } else { "folder" };
        Self {
            path,
            bytes,
            reason: format!(
                "Setup could not delete this {item}. If a program is using it, close that program. Setup can try again next time. ({error:#})"
            ),
            retry: true,
            busy: false,
            may_need_receipt: true,
        }
    }

    fn busy(mut self) -> Self {
        self.busy = true;
        self
    }

    fn without_receipt(mut self) -> Self {
        self.may_need_receipt = false;
        self
    }

    pub(super) fn text(&self) -> String {
        let bytes = self
            .bytes
            .map_or_else(String::new, |n| format!(" ({n} bytes)"));
        format!(
            "{}{bytes}: {}",
            super::display_path(&self.path),
            self.reason
        )
    }
}

fn name_parts(host: Host, name: &str) -> Option<bool> {
    let (name, retiring) = name
        .strip_suffix(RETIRING)
        .map_or((name, false), |base| (base, true));
    let valid = if host == Host::Windows {
        name.strip_prefix("airk-setup-recovery-")
            .is_some_and(|id| id.parse::<Incarnation>().is_ok())
    } else {
        name.strip_prefix(".airk-setup-recovery.")
            .is_some_and(|suffix| {
                suffix.len() == 10 && suffix.bytes().all(|c| c.is_ascii_alphanumeric())
            })
    };
    valid.then_some(retiring)
}

fn matches_prefix(host: Host, name: &OsStr) -> bool {
    let name = name.to_string_lossy();
    name.starts_with(if host == Host::Windows {
        "airk-setup-recovery-"
    } else {
        ".airk-setup-recovery."
    })
}

fn windows_cleanup_stage(name: &OsStr) -> bool {
    name.to_str()
        .and_then(|name| name.strip_prefix("airk-setup-cleanup-"))
        .is_some_and(|id| id.parse::<Incarnation>().is_ok())
}

fn require_owned(file: &File, directory: bool) -> Result<()> {
    #[cfg(windows)]
    if directory {
        require_private_directory_handle(file)?;
    } else {
        airk_ipc::endpoint::require_private_metadata_handle(file)?;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        let metadata = file.metadata()?;
        // SAFETY: geteuid has no pointer arguments.
        ensure!(
            metadata.uid() == unsafe { libc::geteuid() },
            "item belongs to another account"
        );
        ensure!(
            metadata.is_dir() == directory && metadata.mode() & 0o022 == 0,
            "item permits foreign mutation"
        );
        airk_ipc::endpoint::require_unshared_handle(file)?;
    }
    Ok(())
}

fn same_volume(a: ObjectIdentity, b: ObjectIdentity) -> bool {
    match (a, b) {
        (
            ObjectIdentity::Windows {
                volume_serial: a, ..
            },
            ObjectIdentity::Windows {
                volume_serial: b, ..
            },
        ) => a == b,
        (ObjectIdentity::Unix { device: a, .. }, ObjectIdentity::Unix { device: b, .. }) => a == b,
        _ => false,
    }
}

fn open_dir(parent: &OpenedDirectory, name: &OsStr) -> Result<OpenedDirectory> {
    let directory = parent.open_child(name)?;
    require_owned(directory.as_file(), true)?;
    #[cfg(windows)]
    ensure!(
        !airk_process::directory::directory_has_streams(directory.as_file())?,
        "directory has additional data streams"
    );
    ensure!(
        same_volume(parent.identity()?, directory.identity()?),
        "directory crosses a volume boundary"
    );
    Ok(directory)
}

fn scan(
    host: Host,
    parent: &OpenedDirectory,
    name: &OsStr,
    path: &Path,
    retiring: bool,
) -> std::result::Result<Snapshot, Notice> {
    let cleanup_stage = host == Host::Windows && windows_cleanup_stage(name);
    let directory = open_dir(parent, name).map_err(|error| {
        let notice = Notice::keep(path.to_owned(), None, format!(
            "Setup kept this folder because it is not a verified folder of this user. ({error:#})"
        ));
        if cleanup_stage && cleanup_stage_busy(&error) {
            notice.busy()
        } else {
            notice
        }
    })?;
    let root = directory
        .identity()
        .map_err(|error| Notice::keep(path.to_owned(), None, error.to_string()))?;
    let mut snapshot = Snapshot {
        root,
        items: Vec::new(),
    };
    scan_children(
        host,
        &directory,
        path,
        Path::new(""),
        if cleanup_stage {
            Layout::CleanupStage
        } else {
            Layout::Root
        },
        retiring,
        &mut snapshot.items,
    )?;
    if retiring && snapshot.items.iter().filter(|item| item.directory).count() > 1 {
        return Err(Notice::keep(
            path.to_owned(),
            Some(snapshot.bytes()),
            "Setup kept this cleanup folder because it contains more than one request folder.",
        ));
    }
    if host == Host::Windows && !retiring {
        verify_completion_staging(&directory, path, &snapshot).map_err(|error| {
            Notice::keep(path.to_owned(), Some(snapshot.bytes()), format!(
                "Setup kept this folder because it could not verify the records left by an interrupted cleanup. ({error:#})"
            ))
        })?;
    }
    Ok(snapshot)
}

fn scan_children(
    host: Host,
    parent: &OpenedDirectory,
    root: &Path,
    prefix: &Path,
    layout: Layout,
    retiring: bool,
    items: &mut Vec<Item>,
) -> std::result::Result<(), Notice> {
    let list = parent
        .entry_names(MAX_ENTRIES.saturating_sub(items.len()))
        .map_err(|error| {
            Notice::keep(
                root.join(prefix),
                None,
                format!("Setup could not inspect this folder. ({error})"),
            )
        })?;
    for name in list {
        let relative = prefix.join(&name);
        let path = root.join(&relative);
        let name_text = name.to_str().unwrap_or_default();
        let kind = parent.entry_kind(&name).map_err(|error| {
            Notice::keep(
                path.clone(),
                None,
                format!("Setup could not inspect this entry. ({error})"),
            )
        })?;
        let unexpected = |detail: Option<&str>| {
            let bytes = std::fs::symlink_metadata(&path)
                .ok()
                .filter(|metadata| !metadata.is_dir())
                .map(|metadata| metadata.len());
            let detail = detail.map_or_else(String::new, |detail| format!(" ({detail})"));
            Notice::keep(
                path.clone(),
                bytes,
                format!(
                    "Setup did not recognize {} in this folder and kept the folder. Check the contents before you delete it.{detail}",
                    name.to_string_lossy()
                ),
            )
        };
        if kind == EntryKind::Directory {
            let Some(child_layout) = names::directory(host, layout, &relative, name_text, retiring)
            else {
                return Err(unexpected(None));
            };
            let child =
                open_dir(parent, &name).map_err(|error| unexpected(Some(&error.to_string())))?;
            let object = child
                .identity()
                .map_err(|error| unexpected(Some(&error.to_string())))?;
            scan_children(host, &child, root, &relative, child_layout, retiring, items)?;
            items.push(Item {
                relative,
                object,
                bytes: None,
                directory: true,
            });
        } else if kind == EntryKind::File
            && names::file(host, layout, &relative, name_text, retiring)
        {
            let file = parent.open_regular_file(&name).map_err(|error| {
                if is_busy(&error) {
                    let bytes = std::fs::symlink_metadata(&path).ok().map(|metadata| metadata.len());
                    Notice::keep(path.clone(), bytes, format!("Setup could not inspect this file. Close any program using it, then run Setup again. ({error})")).busy()
                } else {
                    unexpected(Some(&error.to_string()))
                }
            })?;
            require_owned(&file, false).map_err(|error| unexpected(Some(&error.to_string())))?;
            #[cfg(windows)]
            parent
                .require_default_stream(&name, &file)
                .map_err(|error| unexpected(Some(&error.to_string())))?;
            let object = identity(&file).map_err(|error| unexpected(Some(&error.to_string())))?;
            if !same_volume(
                parent
                    .identity()
                    .map_err(|error| unexpected(Some(&error.to_string())))?,
                object,
            ) {
                return Err(unexpected(Some("file crosses a volume boundary")));
            }
            let bytes = file
                .metadata()
                .map_err(|error| unexpected(Some(&error.to_string())))?
                .len();
            items.push(Item {
                relative,
                object,
                bytes: Some(bytes),
                directory: false,
            });
        } else {
            return Err(unexpected(None));
        }
        if items.len() > MAX_ENTRIES {
            return Err(Notice::keep(
                root.to_owned(),
                None,
                "Setup kept this folder because it has too many entries to inspect.",
            ));
        }
    }
    Ok(())
}

fn is_busy(error: &io::Error) -> bool {
    #[cfg(windows)]
    {
        matches!(error.raw_os_error(), Some(5 | 32 | 33))
    }
    #[cfg(unix)]
    {
        matches!(
            error.raw_os_error(),
            Some(libc::EBUSY | libc::ETXTBSY | libc::EACCES)
        )
    }
}

fn descend(directory: &OpenedDirectory, path: &Path) -> Result<OpenedDirectory> {
    let mut directory = directory.clone();
    for name in path {
        directory = open_dir(&directory, name)?;
    }
    Ok(directory)
}

fn read(directory: &OpenedDirectory, item: &Item, limit: usize) -> Result<Vec<u8>> {
    let path = &item.relative;
    let parent = descend(directory, path.parent().context("record parent missing")?)?;
    let name = path.file_name().context("record name missing")?;
    let file = parent.open_regular_file(name)?;
    require_owned(&file, false)?;
    ensure!(
        identity(&file)? == item.object,
        "record changed after inspection"
    );
    let mut bytes = Vec::new();
    file.take((limit as u64) + 1).read_to_end(&mut bytes)?;
    ensure!(bytes.len() <= limit, "record exceeds its read limit");
    Ok(bytes)
}

fn marker(bytes: &[u8]) -> Result<Sha256Digest> {
    let text = std::str::from_utf8(bytes)?;
    let mut lines = text.lines();
    ensure!(lines.next() == Some("complete"), "setup did not finish");
    let digest: Sha256Digest = lines
        .next()
        .and_then(|line| line.strip_prefix("operation_sha256="))
        .context("completion hash missing")?
        .parse()?;
    ensure!(
        text == format!("complete\noperation_sha256={digest}\n"),
        "unexpected completion marker contents"
    );
    Ok(digest)
}

fn successful_relay(log: &[u8], path: &Path) -> bool {
    let decoded;
    let text = if let Some(log) = log.strip_prefix(&[0xff, 0xfe]) {
        let (words, remainder) = log.as_chunks::<2>();
        if !remainder.is_empty() {
            return false;
        }
        let data = words
            .iter()
            .copied()
            .map(u16::from_le_bytes)
            .collect::<Vec<_>>();
        let Ok(value) = String::from_utf16(&data) else {
            return false;
        };
        decoded = value;
        decoded.as_str()
    } else {
        let Ok(value) = std::str::from_utf8(log) else {
            return false;
        };
        value.trim_start_matches('\u{feff}')
    };
    let expected = format!(
        "Original Setup EXE: {}",
        path.join("headless-setup.exe").display()
    );
    fn content(line: &str) -> Option<&str> {
        let prefix = line.as_bytes().get(..24)?;
        (prefix[4] == b'-'
            && prefix[7] == b'-'
            && prefix[13] == b':'
            && prefix[16] == b':'
            && prefix[19] == b'.'
            && prefix[23] == b' ')
            .then(|| line.get(24..).map(str::trim_start))
            .flatten()
    }
    let lines = text.lines().map(content).collect::<Vec<_>>();
    let closed = [Some("Deinitializing Setup."), Some("Log closed.")];
    let succeeded = Some("Installation process succeeded.");
    let no_restart = Some("Need to restart Windows? No");
    lines
        .iter()
        .flatten()
        .any(|line| line.eq_ignore_ascii_case(&expected))
        && (lines.ends_with(&[succeeded, closed[0], closed[1]])
            || lines.ends_with(&[succeeded, no_restart, closed[0], closed[1]]))
}

fn receipt(
    path: &Path,
    operation: &SetupOperation,
) -> Result<Option<airk_core::install_record::SetupReceipt>> {
    use airk_core::install_record::{MAX_SETUP_RECEIPT_BYTES, SetupReceipt};
    let state = Path::new(&operation.locations.state);
    ensure!(state.is_absolute(), "saved state location is relative");
    let folder = state.join("setup");
    if matches!(
        files::probe_installation_path(&folder)?,
        airk_installer::path_absence::PathProbe::DefinitelyMissing
    ) {
        return Ok(None);
    }
    files::no_links(&folder)?;
    let folder = match OpenedDirectory::open(&folder) {
        Ok(folder) => folder,
        Err(error) => {
            return Err(error)
                .with_context(|| format!("cannot inspect receipt for {}", path.display()));
        }
    };
    require_owned(folder.as_file(), true)?;
    let name = format!("{}.json", operation.operation_id);
    airk_ipc::private_record::read_private_at(&folder, &name, MAX_SETUP_RECEIPT_BYTES)?
        .map(|bytes| {
            SetupReceipt::decode(&bytes)
                .map_err(|error| anyhow::anyhow!("receipt is invalid: {}", error.code()))
        })
        .transpose()
}

fn finished_receipt(
    receipt: &airk_core::install_record::SetupReceipt,
    operation: &SetupOperation,
    digest: Sha256Digest,
) -> bool {
    receipt.operation_id == operation.operation_id
        && receipt.operation_sha256 == digest
        && receipt.kind == operation.kind
        && receipt.expires_unix_ms == operation.expires_unix_ms
        && receipt.closed
        && receipt.failure.is_none()
        && receipt
            .steps
            .last()
            .is_some_and(|step| step.phase == SetupPhase::Complete)
}

/// Only a complete staged copy of the marker for the same settled Inno
/// continuation is recognizable. A private staging filename alone is no proof.
fn verify_completion_staging(
    directory: &OpenedDirectory,
    path: &Path,
    snapshot: &Snapshot,
) -> Result<()> {
    let mut staged = snapshot.items.iter().filter(|item| {
        item.relative.components().count() == 1
            && item
                .relative
                .to_str()
                .is_some_and(names::completion_staging)
    });
    let Some(first) = staged.next() else {
        return Ok(());
    };
    let mut requests = snapshot.operations();
    let request = requests
        .next()
        .context("staged cleanup marker has no setup request")?;
    let raw = read(directory, request, MAX_SETUP_OPERATION_BYTES)?;
    let operation = decode_request(&raw)?;
    let digest = files::digest_bytes(&raw);
    ensure!(
        operation.requested_by == "inno"
            && !super::plan::removes(operation.kind)
            && receipt(path, &operation)?
                .as_ref()
                .is_some_and(|receipt| finished_receipt(receipt, &operation, digest)),
        "staged cleanup marker has no matching finished continuation"
    );
    for request in requests {
        ensure!(
            read(directory, request, MAX_SETUP_OPERATION_BYTES)? == raw,
            "staged cleanup marker has conflicting setup requests"
        );
    }
    for item in std::iter::once(first).chain(staged) {
        ensure!(
            marker(&read(directory, item, MAX_MARKER)?)? == digest,
            "staged cleanup marker names another setup"
        );
    }
    Ok(())
}

enum Proof {
    Request(PathBuf),
    MarkerOnly,
    Relay,
    Transient,
}

fn finished(
    host: Host,
    directory: &OpenedDirectory,
    path: &Path,
    snapshot: &Snapshot,
    unsettled: Option<(Incarnation, Sha256Digest)>,
) -> Result<Proof> {
    let marker_file = snapshot
        .items
        .iter()
        .find(|item| item.relative == Path::new(OUTCOME));
    let digest = if host == Host::Windows {
        let Some(marker_file) = marker_file else {
            ensure!(
                snapshot
                    .items
                    .iter()
                    .all(|item| item.relative == Path::new(RELAY_LOG)
                        || item.relative == Path::new("headless-setup.exe")),
                "setup completion record missing"
            );
            let log = snapshot
                .items
                .iter()
                .find(|item| item.relative == Path::new(RELAY_LOG))
                .context("relay log missing")?;
            ensure!(
                successful_relay(&read(directory, log, MAX_RELAY_LOG)?, path),
                "relay log does not prove a closed, successful run"
            );
            return Ok(Proof::Relay);
        };
        let digest = marker(&read(directory, marker_file, MAX_MARKER)?)?;
        ensure!(
            unsettled.is_none_or(|(_, operation_hash)| operation_hash != digest),
            "the setup owner has not settled"
        );
        Some(digest)
    } else {
        None
    };

    ensure!(
        !snapshot.items.iter().any(|item| item
            .relative
            .components()
            .any(|part| part.as_os_str() == OsStr::new("retained-replacement"))),
        "an earlier replacement may still need its saved request"
    );
    let mut proof = None;
    for item in snapshot.operations() {
        let raw = read(directory, item, MAX_SETUP_OPERATION_BYTES)?;
        let operation = decode_request(&raw)?;
        let request_digest = files::digest_bytes(&raw);
        ensure!(
            unsettled.is_none_or(|(id, operation_hash)| id != operation.operation_id
                && operation_hash != request_digest),
            "the setup owner has not settled"
        );
        let native_receipt = receipt(path, &operation)?;
        let complete = native_receipt
            .as_ref()
            .is_some_and(|receipt| finished_receipt(receipt, &operation, request_digest));
        ensure!(
            native_receipt.is_none() || complete,
            "the native receipt is unfinished, failed or does not match"
        );
        ensure!(
            host != Host::Windows || digest.is_none() || digest == Some(request_digest) || complete,
            "another operation's request has no matching finished receipt"
        );
        ensure!(
            (host == Host::Windows
                && digest == Some(request_digest)
                && complete
                && operation.requested_by == "inno"
                && !super::plan::removes(operation.kind))
                || !snapshot
                    .items
                    .iter()
                    .any(|child| item.relative.with_file_name("failure.txt") == child.relative),
            "setup recorded a failure"
        );
        if item.relative.file_name() == Some(OsStr::new(REQUEST))
            && digest.map_or(complete, |value| value == request_digest)
            && (proof.is_none()
                || matches!(&proof, Some(Proof::Request(path)) if path.starts_with("recovery-projection") && !item.relative.starts_with("recovery-projection")))
        {
            // A normal uninstall can project the exact same request into a
            // second folder. Keep the original request's report location.
            proof = Some(Proof::Request(item.relative.clone()));
        }
    }
    if proof.is_none()
        && digest.is_some()
        && snapshot.items.len() == 2
        && snapshot.has("airk-setup.exe")
    {
        return Ok(Proof::MarkerOnly);
    }
    proof.context("matching finished operation request missing")
}

/// The later producer has already published wrapper completion for this
/// exact settled operation. A failed producer needs that proof recorded
/// locally before ordinary cleanup can retry it independently.
fn record_completed_continuation(
    directory: &OpenedDirectory,
    path: &Path,
    snapshot: &Snapshot,
    active: &ActiveSetup,
) -> Result<bool> {
    ensure!(
        directory.identity()? == snapshot.root,
        "recovery folder changed after inspection"
    );
    let old_marker = snapshot
        .items
        .iter()
        .find(|item| item.relative == Path::new(OUTCOME));
    if let Some(item) = old_marker
        && !read(directory, item, MAX_MARKER)?.starts_with(b"failed\n")
    {
        return Ok(false);
    }
    if snapshot.requests().next().is_none() {
        return Ok(false);
    }
    for item in snapshot.operations() {
        let raw = read(directory, item, MAX_SETUP_OPERATION_BYTES)?;
        if files::digest_bytes(&raw) != active.operation_sha256
            || decode_request(&raw)? != active.operation
        {
            return Ok(false);
        }
    }
    let operation = &active.operation;
    let complete = receipt(path, operation)?
        .is_some_and(|receipt| finished_receipt(&receipt, operation, active.operation_sha256));
    if !complete {
        return Ok(false);
    }
    let marker = format!("complete\noperation_sha256={}\n", active.operation_sha256);
    airk_ipc::private_record::write_private_at(
        directory,
        OUTCOME,
        marker.as_bytes(),
        MAX_MARKER,
        old_marker.is_some(),
    )?;
    directory.sync_all()?;
    Ok(true)
}

fn remove_file(parent: &OpenedDirectory, name: &OsStr, expected: ObjectIdentity) -> Result<()> {
    #[cfg(windows)]
    ensure!(
        parent.remove_verified_file(name, |file| {
            if identity(file)? != expected {
                return Ok(false);
            }
            require_owned(file, false).map_err(|error| io::Error::other(format!("{error:#}")))?;
            Ok(true)
        })?,
        "file changed after inspection"
    );
    #[cfg(unix)]
    {
        let file = parent.open_regular_file(name)?;
        require_owned(&file, false)?;
        ensure!(
            identity(&file)? == expected,
            "file changed after inspection"
        );
        parent.unlink_file(name)?;
    }
    Ok(())
}

fn remove_dir(parent: &OpenedDirectory, name: &OsStr, expected: ObjectIdentity) -> Result<()> {
    #[cfg(windows)]
    ensure!(
        parent.remove_verified_directory(name, |directory| {
            Ok(identity(directory)? == expected && require_owned(directory, true).is_ok())
        })?,
        "directory changed after inspection"
    );
    #[cfg(unix)]
    {
        let directory = open_dir(parent, name)?;
        ensure!(
            directory.identity()? == expected,
            "directory changed after inspection"
        );
        parent.unlink_empty_directory(name)?;
    }
    Ok(())
}

fn remove_item(directory: &OpenedDirectory, item: &Item) -> Result<()> {
    let path = &item.relative;
    let parent = descend(directory, path.parent().context("item parent missing")?)?;
    let name = path.file_name().context("item name missing")?;
    if item.directory {
        remove_dir(&parent, name, item.object)
    } else {
        remove_file(&parent, name, item.object)
    }
}

fn image(path: &Path) -> bool {
    path.components()
        .next()
        .and_then(|part| part.as_os_str().to_str())
        .is_some_and(|name| {
            matches!(
                name,
                "airk-setup.exe"
                    | "headless-setup.exe"
                    | "airk-setup"
                    | "AIRK.app"
                    | "previous-AIRK.app"
            )
        })
}

fn retire(
    host: Host,
    parent: &OpenedDirectory,
    name: &OsStr,
    path: &Path,
    snapshot: Snapshot,
    proof: Proof,
    keep_report: bool,
) -> std::result::Result<(), Notice> {
    let directory = open_dir(parent, name)
        .and_then(|opened| {
            ensure!(
                opened.identity()? == snapshot.root,
                "recovery folder changed after inspection"
            );
            Ok(opened)
        })
        .map_err(|error| Notice::retry(path.to_owned(), Some(snapshot.bytes()), error))?;
    let keep = |item: &Item| match &proof {
        Proof::Request(request) => {
            item.relative == Path::new(OUTCOME) || request.starts_with(&item.relative)
        }
        Proof::MarkerOnly => {
            item.relative == Path::new(OUTCOME) || item.relative == Path::new("airk-setup.exe")
        }
        Proof::Relay => item.relative == Path::new(RELAY_LOG),
        Proof::Transient => false,
    };
    let remove = |item: &Item| {
        remove_item(&directory, item)
            .map_err(|error| Notice::retry(path.join(&item.relative), item.bytes, error))
    };
    for item in snapshot
        .items
        .iter()
        .filter(|item| image(&item.relative) && !keep(item))
    {
        remove(item)?;
    }
    for item in snapshot
        .items
        .iter()
        .filter(|item| !image(&item.relative) && !keep(item))
    {
        let alongside_request =
            matches!(&proof, Proof::Request(request) if request.parent() == item.relative.parent());
        if !keep_report
            || !alongside_request
            || !matches!(
                item.relative.file_name().and_then(OsStr::to_str),
                Some("leftovers.txt" | "leftovers-summary.txt")
            )
        {
            remove(item)?;
        }
    }
    if keep_report {
        return Ok(());
    }
    if matches!(proof, Proof::Relay | Proof::Transient) {
        for item in snapshot.items.iter().filter(|item| keep(item)) {
            remove(item)?;
        }
        drop(directory);
        return remove_dir(parent, name, snapshot.root)
            .map_err(|error| Notice::retry(path.to_owned(), None, error));
    }
    // Close Windows child handles before moving the name. The parent remains
    // pinned and the move cannot replace an existing cleanup checkpoint.
    drop(directory);
    let attempt = || -> Result<OsString> {
        let checked = scan(host, parent, name, path, true)
            .map_err(|notice| anyhow::anyhow!("{}", notice.text()))?;
        ensure!(
            checked.root == snapshot.root,
            "recovery folder changed before final rename"
        );
        for item in &checked.items {
            ensure!(
                snapshot
                    .items
                    .iter()
                    .any(|original| original.relative == item.relative
                        && original.object == item.object
                        && keep(original)),
                "proof changed before final rename"
            );
        }
        ensure!(
            checked.items.len() == snapshot.items.iter().filter(|item| keep(item)).count(),
            "proof disappeared before final rename"
        );
        let mut renamed = name.to_os_string();
        renamed.push(RETIRING);
        parent.publish_new_to(name, parent, &renamed)?;
        parent.sync_all()?;
        Ok(renamed)
    };
    let renamed = attempt().map_err(|error| {
        #[cfg(windows)]
        if host == Host::Windows
            && matches!(proof, Proof::MarkerOnly)
            && let Ok(opened) = open_dir(parent, name)
            && opened
                .identity()
                .is_ok_and(|current| current == snapshot.root)
            && let Err(held) =
                opened.remove_verified_file(OsStr::new("airk-setup.exe"), |_| Ok(false))
            && held.raw_os_error() == Some(32)
        {
            // A held image can prevent renaming its parent. Probe delete
            // access without authorizing deletion so the report can name it.
            let bytes = snapshot
                .items
                .iter()
                .find(|item| item.relative == Path::new("airk-setup.exe"))
                .and_then(|item| item.bytes);
            return Notice::retry(path.join("airk-setup.exe"), bytes, held.into());
        }
        Notice::retry(path.to_owned(), None, error)
    })?;
    let renamed_path = path.with_file_name(&renamed);
    retire_checkpoint(
        host,
        parent,
        &renamed,
        &renamed_path,
        Some(snapshot.root),
        None,
    )
}

fn retire_checkpoint(
    host: Host,
    parent: &OpenedDirectory,
    name: &OsStr,
    path: &Path,
    expected: Option<ObjectIdentity>,
    unsettled: Option<(Incarnation, Sha256Digest)>,
) -> std::result::Result<(), Notice> {
    let snapshot = scan(host, parent, name, path, true)?;
    if expected.is_some_and(|expected| expected != snapshot.root) {
        return Err(Notice::keep(
            path.to_owned(),
            None,
            "The cleanup folder changed. Setup kept it.",
        ));
    }
    let directory = open_dir(parent, name)
        .and_then(|opened| {
            ensure!(
                opened.identity()? == snapshot.root,
                "cleanup folder changed after inspection"
            );
            Ok(opened)
        })
        .map_err(|error| Notice::retry(path.to_owned(), None, error))?;
    checkpoint_proof(&directory, &snapshot, unsettled).map_err(|error| {
        Notice::keep(path.to_owned(), Some(snapshot.bytes()), format!(
            "Setup kept this folder because it could not verify the records left by an interrupted cleanup. ({error:#})"
        ))
    })?;
    // The requestless checkpoint can lose its image first and still prove
    // a settled cleanup by its remaining marker after an interruption.
    let is_marker_only_image = |item: &Item| item.relative == Path::new("airk-setup.exe");
    let ordered = snapshot
        .items
        .iter()
        .filter(|item| is_marker_only_image(item))
        .chain(
            snapshot
                .items
                .iter()
                .filter(|item| !is_marker_only_image(item)),
        );
    for item in ordered {
        remove_item(&directory, item)
            .map_err(|error| Notice::retry(path.join(&item.relative), item.bytes, error))?;
    }
    drop(directory);
    remove_dir(parent, name, snapshot.root)
        .map_err(|error| Notice::retry(path.to_owned(), None, error))
}

fn decode_request(raw: &[u8]) -> Result<SetupOperation> {
    let preview: SetupOperation = serde_json::from_slice(raw)?;
    SetupOperation::decode(raw, preview.created_unix_ms)
        .map_err(|error| anyhow::anyhow!("saved setup request is invalid: {}", error.code()))
}

fn unsettled_owner(active: &ActiveSetup) -> Option<(Incarnation, Sha256Digest)> {
    (active.stage != Stage::Settled)
        .then_some((active.operation.operation_id, active.operation_sha256))
}

fn checkpoint_proof(
    directory: &OpenedDirectory,
    snapshot: &Snapshot,
    unsettled: Option<(Incarnation, Sha256Digest)>,
) -> Result<()> {
    let marker_hash = snapshot
        .items
        .iter()
        .find(|item| item.relative == Path::new(OUTCOME))
        .map(|item| marker(&read(directory, item, MAX_MARKER)?))
        .transpose()?;
    if snapshot.has("airk-setup.exe") {
        ensure!(
            marker_hash.is_some() && snapshot.items.len() == 2,
            "checkpoint image has no exact completion marker"
        );
    }
    if let Some(hash) = marker_hash {
        ensure!(
            unsettled.is_none_or(|(_, active)| active != hash),
            "setup has not finished"
        );
    }
    for item in snapshot.requests() {
        let raw = read(directory, item, MAX_SETUP_OPERATION_BYTES)?;
        let request = decode_request(&raw)?;
        let hash = files::digest_bytes(&raw);
        ensure!(
            marker_hash.is_none_or(|marker| marker == hash),
            "the completion record names another setup"
        );
        ensure!(
            unsettled.is_none_or(|(id, active)| request.operation_id != id && active != hash),
            "setup has not finished"
        );
    }
    Ok(())
}

/// A removal through the wrapper cleans up twice: inside its lease and once
/// more after it. The startup files, and what stays in them, belong to the last.
#[cfg(any(target_os = "macos", test))]
fn clears_terminal_lines(
    target: &airk_core::install_record::setup_recovery::active::Target,
    inherited: bool,
) -> bool {
    use airk_core::install_record::{Installer, setup_recovery::active::Target};
    !inherited
        && matches!(target, Target::Remove { installation }
            if installation.record.installed_by.installer == Installer::Dmg)
}

pub(super) fn run(request: &Path, notice_folder: Option<&Path>) -> Result<()> {
    #[cfg(unix)]
    let inherited = super::wrapper_lease::inherited()?;
    #[cfg(windows)]
    let inherited = false;
    #[cfg(windows)]
    let _wrapper = super::wrapper_lease::take_windows_cleanup()?;
    #[cfg(unix)]
    let _wrapper = if inherited {
        None
    } else {
        Some(super::wrapper_lease::acquire(files::contention_deadline())?)
    };
    let _lock = files::lock()?;
    let pointer = files::pointer_path()?;
    let raw = files::read_operation(request)?;
    let operation = decode_request(&raw)?;
    let active = transaction::completed_for(&pointer, &operation)?;
    ensure!(
        active.operation_sha256 == files::digest_bytes(&raw),
        "finished request bytes changed"
    );
    let receipt = receipt(request, &operation)?.context("completed native receipt missing")?;
    ensure!(
        finished_receipt(&receipt, &operation, active.operation_sha256),
        "native operation did not finish"
    );
    #[cfg(target_os = "macos")]
    if clears_terminal_lines(&active.target, inherited) {
        for note in super::mac_terminal::remove() {
            warn(format_args!("{note}\n"));
        }
    }
    let host = Host::current();
    let base = if host == Host::Windows {
        pointer
            .ancestors()
            .nth(3)
            .context("local setup recovery parent missing")?
            .to_owned()
    } else {
        airk_host::user_paths::home()?
    };
    let image = if host == Host::Windows {
        PathBuf::new()
    } else {
        std::env::current_exe()?
    };
    sweep(
        &pointer,
        request,
        &active,
        &receipt.leftovers,
        notice_folder,
        SweepScope {
            host,
            base: &base,
            image: &image,
            final_cleanup: !inherited,
        },
    )
}

pub(super) struct SweepScope<'a> {
    pub(super) host: Host,
    pub(super) base: &'a Path,
    pub(super) image: &'a Path,
    pub(super) final_cleanup: bool,
}

fn observed_directory(path: &Path) -> Result<OpenedDirectory> {
    files::no_links(path)?;
    #[cfg(unix)]
    let canonical = path.canonicalize()?;
    #[cfg(unix)]
    let path = canonical.as_path();
    Ok(OpenedDirectory::open(path)?)
}

/// Resolve an alias to the direct, exact recovery name enumerated under the
/// held root. The supplied spelling never selects a different object.
fn recovery_ancestor(
    host: Host,
    parent: &OpenedDirectory,
    candidates: &[OsString],
    input: &Path,
) -> Result<Option<OsString>> {
    let root_id = parent.identity()?;
    for (child, above) in input.ancestors().zip(input.ancestors().skip(1)) {
        let found = observed_directory(above).and_then(|dir| Ok(dir.identity()?));
        if !found.is_ok_and(|id| id == root_id) {
            continue;
        }
        let Ok(actual) = observed_directory(child).and_then(|directory| Ok(directory.identity()?))
        else {
            return Ok(None);
        };
        for name in candidates
            .iter()
            .filter(|name| name.to_str().and_then(|name| name_parts(host, name)) == Some(false))
        {
            if parent
                .open_child(name)
                .and_then(|dir| dir.identity())
                .is_ok_and(|id| id == actual)
            {
                return Ok(Some(name.clone()));
            }
        }
        break;
    }
    Ok(None)
}

pub(super) fn sweep(
    pointer: &Path,
    request: &Path,
    active: &ActiveSetup,
    leftovers: &[super::Leftover],
    notice_folder: Option<&Path>,
    scope: SweepScope<'_>,
) -> Result<()> {
    let SweepScope {
        host,
        base,
        image,
        final_cleanup,
    } = scope;
    let parent = observed_directory(base)?;
    require_protected_parent_handle(parent.as_file())?;
    let request_directory = request
        .parent()
        .context("finished operation directory missing")?;
    let candidates = parent.entry_names(MAX_ENTRIES)?;
    observed_directory(request_directory)?;
    let request_outer = recovery_ancestor(host, &parent, &candidates, request_directory)?;
    let image_outer = if host == Host::Windows {
        None
    } else {
        let image_directory = image
            .parent()
            .context("finished setup image directory missing")?;
        recovery_ancestor(host, &parent, &candidates, image_directory)?
    };
    let relay = if host == Host::Windows {
        // Inno supplies its running source image, separate from the staged helper.
        running_relay(
            &parent,
            &candidates,
            std::env::var_os("AIRK_SETUP_RUNNING_RELAY").as_deref(),
        )
    } else {
        None
    };
    let inner_wrapper = !final_cleanup;
    if host == Host::Windows {
        let name = request_outer
            .as_deref()
            .context("The finished request is outside its setup recovery folder")?;
        ensure!(
            name.to_str().and_then(|name| name_parts(host, name)) == Some(false),
            "finished recovery folder name is invalid"
        );
        let directory = open_dir(&parent, name)?;
        let bytes = airk_ipc::private_record::read_private_at(&directory, OUTCOME, MAX_MARKER)?
            .context("setup completion record missing")?;
        ensure!(
            marker(&bytes)? == active.operation_sha256,
            "the setup completion record names another operation"
        );
    }
    let fallback = kept_custody(pointer, active)?;
    let mut notices = Vec::new();
    let current = if inner_wrapper {
        image_outer
            .as_ref()
            .filter(|name| Some(*name) != request_outer.as_ref())
    } else if host == Host::Windows {
        request_outer.as_ref()
    } else {
        image_outer.as_ref().or(request_outer.as_ref())
    };
    let transient = host != Host::Windows && image_outer.is_some() && image_outer != request_outer;
    let mut current_name = None;
    for name in candidates {
        let path = base.join(&name);
        if host == Host::Windows && windows_cleanup_stage(&name) {
            if let Err(notice) = sweep_windows_stage(&parent, &name, &path) {
                notices.push(notice);
            }
            continue;
        }
        if !matches_prefix(host, &name) {
            continue;
        }
        if Some(&name) == relay.as_ref() || (inner_wrapper && Some(&name) != current) {
            continue;
        }
        if !fallback.is_empty()
            && parent
                .open_child(&name)
                .and_then(|folder| folder.identity())
                .is_ok_and(|id| fallback.contains(&id))
        {
            notices.push(Notice::keep(path, None, "Setup kept this folder because an uninstall that kept indexes and settings still needs its list of installed files."));
            continue;
        }
        if Some(&name) == current {
            current_name = Some(name);
            continue;
        }
        if let Err(mut notice) =
            sweep_one(host, &parent, &name, &path, active, SweepTarget::Earlier)
        {
            if host != Host::Windows && notice.may_need_receipt {
                notice.may_need_receipt =
                    recovery_needs_receipt(host, &parent, &name, &path, &active.operation)
                        .unwrap_or(true);
            }
            notices.push(notice);
        }
    }
    let mut durable_report = None;
    if let Some(name) = current_name {
        let path = base.join(&name);
        let pending = notices.iter().any(|notice| notice.retry);
        let preserve_report = match sweep_one(
            host,
            &parent,
            &name,
            &path,
            active,
            SweepTarget::Current {
                leased_inner: transient,
                keep_report: pending,
            },
        ) {
            Ok(()) => pending,
            Err(mut notice) => {
                let retry = notice.retry;
                if host != Host::Windows && notice.may_need_receipt {
                    notice.may_need_receipt =
                        recovery_needs_receipt(host, &parent, &name, &path, &active.operation)
                            .unwrap_or(true);
                }
                notices.push(notice);
                retry
            }
        };
        if preserve_report && Some(&name) == request_outer.as_ref() {
            durable_report = Some(request_directory);
        }
    }
    let kept_recovery = host != Host::Windows
        && (durable_report.is_some() || notices.iter().any(|notice| notice.may_need_receipt));
    let mut existing = leftovers.to_vec();
    if final_cleanup && super::plan::purges(active.operation.kind, &active.operation.options) {
        if let Err(error) = retire_records(pointer, active, kept_recovery, &mut notices) {
            notices.push(Notice::keep(
                pointer.with_file_name(transaction::ACTIVE_FILE),
                None,
                format!(
                    "Setup kept its records because it could not finish deleting them. ({error:#})"
                ),
            ));
            if active.operation.requested_by == "airkctl"
                && let Err(error) = records::retire_present_kit_image(pointer, active)
            {
                let kit = pointer
                    .with_file_name("removal-operations")
                    .join(format!("airk-setup-{}", active.operation.operation_id))
                    .join("recovery-program");
                notices.push(Notice::keep(
                    kit,
                    None,
                    format!("Setup kept its saved removal program. ({error:#})"),
                ));
            }
        }
        existing.retain(|row| {
            row.reason != super::leftovers::SETUP_AUTHORITY
                && (Path::new(&row.item)
                    != Path::new(&active.operation.locations.state).join("setup")
                    || Path::new(&row.item).exists())
        });
        let authority = pointer.parent().context("installation authority missing")?;
        for lock in ["install.lock", "wrapper.lock"] {
            let path = authority.join(lock);
            if path.exists() {
                notices.push(Notice::keep(path, None, "Setup keeps this small file so that two setups cannot run at the same time. It does no harm."));
            }
        }
    }
    if final_cleanup
        && host != Host::Windows
        && super::plan::removes(active.operation.kind)
        && !super::plan::purges(active.operation.kind, &active.operation.options)
        && let Some(notice) = super::removal_copies::prune(pointer, &active.operation)?
    {
        existing.push(notice);
    }
    report(
        durable_report,
        notice_folder,
        &active.operation,
        &existing,
        &notices,
    );
    Ok(())
}

fn running_relay(
    parent: &OpenedDirectory,
    candidates: &[OsString],
    source: Option<&OsStr>,
) -> Option<OsString> {
    let source = Path::new(source?);
    if source.file_name() != Some(OsStr::new("headless-setup.exe")) {
        return None;
    }
    let root = source.parent()?;
    let name = recovery_ancestor(Host::Windows, parent, candidates, root).ok()??;
    let exact = open_dir(parent, &name).ok()?;
    if exact.identity().ok()? == observed_directory(root).ok()?.identity().ok()? {
        Some(name)
    } else {
        None
    }
}

fn same_state(left: &SetupOperation, right: &SetupOperation) -> bool {
    let (left, right) = (&left.locations.state, &right.locations.state);
    left == right
        || matches!(
            (observed_directory(Path::new(left)).and_then(|dir| Ok(dir.identity()?)),
             observed_directory(Path::new(right)).and_then(|dir| Ok(dir.identity()?))),
            (Ok(left), Ok(right)) if left == right
        )
}

/// Check proof paths independently of the deletion inventory. An unrelated
/// file can keep this folder without keeping receipts for another installation.
fn recovery_needs_receipt(
    host: Host,
    parent: &OpenedDirectory,
    name: &OsStr,
    path: &Path,
    current: &SetupOperation,
) -> Result<bool> {
    use airk_ipc::private_record::read_private_at;

    let root = open_dir(parent, name)?;
    for name in root.entry_names(MAX_ENTRIES)? {
        if names::directory(
            host,
            Layout::Root,
            Path::new(&name),
            name.to_str().unwrap_or_default(),
            false,
        ) != Some(Layout::Operation)
        {
            continue;
        }
        if root.entry_kind(&name)? == EntryKind::File {
            continue;
        }
        let directory = open_dir(&root, &name)?;
        let retained = match directory.entry_kind(OsStr::new("retained-replacement")) {
            Err(error) if error.kind() == io::ErrorKind::NotFound => None,
            Ok(EntryKind::Directory) => {
                Some(open_dir(&directory, OsStr::new("retained-replacement"))?)
            }
            Ok(_) => return Ok(true),
            Err(error) => return Err(error.into()),
        };
        for folder in std::iter::once(&directory).chain(retained.as_ref()) {
            for known in [REQUEST, "operation.json"] {
                let Some(raw) = read_private_at(folder, known, MAX_SETUP_OPERATION_BYTES)? else {
                    continue;
                };
                let operation = decode_request(&raw)?;
                if !same_state(&operation, current) {
                    continue;
                }
                let failed = receipt(path, &operation)?.is_some_and(|receipt| {
                    receipt.operation_id == operation.operation_id
                        && receipt.operation_sha256 == files::digest_bytes(&raw)
                        && receipt.kind == operation.kind
                        && receipt.expires_unix_ms == operation.expires_unix_ms
                        && receipt.closed
                        && receipt.failure.is_some()
                });
                if !failed {
                    return Ok(true);
                }
            }
        }
    }
    Ok(false)
}

fn sweep_windows_stage(
    parent: &OpenedDirectory,
    name: &OsStr,
    path: &Path,
) -> std::result::Result<(), Notice> {
    let snapshot = match scan(Host::Windows, parent, name, path, false) {
        Ok(snapshot) => snapshot,
        Err(notice) if notice.busy => return Ok(()),
        Err(notice) => return Err(notice.without_receipt()),
    };
    let remove = || -> Result<()> {
        let directory = open_dir(parent, name)?;
        ensure!(
            directory.identity()? == snapshot.root,
            "cleanup program folder changed after inspection"
        );
        // Inno pins the image before handing off its lease. Removing the one
        // verified file fails while either Inno or a running image holds it.
        if let Some(image) = snapshot.items.first() {
            remove_file(&directory, OsStr::new("airk-setup.exe"), image.object)?;
        }
        drop(directory);
        remove_dir(parent, name, snapshot.root)
    };
    match remove() {
        Ok(()) => Ok(()),
        Err(error) if cleanup_stage_busy(&error) => Ok(()),
        Err(error) => Err(Notice::retry(path.to_owned(), None, error).without_receipt()),
    }
}

fn cleanup_stage_busy(error: &anyhow::Error) -> bool {
    error.chain().any(|cause| {
        cause
            .downcast_ref::<io::Error>()
            .is_some_and(|error| is_busy(error) || matches!(error.raw_os_error(), Some(303 | 1224)))
    })
}

enum SweepTarget {
    Earlier,
    Current {
        leased_inner: bool,
        keep_report: bool,
    },
}

fn sweep_one(
    host: Host,
    parent: &OpenedDirectory,
    name: &OsStr,
    path: &Path,
    active: &ActiveSetup,
    target: SweepTarget,
) -> std::result::Result<(), Notice> {
    let (leased_inner, keep_report) = match target {
        SweepTarget::Earlier => (false, false),
        SweepTarget::Current {
            leased_inner,
            keep_report,
        } => (leased_inner, keep_report),
    };
    let Some(retiring) = name.to_str().and_then(|name| name_parts(host, name)) else {
        return Err(Notice::keep(
            path.to_owned(),
            None,
            "Setup kept this item because its name does not match a setup recovery folder.",
        )
        .without_receipt());
    };
    if retiring {
        return retire_checkpoint(host, parent, name, path, None, unsettled_owner(active))
            .map_err(Notice::without_receipt);
    }
    let mut snapshot = scan(host, parent, name, path, false)?;
    let directory = open_dir(parent, name).map_err(|error| {
        Notice::keep(path.to_owned(), Some(snapshot.bytes()), error.to_string())
    })?;
    if host == Host::Windows
        && matches!(target, SweepTarget::Earlier)
        && active.stage == Stage::Settled
        && active.operation.requested_by == "inno"
        && !super::plan::removes(active.operation.kind)
        && record_completed_continuation(&directory, path, &snapshot, active)
            .map_err(|error| Notice::retry(path.to_owned(), Some(snapshot.bytes()), error))?
    {
        let updated = scan(host, parent, name, path, false)?;
        if updated.root != snapshot.root {
            return Err(Notice::keep(
                path.to_owned(),
                None,
                "The recovery folder changed. Setup kept it.",
            ));
        }
        snapshot = updated;
    }
    let proof = if leased_inner {
        // The exact running Unix wrapper image controls this newly created
        // work directory. Its operation lives in the parent's directory and
        // remains available for the parent to publish the result.
        if snapshot.requests().next().is_some()
            || snapshot
                .items
                .iter()
                .any(|item| item.relative.components().count() > 1 && !image(&item.relative))
        {
            return Err(Notice::keep(
                path.to_owned(),
                Some(snapshot.bytes()),
                "Setup kept these files because they may still be needed to complete setup. Check the contents before deleting the folder.",
            ));
        }
        Proof::Transient
    } else {
        let unsettled = unsettled_owner(active);
        finished(host, &directory, path, &snapshot, unsettled).map_err(|error| {
            Notice::keep(path.to_owned(), Some(snapshot.bytes()), format!(
                "Setup could not verify that this setup finished. Keep this folder if you still need to continue that setup. If you do not, you can delete it when no AIRK setup or removal is running. ({error:#})"
            ))
        })?
    };
    drop(directory);
    retire(
        host,
        parent,
        name,
        path,
        snapshot,
        proof,
        keep_report && !leased_inner,
    )
}

fn kept_custody(pointer: &Path, active: &ActiveSetup) -> Result<Vec<ObjectIdentity>> {
    #[cfg(windows)]
    {
        use super::kept;
        use airk_ipc::install_reader::keep_locations;
        let mut records = records::verified_history(pointer, active)?;
        records.push(active.clone());
        let records = kept::newest_by_storage(records);
        ensure!(
            !records.iter().any(|(_, tied)| *tied),
            "setup history has equally recent Keep choices"
        );
        let mut fallback = Vec::new();
        for (candidate, _) in records {
            if keep_locations(&candidate).is_none() {
                continue;
            }
            let operation = &candidate.operation;
            let state = Path::new(&operation.locations.state);
            let program = Path::new(&operation.locations.program);
            if files::absent_or_empty(program)?
                || transaction::find_prior_inventory_in_state(
                    state,
                    operation.payload_inventory_sha256,
                )?
                .is_some()
            {
                continue;
            }
            if let Some((request, _)) = super::inno::retained_request(pointer, operation)? {
                let folder = request
                    .ancestors()
                    .nth(2)
                    .context("kept inventory recovery path missing")?;
                fallback.push(observed_directory(folder)?.identity()?);
            }
        }
        Ok(fallback)
    }
    #[cfg(not(windows))]
    {
        let _ = (pointer, active);
        Ok(Vec::new())
    }
}

fn notice_directory(
    path: &Path,
    locations: &airk_core::install_record::Locations,
) -> Result<OpenedDirectory> {
    ensure!(
        path.is_absolute() && path.file_name() == Some(OsStr::new(NOTICE_FOLDER)),
        "cleanup notice must use the exact private notice folder name"
    );
    let directory = observed_directory(path)?;
    require_private_directory_handle(directory.as_file())?;
    let directory_id = directory.identity()?;
    let ancestor_ids = directory
        .ancestor_files()
        .map(identity)
        .collect::<io::Result<Vec<_>>>()?;
    for (_, location) in super::plan::roles(locations) {
        let root = match std::fs::symlink_metadata(&location) {
            Err(error) if error.kind() == io::ErrorKind::NotFound => continue,
            other => {
                other?;
                observed_directory(&location)?
            }
        };
        let root_id = root.identity()?;
        let roots_above = root
            .ancestor_files()
            .map(identity)
            .collect::<io::Result<Vec<_>>>()?;
        ensure!(
            root_id != directory_id
                && !ancestor_ids.contains(&root_id)
                && !roots_above.contains(&directory_id),
            "cleanup notice overlaps an installation location"
        );
    }
    ensure!(
        !path.canonicalize()?.ancestors().any(|part| {
            let Some(name) = part.file_name() else {
                return false;
            };
            let name = name.to_string_lossy().to_ascii_lowercase();
            matches_prefix(Host::Windows, OsStr::new(&name))
                || windows_cleanup_stage(OsStr::new(&name))
        }),
        "cleanup notice is inside recovery or the cleanup program folder"
    );
    Ok(directory)
}

fn report(
    request_directory: Option<&Path>,
    notice_folder: Option<&Path>,
    operation: &SetupOperation,
    existing: &[super::Leftover],
    notices: &[Notice],
) {
    use std::fmt::Write as _;
    if existing.is_empty() && notices.is_empty() {
        return;
    }
    let mut report = String::new();
    for item in notices.iter().filter(|item| item.retry) {
        let _ = writeln!(report, "{}", item.text());
    }
    for item in existing {
        let _ = writeln!(
            report,
            "{}: {}",
            super::display_path(Path::new(&item.item)),
            super::kept::display_index_reason(&item.reason)
        );
        let _ = writeln!(
            report,
            "  restarts_old_service: {}",
            item.restarts_old_service
        );
    }
    for item in notices.iter().filter(|item| !item.retry) {
        let _ = writeln!(report, "{}", item.text());
    }
    // A protected or unexpected item is reported without retaining the
    // current recovery folder just to keep a copy of the report.
    let lasting_report = request_directory.and_then(|path| {
        let directory = OpenedDirectory::open(path).ok()?;
        require_private_directory_handle(directory.as_file()).ok()?;
        airk_ipc::private_record::write_owner_at(
            &directory,
            "leftovers.txt",
            report.as_bytes(),
            report.len(),
            true,
        )
        .ok()?;
        Some(path.join("leftovers.txt"))
    });
    if request_directory.is_some() && lasting_report.is_none() {
        report.push_str("Setup could not save the full report beside the retained request.\n");
    }
    if let Some(path) = notice_folder {
        let write = || -> Result<()> {
            ensure!(
                Host::current() == Host::Windows,
                "unsupported cleanup notice path"
            );
            let directory = notice_directory(path, &operation.locations)?;
            // Report files are always new in this private Inno directory.
            let rows = existing.len() + notices.len();
            let mut summary = String::new();
            let mut shown = 0;
            for line in report.lines() {
                let line = line.chars().take(550).collect::<String>();
                // Leave room for the final reply and path in Inno's bounded memo.
                if summary.len() + line.len() > 6000 || shown == 28 {
                    break;
                }
                let _ = writeln!(summary, "{line}");
                shown += 1;
            }
            if report.lines().count() > shown {
                let _ = writeln!(
                    summary,
                    "More items are listed in the full report ({rows} items total)."
                );
            }
            if let Some(report_path) = &lasting_report {
                let _ = writeln!(
                    summary,
                    "Full details: {}",
                    super::display_path(report_path)
                );
            } else {
                let _ = writeln!(
                    summary,
                    "The full list is available while this window is open."
                );
            }
            airk_ipc::private_record::write_owner_at(
                &directory,
                "leftovers.txt",
                report.as_bytes(),
                report.len(),
                false,
            )?;
            airk_ipc::private_record::write_owner_at(
                &directory,
                "leftovers-summary.txt",
                summary.as_bytes(),
                summary.len(),
                false,
            )?;
            Ok(())
        };
        if let Err(error) = write() {
            warn(format_args!(
                "AIRK could not write the temporary cleanup report. {error:#}\n"
            ));
        }
    }
    warn(format_args!("{report}"));
}

pub(super) fn warn(text: std::fmt::Arguments<'_>) {
    use std::io::Write as _;
    let _ = std::io::stderr().lock().write_fmt(text);
}

mod records;
pub(super) use records::retire_records;

#[cfg(test)]
mod tests;
