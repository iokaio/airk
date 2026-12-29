// SPDX-License-Identifier: Apache-2.0
//! Which program macOS holds responsible for the detached service (Decision 208).
//!
//! macOS asks for Documents, Desktop and similar folders in the name of the
//! responsible process, and keeps the answer for that app. A plain child counts
//! as part of whatever started it: the installer, Terminal or an agent.
//! `responsibility_spawnattrs_setdisclaim` is a private call that makes the
//! child responsible for itself. It is looked up at run time. If it is missing
//! or fails, the service starts as a plain child.
use std::ffi::OsStr;

/// Set for the started service, which writes it to its log. It decides nothing.
pub const VARIABLE: &str = "AIRK_START_IDENTITY";

/// The identity that a start used, by its service log code.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StartIdentity {
    /// The service is responsible for itself.
    Own,
    /// This macOS does not have the private call.
    CallMissing,
    /// The call failed, or macOS refused the start that used it.
    CallFailed,
    /// macOS started the service itself, from the sign-in entry.
    SignIn,
}

impl StartIdentity {
    pub const fn code(self) -> &'static str {
        match self {
            Self::Own => "mac_identity_own",
            Self::CallMissing => "mac_identity_starter_call_missing",
            Self::CallFailed => "mac_identity_starter_call_failed",
            Self::SignIn => "mac_identity_sign_in",
        }
    }

    /// Pure: the identity to log. The sign-in entry passes no variable, and an
    /// unknown value comes from the starter's environment, not from AIRK.
    pub fn observed(by_sign_in: bool, variable: Option<&OsStr>) -> Option<Self> {
        if by_sign_in {
            return Some(Self::SignIn);
        }
        [Self::Own, Self::CallMissing, Self::CallFailed]
            .into_iter()
            .find(|identity| variable == Some(OsStr::new(identity.code())))
    }
}

#[cfg(target_os = "macos")]
pub use native::{ServiceChild, spawn_service};

#[cfg(target_os = "macos")]
mod native {
    use super::{StartIdentity, VARIABLE};
    use std::{
        ffi::{CStr, CString, OsStr, OsString, c_int},
        io,
        mem::MaybeUninit,
        os::unix::{ffi::OsStrExt, process::ExitStatusExt},
        path::Path,
        process::ExitStatus,
    };

    /// `spawn.h`; the libc crate does not define it for macOS.
    const POSIX_SPAWN_SETSID: c_int = 0x0400;
    /// The private call, as LLDB, Chromium and Firefox declare it.
    pub(super) type SetDisclaim =
        unsafe extern "C" fn(*mut libc::posix_spawnattr_t, c_int) -> c_int;

    fn set_disclaim() -> Option<SetDisclaim> {
        // SAFETY: a terminated name; RTLD_DEFAULT searches the loaded images.
        let found = unsafe {
            libc::dlsym(
                libc::RTLD_DEFAULT,
                c"responsibility_spawnattrs_setdisclaim".as_ptr(),
            )
        };
        if found.is_null() {
            return None;
        }
        // SAFETY: this symbol has had this signature since macOS 10.14.
        Some(unsafe { std::mem::transmute::<*mut libc::c_void, SetDisclaim>(found) })
    }

    /// A started service. Dropping it neither stops nor waits for the service.
    pub struct ServiceChild {
        pid: libc::pid_t,
        status: Option<ExitStatus>,
    }

    impl From<std::process::Child> for ServiceChild {
        fn from(child: std::process::Child) -> Self {
            Self {
                pid: child.id().cast_signed(),
                status: None,
            }
        }
    }

    impl ServiceChild {
        pub fn id(&self) -> u32 {
            self.pid.cast_unsigned()
        }

        fn reap(&mut self, options: c_int) -> io::Result<Option<ExitStatus>> {
            while self.status.is_none() {
                let mut status = 0;
                // SAFETY: this process's own child, not reaped yet, and a live output.
                match unsafe { libc::waitpid(self.pid, &raw mut status, options) } {
                    0 => break,
                    -1 => {
                        let error = io::Error::last_os_error();
                        if error.kind() != io::ErrorKind::Interrupted {
                            return Err(error);
                        }
                    }
                    _ => self.status = Some(ExitStatus::from_raw(status)),
                }
            }
            Ok(self.status)
        }

        pub fn try_wait(&mut self) -> io::Result<Option<ExitStatus>> {
            self.reap(libc::WNOHANG)
        }

        pub fn wait(&mut self) -> io::Result<ExitStatus> {
            self.reap(0)?
                .ok_or_else(|| io::Error::other("the service ended without a status"))
        }

        /// Does nothing after the child was reaped: its ID can belong to another process.
        pub fn kill(&mut self) -> io::Result<()> {
            // SAFETY: the ID stays reserved for this child until it is reaped.
            if self.status.is_none() && unsafe { libc::kill(self.pid, libc::SIGKILL) } != 0 {
                return Err(io::Error::last_os_error());
            }
            Ok(())
        }
    }

    fn check(code: c_int) -> io::Result<()> {
        if code == 0 {
            Ok(())
        } else {
            Err(io::Error::from_raw_os_error(code))
        }
    }

    struct Attributes(libc::posix_spawnattr_t);

    impl Attributes {
        fn new() -> io::Result<Self> {
            let mut value = MaybeUninit::uninit();
            // SAFETY: a live output, read only after success.
            check(unsafe { libc::posix_spawnattr_init(value.as_mut_ptr()) })?;
            // SAFETY: initialized by the successful call.
            Ok(Self(unsafe { value.assume_init() }))
        }
    }

    impl Drop for Attributes {
        fn drop(&mut self) {
            // SAFETY: initialized in `new` and destroyed once.
            unsafe { libc::posix_spawnattr_destroy(&raw mut self.0) };
        }
    }

    struct FileActions(libc::posix_spawn_file_actions_t);

    impl FileActions {
        fn new() -> io::Result<Self> {
            let mut value = MaybeUninit::uninit();
            // SAFETY: a live output, read only after success.
            check(unsafe { libc::posix_spawn_file_actions_init(value.as_mut_ptr()) })?;
            // SAFETY: initialized by the successful call.
            Ok(Self(unsafe { value.assume_init() }))
        }
    }

    impl Drop for FileActions {
        fn drop(&mut self) {
            // SAFETY: initialized in `new` and destroyed once.
            unsafe { libc::posix_spawn_file_actions_destroy(&raw mut self.0) };
        }
    }

    fn pointers(values: &[CString]) -> Vec<*mut libc::c_char> {
        values
            .iter()
            .map(|value| value.as_ptr().cast_mut())
            .chain([std::ptr::null_mut()])
            .collect()
    }

    /// The starter's environment, with only this start's identity.
    fn environment(identity: StartIdentity) -> io::Result<Vec<CString>> {
        std::env::vars_os()
            .filter(|(name, _)| name != VARIABLE)
            .chain([(VARIABLE.into(), identity.code().into())])
            .map(|(name, value)| {
                let mut entry = name;
                entry.push("=");
                entry.push(value);
                Ok(CString::new(entry.as_bytes())?)
            })
            .collect()
    }

    /// A new session, standard streams on `/dev/null`, no other open files and
    /// the default signal state, as `std::process::Command` with
    /// `detached::new_session` gives it.
    fn spawn_once(
        program: &CStr,
        arguments: &[CString],
        directory: &CStr,
        identity: StartIdentity,
        disclaim: Option<SetDisclaim>,
    ) -> io::Result<ServiceChild> {
        let environment = environment(identity)?;
        let mut attributes = Attributes::new()?;
        let mut files = FileActions::new()?;
        let attribute = &raw mut attributes.0;
        let file = &raw mut files.0;
        let flags = POSIX_SPAWN_SETSID
            | libc::POSIX_SPAWN_CLOEXEC_DEFAULT
            | libc::POSIX_SPAWN_SETSIGMASK
            | libc::POSIX_SPAWN_SETSIGDEF;
        let mut mask = MaybeUninit::<libc::sigset_t>::uninit();
        let mut defaults = MaybeUninit::<libc::sigset_t>::uninit();
        // SAFETY: every pointer names a live initialized value, the signal sets
        // are filled before use, and the strings outlive the calls.
        unsafe {
            libc::sigemptyset(mask.as_mut_ptr());
            libc::sigemptyset(defaults.as_mut_ptr());
            libc::sigaddset(defaults.as_mut_ptr(), libc::SIGPIPE);
            check(libc::posix_spawnattr_setsigmask(attribute, mask.as_ptr()))?;
            check(libc::posix_spawnattr_setsigdefault(
                attribute,
                defaults.as_ptr(),
            ))?;
            check(libc::posix_spawnattr_setflags(
                attribute,
                libc::c_short::try_from(flags).expect("spawn flags fit"),
            ))?;
            if let Some(disclaim) = disclaim {
                check(disclaim(attribute, 1))?;
            }
            for (stream, mode) in [
                (0, libc::O_RDONLY),
                (1, libc::O_WRONLY),
                (2, libc::O_WRONLY),
            ] {
                check(libc::posix_spawn_file_actions_addopen(
                    file,
                    stream,
                    c"/dev/null".as_ptr(),
                    mode,
                    0,
                ))?;
            }
            check(libc::posix_spawn_file_actions_addchdir_np(
                file,
                directory.as_ptr(),
            ))?;
        }
        let mut pid = 0;
        // SAFETY: a live output, initialized attributes and actions, and two
        // null-terminated arrays of strings that outlive the call.
        check(unsafe {
            libc::posix_spawn(
                &raw mut pid,
                program.as_ptr(),
                file,
                attribute,
                pointers(arguments).as_ptr(),
                pointers(&environment).as_ptr(),
            )
        })?;
        Ok(ServiceChild { pid, status: None })
    }

    pub(super) fn spawn_with(
        disclaim: Option<SetDisclaim>,
        program: &Path,
        arguments: &[OsString],
        directory: &Path,
    ) -> io::Result<(ServiceChild, StartIdentity)> {
        crate::child_group::require_waitable_children()?;
        let text = |value: &OsStr| CString::new(value.as_bytes());
        let program = text(program.as_os_str())?;
        let directory = text(directory.as_os_str())?;
        let mut argv = vec![program.clone()];
        for argument in arguments {
            argv.push(text(argument)?);
        }
        let mut fallback = StartIdentity::CallMissing;
        if disclaim.is_some() {
            let own = StartIdentity::Own;
            if let Ok(child) = spawn_once(&program, &argv, &directory, own, disclaim) {
                return Ok((child, own));
            }
            fallback = StartIdentity::CallFailed;
        }
        let child = spawn_once(&program, &argv, &directory, fallback, None)?;
        Ok((child, fallback))
    }

    /// Start the installed service detached and responsible for itself.
    pub fn spawn_service(
        program: &Path,
        arguments: &[OsString],
        directory: &Path,
    ) -> io::Result<(ServiceChild, StartIdentity)> {
        spawn_with(set_disclaim(), program, arguments, directory)
    }
}

#[cfg(test)]
mod tests;
