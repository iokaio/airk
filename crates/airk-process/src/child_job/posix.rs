// SPDX-License-Identifier: Apache-2.0
//! Temporary POSIX Workbench containment. The reaper outlives its owner's socket.
#[cfg(target_os = "macos")]
use crate::child_group::GroupChild;
use crate::child_group::{peek, require_waitable_children};
use anyhow::{Context, Result, ensure};
use std::{
    collections::BTreeMap,
    ffi::OsString,
    fs::{File, OpenOptions},
    io::{self, Read, Write},
    net::Shutdown,
    os::{
        fd::{AsRawFd, FromRawFd, IntoRawFd},
        unix::{
            net::UnixStream,
            process::{CommandExt, ExitStatusExt},
        },
    },
    path::Path,
    process::{Child, Command, ExitStatus, Stdio},
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

#[cfg(target_os = "linux")]
mod linux;

pub const REAPER_ROLE: &str = "__workbench-process-reaper";
const START_TIMEOUT: Duration = Duration::from_secs(3);
const TICK: Duration = Duration::from_millis(10);
const LIMIT: usize = 32;

pub struct PosixJob {
    state: Mutex<JobState>,
    reaper: std::path::PathBuf,
}

#[derive(Default)]
struct JobState {
    closing: bool,
    domains: Vec<Arc<Mutex<Domain>>>,
}

struct Domain {
    reaper: Child,
    control: UnixStream,
    group: u32,
    status: Option<ExitStatus>,
    bytes: [u8; 4],
    read: usize,
    drained: bool,
}

pub struct PosixJobChild {
    domain: Arc<Mutex<Domain>>,
    pid: u32,
    pub stdin: Option<File>,
    pub stdout: Option<File>,
    pub stderr: Option<File>,
}

impl PosixJob {
    pub fn unassigned() -> Result<Self> {
        Self::with_reaper(std::env::current_exe()?)
    }

    /// The explicitly chosen image must implement the private reaper role.
    pub fn with_reaper(reaper: std::path::PathBuf) -> Result<Self> {
        ensure!(reaper.is_absolute(), "absolute reaper executable required");
        Ok(Self {
            state: Mutex::default(),
            reaper,
        })
    }

    pub fn spawn_guarded_command(
        &self,
        program: &Path,
        args: &[String],
        cwd: &Path,
        environment: &BTreeMap<String, String>,
    ) -> Result<PosixJobChild> {
        self.spawn(None, program, args, cwd, environment)
    }

    pub fn spawn_guarded_nested_command(
        &self,
        outer: &Self,
        program: &Path,
        args: &[String],
        cwd: &Path,
        environment: &BTreeMap<String, String>,
    ) -> Result<PosixJobChild> {
        ensure!(!std::ptr::eq(self, outer), "nested jobs must be distinct");
        self.spawn(Some(outer), program, args, cwd, environment)
    }

    fn spawn(
        &self,
        outer: Option<&Self>,
        program: &Path,
        args: &[String],
        cwd: &Path,
        environment: &BTreeMap<String, String>,
    ) -> Result<PosixJobChild> {
        ensure!(
            program.is_absolute() && cwd.is_absolute(),
            "absolute launch paths required"
        );
        let mut outer = outer.map(Self::lock).transpose()?;
        if let Some(outer) = &mut outer {
            outer
                .domains
                .retain(|domain| !domain.lock().is_ok_and(|domain| domain.drained));
        }
        let mut leaf = self.lock()?;
        ensure!(
            !leaf.closing
                && leaf.domains.is_empty()
                && outer
                    .as_ref()
                    .is_none_or(|job| !job.closing && job.domains.len() < LIMIT),
            "owned process admission closed"
        );
        let child = PosixJobChild::spawn(&self.reaper, program, args, cwd, environment)?;
        if let Some(outer) = &mut outer {
            outer.domains.push(child.domain.clone());
        }
        leaf.domains.push(child.domain.clone());
        Ok(child)
    }

    fn lock(&self) -> io::Result<std::sync::MutexGuard<'_, JobState>> {
        self.state
            .lock()
            .map_err(|_| io::Error::other("owned process job unavailable"))
    }

    /// Observe a live, same-owner peer in a group whose leader the reaper still owns.
    pub fn contains_live_process(&self, peer: &crate::unix_peer::UnixPeer) -> bool {
        self.lock().is_ok_and(|state| {
            !state.closing
                && state.domains.iter().any(|domain| {
                    domain.lock().is_ok_and(|mut domain| {
                        !domain.drained
                            && domain.reaper.try_wait().is_ok_and(|exit| exit.is_none())
                            && peer.in_group(domain.group)
                    })
                })
        })
    }

    pub fn terminate_and_wait(&self, timeout: Duration) -> Result<()> {
        let deadline = Instant::now()
            .checked_add(timeout)
            .ok_or_else(|| io::Error::other("owned job deadline overflow"))?;
        let domains = {
            let mut state = self.lock()?;
            state.closing = true;
            state.domains.clone()
        };
        // Signal every leaf before observing any of them. A stuck leaf cannot
        // prevent stopping the coordinator or a sibling.
        for domain in &domains {
            if let Ok(domain) = domain.lock() {
                let _ = domain.control.shutdown(Shutdown::Write);
            }
        }
        loop {
            let mut settled = true;
            for domain in &domains {
                let mut domain = domain
                    .lock()
                    .map_err(|_| io::Error::other("reaper unavailable"))?;
                if !domain.drained {
                    if let Some(status) = domain.reaper.try_wait()? {
                        ensure!(status.success(), "reaper exited without confirming drain");
                        domain.drained = true;
                    } else {
                        settled = false;
                    }
                }
            }
            if settled {
                return Ok(());
            }
            ensure!(
                Instant::now() < deadline,
                "owned POSIX descendants have not exited"
            );
            std::thread::park_timeout(TICK.min(deadline.saturating_duration_since(Instant::now())));
        }
    }
}

impl Drop for PosixJob {
    fn drop(&mut self) {
        // Closing every control socket is also the abrupt-owner-loss fallback.
        // Retry unknown drain while this live host still owns the capacity.
        while self.terminate_and_wait(Duration::from_secs(2)).is_err() {
            std::thread::park_timeout(Duration::from_millis(100));
        }
    }
}

impl PosixJobChild {
    fn spawn(
        reaper_program: &Path,
        program: &Path,
        args: &[String],
        cwd: &Path,
        environment: &BTreeMap<String, String>,
    ) -> Result<Self> {
        require_waitable_children()?;
        let (mut control, peer) = UnixStream::pair()?;
        control.set_read_timeout(Some(START_TIMEOUT))?;
        let fd = peer.as_raw_fd();
        let mut command = Command::new(reaper_program);
        command
            .args([REAPER_ROLE, &fd.to_string()])
            .arg(program)
            .args(args)
            .current_dir(cwd)
            .env_clear()
            .envs(environment)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        // SAFETY: these async-signal-safe calls touch only the private child end
        // and the new child session. Other processes keep close-on-exec set.
        unsafe {
            command.pre_exec(move || {
                if libc::setsid() < 0 || libc::fcntl(fd, libc::F_SETFD, 0) < 0 {
                    return Err(io::Error::last_os_error());
                }
                Ok(())
            });
        }
        let mut reaper = command.spawn()?;
        drop(peer);
        let mut bytes = [0; 4];
        let startup = control
            .read_exact(&mut bytes)
            .map_err(|error| match error.kind() {
                // SO_RCVTIMEO can expire with EAGAIN on a blocking socket.
                io::ErrorKind::WouldBlock => io::Error::new(io::ErrorKind::TimedOut, error),
                _ => error,
            })
            .and_then(|()| control.set_nonblocking(true));
        let pid = u32::from_ne_bytes(bytes);
        if let Err(error) = startup {
            // A late reaper may already have launched the vendor. EOF asks it
            // to clean up; killing the reaper would discard that ownership.
            drop(control);
            let _ = reaper.wait();
            return Err(error).context("receive the private Workbench reaper's startup identity");
        }
        ensure!(pid > 1, "invalid owned process identity");
        let stdin = reaper.stdin.take().map(pipe_file);
        let stdout = reaper.stdout.take().map(pipe_file);
        let stderr = reaper.stderr.take().map(pipe_file);
        Ok(Self {
            pid,
            stdin,
            stdout,
            stderr,
            domain: Arc::new(Mutex::new(Domain {
                reaper,
                control,
                group: pid,
                status: None,
                bytes: [0; 4],
                read: 0,
                drained: false,
            })),
        })
    }

    pub fn id(&self) -> u32 {
        self.pid
    }

    pub fn assigned_to(&self, job: &PosixJob) -> io::Result<bool> {
        Ok(job
            .lock()?
            .domains
            .iter()
            .any(|domain| Arc::ptr_eq(domain, &self.domain)))
    }

    pub fn try_wait(&mut self) -> io::Result<Option<ExitStatus>> {
        let mut domain = self
            .domain
            .lock()
            .map_err(|_| io::Error::other("reaper unavailable"))?;
        let Domain {
            control,
            status,
            bytes,
            read,
            ..
        } = &mut *domain;
        if status.is_none() {
            match control.read(&mut bytes[*read..]) {
                Ok(0) => return Err(io::Error::other("reaper lost the vendor exit observation")),
                Ok(count) => {
                    *read += count;
                    if *read == bytes.len() {
                        *status = Some(ExitStatus::from_raw(i32::from_ne_bytes(*bytes)));
                    }
                }
                Err(error)
                    if matches!(
                        error.kind(),
                        io::ErrorKind::Interrupted | io::ErrorKind::WouldBlock
                    ) => {}
                Err(error) => return Err(error),
            }
        }
        Ok(*status)
    }
}

fn pipe_file(handle: impl IntoRawFd) -> File {
    // SAFETY: transfer ownership of the pipe descriptor.
    unsafe { File::from_raw_fd(handle.into_raw_fd()) }
}

/// Enter before the CLI starts any threads. Only the launcher's authenticated
/// inherited socket can authorize this internal role.
pub fn serve_reaper(mut args: impl Iterator<Item = OsString>) -> Result<()> {
    let fd: i32 = args
        .next()
        .and_then(|s| s.into_string().ok())
        .ok_or_else(|| io::Error::other("reaper descriptor missing"))?
        .parse()?;
    ensure!(fd >= 3, "invalid reaper descriptor");
    // SAFETY: the launcher passes exactly one owned inherited socket descriptor.
    ensure!(
        unsafe { libc::fcntl(fd, libc::F_SETFD, libc::FD_CLOEXEC) } == 0,
        "cannot protect reaper descriptor"
    );
    let mut control = unsafe { UnixStream::from_raw_fd(fd) };
    let (_, owner) = crate::unix_peer::socket_credentials(&control)?;
    ensure!(
        owner > 1
            && owner == unsafe { libc::getppid() } as u32
            && unsafe { libc::getsid(0) == libc::getpid() },
        "reaper launcher identity differs"
    );
    let program = args
        .next()
        .ok_or_else(|| io::Error::other("reaper executable missing"))?;
    ensure!(
        Path::new(&program).is_absolute(),
        "absolute executable required"
    );

    let mut command = Command::new(program);
    command.args(args);
    let null = OpenOptions::new()
        .read(true)
        .write(true)
        .open("/dev/null")?;
    #[cfg(target_os = "linux")]
    let cgroup = linux::prepare(&mut command)?;
    #[cfg(target_os = "linux")]
    let child = command.process_group(0).spawn()?;
    #[cfg(target_os = "macos")]
    let mut child = GroupChild::spawn(&mut command)?;

    // Once the vendor is running, no error may abandon its native reaper.
    let result = (|| {
        // SAFETY: the guardian no longer needs the vendor's streams. Keep the
        // control socket private, and leave descriptor numbers 0–2 occupied.
        for fd in 0..=2 {
            if unsafe { libc::dup2(null.as_raw_fd(), fd) } < 0 {
                return Err(io::Error::last_os_error());
            }
        }
        control.write_all(&child.id().to_ne_bytes())?;
        control.set_read_timeout(Some(TICK))?;
        let mut heartbeat = [0];
        let mut reported = false;
        loop {
            if !reported && let Some(status) = peek(child.id())? {
                control.write_all(&status.into_raw().to_ne_bytes())?;
                reported = true;
            }
            match control.read(&mut heartbeat) {
                Ok(_) => break, // Only EOF is expected. Any input closes.
                Err(error)
                    if matches!(
                        error.kind(),
                        io::ErrorKind::Interrupted
                            | io::ErrorKind::TimedOut
                            | io::ErrorKind::WouldBlock
                    ) => {}
                Err(error) => return Err(error),
            }
        }
        Ok(reported)
    })();
    #[cfg(target_os = "linux")]
    let status = linux::drain(child, cgroup)?;
    #[cfg(target_os = "macos")]
    let status = {
        child.drain();
        child.wait()?
    };
    if !matches!(result, Ok(true)) {
        let _ = control.write_all(&status.into_raw().to_ne_bytes());
    }
    // A successful reaper exit is the drain receipt, separate from vendor status.
    Ok(())
}
