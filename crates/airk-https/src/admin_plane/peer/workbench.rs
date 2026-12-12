// SPDX-License-Identifier: Apache-2.0
#[cfg(test)]
mod tests {
    use super::super::{AdminCode, ConnectionPeer};
    use std::net::{TcpListener, TcpStream};

    #[tokio::test]
    async fn each_browser_socket_proves_a_live_same_account_process() {
        let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let server = listener.local_addr().unwrap();
        let first = TcpStream::connect(server).unwrap();
        let (accepted_first, first_peer) = listener.accept().unwrap();
        assert_eq!(first_peer, first.local_addr().unwrap());
        ConnectionPeer::new(first_peer, server)
            .workbench_peer()
            .await
            .unwrap();

        let second = TcpStream::connect(server).unwrap();
        let (accepted_second, second_peer) = listener.accept().unwrap();
        assert_eq!(second_peer, second.local_addr().unwrap());
        assert_ne!(first_peer, second_peer);
        ConnectionPeer::new(second_peer, server)
            .workbench_peer()
            .await
            .unwrap();

        let unrelated = TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let no_match = ConnectionPeer::new(first_peer, unrelated.local_addr().unwrap());
        assert!(matches!(
            no_match.workbench_peer().await,
            Err(AdminCode::AdminPeerRefused)
        ));
        drop((first, second, accepted_first, accepted_second));
    }
}
