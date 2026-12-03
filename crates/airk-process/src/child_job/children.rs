// SPDX-License-Identifier: Apache-2.0
//! Atomic Windows launch into a turn's outer and exclusive leaf jobs.

use super::{AtomicJobChild, ChildJob};
use anyhow::{Result, ensure};
use std::{collections::BTreeMap, path::Path};

impl ChildJob {
    /// Launch into the outer turn job and this separate coordinator or child job.
    /// Creation fails if Windows cannot form the root-to-leaf chain.
    pub fn spawn_guarded_nested_command(
        &self,
        outer: &Self,
        program: &Path,
        args: &[String],
        cwd: &Path,
        environment: &BTreeMap<String, String>,
    ) -> Result<AtomicJobChild> {
        ensure!(!std::ptr::eq(self, outer), "nested jobs must be distinct");
        self.spawn_guarded_command_with_parent(program, args, cwd, environment, Some(outer))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        io::{BufRead, BufReader, Read},
        os::windows::{
            io::{AsHandle, AsRawHandle, FromRawHandle, OwnedHandle},
            process::CommandExt,
        },
        process::{Command, Stdio},
        sync::{Barrier, mpsc},
        time::Duration,
    };

    #[test]
    #[ignore = "fixture launched inside each nested native job"]
    fn waiting_process() -> Result<()> {
        println!("nested fixture ready {}", std::process::id());
        let mut signal = [0];
        std::io::stdin().read_exact(&mut signal)?;
        Ok(())
    }

    #[test]
    #[ignore = "fixture adds a native descendant to the child leaf"]
    fn process_with_descendant() -> Result<()> {
        use windows_sys::Win32::System::Threading::CREATE_NO_WINDOW;
        let mut descendant = Command::new(std::env::current_exe()?)
            .creation_flags(CREATE_NO_WINDOW)
            .args(fixture_args("waiting_process"))
            .stdin(Stdio::piped())
            .spawn()?;
        let _keep_open = descendant.stdin.take().expect("descendant input");
        let observed = descendant.wait()?;
        ensure!(observed.success(), "fixture descendant exited unexpectedly");
        Ok(())
    }

    fn fixture_args(name: &str) -> [String; 4] {
        [
            "--ignored".into(),
            "--nocapture".into(),
            "--exact".into(),
            format!("child_job::children::tests::{name}"),
        ]
    }

    fn await_ready(process: &mut AtomicJobChild) -> Result<u32> {
        let output = process
            .stdout
            .take()
            .ok_or_else(|| anyhow::anyhow!("fixture stdout missing"))?;
        let (notify, ready) = mpsc::sync_channel(1);
        let reader = std::thread::spawn(move || {
            for line in BufReader::new(output).lines() {
                match line {
                    Ok(line) => {
                        if let Some(pid) = line.strip_prefix("nested fixture ready ") {
                            let _ = notify.send(pid.parse::<u32>());
                            break;
                        }
                    }
                    Err(_) => break,
                }
            }
        });
        let pid = ready.recv_timeout(Duration::from_secs(5))??;
        reader
            .join()
            .map_err(|_| anyhow::anyhow!("fixture reader failed"))?;
        Ok(pid)
    }

    fn fixture_process_handle(pid: u32) -> Result<OwnedHandle> {
        use windows_sys::Win32::System::Threading::{
            OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_SYNCHRONIZE,
        };
        // SAFETY: the fixture reports its own PID while blocked on the input pipe.
        let process = unsafe {
            OpenProcess(
                PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_SYNCHRONIZE,
                0,
                pid,
            )
        };
        if process.is_null() {
            return Err(std::io::Error::last_os_error().into());
        }
        // SAFETY: OpenProcess returned an owned kernel handle.
        Ok(unsafe { OwnedHandle::from_raw_handle(process) })
    }

    #[test]
    fn nested_sibling_jobs_isolate_stop_and_outer_drain_in_twenty_trials() -> Result<()> {
        use windows_sys::Win32::{
            Foundation::WAIT_OBJECT_0, System::Threading::WaitForSingleObject,
        };
        let program = std::env::current_exe()?;
        let cwd = std::env::temp_dir().canonicalize()?;
        let args = fixture_args("waiting_process");
        let descendant_args = fixture_args("process_with_descendant");

        for trial in 1..=20 {
            let outer = ChildJob::unassigned()?;
            let coordinator = ChildJob::unassigned()?;
            let leaf = ChildJob::unassigned()?;
            let mut parent_process = coordinator.spawn_guarded_nested_command(
                &outer,
                &program,
                &args,
                &cwd,
                &BTreeMap::new(),
            )?;
            let mut leaf_process = leaf.spawn_guarded_nested_command(
                &outer,
                &program,
                &descendant_args,
                &cwd,
                &BTreeMap::new(),
            )?;
            assert_eq!(await_ready(&mut parent_process)?, parent_process.id());
            let grandchild = await_ready(&mut leaf_process)?;
            assert_ne!(grandchild, leaf_process.id());
            assert!(parent_process.assigned_to(&outer)?);
            assert!(leaf_process.assigned_to(&outer)?);
            assert!(parent_process.assigned_to(&coordinator)?);
            assert!(leaf_process.assigned_to(&leaf)?);
            assert!(!leaf_process.assigned_to(&coordinator)?);
            assert!(!parent_process.assigned_to(&leaf)?);
            let grandchild = fixture_process_handle(grandchild)?;
            assert!(
                leaf.contains_live_process(grandchild.as_handle()),
                "child leaf trial {trial}"
            );
            assert!(
                outer.contains_live_process(grandchild.as_handle()),
                "outer job trial {trial}"
            );
            assert!(
                !coordinator.contains_live_process(grandchild.as_handle()),
                "coordinator trial {trial}"
            );
            assert!(parent_process.try_wait()?.is_none());
            assert!(leaf_process.try_wait()?.is_none());

            leaf.terminate_and_wait(Duration::from_secs(5))?;
            assert!(
                leaf_process.try_wait()?.is_some(),
                "child drain trial {trial}"
            );
            // SAFETY: this is the same retained process observed in both jobs before drain.
            let grandchild_exit = unsafe { WaitForSingleObject(grandchild.as_raw_handle(), 0) };
            assert_eq!(
                grandchild_exit, WAIT_OBJECT_0,
                "grandchild survived trial {trial}"
            );
            assert!(
                leaf.member_pids()?.is_empty(),
                "leaf job survived trial {trial}"
            );
            assert!(
                parent_process.try_wait()?.is_none(),
                "coordinator stopped in trial {trial}"
            );
            outer.terminate_and_wait(Duration::from_secs(5))?;
            assert!(
                parent_process.try_wait()?.is_some(),
                "outer drain trial {trial}"
            );
            assert!(outer.member_pids()?.is_empty());
        }
        Ok(())
    }

    #[test]
    fn nested_launch_and_drain_are_atomic() -> Result<()> {
        let program = std::env::current_exe()?;
        let cwd = std::env::temp_dir().canonicalize()?;
        let args = fixture_args("waiting_process");
        let outer = ChildJob::unassigned()?;
        let leaf = ChildJob::unassigned()?;
        let start = Barrier::new(2);

        let launched = std::thread::scope(|scope| -> Result<_> {
            let attempt = scope.spawn(|| {
                start.wait();
                leaf.spawn_guarded_nested_command(&outer, &program, &args, &cwd, &BTreeMap::new())
            });
            start.wait();
            outer.terminate_and_wait(Duration::from_secs(5))?;
            attempt
                .join()
                .map_err(|_| anyhow::anyhow!("launch race fixture failed"))
        })?;
        match launched {
            Ok(mut process) => assert!(process.try_wait()?.is_some(), "racing process survived"),
            Err(error) => assert_eq!(error.to_string(), "owned job is draining or drained"),
        }
        assert!(outer.member_pids()?.is_empty());
        let retry =
            leaf.spawn_guarded_nested_command(&outer, &program, &args, &cwd, &BTreeMap::new());
        assert_eq!(
            retry
                .err()
                .expect("drain permanently fences launch")
                .to_string(),
            "owned job is draining or drained"
        );
        Ok(())
    }
}
