// SPDX-License-Identifier: Apache-2.0
//! Bounded native command runner (split U90): one contained child, a fixed
//! deadline and capped input and output; callers own each command's
//! meaning. Shared by `airksvc` and `airk` (user certificate trust). Moved
//! from `airk-cli` (`native_command`, `native_process`) by
//! `scripts/dev/split_u90b_forwarders.py`.
use anyhow::{Context, Result, bail, ensure};
use std::{
    collections::BTreeMap,
    io::{self, Read, Write},
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    sync::mpsc,
    thread,
    time::{Duration, Instant},
};

/// Byte bound shared by service configuration and native command input.
pub const MAX_CONFIG: u64 = 128 * 1024;

#[derive(Clone, Debug)]
pub struct Invocation {
    pub program: PathBuf,
    pub args: Vec<String>,
    pub env: BTreeMap<String, String>,
    pub input: Option<Vec<u8>>,
    pub directory: Option<PathBuf>,
    pub remove_env: Vec<&'static str>,
}
impl Invocation {
    pub fn new(program: impl Into<PathBuf>, args: &[&str]) -> Self {
        Self {
            program: program.into(),
            args: args.iter().map(|arg| (*arg).into()).collect(),
            env: BTreeMap::new(),
            input: None,
            directory: None,
            remove_env: Vec::new(),
        }
    }
}
pub struct Output {
    pub success: bool,
    pub text: String,
}

/// Command result with stdout available separately from the combined text.
pub struct CapturedOutput {
    pub output: Output,
    pub stdout: String,
}

#[cfg(windows)]
pub fn windows_tool(name: &str) -> Result<PathBuf> {
    use std::os::windows::ffi::OsStringExt;
    let mut buffer = vec![0u16; 32768];
    // SAFETY: the native API receives a writable, correctly bounded UTF-16 buffer.
    let length = unsafe {
        windows_sys::Win32::System::SystemInformation::GetSystemDirectoryW(
            buffer.as_mut_ptr(),
            buffer.len() as u32,
        )
    };
    ensure!(
        length > 0 && (length as usize) < buffer.len(),
        "native system directory unavailable"
    );
    let path = PathBuf::from(std::ffi::OsString::from_wide(&buffer[..length as usize])).join(name);
    ensure!(
        path.is_absolute() && path.is_file(),
        "native Windows lifecycle tool is unavailable"
    );
    Ok(path)
}
#[cfg(not(windows))]
pub fn windows_tool(_name: &str) -> Result<PathBuf> {
    bail!("Windows lifecycle tools are unavailable on this host")
}
pub fn execute(invocation: &Invocation) -> Result<Output> {
    execute_with_timeout(invocation, Duration::from_secs(30))
}
pub fn execute_native_program(program: &Path, args: &[&str]) -> Result<bool> {
    Ok(execute(&Invocation::new(program, args))?.success)
}
pub fn execute_native_observation(program: &Path, args: &[&str]) -> Result<(bool, String)> {
    let output = execute(&Invocation::new(program, args))?;
    Ok((output.success, output.text))
}
pub fn execute_with_timeout(invocation: &Invocation, timeout: Duration) -> Result<Output> {
    Ok(execute_with_stdout(invocation, timeout)?.output)
}

/// Run a bounded command whose caller needs to distinguish stdout from stderr.
pub fn execute_with_stdout(invocation: &Invocation, timeout: Duration) -> Result<CapturedOutput> {
    let mut command = Command::new(&invocation.program);
    if let Some(directory) = &invocation.directory {
        command.current_dir(directory);
    }
    for key in &invocation.remove_env {
        command.env_remove(key);
    }
    command.args(&invocation.args).envs(&invocation.env);
    capture(&mut command, invocation.input.as_deref(), timeout)
}

/// As [`execute_with_stdout`], for a command that the caller has made. A child
/// that is still there after `timeout` is ended and reaped.
pub fn capture(
    command: &mut Command,
    input: Option<&[u8]>,
    timeout: Duration,
) -> Result<CapturedOutput> {
    ensure!(
        input.is_none_or(|input| input.len() as u64 <= MAX_CONFIG),
        "manager input exceeds byte allowance"
    );
    command
        .stdin(if input.is_some() {
            Stdio::piped()
        } else {
            Stdio::null()
        })
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(0x08000000);
    }
    let deadline = Instant::now() + timeout;
    let mut child = ContainedChild::spawn(command)
        .with_context(|| format!("start service manager {}", command.get_program().display()))?;
    let input = if let Some(bytes) = input {
        let bytes = bytes.to_vec();
        let mut input = child.stdin.take().context("missing manager input")?;
        let (sender, completion) = mpsc::sync_channel(1);
        thread::Builder::new()
            .name("airk-manager-input".into())
            .spawn(move || {
                let _ = sender.send(input.write_all(&bytes));
            })?;
        Some(completion)
    } else {
        None
    };
    let (sender, receiver) = mpsc::channel();
    for (index, mut stream) in [
        Box::new(child.stdout.take().context("missing manager stdout")?) as Box<dyn Read + Send>,
        Box::new(child.stderr.take().context("missing manager stderr")?),
    ]
    .into_iter()
    .enumerate()
    {
        let sender = sender.clone();
        thread::Builder::new()
            .name("airk-manager-output".into())
            .spawn(move || {
                let mut retained = Vec::new();
                let mut block = [0; 4096];
                let result = loop {
                    match stream.read(&mut block) {
                        Ok(0) => break Ok(retained),
                        Ok(read) if retained.len() + read <= 65536 => {
                            retained.extend_from_slice(&block[..read])
                        }
                        Ok(_) => break Err(std::io::Error::other("manager output exceeds 64 KiB")),
                        Err(error) => break Err(error),
                    }
                };
                let _ = sender.send((index, result));
            })?;
    }
    drop(sender);
    let success = loop {
        if let Some(status) = child.try_wait()? {
            break status.success();
        }
        if Instant::now() >= deadline {
            bail!(
                "service manager exceeded its command deadline; inspect OS service status before retrying"
            );
        }
        thread::sleep(Duration::from_millis(20));
    };
    if let Some(input) = input {
        input
            .recv_timeout(deadline.saturating_duration_since(Instant::now()))
            .context("service manager input did not complete before its deadline")??;
    }
    let mut text = String::new();
    let mut stdout = String::new();
    for _ in 0..2 {
        let (index, bytes) = receiver
            .recv_timeout(deadline.saturating_duration_since(Instant::now()))
            .context("service manager output did not close before its deadline")?;
        let bytes = bytes?;
        let decoded = String::from_utf8_lossy(&bytes);
        if index == 0 {
            stdout.push_str(&decoded);
        }
        text.push_str(&decoded);
    }
    Ok(CapturedOutput {
        output: Output { success, text },
        stdout,
    })
}

/// Contain this exact newly spawned child before Init, or terminate and reap it.
/// Production containment uses it only on Windows; tests use it everywhere.
pub fn attach_owned(
    child: &mut Child,
    attach: impl FnOnce(&mut Child) -> anyhow::Result<crate::child_job::ChildJob>,
) -> anyhow::Result<crate::child_job::ChildJob> {
    use anyhow::Context;
    match attach(child) {
        Ok(containment) => Ok(containment),
        Err(error) => {
            let _ = child.kill();
            child.wait().context("failed to reap uncontained child")?;
            Err(error)
        }
    }
}

pub fn spawn(command: &mut Command) -> io::Result<Child> {
    #[cfg(unix)]
    crate::child_group::require_waitable_children()?;
    crate::windows_launch::without_error_dialogs(|| command.spawn())
}

/// A short-lived native command is never left running by a pipe, parse or wait
/// failure. Descendants are drained before the enclosing owner releases.
#[cfg(windows)]
type ManagedChild = Child;
#[cfg(unix)]
type ManagedChild = crate::GroupChild;

pub struct ContainedChild {
    child: ManagedChild,
    #[cfg(windows)]
    containment: crate::child_job::ChildJob,
}
impl ContainedChild {
    pub fn spawn(command: &mut Command) -> anyhow::Result<Self> {
        #[cfg(windows)]
        {
            Self::attach(spawn(command)?, crate::child_job::ChildJob::attach)
        }
        #[cfg(unix)]
        Ok(Self {
            child: crate::GroupChild::spawn(command)?,
        })
    }

    #[cfg(windows)]
    pub fn attach(
        mut child: Child,
        attach: impl FnOnce(&mut Child) -> anyhow::Result<crate::child_job::ChildJob>,
    ) -> anyhow::Result<Self> {
        let containment = attach_owned(&mut child, attach)?;
        Ok(Self { child, containment })
    }
}
impl std::ops::Deref for ContainedChild {
    type Target = ManagedChild;
    fn deref(&self) -> &ManagedChild {
        &self.child
    }
}
impl std::ops::DerefMut for ContainedChild {
    fn deref_mut(&mut self) -> &mut ManagedChild {
        &mut self.child
    }
}
impl Drop for ContainedChild {
    fn drop(&mut self) {
        #[cfg(windows)]
        {
            let _ = self.child.kill();
            self.containment.drain();
            let _ = self.child.wait();
        }
        #[cfg(unix)]
        self.child.drain();
    }
}

#[cfg(unix)]
pub use login_path::{LoginPathSkip, login_path};

#[cfg(unix)]
mod login_path {
    use super::{ContainedChild, Duration, Instant, Read, Stdio, thread};
    use crate::user_folders::{LoginAccount, checked, login_account};
    use std::{
        fs, io,
        os::{fd::AsRawFd, unix::fs::MetadataExt},
        path::PathBuf,
        process::Command,
        sync::{
            Arc, Condvar, Mutex,
            atomic::{AtomicU64, Ordering},
        },
    };

    const LIMIT: Duration = Duration::from_secs(5);
    const MAX_OUTPUT: usize = 32 * 1024;
    const PRINT_PATH: &str =
        "printf '\\n%s\\n%s\\n%s\\n' \"$AIRK_PATH_MARKER\" \"$PATH\" \"$AIRK_PATH_MARKER\"";

    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub enum LoginPathSkip {
        UnsupportedShell,
        ShellNotTrusted,
        TerminalPresent,
        TimedOut,
        Failed,
        OutputNotUsable,
    }

    type ProbeResult = Result<Vec<PathBuf>, LoginPathSkip>;

    #[derive(Default)]
    struct Probe {
        result: Mutex<Option<ProbeResult>>,
        complete: Condvar,
    }

    /// Share an in-flight probe without caching it between inventory clicks.
    /// The worker retains the process owner if native cleanup outlasts a request.
    pub fn login_path() -> ProbeResult {
        static CURRENT: Mutex<Option<Arc<Probe>>> = Mutex::new(None);
        let mut current = CURRENT.lock().map_err(|_| LoginPathSkip::Failed)?;
        let probe = if let Some(probe) = current.as_ref() {
            probe.clone()
        } else {
            let probe = Arc::new(Probe::default());
            let task = probe.clone();
            let deadline = Instant::now() + LIMIT;
            *current = Some(probe.clone());
            let started = thread::Builder::new()
                .name("airk-login-path".into())
                .spawn(move || {
                    let result = login_account()
                        .map_err(|_| LoginPathSkip::ShellNotTrusted)
                        .and_then(|account| {
                            run_login_path(&account, deadline, terminal_present()?)
                        });
                    if let Ok(mut current) = CURRENT.lock()
                        && let Ok(mut ready) = task.result.lock()
                    {
                        *current = None;
                        *ready = Some(result);
                        task.complete.notify_all();
                    }
                });
            if started.is_err() {
                *current = None;
                return Err(LoginPathSkip::Failed);
            }
            probe
        };
        drop(current);
        let ready = probe.result.lock().map_err(|_| LoginPathSkip::Failed)?;
        let (ready, _) = probe
            .complete
            .wait_timeout_while(ready, LIMIT, |ready| ready.is_none())
            .map_err(|_| LoginPathSkip::Failed)?;
        ready.clone().unwrap_or(Err(LoginPathSkip::TimedOut))
    }

    fn terminal_present() -> Result<bool, LoginPathSkip> {
        // SAFETY: constant NUL-terminated path, no mode argument for a read-only open.
        let terminal = unsafe {
            libc::open(
                c"/dev/tty".as_ptr(),
                libc::O_RDONLY | libc::O_NOCTTY | libc::O_CLOEXEC,
            )
        };
        if terminal >= 0 {
            // SAFETY: this descriptor was opened above and is owned here.
            unsafe { libc::close(terminal) };
            return Ok(true);
        }
        match io::Error::last_os_error().raw_os_error() {
            Some(libc::ENXIO | libc::ENODEV | libc::ENOTTY) => Ok(false),
            _ => Err(LoginPathSkip::Failed),
        }
    }

    fn run_login_path(
        account: &LoginAccount,
        deadline: Instant,
        has_terminal: bool,
    ) -> ProbeResult {
        if has_terminal {
            return Err(LoginPathSkip::TerminalPresent);
        }
        match account.shell.file_name().and_then(|name| name.to_str()) {
            Some("sh" | "dash" | "bash" | "zsh") => {}
            _ => return Err(LoginPathSkip::UnsupportedShell),
        }
        let home = account
            .home
            .canonicalize()
            .ok()
            .filter(|home| home.is_dir())
            .ok_or(LoginPathSkip::ShellNotTrusted)?;
        static NEXT_MARKER: AtomicU64 = AtomicU64::new(0);
        let marker = format!(
            "AIRK_PATH_{}_{}",
            std::process::id(),
            NEXT_MARKER.fetch_add(1, Ordering::Relaxed)
        );
        let shell = account
            .shell
            .canonicalize()
            .map_err(|_| LoginPathSkip::ShellNotTrusted)?;
        let mut command = Command::new(&shell);
        command
            .args(["-lc", PRINT_PATH])
            .env_clear()
            .env("HOME", &home)
            .env("USER", &account.name)
            .env("LOGNAME", &account.name)
            .env("SHELL", &account.shell)
            .env("TERM", "dumb")
            .env("LC_ALL", "C")
            .env("PATH", "/usr/bin:/bin")
            .env("AIRK_PATH_MARKER", &marker)
            .env("AIRK_RESOLVING_PATH", "1")
            .current_dir(home)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null());

        let trusted = account.shell.is_absolute()
            && shell.is_absolute()
            && fs::symlink_metadata(&shell).is_ok_and(|metadata| {
                metadata.is_file()
                    && (metadata.uid() == 0 || metadata.uid() == account.uid)
                    && metadata.mode() & 0o111 != 0
                    && metadata.mode() & 0o022 == 0
            });
        if !trusted {
            return Err(LoginPathSkip::ShellNotTrusted);
        }
        if Instant::now() >= deadline {
            return Err(LoginPathSkip::TimedOut);
        }
        let mut child = ContainedChild::spawn(&mut command).map_err(|_| LoginPathSkip::Failed)?;
        let mut stdout = child.stdout.take().ok_or(LoginPathSkip::Failed)?;
        let descriptor = stdout.as_raw_fd();
        // SAFETY: the descriptor is valid and held by stdout throughout the read.
        let flags = unsafe { libc::fcntl(descriptor, libc::F_GETFL) };
        if flags < 0
            || unsafe { libc::fcntl(descriptor, libc::F_SETFL, flags | libc::O_NONBLOCK) } < 0
        {
            return Err(LoginPathSkip::Failed);
        }
        let mut output = Vec::new();
        let mut block = [0; 4096];
        loop {
            if Instant::now() >= deadline {
                return Err(LoginPathSkip::TimedOut);
            }
            let terminal = child.try_wait().map_err(|_| LoginPathSkip::Failed)?;
            match stdout.read(&mut block) {
                Ok(0) => {}
                Ok(length) => {
                    if output.len() + length > MAX_OUTPUT {
                        return Err(LoginPathSkip::OutputNotUsable);
                    }
                    output.extend_from_slice(&block[..length]);
                    continue;
                }
                Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
                Err(error) if error.kind() == io::ErrorKind::WouldBlock => {}
                Err(_) => return Err(LoginPathSkip::Failed),
            }
            if let Some(status) = terminal {
                if !status.success() {
                    return Err(LoginPathSkip::Failed);
                }
                return folders(&output, &marker);
            }
            thread::park_timeout(Duration::from_millis(5));
        }
    }

    fn folders(output: &[u8], marker: &str) -> ProbeResult {
        let output = std::str::from_utf8(output).map_err(|_| LoginPathSkip::OutputNotUsable)?;
        let mut lines = output.lines();
        let path = lines
            .find(|line| *line == marker)
            .and_then(|_| lines.next())
            .ok_or(LoginPathSkip::OutputNotUsable)?;
        if lines.next() != Some(marker) || lines.any(|line| line == marker) {
            return Err(LoginPathSkip::OutputNotUsable);
        }
        Ok(std::env::split_paths(path)
            .filter_map(|folder| checked(folder).ok())
            .collect())
    }

    #[cfg(test)]
    mod tests {
        use super::*;
        use std::os::unix::fs::PermissionsExt;

        fn fixture(script: &str) -> (tempfile::TempDir, LoginAccount) {
            let home = tempfile::tempdir().unwrap();
            let shell = home.path().join("bash");
            fs::write(&shell, format!("#!/bin/sh\nset -eu\n{script}\n")).unwrap();
            fs::set_permissions(&shell, fs::Permissions::from_mode(0o700)).unwrap();
            let account = LoginAccount {
                // SAFETY: reads the effective caller UID.
                uid: unsafe { libc::geteuid() },
                home: home.path().to_owned(),
                name: "fixture-owner".into(),
                shell,
            };
            (home, account)
        }

        #[test]
        fn login_path_uses_fixed_arguments_and_discards_startup_noise() {
            let (_home, account) = fixture(
                r#"test "$#" -eq 2
test "$1" = "-lc"
test "$HOME" = "$PWD"
test "$AIRK_RESOLVING_PATH" = 1
test "$USER" = fixture-owner
test "$LOGNAME" = fixture-owner
test "$TERM" = dumb
test "$PATH" = /usr/bin:/bin
test -z "${NPM_CONFIG_PREFIX+x}"
if read -r ignored; then exit 1; fi
printf 'startup noise\n'
printf 'stderr noise\n' >&2
PATH="/fixture/one:relative::.:/fixture/two"
export PATH
eval "$2"
printf 'unrelated tail\n'"#,
            );
            assert_eq!(
                run_login_path(&account, Instant::now() + LIMIT, false),
                Ok(vec![
                    PathBuf::from("/fixture/one"),
                    PathBuf::from("/fixture/two")
                ])
            );
        }

        fn fixture_with_background(script: &str) -> (tempfile::TempDir, LoginAccount) {
            fixture(&format!(
                "/bin/sleep 30 &\nprintf '%s' \"$!\" > background-pid\n{script}"
            ))
        }

        fn assert_background_gone(home: &std::path::Path) {
            let pid = fs::read_to_string(home.join("background-pid")).unwrap();
            let pid: u32 = pid.parse().unwrap();
            #[cfg(target_os = "linux")]
            if let Ok(record) = fs::read_to_string(format!("/proc/{pid}/stat")) {
                assert_eq!(
                    record
                        .rsplit_once(") ")
                        .unwrap()
                        .1
                        .split_whitespace()
                        .next(),
                    Some("Z")
                );
            }
            #[cfg(target_os = "macos")]
            assert!(!crate::unix_peer::UnixPeer::open(pid).is_ok_and(|child| child.is_live()));
        }

        #[test]
        fn login_path_times_out_a_hanging_shell() {
            let (home, account) = fixture_with_background("wait");
            // The shell needs time to write background-pid. macOS can start a new file slowly.
            assert_eq!(
                run_login_path(&account, Instant::now() + LIMIT, false),
                Err(LoginPathSkip::TimedOut)
            );
            assert_background_gone(home.path());
        }

        #[test]
        fn login_path_drains_background_child_after_leader_success() {
            let (home, account) = fixture_with_background("eval \"$2\"");
            assert_eq!(
                run_login_path(&account, Instant::now() + LIMIT, false),
                Ok(vec![PathBuf::from("/usr/bin"), PathBuf::from("/bin")])
            );
            assert_background_gone(home.path());
        }

        #[test]
        fn login_path_classifies_skips_without_returning_output() {
            let (home, mut account) = fixture_with_background("printf 'no marker\n'");
            assert_eq!(
                run_login_path(&account, Instant::now() + LIMIT, true),
                Err(LoginPathSkip::TerminalPresent)
            );
            assert_eq!(
                run_login_path(&account, Instant::now() + LIMIT, false),
                Err(LoginPathSkip::OutputNotUsable)
            );
            assert_background_gone(home.path());
            fs::set_permissions(&account.shell, fs::Permissions::from_mode(0o722)).unwrap();
            assert_eq!(
                run_login_path(&account, Instant::now() + LIMIT, false),
                Err(LoginPathSkip::ShellNotTrusted)
            );
            account.shell.set_file_name("fish");
            assert_eq!(
                run_login_path(&account, Instant::now() + LIMIT, false),
                Err(LoginPathSkip::UnsupportedShell)
            );
        }

        #[test]
        fn login_path_caps_output_even_while_the_shell_runs() {
            let (home, account) = fixture_with_background(
                "while :; do printf 'a full line of startup output that must be discarded\\n'; done",
            );
            assert_eq!(
                run_login_path(&account, Instant::now() + LIMIT, false),
                Err(LoginPathSkip::OutputNotUsable)
            );
            assert_background_gone(home.path());
        }
    }
}
