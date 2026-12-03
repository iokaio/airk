// SPDX-License-Identifier: Apache-2.0
//! Same-account Unix socket peers and retained process witnesses.
use anyhow::{Result, ensure};
use std::{
    io,
    os::fd::AsRawFd,
    path::{Path, PathBuf},
};

#[cfg(target_os = "linux")]
use std::os::{
    fd::{FromRawFd, OwnedFd},
    unix::net::UnixStream,
};

#[cfg(target_os = "linux")]
#[derive(Debug)]
pub struct SocketPeerProofUnavailable;

#[cfg(target_os = "linux")]
impl std::fmt::Display for SocketPeerProofUnavailable {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("the kernel cannot retain a native process witness for this peer")
    }
}

#[cfg(target_os = "linux")]
impl std::error::Error for SocketPeerProofUnavailable {}

/// Check availability before offering a route that accepts arbitrary peers.
#[cfg(target_os = "linux")]
pub fn require_socket_peer_proof() -> Result<()> {
    let (probe, _peer) = UnixStream::pair()?;
    socket_pidfd(&probe).map(drop)
}

/// Probe the capabilities needed by the inherited owner channel. Passing
/// only means the necessary kernel operations are available.
#[cfg(target_os = "linux")]
pub fn require_inherited_owner_proof() -> Result<()> {
    match require_socket_peer_proof() {
        Err(error) if error.is::<SocketPeerProofUnavailable>() => pidfd(std::process::id())
            .map(drop)
            .map_err(|_| SocketPeerProofUnavailable.into()),
        result => result,
    }
}

pub struct UnixPeer {
    pid: u32,
    #[cfg(target_os = "macos")]
    birth: u64,
    image: PathBuf,
    #[cfg(target_os = "linux")]
    handle: OwnedFd,
}

impl UnixPeer {
    pub fn from_socket(socket: &impl AsRawFd) -> Result<Self> {
        let (_, pid) = socket_credentials(socket)?;
        #[cfg(target_os = "linux")]
        let process = Self::capture(pid, socket_pidfd(socket)?)?;
        #[cfg(target_os = "macos")]
        let process = Self::open(pid)?;
        let (_, current) = socket_credentials(socket)?;
        ensure!(pid == current && process.is_live(), "socket peer changed");
        Ok(process)
    }

    /// Authenticate an inherited stdio socket whose other endpoint belongs
    /// to this host's direct native launcher. Never use for accepted sockets.
    pub fn from_inherited_parent(socket: &impl AsRawFd) -> Result<Self> {
        #[cfg(target_os = "linux")]
        {
            let parent = parent_pid();
            let (_, pid) = socket_credentials(socket)?;
            ensure!(pid == parent, "socket peer is not the direct parent");
            let peer = match socket_pidfd(socket) {
                Ok(handle) => Self::capture(pid, handle)?,
                Err(error) if error.is::<SocketPeerProofUnavailable>() => {
                    let handle = retain_parent_handle(pid, parent_pid, pidfd)?;
                    let peer = Self::capture(pid, handle)?;
                    // SAFETY: getpgrp reads the calling process's group.
                    let group = unsafe { libc::getpgrp() } as u32;
                    ensure!(peer.in_group(group), "inherited parent group differs");
                    peer
                }
                Err(error) => return Err(error),
            };
            ensure!(parent_pid() == parent && peer.is_live(), "launcher exited");
            Ok(peer)
        }
        #[cfg(target_os = "macos")]
        Self::from_socket(socket)
    }

    /// Capture a macOS process with its proc_pidinfo creation time.
    #[cfg(target_os = "macos")]
    pub fn open(pid: u32) -> Result<Self> {
        Self::capture(pid)
    }

    /// Retain a process AIRK spawned. While the child has not been waited on
    /// or reaped, its PID cannot be recycled.
    #[cfg(target_os = "linux")]
    pub fn from_child(child: &mut std::process::Child) -> Result<Self> {
        ensure!(child.try_wait()?.is_none(), "child process exited");
        Self::capture(child.id(), pidfd(child.id())?)
    }

    /// Take custody of a pidfd sent by an already authenticated native peer.
    /// The caller must establish that the peer is authorized to relay it.
    #[cfg(target_os = "linux")]
    pub fn from_relayed_pidfd(pid: u32, handle: OwnedFd) -> Result<Self> {
        let info = std::fs::read_to_string(format!("/proc/self/fdinfo/{}", handle.as_raw_fd()))?;
        let observed = info
            .lines()
            .find_map(|line| line.strip_prefix("Pid:"))
            .and_then(|value| value.trim().parse::<u32>().ok());
        ensure!(pid > 1 && observed == Some(pid), "invalid relayed pidfd");
        // SAFETY: Signal zero checks the native handle without signalling it.
        ensure!(
            unsafe {
                libc::syscall(
                    libc::SYS_pidfd_send_signal,
                    handle.as_raw_fd(),
                    0,
                    std::ptr::null::<libc::siginfo_t>(),
                    0,
                )
            } == 0,
            "relayed pidfd is not live"
        );
        Self::capture(pid, handle)
    }

    #[cfg(target_os = "linux")]
    pub fn duplicate_pidfd(&self) -> io::Result<OwnedFd> {
        self.handle.try_clone()
    }

    /// Check an authenticated server witness against the current child's live
    /// ancestry. Numeric intermediate observations are bracketed by pidfds.
    #[cfg(target_os = "linux")]
    pub fn is_live_ancestor(&self) -> bool {
        let own_pid = std::process::id();
        let Ok(child) = pidfd(own_pid)
            .map_err(anyhow::Error::from)
            .and_then(|handle| Self::capture(own_pid, handle))
        else {
            return false;
        };
        let mut lineage = vec![child];
        for _ in 0..64 {
            let child = lineage.last().expect("nonempty process lineage");
            let Some(parent_pid) = child.parent_pid().filter(|pid| *pid > 1) else {
                return false;
            };
            if parent_pid == self.pid {
                return self.is_live()
                    && child.parent_pid() == Some(self.pid)
                    && lineage.iter().all(Self::is_live)
                    && self.image_is_current();
            }
            let Ok(parent) = pidfd(parent_pid)
                .map_err(anyhow::Error::from)
                .and_then(|handle| Self::capture(parent_pid, handle))
            else {
                return false;
            };
            if child.parent_pid() != Some(parent_pid) || !parent.is_live() {
                return false;
            }
            lineage.push(parent);
        }
        false
    }

    fn capture(pid: u32, #[cfg(target_os = "linux")] handle: OwnedFd) -> Result<Self> {
        let info = process_info(pid)?;
        ensure!(info.live && info.uid == effective_uid(), "foreign process");
        #[cfg(target_os = "macos")]
        ensure!(info.birth != 0, "process birth unavailable");
        let peer = Self {
            pid,
            #[cfg(target_os = "macos")]
            birth: info.birth,
            image: process_image(pid)?,
            #[cfg(target_os = "linux")]
            handle,
        };
        ensure!(peer.is_live(), "process changed during observation");
        Ok(peer)
    }

    pub fn pid(&self) -> u32 {
        self.pid
    }

    #[cfg(target_os = "macos")]
    pub fn birth(&self) -> u64 {
        self.birth
    }

    /// Observe two retained witnesses to the same live process.
    pub fn same_live_process(&self, other: &Self) -> bool {
        if self.pid != other.pid {
            return false;
        }
        #[cfg(target_os = "macos")]
        if self.birth != other.birth {
            return false;
        }
        // On Linux both pidfds must be live over the same observation.
        self.is_live() && other.is_live() && self.is_live()
    }

    pub fn image_path(&self) -> &Path {
        &self.image
    }

    pub fn is_live(&self) -> bool {
        self.live_info().is_some()
    }

    pub fn image_is_current(&self) -> bool {
        self.is_live()
            && process_image(self.pid).is_ok_and(|actual| actual == self.image)
            && self.is_live()
    }

    pub fn parent_pid(&self) -> Option<u32> {
        Some(self.live_info()?.parent)
    }

    pub fn in_group(&self, group: u32) -> bool {
        group > 1 && self.live_info().is_some_and(|info| info.group == group)
    }

    fn live_info(&self) -> Option<ProcessInfo> {
        let info = process_info(self.pid).ok()?;
        #[cfg(target_os = "linux")]
        if !pidfd_live(&self.handle).ok()? {
            return None;
        }
        #[cfg(target_os = "macos")]
        if info.birth != self.birth {
            return None;
        }
        (info.live && info.uid == effective_uid()).then_some(info)
    }
}

fn effective_uid() -> libc::uid_t {
    // SAFETY: read-only query with no arguments.
    unsafe { libc::geteuid() }
}

fn socket_option<T: Copy>(socket: &impl AsRawFd, level: i32, option: i32) -> Result<T> {
    let mut value = std::mem::MaybeUninit::<T>::uninit();
    let mut size = std::mem::size_of::<T>() as libc::socklen_t;
    // SAFETY: internal callers select the exact ABI type for each option.
    let observed = unsafe {
        libc::getsockopt(
            socket.as_raw_fd(),
            level,
            option,
            value.as_mut_ptr().cast(),
            &mut size,
        )
    };
    if observed != 0 {
        return Err(io::Error::last_os_error().into());
    }
    ensure!(
        size as usize == std::mem::size_of::<T>(),
        "invalid socket credential length"
    );
    Ok(unsafe { value.assume_init() })
}

#[cfg(target_os = "linux")]
fn socket_pidfd(socket: &impl AsRawFd) -> Result<OwnedFd> {
    match socket_option::<i32>(socket, libc::SOL_SOCKET, libc::SO_PEERPIDFD) {
        Ok(fd) => {
            ensure!(fd >= 0, "socket peer process handle unavailable");
            // SAFETY: SO_PEERPIDFD returned a fresh descriptor owned by us.
            Ok(unsafe { OwnedFd::from_raw_fd(fd) })
        }
        Err(error)
            if error
                .downcast_ref::<io::Error>()
                .is_some_and(|error| error.raw_os_error() == Some(libc::ENOPROTOOPT)) =>
        {
            Err(SocketPeerProofUnavailable.into())
        }
        Err(error) => Err(error),
    }
}

#[cfg(target_os = "linux")]
fn parent_pid() -> u32 {
    // SAFETY: getppid only observes the current kernel parent relationship.
    unsafe { libc::getppid() as u32 }
}

#[cfg(target_os = "linux")]
fn retain_parent_handle<T>(
    socket_pid: u32,
    mut observe_parent: impl FnMut() -> u32,
    open_pidfd: impl FnOnce(u32) -> io::Result<T>,
) -> Result<T> {
    let parent = observe_parent();
    ensure!(
        parent > 1 && parent == socket_pid,
        "socket peer is not the direct parent"
    );
    let handle = open_pidfd(parent).map_err(|_| SocketPeerProofUnavailable)?;
    // Reparenting assigns the child to an already live process. If the
    // parent PID has not changed around pidfd_open, the numeric lookup
    // was for our direct parent, even if another PID can be recycled.
    ensure!(
        observe_parent() == parent,
        "launcher exited or child reparented"
    );
    Ok(handle)
}

pub(crate) fn socket_credentials(socket: &impl AsRawFd) -> Result<(libc::uid_t, u32)> {
    #[cfg(target_os = "linux")]
    let (uid, pid) = {
        let cred: libc::ucred = socket_option(socket, libc::SOL_SOCKET, libc::SO_PEERCRED)?;
        (cred.uid, cred.pid)
    };
    #[cfg(target_os = "macos")]
    let (uid, pid) = {
        let cred: libc::xucred = socket_option(socket, libc::SOL_LOCAL, libc::LOCAL_PEERCRED)?;
        let pid: libc::pid_t = socket_option(socket, libc::SOL_LOCAL, libc::LOCAL_PEERPID)?;
        let (mut uid, mut gid) = (0, 0);
        // SAFETY: the socket is retained and the outputs are initialized.
        ensure!(
            unsafe { libc::getpeereid(socket.as_raw_fd(), &mut uid, &mut gid) } == 0
                && cred.cr_version == libc::XUCRED_VERSION
                && cred.cr_uid == uid,
            "inconsistent socket peer credentials"
        );
        (uid, pid)
    };
    ensure!(uid == effective_uid() && pid > 1, "foreign socket peer");
    Ok((uid, pid.try_into()?))
}

struct ProcessInfo {
    uid: libc::uid_t,
    #[cfg(target_os = "macos")]
    birth: u64,
    parent: u32,
    group: u32,
    live: bool,
}

#[cfg(target_os = "linux")]
fn process_info(pid: u32) -> Result<ProcessInfo> {
    let stat = std::fs::read(format!("/proc/{pid}/stat"))?;
    // comm can contain spaces, line breaks and closing parentheses.
    let end = stat
        .iter()
        .rposition(|b| *b == b')')
        .ok_or_else(|| io::Error::other("invalid process stat"))?;
    let fields = std::str::from_utf8(&stat[end + 1..])?
        .split_ascii_whitespace()
        .collect::<Vec<_>>();
    ensure!(fields.len() >= 3, "truncated process stat");
    let status = std::fs::read_to_string(format!("/proc/{pid}/status"))?;
    let uid = status
        .lines()
        .find_map(|line| line.strip_prefix("Uid:"))
        .and_then(|line| line.split_ascii_whitespace().nth(1))
        .ok_or_else(|| io::Error::other("process uid unavailable"))?;
    Ok(ProcessInfo {
        uid: uid.parse()?,
        parent: fields[1].parse()?,
        group: fields[2].parse()?,
        live: !matches!(fields[0], "Z" | "X" | "x"),
    })
}

#[cfg(target_os = "linux")]
fn process_image(pid: u32) -> Result<PathBuf> {
    Ok(std::fs::read_link(format!("/proc/{pid}/exe"))?)
}

#[cfg(target_os = "linux")]
pub(crate) fn pidfd(pid: u32) -> io::Result<OwnedFd> {
    let pid = libc::pid_t::try_from(pid).map_err(io::Error::other)?;
    // SAFETY: kernel returns a fresh owned descriptor or an errno.
    let fd = unsafe { libc::syscall(libc::SYS_pidfd_open, pid, 0) };
    if fd < 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(unsafe { OwnedFd::from_raw_fd(fd as i32) })
}

#[cfg(target_os = "linux")]
fn pidfd_live(handle: &OwnedFd) -> io::Result<bool> {
    let mut observation = libc::pollfd {
        fd: handle.as_raw_fd(),
        events: libc::POLLIN,
        revents: 0,
    };
    // SAFETY: one initialized pollfd and a non-blocking observation.
    match unsafe { libc::poll(&mut observation, 1, 0) } {
        0 => Ok(true),
        1 => Ok(false),
        _ => Err(io::Error::last_os_error()),
    }
}

#[cfg(target_os = "macos")]
fn process_info(pid: u32) -> Result<ProcessInfo> {
    let mut info = std::mem::MaybeUninit::<libc::proc_bsdinfo>::uninit();
    let size = std::mem::size_of::<libc::proc_bsdinfo>() as i32;
    // SAFETY: exactly the native output layout for PROC_PIDTBSDINFO.
    let bytes = unsafe {
        libc::proc_pidinfo(
            pid.try_into()?,
            libc::PROC_PIDTBSDINFO,
            0,
            info.as_mut_ptr().cast(),
            size,
        )
    };
    ensure!(bytes == size, "process identity unavailable");
    let info = unsafe { info.assume_init() };
    ensure!(info.pbi_pid == pid, "process identity differs");
    Ok(ProcessInfo {
        uid: info.pbi_uid,
        birth: info
            .pbi_start_tvsec
            .checked_mul(1_000_000)
            .and_then(|sec| sec.checked_add(info.pbi_start_tvusec))
            .ok_or_else(|| io::Error::other("process birth overflow"))?,
        parent: info.pbi_ppid,
        group: info.pbi_pgid,
        live: info.pbi_status != libc::SZOMB,
    })
}

#[cfg(all(test, target_os = "linux"))]
mod tests {
    use super::{SocketPeerProofUnavailable, retain_parent_handle};
    use std::{cell::Cell, io};

    #[test]
    fn parent_fallback_refuses_a_reused_numeric_pid() {
        let parent = Cell::new(41);
        let proof = retain_parent_handle(
            41,
            || parent.get(),
            |pid| {
                assert_eq!(pid, 41);
                // The original parent exits. The child is reparented to
                // an existing ancestor while the old PID is recycled.
                parent.set(42);
                Ok(pid)
            },
        );
        assert!(proof.is_err());
        assert!(
            retain_parent_handle(
                41,
                || 42,
                |_| -> io::Result<()> { panic!("a stale socket PID must not be opened") }
            )
            .is_err()
        );
    }

    #[test]
    fn parent_fallback_requires_a_pidfd_and_an_unchanged_parent() {
        let retained = retain_parent_handle(41, || 41, Ok).unwrap();
        assert_eq!(retained, 41);
        for errno in [libc::ENOSYS, libc::ESRCH] {
            let error = retain_parent_handle(
                41,
                || 41,
                |_| -> io::Result<()> { Err(io::Error::from_raw_os_error(errno)) },
            )
            .unwrap_err();
            assert!(error.is::<SocketPeerProofUnavailable>());
        }
    }
}

#[cfg(target_os = "macos")]
fn process_image(pid: u32) -> Result<PathBuf> {
    use std::os::unix::ffi::OsStrExt;

    let mut bytes = [0u8; 4096];
    // SAFETY: writable native path buffer.
    let result = unsafe {
        libc::proc_pidpath(
            pid.try_into()?,
            bytes.as_mut_ptr().cast(),
            bytes.len() as u32,
        )
    };
    let end = bytes
        .iter()
        .position(|&byte| byte == 0)
        .unwrap_or(bytes.len());
    ensure!(
        result > 0 && (1..bytes.len()).contains(&end),
        "process image unavailable"
    );
    Ok(std::ffi::OsStr::from_bytes(&bytes[..end]).into())
}
