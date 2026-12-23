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

    /// Capture a macOS process with its proc_pidinfo creation time.
    #[cfg(target_os = "macos")]
    pub fn open(pid: u32) -> Result<Self> {
        Self::capture(pid)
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

    pub fn image_path(&self) -> &Path {
        &self.image
    }

    pub fn is_live(&self) -> bool {
        let Ok(info) = process_info(self.pid) else {
            return false;
        };
        #[cfg(target_os = "linux")]
        if !pidfd_live(&self.handle).unwrap_or(false) {
            return false;
        }
        #[cfg(target_os = "macos")]
        if info.birth != self.birth {
            return false;
        }
        info.live && info.uid == effective_uid()
    }

    pub fn image_is_current(&self) -> bool {
        self.is_live()
            && process_image(self.pid).is_ok_and(|actual| actual == self.image)
            && self.is_live()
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

/// The parent and program image of one live process of this account, as the
/// kernel reports them now. The process chooses neither.
pub fn parent_and_image(pid: u32) -> Result<(u32, PathBuf)> {
    let info = process_info(pid)?;
    ensure!(info.live && info.uid == effective_uid(), "foreign process");
    Ok((info.parent, process_image(pid)?))
}

struct ProcessInfo {
    uid: libc::uid_t,
    parent: u32,
    #[cfg(target_os = "macos")]
    birth: u64,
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
    ensure!(fields.len() > 1, "truncated process stat");
    let status = std::fs::read_to_string(format!("/proc/{pid}/status"))?;
    let uid = status
        .lines()
        .find_map(|line| line.strip_prefix("Uid:"))
        .and_then(|line| line.split_ascii_whitespace().nth(1))
        .ok_or_else(|| io::Error::other("process uid unavailable"))?;
    Ok(ProcessInfo {
        uid: uid.parse()?,
        parent: fields[1].parse()?,
        live: !matches!(fields[0], "Z" | "X" | "x"),
    })
}

#[cfg(target_os = "linux")]
fn process_image(pid: u32) -> Result<PathBuf> {
    Ok(std::fs::read_link(format!("/proc/{pid}/exe"))?)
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
        parent: info.pbi_ppid,
        birth: info
            .pbi_start_tvsec
            .checked_mul(1_000_000)
            .and_then(|sec| sec.checked_add(info.pbi_start_tvusec))
            .ok_or_else(|| io::Error::other("process birth overflow"))?,
        live: info.pbi_status != libc::SZOMB,
    })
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_child_is_reported_below_this_process_with_its_own_image() -> Result<()> {
        let mut child = std::process::Command::new("/bin/cat")
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::null())
            .spawn()?;
        let observed = parent_and_image(child.id());
        drop(child.stdin.take());
        child.wait()?;
        let (parent, image) = observed?;
        assert_eq!(parent, std::process::id());
        assert_eq!(image, Path::new("/bin/cat").canonicalize()?);
        // Reaped: the number names no process that could be reported.
        assert!(parent_and_image(child.id()).is_err());
        Ok(())
    }
}
