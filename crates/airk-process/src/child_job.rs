// SPDX-License-Identifier: Apache-2.0
//! Windows descendant containment. Never changes host job policy or requests breakaway.
use anyhow::Result;

#[cfg(any(target_os = "linux", target_os = "macos"))]
pub mod posix;

#[cfg(windows)]
#[path = "child_job_named.rs"]
mod named;
#[cfg(windows)]
pub use named::{AtomicJobChild, NamedJobOpen};
#[cfg(windows)]
mod children;

#[cfg(windows)]
pub struct ChildJob(
    std::os::windows::io::OwnedHandle,
    std::sync::Mutex<DrainState>,
    u32,
);
#[cfg(windows)]
#[derive(Default)]
struct DrainState {
    started: bool,
    captured: Option<Vec<std::os::windows::io::OwnedHandle>>,
}
#[cfg(not(windows))]
pub struct ChildJob;

/// One Job's private completion queue. Attach it before launching a process.
#[cfg(windows)]
pub struct JobSettlement<'a> {
    job: &'a ChildJob,
    completion: std::os::windows::io::OwnedHandle,
}

#[cfg(windows)]
impl JobSettlement<'_> {
    /// Windows can signal an exited process before retiring its Job accounting.
    /// Wait for the original Job's kernel notifications, then check the count.
    pub fn wait_empty(&self, deadline: std::time::Instant) -> Result<()> {
        use std::os::windows::io::AsRawHandle;
        use windows_sys::Win32::{Foundation::WAIT_TIMEOUT, System::IO::GetQueuedCompletionStatus};
        while self.job.active_process_count()? != 0 {
            let remaining = deadline.saturating_duration_since(std::time::Instant::now());
            anyhow::ensure!(
                !remaining.is_zero(),
                "Job still accounts for a live process"
            );
            let timeout = remaining
                .as_millis()
                .saturating_add(1)
                .min(u128::from(u32::MAX - 1)) as u32;
            let mut message = 0;
            let mut key = 0;
            let mut payload = std::ptr::null_mut();
            // SAFETY: the unique completion port and all writable argument buffers are live.
            if unsafe {
                GetQueuedCompletionStatus(
                    self.completion.as_raw_handle(),
                    &mut message,
                    &mut key,
                    &mut payload,
                    timeout,
                )
            } == 0
            {
                let error = std::io::Error::last_os_error();
                if error.raw_os_error() != Some(WAIT_TIMEOUT as i32) {
                    return Err(error.into());
                }
            } else {
                anyhow::ensure!(
                    key == self.job.0.as_raw_handle() as usize,
                    "unexpected Job completion key",
                );
            }
        }
        Ok(())
    }
}

impl ChildJob {
    #[cfg(windows)]
    pub fn watch_settlement(&self) -> Result<JobSettlement<'_>> {
        use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
        use windows_sys::Win32::{
            Foundation::INVALID_HANDLE_VALUE,
            System::{
                IO::CreateIoCompletionPort,
                JobObjects::{
                    JOBOBJECT_ASSOCIATE_COMPLETION_PORT,
                    JobObjectAssociateCompletionPortInformation, SetInformationJobObject,
                },
            },
        };
        // SAFETY: an invalid file handle with a null existing port creates a fresh queue.
        let port =
            unsafe { CreateIoCompletionPort(INVALID_HANDLE_VALUE, std::ptr::null_mut(), 0, 1) };
        if port.is_null() {
            return Err(std::io::Error::last_os_error().into());
        }
        // SAFETY: creation returned a non-null, newly owned port.
        let completion = unsafe { OwnedHandle::from_raw_handle(port) };
        let association = JOBOBJECT_ASSOCIATE_COMPLETION_PORT {
            CompletionKey: self.0.as_raw_handle(),
            CompletionPort: completion.as_raw_handle(),
        };
        // SAFETY: both handles remain owned and the native association has the expected size.
        if unsafe {
            SetInformationJobObject(
                self.0.as_raw_handle(),
                JobObjectAssociateCompletionPortInformation,
                (&association as *const JOBOBJECT_ASSOCIATE_COMPLETION_PORT).cast(),
                std::mem::size_of_val(&association) as u32,
            )
        } == 0
        {
            return Err(std::io::Error::last_os_error().into());
        }
        Ok(JobSettlement {
            job: self,
            completion,
        })
    }

    /// Test membership in this exact Job through a retained live process.
    #[cfg(windows)]
    pub fn contains_live_process(&self, process: std::os::windows::io::BorrowedHandle<'_>) -> bool {
        use std::os::windows::io::AsRawHandle;
        use windows_sys::Win32::{
            Foundation::WAIT_TIMEOUT,
            System::{JobObjects::IsProcessInJob, Threading::WaitForSingleObject},
        };
        let mut member = 0;
        // SAFETY: both handles remain retained and member is writable.
        unsafe {
            IsProcessInJob(process.as_raw_handle(), self.0.as_raw_handle(), &mut member) != 0
                && member != 0
                && WaitForSingleObject(process.as_raw_handle(), 0) == WAIT_TIMEOUT
        }
    }

    /// Count live processes in the retained Job. The PID roster can still
    /// include an exited process. Use the kernel's accounting for liveness.
    #[cfg(windows)]
    fn active_process_count(&self) -> std::io::Result<u32> {
        use std::os::windows::io::AsRawHandle;
        use windows_sys::Win32::System::JobObjects::{
            JOBOBJECT_BASIC_ACCOUNTING_INFORMATION, JobObjectBasicAccountingInformation,
            QueryInformationJobObject,
        };
        // SAFETY: all-zero values are valid defaults for this native structure.
        let mut accounting: JOBOBJECT_BASIC_ACCOUNTING_INFORMATION = unsafe { std::mem::zeroed() };
        // SAFETY: the Job handle is retained and the writable buffer matches the class.
        if unsafe {
            QueryInformationJobObject(
                self.0.as_raw_handle(),
                JobObjectBasicAccountingInformation,
                (&mut accounting as *mut JOBOBJECT_BASIC_ACCOUNTING_INFORMATION).cast(),
                std::mem::size_of_val(&accounting) as u32,
                std::ptr::null_mut(),
            )
        } == 0
        {
            return Err(std::io::Error::last_os_error());
        }
        Ok(accounting.ActiveProcesses)
    }

    pub fn drain(&self) {
        #[cfg(windows)]
        while self
            .terminate_and_wait(std::time::Duration::from_secs(2))
            .is_err()
        {
            // Unknown OS state retains ownership, rather than freeing capacity.
            std::thread::sleep(std::time::Duration::from_millis(100));
        }
    }

    /// Killing a job is asynchronous. Capacity and owner locks must remain held
    /// until the kernel confirms that every process in this exact job exited.
    #[cfg(windows)]
    pub fn terminate_and_wait(&self, timeout: std::time::Duration) -> Result<()> {
        use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
        use windows_sys::Win32::System::JobObjects::{
            IsProcessInJob, JOB_OBJECT_LIMIT_ACTIVE_PROCESS, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
            JOBOBJECT_EXTENDED_LIMIT_INFORMATION, JobObjectBasicProcessIdList,
            JobObjectExtendedLimitInformation, QueryInformationJobObject, SetInformationJobObject,
            TerminateJobObject,
        };
        use windows_sys::Win32::System::Threading::{
            OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_SYNCHRONIZE,
            WaitForSingleObject,
        };
        let deadline = std::time::Instant::now() + timeout;
        let mut drain = self
            .1
            .lock()
            .map_err(|_| anyhow::anyhow!("job drain state unavailable"))?;
        drain.started = true;
        if drain.captured.is_none() {
            // A finite initial process ceiling bounds this snapshot. Lowering it
            // to one prevents any still-live job member from creating another
            // descendant while we capture exact waitable handles for termination.
            let mut limits: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = unsafe { std::mem::zeroed() };
            // Preserve extraction memory/CPU limits while closing creation.
            anyhow::ensure!(
                unsafe {
                    QueryInformationJobObject(
                        self.0.as_raw_handle(),
                        JobObjectExtendedLimitInformation,
                        (&mut limits as *mut JOBOBJECT_EXTENDED_LIMIT_INFORMATION).cast(),
                        std::mem::size_of_val(&limits) as u32,
                        std::ptr::null_mut(),
                    )
                } != 0,
                "owned job limits unavailable"
            );
            let process_limit = self.2;
            anyhow::ensure!(
                (1..=64).contains(&process_limit)
                    && (limits.BasicLimitInformation.ActiveProcessLimit == 1
                        || limits.BasicLimitInformation.ActiveProcessLimit == process_limit),
                "owned job process ceiling changed"
            );
            anyhow::ensure!(
                limits.BasicLimitInformation.LimitFlags & JOB_OBJECT_LIMIT_ACTIVE_PROCESS != 0,
                "owned job process ceiling unavailable"
            );
            limits.BasicLimitInformation.LimitFlags |=
                JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE | JOB_OBJECT_LIMIT_ACTIVE_PROCESS;
            limits.BasicLimitInformation.ActiveProcessLimit = 1;
            anyhow::ensure!(
                unsafe {
                    SetInformationJobObject(
                        self.0.as_raw_handle(),
                        JobObjectExtendedLimitInformation,
                        (&limits as *const JOBOBJECT_EXTENDED_LIMIT_INFORMATION).cast(),
                        std::mem::size_of_val(&limits) as u32,
                    )
                } != 0,
                "cannot close owned descendant admission: {}",
                std::io::Error::last_os_error()
            );
            #[repr(C)]
            struct ProcessList {
                assigned: u32,
                listed: u32,
                ids: [usize; 64],
            }
            let mut list = ProcessList {
                assigned: 0,
                listed: 0,
                ids: [0; 64],
            };
            // SAFETY: the Job handle is retained and the process-list buffer is writable.
            if unsafe {
                QueryInformationJobObject(
                    self.0.as_raw_handle(),
                    JobObjectBasicProcessIdList,
                    (&mut list as *mut ProcessList).cast(),
                    std::mem::size_of_val(&list) as u32,
                    std::ptr::null_mut(),
                )
            } == 0
            {
                let error = std::io::Error::last_os_error();
                return Err(anyhow::anyhow!(
                    "owned descendant snapshot unavailable: {error}"
                ));
            }
            if list.assigned > process_limit || list.listed != list.assigned {
                // The PID census can disagree while an exiting process is being
                // retired. After closing admission, confirm emptiness with the
                // kernel's live count before dispensing with waitable handles.
                anyhow::ensure!(
                    self.active_process_count()? == 0,
                    "owned descendant snapshot incomplete (assigned {}, listed {}, ceiling {})",
                    list.assigned,
                    list.listed,
                    process_limit
                );
                list.listed = 0;
            }
            let mut captured = Vec::new();
            for &pid in &list.ids[..list.listed as usize] {
                let pid: u32 = pid.try_into()?;
                // Read/synchronize only; membership binds any concurrently reused PID.
                let raw = unsafe {
                    OpenProcess(
                        PROCESS_SYNCHRONIZE | PROCESS_QUERY_LIMITED_INFORMATION,
                        0,
                        pid,
                    )
                };
                if raw.is_null() {
                    let error = std::io::Error::last_os_error();
                    if error.raw_os_error() == Some(87) {
                        continue;
                    } // Already gone.
                    return Err(error.into());
                }
                let process = unsafe { OwnedHandle::from_raw_handle(raw) };
                let mut associated = 0;
                anyhow::ensure!(
                    unsafe {
                        IsProcessInJob(
                            process.as_raw_handle(),
                            self.0.as_raw_handle(),
                            &mut associated,
                        )
                    } != 0,
                    "cannot verify owned descendant membership"
                );
                if associated != 0 {
                    captured.push(process);
                }
            }
            drain.captured = Some(captured);
        }
        // SAFETY: the owned anonymous job cannot be substituted by a reused PID.
        if unsafe { TerminateJobObject(self.0.as_raw_handle(), 1) } == 0 {
            return Err(std::io::Error::last_os_error().into());
        }
        loop {
            let active = self.active_process_count()?;
            let mut exited = true;
            for handle in drain.captured.as_ref().expect("job handles captured") {
                match unsafe { WaitForSingleObject(handle.as_raw_handle(), 0) } {
                    0 => (),
                    258 => exited = false,
                    _ => return Err(std::io::Error::last_os_error().into()),
                }
            }
            if active == 0 && exited {
                return Ok(());
            }
            anyhow::ensure!(
                std::time::Instant::now() < deadline,
                "owned descendants have not exited; retain their capacity and owner locks"
            );
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
    }

    /// Failure is explicit: do not continue with an uncontained running child.
    pub fn attach(child: &mut std::process::Child) -> Result<Self> {
        Self::attach_with_process_limit(child, 32)
    }

    /// Contain an explicitly bounded aggregate topology. Ordinary child owners
    /// retain the default 32-process ceiling; the caller must account for its
    /// parent, workers and service descendants within this finite ceiling.
    pub fn attach_with_process_limit(
        child: &mut std::process::Child,
        process_limit: u32,
    ) -> Result<Self> {
        let attached = (|| {
            anyhow::ensure!(
                (1..=64).contains(&process_limit),
                "invalid owned process ceiling"
            );
            Self::try_attach(child, process_limit)
        })();
        match attached {
            Ok(job) => Ok(job),
            Err(error) => {
                let _ = child.kill();
                let _ = child.wait();
                Err(error)
            }
        }
    }

    #[cfg(not(windows))]
    fn try_attach(_child: &std::process::Child, _process_limit: u32) -> Result<Self> {
        Ok(Self)
    }

    #[cfg(windows)]
    fn try_attach(child: &std::process::Child, process_limit: u32) -> Result<Self> {
        use std::os::windows::io::AsRawHandle;
        let job = Self::unassigned_with_process_limit(process_limit)?;
        // SAFETY: both owned handles remain live; nested-job denial stays an error.
        if unsafe {
            windows_sys::Win32::System::JobObjects::AssignProcessToJobObject(
                job.0.as_raw_handle(),
                child.as_raw_handle(),
            )
        } == 0
        {
            return Err(std::io::Error::last_os_error().into());
        }
        Ok(job)
    }

    /// Construct before a suspended extraction child is launched. The caller may
    /// strengthen limits and assign that child before allowing execution.
    #[cfg(windows)]
    pub fn unassigned() -> Result<Self> {
        Self::unassigned_with_process_limit(32)
    }

    #[cfg(windows)]
    pub fn unassigned_with_process_limit(process_limit: u32) -> Result<Self> {
        use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
        use windows_sys::Win32::System::JobObjects::{
            CreateJobObjectW, JOB_OBJECT_LIMIT_ACTIVE_PROCESS, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
            JOBOBJECT_EXTENDED_LIMIT_INFORMATION, JobObjectExtendedLimitInformation,
            SetInformationJobObject,
        };
        // SAFETY: anonymous, non-inheritable job with no caller-supplied pointers.
        let raw = unsafe { CreateJobObjectW(std::ptr::null(), std::ptr::null()) };
        if raw.is_null() {
            return Err(std::io::Error::last_os_error().into());
        }
        // SAFETY: successful CreateJobObjectW transfers one real handle.
        let handle = unsafe { OwnedHandle::from_raw_handle(raw) };
        // SAFETY: all-zero fields are valid defaults for this native value structure.
        let mut info: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = unsafe { std::mem::zeroed() };
        info.BasicLimitInformation.LimitFlags =
            JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE | JOB_OBJECT_LIMIT_ACTIVE_PROCESS;
        anyhow::ensure!(
            (1..=64).contains(&process_limit),
            "invalid owned process ceiling"
        );
        info.BasicLimitInformation.ActiveProcessLimit = process_limit;
        // SAFETY: live handle and initialized fixed-size structure with correct byte count.
        if unsafe {
            SetInformationJobObject(
                handle.as_raw_handle(),
                JobObjectExtendedLimitInformation,
                (&info as *const JOBOBJECT_EXTENDED_LIMIT_INFORMATION).cast(),
                std::mem::size_of_val(&info) as u32,
            )
        } == 0
        {
            return Err(std::io::Error::last_os_error().into());
        }
        Ok(Self(handle, std::sync::Mutex::default(), process_limit))
    }
}

#[cfg(windows)]
impl std::os::windows::io::AsRawHandle for ChildJob {
    fn as_raw_handle(&self) -> std::os::windows::io::RawHandle {
        self.0.as_raw_handle()
    }
}

#[cfg(windows)]
impl Drop for ChildJob {
    fn drop(&mut self) {
        // Retain the exact job and enclosing owner on unknown kernel state. Closing
        // the handle alone requests termination but does not prove completion.
        // This runs on supervision/cleanup threads, never the health handler.
        self.drain();
    }
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;
    use std::{
        io::{Read, Write},
        process::{Command, Stdio},
        time::Duration,
    };

    #[test]
    fn descendant_fixture() -> Result<()> {
        let Ok(mode) = std::env::var("AIRK_JOB_DRAIN_FIXTURE") else {
            return Ok(());
        };
        if mode == "descendant" {
            std::thread::sleep(Duration::from_secs(60));
        } else {
            // The parent attaches the job before allowing any descendant launch.
            std::io::stdin().read_exact(&mut [0])?;
            let mut ids = Vec::new();
            let count = std::env::var("AIRK_JOB_DRAIN_DESCENDANTS")
                .map_or(Ok(2), |value| value.parse::<usize>())?;
            for _ in 0..count {
                let child = Command::new(std::env::current_exe()?)
                    .args([
                        "--exact",
                        "child_job::tests::descendant_fixture",
                        "--nocapture",
                    ])
                    .env("AIRK_JOB_DRAIN_FIXTURE", "descendant")
                    .stdin(Stdio::null())
                    .spawn()?;
                ids.push(child.id().to_string());
            }
            std::fs::write(mode, ids.join("\n"))?;
        }
        Ok(())
    }

    #[test]
    fn drain_confirms_descendant_exit_after_its_parent_has_already_exited() -> Result<()> {
        drain_descendants(2, 32)
    }

    #[test]
    fn aggregate_topology_retains_and_drains_more_than_32_owned_processes() -> Result<()> {
        drain_descendants(34, 35)
    }

    #[test]
    fn unsupported_process_ceiling_refuses_and_reaps_child() -> Result<()> {
        let mut child = Command::new(std::env::current_exe()?)
            .args([
                "--exact",
                "child_job::tests::descendant_fixture",
                "--nocapture",
            ])
            .env("AIRK_JOB_DRAIN_FIXTURE", "descendant")
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()?;
        assert!(ChildJob::attach_with_process_limit(&mut child, 65).is_err());
        assert!(child.try_wait()?.is_some());
        Ok(())
    }

    fn drain_descendants(count: usize, process_limit: u32) -> Result<()> {
        use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
        use windows_sys::Win32::System::Threading::{
            OpenProcess, PROCESS_SYNCHRONIZE, WaitForSingleObject,
        };
        let owner = tempfile::tempdir()?;
        let receipt = owner.path().join("owned-descendant.pid");
        let mut command = Command::new(std::env::current_exe()?);
        command
            .args([
                "--exact",
                "child_job::tests::descendant_fixture",
                "--nocapture",
            ])
            .env("AIRK_JOB_DRAIN_FIXTURE", &receipt)
            .env("AIRK_JOB_DRAIN_DESCENDANTS", count.to_string())
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        let mut child = command.spawn()?;
        let job = if process_limit == 32 {
            ChildJob::attach(&mut child)?
        } else {
            ChildJob::attach_with_process_limit(&mut child, process_limit)?
        };
        let mut limits: windows_sys::Win32::System::JobObjects::JOBOBJECT_EXTENDED_LIMIT_INFORMATION =
            unsafe { std::mem::zeroed() };
        // SAFETY: retained owned job and correctly sized writable output.
        assert_ne!(
            unsafe {
                windows_sys::Win32::System::JobObjects::QueryInformationJobObject(
                job.0.as_raw_handle(),
                windows_sys::Win32::System::JobObjects::JobObjectExtendedLimitInformation,
                (&mut limits as *mut windows_sys::Win32::System::JobObjects::JOBOBJECT_EXTENDED_LIMIT_INFORMATION).cast(),
                std::mem::size_of_val(&limits) as u32,
                std::ptr::null_mut(),
            )
            },
            0
        );
        assert_eq!(
            limits.BasicLimitInformation.ActiveProcessLimit,
            process_limit
        );
        child.stdin.take().unwrap().write_all(&[1])?;
        anyhow::ensure!(child.wait()?.success(), "descendant fixture failed");
        let mut processes = Vec::new();
        for line in std::fs::read_to_string(receipt)?.lines() {
            let pid: u32 = line.parse()?;
            // SAFETY: read-only synchronization handle for the exact still-live child.
            let raw = unsafe {
                OpenProcess(
                    PROCESS_SYNCHRONIZE
                        | windows_sys::Win32::System::Threading::PROCESS_QUERY_LIMITED_INFORMATION,
                    0,
                    pid,
                )
            };
            anyhow::ensure!(!raw.is_null(), "owned descendant exited before validation");
            // SAFETY: successful OpenProcess transfers this real handle.
            let process = unsafe { OwnedHandle::from_raw_handle(raw) };
            let mut associated = 0;
            assert_ne!(
                unsafe {
                    windows_sys::Win32::System::JobObjects::IsProcessInJob(
                        process.as_raw_handle(),
                        job.0.as_raw_handle(),
                        &mut associated,
                    )
                },
                0
            );
            assert_ne!(associated, 0, "descendant did not inherit its parent's job");
            assert_eq!(
                unsafe { WaitForSingleObject(process.as_raw_handle(), 0) },
                258
            );
            processes.push(process);
        }
        assert_eq!(processes.len(), count);
        job.terminate_and_wait(Duration::from_secs(5))?;
        for process in processes {
            assert_eq!(
                unsafe { WaitForSingleObject(process.as_raw_handle(), 0) },
                0
            );
        }
        // Repeated cleanup must not target a PID or require a live group leader.
        job.terminate_and_wait(Duration::from_secs(1))?;
        Ok(())
    }
}
