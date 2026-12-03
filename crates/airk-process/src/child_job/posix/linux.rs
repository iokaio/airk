// SPDX-License-Identifier: Apache-2.0
//! Linux's delegated cgroup and the independent orphan-reaping fallback.
use crate::unix_peer::pidfd;
use anyhow::{Result, ensure};
use std::{
    fs::{self, File, OpenOptions},
    io::{self, Write},
    os::{
        fd::AsRawFd,
        unix::process::{CommandExt, ExitStatusExt},
    },
    path::{Component, Path, PathBuf},
    process::{Child, Command, ExitStatus},
    time::Duration,
};

pub(super) struct Cgroup {
    path: PathBuf,
    kill: File,
}

impl Cgroup {
    fn try_create() -> Option<Self> {
        let memberships = fs::read_to_string("/proc/self/cgroup").ok()?;
        let group = Path::new(
            memberships
                .lines()
                .find_map(|line| line.strip_prefix("0::"))?,
        );
        if group
            .components()
            .any(|part| matches!(part, Component::ParentDir))
        {
            return None;
        }
        let mounts = fs::read_to_string("/proc/self/mountinfo").ok()?;
        for mount in mounts.lines() {
            let (fields, filesystem) = mount.split_once(" - ")?;
            if !filesystem.starts_with("cgroup2 ") {
                continue;
            }
            let mut fields = fields.split_ascii_whitespace().skip(3);
            let root = Path::new(fields.next()?);
            let mountpoint = Path::new(fields.next()?);
            // mountinfo quotes unusual paths with octal escapes. Use other
            // candidate mounts when the reported path cannot be resolved.
            let Ok(relative) = group.strip_prefix(root) else {
                continue;
            };
            let path = mountpoint
                .join(relative)
                .join(format!("airk-workbench-{}", std::process::id()));
            if fs::create_dir(&path).is_err() {
                continue;
            }
            let kill = OpenOptions::new()
                .write(true)
                .open(path.join("cgroup.kill"));
            if let Ok(kill) = kill
                && path.join("cgroup.events").is_file()
            {
                return Some(Self { path, kill });
            }
            let _ = fs::remove_dir(path);
        }
        None
    }

    pub(super) fn kill(&self) {
        let _ = (&self.kill).write_all(b"1");
    }

    fn empty(&self) -> Result<bool> {
        let events = fs::read_to_string(self.path.join("cgroup.events"))?;
        let populated = events
            .lines()
            .find_map(|line| line.strip_prefix("populated "));
        match populated {
            Some("0") => Ok(true),
            Some("1") => Ok(false),
            _ => anyhow::bail!("cgroup population unavailable"),
        }
    }
}

impl Drop for Cgroup {
    fn drop(&mut self) {
        let _ = fs::remove_dir(&self.path);
    }
}

pub(super) fn prepare(command: &mut Command) -> Result<Option<Cgroup>> {
    // SAFETY: sole reaper process before launching any descendants.
    ensure!(
        unsafe { libc::prctl(libc::PR_SET_CHILD_SUBREAPER, 1, 0, 0, 0) } == 0,
        "child subreaper unavailable: {}",
        io::Error::last_os_error()
    );
    let pid = std::process::id();
    let _ = pidfd(pid)?;
    // The fallback must be able to enumerate independently adopted children.
    let _ = File::open(format!("/proc/self/task/{pid}/children"))?;
    let Some(cgroup) = Cgroup::try_create() else {
        return Ok(None);
    };
    let Ok(procs) = OpenOptions::new()
        .write(true)
        .open(cgroup.path.join("cgroup.procs"))
    else {
        return Ok(None);
    };
    let limit = cgroup.path.join("pids.max");
    if limit.exists() && fs::write(limit, super::LIMIT.to_string()).is_err() {
        return Ok(None);
    }
    // SAFETY: this pre-exec closure uses only async-signal-safe write, through
    // a close-on-exec descriptor opened before the child was created.
    unsafe {
        command.pre_exec(move || {
            if libc::write(procs.as_raw_fd(), b"0".as_ptr().cast(), 1) == 1 {
                Ok(())
            } else {
                Err(io::Error::last_os_error())
            }
        });
    }
    Ok(Some(cgroup))
}

pub(super) fn drain(mut leader: Child, cgroup: Option<Cgroup>) -> Result<ExitStatus> {
    let pid = leader.id();
    // The unreaped direct child reserves this numeric group name.
    // Subsequent cleanup uses only exact adopted children, including setsid
    // descendants. A group signal alone cannot prove that the tree is empty.
    let _ = unsafe { libc::kill(-(pid as libc::pid_t), libc::SIGKILL) };
    if let Some(cgroup) = &cgroup {
        cgroup.kill();
    }

    let mut leader_status = None;
    let children = format!("/proc/self/task/{}/children", std::process::id());
    loop {
        // This sole reaper neither spawns nor reaps concurrently. While a
        // direct child is in the snapshot its PID cannot be reused here.
        if let Ok(snapshot) = fs::read_to_string(&children) {
            for child in snapshot
                .split_ascii_whitespace()
                .filter_map(|text| text.parse::<u32>().ok())
            {
                if let Ok(handle) = pidfd(child) {
                    // SAFETY: the pidfd retains this precise direct child.
                    let _ = unsafe {
                        libc::syscall(
                            libc::SYS_pidfd_send_signal,
                            handle.as_raw_fd(),
                            libc::SIGKILL,
                            std::ptr::null::<libc::siginfo_t>(),
                            0,
                        )
                    };
                }
            }
        }
        let mut status = 0;
        // SAFETY: this single-threaded process independently owns all children.
        let reaped = unsafe { libc::waitpid(-1, &mut status, libc::WNOHANG) };
        if reaped > 0 {
            if reaped as u32 == pid {
                leader_status = Some(ExitStatus::from_raw(status));
            }
            continue;
        }
        if reaped < 0 {
            let error = io::Error::last_os_error();
            if error.raw_os_error() == Some(libc::ECHILD) {
                break;
            }
            if error.kind() != io::ErrorKind::Interrupted {
                return Err(error.into());
            }
        }
        // If /proc's children file is unavailable, still signal the exact
        // direct vendor through std's retained child ownership.
        if leader_status.is_none() {
            let _ = leader.kill();
        }
        std::thread::park_timeout(Duration::from_millis(5));
    }
    if let Some(cgroup) = cgroup {
        while !cgroup.empty()? {
            cgroup.kill();
            std::thread::park_timeout(Duration::from_millis(5));
        }
    }
    leader_status.ok_or_else(|| io::Error::other("missing vendor exit status").into())
}
