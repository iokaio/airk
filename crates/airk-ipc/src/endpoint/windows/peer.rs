// SPDX-License-Identifier: Apache-2.0
//! Retained native process evidence from an accepted Windows pipe.
use super::process_handle_user;
use anyhow::{Result, ensure};
use std::{
    ffi::OsString,
    io,
    os::windows::{
        ffi::OsStringExt,
        io::{AsHandle, AsRawHandle, BorrowedHandle, FromRawHandle, OwnedHandle},
    },
    path::{Path, PathBuf},
};
use tokio::net::windows::named_pipe::{NamedPipeClient, NamedPipeServer};
use windows_sys::Win32::{
    Foundation::{FILETIME, WAIT_TIMEOUT},
    System::{
        Pipes::{GetNamedPipeClientProcessId, GetNamedPipeServerProcessId},
        SystemInformation::GetSystemTimePreciseAsFileTime,
        Threading::{
            GetProcessId, GetProcessTimes, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION,
            PROCESS_SYNCHRONIZE, QueryFullProcessImageNameW, WaitForSingleObject,
        },
    },
};

pub(super) fn pipe_client_pid(server: &NamedPipeServer) -> Result<u32> {
    let mut pid = 0;
    // SAFETY: the accepted pipe is live and pid points to writable storage.
    if unsafe { GetNamedPipeClientProcessId(server.as_raw_handle(), &mut pid) } == 0 || pid == 0 {
        return Err(crate::endpoint::PeerRejected.into());
    }
    Ok(pid)
}

/// The process observed on a single accepted pipe. It carries no service grant.
pub struct WindowsPipePeer {
    pid: u32,
    created_filetime: u64,
    image_path: PathBuf,
    process: OwnedHandle,
}

impl WindowsPipePeer {
    pub(super) fn capture(server: &NamedPipeServer, expected_user: &str) -> Result<Self> {
        Self::capture_pipe(expected_user, || pipe_client_pid(server))
    }

    pub(super) fn capture_server(client: &NamedPipeClient, expected_user: &str) -> Result<Self> {
        Self::capture_pipe(expected_user, || {
            let mut pid = 0;
            // SAFETY: the client pipe remains open and pid is writable.
            if unsafe { GetNamedPipeServerProcessId(client.as_raw_handle(), &mut pid) } == 0
                || pid == 0
            {
                return Err(crate::endpoint::PeerRejected.into());
            }
            Ok(pid)
        })
    }

    fn capture_pipe(expected_user: &str, observed_pid: impl Fn() -> Result<u32>) -> Result<Self> {
        let mut observed = FILETIME::default();
        // SAFETY: writable FILETIME remains live through the clock read.
        unsafe { GetSystemTimePreciseAsFileTime(&mut observed) };
        let pid = observed_pid()?;
        // SAFETY: scalar OS-observed PID and query/wait rights only.
        let raw = unsafe {
            OpenProcess(
                PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_SYNCHRONIZE,
                0,
                pid,
            )
        };
        if raw.is_null() {
            return Err(io::Error::last_os_error().into());
        }
        // SAFETY: OpenProcess succeeded and transfers this non-inheritable handle.
        let process = unsafe { OwnedHandle::from_raw_handle(raw) };
        let mut creation = FILETIME::default();
        let mut exit = FILETIME::default();
        let mut kernel = FILETIME::default();
        let mut user = FILETIME::default();
        // SAFETY: all four output structures are writable and the process is retained.
        if unsafe { GetProcessTimes(raw, &mut creation, &mut exit, &mut kernel, &mut user) } == 0 {
            return Err(io::Error::last_os_error().into());
        }
        let created_filetime = filetime(creation);
        // SAFETY: raw is retained by process above.
        let queried_pid = unsafe { GetProcessId(raw) };
        ensure!(
            created_filetime != 0
                && created_filetime <= filetime(observed)
                && queried_pid == pid
                && process_handle_user(process.as_handle())? == expected_user,
            "native pipe peer identity changed"
        );
        let mut image = vec![0u16; 32_768];
        let mut len = image.len() as u32;
        // SAFETY: image has len writable wide characters and raw remains retained.
        if unsafe { QueryFullProcessImageNameW(raw, 0, image.as_mut_ptr(), &mut len) } == 0 {
            return Err(io::Error::last_os_error().into());
        }
        ensure!(
            len > 0 && (len as usize) < image.len(),
            "native pipe peer image is invalid"
        );
        let image_path = PathBuf::from(OsString::from_wide(&image[..len as usize]));
        let peer = Self {
            pid,
            created_filetime,
            image_path,
            process,
        };
        ensure!(
            observed_pid()? == pid && peer.is_live(),
            "native pipe peer exited"
        );
        Ok(peer)
    }

    pub fn pid(&self) -> u32 {
        self.pid
    }

    pub fn created_filetime(&self) -> u64 {
        self.created_filetime
    }

    /// OS image path observed at admission. An installation owner verifies bytes.
    pub fn image_path(&self) -> &Path {
        &self.image_path
    }

    pub fn process_handle(&self) -> BorrowedHandle<'_> {
        self.process.as_handle()
    }

    pub fn is_live(&self) -> bool {
        // SAFETY: the peer owns this waitable process handle for the call.
        unsafe { WaitForSingleObject(self.process.as_raw_handle(), 0) == WAIT_TIMEOUT }
    }
}

fn filetime(time: FILETIME) -> u64 {
    (u64::from(time.dwHighDateTime) << 32) | u64::from(time.dwLowDateTime)
}

pub fn process_creation_filetime(process: BorrowedHandle<'_>) -> Result<u64> {
    let mut creation = FILETIME::default();
    let mut exit = FILETIME::default();
    let mut kernel = FILETIME::default();
    let mut user = FILETIME::default();
    // SAFETY: the handle stays retained and the output structures are writable.
    if unsafe {
        GetProcessTimes(
            process.as_raw_handle(),
            &mut creation,
            &mut exit,
            &mut kernel,
            &mut user,
        )
    } == 0
    {
        return Err(io::Error::last_os_error().into());
    }
    Ok(filetime(creation))
}

/// Pin the challenged process with query/wait rights only.
pub fn open_verified_process(pid: u32, created: u64) -> Result<OwnedHandle> {
    ensure!(pid != 0 && created != 0, "invalid challenged process");
    // SAFETY: scalar PID, no inheritable handle and no write or transfer rights.
    let raw = unsafe {
        OpenProcess(
            PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_SYNCHRONIZE,
            0,
            pid,
        )
    };
    if raw.is_null() {
        return Err(io::Error::last_os_error().into());
    }
    // SAFETY: successful OpenProcess transfers this handle.
    let handle = unsafe { OwnedHandle::from_raw_handle(raw) };
    // SAFETY: the owned process handle remains live for both queries.
    let same_pid = unsafe { GetProcessId(raw) } == pid;
    let running = unsafe { WaitForSingleObject(raw, 0) } == WAIT_TIMEOUT;
    ensure!(
        same_pid
            && process_creation_filetime(handle.as_handle())? == created
            && process_handle_user(handle.as_handle())? == super::current_user()?
            && running,
        "challenged process is stale or foreign"
    );
    Ok(handle)
}
