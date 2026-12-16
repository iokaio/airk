// SPDX-License-Identifier: Apache-2.0
//! Native fake-vendor tests for the production Workbench reaper and sockets.
#![cfg(any(target_os = "linux", target_os = "macos"))]

use airk_process::{
    child_job::posix::{PosixJob, PosixJobChild},
    unix_peer::UnixPeer,
};
use anyhow::{Result, ensure};
use std::{
    collections::BTreeMap,
    io::{BufRead, BufReader, Read, Write},
    os::{
        fd::{AsRawFd, FromRawFd, OwnedFd},
        unix::net::UnixStream,
    },
    path::Path,
    process::{Command, Stdio},
    sync::mpsc,
    time::Duration,
};

const DEADLINE: Duration = Duration::from_secs(8);
const VENDOR: &str = "( /bin/sleep 60 </dev/null & printf '%s\n' \"$!\" ); read -r done";
#[cfg(target_os = "linux")]
const DETACHED_VENDOR: &str =
    "/usr/bin/setsid /bin/sh -c 'printf \"%s\\n\" \"$$\"; exec /bin/sleep 60' & read -r done";

struct Lifetime(OwnedFd);

impl Lifetime {
    fn watch(pid: u32) -> Result<Self> {
        #[cfg(target_os = "linux")]
        {
            // SAFETY: the kernel returns one fresh owned pidfd or errno.
            let result = unsafe { libc::syscall(libc::SYS_pidfd_open, pid, 0) };
            ensure!(
                result >= 0,
                "fixture pidfd unavailable: {}",
                std::io::Error::last_os_error()
            );
            Ok(Self(unsafe { OwnedFd::from_raw_fd(result as i32) }))
        }
        #[cfg(target_os = "macos")]
        {
            // SAFETY: kqueue returns a new descriptor. The registration refers
            // to the fake process while the fixture holds it open.
            let queue = unsafe { libc::kqueue() };
            ensure!(
                queue >= 0,
                "fixture kqueue unavailable: {}",
                std::io::Error::last_os_error()
            );
            let queue = unsafe { OwnedFd::from_raw_fd(queue) };
            let observation = libc::kevent {
                ident: pid as libc::uintptr_t,
                filter: libc::EVFILT_PROC,
                flags: libc::EV_ADD | libc::EV_ONESHOT,
                fflags: libc::NOTE_EXIT,
                data: 0,
                udata: std::ptr::null_mut(),
            };
            ensure!(
                unsafe {
                    libc::kevent(
                        queue.as_raw_fd(),
                        &observation,
                        1,
                        std::ptr::null_mut(),
                        0,
                        std::ptr::null(),
                    )
                } == 0,
                "fixture process registration failed: {}",
                std::io::Error::last_os_error()
            );
            Ok(Self(queue))
        }
    }

    fn peer(&self, pid: u32) -> Result<UnixPeer> {
        #[cfg(target_os = "linux")]
        return UnixPeer::from_relayed_pidfd(pid, self.0.try_clone()?);
        #[cfg(target_os = "macos")]
        UnixPeer::open(pid)
    }

    fn exited(&self, deadline: Duration) -> Result<bool> {
        let mut fd = libc::pollfd {
            fd: self.0.as_raw_fd(),
            events: libc::POLLIN,
            revents: 0,
        };
        // SAFETY: the native exit witness and its initialized poll buffer are live.
        let observed = unsafe { libc::poll(&mut fd, 1, deadline.as_millis().try_into()?) };
        ensure!(
            observed >= 0,
            "fixture exit observation failed: {}",
            std::io::Error::last_os_error()
        );
        Ok(observed == 1 && fd.revents & libc::POLLIN != 0)
    }
}

fn reaper_executable() -> Result<std::path::PathBuf> {
    let cargo = Path::new(env!("CARGO_BIN_EXE_airk"));
    if cargo.is_absolute() && cargo.is_file() {
        return Ok(cargo.to_owned());
    }
    // A cross-built test can run natively with its sibling binary under a
    // different path syntax. Cargo places this test under <profile>/deps/.
    let test = std::env::current_exe()?;
    let profile = test
        .parent()
        .and_then(Path::parent)
        .ok_or_else(|| anyhow::anyhow!("Cargo test profile missing"))?;
    Ok(profile.join("airk").canonicalize()?)
}

fn job() -> Result<PosixJob> {
    PosixJob::with_reaper(reaper_executable()?)
}

#[test]
fn workbench_picker_status_job_supplies_eof_on_stdin() -> Result<()> {
    use std::{fs, os::unix::fs::PermissionsExt};

    let fixture = tempfile::tempdir()?;
    let root = fixture.path().canonicalize()?;
    let executable = root.join("codex");
    fs::write(
        &executable,
        br#"#!/bin/sh
case "$#:$*" in
  '2:login status')
    line=''
    if IFS= read -r line || [ -n "$line" ]; then exit 33; fi
    printf '%s\n' 'Logged in using an API key'
    ;;
  '1:--version') printf '%s\n' 'codex 7.8.9' ;;
  *) exit 34 ;;
esac
"#,
    )?;
    fs::set_permissions(&executable, fs::Permissions::from_mode(0o700))?;
    let output = Command::new(reaper_executable()?)
        .args(["workbench", "clients"])
        .env_clear()
        .env("PATH", &root)
        .output()?;
    assert!(output.status.success(), "{output:?}");
    let picker: serde_json::Value = serde_json::from_slice(&output.stdout)?;
    assert_eq!(picker["schema"], "airk.workbench.clients/1");
    let clients = picker["clients"]
        .as_array()
        .expect("complete picker inventory");
    let available: Vec<_> = clients
        .iter()
        .filter(|row| row["available"] == true)
        .collect();
    assert_eq!(available.len(), 1, "{picker}");
    assert_eq!(available[0]["adapter_id"], "codex", "{picker}");
    assert_eq!(
        available[0]["executable"],
        executable.to_str().unwrap(),
        "{picker}"
    );
    assert_eq!(available[0]["status_label"], "OpenAI API key", "{picker}");
    assert_eq!(available[0]["vendor_version"], "7.8.9", "{picker}");
    Ok(())
}

fn vendor(job: &PosixJob, outer: Option<&PosixJob>, script: &str) -> Result<PosixJobChild> {
    let executable = Path::new("/bin/sh").canonicalize()?;
    let cwd = std::env::current_dir()?.canonicalize()?;
    let args = ["-c".to_owned(), script.to_owned()];
    let environment = BTreeMap::new();
    if let Some(outer) = outer {
        job.spawn_guarded_nested_command(outer, &executable, &args, &cwd, &environment)
    } else {
        job.spawn_guarded_command(&executable, &args, &cwd, &environment)
    }
}

fn ready(reader: impl Read + Send + 'static, prefix: &'static str) -> Result<u32> {
    let (send, receive) = mpsc::sync_channel(1);
    std::thread::spawn(move || {
        let observed = BufReader::new(reader).lines().find_map(|line| {
            let line = line.ok()?;
            let (_, value) = line.split_once(prefix)?;
            value.trim().parse::<u32>().ok()
        });
        let _ = send.send(observed);
    });
    receive
        .recv_timeout(DEADLINE)?
        .ok_or_else(|| anyhow::anyhow!("fake vendor PID missing"))
}

#[test]
fn posix_workbench_nested_stop_drains_double_fork_and_preserves_sibling() -> Result<()> {
    let outer = job()?;
    let coordinator = job()?;
    let leaf = job()?;
    let mut parent = vendor(&coordinator, Some(&outer), VENDOR)?;
    let mut child = vendor(&leaf, Some(&outer), VENDOR)?;
    let parent_pid = ready(parent.stdout.take().unwrap(), "")?;
    let child_pid = ready(child.stdout.take().unwrap(), "")?;
    let parent_lifetime = Lifetime::watch(parent_pid)?;
    let child_lifetime = Lifetime::watch(child_pid)?;
    let parent_member = parent_lifetime.peer(parent_pid)?;
    let child_member = child_lifetime.peer(child_pid)?;
    assert!(outer.contains_live_process(&parent_member));
    assert!(outer.contains_live_process(&child_member));
    assert!(leaf.contains_live_process(&child_member));
    assert!(!leaf.contains_live_process(&parent_member));

    leaf.terminate_and_wait(DEADLINE)?;
    assert!(child_lifetime.exited(DEADLINE)?);
    assert!(child.try_wait()?.is_some());
    assert!(!parent_lifetime.exited(Duration::ZERO)?);
    assert!(vendor(&leaf, Some(&outer), VENDOR).is_err());

    outer.terminate_and_wait(DEADLINE)?;
    assert!(parent_lifetime.exited(DEADLINE)?);
    assert!(parent.try_wait()?.is_some());
    assert!(vendor(&job()?, Some(&outer), VENDOR).is_err());
    Ok(())
}

#[cfg(target_os = "linux")]
#[test]
fn posix_workbench_linux_drains_a_new_session_without_granting_membership() -> Result<()> {
    let job = job()?;
    let mut process = vendor(&job, None, DETACHED_VENDOR)?;
    let pid = ready(process.stdout.take().unwrap(), "")?;
    let lifetime = Lifetime::watch(pid)?;
    let peer = lifetime.peer(pid)?;
    assert!(!lifetime.exited(Duration::ZERO)?);
    assert!(!job.contains_live_process(&peer));
    job.terminate_and_wait(DEADLINE)?;
    assert!(lifetime.exited(DEADLINE)?);
    Ok(())
}

#[test]
#[ignore = "launched by posix_workbench_abrupt_owner_loss_drains_after_host_death"]
fn posix_workbench_abrupt_owner_fixture() -> Result<()> {
    let job = job()?;
    let mut process = vendor(&job, None, VENDOR)?;
    let pid = ready(process.stdout.take().unwrap(), "")?;
    println!("vendor descendant {pid}");
    std::io::stdout().flush()?;
    let mut command = [0u8];
    std::io::stdin().read_exact(&mut command)?;
    Ok(())
}

#[test]
fn posix_workbench_abrupt_owner_loss_drains_after_host_death() -> Result<()> {
    let mut host = Command::new(std::env::current_exe()?)
        .args([
            "--exact",
            "posix_workbench_abrupt_owner_fixture",
            "--ignored",
            "--nocapture",
        ])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()?;
    let witness =
        ready(host.stdout.take().unwrap(), "vendor descendant ").and_then(Lifetime::watch);
    // Always settle the fixture, even if its readiness failed.
    host.kill()?;
    host.wait()?;
    ensure!(
        witness?.exited(DEADLINE)?,
        "vendor descendant outlived the terminated host"
    );
    Ok(())
}

#[test]
fn posix_workbench_console_has_a_single_cli_entry() -> Result<()> {
    let output = Command::new(reaper_executable()?)
        .args(["workbench", "--help"])
        .output()?;
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let help = String::from_utf8(output.stdout)?;
    for option in ["--console", "--web"] {
        assert_eq!(
            help.lines()
                .filter(|line| line.trim_start().starts_with(option))
                .count(),
            1
        );
    }
    Ok(())
}

#[cfg(target_os = "linux")]
#[test]
fn posix_workbench_console_receives_owner_greeting() -> Result<()> {
    use std::os::unix::fs::PermissionsExt;

    // Keep the private endpoint under the I1 socket path length limit.
    let runtime = tempfile::Builder::new()
        .prefix("wb")
        .permissions(std::fs::Permissions::from_mode(0o700))
        .tempdir_in("/tmp")?;
    let output = Command::new("python3")
        .env("XDG_RUNTIME_DIR", runtime.path())
        .arg("-B")
        .arg(Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/workbench_console_posix.py"))
        .arg(reaper_executable()?)
        .arg("--owner-only")
        .output()?;
    ensure!(
        output.status.success(),
        "foreground Workbench failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    Ok(())
}

#[test]
fn posix_workbench_inherited_parent_socket_attests() -> Result<()> {
    let (_owner, inherited) = UnixStream::pair()?;
    let input: OwnedFd = inherited.into();
    let result = Command::new(std::env::current_exe()?)
        .args([
            "--exact",
            "posix_workbench_inherited_parent_fixture",
            "--ignored",
        ])
        .stdin(Stdio::from(input))
        .output()?;
    ensure!(
        result.status.success(),
        "inherited parent fixture refused: {}",
        String::from_utf8_lossy(&result.stdout)
    );
    Ok(())
}

#[test]
#[ignore = "launched with inherited stdio by posix_workbench_inherited_parent_socket_attests"]
fn posix_workbench_inherited_parent_fixture() -> Result<()> {
    let parent = UnixPeer::from_inherited_parent(&std::io::stdin())?;
    // SAFETY: getppid and getpgrp query this fixture's native custody.
    let (pid, group) = unsafe { (libc::getppid() as u32, libc::getpgrp() as u32) };
    assert_eq!(parent.pid(), pid);
    assert!(parent.in_group(group));
    Ok(())
}

#[test]
fn posix_workbench_socket_peer_refuses_unowned_group_and_forged_stdio() -> Result<()> {
    let (socket, _other) = UnixStream::pair()?;
    match UnixPeer::from_socket(&socket) {
        Ok(peer) => {
            assert_eq!(peer.pid(), std::process::id());
            assert!(peer.is_live());
            assert!(!job()?.contains_live_process(&peer));
        }
        #[cfg(target_os = "linux")]
        Err(error) if error.is::<airk_process::unix_peer::SocketPeerProofUnavailable>() => {
            // An older kernel must refuse authenticated socket admission.
        }
        Err(error) => return Err(error),
    }

    let refused = Command::new(reaper_executable()?)
        .args(["workbench", "open"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .output()?;
    assert!(!refused.status.success());
    assert!(refused.stdout.is_empty());
    Ok(())
}
