// SPDX-License-Identifier: Apache-2.0
//! Same-account admission from the native loopback socket, backed by OS evidence.
use airk_endpoint::admin_contract::PeerProof;
use airk_ipc::tcp_peer;
#[cfg(test)]
pub(super) use airk_ipc::tcp_peer::{
    OwnSocket, linux_peer_uid, macos_found_among, windows_owner_pid,
};
use std::{
    net::SocketAddr,
    sync::{Arc, OnceLock},
    time::Duration,
};
use tokio::sync::watch;

const PROOF_BUDGET: Duration = Duration::from_millis(500);

/// The TCP 4-tuple of one accepted connection and its single proof attempt.
#[derive(Clone)]
pub(crate) struct ConnectionPeer {
    client: SocketAddr,
    server: SocketAddr,
    proof: Arc<OnceLock<watch::Receiver<Option<PeerProof>>>>,
}

impl ConnectionPeer {
    /// The client is the remote end and the server is the listener's end.
    pub(crate) fn new(client: SocketAddr, server: SocketAddr) -> Self {
        Self {
            client,
            server,
            proof: Arc::new(OnceLock::new()),
        }
    }

    /// A connection whose proof is already known (handler tests).
    #[cfg(test)]
    pub(crate) fn proven(proof: PeerProof) -> Self {
        let unspecified = SocketAddr::from(([127, 0, 0, 1], 0));
        let peer = Self::new(unspecified, unspecified);
        let (_, proof) = watch::channel(Some(proof));
        let _ = peer.proof.set(proof);
        peer
    }

    pub(crate) fn is_loopback(&self) -> bool {
        self.client.ip().is_loopback() && self.server.ip().is_loopback()
    }

    /// An unavailable observation refuses this accepted connection.
    pub(crate) async fn proof(&self) -> PeerProof {
        if !self.is_loopback() {
            return PeerProof::Unavailable;
        }
        let (client, server) = (self.client, self.server);
        self.observe(
            move || tcp_peer::observe_account(client, server),
            tcp_peer::SamePeer::recheck,
        )
        .await
    }

    async fn observe<T: Send + 'static>(
        &self,
        lookup: impl FnOnce() -> tcp_peer::Observation<T> + Send + 'static,
        recheck: impl FnOnce(T) -> bool + Send + 'static,
    ) -> PeerProof {
        let mut proof = self
            .proof
            .get_or_init(|| {
                let (publish, proof) = watch::channel(None);
                let deadline = tokio::time::Instant::now() + PROOF_BUDGET;
                // The connection owns this attempt. Cancelling one request
                // cannot restart it or discard an unavailable observation.
                tokio::spawn(async move {
                    let lookup = tokio::task::spawn_blocking(move || match lookup() {
                        tcp_peer::Observation::Same(peer) => {
                            if recheck(peer) {
                                PeerProof::SameUser
                            } else {
                                #[cfg(test)]
                                eprintln!("account proof observation: recheck refused");
                                PeerProof::Unavailable
                            }
                        }
                        tcp_peer::Observation::Foreign => {
                            #[cfg(test)]
                            eprintln!("account proof observation: foreign");
                            PeerProof::OtherUser
                        }
                        tcp_peer::Observation::Unavailable => {
                            #[cfg(test)]
                            eprintln!("account proof observation: unavailable");
                            PeerProof::Unavailable
                        }
                    });
                    let result = match tokio::time::timeout_at(deadline, lookup).await {
                        Ok(Ok(result)) if tokio::time::Instant::now() <= deadline => result,
                        _ => {
                            // This decides, whatever an observation reports.
                            #[cfg(test)]
                            eprintln!("account proof decision: timeout or task failure");
                            PeerProof::Unavailable
                        }
                    };
                    publish.send_replace(Some(result));
                });
                proof
            })
            .clone();
        let result = proof.wait_for(Option::is_some).await;
        result
            .ok()
            .and_then(|value| *value)
            .unwrap_or(PeerProof::Unavailable)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use tcp_peer::Observation;

    fn connection() -> ConnectionPeer {
        ConnectionPeer::new(
            ([127, 0, 0, 1], 10001).into(),
            ([127, 0, 0, 1], 10002).into(),
        )
    }

    #[tokio::test]
    async fn an_unavailable_observation_never_adopts_a_later_same_account() {
        let peer = connection();
        let calls = Arc::new(AtomicUsize::new(0));
        for _ in 0..2 {
            let calls = calls.clone();
            let proof = peer
                .observe(
                    move || {
                        if calls.fetch_add(1, Ordering::Relaxed) == 0 {
                            Observation::Unavailable
                        } else {
                            Observation::Same(())
                        }
                    },
                    |()| true,
                )
                .await;
            assert_eq!(proof, PeerProof::Unavailable);
        }
        assert_eq!(calls.load(Ordering::Relaxed), 1);
    }

    #[tokio::test]
    async fn a_same_account_observation_with_a_failed_recheck_is_refused() {
        let peer = connection();
        assert_eq!(
            peer.observe(
                || Observation::Same(17),
                |observed| {
                    assert_eq!(observed, 17);
                    false
                }
            )
            .await,
            PeerProof::Unavailable
        );
        assert_eq!(
            peer.observe(|| Observation::Same(()), |()| true).await,
            PeerProof::Unavailable
        );
    }

    #[tokio::test]
    async fn a_same_account_observation_with_a_holding_recheck_is_cached() {
        let peer = connection();
        assert_eq!(
            peer.observe(|| Observation::Same(17), |observed| observed == 17)
                .await,
            PeerProof::SameUser
        );
        assert_eq!(
            peer.clone()
                .observe(
                    || -> Observation<()> { panic!("repeated lookup") },
                    |()| { panic!("repeated recheck") }
                )
                .await,
            PeerProof::SameUser
        );
    }

    #[tokio::test]
    async fn a_foreign_account_is_refused_without_a_same_account_recheck() {
        let peer = connection();
        assert_eq!(
            peer.observe(
                || Observation::<()>::Foreign,
                |()| panic!("unexpected recheck")
            )
            .await,
            PeerProof::OtherUser
        );
    }

    #[tokio::test]
    async fn a_proof_that_exceeds_the_budget_stays_unavailable() {
        let peer = connection();
        let (release, held) = std::sync::mpsc::channel::<()>();
        let proof = peer
            .observe(
                move || {
                    let _ = held.recv_timeout(PROOF_BUDGET * 4);
                    Observation::Same(())
                },
                |()| true,
            )
            .await;
        drop(release);
        assert_eq!(proof, PeerProof::Unavailable);
        assert_eq!(
            peer.observe(|| Observation::Same(()), |()| true).await,
            PeerProof::Unavailable
        );
    }
}
