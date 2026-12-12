// SPDX-License-Identifier: Apache-2.0
//! Same-account admission from the native loopback socket, cached per TCP connection.
#[cfg(all(test, any(windows, target_os = "linux", target_os = "macos")))]
mod workbench;

use airk_endpoint::admin_contract::{AdminCode, PeerProof};
use airk_ipc::tcp_peer;
#[cfg(test)]
pub(super) use airk_ipc::tcp_peer::{
    OwnSocket, linux_peer_uid, macos_found_among, windows_owner_pid,
};
use std::{
    net::SocketAddr,
    sync::{Arc, OnceLock},
};

/// The TCP 4-tuple of one accepted connection and its cached proof.
#[derive(Clone)]
pub(crate) struct ConnectionPeer {
    client: SocketAddr,
    server: SocketAddr,
    proof: Arc<OnceLock<PeerProof>>,
    #[cfg(test)]
    workbench_fixture: bool,
}

impl ConnectionPeer {
    /// `client` is the remote (browser) end, `server` the listener's end.
    pub(crate) fn new(client: SocketAddr, server: SocketAddr) -> Self {
        Self {
            client,
            server,
            proof: Arc::new(OnceLock::new()),
            #[cfg(test)]
            workbench_fixture: false,
        }
    }

    /// A connection whose proof is already known (handler tests).
    #[cfg(test)]
    pub(crate) fn proven(proof: PeerProof) -> Self {
        let unspecified = SocketAddr::from(([127, 0, 0, 1], 0));
        let cell = OnceLock::new();
        let _ = cell.set(proof);
        Self {
            client: unspecified,
            server: unspecified,
            proof: Arc::new(cell),
            workbench_fixture: false,
        }
    }

    /// Use a synthetic retained proof for tests of the page provider.
    #[cfg(test)]
    pub(super) fn workbench_fixture() -> Self {
        Self {
            workbench_fixture: true,
            ..Self::proven(PeerProof::SameUser)
        }
    }

    pub(super) async fn workbench_peer(&self) -> Result<(), AdminCode> {
        #[cfg(test)]
        if self.workbench_fixture {
            return Ok(());
        }

        let (client, server) = (self.client, self.server);
        match tokio::task::spawn_blocking(move || tcp_peer::recheck(client, server)).await {
            Ok(true) => Ok(()),
            _ => Err(AdminCode::AdminPeerRefused),
        }
    }

    pub(crate) fn is_loopback(&self) -> bool {
        self.client.ip().is_loopback() && self.server.ip().is_loopback()
    }

    /// The connection's proof, observed once and then cached.
    pub(crate) async fn proof(&self) -> PeerProof {
        if let Some(proof) = self.proof.get() {
            return *proof;
        }
        let (client, server) = (self.client, self.server);
        let proof =
            match tokio::task::spawn_blocking(move || tcp_peer::account(client, server)).await {
                Ok(tcp_peer::Account::Same) => PeerProof::SameUser,
                Ok(tcp_peer::Account::Foreign) => PeerProof::OtherUser,
                _ => PeerProof::Unavailable,
            };
        *self.proof.get_or_init(|| proof)
    }
}
