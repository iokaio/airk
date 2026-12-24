// SPDX-License-Identifier: Apache-2.0
//! A private fixture can own a detached test service even outside every job.
use anyhow::{Context, Result, ensure};
use std::{
    io,
    os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle},
};
use windows_sys::Win32::{
    Foundation::{HANDLE, WAIT_TIMEOUT},
    System::Threading::{
        GetProcessTimes, INFINITE, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION,
        PROCESS_SYNCHRONIZE, WaitForSingleObject,
    },
};

pub const CONTROLLER_ENV: &str = "AIRK_TEST_STARTER_JOB_CONTROLLER";

fn created(handle: HANDLE) -> Result<u64> {
    // SAFETY: FILETIME is a plain pair of integers.
    let [mut created, mut exited, mut kernel, mut user] = unsafe { std::mem::zeroed() };
    // SAFETY: the caller has a retained queryable process handle and the
    // native result fields are separate and writable.
    ensure!(
        unsafe { GetProcessTimes(handle, &mut created, &mut exited, &mut kernel, &mut user) } != 0,
        io::Error::last_os_error()
    );
    Ok((u64::from(created.dwHighDateTime) << 32) | u64::from(created.dwLowDateTime))
}

/// Bind the test child to a waitable controller that the fixture has started.
pub fn controller_identity(controller: &std::process::Child) -> Result<String> {
    Ok(format!(
        "{}:{}",
        controller.id(),
        created(controller.as_raw_handle())?
    ))
}

/// The private runtime root has already been verified by role admission.
pub(super) fn watch_controller() -> Result<()> {
    let Some(identity) = std::env::var_os(CONTROLLER_ENV) else {
        return Ok(());
    };
    let (pid, birth) = identity
        .to_str()
        .and_then(|value| value.split_once(':'))
        .context("invalid starter-job fixture controller")?;
    let (pid, birth) = (pid.parse::<u32>()?, birth.parse::<u64>()?);
    // SAFETY: open only a queryable wait handle for the supplied scalar PID.
    let handle = unsafe {
        OpenProcess(
            PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_SYNCHRONIZE,
            0,
            pid,
        )
    };
    ensure!(!handle.is_null(), io::Error::last_os_error());
    // SAFETY: OpenProcess transferred the fresh handle.
    let controller = unsafe { OwnedHandle::from_raw_handle(handle) };
    ensure!(
        created(controller.as_raw_handle())? == birth,
        "starter-job fixture controller identity changed"
    );
    // SAFETY: the retained controller handle has SYNCHRONIZE rights.
    ensure!(
        unsafe { WaitForSingleObject(controller.as_raw_handle(), 0) } == WAIT_TIMEOUT,
        "starter-job fixture controller exited"
    );
    std::thread::Builder::new()
        .name("airk-starter-job-fixture".into())
        .spawn(move || {
            // SAFETY: the exact controller identity remains bound to this handle.
            unsafe { WaitForSingleObject(controller.as_raw_handle(), INFINITE) };
            // This process exists solely for the fixture. Loss of its controller
            // must end it even when its tested job breakaway succeeded.
            std::process::exit(1);
        })?;
    Ok(())
}
