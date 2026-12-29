// SPDX-License-Identifier: Apache-2.0
//! Same-account admission from the native loopback socket, backed by OS evidence.
use airk_endpoint::admin_contract::PeerProof;
use airk_ipc::tcp_peer::{self, Refusal};
#[cfg(test)]
pub(super) use airk_ipc::tcp_peer::{
    OwnSocket, linux_peer_uid, macos_found_among, windows_owner_pid,
};
use std::{net::SocketAddr, time::Duration};
use tokio::time::Instant;

const PROOF_BUDGET: Duration = Duration::from_millis(500);

/// HTTP only receives the final decision. No request, including one cancelled
/// during dispatch, can initiate or replace a connection's observation.
#[derive(Clone)]
pub(crate) struct ConnectionPeer {
    loopback: bool,
    proof: PeerProof,
}

impl ConnectionPeer {
    pub(crate) async fn resolve(
        client: SocketAddr,
        server: SocketAddr,
        refused: impl FnOnce(&'static str, u64),
    ) -> Self {
        let proof = observe(move || tcp_peer::verify(client, server), refused).await;
        Self {
            loopback: client.ip().is_loopback() && server.ip().is_loopback(),
            proof,
        }
    }

    #[cfg(test)]
    pub(crate) fn proven(proof: PeerProof) -> Self {
        Self {
            loopback: true,
            proof,
        }
    }

    pub(crate) fn is_loopback(&self) -> bool {
        self.loopback
    }

    pub(crate) fn proof(&self) -> PeerProof {
        self.proof
    }
}

async fn observe(
    verify: impl FnOnce() -> Result<(), Refusal> + Send + 'static,
    refused: impl FnOnce(&'static str, u64),
) -> PeerProof {
    // Include blocking-pool queue time. A late task has no channel back to
    // the connection or the logger, even if the task eventually succeeds.
    let start = Instant::now();
    let deadline = start + PROOF_BUDGET;
    let mut task = tokio::task::spawn_blocking(verify);
    let result = tokio::time::timeout_at(deadline, &mut task).await;
    let elapsed = start.elapsed();
    let reject = |code, proof| {
        refused(code, elapsed.min(PROOF_BUDGET).as_millis() as u64);
        proof
    };
    if result.is_err() || elapsed > PROOF_BUDGET {
        task.abort();
        return reject("deadline", PeerProof::Unavailable);
    }
    let Ok(Ok(observation)) = result else {
        return reject("task", PeerProof::Unavailable);
    };
    match observation {
        Ok(()) => PeerProof::SameUser,
        Err(Refusal::Foreign) => reject("foreign", PeerProof::OtherUser),
        Err(Refusal::Unavailable) => reject("unavailable", PeerProof::Unavailable),
        Err(Refusal::NoRow) => reject("no_row", PeerProof::Unavailable),
        Err(Refusal::Ambiguous) => reject("ambiguous", PeerProof::Unavailable),
        Err(Refusal::Unreadable) => reject("unreadable", PeerProof::Unavailable),
        Err(Refusal::Malformed) => reject("malformed", PeerProof::Unavailable),
        Err(Refusal::Changed) => reject("changed", PeerProof::Unavailable),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn each_connection_retains_its_first_decision_and_reports_only_failure() {
        let mut reports = Vec::new();
        for (reason, code) in [
            (Refusal::NoRow, "no_row"),
            (Refusal::Ambiguous, "ambiguous"),
            (Refusal::Unreadable, "unreadable"),
            (Refusal::Malformed, "malformed"),
            (Refusal::Changed, "changed"),
            (Refusal::Unavailable, "unavailable"),
            (Refusal::Foreign, "foreign"),
        ] {
            let proof = observe(move || Err(reason), |code, ms| reports.push((code, ms))).await;
            let peer = ConnectionPeer::proven(proof);
            let next = observe(|| Ok(()), |_, _| panic!("reported success")).await;
            assert_eq!(next, PeerProof::SameUser);
            let expected = if reason == Refusal::Foreign {
                PeerProof::OtherUser
            } else {
                PeerProof::Unavailable
            };
            assert_eq!(peer.proof(), expected);
            assert_eq!(peer.clone().proof(), expected);
            assert!(matches!(reports.as_slice(), [(actual, 0..=500)] if *actual == code));
            reports.clear();
        }
    }

    #[tokio::test]
    async fn a_failed_task_cannot_attest_to_a_peer() {
        let mut report = None;
        let proof = observe(|| panic!("lookup failed"), |code, _| report = Some(code)).await;
        assert_eq!(proof, PeerProof::Unavailable);
        assert_eq!(report, Some("task"));
    }

    #[tokio::test(start_paused = true)]
    async fn a_proof_that_exceeds_the_budget_stays_unavailable() {
        let (release, held) = std::sync::mpsc::channel::<()>();
        let (started, ready) = tokio::sync::oneshot::channel();
        let lookup = tokio::spawn(async move {
            let mut report = None;
            let proof = observe(
                move || {
                    let _ = started.send(());
                    let _ = held.recv_timeout(PROOF_BUDGET * 4);
                    Ok(())
                },
                |code, ms| report = Some((code, ms)),
            )
            .await;
            (proof, report)
        });
        ready.await.unwrap();
        tokio::time::advance(PROOF_BUDGET + Duration::from_millis(1)).await;
        let (proof, report) = lookup.await.unwrap();
        drop(release);
        assert_eq!(proof, PeerProof::Unavailable);
        assert_eq!(report, Some(("deadline", 500)));
    }
}
