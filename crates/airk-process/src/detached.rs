// SPDX-License-Identifier: Apache-2.0
//! Detached process start (split U84): the primitives the service's on-demand
//! start uses, shared with `airk service start`. Moved from `airk-cli`
//! (`native_process.rs`, `runtime_install.rs`) by
//! `scripts/dev/split_u84c_detached_spawn.py`.
use std::io;

pub use crate::windows_launch::{windows_argument, without_error_dialogs};

/// Detach this process from its Windows console and preserve redirected streams.
/// An already detached process has nothing to release.
#[cfg(windows)]
pub fn release_console() -> io::Result<()> {
    use windows_sys::Win32::System::Console::{
        FreeConsole, GetConsoleMode, GetStdHandle, STD_ERROR_HANDLE, STD_INPUT_HANDLE,
        STD_OUTPUT_HANDLE, SetStdHandle,
    };

    // SAFETY: the standard handle identifiers are valid and GetConsoleMode writes
    // into a live scalar. FreeConsole affects only the calling process.
    unsafe {
        let console_streams =
            [STD_INPUT_HANDLE, STD_OUTPUT_HANDLE, STD_ERROR_HANDLE].map(|stream| {
                let mut mode = 0;
                (stream, GetConsoleMode(GetStdHandle(stream), &mut mode) != 0)
            });
        if FreeConsole() == 0 {
            return free_console_failure(io::Error::last_os_error());
        }
        let mut first_error = None;
        for (stream, was_console) in console_streams {
            if was_console && SetStdHandle(stream, std::ptr::null_mut()) == 0 {
                first_error.get_or_insert_with(io::Error::last_os_error);
            }
        }
        first_error.map_or(Ok(()), Err)
    }
}

#[cfg(windows)]
fn free_console_failure(error: io::Error) -> io::Result<()> {
    use windows_sys::Win32::Foundation::ERROR_INVALID_PARAMETER;

    if error.raw_os_error() == Some(ERROR_INVALID_PARAMETER as i32) {
        return Ok(());
    }
    Err(error)
}

#[cfg(windows)]
pub struct DetachedChild {
    handle: std::os::windows::io::OwnedHandle,
    pid: u32,
}

#[cfg(windows)]
impl DetachedChild {
    pub fn id(&self) -> u32 {
        self.pid
    }
    pub fn try_wait(&mut self) -> io::Result<Option<std::process::ExitStatus>> {
        use std::os::windows::{io::AsRawHandle, process::ExitStatusExt};
        use windows_sys::Win32::System::Threading::{GetExitCodeProcess, WaitForSingleObject};
        // SAFETY: valid owned process handle; zero timeout never blocks.
        match unsafe { WaitForSingleObject(self.handle.as_raw_handle(), 0) } {
            0 => {
                let mut code = 0;
                // SAFETY: writable scalar output and the same live process handle.
                if unsafe { GetExitCodeProcess(self.handle.as_raw_handle(), &mut code) } == 0 {
                    return Err(io::Error::last_os_error());
                }
                Ok(Some(std::process::ExitStatus::from_raw(code)))
            }
            258 => Ok(None),
            _ => Err(io::Error::last_os_error()),
        }
    }
    /// Observe this exact owned process handle, without killing on timeout.
    pub fn wait_timeout(
        &mut self,
        timeout: std::time::Duration,
    ) -> io::Result<Option<std::process::ExitStatus>> {
        use std::os::windows::io::AsRawHandle;
        use windows_sys::Win32::System::Threading::WaitForSingleObject;
        let millis = u32::try_from(timeout.as_millis()).unwrap_or(u32::MAX - 1);
        // SAFETY: exact owned process handle, finite bounded wait.
        match unsafe { WaitForSingleObject(self.handle.as_raw_handle(), millis) } {
            0 => self.try_wait(),
            258 => Ok(None),
            _ => Err(io::Error::last_os_error()),
        }
    }

    pub fn kill(&mut self) -> io::Result<()> {
        use std::os::windows::io::AsRawHandle;
        // SAFETY: owned handle is for this exact launched process, never a reused PID.
        if unsafe {
            windows_sys::Win32::System::Threading::TerminateProcess(self.handle.as_raw_handle(), 1)
        } == 0
        {
            return Err(io::Error::last_os_error());
        }
        Ok(())
    }
    pub fn wait(&mut self) -> io::Result<std::process::ExitStatus> {
        loop {
            if let Some(status) = self.try_wait()? {
                return Ok(status);
            }
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
    }
}

/// A detached Windows service inherits no handles at all, including caller pipes,
/// editor handles and installer locks. It negotiates control over private IPC later.
#[cfg(windows)]
pub fn spawn_detached(
    executable: &std::path::Path,
    args: &[std::ffi::OsString],
) -> io::Result<DetachedChild> {
    spawn_detached_at(executable, args, None)
}

#[cfg(windows)]
pub fn spawn_detached_at(
    executable: &std::path::Path,
    args: &[std::ffi::OsString],
    current_dir: Option<&std::path::Path>,
) -> io::Result<DetachedChild> {
    spawn_detached_with(executable, args, current_dir, None::<fn()>)
}

/// Create the exact image while the caller retains its file custody, then
/// release the custody before the child can open files itself.
#[cfg(windows)]
pub fn spawn_detached_releasing(
    executable: &std::path::Path,
    args: &[std::ffi::OsString],
    release: impl FnOnce(),
) -> io::Result<DetachedChild> {
    spawn_detached_with(executable, args, None, Some(release))
}

#[cfg(windows)]
fn spawn_detached_with(
    executable: &std::path::Path,
    args: &[std::ffi::OsString],
    current_dir: Option<&std::path::Path>,
    release: Option<impl FnOnce()>,
) -> io::Result<DetachedChild> {
    use std::os::windows::{
        ffi::OsStrExt,
        io::{AsRawHandle, FromRawHandle, OwnedHandle},
    };
    use windows_sys::Win32::System::Threading::{
        CREATE_NEW_PROCESS_GROUP, CREATE_NO_WINDOW, CREATE_SUSPENDED, CreateProcessW,
        PROCESS_INFORMATION, ResumeThread, STARTUPINFOW,
    };
    let application: Vec<u16> = executable
        .as_os_str()
        .encode_wide()
        .chain(Some(0))
        .collect();
    let mut line = windows_argument(&executable.as_os_str().to_string_lossy());
    for arg in args {
        line.push(' ');
        line.push_str(&windows_argument(&arg.to_string_lossy()));
    }
    let mut line: Vec<u16> = line.encode_utf16().chain(Some(0)).collect();
    let directory = current_dir.map(|path| {
        path.as_os_str()
            .encode_wide()
            .chain(Some(0))
            .collect::<Vec<_>>()
    });
    // SAFETY: zero initialization gives valid defaults; cb is set before the call.
    let mut startup: STARTUPINFOW = unsafe { std::mem::zeroed() };
    startup.cb = std::mem::size_of_val(&startup) as u32;
    // SAFETY: the native function fully initializes this output on success.
    let mut information: PROCESS_INFORMATION = unsafe { std::mem::zeroed() };
    let mut flags = CREATE_NO_WINDOW | CREATE_NEW_PROCESS_GROUP;
    if release.is_some() {
        flags |= CREATE_SUSPENDED;
    }
    without_error_dialogs(|| {
        // SAFETY: all buffers remain live and paths are terminated. A null
        // directory inherits the caller's cwd. bInheritHandles=FALSE forbids handle leakage.
        if unsafe {
            CreateProcessW(
                application.as_ptr(),
                line.as_mut_ptr(),
                std::ptr::null(),
                std::ptr::null(),
                0,
                flags,
                std::ptr::null(),
                directory
                    .as_ref()
                    .map_or(std::ptr::null(), |path| path.as_ptr()),
                &startup,
                &mut information,
            )
        } == 0
        {
            return Err(io::Error::last_os_error());
        }
        // SAFETY: successful creation transfers these two distinct owned handles.
        let process = unsafe { OwnedHandle::from_raw_handle(information.hProcess) };
        // SAFETY: hThread is the other newly created native handle.
        let thread = unsafe { OwnedHandle::from_raw_handle(information.hThread) };
        let child = DetachedChild {
            handle: process,
            pid: information.dwProcessId,
        };
        if let Some(release) = release {
            release();
            // SAFETY: the retained primary thread was created suspended above.
            if unsafe { ResumeThread(thread.as_raw_handle()) } != 1 {
                let error = io::Error::last_os_error();
                let mut child = child;
                if child.kill().is_ok() {
                    let _ = child.wait_timeout(std::time::Duration::from_secs(5));
                }
                return Err(error);
            }
        }
        Ok(child)
    })
}

/// The kernel creation time is kept with a service PID to exclude PID reuse.
#[cfg(windows)]
pub fn current_creation_time() -> Option<u64> {
    use windows_sys::Win32::System::Threading::GetCurrentProcess;
    // SAFETY: this pseudo-handle always refers to this process and is not closed.
    crate::client_owner::windows_created(unsafe { GetCurrentProcess() }).ok()
}

/// Observe an exited process only while Windows still holds its process object.
#[cfg(windows)]
pub fn observed_exit_code(pid: u32, created: u64) -> Option<u32> {
    use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
    use windows_sys::Win32::{
        Foundation::WAIT_OBJECT_0,
        System::Threading::{
            GetExitCodeProcess, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION,
            PROCESS_SYNCHRONIZE, WaitForSingleObject,
        },
    };

    // SAFETY: the scalar PID acquires query and wait rights only.
    let handle = unsafe {
        OpenProcess(
            PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_SYNCHRONIZE,
            0,
            pid,
        )
    };
    if handle.is_null() {
        return None;
    }
    // SAFETY: OpenProcess returned a fresh owned handle.
    let process = unsafe { OwnedHandle::from_raw_handle(handle) };
    let handle = process.as_raw_handle();
    if crate::client_owner::windows_created(handle).ok()? != created
        // SAFETY: the retained handle keeps this exact process object alive.
        || unsafe { WaitForSingleObject(handle, 0) } != WAIT_OBJECT_0
    {
        return None;
    }
    let mut code = 0;
    // SAFETY: this handle names the verified, exited process and code is writable.
    (unsafe { GetExitCodeProcess(handle, &mut code) } != 0).then_some(code)
}

/// A disposable Windows service keeps its stderr in the fixture directory.
#[cfg(all(windows, debug_assertions, feature = "test-i4-fixture"))]
pub fn spawn_detached_fixture(
    executable: &std::path::Path,
    args: &[std::ffi::OsString],
    stderr: std::fs::File,
) -> io::Result<DetachedChild> {
    let mut command = std::process::Command::new(executable);
    command.stderr(stderr);
    spawn_fixture_command(command, args)
}

/// Propagate a verified standalone root only to the detached test child.
#[cfg(all(windows, debug_assertions, feature = "test-i4-fixture"))]
pub fn spawn_detached_in_runtime_fixture(
    executable: &std::path::Path,
    args: &[std::ffi::OsString],
    root: &std::path::Path,
) -> io::Result<DetachedChild> {
    let mut command = std::process::Command::new(executable);
    command
        .env(crate::user_folders::RUNTIME_FIXTURE_ROOT_ENV, root)
        .stderr(std::process::Stdio::null());
    spawn_fixture_command(command, args)
}

#[cfg(all(windows, debug_assertions, feature = "test-i4-fixture"))]
fn spawn_fixture_command(
    mut command: std::process::Command,
    args: &[std::ffi::OsString],
) -> io::Result<DetachedChild> {
    use std::{os::windows::process::CommandExt, process::Stdio};
    use windows_sys::Win32::System::Threading::{CREATE_NEW_PROCESS_GROUP, CREATE_NO_WINDOW};

    command
        .args(args)
        .creation_flags(CREATE_NO_WINDOW | CREATE_NEW_PROCESS_GROUP)
        .stdin(Stdio::null())
        .stdout(Stdio::null());
    let child = crate::bounded_command::spawn(&mut command)?;
    let pid = child.id();
    Ok(DetachedChild {
        handle: child.into(),
        pid,
    })
}

/// Start the child in a new session (`setsid` before exec), as the service's
/// on-demand start does on Unix.
#[cfg(unix)]
pub fn new_session(command: &mut std::process::Command) {
    use std::os::unix::process::CommandExt;
    // SAFETY: setsid has no pointer arguments and runs before exec in the child.
    unsafe {
        command.pre_exec(|| {
            if libc::setsid() == -1 {
                Err(std::io::Error::last_os_error())
            } else {
                Ok(())
            }
        });
    }
}

/// Wait up to `timeout` for the process `pid` to exit; `true` once it has.
/// The process need not be a child (split step 3b.1e: `airk` observes the
/// service it asked to stop). On Unix a child of this process is reaped.
pub fn wait_for_exit(pid: u32, timeout: std::time::Duration) -> io::Result<bool> {
    #[cfg(windows)]
    {
        use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
        use windows_sys::Win32::System::Threading::{
            OpenProcess, PROCESS_SYNCHRONIZE, WaitForSingleObject,
        };
        const ERROR_INVALID_PARAMETER: i32 = 87;
        const WAIT_OBJECT_0: u32 = 0;
        const WAIT_TIMEOUT: u32 = 258;
        // SAFETY: scalar rights and process id; a null result reports failure.
        let raw = unsafe { OpenProcess(PROCESS_SYNCHRONIZE, 0, pid) };
        if raw.is_null() {
            let error = io::Error::last_os_error();
            // No process has this id any more.
            return if error.raw_os_error() == Some(ERROR_INVALID_PARAMETER) {
                Ok(true)
            } else {
                Err(error)
            };
        }
        // SAFETY: a successful OpenProcess returns one owned handle.
        let handle = unsafe { OwnedHandle::from_raw_handle(raw) };
        let millis = u32::try_from(timeout.as_millis()).unwrap_or(u32::MAX - 1);
        // SAFETY: the handle is live for the call.
        match unsafe { WaitForSingleObject(handle.as_raw_handle(), millis) } {
            WAIT_OBJECT_0 => Ok(true),
            WAIT_TIMEOUT => Ok(false),
            _ => Err(io::Error::last_os_error()),
        }
    }
    #[cfg(unix)]
    {
        let pid = libc::pid_t::try_from(pid)
            .map_err(|_| io::Error::new(io::ErrorKind::InvalidInput, "process id out of range"))?;
        let deadline = std::time::Instant::now() + timeout;
        loop {
            let mut status = 0;
            // SAFETY: a writable status and a scalar id; ECHILD means not our child.
            if unsafe { libc::waitpid(pid, &mut status, libc::WNOHANG) } == pid {
                return Ok(true);
            }
            // SAFETY: signal 0 checks existence without delivering a signal.
            if unsafe { libc::kill(pid, 0) } != 0
                && io::Error::last_os_error().raw_os_error() == Some(libc::ESRCH)
            {
                return Ok(true);
            }
            if std::time::Instant::now() >= deadline {
                return Ok(false);
            }
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
    }
}

#[cfg(all(test, windows))]
mod console_release_tests {
    use super::free_console_failure;
    use std::io;
    use windows_sys::Win32::Foundation::{ERROR_ACCESS_DENIED, ERROR_INVALID_PARAMETER};

    #[test]
    fn console_release_accepts_already_detached_and_reports_other_errors() {
        free_console_failure(io::Error::from_raw_os_error(ERROR_INVALID_PARAMETER as i32)).unwrap();
        assert_eq!(
            free_console_failure(io::Error::from_raw_os_error(ERROR_ACCESS_DENIED as i32))
                .unwrap_err()
                .raw_os_error(),
            Some(ERROR_ACCESS_DENIED as i32)
        );
    }
}

#[cfg(test)]
mod wait_tests {
    use super::*;

    /// A long-running process with no shell wrapper and no inherited output,
    /// so killing it leaves nothing behind.
    fn long_child() -> std::process::Child {
        #[cfg(windows)]
        let mut command = {
            let mut command = std::process::Command::new("ping");
            command.args(["-n", "30", "127.0.0.1"]);
            command
        };
        #[cfg(unix)]
        let mut command = {
            let mut command = std::process::Command::new("sleep");
            command.arg("30");
            command
        };
        command
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .spawn()
            .unwrap()
    }

    #[test]
    #[cfg_attr(
        unix,
        expect(
            clippy::zombie_processes,
            reason = "wait_for_exit reaps this child through waitpid; that is what the test proves"
        )
    )]
    fn a_running_process_is_not_reported_exited_and_an_exited_one_is() {
        let mut child = long_child();
        let pid = child.id();
        assert!(!wait_for_exit(pid, std::time::Duration::from_millis(100)).unwrap());
        child.kill().unwrap();
        #[cfg(windows)]
        child.wait().unwrap();
        assert!(wait_for_exit(pid, std::time::Duration::from_secs(10)).unwrap());
    }
}
