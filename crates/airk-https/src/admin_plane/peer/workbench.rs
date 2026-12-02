// SPDX-License-Identifier: Apache-2.0
//! Retained Windows process proof for a Workbench browser connection.
use super::{tcp_table, v4, windows_owner_pid};
use airk_ipc::endpoint::{current_user, process_handle_user};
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
    pid: u32,
    handle: OwnedHandle,
}

impl Process {
    pub(super) fn observe(client: SocketAddr, server: SocketAddr) -> Option<Self> {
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
        let process = Self { pid, handle };
        // Take a second socket observation with the process handle retained.
        (process_handle_user(process.handle.as_handle()).ok()? == current_user().ok()?
            && socket_owner() == Some(pid)
            && process.live())
        .then_some(process)
    }

    pub(super) fn live(&self) -> bool {
        // SAFETY: the owned handle has synchronization rights; zero never waits.
        (unsafe { WaitForSingleObject(self.handle.as_raw_handle(), 0) }) == WAIT_TIMEOUT
    }

    pub(super) fn same_live_process(&self, other: &Self) -> bool {
        // Windows cannot reuse a PID while its process object is still retained.
        self.pid == other.pid && self.live() && other.live()
    }
}

#[cfg(test)]
mod tests {
    use super::super::{AdminCode, ConnectionPeer};
    use std::net::{TcpListener, TcpStream};

    #[tokio::test]
    async fn browser_peer_matches_a_new_socket_from_the_retained_live_process() {
        let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let server = listener.local_addr().unwrap();
        let first = TcpStream::connect(server).unwrap();
        let (accepted_first, first_peer) = listener.accept().unwrap();
        assert_eq!(first_peer, first.local_addr().unwrap());
        let identity = ConnectionPeer::new(first_peer, server)
            .workbench_peer()
            .await
            .unwrap();
        assert!(identity.process_live());

        let second = TcpStream::connect(server).unwrap();
        let (accepted_second, second_peer) = listener.accept().unwrap();
        assert_eq!(second_peer, second.local_addr().unwrap());
        assert_ne!(first_peer, second_peer);
        let current = ConnectionPeer::new(second_peer, server)
            .workbench_peer()
            .await
            .unwrap();
        assert!(identity.same_live_process(&current));

        let unrelated = TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let no_match = ConnectionPeer::new(first_peer, unrelated.local_addr().unwrap());
        assert!(matches!(
            no_match.workbench_peer().await,
            Err(AdminCode::AdminPeerRefused)
        ));
        drop((first, second, accepted_first, accepted_second));
    }
}
