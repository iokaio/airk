// SPDX-License-Identifier: Apache-2.0
//! Retained Windows process proof for a Workbench browser connection.
use super::{tcp_table, v4, windows_owner_pid};
use crate::endpoint::{current_user, process_handle_user};
use std::{
    net::SocketAddr,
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
    client: std::net::SocketAddrV4,
    server: std::net::SocketAddrV4,
    pid: u32,
}

impl Process {
    pub(super) fn observe(client: SocketAddr, server: SocketAddr) -> Option<Self> {
        let process = Self::capture(client, server)?;
        (process.same_user()? && process.recheck()).then_some(process)
    }

    pub(super) fn capture(client: SocketAddr, server: SocketAddr) -> Option<Self> {
        let (client, server) = (v4(client)?, v4(server)?);
        if !client.ip().is_loopback()
            || !server.ip().is_loopback()
            || client.port() == 0
            || server.port() == 0
        {
            return None;
        }
        let socket_owner = || windows_owner_pid(&tcp_table()?, client, server);
        let pid = socket_owner().filter(|pid| *pid != 0)?;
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

    pub(super) fn recheck(&self) -> bool {
        // Keep the original process handle live across the second socket lookup.
        tcp_table().is_some_and(|table| {
            windows_owner_pid(&table, self.client, self.server) == Some(self.pid)
        }) && self.live()
    }

    pub(super) fn live(&self) -> bool {
        // SAFETY: the owned handle has synchronization rights; zero never waits.
        (unsafe { WaitForSingleObject(self.handle.as_raw_handle(), 0) }) == WAIT_TIMEOUT
    }
}
