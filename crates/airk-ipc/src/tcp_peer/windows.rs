// SPDX-License-Identifier: Apache-2.0
//! Retained Windows process proof for a loopback TCP connection.
use super::{Refusal, tcp_table, windows_owner_pid};
use crate::endpoint::{current_user, process_handle_user};
use std::{
    net::SocketAddrV4,
    os::windows::io::{AsHandle, AsRawHandle, FromRawHandle, OwnedHandle},
};
use windows_sys::Win32::{
    Foundation::WAIT_TIMEOUT,
    System::Threading::{
        OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_SYNCHRONIZE, WaitForSingleObject,
    },
};

pub(super) struct Process {
    handle: OwnedHandle,
    client: SocketAddrV4,
    server: SocketAddrV4,
    pid: u32,
}

impl Process {
    pub(super) fn capture(client: SocketAddrV4, server: SocketAddrV4) -> Option<Self> {
        let pid = windows_owner_pid(&tcp_table()?, client, server).filter(|pid| *pid != 0)?;
        // SAFETY: the scalar rights request only token query and exit observation.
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
        // SAFETY: OpenProcess returned a new live handle, owned by this value.
        let handle = unsafe { OwnedHandle::from_raw_handle(handle) };
        Some(Self {
            handle,
            client,
            server,
            pid,
        })
    }

    pub(super) fn same_user(&self) -> Option<bool> {
        Some(process_handle_user(self.handle.as_handle()).ok()? == current_user().ok()?)
    }

    pub(super) fn recheck(self) -> Result<(), Refusal> {
        // Keep the original process handle live across the second socket lookup.
        let table = tcp_table().ok_or(Refusal::Unreadable)?;
        let pid =
            windows_owner_pid(&table, self.client, self.server).ok_or(Refusal::Unavailable)?;
        if pid != self.pid || !self.live() {
            return Err(Refusal::Changed);
        }
        Ok(())
    }

    fn live(&self) -> bool {
        // SAFETY: the owned handle has synchronization rights; zero never waits.
        (unsafe { WaitForSingleObject(self.handle.as_raw_handle(), 0) }) == WAIT_TIMEOUT
    }
}
