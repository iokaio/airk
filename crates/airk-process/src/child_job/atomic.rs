// SPDX-License-Identifier: Apache-2.0
//! Windows start of a child that is a member of its job from creation.
use super::ChildJob;
use anyhow::{Result, ensure};
use std::{
    cmp::Ordering,
    collections::BTreeMap,
    fs::File,
    io,
    mem::{self, size_of, size_of_val},
    os::windows::{
        ffi::OsStrExt,
        io::{AsHandle, AsRawHandle, BorrowedHandle, FromRawHandle, OwnedHandle},
        process::ExitStatusExt,
    },
    path::Path,
    process::ExitStatus,
};
use windows_sys::Win32::{
    Foundation::{DUPLICATE_SAME_ACCESS, DuplicateHandle, HANDLE, WAIT_OBJECT_0, WAIT_TIMEOUT},
    Globalization::{CSTR_EQUAL, CompareStringOrdinal},
    System::{
        JobObjects::QueryInformationJobObject,
        Threading::{
            CREATE_NO_WINDOW, CREATE_UNICODE_ENVIRONMENT, CreateProcessW,
            DeleteProcThreadAttributeList, EXTENDED_STARTUPINFO_PRESENT, GetCurrentProcess,
            GetExitCodeProcess, INFINITE, InitializeProcThreadAttributeList,
            LPPROC_THREAD_ATTRIBUTE_LIST, PROC_THREAD_ATTRIBUTE_HANDLE_LIST,
            PROC_THREAD_ATTRIBUTE_JOB_LIST, PROCESS_INFORMATION, STARTF_USESTDHANDLES,
            STARTUPINFOEXW, TerminateProcess, UpdateProcThreadAttribute, WaitForSingleObject,
        },
    },
};

fn environment_name_order(left: &[u16], right: &[u16]) -> Ordering {
    // SAFETY: these validated entries are NUL-terminated UTF-16 keys.
    unsafe { CompareStringOrdinal(left.as_ptr(), -1, right.as_ptr(), -1, 1) }.cmp(&CSTR_EQUAL)
}

fn environment_block(environment: &BTreeMap<String, String>) -> Result<Vec<u16>> {
    let mut entries = Vec::with_capacity(environment.len());
    for (key, value) in environment {
        ensure!(
            !key.is_empty() && !key.contains(['=', '\0']) && !value.contains('\0'),
            "invalid contained command environment"
        );
        let name: Vec<_> = key.encode_utf16().chain(Some(0)).collect();
        entries.push((name, value.as_str()));
    }
    entries.sort_by(|(left, _), (right, _)| environment_name_order(left, right));
    ensure!(
        entries
            .windows(2)
            .all(|pair| !environment_name_order(&pair[0].0, &pair[1].0).is_eq()),
        "duplicate contained command environment name"
    );
    let mut block = Vec::new();
    for (name, value) in entries {
        block.extend_from_slice(&name[..name.len() - 1]);
        block.push(u16::from(b'='));
        block.extend(value.encode_utf16());
        block.push(0);
    }
    if block.is_empty() {
        block.push(0);
    }
    block.push(0);
    Ok(block)
}

impl ChildJob {
    /// Bounded read on an already owned native job. Query failure or an
    /// incomplete/racing census is unknown, never an empty/zero observation.
    pub fn member_pids(&self) -> Result<Vec<u32>> {
        use windows_sys::Win32::System::JobObjects::JobObjectBasicProcessIdList;
        #[repr(C)]
        struct ProcessList {
            assigned: u32,
            listed: u32,
            ids: [usize; 32],
        }
        let mut list = ProcessList {
            assigned: 0,
            listed: 0,
            ids: [0; 32],
        };
        // SAFETY: retained owned job and correctly aligned bounded output.
        ensure!(
            unsafe {
                QueryInformationJobObject(
                    self.0.as_raw_handle(),
                    JobObjectBasicProcessIdList,
                    (&mut list as *mut ProcessList).cast(),
                    size_of_val(&list) as u32,
                    std::ptr::null_mut(),
                )
            } != 0,
            io::Error::last_os_error()
        );
        ensure!(
            list.assigned == list.listed && list.listed <= 32,
            "native job membership is incomplete"
        );
        let mut result = Vec::with_capacity(list.listed as usize);
        for &pid in &list.ids[..list.listed as usize] {
            let pid = u32::try_from(pid)?;
            ensure!(pid > 1, "native job membership identity is invalid");
            result.push(pid);
        }
        result.sort_unstable();
        result.dedup();
        ensure!(
            result.len() == list.listed as usize,
            "native job membership is duplicated"
        );
        Ok(result)
    }

    /// Atomically launch an already verified CLI in this job. Only its three
    /// redirected standard streams are inheritable. The caller owns program,
    /// working-directory and environment admission.
    pub fn spawn_guarded_command(
        &self,
        program: &Path,
        args: &[String],
        cwd: &Path,
        environment: &BTreeMap<String, String>,
    ) -> Result<AtomicJobChild> {
        let (directory, environment) = command_context(cwd, environment)?;
        ensure!(
            program.is_absolute(),
            "contained command program must be absolute"
        );
        let executable: Vec<_> = program.as_os_str().encode_wide().collect();
        ensure!(
            !executable.contains(&0) && !executable.contains(&u16::from(b'"')),
            "invalid contained command program"
        );
        let mut command = vec![u16::from(b'"')];
        command.extend(&executable);
        command.push(u16::from(b'"'));
        for arg in args {
            ensure!(!arg.contains('\0'), "invalid contained command argument");
            command.push(u16::from(b' '));
            command.extend(crate::windows_launch::windows_argument(arg).encode_utf16());
        }
        command.push(0);
        let application: Vec<_> = executable.into_iter().chain(Some(0)).collect();
        // A launch either joins the job before drain captures its members, or
        // observes permanently closed admission.
        let state = self
            .1
            .lock()
            .map_err(|_| anyhow::anyhow!("job drain state unavailable"))?;
        ensure!(!state.started, "owned job is draining or drained");
        let (input_read, input_write) = std::io::pipe()?;
        let (output_read, output_write) = std::io::pipe()?;
        let (error_read, error_write) = std::io::pipe()?;
        let input = inheritable(input_read.as_handle())?;
        let output = inheritable(output_write.as_handle())?;
        let error = inheritable(error_write.as_handle())?;
        let handles = [
            input.as_raw_handle(),
            output.as_raw_handle(),
            error.as_raw_handle(),
        ];
        let jobs = [self.0.as_raw_handle()];
        let attributes = Attributes::new(&handles, &jobs)?;
        // SAFETY: all zero values are valid defaults before explicit fields.
        let mut startup: STARTUPINFOEXW = unsafe { mem::zeroed() };
        startup.StartupInfo.cb = size_of::<STARTUPINFOEXW>() as u32;
        startup.StartupInfo.dwFlags = STARTF_USESTDHANDLES;
        startup.StartupInfo.hStdInput = handles[0];
        startup.StartupInfo.hStdOutput = handles[1];
        startup.StartupInfo.hStdError = handles[2];
        startup.lpAttributeList = attributes.pointer();
        // SAFETY: native output is writable; program, mutable command, explicit
        // handle/job lists and startup structure all live through CreateProcess.
        let mut information: PROCESS_INFORMATION = unsafe { mem::zeroed() };
        let flags = CREATE_NO_WINDOW | EXTENDED_STARTUPINFO_PRESENT | CREATE_UNICODE_ENVIRONMENT;
        ensure!(
            unsafe {
                CreateProcessW(
                    application.as_ptr(),
                    command.as_mut_ptr(),
                    std::ptr::null(),
                    std::ptr::null(),
                    1,
                    flags,
                    environment.as_ptr().cast(),
                    directory.as_ptr(),
                    &startup.StartupInfo,
                    &mut information,
                )
            } != 0,
            io::Error::last_os_error()
        );
        // SAFETY: successful creation transfers these two real handles.
        let process = unsafe { OwnedHandle::from_raw_handle(information.hProcess) };
        // SAFETY: as above; the thread handle is closed at once.
        drop(unsafe { OwnedHandle::from_raw_handle(information.hThread) });
        drop((input, output, error, input_read, output_write, error_write));
        Ok(AtomicJobChild {
            process,
            pid: information.dwProcessId,
            stdin: Some(File::from(OwnedHandle::from(input_write))),
            stdout: Some(File::from(OwnedHandle::from(output_read))),
            stderr: Some(File::from(OwnedHandle::from(error_read))),
        })
    }
}

fn command_context(
    cwd: &Path,
    environment: &BTreeMap<String, String>,
) -> Result<(Vec<u16>, Vec<u16>)> {
    ensure!(
        cwd.is_absolute(),
        "contained command working directory must be absolute"
    );
    let mut directory: Vec<_> = cwd.as_os_str().encode_wide().collect();
    ensure!(
        !directory.contains(&0),
        "invalid contained command directory"
    );
    directory.push(0);
    Ok((directory, environment_block(environment)?))
}

fn inheritable(handle: BorrowedHandle<'_>) -> io::Result<OwnedHandle> {
    let mut duplicate = std::ptr::null_mut();
    // SAFETY: duplicate this exact live pipe handle into this process. The
    // explicit HANDLE_LIST, not ambient handle inheritance, selects child I/O.
    if unsafe {
        DuplicateHandle(
            GetCurrentProcess(),
            handle.as_raw_handle(),
            GetCurrentProcess(),
            &mut duplicate,
            0,
            1,
            DUPLICATE_SAME_ACCESS,
        )
    } == 0
    {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: successful duplication transfers a real owned handle.
    Ok(unsafe { OwnedHandle::from_raw_handle(duplicate) })
}

struct Attributes<'a> {
    storage: Vec<usize>,
    initialized: bool,
    borrowed_lists: std::marker::PhantomData<&'a [HANDLE]>,
}
impl<'a> Attributes<'a> {
    fn new(handles: &'a [HANDLE; 3], jobs: &'a [HANDLE]) -> Result<Self> {
        let mut size = 0;
        // SAFETY: sizing query writes only the required byte count.
        unsafe {
            InitializeProcThreadAttributeList(std::ptr::null_mut(), 2, 0, &mut size);
        }
        ensure!(
            size > 0 && size <= 65536,
            "invalid native helper attribute size"
        );
        let mut value = Self {
            storage: vec![0; size.div_ceil(size_of::<usize>())],
            initialized: false,
            borrowed_lists: std::marker::PhantomData,
        };
        // SAFETY: aligned allocation contains the entire requested byte range.
        ensure!(
            unsafe { InitializeProcThreadAttributeList(value.pointer(), 2, 0, &mut size) } != 0,
            io::Error::last_os_error()
        );
        value.initialized = true;
        for (key, pointer, length) in [
            (
                PROC_THREAD_ATTRIBUTE_HANDLE_LIST,
                handles.as_ptr(),
                size_of_val(handles),
            ),
            (
                PROC_THREAD_ATTRIBUTE_JOB_LIST,
                jobs.as_ptr(),
                size_of_val(jobs),
            ),
        ] {
            // SAFETY: borrowed lists remain live through CreateProcess, with
            // exact native element sizes; the attribute list owns no handles.
            ensure!(
                unsafe {
                    UpdateProcThreadAttribute(
                        value.pointer(),
                        0,
                        key as usize,
                        pointer.cast(),
                        length,
                        std::ptr::null_mut(),
                        std::ptr::null(),
                    )
                } != 0,
                io::Error::last_os_error()
            );
        }
        Ok(value)
    }
    fn pointer(&self) -> LPPROC_THREAD_ATTRIBUTE_LIST {
        self.storage.as_ptr().cast_mut().cast()
    }
}
impl Drop for Attributes<'_> {
    fn drop(&mut self) {
        // SAFETY: only a successfully initialized list must reach this owner.
        if self.initialized {
            unsafe {
                DeleteProcThreadAttributeList(self.pointer());
            }
        }
    }
}

pub struct AtomicJobChild {
    process: OwnedHandle,
    pid: u32,
    pub stdin: Option<File>,
    pub stdout: Option<File>,
    pub stderr: Option<File>,
}
impl AtomicJobChild {
    pub fn id(&self) -> u32 {
        self.pid
    }
    pub fn assigned_to(&self, job: &ChildJob) -> io::Result<bool> {
        let mut assigned = 0;
        // SAFETY: both handles name actual retained native objects; this is a
        // read-only query.
        if unsafe {
            windows_sys::Win32::System::JobObjects::IsProcessInJob(
                self.process.as_raw_handle(),
                job.0.as_raw_handle(),
                &mut assigned,
            )
        } == 0
        {
            return Err(io::Error::last_os_error());
        }
        Ok(assigned != 0)
    }
    pub fn wait_until(&self, deadline: std::time::Instant) -> io::Result<ExitStatus> {
        let remaining = deadline.saturating_duration_since(std::time::Instant::now());
        let millis = remaining
            .as_millis()
            .saturating_add(1)
            .min(u128::from(u32::MAX - 1)) as u32;
        // SAFETY: the process handle is retained and the wait is bounded.
        match unsafe { WaitForSingleObject(self.process.as_raw_handle(), millis) } {
            WAIT_OBJECT_0 => self.status(),
            WAIT_TIMEOUT => Err(io::ErrorKind::TimedOut.into()),
            _ => Err(io::Error::last_os_error()),
        }
    }

    pub fn try_wait(&mut self) -> io::Result<Option<ExitStatus>> {
        // SAFETY: actual retained process handle, never a numerical PID signal.
        match unsafe { WaitForSingleObject(self.process.as_raw_handle(), 0) } {
            WAIT_OBJECT_0 => self.status().map(Some),
            WAIT_TIMEOUT => Ok(None),
            _ => Err(io::Error::last_os_error()),
        }
    }
    fn status(&self) -> io::Result<ExitStatus> {
        let mut code = 0;
        // SAFETY: live owned process and correctly sized writable output.
        if unsafe { GetExitCodeProcess(self.process.as_raw_handle(), &mut code) } == 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(ExitStatus::from_raw(code))
    }
    pub fn wait(&mut self) -> io::Result<ExitStatus> {
        // SAFETY: this exact process remains owned until actual termination.
        if unsafe { WaitForSingleObject(self.process.as_raw_handle(), INFINITE) } != WAIT_OBJECT_0 {
            return Err(io::Error::last_os_error());
        }
        self.status()
    }
    pub fn kill(&mut self) -> io::Result<()> {
        if self.try_wait()?.is_some() {
            return Ok(());
        }
        // SAFETY: this exact process handle cannot be rebound through PID reuse.
        if unsafe { TerminateProcess(self.process.as_raw_handle(), 1) } == 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(())
    }
}
impl Drop for AtomicJobChild {
    fn drop(&mut self) {
        // The enclosing job owner separately drains every descendant. This
        // child handle is retained until its own actual native exit is known.
        loop {
            if self.try_wait().is_ok_and(|status| status.is_some()) {
                break;
            }
            let _ = self.kill();
            if self.wait().is_ok() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(25));
        }
    }
}

#[cfg(test)]
mod tests;
