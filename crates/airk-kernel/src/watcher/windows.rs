// SPDX-License-Identifier: Apache-2.0
//! Windows directory watching that reports every interval in which notices can
//! have been lost.
//!
//! Windows refuses to rename or move a folder while anything below it is open,
//! whatever that handle shares. The adapter therefore keeps one folder of a tree
//! open and lets Windows report everything below it. Every other folder that a
//! caller registers inside that tree joins it without a handle of its own, and
//! only the entries of registered folders reach the callback.
//!
//! One thread owns every watch and one completion port. It reports lost
//! notices as a `notify` event for which `need_rescan()` is true. A folder that
//! cannot be watched is an error of the call and no event. A failure of the
//! adapter itself is terminal: every later call returns it, and only another
//! watcher recovers. A process whose adapters left too much memory behind gets
//! no other one until it is restarted.
use super::{comparison_path, short_name};
use airk_ingest::root_identity::RootIdentity;
use notify::{
    Config, Event, EventHandler, EventKind, RecursiveMode, Watcher, WatcherKind,
    event::{CreateKind, Flag, ModifyKind, RemoveKind, RenameMode},
};
use std::{
    collections::HashMap,
    ffi::OsString,
    fmt,
    fs::{self, File, OpenOptions},
    io, mem,
    os::windows::{
        ffi::{OsStrExt, OsStringExt},
        fs::{MetadataExt, OpenOptionsExt},
        io::{AsRawHandle, FromRawHandle, OwnedHandle},
    },
    path::{Component, Path, PathBuf},
    ptr, slice,
    sync::{
        Arc, OnceLock,
        atomic::{AtomicBool, AtomicUsize, Ordering},
        mpsc::{self, Receiver, SyncSender},
    },
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};
use windows_sys::Win32::{
    Foundation::{
        ERROR_ACCESS_DENIED, ERROR_DELETE_PENDING, ERROR_NOTIFY_ENUM_DIR, ERROR_SUCCESS,
        INVALID_HANDLE_VALUE, WAIT_TIMEOUT,
    },
    Storage::FileSystem::{
        FILE_ACTION_ADDED, FILE_ACTION_MODIFIED, FILE_ACTION_REMOVED, FILE_ACTION_RENAMED_NEW_NAME,
        FILE_ACTION_RENAMED_OLD_NAME, FILE_ATTRIBUTE_DIRECTORY, FILE_ATTRIBUTE_REPARSE_POINT,
        FILE_FLAG_BACKUP_SEMANTICS, FILE_FLAG_OPEN_REPARSE_POINT, FILE_FLAG_OVERLAPPED,
        FILE_LIST_DIRECTORY, FILE_NAME_NORMALIZED, FILE_NOTIFY_CHANGE_ATTRIBUTES,
        FILE_NOTIFY_CHANGE_CREATION, FILE_NOTIFY_CHANGE_DIR_NAME, FILE_NOTIFY_CHANGE_FILE_NAME,
        FILE_NOTIFY_CHANGE_LAST_WRITE, FILE_NOTIFY_CHANGE_SECURITY, FILE_NOTIFY_CHANGE_SIZE,
        FILE_NOTIFY_INFORMATION, FILE_READ_ATTRIBUTES, FILE_SHARE_DELETE, FILE_SHARE_READ,
        FILE_SHARE_WRITE, GetDriveTypeW, GetFinalPathNameByHandleW, GetVolumePathNameW,
        ReadDirectoryChangesW, VOLUME_NAME_DOS,
    },
    System::{
        IO::{
            CancelIoEx, CreateIoCompletionPort, GetQueuedCompletionStatus, OVERLAPPED,
            PostQueuedCompletionStatus,
        },
        WindowsProgramming::DRIVE_FIXED,
    },
};

/// Result buffer of one watch, and what Windows keeps between two reads.
const BUFFER_BYTES: usize = 16 * 1024;
/// Watches in use and canceled watches, counted together until the last
/// completion of each. This bounds the result buffers to 512 MiB. That counts
/// nothing else: each request has some 56 bytes besides its buffer, and Windows
/// keeps a buffer of the same size for each open folder, outside the heap.
const MAX_WATCHES: usize = airk_core::service_watch::MAX_WATCH_DIRECTORIES as usize;
/// How long the thread sleeps if nothing wakes it. Requests and completions do,
/// so this only bounds the delay if Windows could not queue a wake.
const IDLE_WAIT_MS: u32 = 5_000;
/// How long the ending thread waits for all its canceled reads together.
const SETTLE_LIMIT: Duration = Duration::from_secs(5);
/// Adapters that may end with unsettled reads in one process. Each of them can
/// leave the result buffers of `MAX_WATCHES` behind.
const MAX_ABANDONED: usize = 3;
/// How many did. It never goes down, because only the end of the process frees
/// that memory.
pub(crate) static ABANDONED: AtomicUsize = AtomicUsize::new(0);
/// Completion key of a wake and of a mark. Watches use the keys above it.
const WAKE: usize = 0;
/// How often a mark passes through the port, whose packets leave it in the order
/// in which they came. A mark certifies only the completions that were queued
/// before it: they have reached the callback once the thread takes it. Each of
/// them armed the next read of its folder, and Windows may have kept changes
/// for that read. On a local fixed volume such a read completes before
/// `ReadDirectoryChangesW` returns, so its completion is queued before the
/// thread posts the second pass: the file system completes a notify request at
/// once when changes are pending (see `FsRtlNotifyFilterChangeDirectory`,
/// <https://msdn.microsoft.com/library/windows/hardware/ff547010>), and a
/// request that succeeds at once still queues its completion unless the handle
/// skips that (see `SetFileCompletionNotificationModes`,
/// <https://learn.microsoft.com/windows/win32/api/winbase/nf-winbase-setfilecompletionnotificationmodes>).
/// That order rests on this documentation, not on a guarantee for every filter
/// or provider on a local disk; the Windows phase checks measure it on NTFS and
/// ReFS. The answer is yes only if no read completed and none was armed between
/// the first and the last pass, and every covered folder is on a local fixed
/// volume.
/// A network redirector completes notify requests on its own schedule, so a
/// folder there never counts as caught up.
const MARK_PASSES: u32 = 2;
/// How many marks one question sends while reads keep completing. A build that
/// writes into an unregistered folder of a watched tree completes reads too, and
/// one mark can always fall between two of them.
const MARK_TRIES: usize = 16;
/// Requests waiting for the thread, which takes at most one after each packet.
const COMMANDS: usize = 64;
const RECORD_HEADER_BYTES: usize = mem::offset_of!(FILE_NOTIFY_INFORMATION, FileName);
const CHANGES: u32 = FILE_NOTIFY_CHANGE_FILE_NAME
    | FILE_NOTIFY_CHANGE_DIR_NAME
    | FILE_NOTIFY_CHANGE_ATTRIBUTES
    | FILE_NOTIFY_CHANGE_SIZE
    | FILE_NOTIFY_CHANGE_LAST_WRITE
    | FILE_NOTIFY_CHANGE_CREATION
    | FILE_NOTIFY_CHANGE_SECURITY;

/// Why notices can be missing. The text travels in the event's `info`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Loss {
    /// Success without a single byte: Windows discarded a full buffer.
    Discarded,
    /// `ERROR_NOTIFY_ENUM_DIR`.
    MustEnumerate,
    /// A record that does not fit the buffer it arrived in.
    Unreadable,
    /// The watch is over: an unexpected completion error, or no new read.
    Ended(u32),
    /// The caller asked for this path again after another
    /// folder took its place, or for a folder above it. Unread notices of the
    /// earlier watch are dropped.
    Replaced,
    /// A folder that nobody registered, but which leads to a registered one, came
    /// or went, or a short name hides which folder a change belongs to.
    Unplaced,
}
impl fmt::Display for Loss {
    fn fmt(&self, output: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Discarded => output.write_str("notices discarded"),
            Self::MustEnumerate => output.write_str("notices not recorded"),
            Self::Unreadable => output.write_str("notice record unreadable"),
            Self::Ended(code) => write!(output, "watch ended, Windows error {code}"),
            Self::Replaced => output.write_str("watch replaced"),
            Self::Unplaced => output.write_str("change without a known folder"),
        }
    }
}

#[derive(Debug, PartialEq, Eq)]
struct Change {
    kind: EventKind,
    /// Relative to the watched folder.
    name: PathBuf,
}

#[derive(Debug, Default, PartialEq, Eq)]
struct Decoded {
    changes: Vec<Change>,
    loss: Option<Loss>,
}

/// Interpret one completed `ReadDirectoryChangesW` call: its whole buffer, the
/// number of bytes that Windows claims to have written there, and the result
/// code. Every byte is checked; no record is trusted to be whole.
fn decode(buffer: &[u8], written: u32, code: u32) -> Decoded {
    let mut decoded = Decoded::default();
    decoded.loss = match code {
        ERROR_SUCCESS if written == 0 => Some(Loss::Discarded),
        ERROR_SUCCESS => {
            // A count beyond the buffer leaves nothing to read, so it is a loss.
            let mut rest = buffer.get(..written as usize).unwrap_or_default();
            loop {
                let Some((change, next)) = record(rest) else {
                    break Some(Loss::Unreadable);
                };
                decoded.changes.push(change);
                if next == 0 {
                    break None;
                }
                rest = &rest[next..];
            }
        }
        ERROR_NOTIFY_ENUM_DIR => Some(Loss::MustEnumerate),
        code => Some(Loss::Ended(code)),
    };
    decoded
}

/// Read the record at the start of `bytes`, and the offset of the next one, or
/// zero after the last. The offset is checked to lie inside `bytes`.
fn record(bytes: &[u8]) -> Option<(Change, usize)> {
    let field = |at: usize| {
        let value = bytes.get(at..at + 4)?.try_into().ok()?;
        Some(u32::from_ne_bytes(value))
    };
    let next = field(mem::offset_of!(FILE_NOTIFY_INFORMATION, NextEntryOffset))? as usize;
    let action = field(mem::offset_of!(FILE_NOTIFY_INFORMATION, Action))?;
    let length = field(mem::offset_of!(FILE_NOTIFY_INFORMATION, FileNameLength))? as usize;
    let end = RECORD_HEADER_BYTES.checked_add(length)?;
    let (name, []) = bytes.get(RECORD_HEADER_BYTES..end)?.as_chunks::<2>() else {
        return None;
    };
    if next != 0 && (next < end || next >= bytes.len() || !next.is_multiple_of(4)) {
        return None;
    }
    let name = name
        .iter()
        .map(|unit| u16::from_ne_bytes(*unit))
        .collect::<Vec<_>>();
    let kind = match action {
        FILE_ACTION_ADDED => EventKind::Create(CreateKind::Any),
        FILE_ACTION_REMOVED => EventKind::Remove(RemoveKind::Any),
        FILE_ACTION_MODIFIED => EventKind::Modify(ModifyKind::Any),
        FILE_ACTION_RENAMED_OLD_NAME => EventKind::Modify(ModifyKind::Name(RenameMode::From)),
        FILE_ACTION_RENAMED_NEW_NAME => EventKind::Modify(ModifyKind::Name(RenameMode::To)),
        // The path did change, in a way this version does not know.
        _ => EventKind::Any,
    };
    let path = PathBuf::from(OsString::from_wide(&name));
    // Only a path that stays below the watched folder may be joined to it.
    let below = path
        .components()
        .all(|component| matches!(component, Component::Normal(_)));
    if name.is_empty() || name.contains(&0) || !below {
        return None;
    }
    Some((Change { kind, name: path }, next))
}

fn last_error() -> u32 {
    error_code(&io::Error::last_os_error())
}
/// Windows codes are unsigned; `io::Error` keeps the same bits in an `i32`.
fn error_code(error: &io::Error) -> u32 {
    error.raw_os_error().unwrap_or_default().cast_unsigned()
}

fn open_port() -> io::Result<OwnedHandle> {
    // SAFETY: the call takes no memory. The invalid handle and null port ask for
    // a new port that belongs to no file.
    let port = unsafe { CreateIoCompletionPort(INVALID_HANDLE_VALUE, ptr::null_mut(), 0, 1) };
    if port.is_null() {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: the call succeeded, so this is an open handle that nothing else
    // owns. The returned value closes it.
    Ok(unsafe { OwnedHandle::from_raw_handle(port) })
}

/// Put a wake into the port, or a mark on this pass. A mark has a pass above zero.
fn post(port: &OwnedHandle, pass: u32) -> io::Result<()> {
    // SAFETY: the port is open and borrowed. The call passes no memory: the null
    // pointer says that this is no read.
    if unsafe { PostQueuedCompletionStatus(port.as_raw_handle(), pass, WAKE, ptr::null()) } == 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}

/// One completed read.
struct Completion {
    key: usize,
    /// The request that Windows names. It is compared and never followed.
    request: *const OVERLAPPED,
    bytes: u32,
    code: u32,
}
enum Packet {
    Read(Completion),
    Wake,
    /// A mark on this pass.
    Mark(u32),
    /// The wait expired.
    Idle,
}
fn next_packet(port: &OwnedHandle, wait_ms: u32) -> io::Result<Packet> {
    let (mut bytes, mut key, mut request) = (0, WAKE, ptr::null_mut());
    // SAFETY: `port` is open for the whole call because it is borrowed. The three
    // outputs are locals that the call writes before it returns.
    let succeeded = unsafe {
        GetQueuedCompletionStatus(
            port.as_raw_handle(),
            &mut bytes,
            &mut key,
            &mut request,
            wait_ms,
        )
    } != 0;
    let code = if succeeded {
        ERROR_SUCCESS
    } else {
        last_error()
    };
    if !request.is_null() {
        return Ok(Packet::Read(Completion {
            key,
            request,
            bytes,
            code,
        }));
    }
    match code {
        ERROR_SUCCESS if bytes == 0 => Ok(Packet::Wake),
        ERROR_SUCCESS => Ok(Packet::Mark(bytes)),
        WAIT_TIMEOUT => Ok(Packet::Idle),
        code => Err(io::Error::from_raw_os_error(code.cast_signed())),
    }
}

/// Open the folder that `path` itself names. A file, a link, and a path that
/// leads elsewhere through a link above its last component are refused.
fn open_folder(path: &Path) -> io::Result<File> {
    let refused = |reason| Err(io::Error::new(io::ErrorKind::InvalidInput, reason));
    // The standard library also opens paths beyond 260 characters.
    let folder = OpenOptions::new()
        .access_mode(FILE_LIST_DIRECTORY | FILE_READ_ATTRIBUTES)
        .share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE)
        .custom_flags(
            FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OVERLAPPED | FILE_FLAG_OPEN_REPARSE_POINT,
        )
        .open(path)?;
    let attributes = folder.metadata()?.file_attributes();
    if attributes & FILE_ATTRIBUTE_REPARSE_POINT != 0 {
        return refused("the path to watch is a link");
    }
    if attributes & FILE_ATTRIBUTE_DIRECTORY == 0 {
        return refused("the path to watch is not a folder");
    }
    if !same_path(&final_path(&folder)?, path) {
        return refused("the path to watch leads to another folder");
    }
    Ok(folder)
}

/// The path that Windows gives an open folder, with every link resolved.
fn final_path(folder: &File) -> io::Result<PathBuf> {
    let mut path = vec![0_u16; 512];
    loop {
        // SAFETY: the folder is open and borrowed. `path` is a local buffer of the
        // stated number of units, and the call writes no more than that.
        let length = unsafe {
            GetFinalPathNameByHandleW(
                folder.as_raw_handle(),
                path.as_mut_ptr(),
                path.len() as u32,
                FILE_NAME_NORMALIZED | VOLUME_NAME_DOS,
            )
        } as usize;
        if length == 0 {
            return Err(io::Error::last_os_error());
        }
        if let Some(path) = path.get(..length) {
            return Ok(OsString::from_wide(path).into());
        }
        // The result is the needed size, with the closing zero.
        path.resize(length, 0);
    }
}
/// Whether a folder's final path is the one that was asked for. Only the prefix
/// may differ. Case counts, because Windows can make a folder case-sensitive, and
/// the caller passes the canonical spelling: the registered root, which is
/// stored that way, and below it the names that Windows listed.
fn same_path(left: &Path, right: &Path) -> bool {
    plain(left) == plain(right)
}
fn plain(path: &Path) -> PathBuf {
    let units = path.as_os_str().encode_wide().collect::<Vec<_>>();
    let after = |prefix: &str| {
        let prefix = prefix.encode_utf16().collect::<Vec<_>>();
        units
            .strip_prefix(prefix.as_slice())
            .map(OsString::from_wide)
    };
    if let Some(share) = after(r"\\?\UNC\") {
        let mut path = OsString::from(r"\\");
        path.push(share);
        path.into()
    } else {
        after(r"\\?\").map_or_else(|| path.into(), PathBuf::from)
    }
}

/// Whether a folder's final path lies on a local fixed volume: the volume that
/// holds the path itself, which may be mounted in a folder of another drive. A
/// network path, a path whose volume Windows cannot name, and any other kind of
/// volume are not.
fn fixed_volume(path: &Path) -> bool {
    on_fixed_volume(path, mount_root, drive_type)
}
/// `fixed_volume` with the two lookups given, so that a test can mount a volume.
fn on_fixed_volume(
    path: &Path,
    mount_root: impl FnOnce(&[u16]) -> Option<Vec<u16>>,
    drive_type: impl FnOnce(&[u16]) -> u32,
) -> bool {
    let network = plain(path)
        .as_os_str()
        .encode_wide()
        .take(2)
        .eq([u16::from(b'\\'); 2]);
    let name = path
        .as_os_str()
        .encode_wide()
        .chain(Some(0))
        .collect::<Vec<_>>();
    !network && mount_root(&name).is_some_and(|root| drive_type(&root) == DRIVE_FIXED)
}
/// The root of the volume that holds a zero-terminated path, zero-terminated:
/// the folder where it is mounted, or its drive. `None` if Windows cannot say.
fn mount_root(name: &[u16]) -> Option<Vec<u16>> {
    // The root is the start of the path, with at most a separator added.
    let mut root = vec![0_u16; name.len() + 1];
    let length = u32::try_from(root.len()).ok()?;
    // SAFETY: `name` is the caller's zero-terminated string, borrowed for the
    // call, which only reads it. `root` is a local buffer of `length` units that
    // outlives the call, which writes no more than that.
    let found = unsafe { GetVolumePathNameW(name.as_ptr(), root.as_mut_ptr(), length) };
    let end = root.iter().position(|unit| *unit == 0)?;
    root.truncate(end + 1);
    (found != 0 && end > 0).then_some(root)
}
/// The mount root for a normalized final path. Using the open folder's
/// spelling keeps drive prefixes and mount directory names consistent.
fn volume_of(final_name: &Path) -> Option<Vec<u16>> {
    let name = final_name.as_os_str().encode_wide().chain(Some(0));
    mount_root(&name.collect::<Vec<_>>())
}
/// What kind of volume a zero-terminated root names.
fn drive_type(root: &[u16]) -> u32 {
    if root.last() != Some(&0) {
        return 0;
    }
    // SAFETY: `root` is the caller's zero-terminated string, borrowed for the
    // call, which only reads it.
    unsafe { GetDriveTypeW(root.as_ptr()) }
}

/// Which folder this is, read from the handle itself and so whatever its earlier
/// path names by now. `None` if Windows cannot say; the folder can still be
/// watched, but nothing can be claimed for it.
fn identity_of(folder: &File) -> Option<RootIdentity> {
    RootIdentity::of_opened(folder, &final_path(folder).ok()?).ok()
}
/// Whether two answers name one folder. Two unknown ones prove nothing.
fn same_folder(earlier: Option<&RootIdentity>, now: Option<&RootIdentity>) -> bool {
    earlier
        .zip(now)
        .is_some_and(|(earlier, now)| earlier.same(now))
}

/// The registered folders of one watched tree, by their path below its top. The
/// key ignores case, because a file system may report another spelling than the
/// walk found. In a case-sensitive folder one key can so mean several folders.
#[derive(Default)]
struct Folders {
    covered: HashMap<PathBuf, Vec<Arc<Path>>>,
    /// Ancestors of registered folders, with the number of folders each leads to.
    leading: HashMap<PathBuf, usize>,
}
impl Folders {
    fn find(&self, below: &Path) -> Option<&Arc<Path>> {
        let alike = self.covered.get(&comparison_path(below))?;
        let exact = alike.iter().find(|folder| folder.ends_with(below));
        exact.or_else(|| alike.first())
    }
    fn add(&mut self, below: &Path, folder: Arc<Path>) {
        for above in below.ancestors().skip(1) {
            *self.leading.entry(comparison_path(above)).or_default() += 1;
        }
        let alike = self.covered.entry(comparison_path(below)).or_default();
        alike.push(folder);
    }
    fn remove(&mut self, below: &Path, folder: &Path) {
        for above in below.ancestors().skip(1).map(comparison_path) {
            if let Some(count) = self.leading.get_mut(&above) {
                *count -= 1;
                if *count == 0 {
                    self.leading.remove(&above);
                }
            }
        }
        let key = comparison_path(below);
        if let Some(alike) = self.covered.get_mut(&key) {
            alike.retain(|known| **known != *folder);
            if alike.is_empty() {
                self.covered.remove(&key);
            }
        }
    }
    fn take(&mut self) -> impl Iterator<Item = Arc<Path>> + use<> {
        self.leading.clear();
        mem::take(&mut self.covered).into_values().flatten()
    }
}

/// Where a reported change belongs.
enum Place {
    /// This path, below a registered folder and in its spelling.
    At(PathBuf),
    /// In a folder that nobody registered.
    Unregistered,
    Unknown,
}

/// The memory that Windows writes while a read is pending.
struct Request {
    overlapped: OVERLAPPED,
    /// `u32` elements, because Windows requires this alignment.
    buffer: Vec<u32>,
}

/// One watched tree with the handle of its top and its single read request.
struct Watch {
    /// The top of the tree, in the spelling under which it was registered.
    path: Arc<Path>,
    folders: Folders,
    /// Open until the last completion, so that a canceled read keeps its handle.
    folder: File,
    /// Owned by this value and freed in `drop`. It is a raw pointer so that no
    /// Rust reference to the memory exists while Windows may write to it.
    request: *mut Request,
    /// From a successful `arm` until its completion leaves the port. Windows may
    /// use `request` during this time, and only then.
    pending: bool,
    /// The caller gave this watch up. Only its last completion is awaited.
    retired: bool,
    /// The folder is on a local fixed volume, so a mark can certify it.
    fixed: bool,
    /// The root of the volume. Windows reports nothing from another one that is
    /// mounted inside the tree.
    volume: Option<Vec<u16>>,
}
impl Watch {
    fn start(path: &Path, folder: File, port: &OwnedHandle, key: usize) -> io::Result<Self> {
        // SAFETY: both handles are open and borrowed for the whole call. The port
        // keeps `key` as a number, not as a pointer.
        let bound =
            unsafe { CreateIoCompletionPort(folder.as_raw_handle(), port.as_raw_handle(), key, 0) };
        if bound.is_null() {
            return Err(io::Error::last_os_error());
        }
        let place = final_path(&folder).ok();
        let fixed = place.as_deref().is_some_and(fixed_volume);
        let mut watch = Self {
            path: path.into(),
            folders: Folders::default(),
            folder,
            request: Box::into_raw(Box::new(Request {
                overlapped: OVERLAPPED::default(),
                buffer: vec![0; BUFFER_BYTES / mem::size_of::<u32>()],
            })),
            pending: false,
            retired: false,
            fixed,
            volume: place.as_deref().and_then(volume_of),
        };
        watch.arm()?;
        Ok(watch)
    }
    /// The path of a folder below the top of this tree.
    fn below(&self, path: &Path) -> Option<PathBuf> {
        let below = plain(path);
        below
            .strip_prefix(plain(&self.path))
            .ok()
            .map(Path::to_path_buf)
    }
    /// Whether the open folder still has the path under which it was registered.
    fn in_place(&self) -> bool {
        final_path(&self.folder).is_ok_and(|now| same_path(&now, &self.path))
    }
    /// Find the registered folder that a change belongs to.
    fn place(&self, change: &Change) -> Place {
        let name = &change.name;
        let (Some(parent), Some(last)) = (name.parent(), name.file_name()) else {
            return Place::Unknown;
        };
        let leading = &self.folders.leading;
        let moved = !matches!(change.kind, EventKind::Modify(ModifyKind::Any));
        if moved
            && leading.contains_key(&comparison_path(name))
            && self.folders.find(name).is_none()
        {
            // This unregistered folder leads to other registrations, even if
            // its own parent belongs to a project.
            return Place::Unknown;
        }
        if let Some(folder) = self.folders.find(parent) {
            return Place::At(folder.join(last));
        }
        // A registered folder inside one that nobody registered.
        if let Some(folder) = self.folders.find(name) {
            return Place::At(folder.to_path_buf());
        }
        let short = |name: &Component| short_name(Path::new(name));
        if let Some(at) = parent.components().position(|name| short(&name)) {
            let resolved = self.path.join(parent).canonicalize();
            let found = resolved.ok().and_then(|parent| self.below(&parent));
            return match found {
                Some(parent) => self
                    .folders
                    .find(&parent)
                    .map_or(Place::Unregistered, |folder| Place::At(folder.join(last))),
                // A vanished short name can hide a registered folder under a
                // known registration or a path leading to one.
                None => {
                    let known = parent.components().take(at).collect::<PathBuf>();
                    if self.folders.find(&known).is_some()
                        || leading.contains_key(&comparison_path(&known))
                    {
                        Place::Unknown
                    } else {
                        Place::Unregistered
                    }
                }
            };
        }
        if moved && !leading.is_empty() && short_name(name) {
            return Place::Unknown;
        }
        Place::Unregistered
    }
    /// Ask for the next changes. Windows collects changes for an open handle
    /// between two reads, so a late call loses nothing until that memory is full.
    fn arm(&mut self) -> io::Result<()> {
        if self.pending {
            return Err(io::ErrorKind::ResourceBusy.into());
        }
        // SAFETY: `request` is the live allocation that this value owns. No read
        // is pending, so this exclusive borrow is the only use of it. The borrow
        // ends before the pointers taken from it are used.
        let (overlapped, buffer, bytes) = unsafe {
            let request = &mut *self.request;
            request.overlapped = OVERLAPPED::default();
            let bytes = mem::size_of_val(&request.buffer[..]) as u32;
            (
                &raw mut request.overlapped,
                request.buffer.as_mut_ptr(),
                bytes,
            )
        };
        // SAFETY: the folder is open and bound to the port. `overlapped` and the
        // `bytes` at `buffer` belong to `self.request`, which stays
        // allocated and untouched while `pending` is set: until the completion
        // leaves the port, or for good if it never does (see `drop`).
        let started = unsafe {
            ReadDirectoryChangesW(
                self.folder.as_raw_handle(),
                buffer.cast(),
                bytes,
                1,
                CHANGES,
                ptr::null_mut(),
                overlapped,
                None,
            )
        };
        if started == 0 {
            // Nothing was queued, so the memory is ours again.
            return Err(io::Error::last_os_error());
        }
        self.pending = true;
        Ok(())
    }
    /// The buffer of the completed read. Empty while a read is pending.
    fn received(&self) -> &[u8] {
        if self.pending {
            return &[];
        }
        // SAFETY: `request` is the live allocation that this value owns. No read
        // is pending, so Windows no longer writes to it, and `arm` needs an
        // exclusive borrow that cannot begin before this shared one ends.
        let buffer = unsafe { &(*self.request).buffer };
        // SAFETY: the range is the whole initialized buffer, bytes need no
        // alignment, and the result borrows `self`, the owner of the buffer.
        unsafe { slice::from_raw_parts(buffer.as_ptr().cast(), mem::size_of_val(&buffer[..])) }
    }
    fn overlapped(&self) -> *const OVERLAPPED {
        // SAFETY: `request` is the live allocation that this value owns. This
        // forms the address of a field and reads nothing.
        unsafe { &raw const (*self.request).overlapped }
    }
    /// Whether this is the completion of the pending read.
    fn owns(&self, completion: &Completion) -> bool {
        self.pending && completion.request == self.overlapped()
    }
    /// Give the watch up. A pending read is asked to end. Its memory and handle
    /// stay until its completion leaves the port.
    fn retire(&mut self) {
        if self.pending && !self.retired {
            // SAFETY: this value keeps the handle open. The pointer only names the
            // pending read, whose memory is live. The call is a request: neither
            // its return nor its result says that Windows is done with the memory.
            unsafe { CancelIoEx(self.folder.as_raw_handle(), self.overlapped()) };
        }
        self.retired = true;
    }
}
impl Drop for Watch {
    fn drop(&mut self) {
        if self.pending {
            // No completion showed that Windows is done with this memory, so it
            // stays allocated until the process exits. The source watcher is a
            // thread of the service, so that is the exit of the service, not the
            // end of the watcher. Only `Worker::settle` can leave such a read, and
            // `ABANDONED` limits how often.
            return;
        }
        // SAFETY: `start` made this pointer from a box, only this value owns it,
        // and no read is pending, so Windows has no further use for it.
        drop(unsafe { Box::from_raw(self.request) });
    }
}

enum Command {
    Watch {
        path: PathBuf,
        reply: SyncSender<notify::Result<()>>,
    },
    Unwatch(PathBuf),
    Identity {
        path: PathBuf,
        reply: SyncSender<Held>,
    },
}

/// What a mark learned when it had passed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Mark {
    /// It certifies every covered folder.
    Certain,
    /// A read completed or was armed on its way. Another mark can do better.
    Busy,
    /// A covered folder is on a volume that no mark can certify.
    Remote,
}

/// What the watch of a path has open.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Held {
    /// No watch covers the path.
    Nothing,
    /// A watch covers it, but Windows cannot say which folder it has open.
    Unknown,
    Folder(RootIdentity),
}

/// What the watcher and its thread tell each other without the callback.
#[derive(Default)]
struct Shared {
    stopping: AtomicBool,
    /// A wake is in the port. One serves any number of requests.
    woken: AtomicBool,
    /// Why the thread ended, unless `stopping` asked for it. Set once.
    failure: OnceLock<String>,
    /// Paths whose folder a test pretends Windows cannot identify.
    #[cfg(test)]
    unidentified: std::sync::Mutex<Vec<PathBuf>>,
}

/// Owns the callback, every watch and every pending read. It lives on one thread.
struct Worker {
    port: Arc<OwnedHandle>,
    handler: Box<dyn EventHandler>,
    commands: Receiver<Command>,
    /// Told what a mark found once it has passed.
    marks: SyncSender<Mark>,
    shared: Arc<Shared>,
    /// By completion key. Includes retired watches that await their completion.
    watches: HashMap<usize, Watch>,
    /// Key of the watch in use for each tree, by the plain path of its top.
    trees: HashMap<PathBuf, usize>,
    /// Key of the watch in use for each registered path.
    covered: HashMap<Arc<Path>, usize>,
    capacity: usize,
    last_key: usize,
    /// Adapters that ended with unsettled reads: `ABANDONED`, except in tests.
    abandoned: &'static AtomicUsize,
    /// The last turn took a request, so another one may be waiting.
    more: bool,
    /// Read completions taken and reads armed so far. It only has to change.
    activity: u64,
    /// `activity` when the first pass of the current mark was taken.
    marked_at: u64,
}
impl Worker {
    fn new(
        port: Arc<OwnedHandle>,
        handler: Box<dyn EventHandler>,
        commands: Receiver<Command>,
        marks: SyncSender<Mark>,
        shared: Arc<Shared>,
        abandoned: &'static AtomicUsize,
    ) -> Self {
        Self {
            port,
            handler,
            commands,
            marks,
            shared,
            watches: HashMap::new(),
            trees: HashMap::new(),
            covered: HashMap::new(),
            capacity: MAX_WATCHES,
            last_key: WAKE,
            abandoned,
            more: false,
            activity: 0,
            marked_at: 0,
        }
    }
    fn stopping(&self) -> bool {
        self.shared.stopping.load(Ordering::Acquire)
    }
    fn run(&mut self) {
        while !self.stopping() && self.shared.failure.get().is_none() {
            if let Err(reason) = self.step(IDLE_WAIT_MS) {
                let _ = self.shared.failure.set(reason);
            }
        }
    }
    /// One turn: at most one packet, then at most one request, so that neither
    /// can hold up the other. An error is the end of the adapter.
    fn step(&mut self, wait_ms: u32) -> Result<(), String> {
        let wait_ms = if self.more { 0 } else { wait_ms };
        let packet = next_packet(&self.port, wait_ms)
            .map_err(|error| format!("the completion port failed: {error}"))?;
        self.take(packet)?;
        if self.stopping() {
            return Ok(());
        }
        let command = self.commands.try_recv();
        self.more = command.is_ok();
        match command {
            Ok(Command::Watch { path, reply }) => {
                let _ = reply.send(self.register(&path));
            }
            Ok(Command::Unwatch(path)) => self.unwatch(&path),
            Ok(Command::Identity { path, reply }) => {
                let _ = reply.send(self.identity(&path));
            }
            Err(_) => (),
        }
        Ok(())
    }
    /// Act on one packet from the port.
    fn take(&mut self, packet: Packet) -> Result<(), String> {
        match packet {
            Packet::Read(completion) => self.complete(&completion)?,
            // Every request that relied on this wake is in the queue by now. A
            // later one sends another wake.
            Packet::Wake => {
                self.shared.woken.swap(false, Ordering::AcqRel);
            }
            Packet::Mark(pass) => {
                if pass == 1 {
                    self.marked_at = self.activity;
                }
                if pass < MARK_PASSES {
                    post(&self.port, pass + 1)
                        .map_err(|error| format!("the completion port failed: {error}"))?;
                } else {
                    let _ = self.marks.try_send(self.passed());
                }
            }
            Packet::Idle => (),
        }
        Ok(())
    }
    /// What the mark that has just passed says about every covered folder. It
    /// certifies them if no read completed or was armed since its first pass, and
    /// none of them is on a volume whose reads may complete after a mark (see
    /// `MARK_PASSES`).
    fn passed(&self) -> Mark {
        let mut watches = self.watches.values();
        if !watches.all(|watch| watch.retired || watch.fixed) {
            Mark::Remote
        } else if self.activity != self.marked_at {
            Mark::Busy
        } else {
            Mark::Certain
        }
    }
    fn identity(&self, path: &Path) -> Held {
        let Some(watch) = self.covered.get(path).and_then(|key| self.watches.get(key)) else {
            return Held::Nothing;
        };
        #[cfg(test)]
        if self
            .shared
            .unidentified
            .lock()
            .is_ok_and(|paths| paths.iter().any(|hidden| hidden == path))
        {
            return Held::Unknown;
        }
        if same_path(&watch.path, path) {
            return identity_of(&watch.folder).map_or(Held::Unknown, Held::Folder);
        }
        // Windows reports the changes of whatever is at this path below the top.
        let folder = watch.in_place().then(|| open_folder(path).ok()).flatten();
        folder.map_or(Held::Nothing, |folder| {
            identity_of(&folder).map_or(Held::Unknown, Held::Folder)
        })
    }
    /// Cover a path. It joins the watch of a tree that holds it. Without one it
    /// becomes the top of a tree of its own, which takes in the trees below it.
    /// Asking again for the same folder changes nothing. An earlier watch of
    /// another folder, or of one whose folder Windows cannot identify, is given
    /// up. Whenever a watch is given up here, its unread notices are gone, so one
    /// loss is reported, after the new watch has begun.
    fn register(&mut self, path: &Path) -> notify::Result<()> {
        let name = plain(path);
        let over = |trees: &HashMap<PathBuf, usize>| {
            name.ancestors().find_map(|above| trees.get(above).copied())
        };
        let mut replaces = false;
        let started = match open_folder(path) {
            Ok(folder) => match over(&self.trees).map(|key| (key, &self.watches[&key])) {
                Some((_, tree))
                    if same_path(&tree.path, path)
                        && same_folder(
                            identity_of(&tree.folder).as_ref(),
                            identity_of(&folder).as_ref(),
                        ) =>
                {
                    self.join(over(&self.trees), path);
                    Ok(())
                }
                Some((key, tree)) if !same_path(&tree.path, path) && tree.in_place() => {
                    let volume = final_path(&folder).ok().as_deref().and_then(volume_of);
                    if tree.volume.is_some() && tree.volume == volume {
                        self.join(Some(key), path);
                        Ok(())
                    } else {
                        self.start(path, folder)
                    }
                }
                stale => {
                    if let Some((key, _)) = stale {
                        self.give_up(key);
                        replaces = true;
                    }
                    self.start(path, folder)
                }
            },
            Err(error) => {
                replaces = self.covered.contains_key(path);
                match self.trees.get(&name).copied() {
                    Some(key) if replaces => {
                        self.give_up(key);
                    }
                    _ => self.unwatch(path),
                }
                Err(notify::Error::io_watch(error))
            }
        };
        if started.is_ok() {
            replaces |= self.take_in(&name);
        }
        if replaces {
            self.report(path, Loss::Replaced);
        }
        started.map_err(|error| error.add_path(path.into()))
    }
    /// Begin the watch of a tree with this folder as its top.
    fn start(&mut self, path: &Path, folder: File) -> notify::Result<()> {
        let key = self.last_key.checked_add(1);
        let Some(key) = key.filter(|_| self.watches.len() < self.capacity) else {
            return Err(notify::Error::new(notify::ErrorKind::MaxFilesWatch));
        };
        self.activity = self.activity.wrapping_add(1);
        let watch = Watch::start(path, folder, &self.port, key).map_err(notify::Error::io_watch)?;
        self.last_key = key;
        self.trees.insert(plain(path), key);
        self.watches.insert(key, watch);
        self.join(Some(key), path);
        Ok(())
    }
    /// Report the entries of this folder from now on through the watch of its tree.
    fn join(&mut self, key: Option<usize>, path: &Path) {
        if self.covered.get(path).copied() == key {
            return;
        }
        self.unwatch(path);
        if let Some(key) = key
            && let Some(watch) = self.watches.get_mut(&key)
            && let Some(below) = watch.below(path)
        {
            let path = Arc::<Path>::from(path);
            watch.folders.add(&below, path.clone());
            self.covered.insert(path, key);
        }
    }
    /// Let the tree with this top take in every tree below it, whose handles would
    /// keep Windows from moving the folders between them. Whether there was one.
    fn take_in(&mut self, top: &Path) -> bool {
        let Some(key) = self.trees.get(top).copied() else {
            return false;
        };
        let volume = &self.watches[&key].volume;
        if volume.is_none() {
            return false;
        }
        let inner = self
            .trees
            .iter()
            .filter(|(path, inner)| {
                **inner != key && path.starts_with(top) && self.watches[*inner].volume == *volume
            })
            .map(|(_, inner)| *inner)
            .collect::<Vec<_>>();
        for inner in &inner {
            for folder in self.give_up(*inner) {
                self.join(Some(key), &folder);
            }
        }
        !inner.is_empty()
    }
    /// End the watch of a tree. Returns the folders that it covered.
    fn give_up(&mut self, key: usize) -> Vec<Arc<Path>> {
        let Some(watch) = self.watches.get_mut(&key) else {
            return vec![];
        };
        watch.retire();
        let folders = watch.folders.take().collect::<Vec<_>>();
        let top = plain(&watch.path);
        self.trees.remove(&top);
        for folder in &folders {
            self.covered.remove(folder);
        }
        folders
    }
    /// Stop reporting the entries of a path. The watch of its tree ends with its
    /// last folder, and still counts until its last completion.
    fn unwatch(&mut self, path: &Path) {
        let Some(key) = self.covered.remove(path) else {
            return;
        };
        if let Some(watch) = self.watches.get_mut(&key)
            && let Some(below) = watch.below(path)
        {
            watch.folders.remove(&below, path);
            if watch.folders.covered.is_empty() {
                self.give_up(key);
            }
        }
    }
    fn complete(&mut self, completion: &Completion) -> Result<(), String> {
        // Taking a completion, and the read it arms, both count.
        self.activity = self.activity.wrapping_add(1);
        let key = completion.key;
        let watch = self.watches.get_mut(&key);
        let Some(watch) = watch.filter(|watch| watch.owns(completion)) else {
            return Err("a completion names no pending read".into());
        };
        watch.pending = false;
        if watch.retired {
            self.watches.remove(&key);
            return Ok(());
        }
        let Decoded { changes, mut loss } =
            decode(watch.received(), completion.bytes, completion.code);
        let ended = match loss {
            Some(Loss::Ended(code)) => Some(code),
            _ => watch.arm().err().map(|error| error_code(&error)),
        };
        let path = watch.path.clone();
        let mut events = Vec::new();
        for change in changes {
            match watch.place(&change) {
                Place::At(path) => events.push(Event::new(change.kind).add_path(path)),
                Place::Unregistered => (),
                Place::Unknown => loss = loss.or(Some(Loss::Unplaced)),
            }
        }
        for event in events {
            self.emit(event);
        }
        if let Some(code) = ended {
            self.end(key, code);
        } else if let Some(loss) = loss {
            self.report(&path, loss);
        }
        Ok(())
    }
    /// Forget a watch that Windows ended, and say so once.
    fn end(&mut self, key: usize, code: u32) {
        let folders = self.give_up(key);
        let Some(watch) = self.watches.remove(&key) else {
            return;
        };
        let path = watch.path.clone();
        // Close the handle first, because it can hold up the folder's deletion.
        drop(watch);
        // A deleted folder ends its watch with this code. Nothing in it is left
        // to miss, so name the deletion instead of asking for a rescan. If the
        // path exists, something else is there now and nothing covers it.
        // The notice says enough only for a top that is registered itself.
        if matches!(code, ERROR_ACCESS_DENIED | ERROR_DELETE_PENDING)
            && folders.contains(&path)
            && fs::symlink_metadata(&path)
                .is_err_and(|error| error.kind() == io::ErrorKind::NotFound)
        {
            self.emit(
                Event::new(EventKind::Remove(RemoveKind::Folder)).add_path(path.to_path_buf()),
            );
        } else {
            self.report(&path, Loss::Ended(code));
        }
    }
    fn report(&mut self, path: &Path, loss: Loss) {
        self.emit(
            Event::new(EventKind::Other)
                .add_path(path.into())
                .set_flag(Flag::Rescan)
                .set_info(&loss.to_string()),
        );
    }
    fn emit(&mut self, event: Event) {
        if !self.stopping() {
            self.handler.handle_event(Ok(event));
        }
    }
    /// Cancel every read and take its last completion from the port. Returns how
    /// many never came: the port failed, or the time ran out. No packet extends
    /// that time. `Watch::drop` keeps the memory of those reads.
    ///
    /// The port is the only witness. A read that is bound to it stays marked as
    /// pending in its own status until its completion is taken from the port.
    fn settle(&mut self, limit: Duration) -> usize {
        let deadline = Instant::now() + limit;
        for watch in self.watches.values_mut() {
            watch.retire();
        }
        self.watches.retain(|_, watch| watch.pending);
        while !self.watches.is_empty() {
            let left = deadline.saturating_duration_since(Instant::now());
            if left.is_zero() {
                break;
            }
            match next_packet(&self.port, left.as_millis() as u32) {
                Ok(Packet::Read(completion)) => {
                    let watch = self.watches.get_mut(&completion.key);
                    if let Some(watch) = watch.filter(|watch| watch.owns(&completion)) {
                        watch.pending = false;
                        self.watches.remove(&completion.key);
                    }
                }
                Ok(Packet::Wake | Packet::Mark(_)) => (),
                Ok(Packet::Idle) | Err(_) => break,
            }
        }
        self.watches.len()
    }
}
impl Drop for Worker {
    /// Runs on every exit of the thread, a panicking callback included. The end
    /// is published and waiting callers are released before settling, which can
    /// take time.
    fn drop(&mut self) {
        if !self.stopping() {
            let reason = || "the directory watcher ended unexpectedly".into();
            self.shared.failure.get_or_init(reason);
        }
        self.commands = mpsc::sync_channel(0).1;
        if self.settle(SETTLE_LIMIT) > 0 {
            // Whoever closed the adapter, and why, makes no difference.
            self.abandoned.fetch_add(1, Ordering::AcqRel);
        }
    }
}

/// Replaces `notify`'s Windows backend, which hides lost notices.
///
/// Dropping it waits for a running callback, and no callback runs afterwards. A
/// callback must therefore not wait for the thread that owns the watcher.
pub(crate) struct WindowsWatcher {
    port: Arc<OwnedHandle>,
    commands: SyncSender<Command>,
    marks: Receiver<Mark>,
    /// A mark was sent and has not come back.
    marked: bool,
    shared: Arc<Shared>,
    thread: Option<JoinHandle<()>>,
}
impl WindowsWatcher {
    /// The terminal failure, if there was one. No event reports it, so a caller
    /// that only waits for events has to ask.
    pub(crate) fn health(&self) -> notify::Result<()> {
        match self.shared.failure.get() {
            Some(reason) => Err(notify::Error::generic(reason)),
            None => Ok(()),
        }
    }
    /// Whether the callback has received every completion that was queued
    /// before this call's mark, and no read completed or was armed while the mark
    /// went through the port (see `MARK_PASSES`). Completed reads wait in the
    /// port, where the caller cannot see them. Waits at most `limit`, and answers
    /// no while the thread is held up and while any covered folder is not on a
    /// local fixed volume.
    pub(crate) fn caught_up(&mut self, limit: Duration) -> notify::Result<bool> {
        self.caught_up_with_clock(limit, Instant::now)
    }
    fn caught_up_with_clock(
        &mut self,
        limit: Duration,
        mut now: impl FnMut() -> Instant,
    ) -> notify::Result<bool> {
        self.health()?;
        // An earlier mark says nothing about now, so it only has to leave first.
        if self.marked {
            self.marked = self.marks.try_recv().is_err();
            return Ok(false);
        }
        let until = now() + limit;
        for attempt in 0..MARK_TRIES {
            if attempt > 0 && now() >= until {
                break;
            }
            self.marked = post(&self.port, 1).is_ok();
            if !self.marked {
                break;
            }
            let left = until.saturating_duration_since(now());
            let Ok(mark) = self.marks.recv_timeout(left) else {
                break;
            };
            self.marked = false;
            if mark != Mark::Busy {
                return Ok(mark == Mark::Certain);
            }
        }
        self.health()?;
        Ok(false)
    }
    /// The folder that the watch of `path` has open, with the path that folder has
    /// now; or that nothing covers the path, or that Windows cannot identify the
    /// folder. `path` must be the spelling under which it was registered.
    pub(crate) fn identity(&self, path: &Path) -> notify::Result<Held> {
        let path = absolute(path)?;
        self.ask(|reply| Command::Identity { path, reply })
    }
    fn ask<T>(&self, command: impl FnOnce(SyncSender<T>) -> Command) -> notify::Result<T> {
        let (reply, answer) = mpsc::sync_channel(1);
        self.send(command(reply))?;
        answer.recv().map_err(|_| self.ended())
    }
    fn send(&self, command: Command) -> notify::Result<()> {
        self.health()?;
        self.commands.send(command).map_err(|_| self.ended())?;
        self.wake();
        Ok(())
    }
    fn ended(&self) -> notify::Error {
        let reason = self.shared.failure.get().map(String::as_str);
        notify::Error::generic(reason.unwrap_or("the directory watcher has ended"))
    }
    fn wake(&self) {
        if self.shared.woken.swap(true, Ordering::AcqRel) {
            return;
        }
        if post(&self.port, 0).is_err() {
            // The idle wait bounds the delay. The next request tries again.
            self.shared.woken.store(false, Ordering::Release);
        }
    }
    /// `abandoned` is the process's count, or a test's own.
    pub(crate) fn counted(
        handler: impl EventHandler,
        abandoned: &'static AtomicUsize,
    ) -> notify::Result<Self> {
        if exhausted(abandoned) {
            return Err(notify::Error::generic(
                "too many directory watchers ended with unfinished reads; restart the service",
            ));
        }
        let port = Arc::new(open_port().map_err(notify::Error::io)?);
        let shared = Arc::new(Shared::default());
        let (commands, queue) = mpsc::sync_channel(COMMANDS);
        let (passed, marks) = mpsc::sync_channel(1);
        let thread = thread::Builder::new()
            .name("airk-directory-watch".into())
            .spawn({
                let (port, shared) = (port.clone(), shared.clone());
                move || Worker::new(port, Box::new(handler), queue, passed, shared, abandoned).run()
            })
            .map_err(notify::Error::io)?;
        Ok(Self {
            port,
            commands,
            marks,
            marked: false,
            shared,
            thread: Some(thread),
        })
    }
    /// Make the folder that the watch of `path` has open unidentifiable, as if
    /// Windows could not read its identity. The watch goes on reporting changes.
    #[cfg(test)]
    pub(crate) fn hide_identity(&self, path: &Path) {
        if let Ok(mut paths) = self.shared.unidentified.lock() {
            paths.push(path.into());
        }
    }
    /// End the thread as a failure of the adapter does.
    #[cfg(any(test, feature = "test-support"))]
    pub(crate) fn fail(&self) {
        let _ = self.shared.failure.set("failed by a test".into());
        self.wake();
    }
}
/// Whether no further adapter may be created with this count of abandoned ones,
/// `ABANDONED` for the process.
pub(crate) fn exhausted(abandoned: &AtomicUsize) -> bool {
    abandoned.load(Ordering::Acquire) >= MAX_ABANDONED
}
fn absolute(path: &Path) -> notify::Result<PathBuf> {
    if path.is_absolute() {
        Ok(path.into())
    } else {
        std::path::absolute(path).map_err(notify::Error::io)
    }
}
impl Watcher for WindowsWatcher {
    /// Links are never followed, whatever the configuration says.
    fn new<F: EventHandler>(handler: F, _config: Config) -> notify::Result<Self> {
        Self::counted(handler, &ABANDONED)
    }
    /// Returns once the folder is covered, or with the reason why it is not. The
    /// path must have its canonical spelling (see `same_path`). A caller names
    /// each folder whose entries it wants, so the recursive mode is refused.
    fn watch(&mut self, path: &Path, mode: RecursiveMode) -> notify::Result<()> {
        if mode == RecursiveMode::Recursive {
            return Err(notify::Error::generic(
                "each folder is registered on its own",
            ));
        }
        let path = absolute(path)?;
        self.ask(|reply| Command::Watch { path, reply })?
    }
    /// Does not wait, and accepts a path whose watch has ended already.
    fn unwatch(&mut self, path: &Path) -> notify::Result<()> {
        self.send(Command::Unwatch(absolute(path)?))
    }
    fn kind() -> WatcherKind {
        WatcherKind::ReadDirectoryChangesWatcher
    }
}
impl Drop for WindowsWatcher {
    fn drop(&mut self) {
        self.shared.stopping.store(true, Ordering::Release);
        self.wake();
        if let Some(thread) = self.thread.take()
            // A callback that drops its own watcher cannot wait for itself.
            && thread.thread().id() != thread::current().id()
        {
            let _ = thread.join();
        }
    }
}

#[cfg(test)]
mod tests;
