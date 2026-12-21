// SPDX-License-Identifier: Apache-2.0
//! Which locations hold each other on disk, whatever path names them. Every
//! overlap that can be proved is reported, and so is any uncertainty about a
//! pair, even when an overlap of that pair was also proved. A pair is never
//! assumed separate.
//!
//! - A location that does not exist is placed through its nearest existing
//!   directory, with the missing names below it. A link or other entry that
//!   leads nowhere has no known identity, so its pairs are uncertain.
//! - Windows and macOS: the directory objects from a location up to the top of
//!   its volume. Canonical paths already resolve links, junctions and `subst`
//!   drives. A network share hides what lies above it, so it is comparable only
//!   with paths in the same share.
//! - Linux: the directory objects (device and inode) from a location up to
//!   `/`, and the position inside the file system that `/proc/self/mountinfo`
//!   gives, because a bind mount hides the directories above it. The mount
//!   chosen for a directory is the top of the mounts at its place, by their
//!   mount and parent IDs; its device must be the device of the directory, and
//!   no other mount in that stack may share the device. Two locations are
//!   apart when both mounts show the top of their file system, so the objects
//!   are every directory above them, or when the file system is known to match
//!   names exactly and their positions differ.
//! - macOS: a mount lies below a location when the location is one of the
//!   directory objects above the mount point, whatever path names it. A mount
//!   point whose objects cannot be read may lie below any location.
//! - Linux and macOS: a mount below either location, or a change of volume
//!   between a location and one it holds, leaves the pair uncertain.
//! - A file system that can show the files of another one, such as a network or
//!   FUSE mount, is comparable only with itself.
//! - Names are exact only on a file system that is known to match them exactly
//!   (Linux ext2, ext3, btrfs, and tmpfs without `casefold`). Elsewhere two names
//!   that differ only in case, or outside ASCII, are uncertain, and so is a
//!   mount whose name differs from a location in that way.
//! - A root with a mount below it, or without a known place, may show one
//!   directory at more than one position below it. [`relations`] reports it, so
//!   that a root that withholds a branch can withhold itself.
use super::root_witness::identity;
use airk_core::{agent_availability::RootOverlap, index_catalog::SourceRootId};
use anyhow::{Context, Result};
use std::{
    collections::BTreeSet,
    path::{Path, PathBuf},
};

/// What one observation proves about a set of roots.
#[derive(Default)]
pub(super) struct Relations {
    /// Every overlap that was proved.
    pub overlaps: Vec<RootOverlap>,
    /// Every pair with any uncertainty, whether or not an overlap of that pair
    /// was also proved.
    pub unproven: Vec<(SourceRootId, SourceRootId)>,
    /// Every root that has a mount below it or no known place, so that one
    /// directory below it may show at more than one position.
    pub ambiguous: BTreeSet<SourceRootId>,
}

pub(super) fn relations(roots: &[(SourceRootId, PathBuf)]) -> Relations {
    let mut observer = Observer::new();
    let places: Vec<_> = roots
        .iter()
        .map(|(root, path)| (*root, observer.place(path)))
        .collect();
    relations_of(&(places.iter().map(|(root, place)| (*root, place))).collect::<Vec<_>>())
}

/// [`relations`] of places that were observed before.
pub(super) fn relations_of(places: &[(SourceRootId, &Place)]) -> Relations {
    let ambiguous = places
        .iter()
        .filter(|(_, place)| match place {
            Place::At(here, missing) => here.mounted_below && missing.is_empty(),
            Place::Unknown => true,
        })
        .map(|(root, _)| *root)
        .collect();
    let (mut overlaps, mut unproven) = (Vec::new(), Vec::new());
    for (position, (outer, a)) in places.iter().enumerate() {
        for (inner, b) in &places[position + 1..] {
            let relation = relate(a, b);
            if relation.uncertain {
                unproven.push((*outer, *inner));
            }
            for (outer, inner, path) in [
                (outer, inner, relation.inner),
                (inner, outer, relation.outer),
            ] {
                if let Some(path) = path {
                    overlaps.push(RootOverlap {
                        outer: *outer,
                        inner: *inner,
                        path,
                    });
                }
            }
        }
    }
    Relations {
        overlaps,
        unproven,
        ambiguous,
    }
}

/// One observation of the system, for comparing several locations.
pub(in crate::service::registry) struct Observer {
    system: System,
}

impl Observer {
    pub(in crate::service::registry) fn new() -> Self {
        Self {
            system: System::read(),
        }
    }

    /// Whether two locations are proved separate: neither holds the other and
    /// nothing about the pair is uncertain.
    pub(in crate::service::registry) fn separate(&mut self, a: &Path, b: &Path) -> bool {
        let (a, b) = (self.place(a), self.place(b));
        let relation = relate(&a, &b);
        !relation.uncertain && relation.inner.is_none() && relation.outer.is_none()
    }

    fn place(&mut self, saved: &Path) -> Place {
        self.place_while(saved, &|| true).unwrap_or(Place::Unknown)
    }

    /// The place of a directory, for a caller that may leave: `None` once it no
    /// longer `waits`, which is asked before each call into the file system.
    pub(super) fn place_while(&mut self, saved: &Path, waits: &dyn Fn() -> bool) -> Option<Place> {
        let place = self.nearest(saved, waits);
        waits().then_some(place)
    }

    fn nearest(&mut self, saved: &Path, waits: &dyn Fn() -> bool) -> Place {
        let (mut at, mut missing) = (saved, Vec::new());
        loop {
            if !waits() {
                return Place::Unknown;
            }
            match at.canonicalize() {
                Ok(path) => {
                    missing.reverse();
                    return self
                        .system
                        .locate(path, waits)
                        .map_or(Place::Unknown, |here| Place::At(here, missing));
                }
                // Only a name with nothing at it stands for a missing
                // directory. A link that leads nowhere is not one.
                Err(error)
                    if error.kind() == std::io::ErrorKind::NotFound
                        && waits()
                        && std::fs::symlink_metadata(at)
                            .is_err_and(|error| error.kind() == std::io::ErrorKind::NotFound) =>
                {
                    let (Some(name), Some(parent)) =
                        (at.file_name().and_then(|name| name.to_str()), at.parent())
                    else {
                        return Place::Unknown;
                    };
                    missing.push(name.to_owned());
                    at = parent;
                }
                Err(_) => return Place::Unknown,
            }
        }
    }
}

/// Where a location is among the directories of the system.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Place {
    /// An existing directory, then the names below it that do not exist.
    At(Here, Vec<String>),
    Unknown,
}

#[derive(Debug, Default, PartialEq, Eq)]
struct Relation {
    /// Where the second location lies below the first.
    inner: Option<String>,
    /// Where the first location lies below the second.
    outer: Option<String>,
    uncertain: bool,
}

fn relate(a: &Place, b: &Place) -> Relation {
    let (Place::At(a, a_missing), Place::At(b, b_missing)) = (a, b) else {
        return Relation {
            uncertain: true,
            ..Relation::default()
        };
    };
    // A mount below a missing location cannot exist, so only the mounts below
    // an existing one count.
    let mut relation = Relation {
        uncertain: a.mounted_below && a_missing.is_empty()
            || b.mounted_below && b_missing.is_empty(),
        ..Relation::default()
    };
    let (held, swapped) = match (a.holds(b), b.holds(a)) {
        (Some(held), _) => (held, false),
        (None, Some(held)) => (held, true),
        (None, None) => {
            relation.uncertain |= !a.apart(b);
            return relation;
        }
    };
    let (path, boundary) = held;
    relation.uncertain |= boundary;
    let exact = a.exact() && b.exact();
    // Both locations as names below the existing directory that holds the
    // other one.
    let (upper, lower) = if swapped {
        (b_missing, a_missing)
    } else {
        (a_missing, b_missing)
    };
    let lower: Vec<String> = path
        .split('/')
        .filter(|name| !name.is_empty())
        .map(str::to_owned)
        .chain(lower.iter().cloned())
        .collect();
    let (down, up) = (after(upper, &lower, exact), after(&lower, upper, exact));
    let (down, up) = if swapped { (up, down) } else { (down, up) };
    for (step, side) in [(down, &mut relation.inner), (up, &mut relation.outer)] {
        match step {
            Step::Below(path) => *side = Some(path),
            Step::Unsure => relation.uncertain = true,
            Step::Not => {}
        }
    }
    relation
}

enum Step {
    Below(String),
    Not,
    Unsure,
}

/// Where the names `inner` lie below the names `outer`.
fn after(outer: &[String], inner: &[String], exact: bool) -> Step {
    if outer.len() > inner.len() {
        return Step::Not;
    }
    let mut unsure = false;
    for (outer, inner) in outer.iter().zip(inner) {
        match same(outer, inner, exact) {
            Some(true) => {}
            Some(false) => return Step::Not,
            None => unsure = true,
        }
    }
    if unsure {
        Step::Unsure
    } else {
        Step::Below(inner[outer.len()..].join("/"))
    }
}

/// Whether two names are one name. On a file system that matches names
/// exactly they are; elsewhere a difference in case, or any difference outside
/// ASCII, may name the same directory.
fn same(a: &str, b: &str, exact: bool) -> Option<bool> {
    if a == b {
        Some(true)
    } else if exact || a.is_ascii() && b.is_ascii() && !a.eq_ignore_ascii_case(b) {
        Some(false)
    } else {
        None
    }
}

/// Whether `inner` may lie strictly below `outer`, by their names alone.
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
fn may_lie_below(outer: &Path, inner: &Path, exact: bool) -> bool {
    let (outer, inner): (Vec<_>, Vec<_>) =
        (outer.components().collect(), inner.components().collect());
    inner.len() > outer.len()
        && outer.iter().zip(&inner).all(|(a, b)| {
            match (a.as_os_str().to_str(), b.as_os_str().to_str()) {
                (Some(a), Some(b)) => same(a, b, exact) != Some(false),
                _ => !exact || a == b,
            }
        })
}

/// `path` without its first components, as a saved relative path.
fn relative(path: &Path, skip: usize) -> Option<String> {
    let parts = path
        .components()
        .skip(skip)
        .map(|part| part.as_os_str().to_str())
        .collect::<Option<Vec<_>>>()?;
    Some(parts.join("/"))
}

#[cfg(not(target_os = "linux"))]
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Here {
    path: PathBuf,
    /// The objects of the directory, its parent, and so on to the top.
    objects: Vec<(u64, u128)>,
    /// What `objects` is complete for when the volume is not local.
    share: (u64, u128),
    local: bool,
    mounted_below: bool,
}

#[cfg(not(target_os = "linux"))]
impl Here {
    /// Where `inner` lies below this directory, and whether a volume changes
    /// on the way down.
    fn holds(&self, inner: &Self) -> Option<(String, bool)> {
        let depth = inner
            .objects
            .iter()
            .position(|object| object == &self.objects[0])?;
        let path = relative(&inner.path, inner.path.components().count() - depth)?;
        let boundary = inner.objects[..=depth]
            .iter()
            .any(|object| object.0 != inner.objects[0].0);
        Some((path, boundary))
    }

    fn apart(&self, other: &Self) -> bool {
        self.local && other.local || self.share == other.share
    }

    /// A volume here may match names in any case.
    #[allow(clippy::unused_self)]
    fn exact(&self) -> bool {
        false
    }
}

#[cfg(not(target_os = "linux"))]
struct System {
    objects: std::collections::BTreeMap<PathBuf, (u64, u128)>,
    /// Every mount point, or `None` when the table cannot be read.
    mounts: Option<Vec<PathBuf>>,
}

#[cfg(not(target_os = "linux"))]
impl System {
    fn read() -> Self {
        Self {
            objects: std::collections::BTreeMap::new(),
            mounts: mount_points(),
        }
    }

    /// The objects of `path` and every directory above it.
    fn chain(&mut self, path: &Path, waits: &dyn Fn() -> bool) -> Result<Vec<(u64, u128)>> {
        let mut objects = Vec::new();
        for directory in path.ancestors() {
            let object = match self.objects.get(directory) {
                Some(object) => *object,
                None => {
                    anyhow::ensure!(waits(), "nobody waits for the place");
                    let object = identity(directory)?.object;
                    self.objects.insert(directory.to_path_buf(), object);
                    object
                }
            };
            objects.push(object);
        }
        Ok(objects)
    }

    fn locate(&mut self, path: PathBuf, waits: &dyn Fn() -> bool) -> Result<Here> {
        let objects = self.chain(&path, waits)?;
        let top = *objects.last().context("root has no directory")?;
        anyhow::ensure!(waits(), "nobody waits for the place");
        let (local, share) = volume(&path, objects[0], top)?;
        // A mount lies below the directory when the directory is one of the
        // objects above the mount point. A mount point whose objects cannot be
        // read may lie below it.
        let mut mounted_below = false;
        for mount in self.mounts.clone().context("mount table unavailable")? {
            let Some(parent) = mount.parent() else {
                continue;
            };
            let below = match self.chain(parent, waits) {
                Ok(above) => above.contains(&objects[0]),
                Err(_) => true,
            };
            if below {
                mounted_below = true;
                break;
            }
        }
        Ok(Here {
            path,
            objects,
            share,
            local,
            mounted_below,
        })
    }
}

/// The rule about mounts covers Linux and macOS. A volume mounted in a folder
/// on Windows still shows as a change of volume between two locations.
#[cfg(windows)]
#[allow(clippy::unnecessary_wraps)]
fn mount_points() -> Option<Vec<PathBuf>> {
    Some(Vec::new())
}

/// Every mount point that the system lists now.
#[cfg(target_os = "macos")]
fn mount_points() -> Option<Vec<PathBuf>> {
    use std::{ffi::CStr, os::unix::ffi::OsStrExt};
    // SAFETY: a null buffer asks only for the number of mounts.
    let count = unsafe { libc::getfsstat(std::ptr::null_mut(), 0, libc::MNT_NOWAIT) };
    // Room for mounts added since, and a full table proves nothing.
    let room = usize::try_from(count).ok()?.checked_add(8)?;
    let mut table = Vec::<libc::statfs>::with_capacity(room);
    let size =
        libc::c_int::try_from(room.checked_mul(std::mem::size_of::<libc::statfs>())?).ok()?;
    // SAFETY: the buffer holds `room` entries and `size` is their byte length.
    let found = unsafe { libc::getfsstat(table.as_mut_ptr(), size, libc::MNT_NOWAIT) };
    let found = usize::try_from(found).ok().filter(|found| *found < room)?;
    // SAFETY: the call initialized the first `found` entries.
    unsafe { table.set_len(found) };
    Some(
        table
            .iter()
            .map(|entry| {
                // SAFETY: the system ends each name with NUL inside the array.
                let name = unsafe { CStr::from_ptr(entry.f_mntonname.as_ptr()) };
                PathBuf::from(std::ffi::OsStr::from_bytes(name.to_bytes()))
            })
            .collect(),
    )
}

/// Other systems give no mount table here, so every pair stays unproven.
#[cfg(not(any(windows, target_os = "linux", target_os = "macos")))]
fn mount_points() -> Option<Vec<PathBuf>> {
    None
}

/// Every drive letter is a local volume here, because the canonical path of a
/// mapped network drive starts with its share.
#[cfg(windows)]
fn volume(path: &Path, _root: (u64, u128), top: (u64, u128)) -> Result<(bool, (u64, u128))> {
    use std::path::{Component, Prefix};
    let local = matches!(
        path.components().next(),
        Some(Component::Prefix(prefix))
            if matches!(prefix.kind(), Prefix::Disk(_) | Prefix::VerbatimDisk(_))
    );
    Ok((local, top))
}

#[cfg(all(unix, not(target_os = "linux")))]
fn volume(path: &Path, root: (u64, u128), _top: (u64, u128)) -> Result<(bool, (u64, u128))> {
    use std::{ffi::CStr, mem::MaybeUninit, os::unix::ffi::OsStrExt};
    let name = std::ffi::CString::new(path.as_os_str().as_bytes())?;
    let mut status = MaybeUninit::<libc::statfs>::uninit();
    // SAFETY: the path is NUL-terminated and the output has the right size.
    if unsafe { libc::statfs(name.as_ptr(), status.as_mut_ptr()) } != 0 {
        return Err(std::io::Error::last_os_error().into());
    }
    // SAFETY: the successful call initialized the structure and ended the name.
    let status = unsafe { status.assume_init() };
    // SAFETY: the same call wrote a NUL-terminated name.
    let kind = unsafe { CStr::from_ptr(status.f_fstypename.as_ptr()) };
    Ok((matches!(kind.to_bytes(), b"apfs" | b"hfs"), (root.0, 0)))
}

/// One directory inside one file system.
#[cfg(target_os = "linux")]
#[derive(Clone, Debug, PartialEq, Eq)]
struct Position {
    device: String,
    path: PathBuf,
    local: bool,
}

#[cfg(target_os = "linux")]
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Here {
    path: PathBuf,
    /// The objects of the directory, its parent, and so on to `/`.
    objects: Vec<(u64, u128)>,
    position: Position,
    /// Where the mount that shows this directory is attached.
    mount: PathBuf,
    mounted_below: bool,
    /// The mount shows the top of its file system, so `objects` holds every
    /// directory above this one in that file system.
    complete: bool,
    /// The file system is known to match names exactly.
    exact: bool,
}

#[cfg(target_os = "linux")]
impl Position {
    fn holds(&self, inner: &Self) -> Option<String> {
        if self.device != inner.device {
            return None;
        }
        relative(inner.path.strip_prefix(&self.path).ok()?, 0)
    }

    fn apart(&self, other: &Self) -> bool {
        if self.device == other.device {
            self.holds(other).is_none() && other.holds(self).is_none()
        } else {
            self.local && other.local
        }
    }
}

#[cfg(target_os = "linux")]
impl Here {
    /// Where `inner` lies below this directory, and whether a mount is attached
    /// on the way down.
    fn holds(&self, inner: &Self) -> Option<(String, bool)> {
        // This directory is one of the objects above `inner`, whatever names it.
        if let Some(depth) = self
            .objects
            .first()
            .and_then(|object| inner.objects.iter().position(|above| above == object))
        {
            let path = relative(&inner.path, inner.path.components().count() - depth)?;
            let boundary = inner.mount != self.mount
                || inner.objects[..=depth]
                    .iter()
                    .any(|object| object.0 != inner.objects[0].0);
            return Some((path, boundary));
        }
        if let Ok(tail) = inner.path.strip_prefix(&self.path) {
            let boundary = inner.mount != self.mount && inner.mount.starts_with(&self.path);
            return Some((relative(tail, 0)?, boundary));
        }
        // A bind mount shows the same directory at another path.
        Some((self.position.holds(&inner.position)?, false))
    }

    /// Called when neither holds the other by its objects, path or position.
    fn apart(&self, other: &Self) -> bool {
        let chains = self.complete
            && other.complete
            && !self.objects.is_empty()
            && !other.objects.is_empty();
        if self.position.device == other.position.device {
            chains || self.exact && other.exact && self.position.apart(&other.position)
        } else {
            chains && self.position.local && other.position.local
        }
    }

    fn exact(&self) -> bool {
        self.exact
    }
}

#[cfg(target_os = "linux")]
struct System {
    mounts: Vec<Mount>,
    objects: std::collections::BTreeMap<PathBuf, (u64, u128)>,
}

#[cfg(target_os = "linux")]
struct Mount {
    /// The mount ID and the ID of the mount it is attached to.
    id: u64,
    parent: u64,
    /// The device number of the file system, as `major:minor`.
    device: String,
    /// The directory of the file system that the mount shows.
    root: PathBuf,
    at: PathBuf,
    local: bool,
    /// A btrfs subvolume has its own device number, which the table does not
    /// list.
    subvolumes: bool,
    /// The file system is known to match names exactly.
    exact: bool,
}

#[cfg(target_os = "linux")]
impl System {
    fn read() -> Self {
        // Without the table nothing is located, so every pair stays unproven.
        Self {
            mounts: std::fs::read_to_string("/proc/self/mountinfo")
                .ok()
                .and_then(|text| mounts(&text).ok())
                .unwrap_or_default(),
            objects: std::collections::BTreeMap::new(),
        }
    }

    fn locate(&mut self, path: PathBuf, waits: &dyn Fn() -> bool) -> Result<Here> {
        let mut objects = Vec::new();
        for directory in path.ancestors() {
            let object = match self.objects.get(directory) {
                Some(object) => *object,
                None => {
                    anyhow::ensure!(waits(), "nobody waits for the place");
                    let object = identity(directory)?.object;
                    self.objects.insert(directory.to_path_buf(), object);
                    object
                }
            };
            objects.push(object);
        }
        let device = objects.first().context("root has no directory")?.0;
        here(&self.mounts, path, objects, |mount| {
            waits() && mount.shows(device)
        })
    }
}

/// `path` in the mount that shows it, with the objects above it. `shows`
/// compares the device of the directory with the mount.
#[cfg(target_os = "linux")]
fn here(
    mounts: &[Mount],
    path: PathBuf,
    objects: Vec<(u64, u128)>,
    shows: impl Fn(&Mount) -> bool,
) -> Result<Here> {
    let place = mounts
        .iter()
        .filter(|mount| path.starts_with(&mount.at))
        .map(|mount| mount.at.components().count())
        .max()
        .context("root has no mount")?;
    let stack: Vec<_> = mounts
        .iter()
        .enumerate()
        .filter(|(_, mount)| path.starts_with(&mount.at) && mount.at.components().count() == place)
        .collect();
    // The top of the stack: no other mount at the place is attached to it.
    let mut tops = stack.iter().filter(|(_, mount)| {
        !stack
            .iter()
            .any(|(_, other)| other.id != mount.id && other.parent == mount.id)
    });
    let &(index, own) = tops.next().context("root has no mount")?;
    anyhow::ensure!(
        tops.next().is_none(),
        "the mounts at the place of the root are not one stack"
    );
    // The device cannot tell which of several mounts of it shows the root.
    anyhow::ensure!(
        !stack
            .iter()
            .any(|(_, other)| other.id != own.id && other.device == own.device),
        "several mounts at the place of the root share its device"
    );
    anyhow::ensure!(
        !mounts[index + 1..]
            .iter()
            .any(|later| later.at != own.at && own.at.starts_with(&later.at)),
        "a later mount above hides the mount of the root"
    );
    anyhow::ensure!(shows(own), "the root is not on the mount found for it");
    let tail = path.strip_prefix(&own.at)?;
    let exact = own.exact;
    Ok(Here {
        objects,
        complete: own.root == Path::new("/"),
        exact,
        position: Position {
            device: own.device.clone(),
            path: if tail.as_os_str().is_empty() {
                own.root.clone()
            } else {
                own.root.join(tail)
            },
            local: own.local,
        },
        mount: own.at.clone(),
        mounted_below: mounts
            .iter()
            .any(|mount| mount.at != path && may_lie_below(&path, &mount.at, exact)),
        path,
    })
}

#[cfg(target_os = "linux")]
impl Mount {
    /// Whether a directory with this device number lies on this mount.
    fn shows(&self, device: u64) -> bool {
        let number = self.device.split_once(':').and_then(|(major, minor)| {
            let (major, minor) = (major.parse::<u64>().ok()?, minor.parse::<u64>().ok()?);
            // The encoding of `makedev` in the C library.
            Some(
                ((major & 0xfff) << 8)
                    | ((major & !0xfff) << 32)
                    | (minor & 0xff)
                    | ((minor & !0xff) << 12),
            )
        });
        number == Some(device)
            || self.subvolumes && identity(&self.at).is_ok_and(|mount| mount.object.0 == device)
    }
}

#[cfg(target_os = "linux")]
fn mounts(text: &str) -> Result<Vec<Mount>> {
    text.lines()
        .map(|line| {
            let (own, kind) = line.split_once(" - ").context("mount entry is cut")?;
            let mut own = own.split(' ');
            let mut next = || own.next().context("mount entry is short");
            let (id, parent) = (next()?.parse::<u64>()?, next()?.parse::<u64>()?);
            let (device, root, at) = (next()?, next()?, next()?);
            let mut kind = kind.splitn(3, ' ');
            let name = kind.next().context("mount entry has no type")?;
            let options = kind.nth(1).unwrap_or_default();
            // These types show only their own files. A Windows drive in WSL
            // shows that drive, and never a Linux file system.
            let local = matches!(
                name,
                "ext2" | "ext3" | "ext4" | "xfs" | "btrfs" | "zfs" | "f2fs" | "tmpfs"
            ) || name == "9p" && options.contains("aname=drvfs");
            // ext4, f2fs and xfs can fold case per directory or volume, and the
            // table does not say so; tmpfs says so in its options.
            let exact = matches!(name, "ext2" | "ext3" | "btrfs")
                || name == "tmpfs" && !options.split(',').any(|option| option == "casefold");
            Ok(Mount {
                id,
                parent,
                exact,
                device: device.into(),
                root: unescape(root)?,
                at: unescape(at)?,
                local,
                subvolumes: name == "btrfs",
            })
        })
        .collect()
}

/// The table writes a space, tab, newline and backslash as three octal digits.
#[cfg(target_os = "linux")]
fn unescape(text: &str) -> Result<PathBuf> {
    use std::os::unix::ffi::OsStringExt;
    let bytes = text.as_bytes();
    let (mut path, mut at) = (Vec::with_capacity(bytes.len()), 0);
    while at < bytes.len() {
        if bytes[at] == b'\\' {
            let digits = text.get(at + 1..at + 4).context("mount path escape")?;
            path.push(u8::from_str_radix(digits, 8)?);
            at += 4;
        } else {
            path.push(bytes[at]);
            at += 1;
        }
    }
    Ok(std::ffi::OsString::from_vec(path).into())
}

#[cfg(test)]
mod tests;
